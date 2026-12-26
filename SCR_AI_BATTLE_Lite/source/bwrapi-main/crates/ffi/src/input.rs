use std::ffi::c_char;

use super::{guarded, invalid, platform, require_self, slice, write_prefix, write_text, BwrSession, BwrStatus, Extensible, DRAW_RESOLUTIONS};

export! {
    /// Registers `callback` with `user` on `session`, which must come from `bwr_open_self`, to receive the player's
    /// input: for every mouse, key, focus and IME message the game window gets, the game's window procedure calls it on
    /// the game thread with the event as a `BwrInput`, before the game handles the message. Mouse points are game screen
    /// pixels, as `bwr_mouse` takes them, and render pixels, as a `BWR_RESOLUTION_RENDER` draw list takes them.
    ///
    /// A callback that returns nonzero keeps the message from the game, and the callbacks of the sessions after it do
    /// not see the event; one that returns 0 lets it go on. `BWR_INPUT_FOCUS_GAINED`, `BWR_INPUT_FOCUS_LOST` and
    /// `BWR_INPUT_MOUSE_LEAVE` cannot be kept: the system tells the game of them whatever the callback returns, so every
    /// callback sees them and the return value is ignored.
    ///
    /// A character typed through an IME (Korean, Chinese, Japanese) comes as the system composes it:
    /// `BWR_INPUT_IME_START`, then a `BWR_INPUT_IME_UPDATE` with the string being composed each time it changes,
    /// a `BWR_INPUT_IME_RESULT` with the string the player committed, and `BWR_INPUT_IME_END`; `bwr_input_text` reads
    /// the string inside the call. One message can commit a string and start the next one: its `BWR_INPUT_IME_RESULT`
    /// comes first, then its `BWR_INPUT_IME_UPDATE`, and a callback that keeps either keeps the message. A kept
    /// `BWR_INPUT_IME_START` or `BWR_INPUT_IME_UPDATE` keeps the system's composition window and the game's own
    /// composition from showing it. The committed string comes once more as `BWR_INPUT_CHAR` events only when its
    /// message went on to the game: a text field that keeps the IME events takes the committed string from
    /// `BWR_INPUT_IME_RESULT`, and one that lets them go on takes it from `BWR_INPUT_CHAR`, so neither counts it twice.
    ///
    /// A message that arrives while a frame or loop callback runs (a callback that presses a menu button makes the game
    /// handle messages inside the call) goes to the game without a call. Every key sent with `bwr_key` and every event
    /// sent with `bwr_mouse` arrives here as the player's would, a key down's characters between its down and its up.
    ///
    /// Every session has its own callback and user value, they are called in the order they were first registered, a
    /// second registration replaces the first and keeps its place, `NULL` removes it, and closing the session does
    /// too. Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; the callback and `user`
    /// follow the rules of `bwr_frame_callback_set`, and the event is valid only
    /// during the call.
    pub unsafe extern "C" fn bwr_input_callback_set(
        session: *mut BwrSession,
        callback: Option<BwrInputCallback>,
        user: *mut std::ffi::c_void,
    ) -> BwrStatus {
        guarded(session, |session| {
            if let Err(status) = require_self(session) {
                return status;
            }
            platform::input_callback_set(session, callback, user)
        })
    }
}

