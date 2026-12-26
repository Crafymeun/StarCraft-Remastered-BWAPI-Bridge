//! Seqlock: a slot and the match area start with a sequence, odd while written and `2 * n` once publication `n` is complete; a reader keeps a copy only when it reads `2 * n` before and after.
//! The game thread is the only writer and never waits; a reader `SLOTS` publications behind loses its slot and takes the newest.
//! A fixed [`Control`] block plus a data mapping of `SLOTS` frame slots, the last slot and one match area. The last slot
//! keeps the frame tables of the last publication of the match that ended last, copied when the next publication is of
//! no match or of another match, under a seqlock of its own counted by `Control::last`.

use std::ops::Range;
use std::ptr;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{fence, AtomicU32, AtomicU64};
use std::time::Duration;

use crate::columns::{Columns, ColumnsMut};
use crate::engine::Frame;
use crate::layout_of;
use crate::shape::Shape;
use crate::tables::{MatchTables, FRAME_SOURCES, MATCH_SOURCES, TABLES};

/// Raised by hand when the protocol changes while the shape below does not.
const PROTOCOL: usize = 1;

/// Stored in the control block by the game and compared by a reader: any change of a table, a column or the layout of the control block, the slots and the match area makes it differ.
pub const VERSION: u32 = Shape::START
    .number(PROTOCOL)
    .tables(TABLES)
    .numbers(&[SLOTS, DATA_HEADER, SLOT_DATA, MATCH_DATA])
    .numbers(layout_of!(Control: version, generation, published, last, change))
    .numbers(layout_of!(ReaderSlot: sources))
    .numbers(layout_of!(DataHeader: slot_bytes, match_bytes))
    .numbers(layout_of!(Header: match_seq, sources, requested, match_id, game_frame, flags, in_game, local_player, map_width, map_height, sizes))
    .numbers(layout_of!(MatchHeader: sources, sizes))
    .numbers(layout_of!(Sizes: rows, text))
    .version();
/// Three: one being written, one a reader copies, one a slow reader still finishes.
pub const SLOTS: usize = 3;
/// The game publishes a subscription change without waiting for a frame, so this only runs out when it cannot read the source.
pub const COVER_TIMEOUT: Duration = Duration::from_millis(500);

const TABLE_COUNT: usize = TABLES.len();
const DATA_HEADER: usize = 64;
const SLOT_DATA: usize = pad_to(8 + std::mem::size_of::<Header>(), 64);
const MATCH_DATA: usize = pad_to(8 + std::mem::size_of::<MatchHeader>(), 64);
const GRANULE: usize = 64 << 10;

const fn pad_to(bytes: usize, to: usize) -> usize {
    bytes.saturating_add(to - 1) / to * to
}

/// Shared as `Local\bwrapi_game_publish_<pid>`.
#[repr(C)]
#[derive(Default)]
pub struct Control {
    pub version: AtomicU32,
    pub generation: AtomicU32,
    pub published: AtomicU64,
    /// Matches whose last publication the last slot took; 0 before a match ended.
    pub last: AtomicU64,
    /// Bumped when a reader joins, subscribes or leaves, so the game publishes while the frame stands still.
    pub change: AtomicU32,
}

/// A reader's own block, which the reader makes and names to the game: the game publishes the union of its readers'
/// sources.
#[repr(C)]
#[derive(Default)]
pub struct ReaderSlot {
    pub sources: AtomicU64,
}

#[derive(Clone, Copy, Debug)]
pub struct Region {
    base: *mut u8,
    len: usize,
}

// The region is shared memory; the protocol above orders every access.
unsafe impl Send for Region {}

impl Region {
    /// # Safety
    /// `base` is 8-byte aligned and valid for `len` bytes while the region
    /// is used; only the publishing game thread writes through it.
    pub unsafe fn new(base: *mut u8, len: usize) -> Self {
        Self { base, len }
    }

    fn capacity(&self) -> Option<Capacity> {
        if self.len < DATA_HEADER {
            return None;
        }
        let header = unsafe { ptr::read(self.base.cast::<DataHeader>()) };
        let capacity = Capacity { slot_bytes: usize::try_from(header.slot_bytes).ok()?, match_bytes: usize::try_from(header.match_bytes).ok()? };
        let aligned = capacity.slot_bytes & 63 == 0 && capacity.slot_bytes >= SLOT_DATA && capacity.match_bytes >= MATCH_DATA;
        (aligned && capacity.data_len() <= self.len).then_some(capacity)
    }

