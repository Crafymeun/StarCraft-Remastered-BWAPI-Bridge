use bwrapi_layout::Layout;
use bwrapi_memory::{InProcessMemory, MemoryResult, ProcessMemory, ProcessModule};

use crate::columns::{Cell, Table};
use crate::decode::cunit::{
    CUNIT_ORDER_INCOMPLETE_BUILDING, CUNIT_ORDER_RESEARCH, CUNIT_ORDER_TRAIN, CUNIT_ORDER_UPGRADE, CUNIT_STATUS_COMPLETED, CUNIT_STATUS_IN_BUILDING,
    CUNIT_STATUS_IN_TRANSPORT, CUNIT_STATUS_PROTOSS_UNPOWERED,
};
use crate::fake::{
    each_layout, encode_pointer, engine, in_game, put_unit, write_in_game_image, write_unit, FakeMemory, FakeUnit, Shared, POOL, ROOT,
};
use crate::tables::{source, UnitRow};
use crate::{frame_flag, unit_id, unit_slot, Engine, Error, Frame};
use bwrapi_layout::bwgame::*;

fn put_ptr(layout: &Layout, memory: &FakeMemory, slot: usize, field: usize, target_slot: usize) {
    let c = &layout.cunit;
    let target = POOL + target_slot * c.record_stride;
    memory.patch(POOL + slot * c.record_stride + field, &encode_pointer(layout, target));
}

fn row_of(frame: &Frame, unit_type: u16) -> UnitRow {
    let index = frame.units.unit_type.iter().position(|found| *found == unit_type).expect("unit type in frame");
    frame.units.row(index).expect("row")
}

#[test]
fn outside_a_match_acquire_reports_not_in_game_and_a_dead_process_gone() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.patch(memory.module.base_address + layout.scalars.session_is_in_game_offset, &0u32.to_le_bytes());
        assert_eq!(engine(&memory, source::UNITS).acquire().err(), Some(Error::NotInGame));

        let empty = std::sync::Arc::new(FakeMemory::new(layout));
        empty.kill();
        assert_eq!(engine(&empty, source::UNITS).acquire().err(), Some(Error::Gone));
    });
}

#[test]
fn a_build_with_the_same_image_size_but_another_build_time_is_unsupported() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let stamp = memory.module.base_address + 0x88;
        memory.patch(stamp, &(layout.build_timestamp ^ 1).to_le_bytes());
        let error = Engine::with_memory(Box::new(Shared(memory))).err().unwrap();
        assert_eq!(error, Error::UnsupportedBuild { module_size: layout.module_size as usize, build_timestamp: Some(layout.build_timestamp ^ 1) });
        let message = error.to_string();
        assert!(message.contains(&format!("{:#x}", layout.build_timestamp ^ 1)), "{message}");
        for layout in Layout::SUPPORTED {
            assert!(message.contains(layout.build_name), "{message}");
        }
    });
}

#[test]
fn an_unreadable_module_header_is_reported_as_such() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.patch(memory.module.base_address + 0x3C, &0xFFFF_FFFFu32.to_le_bytes());
        let error = Engine::with_memory(Box::new(Shared(memory))).err().unwrap();
        assert!(matches!(error, Error::UnsupportedBuild { build_timestamp: None, .. }));
        assert!(error.to_string().contains("unreadable"));
    });
}

#[test]
fn units_are_decoded_into_columns_with_stable_ids() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: 5 });
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 37, owner: 1, x: 300, y: 400, uniqueness: 9 });
        let mut engine = engine(&memory, source::UNITS);

        let frame = engine.acquire().unwrap();
        assert_eq!(frame.units.unit_type, [7, 37]);
        assert_eq!(frame.units.owner, [0, 1]);
        assert_eq!(frame.units.x, [100, 300]);
        assert_eq!(frame.units.y, [200, 400]);
        assert_eq!(frame.units.id.iter().map(|id| unit_slot(*id)).collect::<Vec<_>>(), [2, 5]);
        let first_ids = frame.units.id.clone();
        drop(frame);

        // Slot 5 is reused by a new unit: new id; slot 2 keeps its id.
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 37, owner: 1, x: 300, y: 400, uniqueness: 10 });
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.units.id[0], first_ids[0]);
        assert_ne!(frame.units.id[1], first_ids[1]);
    });
}

#[test]
fn unsubscribed_sources_are_not_read() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 0, x: 1, y: 1, uniqueness: 1 });
        let mut engine = engine(&memory, source::VIEWPORT);
        let frame = engine.acquire().unwrap();
        assert!(frame.units.id.is_empty());
        assert_eq!(memory.reads_in(POOL, 8 * layout.cunit.record_stride), 0);
    });
}

fn native_unit(layout: &Layout, slot: usize) -> usize {
    let c = &layout.cunit;
    POOL + slot * c.record_stride + c.selection_ptr_adjustment
}

fn link_native_list(layout: &Layout, memory: &FakeMemory, slots: &[usize], prev: usize, next: usize) {
    let stride = layout.cunit.record_stride;
    for (position, slot) in slots.iter().enumerate() {
        let record = POOL + slot * stride;
        let previous = if position == 0 { 0 } else { native_unit(layout, slots[position - 1]) };
        let following = slots.get(position + 1).map_or(0, |next| native_unit(layout, *next));
        memory.patch(record + prev, &encode_pointer(layout, previous));
        memory.patch(record + next, &encode_pointer(layout, following));
    }
}

/// Pool array-pointer and capacity globals sit inside the header block, so they are written into the block the header range shadows.
fn put_live_unit_lists(layout: &Layout, memory: &FakeMemory, slots: usize, header_lists: [&[usize]; 4], invisible: &[usize], pylon: &[usize]) {
    let c = &layout.cunit;
    let lists = c.unit_lists;
    memory.put_module(c.native_unit_list_header_module_offset, &vec![0; c.native_unit_list_header_bytes]);
    let header = memory.module.base_address + c.native_unit_list_header_module_offset;
    let inside = |rva: usize| header + (rva - c.native_unit_list_header_module_offset);
    memory.patch(inside(c.array_pointer_rva), &encode_pointer(layout, POOL + c.selection_ptr_adjustment));
    memory.patch(inside(c.capacity_pointer_rva), &(slots as u32).to_le_bytes());
    for (index, slots) in header_lists.iter().enumerate() {
        link_native_list(layout, memory, slots, lists.header_list_prev_link_offset, lists.header_list_next_link_offset);
        let head = slots.first().map_or(0, |slot| native_unit(layout, *slot));
        let tail = slots.last().map_or(0, |slot| native_unit(layout, *slot));
        memory.patch(header + lists.header_list_first_offsets[index], &encode_pointer(layout, head));
        memory.patch(header + lists.header_list_last_offsets[index], &encode_pointer(layout, tail));
    }
    for (slots, first, prev, next) in [
        (invisible, lists.invisible_list_first_module_rva, lists.invisible_list_prev_link_offset, lists.invisible_list_next_link_offset),
        (pylon, lists.pylon_list_first_module_rva, lists.pylon_list_prev_link_offset, lists.pylon_list_next_link_offset),
    ] {
        link_native_list(layout, memory, slots, prev, next);
        let head = slots.first().map_or(0, |slot| native_unit(layout, *slot));
        memory.put_module(first, &encode_pointer(layout, head));
    }
}

#[test]
fn the_pool_read_covers_only_bands_of_listed_units() {
    each_layout(|layout| {
        let memory = in_game(layout, 64);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 1 });
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 7, owner: 0, x: 20, y: 20, uniqueness: 2 });
        put_unit(layout, &memory, 10, FakeUnit { unit_type: 7, owner: 1, x: 30, y: 30, uniqueness: 3 });
        put_unit(layout, &memory, 20, FakeUnit { unit_type: 7, owner: 1, x: 40, y: 40, uniqueness: 4 });
        // Live-looking records no list reaches: one inside the band the walk reads, one past it.
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 15, y: 15, uniqueness: 9 });
        put_unit(layout, &memory, 30, FakeUnit { unit_type: 7, owner: 0, x: 50, y: 50, uniqueness: 5 });
        put_live_unit_lists(layout, &memory, 64, [&[1, 20, 3, 10], &[], &[], &[]], &[10], &[]);
        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let slots: Vec<u16> = frame.units.id.iter().map(|id| unit_slot(*id)).collect();
        assert_eq!(slots, [1, 3, 10, 20]);
        let stride = layout.cunit.record_stride;
        let reads = memory.reads.lock().unwrap();
        let pool_reads: Vec<&(usize, usize)> = reads.iter().filter(|(address, _)| (POOL..POOL + 64 * stride).contains(address)).collect();
        assert_eq!(pool_reads.len(), 1);
        assert_eq!(pool_reads[0], &(POOL + stride, 32 * stride));
    });
}

