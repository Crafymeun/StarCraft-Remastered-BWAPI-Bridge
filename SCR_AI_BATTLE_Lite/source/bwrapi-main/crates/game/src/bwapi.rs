use std::io::Write;
use std::path::Path;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8};
use std::sync::Mutex;

use bwrapi_engine::tables::source;
use bwrapi_engine::{Engine, Frame};
use bwrapi_layout::bwgame::victory_status;
use bwrapi_layout::Layout;
use bwrapi_memory::{InProcessMemory, ProcessMemory};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, GetSystemMetrics, GetWindowLongW, GetWindowRect, GetWindowTextW, SetWindowLongW, SetWindowPos, SetWindowTextW, GWL_EXSTYLE,
    GWL_STYLE, SM_CXFULLSCREEN, SM_CYFULLSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, WS_CAPTION, WS_OVERLAPPEDWINDOW, WS_POPUP,
};

use crate::config::{fit_window, instance_title, race};
use crate::dialog::Dialogs;
use crate::{automenu, ini, lobby, screen};

#[derive(Clone, Debug, Default)]
struct Settings {
    save_replay: String,
    seed_override: Option<i32>,
    drop_players: bool,
    windowed: bool,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

const MIN_WIDTH: i32 = 640;
const MIN_HEIGHT: i32 = 480;
const WINDOW_SHIFT: i32 = 32;

impl Settings {
    fn load() -> Self {
        let optional = |key: &str, none: i32| Some(ini::int("starcraft", key, none)).filter(|value| *value != none);
        Self {
            save_replay: ini::string("auto_menu", "save_replay", ""),
            seed_override: optional("seed_override", i32::MAX),
            drop_players: ini::upper("starcraft", "drop_players", "ON") == "ON",
            windowed: ini::upper("window", "windowed", "OFF") == "ON",
            left: ini::int("window", "left", 0),
            top: ini::int("window", "top", 0),
            width: ini::int("window", "width", 0).max(MIN_WIDTH),
            height: ini::int("window", "height", 0).max(MIN_HEIGHT),
        }
    }
}

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SAVING: AtomicBool = AtomicBool::new(false);
static RELOAD: AtomicU8 = AtomicU8::new(0);
const MATCH_STARTED: u8 = 1;
const MATCH_ENDED: u8 = 2;
static RELOADING: AtomicBool = AtomicBool::new(false);
static MENU_ASKED: AtomicU64 = AtomicU64::new(0);
static END_PRESSED: AtomicU64 = AtomicU64::new(0);
static DIALOGS_READ: AtomicU64 = AtomicU64::new(0);
/// A match always has dialogs open, and each name is a read through the system.
const DIALOG_READ_MS: u64 = 50;
/// Placing the window from the hook that loaded the server blocks the game; it waits for a normal window message.
static PLACE_WINDOW: AtomicBool = AtomicBool::new(false);
static NAME_WINDOW: AtomicBool = AtomicBool::new(false);
static TOGGLE_WINDOW: AtomicBool = AtomicBool::new(false);
static WINDOWED: Mutex<Option<(u32, RECT)>> = Mutex::new(None);

fn settings() -> Settings {
    crate::lock(&SETTINGS).clone().unwrap_or_default()
}

/// The settings take effect even when a detour they need does not stand; the error names those detours, which the next
/// call tries again.
pub(crate) fn apply(memory: &InProcessMemory, layout: &Layout) -> Result<(), String> {
    let loaded = Settings::load();
    SAVING.store(!loaded.save_replay.is_empty(), Release);
    crate::clock::set_seed(loaded.seed_override);
    *crate::lock(&SETTINGS) = Some(loaded.clone());
    crate::elapsed_ms();
    automenu::configure(ini::instance_number(), loaded.seed_override);
    PLACE_WINDOW.store(loaded.windowed, Release);
    NAME_WINDOW.store(ini::instance_number() > 1, Release);
    let refused: Vec<String> = [crate::replayname::install(), crate::clock::install(memory.main_module().base_address, layout.crt_clock_returns)]
        .into_iter()
        .filter_map(Result::err)
        .collect();
    ACTIVE.store(true, Release);
    match refused.is_empty() {
        true => Ok(()),
        false => Err(refused.join("; ")),
    }
}

fn reload_settings() {
    let loaded = Settings::load();
    SAVING.store(!loaded.save_replay.is_empty(), Release);
    crate::clock::set_seed(loaded.seed_override);
    let mut stored = crate::lock(&SETTINGS);
    if let Some(current) = stored.as_mut() {
        current.save_replay = loaded.save_replay;
        current.seed_override = loaded.seed_override;
        current.drop_players = loaded.drop_players;
    }
}

fn place_window(window: HWND, settings: &Settings) {
    unsafe {
        let mut style = GetWindowLongW(window, GWL_STYLE) as u32;
        if style & WS_CAPTION == 0 {
            style |= WS_OVERLAPPEDWINDOW;
            SetWindowLongW(window, GWL_STYLE, style as i32);
        }
        let exstyle = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let mut rect = RECT { left: 0, top: 0, right: settings.width, bottom: settings.height };
        AdjustWindowRectEx(&mut rect, style, 0, exstyle);
        let shift = if ini::instance_number() > 1 { WINDOW_SHIFT } else { 0 };
        move_window(window, (settings.left + shift, settings.top + shift), (rect.right - rect.left, rect.bottom - rect.top));
    }
}

unsafe fn move_window(window: HWND, at: (i32, i32), size: (i32, i32)) {
    let screen = (GetSystemMetrics(SM_CXFULLSCREEN), GetSystemMetrics(SM_CYFULLSCREEN));
    let (x, y) = fit_window(at, size, screen, ini::instance_number() > 1);
    SetWindowPos(window, 0, x, y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
}

fn name_window(window: HWND) {
    let mut title = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) }.max(0) as usize;
    let named = instance_title(&String::from_utf16_lossy(&title[..length]), ini::instance_number());
    unsafe { SetWindowTextW(window, bwrapi_protocol::names::wide(&named).as_ptr()) };
}

