//! Public C ABI 1.0 over the engine; `bwrapi.dll` is also the DLL injected into the game, so an in-game
//! module reaches one copy of the frame hook and shared blocks through this ABI.
//! A session is used by one thread at a time. A frame stays valid until `bwr_release`, which any thread may call.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, CString};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};

use bwrapi_engine::{Engine, Error};

macro_rules! named {
    ($table:expr, $name:literal) => {{
        let mut index = 0;
        loop {
            assert!(index < $table.entries.len(), concat!("no entry ", $name));
            if $crate::same_name($table.entries[index].0, $name) {
                break $table.entries[index].1;
            }
            index += 1;
        }
    }};
}

/// Makes `$last`, the last field `$type` had in ABI 1.0, the end of the bytes every caller has. In ABI 1.0 that end is
/// the struct's size on every target: a struct with bytes after its last field would let a later field fall into them.
macro_rules! extensible {
    ($type:ident, $last:ident) => {
        unsafe impl $crate::Extensible for $type {
            const MIN_SIZE: usize = {
                const ZERO: $type = unsafe { std::mem::zeroed() };
                std::mem::offset_of!($type, $last) + std::mem::size_of_val(&ZERO.$last)
            };
        }
        const _: () = assert!(
            <$type as $crate::Extensible>::MIN_SIZE == std::mem::size_of::<$type>(),
            concat!(stringify!($type), " ends at its last field of ABI 1.0")
        );
    };
}

#[macro_use]
mod abi;
mod callbacks;
mod chat;
mod command;
mod config;
mod draw;
mod font;
mod frame;
pub mod generate;
mod image;
mod input;
mod lobby;
mod platform;
mod screen;
mod session;
mod shape;
mod signals;
mod submit;
mod target;
#[rustfmt::skip]
mod type_numbers;

pub use callbacks::*;
pub use chat::*;
pub use command::{BwrCommand, BwrResult};
pub use config::*;
pub use draw::*;
pub use font::*;
pub use frame::*;
pub use image::*;
pub use input::*;
pub use lobby::*;
pub use screen::*;
pub use session::*;
pub use shape::*;
pub use signals::*;
pub use submit::*;
pub use target::*;

pub const ABI_MAJOR: u32 = 1;
pub const ABI_MINOR: u32 = 0;

abi_enum! {
    /// What a call returns; every status other than `BWR_OK` comes with a message of that call in `bwr_last_error`.
    /// Each status names what the caller does next: wait for a match (`NOT_IN_GAME`), call again (`TIMEOUT`, `BUSY`),
    /// stop (`GONE`), fix the call (`INVALID`), close the other game or start beside it (`OTHER_GAME`), take another way (`UNSUPPORTED`, `UNSUPPORTED_BUILD`, `INSTALL_FAILED`),
    /// wait for or load the in-game DLL (`NO_DLL`), or read the message (`FAILED`).
    #[repr(u32)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum BwrStatus {
        /// Success.
        Ok = 0,
        /// No match is running.
        NotInGame = 1,
        /// Nothing came in the time given; call again, the match did not change.
        ///
        /// `bwr_step` saw no newer game frame before its timeout. `bwr_acquire` could not read a running
        /// match just now, or waited and the game published nothing since the subscription, or the frame
        /// it is publishing did not finish. `bwr_result_wait` and `bwr_panel_next` saw nothing end or
        /// arrive in their time.
        ///
        /// A subscribed source the published frame does not carry is no timeout: the call returns
        /// `BWR_OK` with that table NULL.
        Timeout = 2,
        /// The game process exited, or no process has the id `bwr_open` or `bwr_inject` was given. Calling again does not help, and no call on this session reaches the game again. Only a call that reaches the game returns it: `bwr_subscribe`, `bwr_close` and `bwr_release` touch no game memory and still succeed, and `bwr_acquire_last` still hands out the last frame of a match that ended before the exit, which the session kept.
        Gone = 3,
        /// A bad argument, wrong from the call alone: a NULL pointer, a `size` below the struct of ABI 1.0, a value
        /// outside its range, a value no constant of the field names, a bit no constant sets, a `reserved` field other than 0, an id that was never issued, a wait on the game thread, or a call that runs on the game thread only made on another.
        Invalid = 4,
        /// The game build has no layout in this `bwrapi.dll`.
        UnsupportedBuild = 5,
        /// The game runs no in-game DLL yet, so nothing executes commands or requests; or its in-game DLL is of another
        /// build than this program (the shared memory has another shape), which the message says. A program waits for
        /// `BWR_CAP_COMMANDS` in `bwr_capabilities`, or loads the DLL with `bwr_inject`.
        NoDll = 6,
        /// Another thread is inside a call on the same session. Call again later.
        Busy = 7,
        /// This session, game or system cannot do it, and calling again does not change that: a call that needs a
        /// `bwr_open_self` session in a process that runs the frame hook, a field value that only some modes take, a
        /// known value that this call never sets, an option the game offers no way to set, a 64-bit game opened from a
        /// 32-bit process, or a system other than Windows.
        Unsupported = 8,
        /// The in-game DLL is in the game and could not install its frame hook;
        /// the message says why. Nothing in that game takes commands or requests. The calls that need no hook keep their
        /// results: `bwr_stage` and `bwr_key` return `BWR_OK`, and a game that publishes no frames gives `bwr_step` a
        /// timeout and `bwr_acquire` no frame.
        InstallFailed = 9,
        /// The call was tried and failed for a reason outside the caller, which the message names: an error of the
        /// system, game memory that cannot be read, a window or web panel the game does not show (yet) or a connection
        /// to one the session does not have, a menu screen that closed or has no such control, or an internal error of
        /// `bwrapi.dll`. Calling again may work once that changes.
        Failed = 10,
        /// `bwr_start` found another StarCraft running, and a game started beside it ends at once because the games hold one
        /// single-instance event: close that game, or start with `BWR_START_FLAG_OTHER_INSTANCES`. No game was started.
        OtherGame = 11,
    }
}

