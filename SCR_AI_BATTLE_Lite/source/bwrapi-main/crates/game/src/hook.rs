//! Frame hook: the game's own loop runs [`frame_step`] on every step through the code patches where the game's code
//! carries them (`codehook`), and those steps take the match's frames; elsewhere the faulting frame-count write
//! (`resources`) passes, once per frame, and takes them. A watcher posts a window message for what no step passes:
//! the menus, a paused or waiting match, and the frames of a match until its steps come.
//! No debug registers are used: the game exits on hardware breakpoints.

use std::mem::size_of;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use bwrapi_engine::Engine;
use bwrapi_layout::Layout;
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WAIT_TIMEOUT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::{
    CreateWaitableTimerExW, GetCurrentProcessId, GetCurrentThreadId, OpenThread, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, SYNCHRONIZATION_SYNCHRONIZE, TIMER_ALL_ACCESS,
};
#[cfg(target_pointer_width = "64")]
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW as set_window_procedure;
#[cfg(target_pointer_width = "32")]
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongW as set_window_procedure;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, EnumThreadWindows, IsWindow, PostMessageW, SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx,
    CWPSTRUCT, GWLP_WNDPROC, HC_ACTION, MSG, PM_REMOVE, SMTO_BLOCK, WH_CALLWNDPROC, WH_GETMESSAGE, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_NULL, WNDPROC,
};

use crate::lock;
use crate::publish::Publisher;
use crate::{automenu, callback, chat, commands, lobby, local_orders, mailbox, request, scenario, slots};
use bwrapi_engine::stage;
use bwrapi_protocol::names::{owner_name, status_name};
use bwrapi_protocol::status::{failure, hook_state, StatusBlock};
use bwrapi_protocol::window::{is_game_window, register_message};

/// The watcher looks this often: while no step passes, each frame is taken from its message, so the period is how late a
/// frame can be taken.
const WATCH_PERIOD_100NS: i64 = 2_500;
/// While a match's steps pass, they take its frames and commands: the watcher only looks for menus, requests,
/// the turns sent and steps that stop coming.
const STEPPED_WATCH_PERIOD_100NS: i64 = 20_000;
const PRUNE_EVERY_MS: u64 = 10_000;
/// A paused match, or one waiting for a player's turn, steps no frame: the frame is published again this often.
const REPUBLISH_EVERY_MS: u64 = 50;
/// While the game steps no frame a loop callback gets a pass this often; in a paused match or replay it gets one per
/// frame time instead.
const LOOP_EVERY_MS: u64 = 10;
/// The frame message's `wparam` when the watcher asks for a loop pass with it.
const LOOP_PASS: WPARAM = 1;
/// The least time without a step after which a patched game's loop counts as turning back before it, longer than a
/// frame at the game's slowest speed; a longer frame time (`SET_SPEED`) stretches it to two frame times, as the loop comes
/// through its step once per frame.
const STEP_GONE_MS: u64 = 250;
/// The thread that looks for the game window gives up this long after `bwr_early_hook`, and looks this often.
const WINDOW_WAIT: Duration = Duration::from_secs(600);
const WINDOW_POLL: Duration = Duration::from_millis(2);

/// The timer wakes the watch thread less precisely than asked, so its periods are measured on the clock.
struct Watch {
    last: (u32, bool),
    paused: bool,
    ms: u64,
    loop_at: u64,
    republish_at: u64,
    prune_at: u64,
}

struct Game {
    status: &'static StatusBlock,
    commands: &'static commands::Lanes,
    requests: &'static mailbox::Mailbox,
    publisher: Publisher,
    engine: Mutex<Engine>,
    memory: InProcessMemory,
    layout: &'static Layout,
    /// The game window the frame messages go to and this module's procedure is on.
    window: AtomicIsize,
    message: u32,
    mouse_message: u32,
    key_message: u32,
    timer: HANDLE,
    posted: AtomicBool,
    republish: AtomicBool,
    /// When the next paused step of the game's loop is due to pass, on the clock.
    paused_pass_at: AtomicU64,
    /// When the game's loop last came through its step, on the clock.
    step_reached_at: AtomicU64,
    /// How long the loop may go without a step before its steps count as gone, on the clock.
    step_gone_after: AtomicU64,
    qpc_ms: u64,
    turns_seen: AtomicU32,
    turn_qpc: AtomicU64,
    /// The game reuses one BWGame root for every match of the process, so this count names the match.
    matches: AtomicU32,
    last_root: AtomicUsize,
    passes: AtomicU32,
    /// A saved game or a restart loads while the match loop is stopped, and the frame it ends on may be higher than the old one.
    /// The number of the pass the watcher saw the loop stopped before: a pass that comes between its look and its note
    /// makes the note stale.
    loop_stopped_before: AtomicU32,
    drain_root: AtomicUsize,
    left: AtomicBool,
    chat: Mutex<chat::ChatWatch>,
}

