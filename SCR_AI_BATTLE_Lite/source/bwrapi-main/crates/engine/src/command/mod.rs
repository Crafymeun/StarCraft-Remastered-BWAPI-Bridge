//! A command from outside: its kinds and the facts it reads here, its shape check in `check`, the game packets it becomes in `encode`, and the reasons it can be refused.

mod check;
mod encode;
mod fit;
mod refusal;
#[cfg(test)]
mod tests;

pub use check::check;
pub use encode::{alliance_packet, build, cheat_packet, game_packet, latency_packet, minimap_ping_packet, turn_rate_packet, vision_packet};
pub use refusal::Refusal;

use bwrapi_layout::tech;
use bwrapi_layout::unit_type;

/// The numbers are the public ABI command kind values.
pub mod command_kind {
    pub const MOVE: u32 = 1;
    pub const SMART_TARGET_UNIT: u32 = 2;
    pub const ATTACK_UNIT: u32 = 3;
    pub const ATTACK_POSITION: u32 = 4;
    pub const SET_RALLY_POSITION: u32 = 5;
    pub const BUILD: u32 = 6;
    pub const BUILD_ADDON: u32 = 7;
    pub const TRAIN: u32 = 8;
    pub const RESEARCH: u32 = 9;
    pub const UPGRADE: u32 = 10;
    pub const LIFT: u32 = 11;
    pub const LAND: u32 = 12;
    pub const STOP: u32 = 13;
    pub const HOLD_POSITION: u32 = 14;
    pub const MORPH: u32 = 15;
    pub const SET_RALLY_UNIT: u32 = 16;
    pub const PATROL: u32 = 17;
    pub const FOLLOW: u32 = 18;
    pub const GATHER: u32 = 19;
    pub const RETURN_CARGO: u32 = 20;
    pub const REPAIR: u32 = 21;
    pub const BURROW: u32 = 22;
    pub const UNBURROW: u32 = 23;
    pub const CLOAK: u32 = 24;
    pub const DECLOAK: u32 = 25;
    pub const SIEGE: u32 = 26;
    pub const UNSIEGE: u32 = 27;
    pub const LOAD: u32 = 28;
    pub const UNLOAD: u32 = 29;
    pub const UNLOAD_ALL: u32 = 30;
    pub const UNLOAD_ALL_POSITION: u32 = 31;
    pub const RIGHT_CLICK_POSITION: u32 = 32;
    pub const HALT_CONSTRUCTION: u32 = 33;
    pub const CANCEL_CONSTRUCTION: u32 = 34;
    pub const CANCEL_ADDON: u32 = 35;
    pub const CANCEL_TRAIN: u32 = 36;
    pub const CANCEL_TRAIN_SLOT: u32 = 37;
    pub const CANCEL_MORPH: u32 = 38;
    pub const CANCEL_RESEARCH: u32 = 39;
    pub const CANCEL_UPGRADE: u32 = 40;
    pub const USE_TECH: u32 = 41;
    pub const USE_TECH_POSITION: u32 = 42;
    pub const USE_TECH_UNIT: u32 = 43;
    pub const PLACE_COP: u32 = 44;
    pub const SELECT: u32 = 45;
    pub const SELECT_ADD: u32 = 46;
    pub const SELECT_REMOVE: u32 = 47;
    pub const GROUP_SET: u32 = 48;
    pub const GROUP_ADD: u32 = 49;
    pub const GROUP_SELECT: u32 = 50;
}

pub mod game_command_kind {
    pub const PAUSE: u32 = 100;
    pub const RESUME: u32 = 101;
    pub const RESTART: u32 = 102;
    pub const LEAVE: u32 = 103;
    pub const SET_SPEED: u32 = 104;
    pub const SET_FRAME_SKIP: u32 = 105;
    pub const PRINT_TEXT: u32 = 106;
    pub const SEND_TEXT: u32 = 107;
    pub const SET_SCREEN_POSITION: u32 = 108;
    pub const SET_ALLIES: u32 = 109;
    pub const SET_VISION: u32 = 110;
    pub const PING_MINIMAP: u32 = 111;
    pub const SET_REVEAL_ALL: u32 = 112;
    pub const SET_MAP: u32 = 113;
    pub const SET_GUI: u32 = 114;
    pub const USE_CHEAT: u32 = 115;
    pub const SET_LOCAL_ORDERS: u32 = 116;
    pub const PLAY_SOUND: u32 = 117;
    pub const SEEK_REPLAY: u32 = 118;
    pub const SET_EXPLORED: u32 = 119;
    pub const SET_DAT: u32 = 120;
    pub const SET_PLAYER_COLOR: u32 = 121;
    pub const SET_LATENCY: u32 = 122;
    pub const SET_TURN_RATE: u32 = 123;
    pub const SET_NET_DEPTH: u32 = 124;
    pub const ADD_FOG_SPRITES: u32 = 125;
    /// Synchronizes the game's shown APM for the local player with BWAPI's `getAPM(false)`.
    pub const SET_HUD_APM: u32 = 126;
}

pub fn is_game_command(kind: u32) -> bool {
    (game_command_kind::PAUSE..=game_command_kind::SET_HUD_APM).contains(&kind)
}

