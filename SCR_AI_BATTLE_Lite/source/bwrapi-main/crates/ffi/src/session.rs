use std::cell::Cell;
use std::ffi::{c_char, CStr};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::Ordering;

use bwrapi_engine::Engine;

use super::{global_failure, guarded_global, platform, status, thread_token, BwrSession, BwrStatus, ABI_MAJOR, ABI_MINOR, OPEN_ERROR, REFUSED_ON};

export! {
    /// ABI version of this `bwrapi.dll`: `major << 16 | minor`.
    ///
    /// A program works with a DLL of the same major number as the header's `BWR_ABI_MAJOR`. Within a major version a
    /// minor version only adds: fields at the end of a struct, columns at the end of a table, and new sources, functions
    /// and constants. A program that uses something a minor version added checks that the DLL's minor number is at
    /// least that one; an older DLL ignores the fields past its own struct and has no such column, source or function.
    ///
    /// A struct that goes across alone starts with `size`. One the program passes in carries the program's `sizeof`:
    /// the DLL reads that many bytes, at most its own struct, and takes the fields a smaller `size` leaves out as 0. One
    /// the DLL writes into the program's memory carries the program's `sizeof` before the call, and the bytes the DLL
    /// wrote after it. One the DLL hands out (`BwrFrame`, and the `BwrInput` of an input callback) carries the bytes the
    /// DLL wrote. The elements of an array (`BwrCommand`, `BwrShape`, `BwrMenuControl`, `BwrRunningGame`,
    /// `BwrMatchPlayer`, and the `BwrInput` and `BwrEvent` a poll writes) are stepped by the program's `sizeof` of the
    /// element, which the call or struct that takes the array takes once, beside the count; elements the DLL writes are
    /// filled with 0 past the DLL's own struct, and a polled `BwrInput` or `BwrEvent` still carries in its own `size` the
    /// bytes the DLL wrote. A size below the struct of ABI 1.0 fails with `BWR_INVALID`.
    ///
    /// A value the DLL does not know fails the call with `BWR_INVALID`: a bit no constant of the field sets, a value no
    /// constant of the field names, a `reserved` field other than 0. The one exception is `bwr_subscribe`, which keeps
    /// the source bits it does not know.
    pub extern "C" fn bwr_abi_version() -> u32 {
        ABI_MAJOR << 16 | ABI_MINOR
    }
}

export! {
    /// Opens a session on game `pid`; no match needs to run yet.
    ///
    /// `*out` receives the session, which is used by one thread at a time and closed with `bwr_close`. A call that finds another thread inside a call on the session returns `BWR_BUSY` and leaves the other call alone; its message is in `bwr_last_error`. A call the session's own callback makes from inside a call of the same thread is no other thread.
    ///
    /// When the game runs the in-game DLL the session copies the frames its game thread publishes, taken at the frame boundary. Otherwise it reads the game memory from this process, where a read can see a frame the game is still updating (`BWR_FRAME_FLAG_TORN` only reports a frame number that changed during the read). The tables are the same either way. A session opened before the game loaded the in-game DLL copies the published frames, and `bwr_submit` and the requests reach the DLL, once the DLL runs.
    ///
    /// An in-game DLL of another build than this program shares memory of another shape: the session then reads the game's memory directly as without the DLL, and `bwr_submit` and the requests fail with `BWR_NO_DLL` when the command or request memory differs. `bwr_capabilities` reports the difference as `BWR_NO_DLL` with a message, whichever memory differs.
    ///
    /// Returns `BWR_GONE` when no process has the id `pid` or it ended, `BWR_FAILED` when the process cannot be opened (no right to read it), `BWR_UNSUPPORTED` for a 64-bit game opened from a 32-bit process (it cannot list a 64-bit process's modules: open it from a 64-bit process), `BWR_UNSUPPORTED_BUILD` when its build has no layout, and `BWR_UNSUPPORTED` on a system other than Windows; `bwr_last_error(NULL)` gives the message.
    ///
    /// # Safety
    /// `out` must be valid for one pointer write.
    pub unsafe extern "C" fn bwr_open(pid: u32, #[csharp = "out nint session"] out: *mut *mut BwrSession) -> BwrStatus {
        guarded_global(|| {
            if out.is_null() {
                return global_failure(BwrStatus::Invalid, "out is NULL");
            }
            *out = std::ptr::null_mut();
            match platform::open(pid) {
                Ok(session) => {
                    *out = Box::into_raw(Box::new(session));
                    BwrStatus::Ok
                }
                Err((status, text)) => global_failure(status, text),
            }
        })
    }
}

