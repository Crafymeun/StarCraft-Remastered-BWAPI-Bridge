//! The input the ABI takes and hands out, and the key and mouse messages a session posts to the game window.

pub const KEY_MESSAGE: &str = "bwrapi_key";
pub const MOUSE_MESSAGE: &str = "bwrapi_mouse";
/// An action's modifiers start at this bit.
pub const ACTION_BITS: usize = 8;

const KEY_DOWN: u32 = 0x100;
const KEY_UP: u32 = 0x101;
const CHAR: u32 = 0x102;
const DEAD_CHAR: u32 = 0x103;
const SYSTEM_KEY_DOWN: u32 = 0x104;
const SYSTEM_KEY_UP: u32 = 0x105;
const SYSTEM_CHAR: u32 = 0x106;
const SYSTEM_DEAD_CHAR: u32 = 0x107;

const CONTROL_KEYS: [u32; 3] = [0x11, 0xa2, 0xa3];
const ALT_KEYS: [u32; 3] = [0x12, 0xa4, 0xa5];
const F10: u32 = 0x79;

pub const MODIFIERS: u32 = modifier::SHIFT | modifier::CONTROL | modifier::ALT;

/// The `BWR_KEY_*` actions without their modifiers.
pub mod key_action {
    pub const PRESS: u32 = 1;
    pub const DOWN: u32 = 2;
    pub const UP: u32 = 3;
    pub const TYPED: u32 = 4;
}

use key_action::{DOWN, PRESS, TYPED, UP};

/// The modifiers of an action above its `ACTION_BITS`.
pub const SHIFT_FLAG: usize = 1;
pub const CONTROL_FLAG: usize = 2;
pub const ALT_FLAG: usize = 4;

/// The `BWR_MOUSE_*` actions without their modifiers.
pub mod mouse_action {
    pub const MOVE: u32 = 1;
    pub const LEFT_DOWN: u32 = 2;
    pub const LEFT_UP: u32 = 3;
    pub const RIGHT_DOWN: u32 = 4;
    pub const RIGHT_UP: u32 = 5;
    pub const WHEEL_UP: u32 = 6;
    pub const WHEEL_DOWN: u32 = 7;
}
/// A player's input event (`BwrInput` of the ABI).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputEvent {
    pub size: u32,
    pub kind: u8,
    pub button: u8,
    pub repeat: u8,
    pub reserved: u8,
    pub modifiers: u32,
    pub key: u32,
    pub x: i32,
    pub y: i32,
    pub wheel: i32,
    pub render_x: f32,
    pub render_y: f32,
}

pub mod input_kind {
    pub const KEY_DOWN: u8 = 1;
    pub const KEY_UP: u8 = 2;
    pub const CHAR: u8 = 3;
    pub const MOUSE_MOVE: u8 = 4;
    pub const MOUSE_DOWN: u8 = 5;
    pub const MOUSE_UP: u8 = 6;
    pub const MOUSE_DOUBLE: u8 = 7;
    pub const MOUSE_WHEEL: u8 = 8;
    pub const MOUSE_HWHEEL: u8 = 9;
    pub const MOUSE_LEAVE: u8 = 10;
    pub const FOCUS_GAINED: u8 = 11;
    pub const FOCUS_LOST: u8 = 12;
    pub const IME_START: u8 = 13;
    pub const IME_UPDATE: u8 = 14;
    pub const IME_RESULT: u8 = 15;
    pub const IME_END: u8 = 16;
}

pub mod input_button {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const MIDDLE: u8 = 3;
    pub const X1: u8 = 4;
    pub const X2: u8 = 5;
}

pub mod modifier {
    use super::{ACTION_BITS, ALT_FLAG, CONTROL_FLAG, SHIFT_FLAG};

    pub const SHIFT: u32 = (SHIFT_FLAG << ACTION_BITS) as u32;
    pub const CONTROL: u32 = (CONTROL_FLAG << ACTION_BITS) as u32;
    pub const ALT: u32 = (ALT_FLAG << ACTION_BITS) as u32;
}

/// The message parameter of a key as the keyboard sends it: repeat count 1, the scan code with its extended flag, whether alt
/// is down, and for an up the previous and transition states. `scan` is `MapVirtualKey` with `MAPVK_VK_TO_VSC_EX`, which marks
/// an extended key with 0xe0.
pub fn parameter(scan: u32, up: bool, alt: bool) -> isize {
    const EXTENDED: isize = 1 << 24;
    const ALT_DOWN: isize = 1 << 29;
    const PREVIOUSLY_DOWN_AND_RELEASED: isize = 3 << 30;
    let extended = if scan >> 8 == 0xe0 { EXTENDED } else { 0 };
    let alt = if alt { ALT_DOWN } else { 0 };
    let down = 1 | ((scan & 0xff) as isize) << 16 | extended | alt;
    if up {
        down | PREVIOUSLY_DOWN_AND_RELEASED
    } else {
        down
    }
}

