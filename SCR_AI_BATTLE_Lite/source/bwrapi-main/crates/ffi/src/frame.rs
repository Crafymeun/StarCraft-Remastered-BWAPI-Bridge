use std::ffi::{c_char, CStr};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use bwrapi_engine::{tables::TABLES, Frame};

use super::{fail, global_failure, guarded, guarded_global, invalid, message, platform, require_running, status, BwrSession, BwrStatus};

abi_struct! {
    /// Frame header followed by one table pointer per source, in source bit
    /// order; a pointer is NULL when the frame does not carry that source.
    /// A table is `{ size_t rows; const T* column...; }`: one array of `rows`
    /// cells per column, in the column order of its source. A minor version
    /// adds sources at the end of `tables` and columns at the end of a table,
    /// so `size` grows; a program reads the pointers and columns it knows.
    #[repr(C)]
    pub struct BwrFrame {
        /// The bytes of this header `bwrapi.dll` wrote, up to the end of its
        /// last table pointer and without the padding a `sizeof(BwrFrame)` may
        /// hold after it: pointer `n` is there when `offsetof(BwrFrame, tables)
        /// + (n + 1) * sizeof(void*)` is at most `size`.
        pub size: u32,
        /// `BWR_FRAME_FLAG_*` bits.
        #[csharp = "BwrFrameFlags"]
        pub flags: u32,
        /// Increases by one with every frame this session acquires.
        pub sequence: u64,
        /// `BWR_SOURCE_*` bits of the tables this frame carries: the subscribed
        /// sources that could be read.
        #[csharp = "BwrSource"]
        pub sources: u64,
        /// Increases when a new match starts. A game running the in-game DLL
        /// counts its matches once for every session; a session on a game without
        /// it counts the matches it saw itself, so two such sessions may differ.
        pub match_id: u32,
        /// Game frame number.
        pub game_frame: u32,
        /// Map width in build tiles. A frame carries it at least when it was read
        /// with `BWR_SOURCE_VISION`, `BWR_SOURCE_TERRAIN`, `BWR_SOURCE_WALKABILITY`
        /// or `BWR_SOURCE_REGIONS`; a session that reads a published frame, or a
        /// `bwr_open_self` session on the game thread, may see it regardless of
        /// its own sources. 0 when the frame does not carry it.
        pub map_width: u16,
        /// Map height in build tiles; carried and 0 as `map_width`.
        pub map_height: u16,
        /// Local player id; 255 in a replay, for a player in an observer slot
        /// (`BWR_FRAME_FLAG_OBSERVER`) and when the game names none.
        pub local_player: u8,
        /// Always 0.
        pub reserved: [u8; 3],
        /// Each points at `{ size_t rows; const T* column... }`.
        #[abi(tables)]
        pub tables: [*const usize; TABLE_COUNT],
    }
}

pub const TABLE_COUNT: usize = 49;
const _: () = assert!(TABLES.len() == TABLE_COUNT);

/// The end of the last table pointer, which an x86 `sizeof(BwrFrame)` pads past.
const FRAME_BYTES: usize = std::mem::offset_of!(BwrFrame, tables) + TABLE_COUNT * std::mem::size_of::<usize>();

constants! {
    /// BwrFrame.flags bits.
    /// - `TORN`: The game frame advanced while the frame was read, twice in a row; rows may mix two game frames.
    ///   Only a read from another process without the in-game DLL can be torn.
    /// - `REPLAY`: The frame is from a replay.
    /// - `OBSERVER`: The local player watches the match from an observer slot of the lobby: the frame has no local
    ///   player, and the BWAPI server shows such a game everything, as it shows a replay.
    pub const FRAME_FLAGS: [(&str, u32); 3] = {
        use bwrapi_engine::frame_flag::*;
        [("TORN", TORN), ("REPLAY", REPLAY), ("OBSERVER", OBSERVER)]
    };
}

