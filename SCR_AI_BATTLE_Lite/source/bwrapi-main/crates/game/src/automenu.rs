use std::path::PathBuf;
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Release},
};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bwrapi_engine::lobby::SLOTS;
use bwrapi_layout::Layout;
use bwrapi_memory::InProcessMemory;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CHAR};

use crate::battlenet::{self, Driver};
use crate::config::Race;
use crate::dialog::Dialogs;
use crate::ini;
use crate::mapfile::FileKind;
pub(crate) use crate::menu_flow::Network;
use crate::menu_flow::{self, Act, CreateStep, Deadline, Front, Kind, LobbyStep, Phase, Popup, Seen, Want, RECOVER};
use crate::random::{CrtRand, Mt19937};
use crate::screen::{self, controls::create::SLOT_COMBO, Screen};

mod config;
mod connect;
mod create;
mod lobby;
mod maps;
use config::{Config, MapOrder};
use lobby::{plan_move, LobbyRun, Seats, ShownLobby, REJOINS};
use maps::{listed_name, map_engine, shared_folder, Saved};

pub(crate) use lobby::{Lobby, Moved, Progress, SlotKind, SlotWish};

pub(crate) use maps::{map_file, Maps};

/// A press runs the control's handler, past the game's own input, and no screen shows when it has finished opening: a
/// screen is pressed once it has stood this long.
const SETTLE: Duration = Duration::from_millis(1500);
/// The host starts once its start button stood enabled, and the lobby's slots unchanged, this long: the game enables the
/// button once it has added a joined player, and the player's own first requests, such as a move to an observer slot,
/// come after that.
const LOBBY_SETTLE: Duration = Duration::from_secs(3);
/// The same limit as BWAPI.
const MAX_MAP_FAILURES: u32 = 50;
/// The game's player name field: 24 bytes of name and its NUL.
const CHARACTER_BYTES: usize = 24;
const NEW_CHARACTER: &str = "bwapi";
const EMPTY_CHARACTER: &str = "empty";
/// What the new-ID popup keeps of a typed name besides ASCII letters and digits; it drops `- & + ^` and garbles the rest.
const CHARACTER_PUNCTUATION: &str = " _.!#$%'(),@[]`{}~";
/// The map list's root folder as the game's label shows it.
const MAP_ROOT: &str = "Maps";
const SHARED_FOLDER: &str = "BWRAPI";

struct Menu {
    config: Config,
    maps: Maps,
    draw: Mt19937,
    failures: u32,
    phase: Phase,
    front: Front,
    /// The races a random choice drew, once per configuration.
    picked: Picked,
    /// The directory, the file in it and the name the copy in the BWRAPI folder takes.
    copy: Option<(PathBuf, String, String)>,
    instance: usize,
    seats: Seats,
    run: Option<LobbyRun>,
    saved: Option<Saved>,
    /// The lobby commands of the step, sent once the lock is released: the game's code can handle the next menu message
    /// inside them and come back here.
    deferred: Vec<Send>,
    /// The last failure written to the log, which a setting-driven menu has no request to report to.
    logged: String,
    /// The last press that opened a network lobby created a game, not a join: a game whose `bwapi.ini` names a map joins too.
    hosting: bool,
    /// The character name typed into the new-ID popup and not yet chosen on the login screen.
    typed: Option<String>,
}

enum Send {
    Drop(u32),
    Command(Vec<u8>),
}

#[derive(Default)]
struct Picked {
    own: Option<u32>,
    enemy: [Option<u32>; 8],
}

static MENU: Mutex<Option<Menu>> = Mutex::new(None);
static ENABLED: AtomicBool = AtomicBool::new(false);
static COPY_PENDING: AtomicBool = AtomicBool::new(false);

fn menu() -> std::sync::MutexGuard<'static, Option<Menu>> {
    crate::lock(&MENU)
}

pub(crate) fn configure(instance: usize, seed: Option<i32>) {
    let config = Config::load(instance);
    let scanned = scan_if_new(&config);
    menu().get_or_insert_with(|| Menu::new(instance, seed)).configure(config, scanned);
}

