//! What a session of another process hands the in-game DLL to draw, and what it takes back. The DLL makes one block
//! (`OverlayBlock`) for what all sessions read; a session makes its own objects, names itself to the DLL through the
//! game's overlay mailslot (`Announce`), and the DLL makes the session's place (`Place`) and answers there. The session
//! hands its draw list and its tables (`Tables`) in buffers that are swapped in whole (`Swap`). The DLL queues the input
//! the session takes in a ring (`EventRing`), hands it the chat lines it captures in another (`ChatRing`), tells how each
//! image stands in a mapping of states (`replies`) and writes the rectangles of the targets the session watches to a
//! mapping of them (`SharedTarget`).

use std::cell::UnsafeCell;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{fence, AtomicU32, AtomicU64};

use bwrapi_engine::layout_of;
use bwrapi_engine::shape::Shape;

use crate::chat::ChatLine;
use crate::input::{input_kind, InputEvent};

/// The entries of an input ring: events the reader did not take before this many more came are lost, and counted.
pub const EVENTS: usize = 512;
/// The text bytes one entry of a ring carries; a longer text goes on in the entries after it.
pub const EVENT_TEXT: usize = 204;
/// Where a buffer's bytes start after its length; a list's shapes start at a multiple of 8 from here.
pub const BUFFER_DATA: usize = 64;
/// Where the states of a replies mapping start after their count.
pub const REPLIES_DATA: usize = 64;
/// The bytes of a chat ring.
pub const CHAT_BYTES: usize = 64 * 1024;

/// Raised by hand when the protocol changes while the shape below does not.
const PROTOCOL: usize = 7;

pub const OVERLAY_VERSION: u32 = Shape::START
    .number(PROTOCOL)
    .numbers(&[EVENTS, EVENT_TEXT, BUFFER_DATA, REPLIES_DATA, CHAT_BYTES])
    .numbers(layout_of!(OverlayBlock: version, composer, renders, screen_parts, cursor))
    .numbers(layout_of!(Announce: owner, session))
    .numbers(layout_of!(SharedTarget: seq, shown, key, written, render, game))
    .numbers(layout_of!(SharedCursor: seq, drawn, hidden, written, render, game))
    .numbers(layout_of!(Place: closed, render_wait, answer, lists, tables))
    .numbers(layout_of!(Swap: middle, generations))
    .numbers(layout_of!(EventEntry: seq, event, text_len, part, text))
    .numbers(layout_of!(EventRing: written, lost, entries))
    .numbers(layout_of!(ChatRing: written, read, bytes))
    .numbers(layout_of!(ListHead: bytes, count, shape_size, text_bytes, pixel_bytes, colors, resolution, reserved, text_colors, tail_bytes))
    .numbers(layout_of!(ImageEntry: place, token, number, source, width, height, flags, handle))
    .version();

/// `OverlayBlock::composer` values: whether the game's Direct3D 11 device draws the lists.
pub mod composer {
    pub const PENDING: u32 = 0;
    pub const READY: u32 = 1;
    pub const UNUSABLE: u32 = 2;
}

/// Made by the in-game DLL as `Local\bwrapi_game_overlay_<pid>`.
#[repr(C, align(64))]
pub struct OverlayBlock {
    pub version: AtomicU32,
    pub composer: AtomicU32,
    /// The screen updates the game drew.
    pub renders: AtomicU64,
    /// 1 when the game's build is one whose own screen parts the DLL tells apart (`bwrapi_protocol::scene`).
    pub screen_parts: AtomicU32,
    /// The game cursor, written at each screen update while a session of another process watches it.
    pub cursor: SharedCursor,
}

/// A session's message to the game's overlay mailslot once it made its objects: its process (see `owner`) and the
/// number its objects' names carry.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Announce {
    pub owner: u64,
    pub session: u32,
    pub reserved: u32,
}

impl Announce {
    pub fn bytes(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&self.owner.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.session.to_le_bytes());
        bytes
    }

    pub fn of(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; 16] = bytes.try_into().ok()?;
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
        Some(Self { owner: u64::from_le_bytes(bytes[..8].try_into().ok()?), session: word(8), reserved: 0 })
    }
}

/// A watched target's rectangle of one screen update, behind a sequence number that is odd while the render writes it;
/// `key` is the `TargetKey::tag` of the target the render wrote it for, `written` the `OverlayBlock::renders` of that
/// update. A session's targets mapping holds one per watched target, in the order of its `table::TARGET_WATCH`.
#[repr(C)]
pub struct SharedTarget {
    pub seq: AtomicU32,
    pub shown: AtomicU32,
    pub key: AtomicU32,
    pub reserved: u32,
    pub written: AtomicU64,
    pub render: [AtomicU32; 4],
    pub game: [AtomicU32; 4],
}

/// A target's rectangle as the render wrote it: whether it showed, and where.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TargetCopy {
    pub shown: bool,
    pub key: u32,
    pub place: crate::scene::CursorPlace,
    pub written: u64,
}

impl SharedTarget {
    /// One writer, the render.
    pub fn write(&self, copy: &TargetCopy) {
        self.seq.fetch_add(1, AcqRel);
        fence(Release);
        self.shown.store(u32::from(copy.shown), Relaxed);
        self.key.store(copy.key, Relaxed);
        for (to, from) in self.render.iter().zip(copy.place.render).chain(self.game.iter().zip(copy.place.game)) {
            to.store(from.to_bits(), Relaxed);
        }
        self.written.store(copy.written, Relaxed);
        self.seq.fetch_add(1, Release);
    }

    /// The last rectangle written whole; None while the render keeps writing over the read.
    pub fn read(&self) -> Option<TargetCopy> {
        for _ in 0..64 {
            let before = self.seq.load(Acquire);
            if before % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let edges = |words: &[AtomicU32; 4]| words.each_ref().map(|word| f32::from_bits(word.load(Relaxed)));
            let copy = TargetCopy {
                shown: self.shown.load(Relaxed) != 0,
                key: self.key.load(Relaxed),
                place: crate::scene::CursorPlace { render: edges(&self.render), game: edges(&self.game) },
                written: self.written.load(Relaxed),
            };
            fence(Acquire);
            if self.seq.load(Relaxed) == before {
                return Some(copy);
            }
        }
        None
    }
}

/// The game cursor of one screen update (`crate::scene::CursorPlace`), behind a sequence number that is odd while the
/// render writes it; `written` is the `OverlayBlock::renders` of that update, 0 before the first.
#[repr(C)]
pub struct SharedCursor {
    pub seq: AtomicU32,
    pub drawn: AtomicU32,
    pub hidden: AtomicU32,
    pub reserved: u32,
    pub written: AtomicU64,
    pub render: [AtomicU32; 4],
    pub game: [AtomicU32; 4],
}

/// A cursor as the render wrote it: whether the game drew one, whether a session's hiding kept it off, and its place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CursorCopy {
    pub drawn: bool,
    pub hidden: bool,
    pub place: crate::scene::CursorPlace,
    pub written: u64,
}

impl SharedCursor {
    /// One writer, the render.
    pub fn write(&self, copy: &CursorCopy) {
        self.seq.fetch_add(1, AcqRel);
        fence(Release);
        self.drawn.store(u32::from(copy.drawn), Relaxed);
        self.hidden.store(u32::from(copy.hidden), Relaxed);
        for (to, from) in self.render.iter().zip(copy.place.render).chain(self.game.iter().zip(copy.place.game)) {
            to.store(from.to_bits(), Relaxed);
        }
        self.written.store(copy.written, Relaxed);
        self.seq.fetch_add(1, Release);
    }

    /// The last cursor written whole; None while the render keeps writing over the read.
    pub fn read(&self) -> Option<CursorCopy> {
        for _ in 0..64 {
            let before = self.seq.load(Acquire);
            if before % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let edges = |words: &[AtomicU32; 4]| words.each_ref().map(|word| f32::from_bits(word.load(Relaxed)));
            let copy = CursorCopy {
                drawn: self.drawn.load(Relaxed) != 0,
                hidden: self.hidden.load(Relaxed) != 0,
                place: crate::scene::CursorPlace { render: edges(&self.render), game: edges(&self.game) },
                written: self.written.load(Relaxed),
            };
            fence(Acquire);
            if self.seq.load(Relaxed) == before {
                return Some(copy);
            }
        }
        None
    }
}