constants! {
    /// How frame table cells encode their values.
    /// - `ID_SLOT_MASK`: The bits of a `units` id that hold its pool slot plus one, as a `bullets` id, a finder entry
    ///   and the other pool ids hold theirs whole: slot = (id & `BWR_ID_SLOT_MASK`) - 1, and a value 0 there names no slot.
    /// - `VICTORY_WON`: A Players `victory` value: the player won.
    /// - `VICTORY_DEFEATS`: A Players `victory` value `v` below 32 is a defeat when bit `v` of this mask is set: 1, 2,
    ///   4 and 6, as BWAPI's `isDefeated` takes them.
    pub const VALUE_ENCODINGS: [(&str, u32); 3] = {
        use bwrapi_layout::bwgame::victory_status;
        let mut defeats = 0u32;
        let mut value = 0;
        while value < 32 {
            if victory_status::is_defeat(value) {
                defeats |= 1 << value;
            }
            value += 1;
        }
        [("ID_SLOT_MASK", u16::MAX as u32), ("VICTORY_WON", victory_status::WON as u32), ("VICTORY_DEFEATS", defeats)]
    };
}

/// What `bwr_acquire` hands out; `view` comes first so the frame pointer is
/// the lease pointer.
#[repr(C)]
pub(crate) struct Lease {
    view: BwrFrame,
    _frame: Arc<Frame>,
    _tables: Vec<usize>,
}

/// The text of a table none of whose cells holds any: the NUL its empty cells point at.
static EMPTY_TEXT: [u8; 1] = [0];

/// The frame may be shared with engines of other subscriptions: the session sees its own sources only.
pub(crate) fn lease(frame: Arc<Frame>, sequence: u64, subscribed: u64) -> Box<Lease> {
    let sources = frame.sources & subscribed;
    let mut tables = Vec::new();
    let mut offsets = [None; TABLE_COUNT];
    for (index, info) in TABLES.iter().enumerate() {
        if sources & 1 << index == 0 {
            continue;
        }
        let table = frame.table(index).expect("a table per source");
        offsets[index] = Some(tables.len());
        tables.push(table.rows());
        if info.has_text() {
            let text = table.text();
            tables.push(if text.is_empty() { EMPTY_TEXT.as_ptr() } else { text.as_ptr() } as usize);
        }
        tables.extend((0..info.columns.len()).map(|column| table.column_ptr(column) as usize));
    }
    let pointers = offsets.map(|offset| offset.map_or(std::ptr::null(), |offset| tables[offset..].as_ptr()));
    Box::new(Lease {
        view: BwrFrame {
            size: FRAME_BYTES as u32,
            flags: frame.flags,
            sequence,
            sources,
            match_id: frame.match_id,
            game_frame: frame.game_frame,
            map_width: frame.map_width,
            map_height: frame.map_height,
            local_player: frame.local_player,
            reserved: [0; 3],
            tables: pointers,
        },
        _frame: frame,
        _tables: tables,
    })
}

export! {
    /// Selects the sources (`BWR_SOURCE_*` bits) the following `bwr_acquire`
    /// calls read; a new session reads none. Fewer sources make a faster read. A bit
    /// no `BWR_SOURCE_*` of this DLL sets is kept and reads nothing, so a program built with a newer
    /// header may ask for a source an older DLL lacks: the frame's `sources` leaves it out.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_subscribe(session: *mut BwrSession, #[csharp = "BwrSource sources"] sources: u64) -> BwrStatus {
        guarded(session, |session| {
            session.engine.subscribe(sources);
            BwrStatus::Ok
        })
    }
}

export! {
    /// Reads the subscribed sources of the current game frame into a new frame, without waiting for a new game frame (see `bwr_step`).
    ///
    /// `*out` receives the frame (NULL on failure). The frame and its tables stay valid and unchanged until `bwr_release`; several frames may be held at once. Its `sources` names the tables it carries: a subscribed source that could not be read is missing and its table pointer is NULL.
    ///
    /// A `bwr_open_self` session that acquires on the game thread at a frame boundary shares the one read the boundary makes for every reader in the process; its frame still carries only the session's subscribed tables.
    ///
    /// On a game running the in-game DLL the frame is the copy its game thread published at the frame boundary. While a match is paused, or a network game has waited 250 ms for a player's turn (`Players.waiting`), and steps no frame, the same game frame is published again every 50 ms (in a paused game with code patches, on its first paused pass after each 50 ms), and on the next pass when a pause starts or ends. Right after a subscription change the call waits briefly for the new sources; a source still not carried then stays NULL.
    ///
    /// Returns `BWR_NOT_IN_GAME` outside a match. Returns `BWR_TIMEOUT` when a match runs but its state could not be read just now (call again; it is no change of match), when nothing was published since the subscription, or when the frame being published stays mid-write within the wait. Returns `BWR_GONE` when the process exited and `BWR_FAILED` when its memory cannot be read.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one pointer write.
    pub unsafe extern "C" fn bwr_acquire(session: *mut BwrSession, #[csharp = "out BwrFrame* frame"] out: *mut *const BwrFrame) -> BwrStatus {
        if !out.is_null() {
            *out = std::ptr::null();
        }
        guarded(session, |session| {
            if out.is_null() {
                return invalid(session, "out is NULL");
            }
            match platform::acquire(session) {
                Ok(frame) => {
                    *out = Box::into_raw(lease(frame, session.engine.sequence(), session.engine.sources())).cast::<BwrFrame>();
                    BwrStatus::Ok
                }
                Err(error) => {
                    session.error = message(&error);
                    status(&error)
                }
            }
        })
    }
}

