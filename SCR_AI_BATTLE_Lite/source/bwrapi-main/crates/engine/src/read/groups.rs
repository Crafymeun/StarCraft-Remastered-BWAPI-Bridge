use bwrapi_layout::bwgame::{game_unit_id_shift, GROUP_COUNT, GROUP_TABLE_BYTES, SELECTION_SLOTS};

use super::pool::Pool;
use super::u32_at;
use crate::engine::Target;
use crate::tables::*;

pub(super) fn groups(target: &Target, pool: &Pool, table: &mut Groups) -> bool {
    let mut raw = [0; GROUP_TABLE_BYTES];
    if target.read(target.root + target.layout.bwgame.groups_offset, &mut raw).is_err() {
        return false;
    }
    let shift = game_unit_id_shift(pool.slots());
    for place in 0..GROUP_TABLE_BYTES / 4 {
        if let Some(unit) = live_unit(pool, u32_at(&raw, place * 4), shift) {
            let group = place / SELECTION_SLOTS;
            table.push(GroupRow { player: (group / GROUP_COUNT) as u8, group: (group % GROUP_COUNT) as u8, unit });
        }
    }
    true
}

fn live_unit(pool: &Pool, game_id: u32, shift: u32) -> Option<u64> {
    let slot = ((game_id & ((1 << shift) - 1)) as usize).checked_sub(1)?;
    let id = pool.is_live(slot).then(|| pool.id(slot))?;
    (u64::from(game_id >> shift) == id >> 16).then_some(id)
}