    fn slot(&self, capacity: Capacity, publication: u64) -> *mut u8 {
        let index = ((publication - 1) % SLOTS as u64) as usize;
        unsafe { self.base.add(DATA_HEADER + index * capacity.slot_bytes) }
    }

    fn last_slot(&self, capacity: Capacity) -> *mut u8 {
        unsafe { self.base.add(DATA_HEADER + SLOTS * capacity.slot_bytes) }
    }

    fn match_area(&self, capacity: Capacity) -> *mut u8 {
        unsafe { self.base.add(DATA_HEADER + (SLOTS + 1) * capacity.slot_bytes) }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DataHeader {
    slot_bytes: u64,
    match_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capacity {
    pub slot_bytes: usize,
    pub match_bytes: usize,
}

impl Capacity {
    pub fn data_len(self) -> usize {
        (SLOTS + 1).saturating_mul(self.slot_bytes).saturating_add(self.match_bytes).saturating_add(DATA_HEADER)
    }

    fn fits(self, needed: Capacity) -> bool {
        self.slot_bytes >= needed.slot_bytes && self.match_bytes >= needed.match_bytes
    }

    fn grown(self, needed: Capacity) -> Capacity {
        let room = |have: usize, need: usize| have.max(pad_to(need + need / 2, GRANULE));
        Capacity { slot_bytes: room(self.slot_bytes, needed.slot_bytes), match_bytes: room(self.match_bytes, needed.match_bytes) }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Header {
    /// Match area publication the slot's match tables are in.
    match_seq: u64,
    /// Tables the slot carries (match ones through the match area).
    pub sources: u64,
    pub requested: u64,
    pub match_id: u32,
    pub game_frame: u32,
    pub flags: u32,
    pub in_game: u8,
    pub local_player: u8,
    _pad: [u8; 2],
    pub map_width: u16,
    pub map_height: u16,
    sizes: Sizes,
}

/// Each table's rows and the bytes of its text, by source bit.
#[repr(C)]
#[derive(Clone, Copy)]
struct Sizes {
    rows: [u32; TABLE_COUNT],
    text: [u32; TABLE_COUNT],
}

impl Default for Header {
    fn default() -> Self {
        // Integers only: all zero is a valid header.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MatchHeader {
    sources: u64,
    sizes: Sizes,
}

/// Saturating sums: a size read from a torn header can be anything.
fn table_bytes(index: usize, rows: usize, text: usize) -> usize {
    TABLES[index].columns.iter().fold(pad_to(text, 8), |sum, column| sum.saturating_add(pad_to(rows.saturating_mul(column.kind.bytes()), 8)))
}

fn tables_bytes(sources: u64, sizes: &Sizes, range: Range<usize>) -> usize {
    range
        .filter(|index| sources & 1 << index != 0)
        .fold(0usize, |sum, index| sum.saturating_add(table_bytes(index, sizes.rows[index] as usize, sizes.text[index] as usize)))
}

fn frame_sizes(frame: &Frame, sources: u64, range: Range<usize>) -> Sizes {
    let mut sizes = Sizes { rows: [0; TABLE_COUNT], text: [0; TABLE_COUNT] };
    for index in range.filter(|index| sources & 1 << index != 0) {
        if let Some(table) = frame.table(index) {
            sizes.rows[index] = table.rows() as u32;
            sizes.text[index] = table.text().len() as u32;
        }
    }
    sizes
}

unsafe fn write_table(mut at: *mut u8, index: usize, table: &dyn Columns) -> *mut u8 {
    let rows = table.rows();
    for (column, info) in TABLES[index].columns.iter().enumerate() {
        let bytes = rows * info.kind.bytes();
        if bytes != 0 {
            ptr::copy_nonoverlapping(table.column_ptr(column), at, bytes);
        }
        at = at.add(pad_to(bytes, 8));
    }
    let text = table.text();
    ptr::copy_nonoverlapping(text.as_ptr(), at, text.len());
    at.add(pad_to(text.len(), 8))
}

unsafe fn read_table(mut at: *const u8, index: usize, rows: usize, text: usize, table: &mut dyn ColumnsMut) -> *const u8 {
    table.reserve_rows(rows);
    for (column, info) in TABLES[index].columns.iter().enumerate() {
        let bytes = rows * info.kind.bytes();
        if bytes != 0 {
            ptr::copy_nonoverlapping(at, table.column_mut_ptr(column), bytes);
        }
        at = at.add(pad_to(bytes, 8));
    }
    // Every column was copied whole.
    table.set_len(rows);
    table.text_mut().extend_from_slice(std::slice::from_raw_parts(at, text));
    at.add(pad_to(text, 8))
}

fn sequence<'a>(at: *mut u8) -> &'a AtomicU64 {
    // Slots and the match area start a multiple of 64 bytes from the region's base, which is 8-byte aligned: all an `AtomicU64` needs.
    unsafe { AtomicU64::from_ptr(at.cast()) }
}

/// A data mapping never grows in place because readers hold views of it; the next generation replaces it.
#[derive(Default)]
pub struct Writer {
    published: u64,
    generation: u32,
    region: Option<Region>,
    capacity: Capacity,
    match_seq: u64,
    match_generation: u32,
    match_id: u32,
    match_sources: u64,
    /// The last publication and its match, while it was of a match.
    in_match: Option<(u64, u32)>,
    saved: u64,
}

impl Writer {
    /// `map(generation, len)` makes a zeroed region readers find under `generation`; a `None` frame publishes that no match runs. False when no region could be made.
    ///
    /// # Safety
    /// `control` is the shared control block and this is its only writer;
    /// the regions `map` returns stay valid until the next call of `map`.
    pub unsafe fn publish(
        &mut self,
        control: &Control,
        frame: Option<&Frame>,
        sources: u64,
        requested: u64,
        map: &mut dyn FnMut(u32, usize) -> Option<Region>,
    ) -> bool {
        let sources = frame.map_or(0, |frame| sources & frame.sources);
        let match_sources = sources & MATCH_SOURCES;
        let sizes = frame.map_or(Sizes { rows: [0; TABLE_COUNT], text: [0; TABLE_COUNT] }, |frame| frame_sizes(frame, sources, 0..TABLE_COUNT));
        let needed = Capacity {
            slot_bytes: SLOT_DATA + tables_bytes(sources & FRAME_SOURCES, &sizes, 0..TABLE_COUNT),
            match_bytes: MATCH_DATA + tables_bytes(match_sources, &sizes, 0..TABLE_COUNT),
        };
        if let (Some((publication, match_id)), Some(region)) = (self.in_match, self.region) {
            if frame.is_none_or(|frame| frame.match_id != match_id) {
                self.save_last(control, region, publication);
            }
        }
        let region = match self.region {
            Some(region) if self.capacity.fits(needed) => region,
            _ => {
                let capacity = self.capacity.grown(needed);
                // The old mapping goes with `map`, so the last slot is taken out first.
                let kept = self
                    .region
                    .filter(|_| self.saved != 0)
                    .map(|old| std::slice::from_raw_parts(old.last_slot(self.capacity).add(8), self.capacity.slot_bytes - 8).to_vec());
                let Some(region) = map(self.generation + 1, capacity.data_len()) else {
                    return false;
                };
                ptr::write(
                    region.base.cast::<DataHeader>(),
                    DataHeader { slot_bytes: capacity.slot_bytes as u64, match_bytes: capacity.match_bytes as u64 },
                );
                if let Some(kept) = kept {
                    let last = region.last_slot(capacity);
                    ptr::copy_nonoverlapping(kept.as_ptr(), last.add(8), kept.len());
                    sequence(last).store(2 * self.saved, Release);
                }
                self.generation += 1;
                self.region = Some(region);
                self.capacity = capacity;
                region
            }
        };

        let mut header = Header::default();
        if let Some(frame) = frame {
            let current = self.match_generation == self.generation && self.match_id == frame.match_id;
            if match_sources != 0 && !(current && match_sources & !self.match_sources == 0) {
                self.write_match(region, frame, match_sources, &sizes);
            }
            let current = self.match_generation == self.generation && self.match_id == frame.match_id;
            let carried_match = if current { self.match_sources & match_sources } else { 0 };
            header = Header {
                match_seq: self.match_seq,
                sources: (sources & !MATCH_SOURCES) | carried_match,
                requested,
                match_id: frame.match_id,
                game_frame: frame.game_frame,
                flags: frame.flags,
                in_game: 1,
                local_player: frame.local_player,
                _pad: [0; 2],
                map_width: frame.map_width,
                map_height: frame.map_height,
                sizes,
            };
        }

        self.published += 1;
        let publication = self.published;
        let slot = region.slot(self.capacity, publication);
        let seq = sequence(slot);
        seq.store(2 * publication - 1, Relaxed);
        fence(Release);
        ptr::write(slot.add(8).cast::<Header>(), header);
        if let Some(frame) = frame {
            let mut at = slot.add(SLOT_DATA);
            for index in (0..TABLE_COUNT).filter(|index| header.sources & FRAME_SOURCES & 1 << index != 0) {
                at = write_table(at, index, frame.table(index).expect("a table per source"));
            }
        }
        seq.store(2 * publication, Release);
        // The generation is stored before the count, so a reader that sees the count gets that publication's region or a newer one.
        control.generation.store(self.generation, Release);
        control.published.store(publication, Release);
        self.in_match = frame.map(|frame| (publication, frame.match_id));
        true
    }

    /// Copies the slot of `publication`, the last of a match, into the last slot, its match tables left out.
    unsafe fn save_last(&mut self, control: &Control, region: Region, publication: u64) {
        let from = region.slot(self.capacity, publication);
        if sequence(from).load(Relaxed) != 2 * publication {
            return;
        }
        let mut header = ptr::read(from.add(8).cast::<Header>());
        header.sources &= !MATCH_SOURCES;
        let bytes = tables_bytes(header.sources & FRAME_SOURCES, &header.sizes, 0..TABLE_COUNT);
        self.saved += 1;
        let last = region.last_slot(self.capacity);
        let seq = sequence(last);
        seq.store(2 * self.saved - 1, Relaxed);
        fence(Release);
        ptr::write(last.add(8).cast::<Header>(), header);
        ptr::copy_nonoverlapping(from.add(SLOT_DATA), last.add(SLOT_DATA), bytes);
        seq.store(2 * self.saved, Release);
        control.last.store(self.saved, Release);
    }

    /// The next publication writes the match area again with the tables of `sources`.
    pub fn rewrite_match(&mut self, sources: u64) {
        self.match_sources &= !sources;
    }

    unsafe fn write_match(&mut self, region: Region, frame: &Frame, sources: u64, sizes: &Sizes) {
        self.match_seq += 1;
        let area = region.match_area(self.capacity);
        let seq = sequence(area);
        seq.store(2 * self.match_seq - 1, Relaxed);
        fence(Release);
        ptr::write(area.add(8).cast::<MatchHeader>(), MatchHeader { sources, sizes: *sizes });
        let mut at = area.add(MATCH_DATA);
        for index in (0..TABLE_COUNT).filter(|index| sources & MATCH_SOURCES & 1 << index != 0) {
            at = write_table(at, index, frame.table(index).expect("a table per source"));
        }
        seq.store(2 * self.match_seq, Release);
        self.match_generation = self.generation;
        self.match_id = frame.match_id;
        self.match_sources = sources;
    }
}

pub trait Publication: Send {
    fn control(&self) -> &Control;
    /// `None` when that generation is gone already.
    fn data(&mut self, generation: u32) -> Option<Region>;
    fn wait(&self, timeout: Duration);
    /// Asks the game for `sources` and tells it a reader's sources changed.
    fn subscribe(&self, sources: u64);
}

/// The frame header with the sources its tables carry, or why there is none.
pub(crate) type Attempt = Result<(Header, u64), Missing>;

struct Newest {
    region: Region,
    capacity: Capacity,
    publication: u64,
    slot: *mut u8,
    header: Header,
}

pub(crate) enum Missing {
    NotInGame,
    /// Nothing published since this reader subscribed.
    Nothing,
    Uncovered,
    Retry,
}

pub(crate) struct Reader {
    publication: Box<dyn Publication>,
    shared: MatchTables,
    match_seq: u64,
    match_asked: u64,
    match_have: u64,
    /// Newest publication when this reader last subscribed; the game publishes only for readers, so it is not necessarily current.
    subscribed_at: u64,
}

impl Reader {
    pub fn new(publication: Box<dyn Publication>) -> Self {
        Self { publication, shared: MatchTables::default(), match_seq: 0, match_asked: 0, match_have: 0, subscribed_at: 0 }
    }

    pub fn subscribe(&mut self, sources: u64) {
        self.subscribed_at = self.publication.control().published.load(Acquire);
        self.publication.subscribe(sources);
    }

    pub fn wait(&self, timeout: Duration) {
        self.publication.wait(timeout);
    }

    fn locate(&mut self) -> Result<(Region, Capacity, u64), Missing> {
        let control = self.publication.control();
        let publication = control.published.load(Acquire);
        let generation = control.generation.load(Acquire);
        if publication == 0 {
            return Err(Missing::Nothing);
        }
        let region = self.publication.data(generation).ok_or(Missing::Retry)?;
        let capacity = region.capacity().ok_or(Missing::Retry)?;
        Ok((region, capacity, publication))
    }

    /// The newest publication newer than the subscription once its slot is written.
    fn newest(&mut self) -> Result<Newest, Missing> {
        let (region, capacity, publication) = self.locate()?;
        if publication <= self.subscribed_at {
            return Err(Missing::Nothing);
        }
        let slot = region.slot(capacity, publication);
        if sequence(slot).load(Acquire) != 2 * publication {
            return Err(Missing::Retry);
        }
        let header = unsafe { ptr::read_volatile(slot.add(8).cast::<Header>()) };
        Ok(Newest { region, capacity, publication, slot, header })
    }

    pub fn peek(&mut self) -> Attempt {
        let Newest { publication, slot, header, .. } = self.newest()?;
        fence(Acquire);
        match (sequence(slot).load(Relaxed) == 2 * publication, header.in_game) {
            (false, _) => Err(Missing::Retry),
            (true, 0) => Err(Missing::NotInGame),
            (true, _) => Ok((header, 0)),
        }
    }

    /// A publication made before this subscription, or before the game saw it (unless `accept_uncovered`), is left for a newer one.
    pub fn read(&mut self, sources: u64, frame: &mut Frame, accept_uncovered: bool) -> Attempt {
        let Newest { region, capacity, publication, slot, header } = self.newest()?;
        let seq = sequence(slot);
        let stable = || {
            fence(Acquire);
            seq.load(Relaxed) == 2 * publication
        };
        if header.in_game == 0 {
            return Err(if stable() { Missing::NotInGame } else { Missing::Retry });
        }
        if !accept_uncovered && header.requested & sources != sources {
            return Err(if stable() { Missing::Uncovered } else { Missing::Retry });
        }
        // Bound rows read under a concurrent rewrite by the slot before the copy; the second sequence load checks only afterwards.
        if SLOT_DATA.saturating_add(tables_bytes(header.sources & FRAME_SOURCES, &header.sizes, 0..TABLE_COUNT)) > capacity.slot_bytes {
            return Err(Missing::Retry);
        }
        let wanted_match = header.sources & sources & MATCH_SOURCES;
        if wanted_match != 0
            && (header.match_seq != self.match_seq || wanted_match & !self.match_asked != 0)
            && !unsafe { self.load_match(region, capacity, header.match_seq, wanted_match) }
        {
            return Err(Missing::Retry);
        }

        let copied = header.sources & sources;
        unsafe { copy_frame_tables(slot, &header, copied, frame) };
        if !stable() {
            return Err(Missing::Retry);
        }
        frame.shared = self.shared.clone();
        frame.shared_stamp = u64::MAX;
        frame.dirty = u64::MAX;
        Ok((header, (copied & !MATCH_SOURCES) | (wanted_match & self.match_have)))
    }

    /// The last publication of the match that ended last, with its frame tables of `sources`; `NotInGame` before a match
    /// ended.
    pub fn read_last(&mut self, sources: u64, frame: &mut Frame) -> Attempt {
        let control = self.publication.control();
        let saved = control.last.load(Acquire);
        if saved == 0 {
            return Err(Missing::NotInGame);
        }
        let (region, capacity, _) = self.locate()?;
        let slot = region.last_slot(capacity);
        let seq = sequence(slot);
        if seq.load(Acquire) != 2 * saved {
            return Err(Missing::Retry);
        }
        let header = unsafe { ptr::read_volatile(slot.add(8).cast::<Header>()) };
        if SLOT_DATA.saturating_add(tables_bytes(header.sources & FRAME_SOURCES, &header.sizes, 0..TABLE_COUNT)) > capacity.slot_bytes {
            return Err(Missing::Retry);
        }
        let copied = header.sources & sources & !MATCH_SOURCES;
        unsafe { copy_frame_tables(slot, &header, copied, frame) };
        fence(Acquire);
        if seq.load(Relaxed) != 2 * saved {
            return Err(Missing::Retry);
        }
        frame.shared = MatchTables::default();
        frame.shared_stamp = u64::MAX;
        frame.dirty = u64::MAX;
        Ok((header, copied))
    }

    unsafe fn load_match(&mut self, region: Region, capacity: Capacity, match_seq: u64, wanted: u64) -> bool {
        let area = region.match_area(capacity);
        let seq = sequence(area);
        if seq.load(Acquire) != 2 * match_seq {
            return false;
        }
        let header = ptr::read_volatile(area.add(8).cast::<MatchHeader>());
        if MATCH_DATA.saturating_add(tables_bytes(header.sources & MATCH_SOURCES, &header.sizes, 0..TABLE_COUNT)) > capacity.match_bytes {
            return false;
        }
        let mut at = area.add(MATCH_DATA).cast_const();
        for index in (0..TABLE_COUNT).filter(|index| header.sources & MATCH_SOURCES & 1 << index != 0) {
            let (rows, text) = (header.sizes.rows[index] as usize, header.sizes.text[index] as usize);
            if wanted & 1 << index != 0 {
                read_table(at, index, rows, text, self.shared.table_mut(index).expect("a match table per index"));
            }
            at = at.add(table_bytes(index, rows, text));
        }
        fence(Acquire);
        if seq.load(Relaxed) != 2 * match_seq {
            // Torn copy: read the area again next time.
            self.match_seq = 0;
            return false;
        }
        self.match_seq = match_seq;
        self.match_asked = wanted;
        self.match_have = wanted & header.sources;
        true
    }
}

/// Copies the tables of `copied` a slot carries into `frame`, and empties its other frame tables.
///
/// # Safety
/// `slot` is a slot of a region whose capacity holds the tables `header` names.
unsafe fn copy_frame_tables(slot: *mut u8, header: &Header, copied: u64, frame: &mut Frame) {
    let mut at = slot.add(SLOT_DATA).cast_const();
    for index in (0..TABLE_COUNT).filter(|index| FRAME_SOURCES & 1 << index != 0) {
        let table = frame.table_mut(index).expect("a frame table per index");
        if header.sources & 1 << index == 0 {
            table.reserve_rows(0);
            continue;
        }
        let (rows, text) = (header.sizes.rows[index] as usize, header.sizes.text[index] as usize);
        if copied & 1 << index != 0 {
            read_table(at, index, rows, text, table);
        } else {
            table.reserve_rows(0);
        }
        at = at.add(table_bytes(index, rows, text));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::engine::Error;
    use crate::fake::{engine, FakeMemory};

    struct Stub {
        control: Arc<Control>,
        region: Region,
    }

    impl Publication for Stub {
        fn control(&self) -> &Control {
            &self.control
        }

        fn data(&mut self, _generation: u32) -> Option<Region> {
            Some(self.region)
        }

        fn wait(&self, timeout: Duration) {
            std::thread::sleep(timeout.min(Duration::from_millis(1)));
        }

        fn subscribe(&self, _sources: u64) {}
    }

    #[test]
    fn a_slot_that_stays_mid_write_times_the_read_out() {
        crate::fake::each_layout(|layout| {
            let capacity = Capacity { slot_bytes: pad_to(SLOT_DATA, 64), match_bytes: pad_to(MATCH_DATA, 64) };
            let words = Box::leak(vec![0u64; capacity.data_len().div_ceil(8)].into_boxed_slice());
            let region = unsafe { Region::new(words.as_mut_ptr().cast(), capacity.data_len()) };
            unsafe {
                ptr::write(
                    region.base.cast::<DataHeader>(),
                    DataHeader { slot_bytes: capacity.slot_bytes as u64, match_bytes: capacity.match_bytes as u64 },
                );
                sequence(region.slot(capacity, 1)).store(1, Relaxed);
            }
            let control = Arc::new(Control::default());
            let mut engine = engine(&Arc::new(FakeMemory::new(layout)), 0);
            engine.read_published(Box::new(Stub { control: Arc::clone(&control), region }));
            control.generation.store(1, Release);
            control.published.store(1, Release);
            assert_eq!(engine.acquire().err(), Some(Error::Timeout));
        });
    }

    #[test]
    fn table_sizes_of_an_absurd_row_count_saturate() {
        for index in 0..TABLE_COUNT {
            assert!(table_bytes(index, usize::MAX, usize::MAX) > GRANULE);
        }
        let sizes = Sizes { rows: [u32::MAX; TABLE_COUNT], text: [u32::MAX; TABLE_COUNT] };
        assert!(tables_bytes(u64::MAX, &sizes, 0..TABLE_COUNT) > GRANULE);
    }
}