export! {
    /// Reads the last frame the game published of the match that ended last into a new frame, as `bwr_acquire` hands one
    /// out: the match's result stays readable after the match, in `BWR_SOURCE_PLAYERS` (`victory`, `left_game`, the
    /// scores) and `BWR_SOURCE_GAME` (`local_result`), with `game_frame` its length and `match_id` the match.
    ///
    /// A match ends for this call when the game publishes a frame of no match or of another match, so the menus after it, a
    /// restart and a replay seeking back all end one. The frame stays readable until the next match ends. It carries the
    /// frame tables of the sources the game published then, which are those its readers had subscribed to: a program
    /// subscribes to the tables it wants before the match ends. The tables read once per match (`TERRAIN` to
    /// `TRIGGER_ACTIONS`) are not kept, and their pointers are NULL.
    ///
    /// A session that reads the game's memory itself (`bwr_open_self`, or `bwr_open` on a game without the in-game DLL)
    /// keeps instead the last frame it acquired of the match, with the tables that `bwr_acquire` gave it, the match
    /// tables among them; for it a match ends once an acquire finds no match or another match, and this call acquires
    /// once to tell. Returns `BWR_NOT_IN_GAME` before a match ended, `BWR_TIMEOUT` when the frame was being written for
    /// the whole wait (call again) and `BWR_GONE` when the process exited with no match ended. A session that read the
    /// game's frames before it exited still gets the last frame of a match that ended.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one pointer write.
    pub unsafe extern "C" fn bwr_acquire_last(session: *mut BwrSession, #[csharp = "out BwrFrame* frame"] out: *mut *const BwrFrame) -> BwrStatus {
        if !out.is_null() {
            *out = std::ptr::null();
        }
        guarded(session, |session| {
            if out.is_null() {
                return invalid(session, "out is NULL");
            }
            platform::follow_dll(session);
            if session.engine.holds_running_match() {
                let _ = platform::acquire(session);
            }
            match session.engine.acquire_last() {
                Ok(frame) => {
                    *out = Box::into_raw(lease(frame, session.engine.sequence(), session.engine.sources())).cast::<BwrFrame>();
                    BwrStatus::Ok
                }
                Err(error) => fail(session, status(&error), &error),
            }
        })
    }
}