pub struct BwrSession {
    engine: Engine,
    error: CString,
    #[cfg(windows)]
    link: platform::Link,
    is_self: bool,
    /// A chat line `bwr_chat_next` took from the game but could not hand out whole.
    chat: Option<(u32, u32, Vec<u8>)>,
    /// The text the rows of the last `bwr_menu_read` point into.
    pub(crate) menu_text: Vec<u8>,
    /// The family names the rows of the last `bwr_game_font_read` point into.
    face_text: Vec<u8>,
    /// The thread that is inside a call on the session, 0 when none is: a call from another thread is refused.
    caller: AtomicUsize,
}

impl BwrSession {
    pub(crate) fn new(engine: Engine) -> Self {
        Self {
            engine,
            error: CString::default(),
            #[cfg(windows)]
            link: platform::Link::default(),
            is_self: false,
            chat: None,
            menu_text: Vec::new(),
            face_text: Vec::new(),
            caller: AtomicUsize::new(0),
        }
    }
}

thread_local! {
    static OPEN_ERROR: RefCell<CString> = RefCell::new(CString::default());
    /// The session this thread's last call was refused on; its message is in `OPEN_ERROR` whoever holds the session now.
    static REFUSED_ON: Cell<usize> = const { Cell::new(0) };
}

fn message(text: impl ToString) -> CString {
    CString::new(text.to_string().replace('\0', " ")).unwrap_or_default()
}

fn invalid(session: &mut BwrSession, reason: &str) -> BwrStatus {
    fail(session, BwrStatus::Invalid, reason)
}

fn fail(session: &mut BwrSession, status: BwrStatus, reason: impl ToString) -> BwrStatus {
    session.error = message(reason);
    status
}

/// A call on a game's process that exited fails the same way, whatever it asks.
fn require_running(session: &mut BwrSession) -> Result<(), BwrStatus> {
    if session.engine.is_alive() {
        Ok(())
    } else {
        Err(fail(session, BwrStatus::Gone, "the game process exited"))
    }
}

/// The calls that act on the game process itself through its frame hook.
fn require_self(session: &mut BwrSession) -> Result<(), BwrStatus> {
    if session.is_self {
        Ok(())
    } else {
        Err(fail(session, BwrStatus::Unsupported, "this call needs a bwr_open_self session inside a game that runs the frame hook"))
    }
}

pub(crate) const fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut index = 0;
    while index < a.len() {
        if a[index] != b[index] {
            return false;
        }
        index += 1;
    }
    true
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    let text = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str)).unwrap_or("unknown panic");
    format!("internal error of bwrapi.dll, not a bad argument: {text}")
}

