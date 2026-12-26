//! The player's mouse, key, focus and IME messages, offered to the input callbacks before the game handles them.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Input::Ime::{ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, GCS_COMPSTR, GCS_RESULTSTR};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, WM_CHAR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDBLCLK,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use bwrapi_protocol::input::{input_button, input_kind, modifier, pack, InputEvent};

use crate::callback::{self, Registry};
use crate::{hook, mouse};

/// Returns nonzero to keep the event from the game.
pub type InputCallback = extern "C" fn(*const InputEvent, *mut c_void) -> i32;

/// Comes only to a window that asked for it with `TrackMouseEvent`, once per request.
const WM_MOUSELEAVE: u32 = 0x2a3;

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

static INPUT: Registry<InputCallback> = Registry::new(&INSIDE);
/// A `WM_MOUSELEAVE` was asked for and has not come yet.
static TRACKING: AtomicBool = AtomicBool::new(false);

pub(crate) fn set(owner: usize, callback: Option<InputCallback>, user: *mut c_void) {
    INPUT.set(owner, callback, user);
}

/// The text of the event offered on this thread: the string of an IME event, empty for another; `None` outside an input
/// callback.
pub(crate) fn text() -> Option<String> {
    INSIDE.get().then(|| TEXT.with_borrow(Clone::clone))
}

/// A message with a point in its `lparam`.
fn has_point(message: u32) -> bool {
    (WM_MOUSEMOVE..=WM_MOUSEHWHEEL).contains(&message)
}

/// The wheels' points are screen points.
fn screen_point(message: u32) -> bool {
    message == WM_MOUSEWHEEL || message == WM_MOUSEHWHEEL
}

fn point(lparam: LPARAM) -> (i32, i32) {
    (lparam as u16 as i16 as i32, (lparam >> 16) as u16 as i16 as i32)
}

fn high_word(wparam: WPARAM) -> i32 {
    (wparam >> 16) as u16 as i16 as i32
}

fn modifiers() -> u32 {
    let down = |key| (unsafe { GetKeyState(i32::from(key)) } as u16) & 0x8000 != 0;
    [(VK_SHIFT, modifier::SHIFT), (VK_CONTROL, modifier::CONTROL), (VK_MENU, modifier::ALT)]
        .into_iter()
        .filter(|(key, _)| down(*key))
        .fold(0, |held, (_, bit)| held | bit)
}

/// What a mouse point is measured against, in pixels: the window's client width and height, the game screen's height and
/// the size the game renders at, `None` before its first screen update.
#[derive(Clone, Copy)]
struct Area {
    client: (i64, i64),
    screen: i64,
    render: Option<(i32, i32)>,
}

const NO_AREA: Area = Area { client: (0, 0), screen: 0, render: None };

fn event(kind: u8, button: u8, modifiers: u32) -> InputEvent {
    InputEvent {
        size: std::mem::size_of::<InputEvent>() as u32,
        kind,
        button,
        modifiers,
        render_x: f32::NAN,
        render_y: f32::NAN,
        ..InputEvent::default()
    }
}

