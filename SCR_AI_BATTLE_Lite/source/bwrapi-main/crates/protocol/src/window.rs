//! The game's window and the messages a session posts to it.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC_EX};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, RegisterWindowMessageW};

const GAME_WINDOW_CLASS: &str = "OsWindow";

pub fn is_game_window(window: HWND) -> bool {
    // Room past the name, so that a longer class is not cut down to it.
    let mut class = [0u16; GAME_WINDOW_CLASS.len() + 2];
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    class[..length as usize].iter().copied().eq(GAME_WINDOW_CLASS.encode_utf16())
}

pub fn register_message(name: &str) -> u32 {
    unsafe { RegisterWindowMessageW(crate::names::wide(name).as_ptr()) }
}

/// The scan code of a virtual key with its extended flag, as the keyboard sends it.
pub fn scan_code(key: u32) -> u32 {
    unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_VSC_EX) }
}
