use super::{i32_at, u32_at};
use crate::engine::Target;
use crate::tables::*;

const ENTRIES_MAX: usize = 8192;

/// The game's two lists with the number of entries they share, read as the game holds them; false when any part cannot be read.
pub(super) fn read(target: &Target, buffer: &mut Vec<u8>, table: &mut UnitFinder) -> bool {
    let layout = &target.layout.unit_finder;
    let entry_bytes = layout.entry_bytes;
    let Some(count) = target.module_u32(layout.count).map(|count| count as usize).filter(|count| *count <= ENTRIES_MAX) else {
        return false;
    };
    buffer.resize(count * entry_bytes * 2, 0);
    let (x, y) = buffer.split_at_mut(count * entry_bytes);
    for (rva, list) in [(layout.x, &mut *x), (layout.y, &mut *y)] {
        if count == 0 {
            break;
        }
        let Some(entries) = target.module_pointer(rva) else { return false };
        if target.read(entries, list).is_err() {
            return false;
        }
    }
    for entry in 0..count {
        let at = entry * entry_bytes;
        table.push(FinderRow { x_unit: u32_at(x, at), x_edge: i32_at(x, at + 4), y_unit: u32_at(y, at), y_edge: i32_at(y, at + 4) });
    }
    true
}
