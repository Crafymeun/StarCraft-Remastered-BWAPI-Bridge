use bwrapi_layout::bwgame::BWGAME_MAP_DIMENSIONS_BYTES;
use bwrapi_layout::map::{
    ACTIVE_TILE_ALWAYS_UNBUILDABLE_BIT, ACTIVE_TILE_CELL_BYTES, ACTIVE_TILE_GROUND_HEIGHT_MASK, ACTIVE_TILE_UNWALKABLE_BIT, MEGATILE_MINITILES,
    MINITILE_FLAGS_MEGATILE_BYTES, MINITILE_WALKABLE_BIT, REGION_CENTER_FRACTION_BITS, SAI_REGION_CAPACITY, SAI_REGION_HIGHER_GROUND_ACCESS,
    SAI_REGION_ID_MASK, SAI_REGION_PRIORITY_MASK, SAI_REGION_UNREACHABLE_ACCESS, SAI_SPLIT_FLAGS, SAI_SPLIT_INDEX_HIGH_MASK, SAI_TILE_GRID_WIDTH,
    TILE_GROUP_MASK, TILE_GROUP_SHIFT, TILE_PIXELS, TILE_VARIATION_MASK, WALK_BORDER_BOTTOM_ROWS, WALK_BORDER_COLUMNS, WALK_BORDER_ROWS_ABOVE,
};
use bwrapi_layout::{read_pointer, Layout, TilesetLayout};

use crate::columns::{flag, Cell};
use crate::le::{get_u16, get_u32};
use crate::tables::{RegionRow, Regions, Terrain, TerrainRow, Walkability};

/// Map dimensions are build tiles and may reach the 256x256 pathing grid.
pub fn dimensions(raw: [u8; BWGAME_MAP_DIMENSIONS_BYTES]) -> Option<(usize, usize)> {
    let width = usize::from(u16::from_le_bytes([raw[0], raw[1]]));
    let height = usize::from(u16::from_le_bytes([raw[2], raw[3]]));
    (width > 0 && height > 0 && width <= SAI_TILE_GRID_WIDTH && height <= SAI_TILE_GRID_WIDTH).then_some((width, height))
}

pub fn terrain_rows(cells: &[u8]) -> Terrain {
    let mut terrain = Terrain::default();
    for cell in cells.chunks_exact(ACTIVE_TILE_CELL_BYTES) {
        terrain.push(TerrainRow {
            buildable: flag(cell[2] & (ACTIVE_TILE_ALWAYS_UNBUILDABLE_BIT | ACTIVE_TILE_UNWALKABLE_BIT) == 0),
            ground_height: cell[3] & ACTIVE_TILE_GROUND_HEIGHT_MASK,
            region: u16::UNKNOWN,
            region2: u16::UNKNOWN,
            split_mask: u16::UNKNOWN,
            region_entry: u16::UNKNOWN,
        });
    }
    terrain
}

fn is_engine_border_minitile(x: usize, y: usize, width: usize, height: usize) -> bool {
    y >= height.saturating_sub(WALK_BORDER_BOTTOM_ROWS)
        || (y >= height.saturating_sub(WALK_BORDER_BOTTOM_ROWS + WALK_BORDER_ROWS_ABOVE)
            && (x < WALK_BORDER_COLUMNS || x >= width.saturating_sub(WALK_BORDER_COLUMNS)))
}

fn tile_group(tile_id: u16) -> usize {
    usize::from((tile_id >> TILE_GROUP_SHIFT) & TILE_GROUP_MASK)
}

fn tile_ids(raw: &[u8]) -> impl Iterator<Item = u16> + '_ {
    raw.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
}

fn megatile_of(tile_id: u16, tile_types: &[u8], tileset: &TilesetLayout) -> Option<usize> {
    let reference = tile_group(tile_id)
        .checked_mul(tileset.tile_type_bytes)?
        .checked_add(tileset.tile_type_megatile_refs_offset)?
        .checked_add(usize::from(tile_id & TILE_VARIATION_MASK) * 2)?;
    Some(usize::from(get_u16(tile_types, reference)?))
}

pub fn tile_type_count(tile_ids_raw: &[u8]) -> Option<usize> {
    tile_ids(tile_ids_raw).map(|id| tile_group(id) + 1).max()
}