/// The event of a window message, or `None` for a message that is no player input or is `WM_IME_COMPOSITION` (see
/// [`composition_kinds`]). A mouse message's `lparam` holds a window client point.
fn decode(message: u32, wparam: WPARAM, lparam: LPARAM, area: Area, modifiers: u32) -> Option<InputEvent> {
    use input_button::{LEFT, MIDDLE, RIGHT, X1, X2};
    use input_kind::*;

    let xbutton = || if high_word(wparam) == 1 { X1 } else { X2 };
    let (kind, button) = match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => (KEY_DOWN, 0),
        WM_KEYUP | WM_SYSKEYUP => (KEY_UP, 0),
        WM_CHAR | WM_SYSCHAR => (CHAR, 0),
        WM_MOUSEMOVE => (MOUSE_MOVE, 0),
        WM_LBUTTONDOWN => (MOUSE_DOWN, LEFT),
        WM_RBUTTONDOWN => (MOUSE_DOWN, RIGHT),
        WM_MBUTTONDOWN => (MOUSE_DOWN, MIDDLE),
        WM_XBUTTONDOWN => (MOUSE_DOWN, xbutton()),
        WM_LBUTTONUP => (MOUSE_UP, LEFT),
        WM_RBUTTONUP => (MOUSE_UP, RIGHT),
        WM_MBUTTONUP => (MOUSE_UP, MIDDLE),
        WM_XBUTTONUP => (MOUSE_UP, xbutton()),
        WM_LBUTTONDBLCLK => (MOUSE_DOUBLE, LEFT),
        WM_RBUTTONDBLCLK => (MOUSE_DOUBLE, RIGHT),
        WM_MBUTTONDBLCLK => (MOUSE_DOUBLE, MIDDLE),
        WM_XBUTTONDBLCLK => (MOUSE_DOUBLE, xbutton()),
        WM_MOUSEWHEEL => (MOUSE_WHEEL, 0),
        WM_MOUSEHWHEEL => (MOUSE_HWHEEL, 0),
        WM_MOUSELEAVE => (MOUSE_LEAVE, 0),
        WM_SETFOCUS => (FOCUS_GAINED, 0),
        WM_KILLFOCUS => (FOCUS_LOST, 0),
        WM_IME_STARTCOMPOSITION => (IME_START, 0),
        WM_IME_ENDCOMPOSITION => (IME_END, 0),
        _ => return None,
    };
    let mut event = event(kind, button, modifiers);
    if has_point(message) {
        let (width, height) = area.client;
        if width <= 0 || height <= 0 {
            return None;
        }
        let (x, y) = point(lparam);
        event.x = mouse::game_pixel(i64::from(x), area.screen, height) as i32;
        event.y = mouse::game_pixel(i64::from(y), area.screen, height) as i32;
        if let Some((render_width, render_height)) = area.render {
            event.render_x = (f64::from(x) * f64::from(render_width) / width as f64) as f32;
            event.render_y = (f64::from(y) * f64::from(render_height) / height as f64) as f32;
        }
        if screen_point(message) {
            event.wheel = high_word(wparam);
        }
    } else if matches!(kind, KEY_DOWN | KEY_UP | CHAR) {
        event.key = wparam as u32;
        event.repeat = u8::from(kind == KEY_DOWN && ((lparam as u32) >> 30) & 1 == 1);
    }
    Some(event)
}

/// The events of a `WM_IME_COMPOSITION` whose `lparam` holds `flags`, each with the string it reads: the committed string
/// first when the message carries one, then the string being composed when it carries one or carries nothing (a
/// composition emptied by a backspace).
fn composition_kinds(flags: u32) -> impl Iterator<Item = (u8, u32)> {
    let committed = flags & GCS_RESULTSTR != 0;
    let composing = flags & GCS_COMPSTR != 0 || !committed;
    [(committed, (input_kind::IME_RESULT, GCS_RESULTSTR)), (composing, (input_kind::IME_UPDATE, GCS_COMPSTR))]
        .into_iter()
        .filter_map(|(carried, kind)| carried.then_some(kind))
}

/// The system tells the window of these whatever the window's procedure returns, so no callback keeps them from the game.
fn can_keep(kind: u8) -> bool {
    !matches!(kind, input_kind::MOUSE_LEAVE | input_kind::FOCUS_GAINED | input_kind::FOCUS_LOST)
}

/// Offers `event` with its `text` to the callbacks; true when one kept it. Every callback sees an event none can keep.
fn offer(event: &InputEvent, text: String) -> bool {
    let keep = can_keep(event.kind);
    TEXT.set(text);
    let kept = INPUT.invoke(|callback, user| callback(event, user) != 0 && keep);
    TEXT.take();
    kept
}

