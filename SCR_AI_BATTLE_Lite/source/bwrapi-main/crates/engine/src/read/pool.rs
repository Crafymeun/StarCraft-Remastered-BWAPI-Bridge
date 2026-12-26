use bwrapi_layout::bwgame::BWGAME_NEUTRAL_PLAYER;
use bwrapi_layout::{header_list, read_pointer, CunitLayout, Layout};

use super::u16_at;
use crate::columns::Cell;
use crate::decode::cunit::cunit_slot_from_target_ptr;
use crate::engine::{State, Target};
use crate::identity::unit_id;
use bwrapi_layout::unit_type;

pub(super) const MAX_PLAYER: u8 = BWGAME_NEUTRAL_PLAYER as u8;

const HEADER_MAX: usize = 0x100;
const _: () = assert!(Layout::X64.cunit.native_unit_list_header_bytes <= HEADER_MAX && Layout::X86.cunit.native_unit_list_header_bytes <= HEADER_MAX);

/// Bits of `State::reached`, one per list in walk order: the four of the header, then the invisible and pylon lists; then the sub unit of a live unit.
const ACTIVE_LIST: u8 = 1 << header_list::ACTIVE;
const HIDDEN_LIST: u8 = 1 << header_list::HIDDEN;
const REVEALER_LIST: u8 = 1 << header_list::REVEALER;
const SUB_UNIT: u8 = 1 << 6;

/// Where the invisible and pylon lists stand among the six shapes: after the lists of the header.
const INVISIBLE_SHAPE: usize = header_list::COUNT;
const PYLON_SHAPE: usize = header_list::COUNT + 1;

const READ_AHEAD: usize = 32;
const MERGE_GAP: usize = 16;

/// The `BUILD` that reads the target's layout at run time.
pub(crate) const ANY_BUILD: usize = usize::MAX;

/// `BUILD` indexes `Layout::SUPPORTED` to make its layout a compile-time constant: record reads then need no bounds checks and slots no division.
pub(crate) struct Pool<'a, const BUILD: usize = ANY_BUILD> {
    pub build: usize,
    pub raw: &'a [u8],
    pub base: usize,
    pub pointer_bytes: usize,
    pub cunit: &'a CunitLayout,
    pub reached: &'a [u8],
    pub live: &'a [u32],
    live_flags: &'a [bool],
}

pub(crate) fn base(target: &Target) -> Option<usize> {
    let cunit = &target.layout.cunit;
    target.module_pointer(cunit.array_pointer_rva).and_then(|pointer| pointer.checked_sub(cunit.selection_ptr_adjustment)).filter(|base| *base != 0)
}

pub(crate) fn capacity(target: &Target) -> Option<usize> {
    let cunit = &target.layout.cunit;
    let capacity = target.module_u32(cunit.capacity_pointer_rva)? as usize;
    Some(capacity.min(cunit.record_count))
}

/// The pool's bytes for one read: the game's own memory lent in place, or a buffer that only the listed bands refresh.
enum Bytes<'a> {
    Lent(&'a [u8]),
    Copied(&'a mut [u8]),
}

impl<'a> Bytes<'a> {
    fn get(&self) -> &[u8] {
        match self {
            Bytes::Lent(raw) => raw,
            Bytes::Copied(buffer) => buffer,
        }
    }

    fn into_slice(self) -> &'a [u8] {
        match self {
            Bytes::Lent(raw) => raw,
            Bytes::Copied(buffer) => buffer,
        }
    }

    fn fetch(&mut self, target: &Target, base: usize, stride: usize, low: usize, high: usize) -> bool {
        match self {
            Bytes::Lent(_) => true,
            Bytes::Copied(buffer) => target.read(base + low * stride, &mut buffer[low * stride..high * stride]).is_ok(),
        }
    }
}

/// Reads the bands of the live-unit lists, or the whole pool when the lists cannot be read or do not validate.
/// Returns the pool's bytes: lent in place when the target lends them, else the copy in `buffer`.
pub(super) fn read<'a>(target: &'a Target, state: &mut State, buffer: &'a mut Vec<u8>) -> &'a [u8] {
    let cunit = &target.layout.cunit;
    state.pool_base = 0;
    state.live.clear();
    let Some(base) = base(target) else {
        return &[];
    };
    let slots = capacity(target).unwrap_or(0);
    if slots == 0 {
        return &[];
    }
    let stride = cunit.record_stride;
    state.reached.clear();
    state.reached.resize(slots, 0);
    state.fetched.clear();
    let mut bytes = match target.borrow(base, slots * stride) {
        Some(raw) => {
            state.fetched.resize(slots, true);
            Bytes::Lent(raw)
        }
        None => {
            // A new match must not keep the old pool's bytes.
            if state.pool_base_of != base || buffer.len() != slots * stride {
                state.pool_base_of = base;
                buffer.clear();
                buffer.resize(slots * stride, 0);
            }
            state.fetched.resize(slots, false);
            Bytes::Copied(buffer)
        }
    };
    if !read_listed_bands(target, state, &mut bytes, base, slots) {
        if !bytes.fetch(target, base, stride, 0, slots) {
            return &[];
        }
        state.reached.fill(ACTIVE_LIST);
        state.fetched.fill(true);
    }
    state.pool_base = base;
    state.live_flags.clear();
    state.live_flags.resize(slots, false);
    mark_alive(target, state, &mut bytes, base, slots);
    state.live.extend(state.live_flags.iter().enumerate().filter(|(_, live)| **live).map(|(slot, _)| slot as u32));
    bytes.into_slice()
}

