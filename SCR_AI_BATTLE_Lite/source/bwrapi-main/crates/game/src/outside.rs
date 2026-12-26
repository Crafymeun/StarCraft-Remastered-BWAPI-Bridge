//! The in-game DLL's side of the overlay: what the sessions of other processes draw. A thread takes the sessions that
//! name themselves at the overlay mailslot, makes each its place, takes its list and tables as they come and puts them
//! where the sessions of this process put theirs, under an owner of its own, so the render draws them the same way; the
//! session's end, or the end of the session's mark, which goes with its process, takes them out again.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::null;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bwrapi_protocol::draw::{image_state, DrawShape, TEXT_COLORS};
use bwrapi_protocol::mailslot::Inbox;
use bwrapi_protocol::mapping::{create_view, open_view, View};
use bwrapi_protocol::names::{overlay_mailslot_name, overlay_name, overlay_wake_name};
use bwrapi_protocol::overlay::{
    answer, composer, image_source, replies, reply, table, Announce, Capture, ChatRing, CursorCopy, FontEntry, ImageEntry, OverlayBlock, PanelEntry,
    Place, SessionNames, SharedTarget, SwapReader, Tables, TargetCopy, TargetKey, BUFFER_DATA, OVERLAY_VERSION, REPLIES_DATA,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, BOOLEAN, DUPLICATE_SAME_ACCESS, ERROR_FILE_NOT_FOUND, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Memory::{FILE_MAP_ALL_ACCESS, FILE_MAP_READ};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentProcessId, OpenEventW, OpenProcess, RegisterWaitForSingleObject, SetEvent, UnregisterWaitEx,
    WaitForSingleObject, WaitOnAddress, WakeByAddressAll, EVENT_MODIFY_STATE, INFINITE, PROCESS_DUP_HANDLE, PROCESS_SYNCHRONIZE, WT_EXECUTEONLYONCE,
};

use crate::draw::{self, Bytes, DrawError};
use crate::gpu;
use crate::queue::{self, InputQueue};
use crate::scene::{self, CursorScale};

/// The parts of a draw list the render draws, read from the bytes a session of another process handed over.
pub struct ListParts<'a> {
    pub shapes: Cow<'a, [DrawShape]>,
    pub text: &'a [u8],
    pub pixels: &'a [u8],
    pub palette: bool,
    pub sharp: bool,
    pub text_colors: [u32; TEXT_COLORS],
}

/// Reads a list buffer as the ABI's draw call reads its list, `None` for one it refuses.
pub type ListReader = for<'a> fn(&'a [u8]) -> Option<ListParts<'a>>;

static READER: OnceLock<ListReader> = OnceLock::new();

pub fn read_lists_with(reader: ListReader) {
    let _ = READER.set(reader);
}

/// The targets a session reads the rectangles of, and its mapping the render writes them to, one each in their order.
struct TargetWatch {
    owner: usize,
    generation: u32,
    view: View,
    keys: Vec<(TargetKey, u64)>,
}

struct Shared {
    block: &'static OverlayBlock,
    wake: HANDLE,
    /// The render events of the sessions that wait for screen updates, by owner; the render sets them while it holds the
    /// lock, so one taken out is set no more and may be closed.
    render_events: Mutex<Vec<(usize, HANDLE)>>,
    /// Threads of this process that wait for a render.
    waiting: AtomicU32,
    /// Sessions of other processes that read the game cursor; while none does the render copies none.
    cursor_watchers: AtomicU32,
    target_watches: Mutex<Vec<TargetWatch>>,
    watching_targets: AtomicU32,
}

// The block and the events are shared objects every thread may use.
unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

static SHARED: OnceLock<Shared> = OnceLock::new();