/// The settings are read again at every match start and end; a match end also draws the next map.
pub(crate) fn reload(match_ended: bool) {
    let config = Config::load(ini::instance_number());
    let scanned = scan_if_new(&config);
    if let Some(menu) = menu().as_mut() {
        menu.configure(config, scanned);
        if match_ended && menu.run.is_none() {
            menu.choose_new_map();
        }
    }
}

fn scan_if_new(config: &Config) -> Option<Maps> {
    let current = menu().as_ref().map(|menu| menu.saved.as_ref().map_or(&menu.maps, |saved| &saved.maps).source.clone());
    (current.as_deref() != Some(config.map.as_str())).then(|| Maps::scan(&config.map))
}

pub(crate) fn copy_chosen() {
    if !COPY_PENDING.swap(false, Acquire) {
        return;
    }
    let Some(job) = menu().as_ref().and_then(|menu| menu.copy.clone()) else { return };
    std::thread::spawn(move || {
        let copied = shared_folder()
            .ok_or_else(|| std::io::Error::other("the Documents folder is unknown"))
            .and_then(|to| std::fs::create_dir_all(&to).and_then(|()| std::fs::copy(job.0.join(&job.1), to.join(&job.2))));
        if let Some(menu) = menu().as_mut().filter(|menu| menu.copy.as_ref() == Some(&job)) {
            menu.copy = None;
            if let Err(error) = copied {
                menu.copy_failed(format!("{} could not be copied into the BWRAPI map folder: {error}", job.1));
            }
        }
    });
}

pub(crate) fn active() -> bool {
    ENABLED.load(Acquire)
}

pub(crate) fn begin_lobby(lobby: Lobby, scanned: Maps) -> Result<(), String> {
    let mut guard = menu();
    let menu = guard.get_or_insert_with(|| Menu::new(ini::instance_number(), None));
    menu.begin_lobby(lobby, scanned)
}

/// The lobby the game shows becomes the one the requests act on, whoever opened it: the one a request opened stays as it
/// stands, and another is taken as the game shows it.
pub(crate) fn open_lobby(memory: &InProcessMemory, layout: &Layout) -> Result<(), String> {
    let dialogs = Dialogs::new(memory, layout);
    let shown = ShownLobby::of(&dialogs, &see(&dialogs), memory, layout).ok_or("no lobby is open")?;
    let mut guard = menu();
    let menu = guard.get_or_insert_with(|| Menu::new(ini::instance_number(), None));
    if menu.run.as_ref().is_none_or(|run| run.lobby_screen != Some(shown.screen)) {
        menu.take_lobby(shown);
    }
    Ok(())
}

pub(crate) fn lobby_progress() -> Option<(Progress, bool)> {
    menu().as_ref()?.run.as_ref().map(|run| (run.progress(), run.go))
}

pub(crate) fn lobby_view() -> Option<[(u8, u8); SLOTS]> {
    let guard = menu();
    let menu = guard.as_ref()?;
    menu.run.as_ref().map(|_| menu.seats.shown)
}

pub(crate) fn clear_lobby_failure() {
    if let Some(menu) = menu().as_mut() {
        if let Phase::Lobby { step, .. } = &mut menu.phase {
            if matches!(step, LobbyStep::Starting) {
                *step = LobbyStep::Ready;
            }
        }
        if let Some(run) = menu.run.as_mut() {
            run.error = None;
            run.go = false;
        }
    }
}

pub(crate) fn set_driving(driving: bool) {
    if let Some(run) = menu().as_mut().and_then(|menu| menu.run.as_mut()) {
        run.driving = driving;
    }
}

