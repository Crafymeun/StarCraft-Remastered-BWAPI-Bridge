//! Keyboard messages for the game window. A key or click is posted to the game thread as one message and handled there with
//! exactly the modifiers it names. The game reads a modifier from two places, set apart for the call and put back after it:
//! for its key commands from the thread's key state, which a key message does not change, and for a click from its own key
//! table in the input object, which it fills from the key messages it gets. A capture can keep a key message from the game,
//! so the messages sent follow that table as it is, not the keyboard.

use std::cell::RefCell;
use std::collections::VecDeque;

use bwrapi_memory::ProcessMemory;
use bwrapi_protocol::input::{
    character_messages, is_key_down, messages, Keyboard, ACTION_BITS, ALT_FLAG as ALT, CONTROL_FLAG as CONTROL, SHIFT_FLAG as SHIFT,
};
use bwrapi_protocol::window::scan_code;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, ToUnicode};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::hook;

/// Each modifier's flag and keys: the key the game reads and the keyboard's messages name first, then the left and right
/// keys. The Windows keys have no flag and no key of both sides.
const MODIFIER_KEYS: [(usize, &[u8]); 4] =
    [(SHIFT, &[0x10, 0xa0, 0xa1]), (CONTROL, &[0x11, 0xa2, 0xa3]), (ALT, &[0x12, 0xa4, 0xa5]), (0, &[0x5b, 0x5c])];

const KEY_STATE_DOWN: u8 = 0x80;

type KeyTable = [u8; 256];

/// A key whose change the game also gets as a key message; the keyboard names a side's shift, control or alt by the key of both sides.
fn messaged(key: u8) -> bool {
    !(0xa0..=0xa5).contains(&key)
}

/// The modifiers set for a key or click: all of them but the one `own` is a key of, which the key itself changes.
fn set_modifiers(own: u32) -> impl Iterator<Item = (usize, &'static [u8])> {
    MODIFIER_KEYS.into_iter().filter(move |(_, keys)| !keys.iter().any(|&key| u32::from(key) == own))
}

/// Sets a thread key state so that exactly the `named` modifiers are down: a named one that is up goes down, every key of one
/// not named comes up, the modifier of the key `own` stays. Returns the keys it changed, each with whether it went down.
fn exactly(state: &mut KeyTable, named: usize, own: u32) -> Vec<(u8, bool)> {
    let mut changed = Vec::new();
    for (flag, keys) in set_modifiers(own) {
        if named & flag != 0 {
            let key = &mut state[usize::from(keys[0])];
            if *key & KEY_STATE_DOWN == 0 {
                *key |= KEY_STATE_DOWN;
                changed.push((keys[0], true));
            }
            continue;
        }
        for &key in keys {
            if state[usize::from(key)] & KEY_STATE_DOWN != 0 {
                state[usize::from(key)] &= !KEY_STATE_DOWN;
                changed.push((key, false));
            }
        }
    }
    changed
}

fn undo(state: &mut KeyTable, changed: &[(u8, bool)]) {
    for &(key, down) in changed {
        let key = &mut state[usize::from(key)];
        *key = if down { *key & !KEY_STATE_DOWN } else { *key | KEY_STATE_DOWN };
    }
}

/// The key messages that make the game's key table hold exactly the `named` modifiers down: a key down for a named one the
/// table has up, a key up for one not named the table has down. Each is a key and whether it goes down.
fn table_messages(table: &KeyTable, named: usize, own: u32) -> Vec<(u8, bool)> {
    set_modifiers(own)
        .flat_map(|(flag, keys)| keys.iter().filter(|key| messaged(**key)).map(move |&key| (key, named & flag != 0)))
        .filter(|&(key, down)| (table[usize::from(key)] != 0) != down)
        .collect()
}

fn game_key_table() -> Option<KeyTable> {
    let (memory, layout) = hook::game_state()?;
    let object = crate::mouse::object_slot(memory, layout)?;
    let mut table = [0; 256];
    memory.read_into(object.checked_add(layout.mouse.keys)?, &mut table).ok()?;
    Some(table)
}

fn table_keyboard(table: &KeyTable) -> Keyboard {
    Keyboard::new(table[0x12] != 0, table[0x11] != 0)
}

unsafe fn send(window: HWND, changes: impl Iterator<Item = (u8, bool)>, keyboard: &mut Keyboard) {
    for (key, down) in changes {
        let key = u32::from(key);
        let (message, parameter) = keyboard.key(key, scan_code(key), down);
        hook::game_procedure(window, message, key as usize, parameter);
    }
}