/// The game kinds that read `units`.
pub fn names_units(kind: u32) -> bool {
    kind == game_command_kind::ADD_FOG_SPRITES
}

pub fn is_selection_kind(kind: u32) -> bool {
    (command_kind::SELECT..=command_kind::GROUP_SELECT).contains(&kind)
}

/// The kinds that only change which units the screen selects.
pub fn is_screen_selection_kind(kind: u32) -> bool {
    matches!(kind, command_kind::SELECT | command_kind::SELECT_ADD | command_kind::SELECT_REMOVE)
}

/// An order that names no units goes to the units the local player has selected, without selecting anything.
pub fn acts_on_selection(command: &UnitCommand) -> bool {
    command.units.is_empty() && command.kind <= command_kind::PLACE_COP
}

/// Columns and rows of the tiles a `SET_EXPLORED` region covers, cut to the map: its top-left tile is the command's
/// `x`, `y` and its size `width` by `height`, which the shape check keeps at 0 or more. A size of 0 by 0 covers the
/// whole map, and a size with one zero side covers nothing.
pub fn explored_region(width: usize, height: usize, command: &UnitCommand) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
    if command.width == 0 && command.height == 0 {
        return (0..width, 0..height);
    }
    let [left, top, columns, rows] = [command.x, command.y, command.width, command.height].map(|value| value.max(0) as usize);
    (left.min(width)..left.saturating_add(columns).min(width), top.min(height)..top.saturating_add(rows).min(height))
}

/// The public ABI result states of a command that ended.
pub mod outcome {
    pub const OK: u32 = 1;
    pub const FAILED: u32 = 2;
    pub const UNAVAILABLE: u32 = 3;
    pub const NOT_EXECUTED: u32 = 4;
}

const PACKET_BYTES: usize = 12;
/// Unit type "none" in the target-order call's marker argument.
pub const MARKER_NONE: u16 = unit_type::NONE;

/// `x`/`y` are pixels, build tiles for Build, Land and Place COP; `type_id` and `slot` only matter to the kinds that take them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitCommand<'a> {
    pub kind: u32,
    pub queued: bool,
    /// The actors are not selected first; only `UNLOAD` reads it.
    pub keep_selection: bool,
    /// A flushed optimizer group: only the kinds that read the front unit and the one-unit kinds read an actor's record.
    pub as_group: bool,
    pub type_id: u32,
    pub slot: u32,
    pub x: i32,
    pub y: i32,
    pub target: u64,
    pub width: i32,
    pub height: i32,
    pub shades: u64,
    pub units: &'a [u64],
    pub text: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitFacts {
    pub unit_type: u16,
    pub x: i32,
    pub y: i32,
    pub status: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetFacts {
    pub unit_type: u16,
    pub x: i32,
    pub y: i32,
    pub selection_pointer: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Packet {
        bytes: [u8; PACKET_BYTES],
        len: usize,
    },
    TargetOrder {
        x: u16,
        y: u16,
        target_selection_pointer: u64,
        order: u8,
        queued: bool,
    },
    /// Right click on a unit: right-click packet with the target's wire id from the game's target encoder.
    SmartTarget {
        x: u16,
        y: u16,
        target_selection_pointer: u64,
        queued: bool,
    },
    UnloadUnit {
        target_selection_pointer: u64,
    },
    /// Select the actors with the target, then enqueue `opcode` (archon merges).
    Merge {
        partner_selection_pointer: u64,
        opcode: u8,
    },
}

/// The target unit an order reads; a kind that takes no target ignores the field.
pub fn named_target(command: &UnitCommand) -> Option<u64> {
    use command_kind::*;
    let takes_target =
        matches!(command.kind, SMART_TARGET_UNIT | ATTACK_UNIT | SET_RALLY_UNIT | FOLLOW | GATHER | REPAIR | LOAD | UNLOAD | USE_TECH_UNIT);
    (takes_target && command.target != 0).then_some(command.target)
}

/// Kinds whose grouped execution names a unit: the selection's first unit picks the order variant.
pub fn reads_front_unit(kind: u32) -> bool {
    use command_kind::*;
    matches!(kind, LOAD | ATTACK_UNIT | TRAIN | UNLOAD_ALL | CANCEL_MORPH | USE_TECH)
}

/// The record an order reads: the front unit's, but for a group order, which only the kinds that name the front unit read.
/// A one-unit kind is no group order: BWAPI's optimizer gives it on its own.
pub fn order_facts(command: &UnitCommand, front: &UnitFacts) -> UnitFacts {
    let group = command.as_group && !check::single_actor(command.kind);
    if !group || reads_front_unit(command.kind) {
        *front
    } else {
        UnitFacts { unit_type: 0, x: 0, y: 0, status: 0 }
    }
}

/// Only an unload names its passenger in the packet, so only it can leave the selection as it is; the other kinds ignore the flag.
pub fn keeps_selection(command: &UnitCommand) -> bool {
    command.keep_selection && command.kind == command_kind::UNLOAD
}

pub fn takes_text(kind: u32) -> bool {
    use game_command_kind::*;
    matches!(kind, PRINT_TEXT | SEND_TEXT | SET_MAP)
}

fn is_merge(tech: u32) -> bool {
    matches!(tech, tech::ARCHON_WARP | tech::DARK_ARCHON_MELD)
}