pub fn megatile_count(tile_ids_raw: &[u8], tile_types: &[u8], tileset: &TilesetLayout) -> Option<usize> {
    let mut count = 0;
    for id in tile_ids(tile_ids_raw) {
        count = count.max(megatile_of(id, tile_types, tileset)?.checked_add(1)?);
    }
    Some(count)
}

/// BWAPI `Map::walkable`: the `Walkable` flag of the minitile in the megatile the tile id names, except in the engine border.
pub fn tileset_walkability(
    width: usize,
    height: usize,
    tile_ids_raw: &[u8],
    tile_types: &[u8],
    minitile_flags: &[u8],
    tileset: &TilesetLayout,
) -> Option<Walkability> {
    let (walk_width, walk_height) = (width * 4, height * 4);
    let mut walkable = vec![0u8; walk_width * walk_height];
    for (tile, id) in tile_ids(tile_ids_raw).enumerate() {
        let flags_at = megatile_of(id, tile_types, tileset)?.checked_mul(MINITILE_FLAGS_MEGATILE_BYTES)?;
        let (tile_x, tile_y) = (tile % width, tile / width);
        for minitile in 0..MEGATILE_MINITILES {
            let (x, y) = (tile_x * 4 + minitile % 4, tile_y * 4 + minitile / 4);
            if !is_engine_border_minitile(x, y, walk_width, walk_height) {
                let flags = get_u16(minitile_flags, flags_at.checked_add(minitile * 2)?)?;
                walkable[x + y * walk_width] = flag(flags & MINITILE_WALKABLE_BIT != 0);
            }
        }
    }
    Some(Walkability { walkable, ..Walkability::default() })
}

/// Fills the region columns of `terrain` from the region split table and returns the regions; their neighbor spans stay unknown.
pub fn sai_regions(raw: &[u8], width: usize, height: usize, layout: &Layout, terrain: &mut Terrain) -> Option<Regions> {
    let map = &layout.map;
    let count = usize::try_from(get_u32(raw, 0)?).ok()?;
    if count == 0 || count > SAI_REGION_CAPACITY {
        return None;
    }
    let (extent_x, extent_y) = (width * TILE_PIXELS, height * TILE_PIXELS);
    let mut regions = Regions::default();
    for id in 0..count {
        let at = map.region_table + id * map.region_stride;
        let access = get_u16(raw, at)?;
        let center = at + map.region_center_offset;
        let (center_x, center_y) = (
            usize::try_from(get_u32(raw, center)? >> REGION_CENTER_FRACTION_BITS).ok()?,
            usize::try_from(get_u32(raw, center + 4)? >> REGION_CENTER_FRACTION_BITS).ok()?,
        );
        let bounds = at + map.region_bounds_offset;
        let (left, top, right, bottom) = (get_u16(raw, bounds)?, get_u16(raw, bounds + 2)?, get_u16(raw, bounds + 4)?, get_u16(raw, bounds + 6)?);
        if center_x >= extent_x
            || center_y >= extent_y
            || left > right
            || top > bottom
            || usize::from(right) > extent_x
            || usize::from(bottom) > extent_y
        {
            return None;
        }
        regions.push(RegionRow {
            id: id as u16,
            group: get_u16(raw, at + map.region_group_offset)?,
            center_x: center_x as i16,
            center_y: center_y as i16,
            left: left as i16,
            top: top as i16,
            right: right as i16,
            bottom: bottom as i16,
            accessible: flag(access != SAI_REGION_UNREACHABLE_ACCESS),
            higher_ground: flag(access == SAI_REGION_HIGHER_GROUND_ACCESS),
            priority: *raw.get(at + map.region_properties_offset)? & SAI_REGION_PRIORITY_MASK,
            neighbor_start: u32::UNKNOWN,
            neighbor_count: u16::UNKNOWN,
        });
    }
    let known = |id: u16| if usize::from(id) < count { id } else { u16::UNKNOWN };
    for y in 0..height {
        for x in 0..width {
            let entry = get_u16(raw, map.tile_grid + (y * SAI_TILE_GRID_WIDTH + x) * 2)?;
            let (primary, secondary, mask) = if entry & SAI_SPLIT_FLAGS == 0 {
                (entry, entry, 0)
            } else {
                let split = usize::from((entry & SAI_REGION_ID_MASK).checked_add((entry & SAI_SPLIT_INDEX_HIGH_MASK) >> 1)?);
                let at = map.split_table.checked_add(split.checked_mul(map.split_entry_bytes)?)?;
                (get_u16(raw, at + 2)?, get_u16(raw, at + 4)?, get_u16(raw, at)?)
            };
            let row = y * width + x;
            terrain.region[row] = known(primary);
            terrain.region2[row] = known(secondary);
            terrain.split_mask[row] = mask;
            terrain.region_entry[row] = entry;
        }
    }
    Some(regions)
}

