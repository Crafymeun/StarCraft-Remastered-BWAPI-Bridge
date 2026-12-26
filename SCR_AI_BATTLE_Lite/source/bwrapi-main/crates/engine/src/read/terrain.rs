use std::sync::Arc;

use bwrapi_layout::map::{ACTIVE_TILE_CELL_BYTES, MINITILE_FLAGS_MEGATILE_BYTES, SAI_REGION_ID_MASK};
use bwrapi_layout::TilesetLayout;

use crate::columns::{Cell, Table};
use crate::decode::{map, triggers};
use crate::engine::Target;
use crate::tables::*;

use super::{players, rules};

const MAP_TABLES: u64 = source::TERRAIN | source::WALKABILITY | source::REGIONS | source::REGION_NEIGHBORS;
const RULE_TABLES: u64 = source::SOUND_EFFECTS
    | source::DAT_UNITS
    | source::DAT_WEAPONS
    | source::DAT_UPGRADES
    | source::DAT_TECH
    | source::DAT_FLINGY
    | source::DAT_SPRITES
    | source::DAT_IMAGES
    | source::DAT_ORDERS;

const TRIGGER_TABLES: u64 = source::TRIGGERS | source::TRIGGER_CONDITIONS | source::TRIGGER_ACTIONS;

#[derive(Default)]
pub(crate) struct MapBuffers {
    cells: Vec<u8>,
    pathing: Vec<u8>,
}

pub(super) const MAP_SIZED: u64 = source::VISION | MAP_TABLES;

pub(super) fn get(
    target: &Target,
    shared: &mut MatchTables,
    buffers: &mut MapBuffers,
    held: &mut u64,
    sources: u64,
    size: Option<(u16, u16)>,
) -> u64 {
    if target.root != 0 {
        let wanted = sources & MATCH_SOURCES & !*held;
        if let (true, Some((width, height))) = (wanted & MAP_TABLES != 0, size) {
            *held |= read_map(target, wanted, usize::from(width), usize::from(height), shared, buffers);
        }
        if wanted & RULE_TABLES != 0 {
            *held |= rules::read(target, wanted, shared);
        }
        if wanted & TRIGGER_TABLES != 0 {
            *held |= read_triggers(target, shared);
        }
    }
    *held & sources
}

fn read_map(target: &Target, wanted: u64, width: usize, height: usize, shared: &mut MatchTables, buffers: &mut MapBuffers) -> u64 {
    let mut done = 0;
    if wanted & source::WALKABILITY != 0 {
        if let Some(walkability) = read_tileset_walkability(target, &target.layout.map.tileset, width, height) {
            shared.walkability = Arc::new(walkability);
            done |= source::WALKABILITY;
        }
    }
    if wanted & (source::TERRAIN | source::REGIONS | source::REGION_NEIGHBORS) != 0 {
        if let Some((terrain, regions, neighbors)) = read_terrain(target, width, height, buffers) {
            shared.terrain = Arc::new(terrain);
            shared.regions = Arc::new(regions);
            shared.region_neighbors = Arc::new(neighbors);
            done |= source::TERRAIN | source::REGIONS | source::REGION_NEIGHBORS;
        }
    }
    done
}

fn read_triggers(target: &Target, shared: &mut MatchTables) -> u64 {
    let Some(records) = players::trigger_records(target) else { return 0 };
    let (triggers, conditions, actions) = triggers::read_triggers(&records);
    shared.triggers = Arc::new(triggers);
    shared.trigger_conditions = Arc::new(conditions);
    shared.trigger_actions = Arc::new(actions);
    TRIGGER_TABLES
}

fn read_terrain(target: &Target, width: usize, height: usize, buffers: &mut MapBuffers) -> Option<(Terrain, Regions, RegionNeighbors)> {
    let layout = target.layout;
    let MapBuffers { cells, pathing } = buffers;
    cells.resize(width * height * ACTIVE_TILE_CELL_BYTES, 0);
    target.read(target.module_pointer(layout.map.active_tile_pointer_module_offset)?, cells).ok()?;
    let mut terrain = map::terrain_rows(cells);

    pathing.resize(layout.map.sai_pathing_allocation_bytes, 0);
    target.read(target.module_pointer(layout.map.sai_pathing_pointer_module_offset)?, pathing).ok()?;
    let mut regions = map::sai_regions(pathing, width, height, layout, &mut terrain)?;
    let mut neighbors = RegionNeighbors::default();
    for id in 0..regions.rows() {
        (regions.neighbor_start[id], regions.neighbor_count[id]) = neighbor_span(target, pathing, id, regions.rows(), &mut neighbors);
    }
    Some((terrain, regions, neighbors))
}

pub(crate) fn read_tileset_walkability(target: &Target, tileset: &TilesetLayout, width: usize, height: usize) -> Option<Walkability> {
    let read_table = |pointer_module_offset: usize, bytes: usize| {
        let pointer = target.module_pointer(pointer_module_offset)?;
        let mut table = vec![0u8; bytes];
        target.read(pointer, &mut table).ok()?;
        Some(table)
    };
    let tile_ids = read_table(tileset.tile_ids_pointer_module_offset, width * height * 2)?;
    let tile_types = read_table(tileset.tile_types_pointer_module_offset, map::tile_type_count(&tile_ids)?.checked_mul(tileset.tile_type_bytes)?)?;
    let minitile_flags = read_table(
        tileset.minitile_flags_pointer_module_offset,
        map::megatile_count(&tile_ids, &tile_types, tileset)?.checked_mul(MINITILE_FLAGS_MEGATILE_BYTES)?,
    )?;
    map::tileset_walkability(width, height, &tile_ids, &tile_types, &minitile_flags, tileset)
}

fn neighbor_span(target: &Target, raw: &[u8], region: usize, region_count: usize, neighbors: &mut RegionNeighbors) -> (u32, u16) {
    let unknown = (u32::UNKNOWN, u16::UNKNOWN);
    let Some((count, pointer)) = map::region_neighbor_source(raw, region, target.layout) else {
        return unknown;
    };
    let start = neighbors.rows() as u32;
    if count == 0 {
        return (start, 0);
    }
    let mut list = [0u8; 2 * u8::MAX as usize];
    let list = &mut list[..count * 2];
    if target.read(pointer, list).is_err() {
        return unknown;
    }
    // A neighbor that names no region is left out; the others stay.
    let mut kept = 0u16;
    for id in list.chunks_exact(2).map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]) & SAI_REGION_ID_MASK) {
        if usize::from(id) < region_count {
            neighbors.push(RegionNeighborRow { region: id });
            kept += 1;
        }
    }
    (start, kept)
}
