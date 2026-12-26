//! Event numbers the game's input and dialog handlers take.

pub const MOUSE_PRESS: u32 = 0x0a;
pub const MOUSE_MOVE: u32 = 0x0b;
pub const MOUSE_RELEASE: u32 = 0x0e;
/// The button mask of a mouse event.
pub const MOUSE_BUTTON_LEFT: usize = 1;
pub const MOUSE_BUTTON_RIGHT: usize = 4;

pub const DIALOG_USER: u16 = 0x0e;
pub const DIALOG_ACTIVATE: usize = 0x02;
pub const DIALOG_SELECT: usize = 0x0b;