/// Makes the block and starts the thread that serves it; once per process. False when the system makes no block.
pub(crate) fn start() -> bool {
    if SHARED.get().is_some() {
        return true;
    }
    let pid = unsafe { GetCurrentProcessId() };
    let Some(view) = create_view(&overlay_name(pid), size_of::<OverlayBlock>()) else { return false };
    let block = unsafe { &*view.view.Value.cast::<OverlayBlock>() };
    std::mem::forget(view);
    let wake = unsafe { CreateEventW(null(), 0, 0, overlay_wake_name(pid).as_ptr()) };
    if wake == 0 {
        return false;
    }
    let Some(inbox) = Inbox::create(&overlay_mailslot_name(pid)) else { return false };
    block.screen_parts.store(u32::from(crate::scene_supported()), Relaxed);
    let shared = Shared {
        block,
        wake,
        render_events: Mutex::new(Vec::new()),
        waiting: AtomicU32::new(0),
        cursor_watchers: AtomicU32::new(0),
        target_watches: Mutex::new(Vec::new()),
        watching_targets: AtomicU32::new(0),
    };
    if SHARED.set(shared).is_err() {
        return true;
    }
    block.version.store(OVERLAY_VERSION, Release);
    std::thread::Builder::new().name("bwrapi-outside".to_owned()).spawn(move || serve(SHARED.get().expect("set above"), &inbox)).is_ok()
}

/// Wakes the thread that serves the sessions of other processes, so it hands them what came.
pub(crate) fn wake() {
    if let Some(shared) = SHARED.get() {
        unsafe { SetEvent(shared.wake) };
    }
}

fn composer_state() -> u32 {
    match gpu::state() {
        gpu::State::Ready(_) => composer::READY,
        gpu::State::Pending => composer::PENDING,
        gpu::State::Unusable => composer::UNUSABLE,
    }
}

pub(crate) fn composer_ready() -> bool {
    composer_state() == composer::READY
}

/// Counts a screen update and tells the sessions that wait for one; the render's only cost of the other processes.
pub(crate) fn rendered() {
    let Some(shared) = SHARED.get() else { return };
    shared.block.composer.store(composer_state(), Relaxed);
    let renders = shared.block.renders.fetch_add(1, Release) + 1;
    if shared.cursor_watchers.load(Relaxed) != 0 {
        if let Some(cursor) = scene::last_cursor() {
            let copy = CursorCopy {
                drawn: cursor.is_some(),
                hidden: cursor.is_some_and(|cursor| cursor.hidden),
                place: cursor.map(|cursor| cursor.place).unwrap_or_default(),
                written: renders,
            };
            shared.block.cursor.write(&copy);
        }
    }
    if shared.watching_targets.load(Relaxed) != 0 {
        if let Some(frame) = crate::anchor::frame() {
            for watch in crate::lock(&shared.target_watches).iter() {
                let slots = unsafe { std::slice::from_raw_parts(watch.view.view.Value.cast::<SharedTarget>().cast_const(), watch.keys.len()) };
                for (slot, (key, start)) in slots.iter().zip(&watch.keys) {
                    if frame.number <= *start {
                        continue;
                    }
                    let place = crate::anchor::read(&frame, key);
                    slot.write(&TargetCopy { shown: place.is_some(), key: key.tag(), place: place.unwrap_or_default(), written: renders });
                }
            }
        }
    }
    for (_, event) in crate::lock(&shared.render_events).iter() {
        unsafe { SetEvent(*event) };
    }
    if shared.waiting.load(Acquire) != 0 {
        unsafe { WakeByAddressAll(std::ptr::addr_of!(shared.block.renders).cast()) };
    }
}

/// Waits up to `timeout` for the count of screen updates to pass `seen`; the count, or `None` when it did not. `None`
/// at once in a process that serves no block.
pub(crate) fn wait_render(seen: u64, timeout: Duration) -> Option<u64> {
    let shared = SHARED.get()?;
    let renders = &shared.block.renders;
    let deadline = std::time::Instant::now() + timeout;
    shared.waiting.fetch_add(1, SeqCst);
    let result = loop {
        let now = renders.load(Acquire);
        if now > seen {
            break Some(now);
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break None;
        }
        let millis = left.as_millis().clamp(1, u128::from(u32::MAX - 1)) as u32;
        unsafe { WaitOnAddress(std::ptr::addr_of!(*renders).cast(), std::ptr::addr_of!(now).cast(), size_of::<u64>(), millis) };
    };
    shared.waiting.fetch_sub(1, SeqCst);
    result
}

pub(crate) fn renders() -> u64 {
    SHARED.get().map_or(0, |shared| shared.block.renders.load(Acquire))
}

