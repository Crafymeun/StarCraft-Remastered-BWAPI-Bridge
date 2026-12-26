use bwrapi_layout::orders::*;
use bwrapi_layout::packet;
use bwrapi_layout::tech;
use bwrapi_layout::unit_class::{self, is_addon, is_building, is_carrier, is_reaver, provides_cargo_space, Race};
use bwrapi_layout::unit_status::*;
use bwrapi_layout::unit_type;

use super::fit::{fit_i16, u16_from_i32, u16_from_u32};
use super::{command_kind, game_command_kind, is_merge, Operation, Refusal, TargetFacts, UnitCommand, UnitFacts, MARKER_NONE, PACKET_BYTES};

pub fn game_packet(kind: u32) -> Option<u8> {
    use game_command_kind::*;
    match kind {
        PAUSE => Some(packet::PAUSE),
        RESUME => Some(packet::RESUME),
        RESTART => Some(packet::RESTART),
        _ => None,
    }
}

/// The latency setting every game takes at the frame the packet runs in; `silent` keeps the game from saying it in chat.
pub fn latency_packet(setting: u8, silent: bool) -> [u8; 2] {
    [packet::LATENCY, setting | if silent { packet::LATENCY_SILENT } else { 0 }]
}

pub fn turn_rate_packet(rate: u8) -> [u8; 2] {
    [packet::TURN_RATE, rate]
}

pub fn cheat_packet(flags: u32) -> [u8; 5] {
    let [a, b, c, d] = flags.to_le_bytes();
    [packet::CHEAT, a, b, c, d]
}

/// Sets the slot's two bits to the mode and keeps the other slots' values.
pub fn alliance_packet(alliances: u32, slot: usize, mode: u8) -> [u8; 5] {
    let shift = slot * 2;
    let row = alliances & !(3 << shift) | u32::from(mode & 3) << shift;
    let [a, b, c, d] = row.to_le_bytes();
    [packet::ALLIANCE, a, b, c, d]
}

pub fn vision_packet(vision: u16, slot: usize, enabled: bool) -> [u8; 3] {
    let bit = 1u16 << slot;
    let [low, high] = if enabled { vision | bit } else { vision & !bit }.to_le_bytes();
    [packet::VISION, low, high]
}

/// Coordinates narrow to i16 without a range check, as BWAPI does.
pub fn minimap_ping_packet(x: i32, y: i32) -> [u8; 5] {
    let [x0, x1] = (x as i16).to_le_bytes();
    let [y0, y1] = (y as i16).to_le_bytes();
    [packet::MINIMAP_PING, x0, x1, y0, y1]
}