/// Made by the in-game DLL for a session that announced itself, as the session's object `place`.
#[repr(C, align(64))]
pub struct Place {
    /// 1 once the holder closed the session.
    pub closed: AtomicU32,
    /// 1 while the holder wants its render event set at every screen update.
    pub render_wait: AtomicU32,
    /// How the DLL took the session (`answer`).
    pub answer: AtomicU32,
    pub lists: Swap,
    pub tables: Swap,
}

impl Place {
    pub fn reset(&self) {
        self.closed.store(0, Relaxed);
        self.render_wait.store(0, Relaxed);
        self.answer.store(answer::PENDING, Relaxed);
        self.lists.reset();
        self.tables.reset();
    }
}

/// `Place::answer` values. A session the DLL cannot reach keeps its place until it closes or its process ends.
pub mod answer {
    pub const PENDING: u32 = 0;
    pub const TAKEN: u32 = 1;
    /// The DLL cannot open the session's objects.
    pub const UNREACHABLE: u32 = 2;
    /// The DLL no longer serves the session.
    pub const ENDED: u32 = 3;
}

/// Three buffers: the writer fills its own, then swaps it into the middle; the reader swaps the middle for its own when
/// the middle is fresh. Neither waits, and the reader never sees a buffer half written. A buffer is a mapping of its own,
/// named by its index and its generation, which the writer raises when it makes the buffer anew at a larger size.
#[repr(C)]
pub struct Swap {
    pub middle: AtomicU32,
    pub generations: [AtomicU32; 3],
}

const FRESH: u32 = 4;
const INDEX: u32 = 3;

impl Swap {
    pub const WRITER_FIRST: u32 = 0;
    pub const READER_FIRST: u32 = 2;

    pub fn reset(&self) {
        self.middle.store(1, Relaxed);
        for generation in &self.generations {
            generation.store(0, Relaxed);
        }
    }

    /// Hands the writer's buffer over; the result is the writer's next buffer, `None` for a middle no writer left.
    pub fn publish(&self, back: u32) -> Option<u32> {
        Self::index(self.middle.swap(back | FRESH, AcqRel))
    }

    /// The buffer the writer published last, in place of the reader's `front`; `None` when nothing came since, or the
    /// middle holds no buffer.
    pub fn take(&self, front: u32) -> Option<u32> {
        if self.middle.load(Acquire) & FRESH == 0 {
            return None;
        }
        Self::index(self.middle.swap(front, AcqRel))
    }

    fn index(middle: u32) -> Option<u32> {
        Some(middle & INDEX).filter(|index| (*index as usize) < 3)
    }
}

/// One entry of the ring. `seq` is its number plus one once written, 0 while it is being written. An event's text of
/// `text_len` bytes takes `text` of its entry and of the entries after it, numbered by `part`.
#[repr(C)]
pub struct EventEntry {
    pub seq: AtomicU64,
    pub event: InputEvent,
    pub text_len: u32,
    pub part: u32,
    pub text: [u8; EVENT_TEXT],
}

/// The events one writer (the game thread) queues for one reader. The writer, the game's window procedure, never waits
/// or allocates for a reader, so the ring has a fixed size: an event the reader did not take before `EVENTS` more
/// entries came is lost, and so is one whose text takes more entries than the ring holds; the reader counts both.
#[repr(C, align(64))]
pub struct EventRing {
    pub written: AtomicU64,
    /// The events whose text took more entries than the ring holds.
    pub lost: AtomicU64,
    pub entries: [UnsafeCell<EventEntry>; EVENTS],
}

unsafe impl Sync for EventRing {}

impl EventRing {
    pub fn push(&self, event: &InputEvent, text: &str) {
        let parts = text.len().div_ceil(EVENT_TEXT).max(1);
        if parts > EVENTS {
            self.lost.fetch_add(1, Release);
            return;
        }
        let start = self.written.load(Relaxed);
        for (part, chunk) in (0..parts).zip(text.as_bytes().chunks(EVENT_TEXT).chain(std::iter::once(&[][..])).take(parts)) {
            let at = start + part as u64;
            let slot = self.entries[at as usize % EVENTS].get();
            let seq = unsafe { &(*slot).seq };
            seq.store(0, Relaxed);
            fence(Release);
            unsafe {
                std::ptr::addr_of_mut!((*slot).event).write_volatile(*event);
                std::ptr::addr_of_mut!((*slot).text_len).write_volatile(text.len() as u32);
                std::ptr::addr_of_mut!((*slot).part).write_volatile(part as u32);
                std::ptr::copy_nonoverlapping(chunk.as_ptr(), std::ptr::addr_of_mut!((*slot).text).cast::<u8>(), chunk.len());
            }
            seq.store(at + 1, Release);
        }
        self.written.store(start + parts as u64, Release);
    }
}

/// The chat lines the in-game DLL hands one session of another process. The DLL writes a line (its kind, its player and
/// its text's byte count, then its text, padded to 4) from `written` on only while the session's `read` leaves room for
/// it, and keeps it until then, so the ring loses none.
#[repr(C, align(64))]
pub struct ChatRing {
    pub written: AtomicU64,
    pub read: AtomicU64,
    pub bytes: UnsafeCell<[u8; CHAT_BYTES]>,
}

unsafe impl Sync for ChatRing {}

const CHAT_HEAD: usize = 12;

