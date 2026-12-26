use std::sync::Arc;

use bwrapi_layout::Layout;

use crate::columns::Table;
use crate::fake::engine;
use crate::fake::{each_layout, encode_pointer, in_game, FakeMemory, MODULE_BASE, ROOT};
use crate::tables::source;
use crate::Error;
use bwrapi_layout::map::{ACTIVE_TILE_HAS_CREEP_BIT, ACTIVE_TILE_OCCUPIED_BIT, ACTIVE_TILE_TEMPORARY_CREEP_BIT};

const ACTIVE_TILES: usize = 0x4000_0000;
const SAI: usize = 0x5000_0000;
const NEIGHBORS: usize = 0x6000_0000;
const ROOT2: usize = 0x7000_0000;

const MATCH_TABLES: u64 = source::TERRAIN | source::WALKABILITY | source::REGIONS | source::REGION_NEIGHBORS;

fn put_u8(memory: &FakeMemory, address: usize, value: u8) {
    memory.patch(address, &[value]);
}

fn put_u16(memory: &FakeMemory, address: usize, value: u16) {
    memory.patch(address, &value.to_le_bytes());
}

fn put_u32(memory: &FakeMemory, address: usize, value: u32) {
    memory.patch(address, &value.to_le_bytes());
}

/// A 4x4 map: two SAI regions (0 higher ground, 1 an inaccessible island), tile (0,0) split between them.
fn map_memory(layout: &Layout) -> Arc<FakeMemory> {
    let memory = in_game(layout, 1);
    let map = layout.map;
    memory.patch(ROOT + layout.bwgame.map_width_offset, &[4, 0, 4, 0]);
    memory.put_module(map.active_tile_pointer_module_offset, &encode_pointer(layout, ACTIVE_TILES));
    memory.put_module(map.sai_pathing_pointer_module_offset, &encode_pointer(layout, SAI));

    let mut cells = vec![0u8; 16 * 4];
    cells[0] = 0b1111_1110;
    cells[1] = 0b1111_1101;
    cells[3] = 0x02;
    cells[4 + 2] = ACTIVE_TILE_HAS_CREEP_BIT;
    cells[2 * 4 + 2] = 0x80; // always unbuildable
    cells[3 * 4 + 2] = 0x04; // unwalkable
    cells[4 * 4 + 3] = ACTIVE_TILE_TEMPORARY_CREEP_BIT;
    cells[5 * 4 + 3] = ACTIVE_TILE_OCCUPIED_BIT;
    memory.put(ACTIVE_TILES, &cells);

    memory.put(SAI, &vec![0u8; map.sai_pathing_allocation_bytes]);
    put_u32(&memory, SAI, 2);
    let region = |id: usize| SAI + map.region_table + id * map.region_stride;
    put_u16(&memory, region(0), 0x1ff9);
    put_u16(&memory, region(0) + map.region_group_offset, 1);
    put_u16(&memory, region(0) + 4, 14);
    put_u8(&memory, region(0) + map.region_neighbor_count_offset, 1);
    memory.patch(region(0) + map.region_neighbors_offset, &encode_pointer(layout, NEIGHBORS));
    put_u32(&memory, region(0) + map.region_center_offset, 64 << 8);
    put_u32(&memory, region(0) + map.region_center_offset + 4, 48 << 8);
    for (offset, value) in [(0, 0), (2, 0), (4, 128), (6, 64)] {
        put_u16(&memory, region(0) + map.region_bounds_offset + offset, value);
    }
    put_u8(&memory, region(0) + map.region_properties_offset, 0x85); // priority 5 after the mask
    put_u16(&memory, region(1), 0x1ffd);
    put_u16(&memory, region(1) + map.region_group_offset, 2);
    put_u32(&memory, region(1) + map.region_center_offset, 32 << 8);
    put_u32(&memory, region(1) + map.region_center_offset + 4, 16 << 8);
    for (offset, value) in [(0, 32), (2, 16), (4, 64), (6, 48)] {
        put_u16(&memory, region(1) + map.region_bounds_offset + offset, value);
    }
    put_u16(&memory, SAI + map.tile_grid, 0x2000);
    put_u16(&memory, SAI + map.tile_grid + 2, 1);
    put_u16(&memory, SAI + map.split_table, 0x00f0); // minitiles 4..8 go to region2
    put_u16(&memory, SAI + map.split_table + 2, 0);
    put_u16(&memory, SAI + map.split_table + 4, 1);
    memory.put(NEIGHBORS, &0x8001u16.to_le_bytes());
    memory
}