/// True when the player left a lobby that stood as asked.
pub(crate) fn watch_lobby(memory: &InProcessMemory, layout: &Layout, outside_match: bool) -> bool {
    let Some(mut guard) = crate::try_lock(&MENU) else { return false };
    let Some(menu) = guard.as_mut() else { return false };
    if matches!(menu.phase, Phase::BackingOut) {
        return false;
    }
    let Some(run) = menu.run.as_mut() else { return false };
    let seen = see(&Dialogs::new(memory, layout));
    let lobby = match run.lobby.network {
        Network::SinglePlayer => seen.addr(Screen::Create).filter(|_| seen.single_create),
        _ => seen.addr(Screen::Chat),
    };
    if let Some(lobby) = lobby {
        if run.ready {
            run.lobby_screen = Some(lobby);
        }
        return false;
    }
    if !outside_match || !menu_flow::left(run.lobby_screen, &seen) {
        return false;
    }
    menu.end_lobby();
    true
}

pub(crate) fn set_slot(memory: &InProcessMemory, layout: &Layout, slot: usize, wish: SlotWish) -> Result<(), String> {
    let local = bwrapi_engine::lobby::open_local_slot(memory, layout);
    let mut guard = menu();
    let menu = guard.as_mut().ok_or("no lobby is open")?;
    menu.set_slot(slot, wish, local)
}

/// Sends the move of the player in slot `from` toward slot `to`; the slots are no longer wishes of `set_slot`.
pub(crate) fn move_player(memory: &InProcessMemory, layout: &Layout, from: usize, to: usize) -> Result<Moved, String> {
    let mut guard = menu();
    let menu = guard.as_mut().filter(|menu| menu.run.is_some()).ok_or("no lobby is open")?;
    let network = menu.run.as_ref().map_or(Network::SinglePlayer, |run| run.lobby.network);
    let seats = bwrapi_engine::lobby::seats(memory, layout).ok_or("the game shows no player table")?;
    let local = bwrapi_engine::lobby::local_slot(memory, layout);
    let (command, moved) = plan_move(network, &seats, local, from, to)?;
    menu.seats.asked[from] = false;
    menu.seats.asked[to] = false;
    drop(guard);
    crate::commands::lobby_command(memory, layout, &command);
    Ok(moved)
}

pub(crate) fn start_lobby() -> Result<(), String> {
    let mut guard = menu();
    let run = guard.as_mut().and_then(|menu| menu.run.as_mut()).ok_or("no lobby is open")?;
    run.go = true;
    Ok(())
}

pub(crate) fn cancel_lobby() {
    let mut guard = menu();
    let menu = guard.get_or_insert_with(|| Menu::new(ini::instance_number(), None));
    menu.cancel_lobby();
}

pub(crate) fn stop_cancelling() {
    if let Some(menu) = menu().as_mut().filter(|menu| matches!(menu.phase, Phase::BackingOut)) {
        menu.phase = Phase::Walking;
    }
}

pub(crate) fn end_lobby() {
    if let Some(menu) = menu().as_mut() {
        menu.end_lobby();
    }
}

pub(crate) fn lobby_map() -> String {
    menu().as_ref().map(|menu| menu.maps.chosen.clone()).unwrap_or_default()
}

/// Whether the lobby's chosen file is a replay, as its content tells.
pub(crate) fn lobby_plays_replay() -> bool {
    menu().as_ref().is_some_and(|menu| menu.maps.chosen_kind == FileKind::Replay)
}

pub(crate) fn step(memory: &InProcessMemory, layout: &Layout, window: HWND, in_match: bool) {
    if in_match {
        return;
    }
    // The state is locked while the step is decided; its presses run after the lock is released, because a press runs the
    // game's code, which can handle the next menu message inside it and come back here.
    let Some(mut guard) = crate::try_lock(&MENU) else { return };
    let Some(menu) = guard.as_mut() else { return };
    if menu.run.as_ref().is_some_and(|run| !run.driving) {
        return;
    }
    if !menu.config.enabled() || menu.failures > MAX_MAP_FAILURES {
        return;
    }
    let dialogs = Dialogs::recording(memory, layout);
    menu.run(&dialogs, memory, layout, window);
    let plan = dialogs.take_plan();
    let sends = std::mem::take(&mut menu.deferred);
    drop(guard);
    for send in sends {
        match send {
            Send::Drop(storm) => crate::commands::lobby_drop(memory, layout, storm),
            Send::Command(command) => crate::commands::lobby_command(memory, layout, &command),
        }
    }
    Dialogs::new(memory, layout).perform(&plan);
}

