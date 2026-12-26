//! The draw lists, hidden parts and filters the ABI hands the in-game DLL.

/// A shape of a draw list (`BwrShape` of the ABI); text size 0 small .. 3 huge.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawShape {
    pub kind: u8,
    pub coordinates: u8,
    pub solid: u8,
    pub text_size: u8,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub extra1: i32,
    pub extra2: i32,
    pub color: u32,
    pub data_offset: u32,
    pub data_len: u32,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub image: u32,
    pub source_x: i32,
    pub source_y: i32,
    pub source_width: i32,
    pub source_height: i32,
    pub slice: i32,
    pub rotation: f32,
    pub stroke: i32,
    pub radius: i32,
    pub feather: i32,
    pub color2: u32,
    pub angle: f32,
    pub dash: i32,
    pub gap: i32,
    pub arc_start: f32,
    pub arc_sweep: f32,
    pub font: u32,
    pub outline: i32,
    pub outline_color: u32,
    pub shadow_x: i32,
    pub shadow_y: i32,
    pub shadow_blur: i32,
    pub shadow_color: u32,
    pub wrap_width: i32,
    pub line_gap: i32,
    pub letter_gap: i32,
    pub align: u8,
    pub valign: u8,
    pub max_lines: u16,
    pub target: u8,
    pub target_box: u8,
    pub layer: u8,
    pub target_edge: u8,
    pub target_id: u64,
    pub target_x: f32,
    pub target_y: f32,
    pub span_x: f32,
    pub span_y: f32,
    pub target_name_offset: u32,
    pub target_name_len: u32,
    pub key: u32,
    pub duration: u16,
    pub delay: u16,
    pub ease: u8,
    pub enter_alpha: u8,
    pub enter_scale: i8,
    pub wave: u8,
    pub enter_x: i16,
    pub enter_y: i16,
    pub pulse_period: u16,
    pub pulse_phase: u16,
    pub pulse_count: u16,
    pub pulse_x: i16,
    pub pulse_y: i16,
    pub pulse_scale: i8,
    pub pulse_fade: u8,
    pub pulse_color: u32,
    pub spin: f32,
    pub backdrop_blur: u16,
    pub backdrop_darken: u8,
    pub backdrop_desaturate: u8,
}

/// How a shape's values move from where they were to where its list puts them.
pub mod ease {
    pub const LINEAR: u8 = 0;
    pub const IN: u8 = 1;
    pub const OUT: u8 = 2;
    pub const IN_OUT: u8 = 3;
    pub const SPRING: u8 = 4;
}

/// How a repeating shape goes from its rest to its far state and back within one period.
pub mod wave {
    pub const SINE: u8 = 0;
    pub const TRIANGLE: u8 = 1;
    pub const SQUARE: u8 = 2;
    pub const SAW: u8 = 3;
}

/// What a shape is placed on: its point (`target_x`, `target_y`) is that share of the target's rectangle, and its second
/// point lies (`span_x`, `span_y`) of the rectangle further.
pub mod target {
    pub const NONE: u8 = 0;
    pub const UNIT: u8 = 1;
    pub const PART: u8 = 2;
    pub const CONTROL: u8 = 3;
    pub const MINIMAP: u8 = 4;
    pub const SCREEN: u8 = 5;
}

/// The rectangle of a unit a shape is placed on.
pub mod target_box {
    pub const COLLISION: u8 = 0;
    pub const PICTURE: u8 = 1;
}

/// `target_edge` bits.
pub mod target_edge {
    pub const KEEP: u8 = 1;
    pub const TURN: u8 = 2;
}

/// Where among the game's own draw commands a shape is drawn.
pub mod layer {
    pub const CONSOLE: u8 = 0;
    pub const TERRAIN: u8 = 1;
    pub const SPRITES: u8 = 2;
    pub const WORLD: u8 = 3;
    pub const CURSOR: u8 = 4;
    pub const UNDER_UNIT: u8 = 5;
    pub const OVER_UNIT: u8 = 6;
}

/// `bwr_image_game` kinds: the game's own pictures, read from its data.
pub mod game_image {
    pub const COMMAND_ICON: u32 = 1;
    pub const WIREFRAME: u32 = 2;
    pub const GROUP_WIREFRAME: u32 = 3;
    pub const TRANSPORT_WIREFRAME: u32 = 4;
    pub const UNIT: u32 = 5;
}

pub mod align {
    pub const LEFT: u8 = 0;
    pub const CENTER: u8 = 1;
    pub const RIGHT: u8 = 2;
}

pub mod valign {
    pub const TOP: u8 = 0;
    pub const MIDDLE: u8 = 1;
    pub const BOTTOM: u8 = 2;
    pub const BASELINE: u8 = 3;
}

pub mod shape_kind {
    pub const TEXT: u8 = 1;
    pub const BOX: u8 = 2;
    pub const TRIANGLE: u8 = 3;
    pub const CIRCLE: u8 = 4;
    pub const ELLIPSE: u8 = 5;
    pub const DOT: u8 = 6;
    pub const LINE: u8 = 7;
    pub const IMAGE: u8 = 8;
    pub const SPRITE: u8 = 9;
    pub const CLIP: u8 = 10;
    pub const OPACITY: u8 = 11;
}

pub mod coordinates {
    pub const SCREEN: u8 = 1;
    pub const MAP: u8 = 2;
    pub const MOUSE: u8 = 3;
    pub const MAP_ANCHOR: u8 = 4;
}

/// What a list's Screen and Mouse pixels and its lengths are: the 480 rows of the game screen, drawn as BWAPI draws,
/// or the pixels the game renders the screen in, drawn by its renderer.
pub mod resolution {
    pub const GAME: u32 = 0;
    pub const RENDER: u32 = 1;
}

/// `bwr_image_set` and `bwr_image_share` flags.
pub mod image_flag {
    pub const PREMULTIPLIED: u32 = 1;
    pub const NEAREST: u32 = 2;
    pub const TINT: u32 = 4;
    pub const SD: u32 = 8;
}

/// `bwr_image_state` values.
pub mod image_state {
    pub const NONE: u32 = 0;
    pub const PENDING: u32 = 1;
    pub const READY: u32 = 2;
    pub const FAILED: u32 = 3;
}

pub const TEXT_COLORS: usize = 32;

/// `bwr_ui_hide` parts: the game's own world render and the game's own on-screen interface, each dropped from the draw
/// queue before the game draws it. The overlay and the cursor stay; a hidden world shows black behind the interface.
pub const HIDDEN_WORLD: u32 = 1;
pub const HIDDEN_HUD: u32 = 2;

pub mod filter_kind {
    pub const TINT: u32 = 1;
    pub const SCANLINE: u32 = 2;
    pub const VIGNETTE: u32 = 3;
}

pub const FILTER_PARAMS: usize = 4;