export! {
    /// Writes the text of an input event to `buffer` and its length to `*out_length` (see Text in the overview): inside an
    /// input callback, of the event the callback was called with; elsewhere, of the last event `bwr_input_poll` handed out
    /// on the session with text. For `BWR_INPUT_IME_UPDATE` it is the string being composed (empty once the player erased
    /// it), for `BWR_INPUT_IME_RESULT` the string the player committed, and empty for every other event.
    ///
    /// Fails with `BWR_INVALID` outside a call of an input callback on this thread on a session that has never polled
    /// a queue, for a NULL `out_length` and for a NULL `buffer` with a `capacity` above 0.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `buffer` is valid for `capacity` bytes of writes and `out_length`
    /// for one write.
    pub unsafe extern "C" fn bwr_input_text(session: *mut BwrSession, buffer: *mut c_char, capacity: u32, out_length: *mut u32) -> BwrStatus {
        guarded(session, |session| {
            if out_length.is_null() || (buffer.is_null() && capacity != 0) {
                return invalid(session, "out_length must not be NULL, nor buffer with a capacity");
            }
            match platform::input_text(session) {
                Some(text) => {
                    write_text(&text, buffer, capacity, out_length);
                    BwrStatus::Ok
                }
                None => invalid(session, "bwr_input_text reads the event of an input callback or of bwr_input_poll: call it inside one, or after a poll"),
            }
        })
    }
}

export! {
    /// Takes the player's input into a queue of `session` that `bwr_input_poll` reads: for a `bwr_open` session of
    /// another process, which no input callback can reach, and for a `bwr_open_self` session that would rather read a
    /// queue. The events are `BwrInput` as the input callbacks get them.
    ///
    /// The session takes the mouse events inside the `rect_count` rectangles at `rects` (4 `int32_t` each: left, top,
    /// right and bottom, the right and bottom edges not inside) in the pixels of `resolution` (`BWR_RESOLUTION_*`: game
    /// screen pixels as `BwrInput.x`, or render pixels as `BwrInput.render_x`), the keyboard with `BWR_CAPTURE_FLAG_KEYBOARD`
    /// and the whole mouse with `BWR_CAPTURE_FLAG_MOUSE`. What it takes goes to its queue and not to the game. A mouse
    /// button or a key that went down in what it takes stays its own until it comes up, wherever the pointer goes and
    /// whatever the session takes then; one that went down to the game comes up in the game. With
    /// `BWR_CAPTURE_FLAG_WATCH` the events it does not take go to its queue too, and on to the game. Focus and leave events,
    /// which nothing keeps from the game, go to every queue that takes anything. The keyboard capture takes the system keys
    /// too (F10, alt, alt with F4), which the game's window then does not handle; only the keys Windows handles before the
    /// window (alt with tab, the Windows keys, control with alt and delete) cannot be kept from the game.
    ///
    /// While a capture keeps the pointer's moves, the game sees the pointer where it saw it last (its last move that reached
    /// the game, or the point of a `bwr_mouse` event): the game's own pointer stays there and the screen does not scroll at
    /// its edge. The next move that reaches the game shows it the pointer again. A tool that wants a pointer that moves
    /// meanwhile hides `BWR_PART_CURSOR` and draws its own at the events' points.
    ///
    /// The queues stand among the input callbacks of the game's sessions and in their order: a session's queue comes
    /// where the session first set a callback or a capture, and an event kept before it does not reach it. A call
    /// replaces the session's capture; no flags and no rectangles end it, and closing the session does too. The events
    /// queued before a change stay in the queue. The game window's messages that arrive while a frame or loop callback
    /// runs go to the game, as for the callbacks.
    ///
    /// Fails with `BWR_INVALID` when `flags` has a bit no `BWR_CAPTURE_FLAG_*` sets, `resolution` is not a
    /// `BWR_RESOLUTION_*` value or `rects` is NULL with a `rect_count` above 0; with `BWR_NO_DLL` when the game runs no
    /// in-game DLL; and with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `rects` is NULL or holds `rect_count * 4` values.
    pub unsafe extern "C" fn bwr_input_capture(
        session: *mut BwrSession,
        #[csharp = "BwrCaptureFlags flags"] flags: u32,
        #[csharp = "BwrDrawResolution resolution"] resolution: u32,
        rects: *const i32,
        rect_count: u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            let known = INPUT_CAPTURE_FLAGS.entries.iter().fold(0, |mask, (_, bit)| mask | bit);
            if flags & !known != 0 {
                return invalid(session, "flags has a bit no BWR_CAPTURE_FLAG_ sets");
            }
            if !DRAW_RESOLUTIONS.entries.iter().any(|(_, value)| *value == resolution) {
                return invalid(session, "resolution is not a BWR_RESOLUTION_* value");
            }
            if rects.is_null() && rect_count != 0 {
                return invalid(session, "rects is NULL with a rect_count above 0");
            }
            let values = slice(rects, rect_count as usize * 4);
            let rects = values.chunks_exact(4).map(|rect| [rect[0], rect[1], rect[2], rect[3]]).collect();
            platform::input_capture(session, bwrapi_protocol::overlay::Capture { flags, resolution, rects })
        })
    }
}