fn status_text(status: BwrStatus) -> &'static str {
    match status {
        BwrStatus::Ok => "",
        BwrStatus::NotInGame => "no match is running",
        BwrStatus::Timeout => "nothing came in the time given",
        BwrStatus::Gone => "the game process exited",
        BwrStatus::Invalid => "a bad argument",
        BwrStatus::UnsupportedBuild => "the game build has no layout in this bwrapi.dll",
        BwrStatus::NoDll => "the game runs no in-game DLL",
        BwrStatus::Busy => "another thread is inside a call on the session",
        BwrStatus::Unsupported => "this session or game cannot do that",
        BwrStatus::InstallFailed => "the in-game DLL could not install its frame hook",
        BwrStatus::Failed => "the call failed",
        BwrStatus::OtherGame => "another StarCraft is already running",
    }
}

fn finish(error: &mut CString, status: BwrStatus) -> BwrStatus {
    if status != BwrStatus::Ok && error.as_bytes().is_empty() {
        *error = message(status_text(status));
    }
    status
}

fn global_failure(status: BwrStatus, text: impl ToString) -> BwrStatus {
    OPEN_ERROR.with(|error| *error.borrow_mut() = message(text));
    status
}

/// A panic fails the call instead of unwinding across the C boundary.
fn guarded_global(call: impl FnOnce() -> BwrStatus) -> BwrStatus {
    REFUSED_ON.with(|refused| refused.set(0));
    OPEN_ERROR.with(|error| *error.borrow_mut() = CString::default());
    let status = match std::panic::catch_unwind(AssertUnwindSafe(call)) {
        Ok(status) => status,
        Err(payload) => global_failure(BwrStatus::Failed, panic_text(payload.as_ref())),
    };
    OPEN_ERROR.with(|error| finish(&mut error.borrow_mut(), status))
}

/// A panic fails the call instead of unwinding across the C boundary.
///
/// # Safety
/// `session` is NULL or from `bwr_open`/`bwr_open_self`.
unsafe fn guarded(session: *mut BwrSession, call: impl FnOnce(&mut BwrSession) -> BwrStatus) -> BwrStatus {
    if session.is_null() {
        return guarded_global(|| global_failure(BwrStatus::Invalid, "session is NULL"));
    }
    let me = thread_token();
    let caller = &(*session).caller;
    let outermost = match caller.compare_exchange(0, me, Ordering::Acquire, Ordering::Relaxed) {
        Ok(_) => true,
        Err(holder) if holder == me => false,
        Err(_) => {
            let status = guarded_global(|| {
                global_failure(BwrStatus::Busy, "another thread is inside a call on this session: a session is used by one thread at a time")
            });
            REFUSED_ON.with(|refused| refused.set(session as usize));
            return status;
        }
    };
    REFUSED_ON.with(|refused| refused.set(0));
    let status = guarded_entered(&mut *session, call);
    if outermost {
        caller.store(0, Ordering::Release);
    }
    status
}

/// A token that differs between the threads that are alive at once.
fn thread_token() -> usize {
    thread_local!(static TOKEN: u8 = const { 0 });
    TOKEN.with(|token| std::ptr::from_ref(token) as usize)
}

fn guarded_entered(session: &mut BwrSession, call: impl FnOnce(&mut BwrSession) -> BwrStatus) -> BwrStatus {
    if !session.error.as_bytes().is_empty() {
        session.error = CString::default();
    }
    let status = match std::panic::catch_unwind(AssertUnwindSafe(|| call(session))) {
        Ok(status) => status,
        Err(payload) => fail(session, BwrStatus::Failed, panic_text(payload.as_ref())),
    };
    finish(&mut session.error, status)
}

/// A struct of this ABI that grows only at its end, so the caller's size of it tells which fields it has: its own
/// `size` field when it is passed alone, the element size given with an array of it. `MIN_SIZE` ends at its last
/// field of ABI 1.0, which every caller has; [`extensible!`] sets it and it stays when fields are added.
///
/// # Safety
/// The struct is `repr(C)` and every field is valid all zero; [`read_sized`] and [`write_sized`] also need a `u32`
/// `size` as its first field.
pub(crate) unsafe trait Extensible: Sized {
    const MIN_SIZE: usize;
}

/// # Safety
/// `input` is valid for `size` bytes of reads.
pub(crate) unsafe fn read_prefix<T: Extensible>(input: *const u8, size: usize) -> Option<T> {
    if size < T::MIN_SIZE {
        return None;
    }
    let mut value = std::mem::zeroed::<T>();
    std::ptr::copy_nonoverlapping(input, (&mut value as *mut T).cast::<u8>(), size.min(std::mem::size_of::<T>()));
    Some(value)
}