#[test]
fn a_unit_is_alive_with_a_sprite_and_no_die_order_in_the_active_hidden_or_revealer_list() {
    each_layout(|layout| {
        let memory = in_game(layout, 64);
        let c = &layout.cunit;
        for slot in 1..=8 {
            put_unit(layout, &memory, slot, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 1 });
        }
        put_unit(layout, &memory, 9, FakeUnit { unit_type: 85, owner: 0, x: 10, y: 10, uniqueness: 1 });
        put_unit(layout, &memory, 10, FakeUnit { unit_type: 85, owner: 0, x: 10, y: 10, uniqueness: 1 });
        let record = |slot: usize| POOL + slot * c.record_stride;
        memory.patch(record(2) + c.hit_points_offset, &0i32.to_le_bytes());
        memory.patch(record(3) + c.sprite_ptr_offset, &encode_pointer(layout, 0));
        memory.patch(record(4) + c.order_offset, &[0u8]);
        put_live_unit_lists(layout, &memory, 64, [&[1, 2, 3, 4, 10], &[5, 9], &[6], &[7]], &[8], &[]);
        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let slots: Vec<u16> = frame.units.id.iter().map(|id| unit_slot(*id)).collect();
        assert_eq!(slots, [1, 2, 5, 7, 10]);
    });
}

#[test]
fn a_broken_list_makes_the_read_take_the_whole_pool() {
    each_layout(|layout| {
        let memory = in_game(layout, 64);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 1 });
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 7, owner: 0, x: 20, y: 20, uniqueness: 2 });
        put_unit(layout, &memory, 30, FakeUnit { unit_type: 7, owner: 0, x: 50, y: 50, uniqueness: 5 });
        put_live_unit_lists(layout, &memory, 64, [&[1, 3], &[], &[], &[]], &[], &[]);
        let links = layout.cunit.unit_lists;
        memory.patch(POOL + 3 * layout.cunit.record_stride + links.header_list_prev_link_offset, &encode_pointer(layout, native_unit(layout, 7)));
        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let slots: Vec<u16> = frame.units.id.iter().map(|id| unit_slot(*id)).collect();
        assert_eq!(slots, [1, 3, 30]);
        let stride = layout.cunit.record_stride;
        let reads = memory.reads.lock().unwrap();
        assert_eq!(reads.iter().filter(|(address, size)| *address == POOL && *size == 64 * stride).count(), 1);
    });
}

#[test]
fn lists_that_name_no_unit_cannot_bound_the_pool() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 1 });
        put_live_unit_lists(layout, &memory, 8, [&[], &[], &[], &[]], &[], &[]);
        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let slots: Vec<u16> = frame.units.id.iter().map(|id| unit_slot(*id)).collect();
        assert_eq!(slots, [2]);
        let stride = layout.cunit.record_stride;
        assert!(memory.reads.lock().unwrap().iter().any(|(address, size)| *address == POOL && *size == 8 * stride));
    });
}

#[test]
fn a_new_root_starts_a_new_match() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, 0);
        let first = engine.acquire().unwrap().match_id;
        assert_eq!(engine.acquire().unwrap().match_id, first);
        memory.put(ROOT + 0x10_0000, &vec![0; layout.bwgame.read_bytes()]);
        memory.patch(
            memory.module.base_address + layout.menu_root.pointer,
            &encode_pointer(layout, ((ROOT + 0x10_0000) as u64 ^ layout.menu_root.xor_key) as usize),
        );
        assert_eq!(engine.acquire().unwrap().match_id, first + 1);
    });
}

#[test]
fn an_engine_that_reads_the_game_itself_keeps_the_last_frame_it_read_of_an_ended_match() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, source::UNITS);
        assert_eq!(engine.acquire_last().err(), Some(Error::NotInGame));
        engine.acquire().unwrap();
        let last = engine.acquire().unwrap();
        assert!(engine.holds_running_match());
        assert_eq!(engine.acquire_last().err(), Some(Error::NotInGame), "the match has not ended");
        let in_game_flag = memory.module.base_address + layout.scalars.session_is_in_game_offset;
        memory.patch(in_game_flag, &0u32.to_le_bytes());
        assert_eq!(engine.acquire().err(), Some(Error::NotInGame));
        assert!(!engine.holds_running_match());
        assert!(std::sync::Arc::ptr_eq(&engine.acquire_last().unwrap(), &last));
        memory.patch(in_game_flag, &1u32.to_le_bytes());
        let next = engine.acquire().unwrap();
        assert_ne!(next.match_id, last.match_id);
        assert!(std::sync::Arc::ptr_eq(&engine.acquire_last().unwrap(), &last), "it stays readable through the next match");
    });
}

#[test]
fn held_frames_are_not_reused_and_released_frames_are() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, source::UNITS);
        let held = engine.acquire().unwrap();
        let next = engine.acquire().unwrap();
        assert!(!std::sync::Arc::ptr_eq(&held, &next));
        assert_eq!(engine.sequence(), 2);
        let address = std::sync::Arc::as_ptr(&next);
        drop(next);
        let kept = engine.acquire().unwrap();
        assert_ne!(std::sync::Arc::as_ptr(&kept), address, "the engine keeps the last frame it read of the match");
        drop(kept);
        assert_eq!(std::sync::Arc::as_ptr(&engine.acquire().unwrap()), address);
        assert_eq!(held.flags & frame_flag::TORN, 0);
    });
}

/// The game's frame counter reads the next of `frames` each time, and the last one once the others are read.
struct FrameCounter {
    memory: std::sync::Arc<FakeMemory>,
    at: usize,
    frames: std::sync::Mutex<std::collections::VecDeque<u32>>,
}

impl FrameCounter {
    fn new(memory: &std::sync::Arc<FakeMemory>, layout: &Layout, frames: &[u32]) -> Box<Self> {
        let at = layout.frame_address(ROOT).unwrap();
        Box::new(Self { memory: std::sync::Arc::clone(memory), at, frames: std::sync::Mutex::new(frames.iter().copied().collect()) })
    }
}

impl ProcessMemory for FrameCounter {
    fn main_module(&self) -> ProcessModule {
        self.memory.module
    }
    fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
        if address != self.at || buffer.len() != 4 {
            return self.memory.read_into(address, buffer);
        }
        let mut frames = self.frames.lock().unwrap();
        let frame = if frames.len() > 1 { frames.pop_front().unwrap() } else { frames[0] };
        buffer.copy_from_slice(&frame.to_le_bytes());
        Ok(())
    }
    fn is_alive(&self) -> MemoryResult<bool> {
        Ok(true)
    }
}

#[test]
fn an_in_process_read_outside_the_game_threads_pass_reports_a_torn_frame() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = Engine::in_process_with(FrameCounter::new(&memory, layout, &[10, 11, 12])).unwrap();
        assert_ne!(engine.acquire().unwrap().flags & frame_flag::TORN, 0);
    });
}

#[test]
fn a_match_that_restarts_while_a_frame_is_read_is_a_new_match() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = Engine::with_memory(FrameCounter::new(&memory, layout, &[500, 500, 600, 3, 3])).unwrap();
        let first = engine.acquire().unwrap();
        let restarted = engine.acquire().unwrap();
        assert_eq!((restarted.game_frame, restarted.flags & frame_flag::TORN), (3, 0));
        assert_eq!(restarted.match_id, first.match_id + 1);
    });
}

#[test]
fn a_live_match_put_back_a_few_frames_goes_on_and_a_replay_put_back_is_a_new_match() {
    each_layout(|layout| {
        for (replay, frames, new) in [(0u32, [600, 600, 597, 597], false), (0, [600, 600, 570, 570], true), (1, [600, 600, 597, 597], true)] {
            let memory = in_game(layout, 4);
            memory.put_module(layout.scenario.is_replay, &replay.to_le_bytes());
            let mut engine = Engine::with_memory(FrameCounter::new(&memory, layout, &frames)).unwrap();
            let first = engine.acquire().unwrap();
            let back = engine.acquire().unwrap();
            assert_eq!(back.game_frame, frames[2]);
            assert_eq!(back.match_id != first.match_id, new, "replay {replay}, {} to {}", frames[0], frames[2]);
        }
    });
}

#[test]
fn a_bunker_passenger_is_loaded_and_names_the_bunker() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 125, owner: 0, x: 500, y: 500, uniqueness: 7 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 0, owner: 0, x: 500, y: 500, uniqueness: 3 });
        memory.patch(POOL + c.record_stride + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + 2 * c.record_stride + c.status_flags_offset, &(CUNIT_STATUS_IN_BUILDING | CUNIT_STATUS_IN_TRANSPORT).to_le_bytes());
        put_ptr(layout, &memory, 2, c.connected_unit_ptr_offset, 1);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let bunker = row_of(&frame, 125);
        let marine = row_of(&frame, 0);
        assert_eq!(marine.loaded, 1);
        assert_eq!(marine.transport, bunker.id);
        assert_eq!(bunker.loaded, 0);
        assert_eq!(bunker.transport, 0);
    });
}