export! {
    /// Takes the events queued for `session` since its last poll (see `bwr_input_capture`), oldest first: writes up to
    /// `capacity` of them to `events`, each `input_size` bytes (the caller's `sizeof(BwrInput)`, see
    /// `bwr_abi_version`), their count to `*out_count` and to `*out_lost` the count of events lost before them. The
    /// queue holds the last 512 events, a fixed number because the game's window procedure that queues them never
    /// waits on a session or makes it room; the older ones are lost when the session does not poll in time, and a session
    /// that lost some (`*out_lost` above 0) takes the keys and buttons it holds down as up again. An event with
    /// text (`BWR_INPUT_IME_UPDATE`, `BWR_INPUT_IME_RESULT`) is the last of a call, so `bwr_input_text` right after reads
    /// its whole text. A session without a capture reads no events.
    ///
    /// Fails with `BWR_INVALID` when, with a `capacity` above 0, `events` is NULL or `input_size` is below the
    /// `BwrInput` of ABI 1.0, or when an out pointer is NULL, and as `bwr_input_capture` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `events` is NULL or valid for `capacity * input_size` bytes of
    /// writes; `out_count` and `out_lost` for one write each.
    pub unsafe extern "C" fn bwr_input_poll(
        session: *mut BwrSession,
        events: *mut BwrInput,
        input_size: u32,
        capacity: u32,
        out_count: *mut u32,
        out_lost: *mut u64,
    ) -> BwrStatus {
        guarded(session, |session| {
            if out_count.is_null() || out_lost.is_null() {
                return invalid(session, "out_count and out_lost must not be NULL");
            }
            *out_count = 0;
            *out_lost = 0;
            if events.is_null() && capacity != 0 {
                return invalid(session, "events is NULL with a capacity above 0");
            }
            if capacity != 0 && (input_size as usize) < <BwrInput as Extensible>::MIN_SIZE {
                return invalid(session, "input_size is below the BwrInput of ABI 1.0: set it to sizeof(BwrInput)");
            }
            let mut taken = vec![bwrapi_protocol::input::InputEvent::default(); capacity as usize];
            match platform::input_poll(session, &mut taken) {
                Ok((count, lost)) => {
                    for (index, event) in taken[..count].iter().enumerate() {
                        // `BwrInput` and `InputEvent` have one layout, checked beside `BwrInput`.
                        let mut event = std::mem::transmute::<bwrapi_protocol::input::InputEvent, BwrInput>(*event);
                        event.size = (input_size as usize).min(std::mem::size_of::<BwrInput>()) as u32;
                        write_prefix(events.cast::<u8>().add(index * input_size as usize), input_size as usize, &event);
                    }
                    *out_count = count as u32;
                    *out_lost = lost;
                    BwrStatus::Ok
                }
                Err(status) => status,
            }
        })
    }
}