fn serve(shared: &'static Shared, inbox: &Inbox) {
    let mut sessions: HashMap<(u64, u32), Session> = HashMap::new();
    loop {
        let pending = sessions.values().any(Session::pending);
        unsafe { WaitForSingleObject(shared.wake, if pending { 15 } else { 1000 }) };
        while let Some(message) = inbox.take() {
            let Some(announce) = Announce::of(&message) else { continue };
            if let std::collections::hash_map::Entry::Vacant(vacant) = sessions.entry((announce.owner, announce.session)) {
                if let Ok(Some(session)) = catch_unwind(AssertUnwindSafe(|| Session::open(shared, &announce))) {
                    vacant.insert(session);
                }
            }
        }
        sessions.retain(|_, session| {
            let kept = catch_unwind(AssertUnwindSafe(|| session.follow(shared))).unwrap_or(false);
            if !kept {
                let _ = catch_unwind(AssertUnwindSafe(|| session.end(shared)));
            }
            kept
        });
    }
}

/// A session that named itself, and the place the DLL made it.
struct Session {
    place: View,
    slot: Slot,
}

/// What the DLL knows of a session's holder.
enum Slot {
    Taken(Box<Remote>),
    /// A holder whose objects the DLL cannot open keeps its place, which tells it so, until it closes or ends.
    Unreachable(Holder),
    Ended,
}

impl Session {
    fn open(shared: &Shared, announce: &Announce) -> Option<Self> {
        let names = SessionNames { pid: unsafe { GetCurrentProcessId() }, holder: announce.owner as u32, session: announce.session };
        let holder = Holder::open(announce.owner, names, shared.wake)?;
        let place = create_view(&names.of(format_args!("place")), size_of::<Place>())?;
        let mut session = Self { place, slot: Slot::Ended };
        session.place().reset();
        session.slot = match Remote::attach(holder) {
            Ok(remote) => {
                session.place().answer.store(answer::TAKEN, Release);
                Slot::Taken(Box::new(remote))
            }
            Err(holder) => {
                session.place().answer.store(answer::UNREACHABLE, Release);
                Slot::Unreachable(holder)
            }
        };
        Some(session)
    }

    fn place(&self) -> &Place {
        unsafe { &*self.place.view.Value.cast::<Place>() }
    }

    fn pending(&self) -> bool {
        matches!(&self.slot, Slot::Taken(remote) if remote.pending())
    }

    /// False once the session closed or its process ended.
    fn follow(&mut self, shared: &Shared) -> bool {
        let place = unsafe { &*self.place.view.Value.cast::<Place>() };
        let holder = match &self.slot {
            Slot::Taken(remote) => &remote.holder,
            Slot::Unreachable(holder) => holder,
            Slot::Ended => return false,
        };
        if place.closed.load(Acquire) != 0 || holder.gone() {
            return false;
        }
        if let Slot::Taken(remote) = &mut self.slot {
            remote.follow(shared, place);
        }
        true
    }

    fn end(&mut self, shared: &Shared) {
        self.place().answer.store(answer::ENDED, Release);
        if let Slot::Taken(remote) = std::mem::replace(&mut self.slot, Slot::Ended) {
            remote.end(shared);
        }
    }
}

/// Pixels another process filled in a mapping of its own, which the image reads where they lie.
struct Mapped {
    view: View,
    len: usize,
}

// The mapping is not written once it was handed over.
unsafe impl Sync for Mapped {}

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.view.view.Value.cast::<u8>().add(BUFFER_DATA), self.len) }
    }
}

struct Shown {
    entry: ImageEntry,
    state: u32,
    /// This process's copy of a shared NT handle, while it may still be opened.
    handle: HANDLE,
}

impl Drop for Shown {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { CloseHandle(self.handle) };
        }
    }
}

/// The process that holds a session, and the names of its session's objects. The session lives while its mark does: the
/// holder keeps the mark open from before it names the session until it ends it or gives up waiting for its place, and the
/// system drops it with the process.
struct Holder {
    names: SessionNames,
    /// 0 when the process cannot be opened, as one that runs elevated cannot from a game that does not.
    process: HANDLE,
    /// Sets the serving thread's wake when the process ends; 0 without a process.
    exit_wait: HANDLE,
}

unsafe extern "system" fn wake_at_exit(wake: *mut c_void, _: BOOLEAN) {
    SetEvent(wake as HANDLE);
}

