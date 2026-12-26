/// One cell per build tile: visibility and exploration masks, ground flags, height and misc flags.
pub const ACTIVE_TILE_CELL_BYTES: usize = 4;
pub const ACTIVE_TILE_UNWALKABLE_BIT: u8 = 0x04;
pub const ACTIVE_TILE_HAS_CREEP_BIT: u8 = 0x40;
pub const ACTIVE_TILE_ALWAYS_UNBUILDABLE_BIT: u8 = 0x80;
pub const ACTIVE_TILE_GROUND_HEIGHT_MASK: u8 = 0x07;
pub const ACTIVE_TILE_TEMPORARY_CREEP_BIT: u8 = 0x40;
pub const ACTIVE_TILE_OCCUPIED_BIT: u8 = 0x08;
/// The cell byte that holds one exploration bit per player slot.
pub const ACTIVE_TILE_EXPLORED_BYTE: usize = 1;

/// Region pathing block: the tile grid is 256 wide with u16 entries.
pub const SAI_TILE_GRID_WIDTH: usize = 256;
pub const SAI_REGION_CAPACITY: usize = 5000;
/// A tile grid entry or neighbor list entry names a region by these bits.
pub const SAI_REGION_ID_MASK: u16 = 0x1fff;
/// A tile grid entry with any of these bits set names a split entry instead of a region.
pub const SAI_SPLIT_FLAGS: u16 = 0xe000;
/// The split entry index is the id bits plus these bits shifted right by one.
pub const SAI_SPLIT_INDEX_HIGH_MASK: u16 = 0xc000;
pub const SAI_REGION_PRIORITY_MASK: u8 = 0x7f;
/// Region access values: 0x1ffd cannot be walked to from the main land, 0x1ff9 is higher ground.
pub const SAI_REGION_UNREACHABLE_ACCESS: u16 = 0x1ffd;
pub const SAI_REGION_HIGHER_GROUND_ACCESS: u16 = 0x1ff9;

/// A tile id is a tile group and a variation; a group names a tile type record, which names a megatile.
pub const TILE_GROUP_MASK: u16 = 0x7ff;
pub const TILE_GROUP_SHIFT: u32 = 4;
pub const TILE_VARIATION_MASK: u16 = 0xf;
pub const MEGATILE_MINITILES: usize = 16;
pub const MINITILE_FLAGS_MEGATILE_BYTES: usize = MEGATILE_MINITILES * 2;
pub const MINITILE_WALKABLE_BIT: u16 = 1;

pub const TILE_PIXELS: usize = 32;
/// A region's center is a fixed point number with this many fraction bits.
pub const REGION_CENTER_FRACTION_BITS: u32 = 8;
/// The minitiles at the map's edge a bot never finds walkable: the last `WALK_BORDER_BOTTOM_ROWS` rows, and the `WALK_BORDER_COLUMNS` outer columns of the `WALK_BORDER_ROWS_ABOVE` rows above them.
pub const WALK_BORDER_BOTTOM_ROWS: usize = 4;
pub const WALK_BORDER_ROWS_ABOVE: usize = 4;
pub const WALK_BORDER_COLUMNS: usize = 20;