pub fn build(command: &UnitCommand, source: &UnitFacts, target: Option<&TargetFacts>) -> Result<Operation, Refusal> {
    use command_kind::*;
    let target = || target.ok_or(Refusal::NeedsTarget);
    let queued = command.queued;
    match command.kind {
        MOVE => order_position(command.x, command.y, CUNIT_ORDER_MOVE, queued),
        ATTACK_POSITION => order_position(
            command.x,
            command.y,
            if source.unit_type == unit_type::INFESTED_TERRAN { CUNIT_ORDER_ATTACK_1 } else { CUNIT_ORDER_ATTACK_MOVE },
            queued,
        ),
        SET_RALLY_POSITION => order_position(command.x, command.y, CUNIT_ORDER_RALLY_POINT_TILE, false),
        PATROL => order_position(command.x, command.y, CUNIT_ORDER_PATROL, queued),
        UNLOAD_ALL_POSITION => order_position(command.x, command.y, CUNIT_ORDER_MOVE_UNLOAD, queued),
        UNLOAD_ALL if source.unit_type == unit_type::BUNKER => short(&[packet::UNLOAD_ALL, 0]),
        UNLOAD_ALL => order_position(source.x, source.y, CUNIT_ORDER_MOVE_UNLOAD, queued),
        RIGHT_CLICK_POSITION => {
            let x = u16_from_i32(command.x, Refusal::XRange)?;
            let y = u16_from_i32(command.y, Refusal::YRange)?;
            short(&packet::right_click(x, y, 0, MARKER_NONE, queued))
        }
        USE_TECH_POSITION => order_position(command.x, command.y, tech_order(command.type_id, true)?, false),
        STOP => match source.unit_type {
            unit_type if is_reaver(unit_type) => short(&[packet::REAVER_STOP]),
            unit_type if is_carrier(unit_type) => short(&[packet::CARRIER_STOP]),
            _ => short(&[packet::STOP, u8::from(queued)]),
        },
        HALT_CONSTRUCTION => short(&[packet::STOP, 0]),
        HOLD_POSITION => short(&[packet::HOLD_POSITION, u8::from(queued)]),
        RETURN_CARGO => short(&[packet::RETURN_CARGO, u8::from(queued)]),
        BURROW => short(&[packet::BURROW, 0]),
        UNBURROW => short(&[packet::UNBURROW, 0]),
        CLOAK => short(&[packet::CLOAK, 0]),
        DECLOAK => short(&[packet::DECLOAK, 0]),
        SIEGE => short(&[packet::SIEGE, 0]),
        UNSIEGE => short(&[packet::UNSIEGE, 0]),
        LIFT => {
            let mut bytes = [0u8; PACKET_BYTES];
            bytes[0] = packet::LIFT;
            bytes[1..3].copy_from_slice(&fit_i16(source.x, Refusal::UnitPosition)?.to_le_bytes());
            bytes[3..5].copy_from_slice(&fit_i16(source.y, Refusal::UnitPosition)?.to_le_bytes());
            Ok(Operation::Packet { bytes, len: 5 })
        }
        BUILD => {
            let type_id = u16_from_u32(command.type_id, Refusal::TypeRange16)?;
            let order = if source.unit_type == unit_type::NYDUS_CANAL && type_id == unit_type::NYDUS_CANAL {
                CUNIT_ORDER_BUILD_NYDUS_EXIT
            } else if is_addon(type_id) {
                CUNIT_ORDER_PLACE_ADDON
            } else {
                placement_order(type_id)
            };
            placement(order, command.x, command.y, command.type_id)
        }
        // The addon sits at a fixed offset from its producer's centre.
        BUILD_ADDON => {
            let (tile_x, tile_y) = unit_type::addon_tile(source.x, source.y);
            placement(CUNIT_ORDER_PLACE_ADDON, tile_x, tile_y, command.type_id)
        }
        LAND => placement(CUNIT_ORDER_BUILDING_LAND, command.x, command.y, u32::from(source.unit_type)),
        PLACE_COP => placement(CUNIT_ORDER_CTF_COP_2, command.x, command.y, u32::from(source.unit_type)),
        TRAIN => {
            let type_id = u16_from_u32(command.type_id, Refusal::TypeRange16)?;
            // Larva, egg and lurker egg morph; a hatchery line morphs in place; carrier and reaver build their subordinate directly.
            match source.unit_type {
                unit_type if is_carrier(unit_type) || is_reaver(unit_type) => short(&[packet::TRAIN_FIGHTER]),
                unit_type::LARVA | unit_type::HYDRALISK | unit_type::MUTALISK => typed_u16(packet::MORPH, type_id),
                unit_type::HATCHERY | unit_type::LAIR | unit_type::SPIRE | unit_type::CREEP_COLONY => typed_u16(packet::MORPH_BUILDING, type_id),
                _ => typed_u16(packet::TRAIN, type_id),
            }
        }
        MORPH => {
            let type_id = u16_from_u32(command.type_id, Refusal::TypeRange16)?;
            typed_u16(if is_building(type_id) { packet::MORPH_BUILDING } else { packet::MORPH }, type_id)
        }
        RESEARCH => typed_packet(packet::RESEARCH, command.type_id),
        UPGRADE => typed_packet(packet::UPGRADE, command.type_id),
        CANCEL_CONSTRUCTION => short(&[packet::CANCEL_CONSTRUCTION]),
        CANCEL_ADDON => short(&[packet::CANCEL_ADDON]),
        CANCEL_TRAIN => short(&[packet::CANCEL_TRAIN, packet::CANCEL_TRAIN_LAST, 0]),
        CANCEL_TRAIN_SLOT => short(&[packet::CANCEL_TRAIN, u8::try_from(command.slot).map_err(|_| Refusal::SlotRange)?, 0]),
        CANCEL_MORPH => {
            known_type(source.unit_type)?;
            short(&[if is_building(source.unit_type) { packet::CANCEL_CONSTRUCTION } else { packet::CANCEL_MORPH }])
        }
        CANCEL_RESEARCH => short(&[packet::CANCEL_RESEARCH]),
        CANCEL_UPGRADE => short(&[packet::CANCEL_UPGRADE]),
        USE_TECH => match command.type_id {
            tech::STIM_PACKS => short(&[packet::STIM_PACK]),
            tech::TANK_SIEGE_MODE => short(&[
                if matches!(source.unit_type, unit_type::HERO_EDMUND_DUKE_SIEGE_MODE | unit_type::SIEGE_TANK_SIEGE_MODE) {
                    packet::UNSIEGE
                } else {
                    packet::SIEGE
                },
                0,
            ]),
            // Cloak toggles on the unit's cloak state; a burrowed unit counts as not cloaked, as in BWAPI.
            tech::PERSONNEL_CLOAKING | tech::CLOAKING_FIELD => {
                let cloaked = source.status & CUNIT_STATUS_CLOAKED != 0 && source.status & CUNIT_STATUS_BURROWED == 0;
                short(&[if cloaked { packet::DECLOAK } else { packet::CLOAK }, 0])
            }
            tech::BURROWING => short(&[if source.status & CUNIT_STATUS_BURROWED != 0 { packet::UNBURROW } else { packet::BURROW }, 0]),
            _ => Err(Refusal::NoTargetTech),
        },
        // Archon warp and dark archon meld: with a partner each selects the pair; without one the bare opcode goes to the whole selection.
        USE_TECH_UNIT if is_merge(command.type_id) => {
            let opcode = if command.type_id == tech::ARCHON_WARP { packet::MERGE_ARCHON } else { packet::MERGE_DARK_ARCHON };
            match target() {
                Ok(partner) => Ok(Operation::Merge { partner_selection_pointer: partner.selection_pointer, opcode }),
                Err(_) => short(&[opcode]),
            }
        }
        USE_TECH_UNIT => target_order(target()?, tech_order(command.type_id, false)?, false),
        ATTACK_UNIT => target_order(target()?, attack_order(source.unit_type), queued),
        SET_RALLY_UNIT => target_order(target()?, CUNIT_ORDER_RALLY_POINT_UNIT, false),
        FOLLOW => target_order(target()?, CUNIT_ORDER_FOLLOW, queued),
        GATHER => target_order(target()?, CUNIT_ORDER_HARVEST_1, queued),
        REPAIR => target_order(target()?, CUNIT_ORDER_REPAIR, queued),
        LOAD => {
            let target = target()?;
            let order = match source.unit_type {
                unit_type::BUNKER => CUNIT_ORDER_PICKUP_BUNKER,
                unit_type if provides_cargo_space(unit_type) => CUNIT_ORDER_PICKUP_TRANSPORT,
                // A passenger entering its carrier is the game's smart click.
                _ if provides_cargo_space(target.unit_type) => return smart_target(target, queued),
                _ => return Err(Refusal::NoCargoSpace),
            };
            target_order(target, order, queued)
        }
        SMART_TARGET_UNIT => smart_target(target()?, queued),
        UNLOAD => Ok(Operation::UnloadUnit { target_selection_pointer: target()?.selection_pointer }),
        _ => Err(Refusal::UnknownKind),
    }
}