static GAME: AtomicPtr<Game> = AtomicPtr::new(null_mut());
static ORIGINAL: AtomicIsize = AtomicIsize::new(0);
static EARLY_HOOK: AtomicIsize = AtomicIsize::new(0);
/// Set once the game window was hooked, or the hook failed there: either way no message to it installs anything more.
static INSTALL_TRIED: AtomicBool = AtomicBool::new(false);
static WAKE: AtomicBool = AtomicBool::new(false);
pub(crate) fn wake() {
    WAKE.store(true, Release);
}

/// Runs on a thread of the game, not in `DllMain`.
pub fn hook_main_thread(thread_id: u32) -> u32 {
    let mut module = 0;
    let found = unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, callwndproc as *const () as *const u16, &mut module) };
    if found == 0 {
        return unsafe { GetLastError() };
    }
    let spawned = std::thread::Builder::new().spawn(move || {
        let main = unsafe { OpenThread(SYNCHRONIZATION_SYNCHRONIZE, 0, thread_id) };
        let started = Instant::now();
        let mut hooked = false;
        while awaiting(main, started) {
            if !hooked {
                let hook = unsafe { SetWindowsHookExW(WH_CALLWNDPROC, Some(callwndproc), module, thread_id) };
                if hook != 0 {
                    EARLY_HOOK.store(hook, Release);
                    hooked = true;
                }
            }
            if hooked {
                if let Some(window) = thread_game_window(thread_id) {
                    let mut result = 0;
                    if unsafe { SendMessageTimeoutW(window, WM_NULL, 0, 0, SMTO_BLOCK, 5000, &mut result) } != 0 {
                        break;
                    }
                }
            }
        }
        if main != 0 {
            unsafe { CloseHandle(main) };
        }
        let early = EARLY_HOOK.swap(0, AcqRel);
        if early != 0 {
            unsafe { UnhookWindowsHookEx(early) };
        }
    });
    if spawned.is_ok() {
        // The remap of the game image follows within the first moments: catch it before it runs.
        crate::sections::install_detour();
        0
    } else {
        1
    }
}

/// Whether the thread that looks for the game window goes on looking: until the frame hook stood or failed to, for at
/// most `WINDOW_WAIT`, and only while the game's main thread runs. It waits the poll time on that thread, so the thread's
/// end wakes the looker at once; without a handle to the thread it sleeps the poll time.
fn awaiting(main: HANDLE, started: Instant) -> bool {
    if installed() || INSTALL_TRIED.load(Acquire) || started.elapsed() >= WINDOW_WAIT {
        return false;
    }
    if main == 0 {
        std::thread::sleep(WINDOW_POLL);
        return true;
    }
    let waited = unsafe { WaitForSingleObject(main, WINDOW_POLL.as_millis() as u32) };
    waited == WAIT_TIMEOUT
}

fn thread_game_window(thread_id: u32) -> Option<HWND> {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> i32 {
        if is_game_window(window) {
            *(found as *mut HWND) = window;
            return 0;
        }
        1
    }
    let mut found: HWND = 0;
    unsafe { EnumThreadWindows(thread_id, Some(visit), &mut found as *mut HWND as LPARAM) };
    (found != 0).then_some(found)
}

/// # Safety
/// Called only by the Windows hook machinery: `lparam` points to a valid
/// `CWPSTRUCT` when `code` is not negative.
pub unsafe extern "system" fn callwndproc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    static INSTALL: Once = Once::new();
    if code >= 0 && lparam != 0 && !INSTALL.is_completed() {
        let window = (*(lparam as *const CWPSTRUCT)).hwnd;
        if is_game_window(window) {
            INSTALL.call_once(|| {
                let _ = panic::catch_unwind(|| install(window));
            });
            INSTALL_TRIED.store(true, Release);
            let early = EARLY_HOOK.swap(0, AcqRel);
            if early != 0 {
                unsafe { UnhookWindowsHookEx(early) };
            }
        }
    }
    CallNextHookEx(0, code, wparam, lparam)
}

pub fn on_game_thread() -> bool {
    let game = GAME.load(Acquire);
    !game.is_null() && unsafe { (*game).status.install_thread_id.load(Relaxed) == GetCurrentThreadId() }
}

