//! The values of the game's main state: which of its loops runs.

use crate::bwgame::quit_code;

pub const STARTUP: u32 = 0;
pub const LOADING: u32 = 1;
pub const RUN: u32 = 3;
pub const MENU: u32 = 4;
/// The exit codes of a match that ended in victory and in defeat, which the state holds for a moment on the way to the score screen.
pub const ENDED_VICTORY: u32 = quit_code::NETWORK_WON;
pub const ENDED_DEFEAT: u32 = quit_code::NETWORK;
