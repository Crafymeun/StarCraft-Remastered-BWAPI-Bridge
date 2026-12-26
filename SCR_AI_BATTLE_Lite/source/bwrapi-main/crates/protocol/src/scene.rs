//! The parts of the game's own screen a session hides or tints, a bit each, and the cursor's place as the in-game DLL
//! hands it to the ABI.

pub use crate::draw::{HIDDEN_HUD as HUD, HIDDEN_WORLD as WORLD};

pub const MINIMAP: u32 = 1 << 2;
pub const PORTRAIT: u32 = 1 << 3;
pub const UNIT_INFO: u32 = 1 << 4;
pub const COMMAND_CARD: u32 = 1 << 5;
pub const MENU_BUTTON: u32 = 1 << 6;
pub const RESOURCES: u32 = 1 << 7;
pub const SCOREBOARD: u32 = 1 << 8;
pub const CHAT_INPUT: u32 = 1 << 9;
pub const CONSOLE_FRAME: u32 = 1 << 10;
pub const CURSOR: u32 = 1 << 11;
pub const SHADOWS: u32 = 1 << 12;
pub const SELECTION_CIRCLES: u32 = 1 << 13;
pub const HEALTH_BARS: u32 = 1 << 14;
pub const TEXT: u32 = 1 << 15;
pub const MINIMAP_TERRAIN: u32 = 1 << 16;
pub const MINIMAP_UNITS: u32 = 1 << 17;
pub const MINIMAP_ALERTS: u32 = 1 << 18;
pub const MINIMAP_VIEW: u32 = 1 << 19;

/// What the minimap shows, a part each: the game draws them one over another inside the minimap.
pub const MINIMAP_CONTENT: u32 = MINIMAP_TERRAIN | MINIMAP_UNITS | MINIMAP_ALERTS | MINIMAP_VIEW;

/// The console dialogs, in the order of `SceneLayout::dialogs`.
pub const DIALOGS: [u32; 8] = [MINIMAP, PORTRAIT, UNIT_INFO, COMMAND_CARD, MENU_BUTTON, RESOURCES, SCOREBOARD, CHAT_INPUT];

pub const ALL: u32 = WORLD
    | HUD
    | MINIMAP
    | PORTRAIT
    | UNIT_INFO
    | COMMAND_CARD
    | MENU_BUTTON
    | RESOURCES
    | SCOREBOARD
    | CHAT_INPUT
    | CONSOLE_FRAME
    | CURSOR
    | SHADOWS
    | SELECTION_CIRCLES
    | HEALTH_BARS
    | TEXT
    | MINIMAP_CONTENT;

/// The console dialogs, OR-ed.
pub const CONSOLE_DIALOGS: u32 = MINIMAP | PORTRAIT | UNIT_INFO | COMMAND_CARD | MENU_BUTTON | RESOURCES | SCOREBOARD | CHAT_INPUT;

/// The parts shapes can be placed on (`target::PART`): the console dialogs and the cursor.
pub const PLACEABLE: u32 = CONSOLE_DIALOGS | CURSOR;

/// The parts a tint picks the game's draw commands by, what a command draws: a console dialog is a place, which a tint
/// names as its target, and a health bar takes its color from its texture alone.
pub const TINT_FILTER: u32 = ALL & !CONSOLE_DIALOGS & !HEALTH_BARS;

/// A rectangle of the last screen update in render pixels and, for the same corners, game screen pixels: the game
/// cursor's quad, or the rectangle of a target shapes are placed on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CursorPlace {
    pub render: [f32; 4],
    pub game: [f32; 4],
}