#[test]
fn an_attached_addon_and_one_under_construction_name_the_addon() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 106, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 107, owner: 0, x: 200, y: 100, uniqueness: 2 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 113, owner: 0, x: 300, y: 100, uniqueness: 3 });
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 120, owner: 0, x: 400, y: 100, uniqueness: 4 });
        put_ptr(layout, &memory, 0, c.building_addon_ptr_offset, 1);
        put_ptr(layout, &memory, 2, c.build_unit_ptr_offset, 3);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 106).addon, row_of(&frame, 107).id);
        assert_eq!(row_of(&frame, 113).addon, row_of(&frame, 120).id);
        assert_eq!(row_of(&frame, 107).addon, 0);
    });
}

#[test]
fn a_larva_names_its_hatchery() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 35, owner: 5, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 131, owner: 5, x: 100, y: 120, uniqueness: 2 });
        put_ptr(layout, &memory, 0, c.connected_unit_ptr_offset, 1);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let larva = row_of(&frame, 35);
        assert_eq!(larva.hatchery, row_of(&frame, 131).id);
        assert_eq!(row_of(&frame, 131).hatchery, 0);
        assert_eq!(larva.loaded, 0);
        assert_eq!(larva.transport, 0);

        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 1, x: 100, y: 140, uniqueness: 3 });
        put_ptr(layout, &memory, 0, c.connected_unit_ptr_offset, 2);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 35).hatchery, row_of(&frame, 7).id);
    });
}

#[test]
fn powered_follows_the_unpowered_status_bit_for_every_unit_type() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 154, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 156, owner: 0, x: 200, y: 200, uniqueness: 2 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 111, owner: 0, x: 300, y: 300, uniqueness: 3 });
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 0, owner: 0, x: 400, y: 400, uniqueness: 4 });
        let unpowered = (CUNIT_STATUS_COMPLETED | CUNIT_STATUS_PROTOSS_UNPOWERED).to_le_bytes();
        for slot in 0..4 {
            memory.patch(POOL + slot * c.record_stride + c.status_flags_offset, &unpowered);
        }
        memory.patch(POOL + c.record_stride + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 154).powered, 0);
        assert_eq!(row_of(&frame, 156).powered, 1);
        assert_eq!(row_of(&frame, 111).powered, 0);
        assert_eq!(row_of(&frame, 0).powered, 0);
    });
}

#[test]
fn an_idle_unit_builds_nothing_and_has_no_train_time() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 41, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 111, owner: 0, x: 200, y: 200, uniqueness: 2 });
        memory.patch(POOL + layout.cunit.record_stride + layout.cunit.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        for unit_type in [41, 111] {
            let row = row_of(&frame, unit_type);
            assert_eq!(row.build_type, 228);
            assert_eq!(row.remaining_train_frames, 0);
        }
    });
}

#[test]
fn a_barracks_training_a_marine_reports_the_queue_and_countdowns() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 0, owner: 0, x: 100, y: 140, uniqueness: 2 });
        memory.patch(POOL + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + c.build_queue_slot_offset, &0u8.to_le_bytes());
        memory.patch(POOL + c.build_queue_type_offset, &0u16.to_le_bytes());
        memory.patch(POOL + c.build_queue_type_offset + 2, &1u16.to_le_bytes());
        for slot in 2..5 {
            memory.patch(POOL + c.build_queue_type_offset + slot * 2, &228u16.to_le_bytes());
        }
        memory.patch(POOL + c.secondary_order_offset, &CUNIT_ORDER_TRAIN.to_le_bytes());
        put_ptr(layout, &memory, 0, c.build_unit_ptr_offset, 1);
        memory.patch(POOL + c.record_stride + c.build_unit_remaining_time_offset, &300u16.to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let barracks = row_of(&frame, 111);
        assert_eq!(barracks.build_type, 228);
        assert_eq!(barracks.remaining_build_frames, 0);
        assert_eq!(barracks.remaining_train_frames, 300);
        assert_eq!((barracks.train_queue_0, barracks.train_queue_1), (0, 1));
        assert_eq!((barracks.train_queue_2, barracks.train_queue_3, barracks.train_queue_4), (228, 228, 228));
        assert_eq!(barracks.researching, 0);
        assert_eq!(barracks.upgrading, 0);
    });
}

#[test]
fn research_and_upgrade_orders_set_their_flags() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 111, owner: 0, x: 200, y: 100, uniqueness: 2 });
        memory.patch(POOL + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + c.order_offset, &CUNIT_ORDER_RESEARCH.to_le_bytes());
        memory.patch(POOL + c.production_remaining_time_offset, &200u16.to_le_bytes());
        memory.patch(POOL + c.research_tech_type_offset, &1u8.to_le_bytes());
        memory.patch(POOL + c.record_stride + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + c.record_stride + c.order_offset, &CUNIT_ORDER_UPGRADE.to_le_bytes());
        memory.patch(POOL + c.record_stride + c.production_remaining_time_offset, &150u16.to_le_bytes());
        memory.patch(POOL + c.record_stride + c.upgrade_type_offset, &5u8.to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.units.researching, [1, 0]);
        assert_eq!(frame.units.upgrading, [0, 1]);
        assert_eq!(frame.units.tech, [1, 44]);
        assert_eq!(frame.units.remaining_research_frames, [200, 0]);
        assert_eq!(frame.units.upgrade, [61, 5]);
        assert_eq!(frame.units.remaining_upgrade_frames, [0, 150]);
    });
}

#[test]
fn an_unfinished_building_reports_its_own_type_and_countdown() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 131, owner: 5, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.order_offset, &CUNIT_ORDER_INCOMPLETE_BUILDING.to_le_bytes());
        memory.patch(POOL + c.build_unit_remaining_time_offset, &400u16.to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let hatchery = row_of(&frame, 131);
        assert_eq!(hatchery.build_type, 131);
        assert_eq!(hatchery.remaining_build_frames, 400);
        assert_eq!(hatchery.completed, 0);
    });
}

fn put_build_queue(layout: &Layout, memory: &FakeMemory, slot: usize, active: u8, queue: [u16; 5]) {
    let c = &layout.cunit;
    let at = POOL + slot * c.record_stride;
    memory.patch(at + c.build_queue_slot_offset, &[active]);
    for (index, entry) in queue.iter().enumerate() {
        memory.patch(at + c.build_queue_type_offset + index * 2, &entry.to_le_bytes());
    }
}

#[test]
fn the_order_decides_the_build_type_of_any_unit_type() {
    each_layout(|layout| {
        let memory = in_game(layout, 16);
        let c = &layout.cunit;
        let order_at = |slot: usize| POOL + slot * c.record_stride + c.order_offset;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(0), &[30]);
        put_build_queue(layout, &memory, 0, 2, [228, 228, 111, 228, 228]);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 64, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(1), &[31]);
        put_build_queue(layout, &memory, 1, 0, [160, 228, 228, 228, 228]);
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(2), &[33]);
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(3), &[44]);
        put_ptr(layout, &memory, 2, c.build_unit_ptr_offset, 3);
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 36, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(4), &[42]);
        put_build_queue(layout, &memory, 4, 1, [228, 37, 228, 228, 228]);
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 149, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(5), &[45]);
        put_unit(layout, &memory, 6, FakeUnit { unit_type: 154, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(order_at(6), &[48]);
        put_unit(layout, &memory, 7, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_build_queue(layout, &memory, 7, 0, [111, 228, 228, 228, 228]);

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let build_types: Vec<u16> = (0..8).map(|slot| frame.units.row(slot).expect("row").build_type).collect();
        assert_eq!(build_types, [111, 160, 111, 111, 37, 149, 154, 228]);
    });
}

#[test]
fn the_build_queue_is_read_for_any_unit_type_from_the_active_slot() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 72, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_build_queue(layout, &memory, 0, 3, [73, 228, 228, 73, 73]);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_build_queue(layout, &memory, 1, 0, [0, 228, 1, 228, 228]);
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_build_queue(layout, &memory, 2, 4, [0, 1, 2, 3, 4]);
        // An empty queue; a Marine's queue is not read as a unit type.
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 0, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 131, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_build_queue(layout, &memory, 4, 7, [228, 228, 132, 228, 228]);
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_build_queue(layout, &memory, 5, 0, [0, 229, 228, 228, 228]);

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let queue = |slot: usize| {
            let row = frame.units.row(slot).expect("row");
            [row.train_queue_0, row.train_queue_1, row.train_queue_2, row.train_queue_3, row.train_queue_4]
        };
        let none = 228u16;
        assert_eq!(queue(0), [73, 73, 73, none, none]);
        assert_eq!(queue(1), [0, none, none, none, none]);
        assert_eq!(queue(2), [4, 0, 1, 2, 3]);
        assert_eq!(queue(3), [none; 5]);
        assert_eq!(queue(4), [132, none, none, none, none]);
        assert_eq!(queue(5), [u16::UNKNOWN; 5]);
    });
}