export! {
    /// Opens a session on the calling process: the game thread reads its own
    /// memory at the frame boundary instead of through another process, once
    /// for all the sessions of the process that acquire at that boundary, and
    /// `bwr_submit` queues on the in-game command ring when this process runs
    /// one. The callbacks take only such a session; drawing, hiding, the
    /// filter, input capture and chat capture take a `bwr_open` session too.
    /// The session type and lifetime
    /// rules are those of [`bwr_open`]; failures read with `bwr_last_error(NULL)`.
    ///
    /// # Safety
    /// `out` must be valid for one pointer write.
    pub unsafe extern "C" fn bwr_open_self(#[csharp = "out nint session"] out: *mut *mut BwrSession) -> BwrStatus {
        guarded_global(|| {
            if out.is_null() {
                return global_failure(BwrStatus::Invalid, "out is NULL");
            }
            *out = std::ptr::null_mut();
            match Engine::in_process() {
                Ok(engine) => {
                    let mut session = BwrSession::new(engine);
                    session.is_self = true;
                    platform::attach_self(&mut session);
                    *out = Box::into_raw(Box::new(session));
                    BwrStatus::Ok
                }
                Err(error) => global_failure(status(&error), &error),
            }
        })
    }
}

export! {
    /// Closes `session`; NULL does nothing. Frames acquired from it stay valid
    /// until they are released. Its frame, loop, input and render callbacks and its draw list end; from
    /// another thread the call returns once a call of its callbacks in progress has returned,
    /// inside a callback at once (see `bwr_frame_callback_set`).
    ///
    /// # Safety
    /// `session` is NULL or from `bwr_open`/`bwr_open_self`, and not used afterwards.
    pub unsafe extern "C" fn bwr_close(session: *mut BwrSession) {
        if !session.is_null() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(session))));
        }
    }
}

export! {
    /// Loads a DLL into running game `pid` through a window hook (UTF-8 paths).
    ///
    /// With `export_name` NULL it loads the in-game DLL alone: `module` is the `bwrapi.dll` to load, NULL for the DLL that holds this function. It returns once the DLL installed its frame hook, at once when the game runs it already. A program that only reads and commands needs nothing more.
    ///
    /// With `export_name` set it loads the module DLL at `module`: `export_name` names the module's `WH_CALLWNDPROC` hook procedure, which runs on the game thread and installs the module there. The hook is removed after its first message, so a module that stays must pin itself in memory. The `bwrapi.dll` beside the module is loaded first when the game does not run one yet. Loading the same file again does not load a second copy.
    ///
    /// The DLL must have the game's pointer width; a game of the other width is loaded by the `bwrapi-inject.exe` beside it. Sessions opened with `bwr_open` before the injection take commands and requests once the DLL runs.
    ///
    /// Returns `BWR_INVALID` for a NULL `module` with an `export_name` and for a non-UTF-8 argument, `BWR_GONE` when no process has the id `pid` or it ended, `BWR_FAILED` when the load fails (no game window yet, a DLL that does not load or install) and `BWR_UNSUPPORTED` on a system other than Windows; the message is read with `bwr_last_error(NULL)`.
    ///
    /// # Safety
    /// `module` and `export_name` are NUL-terminated strings or NULL.
    pub unsafe extern "C" fn bwr_inject(pid: u32, #[csharp = "string? module"] module: *const c_char, #[csharp = "string? exportName"] export_name: *const c_char) -> BwrStatus {
        guarded_global(|| {
            if module.is_null() && !export_name.is_null() {
                return global_failure(BwrStatus::Invalid, "a module with an export_name needs its path in module");
            }
            let text = |pointer: *const c_char| (!pointer.is_null()).then(|| CStr::from_ptr(pointer).to_str()).transpose();
            let (Ok(module), Ok(export_name)) = (text(module), text(export_name)) else {
                return global_failure(BwrStatus::Invalid, "module and export_name must be UTF-8");
            };
            match platform::inject(pid, module, export_name) {
                Ok(()) => BwrStatus::Ok,
                Err((status, error)) => global_failure(status, error),
            }
        })
    }
}

export! {
    /// Message of the last call on `session` that returned a status other than
    /// `BWR_OK`; with `session` NULL, of the calling thread's last call that has
    /// no session (`bwr_open`, `bwr_open_self`, `bwr_inject`, `bwr_start`,
    /// `bwr_config_string`, `bwr_config_int`, `bwr_instance_number`, `bwr_games`, `bwr_picture_read`, `bwr_dat_read`) or was given a NULL session.
    /// Every such call sets a message of its own and clears it first, so the
    /// message is empty after a call that returned `BWR_OK`. UTF-8, valid until
    /// the next call on the same session or thread.
    ///
    /// # Safety
    /// `session` is NULL or from `bwr_open`/`bwr_open_self`.
    pub unsafe extern "C" fn bwr_last_error(session: *const BwrSession) -> *const c_char {
        match session.as_ref() {
            Some(session) => {
                let holder = session.caller.load(Ordering::Acquire);
                if REFUSED_ON.with(Cell::get) == std::ptr::from_ref(session) as usize {
                    OPEN_ERROR.with(|error| error.borrow().as_ptr())
                } else if holder == 0 || holder == thread_token() {
                    session.error.as_ptr()
                } else {
                    OPEN_ERROR.with(|error| error.borrow().as_ptr())
                }
            }
            None => OPEN_ERROR.with(|error| error.borrow().as_ptr()),
        }
    }
}