impl Holder {
    fn open(owner: u64, names: SessionNames, wake: HANDLE) -> Option<Self> {
        if bwrapi_protocol::owner::gone(owner) || unmarked(&names) {
            return None;
        }
        let pid = owner as u32;
        let mut process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_DUP_HANDLE, 0, pid) };
        if process == 0 {
            process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        }
        let mut exit_wait: HANDLE = 0;
        if process != 0 {
            unsafe { RegisterWaitForSingleObject(&mut exit_wait, process, Some(wake_at_exit), wake as *const c_void, INFINITE, WT_EXECUTEONLYONCE) };
        }
        Some(Self { names, process, exit_wait })
    }

    fn gone(&self) -> bool {
        unmarked(&self.names)
    }
}

/// A mark that cannot be opened for a reason other than its absence (access) counts as there.
fn unmarked(names: &SessionNames) -> bool {
    let mark = unsafe { OpenEventW(PROCESS_SYNCHRONIZE, 0, names.of(format_args!("alive")).as_ptr()) };
    if mark != 0 {
        unsafe { CloseHandle(mark) };
        return false;
    }
    unsafe { GetLastError() == ERROR_FILE_NOT_FOUND }
}

impl Drop for Holder {
    fn drop(&mut self) {
        if self.exit_wait != 0 {
            unsafe { UnregisterWaitEx(self.exit_wait, INVALID_HANDLE_VALUE) };
        }
        if self.process != 0 {
            unsafe { CloseHandle(self.process) };
        }
    }
}

/// A session of another process the DLL serves.
struct Remote {
    holder: Holder,
    /// The owner its lists, images, fonts and the rest go by in this process: the address of a box it holds.
    key: Box<u64>,
    lists: SwapReader,
    tables: SwapReader,
    queue: Arc<InputQueue>,
    queued: bool,
    /// The mapping the images' states go to, and its generation.
    replies: Option<(u32, View)>,
    render: HANDLE,
    /// The render sets `render` at each screen update.
    rendering: bool,
    applied: HashMap<u32, Vec<u8>>,
    fonts: Vec<FontEntry>,
    images: Vec<Shown>,
    /// The session reads the game cursor, one of `Shared::cursor_watchers`.
    watching: bool,
    /// The ring the session's chat lines go to while it captures chat, and its generation.
    chat: Option<(u32, View)>,
}