constants! {
    /// `bwr_key` actions.
    /// - `PRESS`: A key press: the key goes down and comes up again.
    /// - `DOWN`: The key goes down.
    /// - `UP`: The key comes up.
    /// - `CHAR`: A typed character, the UTF-16 code unit `key`.
    /// - `SHIFT`: Or-ed into an action: shift is down for that event; with the in-game DLL, shift is up without it.
    /// - `CONTROL`: Or-ed into an action: control is down for that event, as for a control group (`BWR_KEY_PRESS | BWR_KEY_CONTROL` and a digit); with the in-game DLL, control is up without it.
    /// - `ALT`: Or-ed into an action: alt is down for that event; with the in-game DLL, alt is up without it.
    pub const KEY_ACTIONS: [(&str, u32); 7] = {
        use bwrapi_protocol::input::{key_action::*, modifier};
        [("PRESS", PRESS), ("DOWN", DOWN), ("UP", UP), ("CHAR", TYPED), ("SHIFT", modifier::SHIFT), ("CONTROL", modifier::CONTROL), ("ALT", modifier::ALT)]
    };
}

export! {
    /// Sends a keyboard message to the window of the game of `session`, as the player's keyboard would: `key` is a Windows
    /// virtual-key code (the UTF-16 code unit for `BWR_KEY_CHAR`) and `action` a `BWR_KEY_*` value. The game takes its menu
    /// and match keys this way, for example `S`, `E`, `O` and `U` in its main menu. The key does not go through the IME.
    /// Without a modifier it works from any process on any game, with or without the in-game DLL, and returns once the
    /// message is posted; what the game does with it shows later. The call only posts a message, so any thread may make it,
    /// the game thread among them. The mouse is `bwr_mouse`.
    ///
    /// Without the in-game DLL the call posts the key messages as Windows makes them with no modifier down (F10 as a system
    /// key, `WM_SYSKEYDOWN` and `WM_SYSKEYUP`), the game's message loop makes a key down's characters, and the modifiers
    /// the player holds count for the key.
    ///
    /// With the in-game DLL the key runs on the game's thread, through the input callbacks and the captures of
    /// `bwr_input_capture` as the player's keyboard would send it, and the game sees exactly the modifiers `action` names.
    /// The key's first message and the messages that set and restore the modifiers go to the game's own window procedure,
    /// past the procedures other programs put on the game's window.
    /// Its messages are those Windows makes with those modifiers: F10 and a key with alt down and control up are system
    /// keys (`WM_SYSKEYDOWN`, `WM_SYSKEYUP`, and `WM_SYSCHAR` for `BWR_KEY_CHAR`), and alt pressed alone comes up as one
    /// too. A key down makes its characters as the game makes the player's, from the named modifiers (`WM_SYSCHAR` for a
    /// system key); the buttons of the game's menus take their keys from them. The key down goes to the game first, and its
    /// characters, its key up and the modifiers' restore follow it in the game's message queue in that order, so a menu the
    /// key opens takes them in its own message loop as it takes the player's. A dead key makes its dead character but does
    /// not join the next key, and a dead key the player pressed still joins the player's next key. The keys that change a
    /// key (control with a digit assigns a control group, shift, alt) are or-ed into `action` as `BWR_KEY_SHIFT`,
    /// `BWR_KEY_CONTROL` and `BWR_KEY_ALT`: the game gets a named modifier down before that key and up after it, and a
    /// modifier the player holds that the call does not name (shift, control, alt or a Windows key, of either side) up
    /// before it and down again after. The player's own keyboard is not touched. A modifier needs the in-game DLL. The game
    /// reads a modifier for its keys from the key state of its thread, which only real input and this call change, so a
    /// modifier sent as a `BWR_KEY_DOWN` and a `BWR_KEY_UP` of its own around a key is not held for that key. A modifier
    /// key sent itself is the key, not a modifier: it goes down or up as its own messages say and stays so.
    ///
    /// Fails with `BWR_INVALID` for an unknown action, with `BWR_NO_DLL` when a modifier is or-ed in and the game runs
    /// no in-game DLL, with `BWR_FAILED` when the game has no window (yet) and with `BWR_GONE` when it exited.
    ///
    /// A game that runs a BWAPI server may drop the orders this call makes: see Keys, mouse and files in the overview.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_key(session: *mut BwrSession, key: u32, #[csharp = "BwrKeyAction action"] action: u32) -> BwrStatus {
        guarded(session, |session| {
            if !KEY_ACTIONS.entries.iter().any(|(_, value)| *value == action & !MODIFIER_KEYS) {
                return invalid(session, "action is not a BWR_KEY_ action");
            }
            platform::post_key(session, key, action)
        })
    }
}

