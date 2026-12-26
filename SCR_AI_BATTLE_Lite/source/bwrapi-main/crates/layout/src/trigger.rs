//! A list of conditions or actions ends at the first entry of type 0.

pub const CONDITION_COUNT: usize = 16;
pub const CONDITION_BYTES: usize = 20;
pub const CONDITIONS_BYTES: usize = CONDITION_COUNT * CONDITION_BYTES;
pub const ACTION_COUNT: usize = 64;
pub const ACTION_BYTES: usize = 32;
pub const EXECUTION_FLAGS: usize = CONDITIONS_BYTES + ACTION_COUNT * ACTION_BYTES;
pub const CONDITION_TYPE: usize = 15;
pub const CONDITION_FLAGS: usize = 17;
pub const ACTION_SOURCE_GROUP: usize = 16;
pub const ACTION_EXTRA: usize = 20;
pub const ACTION_TYPE: usize = 26;
pub const ACTION_FLAGS: usize = 28;
pub const EXECUTE_FOR: usize = EXECUTION_FLAGS + 4;
pub const EXECUTE_FOR_BYTES: usize = 27;
pub const CURRENT_ACTION: usize = EXECUTE_FOR + EXECUTE_FOR_BYTES;
pub const TRIGGER_BYTES: usize = CURRENT_ACTION + 1;

pub const CONDITION_NEVER: u8 = 23;
pub const FLAG_DISABLED: u8 = 2;
pub const ACTION_CREATE_UNIT: u8 = 11;
pub const ACTION_CREATE_UNIT_WITH_PROPERTIES: u8 = 44;
pub const ACTION_GIVE_UNITS: u8 = 48;

/// The player groups an action names: a player 0..=7, or one of these.
pub mod group {
    pub const CURRENT_PLAYER: u32 = 13;
    pub const FOES: u32 = 14;
    pub const ALLIES: u32 = 15;
    pub const ALL_PLAYERS: u32 = 17;
    pub const FORCE_1: u32 = 18;
    pub const FORCE_4: u32 = 21;
    pub const NON_ALLIED_VICTORY_PLAYERS: u32 = 26;
}

/// The most triggers the per-player lists may hold in all.
pub const MAX_TRIGGERS: usize = 4096;
/// The u32 flag inside the block of `Layout::players.participation_mode`, which also holds a pointer.
pub const TRIGGER_MODE_FLAG_BYTES: usize = 4;

/// A list node is prev and next pointers, then the trigger record.
pub const fn node_bytes(pointer_bytes: usize) -> usize {
    2 * pointer_bytes + TRIGGER_BYTES
}