pub(crate) fn installed() -> bool {
    !GAME.load(Acquire).is_null()
}

pub(crate) fn take_named_lanes() {
    let game = GAME.load(Acquire);
    if !game.is_null() {
        unsafe { (*game).commands.watch(false) };
    }
}

pub(crate) fn drain_in_callback() -> bool {
    let game = GAME.load(Acquire);
    if game.is_null() || !callback::running() {
        return false;
    }
    let game = unsafe { &*game };
    let root = game.drain_root.load(Relaxed);
    game.drain_commands((root != 0).then_some(root));
    true
}

pub(crate) fn turn_watch() -> Option<(u32, u64)> {
    let game = GAME.load(Acquire);
    (!game.is_null()).then(|| unsafe { (*game).turn_watch() }).flatten()
}

/// The game's window, once the frame hook is installed on it.
pub(crate) fn game_window() -> Option<HWND> {
    let game = GAME.load(Acquire);
    (!game.is_null()).then(|| unsafe { (*game).window.load(Acquire) })
}

pub(crate) fn game_state() -> Option<(&'static InProcessMemory, &'static Layout)> {
    let game = GAME.load(Acquire);
    (!game.is_null()).then(|| {
        let game = unsafe { &*game };
        (&game.memory, game.layout)
    })
}

fn install(window: HWND) {
    // The injector unhooks right after this message but the window procedure keeps calling in; never unload.
    let mut module = 0;
    let pinned = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            callwndproc as *const () as *const u16,
            &mut module,
        )
    };
    if pinned == 0 {
        return;
    }
    if !own_process() {
        return;
    }
    crate::bwapi::start_log();
    let Some(status) = create_status() else {
        return;
    };
    status.install_thread_id.store(unsafe { GetCurrentThreadId() }, Relaxed);
    status.last_game_frame.store(u32::MAX, Relaxed);
    let result = install_frame_hook(status, window, module);
    if let Err(code) = result {
        status.failure.store(code, Relaxed);
    }
    status.features.fetch_or(crate::features(), Release);
    status.hook_state.store(if result.is_ok() { hook_state::INSTALLED } else { hook_state::FAILED }, Release);
}

fn install_frame_hook(status: &'static StatusBlock, window: HWND, module: isize) -> Result<(), u32> {
    let Ok(memory) = InProcessMemory::attach() else {
        return Err(failure::MEMORY);
    };
    let Ok(layout) = bwrapi_engine::detect_layout(&memory) else {
        return Err(failure::BUILD);
    };
    let message = register_message("bwrapi_game_frame");
    if message == 0 {
        return Err(failure::MESSAGE);
    }
    let (mouse_message, key_message) =
        (register_message(bwrapi_protocol::input::MOUSE_MESSAGE), register_message(bwrapi_protocol::input::KEY_MESSAGE));
    if mouse_message == 0 || key_message == 0 {
        return Err(failure::MESSAGE);
    }
    let Some(timer) = create_timer() else {
        return Err(failure::TIMER);
    };
    let (Some(commands), Some(requests), Some(publisher)) = (commands::create_commands(), mailbox::create(), Publisher::create()) else {
        return Err(failure::SHARED);
    };
    let Ok(engine) = Engine::in_process() else {
        return Err(failure::ENGINE);
    };
    let game: &'static Game = Box::leak(Box::new(Game {
        status,
        commands,
        requests,
        publisher,
        engine: Mutex::new(engine),
        memory,
        layout,
        window: AtomicIsize::new(window),
        message,
        mouse_message,
        key_message,
        timer,
        posted: AtomicBool::new(false),
        republish: AtomicBool::new(false),
        paused_pass_at: AtomicU64::new(0),
        step_reached_at: AtomicU64::new(0),
        step_gone_after: AtomicU64::new(STEP_GONE_MS * qpc_ms()),
        qpc_ms: qpc_ms(),
        turns_seen: AtomicU32::new(u32::MAX),
        turn_qpc: AtomicU64::new(0),
        matches: AtomicU32::new(0),
        last_root: AtomicUsize::new(0),
        passes: AtomicU32::new(0),
        loop_stopped_before: AtomicU32::new(u32::MAX),
        drain_root: AtomicUsize::new(0),
        left: AtomicBool::new(false),
        chat: Mutex::new(chat::ChatWatch::default()),
    }));
    // The window procedure passes every message on while `GAME` is null, so it takes the game only once `ORIGINAL` stands.
    let original = unsafe { set_window_procedure(window, GWLP_WNDPROC, window_procedure as *const () as _) };
    if original == 0 {
        return Err(failure::WINDOW);
    }
    ORIGINAL.store(original as isize, Release);
    GAME.store(game as *const Game as *mut Game, Release);
    // Without this hook the window procedure still takes this module's messages, from the loops that dispatch them.
    unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(getmessage), module, GetCurrentThreadId()) };
    crate::codehook::install(game.memory.main_module().base_address, game.layout);
    crate::transport::install(game.memory.main_module().base_address, game.layout);
    crate::sound::install(game.memory.main_module().base_address, game.layout);
    crate::tunnel::install(status);
    crate::panel_pages::install();
    slots::sync(&game.memory, game.layout, &slots::TABLE);
    std::thread::spawn(move || game.watch());
    std::thread::spawn(crate::draw::load_fonts);
    crate::outside::start();
    crate::signals::start();
    Ok(())
}

