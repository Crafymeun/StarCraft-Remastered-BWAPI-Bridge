//! What the game's unit types are, by id: the classes the readers and the command checks ask about.

use crate::unit_type::*;

const WORKER: u16 = 1 << 0;
const EGG_OR_COCOON: u16 = 1 << 1;
const ADDON: u16 = 1 << 2;
const HAS_ENERGY: u16 = 1 << 4;
const HAS_SHIELDS: u16 = 1 << 5;
const CARRIER_FAMILY: u16 = 1 << 6;
const REAVER_FAMILY: u16 = 1 << 7;
const PRODUCES_UNITS: u16 = 1 << 8;
const HATCHERY_FAMILY: u16 = 1 << 9;
const RESOURCE_CONTAINER: u16 = 1 << 10;
const GAS_BUILDING: u16 = 1 << 11;
const BUILDING: u16 = 1 << 12;
const CARGO_SPACE: u16 = 1 << 13;
const SPIDER_MINE_LAYER: u16 = 1 << 14;

type Table = [u16; ID_LIMIT];

const fn with(mut table: Table, flag: u16, ids: &[u16]) -> Table {
    let mut i = 0;
    while i < ids.len() {
        table[ids[i] as usize] |= flag;
        i += 1;
    }
    table
}

const fn with_range(mut table: Table, flag: u16, first: u16, last: u16) -> Table {
    let mut id = first;
    while id <= last {
        table[id as usize] |= flag;
        id += 1;
    }
    table
}

const FLAGS: Table = {
    let t = [0; ID_LIMIT];
    let t = with(t, WORKER, &[SCV, DRONE, PROBE]);
    let t = with(t, EGG_OR_COCOON, &[EGG, COCOON, LURKER_EGG]);
    let t = with(t, ADDON, &[COMSAT_STATION, NUCLEAR_SILO, CONTROL_TOWER, COVERT_OPS, PHYSICS_LAB, MACHINE_SHOP]);
    let t = with(
        t,
        HAS_ENERGY,
        &[
            GHOST,
            WRAITH,
            SCIENCE_VESSEL,
            BATTLECRUISER,
            HERO_SARAH_KERRIGAN,
            HERO_TOM_KAZANSKY,
            HERO_MAGELLAN,
            HERO_ARCTURUS_MENGSK,
            HERO_HYPERION,
            HERO_NORAD_II,
            MEDIC,
            QUEEN,
            DEFILER,
            HERO_MATRIARCH,
            HERO_INFESTED_KERRIGAN,
            HERO_UNCLEAN_ONE,
            CORSAIR,
            DARK_ARCHON,
            HIGH_TEMPLAR,
            ARBITER,
            HERO_TASSADAR,
            HERO_DANIMOTH,
            HERO_ALDARIS,
            HERO_RASZAGAL,
            HERO_SAMIR_DURAN,
            HERO_ALEXEI_STUKOV,
            HERO_GERARD_DUGALLE,
            HERO_INFESTED_DURAN,
            COMSAT_STATION,
            SHIELD_BATTERY,
        ],
    );
    // BWAPI's maximum shields are zero for Devourer (62) and the unused slot 168, and nonzero for the heroes.
    let t = with_range(t, HAS_SHIELDS, CORSAIR, DARK_TEMPLAR);
    let t = with_range(t, HAS_SHIELDS, DARK_ARCHON, HERO_ARTANIS);
    let t = with(t, HAS_SHIELDS, &[HERO_RASZAGAL]);
    let t = with_range(t, HAS_SHIELDS, NEXUS, STARGATE);
    let t = with_range(t, HAS_SHIELDS, FLEET_BEACON, SHIELD_BATTERY);
    let t = with(t, CARRIER_FAMILY, &[CARRIER, HERO_GANTRITHOR]);
    let t = with(t, REAVER_FAMILY, &[REAVER, HERO_WARBRINGER]);
    let t = with(
        t,
        PRODUCES_UNITS,
        &[
            CARRIER,
            HERO_GANTRITHOR,
            REAVER,
            HERO_WARBRINGER,
            COMMAND_CENTER,
            BARRACKS,
            FACTORY,
            STARPORT,
            INFESTED_COMMAND_CENTER,
            HATCHERY,
            LAIR,
            HIVE,
            NEXUS,
            ROBOTICS_FACILITY,
            GATEWAY,
            STARGATE,
        ],
    );
    let t = with(t, HATCHERY_FAMILY, &[HATCHERY, LAIR, HIVE]);
    let t = with(
        t,
        RESOURCE_CONTAINER,
        &[
            REFINERY,
            EXTRACTOR,
            ASSIMILATOR,
            RESOURCE_MINERAL_FIELD,
            RESOURCE_MINERAL_FIELD_TYPE_2,
            RESOURCE_MINERAL_FIELD_TYPE_3,
            RESOURCE_VESPENE_GEYSER,
        ],
    );
    let t = with(t, GAS_BUILDING, &[REFINERY, EXTRACTOR, ASSIMILATOR]);
    let t = with_range(t, BUILDING, *TERRAN_BUILDINGS.start(), *TERRAN_BUILDINGS.end());
    let t = with_range(t, BUILDING, *ZERG_BUILDINGS.start(), SPECIAL_OVERMIND_COCOON);
    let t = with(t, BUILDING, &[SPECIAL_START_LOCATION]);
    let t = with(t, CARGO_SPACE, &[DROPSHIP, OVERLORD, SHUTTLE, HERO_YGGDRASILL, BUNKER]);
    with(t, SPIDER_MINE_LAYER, &[VULTURE, HERO_JIM_RAYNOR_VULTURE])
};