/// What [`exact_modifiers`] changed: the thread key state's keys and the key messages it sent, each key with whether it went
/// down, and the keyboard the game's key messages show.
pub(crate) struct Modifiers {
    thread: Vec<(u8, bool)>,
    messages: Vec<(u8, bool)>,
    keyboard: Keyboard,
}

/// Makes the modifiers down exactly the `named` ones: in the thread's key state, which only real input changes and the game's
/// key commands read, and in the game's key table through key messages to the game's own procedure; the modifier of the key
/// `own` (0 for a click) is the key's to change. Returns what it changed for [`restore_modifiers`].
pub(crate) unsafe fn exact_modifiers(window: HWND, named: usize, own: u32) -> Modifiers {
    let mut state = [0u8; 256];
    let mut thread = Vec::new();
    if GetKeyboardState(state.as_mut_ptr()) != 0 {
        thread = exactly(&mut state, named, own);
        if !thread.is_empty() && SetKeyboardState(state.as_ptr()) == 0 {
            thread.clear();
        }
    }
    let (messages, mut keyboard) = match game_key_table() {
        Some(table) => (table_messages(&table, named, own), table_keyboard(&table)),
        None => (Vec::new(), Keyboard::new(named & ALT != 0, named & CONTROL != 0)),
    };
    send(window, messages.iter().copied(), &mut keyboard);
    Modifiers { thread, messages, keyboard }
}

/// Puts back what [`exact_modifiers`] changed, and only that: the thread key state's keys, and the opposite of each key
/// message in reverse order.
pub(crate) unsafe fn restore_modifiers(window: HWND, mut changed: Modifiers) {
    let mut state = [0u8; 256];
    if !changed.thread.is_empty() && GetKeyboardState(state.as_mut_ptr()) != 0 {
        undo(&mut state, &changed.thread);
        SetKeyboardState(state.as_ptr());
    }
    send(window, changed.messages.iter().rev().map(|&(key, down)| (key, !down)), &mut changed.keyboard);
}

/// The action of the message that ends a key: its key up and modifiers come after the messages its key down started. No
/// `BWR_KEY_*` action is 0.
const END: usize = 0;

/// A key or mouse action posted to the game window: its action and its key or point.
#[derive(Clone, Copy)]
pub(crate) enum Posted {
    Key(usize, isize),
    Mouse(usize, isize),
}

thread_local! {
    /// The modifiers of the key whose later messages wait in the queue, put back when its end comes.
    static ENDING: RefCell<Option<Modifiers>> = const { RefCell::new(None) };
    /// The actions posted while a key ends, in the order they came.
    static WAITING: RefCell<VecDeque<Posted>> = const { RefCell::new(VecDeque::new()) };
}

/// Runs the posted keys and mouse actions in the order they were posted. A key goes as the player's keyboard sends it,
/// with exactly the modifiers it names: its later messages (a key down's characters, then its key up) and the end that
/// puts its modifiers back are posted before its first message goes to the game's own procedure, as the keyboard's
/// messages wait in the queue, so a menu that the first one opens takes them in its own message loop. An action that
/// comes while a key ends waits until that end.
///
/// # Safety
/// Called on the game thread with the game's `window`; `key_message` is the posted key message.
pub(crate) unsafe fn run(window: HWND, key_message: u32, posted: Posted) {
    match posted {
        Posted::Key(END, _) => {
            if let Some(changed) = ENDING.take() {
                restore_modifiers(window, changed);
            }
        }
        _ => WAITING.with_borrow_mut(|waiting| waiting.push_back(posted)),
    }
    while ENDING.with_borrow(Option::is_none) {
        let Some(next) = WAITING.with_borrow_mut(VecDeque::pop_front) else { return };
        match next {
            Posted::Key(action, key) => begin(window, key_message, action, key as u32),
            Posted::Mouse(action, point) => {
                if let Some((memory, layout)) = hook::game_state() {
                    crate::mouse::run(memory, layout, window, action, point);
                }
            }
        }
    }
}

/// Delivers a key's first message; its later messages and end are posted ahead of it, or, when the queue takes none,
/// its modifiers are put back at once.
unsafe fn begin(window: HWND, key_message: u32, action: usize, key: u32) {
    let named = action >> ACTION_BITS;
    let scan = scan_code(key);
    let mut changed = exact_modifiers(window, named, key);
    let mut keys = messages(action as u32, key, scan, &mut changed.keyboard).into_iter();
    let Some((first, parameter)) = keys.next() else {
        restore_modifiers(window, changed);
        return;
    };
    let characters = if is_key_down(first) { characters(first, key, scan) } else { Vec::new() };
    let mut later = characters
        .into_iter()
        .map(|(character, unit)| (character, unit, parameter))
        .chain(keys.map(|(next, parameter)| (next, key as usize, parameter)));
    let posted =
        later.all(|(next, wparam, parameter)| PostMessageW(window, next, wparam, parameter) != 0) && PostMessageW(window, key_message, END, 0) != 0;
    if posted {
        ENDING.set(Some(changed));
        deliver(window, first, key as usize, parameter);
    } else {
        deliver(window, first, key as usize, parameter);
        restore_modifiers(window, changed);
    }
}