/// The keyboard as Windows reads it to make a key message: whether alt and control are down, and whether alt went down as a
/// system key with no key message after it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keyboard {
    pub alt: bool,
    pub control: bool,
    alt_alone: bool,
}

impl Keyboard {
    pub fn new(alt: bool, control: bool) -> Self {
        Self { alt, control, alt_alone: false }
    }

    /// The message of `key` going down or up as Windows makes it, as message and parameter, and the keyboard after it.
    /// Windows sets the key's own state first; a key is a system key when it is F10 or alt is down and control is not,
    /// and alt that comes up with no key message since it went down as a system key comes up as one too.
    pub fn key(&mut self, key: u32, scan: u32, down: bool) -> (u32, isize) {
        let alt_key = ALT_KEYS.contains(&key);
        if alt_key {
            self.alt = down;
        }
        if CONTROL_KEYS.contains(&key) {
            self.control = down;
        }
        let system = key == F10 || (self.alt && !self.control) || (alt_key && self.alt_alone);
        self.alt_alone = alt_key && down && system;
        let message = match (system, down) {
            (false, true) => KEY_DOWN,
            (false, false) => KEY_UP,
            (true, true) => SYSTEM_KEY_DOWN,
            (true, false) => SYSTEM_KEY_UP,
        };
        (message, parameter(scan, !down, self.alt))
    }

    /// The message of a typed character: a system character while alt is down and control is not.
    pub fn typed(&self) -> (u32, isize) {
        let message = if self.alt && !self.control { SYSTEM_CHAR } else { CHAR };
        (message, parameter(0, false, self.alt))
    }
}

pub fn is_key_down(message: u32) -> bool {
    matches!(message, KEY_DOWN | SYSTEM_KEY_DOWN)
}

/// The messages of a key `action` (a `BWR_KEY_*` value without its modifiers) on `keyboard` as message and parameter, to send
/// with the key as `wparam`.
pub fn messages(action: u32, key: u32, scan: u32, keyboard: &mut Keyboard) -> Vec<(u32, isize)> {
    match action & !MODIFIERS {
        PRESS => vec![keyboard.key(key, scan, true), keyboard.key(key, scan, false)],
        DOWN => vec![keyboard.key(key, scan, true)],
        UP => vec![keyboard.key(key, scan, false)],
        TYPED => vec![keyboard.typed()],
        _ => Vec::new(),
    }
}

/// The character messages `TranslateMessage` makes of the key down `down` from what `ToUnicode` returns for it: `count`
/// characters in `units`, or for a dead key -1 and the dead character; each with its UTF-16 code unit as `wparam`, sent
/// with the key down's parameter.
pub fn character_messages(down: u32, count: i32, units: &[u16]) -> Vec<(u32, usize)> {
    let system = down == SYSTEM_KEY_DOWN;
    match count {
        -1 => units.first().map(|&unit| (if system { SYSTEM_DEAD_CHAR } else { DEAD_CHAR }, usize::from(unit))).into_iter().collect(),
        count => units.iter().take(count.max(0) as usize).map(|&unit| (if system { SYSTEM_CHAR } else { CHAR }, usize::from(unit))).collect(),
    }
}

/// The message parameter for a point; coordinates beyond 16 bits are cut to its range.
pub fn pack(x: i32, y: i32) -> isize {
    let half = |value: i32| value.clamp(i16::MIN.into(), i16::MAX.into()) as i16 as u16 as isize;
    half(x) | half(y) << 16
}

