use super::{guarded, platform, require_self, BwrSession, BwrStatus};

export! {
    /// Registers `callback` with `user` on `session`, which must come from `bwr_open_self`: the frame hook calls it
    /// once per game frame on the game thread, and the game waits until it returns. Inside the callback the session may
    /// `bwr_acquire`, `bwr_release`, `bwr_submit` and `bwr_result_poll`; what `bwr_submit` queues there runs at the same
    /// frame boundary, right after the callback returns.
    ///
    /// Every session has its own callback and user value, and the callbacks of all sessions in the process (the BWAPI
    /// server's among them) run in the order they were first registered; a session's second registration replaces its
    /// own callback and keeps its place. `NULL` removes the session's callback, and closing the session does too. A
    /// change made inside a callback takes effect at once: a callback of the same pass that it removed or replaced is
    /// not run.
    ///
    /// Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook, so nothing would
    /// call it.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; the callback and `user`,
    /// when the callback is not NULL, stay valid until this session registers
    /// another callback, removes it or closes. A replacement or removal made from
    /// another thread returns once a call of the old callback in progress has
    /// returned, and the old callback is not called after it, so its `user` may
    /// be freed then; a thread the callback waits for must not make it, or both
    /// wait forever. One made inside a callback returns at once, and the old
    /// callback is not called after the call in progress returns.
    pub unsafe extern "C" fn bwr_frame_callback_set(
        session: *mut BwrSession,
        callback: Option<extern "C" fn(*mut std::ffi::c_void)>,
        user: *mut std::ffi::c_void,
    ) -> BwrStatus {
        guarded(session, |session| {
            if let Err(status) = require_self(session) {
                return status;
            }
            platform::frame_callback_set(session, callback, user)
        })
    }
}

export! {
    /// Registers `callback` with `user` on `session`, which must come from `bwr_open_self`: the frame hook calls it on
    /// the game thread on every pass that does not advance a game frame (a menu, a paused game, a game waiting for a
    /// player's turn, a finished replay, or a second pass at the same frame). The game waits until it returns. A
    /// callback of `bwr_frame_callback_set` does not run on these passes.
    ///
    /// In a menu it runs every 10 ms; in a paused match, a paused replay and a finished replay once per frame time of
    /// the game's speed (`BWR_CAP_EVERY_FRAME` tells how the game's loop reaches it).
    ///
    /// The rules are those of `bwr_frame_callback_set`: inside the callback the session may `bwr_acquire`,
    /// `bwr_release`, `bwr_submit` and `bwr_result_poll`, and what `bwr_submit` queues runs right after the callback
    /// returns; every session has its own callback and user value, they run in the order they were first registered,
    /// a second registration replaces the first and keeps its place, `NULL` removes it, and closing the session does
    /// too. Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; the callback and `user`
    /// follow the rules of `bwr_frame_callback_set`.
    pub unsafe extern "C" fn bwr_loop_callback_set(
        session: *mut BwrSession,
        callback: Option<extern "C" fn(*mut std::ffi::c_void)>,
        user: *mut std::ffi::c_void,
    ) -> BwrStatus {
        guarded(session, |session| {
            if let Err(status) = require_self(session) {
                return status;
            }
            platform::loop_callback_set(session, callback, user)
        })
    }
}

export! {
    /// Registers `callback` with `user` on `session`, which must come from `bwr_open_self`: the game calls it on the game
    /// thread once per screen update it draws, right before it draws the update's draw lists, so what the callback draws
    /// with `bwr_draw` shows in that same update. Screen updates come as often as the game presents its screen, also
    /// between game frames, in the menus and while the game is paused, and not while the game draws nothing (its window
    /// minimized). The game waits until the callback returns, so its time is the screen's. A callback that animates
    /// measures the time between two calls itself.
    ///
    /// Inside the callback the session may make any call but those that wait, which fail on the game thread (see
    /// below). `bwr_draw`, `bwr_image_set`, `bwr_image_share`, `bwr_text_size`, `bwr_ui_hide` and `bwr_filter_set` take
    /// effect in the update being drawn, the other calls of the screen from the next update on; `bwr_text_size` with
    /// `BWR_RESOLUTION_RENDER` measures at that update's render size. `bwr_acquire` reads the game as it stands, the
    /// last frame the game stepped, with a read of its own that no frame boundary shares, so it costs a whole read of
    /// the subscribed sources each time: keep the frame of the frame callback instead where it will do. `bwr_release`,
    /// `bwr_submit` (its commands run at the next frame boundary) and `bwr_result_poll` work as on the game thread
    /// elsewhere. `bwr_step`, `bwr_result_wait` and `bwr_render_wait` fail on the game thread; the callback must not
    /// wait for another thread either, as the screen does not update until it returns.
    ///
    /// A screen update the game draws while a frame, loop or render callback runs (a frame callback that presses a menu
    /// button runs the game's dialog loop, which draws) calls no render callback.
    ///
    /// The rules are those of `bwr_frame_callback_set`: every session has its own callback and user value, they run in
    /// the order they were first registered, a second registration replaces the first and keeps its place, `NULL`
    /// removes it, and closing the session does too. Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when
    /// this process runs no frame hook: the game cannot call a function of another process, so a session there waits
    /// for the screen updates with `bwr_render_wait` and draws after each.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; the callback and `user`
    /// follow the rules of `bwr_frame_callback_set`.
    pub unsafe extern "C" fn bwr_render_callback_set(
        session: *mut BwrSession,
        callback: Option<extern "C" fn(*mut std::ffi::c_void)>,
        user: *mut std::ffi::c_void,
    ) -> BwrStatus {
        guarded(session, |session| {
            if let Err(status) = require_self(session) {
                return status;
            }
            platform::render_callback_set(session, callback, user)
        })
    }
}
