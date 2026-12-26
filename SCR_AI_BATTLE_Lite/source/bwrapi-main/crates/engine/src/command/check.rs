use bwrapi_layout::bwgame::{GROUP_COUNT, SELECTION_SLOTS};
use bwrapi_layout::packet;
use bwrapi_layout::unit_class;

use super::fit::{fit_i16, fit_u8, u16_from_i32, u16_from_u32};
use super::{command_kind, game_command_kind, is_game_command, is_merge, is_selection_kind, named_target, takes_text, Refusal, UnitCommand};
use crate::identity::is_unit_id;

/// Shape check before any unit record is read; identity, ownership and legality are the executor's.
pub fn check(command: &UnitCommand) -> Result<(), Refusal> {
    use command_kind::*;
    if is_game_command(command.kind) {
        return check_game(command);
    }
    if is_selection_kind(command.kind) {
        return check_selection(command);
    }
    if command.kind > PLACE_COP {
        return Err(Refusal::UnknownKind);
    }
    if command.units.is_empty() {
        return Err(Refusal::NoActors);
    }
    if single_actor(command.kind) && command.units.len() != 1 {
        return Err(Refusal::OneActor);
    }
    if !command.units.iter().chain(named_target(command).as_ref()).all(|id| is_unit_id(*id)) {
        return Err(Refusal::NotUnitId);
    }
    match command.kind {
        MOVE | ATTACK_POSITION | SET_RALLY_POSITION | PATROL | UNLOAD_ALL_POSITION | RIGHT_CLICK_POSITION => {
            u16_from_i32(command.x, Refusal::XRange)?;
            u16_from_i32(command.y, Refusal::YRange)?;
        }
        USE_TECH_POSITION => {
            u16_from_i32(command.x, Refusal::XRange)?;
            u16_from_i32(command.y, Refusal::YRange)?;
            fit_u8(command.type_id)?;
        }
        SMART_TARGET_UNIT | ATTACK_UNIT | SET_RALLY_UNIT | FOLLOW | GATHER | REPAIR | LOAD | UNLOAD => {
            if command.target == 0 {
                return Err(Refusal::NeedsTarget);
            }
        }
        USE_TECH_UNIT => {
            // A merge without a target goes to the whole selection.
            if command.target == 0 && !is_merge(command.type_id) {
                return Err(Refusal::NeedsTarget);
            }
            fit_u8(command.type_id)?;
        }
        BUILD => {
            fit_i16(command.x, Refusal::TileXRange)?;
            fit_i16(command.y, Refusal::TileYRange)?;
            u16_from_u32(command.type_id, Refusal::TypeRange16)?;
        }
        LAND | PLACE_COP => {
            fit_i16(command.x, Refusal::TileXRange)?;
            fit_i16(command.y, Refusal::TileYRange)?;
        }
        BUILD_ADDON | TRAIN | MORPH => {
            if !unit_class::is_known(u16_from_u32(command.type_id, Refusal::TypeRange16)?) {
                return Err(Refusal::UnknownUnitType);
            }
        }
        RESEARCH | UPGRADE | USE_TECH => {
            fit_u8(command.type_id)?;
        }
        CANCEL_TRAIN_SLOT => {
            if command.slot > u32::from(u8::MAX) {
                return Err(Refusal::SlotRange);
            }
        }
        LIFT | STOP | HOLD_POSITION | RETURN_CARGO | BURROW | UNBURROW | CLOAK | DECLOAK | SIEGE | UNSIEGE | UNLOAD_ALL | HALT_CONSTRUCTION
        | CANCEL_CONSTRUCTION | CANCEL_ADDON | CANCEL_TRAIN | CANCEL_MORPH | CANCEL_RESEARCH | CANCEL_UPGRADE => {}
        _ => return Err(Refusal::UnknownKind),
    }
    Ok(())
}

