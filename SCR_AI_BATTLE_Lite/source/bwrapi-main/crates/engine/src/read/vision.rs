use bwrapi_layout::bwgame::BWGAME_MAP_DIMENSIONS_BYTES;
use bwrapi_layout::map::{ACTIVE_TILE_CELL_BYTES, ACTIVE_TILE_HAS_CREEP_BIT, ACTIVE_TILE_OCCUPIED_BIT, ACTIVE_TILE_TEMPORARY_CREEP_BIT};

use crate::columns::{flag, Table};
use crate::decode::map::dimensions;
use crate::engine::{Frame, Target};
use crate::tables::Vision;

pub(super) fn map_size(target: &Target) -> Option<(u16, u16)> {
    if target.root == 0 {
        return None;
    }
    let mut size = [0; BWGAME_MAP_DIMENSIONS_BYTES];
    target.read(target.root + target.layout.bwgame.map_width_offset, &mut size).ok()?;
    dimensions(size).map(|(width, height)| (width as u16, height as u16))
}

/// A set bit of the tile flags means "not visible" / "not explored" (replays: all bits set); the masks are inverted.
pub(super) fn vision(target: &Target, cells: &mut Vec<u8>, frame: &mut Frame) -> bool {
    let (width, height) = (usize::from(frame.map_width), usize::from(frame.map_height));
    let tiles = target.module_pointer(target.layout.map.active_tile_pointer_module_offset);
    let Some(tiles) = tiles.filter(|_| width != 0) else { return false };
    let len = width * height * ACTIVE_TILE_CELL_BYTES;
    let cells = match target.borrow(tiles, len) {
        Some(raw) => raw,
        None => {
            cells.resize(len, 0);
            if target.read(tiles, cells).is_err() {
                return false;
            }
            cells.as_slice()
        }
    };
    decode(cells, &mut frame.vision);
    true
}

const TEMPORARY_CREEP: u32 = (ACTIVE_TILE_TEMPORARY_CREEP_BIT as u32) << 24;
const CREEP: u32 = (ACTIVE_TILE_HAS_CREEP_BIT as u32) << 16 | TEMPORARY_CREEP;
const OCCUPIED: u32 = (ACTIVE_TILE_OCCUPIED_BIT as u32) << 24;

fn decode(cells: &[u8], vision: &mut Vision) {
    vision.set_rows(cells.len() / ACTIVE_TILE_CELL_BYTES);
    let Vision { visible, explored, creep, temporary_creep, occupied, .. } = vision;
    let rows = cells
        .chunks_exact(ACTIVE_TILE_CELL_BYTES)
        .zip(visible.iter_mut())
        .zip(explored.iter_mut())
        .zip(creep.iter_mut())
        .zip(temporary_creep.iter_mut())
        .zip(occupied.iter_mut());
    for (((((cell, visible), explored), creep), temporary_creep), occupied) in rows {
        let cell = u32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]]);
        *visible = u16::from(!cell as u8);
        *explored = u16::from(!(cell >> 8) as u8);
        *creep = flag(cell & CREEP != 0);
        *temporary_creep = flag(cell & TEMPORARY_CREEP != 0);
        *occupied = flag(cell & OCCUPIED != 0);
    }
}