/// Whether this copy of the DLL is the one in the process that owns the objects named after it: another copy loaded from
/// another file leaves them, and the status block, to the first. Only copies in this process open the event, so it goes
/// with the process; a session may still hold the status block of an exited process whose id this one got.
fn own_process() -> bool {
    bwrapi_protocol::mapping::create_new_event(&owner_name(unsafe { GetCurrentProcessId() })) != 0
}

fn create_status() -> Option<&'static StatusBlock> {
    let view = bwrapi_protocol::mapping::create_view(&status_name(unsafe { GetCurrentProcessId() }), size_of::<StatusBlock>())?;
    let block = unsafe { &*view.view.Value.cast::<StatusBlock>() };
    std::mem::forget(view);
    block.version.store(bwrapi_protocol::status::STATUS_VERSION, Release);
    Some(block)
}

fn create_timer() -> Option<HANDLE> {
    [CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, 0].into_iter().find_map(|flags| {
        let timer = unsafe { CreateWaitableTimerExW(null(), null(), flags, TIMER_ALL_ACCESS) };
        (timer != 0).then_some(timer)
    })
}

/// Takes this module's own messages (the frame message and the posted keys and mouse actions) as the game thread removes
/// them from its queue, whichever loop removes them and whether or not it dispatches them: the message becomes `WM_NULL`.
///
/// # Safety
/// Called only by the Windows hook machinery: `lparam` points to a valid `MSG` when `code` is `HC_ACTION`.
unsafe extern "system" fn getmessage(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam & PM_REMOVE as usize != 0 && lparam != 0 {
        let queued = &mut *(lparam as *mut MSG);
        if take_own(queued.hwnd, queued.message, queued.wParam, queued.lParam) {
            queued.message = WM_NULL;
        }
    }
    CallNextHookEx(0, code, wparam, lparam)
}

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if take_own(window, message, wparam, lparam) {
        return 0;
    }
    let taken = panic::catch_unwind(AssertUnwindSafe(|| {
        let kept = crate::input::take(window, message, wparam, lparam);
        if (WM_MOUSEMOVE..=WM_MOUSEHWHEEL).contains(&message) {
            crate::mouse::player_input(message, kept);
        }
        kept
    }));
    if taken.unwrap_or(false) {
        return 0;
    }
    let original: WNDPROC = std::mem::transmute(ORIGINAL.load(Acquire));
    CallWindowProcW(original, window, message, wparam, lparam)
}

/// Runs one of this module's own messages; false for another message.
unsafe fn take_own(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    let game = GAME.load(Acquire);
    if game.is_null() {
        return false;
    }
    let game = &*game;
    if message == game.message {
        game.frame_message(window, wparam);
        return true;
    }
    if message != game.key_message && message != game.mouse_message {
        return false;
    }
    use crate::keyboard::Posted;
    let posted = if message == game.key_message { Posted::Key(wparam, lparam) } else { Posted::Mouse(wparam, lparam) };
    let _ = panic::catch_unwind(AssertUnwindSafe(|| crate::keyboard::run(window, game.key_message, posted)));
    true
}

/// A procedure another module put on the window ahead of the game's own does not see a message sent here.
pub(crate) unsafe fn game_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some((memory, layout)) = game_state() else { return 0 };
    layout.window_procedure.at(memory.main_module().base_address)(window as usize, message, wparam, lparam)
}