impl ChatRing {
    fn copy_in(&self, offset: u64, data: &[u8]) {
        let at = offset as usize % CHAT_BYTES;
        let first = data.len().min(CHAT_BYTES - at);
        let base = self.bytes.get().cast::<u8>();
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), base.add(at), first);
            std::ptr::copy_nonoverlapping(data[first..].as_ptr(), base, data.len() - first);
        }
    }

    fn copy_out(&self, offset: u64, out: &mut [u8]) {
        let at = offset as usize % CHAT_BYTES;
        let first = out.len().min(CHAT_BYTES - at);
        let base = self.bytes.get().cast::<u8>().cast_const();
        unsafe {
            std::ptr::copy_nonoverlapping(base.add(at), out.as_mut_ptr(), first);
            std::ptr::copy_nonoverlapping(base, out[first..].as_mut_ptr(), out.len() - first);
        }
    }

    /// The bytes a line of `text` text bytes takes in the ring.
    pub const fn bytes_of(text: usize) -> usize {
        CHAT_HEAD + text.next_multiple_of(4)
    }

    /// Writes `line` when the reader left room for it; false when it did not.
    pub fn push(&self, line: &ChatLine) -> bool {
        let written = self.written.load(Relaxed);
        let used = written.saturating_sub(self.read.load(Acquire));
        let bytes = Self::bytes_of(line.text.len()) as u64;
        if used.saturating_add(bytes) > CHAT_BYTES as u64 {
            return false;
        }
        let mut head = [0; CHAT_HEAD];
        for (at, value) in [line.kind, line.player, line.text.len() as u32].into_iter().enumerate() {
            head[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        self.copy_in(written, &head);
        self.copy_in(written + CHAT_HEAD as u64, &line.text);
        self.written.store(written + bytes, Release);
        true
    }

    /// Takes the oldest line; `None` while none waits.
    pub fn take(&self) -> Option<ChatLine> {
        let read = self.read.load(Relaxed);
        let waiting = self.written.load(Acquire).checked_sub(read).filter(|waiting| *waiting > 0)?;
        let mut head = [0; CHAT_HEAD];
        self.copy_out(read, &mut head);
        let value = |at: usize| u32::from_le_bytes(head[at * 4..at * 4 + 4].try_into().expect("4 bytes"));
        let length = value(2) as usize;
        let bytes = Self::bytes_of(length) as u64;
        if bytes > waiting {
            return None;
        }
        let mut text = vec![0; length];
        self.copy_out(read + CHAT_HEAD as u64, &mut text);
        self.read.store(read + bytes, Release);
        Some(ChatLine { kind: value(0), player: value(1), text })
    }
}

/// The reader's place in a ring.
pub struct EventReader {
    next: u64,
    lost_seen: u64,
}

impl EventReader {
    /// Reads the events that come from now on.
    pub fn new(ring: &EventRing) -> Self {
        Self { next: ring.written.load(Acquire), lost_seen: ring.lost.load(Acquire) }
    }

    /// The entry `number` with its text bytes; `None` when the writer wrote over it.
    fn entry(ring: &EventRing, number: u64) -> Option<(InputEvent, u32, u32, [u8; EVENT_TEXT])> {
        let slot = ring.entries[number as usize % EVENTS].get();
        let seq = unsafe { &(*slot).seq };
        let before = seq.load(Acquire);
        let read = unsafe {
            let mut bytes = [0u8; EVENT_TEXT];
            std::ptr::copy_nonoverlapping(std::ptr::addr_of!((*slot).text).cast::<u8>(), bytes.as_mut_ptr(), EVENT_TEXT);
            let event = std::ptr::addr_of!((*slot).event).read_volatile();
            (event, std::ptr::addr_of!((*slot).text_len).read_volatile(), std::ptr::addr_of!((*slot).part).read_volatile(), bytes)
        };
        fence(Acquire);
        (before == number + 1 && seq.load(Relaxed) == before).then_some(read)
    }

    /// Takes up to `out.len()` events in order, the count and the events lost before them. An event with text (an IME
    /// update or result) ends the batch, its text in `text`.
    pub fn read(&mut self, ring: &EventRing, out: &mut [InputEvent], text: &mut String) -> (usize, u64) {
        let (mut count, mut lost) = (0, 0);
        let lost_now = ring.lost.load(Acquire);
        lost += lost_now.wrapping_sub(self.lost_seen);
        self.lost_seen = lost_now;
        while count < out.len() {
            let written = ring.written.load(Acquire);
            if self.next >= written {
                break;
            }
            if written - self.next > EVENTS as u64 {
                lost += written - EVENTS as u64 - self.next;
                self.next = written - EVENTS as u64;
            }
            let number = self.next;
            self.next += 1;
            let Some((event, length, part, first)) = Self::entry(ring, number) else {
                lost += 1;
                continue;
            };
            if part != 0 {
                continue;
            }
            if !matches!(event.kind, input_kind::IME_UPDATE | input_kind::IME_RESULT) {
                out[count] = event;
                count += 1;
                continue;
            }
            let length = length as usize;
            let mut bytes = first[..length.min(EVENT_TEXT)].to_vec();
            let mut whole = true;
            while bytes.len() < length {
                let at = self.next;
                self.next += 1;
                match Self::entry(ring, at).filter(|(_, _, part, _)| *part as usize * EVENT_TEXT == bytes.len()) {
                    Some((_, _, _, more)) => bytes.extend_from_slice(&more[..(length - bytes.len()).min(EVENT_TEXT)]),
                    None => {
                        whole = false;
                        break;
                    }
                }
            }
            if !whole {
                lost += 1;
                continue;
            }
            out[count] = event;
            count += 1;
            *text = String::from_utf8_lossy(&bytes).into_owned();
            break;
        }
        (count, lost)
    }
}

/// The states of the images of a session at their places, each `reply(token, image_state)`, after their count: a
/// session's replies mapping of `mapped` bytes at `base`, as many as its head counts and it maps.
///
/// # Safety
/// `base` maps `mapped` bytes, at least `REPLIES_DATA`, aligned to 8.
pub unsafe fn replies<'a>(base: *const u8, mapped: usize) -> &'a [AtomicU64] {
    let count = usize::try_from(base.cast::<u64>().read_volatile()).unwrap_or(usize::MAX).min(mapped.saturating_sub(REPLIES_DATA) / 8);
    std::slice::from_raw_parts(base.add(REPLIES_DATA).cast(), count)
}

pub const fn replies_bytes(count: usize) -> usize {
    REPLIES_DATA + count * 8
}

pub fn reply(token: u32, state: u32) -> u64 {
    u64::from(token) << 32 | u64::from(state)
}

/// The state of the image `token` at its place; `None` while the DLL has not answered for that token.
pub fn replied(word: u64, token: u32) -> Option<u32> {
    ((word >> 32) as u32 == token && token != 0).then_some(word as u32)
}

/// The head of a list buffer, then the tail of the caller's list struct past `reserved`, its shapes, its text and its
/// pixels, each from a multiple of 8 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListHead {
    pub bytes: u32,
    pub count: u32,
    pub shape_size: u32,
    pub text_bytes: u32,
    pub pixel_bytes: u32,
    pub colors: u32,
    pub resolution: u32,
    pub reserved: u32,
    pub text_colors: [u32; crate::draw::TEXT_COLORS],
    pub tail_bytes: u32,
    pub padding: u32,
}

pub const fn padded(bytes: usize) -> usize {
    bytes.next_multiple_of(8)
}

/// The kinds of the records of a tables buffer. Each record is its kind, its byte count and its bytes padded to 4; a
/// reader skips a kind it does not know.
pub mod table {
    pub const HIDDEN: u32 = 1;
    pub const FILTER: u32 = 2;
    pub const FONTS: u32 = 3;
    pub const IMAGES: u32 = 4;
    pub const CAPTURE: u32 = 5;
    /// The session's tints (`TintEntry`).
    pub const TINTS: u32 = 6;
    /// The cursor's scale and its anchor.
    pub const CURSOR_SCALE: u32 = 8;
    /// No body: the session reads the game cursor.
    pub const CURSOR_WATCH: u32 = 9;
    /// The targets the session reads the rectangles of (`TargetKey`).
    pub const TARGET_WATCH: u32 = 10;
    /// The share of the game screen's height the world takes.
    pub const WORLD_SHARE: u32 = 11;
    /// The HTML the session adds to the pages of the game's web panels (`PanelEntry`).
    pub const PANELS: u32 = 12;
    /// The menu controls the session hides: each control's id and its screen's name.
    pub const HIDDEN_CONTROLS: u32 = 13;
    /// The generation of the mapping the DLL writes the images' states to; before `IMAGES`.
    pub const REPLIES: u32 = 14;
    /// The generation of the session's chat ring (`ChatRing`): the session captures chat while it is there, and a new
    /// generation starts its capture anew.
    pub const CHAT: u32 = 15;
    /// How dark the parts of the map the player has not explored draw, 0 to below 1.
    pub const UNEXPLORED_SHADE: u32 = 16;
}

/// A target shapes can be placed on, as `bwr_target_read` names it: its `target::*` kind, the unit box, the id and the
/// screen name of a control.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TargetKey {
    pub kind: u8,
    pub target_box: u8,
    pub id: u64,
    pub name: String,
}

impl TargetKey {
    /// The key's FNV-1a hash, which the render writes beside the rectangle it read for the key.
    pub fn tag(&self) -> u32 {
        let bytes = [self.kind, self.target_box].into_iter().chain(self.id.to_le_bytes()).chain(self.name.bytes());
        bytes.fold(0x811c_9dc5u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
    }
}

/// A tint as `bwr_tint_set` names it: its `target::*` kind, id and the screen name of a control; the rectangle on the
/// target, its left and top and its width and height in shares of the target's (map pixels on the minimap); the
/// `scene` bits of the commands it reaches, 0 for every command; the factors it multiplies by; and for a unit the color
/// its owner's parts are drawn in, `None` leaving the game's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TintEntry {
    pub target: u8,
    pub id: u64,
    pub name: String,
    pub area: [f32; 4],
    pub parts: u32,
    pub multiply: [f32; 4],
    pub player_color: Option<[f32; 4]>,
}