/// A sub unit is in no list: it lives with the unit whose sub unit link names it.
fn mark_alive(target: &Target, state: &mut State, bytes: &mut Bytes, base: usize, slots: usize) {
    let cunit = &target.layout.cunit;
    let width = target.layout.pointer_bytes;
    let stride = cunit.record_stride;
    for slot in 0..slots {
        let record = &bytes.get()[slot * stride..][..stride];
        if !is_alive(cunit, width, state.reached[slot], record) {
            continue;
        }
        state.live_flags[slot] = true;
        let sub_unit = read_pointer(record, cunit.sub_unit_ptr_offset, width)
            .and_then(|pointer| cunit_slot_from_target_ptr(pointer, base, cunit))
            .filter(|sub_unit| *sub_unit < slots);
        if let Some(sub_unit) = sub_unit {
            if cover(target, state, bytes, base, slots, sub_unit) {
                state.reached[sub_unit] |= SUB_UNIT;
                state.live_flags[sub_unit] = true;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ListShape {
    first: usize,
    last: Option<usize>,
    prev_link: usize,
    next_link: usize,
}

/// False when a head cannot be read or a chain breaks; the caller then reads the whole pool.
fn read_listed_bands(target: &Target, state: &mut State, bytes: &mut Bytes, base: usize, slots: usize) -> bool {
    let cunit = &target.layout.cunit;
    let lists = &cunit.unit_lists;
    let mut header = [0u8; HEADER_MAX];
    let header = &mut header[..cunit.native_unit_list_header_bytes];
    if target.read_module(cunit.native_unit_list_header_module_offset, header).is_err() {
        return false;
    }
    let width = target.layout.pointer_bytes;
    let (Some(invisible_first), Some(pylon_first)) =
        (target.module_word(lists.invisible_list_first_module_rva), target.module_word(lists.pylon_list_first_module_rva))
    else {
        return false;
    };
    let mut shapes =
        [ListShape { first: 0, last: None, prev_link: lists.header_list_prev_link_offset, next_link: lists.header_list_next_link_offset }; 6];
    for (shape, (first, last)) in shapes.iter_mut().zip(lists.header_list_first_offsets.into_iter().zip(lists.header_list_last_offsets)) {
        let (Some(first), Some(last)) = (read_pointer(header, first, width), read_pointer(header, last, width)) else {
            return false;
        };
        (shape.first, shape.last) = (first, Some(last));
    }
    shapes[INVISIBLE_SHAPE] = ListShape {
        first: invisible_first,
        last: None,
        prev_link: lists.invisible_list_prev_link_offset,
        next_link: lists.invisible_list_next_link_offset,
    };
    shapes[PYLON_SHAPE] =
        ListShape { first: pylon_first, last: None, prev_link: lists.pylon_list_prev_link_offset, next_link: lists.pylon_list_next_link_offset };
    // An all-null header (zeroed or foreign) proves nothing about the pool.
    if shapes.iter().all(|shape| shape.first == 0) {
        return false;
    }
    state.bands.clear();
    shapes
        .iter()
        .enumerate()
        .all(|(id, shape)| shape.last.is_none_or(|last| (last == 0) == (shape.first == 0)) && walk_list(target, state, bytes, base, slots, id, shape))
}

fn walk_list(target: &Target, state: &mut State, bytes: &mut Bytes, base: usize, slots: usize, id: usize, shape: &ListShape) -> bool {
    let cunit = &target.layout.cunit;
    let width = target.layout.pointer_bytes;
    let stride = cunit.record_stride;
    let mut previous = 0;
    let mut current = shape.first;
    while current != 0 {
        let Some(slot) = cunit_slot_from_target_ptr(current, base, cunit) else {
            return false;
        };
        let list = 1u8 << id;
        if slot >= slots || state.reached[slot] & list != 0 {
            return false;
        }
        if !cover(target, state, bytes, base, slots, slot) {
            return false;
        }
        let record = &bytes.get()[slot * stride..][..stride];
        if read_pointer(record, shape.prev_link, width) != Some(previous) {
            return false;
        }
        state.reached[slot] |= list;
        previous = current;
        current = match read_pointer(record, shape.next_link, width) {
            Some(next) => next,
            None => return false,
        };
    }
    shape.last.is_none_or(|last| last == previous)
}

fn cover(target: &Target, state: &mut State, bytes: &mut Bytes, base: usize, slots: usize, slot: usize) -> bool {
    if state.fetched[slot] {
        return true;
    }
    let stride = target.layout.cunit.record_stride;
    let mut low = slot;
    let mut high = (slot + READ_AHEAD).min(slots);
    let mut merged = false;
    for (start, end) in state.bands.iter_mut() {
        if *end <= slot && slot - *end < MERGE_GAP {
            low = *end;
            *end = high;
            merged = true;
            break;
        }
        if *start > slot && *start - slot <= MERGE_GAP {
            high = *start;
            low = slot.saturating_sub(READ_AHEAD);
            *start = low;
            merged = true;
            break;
        }
    }
    if !merged {
        state.bands.push((low, high));
    }
    if !bytes.fetch(target, base, stride, low, high) {
        return false;
    }
    state.fetched[low..high].fill(true);
    true
}

/// A unit of the active, hidden or revealer list with a sprite and an order other than Die, except a hidden Scarab.
/// Unreached slots hold stale or zero bytes.
fn is_alive(c: &CunitLayout, pointer_bytes: usize, lists: u8, record: &[u8]) -> bool {
    let unit_type = u16_at(record, c.type_offset);
    lists & (ACTIVE_LIST | HIDDEN_LIST | REVEALER_LIST) != 0
        && !(lists & HIDDEN_LIST != 0 && unit_type == unit_type::SCARAB)
        && record[c.owner_offset] <= MAX_PLAYER
        && unit_type < unit_type::NONE
        && record[c.order_offset] != 0
        && read_pointer(record, c.sprite_ptr_offset, pointer_bytes).is_some_and(|sprite| sprite != 0)
}

impl<'a> Pool<'a> {
    pub fn of(target: &'a Target, state: &'a State, raw: &'a [u8]) -> Option<Self> {
        let build = Layout::SUPPORTED.iter().position(|layout| layout.build_timestamp == target.layout.build_timestamp)?;
        (state.pool_base != 0).then(|| Pool {
            build,
            raw,
            base: state.pool_base,
            pointer_bytes: target.layout.pointer_bytes,
            cunit: &target.layout.cunit,
            reached: &state.reached,
            live: &state.live,
            live_flags: &state.live_flags,
        })
    }

    /// Only for the `BUILD` in `self.build`.
    pub fn of_build<const BUILD: usize>(&self) -> Pool<'a, BUILD> {
        Pool {
            build: self.build,
            raw: self.raw,
            base: self.base,
            pointer_bytes: self.pointer_bytes,
            cunit: self.cunit,
            reached: self.reached,
            live: self.live,
            live_flags: self.live_flags,
        }
    }
}

impl<'a, const BUILD: usize> Pool<'a, BUILD> {
    pub fn cunit_layout(&self) -> &'a CunitLayout {
        match Layout::SUPPORTED.get(BUILD) {
            Some(layout) => &layout.cunit,
            None => self.cunit,
        }
    }

    pub fn width(&self) -> usize {
        match Layout::SUPPORTED.get(BUILD) {
            Some(layout) => layout.pointer_bytes,
            None => self.pointer_bytes,
        }
    }

    pub fn record(&self, slot: usize) -> &'a [u8] {
        let stride = self.cunit_layout().record_stride;
        &self.raw[slot * stride..][..stride]
    }

    pub fn slots(&self) -> usize {
        self.reached.len()
    }

    pub fn live_slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.live.iter().map(|slot| *slot as usize)
    }

    pub fn is_live(&self, slot: usize) -> bool {
        self.live_flags.get(slot).copied().unwrap_or(false)
    }

    pub fn id(&self, slot: usize) -> u64 {
        unit_id(slot as u16, self.record(slot)[self.cunit_layout().uniqueness_identifier_offset])
    }

    /// Only slots the lists or a live unit's sub unit link reached: the bytes of any other slot are old.
    pub fn slot_of(&self, pointer: usize) -> Option<usize> {
        cunit_slot_from_target_ptr(pointer, self.base, self.cunit_layout())
            .filter(|slot| self.reached.get(*slot).is_some_and(|reached| *reached != 0))
    }

    pub fn target_slot(&self, record: &[u8], field: usize) -> Option<usize> {
        self.slot_of(read_pointer(record, field, self.width())?)
    }

    pub fn pointer_id(&self, pointer: usize) -> u64 {
        match pointer {
            0 => 0,
            _ => self.slot_of(pointer).map_or(u64::UNKNOWN, |slot| self.id(slot)),
        }
    }

    pub fn target_id(&self, record: &[u8], field: usize) -> u64 {
        read_pointer(record, field, self.width()).map_or(u64::UNKNOWN, |pointer| self.pointer_id(pointer))
    }
}
