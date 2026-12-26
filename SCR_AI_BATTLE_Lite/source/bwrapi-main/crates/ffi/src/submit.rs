use std::ffi::c_char;

use bwrapi_protocol::Lookup;

use super::{command, fail, guarded, invalid, platform, read_prefix, write_sized, write_text, BwrCommand, BwrResult, BwrSession, BwrStatus};

export! {
    /// Queues `count` commands and returns at once; the ids written to `out_ids` (one per command) name them in `bwr_result_poll`.
    ///
    /// `commands` is an array of `count` elements of `command_size` bytes each, the program's `sizeof(BwrCommand)` (see `bwr_abi_version`).
    ///
    /// Needs a game running the in-game DLL; a session opened before the game loaded it reaches it once it runs. A command is submitted against the session's last acquired frame: it runs only in that frame's match, and its units are the ids of that frame. A session whose last acquire found no match, or that acquired none, submits commands that run in the match running at the frame boundary that executes them. A command that reaches the frame boundary outside its match ends `BWR_RESULT_UNAVAILABLE`, except `BWR_COMMAND_SET_MAP`, which needs no match.
    ///
    /// Commands queue on the session's own lane of the game's command queue and run at its next frame boundary. Inside a frame callback that is this very boundary, and a command that finds the lane full (a lane holds a megabyte of queued records: thousands of commands, fewer when they name many units or carry long text; a command larger than half a lane gets a lane of its own) runs the queued ones first, so a callback may submit any number. From another thread a full lane is waited on for a moment, then the command ends `BWR_RESULT_UNAVAILABLE`; the game thread outside a frame callback, which nothing would drain for, does not wait and ends it the same way at once.
    ///
    /// A session's commands run in the order it submitted them; commands that reach the same frame boundary run in the order of their ids. The lane is the session's from its first submit until it closes, so a program that stops or exits halfway holds up no other session; the game frees the lane of a program that exited.
    ///
    /// A field a command's kind does not read is ignored. What the game thread finds wrong with a field the kind reads (out of range) ends the command `BWR_RESULT_FAILED`, not the call, and `bwr_result_message` says why.
    ///
    /// Returns `BWR_GONE` when the game process exited, `BWR_NO_DLL` when the game runs no in-game DLL, `BWR_INSTALL_FAILED` when that DLL could not install its frame hook, and `BWR_FAILED` (`BWR_GONE` once the game exited), queuing none, when the game did not take the session's command lane or there is no memory for one. A session submits any number of commands, each naming any number of units. Returns `BWR_INVALID`, and queues none, for NULL `commands` or `out_ids`, `count` 0, a `command_size` below the `BwrCommand` of ABI 1.0, a `kind` that is no `BWR_COMMAND_*` value (0 among them), a bit of `flags` no `BWR_COMMAND_FLAG_*` sets, a `reserved` other than 0, or NULL `units` with `unit_count` above 0 in a kind that names units (a unit kind or `BWR_COMMAND_ADD_FOG_SPRITES`).
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `commands` holds `count` commands of
    /// `command_size` bytes each, whose `units` arrays are valid; `out_ids` is valid for `count` writes.
    pub unsafe extern "C" fn bwr_submit(
        session: *mut BwrSession,
        commands: *const BwrCommand,
        count: u32,
        command_size: u32,
        #[csharp = "ulong* ids"] out_ids: *mut u64,
    ) -> BwrStatus {
        guarded(session, |session| {
            if commands.is_null() || out_ids.is_null() || count == 0 {
                return invalid(session, "commands and out_ids must not be NULL and count must be above 0");
            }
            let stride = command_size as usize;
            let mut parsed = Vec::with_capacity((count as usize).min(SUBMIT_RESERVE));
            for index in 0..count as usize {
                let Some(command) = read_prefix::<BwrCommand>(commands.cast::<u8>().add(index * stride), stride) else {
                    return invalid(session, "command_size is below the BwrCommand of ABI 1.0: pass sizeof(BwrCommand)");
                };
                match command::convert(&command) {
                    Ok(command) => parsed.push(command),
                    Err(reason) => return invalid(session, reason),
                }
            }
            platform::submit(session, &parsed, out_ids)
        })
    }
}

/// A count is not trusted as the size to reserve before the commands it counts are read.
const SUBMIT_RESERVE: usize = 256;

