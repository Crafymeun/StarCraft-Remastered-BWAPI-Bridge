//! The names of the objects the game and its sessions share.

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
pub fn wide_os(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain(Some(0)).collect()
}

fn local_name(name: std::fmt::Arguments) -> Vec<u16> {
    wide(&format!("Local\\{name}"))
}

/// The mutex of the turn a game start takes on the machine.
pub fn start_turn_name() -> Vec<u16> {
    local_name(format_args!("bwrapi_start_game"))
}

pub fn status_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_{pid}"))
}

/// The event the first copy of the DLL in the game `pid` creates, so it alone owns the objects named after the game.
pub fn owner_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_owner_{pid}"))
}

pub fn commands_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_commands_{pid}"))
}

/// The mailslot through which producers name their command lanes to the game `pid`.
pub fn commands_mailslot_name(pid: u32) -> Vec<u16> {
    wide(&format!("\\\\.\\mailslot\\bwrapi_game_commands_{pid}"))
}

/// The command lane `lane` of process `holder` on game `pid`.
pub fn commands_lane_name(pid: u32, holder: u32, lane: u64) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_commands_{pid}_{holder}_lane{lane}"))
}

pub fn requests_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_requests_{pid}"))
}

/// The results of the requests of the game `pid` of `generation`. `instance` is the one the game's request block names,
/// so a game that got the id of an exited one never opens that one's objects, which its sessions may still hold.
pub fn request_results_name(pid: u32, instance: u64, generation: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_requests_{pid}_{instance}_results{generation}"))
}

/// The whole message of the request `id` of the game `pid`, when its result does not hold it.
pub fn request_message_name(pid: u32, instance: u64, id: u64) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_requests_{pid}_{instance}_message{id}"))
}

/// The mark the request session `poster` on game `pid` holds while it is open.
pub fn request_poster_name(pid: u32, instance: u64, poster: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_requests_{pid}_{instance}_poster{poster}"))
}

/// The mailslot that takes the requests of the game `pid`.
pub fn requests_mailslot_name(pid: u32) -> Vec<u16> {
    wide(&format!("\\\\.\\mailslot\\bwrapi_game_requests_{pid}"))
}

pub fn publish_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_publish_{pid}"))
}

pub fn publish_data_name(pid: u32, generation: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_publish_{pid}_{generation}"))
}

/// The mailslot through which readers name themselves to the publication of the game `pid`.
pub fn publish_mailslot_name(pid: u32) -> Vec<u16> {
    wide(&format!("\\\\.\\mailslot\\bwrapi_game_publish_{pid}"))
}

/// The reader `reader` of process `holder` on game `pid`: its block, and with `_event` its wake-up event.
pub fn publish_reader_name(pid: u32, holder: u32, reader: u64, what: &str) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_publish_{pid}_{holder}_reader{reader}{what}"))
}

pub fn overlay_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_overlay_{pid}"))
}

/// The event the sessions of other processes set when they changed something.
pub fn overlay_wake_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_overlay_{pid}_wake"))
}

/// The mailslot through which sessions of other processes name themselves to the overlay of the game `pid`.
pub fn overlay_mailslot_name(pid: u32) -> Vec<u16> {
    wide(&format!("\\\\.\\mailslot\\bwrapi_game_overlay_{pid}"))
}

/// An object of the session `session` of process `holder` on game `pid`: `place` (the DLL's), `input`, `render`,
/// `alive`, `replies<generation>`, `targets<generation>`, `list<index>_<generation>`, `tables<index>_<generation>` or
/// `image<token>`.
pub fn overlay_object_name(pid: u32, holder: u32, session: u32, what: std::fmt::Arguments) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_overlay_{pid}_{holder}_{session}_{what}"))
}

pub fn signals_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_signals_{pid}"))
}

/// The event the sessions of other processes set after they sent a signal.
pub fn signals_wake_name(pid: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_signals_{pid}_wake"))
}

/// The mailslot that takes the signals of sessions of other processes to the game `pid`.
pub fn signals_mailslot_name(pid: u32) -> Vec<u16> {
    wide(&format!("\\\\.\\mailslot\\bwrapi_game_signals_{pid}"))
}

/// The event line of the session `session` of process `holder` on game `pid`.
pub fn signals_line_name(pid: u32, holder: u32, session: u64) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_signals_{pid}_{holder}_line{session}"))
}

/// The bytes of the sound `token` a process `holder` hands the game `pid`.
pub fn signals_sound_name(pid: u32, holder: u32, token: u32) -> Vec<u16> {
    local_name(format_args!("bwrapi_game_signals_{pid}_{holder}_sound{token}"))
}