/// Writes `value` as an element of `size` bytes: what the caller's element has of it, and zero past the DLL's own.
///
/// # Safety
/// `out` is valid for `size` bytes of writes, and `size` is at least `T::MIN_SIZE`.
pub(crate) unsafe fn write_prefix<T: Extensible>(out: *mut u8, size: usize, value: &T) {
    let own = std::mem::size_of::<T>();
    std::ptr::copy_nonoverlapping((value as *const T).cast::<u8>(), out, size.min(own));
    if size > own {
        std::ptr::write_bytes(out.add(own), 0, size - own);
    }
}

/// # Safety
/// `input` is valid for the reads its own `size` names.
pub(crate) unsafe fn read_sized<T: Extensible>(input: *const T) -> Option<T> {
    read_prefix(input.cast(), input.cast::<u32>().read_unaligned() as usize)
}

/// # Safety
/// `out` is valid for the writes its own `size` names.
pub(crate) unsafe fn write_sized<T: Extensible>(out: *mut T, mut value: T) -> bool {
    let size = out.cast::<u32>().read_unaligned() as usize;
    if size < T::MIN_SIZE {
        return false;
    }
    let written = size.min(std::mem::size_of::<T>());
    (&mut value as *mut T).cast::<u32>().write(written as u32);
    std::ptr::copy_nonoverlapping((&value as *const T).cast::<u8>(), out.cast::<u8>(), written);
    true
}

fn status(error: &Error) -> BwrStatus {
    match error {
        Error::NotInGame => BwrStatus::NotInGame,
        Error::Timeout | Error::Unread => BwrStatus::Timeout,
        Error::Gone => BwrStatus::Gone,
        Error::Memory(_) => BwrStatus::Failed,
        Error::UnsupportedBuild { .. } => BwrStatus::UnsupportedBuild,
    }
}

/// The longest prefix of `text` of at most `limit` bytes that does not end inside a UTF-8 character.
pub(crate) fn utf8_prefix(text: &[u8], limit: usize) -> &[u8] {
    let mut length = limit.min(text.len());
    while length > 0 && length < text.len() && text[length] & 0xC0 == 0x80 {
        length -= 1;
    }
    &text[..length]
}

pub(crate) unsafe fn write_text(text: &str, buffer: *mut c_char, capacity: u32, out_length: *mut u32) {
    *out_length = u32::try_from(text.len()).unwrap_or(u32::MAX);
    if capacity == 0 {
        return;
    }
    let text = utf8_prefix(text.as_bytes(), capacity as usize - 1);
    std::ptr::copy_nonoverlapping(text.as_ptr(), buffer.cast::<u8>(), text.len());
    *buffer.add(text.len()) = 0;
}

/// Puts `texts` in `held`, each followed by a NUL, and gives where each starts and its bytes: what rows a call writes
/// point into until the session's next call of that function.
pub(crate) fn hold_texts<'a>(held: &mut Vec<u8>, texts: impl Iterator<Item = &'a str>) -> Vec<(*const u8, u32)> {
    held.clear();
    let places: Vec<(usize, u32)> = texts
        .map(|text| {
            let at = held.len();
            held.extend_from_slice(text.as_bytes());
            held.push(0);
            (at, text.len() as u32)
        })
        .collect();
    places.into_iter().map(|(at, bytes)| (held[at..].as_ptr(), bytes)).collect()
}

pub(crate) fn copy_text(out: &mut [u8], text: &[u8]) {
    let text = utf8_prefix(text, out.len() - 1);
    out[..text.len()].copy_from_slice(text);
    out[text.len()..].fill(0);
}

/// `count` elements of `size` bytes each: borrowed when the caller's element is this DLL's own and lies on its
/// alignment, else copied element by element.
///
/// # Safety
/// `data` is NULL or holds `count` elements of `size` bytes.
unsafe fn elements<'a, T: Extensible + Clone>(data: *const u8, count: u32, size: u32) -> Option<std::borrow::Cow<'a, [T]>> {
    let (count, size) = (count as usize, size as usize);
    if data.is_null() || count == 0 {
        return Some(std::borrow::Cow::Borrowed(&[]));
    }
    if size == std::mem::size_of::<T>() && data.cast::<T>().is_aligned() {
        return Some(std::borrow::Cow::Borrowed(std::slice::from_raw_parts(data.cast::<T>(), count)));
    }
    (0..count).map(|index| read_prefix::<T>(data.add(index * size), size)).collect::<Option<Vec<T>>>().map(std::borrow::Cow::Owned)
}