pub(crate) fn watch(memory: &InProcessMemory, layout: &Layout) -> bool {
    if !ACTIVE.load(Acquire) {
        return false;
    }
    if RELOAD.load(Acquire) != 0 && !RELOADING.swap(true, AcqRel) {
        let ended = RELOAD.swap(0, AcqRel) & MATCH_ENDED != 0;
        std::thread::spawn(move || {
            reload_settings();
            automenu::reload(ended);
            RELOADING.store(false, Release);
        });
    }
    PLACE_WINDOW.load(Acquire) || NAME_WINDOW.load(Acquire) || TOGGLE_WINDOW.load(Acquire) || menu_due(memory, layout)
}

pub(crate) fn note_window_command(text: &[u8]) {
    let line = String::from_utf8_lossy(text);
    if ACTIVE.load(Acquire) && line.split_whitespace().next() == Some("/wmode") {
        TOGGLE_WINDOW.store(true, Release);
    }
}

fn toggle_window(window: HWND) {
    unsafe {
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        let mut saved = crate::lock(&WINDOWED);
        if style & WS_CAPTION != 0 {
            let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetWindowRect(window, &mut rect);
            *saved = Some((style, rect));
            let mut monitor: MONITORINFO = std::mem::zeroed();
            monitor.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut monitor);
            let area = monitor.rcMonitor;
            SetWindowLongW(window, GWL_STYLE, ((style & !WS_OVERLAPPEDWINDOW) | WS_POPUP) as i32);
            SetWindowPos(
                window,
                0,
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            ini::write("window", "windowed", "OFF");
        } else {
            if let Some((style, rect)) = saved.take() {
                SetWindowLongW(window, GWL_STYLE, style as i32);
                move_window(window, (rect.left, rect.top), (rect.right - rect.left, rect.bottom - rect.top));
            } else {
                place_window(window, &settings());
            }
            ini::write("window", "windowed", "ON");
        }
    }
}

fn menu_due(memory: &InProcessMemory, layout: &Layout) -> bool {
    const FAST: u64 = 40;
    const SLOW: u64 = 250;
    let now = crate::elapsed_ms();
    let waited = now.saturating_sub(MENU_ASKED.load(Relaxed));
    if waited < FAST {
        return false;
    }
    let fast = lobby::in_menus(memory, layout) && automenu::active();
    if waited < if fast { FAST } else { SLOW } {
        return false;
    }
    MENU_ASKED.store(now, Relaxed);
    true
}

