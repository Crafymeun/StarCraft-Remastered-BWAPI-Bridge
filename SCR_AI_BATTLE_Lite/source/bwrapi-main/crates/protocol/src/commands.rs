//! Command lanes: each producer writes into a lane of its own, a mapping it makes and names to the game through the
//! game's command mailslot, so any number of producers submit and one that stops anywhere leaves the other lanes and the
//! game running. A lane is a ring of records of any size: a record shows once the lane's tail passes it, and `pending`
//! tells the game thread that a lane moved. A record larger than half its lane goes into a new lane of its own size,
//! which the game drains after the old one. A producer keeps a lane mapped until the game took it. Results sit in a ring keyed by command id, each in one word with the round of
//! its id.

use std::mem::size_of;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU32, AtomicU64};

use bwrapi_engine::command::{outcome, Refusal, UnitCommand};
use bwrapi_engine::layout_of;
use bwrapi_engine::shape::Shape;
use bwrapi_engine::CommandBasis;

use crate::Lookup;

/// Raised by hand when the protocol changes while the shape below does not.
const PROTOCOL: usize = 2;

/// Stored in the block by the game and compared by a producer: any change of a size, a field place or a count of the block makes it differ.
pub const COMMANDS_VERSION: u32 = with_refusals(Shape::START)
    .number(PROTOCOL)
    .numbers(&[RESULTS_KEPT, ANNOUNCED_BYTES, RECORD_SIZE_BYTES])
    .numbers(&[FLAG_QUEUED as usize, FLAG_KEEP_SELECTION as usize, FLAG_MATCH_BOUND as usize, FLAG_AS_GROUP as usize])
    .numbers(&[outcome::OK as usize, outcome::FAILED as usize, outcome::UNAVAILABLE as usize, outcome::NOT_EXECUTED as usize])
    .numbers(layout_of!(CommandHead: id, kind, flags, type_id, slot, x, y, target, shades, width, height, unit_count, text_len, game_frame, match_id))
    .numbers(layout_of!(ResultSlot: id, outcome))
    .numbers(layout_of!(ProducerSide: tail))
    .numbers(layout_of!(ConsumerSide: head))
    .numbers(layout_of!(LaneHeader: producer, consumer, capacity, taken))
    .numbers(layout_of!(CommandsBlock: version, match_serial, next_id, pending, results))
    .version();

/// A build that names its refusals otherwise hands out other sentences for the same numbers.
const fn with_refusals(mut shape: Shape) -> Shape {
    let mut at = 0;
    while at < Refusal::ALL.len() {
        shape = shape.text(Refusal::ALL[at].text()).number(Refusal::ALL[at].state() as usize);
        at += 1;
    }
    shape
}

/// The results of the newest commands; an older one reads `Expired`.
pub const RESULTS_KEPT: usize = 1024;
/// The record bytes of a producer's first lane.
pub const LANE_BYTES: usize = 1 << 20;

const FLAG_QUEUED: u32 = 1;
const FLAG_KEEP_SELECTION: u32 = 2;
const FLAG_MATCH_BOUND: u32 = 4;
const FLAG_AS_GROUP: u32 = 8;

/// A record: its size in bytes, its head, its units and its text padded to the size's unit. A size of 0 says the records
/// go on at the start of the lane.
const RECORD_SIZE_BYTES: usize = size_of::<u64>();
const GO_TO_START: u64 = 0;

/// A record but its units and text.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommandHead {
    pub id: u64,
    pub kind: u32,
    pub flags: u32,
    pub type_id: u32,
    pub slot: u32,
    pub x: i32,
    pub y: i32,
    pub target: u64,
    pub shades: u64,
    pub width: i32,
    pub height: i32,
    pub unit_count: u32,
    pub text_len: u32,
    pub game_frame: u32,
    pub match_id: u32,
}

/// The bytes a record of `units` units and `text` text bytes takes in a lane.
pub fn record_bytes(units: usize, text: usize) -> usize {
    RECORD_SIZE_BYTES + size_of::<CommandHead>() + units * size_of::<u64>() + text.next_multiple_of(RECORD_SIZE_BYTES)
}