fn see(dialogs: &Dialogs) -> Seen {
    let mut seen = Seen { open: Vec::new(), single_create: false, popup_ok: None, stranger: None };
    for dialog in dialogs.list() {
        let name = dialogs.name(dialog);
        match Screen::named(&name) {
            Some(screen) => seen.open.push((screen, dialog)),
            None => {
                seen.stranger.get_or_insert((name, dialog));
            }
        }
    }
    if let Some(create) = seen.addr(Screen::Create) {
        seen.single_create = dialogs.child(create, SLOT_COMBO).is_some();
    }
    if let Some((position, popup)) = seen.popup() {
        seen.popup_ok = dialogs.child(popup, screen::POPUPS[position].1).filter(|button| dialogs.is_visible(*button));
    }
    seen
}

enum Tick {
    Idle,
    Try,
    Chosen,
    Failed,
}

impl Menu {
    fn new(instance: usize, seed: Option<i32>) -> Self {
        Self {
            config: Config::default(),
            maps: Maps::default(),
            draw: map_engine(seed),
            failures: 0,
            phase: Phase::Walking,
            front: Front::new(Instant::now()),
            picked: Picked::default(),
            copy: None,
            instance,
            seats: Seats::new(Config::default().slots(&Picked::default())),
            run: None,
            saved: None,
            deferred: Vec::new(),
            logged: String::new(),
            hosting: false,
            typed: None,
        }
    }

    fn configure(&mut self, config: Config, scanned: Option<Maps>) {
        if let Some(saved) = self.saved.as_mut() {
            if let Some(maps) = scanned {
                saved.maps = maps;
            }
            saved.config = config;
        } else {
            ENABLED.store(config.enabled(), Release);
            self.reload(config, scanned);
        }
    }

    fn reload(&mut self, config: Config, maps: Option<Maps>) {
        self.failures = 0;
        let mut changed = false;
        if let Some(maps) = maps.filter(|maps| maps.source != self.maps.source) {
            self.maps = maps;
            changed = true;
        }
        if self.maps.iteration != config.iteration {
            self.maps.iteration = config.iteration;
            self.maps.cursor = 0;
            changed = true;
        }
        self.config = config;
        // BWAPI draws the races with the C runtime's rand, which it seeds with the tick count each time it reads the settings.
        let mut rand = CrtRand::new(unsafe { GetTickCount() });
        let mut pick = |race: Race| race.pick(|count| rand.next() % count);
        self.picked.own = self.config.race.map(&mut pick);
        for slot in 1..8 {
            self.picked.enemy[slot] = self.config.enemy_races[slot].map(&mut pick);
        }
        self.seats = Seats::new(self.config.slots(&self.picked));
        if changed {
            self.choose_new_map();
        }
    }

    fn choose_new_map(&mut self) {
        let maps = &mut self.maps;
        if maps.pool.is_empty() {
            return;
        }
        let index = match maps.iteration {
            Some(MapOrder::Random) => self.draw.sample_one(maps.pool.len()),
            Some(MapOrder::Sequence) => {
                if maps.cursor >= maps.pool.len() {
                    maps.cursor = 0;
                }
                maps.cursor += 1;
                maps.cursor - 1
            }
            None => return,
        };
        let (file, kind) = maps.pool[index].clone();
        maps.chosen = if maps.outside.is_some() { listed_name(&file, kind) } else { file.clone() };
        maps.chosen_kind = kind;
        self.copy = maps.outside.clone().map(|directory| (directory, file, maps.chosen.clone()));
        COPY_PENDING.store(self.copy.is_some(), Release);
        self.restart_pick();
    }