/// `ImageEntry::source` values.
pub mod image_source {
    /// Pixels in the mapping named by the token.
    pub const PIXELS: u32 = 1;
    /// An NT handle of the holder's process, which the DLL duplicates.
    pub const SHARED: u32 = 3;
    /// A picture of the game's own data: `handle` is its `game_image` kind in the high half and its id in the low.
    pub const GAME: u32 = 4;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageEntry {
    pub place: u32,
    pub token: u32,
    pub number: u32,
    pub source: u32,
    pub width: u32,
    pub height: u32,
    pub flags: u32,
    pub padding: u32,
    pub handle: u64,
}

/// Where a font's faces come from.
pub mod font_source {
    /// A family installed in Windows, named by `name`.
    pub const SYSTEM: u32 = 1;
    /// The faces of the game's TrueType font `game_font`, as the game holds them in its memory.
    pub const GAME: u32 = 2;
    /// The font file of the game's data at the path `name`.
    pub const GAME_DATA: u32 = 3;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontEntry {
    pub number: u32,
    pub source: u32,
    pub game_font: u32,
    pub size: f32,
    pub weight: u32,
    pub italic: bool,
    pub name: String,
}

/// A web panel's name and the HTML that goes into its page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelEntry {
    pub panel: String,
    pub html: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FilterEntry {
    pub kind: u32,
    pub strength: f32,
    pub params: [f32; crate::draw::FILTER_PARAMS],
}

/// The input a session takes: `capture` bits, the `resolution` its rectangles count in, and the rectangles
/// `[left, top, right, bottom)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Capture {
    pub flags: u32,
    pub resolution: u32,
    pub rects: Vec<[i32; 4]>,
}

/// `Capture::flags` bits.
pub mod capture {
    pub const KEYBOARD: u32 = 1;
    pub const MOUSE: u32 = 2;
    pub const WATCH: u32 = 4;
}

/// What a session wants of the game besides its draw list, each a table the DLL applies when it changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tables {
    pub hidden: u32,
    pub filter: Option<FilterEntry>,
    pub fonts: Vec<FontEntry>,
    pub images: Vec<ImageEntry>,
    pub capture: Option<Capture>,
    pub tints: Vec<TintEntry>,
    /// The cursor's scale and the point of its quad that stays.
    pub cursor_scale: Option<(f32, [f32; 2])>,
    pub cursor_watch: bool,
    /// The watched targets, each in the place of the targets mapping the render writes its rectangle to, and the
    /// generation of that mapping.
    pub target_watch: Vec<TargetKey>,
    pub targets_generation: u32,
    /// The generation of the replies mapping; 0 while there is none.
    pub replies_generation: u32,
    pub world_share: Option<f32>,
    pub unexplored_shade: Option<f32>,
    pub panels: Vec<PanelEntry>,
    /// Each hidden menu control: its screen's name and its id, 0 the screen itself.
    pub hidden_controls: Vec<(String, i16)>,
    /// The generation of the chat ring; 0 while the session captures no chat.
    pub chat_generation: u32,
}

fn floats(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        out.extend_from_slice(&value.to_bits().to_le_bytes());
    }
}

fn float(bytes: &[u8], at: usize) -> Option<f32> {
    word(bytes, at).map(f32::from_bits)
}

fn four(bytes: &[u8], at: usize) -> Option<[f32; 4]> {
    Some([float(bytes, at)?, float(bytes, at + 4)?, float(bytes, at + 8)?, float(bytes, at + 12)?])
}