fn check_selection(command: &UnitCommand) -> Result<(), Refusal> {
    use command_kind::*;
    match command.kind {
        SELECT | SELECT_ADD | SELECT_REMOVE if command.units.is_empty() || command.units.len() > SELECTION_SLOTS => Err(Refusal::SelectionSize),
        SELECT | SELECT_ADD | SELECT_REMOVE if !command.units.iter().all(|id| is_unit_id(*id)) => Err(Refusal::NotUnitId),
        SELECT | SELECT_ADD | SELECT_REMOVE => Ok(()),
        _ if !command.units.is_empty() => Err(Refusal::GroupUnits),
        _ if command.slot as usize >= GROUP_COUNT => Err(Refusal::GroupRange),
        _ => Ok(()),
    }
}

/// The game takes a build, research or upgrade from a selection of one unit only, and an addon, landing or beacon
/// placement is made from the one unit's own type and position.
pub(super) fn single_actor(kind: u32) -> bool {
    use command_kind::*;
    matches!(kind, BUILD | BUILD_ADDON | RESEARCH | UPGRADE | LAND | PLACE_COP)
}

fn check_game(command: &UnitCommand) -> Result<(), Refusal> {
    use game_command_kind::*;
    // A line may be empty, as BWAPI's printf and sendText take it; a map name may not.
    if command.kind == SET_MAP && command.text.is_empty() {
        return Err(Refusal::NeedsText);
    }
    // A line goes to the game's print and chat functions, which take it at any length; a map name to its path field.
    let most = if command.kind == SET_MAP { bwrapi_layout::bwgame::BWGAME_MAP_FILE_NAME_BYTES - 1 } else { usize::MAX };
    if takes_text(command.kind) && (command.text.len() > most || command.text.contains(&0)) {
        return Err(Refusal::TextLength);
    }
    if command.kind == SEND_TEXT && (std::str::from_utf8(command.text).is_err() || command.type_id > 1) {
        return Err(Refusal::ChatText);
    }
    if command.kind == SET_FRAME_SKIP && command.x < 1 {
        return Err(Refusal::FrameSkip);
    }
    match command.kind {
        SET_ALLIES if !(0..12).contains(&command.x) || !(0..=3).contains(&command.y) => Err(Refusal::AlliesValue),
        SET_VISION if !(0..12).contains(&command.x) || !(0..=1).contains(&command.y) => Err(Refusal::VisionValue),
        SET_REVEAL_ALL if !(0..=1).contains(&command.x) => Err(Refusal::RevealValue),
        SET_GUI if !(0..=1).contains(&command.x) => Err(Refusal::GuiValue),
        PLAY_SOUND if !(0..=100).contains(&command.x) => Err(Refusal::VolumeValue),
        SEEK_REPLAY if command.x < 0 => Err(Refusal::SeekValue),
        SET_EXPLORED
            if command.slot >= 12 || command.type_id > 1 || [command.x, command.y, command.width, command.height].iter().any(|value| *value < 0) =>
        {
            Err(Refusal::ExploredValue)
        }
        SET_PLAYER_COLOR if !(0..12).contains(&command.x) || !(0..=255).contains(&command.y) => Err(Refusal::ColorValue),
        SET_LATENCY if !(0..=i32::from(packet::LATENCY_MAX)).contains(&command.x) || !(0..=1).contains(&command.y) => Err(Refusal::LatencyValue),
        SET_TURN_RATE if !(1..=i32::from(packet::TURN_RATE_MAX)).contains(&command.x) => Err(Refusal::TurnRateValue),
        SET_NET_DEPTH if !(0..i32::from(packet::SYNC_RECORDS)).contains(&command.x) => Err(Refusal::NetDepthValue),
        SET_HUD_APM if !(0..=1_000_000).contains(&command.x) => Err(Refusal::ApmValue),
        USE_CHEAT if !bwrapi_layout::cheat::ALL.contains(&(command.x as u32)) => Err(Refusal::CheatValue),
        ADD_FOG_SPRITES if command.units.is_empty() => Err(Refusal::NoFogSpriteUnits),
        ADD_FOG_SPRITES if !command.units.iter().all(|id| is_unit_id(*id)) => Err(Refusal::NotUnitId),
        _ => Ok(()),
    }
}