unsafe fn slice<'a, T>(data: *const T, count: usize) -> &'a [T] {
    if data.is_null() || count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(data, count)
    }
}

/// The DLL's entry points for the system and the injection below, which a program does not call.
pub(crate) const INTERNAL_EXPORTS: [&str; 3] = ["bwr_callwndproc", "bwr_early_hook", "bwr_boot"];

/// Window-hook entry the injector loads this DLL through; the frame hook
/// installs from the game thread on the first call. Not part of the
/// generated header: only [`bwrapi_client::inject`] looks it up.
///
/// # Safety
/// Called only by the Windows hook machinery.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn bwr_callwndproc(code: i32, wparam: usize, lparam: isize) -> isize {
    platform::serve_outside();
    bwrapi_game::callwndproc(code, wparam, lparam)
}

/// Thread entry `bwrapi_client::start` runs in a game it resumed, with the id of the
/// game's main thread: hooks it with [`bwr_callwndproc`] until the hook has
/// installed. Not part of the generated header.
///
/// # Safety
/// Called only as a thread's start routine.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn bwr_early_hook(thread_id: usize) -> u32 {
    platform::serve_outside();
    bwrapi_game::hook_main_thread(thread_id as u32)
}

/// Entry the early injection calls on the game thread before the game's own initialization: from
/// the game's first TLS callback in a 64-bit game, from this DLL's own TLS callback in a 32-bit
/// one. Records the early boot, and the hook install path stays with [`bwr_early_hook`]. Not part
/// of the generated header.
///
/// # Safety
/// Called only by the early injection, on the game thread under the loader lock.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn bwr_boot() -> u32 {
    bwrapi_game::boot::boot()
}