fn words(out: &mut Vec<u8>, values: &[u32]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn record(out: &mut Vec<u8>, kind: u32, body: &[u8]) {
    words(out, &[kind, body.len() as u32]);
    out.extend_from_slice(body);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

impl ImageEntry {
    const BYTES: usize = 40;

    fn write(&self, out: &mut Vec<u8>) {
        words(out, &[self.place, self.token, self.number, self.source, self.width, self.height, self.flags, 0]);
        out.extend_from_slice(&self.handle.to_le_bytes());
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let at = |index: usize| word(bytes, index * 4);
        let handle = u64::from_le_bytes(bytes.get(32..40)?.try_into().ok()?);
        Some(Self { place: at(0)?, token: at(1)?, number: at(2)?, source: at(3)?, width: at(4)?, height: at(5)?, flags: at(6)?, padding: 0, handle })
    }
}

impl Tables {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut body = Vec::new();
        if self.hidden != 0 {
            words(&mut body, &[self.hidden]);
            record(&mut out, table::HIDDEN, &body);
        }
        if let Some(filter) = &self.filter {
            body.clear();
            words(&mut body, &[filter.kind, filter.strength.to_bits()]);
            words(&mut body, &filter.params.map(f32::to_bits));
            record(&mut out, table::FILTER, &body);
        }
        if !self.fonts.is_empty() {
            body.clear();
            for font in &self.fonts {
                words(
                    &mut body,
                    &[font.number, font.source, font.game_font, font.size.to_bits(), font.weight, u32::from(font.italic), font.name.len() as u32],
                );
                body.extend_from_slice(font.name.as_bytes());
                body.resize(body.len().next_multiple_of(4), 0);
            }
            record(&mut out, table::FONTS, &body);
        }
        if self.replies_generation != 0 {
            body.clear();
            words(&mut body, &[self.replies_generation]);
            record(&mut out, table::REPLIES, &body);
        }
        if !self.images.is_empty() {
            body.clear();
            for image in &self.images {
                image.write(&mut body);
            }
            record(&mut out, table::IMAGES, &body);
        }
        if let Some(capture) = &self.capture {
            body.clear();
            words(&mut body, &[capture.flags, capture.resolution, capture.rects.len() as u32]);
            for rect in &capture.rects {
                words(&mut body, &rect.map(|value| value as u32));
            }
            record(&mut out, table::CAPTURE, &body);
        }
        if !self.tints.is_empty() {
            body.clear();
            for tint in &self.tints {
                words(&mut body, &[u32::from(tint.target), tint.parts]);
                body.extend_from_slice(&tint.id.to_le_bytes());
                floats(&mut body, &tint.area);
                floats(&mut body, &tint.multiply);
                words(&mut body, &[u32::from(tint.player_color.is_some())]);
                floats(&mut body, &tint.player_color.unwrap_or_default());
                words(&mut body, &[tint.name.len() as u32]);
                body.extend_from_slice(tint.name.as_bytes());
                body.resize(body.len().next_multiple_of(4), 0);
            }
            record(&mut out, table::TINTS, &body);
        }
        if let Some((scale, anchor)) = self.cursor_scale {
            body.clear();
            floats(&mut body, &[scale, anchor[0], anchor[1]]);
            record(&mut out, table::CURSOR_SCALE, &body);
        }
        if self.cursor_watch {
            record(&mut out, table::CURSOR_WATCH, &[]);
        }
        if !self.target_watch.is_empty() {
            body.clear();
            words(&mut body, &[self.targets_generation]);
            for target in &self.target_watch {
                words(&mut body, &[u32::from(target.kind), u32::from(target.target_box)]);
                body.extend_from_slice(&target.id.to_le_bytes());
                words(&mut body, &[target.name.len() as u32]);
                body.extend_from_slice(target.name.as_bytes());
                body.resize(body.len().next_multiple_of(4), 0);
            }
            record(&mut out, table::TARGET_WATCH, &body);
        }
        if let Some(share) = self.world_share {
            body.clear();
            floats(&mut body, &[share]);
            record(&mut out, table::WORLD_SHARE, &body);
        }
        if let Some(shade) = self.unexplored_shade {
            body.clear();
            floats(&mut body, &[shade]);
            record(&mut out, table::UNEXPLORED_SHADE, &body);
        }
        if !self.panels.is_empty() {
            body.clear();
            for entry in &self.panels {
                words(&mut body, &[entry.panel.len() as u32, entry.html.len() as u32]);
                body.extend_from_slice(entry.panel.as_bytes());
                body.extend_from_slice(&entry.html);
                body.resize(body.len().next_multiple_of(4), 0);
            }
            record(&mut out, table::PANELS, &body);
        }
        if !self.hidden_controls.is_empty() {
            body.clear();
            for (screen, id) in &self.hidden_controls {
                words(&mut body, &[i32::from(*id) as u32, screen.len() as u32]);
                body.extend_from_slice(screen.as_bytes());
                body.resize(body.len().next_multiple_of(4), 0);
            }
            record(&mut out, table::HIDDEN_CONTROLS, &body);
        }
        if self.chat_generation != 0 {
            body.clear();
            words(&mut body, &[self.chat_generation]);
            record(&mut out, table::CHAT, &body);
        }
        out
    }

    pub fn hidden_controls(body: &[u8]) -> Vec<(String, i16)> {
        let mut controls = Vec::new();
        let mut at = 0;
        while let (Some(id), Some(length)) = (word(body, at), word(body, at + 4)) {
            let Some(screen) = body.get(at + 8..at + 8 + length as usize) else { break };
            controls.push((String::from_utf8_lossy(screen).into_owned(), id as i32 as i16));
            at = (at + 8 + length as usize).next_multiple_of(4);
        }
        controls
    }

    pub fn panels(body: &[u8]) -> Vec<PanelEntry> {
        let mut panels = Vec::new();
        let mut at = 0;
        while let (Some(name_len), Some(html_len)) = (word(body, at), word(body, at + 4)) {
            let (name_len, html_len) = (name_len as usize, html_len as usize);
            let Some(end) = (at + 8).checked_add(name_len).and_then(|end| end.checked_add(html_len)) else { break };
            let Some(bytes) = body.get(at + 8..end) else { break };
            let panel = String::from_utf8_lossy(&bytes[..name_len]).into_owned();
            panels.push(PanelEntry { panel, html: bytes[name_len..].to_vec() });
            at = end.next_multiple_of(4);
        }
        panels
    }

    pub fn world_share(body: &[u8]) -> Option<f32> {
        float(body, 0)
    }

    pub fn unexplored_shade(body: &[u8]) -> Option<f32> {
        float(body, 0)
    }

    pub fn tints(body: &[u8]) -> Vec<TintEntry> {
        const HEAD: usize = 72;
        let mut tints = Vec::new();
        let mut at = 0;
        while let Some(head) = body.get(at..at + HEAD) {
            let length = word(head, 68).map_or(0, |length| length as usize);
            let Some(name) = body.get(at + HEAD..at + HEAD + length) else { break };
            let read = || -> Option<TintEntry> {
                Some(TintEntry {
                    target: word(head, 0)? as u8,
                    parts: word(head, 4)?,
                    id: u64::from_le_bytes(head.get(8..16)?.try_into().ok()?),
                    area: four(head, 16)?,
                    multiply: four(head, 32)?,
                    player_color: (word(head, 48)? != 0).then_some(four(head, 52)?),
                    name: String::from_utf8_lossy(name).into_owned(),
                })
            };
            let Some(tint) = read() else { break };
            tints.push(tint);
            at = (at + HEAD + length).next_multiple_of(4);
        }
        tints
    }

    pub fn replies(body: &[u8]) -> u32 {
        word(body, 0).unwrap_or(0)
    }

    pub fn chat(body: &[u8]) -> u32 {
        word(body, 0).unwrap_or(0)
    }

    /// The generation of the targets mapping, and the targets.
    pub fn target_watch(body: &[u8]) -> (u32, Vec<TargetKey>) {
        let mut targets = Vec::new();
        let Some(generation) = word(body, 0) else { return (0, targets) };
        let mut at = 4;
        while let (Some(kind), Some(target_box), Some(id), Some(length)) =
            (word(body, at), word(body, at + 4), body.get(at + 8..at + 16), word(body, at + 16))
        {
            let Some(name) = body.get(at + 20..at + 20 + length as usize) else { break };
            let Ok(id) = id.try_into().map(u64::from_le_bytes) else { break };
            targets.push(TargetKey { kind: kind as u8, target_box: target_box as u8, id, name: String::from_utf8_lossy(name).into_owned() });
            at = (at + 20 + length as usize).next_multiple_of(4);
        }
        (generation, targets)
    }

    pub fn cursor_scale(body: &[u8]) -> Option<(f32, [f32; 2])> {
        Some((float(body, 0)?, [float(body, 4)?, float(body, 8)?]))
    }

    /// The records of `bytes`, kind and body, in order; a cut record ends them.
    pub fn records(bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
        let mut at = 0;
        std::iter::from_fn(move || {
            let (kind, length) = (word(bytes, at)?, word(bytes, at + 4)? as usize);
            let body = bytes.get(at + 8..at + 8 + length)?;
            at = (at + 8 + length).next_multiple_of(4);
            Some((kind, body))
        })
    }

    pub fn hidden(body: &[u8]) -> u32 {
        word(body, 0).unwrap_or(0)
    }

    pub fn filter(body: &[u8]) -> Option<FilterEntry> {
        let at = |index: usize| word(body, index * 4);
        let params = [at(2)?, at(3)?, at(4)?, at(5)?].map(f32::from_bits);
        Some(FilterEntry { kind: at(0)?, strength: f32::from_bits(at(1)?), params })
    }

    pub fn fonts(body: &[u8]) -> Vec<FontEntry> {
        let mut fonts = Vec::new();
        let mut at = 0;
        loop {
            let field = |index: usize| word(body, at + index * 4);
            let (Some(number), Some(source), Some(game_font), Some(size), Some(weight), Some(italic), Some(length)) =
                (field(0), field(1), field(2), field(3), field(4), field(5), field(6))
            else {
                break;
            };
            let Some(name) = body.get(at + 28..at + 28 + length as usize) else { break };
            let name = String::from_utf8_lossy(name).into_owned();
            fonts.push(FontEntry { number, source, game_font, size: f32::from_bits(size), weight, italic: italic != 0, name });
            at = (at + 28 + length as usize).next_multiple_of(4);
        }
        fonts
    }

    pub fn images(body: &[u8]) -> Vec<ImageEntry> {
        body.chunks_exact(ImageEntry::BYTES).filter_map(ImageEntry::read).collect()
    }

    pub fn capture(body: &[u8]) -> Option<Capture> {
        let (flags, resolution, count) = (word(body, 0)?, word(body, 4)?, word(body, 8)? as usize);
        let rects = (0..count)
            .map(|index| {
                let at = 12 + index * 16;
                Some([word(body, at)?, word(body, at + 4)?, word(body, at + 8)?, word(body, at + 12)?].map(|value| value as i32))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Capture { flags, resolution, rects })
    }
}

/// What a capture does with an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Queued and kept from the game.
    Keep,
    /// Queued, and the game gets it too.
    Watch,
    /// Neither.
    Pass,
}

/// The presses a capture took, which stay its own until they end wherever the pointer goes and whatever it takes then:
/// the mouse buttons by `InputEvent.button` bit and the keys by virtual-key code. A press it did not take ends where it
/// began, so the game gets the release of a key or button that went down to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub buttons: u32,
    pub keys: [u64; 4],
}

impl Held {
    fn key(&mut self, key: u32) -> (&mut u64, u64) {
        let key = (key & 0xff) as usize;
        (&mut self.keys[key / 64], 1 << (key % 64))
    }
}

impl Capture {
    pub fn is_empty(&self) -> bool {
        self.flags == 0 && self.rects.is_empty()
    }

    fn inside(&self, event: &InputEvent) -> bool {
        let (x, y) = match self.resolution {
            crate::draw::resolution::RENDER => (event.render_x, event.render_y),
            _ => (event.x as f32, event.y as f32),
        };
        self.rects.iter().any(|&[left, top, right, bottom]| x >= left as f32 && x < right as f32 && y >= top as f32 && y < bottom as f32)
    }

    pub fn take(&self, event: &InputEvent, held: &mut Held) -> Taken {
        use input_kind::*;
        let watch = if self.flags & capture::WATCH != 0 { Taken::Watch } else { Taken::Pass };
        let keyboard = self.flags & capture::KEYBOARD != 0;
        let button = 1u32 << event.button;
        let mine = match event.kind {
            KEY_DOWN => {
                let (keys, bit) = held.key(event.key);
                let mine = keyboard && (event.repeat == 0 || *keys & bit != 0);
                if mine {
                    *keys |= bit;
                }
                mine
            }
            KEY_UP => {
                let (keys, bit) = held.key(event.key);
                let mine = *keys & bit != 0;
                *keys &= !bit;
                mine
            }
            CHAR | IME_START | IME_UPDATE | IME_RESULT | IME_END => keyboard,
            MOUSE_DOWN | MOUSE_DOUBLE => {
                let mine = self.flags & capture::MOUSE != 0 || held.buttons != 0 || self.inside(event);
                if mine {
                    held.buttons |= button;
                }
                mine
            }
            MOUSE_UP => {
                let mine = held.buttons & button != 0;
                held.buttons &= !button;
                mine
            }
            MOUSE_MOVE | MOUSE_WHEEL | MOUSE_HWHEEL => self.flags & capture::MOUSE != 0 || held.buttons != 0 || self.inside(event),
            FOCUS_LOST => {
                *held = Held::default();
                return if self.is_empty() { Taken::Pass } else { Taken::Watch };
            }
            _ => return if self.is_empty() { Taken::Pass } else { Taken::Watch },
        };
        if mine {
            Taken::Keep
        } else {
            watch
        }
    }
}