pub fn unpack(parameter: isize) -> (i32, i32) {
    (parameter as u16 as i16 as i32, (parameter >> 16) as u16 as i16 as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_message_carries_the_scan_code_and_the_states_of_the_keyboard() {
        assert_eq!(parameter(0x1d, false, false), 0x001d_0001);
        assert_eq!(parameter(0x1d, true, false) as u32, 0xc01d_0001);
        assert_eq!(parameter(0xe04b, false, false), 0x014b_0001);
        assert_eq!(parameter(0xe04b, true, false) as u32, 0xc14b_0001);
        assert_eq!(parameter(0x22, false, true), 0x2022_0001);
    }

    fn keys(keyboard: &mut Keyboard, keys: &[(u32, bool)]) -> Vec<(u32, bool)> {
        keys.iter().map(|&(key, down)| keyboard.key(key, 0, down)).map(|(message, parameter)| (message, parameter & 1 << 29 != 0)).collect()
    }

    #[test]
    fn an_action_is_its_messages() {
        let (down, up) = (parameter(0x22, false, false), parameter(0x22, true, false));
        let messages = |action| messages(action, 0x47, 0x22, &mut Keyboard::default());
        assert_eq!(messages(1), [(KEY_DOWN, down), (KEY_UP, up)]);
        assert_eq!(messages(2), [(KEY_DOWN, down)]);
        assert_eq!(messages(3), [(KEY_UP, up)]);
        assert_eq!(messages(4), [(CHAR, 1)]);
        assert_eq!(messages(1 | MODIFIERS), messages(1));
        assert_eq!(messages(0), []);
    }

    #[test]
    fn alt_and_a_key_are_system_keys_and_alt_comes_up_plain_after_the_key() {
        let mut keyboard = Keyboard::default();
        let sequence = [(0x12, true), (0x47, true), (0x47, false), (0x12, false)];
        let expected = [(SYSTEM_KEY_DOWN, true), (SYSTEM_KEY_DOWN, true), (SYSTEM_KEY_UP, true), (KEY_UP, false)];
        assert_eq!(keys(&mut keyboard, &sequence), expected);
        assert_eq!(keyboard, Keyboard::default());
    }

    #[test]
    fn a_tap_of_alt_comes_up_as_a_system_key() {
        assert_eq!(keys(&mut Keyboard::default(), &[(0x12, true), (0x12, false)]), [(SYSTEM_KEY_DOWN, true), (SYSTEM_KEY_UP, false)]);
        assert_eq!(keys(&mut Keyboard::new(true, false), &[(0x12, false)]), [(KEY_UP, false)]);
    }

    #[test]
    fn each_message_reads_the_keyboard_the_messages_before_it_left() {
        let shift_then_alt = keys(&mut Keyboard::default(), &[(0x10, true), (0x12, true)]);
        assert_eq!(shift_then_alt, [(KEY_DOWN, false), (SYSTEM_KEY_DOWN, true)]);
        let alt_then_shift = keys(&mut Keyboard::default(), &[(0x12, true), (0x10, true)]);
        assert_eq!(alt_then_shift, [(SYSTEM_KEY_DOWN, true), (SYSTEM_KEY_DOWN, true)]);
        let control_and_alt = keys(&mut Keyboard::default(), &[(0x11, true), (0x12, true), (0x47, true), (0x11, false), (0x47, false)]);
        assert_eq!(control_and_alt, [(KEY_DOWN, false), (KEY_DOWN, true), (KEY_DOWN, true), (SYSTEM_KEY_UP, true), (SYSTEM_KEY_UP, true)]);
    }

    #[test]
    fn f10_is_a_system_key_with_any_modifier() {
        assert_eq!(keys(&mut Keyboard::default(), &[(F10, true), (F10, false)]), [(SYSTEM_KEY_DOWN, false), (SYSTEM_KEY_UP, false)]);
        assert_eq!(keys(&mut Keyboard::new(false, true), &[(F10, true)]), [(SYSTEM_KEY_DOWN, false)]);
    }

    #[test]
    fn a_typed_character_with_alt_is_a_system_character_with_alt_in_its_parameter() {
        assert_eq!(Keyboard::new(true, false).typed(), (SYSTEM_CHAR, 1 | 1 << 29));
        assert_eq!(Keyboard::new(true, true).typed(), (CHAR, 1 | 1 << 29));
        assert_eq!(Keyboard::default().typed(), (CHAR, 1));
    }

    #[test]
    fn translation_makes_a_system_character_of_a_system_key_and_none_of_f10() {
        assert_eq!(character_messages(SYSTEM_KEY_DOWN, 1, &[0x67]), [(SYSTEM_CHAR, 0x67)]);
        assert_eq!(character_messages(KEY_DOWN, 1, &[0x67]), [(CHAR, 0x67)]);
        assert!(character_messages(SYSTEM_KEY_DOWN, 0, &[0]).is_empty());
        assert_eq!(character_messages(KEY_DOWN, -1, &[0xb4, 0]), [(DEAD_CHAR, 0xb4)]);
    }

    #[test]
    fn points_keep_their_sign_and_are_cut_to_16_bits() {
        assert_eq!(unpack(pack(320, 240)), (320, 240));
        assert_eq!(unpack(pack(-5, 479)), (-5, 479));
        assert_eq!(unpack(pack(100_000, -100_000)), (32767, -32768));
    }
}