    fn restart_pick(&mut self) {
        if let Phase::Creating { step, opened_from, .. } = &mut self.phase {
            *step = CreateStep::Climb;
            *opened_from = None;
        }
    }

    fn fail(&mut self, reason: String) {
        if matches!(self.phase, Phase::Battle { .. }) {
            self.phase = Phase::Walking;
        }
        match self.run.as_mut() {
            Some(run) => run.fail(reason),
            None => self.log_once(reason),
        }
    }

    fn log_once(&mut self, reason: String) {
        if self.logged != reason {
            crate::bwapi::log(&format!("auto_menu: {reason}"));
            self.logged = reason;
        }
    }

    fn hosts(&self) -> bool {
        self.hosting
    }

    fn new_name(&self) -> &str {
        match self.config.character.as_str() {
            "FIRST" => NEW_CHARACTER,
            "" => EMPTY_CHARACTER,
            name => name,
        }
    }

    fn creating(&self) -> bool {
        !self.maps.source.is_empty()
    }

    fn want(&self) -> Want {
        Want {
            single: self.config.single_player(),
            request: self.run.as_ref().map(|run| (run.lobby.network, run.lobby.battle_net_entry)),
            creating: self.creating(),
            rejoins_left: self.run.as_ref().map_or(0, |run| run.rejoins_left),
            refused: self.run.as_ref().is_some_and(|run| run.refused),
            errored: self.run.as_ref().is_some_and(|run| run.error.is_some()),
            restarts: self.config.restarts(),
            host_ready: !self.maps.chosen.is_empty() && self.copy.is_none(),
        }
    }

    fn enter(&mut self, kind: Kind, now: Instant) {
        if kind != self.phase.kind() {
            if let Some(phase) = Phase::enter(kind, self.instance, now) {
                self.phase = phase;
            }
        }
    }

    fn run(&mut self, dialogs: &Dialogs, memory: &InProcessMemory, layout: &Layout, window: HWND) {
        let now = Instant::now();
        let seen = see(dialogs);
        if let Some(run) = self.run.as_mut() {
            run.ready = false;
            run.refused &= seen.popup().is_some();
        }
        if let Phase::Battle { driver } = &self.phase {
            driver.show_password(seen.has(Screen::Password));
        }
        if let Some(reason) = match &self.phase {
            Phase::Battle { driver } => driver.failure(),
            _ => None,
        } {
            self.fail(reason);
        }
        let want = self.want();
        let (kind, act) = menu_flow::next(self.phase.kind(), &seen, &want);
        self.enter(kind, now);
        if !matches!(act, Act::BackOut) {
            if let Some((_, dialog)) = seen.front(&want) {
                self.front.watch(dialog, now);
            }
        }
        match act {
            Act::Wait => {}
            Act::BackOut => self.cancel_step(dialogs, &seen, now),
            Act::Press { screen, button, settle, then } => {
                if let Some(dialog) = seen.addr(screen) {
                    if self.front.settled(dialog, settle.wait(SETTLE), now) {
                        self.enter(then, now);
                        if let Some(control) = dialogs.child(dialog, button) {
                            dialogs.press(control);
                        }
                    }
                }
            }
            Act::NewName => {
                if self.config.character != "WAIT" && seen.addr(Screen::NewName).is_some_and(|dialog| self.front.settled(dialog, SETTLE, now)) {
                    if let Some(name) = self.typed.clone() {
                        self.fail(format!("the game did not create the character {name}: its new-ID popup stayed open"));
                        return;
                    }
                    let name = self.new_name().to_owned();
                    post_text(window, &name);
                    post_char(window, 0x0d);
                    post_char(window, 0x0d);
                    self.typed = Some(name);
                }
            }
            Act::Popup { how, then } => self.popup(dialogs, &seen, how, then, now),
            Act::Login => {
                if let Some(dialog) = seen.addr(Screen::Login) {
                    self.login(dialogs, dialog, now);
                }
            }
            Act::Connection => {
                if let Some(dialog) = seen.addr(Screen::ConnSel) {
                    self.connection(dialogs, dialog, now);
                }
            }
            Act::ConnectionEnded => {
                if seen.addr(Screen::ConnSel).is_some_and(|dialog| self.front.settled(dialog, SETTLE, now)) {
                    self.enter(Kind::Walking, now);
                    let network = if self.config.battle_net { "the Battle.net sign-in" } else { "the local network" };
                    self.fail(format!("{network} ended on the connection screen without connecting"));
                }
            }
            Act::Stuck => {
                if let Some((name, dialog)) = &seen.stranger {
                    if self.front.settled(*dialog, SETTLE, now) && crate::lobby::in_menus(memory, layout) {
                        self.fail(format!("the menu is on a screen this request cannot leave: {name}"));
                    }
                }
            }
            Act::GameList => {
                if let Some(dialog) = seen.addr(Screen::GameSel) {
                    self.game_list(dialogs, dialog, now);
                }
            }
            Act::Create => {
                if let Some(dialog) = seen.addr(Screen::Create) {
                    self.create_screen(dialogs, dialog, now);
                }
            }
            Act::Lobby => {
                if let Some(dialog) = seen.addr(Screen::Chat) {
                    self.lobby(dialogs, memory, layout, dialog, now);
                }
            }
            Act::Host => {
                if let Some(run) = self.run.as_ref() {
                    let driver =
                        Driver::host(run.lobby.game_type, run.lobby.settings.clone(), self.maps.chosen.clone(), self.maps.folders.clone(), MAP_ROOT);
                    self.phase = Phase::Battle { driver };
                    self.hosting = true;
                }
            }
            Act::Join => {
                if let Some(run) = self.run.as_ref() {
                    self.phase = Phase::Battle {
                        driver: Driver::join(run.lobby.game.clone(), run.lobby.settings.password.clone(), run.rejoins_left < REJOINS),
                    };
                    self.hosting = false;
                }
            }
        }
    }