/// The session `session` of process `holder` on game `pid`, whose objects carry these numbers in their names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionNames {
    pub pid: u32,
    pub holder: u32,
    pub session: u32,
}

#[cfg(windows)]
impl SessionNames {
    pub fn of(&self, what: std::fmt::Arguments) -> Vec<u16> {
        crate::names::overlay_object_name(self.pid, self.holder, self.session, what)
    }
}

#[cfg(windows)]
pub use buffers::{SwapReader, SwapWriter};

#[cfg(windows)]
mod buffers {
    use super::{SessionNames, Swap, BUFFER_DATA};
    use crate::mapping::{create_new_view, open_view, View};
    use std::sync::atomic::Ordering::{Acquire, Release};
    use windows_sys::Win32::System::Memory::FILE_MAP_READ;

    const FIRST_CAPACITY: usize = 64 << 10;

    fn name(names: &SessionNames, kind: &str, index: u32, generation: u32) -> Vec<u16> {
        names.of(format_args!("{kind}{index}_{generation}"))
    }

    /// The writer's side of a [`Swap`]: its buffers, each with the generation and the capacity it was made at.
    pub struct SwapWriter {
        kind: &'static str,
        back: u32,
        buffers: [Option<(u32, View, usize)>; 3],
    }

    impl SwapWriter {
        pub fn new(kind: &'static str) -> Self {
            Self { kind, back: Swap::WRITER_FIRST, buffers: [None, None, None] }
        }

        /// Writes `len` bytes with `fill` into the writer's buffer and hands it over. False when no buffer of that size
        /// can be made.
        pub fn publish(&mut self, swap: &Swap, names: &SessionNames, len: usize, fill: impl FnOnce(&mut [u8])) -> bool {
            let index = self.back as usize;
            let needed = BUFFER_DATA + len;
            if self.buffers[index].as_ref().is_none_or(|(_, _, capacity)| *capacity < needed) {
                let generation = self.buffers[index].as_ref().map_or(1, |(generation, _, _)| generation + 1);
                let capacity = needed.next_power_of_two().max(FIRST_CAPACITY);
                let Some(view) = create_new_view(&name(names, self.kind, self.back, generation), capacity) else { return false };
                self.buffers[index] = Some((generation, view, capacity));
            }
            let Some((generation, view, capacity)) = &self.buffers[index] else { return false };
            let base = view.view.Value.cast::<u8>();
            unsafe {
                base.cast::<u64>().write(len as u64);
                base.add(8).cast::<u64>().write(*capacity as u64);
                fill(std::slice::from_raw_parts_mut(base.add(BUFFER_DATA), len));
            }
            swap.generations[index].store(*generation, Release);
            match swap.publish(self.back) {
                Some(back) => {
                    self.back = back;
                    true
                }
                None => false,
            }
        }
    }

    /// The reader's side of a [`Swap`]: the buffer it holds and the mappings it opened, by generation.
    pub struct SwapReader {
        kind: &'static str,
        front: u32,
        views: [Option<(u32, View)>; 3],
    }

    impl SwapReader {
        pub fn new(kind: &'static str) -> Self {
            Self { kind, front: Swap::READER_FIRST, views: [None, None, None] }
        }