constants! {
    /// `bwr_mouse` actions.
    /// - `MOVE`: The pointer moves to the point.
    /// - `LEFT_DOWN`: The left button goes down at the point.
    /// - `LEFT_UP`: The left button comes up at the point.
    /// - `RIGHT_DOWN`: The right button goes down at the point.
    /// - `RIGHT_UP`: The right button comes up at the point.
    /// - `WHEEL_UP`: The wheel turns one notch away from the player at the point.
    /// - `WHEEL_DOWN`: The wheel turns one notch toward the player at the point.
    /// - `SHIFT`: Or-ed into an action: shift is down for that event, and up without it. A click adds the unit to the selection, or takes it out when it is selected; a right click queues the order.
    /// - `CONTROL`: Or-ed into an action: control is down for that event, and up without it. A click selects the units of the clicked unit's type that are on the screen.
    /// - `ALT`: Or-ed into an action: alt is down for that event, and up without it. A click does what control does.
    pub const MOUSE_ACTIONS: [(&str, u32); 10] = {
        use bwrapi_protocol::input::{modifier, mouse_action::*};
        [
            ("MOVE", MOVE),
            ("LEFT_DOWN", LEFT_DOWN),
            ("LEFT_UP", LEFT_UP),
            ("RIGHT_DOWN", RIGHT_DOWN),
            ("RIGHT_UP", RIGHT_UP),
            ("WHEEL_UP", WHEEL_UP),
            ("WHEEL_DOWN", WHEEL_DOWN),
            ("SHIFT", modifier::SHIFT),
            ("CONTROL", modifier::CONTROL),
            ("ALT", modifier::ALT),
        ]
    };
}

pub(crate) use bwrapi_protocol::input::MODIFIERS as MODIFIER_KEYS;

export! {
    /// Puts a mouse event of the player at game screen pixel (`x`, `y`) into the game of `session`: `action` is a
    /// `BWR_MOUSE_*` value. The point is in the pixels `BwrViewport.mouse_x` and `mouse_y` count: the game screen is 480
    /// pixels tall and as wide as the window makes it (640 at 4:3; `BwrViewport.screen_width` and `screen_height`
    /// give both), and a point outside it is taken at its nearest
    /// edge. A click is a `BWR_MOUSE_LEFT_DOWN` and a `BWR_MOUSE_LEFT_UP` at one point, a selection box a down, moves
    /// and an up, and each call is one event in the order of the calls.
    ///
    /// The game takes the point from the call and not from the real pointer, so the player's mouse stays where it is
    /// and keeps working, the window needs no focus, and no capture is left behind. The game keeps the point (its
    /// pointer, the highlight under it, the shape of a building to place) until a move or click of the player's mouse
    /// reaches it; a `bwr_input_capture` that keeps the player's moves leaves it there. The game itself still moves the
    /// real pointer when a match starts.
    ///
    /// Each event goes the way of the player's mouse: the input callbacks and the captures of `bwr_input_capture` see it
    /// first, as the window message the mouse sends for it, and one that keeps it keeps it from the game.
    ///
    /// The keys that change a click (shift to add to a selection or queue an order, control or alt for the units of one
    /// type on the screen) are or-ed into `action` as `BWR_MOUSE_SHIFT`, `BWR_MOUSE_CONTROL` and `BWR_MOUSE_ALT`, and the
    /// game sees exactly the modifiers `action` names: a named key goes down before that event and up after it, and a
    /// modifier the player holds that the call does not name (shift, control, alt or a Windows key, of either side) up
    /// before it and down again after. The player's own keyboard is not touched.
    ///
    /// Needs the in-game DLL and runs on the game thread at its next message, so a call returns once the message is
    /// posted; what the game does with it shows later. Any thread may make the call, the game thread among them. Without
    /// the DLL nothing reaches the game: it reads the pointer from the mouse device, not from window messages, so only a
    /// call of its own mouse-event code inside its process places a point.
    ///
    /// Fails with `BWR_INVALID` for an unknown action, with `BWR_NO_DLL` when the game runs no in-game DLL, with
    /// `BWR_FAILED` when the game has no window (yet) and with `BWR_GONE` when it exited.
    ///
    /// A game that runs a BWAPI server may drop the orders this call makes: see Keys, mouse and files in the overview.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_mouse(session: *mut BwrSession, x: i32, y: i32, #[csharp = "BwrMouseAction action"] action: u32) -> BwrStatus {
        guarded(session, |session| {
            if !MOUSE_ACTIONS.entries.iter().any(|(_, value)| *value == action & !MODIFIER_KEYS) {
                return invalid(session, "action is not a BWR_MOUSE_ action");
            }
            platform::post_mouse(session, x, y, action)
        })
    }
}

