//! The bits and sentinels of a unit record's status, movement and research fields.

pub const CUNIT_STATUS_COMPLETED: u32 = 0x0000_0001;
pub const CUNIT_STATUS_IN_AIR: u32 = 0x0000_0004;
pub const CUNIT_STATUS_BURROWED: u32 = 0x0000_0010;
pub const CUNIT_STATUS_IN_BUILDING: u32 = 0x0000_0020;
pub const CUNIT_STATUS_IN_TRANSPORT: u32 = 0x0000_0040;
pub const CUNIT_STATUS_REQUIRES_DETECTION: u32 = 0x0000_0100;
pub const CUNIT_STATUS_CLOAKED: u32 = 0x0000_0200;
pub const CUNIT_STATUS_PROTOSS_UNPOWERED: u32 = 0x0000_0400;
pub const CUNIT_STATUS_CANNOT_RECEIVE_ORDERS: u32 = 0x0000_1000;
pub const CUNIT_STATUS_IS_GATHERING: u32 = 0x0080_0000;
pub const CUNIT_STATUS_INVINCIBLE: u32 = 0x0400_0000;
pub const CUNIT_STATUS_HALLUCINATION: u32 = 0x4000_0000;

pub const CUNIT_MOVEMENT_FLAG_ACCELERATING: u8 = 0x02;
pub const CUNIT_MOVEMENT_FLAG_BRAKING: u8 = 0x04;
pub const CUNIT_MOVEMENT_FLAG_MOVING: u8 = 0x10;
pub const CUNIT_MOVEMENT_STATE_MOVE_TO_LEGAL: u8 = 0x0d;

/// A unit that researches nothing holds this tech type, and one that upgrades nothing this upgrade type.
pub const CUNIT_TECH_TYPE_NONE: u8 = 44;
pub const CUNIT_UPGRADE_TYPE_NONE: u8 = 61;
pub const CUNIT_TECH_TYPE_MAX: u8 = 45;
pub const CUNIT_UPGRADE_TYPE_MAX: u8 = 60;
pub const CUNIT_BUILD_QUEUE_SLOTS: usize = 5;

/// The last-event color of a unit that was attacked.
pub const CUNIT_LAST_EVENT_COLOR_UNDER_ATTACK: u8 = 174;

/// A hatchery's larva timer counts down in steps of this many frames, which its order timer counts into.
pub const HATCHERY_LARVA_TIMER_FRAMES: u32 = 9;