        /// The bytes the writer handed over last; `None` when nothing came since, or its buffer cannot be opened.
        pub fn take(&mut self, swap: &Swap, names: &SessionNames) -> Option<&[u8]> {
            self.front = swap.take(self.front)?;
            let index = self.front as usize;
            let generation = swap.generations[index].load(Acquire);
            if self.views[index].as_ref().is_none_or(|(known, _)| *known != generation) {
                self.views[index] = open_view(&name(names, self.kind, self.front, generation), FILE_MAP_READ, 0).map(|view| (generation, view));
            }
            let (_, view) = self.views[index].as_ref()?;
            let base = view.view.Value.cast::<u8>().cast_const();
            let len = usize::try_from(unsafe { base.cast::<u64>().read() }).ok()?;
            BUFFER_DATA.checked_add(len).filter(|end| *end <= view.len)?;
            Some(unsafe { std::slice::from_raw_parts(base.add(BUFFER_DATA), len) })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::AtomicU32;

        #[test]
        fn a_buffer_whose_head_names_more_than_it_maps_is_not_read() {
            let names = SessionNames { pid: std::process::id(), holder: std::process::id(), session: 0xbad0 };
            let swap = Swap { middle: AtomicU32::new(0), generations: Default::default() };
            swap.reset();
            let mut writer = SwapWriter::new("garbage");
            let mut reader = SwapReader::new("garbage");
            assert!(writer.publish(&swap, &names, 3, |out| out.copy_from_slice(b"abc")));
            assert_eq!(reader.take(&swap, &names), Some(&b"abc"[..]));
            for len in [u64::MAX, (FIRST_CAPACITY - BUFFER_DATA + 1) as u64, u64::MAX - BUFFER_DATA as u64 + 1] {
                let back = writer.back as usize;
                assert!(writer.publish(&swap, &names, 0, |_| {}));
                let (_, view, _) = writer.buffers[back].as_ref().unwrap();
                unsafe { view.view.Value.cast::<u64>().write(len) };
                assert_eq!(reader.take(&swap, &names), None, "{len}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::input_button;

    fn ring() -> Box<EventRing> {
        unsafe { Box::new_zeroed().assume_init() }
    }

    fn key(code: u32) -> InputEvent {
        InputEvent { kind: input_kind::KEY_DOWN, key: code, ..InputEvent::default() }
    }

    #[test]
    fn the_blocks_have_one_layout_in_both_bit_widths() {
        assert_eq!(std::mem::size_of::<EventEntry>(), 256);
        assert_eq!(std::mem::size_of::<EventRing>(), 64 + EVENTS * 256);
        assert_eq!(std::mem::size_of::<Place>(), 64);
        assert_eq!(std::mem::size_of::<SharedCursor>(), 56);
        assert_eq!(std::mem::size_of::<SharedTarget>(), 56);
        assert_eq!(std::mem::size_of::<OverlayBlock>(), 128);
        assert_eq!(std::mem::size_of::<Announce>(), 16);
        assert_eq!(std::mem::size_of::<ListHead>(), 168);
        assert_eq!(std::mem::size_of::<ImageEntry>(), ImageEntry::BYTES);
    }

    #[test]
    fn a_swap_hands_the_reader_the_newest_buffer_whole() {
        let swap = Swap { middle: AtomicU32::new(0), generations: Default::default() };
        swap.reset();
        let (mut back, mut front) = (Swap::WRITER_FIRST, Swap::READER_FIRST);
        assert_eq!(swap.take(front), None);
        let first = back;
        back = swap.publish(back).unwrap();
        let second = back;
        back = swap.publish(back).unwrap();
        front = swap.take(front).unwrap();
        assert_eq!(front, second);
        assert_eq!(swap.take(front), None);
        assert_ne!(back, front);
        let third = back;
        back = swap.publish(back).unwrap();
        assert_ne!(back, front);
        assert_eq!(swap.take(front), Some(third));
        assert!(first != second && second != third);
    }

    #[test]
    fn a_middle_that_holds_no_buffer_hands_over_none() {
        let swap = Swap { middle: AtomicU32::new(FRESH | 3), generations: Default::default() };
        assert_eq!(swap.take(Swap::READER_FIRST), None);
        swap.middle.store(3, Relaxed);
        assert_eq!(swap.publish(Swap::WRITER_FIRST), None);
    }

    #[test]
    fn a_chat_ring_hands_every_line_whole_in_order_and_takes_a_line_only_when_there_is_room_for_it() {
        let ring: Box<ChatRing> = unsafe { Box::new_zeroed().assume_init() };
        let line = |index: usize| ChatLine { kind: 2, player: index as u32 % 8, text: vec![b'a' + (index % 26) as u8; index % 300] };
        assert_eq!(ring.take(), None);
        let (mut pushed, mut taken) = (0, 0);
        for _ in 0..20 {
            while ring.push(&line(pushed)) {
                pushed += 1;
            }
            assert!(ring.written.load(Relaxed) - ring.read.load(Relaxed) + ChatRing::bytes_of(line(pushed).text.len()) as u64 > CHAT_BYTES as u64);
            for _ in 0..pushed - taken - 3 {
                assert_eq!(ring.take(), Some(line(taken)));
                taken += 1;
            }
        }
        while let Some(read) = ring.take() {
            assert_eq!(read, line(taken));
            taken += 1;
        }
        assert_eq!(taken, pushed);
        assert!(ring.written.load(Relaxed) > 4 * CHAT_BYTES as u64, "the lines went round the ring");
    }

    #[test]
    fn a_reader_takes_events_in_order_and_counts_the_ones_it_lost() {
        let ring = ring();
        let mut reader = EventReader::new(&ring);
        let mut out = [InputEvent::default(); 8];
        let mut text = String::new();
        assert_eq!(reader.read(&ring, &mut out, &mut text), (0, 0));
        for code in 0..3 {
            ring.push(&key(code), "");
        }
        assert_eq!(reader.read(&ring, &mut out, &mut text), (3, 0));
        assert_eq!(out[..3].iter().map(|event| event.key).collect::<Vec<_>>(), [0, 1, 2]);
        for code in 0..EVENTS as u32 + 10 {
            ring.push(&key(code), "");
        }
        let (count, lost) = reader.read(&ring, &mut out, &mut text);
        assert_eq!((count, lost), (8, 10));
        assert_eq!(out[0].key, 10);
        let mut all = vec![InputEvent::default(); EVENTS];
        assert_eq!(reader.read(&ring, &mut all, &mut text), (EVENTS - 8, 0));
        assert_eq!(all[EVENTS - 9].key, EVENTS as u32 + 9);
    }

    #[test]
    fn an_event_with_text_ends_the_batch_and_its_text_comes_whole_at_any_length() {
        let ring = ring();
        let mut reader = EventReader::new(&ring);
        let update = InputEvent { kind: input_kind::IME_UPDATE, ..InputEvent::default() };
        let result = InputEvent { kind: input_kind::IME_RESULT, ..InputEvent::default() };
        let long = "가".repeat(EVENT_TEXT * 40);
        ring.push(&key(1), "");
        ring.push(&update, "한글");
        ring.push(&result, &long);
        ring.push(&key(2), "");
        ring.push(&result, &"a".repeat(EVENT_TEXT * EVENTS + 1));
        ring.push(&key(3), "");
        let (mut out, mut text) = ([InputEvent::default(); 8], String::new());
        assert_eq!(reader.read(&ring, &mut out, &mut text), (2, 1), "the text no ring holds is lost, and counted");
        assert_eq!(text, "한글");
        assert_eq!(reader.read(&ring, &mut out, &mut text), (1, 0));
        assert_eq!(text, long);
        assert_eq!(reader.read(&ring, &mut out, &mut text), (2, 0));
        assert_eq!([out[0].key, out[1].key], [2, 3]);
    }

    #[test]
    fn a_text_written_over_before_it_was_read_is_lost() {
        let ring = ring();
        let mut reader = EventReader::new(&ring);
        let result = InputEvent { kind: input_kind::IME_RESULT, ..InputEvent::default() };
        ring.push(&result, &"a".repeat(EVENT_TEXT * 3));
        for code in 0..EVENTS as u32 - 2 {
            ring.push(&key(code), "");
        }
        let mut all = vec![InputEvent::default(); EVENTS];
        let mut text = String::new();
        let (count, lost) = reader.read(&ring, &mut all, &mut text);
        assert_eq!((count, lost), (EVENTS - 2, 1));
        assert_eq!(all[0].key, 0);
    }

    #[test]
    fn a_replies_mapping_gives_as_many_states_as_it_counts_and_maps() {
        let mut words = vec![0u64; replies_bytes(4) / 8];
        words[0] = 4;
        let base = words.as_ptr().cast::<u8>();
        assert_eq!(unsafe { replies(base, replies_bytes(4)) }.len(), 4);
        assert_eq!(unsafe { replies(base, replies_bytes(2)) }.len(), 2);
        words[0] = u64::MAX;
        assert_eq!(unsafe { replies(words.as_ptr().cast(), replies_bytes(4)) }.len(), 4);
    }

    #[test]
    fn tables_come_back_as_they_were_written() {
        let tables = Tables {
            hidden: 3,
            filter: Some(FilterEntry { kind: 1, strength: 0.5, params: [0.1, 0.2, 0.3, 0.4] }),
            fonts: vec![
                FontEntry {
                    number: 1,
                    source: font_source::SYSTEM,
                    game_font: 0,
                    size: 18.5,
                    weight: 700,
                    italic: true,
                    name: "Segoe UI".to_owned(),
                },
                FontEntry { number: 4, source: font_source::GAME, game_font: 2, size: 20.0, weight: 400, italic: false, name: String::new() },
                FontEntry {
                    number: 9,
                    source: font_source::SYSTEM,
                    game_font: 0,
                    size: 12.0,
                    weight: 400,
                    italic: false,
                    name: "맑은 고딕".to_owned(),
                },
            ],
            images: vec![ImageEntry {
                place: 2,
                token: 7,
                number: 5,
                source: image_source::SHARED,
                width: 4,
                height: 3,
                flags: 1,
                padding: 0,
                handle: 0x1234_5678_9abc,
            }],
            capture: Some(Capture { flags: capture::WATCH, resolution: 1, rects: vec![[0, 1, 2, 3], [-4, -5, 60, 70]] }),
            tints: vec![
                TintEntry {
                    target: 1,
                    id: 0x0002_0001,
                    multiply: [1.0, 0.2, 0.2, 1.0],
                    player_color: Some([0.0, 0.0, 1.0, 1.0]),
                    ..TintEntry::default()
                },
                TintEntry {
                    target: 3,
                    id: 2,
                    name: "StatData".to_owned(),
                    area: [0.25, 0.0, 0.5, 1.0],
                    parts: 1 << 15,
                    multiply: [2.0, 2.0, 2.0, 0.5],
                    player_color: None,
                },
            ],
            cursor_scale: Some((2.5, [0.5, 0.5])),
            cursor_watch: true,
            target_watch: vec![
                TargetKey { kind: 1, target_box: 1, id: 0x0001_0005, name: String::new() },
                TargetKey { kind: 3, target_box: 0, id: 1, name: "Minimap".to_owned() },
            ],
            targets_generation: 3,
            replies_generation: 2,
            world_share: Some(1.0),
            unexplored_shade: Some(0.25),
            panels: vec![
                PanelEntry { panel: "OptionsPanel".to_owned(), html: b"<script src=\"x.js\"></script>".to_vec() },
                PanelEntry { panel: "A".to_owned(), html: "<p>한</p>".as_bytes().to_vec() },
            ],
            hidden_controls: vec![("idd_options_popup".to_owned(), 2), ("minimap".to_owned(), 0), ("x".to_owned(), -32768)],
            chat_generation: 4,
        };
        let bytes = tables.encode();
        let mut read = Tables::default();
        for (kind, body) in Tables::records(&bytes) {
            match kind {
                table::HIDDEN => read.hidden = Tables::hidden(body),
                table::FILTER => read.filter = Tables::filter(body),
                table::FONTS => read.fonts = Tables::fonts(body),
                table::IMAGES => read.images = Tables::images(body),
                table::CAPTURE => read.capture = Tables::capture(body),
                table::TINTS => read.tints = Tables::tints(body),
                table::CURSOR_SCALE => read.cursor_scale = Tables::cursor_scale(body),
                table::CURSOR_WATCH => read.cursor_watch = true,
                table::TARGET_WATCH => (read.targets_generation, read.target_watch) = Tables::target_watch(body),
                table::REPLIES => read.replies_generation = Tables::replies(body),
                table::WORLD_SHARE => read.world_share = Tables::world_share(body),
                table::UNEXPLORED_SHADE => read.unexplored_shade = Tables::unexplored_shade(body),
                table::PANELS => read.panels = Tables::panels(body),
                table::HIDDEN_CONTROLS => read.hidden_controls = Tables::hidden_controls(body),
                table::CHAT => read.chat_generation = Tables::chat(body),
                _ => panic!("{kind}"),
            }
        }
        assert_eq!(read, tables);
        assert_eq!(Tables::records(&Tables::default().encode()).count(), 0);
        assert_eq!(Tables::records(&bytes[..bytes.len() - 1]).count(), 14, "a cut record ends them");
    }

    #[test]
    fn a_cursor_reads_back_as_the_render_wrote_it() {
        let shared: SharedCursor = unsafe { std::mem::zeroed() };
        assert_eq!(shared.read().map(|copy| copy.written), Some(0), "nothing written yet");
        let copy = CursorCopy {
            drawn: true,
            hidden: true,
            place: crate::scene::CursorPlace { render: [1.0, 2.0, 33.0, 34.0], game: [0.5, 1.0, 16.5, 17.0] },
            written: 9,
        };
        shared.write(&copy);
        assert_eq!(shared.read(), Some(copy));
        assert_eq!(shared.seq.load(Relaxed) % 2, 0);
    }
    #[test]
    fn a_target_reads_back_as_the_render_wrote_it() {
        let shared: SharedTarget = unsafe { std::mem::zeroed() };
        let copy = TargetCopy {
            shown: true,
            key: 4,
            place: crate::scene::CursorPlace { render: [10.0, 20.0, 30.0, 40.0], game: [5.0, 10.0, 15.0, 20.0] },
            written: 12,
        };
        shared.write(&copy);
        assert_eq!(shared.read(), Some(copy));
        assert_eq!(shared.seq.load(Relaxed) % 2, 0);
    }

    fn mouse(kind: u8, x: i32, y: i32) -> InputEvent {
        InputEvent { kind, button: input_button::LEFT, x, y, render_x: x as f32 * 2.0, render_y: y as f32 * 2.0, ..InputEvent::default() }
    }

    #[test]
    fn a_capture_takes_the_mouse_inside_its_rectangles_and_follows_a_drag_out_of_them() {
        use input_kind::*;
        let capture = Capture { flags: 0, resolution: crate::draw::resolution::GAME, rects: vec![[10, 10, 20, 20]] };
        let mut held = Held::default();
        assert_eq!(capture.take(&mouse(MOUSE_MOVE, 5, 5), &mut held), Taken::Pass);
        assert_eq!(capture.take(&mouse(MOUSE_MOVE, 10, 19), &mut held), Taken::Keep);
        assert_eq!(capture.take(&mouse(MOUSE_WHEEL, 10, 19), &mut held), Taken::Keep);
        assert_eq!(capture.take(&mouse(MOUSE_MOVE, 20, 10), &mut held), Taken::Pass);
        assert_eq!(capture.take(&mouse(MOUSE_DOWN, 15, 15), &mut held), Taken::Keep);
        assert_eq!(capture.take(&mouse(MOUSE_MOVE, 300, 300), &mut held), Taken::Keep);
        assert_eq!(capture.take(&mouse(MOUSE_UP, 300, 300), &mut held), Taken::Keep);
        assert_eq!(capture.take(&mouse(MOUSE_MOVE, 300, 300), &mut held), Taken::Pass);
        assert_eq!(capture.take(&mouse(MOUSE_DOWN, 300, 300), &mut held), Taken::Pass);
        assert_eq!(capture.take(&mouse(MOUSE_UP, 15, 15), &mut held), Taken::Pass);
        assert_eq!(capture.take(&key(65), &mut held), Taken::Pass);
        assert_eq!(capture.take(&mouse(FOCUS_LOST, 0, 0), &mut held), Taken::Watch);

        let render = Capture { flags: capture::WATCH, resolution: crate::draw::resolution::RENDER, rects: vec![[20, 20, 40, 40]] };
        assert_eq!(render.take(&mouse(MOUSE_DOWN, 10, 10), &mut held), Taken::Keep);
        assert_eq!(render.take(&mouse(MOUSE_UP, 10, 10), &mut held), Taken::Keep);
        assert_eq!(render.take(&mouse(MOUSE_DOWN, 30, 30), &mut held), Taken::Watch);
        let unknown = InputEvent { render_x: f32::NAN, render_y: f32::NAN, ..mouse(MOUSE_MOVE, 10, 10) };
        assert_eq!(render.take(&unknown, &mut held), Taken::Watch);
    }

    #[test]
    fn a_capture_of_the_keyboard_or_the_mouse_takes_all_of_it() {
        use input_kind::*;
        let mut held = Held::default();
        let keyboard = Capture { flags: capture::KEYBOARD, ..Capture::default() };
        for kind in [KEY_DOWN, KEY_UP, CHAR, IME_START, IME_UPDATE, IME_RESULT, IME_END] {
            assert_eq!(keyboard.take(&InputEvent { kind, ..InputEvent::default() }, &mut held), Taken::Keep, "{kind}");
        }
        assert_eq!(keyboard.take(&mouse(MOUSE_DOWN, 1, 1), &mut held), Taken::Pass);
        let pointer = Capture { flags: capture::MOUSE, ..Capture::default() };
        assert_eq!(pointer.take(&mouse(MOUSE_WHEEL, 600, 400), &mut held), Taken::Keep);
        assert_eq!(pointer.take(&key(1), &mut held), Taken::Pass);
        assert_eq!(pointer.take(&mouse(MOUSE_LEAVE, 0, 0), &mut held), Taken::Watch);
    }

    #[test]
    fn a_drag_ends_at_the_capture_that_took_its_press_when_another_takes_the_whole_mouse_meanwhile() {
        use input_kind::*;
        let dragging = Capture { flags: 0, resolution: crate::draw::resolution::GAME, rects: vec![[0, 0, 10, 10]] };
        let grabbing = Capture { flags: capture::MOUSE, ..Capture::default() };
        let (mut drag_held, mut grab_held) = (Held::default(), Held::default());
        assert_eq!(dragging.take(&mouse(MOUSE_DOWN, 5, 5), &mut drag_held), Taken::Keep);
        assert_eq!(grabbing.take(&mouse(MOUSE_MOVE, 50, 50), &mut grab_held), Taken::Keep);
        assert_eq!(grabbing.take(&mouse(MOUSE_UP, 50, 50), &mut grab_held), Taken::Pass, "the press came before its capture");
        assert_eq!(dragging.take(&mouse(MOUSE_UP, 50, 50), &mut drag_held), Taken::Keep);
        assert_eq!(drag_held, Held::default());
        assert_eq!(grabbing.take(&mouse(MOUSE_DOWN, 50, 50), &mut grab_held), Taken::Keep);
        assert_eq!(grabbing.take(&mouse(MOUSE_UP, 50, 50), &mut grab_held), Taken::Keep);
    }

    #[test]
    fn a_key_that_went_down_to_the_game_comes_up_in_the_game_and_one_taken_comes_up_in_the_capture() {
        use input_kind::*;
        let event = |kind, code, repeat| InputEvent { kind, key: code, repeat, ..InputEvent::default() };
        let (keyboard, nothing) = (Capture { flags: capture::KEYBOARD, ..Capture::default() }, Capture::default());
        let mut held = Held::default();
        assert_eq!(nothing.take(&event(KEY_DOWN, 0x41, 0), &mut held), Taken::Pass);
        assert_eq!(keyboard.take(&event(KEY_DOWN, 0x41, 1), &mut held), Taken::Pass, "the game's press repeats in the game");
        assert_eq!(keyboard.take(&event(KEY_UP, 0x41, 0), &mut held), Taken::Pass);
        assert_eq!(keyboard.take(&event(KEY_DOWN, 0x79, 0), &mut held), Taken::Keep, "a system key is taken like any other");
        assert_eq!(keyboard.take(&event(KEY_DOWN, 0x79, 1), &mut held), Taken::Keep);
        assert_eq!(nothing.take(&event(KEY_UP, 0x79, 0), &mut held), Taken::Keep, "the capture's press ends in it");
        assert_eq!(nothing.take(&event(KEY_UP, 0x79, 0), &mut held), Taken::Pass);
        assert_eq!(keyboard.take(&event(KEY_DOWN, 0xff, 0), &mut held), Taken::Keep);
        assert_eq!(keyboard.take(&mouse(FOCUS_LOST, 0, 0), &mut held), Taken::Watch);
        assert_eq!(held, Held::default());
        assert_eq!(keyboard.take(&event(KEY_UP, 0xff, 0), &mut held), Taken::Pass);
    }
}