#[test]
fn a_nuclear_silo_building_a_nuke_queues_the_nuclear_missile() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 108, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 108, owner: 0, x: 200, y: 100, uniqueness: 2 });
        memory.patch(POOL + c.secondary_order_offset, &CUNIT_ORDER_TRAIN.to_le_bytes());
        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let (building, idle) = (frame.units.row(0).expect("row"), frame.units.row(1).expect("row"));
        assert_eq!((building.train_queue_0, building.train_queue_1), (14, 228));
        assert_eq!(idle.train_queue_0, 228);
    });
}

#[test]
fn the_train_countdown_is_the_remaining_time_of_the_build_unit_of_any_unit() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.record_stride + c.build_unit_remaining_time_offset, &640u16.to_le_bytes());
        put_ptr(layout, &memory, 0, c.build_unit_ptr_offset, 1);

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        assert_eq!(frame.units.row(0).expect("row").remaining_train_frames, 640);
        assert_eq!(frame.units.row(2).expect("row").remaining_train_frames, 0);
    });
}

const ALL: u64 = source::UPGRADES | source::TECHS | source::BULLETS | source::VISION;
const TILES: usize = 0x4000_0000;
const SPRITE: usize = 0x5000_0000;
const BULLET_POOL: usize = 0x6000_0000;

fn all_players_active(layout: &Layout, memory: &FakeMemory) {
    let mut identities = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for (slot, entry) in identities.chunks_exact_mut(PLAYER_IDENTITY_ENTRY_STRIDE).enumerate() {
        entry[..4].copy_from_slice(&(slot as u32).to_le_bytes());
        entry[8] = 1;
    }
    memory.put_module(layout.scalars.player_identity_table_offset, &identities);
}

#[test]
fn upgrades_and_techs_are_decoded_per_player() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        all_players_active(layout, &memory);
        // Player 2: SC upgrade 5 at level 1/3 in progress; BW upgrade 46+6 at 2/3. Player 0 has none.
        memory.patch(ROOT + layout.bwgame.current_upgrade_sc_offset + 2 * BWGAME_SC_UPGRADE_COUNT + 5, &[1]);
        memory.patch(ROOT + layout.bwgame.max_upgrade_sc_offset + 2 * BWGAME_SC_UPGRADE_COUNT + 5, &[3]);
        memory.patch(ROOT + layout.bwgame.upgrade_in_progress_offset + 2 * layout.bwgame.upgrade_in_progress_stride, &[1 << 5]);
        memory.patch(ROOT + layout.bwgame.current_upgrade_bw_offset + 2 * BWGAME_BW_UPGRADE_COUNT + 6, &[2]);
        memory.patch(ROOT + layout.bwgame.max_upgrade_bw_offset + 2 * BWGAME_BW_UPGRADE_COUNT + 6, &[3]);
        // Player 2: SC tech 4 researched and available; BW tech 24+3 available and being researched.
        memory.patch(ROOT + layout.bwgame.tech_researched_sc_offset + 2 * BWGAME_SC_TECH_COUNT + 4, &[1]);
        memory.patch(ROOT + layout.bwgame.tech_available_sc_offset + 2 * BWGAME_SC_TECH_COUNT + 4, &[1]);
        memory.patch(ROOT + layout.bwgame.tech_available_bw_offset + 2 * BWGAME_BW_TECH_COUNT + 3, &[1]);
        memory.patch(ROOT + layout.bwgame.tech_researching_bitset_offset + 2 * layout.bwgame.tech_bitset_stride + 3, &[1 << 3]);
        memory.patch(ROOT + layout.bwgame.tech_researching_bitset_offset + 2 * layout.bwgame.tech_bitset_stride, &[1 << 2]);
        let frame = engine(&memory, ALL).acquire().unwrap();

        let upgrades = &frame.upgrades;
        assert_eq!(upgrades.player, [2, 2]);
        assert_eq!(upgrades.upgrade_type, [5, 52]);
        assert_eq!(upgrades.level, [1, 2]);
        assert_eq!(upgrades.max_level, [3, 3]);
        assert_eq!(upgrades.in_progress, [1, 0]);
        assert_eq!(upgrades.remaining_frames, [u32::MAX, 0]);

        let techs = &frame.techs;
        assert_eq!(techs.rows(), 8 * BWGAME_TOTAL_TECH_COUNT);
        let row = |player: usize, tech: usize| techs.row(player * BWGAME_TOTAL_TECH_COUNT + tech).unwrap();
        let state = |player, tech| {
            let row = row(player, tech);
            (row.researched, row.available, row.in_progress, row.remaining_frames)
        };
        assert_eq!(state(2, 4), (1, 1, 0, 0));
        assert_eq!(state(2, 27), (0, 1, 1, u32::MAX));
        assert_eq!(state(2, 2), (0, 0, 1, u32::MAX));
        assert_eq!(state(0, 27), (0, 0, 0, 0));
    });
}

#[test]
fn upgrades_and_techs_are_not_read_unless_subscribed() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        assert_eq!((frame.upgrades.rows(), frame.techs.rows()), (0, 0));
        assert_eq!(memory.reads_in(ROOT + layout.bwgame.tech_available_sc_offset, layout.bwgame.upgrade_in_progress_offset), 0);
    });
}

fn put_bullets(layout: &Layout, memory: &FakeMemory, active: usize, fill: impl Fn(&mut [u8])) {
    let record = |slot: usize| BULLET_POOL + slot * layout.bullet.record_bytes;
    let put = |raw: &mut [u8], at: usize, value: usize| raw[at..at + layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, value));
    let mut pool = vec![0u8; layout.bullet.capacity * layout.bullet.record_bytes];
    pool[active * layout.bullet.record_bytes + layout.bullet.active_marker_offset] = 1;
    fill(&mut pool[active * layout.bullet.record_bytes..][..layout.bullet.record_bytes]);
    memory.put(BULLET_POOL, &pool);
    let mut root = vec![0u8; layout.bullet.root_block_bytes];
    put(&mut root, layout.bullet.root_pool_base_offset, BULLET_POOL);
    put(&mut root, layout.bullet.root_active_head_offset, record(active));
    put(&mut root, layout.bullet.root_active_tail_offset, record(active));
    memory.put_module(layout.bullet.root_block_module_offset, &root);
}

#[test]
fn bullets_are_decoded_with_unit_relations_and_visibility() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: 5 });
        memory.put(SPRITE, &[0; 0x20]);
        memory.patch(SPRITE + layout.csprite.visibility_flags_offset, &[0b101]);
        let target_ptr = POOL + 2 * layout.cunit.record_stride + layout.cunit.selection_ptr_adjustment;
        put_bullets(layout, &memory, 7, |record| {
            record[layout.bullet.type_offset..][..2].copy_from_slice(&144u16.to_le_bytes());
            record[layout.bullet.position_x_offset..][..2].copy_from_slice(&(-5i16).to_le_bytes());
            record[layout.bullet.position_y_offset..][..2].copy_from_slice(&77i16.to_le_bytes());
            record[layout.bullet.source_player_offset] = 3;
            record[layout.bullet.remove_timer_offset] = 9;
            record[layout.bullet.sprite_ptr_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, SPRITE));
            record[layout.bullet.target_unit_ptr_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, target_ptr));
            record[layout.bullet.source_unit_ptr_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, target_ptr));
        });

        let frame = engine(&memory, source::UNITS | source::BULLETS).acquire().unwrap();
        let bullets = &frame.bullets;
        assert_eq!(bullets.id, [8]);
        assert_eq!((bullets.bullet_type[0], bullets.x[0], bullets.y[0]), (144, -5, 77));
        assert_eq!((bullets.owner[0], bullets.remove_timer[0], bullets.visible_to[0]), (3, 9, 0b101));
        assert_eq!(bullets.source, frame.units.id[..1]);
        assert_eq!(bullets.target, bullets.source);

        let alone = engine(&memory, source::BULLETS).acquire().unwrap();
        assert_eq!(alone.bullets.source, bullets.source);
    });
}

#[test]
fn bullets_are_not_read_unless_subscribed() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        put_bullets(layout, &memory, 0, |_| {});
        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        assert_eq!(frame.bullets.id.len(), 0);
        assert_eq!(memory.reads_in(BULLET_POOL, layout.bullet.capacity * layout.bullet.record_bytes), 0);
        let frame = engine(&memory, source::BULLETS).acquire().unwrap();
        assert_eq!(frame.bullets.id, [1]);
    });
}