#[test]
fn a_tile_naming_a_region_beyond_the_count_reads_unknown_and_does_not_stop_the_map() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        put_u16(&memory, SAI + layout.map.tile_grid + 4, 9);
        let frame = engine(&memory, MATCH_TABLES).acquire().unwrap();
        let terrain = &frame.shared.terrain;
        assert_eq!(terrain.rows(), 16);
        assert_eq!(frame.shared.regions.rows(), 2);
        assert_eq!(terrain.row(2).unwrap().region, <u16 as crate::columns::Cell>::UNKNOWN);
        assert_eq!(terrain.row(2).unwrap().region_entry, 9);
        assert_eq!(terrain.row(1).unwrap().region, 1);
    });
}

#[test]
fn a_neighbor_beyond_the_region_count_is_left_out_and_the_others_stay() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let region = SAI + layout.map.region_table;
        put_u8(&memory, region + layout.map.region_neighbor_count_offset, 4);
        let ids: Vec<u8> = [0x8001u16, 9, 0, 0x7fff].iter().flat_map(|id| id.to_le_bytes()).collect();
        memory.put(NEIGHBORS, &ids);
        let frame = engine(&memory, MATCH_TABLES).acquire().unwrap();
        let first = frame.shared.regions.row(0).unwrap();
        assert_eq!((first.neighbor_start, first.neighbor_count), (0, 2));
        assert_eq!(frame.shared.region_neighbors.region, vec![1u16, 0]);
        let second = frame.shared.regions.row(1).unwrap();
        assert_eq!((second.neighbor_start, second.neighbor_count), (2, 0));
    });
}

#[test]
fn match_tables_decode_the_synthetic_map() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let frame = engine(&memory, MATCH_TABLES).acquire().unwrap();

        let terrain = &frame.shared.terrain;
        assert_eq!(terrain.rows(), 16);
        let row = |index: usize| terrain.row(index).unwrap();
        assert_eq!((row(0).buildable, row(0).ground_height), (1, 2));
        assert_eq!((row(1).buildable, row(2).buildable, row(3).buildable), (1, 0, 0));
        assert_eq!((row(9).buildable, row(9).ground_height), (1, 0));
        assert_eq!((row(0).region, row(0).region2, row(0).split_mask), (0, 1, 0x00f0));
        assert_eq!((row(1).region, row(1).region2, row(1).split_mask), (1, 1, 0));
        assert_eq!((row(2).region, row(2).region2, row(2).split_mask), (0, 0, 0));
        assert_eq!((row(0).region_entry, row(1).region_entry, row(2).region_entry), (0x2000, 1, 0));

        // The synthetic game has no tileset: walkability is not read and not reported.
        assert_eq!(frame.shared.walkability.rows(), 0);
        assert_eq!(frame.sources, MATCH_TABLES & !source::WALKABILITY);

        let regions = &frame.shared.regions;
        assert_eq!(regions.rows(), 2);
        let first = regions.row(0).unwrap();
        assert_eq!((first.id, first.group, first.center_x, first.center_y), (0, 1, 64, 48));
        assert_eq!((first.left, first.top, first.right, first.bottom), (0, 0, 128, 64));
        assert_eq!((first.accessible, first.higher_ground, first.priority), (1, 1, 5));
        assert_eq!((first.neighbor_start, first.neighbor_count), (0, 1));
        let second = regions.row(1).unwrap();
        assert_eq!((second.id, second.accessible, second.higher_ground), (1, 0, 0));
        assert_eq!((second.neighbor_start, second.neighbor_count), (1, 0));
        assert_eq!(frame.shared.region_neighbors.region, vec![1u16]);
    });
}

#[test]
fn region_flags_and_groups_are_taken_as_they_are() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let region = SAI + layout.map.region_table;
        put_u16(&memory, region, 0x1ffc);
        put_u16(&memory, region + layout.map.region_group_offset, 0);
        let frame = engine(&memory, MATCH_TABLES).acquire().unwrap();
        let regions = &frame.shared.regions;
        assert_eq!(regions.rows(), 2);
        let first = regions.row(0).unwrap();
        assert_eq!((first.accessible, first.higher_ground, first.group), (1, 0, 0));
    });
}

