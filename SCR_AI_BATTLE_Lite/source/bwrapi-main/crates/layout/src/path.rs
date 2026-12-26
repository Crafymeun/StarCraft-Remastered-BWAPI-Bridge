//! A unit's path record, in the game's array of `PATH_COUNT` records of `PATH_RECORD_BYTES`.

pub const PATH_RECORD_BYTES: usize = 0x80;
pub const PATH_COUNT: usize = 0x400;
pub const PATH_START: usize = 0x00;
pub const PATH_NEXT: usize = 0x04;
pub const PATH_END: usize = 0x08;
pub const PATH_CREATED_FRAME: usize = 0x0c;
pub const PATH_POINT_COUNT: usize = 0x1e;
pub const PATH_CURRENT_POINT: usize = 0x1f;
pub const PATH_POINTS: usize = 0x20;
pub const PATH_POINTS_MAX: usize = (PATH_RECORD_BYTES - PATH_POINTS) / 4;