#[test]
fn vision_masks_and_map_size_are_decoded() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.patch(ROOT + layout.bwgame.map_width_offset, &[3, 0, 2, 0]);
        memory.put_module(layout.map.active_tile_pointer_module_offset, &encode_pointer(layout, TILES));
        // Tile flag bytes: a set bit means not visible / not explored.
        let mut tiles = vec![0xffu8; 6 * 4];
        tiles[0] = !0b0000_0101;
        tiles[1] = !0b0000_0001;
        tiles[4 * 5] = 0;
        tiles[4 * 5 + 1] = 0;
        memory.put(TILES, &tiles);
        let frame = engine(&memory, source::VISION).acquire().unwrap();
        assert_eq!((frame.map_width, frame.map_height), (3, 2));
        assert_eq!(frame.vision.visible, [0b101, 0, 0, 0, 0, 0xff]);
        assert_eq!(frame.vision.explored, [0b001, 0, 0, 0, 0, 0xff]);
    });
}

#[test]
fn vision_is_not_read_unless_subscribed() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.patch(ROOT + layout.bwgame.map_width_offset, &[3, 0, 2, 0]);
        memory.put_module(layout.map.active_tile_pointer_module_offset, &encode_pointer(layout, TILES));
        memory.put(TILES, &[0; 24]);
        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        assert_eq!((frame.map_width, frame.vision.visible.len()), (0, 0));
        assert_eq!(memory.reads_in(TILES, 24), 0);
        assert_eq!(memory.reads_in(ROOT + layout.bwgame.map_width_offset, 4), 0);
    });
}

#[test]
fn an_upgrade_in_progress_takes_its_remaining_frames_from_the_building() {
    each_layout(|layout| {
        let c = &layout.cunit;
        let memory = in_game(layout, 4);
        all_players_active(layout, &memory);
        memory.patch(ROOT + layout.bwgame.max_upgrade_sc_offset + 2 * BWGAME_SC_UPGRADE_COUNT + 5, &[3]);
        memory.patch(ROOT + layout.bwgame.upgrade_in_progress_offset + 2 * layout.bwgame.upgrade_in_progress_stride, &[1 << 5]);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 122, owner: 2, x: 50, y: 50, uniqueness: 1 });
        let record = POOL + c.record_stride;
        memory.patch(record + c.order_offset, &[76]);
        memory.patch(record + c.upgrade_type_offset, &[5]);
        memory.patch(record + c.production_remaining_time_offset, &300u16.to_le_bytes());
        let frame = engine(&memory, source::UPGRADES).acquire().unwrap();
        assert_eq!(frame.upgrades.upgrade_type, [5]);
        assert_eq!(frame.upgrades.remaining_frames, [300]);
    });
}

#[test]
fn a_rally_building_reports_its_rally_point_and_unit() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 111, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 0, owner: 0, x: 300, y: 300, uniqueness: 2 });
        memory.patch(POOL + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + c.rally_position_x_offset, &500i16.to_le_bytes());
        memory.patch(POOL + c.rally_position_y_offset, &600i16.to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let barracks = row_of(&frame, 111);
        assert_eq!((barracks.rally_x, barracks.rally_y), (500, 600));
        assert_eq!(barracks.rally_unit, 0, "no rally unit pointer");
        assert_eq!(row_of(&frame, 0).rally_x, i16::UNKNOWN);
        assert_eq!(row_of(&frame, 0).rally_unit, 0);

        // The rally position is the raw one: a lifting building, an unset (0, 0) and an off-map value publish as they stand.
        put_ptr(layout, &memory, 0, c.rally_unit_ptr_offset, 1);
        memory.patch(POOL + c.order_offset, &6u8.to_le_bytes());
        let frame = engine.acquire().unwrap();
        let barracks = row_of(&frame, 111);
        assert_eq!((barracks.rally_x, barracks.rally_y), (500, 600));
        assert_eq!(barracks.rally_unit, row_of(&frame, 0).id);
        memory.patch(POOL + c.rally_position_x_offset, &(-1i16).to_le_bytes());
        memory.patch(POOL + c.rally_position_y_offset, &0i16.to_le_bytes());
        let frame = engine.acquire().unwrap();
        assert_eq!((row_of(&frame, 111).rally_x, row_of(&frame, 111).rally_y), (-1, 0));
    });
}

#[test]
fn every_unit_type_that_produces_units_reports_a_rally_point() {
    each_layout(|layout| {
        let memory = in_game(layout, 24);
        let c = &layout.cunit;
        let producers = [72u16, 81, 82, 83, 106, 111, 113, 114, 130, 131, 132, 133, 154, 155, 160, 167];
        for (slot, unit_type) in producers.iter().enumerate() {
            put_unit(layout, &memory, slot, FakeUnit { unit_type: *unit_type, owner: 0, x: 100, y: 100, uniqueness: 1 });
            memory.patch(POOL + slot * c.record_stride + c.rally_position_x_offset, &(300 + slot as i16).to_le_bytes());
            memory.patch(POOL + slot * c.record_stride + c.rally_position_y_offset, &(400 + slot as i16).to_le_bytes());
        }
        put_unit(layout, &memory, 16, FakeUnit { unit_type: 107, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 17, FakeUnit { unit_type: 134, owner: 0, x: 100, y: 100, uniqueness: 1 });

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        for (slot, unit_type) in producers.iter().enumerate() {
            let row = frame.units.row(slot).expect("row");
            assert_eq!((row.rally_x, row.rally_y), (300 + slot as i16, 400 + slot as i16), "type {unit_type}");
        }
        for slot in [16, 17] {
            assert_eq!(frame.units.row(slot).expect("row").rally_x, i16::UNKNOWN);
        }
    });
}

#[test]
fn a_gathering_worker_names_its_gas_building() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 2, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 110, owner: 2, x: 100, y: 120, uniqueness: 2 });
        memory.patch(POOL + c.order_offset, &80u8.to_le_bytes());
        put_ptr(layout, &memory, 0, c.gas_resource_ptr_offset, 1);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).gas_building, row_of(&frame, 110).id);

        memory.patch(POOL + c.order_offset, &3u8.to_le_bytes());
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).gas_building, 0);

        memory.patch(POOL + c.order_offset, &80u8.to_le_bytes());
        memory.patch(POOL + c.record_stride + c.owner_offset, &[3u8]);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).gas_building, 0);
    });
}

#[test]
fn a_hatchery_counts_down_larva_with_any_number_connected() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 131, owner: 5, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 0, owner: 0, x: 50, y: 50, uniqueness: 9 });
        memory.patch(POOL + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + c.larva_timer_offset, &[37u8]);
        memory.patch(POOL + c.order_queue_timer_offset, &[4u8]);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        // 37 * 9 + (4 + 8) % 9 = 336; a non-hatchery type reads 0.
        assert_eq!(row_of(&frame, 131).larva_frames, 336);
        assert_eq!(row_of(&frame, 0).larva_frames, 0);

        for slot in 1..=3 {
            put_unit(layout, &memory, slot, FakeUnit { unit_type: 35, owner: 5, x: 100, y: 110, uniqueness: slot as u8 });
            put_ptr(layout, &memory, slot, c.connected_unit_ptr_offset, 0);
            let frame = engine.acquire().unwrap();
            assert_eq!(row_of(&frame, 131).larva_frames, 336);
        }

        memory.patch(POOL + c.status_flags_offset, &0u32.to_le_bytes());
        memory.patch(POOL + 3 * c.record_stride + c.order_offset, &[0u8]);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 131).larva_frames, 336);
    });
}

#[test]
fn tanks_goliaths_and_turrets_name_each_other() {
    each_layout(|layout| {
        let memory = in_game(layout, 64);
        let c = &layout.cunit;
        let pairs = [(3u16, 4u16), (5, 6), (30, 31), (17, 18), (23, 24), (25, 26)];
        // Turrets are in no list, and sit past the band the list walk reads.
        for (index, (unit_type, turret_type)) in pairs.into_iter().enumerate() {
            put_unit(layout, &memory, index, FakeUnit { unit_type, owner: 0, x: 100, y: 100, uniqueness: 1 });
            put_unit(layout, &memory, 50 + index, FakeUnit { unit_type: turret_type, owner: 0, x: 100, y: 100, uniqueness: 2 });
            put_ptr(layout, &memory, index, c.sub_unit_ptr_offset, 50 + index);
            put_ptr(layout, &memory, 50 + index, c.sub_unit_ptr_offset, index);
        }
        put_unit(layout, &memory, 60, FakeUnit { unit_type: 6, owner: 0, x: 100, y: 100, uniqueness: 3 });
        put_ptr(layout, &memory, 60, c.sub_unit_ptr_offset, 1);
        put_live_unit_lists(layout, &memory, 64, [&[0, 1, 2, 3, 4, 5], &[], &[], &[]], &[], &[]);

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let slots: Vec<u16> = frame.units.id.iter().map(|id| unit_slot(*id)).collect();
        assert_eq!(slots, [0, 1, 2, 3, 4, 5, 50, 51, 52, 53, 54, 55]);
        for (index, (_, turret_type)) in pairs.into_iter().enumerate() {
            assert_eq!(frame.units.sub_unit[index], frame.units.id[6 + index]);
            assert_eq!(frame.units.sub_unit[6 + index], frame.units.id[index]);
            assert_eq!(frame.units.unit_type[6 + index], turret_type);
        }
    });
}