#[test]
fn tileset_walkability_reads_the_tables_the_tile_ids_reach() {
    each_layout(|layout| {
        use crate::engine::Target;
        use crate::read::terrain::read_tileset_walkability;
        use bwrapi_layout::TilesetLayout;

        const IDS: usize = 0x8000_0000;
        const TYPES: usize = 0x9000_0000;
        const FLAGS: usize = 0xa000_0000;
        let tileset = TilesetLayout {
            tile_ids_pointer_module_offset: 0x10,
            tile_types_pointer_module_offset: 0x18,
            minitile_flags_pointer_module_offset: 0x20,
            tile_type_bytes: 52,
            tile_type_megatile_refs_offset: 20,
        };
        let mut layout = *layout;
        layout.map.tileset = tileset;
        let layout: &'static Layout = Box::leak(Box::new(layout));

        // A 12x4 map of tile group 0 (megatile 0, nothing walkable) except tiles (5,2) and (0,2): megatile 7 has minitile (1,1) walkable.
        let mut ids = [0u16; 12 * 4];
        ids[2 * 12 + 5] = 2 << 4 | 3;
        ids[2 * 12] = 2 << 4 | 3;
        let mut types = vec![0u8; 3 * 52];
        types[2 * 52 + 20 + 3 * 2..][..2].copy_from_slice(&7u16.to_le_bytes());
        let mut flags = vec![0u8; 8 * 32];
        flags[7 * 32 + 5 * 2] = 1;

        let memory = FakeMemory::new(layout);
        memory.put_module(0x10, &encode_pointer(layout, IDS));
        memory.put_module(0x18, &encode_pointer(layout, TYPES));
        memory.put_module(0x20, &encode_pointer(layout, FLAGS));
        memory.put(IDS, &ids.iter().flat_map(|id| id.to_le_bytes()).collect::<Vec<u8>>());
        memory.put(TYPES, &types);
        memory.put(FLAGS, &flags);
        let target = Target { memory: &memory, layout, module: memory.module, root: 0 };

        let grid = read_tileset_walkability(&target, &tileset, 12, 4).unwrap();
        let walkable: Vec<usize> = (0..grid.walkable.len()).filter(|index| grid.walkable[*index] != 0).collect();
        assert_eq!(walkable, vec![9 * 48 + 21]);

        memory.patch(MODULE_BASE + 0x20, &encode_pointer(layout, 0));
        assert!(read_tileset_walkability(&target, &tileset, 12, 4).is_none());
    });
}

#[test]
fn match_tables_are_read_once_per_match_and_again_when_the_root_changes() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let mut engine = engine(&memory, MATCH_TABLES);
        engine.acquire().unwrap();
        let sai_reads = memory.reads_in(SAI, 1);
        assert_eq!(sai_reads, 1);
        assert_eq!(memory.reads_in(ACTIVE_TILES, 1), 1);
        assert_eq!(memory.reads_in(NEIGHBORS, 1), 1);

        engine.acquire().unwrap();
        engine.acquire().unwrap();
        assert_eq!(memory.reads_in(SAI, 1), sai_reads);
        assert_eq!(memory.reads_in(ACTIVE_TILES, 1), 1);

        let menu = layout.menu_root;
        memory.patch(MODULE_BASE + menu.pointer, &encode_pointer(layout, ((ROOT2 as u64) ^ menu.xor_key) as usize));
        memory.put(ROOT2, &vec![0; layout.bwgame.read_bytes()]);
        memory.patch(ROOT2 + layout.bwgame.map_width_offset, &[4, 0, 4, 0]);
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.match_id, 2);
        assert!(memory.reads_in(SAI, 1) > sai_reads);
        assert_eq!(frame.shared.terrain.rows(), 16);
    });
}

#[test]
fn vision_reads_creep_and_occupied_from_the_active_tile_bits() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let frame = engine(&memory, source::VISION).acquire().unwrap();
        assert_eq!((frame.map_width, frame.map_height), (4, 4));
        let vision = &frame.vision;
        assert_eq!(vision.rows(), 16);
        assert_eq!((vision.visible[0], vision.explored[0]), (0x01, 0x02));
        // The permanent (byte2) and temporary (byte3) creep bits both count.
        assert_eq!(vision.creep[..6], [0, 1, 0, 0, 1, 0]);
        assert_eq!(vision.temporary_creep[..6], [0, 0, 0, 0, 1, 0]);
        assert_eq!(vision.occupied[..6], [0, 0, 0, 0, 0, 1]);
        assert!(vision.creep[6..].iter().all(|value| *value == 0));
        assert!(vision.temporary_creep[6..].iter().all(|value| *value == 0));
        assert!(vision.occupied[6..].iter().all(|value| *value == 0));
    });
}

