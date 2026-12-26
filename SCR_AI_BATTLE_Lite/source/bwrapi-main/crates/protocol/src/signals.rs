//! What a session of another process and the in-game DLL share for game events and sounds. A session makes a line of
//! its own (`EventLine`), names it to the DLL through the game's signal mailslot, and sends there, as whole messages in
//! the order it makes them, the event kinds it follows, the sounds it hands over in mappings of its own, its rules on the
//! game's sounds, and its plays and stops; the DLL writes the events of the session's kinds to the line. The DLL's block
//! (`SignalBlock`) tells only its version. Neither side waits for the other: a line the reader did not empty in time
//! loses its oldest entries, and the reader counts them.

use std::cell::UnsafeCell;
use std::mem::size_of;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{fence, AtomicU32, AtomicU64};

use bwrapi_engine::events::GameEvent;
use bwrapi_engine::layout_of;
use bwrapi_engine::shape::Shape;

/// The events a line holds that its reader has not taken; older ones are lost, and counted.
pub const LINE_EVENTS: usize = 1024;
/// Where a sound mapping's bytes start after their length.
pub const SOUND_DATA: usize = 64;

/// Raised by hand when the protocol changes while the shape below does not.
const PROTOCOL: usize = 3;

pub const SIGNALS_VERSION: u32 = Shape::START
    .number(PROTOCOL)
    .numbers(&[LINE_EVENTS, SOUND_DATA, SIGNAL_BYTES])
    .numbers(layout_of!(SignalBlock: version))
    .numbers(layout_of!(GameEvent: size, kind, match_id, game_frame, unit, other_unit, player, other_player, type_id, value, x, y))
    .numbers(layout_of!(LineEntry: seq, event))
    .numbers(layout_of!(EventLine: written, entries))
    .numbers(layout_of!(Signal: kind, flags, owner, session, mask, number, token, bytes, voice, action, sound, value, pan))
    .version();

/// Made by the in-game DLL as `Local\bwrapi_game_signals_<pid>`.
#[repr(C, align(64))]
pub struct SignalBlock {
    pub version: AtomicU32,
}

/// `Signal::kind` values.
pub mod signal {
    /// The session made its line.
    pub const OPEN: u32 = 1;
    /// It follows the event kinds of `mask`.
    pub const EVENTS: u32 = 2;
    /// It hands over the sound `number`, `bytes` long, in the mapping `token`; 0 bytes drops the sound.
    pub const SOUND: u32 = 3;
    /// It sets its rule `action` on the game sound `number`.
    pub const RULE: u32 = 4;
    /// It plays its sound `sound` as the voice `voice`.
    pub const PLAY: u32 = 5;
    /// It stops the voice `voice`, or every voice of the session for [`super::ALL_VOICES`].
    pub const STOP: u32 = 6;
    pub const CLOSE: u32 = 7;
}

/// A message of a session to the game's signal mailslot. Every field is a number, so any bytes of its size are one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Signal {
    pub kind: u32,
    pub flags: u32,
    /// The session's process (see `owner`) and its number there.
    pub owner: u64,
    pub session: u64,
    pub mask: u64,
    pub number: u32,
    pub token: u32,
    pub bytes: u32,
    pub voice: u32,
    pub action: u32,
    pub sound: u32,
    pub value: f32,
    pub pan: f32,
}

const SIGNAL_BYTES: usize = size_of::<Signal>();
const _: () = assert!(SIGNAL_BYTES == 4 * 8 + 8 * 4);

impl Signal {
    pub fn bytes(&self) -> [u8; SIGNAL_BYTES] {
        unsafe { std::mem::transmute_copy(self) }
    }

    pub fn of(bytes: &[u8]) -> Option<Self> {
        (bytes.len() == SIGNAL_BYTES).then(|| unsafe { bytes.as_ptr().cast::<Self>().read_unaligned() })
    }
}

/// The voice number that names every voice of a session; voices are numbered from 1 and never take it.
pub const ALL_VOICES: u32 = u32::MAX;

/// The voice number after `last`, 0 before the first.
pub const fn next_voice(last: u32) -> u32 {
    last % (ALL_VOICES - 1) + 1
}

/// `Signal::flags` bits of a play.
pub mod play_flag {
    pub const LOOP: u32 = 1;
}