    fn popup(&mut self, dialogs: &Dialogs, seen: &Seen, how: Popup, then: Kind, now: Instant) {
        let (Some((position, popup)), Some(button)) = (seen.popup(), seen.popup_ok) else { return };
        if !self.front.settled(popup, SETTLE / 3, now) {
            return;
        }
        let (name, ok) = screen::POPUPS[position];
        let text = dialogs.message(popup, ok);
        let refused = matches!(how, Popup::Rejoin)
            && matches!(&self.phase, Phase::Battle { driver } if battlenet::is_refusal(&text, driver.refusal().as_deref()));
        let (how, then) = if refused { (Popup::Fail, self.phase.kind()) } else { (how, then) };
        self.enter(then, now);
        match how {
            Popup::Rejoin => {
                if let Some(run) = self.run.as_mut() {
                    if !run.refused {
                        run.refused = true;
                        run.rejoins_left = run.rejoins_left.saturating_sub(1);
                    }
                }
            }
            Popup::Fail => {
                self.fail(if text.is_empty() { format!("the game showed a {name} message") } else { text });
                if let Phase::Lobby { step, .. } = &mut self.phase {
                    if matches!(step, LobbyStep::Starting) {
                        *step = LobbyStep::Ready;
                    }
                }
            }
            Popup::Chat => {
                if let Phase::Lobby { step, deadline, .. } = &mut self.phase {
                    *step = LobbyStep::Recovering;
                    *deadline = Deadline::start(RECOVER, now);
                }
            }
            Popup::Create => {
                self.failures += 1;
                self.log_once(format!("the game refused the map {}: {text}", self.maps.chosen));
                self.choose_new_map();
            }
            Popup::List | Popup::Plain => {}
        }
        dialogs.press(button);
    }