fn smart_target(target: &TargetFacts, queued: bool) -> Result<Operation, Refusal> {
    let x = u16::try_from(target.x).map_err(|_| Refusal::TargetPosition)?;
    let y = u16::try_from(target.y).map_err(|_| Refusal::TargetPosition)?;
    Ok(Operation::SmartTarget { x, y, target_selection_pointer: target.selection_pointer, queued })
}
fn order_position(x: i32, y: i32, order: u8, queued: bool) -> Result<Operation, Refusal> {
    let (x, y) = (u16_from_i32(x, Refusal::XRange)?, u16_from_i32(y, Refusal::YRange)?);
    short(&packet::target_order(x, y, 0, MARKER_NONE, order, queued))
}

pub(super) fn short(bytes: &[u8]) -> Result<Operation, Refusal> {
    let mut packet_bytes = [0u8; PACKET_BYTES];
    packet_bytes[..bytes.len()].copy_from_slice(bytes);
    Ok(Operation::Packet { bytes: packet_bytes, len: bytes.len() })
}

fn typed_u16(opcode: u8, type_id: u16) -> Result<Operation, Refusal> {
    let [low, high] = type_id.to_le_bytes();
    short(&[opcode, low, high])
}

fn placement(order: u8, tile_x: i32, tile_y: i32, type_id: u32) -> Result<Operation, Refusal> {
    let mut bytes = [0u8; PACKET_BYTES];
    bytes[0] = packet::PLACE;
    bytes[1] = order;
    bytes[2..4].copy_from_slice(&fit_i16(tile_x, Refusal::TileXRange)?.to_le_bytes());
    bytes[4..6].copy_from_slice(&fit_i16(tile_y, Refusal::TileYRange)?.to_le_bytes());
    bytes[6..8].copy_from_slice(&u16_from_u32(type_id, Refusal::TypeRange16)?.to_le_bytes());
    Ok(Operation::Packet { bytes, len: 8 })
}

