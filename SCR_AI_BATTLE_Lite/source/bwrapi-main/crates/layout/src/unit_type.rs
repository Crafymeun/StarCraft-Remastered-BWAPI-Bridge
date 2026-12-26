//! The game's unit type numbers.

use std::ops::RangeInclusive;

use crate::bwgame::BWGAME_UNIT_COUNT_TYPE_COUNT;

pub const GHOST: u16 = 1;
pub const VULTURE: u16 = 2;
pub const SCV: u16 = 7;
pub const WRAITH: u16 = 8;
pub const SCIENCE_VESSEL: u16 = 9;
pub const DROPSHIP: u16 = 11;
pub const BATTLECRUISER: u16 = 12;
pub const SPIDER_MINE: u16 = 13;
pub const NUCLEAR_MISSILE: u16 = 14;
pub const HERO_SARAH_KERRIGAN: u16 = 16;
pub const HERO_JIM_RAYNOR_VULTURE: u16 = 19;
pub const HERO_TOM_KAZANSKY: u16 = 21;
pub const HERO_MAGELLAN: u16 = 22;
pub const HERO_EDMUND_DUKE_SIEGE_MODE: u16 = 25;
pub const HERO_ARCTURUS_MENGSK: u16 = 27;
pub const HERO_HYPERION: u16 = 28;
pub const HERO_NORAD_II: u16 = 29;
pub const SIEGE_TANK_SIEGE_MODE: u16 = 30;
pub const MEDIC: u16 = 34;
pub const LARVA: u16 = 35;
pub const EGG: u16 = 36;
pub const HYDRALISK: u16 = 38;
pub const DRONE: u16 = 41;
pub const OVERLORD: u16 = 42;
pub const MUTALISK: u16 = 43;
pub const QUEEN: u16 = 45;
pub const DEFILER: u16 = 46;
pub const HERO_MATRIARCH: u16 = 49;
pub const INFESTED_TERRAN: u16 = 50;
pub const HERO_INFESTED_KERRIGAN: u16 = 51;
pub const HERO_UNCLEAN_ONE: u16 = 52;
pub const HERO_YGGDRASILL: u16 = 57;
pub const COCOON: u16 = 59;
pub const CORSAIR: u16 = 60;
pub const DARK_TEMPLAR: u16 = 61;
pub const DARK_ARCHON: u16 = 63;
pub const PROBE: u16 = 64;
pub const HIGH_TEMPLAR: u16 = 67;
pub const SHUTTLE: u16 = 69;
pub const ARBITER: u16 = 71;
pub const CARRIER: u16 = 72;
pub const INTERCEPTOR: u16 = 73;
pub const HERO_TASSADAR: u16 = 79;
pub const HERO_WARBRINGER: u16 = 81;
pub const HERO_GANTRITHOR: u16 = 82;
pub const REAVER: u16 = 83;
pub const SCARAB: u16 = 85;
pub const HERO_DANIMOTH: u16 = 86;
pub const HERO_ALDARIS: u16 = 87;
pub const HERO_ARTANIS: u16 = 88;
pub const LURKER_EGG: u16 = 97;
pub const HERO_RASZAGAL: u16 = 98;
pub const HERO_SAMIR_DURAN: u16 = 99;
pub const HERO_ALEXEI_STUKOV: u16 = 100;
pub const HERO_GERARD_DUGALLE: u16 = 102;
pub const HERO_INFESTED_DURAN: u16 = 104;
pub const COMMAND_CENTER: u16 = 106;
pub const COMSAT_STATION: u16 = 107;
pub const NUCLEAR_SILO: u16 = 108;
pub const REFINERY: u16 = 110;
pub const BARRACKS: u16 = 111;
pub const FACTORY: u16 = 113;
pub const STARPORT: u16 = 114;
pub const CONTROL_TOWER: u16 = 115;
pub const COVERT_OPS: u16 = 117;
pub const PHYSICS_LAB: u16 = 118;
pub const MACHINE_SHOP: u16 = 120;
pub const BUNKER: u16 = 125;
pub const SPECIAL_ION_CANNON: u16 = 127;
pub const INFESTED_COMMAND_CENTER: u16 = 130;
pub const HATCHERY: u16 = 131;
pub const LAIR: u16 = 132;
pub const HIVE: u16 = 133;
pub const NYDUS_CANAL: u16 = 134;
pub const SPIRE: u16 = 141;
pub const CREEP_COLONY: u16 = 143;
pub const EXTRACTOR: u16 = 149;
pub const UNUSED_ZERG2: u16 = 153;
pub const NEXUS: u16 = 154;
pub const ROBOTICS_FACILITY: u16 = 155;
pub const ASSIMILATOR: u16 = 157;
pub const GATEWAY: u16 = 160;
pub const STARGATE: u16 = 167;
pub const FLEET_BEACON: u16 = 169;
pub const SHIELD_BATTERY: u16 = 172;
pub const RESOURCE_MINERAL_FIELD: u16 = 176;
pub const RESOURCE_MINERAL_FIELD_TYPE_2: u16 = 177;
pub const RESOURCE_MINERAL_FIELD_TYPE_3: u16 = 178;
pub const UNUSED_CAVE: u16 = 179;
pub const RESOURCE_VESPENE_GEYSER: u16 = 188;
pub const SPECIAL_OVERMIND_COCOON: u16 = 201;
pub const SPECIAL_START_LOCATION: u16 = 214;

/// The number after the last real unit type, which is also the game's unit type count.
pub const NONE: u16 = BWGAME_UNIT_COUNT_TYPE_COUNT as u16;
/// The ids below it index the unit type tables of a bot; `NONE..` stand for none, every unit, men, buildings, factories and unknown.
pub const ID_LIMIT: usize = 234;

pub const TERRAN_BUILDINGS: RangeInclusive<u16> = COMMAND_CENTER..=SPECIAL_ION_CANNON;
pub const ZERG_BUILDINGS: RangeInclusive<u16> = INFESTED_COMMAND_CENTER..=UNUSED_ZERG2;

/// The tile the addon of a producer centred at pixel `(x, y)` takes. A producer covers 4 by 3 tiles, and its addon's top-left tile lies right of the producer's right edge and one tile below its top edge.
pub const fn addon_tile(x: i32, y: i32) -> (i32, i32) {
    ((x - 64) / 32 + 4, (y - 48) / 32 + 1)
}