    fn cancel_step(&mut self, dialogs: &Dialogs, seen: &Seen, now: Instant) {
        if seen.has(Screen::SignIn) {
            return;
        }
        let Some((screen, cancel)) = screen::BACK_OUT.into_iter().find(|(screen, _)| seen.has(*screen)) else {
            if let Some(run) = self.run.as_mut() {
                run.ready = true;
            }
            return;
        };
        if let Some((_, popup)) = seen.popup() {
            if let Some(button) = seen.popup_ok.filter(|_| self.front.settled(popup, SETTLE / 3, now)) {
                dialogs.press(button);
            }
            return;
        }
        let Some(dialog) = seen.addr(screen) else { return };
        if self.front.settled(dialog, SETTLE / 2, now) {
            if let Some(button) = dialogs.child(dialog, cancel) {
                dialogs.press(button);
            }
        }
    }
}

fn post_char(window: HWND, code: usize) {
    unsafe { PostMessageW(window, WM_CHAR, code, 0) };
}

fn post_text(window: HWND, text: &str) {
    for unit in text.encode_utf16() {
        post_char(window, usize::from(unit));
    }
}

#[cfg(test)]
mod tests {
    use crate::automenu::config::{Config, MapOrder};
    use crate::automenu::maps::Maps;
    use crate::mapfile::FileKind;
    use crate::random::Mt19937;

    use super::*;

    fn pool_of(count: usize) -> Maps {
        let pool = (0..count).map(|at| (format!("m{at}.scx"), FileKind::Map)).collect();
        Maps { source: "maps\\*.scx".to_owned(), pool, ..Maps::default() }
    }

    fn config_of(iteration: MapOrder) -> Config {
        Config { map: "maps\\*.scx".to_owned(), iteration: Some(iteration), ..Config::default() }
    }

    fn chosen_after_each_end(menu: &mut Menu, matches: usize) -> Vec<String> {
        (0..matches)
            .map(|_| {
                menu.choose_new_map();
                menu.maps.chosen.clone()
            })
            .collect()
    }

    #[test]
    fn the_first_map_is_drawn_once_when_the_settings_are_first_read() {
        let mut menu = Menu::new(1, Some(77));
        menu.reload(config_of(MapOrder::Sequence), Some(pool_of(3)));
        assert_eq!(menu.maps.chosen, "m0.scx");
        assert_eq!(chosen_after_each_end(&mut menu, 4), ["m1.scx", "m2.scx", "m0.scx", "m1.scx"]);
    }

    #[test]
    fn an_unchanged_setting_draws_nothing_and_a_changed_one_draws_once() {
        let mut menu = Menu::new(1, Some(77));
        menu.reload(config_of(MapOrder::Sequence), Some(pool_of(3)));
        menu.reload(config_of(MapOrder::Sequence), Some(pool_of(3)));
        assert_eq!(menu.maps.chosen, "m0.scx");
        menu.reload(config_of(MapOrder::Random), None);
        let mut engine = Mt19937::new(77);
        assert_eq!(menu.maps.chosen, format!("m{}.scx", engine.sample_one(3)));
    }

    #[test]
    fn random_draws_one_sample_per_pick_from_the_seeded_engine() {
        let mut menu = Menu::new(1, Some(5489));
        menu.reload(config_of(MapOrder::Random), Some(pool_of(7)));
        let mut engine = Mt19937::new(5489);
        let expected: Vec<String> = (0..4).map(|_| format!("m{}.scx", engine.sample_one(7))).collect();
        let mut drawn = vec![menu.maps.chosen.clone()];
        drawn.extend(chosen_after_each_end(&mut menu, 3));
        assert_eq!(drawn, expected);
    }

    #[test]
    fn an_empty_pool_draws_nothing_and_a_pool_of_one_always_gives_it() {
        let mut menu = Menu::new(1, Some(5489));
        menu.reload(config_of(MapOrder::Random), Some(pool_of(0)));
        assert!(menu.maps.chosen.is_empty());
        menu.reload(config_of(MapOrder::Random), Some(Maps { source: "other".to_owned(), ..pool_of(1) }));
        assert_eq!(chosen_after_each_end(&mut menu, 3), ["m0.scx"; 3]);
    }
}