/// A pass from the game's own loop, for a frame no pass took yet. A paused game comes through its step as fast as its
/// loop turns without advancing a frame, so its steps pass once per frame time of the game's speed.
pub(crate) fn frame_step() {
    let game = GAME.load(Acquire);
    if game.is_null() || callback::running() {
        return;
    }
    let game = unsafe { &*game };
    game.step_reached_at.store(qpc(), Relaxed);
    let _reads = unsafe { bwrapi_memory::GameThreadReads::enter() };
    let frame_ms = commands::frame_delay(&game.memory, game.layout).map(u64::from);
    game.step_gone_after.store(STEP_GONE_MS.max(2 * frame_ms.unwrap_or(0)) * game.qpc_ms, Relaxed);
    if game.game_frame().unwrap_or(u32::MAX) == game.status.last_game_frame.load(Acquire) {
        if !game.paused() {
            return;
        }
        let (now, due) = (qpc(), game.paused_pass_at.load(Relaxed));
        let delay = frame_ms.unwrap_or(LOOP_EVERY_MS) * game.qpc_ms;
        // The passes keep to one beat, so a paused match whose own steps come round at that beat loses none to jitter.
        if now + delay / 4 < due {
            return;
        }
        game.paused_pass_at.store(if now > due + delay { now + delay } else { due + delay }, Relaxed);
    }
    let _ = panic::catch_unwind(AssertUnwindSafe(|| game.on_frame(true)));
    // A callback that outlasts `step_gone_after` must not make the messages waiting behind it take the next frame.
    game.step_reached_at.store(qpc(), Relaxed);
}

pub(crate) fn qpc() -> u64 {
    let mut now = 0;
    unsafe { QueryPerformanceCounter(&mut now) };
    now as u64
}

fn qpc_ms() -> u64 {
    let mut frequency = 0;
    unsafe { QueryPerformanceFrequency(&mut frequency) };
    (frequency as u64 / 1000).max(1)
}

impl Game {
    fn frame_message(&self, window: HWND, wparam: WPARAM) {
        self.posted.store(false, Release);
        if callback::running() {
            return;
        }
        let _ = panic::catch_unwind(AssertUnwindSafe(|| {
            // Between two loop steps nothing is freed under a read, so these reads copy directly.
            let (current, dialogs_open) = {
                let _reads = unsafe { bwrapi_memory::GameThreadReads::enter() };
                local_orders::check_timer(&self.memory, self.layout);
                (stage::read(&self.memory, self.layout).ok(), self.dialogs_open())
            };
            // The menu step reads screens that are being built, so it reads through the system, which fails instead of faulting.
            // A press runs the game's dialog loop, which takes the next frame message inside it: that nested step is needed.
            self.menu_step(window, current, dialogs_open);
            let _reads = unsafe { bwrapi_memory::GameThreadReads::enter() };
            // The game pumps its messages between two steps, so a frame message would take each new frame before
            // the step that comes for it: while the steps pass, they alone take the match's frames.
            if !self.steps_pass() {
                self.on_frame(wparam == LOOP_PASS);
            }
        }));
    }

    fn watch(&self) {
        let timer = self.timer;
        let mut stepped = false;
        let ms = self.qpc_ms;
        let mut watch = Watch { last: (u32::MAX, false), paused: false, ms, loop_at: 0, republish_at: 0, prune_at: qpc() + PRUNE_EVERY_MS * ms };
        loop {
            let due = -if stepped { STEPPED_WATCH_PERIOD_100NS } else { WATCH_PERIOD_100NS };
            if unsafe { SetWaitableTimer(timer, &due, 0, None, null(), 0) } == 0 {
                return;
            }
            unsafe { WaitForSingleObject(timer, INFINITE) };
            let Some(window) = self.bound_window() else { continue };
            match panic::catch_unwind(AssertUnwindSafe(|| self.watch_tick(&mut watch, window))) {
                Ok(steps_pass) => stepped = steps_pass,
                Err(_) => self.status.failure.store(failure::WATCH, Relaxed),
            }
        }
    }

    /// The game window: the one this module is on while it stands, else the game thread's window that took its place, which
    /// this module's procedure goes on. A frame message posted to a destroyed window went with it.
    fn bound_window(&self) -> Option<HWND> {
        let window = self.window.load(Acquire);
        if unsafe { IsWindow(window) } != 0 {
            return Some(window);
        }
        let found = thread_game_window(self.status.install_thread_id.load(Relaxed))?;
        let original = unsafe { set_window_procedure(found, GWLP_WNDPROC, window_procedure as *const () as _) };
        if original == 0 {
            return None;
        }
        ORIGINAL.store(original as isize, Release);
        self.window.store(found, Release);
        self.posted.store(false, Release);
        Some(found)
    }