fn has(unit_type: u16, flag: u16) -> bool {
    FLAGS.get(usize::from(unit_type)).is_some_and(|flags| flags & flag != 0)
}

/// A unit type the game has: the ids from `NONE` up are placeholders no unit is made of.
pub fn is_known(unit_type: u16) -> bool {
    unit_type < NONE
}

pub fn is_worker(unit_type: u16) -> bool {
    has(unit_type, WORKER)
}

/// The types a Zerg morph hides the real unit in.
pub fn is_egg_or_cocoon(unit_type: u16) -> bool {
    has(unit_type, EGG_OR_COCOON)
}

pub fn is_addon(unit_type: u16) -> bool {
    has(unit_type, ADDON)
}

pub fn has_energy(unit_type: u16) -> bool {
    has(unit_type, HAS_ENERGY)
}

pub fn has_shields(unit_type: u16) -> bool {
    has(unit_type, HAS_SHIELDS)
}

pub fn is_carrier(unit_type: u16) -> bool {
    has(unit_type, CARRIER_FAMILY)
}

pub fn is_reaver(unit_type: u16) -> bool {
    has(unit_type, REAVER_FAMILY)
}

/// BWAPI's `UnitType::canProduce`: these types publish a rally point.
pub fn produces_units(unit_type: u16) -> bool {
    has(unit_type, PRODUCES_UNITS)
}

pub fn is_hatchery_family(unit_type: u16) -> bool {
    has(unit_type, HATCHERY_FAMILY)
}

pub fn is_resource_container(unit_type: u16) -> bool {
    has(unit_type, RESOURCE_CONTAINER)
}

pub fn is_gas_building(unit_type: u16) -> bool {
    has(unit_type, GAS_BUILDING)
}

pub fn is_building(unit_type: u16) -> bool {
    has(unit_type, BUILDING)
}

pub fn provides_cargo_space(unit_type: u16) -> bool {
    has(unit_type, CARGO_SPACE)
}

pub fn lays_spider_mines(unit_type: u16) -> bool {
    has(unit_type, SPIDER_MINE_LAYER)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Race {
    Zerg,
    Terran,
    Protoss,
}

/// BWAPI's `UnitType::getRace`; `None` for the neutral, unused and placeholder types.
pub fn race(unit_type: u16) -> Option<Race> {
    Some(match unit_type {
        0..=34 | 58 | 99 | 100 | 102 | 106..=127 | 190 | 192 | 195 | 198 | 200 => Race::Terran,
        35..=57 | 59 | 62 | 91 | 92 | 97 | 103 | 104 | 130..=153 | 191 | 194 | 197 | 201 => Race::Zerg,
        60 | 61 | 63..=88 | 98 | 154..=175 | 189 | 193 | 196 | 199 => Race::Protoss,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shields_follow_the_unit_and_building_boundaries() {
        for id in [60, 61, 63, 83, 84, 85, 86, 87, 88, 98, 154, 167, 169, 172] {
            assert!(has_shields(id), "shield-bearing type {id}");
        }
        for id in [59, 62, 89, 97, 99, 153, 168, 173, 228] {
            assert!(!has_shields(id), "shieldless type {id}");
        }
    }
}