export! {
    /// Current result of `id`, an id of `bwr_submit` or of a request (`bwr_lobby_*`, `bwr_match_start`, `bwr_menu_press`,
    /// `bwr_menu_select`, `bwr_file_copy`, `bwr_game_save`, `bwr_config_apply`), into `*out`, without waiting. `out->size` is set before the call (see
    /// `bwr_abi_version`).
    ///
    /// A queued command reads `BWR_RESULT_PENDING` until the frame boundary executes it; a request reads it until its
    /// effect shows in the game or it fails. The game keeps the results of the newest 1024 command ids, and of every
    /// request that has not ended, however many. A request's outcome stays while the session that posted it is open and
    /// no session read it; once a session read it (a poll or wait that returned its ended state) or its session closed,
    /// it stays until more than 64 such outcomes are kept, the one that ended first giving way first. An id no longer
    /// kept reads `BWR_RESULT_EXPIRED`. The ids are the game's, so any session on the game may poll them. When the result
    /// is not `BWR_RESULT_OK`, `bwr_result_message` says why.
    ///
    /// Fails with `BWR_INVALID` for a NULL `out`, a `size` below the `BwrResult` of ABI 1.0 or an id the game never issued
    /// (0 among them), with `BWR_GONE` when the game process exited, with `BWR_NO_DLL` when the game runs no in-game DLL, with `BWR_INSTALL_FAILED` when that DLL could not install its frame hook and, for a request id, with `BWR_FAILED` when this process has no room to map the game's request results.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.
    pub unsafe extern "C" fn bwr_result_poll(session: *mut BwrSession, id: u64, #[csharp = "ref BwrResult result"] out: *mut BwrResult) -> BwrStatus {
        guarded(session, |session| {
            if out.is_null() {
                return invalid(session, "out is NULL");
            }
            match result(session, id) {
                Ok((result, _)) => write_result(session, out, result),
                Err(status) => status,
            }
        })
    }
}

/// The top bit of an id tells a request from a command.
pub(crate) const REQUEST_ID: u64 = 1 << 63;

/// The state, frame and reason a command or request ended with.
pub(crate) type Ended = (u32, u32, String);

fn result(session: &mut BwrSession, id: u64) -> Result<(BwrResult, String), BwrStatus> {
    if id & !REQUEST_ID == 0 {
        return Err(invalid(session, "id 0 names no command or request"));
    }
    let (lookup, never_issued) = platform::lookup(session, id)?;
    let (state, frame_hint, text) = match lookup {
        Lookup::Kept(kept) => kept,
        Lookup::Pending => (command::RESULT_PENDING, 0, String::new()),
        Lookup::Expired => (command::RESULT_EXPIRED, 0, String::new()),
        Lookup::Unknown => return Err(invalid(session, never_issued)),
    };
    Ok((BwrResult { size: 0, state, id, frame_hint, reserved: 0 }, text))
}

unsafe fn write_result(session: &mut BwrSession, out: *mut BwrResult, result: BwrResult) -> BwrStatus {
    if write_sized(out, result) {
        BwrStatus::Ok
    } else {
        invalid(session, "BwrResult.size is below the BwrResult of ABI 1.0: set it to sizeof(BwrResult)")
    }
}

export! {
    /// Waits up to `timeout_ms` for `id` (as in `bwr_result_poll`) to end and writes its result to `*out`: `BWR_OK` once
    /// it ended (any state but `BWR_RESULT_PENDING`), `BWR_TIMEOUT` with the result still `BWR_RESULT_PENDING` when it did
    /// not. Waiting longer is the program's choice and a timeout does not stop the command or request: `bwr_lobby_cancel`
    /// ends a request. Fails as `bwr_result_poll` does, and with `BWR_INVALID` on the game thread of the process (a frame
    /// callback), which would wait for itself.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.
    pub unsafe extern "C" fn bwr_result_wait(session: *mut BwrSession, id: u64, timeout_ms: u32, #[csharp = "ref BwrResult result"] out: *mut BwrResult) -> BwrStatus {
        guarded(session, |session| {
            if out.is_null() {
                return invalid(session, "out is NULL");
            }
            if platform::on_game_thread() {
                return invalid(session, "the game thread cannot wait for a result that only it makes");
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(u64::from(timeout_ms));
            loop {
                let result = match result(session, id) {
                    Ok((result, _)) => result,
                    Err(status) => return status,
                };
                let pending = result.state == command::RESULT_PENDING;
                let status = write_result(session, out, result);
                if status != BwrStatus::Ok || !pending {
                    return status;
                }
                if std::time::Instant::now() >= deadline {
                    return fail(session, BwrStatus::Timeout, "the command or request did not end within timeout_ms");
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        })
    }
}

export! {
    /// Writes why `id` (as in `bwr_result_poll`) did not end `BWR_RESULT_OK` to `buffer` and its length to `*out_length`
    /// (see Text in the overview): for a command a sentence of this ABI, for a request the text the game put up, in its
    /// language, or this ABI's own. Empty while the id is pending, once it ended `BWR_RESULT_OK`, and once it expired.
    /// Fails as `bwr_result_poll` does, and with `BWR_INVALID` for a NULL `out_length` or a NULL `buffer` with a
    /// `capacity` above 0.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `buffer` is valid for `capacity` bytes of writes and `out_length`
    /// for one write.
    pub unsafe extern "C" fn bwr_result_message(
        session: *mut BwrSession,
        id: u64,
        buffer: *mut c_char,
        capacity: u32,
        out_length: *mut u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if out_length.is_null() || (buffer.is_null() && capacity != 0) {
                return invalid(session, "out_length must not be NULL, nor buffer with a capacity");
            }
            match result(session, id) {
                Ok((_, text)) => {
                    write_text(&text, buffer, capacity, out_length);
                    BwrStatus::Ok
                }
                Err(status) => status,
            }
        })
    }
}