/// A record the game thread took from a lane.
#[derive(Debug)]
pub struct DrainedCommand {
    head: CommandHead,
    pub units: Vec<u64>,
    pub text: Vec<u8>,
}

impl std::ops::Deref for DrainedCommand {
    type Target = CommandHead;

    fn deref(&self) -> &CommandHead {
        &self.head
    }
}

impl DrainedCommand {
    pub fn command(&self) -> UnitCommand<'_> {
        unit_command(&self.head, &self.units, &self.text)
    }
}

pub fn runs_in(record: &CommandHead, serial: u32) -> bool {
    record.flags & FLAG_MATCH_BOUND == 0 || record.match_id == serial
}

/// Both the game thread and producers write results, so a result and the round of its id share one word: a writer never
/// puts an older result over a newer one, and a reader takes only its own id's.
#[repr(C)]
pub struct ResultSlot {
    /// The newest id that ended or ends here.
    pub id: AtomicU64,
    /// The state, the `Refusal` plus one (0 for a command that ran), the frame and the round; 0 before any result.
    pub outcome: AtomicU64,
}

const _: () = assert!(outcome::NOT_EXECUTED < 1 << 8 && Refusal::ALL.len() < (1 << 8) - 1);

fn round(id: u64) -> u64 {
    (id / RESULTS_KEPT as u64) & 0xFFFF
}

fn round_of(packed: u64) -> u64 {
    packed >> 48
}

/// Rounds wrap, so a round is ahead of another within half their range.
fn ahead(round: u64, of: u64) -> bool {
    (round.wrapping_sub(of) & 0xFFFF) as u16 as i16 > 0
}

/// What became of a command that ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub state: u32,
    pub frame: u32,
    pub refusal: Option<Refusal>,
}

#[repr(C, align(64))]
pub struct ProducerSide {
    pub tail: AtomicU64,
}

#[repr(C, align(64))]
pub struct ConsumerSide {
    pub head: AtomicU64,
}

/// The start of a lane's mapping; its records follow.
#[repr(C)]
pub struct LaneHeader {
    pub producer: ProducerSide,
    pub consumer: ConsumerSide,
    /// The record bytes, a multiple of the record size's unit.
    pub capacity: AtomicU64,
    /// Set by the game once it maps the lane: until then the mapping lives only in its producer's process.
    pub taken: AtomicU32,
}

/// The bytes of a lane's mapping with `capacity` record bytes.
pub fn lane_bytes(capacity: usize) -> usize {
    size_of::<LaneHeader>() + capacity
}