/// The string `which` (`GCS_COMPSTR` or `GCS_RESULTSTR`) of the window's input context.
unsafe fn composition_string(window: HWND, which: u32) -> String {
    let context = ImmGetContext(window);
    if context == 0 {
        return String::new();
    }
    let bytes = ImmGetCompositionStringW(context, which, std::ptr::null_mut(), 0).max(0) as usize;
    let mut units = vec![0u16; bytes / 2];
    let written = ImmGetCompositionStringW(context, which, units.as_mut_ptr().cast(), (units.len() * 2) as u32).max(0) as usize;
    units.truncate(written / 2);
    ImmReleaseContext(window, context);
    String::from_utf16_lossy(&units)
}

unsafe fn track_leave(window: HWND) {
    if TRACKING.swap(true, Relaxed) {
        return;
    }
    let mut request =
        TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
    if TrackMouseEvent(&mut request) == 0 {
        TRACKING.store(false, Relaxed);
    }
}

/// Offers a message of the game window to the input callbacks; true when one kept it from the game.
///
/// # Safety
/// Called from the game window's procedure with the game's `window`.
pub(crate) unsafe fn take(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if message == WM_MOUSELEAVE {
        TRACKING.store(false, Relaxed);
    }
    if INPUT.is_empty() || callback::running() || INSIDE.get() {
        return false;
    }
    let Some((_, layout)) = hook::game_state() else { return false };
    if message == WM_IME_COMPOSITION {
        let held = modifiers();
        return composition_kinds(lparam as u32)
            .fold(false, |kept, (kind, which)| offer(&event(kind, 0, held), composition_string(window, which)) | kept);
    }
    let (mut area, mut lparam) = (NO_AREA, lparam);
    if has_point(message) {
        if message == WM_MOUSEMOVE {
            track_leave(window);
        }
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetClientRect(window, &mut client) == 0 {
            return false;
        }
        let render = crate::draw::render_input().map(|render| (render.width, render.height));
        area = Area { client: (i64::from(client.right), i64::from(client.bottom)), screen: i64::from(layout.render.screen_height), render };
        if screen_point(message) {
            let (x, y) = point(lparam);
            let mut at = POINT { x, y };
            if ScreenToClient(window, &mut at) == 0 {
                return false;
            }
            lparam = pack(at.x, at.y);
        }
    }
    let Some(event) = decode(message, wparam, lparam, area, modifiers()) else {
        return false;
    };
    offer(&event, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use input_button::*;
    use input_kind::*;

    fn at(x: i32, y: i32) -> LPARAM {
        pack(x, y)
    }

    fn square(client: i64) -> Area {
        Area { client: (client * 4 / 3, client), screen: 480, render: None }
    }

    #[test]
    fn a_key_down_is_a_repeat_when_the_key_was_already_down() {
        let first = decode(WM_KEYDOWN, 0x41, 1 | 0x1e << 16, NO_AREA, 0).unwrap();
        assert_eq!((first.kind, first.key, first.repeat), (KEY_DOWN, 0x41, 0));
        let held = decode(WM_SYSKEYDOWN, 0x41, 2 | 0x1e << 16 | 1 << 30, NO_AREA, modifier::ALT).unwrap();
        assert_eq!((held.kind, held.repeat, held.modifiers), (KEY_DOWN, 1, modifier::ALT));
        let up = decode(WM_KEYUP, 0x41, 1 | 0x1e << 16 | 3 << 30, NO_AREA, 0).unwrap();
        assert_eq!((up.kind, up.key, up.repeat), (KEY_UP, 0x41, 0));
        assert!(up.render_x.is_nan() && up.render_y.is_nan());
    }

    #[test]
    fn a_character_carries_its_utf16_unit() {
        let event = decode(WM_CHAR, 0xd55c, 1, NO_AREA, 0).unwrap();
        assert_eq!((event.kind, event.key, event.button), (CHAR, 0xd55c, 0));
        assert_eq!(decode(WM_SYSCHAR, 0x61, 1, NO_AREA, 0).unwrap().kind, CHAR);
    }

    #[test]
    fn mouse_buttons_and_extra_buttons_are_told_apart() {
        let cases = [
            (WM_LBUTTONDOWN, 0, MOUSE_DOWN, LEFT),
            (WM_RBUTTONUP, 0, MOUSE_UP, RIGHT),
            (WM_MBUTTONDBLCLK, 0, MOUSE_DOUBLE, MIDDLE),
            (WM_XBUTTONDOWN, 1 << 16, MOUSE_DOWN, X1),
            (WM_XBUTTONUP, 2 << 16, MOUSE_UP, X2),
            (WM_XBUTTONDBLCLK, 2 << 16, MOUSE_DOUBLE, X2),
        ];
        for (message, wparam, kind, button) in cases {
            let event = decode(message, wparam, at(10, 10), square(480), 0).unwrap();
            assert_eq!((event.kind, event.button), (kind, button), "{message:#x}");
        }
        let moved = decode(WM_MOUSEMOVE, 0, at(10, 10), square(480), 0).unwrap();
        assert_eq!((moved.kind, moved.button), (MOUSE_MOVE, 0));
    }

    #[test]
    fn the_wheels_carry_their_movement_and_the_modifiers_pass_through() {
        let held = modifier::SHIFT | modifier::CONTROL;
        let away = decode(WM_MOUSEWHEEL, 120 << 16, at(5, 5), square(480), held).unwrap();
        assert_eq!((away.kind, away.wheel, away.modifiers), (MOUSE_WHEEL, 120, held));
        let toward = decode(WM_MOUSEWHEEL, ((-240i16) as u16 as usize) << 16, at(5, 5), square(480), 0).unwrap();
        assert_eq!(toward.wheel, -240);
        let right = decode(WM_MOUSEHWHEEL, 120 << 16, at(5, 5), square(480), 0).unwrap();
        assert_eq!((right.kind, right.wheel, right.x), (MOUSE_HWHEEL, 120, 5));
        let left = decode(WM_MOUSEHWHEEL, ((-120i16) as u16 as usize) << 16, at(5, 5), square(480), 0).unwrap();
        assert_eq!((left.kind, left.wheel), (MOUSE_HWHEEL, -120));
    }

    #[test]
    fn a_mouse_point_returns_the_game_pixel_it_was_made_from() {
        for client in [480, 720, 1080] {
            for (x, y) in [(0, 0), (1, 2), (319, 240), (640, 479)] {
                let window = |value: i32| mouse::window_pixel(value, 480, client) as i32;
                let event = decode(WM_LBUTTONDOWN, 0, at(window(x), window(y)), square(client), 0).unwrap();
                assert_eq!((event.x, event.y), (x, y), "{x},{y} at {client}");
            }
        }
        assert_eq!(decode(WM_LBUTTONDOWN, 0, at(1, 1), NO_AREA, 0), None);
    }

    #[test]
    fn a_mouse_point_is_scaled_to_the_render_size_on_each_axis() {
        let area = |render| Area { client: (1280, 960), screen: 480, render };
        let same = decode(WM_MOUSEMOVE, 0, at(641, 479), area(Some((1280, 960))), 0).unwrap();
        assert_eq!((same.x, same.y, same.render_x, same.render_y), (321, 240, 641.0, 479.0));
        let larger = decode(WM_LBUTTONDOWN, 0, at(640, 480), area(Some((2560, 1440))), 0).unwrap();
        assert_eq!((larger.x, larger.y, larger.render_x, larger.render_y), (320, 240, 1280.0, 720.0));
        let smaller = decode(WM_MOUSEMOVE, 0, at(3, 1), area(Some((640, 480))), 0).unwrap();
        assert_eq!((smaller.render_x, smaller.render_y), (1.5, 0.5));
        let unknown = decode(WM_MOUSEMOVE, 0, at(3, 1), area(None), 0).unwrap();
        assert!(unknown.render_x.is_nan() && unknown.render_y.is_nan() && (unknown.x, unknown.y) == (2, 1));
    }

    #[test]
    fn focus_leave_and_composition_bounds_carry_no_point_and_cannot_be_kept() {
        let cases = [
            (WM_SETFOCUS, FOCUS_GAINED, false),
            (WM_KILLFOCUS, FOCUS_LOST, false),
            (WM_MOUSELEAVE, MOUSE_LEAVE, false),
            (WM_IME_STARTCOMPOSITION, IME_START, true),
            (WM_IME_ENDCOMPOSITION, IME_END, true),
        ];
        for (message, kind, keepable) in cases {
            let event = decode(message, 0x1234, at(7, 7), NO_AREA, modifier::SHIFT).unwrap();
            assert_eq!((event.kind, event.key, event.x, event.y, event.modifiers), (kind, 0, 0, 0, modifier::SHIFT), "{message:#x}");
            assert!(event.render_x.is_nan() && event.render_y.is_nan());
            assert_eq!(can_keep(kind), keepable, "{message:#x}");
        }
        assert!(can_keep(MOUSE_MOVE) && can_keep(KEY_DOWN) && can_keep(IME_UPDATE) && can_keep(IME_RESULT));
        assert_eq!(decode(WM_IME_COMPOSITION, 0, GCS_COMPSTR as LPARAM, NO_AREA, 0), None);
    }

    #[test]
    fn a_composition_message_gives_the_committed_string_before_the_new_composition() {
        let kinds = |flags: u32| composition_kinds(flags).collect::<Vec<_>>();
        assert_eq!(kinds(GCS_COMPSTR), [(IME_UPDATE, GCS_COMPSTR)]);
        assert_eq!(kinds(GCS_RESULTSTR), [(IME_RESULT, GCS_RESULTSTR)]);
        assert_eq!(kinds(GCS_RESULTSTR | GCS_COMPSTR | 0x10), [(IME_RESULT, GCS_RESULTSTR), (IME_UPDATE, GCS_COMPSTR)]);
        assert_eq!(kinds(0), [(IME_UPDATE, GCS_COMPSTR)]);
    }

    #[test]
    fn other_messages_are_not_input() {
        for message in [0, 0x0f, 0x103, 0x107, 0x20f, 0x2a1] {
            assert_eq!(decode(message, 0, 0, square(480), 0), None, "{message:#x}");
        }
    }

    static SEEN: std::sync::Mutex<Vec<(usize, u8, Option<String>)>> = std::sync::Mutex::new(Vec::new());

    extern "C" fn keeping(event: *const InputEvent, user: *mut c_void) -> i32 {
        SEEN.lock().unwrap().push((user as usize, unsafe { (*event).kind }, text()));
        1
    }

    #[test]
    fn a_kept_event_stops_at_its_keeper_but_every_callback_sees_one_that_cannot_be_kept() {
        set(1, Some(keeping), 3 as *mut c_void);
        set(2, Some(keeping), 4 as *mut c_void);
        let offered = |event: InputEvent, text: &str| {
            SEEN.lock().unwrap().clear();
            let kept = offer(&event, text.to_owned());
            (kept, std::mem::take(&mut *SEEN.lock().unwrap()))
        };
        assert_eq!(offered(event(KEY_DOWN, 0, 0), ""), (true, vec![(3, KEY_DOWN, Some(String::new()))]));
        assert_eq!(offered(event(IME_UPDATE, 0, 0), "한"), (true, vec![(3, IME_UPDATE, Some("한".to_owned()))]));
        let lost = offered(event(FOCUS_LOST, 0, 0), "");
        assert_eq!(lost, (false, vec![(3, FOCUS_LOST, Some(String::new())), (4, FOCUS_LOST, Some(String::new()))]));
        assert_eq!(text(), None);
        set(1, None, std::ptr::null_mut());
        set(2, None, std::ptr::null_mut());
    }
}