constants! {
    /// `BwrInput.kind` values. A later DLL may pass a kind not in this table: a callback gives the game the events of
    /// a kind it does not know by returning 0.
    /// - `KEY_DOWN`: A key went down; `key` is its virtual-key code.
    /// - `KEY_UP`: A key came up; `key` is its virtual-key code.
    /// - `CHAR`: A typed character; `key` is its UTF-16 code unit.
    /// - `MOUSE_MOVE`: The pointer moved to (`x`, `y`).
    /// - `MOUSE_DOWN`: The mouse button `button` went down at (`x`, `y`).
    /// - `MOUSE_UP`: The mouse button `button` came up at (`x`, `y`).
    /// - `MOUSE_DOUBLE`: The mouse button `button` went down a second time in a double click, at (`x`, `y`).
    /// - `MOUSE_WHEEL`: The wheel moved by `wheel` with the pointer at (`x`, `y`).
    /// - `MOUSE_HWHEEL`: The sideways wheel moved by `wheel`, positive to the right, with the pointer at (`x`, `y`).
    /// - `MOUSE_LEAVE`: The pointer left the game window. It cannot be kept from the game.
    /// - `FOCUS_GAINED`: The game window got the keyboard focus. It cannot be kept from the game.
    /// - `FOCUS_LOST`: The game window lost the keyboard focus; the keys held then come up without a `KEY_UP`. It cannot be
    ///   kept from the game.
    /// - `IME_START`: The IME began composing a string.
    /// - `IME_UPDATE`: The string being composed changed; `bwr_input_text` reads it.
    /// - `IME_RESULT`: The player committed a string; `bwr_input_text` reads it.
    /// - `IME_END`: The IME ended composing.
    pub const INPUT_KINDS: [(&str, u8); 16] = {
        use bwrapi_protocol::input::input_kind::*;
        [
            ("KEY_DOWN", KEY_DOWN),
            ("KEY_UP", KEY_UP),
            ("CHAR", CHAR),
            ("MOUSE_MOVE", MOUSE_MOVE),
            ("MOUSE_DOWN", MOUSE_DOWN),
            ("MOUSE_UP", MOUSE_UP),
            ("MOUSE_DOUBLE", MOUSE_DOUBLE),
            ("MOUSE_WHEEL", MOUSE_WHEEL),
            ("MOUSE_HWHEEL", MOUSE_HWHEEL),
            ("MOUSE_LEAVE", MOUSE_LEAVE),
            ("FOCUS_GAINED", FOCUS_GAINED),
            ("FOCUS_LOST", FOCUS_LOST),
            ("IME_START", IME_START),
            ("IME_UPDATE", IME_UPDATE),
            ("IME_RESULT", IME_RESULT),
            ("IME_END", IME_END),
        ]
    };
}
constants! {
    /// `BwrInput.button` values.
    /// - `LEFT`: The left button.
    /// - `RIGHT`: The right button.
    /// - `MIDDLE`: The middle button.
    /// - `X1`: The first extra button.
    /// - `X2`: The second extra button.
    pub const INPUT_BUTTONS: [(&str, u8); 5] = {
        use bwrapi_protocol::input::input_button::*;
        [("LEFT", LEFT), ("RIGHT", RIGHT), ("MIDDLE", MIDDLE), ("X1", X1), ("X2", X2)]
    };
}

