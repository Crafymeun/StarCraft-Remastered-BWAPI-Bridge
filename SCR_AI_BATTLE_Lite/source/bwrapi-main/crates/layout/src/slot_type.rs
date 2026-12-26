//! The game's player types, which the player table and the lobby's rows hold for each slot.

pub const NONE: u8 = 0;
/// A computer the map fixes.
pub const MAP_COMPUTER: u8 = 1;
pub const HUMAN: u8 = 2;
/// Slot types 3 and 4 are the rescue types of a campaign map.
pub const RESCUE_PASSIVE: u8 = 3;
pub const COMPUTER: u8 = 5;
pub const OPEN: u8 = 6;
pub const NEUTRAL: u8 = 7;
pub const CLOSED: u8 = 8;
/// A player in an observer slot.
pub const OBSERVER: u8 = 9;
pub const PLAYER_LEFT: u8 = 10;
pub const COMPUTER_LEFT: u8 = 11;
pub const OBSERVER_OPEN: u8 = 0xc;