    /// Whether the steps of a patched match pass.
    fn watch_tick(&self, watch: &mut Watch, window: HWND) -> bool {
        let now = qpc();
        let prune = now >= watch.prune_at;
        if prune {
            watch.prune_at = now + PRUNE_EVERY_MS * watch.ms;
        }
        self.publisher.watch(prune);
        self.commands.watch(prune);
        self.watch_turns();
        crate::resources::close_opened();
        lobby::watch(&self.memory, self.layout);
        automenu::copy_chosen();
        let request_due = request::due(self.requests);
        let menu_due = crate::bwapi::watch(&self.memory, self.layout) || request_due;
        let woken = WAKE.swap(false, Acquire);
        let next_pass = self.passes.load(Acquire);
        let game_frame = self.game_frame();
        if game_frame.is_none() && self.in_match() == Some(false) {
            self.loop_stopped_before.store(next_pass, Release);
        }
        let paused = self.paused();
        let frame = (game_frame.unwrap_or(u32::MAX), paused);
        let paused_match = paused && game_frame.is_some();
        let stepped = self.steps_pass();
        let mut republish = paused != watch.paused;
        watch.paused = paused;
        if now >= watch.republish_at {
            watch.republish_at = now + REPUBLISH_EVERY_MS * watch.ms;
            republish |= paused_match || !stepped && self.waiting_for_turns();
        }
        if republish {
            self.republish.store(true, Release);
        }
        let loop_due = now >= watch.loop_at && callback::has_loop() && !stepped;
        let match_due =
            !stepped && (frame != watch.last || republish || loop_due || commands::has_commands(self.commands.block) || self.publisher.pending());
        if self.posted.load(Acquire) || !(menu_due || woken || match_due) {
            return stepped;
        }
        watch.last = frame;
        if loop_due {
            // A patched game's loop passes stand in for steps that do not come: its match stands still, as a paused one does.
            let period = if paused_match || (game_frame.is_some() && crate::codehook::active()) {
                commands::frame_delay(&self.memory, self.layout).map_or(LOOP_EVERY_MS, u64::from)
            } else {
                LOOP_EVERY_MS
            };
            watch.loop_at = now + period * watch.ms;
        }
        self.posted.store(true, Release);
        if unsafe { PostMessageW(window, self.message, if loop_due { LOOP_PASS } else { 0 }, 0) } == 0 {
            self.posted.store(false, Release);
        }
        stepped
    }

    fn menu_step(&self, window: HWND, current: Option<stage::Stage>, dialogs_open: bool) {
        let in_match = current.is_some_and(|current| current.stage == stage::kind::MATCH);
        crate::bwapi::menu_step(&self.memory, self.layout, window, dialogs_open);
        request::step(self.requests, &self.memory, self.layout, &self.engine, current);
        automenu::step(&self.memory, self.layout, window, in_match);
    }

    fn dialogs_open(&self) -> bool {
        self.memory.module_pointer(self.layout.dialogs.first_dialog, self.layout.pointer_bytes).is_some_and(|first| first != 0)
    }

    fn watch_turns(&self) {
        let Ok(turns) = self.memory.module_u32(self.layout.scalars.turn_send_count_offset) else {
            return;
        };
        if turns != self.turns_seen.load(Relaxed) {
            self.turn_qpc.store(qpc(), Relaxed);
            self.turns_seen.store(turns, Release);
        }
    }

    /// The count is read here too: a turn just sent may be newer than the watcher's last poll.
    fn turn_watch(&self) -> Option<(u32, u64)> {
        self.watch_turns();
        let turns = self.turns_seen.load(Acquire);
        (turns != u32::MAX).then(|| (turns, self.turn_qpc.load(Relaxed)))
    }

    fn watch_chat(&self, frame: u32) {
        lock(&self.chat).poll(&self.memory, self.layout, (frame != u32::MAX).then_some(frame));
    }

    fn track_match(&self, pass: u32, root: Option<usize>, frame: u32, previous: u32) -> bool {
        let Some(root) = root.filter(|_| frame != u32::MAX) else {
            return false;
        };
        let last = self.last_root.swap(root, Relaxed);
        let stopped = self.loop_stopped_before.swap(u32::MAX, AcqRel) == pass;
        if previous != u32::MAX && bwrapi_engine::match_goes_on(previous, frame, self.in_replay()) && root == last && !stopped {
            return false;
        }
        let serial = self.matches.fetch_add(1, AcqRel).wrapping_add(1);
        self.commands.block.match_serial.store(serial, Release);
        self.turns_seen.store(u32::MAX, Release);
        *lock(&self.chat) = chat::ChatWatch::default();
        local_orders::release();
        scenario::read_for_match(&self.memory, self.layout);
        scenario::read_units_for_match(&self.engine, serial);
        lobby::match_started();
        true
    }