#[test]
fn an_unfinished_gas_building_reports_its_resource_group() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 110, owner: 1, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.resource_group_offset, &[5u8]);
        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        assert_eq!(row_of(&frame, 110).resource_group, 5);
    });
}

#[test]
fn relation_columns_name_their_targets() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 3, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 4, owner: 0, x: 100, y: 100, uniqueness: 2 });
        put_ptr(layout, &memory, 0, c.sub_unit_ptr_offset, 1);
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 0, owner: 0, x: 200, y: 200, uniqueness: 3 });
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 1, owner: 0, x: 300, y: 300, uniqueness: 4 });
        put_ptr(layout, &memory, 2, c.move_target_unit_ptr_offset, 3);
        memory.patch(POOL + 2 * c.record_stride + c.move_target_position_x_offset, &280i16.to_le_bytes());
        memory.patch(POOL + 2 * c.record_stride + c.move_target_position_y_offset, &290i16.to_le_bytes());
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 113, owner: 0, x: 400, y: 100, uniqueness: 5 });
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 120, owner: 0, x: 450, y: 100, uniqueness: 6 });
        put_ptr(layout, &memory, 4, c.build_unit_ptr_offset, 5);
        put_unit(layout, &memory, 6, FakeUnit { unit_type: 134, owner: 5, x: 500, y: 500, uniqueness: 7 });
        put_unit(layout, &memory, 7, FakeUnit { unit_type: 134, owner: 5, x: 600, y: 500, uniqueness: 8 });
        memory.patch(POOL + 6 * c.record_stride + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + 7 * c.record_stride + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        put_ptr(layout, &memory, 6, c.resource_amount_offset, 7);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 3).sub_unit, row_of(&frame, 4).id);
        assert_eq!(row_of(&frame, 4).sub_unit, 0);
        let marine = row_of(&frame, 0);
        assert_eq!(marine.move_target, row_of(&frame, 1).id);
        assert_eq!((marine.move_target_x, marine.move_target_y), (280, 290));
        assert_eq!(row_of(&frame, 113).build_unit, row_of(&frame, 120).id);
        let canal = row_of(&frame, 134);
        assert_eq!(canal.nydus_exit, frame.units.id[7]);
        assert_eq!(frame.units.nydus_exit[7], 0, "the other end has no exit set");

        put_ptr(layout, &memory, 2, c.move_target_unit_ptr_offset, 2);
        put_ptr(layout, &memory, 2, c.order_target_unit_ptr_offset, 2);
        put_ptr(layout, &memory, 3, c.build_unit_ptr_offset, 3);
        memory.patch(POOL + 5 * c.record_stride + c.owner_offset, &[1]);
        let frame = engine.acquire().unwrap();
        let marine = row_of(&frame, 0);
        assert_eq!((marine.move_target, marine.order_target), (marine.id, marine.id));
        assert_eq!(row_of(&frame, 1).build_unit, row_of(&frame, 1).id);
        assert_eq!(row_of(&frame, 113).build_unit, row_of(&frame, 120).id, "another owner's unit");
    });
}

#[test]
fn a_build_unit_of_another_owner_gives_its_type_and_countdown() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.order_offset, &[33]);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 111, owner: 1, x: 100, y: 100, uniqueness: 2 });
        memory.patch(POOL + c.record_stride + c.build_unit_remaining_time_offset, &500u16.to_le_bytes());
        put_ptr(layout, &memory, 0, c.build_unit_ptr_offset, 1);

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let scv = frame.units.row(0).expect("row");
        assert_eq!((scv.build_unit, scv.build_type, scv.remaining_train_frames), (frame.units.id[1], 111, 500));
    });
}

#[test]
fn a_unit_names_the_live_unit_its_power_up_slot_points_at() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 215, owner: 11, x: 100, y: 120, uniqueness: 2 });
        put_ptr(layout, &memory, 0, c.worker_power_up_ptr_offset, 1);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).power_up, row_of(&frame, 215).id);
        assert_eq!(row_of(&frame, 215).power_up, 0);

        memory.patch(POOL + c.worker_power_up_ptr_offset, &encode_pointer(layout, 0));
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).power_up, 0);
    });
}

fn unit_ptr(layout: &Layout, slot: Option<usize>) -> Vec<u8> {
    let c = &layout.cunit;
    encode_pointer(layout, slot.map_or(0, |slot| POOL + slot * c.record_stride + c.selection_ptr_adjustment))
}

fn put_fighter(layout: &Layout, memory: &FakeMemory, slot: usize, parent: usize, prev: Option<usize>, next: Option<usize>, launched: u8) {
    let c = &layout.cunit;
    let at = POOL + slot * c.record_stride;
    memory.patch(at + c.hangar_in_head_ptr_offset, &unit_ptr(layout, Some(parent)));
    memory.patch(at + c.hangar_in_head_ptr_offset + layout.pointer_bytes, &unit_ptr(layout, prev));
    memory.patch(at + c.hangar_in_count_offset, &unit_ptr(layout, next));
    memory.patch(at + c.hangar_launched_offset, &[launched]);
}

fn put_hangar(layout: &Layout, memory: &FakeMemory, slot: usize, docked_head: Option<usize>, launched_head: Option<usize>, docked: u8, launched: u8) {
    let c = &layout.cunit;
    let at = POOL + slot * c.record_stride;
    memory.patch(at + c.hangar_in_head_ptr_offset, &unit_ptr(layout, docked_head));
    memory.patch(at + c.hangar_in_head_ptr_offset + layout.pointer_bytes, &unit_ptr(layout, launched_head));
    memory.patch(at + c.hangar_in_count_offset, &[docked]);
    memory.patch(at + c.hangar_out_count_offset, &[launched]);
}

#[test]
fn interceptors_and_scarabs_name_their_parent_by_hangar_half() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        // Carrier 0 holds interceptors 1 and 2 docked (2 is the newer, the list head) and 3 launched.
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 72, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 73, owner: 0, x: 0, y: 0, uniqueness: 2 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 73, owner: 0, x: 0, y: 0, uniqueness: 3 });
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 73, owner: 0, x: 400, y: 400, uniqueness: 4 });
        put_hangar(layout, &memory, 0, Some(2), Some(3), 2, 1);
        put_fighter(layout, &memory, 1, 0, None, Some(2), 0);
        put_fighter(layout, &memory, 2, 0, Some(1), None, 0);
        put_fighter(layout, &memory, 3, 0, None, None, 1);
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 83, owner: 0, x: 200, y: 200, uniqueness: 5 });
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 85, owner: 0, x: 0, y: 0, uniqueness: 6 });
        put_hangar(layout, &memory, 4, Some(5), None, 1, 0);
        put_fighter(layout, &memory, 5, 4, None, None, 0);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let row = |slot: usize| frame.units.row(slot).expect("row");
        let (carrier, reaver) = (row(0), row(4));
        assert_eq!(carrier.interceptors, 3);
        assert_eq!(carrier.scarabs, 0);
        for docked in [1, 2] {
            assert_eq!((row(docked).carrier, row(docked).loaded, row(docked).transport), (carrier.id, 1, carrier.id));
        }
        assert_eq!((row(3).carrier, row(3).loaded, row(3).transport), (carrier.id, 0, 0));
        assert_eq!(reaver.scarabs, 1);
        assert_eq!(reaver.interceptors, 0);
        assert_eq!(reaver.carrier, 0);
        assert_eq!((row(5).carrier, row(5).loaded, row(5).transport), (0, 1, reaver.id));

        let c = &layout.cunit;
        memory.patch(POOL + c.record_stride + c.hangar_launched_offset, &[1u8]);
        let frame = engine.acquire().unwrap();
        let launched = frame.units.row(1).expect("row");
        assert_eq!((launched.carrier, launched.loaded, launched.transport), (carrier.id, 0, 0));
    });
}

#[test]
fn hero_carriers_and_reavers_count_and_carry_their_fighters() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 82, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 73, owner: 0, x: 0, y: 0, uniqueness: 2 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 73, owner: 0, x: 400, y: 400, uniqueness: 3 });
        put_hangar(layout, &memory, 0, Some(1), Some(2), 1, 1);
        put_fighter(layout, &memory, 1, 0, None, None, 0);
        put_fighter(layout, &memory, 2, 0, None, None, 1);
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 81, owner: 0, x: 200, y: 200, uniqueness: 4 });
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 85, owner: 0, x: 0, y: 0, uniqueness: 5 });
        put_hangar(layout, &memory, 3, Some(4), None, 1, 0);
        put_fighter(layout, &memory, 4, 3, None, None, 0);

        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let row = |slot: usize| frame.units.row(slot).expect("row");
        let (gantrithor, warbringer) = (row(0), row(3));
        assert_eq!((gantrithor.interceptors, gantrithor.scarabs), (2, 0));
        assert_eq!((warbringer.scarabs, warbringer.interceptors), (1, 0));
        assert_eq!((row(1).carrier, row(1).loaded, row(1).transport), (gantrithor.id, 1, gantrithor.id));
        assert_eq!((row(2).carrier, row(2).loaded, row(2).transport), (gantrithor.id, 0, 0));
        assert_eq!((row(4).loaded, row(4).transport), (1, warbringer.id));
    });
}