fn typed_packet(opcode: u8, type_id: u32) -> Result<Operation, Refusal> {
    let mut bytes = [0u8; PACKET_BYTES];
    bytes[0] = opcode;
    bytes[1] = u8::try_from(type_id).map_err(|_| Refusal::TypeRange8)?;
    Ok(Operation::Packet { bytes, len: 2 })
}

fn target_order(target: &TargetFacts, order: u8, queued: bool) -> Result<Operation, Refusal> {
    let x = u16::try_from(target.x).map_err(|_| Refusal::TargetPosition)?;
    let y = u16::try_from(target.y).map_err(|_| Refusal::TargetPosition)?;
    Ok(Operation::TargetOrder { x, y, target_selection_pointer: target.selection_pointer, order, queued })
}

fn attack_order(unit_type: u16) -> u8 {
    match unit_type {
        _ if is_carrier(unit_type) => CUNIT_ORDER_CARRIER_ATTACK,
        _ if is_reaver(unit_type) => CUNIT_ORDER_REAVER_ATTACK,
        _ if is_building(unit_type) => CUNIT_ORDER_TOWER_ATTACK,
        _ => CUNIT_ORDER_ATTACK_1,
    }
}

/// The placement order of the type's race; a type of no race places with order 0.
fn placement_order(unit_type: u16) -> u8 {
    match unit_class::race(unit_type) {
        Some(Race::Terran) => CUNIT_ORDER_PLACE_BUILDING,
        Some(Race::Zerg) => CUNIT_ORDER_DRONE_START_BUILD,
        Some(Race::Protoss) => CUNIT_ORDER_PLACE_PROTOSS_BUILDING,
        None => 0,
    }
}

fn tech_order(tech_type: u32, position: bool) -> Result<u8, Refusal> {
    tech::cast_order(tech_type, position).ok_or(Refusal::TechShape)
}

fn known_type(unit_type: u16) -> Result<(), Refusal> {
    if unit_class::is_known(unit_type) {
        Ok(())
    } else {
        Err(Refusal::UnknownUnitType)
    }
}
