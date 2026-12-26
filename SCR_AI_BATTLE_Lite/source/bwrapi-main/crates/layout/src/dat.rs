//! The load descriptors of each DAT file that hold a column; a descriptor is a destination pointer, an element width and a count.

use std::ops::Range;

pub const UNIT_DESCRIPTORS_BEFORE_BOXES: Range<usize> = 0..36;
/// Descriptors 36, 37, 38 (placement box, addon position, dimensions) hold 2, 2 and 4 values per unit type.
pub const UNIT_PLACEMENT_BOX_DESCRIPTOR: usize = 36;
pub const UNIT_ADDON_POSITION_DESCRIPTOR: usize = 37;
pub const UNIT_DIMENSIONS_DESCRIPTOR: usize = 38;
pub const UNIT_DESCRIPTORS_AFTER_BOXES: Range<usize> = 39..54;
pub const WEAPON_DESCRIPTORS: Range<usize> = 0..24;
pub const UPGRADE_DESCRIPTORS: Range<usize> = 0..12;
pub const TECH_DESCRIPTORS: Range<usize> = 0..11;
pub const FLINGY_DESCRIPTORS: Range<usize> = 0..7;
pub const SPRITE_DESCRIPTORS: Range<usize> = 0..6;
/// The images.dat animation-file pointer tables have no column.
pub const IMAGE_DESCRIPTORS: Range<usize> = 1..8;
pub const ORDER_DESCRIPTORS: Range<usize> = 0..19;

/// Descriptor 3 of units.dat, the unit a building turns into when infested, holds values for the buildings only: from the first building's row on.
pub const UNIT_INFESTATION_DESCRIPTOR: usize = 3;
/// Descriptors of sprites.dat that hold values only for the rows from `SPRITE_FIRST_SELECTABLE` on: the health bar and the selection circle's image and offset.
pub const SPRITE_SELECTABLE_DESCRIPTORS: [usize; 3] = [1, 4, 5];
pub const SPRITE_FIRST_SELECTABLE: usize = 130;