#[test]
fn a_spider_mine_is_loaded_in_its_vulture_like_a_docked_fighter() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 2, owner: 0, x: 100, y: 100, uniqueness: 1 });
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 13, owner: 0, x: 100, y: 100, uniqueness: 2 });
        put_fighter(layout, &memory, 1, 0, None, None, 0);
        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let vulture = frame.units.row(0).expect("row");
        let mine = frame.units.row(1).expect("row");
        assert_eq!((mine.loaded, mine.transport), (1, vulture.id));

        memory.patch(POOL + layout.cunit.record_stride + layout.cunit.hangar_launched_offset, &[1u8]);
        let mine = engine.acquire().unwrap().units.row(1).expect("row");
        assert_eq!((mine.loaded, mine.transport), (0, 0));
    });
}

#[test]
fn a_link_to_a_slot_the_lists_did_not_reach_names_no_unit() {
    each_layout(|layout| {
        let memory = in_game(layout, 64);
        let c = &layout.cunit;
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 1 });
        put_unit(layout, &memory, 30, FakeUnit { unit_type: 7, owner: 0, x: 50, y: 50, uniqueness: 5 });
        put_ptr(layout, &memory, 1, c.order_target_unit_ptr_offset, 30);
        put_live_unit_lists(layout, &memory, 64, [&[1], &[], &[], &[]], &[], &[]);
        let prev_link = POOL + c.record_stride + c.unit_lists.header_list_prev_link_offset;
        memory.patch(prev_link, &encode_pointer(layout, native_unit(layout, 7)));
        let mut engine = engine(&memory, source::UNITS);
        // A whole-pool read reaches every slot, so the link names slot 30.
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.units.row(0).expect("row").order_target, unit_id(30, 5));

        // Once the lists read again, slot 30 keeps its old bytes but nothing reaches it.
        memory.patch(prev_link, &encode_pointer(layout, 0));
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.units.rows(), 1);
        assert_eq!(frame.units.row(0).expect("row").order_target, u64::UNKNOWN);
    });
}

#[test]
fn an_interceptor_without_a_parent_has_no_carrier() {
    each_layout(|layout| {
        let memory = in_game(layout, 2);
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 73, owner: 0, x: 100, y: 100, uniqueness: 1 });
        let frame = engine(&memory, source::UNITS).acquire().unwrap();
        let row = row_of(&frame, 73);
        assert_eq!((row.carrier, row.loaded, row.transport), (0, 0, 0));
    });
}

#[test]
fn direct_status_timers_flags_and_motion_are_read() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 0, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.order_timer_offset, &[77u8]);
        memory.patch(POOL + c.stim_timer_offset, &[5u8]);
        memory.patch(POOL + c.storm_timer_offset, &[9u8]);
        memory.patch(POOL + c.defense_matrix_damage_offset, &512u16.to_le_bytes());
        memory.patch(POOL + c.ground_weapon_cooldown_offset, &[3u8]);
        memory.patch(POOL + c.air_weapon_cooldown_offset, &[4u8]);
        memory.patch(POOL + c.spell_cooldown_offset, &[6u8]);
        memory.patch(POOL + c.kill_count_offset, &[12u8]);
        memory.patch(POOL + c.acid_spore_count_offset, &[2u8]);
        memory.patch(POOL + c.last_attacking_player_id_offset, &[5u8]);
        memory.patch(POOL + c.last_event_color_offset, &[174u8]);
        memory.patch(POOL + c.last_event_timer_offset, &[3u8]);
        memory.patch(POOL + c.button_set_id_offset, &4113u16.to_le_bytes());
        memory.patch(POOL + c.is_being_healed_offset, &[1u8]);
        memory.patch(POOL + c.is_blind_offset, &[1u8]);
        memory.patch(POOL + c.parasite_flags_offset, &[2u8]);
        memory.patch(POOL + c.movement_state_offset, &[0x0du8]);
        memory.patch(POOL + c.movement_flags_offset, &[0x10 | 0x02]);
        memory.patch(POOL + c.current_direction_1_offset, &[64u8]);
        memory.patch(POOL + c.velocity_x_offset, &300i32.to_le_bytes());
        memory.patch(POOL + c.velocity_y_offset, &(-75i32).to_le_bytes());

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let marine = row_of(&frame, 0);
        assert_eq!(marine.order_timer, 77);
        assert_eq!((marine.stim_timer, marine.storm_timer), (5, 9));
        assert_eq!(marine.defense_matrix_damage, 512);
        assert_eq!((marine.ground_cooldown, marine.air_cooldown, marine.spell_cooldown), (3, 4, 6));
        assert_eq!(marine.kill_count, 12);
        assert_eq!(marine.acid_spores, 2);
        assert_eq!(marine.last_attacker, 5);
        assert_eq!(marine.recently_attacked, 1);
        assert_eq!(marine.button_set, 4113);
        assert_eq!(marine.being_healed, 1);
        assert_eq!((marine.blind, marine.parasited), (1, 1));
        assert_eq!(marine.stuck, 1);
        assert_eq!((marine.moving, marine.accelerating, marine.braking), (1, 1, 0));
        assert_eq!(marine.facing, 64);
        assert_eq!((marine.velocity_x, marine.velocity_y), (300, -75));

        memory.patch(POOL + c.last_event_timer_offset, &[0u8]);
        memory.patch(POOL + c.last_attacking_player_id_offset, &[8u8]);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 0).recently_attacked, 0);
        assert_eq!(row_of(&frame, 0).last_attacker, 8);
    });
}

#[test]
fn a_nuclear_silo_with_a_ready_nuke_reports_it() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 108, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.silo_nuke_ready_offset, &[1u8]);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 0, owner: 0, x: 200, y: 200, uniqueness: 2 });

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 108).has_nuke, 1);
        assert_eq!(row_of(&frame, 0).has_nuke, 0);
    });
}

#[test]
fn a_gathering_worker_reports_cargo_and_resource_states() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let c = &layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 100, uniqueness: 1 });
        memory.patch(POOL + c.status_flags_offset, &(CUNIT_STATUS_COMPLETED | crate::decode::cunit::CUNIT_STATUS_IS_GATHERING).to_le_bytes());
        memory.patch(POOL + c.worker_resource_type_offset, &[1u8]);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 176, owner: 11, x: 200, y: 200, uniqueness: 2 });
        memory.patch(POOL + c.record_stride + c.status_flags_offset, &CUNIT_STATUS_COMPLETED.to_le_bytes());
        memory.patch(POOL + c.record_stride + c.resource_group_offset, &[7u8]);

        let mut engine = engine(&memory, source::UNITS);
        let frame = engine.acquire().unwrap();
        let worker = row_of(&frame, 7);
        assert_eq!(worker.gathering, 1);
        assert_eq!(worker.carry, 1);
        assert_eq!(row_of(&frame, 176).resource_group, 7);
        assert_eq!(worker.resource_group, 0, "only resource containers carry a group");
        assert_eq!(row_of(&frame, 176).being_gathered, 0);
        assert_eq!(worker.being_gathered, 0, "only resource containers are gathered");

        let mineral = POOL + c.record_stride;
        memory.patch(mineral + c.resource_gather_queue_count_offset, &[1u8]);
        assert_eq!(row_of(&engine.acquire().unwrap(), 176).being_gathered, 1);
        memory.patch(mineral + c.resource_gather_queue_count_offset, &[0u8]);
        put_ptr(layout, &memory, 1, c.resource_next_gatherer_ptr_offset, 0);
        assert_eq!(row_of(&engine.acquire().unwrap(), 176).being_gathered, 1);
        memory.patch(mineral + c.resource_next_gatherer_ptr_offset, &encode_pointer(layout, 0));

        memory.patch(POOL + c.worker_resource_type_offset, &[0u8]);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).carry, 0);
        memory.patch(POOL + c.worker_resource_type_offset, &[3u8]);
        let frame = engine.acquire().unwrap();
        assert_eq!(row_of(&frame, 7).carry, u8::UNKNOWN);
    });
}