const _: () = {
    use std::mem::{align_of, offset_of, size_of};

    const POINTER: usize = size_of::<usize>();

    assert!(offset_of!(BwrFrame, size) == 0 && offset_of!(BwrFrame, flags) == 4);
    assert!(offset_of!(BwrFrame, sequence) == 8 && offset_of!(BwrFrame, sources) == 16);
    assert!(offset_of!(BwrFrame, match_id) == 24 && offset_of!(BwrFrame, game_frame) == 28);
    assert!(offset_of!(BwrFrame, map_width) == 32 && offset_of!(BwrFrame, map_height) == 34);
    assert!(offset_of!(BwrFrame, local_player) == 36 && offset_of!(BwrFrame, reserved) == 37);
    assert!(offset_of!(BwrFrame, tables) == 40);
    assert!(size_of::<BwrFrame>() == (40 + TABLE_COUNT * POINTER).next_multiple_of(align_of::<BwrFrame>()));

    assert!(offset_of!(BwrChat, kind) == 4 && offset_of!(BwrChat, player) == 8 && size_of::<BwrChat>() == 12);

    assert!(offset_of!(BwrInput, size) == 0 && offset_of!(BwrInput, kind) == 4 && offset_of!(BwrInput, button) == 5);
    assert!(offset_of!(BwrInput, repeat) == 6 && offset_of!(BwrInput, reserved) == 7 && offset_of!(BwrInput, modifiers) == 8);
    assert!(offset_of!(BwrInput, key) == 12 && offset_of!(BwrInput, x) == 16 && offset_of!(BwrInput, y) == 20);
    assert!(offset_of!(BwrInput, wheel) == 24 && offset_of!(BwrInput, render_x) == 28 && offset_of!(BwrInput, render_y) == 32);
    assert!(size_of::<BwrInput>() == 36);

    assert!(offset_of!(BwrDrawList, size) == 0 && offset_of!(BwrDrawList, count) == 4);
    assert!(offset_of!(BwrDrawList, shapes) == 8 && offset_of!(BwrDrawList, text) == 8 + POINTER);
    assert!(offset_of!(BwrDrawList, pixels) == 8 + 2 * POINTER && offset_of!(BwrDrawList, shape_size) == 8 + 3 * POINTER);
    assert!(offset_of!(BwrDrawList, text_bytes) == 12 + 3 * POINTER && offset_of!(BwrDrawList, pixel_bytes) == 16 + 3 * POINTER);
    assert!(offset_of!(BwrDrawList, colors) == 20 + 3 * POINTER && offset_of!(BwrDrawList, text_colors) == 24 + 3 * POINTER);
    assert!(offset_of!(BwrDrawList, resolution) == 152 + 3 * POINTER && offset_of!(BwrDrawList, reserved) == 156 + 3 * POINTER);
    assert!(size_of::<BwrDrawList>() == 160 + 3 * POINTER && align_of::<BwrDrawList>() == POINTER);

    assert!(offset_of!(BwrStartOptions, executable) == 8 && offset_of!(BwrStartOptions, environment) == 8 + 4 * POINTER);
    assert!(size_of::<BwrStartOptions>() == 8 + 5 * POINTER);

    assert!(offset_of!(BwrStage, stage) == 4 && offset_of!(BwrStage, flags) == 8);
    assert!(offset_of!(BwrStage, match_id) == 12 && offset_of!(BwrStage, game_mode) == 16);
    assert!(size_of::<BwrStage>() == 20);

    assert!(offset_of!(BwrRunningGame, bits) == 4 && offset_of!(BwrRunningGame, in_game_dll) == 8);
    assert!(offset_of!(BwrRunningGame, reserved) == 12 && offset_of!(BwrRunningGame, window) == 16 && size_of::<BwrRunningGame>() == 24);

    assert!(offset_of!(BwrLobbyConfig, mode) == 4 && offset_of!(BwrLobbyConfig, game_type) == 8);
    assert!(offset_of!(BwrLobbyConfig, game_subtype) == 12 && offset_of!(BwrLobbyConfig, race) == 16);
    assert!(offset_of!(BwrLobbyConfig, map) == 16 + POINTER && offset_of!(BwrLobbyConfig, game) == 16 + 2 * POINTER);
    assert!(offset_of!(BwrLobbyConfig, password) == 16 + 3 * POINTER && offset_of!(BwrLobbyConfig, visibility) == 16 + 4 * POINTER);
    assert!(offset_of!(BwrLobbyConfig, turn_rate) == 20 + 4 * POINTER && size_of::<BwrLobbyConfig>() == 24 + 4 * POINTER);

    assert!(offset_of!(BwrLobbySlot, kind) == 4 && offset_of!(BwrLobbySlot, race) == 8);
    assert!(size_of::<BwrLobbySlot>() == 12);

    assert!(offset_of!(BwrLobby, state) == 4 && offset_of!(BwrLobby, kind) == 8 && offset_of!(BwrLobby, race) == 20);
    assert!(offset_of!(BwrLobby, local_slot) == 28 && offset_of!(BwrLobby, reserved) == 29 && size_of::<BwrLobby>() == 32);

    assert!(offset_of!(BwrMenuControl, id) == 4 && offset_of!(BwrMenuControl, entries) == 8);
    assert!(offset_of!(BwrMenuControl, selected) == 12 && offset_of!(BwrMenuControl, screen_row) == 16);
    assert!(offset_of!(BwrMenuControl, text_bytes) == 20 && offset_of!(BwrMenuControl, text) == 24);
    assert!(offset_of!(BwrMenuControl, left) == 24 + POINTER && offset_of!(BwrMenuControl, kind) == 40 + POINTER);
    assert!(offset_of!(BwrMenuControl, reserved) == 44 + POINTER && size_of::<BwrMenuControl>() == 48 + POINTER);

    assert!(offset_of!(BwrGameFace, family_bytes) == 12 && offset_of!(BwrGameFace, family) == 16);
    assert!(size_of::<BwrGameFace>() == 16 + POINTER);

    // The in-game DLL takes these as its own draw shapes and input events.
    use bwrapi_protocol::draw::DrawShape;
    use bwrapi_protocol::input::InputEvent;
    assert!(size_of::<BwrShape>() == size_of::<DrawShape>() && align_of::<BwrShape>() == align_of::<DrawShape>());
    assert!(offset_of!(BwrShape, color) == offset_of!(DrawShape, color) && offset_of!(BwrShape, data_len) == 36);
    assert!(offset_of!(BwrShape, anchor_x) == 40 && offset_of!(DrawShape, anchor_x) == 40 && offset_of!(DrawShape, anchor_y) == 44);
    assert!(offset_of!(BwrShape, image) == 48 && offset_of!(DrawShape, image) == 48 && offset_of!(DrawShape, source_height) == 64);
    assert!(offset_of!(BwrShape, source_height) == 64 && offset_of!(BwrShape, slice) == 68 && offset_of!(DrawShape, slice) == 68);
    assert!(offset_of!(BwrShape, rotation) == 72 && offset_of!(DrawShape, rotation) == 72 && offset_of!(DrawShape, stroke) == 76);
    assert!(offset_of!(BwrShape, stroke) == 76 && offset_of!(BwrShape, feather) == 84 && offset_of!(DrawShape, feather) == 84);
    assert!(offset_of!(BwrShape, color2) == 88 && offset_of!(DrawShape, color2) == 88 && offset_of!(DrawShape, angle) == 92);
    assert!(offset_of!(BwrShape, dash) == 96 && offset_of!(DrawShape, dash) == 96 && offset_of!(DrawShape, gap) == 100);
    assert!(offset_of!(BwrShape, arc_start) == 104 && offset_of!(DrawShape, arc_start) == 104 && offset_of!(DrawShape, arc_sweep) == 108);
    assert!(offset_of!(BwrShape, arc_sweep) == 108 && offset_of!(BwrShape, font) == 112 && offset_of!(DrawShape, font) == 112);
    assert!(offset_of!(BwrShape, outline_color) == 120 && offset_of!(DrawShape, shadow_x) == 124 && offset_of!(BwrShape, shadow_blur) == 132);
    assert!(offset_of!(BwrShape, shadow_color) == 136 && offset_of!(DrawShape, wrap_width) == 140 && offset_of!(BwrShape, letter_gap) == 148);
    assert!(offset_of!(BwrShape, align) == 152 && offset_of!(DrawShape, valign) == 153 && offset_of!(BwrShape, max_lines) == 154);
    assert!(offset_of!(BwrShape, target) == 156 && offset_of!(DrawShape, layer) == 158 && offset_of!(BwrShape, target_edge) == 159);
    assert!(offset_of!(BwrShape, target_id) == 160 && offset_of!(DrawShape, target_id) == 160 && offset_of!(BwrShape, target_x) == 168);
    assert!(offset_of!(DrawShape, span_y) == 180 && offset_of!(BwrShape, target_name_len) == 188 && offset_of!(DrawShape, key) == 192);
    assert!(offset_of!(BwrShape, key) == 192 && offset_of!(BwrShape, duration) == 196 && offset_of!(DrawShape, delay) == 198);
    assert!(offset_of!(BwrShape, ease) == 200 && offset_of!(DrawShape, enter_alpha) == 201 && offset_of!(BwrShape, enter_scale) == 202);
    assert!(offset_of!(DrawShape, wave) == 203 && offset_of!(BwrShape, enter_x) == 204 && offset_of!(DrawShape, enter_y) == 206);
    assert!(offset_of!(BwrShape, pulse_period) == 208 && offset_of!(DrawShape, pulse_phase) == 210 && offset_of!(BwrShape, pulse_count) == 212);
    assert!(offset_of!(DrawShape, pulse_x) == 214 && offset_of!(BwrShape, pulse_y) == 216 && offset_of!(DrawShape, pulse_scale) == 218);
    assert!(offset_of!(BwrShape, pulse_fade) == 219 && offset_of!(DrawShape, pulse_color) == 220 && offset_of!(BwrShape, spin) == 224);
    assert!(offset_of!(DrawShape, backdrop_blur) == 228 && offset_of!(BwrShape, backdrop_darken) == 230);
    assert!(offset_of!(DrawShape, backdrop_desaturate) == 231 && size_of::<BwrShape>() == 232);
    assert!(offset_of!(DrawShape, max_lines) == 154);
    assert!(size_of::<BwrInput>() == size_of::<InputEvent>() && align_of::<BwrInput>() == align_of::<InputEvent>());
    assert!(offset_of!(BwrInput, modifiers) == offset_of!(InputEvent, modifiers) && offset_of!(BwrInput, key) == offset_of!(InputEvent, key));
    assert!(offset_of!(BwrInput, x) == offset_of!(InputEvent, x) && offset_of!(BwrInput, wheel) == offset_of!(InputEvent, wheel));
    assert!(offset_of!(BwrInput, render_x) == offset_of!(InputEvent, render_x) && offset_of!(BwrInput, render_y) == offset_of!(InputEvent, render_y));
};

#[cfg(test)]
mod tests;
