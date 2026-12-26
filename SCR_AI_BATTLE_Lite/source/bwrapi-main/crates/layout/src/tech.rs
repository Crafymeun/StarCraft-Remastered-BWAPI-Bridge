//! The tech type numbers, and the order each ability that takes a target casts.

use crate::orders::*;

pub const STIM_PACKS: u32 = 0;
pub const LOCKDOWN: u32 = 1;
pub const EMP_SHOCKWAVE: u32 = 2;
pub const SPIDER_MINES: u32 = 3;
pub const SCANNER_SWEEP: u32 = 4;
pub const TANK_SIEGE_MODE: u32 = 5;
pub const DEFENSIVE_MATRIX: u32 = 6;
pub const IRRADIATE: u32 = 7;
pub const YAMATO_GUN: u32 = 8;
pub const CLOAKING_FIELD: u32 = 9;
pub const PERSONNEL_CLOAKING: u32 = 10;
pub const BURROWING: u32 = 11;
pub const INFESTATION: u32 = 12;
pub const SPAWN_BROODLINGS: u32 = 13;
pub const DARK_SWARM: u32 = 14;
pub const PLAGUE: u32 = 15;
pub const CONSUME: u32 = 16;
pub const ENSNARE: u32 = 17;
pub const PARASITE: u32 = 18;
pub const PSIONIC_STORM: u32 = 19;
pub const HALLUCINATION: u32 = 20;
pub const RECALL: u32 = 21;
pub const STASIS_FIELD: u32 = 22;
pub const ARCHON_WARP: u32 = 23;
pub const RESTORATION: u32 = 24;
pub const DISRUPTION_WEB: u32 = 25;
pub const MIND_CONTROL: u32 = 27;
pub const DARK_ARCHON_MELD: u32 = 28;
pub const FEEDBACK: u32 = 29;
pub const OPTICAL_FLARE: u32 = 30;
pub const MAELSTROM: u32 = 31;
pub const HEALING: u32 = 34;
pub const NUCLEAR_STRIKE: u32 = 45;

/// The order that casts `tech` on a position (`at_position`) or on a unit, if the ability takes that kind of target.
pub const fn cast_order(tech: u32, at_position: bool) -> Option<u8> {
    Some(match (tech, at_position) {
        (EMP_SHOCKWAVE, _) => CUNIT_ORDER_CAST_EMP_SHOCKWAVE,
        (SPIDER_MINES, true) => CUNIT_ORDER_PLACE_MINE,
        (SCANNER_SWEEP, _) => CUNIT_ORDER_CAST_SCANNER_SWEEP,
        (DARK_SWARM, _) => CUNIT_ORDER_CAST_DARK_SWARM,
        (PLAGUE, _) => CUNIT_ORDER_CAST_PLAGUE,
        (ENSNARE, _) => CUNIT_ORDER_CAST_ENSNARE,
        (PSIONIC_STORM, _) => CUNIT_ORDER_CAST_PSIONIC_STORM,
        (RECALL, _) => CUNIT_ORDER_CAST_RECALL,
        (STASIS_FIELD, _) => CUNIT_ORDER_CAST_STASIS_FIELD,
        (DISRUPTION_WEB, _) => CUNIT_ORDER_CAST_DISRUPTION_WEB,
        (MAELSTROM, _) => CUNIT_ORDER_CAST_MAELSTROM,
        (HEALING, true) => CUNIT_ORDER_HEAL_MOVE,
        (NUCLEAR_STRIKE, _) => CUNIT_ORDER_NUKE_PAINT,
        (LOCKDOWN, false) => CUNIT_ORDER_CAST_LOCKDOWN,
        (DEFENSIVE_MATRIX, false) => CUNIT_ORDER_CAST_DEFENSIVE_MATRIX,
        (IRRADIATE, false) => CUNIT_ORDER_CAST_IRRADIATE,
        (YAMATO_GUN, false) => CUNIT_ORDER_FIRE_YAMATO_GUN,
        (INFESTATION, false) => CUNIT_ORDER_CAST_INFESTATION,
        (SPAWN_BROODLINGS, false) => CUNIT_ORDER_CAST_SPAWN_BROODLINGS,
        (CONSUME, false) => CUNIT_ORDER_CAST_CONSUME,
        (PARASITE, false) => CUNIT_ORDER_CAST_PARASITE,
        (HALLUCINATION, false) => CUNIT_ORDER_CAST_HALLUCINATION,
        (RESTORATION, false) => CUNIT_ORDER_CAST_RESTORATION,
        (MIND_CONTROL, false) => CUNIT_ORDER_CAST_MIND_CONTROL,
        (FEEDBACK, false) => CUNIT_ORDER_CAST_FEEDBACK,
        (OPTICAL_FLARE, false) => CUNIT_ORDER_CAST_OPTICAL_FLARE,
        (HEALING, false) => CUNIT_ORDER_MEDIC_HEAL_1,
        _ => return None,
    })
}