    fn match_serial(&self) -> u32 {
        self.matches.load(Acquire)
    }

    /// While the match loop comes through its step (a patched game's every step, an unpatched game's every step that
    /// advances a frame), each step passes on its own (`frame_step`): the loop callbacks run on those alone, as BWAPI's
    /// do on the game's steps. A loop that turns back before the step, as one that waits for a player's turn does,
    /// passes none, and the watcher's passes stand in once `step_gone_after` went by. A paused unpatched game steps no
    /// frame, so its steps do not count at all.
    fn steps_pass(&self) -> bool {
        qpc().saturating_sub(self.step_reached_at.load(Relaxed)) < self.step_gone_after.load(Relaxed)
            && self.in_match() == Some(true)
            && (crate::codehook::active() || !self.paused())
    }

    /// `loop_pass`: a pass that steps no frame runs the loop callbacks.
    fn on_frame(&self, loop_pass: bool) {
        let _pass = bwrapi_engine::begin_pass();
        let pass = self.passes.fetch_add(1, AcqRel);
        let status = self.status;
        local_orders::review(&self.memory, self.layout);
        slots::sync(&self.memory, self.layout, &slots::TABLE);
        let root = self.match_root();
        if root.is_none() {
            local_orders::release();
        }
        let frame = root.and_then(|root| self.frame_at(root)).unwrap_or(u32::MAX);
        // A root or frame the game does not give for a moment is no match change.
        let unread = frame == u32::MAX && self.in_match() == Some(true);
        let previous = if unread { status.last_game_frame.load(Acquire) } else { status.last_game_frame.swap(frame, AcqRel) };
        let started = self.track_match(pass, root, frame, previous);
        if root.is_none() || started {
            self.left.store(false, Relaxed);
        }
        let in_match = root.filter(|_| frame != u32::MAX);
        crate::world_share::apply(&self.memory, self.layout, in_match.is_some());
        if !unread {
            crate::bwapi::on_frame(&self.engine, &self.memory, self.layout, in_match, started, self.in_replay(), self.match_serial());
        }
        crate::resources::watch(self.memory.main_module().base_address, self.layout, root, started);
        crate::resources::follow_frame(in_match.map(|_| frame), started);
        self.watch_chat(frame);
        if frame == u32::MAX || frame == previous {
            if !unread {
                crate::events::idle_step(in_match.is_some(), || self.paused());
                self.drain_root.store(in_match.unwrap_or(0), Relaxed);
                if loop_pass {
                    callback::invoke_loop();
                }
            }
            let republish = self.republish.swap(false, AcqRel);
            if frame == u32::MAX {
                if !unread {
                    self.publisher.publish_menu();
                }
            } else if republish || self.publisher.pending() {
                self.read_and_publish();
            }
            // Commands that came for this match wait in their lanes for a boundary that reads it.
            if !unread {
                self.drain_commands(in_match);
            }
            return;
        }
        self.drain_root.store(in_match.unwrap_or(0), Relaxed);
        crate::events::frame_step(&self.engine, self.match_serial(), started);
        callback::invoke();
        self.read_and_publish();
        self.drain_commands(in_match);
    }

    fn read_and_publish(&self) {
        let publisher = &self.publisher;
        let mut engine = lock(&self.engine);
        let Some((wanted, change)) = publisher.readers() else {
            engine.subscribe(0);
            return;
        };
        engine.subscribe(wanted);
        engine.set_match_serial(Some(self.match_serial()));
        crate::give_read_inputs(&mut engine);
        let frame = match engine.acquire() {
            Ok(frame) => frame,
            Err(bwrapi_engine::Error::NotInGame) => {
                publisher.publish(None, wanted, change);
                return;
            }
            // Readers keep the last published frame: an unread moment is no end of the match.
            Err(_) => return,
        };
        publisher.publish(Some(&frame), wanted, change);
    }