/// The capacity of a new lane that takes a record of `record` bytes.
pub fn lane_capacity(record: usize) -> usize {
    LANE_BYTES.max(record.saturating_mul(2).next_power_of_two())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Push {
    Pushed,
    Full,
    /// The record takes more than half the lane: it goes into a larger one.
    TooLarge,
}

/// A lane mapped in this process.
pub struct Lane {
    header: *const LaneHeader,
    records: *mut u8,
    capacity: usize,
}

// The lane's words are atomics, and its records are written before the tail that shows them.
unsafe impl Send for Lane {}
unsafe impl Sync for Lane {}

impl Lane {
    /// A new lane over `lane_bytes(capacity)` zeroed bytes at `base`.
    ///
    /// # Safety
    /// `base` is 64-byte aligned and maps those bytes while the lane is used.
    pub unsafe fn new(base: *mut u8, capacity: usize) -> Self {
        let header = base.cast::<LaneHeader>();
        (*header).capacity.store(capacity as u64, Release);
        Self { header, records: base.add(size_of::<LaneHeader>()), capacity }
    }

    /// The lane a producer made over the `len` bytes at `base`; `None` when its capacity does not fit them.
    ///
    /// # Safety
    /// `base` is 64-byte aligned and maps `len` bytes, at least a `LaneHeader`, while the lane is used.
    pub unsafe fn at(base: *mut u8, len: usize) -> Option<Self> {
        let header = base.cast::<LaneHeader>();
        let capacity = usize::try_from((*header).capacity.load(Acquire)).ok()?;
        let fits = capacity >= lane_capacity(0) && capacity % RECORD_SIZE_BYTES == 0 && lane_bytes(capacity) <= len;
        fits.then(|| Self { header, records: base.add(size_of::<LaneHeader>()), capacity })
    }

    fn header(&self) -> &LaneHeader {
        unsafe { &*self.header }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The lane's producer only. `text` is the text `head` came from (see `head_of`).
    pub fn push(&self, head: &CommandHead, units: &[u64], text: &[u8]) -> Push {
        assert!(units.len() == head.unit_count as usize && text.len() == head.text_len as usize, "a record is as long as its head says");
        let size = record_bytes(units.len(), text.len());
        if size > self.capacity / 2 {
            return Push::TooLarge;
        }
        let header = self.header();
        let tail = header.producer.tail.load(Relaxed);
        let at = (tail % self.capacity as u64) as usize;
        let skip = if size > self.capacity - at { self.capacity - at } else { 0 };
        if tail - header.consumer.head.load(Acquire) + (skip + size) as u64 > self.capacity as u64 {
            return Push::Full;
        }
        unsafe {
            if skip > 0 {
                self.records.add(at).cast::<u64>().write_unaligned(GO_TO_START);
            }
            let mut place = self.records.add((at + skip) % self.capacity);
            for (bytes, length) in [
                ((&(size as u64) as *const u64).cast::<u8>(), RECORD_SIZE_BYTES),
                ((head as *const CommandHead).cast::<u8>(), size_of::<CommandHead>()),
                (units.as_ptr().cast::<u8>(), std::mem::size_of_val(units)),
                (text.as_ptr(), text.len()),
            ] {
                std::ptr::copy_nonoverlapping(bytes, place, length);
                place = place.add(length);
            }
        }
        header.producer.tail.store(tail + (skip + size) as u64, Release);
        Push::Pushed
    }

    /// The game thread only: takes every record shown so far, in order. A record its producer wrote past the lane's
    /// bounds ends the lane's records shown so far.
    pub fn drain(&self, into: &mut Vec<DrainedCommand>) {
        let header = self.header();
        let mut head = header.consumer.head.load(Relaxed);
        let tail = header.producer.tail.load(Acquire);
        if tail.wrapping_sub(head) > self.capacity as u64 {
            head = tail;
        }
        while head < tail {
            let at = (head % self.capacity as u64) as usize;
            let size = unsafe { self.records.add(at).cast::<u64>().read_unaligned() };
            if size == GO_TO_START {
                head += (self.capacity - at) as u64;
                continue;
            }
            match self.record_at(at, size, tail - head) {
                Some(record) => into.push(record),
                None => {
                    head = tail;
                    break;
                }
            }
            head += size;
        }
        header.consumer.head.store(head, Release);
    }

    fn record_at(&self, at: usize, size: u64, shown: u64) -> Option<DrainedCommand> {
        let size = usize::try_from(size).ok().filter(|size| *size as u64 <= shown && at + size <= self.capacity)?;
        let base = unsafe { self.records.add(at + RECORD_SIZE_BYTES) };
        let head = unsafe { base.cast::<CommandHead>().read_unaligned() };
        let (units, text) = (head.unit_count as usize, head.text_len as usize);
        if record_bytes(units, text) != size {
            return None;
        }
        let units_at = unsafe { base.add(size_of::<CommandHead>()) };
        let units = (0..units).map(|unit| unsafe { units_at.cast::<u64>().add(unit).read_unaligned() }).collect::<Vec<_>>();
        let text = unsafe { std::slice::from_raw_parts(units_at.add(units.len() * size_of::<u64>()), text) }.to_vec();
        Some(DrainedCommand { head, units, text })
    }

    /// The game, once it maps the lane.
    pub fn take(&self) {
        self.header().taken.store(1, Release);
    }

    pub fn taken(&self) -> bool {
        self.header().taken.load(Acquire) != 0
    }

    pub fn is_drained(&self) -> bool {
        let header = self.header();
        header.consumer.head.load(Acquire) == header.producer.tail.load(Acquire)
    }
}

#[repr(C, align(64))]
pub struct CommandsBlock {
    pub version: AtomicU32,
    /// The BWGame root repeats across matches, so a command names its match by this count.
    pub match_serial: AtomicU32,
    pub next_id: AtomicU64,
    /// Set by a producer after it pushed and by the game when it takes a lane, cleared by the game thread before it drains.
    pub pending: AtomicU32,
    pub results: [ResultSlot; RESULTS_KEPT],
}

unsafe impl Sync for CommandsBlock {}

pub fn init(block: &CommandsBlock) {
    block.version.store(COMMANDS_VERSION, Release);
}

pub fn mark_pending(block: &CommandsBlock) {
    block.pending.store(1, Release);
}

pub fn has_commands(block: &CommandsBlock) -> bool {
    block.pending.load(Relaxed) != 0
}

/// Game thread only: whether a lane moved since the last call.
pub fn take_pending(block: &CommandsBlock) -> bool {
    has_commands(block) && block.pending.swap(0, Acquire) != 0
}

/// A message that names a mapping a process made to the game: its owner, its number among the owner's, and its size, or
/// 0 when the owner is done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Announced {
    pub owner: u64,
    pub number: u64,
    pub size: u64,
}

const ANNOUNCED_BYTES: usize = 3 * size_of::<u64>();

impl Announced {
    pub fn bytes(&self) -> [u8; ANNOUNCED_BYTES] {
        let mut bytes = [0; ANNOUNCED_BYTES];
        for (place, word) in bytes.chunks_exact_mut(8).zip([self.owner, self.number, self.size]) {
            place.copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }

    pub fn of(bytes: &[u8]) -> Option<Self> {
        let words: [u8; ANNOUNCED_BYTES] = bytes.try_into().ok()?;
        let word = |at: usize| u64::from_le_bytes(words[at..at + 8].try_into().expect("8 bytes"));
        Some(Self { owner: word(0), number: word(8), size: word(16) })
    }
}

pub fn publish_result(block: &CommandsBlock, id: u64, ended: Result<(), Refusal>, frame: u32) {
    let slot = &block.results[(id % RESULTS_KEPT as u64) as usize];
    if slot.id.fetch_max(id, Relaxed) > id {
        return;
    }
    let state = u64::from(ended.map_or_else(Refusal::state, |()| outcome::OK));
    let refusal = ended.err().map_or(0, |refusal| refusal as u64 + 1);
    let packed = state | refusal << 8 | u64::from(frame) << 16 | round(id) << 48;
    let _ = slot.outcome.fetch_update(Release, Relaxed, |held| (held == 0 || ahead(round(id), round_of(held))).then_some(packed));
}

/// A slot holds the newest id that ended there, so a newer id or round in the slot means this one's result was overwritten.
pub fn read_result(block: &CommandsBlock, id: u64) -> Lookup<Outcome> {
    if id == 0 || id > block.next_id.load(Acquire) {
        return Lookup::Unknown;
    }
    let slot = &block.results[(id % RESULTS_KEPT as u64) as usize];
    let held = slot.id.load(Relaxed);
    if held > id {
        return Lookup::Expired;
    }
    let packed = slot.outcome.load(Acquire);
    if held < id || packed == 0 || ahead(round(id), round_of(packed)) {
        return Lookup::Pending;
    }
    if round_of(packed) != round(id) {
        return Lookup::Expired;
    }
    Lookup::Kept(Outcome {
        state: packed as u8 as u32,
        frame: (packed >> 16) as u32,
        refusal: ((packed >> 8) as u8 as u32).checked_sub(1).and_then(Refusal::from_number),
    })
}

pub fn head_of(id: u64, basis: Option<CommandBasis>, command: &UnitCommand) -> Result<CommandHead, Refusal> {
    let text_len = u32::try_from(command.text.len()).map_err(|_| Refusal::TextLength)?;
    Ok(CommandHead {
        id,
        kind: command.kind,
        flags: if command.queued { FLAG_QUEUED } else { 0 }
            | if command.keep_selection { FLAG_KEEP_SELECTION } else { 0 }
            | if command.as_group { FLAG_AS_GROUP } else { 0 }
            | if basis.is_some() { FLAG_MATCH_BOUND } else { 0 },
        type_id: command.type_id,
        slot: command.slot,
        x: command.x,
        y: command.y,
        target: command.target,
        width: command.width,
        height: command.height,
        shades: command.shades,
        unit_count: command.units.len() as u32,
        text_len,
        game_frame: basis.map_or(0, |basis| basis.game_frame),
        match_id: basis.map_or(0, |basis| basis.match_id),
    })
}

pub fn unit_command<'a>(record: &CommandHead, units: &'a [u64], text: &'a [u8]) -> UnitCommand<'a> {
    UnitCommand {
        kind: record.kind,
        queued: record.flags & FLAG_QUEUED != 0,
        keep_selection: record.flags & FLAG_KEEP_SELECTION != 0,
        as_group: record.flags & FLAG_AS_GROUP != 0,
        type_id: record.type_id,
        slot: record.slot,
        x: record.x,
        y: record.y,
        target: record.target,
        width: record.width,
        height: record.height,
        shades: record.shades,
        units,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_engine::command;

    /// Too large to build on the stack.
    fn block() -> Box<CommandsBlock> {
        let layout = std::alloc::Layout::new::<CommandsBlock>();
        let block = unsafe { Box::from_raw(std::alloc::alloc_zeroed(layout).cast::<CommandsBlock>()) };
        init(&block);
        block
    }

    /// A lane over zeroed memory of its own, as a producer maps one.
    struct Owned {
        memory: *mut u8,
        bytes: usize,
        lane: Lane,
    }

    impl Owned {
        fn new(capacity: usize) -> Self {
            let bytes = lane_bytes(capacity);
            let memory = unsafe { std::alloc::alloc_zeroed(std::alloc::Layout::from_size_align(bytes, 64).unwrap()) };
            Self { memory, bytes, lane: unsafe { Lane::new(memory, capacity) } }
        }

        fn consumer(&self) -> Lane {
            unsafe { Lane::at(self.memory, self.bytes) }.unwrap()
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { std::alloc::dealloc(self.memory, std::alloc::Layout::from_size_align(self.bytes, 64).unwrap()) };
        }
    }

    fn drained(lane: &Lane) -> Vec<u64> {
        let mut records = Vec::new();
        lane.drain(&mut records);
        records.iter().map(|record| record.id).collect()
    }

    fn record(id: u64) -> CommandHead {
        CommandHead { id, unit_count: 1, ..CommandHead::default() }
    }

    #[test]
    fn layout_is_pinned() {
        use std::mem::offset_of;
        assert_eq!(size_of::<CommandHead>(), 72);
        assert_eq!(offset_of!(CommandHead, unit_count), 56);
        assert_eq!(offset_of!(CommandHead, match_id), 68);
        assert_eq!(size_of::<ResultSlot>(), 16);
        assert_eq!(offset_of!(LaneHeader, consumer), 64);
        assert_eq!(offset_of!(LaneHeader, capacity), 128);
        assert_eq!(offset_of!(LaneHeader, taken), 136);
        assert_eq!(size_of::<LaneHeader>(), 192);
        assert_eq!(offset_of!(CommandsBlock, pending), 16);
        assert_eq!(offset_of!(CommandsBlock, results), 24);
        assert_eq!(record_bytes(1, 0), 8 + 72 + 8);
        assert_eq!(record_bytes(0, 9), 8 + 72 + 16);
    }

    #[test]
    fn records_round_trip_through_a_lane_and_the_pending_flag_tells_of_them() {
        let block = block();
        let owned = Owned::new(LANE_BYTES);
        let consumer = owned.consumer();
        assert!(!take_pending(&block));
        let units = [5, 6, 7];
        let head = CommandHead { id: 1, kind: command::command_kind::MOVE, unit_count: 3, text_len: 2, ..CommandHead::default() };
        assert_eq!(owned.lane.push(&head, &units, b"gg"), Push::Pushed);
        mark_pending(&block);
        assert!(take_pending(&block) && !take_pending(&block));
        let mut records = Vec::new();
        consumer.drain(&mut records);
        assert_eq!((records[0].id, records[0].units.as_slice(), records[0].text.as_slice()), (1, &units[..], &b"gg"[..]));
        assert!(consumer.is_drained());
        assert_eq!(drained(&consumer), Vec::<u64>::new());
    }

    #[test]
    fn a_command_of_any_number_of_units_fits_a_lane_made_for_it() {
        let units: Vec<u64> = (1..=200_000).collect();
        let size = record_bytes(units.len(), 0);
        assert_eq!(Owned::new(LANE_BYTES).lane.push(&CommandHead { unit_count: units.len() as u32, ..record(1) }, &units, &[]), Push::TooLarge);
        let owned = Owned::new(lane_capacity(size));
        assert_eq!(owned.lane.push(&CommandHead { unit_count: units.len() as u32, ..record(1) }, &units, &[]), Push::Pushed);
        let mut records = Vec::new();
        owned.consumer().drain(&mut records);
        assert_eq!(records[0].units, units);
    }

    #[test]
    fn a_full_lane_refuses_until_the_game_drains_it_and_records_wrap_whole() {
        let owned = Owned::new(LANE_BYTES);
        let consumer = owned.consumer();
        let each = record_bytes(1, 0) as u64;
        let fit = LANE_BYTES as u64 / each;
        for id in 0..fit {
            assert_eq!(owned.lane.push(&record(id), &[1], &[]), Push::Pushed, "push {id} of a full lane");
        }
        assert_eq!(owned.lane.push(&record(fit), &[1], &[]), Push::Full);
        assert_eq!(drained(&consumer), (0..fit).collect::<Vec<_>>());
        let text = vec![b'a'; 1530];
        let long = CommandHead { text_len: text.len() as u32, ..record(0) };
        for id in 0..3 * fit {
            assert_eq!(owned.lane.push(&CommandHead { id, ..long }, &[1], &text), Push::Pushed);
            let mut records = Vec::new();
            consumer.drain(&mut records);
            assert_eq!((records.len(), records[0].id, records[0].text.len()), (1, id, 1530));
        }
    }

    #[test]
    fn a_record_written_past_the_lanes_bounds_ends_what_was_shown() {
        let owned = Owned::new(LANE_BYTES);
        let consumer = owned.consumer();
        assert_eq!(owned.lane.push(&record(1), &[1], &[]), Push::Pushed);
        unsafe { owned.lane.records.cast::<u64>().write(u64::MAX) };
        assert_eq!(owned.lane.push(&record(2), &[1], &[]), Push::Pushed);
        assert_eq!(drained(&consumer), Vec::<u64>::new());
        assert_eq!(owned.lane.push(&record(3), &[1], &[]), Push::Pushed);
        assert_eq!(drained(&consumer), [3]);
    }

    #[test]
    fn a_lane_whose_capacity_does_not_fit_its_mapping_is_not_taken() {
        let owned = Owned::new(LANE_BYTES);
        assert!(unsafe { Lane::at(owned.memory, owned.bytes - 1) }.is_none());
        unsafe { (*owned.memory.cast::<LaneHeader>()).capacity.store(LANE_BYTES as u64 + 1, Relaxed) };
        assert!(unsafe { Lane::at(owned.memory, owned.bytes + 8) }.is_none());
    }

    #[test]
    fn an_announcement_travels_as_its_bytes() {
        let announced = Announced { owner: 1 << 40 | 7, number: 3, size: 4096 };
        assert_eq!(Announced::of(&announced.bytes()), Some(announced));
        assert_eq!(Announced::of(&announced.bytes()[1..]), None);
    }

    #[test]
    fn a_producer_and_the_game_thread_move_every_record_once_in_order() {
        const EACH: u64 = 200_000;
        let owned = Owned::new(LANE_BYTES);
        let consumer = owned.consumer();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for id in 0..EACH {
                    let text = vec![b'x'; (id % 40) as usize];
                    let head = CommandHead { text_len: text.len() as u32, ..record(id) };
                    while owned.lane.push(&head, &[id], &text) != Push::Pushed {
                        std::thread::yield_now();
                    }
                }
            });
            let mut next = 0;
            let mut records = Vec::new();
            while next < EACH {
                records.clear();
                consumer.drain(&mut records);
                for record in &records {
                    assert_eq!((record.id, record.units[0], record.text.len() as u64), (next, next, next % 40), "lost, doubled or out of order");
                    next += 1;
                }
                if records.is_empty() {
                    std::thread::yield_now();
                }
            }
        });
    }

    #[test]
    fn results_carry_their_id_and_an_overwritten_id_reads_expired() {
        let block = block();
        assert_eq!(read_result(&block, 7), Lookup::Unknown);
        block.next_id.store(7, Relaxed);
        assert_eq!(read_result(&block, 7), Lookup::Pending);
        assert_eq!(read_result(&block, 0), Lookup::Unknown);
        assert_eq!(read_result(&block, 8), Lookup::Unknown);
        publish_result(&block, 7, Ok(()), 42);
        assert_eq!(read_result(&block, 7), Lookup::Kept(Outcome { state: outcome::OK, frame: 42, refusal: None }));
        let overwritten = 7 + RESULTS_KEPT as u64;
        block.next_id.store(overwritten, Relaxed);
        assert_eq!(read_result(&block, overwritten), Lookup::Pending);
        publish_result(&block, overwritten, Err(Refusal::UnitGone), 50);
        assert_eq!(read_result(&block, 7), Lookup::Expired);
        assert_eq!(
            read_result(&block, overwritten),
            Lookup::Kept(Outcome { state: outcome::NOT_EXECUTED, frame: 50, refusal: Some(Refusal::UnitGone) })
        );
    }

    #[test]
    fn an_older_result_published_late_keeps_the_newer_one() {
        let block = block();
        let newer = 7 + RESULTS_KEPT as u64;
        block.next_id.store(newer, Relaxed);
        publish_result(&block, newer, Err(Refusal::LaneFull), 0);
        publish_result(&block, 7, Ok(()), 42);
        assert_eq!(read_result(&block, 7), Lookup::Expired);
        assert_eq!(
            read_result(&block, newer),
            Lookup::Kept(Outcome { state: Refusal::LaneFull.state(), frame: 0, refusal: Some(Refusal::LaneFull) })
        );
    }

    #[test]
    fn a_result_read_while_its_slot_is_rewritten_is_never_another_ids() {
        let block = block();
        const ROUNDS: u64 = 60_000;
        block.next_id.store(ROUNDS * RESULTS_KEPT as u64, Relaxed);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for round in 1..ROUNDS {
                    publish_result(&block, round * RESULTS_KEPT as u64, Ok(()), round as u32);
                }
            });
            for _ in 0..ROUNDS {
                let id = block.results[0].id.load(Relaxed);
                if let Lookup::Kept(ended) = read_result(&block, id) {
                    assert_eq!(u64::from(ended.frame), id / RESULTS_KEPT as u64);
                }
            }
        });
    }

    #[test]
    fn a_record_without_a_frame_runs_in_any_match_and_one_with_a_frame_only_in_its_own() {
        let move_command = UnitCommand { kind: command::command_kind::MOVE, units: &[1], ..UnitCommand::default() };
        let unbound = head_of(1, None, &move_command).unwrap();
        assert!(runs_in(&unbound, 4) && runs_in(&unbound, 5));
        assert_eq!(unbound.game_frame, 0);
        let bound = head_of(2, Some(CommandBasis { match_id: 4, game_frame: 90 }), &move_command).unwrap();
        assert!(runs_in(&bound, 4) && !runs_in(&bound, 5));
        assert_eq!(unit_command(&bound, move_command.units, move_command.text), move_command);
    }

    #[test]
    fn records_and_commands_convert_without_loss() {
        let command = UnitCommand {
            kind: command::command_kind::GATHER,
            queued: true,
            keep_selection: true,
            as_group: true,
            type_id: 9,
            slot: 2,
            x: 30,
            y: 40,
            target: 5,
            width: 6,
            height: 7,
            shades: 0x0102_0304_0506_0708,
            units: &[1, 2, 3],
            text: &[],
        };
        let basis = Some(CommandBasis { game_frame: 900, match_id: 3 });
        let record = head_of(11, basis, &command).unwrap();
        assert_eq!((record.id, record.flags, record.unit_count), (11, 15, 3));
        assert_eq!(unit_command(&record, command.units, command.text), command);
        assert_eq!((record.game_frame, record.match_id), (900, 3));
        let long = vec![b'a'; 100_000];
        let print = UnitCommand { kind: command::game_command_kind::PRINT_TEXT, text: &long, ..UnitCommand::default() };
        assert_eq!(head_of(3, None, &print).map(|record| record.text_len), Ok(100_000));
    }
}