pub(crate) fn menu_step(memory: &InProcessMemory, layout: &Layout, window: HWND, dialogs_open: bool) {
    if !ACTIVE.load(Acquire) {
        return;
    }
    if PLACE_WINDOW.swap(false, Acquire) {
        place_window(window, &settings());
    }
    if NAME_WINDOW.swap(false, Acquire) {
        name_window(window);
    }
    if TOGGLE_WINDOW.swap(false, Acquire) {
        toggle_window(window);
    }
    if dialogs_open {
        let now = crate::elapsed_ms();
        if now.saturating_sub(DIALOGS_READ.load(Relaxed)) >= DIALOG_READ_MS {
            DIALOGS_READ.store(now, Relaxed);
            dialog_hooks(memory, layout);
        }
    }
}

fn dialog_hooks(memory: &InProcessMemory, layout: &Layout) {
    let dialogs = Dialogs::new(memory, layout);
    let (mut time_out, mut won, mut lost) = (None, None, None);
    for dialog in dialogs.list() {
        let name = dialogs.name(dialog);
        let slot = if name.eq_ignore_ascii_case(screen::controls::time_out::NAME) {
            &mut time_out
        } else if name.eq_ignore_ascii_case(screen::mission::WON) {
            &mut won
        } else if name.eq_ignore_ascii_case(screen::mission::LOST) {
            &mut lost
        } else {
            continue;
        };
        slot.get_or_insert(dialog);
    }
    // A press runs the game's code, which opens and closes dialogs: nothing found before one is used after it.
    if let Some(button) = time_out.and_then(|dialog| dialogs.child(dialog, screen::controls::time_out::DROP)) {
        if settings().drop_players && !dialogs.is_disabled(button) {
            dialogs.press(button);
            return;
        }
    }
    if let Some(button) = won.or(lost).and_then(|dialog| dialogs.child(dialog, screen::mission::END)) {
        let now = crate::elapsed_ms();
        let last = END_PRESSED.load(Relaxed);
        if last == 0 || now.saturating_sub(last) >= 500 {
            END_PRESSED.store(now.max(1), Relaxed);
            dialogs.press(button);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct MatchNames {
    pub(crate) bot_name: String,
    pub(crate) bot_race: String,
    pub(crate) map: String,
    pub(crate) allies_names: String,
    pub(crate) allies_races: String,
    pub(crate) enemies_names: String,
    pub(crate) enemies_races: String,
}

impl MatchNames {
    const EMPTY: Self = Self {
        bot_name: String::new(),
        bot_race: String::new(),
        map: String::new(),
        allies_names: String::new(),
        allies_races: String::new(),
        enemies_names: String::new(),
        enemies_races: String::new(),
    };
}

#[derive(Clone, Debug)]
struct MatchRecord {
    names: MatchNames,
    taken: bool,
    won: bool,
    decided: bool,
    victory: [u8; 8],
    replay: bool,
    generation: u64,
}

impl MatchRecord {
    const EMPTY: Self = Self { names: MatchNames::EMPTY, taken: false, won: false, decided: false, victory: [0; 8], replay: false, generation: 0 };
}

static MATCH: Mutex<MatchRecord> = Mutex::new(MatchRecord::EMPTY);
static IN_MATCH: AtomicBool = AtomicBool::new(false);

fn match_record() -> std::sync::MutexGuard<'static, MatchRecord> {
    crate::lock(&MATCH)
}

fn local_row(frame: &Frame) -> Option<usize> {
    let me = usize::from(frame.local_player);
    (0..frame.players.id.len()).find(|row| usize::from(frame.players.id[*row]) == me)
}

/// The first letter of BWAPI's race name as the match start reads it: a player who chose none of the three races is unknown
/// until seen, and nobody is seen yet. A player whose lobby race is unknown shows its race, as `getRace()` does.
fn race_letter(chosen: u8, race: u8) -> &'static str {
    const LETTERS: [&str; 8] = ["Z", "T", "P", "O", "U", "S", "R", "N"];
    if chosen != u8::MAX && u32::from(chosen) > race::PROTOSS {
        return "U";
    }
    LETTERS.get(usize::from(race)).copied().unwrap_or("U")
}

/// `substr(0, bytes)` of a name as the game keeps it, UTF-8, without cutting a character.
pub(crate) fn first_bytes(text: &str, bytes: usize) -> String {
    text[..text.floor_char_boundary(bytes)].to_owned()
}

fn read_names(frame: &Frame) -> Option<MatchNames> {
    let local = local_row(frame)?;
    let players = &frame.players;
    let letter = |row: usize| race_letter(players.lobby_race[row], players.race[row]);
    let first = first_bytes;
    let observer = |row: usize| players.participating[row] == 0;
    let mut names = MatchNames {
        bot_name: players.text_of(players.name[local]).to_owned(),
        bot_race: letter(local).to_owned(),
        map: first(frame.game.text_of(*frame.game.map_title.first()?), 16),
        ..MatchNames::EMPTY
    };
    for row in 0..players.id.len() {
        if row == local || observer(local) || observer(row) || players.left_game[row] == 1 || victory_status::is_defeat(players.victory[row]) {
            continue;
        }
        let id = players.id[row];
        let allied = players.allies[local] >> u16::from(id) & 1 == 1;
        let computer = players.player_type[row] == 1;
        let name = first(players.text_of(players.name[row]), 6);
        let race = letter(row);
        if allied {
            names.allies_names.push_str(&name);
            names.allies_races.push_str(race);
        } else {
            names.enemies_names.push_str(if computer { "Comp" } else { &name });
            names.enemies_races.push_str(race);
        }
    }
    Some(names)
}

fn publish(record: &MatchRecord) {
    crate::replayname::publish(crate::replayname::Match {
        generation: record.generation,
        replay: record.replay,
        won: record.won,
        names: record.names.clone(),
        pattern: settings().save_replay,
    });
}

pub(crate) fn on_frame(
    engine: &Mutex<Engine>,
    memory: &InProcessMemory,
    layout: &Layout,
    match_root: Option<usize>,
    started: bool,
    replay: bool,
    serial: u32,
) {
    if !ACTIVE.load(Acquire) {
        return;
    }
    let Some(root) = match_root else {
        if IN_MATCH.swap(false, Relaxed) {
            RELOAD.fetch_or(MATCH_ENDED, Release);
        }
        return;
    };
    let running = IN_MATCH.swap(true, Relaxed);
    if !running || started {
        RELOAD.fetch_or(if running { MATCH_STARTED | MATCH_ENDED } else { MATCH_STARTED }, Release);
        let mut record = match_record();
        let generation = record.generation + 1;
        *record = MatchRecord { replay, generation, ..MatchRecord::EMPTY };
        publish(&record);
    }
    if replay || !SAVING.load(Relaxed) {
        return;
    }
    watch_result(engine, memory, layout, Some(root), serial);
}

/// `serial` is the frame hook's match count, which it moved before this watch runs in the pass a match starts.
fn watch_result(engine: &Mutex<Engine>, memory: &InProcessMemory, layout: &Layout, root: Option<usize>, serial: u32) {
    let (taken, decided, seen) = {
        let record = match_record();
        (record.taken, record.decided, record.victory)
    };
    let current = root.and_then(|root| {
        let mut states = [0u8; 8];
        memory.read_into(root.checked_add(layout.bwgame.player_victory_status_offset)?, &mut states).ok()?;
        Some(states)
    });
    let changed = current.is_some_and(|states| states != seen);
    if taken && (decided || !changed) {
        return;
    }
    let mut engine = crate::lock(engine);
    engine.set_match_serial(Some(serial));
    crate::give_read_inputs(&mut engine);
    let Ok(frame) = crate::events::acquire_with(&mut engine, source::PLAYERS | source::GAME) else { return };
    drop(engine);
    let mut record = match_record();
    let known = (record.taken, record.decided);
    if let Some(states) = current {
        record.victory = states;
    }
    if !record.taken {
        if let Some(names) = read_names(&frame) {
            record.names = names;
            record.taken = true;
        }
    }
    if !record.decided {
        match local_row(&frame).map(|row| frame.players.victory[row]) {
            Some(victory_status::WON) => (record.won, record.decided) = (true, true),
            Some(victory) if victory_status::is_defeat(victory) => record.decided = true,
            _ => {}
        }
    }
    if (record.taken, record.decided) != known {
        publish(&record);
    }
}

/// The C runtime's `strftime` on the local time, as the official server calls it. An invalid conversion is ignored, not fatal.
pub(crate) fn local_strftime(format: &str) -> String {
    #[repr(C)]
    struct Tm([i32; 9]);
    type Handler = unsafe extern "C" fn(*const u16, *const u16, *const u16, u32, usize);
    extern "C" {
        fn _time64(time: *mut i64) -> i64;
        fn _localtime64_s(tm: *mut Tm, time: *const i64) -> i32;
        fn strftime(buffer: *mut u8, capacity: usize, format: *const u8, tm: *const Tm) -> usize;
        fn _set_invalid_parameter_handler(handler: Option<Handler>) -> Option<Handler>;
    }
    unsafe extern "C" fn ignore(_: *const u16, _: *const u16, _: *const u16, _: u32, _: usize) {}
    let Ok(format) = std::ffi::CString::new(format) else { return String::new() };
    let mut buffer = [0u8; 260];
    unsafe {
        let now = _time64(std::ptr::null_mut());
        let mut tm = Tm([0; 9]);
        if _localtime64_s(&mut tm, &now) != 0 {
            return String::new();
        }
        let previous = _set_invalid_parameter_handler(Some(ignore));
        let written = strftime(buffer.as_mut_ptr(), buffer.len(), format.as_ptr().cast(), &tm);
        _set_invalid_parameter_handler(previous);
        String::from_utf8_lossy(&buffer[..written]).into_owned()
    }
}

pub(crate) fn log(text: &str) {
    let Some(directory) = ini::game_directory() else { return };
    let file = std::fs::OpenOptions::new().create(true).append(true).open(directory.join("bwrapi.log"));
    if let Ok(mut file) = file {
        let _ = file.write_all(format!("{text}\n").as_bytes());
    }
}

/// Makes the log this game's own before anything is written to it: the folder is named by the process number, and a
/// game that ran under the same number may have left a log in it.
pub(crate) fn start_log() {
    if let Some(directory) = ini::game_folder() {
        drop_log(&directory);
    }
}

fn drop_log(directory: &Path) {
    let _ = std::fs::remove_file(directory.join("bwrapi.log"));
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNKNOWN: u8 = u8::MAX;

    /// Rows of (id, race, lobby race, player type, participating), all enemies, on a map titled "Map".
    fn match_frame(local: u8, rows: &[(u8, u8, u8, u8, u8)]) -> Frame {
        let mut frame = Frame::default();
        frame.local_player = local;
        let players = &mut frame.players;
        for (id, race, lobby_race, player_type, participating) in rows.iter().copied() {
            players.id.push(id);
            players.race.push(race);
            players.lobby_race.push(lobby_race);
            players.player_type.push(player_type);
            players.participating.push(participating);
            players.left_game.push(0);
            players.victory.push(0);
            players.allies.push(0);
            let name = players.add_text(&format!("p{id}"));
            players.name.push(name);
        }
        let title = frame.game.add_text("Map");
        frame.game.map_title.push(title);
        frame
    }

    #[test]
    fn a_player_who_picked_random_is_unknown_in_the_names_and_a_fixed_pick_shows_its_race() {
        let frame = match_frame(2, &[(0, 0, 6, 1, 1), (2, 1, 6, 2, 1), (3, 2, 2, 1, 1)]);
        let names = read_names(&frame).unwrap();
        assert_eq!((names.bot_race.as_str(), names.enemies_races.as_str()), ("U", "UP"));
        assert_eq!(names.enemies_names, "CompComp");

        let frame = match_frame(0, &[(0, 1, 1, 2, 1), (1, 2, 2, 1, 1), (2, 0, 6, 1, 1)]);
        let names = read_names(&frame).unwrap();
        assert_eq!((names.bot_race.as_str(), names.enemies_races.as_str()), ("T", "PU"));
    }

    #[test]
    fn a_name_is_cut_at_a_byte_count_without_splitting_a_character() {
        assert_eq!(first_bytes("abcdefgh", 6), "abcdef");
        assert_eq!(first_bytes("abc", 6), "abc");
        // Six bytes hold two Korean syllables of three; a cut in the middle of a third drops it.
        assert_eq!(first_bytes("가나다라", 6), "가나");
        assert_eq!(first_bytes("가나다라", 8), "가나");
        assert_eq!(first_bytes("ab가나", 6), "ab가");
    }

    #[test]
    fn an_unknown_lobby_race_shows_the_race_and_an_observer_is_left_out() {
        let frame = match_frame(0, &[(0, 1, 1, 2, 1), (1, 0, UNKNOWN, 1, 1), (2, 2, 2, 2, 0)]);
        let names = read_names(&frame).unwrap();
        assert_eq!((names.enemies_names.as_str(), names.enemies_races.as_str()), ("Comp", "Z"));
    }

    #[test]
    fn the_log_of_a_game_that_had_this_process_number_is_dropped() {
        let directory = std::env::temp_dir().join(format!("bwrapi-log-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("bwrapi.log");
        std::fs::write(&path, "the line of a game that had this process number before\n").unwrap();
        drop_log(&directory);
        assert!(!path.exists());
        drop_log(&directory);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