export! {
    /// Reads the DAT tables of `sources` (`BWR_SOURCE_DAT_UNITS` to `BWR_SOURCE_DAT_ORDERS`) from the data files of the
    /// game install `game` into a new frame, which `bwr_release` frees, so a program reads unit, weapon, upgrade and
    /// tech values and icon numbers without a match or a running game. `game` is the game's executable, as
    /// `BwrStartOptions.executable` or the image path of a running game's process names it, or the install folder (the
    /// one that holds `.build.info`), UTF-8; NULL is the executable of the calling process, for a module inside the
    /// game, as with `bwr_picture_read`.
    ///
    /// The values are the data files' own; `BwrDatUnits.requirements` is `0xFFFF` in the files, and the game fills it
    /// with offsets into a table of its executable. The game changes some of them when a match starts (it sets each unit type's
    /// `target_acquisition_range` from its weapons' ranges) and `BWR_COMMAND_SET_DAT` changes them as a match runs:
    /// neither is in this frame, while `bwr_acquire` in a match has both. The frame holds the requested tables only,
    /// its `sequence` is 0, its `match_id` and `game_frame` are 0 and its `local_player` 255. A table whose file is
    /// missing or is not laid out as the game's DAT format is left out of the frame's `sources`.
    ///
    /// It needs no session, no running game and no in-game DLL: it reads the install's data files in the calling
    /// thread. Any thread may call; `bwr_last_error(NULL)` on that thread gives the reason of a failure.
    ///
    /// Fails with `BWR_INVALID` when `out` is NULL, `game` is not UTF-8 or `sources` has a bit other than
    /// `BWR_SOURCE_DAT_UNITS` to `BWR_SOURCE_DAT_ORDERS`, with `BWR_FAILED` when no install holds `game` or its data
    /// cannot be opened, and with `BWR_UNSUPPORTED` on a system other than Windows.
    ///
    /// # Safety
    /// `game` is NULL or NUL-terminated; `out` is NULL or valid for one pointer write.
    pub unsafe extern "C" fn bwr_dat_read(
        #[csharp = "string? game"] game: *const c_char,
        #[csharp = "BwrSource sources"] sources: u64,
        #[csharp = "out BwrFrame* frame"] out: *mut *const BwrFrame,
    ) -> BwrStatus {
        if !out.is_null() {
            *out = std::ptr::null();
        }
        guarded_global(|| {
            if out.is_null() {
                return global_failure(BwrStatus::Invalid, "out is NULL");
            }
            let game = match (!game.is_null()).then(|| CStr::from_ptr(game).to_str()).transpose() {
                Ok(Some(game)) => std::path::PathBuf::from(game),
                Ok(None) => match std::env::current_exe() {
                    Ok(exe) => exe,
                    Err(error) => return global_failure(BwrStatus::Failed, format!("the path of this process is unknown: {error}")),
                },
                Err(_) => return global_failure(BwrStatus::Invalid, "game is not UTF-8"),
            };
            if sources & !bwrapi_engine::DAT_TABLES != 0 {
                return global_failure(BwrStatus::Invalid, "sources has a bit other than BWR_SOURCE_DAT_UNITS to BWR_SOURCE_DAT_ORDERS");
            }
            match platform::dat_read(&game, sources) {
                Ok(frame) => {
                    *out = Box::into_raw(lease(frame, 0, sources)).cast::<BwrFrame>();
                    BwrStatus::Ok
                }
                Err((status, why)) => global_failure(status, why),
            }
        })
    }
}

export! {
    /// Waits up to `timeout_ms` for a game frame newer than the one this session acquired last, or a new match; `bwr_acquire` then reads it.
    ///
    /// Returns `BWR_OK` at once when there already is one, `BWR_TIMEOUT` when none came, `BWR_NOT_IN_GAME` outside a match and `BWR_GONE` when the process exited. The game may have stepped more than one frame since; compare `game_frame`. A paused game steps no frame, so the call times out; `bwr_acquire` then reads the frame the game publishes again, which shows the pause and the commands the game ran with it.
    ///
    /// A frame callback runs once per game frame and needs no step. Nothing waits on the game thread, where no frame can come while it waits: there this call, like `bwr_result_wait`, fails with `BWR_INVALID`.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_step(session: *mut BwrSession, timeout_ms: u32) -> BwrStatus {
        guarded(session, |session| {
            if platform::on_game_thread() {
                return invalid(session, "the game thread cannot wait for a frame that only it advances");
            }
            if let Err(status) = require_running(session) {
                return status;
            }
            platform::follow_dll(session);
            match session.engine.step(std::time::Duration::from_millis(u64::from(timeout_ms))) {
                Ok(()) => BwrStatus::Ok,
                Err(error) => {
                    session.error = message(&error);
                    status(&error)
                }
            }
        })
    }
}

export! {
    /// Releases a frame from `bwr_acquire`, `bwr_acquire_last` or `bwr_dat_read`; NULL does nothing. Any thread may
    /// call it, also after the `bwr_close` of the session that acquired it.
    ///
    /// # Safety
    /// `frame` is NULL or from `bwr_acquire`, `bwr_acquire_last` or `bwr_dat_read` and not released before.
    pub unsafe extern "C" fn bwr_release(frame: *const BwrFrame) {
        if !frame.is_null() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(frame.cast_mut().cast::<Lease>()))));
        }
    }
}