/// Neighbor count and the pointer to the region's neighbor id list.
pub fn region_neighbor_source(raw: &[u8], region: usize, layout: &Layout) -> Option<(usize, usize)> {
    let map = &layout.map;
    let at = map.region_table + region * map.region_stride;
    Some((usize::from(*raw.get(at + map.region_neighbor_count_offset)?), read_pointer(raw, at + map.region_neighbors_offset, layout.pointer_bytes)?))
}

#[cfg(test)]
mod tests {
    use bwrapi_layout::TilesetLayout;

    use super::{dimensions, megatile_count, tile_type_count, tileset_walkability, MINITILE_WALKABLE_BIT};

    const OTHER_FLAG: u16 = 0x0002;

    const TILESET: TilesetLayout = TilesetLayout {
        tile_ids_pointer_module_offset: 0,
        tile_types_pointer_module_offset: 0,
        minitile_flags_pointer_module_offset: 0,
        tile_type_bytes: 52,
        tile_type_megatile_refs_offset: 20,
    };

    #[test]
    fn dimensions_match_the_256_tile_pathing_extent() {
        assert_eq!(dimensions([0, 1, 0, 1]), Some((256, 256)));
        assert_eq!(dimensions([0, 1, 0, 2]), None);
    }

    /// A 12x4 map; tile id = group << 4 | variation.
    fn synthetic_tileset() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut ids = [0u16; 12 * 4];
        ids[0] = 1 << 4 | 2;
        for (x, y) in [(5, 2), (0, 2), (11, 3)] {
            ids[y * 12 + x] = 2 << 4;
        }
        let mut tile_types = vec![0u8; 3 * 52];
        tile_types[52 + 20 + 2 * 2..][..2].copy_from_slice(&3u16.to_le_bytes());
        tile_types[2 * 52 + 20..][..2].copy_from_slice(&3u16.to_le_bytes());
        let mut flags = vec![0u8; 4 * 32];
        flags[3 * 32 + 5 * 2..][..2].copy_from_slice(&(MINITILE_WALKABLE_BIT | OTHER_FLAG).to_le_bytes());
        flags[3 * 32 + 6 * 2..][..2].copy_from_slice(&OTHER_FLAG.to_le_bytes());
        (ids.iter().flat_map(|id| id.to_le_bytes()).collect(), tile_types, flags)
    }

    #[test]
    fn walkability_is_the_tileset_walkable_flag_outside_the_engine_border() {
        let (ids, tile_types, flags) = synthetic_tileset();
        assert_eq!(tile_type_count(&ids), Some(3));
        assert_eq!(megatile_count(&ids, &tile_types, &TILESET), Some(4));
        let grid = tileset_walkability(12, 4, &ids, &tile_types, &flags, &TILESET).unwrap().walkable;
        assert_eq!(grid.len(), 48 * 16);
        let walkable = |x: usize, y: usize| grid[y * 48 + x] != 0;
        assert!(walkable(1, 1) && !walkable(2, 1));
        assert!(walkable(21, 9));
        assert!(!walkable(1, 9) && !walkable(45, 13));
        assert_eq!(grid.iter().filter(|walkable| **walkable != 0).count(), 2);
    }

    #[test]
    fn walkability_needs_the_megatile_the_tile_id_names() {
        let (ids, tile_types, flags) = synthetic_tileset();
        assert!(tileset_walkability(12, 4, &ids, &tile_types, &flags[..3 * 32], &TILESET).is_none());
    }
}