#[test]
fn in_process_acquire_reads_the_same_tables_as_the_fake_backend() {
    // The image and pools are host memory, so their addresses are as wide as the host pointer.
    let layout = &Layout::X64;
    let memory = in_game(layout, 8);
    put_unit(layout, &memory, 2, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: 5 });
    put_unit(layout, &memory, 5, FakeUnit { unit_type: 37, owner: 1, x: 300, y: 400, uniqueness: 9 });
    let expected = engine(&memory, source::UNITS).acquire().unwrap();
    let expected = (
        expected.units.unit_type.clone(),
        expected.units.owner.clone(),
        expected.units.x.clone(),
        expected.units.y.clone(),
        expected.units.id.clone(),
    );

    let stride = layout.cunit.record_stride;
    let module_image = vec![0u8; layout.module_size as usize];
    let root_block = vec![0u8; layout.bwgame.read_bytes()];
    let pool_block = vec![0u8; 8 * stride + stride];
    let module_base = module_image.as_ptr() as usize;
    let root = root_block.as_ptr() as usize;
    let pool = (pool_block.as_ptr() as usize + stride - 1) & !(stride - 1);
    let mut write = |address: usize, bytes: &[u8]| unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
    };
    write_in_game_image(layout, module_base, root, pool, 8, &mut write);
    write_unit(layout, pool, 2, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: 5 }, &mut write);
    write_unit(layout, pool, 5, FakeUnit { unit_type: 37, owner: 1, x: 300, y: 400, uniqueness: 9 }, &mut write);

    let mut engine =
        Engine::with_memory(Box::new(InProcessMemory::with_module(ProcessModule { base_address: module_base, size: layout.module_size as usize })))
            .unwrap();
    engine.subscribe(source::UNITS);
    let frame = engine.acquire().unwrap();
    assert_eq!(
        (frame.units.unit_type.clone(), frame.units.owner.clone(), frame.units.x.clone(), frame.units.y.clone(), frame.units.id.clone()),
        expected
    );
    assert_eq!(frame.flags & frame_flag::TORN, 0);
    assert_eq!(
        crate::match_basis(&InProcessMemory::with_module(ProcessModule { base_address: module_base, size: layout.module_size as usize }), layout)
            .pool_base,
        pool
    );
}

#[test]
fn units_are_not_a_read_source_when_the_pool_cannot_be_located() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.patch(memory.module.base_address + layout.cunit.array_pointer_rva, &encode_pointer(layout, 0));
        let frame = engine(&memory, source::UNITS | source::GAME).acquire().unwrap();
        assert_eq!(frame.sources, source::GAME);
        assert!(frame.units.id.is_empty());
    });
}

#[test]
fn a_bullet_slot_listed_twice_leaves_the_pool_unread() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        put_bullets(layout, &memory, 7, |_| {});
        assert_eq!(engine(&memory, source::BULLETS).acquire().unwrap().bullets.id, [8]);

        let record = |slot: usize| BULLET_POOL + slot * layout.bullet.record_bytes;
        memory.patch(
            memory.module.base_address + layout.bullet.root_block_module_offset + layout.bullet.root_active_head_offset,
            &encode_pointer(layout, record(0)),
        );
        memory.patch(
            memory.module.base_address + layout.bullet.root_block_module_offset + layout.bullet.root_active_tail_offset,
            &encode_pointer(layout, record(0)),
        );
        assert!(engine(&memory, source::BULLETS).acquire().unwrap().bullets.id.is_empty());
    });
}

#[test]
fn unit_records_of_all_ones_decode_without_panicking() {
    each_layout(|layout| {
        const TYPES: [u16; 16] = [0, 2, 13, 35, 41, 72, 73, 83, 85, 106, 107, 110, 111, 131, 134, 176];
        let memory = in_game(layout, TYPES.len());
        memory.put(POOL, &vec![0xFF; TYPES.len() * layout.cunit.record_stride]);
        for (slot, unit_type) in TYPES.into_iter().enumerate() {
            put_unit(layout, &memory, slot, FakeUnit { unit_type, owner: 0, x: 100, y: 200, uniqueness: slot as u8 + 1 });
        }
        let sources = source::UNITS | source::RENDER | source::ORDERS | source::SELECTION | source::PLAYER_SELECTIONS;
        let frame = engine(&memory, sources).acquire().unwrap();
        assert_eq!(frame.units.rows(), TYPES.len());
    });
}

#[test]
fn bullet_records_of_all_ones_decode_without_panicking() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let (bullet, width) = (&layout.bullet, layout.pointer_bytes);
        put_bullets(layout, &memory, 0, |record| {
            record.fill(0xFF);
            record[bullet.active_marker_offset..][..4].copy_from_slice(&1u32.to_le_bytes());
            record[bullet.prev_offset..][..width].fill(0);
            record[bullet.next_offset..][..width].fill(0);
        });
        let frame = engine(&memory, source::UNITS | source::BULLETS).acquire().unwrap();
        assert_eq!(frame.bullets.id, [1]);
    });
}

/// Passes share one process-wide reading, so their tests run one at a time, each in a match of its own.
fn in_pass_engines<const N: usize>(slots: usize, sources: [u64; N]) -> (std::sync::MutexGuard<'static, ()>, std::sync::Arc<FakeMemory>, [Engine; N]) {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static MATCHES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
    let guard = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for _ in 0..2 {
        drop(crate::begin_pass());
    }
    let layout = &Layout::X64;
    let memory = in_game(layout, slots);
    put_unit(layout, &memory, 1, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: 5 });
    let serial = MATCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let engines = sources.map(|sources| {
        let mut engine = Engine::in_process_with(Box::new(Shared(std::sync::Arc::clone(&memory)))).unwrap();
        engine.subscribe(sources);
        engine.set_match_serial(Some(serial));
        engine
    });
    (guard, memory, engines)
}

fn pool_reads(memory: &FakeMemory, slots: usize) -> usize {
    memory.reads_in(POOL, slots * Layout::X64.cunit.record_stride)
}

#[test]
fn in_process_engines_of_one_pass_share_one_read() {
    let (_guard, memory, [mut first, mut second]) = in_pass_engines(4, [source::UNITS, source::UNITS]);
    let _pass = crate::begin_pass();
    let read = first.acquire().unwrap();
    let reads = pool_reads(&memory, 4);
    assert!(reads > 0);
    let shared = second.acquire().unwrap();
    assert!(std::sync::Arc::ptr_eq(&read, &shared));
    assert_eq!(pool_reads(&memory, 4), reads);
    assert_eq!((first.sequence(), second.sequence()), (1, 1));
    assert_eq!(first.command_basis(), second.command_basis());

    second.set_turn_watch(Some((3, 9)));
    assert!(!std::sync::Arc::ptr_eq(&read, &second.acquire().unwrap()));
    assert!(pool_reads(&memory, 4) > reads);
    assert_eq!(second.sequence(), 2);
}

#[test]
fn a_narrow_engine_that_reads_first_reads_what_the_last_pass_wanted() {
    let (_guard, memory, [mut narrow, mut wide]) = in_pass_engines(4, [source::GAME, source::UNITS | source::GAME]);
    {
        let _pass = crate::begin_pass();
        narrow.acquire().unwrap();
        assert_eq!(pool_reads(&memory, 4), 0);
        wide.acquire().unwrap();
    }
    let _pass = crate::begin_pass();
    let reads = pool_reads(&memory, 4);
    let read = narrow.acquire().unwrap();
    assert!(pool_reads(&memory, 4) > reads);
    let reads = pool_reads(&memory, 4);
    let shared = wide.acquire().unwrap();
    assert!(std::sync::Arc::ptr_eq(&read, &shared));
    assert_eq!(pool_reads(&memory, 4), reads);
    assert_eq!(shared.units.rows(), 1);
}

#[test]
fn each_pass_reads_again_and_so_does_a_read_outside_one() {
    let (_guard, memory, [mut engine]) = in_pass_engines(4, [source::UNITS]);
    let first = {
        let _pass = crate::begin_pass();
        engine.acquire().unwrap()
    };
    let reads = pool_reads(&memory, 4);
    let second = {
        let _pass = crate::begin_pass();
        engine.acquire().unwrap()
    };
    assert!(!std::sync::Arc::ptr_eq(&first, &second));
    assert!(pool_reads(&memory, 4) > reads);
    let reads = pool_reads(&memory, 4);
    engine.acquire().unwrap();
    assert!(pool_reads(&memory, 4) > reads);
}

#[test]
fn an_engine_on_another_thread_reads_for_itself() {
    let (_guard, memory, [mut game, mut other]) = in_pass_engines(4, [source::UNITS, source::UNITS]);
    let _pass = crate::begin_pass();
    let read = game.acquire().unwrap();
    let reads = pool_reads(&memory, 4);
    let elsewhere = std::thread::scope(|scope| scope.spawn(|| other.acquire().unwrap()).join().unwrap());
    assert!(!std::sync::Arc::ptr_eq(&read, &elsewhere));
    assert!(pool_reads(&memory, 4) > reads);
    assert_eq!(elsewhere.units.rows(), 1);
}
