//! The game's race numbers, as the player table and the lobby's rows hold them.

pub const ZERG: u8 = 0;
pub const TERRAN: u8 = 1;
pub const PROTOSS: u8 = 2;
pub const RANDOM: u8 = 6;
/// A slot whose race nothing has set, which the map lets a player choose.
pub const UNSET: u8 = 7;