    fn drain_commands(&self, root: Option<usize>) {
        let block = self.commands.block;
        let serial = self.match_serial();
        let mut records = Vec::new();
        self.commands.drain(&mut records);
        // Leaving ends the match inside the game's call, so it runs last: the boundary's other commands still have their match.
        records.sort_by_key(|record| (record.kind == bwrapi_engine::command::game_command_kind::LEAVE, record.id));
        let mut boundary = None;
        let mut reread_hud_apm = false;
        for record in records {
            let runs = root.is_some() && !self.left.load(Relaxed) && commands::runs_in(&record, serial)
                || record.kind == bwrapi_engine::command::game_command_kind::SET_MAP;
            let ended = if runs {
                let boundary = boundary.get_or_insert_with(|| commands::Boundary::new(bwrapi_engine::match_basis(&self.memory, self.layout)));
                unsafe { commands::execute(&self.memory, self.layout, boundary, &record) }
            } else {
                Err(bwrapi_engine::command::Refusal::OtherMatch)
            };
            if record.kind == bwrapi_engine::command::game_command_kind::LEAVE && ended.is_ok() {
                self.left.store(true, Relaxed);
            }
            if record.kind == bwrapi_engine::command::game_command_kind::SET_DAT && ended.is_ok() {
                let table = 1u64 << record.type_id;
                lock(&self.engine).reread(table);
                self.publisher.rewrite_match(table);
            }
            if record.kind == bwrapi_engine::command::game_command_kind::SET_HUD_APM && ended.is_ok() {
                reread_hud_apm = true;
            }
            commands::publish_result(block, record.id, ended, record.game_frame);
        }
        if reread_hud_apm {
            let tables = bwrapi_engine::tables::source::PLAYERS | bwrapi_engine::tables::source::SLOT_PLAYERS;
            lock(&self.engine).reread(tables);
            self.publisher.rewrite_match(tables);
        }
        if boundary.is_some() {
            bwrapi_engine::forget_pass_read();
        }
        local_orders::trust(&self.memory, self.layout);
        local_orders::check_timer(&self.memory, self.layout);
    }

    /// The game's own pause test reads the flag as a dword and treats every nonzero value as paused.
    fn paused(&self) -> bool {
        self.memory.module_u32(self.layout.scalars.session_paused_offset).is_ok_and(|raw| raw != 0)
            || bwrapi_engine::replay_paused(&self.memory, self.layout)
    }

    fn game_frame(&self) -> Option<u32> {
        self.frame_at(self.match_root()?)
    }

    fn frame_at(&self, root: usize) -> Option<u32> {
        self.memory.u32_at(self.layout.frame_address(root)?).ok()
    }

    fn in_replay(&self) -> bool {
        commands::in_replay(&self.memory, self.layout)
    }

    fn in_match(&self) -> Option<bool> {
        self.layout.in_match(|rva| self.memory.module_u32(rva).ok(), |rva| self.memory.module_u8(rva).ok())
    }

    fn match_root(&self) -> Option<usize> {
        if !self.in_match()? {
            return None;
        }
        self.layout.root(|rva, buffer| self.memory.read_module(rva, buffer).is_ok())
    }

    /// The game's own network or the relay holds the match up: no step comes, so the watcher republishes what changes
    /// meanwhile, the relay's link among it.
    fn waiting_for_turns(&self) -> bool {
        let players = &self.layout.players;
        crate::transport::waiting()
            || commands::in_network_match(&self.memory, self.layout)
                && (0..bwrapi_layout::bwgame::BWGAME_PLAYER_COUNT)
                    .any(|net| self.memory.module_u32(players.net_player_flags + net * 4).is_ok_and(bwrapi_engine::decode::scalars::waits_for))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_looker_waits_while_the_main_thread_runs() {
        let main = unsafe { OpenThread(SYNCHRONIZATION_SYNCHRONIZE, 0, GetCurrentThreadId()) };
        assert!(main != 0);
        assert!(awaiting(main, Instant::now()));
        unsafe { CloseHandle(main) };
    }

    #[test]
    fn the_looker_stops_once_the_main_thread_is_gone() {
        let (send, receive) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let handle = unsafe { OpenThread(SYNCHRONIZATION_SYNCHRONIZE, 0, GetCurrentThreadId()) };
            send.send(handle).unwrap();
            std::thread::sleep(Duration::from_millis(200));
        });
        let main = receive.recv().unwrap();
        assert!(main != 0);
        assert!(awaiting(main, Instant::now()));
        worker.join().unwrap();
        assert!(!awaiting(main, Instant::now()));
        unsafe { CloseHandle(main) };
    }

    #[test]
    fn the_looker_gives_up_after_its_limit_and_waits_without_a_handle() {
        assert!(!awaiting(0, Instant::now() - WINDOW_WAIT));
        assert!(awaiting(0, Instant::now()));
    }
}