impl Remote {
    fn attach(holder: Holder) -> Result<Self, Holder> {
        let names = &holder.names;
        let opened = (|| {
            let ring = size_of::<bwrapi_protocol::overlay::EventRing>();
            let input = open_view(&names.of(format_args!("input")), FILE_MAP_ALL_ACCESS, ring).filter(|view| view.len >= ring)?;
            let render = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, names.of(format_args!("render")).as_ptr()) };
            (render != 0).then_some((input, render))
        })();
        let Some((input, render)) = opened else { return Err(holder) };
        Ok(Self {
            holder,
            key: Box::new(0),
            lists: SwapReader::new("list"),
            tables: SwapReader::new("tables"),
            queue: Arc::new(InputQueue::mapped(input)),
            queued: false,
            replies: None,
            render,
            rendering: false,
            applied: HashMap::new(),
            fonts: Vec::new(),
            images: Vec::new(),
            watching: false,
            chat: None,
        })
    }

    fn owner(&self) -> usize {
        std::ptr::addr_of!(*self.key) as usize
    }

    fn pending(&self) -> bool {
        self.images.iter().any(|shown| shown.state == image_state::PENDING) || self.chat.is_some() && crate::chat::waiting(self.owner())
    }

    fn follow(&mut self, shared: &Shared, place: &Place) {
        if !self.rendering && place.render_wait.load(Acquire) != 0 {
            crate::lock(&shared.render_events).push((self.owner(), self.render));
            self.rendering = true;
            // An update between the session's look and the store above set nothing.
            unsafe { SetEvent(self.render) };
        }
        let owner = self.owner();
        let names = self.holder.names;
        if let (Some(bytes), Some(reader)) = (self.lists.take(&place.lists, &names), READER.get()) {
            if let Some(list) = reader(bytes) {
                let _ = draw::set(owner, &list.shapes, list.text, list.pixels, list.palette, list.sharp, &list.text_colors);
                wake_render();
            }
        }
        if let Some(bytes) = self.tables.take(&place.tables, &names).map(<[u8]>::to_vec) {
            self.apply(shared, &bytes);
            wake_render();
        }
        self.refresh();
        self.hand_chat();
    }

    /// Applies each table that changed since the last, and clears each that is no longer there.
    fn apply(&mut self, shared: &Shared, bytes: &[u8]) {
        let owner = self.owner();
        let mut present = Vec::new();
        for (kind, body) in Tables::records(bytes) {
            present.push(kind);
            if self.applied.get(&kind).is_some_and(|applied| applied[..] == *body) {
                continue;
            }
            match kind {
                table::HIDDEN => hide(owner, Tables::hidden(body)),
                table::FILTER => match Tables::filter(body) {
                    Some(filter) => draw::filter_set(owner, filter.kind, filter.strength, &filter.params),
                    None => draw::clear_filter(owner),
                },
                table::FONTS => self.fonts(Tables::fonts(body)),
                table::REPLIES => self.replies(Tables::replies(body)),
                table::IMAGES => self.images(Tables::images(body)),
                table::CAPTURE => self.capture(Tables::capture(body)),
                table::TINTS => scene::set_tints(owner, &Tables::tints(body)),
                table::CURSOR_SCALE => scale_cursor(owner, Tables::cursor_scale(body)),
                table::WORLD_SHARE => crate::world_share::set(owner, Tables::world_share(body)),
                table::UNEXPLORED_SHADE => scene::shade_unexplored(owner, Tables::unexplored_shade(body)),
                table::CURSOR_WATCH => self.watch_cursor(shared),
                table::TARGET_WATCH => self.watch_targets(shared, Tables::target_watch(body)),
                table::PANELS => panel_html(owner, Tables::panels(body)),
                table::HIDDEN_CONTROLS => scene::set_hidden_controls(owner, &Tables::hidden_controls(body)),
                table::CHAT => self.chat(Tables::chat(body)),
                _ => {}
            }
            self.applied.insert(kind, body.to_vec());
        }
        let gone: Vec<u32> = self.applied.keys().copied().filter(|kind| !present.contains(kind)).collect();
        for kind in gone {
            self.applied.remove(&kind);
            match kind {
                table::HIDDEN => hide(owner, 0),
                table::FILTER => draw::clear_filter(owner),
                table::FONTS => self.fonts(Vec::new()),
                table::REPLIES => self.replies = None,
                table::IMAGES => self.images(Vec::new()),
                table::CAPTURE => self.capture(None),
                table::TINTS => scene::set_tints(owner, &[]),
                table::CURSOR_SCALE => scale_cursor(owner, None),
                table::WORLD_SHARE => crate::world_share::set(owner, None),
                table::UNEXPLORED_SHADE => scene::shade_unexplored(owner, None),
                table::TARGET_WATCH => self.watch_targets(shared, (0, Vec::new())),
                table::PANELS => crate::panel_pages::remove(owner),
                table::HIDDEN_CONTROLS => scene::set_hidden_controls(owner, &[]),
                table::CHAT => self.chat(0),
                _ => {}
            }
        }
    }

    /// Starts the session's chat capture into its ring of generation `generation`, anew for a new ring, or ends it for 0.
    fn chat(&mut self, generation: u32) {
        let owner = self.owner();
        if self.chat.take().is_some() {
            crate::chat::set_capture(owner, false);
        }
        if generation == 0 {
            return;
        }
        let bytes = size_of::<ChatRing>();
        self.chat = open_view(&self.holder.names.of(format_args!("chat{generation}")), FILE_MAP_ALL_ACCESS, bytes)
            .filter(|view| view.len >= bytes)
            .map(|view| (generation, view));
        if self.chat.is_some() {
            crate::chat::set_capture(owner, true);
        }
    }

    fn hand_chat(&self) {
        let Some((_, view)) = &self.chat else { return };
        let ring = unsafe { &*view.view.Value.cast::<ChatRing>() };
        crate::chat::hand(self.owner(), |line| ring.push(line));
    }

    /// Replaces the targets the session watches, and the list the render copies their rectangles by into the session's
    /// mapping of generation `generation`.
    fn watch_targets(&mut self, shared: &Shared, (generation, keys): (u32, Vec<TargetKey>)) {
        let owner = self.owner();
        let starts = crate::anchor::set_watches(owner, &keys);
        let mut watches = crate::lock(&shared.target_watches);
        let old = watches.iter().position(|watch| watch.owner == owner).map(|at| watches.remove(at));
        if !keys.is_empty() {
            let bytes = keys.len() * size_of::<SharedTarget>();
            let view = match old {
                Some(old) if old.generation == generation => Some(old.view),
                _ => open_view(&self.holder.names.of(format_args!("targets{generation}")), FILE_MAP_ALL_ACCESS, 0),
            };
            if let Some(view) = view.filter(|view| view.len >= bytes) {
                watches.push(TargetWatch { owner, generation, view, keys: keys.into_iter().zip(starts).collect() });
            }
        }
        shared.watching_targets.store(watches.len() as u32, Relaxed);
    }

    /// Takes the session's mapping of generation `generation` for the images' states, and answers there for each image.
    fn replies(&mut self, generation: u32) {
        if self.replies.as_ref().is_some_and(|(known, _)| *known == generation) {
            return;
        }
        self.replies = open_view(&self.holder.names.of(format_args!("replies{generation}")), FILE_MAP_ALL_ACCESS, 0)
            .filter(|view| view.len >= REPLIES_DATA)
            .map(|view| (generation, view));
        for shown in &self.images {
            self.answer(&shown.entry, shown.state);
        }
    }

    /// Starts the scene's watch of the cursor for the session, and the render's copy of it into the block.
    fn watch_cursor(&mut self, shared: &Shared) {
        if !self.watching {
            let _ = scene::cursor_place(self.owner());
            shared.cursor_watchers.fetch_add(1, Relaxed);
            self.watching = true;
        }
    }

    fn fonts(&mut self, fonts: Vec<FontEntry>) {
        let owner = self.owner();
        for old in self.fonts.iter().filter(|old| !fonts.iter().any(|font| font.number == old.number)) {
            let _ = crate::set_font_in_game(owner, old.number, None);
        }
        for font in fonts.iter().filter(|font| !self.fonts.contains(font)) {
            let _ = crate::set_font_in_game(owner, font.number, Some(font));
        }
        self.fonts = fonts;
    }

    fn capture(&mut self, capture: Option<Capture>) {
        match capture {
            Some(capture) => {
                self.queue.capture(capture);
                if !self.queued {
                    queue::set(self.owner(), Some(Arc::clone(&self.queue)));
                    self.queued = true;
                }
            }
            None if self.queued => {
                queue::set(self.owner(), None);
                self.queue.capture(Capture::default());
                self.queued = false;
            }
            None => {}
        }
    }

    fn answer(&self, entry: &ImageEntry, state: u32) {
        let Some((_, view)) = &self.replies else { return };
        let states = unsafe { replies(view.view.Value.cast::<u8>(), view.len) };
        if let Some(word) = states.get(entry.place as usize) {
            word.store(reply(entry.token, state), Release);
        }
    }

    fn images(&mut self, images: Vec<ImageEntry>) {
        let owner = self.owner();
        let kept: Vec<Shown> = std::mem::take(&mut self.images);
        let (same, dropped): (Vec<Shown>, Vec<Shown>) =
            kept.into_iter().partition(|shown| images.iter().any(|entry| entry.token == shown.entry.token));
        for shown in dropped.iter().filter(|shown| !images.iter().any(|entry| entry.number == shown.entry.number)) {
            draw::set_image_bytes(owner, shown.entry.number, 0, 0, None, 0);
        }
        drop(dropped);
        self.images = same;
        for entry in images {
            if self.images.iter().any(|shown| shown.entry.token == entry.token) {
                continue;
            }
            let shown = self.show(entry);
            self.answer(&shown.entry, shown.state);
            self.images.push(shown);
        }
    }

    fn show(&self, entry: ImageEntry) -> Shown {
        let owner = self.owner();
        let failed = Shown { entry, state: image_state::FAILED, handle: 0 };
        match entry.source {
            image_source::PIXELS => {
                let len = (entry.width as usize).checked_mul(entry.height as usize).and_then(|pixels| pixels.checked_mul(4));
                let Some((len, end)) = len.and_then(|len| Some((len, BUFFER_DATA.checked_add(len)?))) else { return failed };
                let name = self.holder.names.of(format_args!("image{}", entry.token));
                let Some(view) = open_view(&name, FILE_MAP_READ, end).filter(|view| view.len >= end) else { return failed };
                if unsafe { view.view.Value.cast::<u64>().read() } != len as u64 {
                    return failed;
                }
                let bytes: Bytes = Arc::new(Mapped { view, len });
                draw::set_image_bytes(owner, entry.number, entry.width as usize, entry.height as usize, Some(bytes), entry.flags);
                Shown { entry, state: draw::image_state(owner, entry.number), handle: 0 }
            }
            image_source::GAME => match draw::set_game_image(owner, entry.number, (entry.handle >> 32) as u32, entry.handle as u32, entry.flags) {
                Ok(()) => Shown { entry, state: draw::image_state(owner, entry.number), handle: 0 },
                Err(_) => failed,
            },
            image_source::SHARED => {
                let mut handle: HANDLE = 0;
                let this = unsafe { GetCurrentProcess() };
                let process = self.holder.process;
                if process == 0 || unsafe { DuplicateHandle(process, entry.handle as HANDLE, this, &mut handle, 0, 0, DUPLICATE_SAME_ACCESS) } == 0 {
                    return failed;
                }
                let mut shown = Shown { entry, state: image_state::PENDING, handle };
                shown.state = share(owner, &entry, handle);
                if shown.state != image_state::PENDING {
                    unsafe { CloseHandle(handle) };
                    shown.handle = 0;
                }
                shown
            }
            _ => failed,
        }
    }

    /// Answers anew for the images still pending: a texture made since, or a device known since for a shared one.
    fn refresh(&mut self) {
        let owner = self.owner();
        for at in 0..self.images.len() {
            if self.images[at].state != image_state::PENDING {
                continue;
            }
            let entry = self.images[at].entry;
            let state = match entry.source {
                image_source::PIXELS | image_source::GAME => draw::image_state(owner, entry.number),
                _ => share(owner, &entry, self.images[at].handle),
            };
            if state != image_state::PENDING && self.images[at].handle != 0 {
                unsafe { CloseHandle(self.images[at].handle) };
                self.images[at].handle = 0;
            }
            if state != self.images[at].state {
                self.images[at].state = state;
                self.answer(&entry, state);
            }
        }
    }

    fn end(self, shared: &Shared) {
        let owner = self.owner();
        crate::lock(&shared.render_events).retain(|(who, _)| *who != owner);
        unsafe { CloseHandle(self.render) };
        if self.queued {
            queue::set(owner, None);
        }
        if self.watching {
            shared.cursor_watchers.fetch_sub(1, Relaxed);
        }
        if self.chat.is_some() {
            crate::chat::set_capture(owner, false);
        }
        {
            let mut watches = crate::lock(&shared.target_watches);
            watches.retain(|watch| watch.owner != owner);
            shared.watching_targets.store(watches.len() as u32, Relaxed);
        }
        draw::remove(owner);
        draw::remove_images(owner);
        draw::remove_fonts(owner);
        draw::unhide_ui(owner);
        scene::forget(owner);
        crate::anchor::forget(owner);
        crate::world_share::set(owner, None);
        draw::clear_filter(owner);
        crate::panel_pages::remove(owner);
    }
}

fn panel_html(owner: usize, panels: Vec<PanelEntry>) {
    let entries: Vec<(String, Vec<u8>)> = panels.into_iter().map(|entry| (entry.panel, entry.html)).collect();
    crate::panel_pages::replace(owner, &entries);
}

fn share(owner: usize, entry: &ImageEntry, handle: HANDLE) -> u32 {
    match draw::share_image(owner, entry.number, handle, entry.flags) {
        Ok(()) => image_state::READY,
        Err(DrawError::NoDevice) => image_state::PENDING,
        Err(_) => image_state::FAILED,
    }
}

/// The world and the whole HUD go by the draw module, the parts past them by the scene's queue pass.
fn hide(owner: usize, parts: u32) {
    use bwrapi_protocol::scene::{HUD, WORLD};
    draw::ui_hide(owner, parts & (WORLD | HUD));
    scene::hide(owner, parts & !(WORLD | HUD));
}

fn scale_cursor(owner: usize, scale: Option<(f32, [f32; 2])>) {
    scene::scale_cursor(owner, scale.map(|(scale, anchor)| CursorScale { scale, anchor }));
}

fn wake_render() {
    if !draw::hooked() {
        crate::hook::wake();
    }
}

#[cfg(test)]
mod tests;