/// `RuleEntry::action` values.
pub mod rule_action {
    pub const NONE: u32 = 0;
    pub const MUTE: u32 = 1;
    pub const VOLUME: u32 = 2;
    pub const REPLACE: u32 = 3;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RuleEntry {
    pub game_sound: u32,
    pub action: u32,
    pub value: f32,
    pub sound: u32,
}

#[repr(C)]
pub struct LineEntry {
    pub seq: AtomicU64,
    pub event: UnsafeCell<GameEvent>,
}

/// The events one writer at a time queues for one reader.
#[repr(C, align(64))]
pub struct EventLine {
    pub written: AtomicU64,
    pub entries: [LineEntry; LINE_EVENTS],
}

unsafe impl Sync for EventLine {}

impl EventLine {
    pub fn push(&self, event: &GameEvent) {
        let at = self.written.load(Relaxed);
        let entry = &self.entries[at as usize % LINE_EVENTS];
        entry.seq.store(0, Relaxed);
        fence(Release);
        unsafe { entry.event.get().write_volatile(*event) };
        entry.seq.store(at + 1, Release);
        self.written.store(at + 1, Release);
    }
}

/// The reader's place in a line.
pub struct LineReader {
    next: u64,
}

impl LineReader {
    /// Reads the events that come from now on.
    pub fn new(line: &EventLine) -> Self {
        Self { next: line.written.load(Acquire) }
    }

    /// Takes up to `out.len()` events in order: the count, and the events lost before them.
    pub fn read(&mut self, line: &EventLine, out: &mut [GameEvent]) -> (usize, u64) {
        let (mut count, mut lost) = (0, 0);
        while count < out.len() {
            let written = line.written.load(Acquire);
            if self.next >= written {
                break;
            }
            if written - self.next > LINE_EVENTS as u64 {
                lost += written - LINE_EVENTS as u64 - self.next;
                self.next = written - LINE_EVENTS as u64;
            }
            let entry = &line.entries[self.next as usize % LINE_EVENTS];
            let before = entry.seq.load(Acquire);
            let event = unsafe { entry.event.get().read_volatile() };
            fence(Acquire);
            let number = self.next;
            self.next += 1;
            if before != number + 1 || entry.seq.load(Relaxed) != before {
                lost += 1;
                continue;
            }
            out[count] = event;
            count += 1;
        }
        (count, lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zeroed<T>() -> Box<T> {
        unsafe { Box::<T>::new_zeroed().assume_init() }
    }

    fn event(kind: u32) -> GameEvent {
        GameEvent::new(kind, 1, 2)
    }

    #[test]
    fn the_shared_shapes_have_one_layout_in_both_bit_widths() {
        assert_eq!(size_of::<GameEvent>(), 56);
        assert_eq!(size_of::<LineEntry>(), 64);
        assert_eq!(std::mem::offset_of!(Signal, mask), 24);
        assert_eq!(std::mem::offset_of!(Signal, pan), 60);
    }

    #[test]
    fn a_signal_travels_as_its_bytes() {
        let play = Signal { kind: signal::PLAY, owner: 1 << 40 | 9, session: 3, sound: 7, voice: 2, value: 0.5, pan: -1.0, ..Signal::default() };
        assert_eq!(Signal::of(&play.bytes()), Some(play));
        assert_eq!(Signal::of(&play.bytes()[1..]), None);
    }

    #[test]
    fn a_line_reader_takes_events_in_order_and_counts_the_ones_it_lost() {
        let line = zeroed::<EventLine>();
        let mut reader = LineReader::new(&line);
        let mut out = [GameEvent::default(); 8];
        assert_eq!(reader.read(&line, &mut out), (0, 0));
        for kind in 0..3 {
            line.push(&event(kind));
        }
        assert_eq!(reader.read(&line, &mut out), (3, 0));
        assert_eq!(out[..3].iter().map(|event| event.kind).collect::<Vec<_>>(), [0, 1, 2]);
        for kind in 0..LINE_EVENTS as u32 + 10 {
            line.push(&event(kind));
        }
        assert_eq!(reader.read(&line, &mut out), (8, 10));
        assert_eq!(out[0].kind, 10);
    }
}