/// Offers the message to the input callbacks, then gives it to the game's own procedure, past every procedure another
/// program put on the window.
unsafe fn deliver(window: HWND, message: u32, wparam: usize, parameter: isize) {
    if !crate::input::take(window, message, wparam, parameter) {
        hook::game_procedure(window, message, wparam, parameter);
    }
}

/// The characters `TranslateMessage` makes of the key down `down`, made as it makes them: with `ToUnicode` from the thread's
/// key state, which holds the named modifiers. It leaves the keyboard's dead key as it was, so a dead key sent here does not
/// join the next key, and one the player pressed still joins the player's next key.
unsafe fn characters(down: u32, key: u32, scan: u32) -> Vec<(u32, usize)> {
    const KEEP_KEYBOARD_STATE: u32 = 4;
    let mut state = [0u8; 256];
    if GetKeyboardState(state.as_mut_ptr()) == 0 {
        return Vec::new();
    }
    let mut units = [0u16; 8];
    let count = ToUnicode(key, scan & 0xff, state.as_ptr(), units.as_mut_ptr(), units.len() as i32, KEEP_KEYBOARD_STATE);
    character_messages(down, count, &units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_named_modifiers_are_down_and_the_others_the_player_holds_are_up_until_restored() {
        let mut state = [0u8; 256];
        state[0x10] = 0x81;
        state[0xa1] = 0x80;
        state[0x12] = 0x80;
        state[0xa4] = 0x80;
        state[0x5c] = 0x80;
        state[0x14] = 0x01;
        state[0x41] = 0x80;
        let before = state;
        let changed = exactly(&mut state, SHIFT | CONTROL, 0x41);
        assert_eq!(changed, [(0x11, true), (0x12, false), (0xa4, false), (0x5c, false)]);
        assert_eq!((state[0x10], state[0xa1], state[0x11], state[0x12], state[0xa4], state[0x5c]), (0x81, 0x80, 0x80, 0, 0, 0));
        assert_eq!((state[0x14], state[0x41]), (0x01, 0x80));
        undo(&mut state, &changed);
        assert_eq!(state, before);
    }

    #[test]
    fn no_modifier_named_puts_every_held_one_up() {
        let mut state = [0u8; 256];
        state[0x11] = 0x80;
        state[0xa3] = 0x80;
        state[0x5b] = 0x80;
        assert_eq!(exactly(&mut state, 0, 0), [(0x11, false), (0xa3, false), (0x5b, false)]);
        assert!(state.iter().all(|key| key & KEY_STATE_DOWN == 0));
        assert!(exactly(&mut state, 0, 0).is_empty());
    }

    #[test]
    fn a_shift_the_game_never_saw_go_down_gets_no_key_up() {
        let table = [0u8; 256];
        assert!(table_messages(&table, 0, 0).is_empty());
        assert_eq!(table_messages(&table, SHIFT, 0), [(0x10, true)]);
    }

    #[test]
    fn the_messages_follow_the_game_key_table_not_the_keyboard() {
        let mut table = [0u8; 256];
        table[0x10] = 1;
        table[0x12] = 1;
        table[0x5b] = 1;
        table[0xa0] = 1;
        table[0x41] = 1;
        assert_eq!(table_messages(&table, SHIFT | CONTROL, 0), [(0x11, true), (0x12, false), (0x5b, false)]);
        assert_eq!(table_messages(&table, SHIFT | ALT, 0), [(0x5b, false)]);
    }

    #[test]
    fn a_modifier_key_sent_on_its_own_is_left_to_its_own_messages() {
        let mut table = [0u8; 256];
        table[0x10] = 1;
        table[0x11] = 1;
        assert_eq!(table_messages(&table, 0, 0x10), [(0x11, false)]);
        assert_eq!(table_messages(&table, 0, 0xa0), [(0x11, false)]);
        let mut state = [0u8; 256];
        state[0x10] = 0x80;
        state[0xa0] = 0x80;
        assert!(exactly(&mut state, 0, 0x10).is_empty());
        assert_eq!(exactly(&mut state, CONTROL, 0x10), [(0x11, true)]);
    }
}
