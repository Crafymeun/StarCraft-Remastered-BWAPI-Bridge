use bwrapi_layout::bwgame::{
    BWGAME_BW_TECH_COUNT, BWGAME_BW_UPGRADE_COUNT, BWGAME_SC_TECH_COUNT, BWGAME_SC_UPGRADE_COUNT, BWGAME_TOTAL_TECH_COUNT, BWGAME_TOTAL_UPGRADE_COUNT,
};
use bwrapi_layout::BwgameLayout;

use super::players::Place;
use super::pool::Pool;
use super::u16_at;
use crate::columns::flag;
use crate::decode::cunit::*;
use crate::engine::{State, Target};
use crate::tables::*;
use bwrapi_layout::unit_class;

pub(super) type Progress = Vec<(u8, u16, u32)>;

/// Research and upgrade time left per (player, type) from the buildings at work; the shortest wins when two work on the same type.
pub(super) fn fill_progress(target: &Target, state: &mut State, pool_bytes: &[u8]) {
    let mut tech = std::mem::take(&mut state.tech_progress);
    let mut upgrade = std::mem::take(&mut state.upgrade_progress);
    tech.clear();
    upgrade.clear();
    if let Some(pool) = Pool::of(target, state, pool_bytes) {
        let c = pool.cunit;
        for slot in pool.live_slots() {
            let record = pool.record(slot);
            let (progress, kind, max_kind) = match record[c.order_offset] {
                CUNIT_ORDER_RESEARCH => (&mut tech, record[c.research_tech_type_offset], CUNIT_TECH_TYPE_MAX),
                CUNIT_ORDER_UPGRADE => (&mut upgrade, record[c.upgrade_type_offset], CUNIT_UPGRADE_TYPE_MAX),
                _ => continue,
            };
            let remaining = u32::from(u16_at(record, c.production_remaining_time_offset));
            if remaining == 0 || kind > max_kind || unit_class::is_egg_or_cocoon(u16_at(record, c.type_offset)) {
                continue;
            }
            let (player, kind) = (record[c.owner_offset], u16::from(kind));
            match progress.iter_mut().find(|entry| entry.0 == player && entry.1 == kind) {
                Some(entry) => entry.2 = entry.2.min(remaining),
                None => progress.push((player, kind, remaining)),
            }
        }
    }
    state.tech_progress = tech;
    state.upgrade_progress = upgrade;
}

fn remaining(progress: &Progress, player: usize, kind: usize, in_progress: bool) -> u32 {
    if !in_progress {
        return 0;
    }
    progress.iter().find(|entry| usize::from(entry.0) == player && usize::from(entry.1) == kind).map_or(u32::MAX, |entry| entry.2)
}

fn bit(root: &[u8], base: usize, index: usize) -> bool {
    root[base + index / 8] & 1 << (index % 8) != 0
}

pub(super) fn upgrades(layout: &BwgameLayout, root: &[u8], progress: &Progress, places: &[Place], table: &mut Upgrades) {
    for &(slot, id) in places {
        for upgrade_type in 0..BWGAME_TOTAL_UPGRADE_COUNT {
            let (count, current, max, index) = if upgrade_type < BWGAME_SC_UPGRADE_COUNT {
                (BWGAME_SC_UPGRADE_COUNT, layout.current_upgrade_sc_offset, layout.max_upgrade_sc_offset, upgrade_type)
            } else {
                (BWGAME_BW_UPGRADE_COUNT, layout.current_upgrade_bw_offset, layout.max_upgrade_bw_offset, upgrade_type - BWGAME_SC_UPGRADE_COUNT)
            };
            let level = root[current + slot * count + index];
            let max_level = root[max + slot * count + index];
            let in_progress = bit(root, layout.upgrade_in_progress_offset + slot * layout.upgrade_in_progress_stride, upgrade_type);
            if level == 0 && max_level == 0 && !in_progress {
                continue;
            }
            table.push(UpgradeRow {
                player: id,
                upgrade_type: upgrade_type as u16,
                level,
                max_level,
                in_progress: flag(in_progress),
                remaining_frames: remaining(progress, usize::from(id), upgrade_type, in_progress),
            });
        }
    }
}

pub(super) fn techs(layout: &BwgameLayout, root: &[u8], progress: &Progress, places: &[Place], table: &mut Techs) {
    let flag_at = |offset: usize| match root[offset] {
        value @ (0 | 1) => Some(value),
        _ => None,
    };
    for &(slot, id) in places {
        for tech_type in 0..BWGAME_TOTAL_TECH_COUNT {
            let (count, researched, available, index) = if tech_type < BWGAME_SC_TECH_COUNT {
                (BWGAME_SC_TECH_COUNT, layout.tech_researched_sc_offset, layout.tech_available_sc_offset, tech_type)
            } else {
                (BWGAME_BW_TECH_COUNT, layout.tech_researched_bw_offset, layout.tech_available_bw_offset, tech_type - BWGAME_SC_TECH_COUNT)
            };
            let at = slot * count + index;
            let (Some(researched), Some(available)) = (flag_at(researched + at), flag_at(available + at)) else { continue };
            let in_progress = bit(root, layout.tech_researching_bitset_offset + slot * layout.tech_bitset_stride, tech_type);
            table.push(TechRow {
                player: id,
                tech_type: tech_type as u16,
                researched,
                available,
                in_progress: flag(in_progress),
                remaining_frames: remaining(progress, usize::from(id), tech_type, in_progress),
            });
        }
    }
}