#[test]
fn the_map_size_comes_with_every_map_indexed_source() {
    each_layout(|layout| {
        for sources in [source::TERRAIN, source::WALKABILITY, source::REGIONS, source::VISION] {
            let frame = engine(&map_memory(layout), sources).acquire().unwrap();
            assert_eq!((frame.map_width, frame.map_height), (4, 4), "sources {sources:#x}");
        }
        let frame = engine(&map_memory(layout), source::PLAYERS).acquire().unwrap();
        assert_eq!((frame.map_width, frame.map_height), (0, 0));
    });
}

#[test]
fn leaving_a_match_drops_its_tables_even_when_the_next_one_has_the_same_root() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let mut engine = engine(&memory, MATCH_TABLES);
        engine.acquire().unwrap();
        let reads = memory.reads_in(SAI, 1);

        let in_game = MODULE_BASE + layout.scalars.session_is_in_game_offset;
        memory.patch(in_game, &0u32.to_le_bytes());
        assert_eq!(engine.acquire().err(), Some(Error::NotInGame));
        memory.patch(in_game, &1u32.to_le_bytes());
        engine.acquire().unwrap();
        assert!(memory.reads_in(SAI, 1) > reads);
    });
}

#[test]
fn a_lower_game_frame_at_the_same_root_is_a_new_match_with_fresh_tables() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let frame_count = ROOT + layout.bwgame.frame_count_offset;
        put_u32(&memory, frame_count, 900);
        let mut engine = engine(&memory, MATCH_TABLES);
        let first = engine.acquire().unwrap();
        assert_eq!((first.match_id, first.game_frame, first.shared.terrain.row(0).unwrap().ground_height), (1, 900, 2));
        let reads = memory.reads_in(SAI, 1);

        put_u32(&memory, frame_count, 901);
        assert_eq!(engine.acquire().unwrap().match_id, 1);
        assert_eq!(memory.reads_in(SAI, 1), reads);

        put_u8(&memory, ACTIVE_TILES + 3, 3);
        put_u32(&memory, frame_count, 12);
        let second = engine.acquire().unwrap();
        assert_eq!((second.match_id, second.game_frame), (2, 12));
        assert_eq!(second.shared.terrain.row(0).unwrap().ground_height, 3);
        assert!(memory.reads_in(SAI, 1) > reads);
    });
}

#[test]
fn a_match_table_that_could_not_be_read_is_not_a_read_source_and_is_read_again() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let pointer = MODULE_BASE + layout.map.sai_pathing_pointer_module_offset;
        memory.patch(pointer, &encode_pointer(layout, 0));
        let mut engine = engine(&memory, source::TERRAIN | source::REGIONS);
        let frame = engine.acquire().unwrap();
        assert_eq!((frame.sources, frame.shared.terrain.rows()), (0, 0));

        memory.patch(pointer, &encode_pointer(layout, SAI));
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.sources, source::TERRAIN | source::REGIONS);
        assert_eq!(frame.shared.terrain.rows(), 16);
    });
}

#[test]
fn a_root_the_game_does_not_give_for_a_moment_keeps_the_match_tables() {
    each_layout(|layout| {
        let memory = map_memory(layout);
        let mut engine = engine(&memory, source::TERRAIN | source::REGIONS);
        engine.acquire().unwrap();
        let reads = memory.reads_in(SAI, 1);

        let menu = layout.menu_root;
        memory.patch(MODULE_BASE + menu.pointer, &encode_pointer(layout, menu.xor_key as usize));
        assert_eq!(engine.acquire().err(), Some(Error::Unread));

        memory.patch(MODULE_BASE + menu.pointer, &encode_pointer(layout, ((ROOT as u64) ^ menu.xor_key) as usize));
        let frame = engine.acquire().unwrap();
        assert_eq!((frame.sources, frame.shared.terrain.rows()), (source::TERRAIN | source::REGIONS, 16));
        assert_eq!(memory.reads_in(SAI, 1), reads);
    });
}