abi_struct! {
    /// One input event of the player, as `bwr_input_callback_set` passes it. Its `kind` may be one the program's header
    /// does not list, from a newer DLL: a callback returns 0 for a kind it does not know.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct BwrInput {
        /// The bytes of the event `bwrapi.dll` wrote: its own `sizeof(BwrInput)` (see `bwr_abi_version`).
        pub size: u32,
        /// `BWR_INPUT_*`, or a kind a later DLL adds: ignore a kind you do not know and return 0 for it.
        #[csharp = "BwrInputKind"]
        pub kind: u8,
        /// `BWR_BUTTON_*`; 0 for an event without a button.
        #[csharp = "BwrButton"]
        pub button: u8,
        /// 1 for a key down the keyboard repeats while the key is held.
        pub repeat: u8,
        /// Always 0.
        pub reserved: u8,
        /// The `BWR_KEY_SHIFT`, `BWR_KEY_CONTROL` and `BWR_KEY_ALT` bits held when the message came, as `bwr_key` takes them.
        pub modifiers: u32,
        /// Key events: the virtual-key code. `BWR_INPUT_CHAR`: the UTF-16 code unit.
        pub key: u32,
        /// Mouse events: the point's x in game screen pixels, as `bwr_mouse` takes them.
        pub x: i32,
        /// Mouse events: the point's y in game screen pixels.
        pub y: i32,
        /// `BWR_INPUT_MOUSE_WHEEL`: the wheel movement, 120 for a notch, positive away from the player.
        /// `BWR_INPUT_MOUSE_HWHEEL`: the sideways movement, positive to the right.
        pub wheel: i32,
        /// Mouse events: the point's x in the pixels the game renders at (`Viewport.render_width`), as a
        /// `BWR_RESOLUTION_RENDER` draw list takes them, with a fraction where the window's client size and the render
        /// size differ. NaN for an event without a point and before the game's first screen update.
        pub render_x: f32,
        /// Mouse events: the point's y in render pixels (`Viewport.render_height`); NaN as `render_x` is.
        pub render_y: f32,
    }
}

typedef! {
    /// Called with the player's input event and the `user` value of `bwr_input_callback_set`; returns nonzero to keep the event from the game.
    pub type BwrInputCallback = extern "C" fn(*const BwrInput, *mut std::ffi::c_void) -> i32;
}

constants! {
    /// `bwr_input_capture` flags, a bit each, OR them to give several.
    /// - `KEYBOARD`: Every key, character and IME event goes to the session's queue and not to the game, but the release of a key that went down to the game.
    /// - `MOUSE`: Every mouse event goes to the queue and not to the game, but the release of a button that went down to the game.
    /// - `WATCH`: The events the capture does not take go to the queue too, and on to the game.
    pub const INPUT_CAPTURE_FLAGS: [(&str, u32); 3] = {
        use bwrapi_protocol::overlay::capture::*;
        [("KEYBOARD", KEYBOARD), ("MOUSE", MOUSE), ("WATCH", WATCH)]
    };
}

extensible!(BwrInput, render_y);
