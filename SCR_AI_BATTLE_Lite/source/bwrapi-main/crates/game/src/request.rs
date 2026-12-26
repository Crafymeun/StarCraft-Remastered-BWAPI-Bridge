//! A request ends only once its effect shows in the game.
//! The menus do one thing at a time: the requests that drive them run one after another, in the order they came, and a
//! request that needs no menus runs beside them.
//! A message the game puts up while a request runs is copied into the request's failure and closed.

use std::collections::VecDeque;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use bwrapi_engine::lobby::PLAYER_SLOTS;
use bwrapi_engine::stage::{self, stage_flag};
use bwrapi_engine::tables::source;
use bwrapi_engine::Engine;
use bwrapi_layout::Layout;
use bwrapi_memory::{InProcessMemory, ProcessMemory};

use crate::automenu::{self, Lobby, Maps, Moved, Network, Progress, SlotKind, SlotWish};
use crate::battlenet::Settings;
use crate::dialog::{Act, Dialogs};
use crate::elapsed_ms;
use crate::ini;
use crate::mailbox::{self, kind, lobby_state, network, state, Mailbox, Request};

const STEP_MS: u64 = 40;

struct Running {
    id: u64,
    request: Request,
    begun: bool,
    since: Option<Instant>,
    checked: Instant,
    saved_before: Option<SystemTime>,
    probe: Option<std::thread::JoinHandle<Option<SystemTime>>>,
    scan: Option<std::thread::JoinHandle<Maps>>,
    write: Option<std::thread::JoinHandle<Result<(), String>>>,
    moved: Option<Moved>,
    setup: Option<crate::direct::Setup>,
}

impl Running {
    fn new(id: u64, request: Request) -> Self {
        Self {
            id,
            request,
            begun: false,
            since: None,
            checked: Instant::now(),
            saved_before: None,
            write: None,
            probe: None,
            scan: None,
            moved: None,
            setup: None,
        }
    }

    fn loading(&self) -> bool {
        self.setup.as_ref().is_some_and(crate::direct::Setup::loading)
    }
}

/// Whether a request drives the menus.
fn drives_menus(kind: u32) -> bool {
    matches!(kind, kind::CREATE | kind::SET_SLOT | kind::MOVE | kind::START | kind::CANCEL | kind::MATCH | kind::PRESS | kind::SELECT)
}

/// The request that has the menus, those waiting for them in the order they came, and those that run beside them.
struct Requests {
    menus: Option<Running>,
    waiting: VecDeque<(u64, Request)>,
    beside: Vec<Running>,
}

impl Requests {
    /// A cancel ends the request that has the menus and those waiting for them, except a match that is loading, which
    /// nothing takes back.
    fn take_in(&mut self, mailbox: &Mailbox, id: u64, request: Request) {
        if !drives_menus(request.kind) {
            self.beside.push(Running::new(id, request));
            return;
        }
        if request.kind == kind::CANCEL {
            if self.menus.as_ref().is_some_and(Running::loading) {
                mailbox.finish(id, state::FAILED, "the match is already loading");
                return;
            }
            for (cancelled, _) in self.waiting.drain(..) {
                mailbox.finish(cancelled, state::FAILED, "cancelled");
            }
            if let Some(old) = self.menus.take() {
                mailbox.finish(old.id, state::FAILED, "cancelled");
            }
        }
        self.waiting.push_back((id, request));
    }

    fn busy(&self) -> bool {
        self.menus.is_some() || !self.waiting.is_empty() || !self.beside.is_empty()
    }
}

const MAP_WAIT: Duration = Duration::from_secs(4);
/// A move is sent once, since a swap sent again would swap back; it waits as long as the host's slot changes do.
const MOVE_WAIT: Duration = Duration::from_secs(10);
/// How often a release that waits for a match's end looks at the game.
const RELEASE_WATCH_MS: u64 = 250;

static REQUESTS: Mutex<Requests> = Mutex::new(Requests { menus: None, waiting: VecDeque::new(), beside: Vec::new() });
/// Whether a request runs or waits, readable without its lock.
static BUSY: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn due(mailbox: &Mailbox) -> bool {
    let release = crate::direct::release_phase();
    let busy = mailbox.has_posted()
        || mailbox.block.lobby_state.load(Relaxed) != lobby_state::NONE
        || BUSY.load(Relaxed)
        || release == crate::direct::phase::ACTIVE;
    if !busy && release != crate::direct::phase::WAITING {
        return false;
    }
    let now = elapsed_ms();
    let wait = if busy { STEP_MS } else { RELEASE_WATCH_MS };
    if now.saturating_sub(ASKED.load(Relaxed)) < wait {
        return false;
    }
    ASKED.store(now, Relaxed);
    true
}

pub(crate) fn step(mailbox: &Mailbox, memory: &InProcessMemory, layout: &Layout, engine: &Mutex<Engine>, current: Option<stage::Stage>) {
    if !mailbox.has_posted()
        && !BUSY.load(Relaxed)
        && mailbox.block.lobby_state.load(Relaxed) == lobby_state::NONE
        && crate::direct::release_phase() == crate::direct::phase::NONE
    {
        return;
    }
    // The menu step's presses run the game's code, which can handle the next window message inside it and come back here:
    // that step is left for the one that is already running.
    let Some(mut requests) = crate::try_lock(&REQUESTS) else { return };
    while let Some((id, request)) = mailbox.take() {
        requests.take_in(mailbox, id, request);
    }
    // A release holds the menus until they stand as a request needs them: the next request waits meanwhile.
    if requests.menus.is_none() && crate::direct::release_phase() != crate::direct::phase::ACTIVE {
        requests.menus = requests.waiting.pop_front().map(|(id, request)| Running::new(id, request));
    }
    let outside_match = current.is_some_and(|s| s.stage != stage::kind::MATCH && s.stage != stage::kind::LOADING);
    let cancelling = requests.menus.as_ref().is_some_and(|running| running.request.kind == kind::CANCEL);
    if !cancelling && automenu::watch_lobby(memory, layout, outside_match) {
        if let Some(old) = requests.menus.take() {
            mailbox.finish(old.id, state::FAILED, "the lobby was left");
        }
    }
    let mut acts = Vec::new();
    let mut ended = Vec::new();
    let releasing = crate::direct::release(current, memory, layout, &mut acts);
    let menus = &mut requests.menus;
    if releasing {
        // The release drives the menus; no request takes a step there meanwhile.
    } else if menus.is_none() {
        if current.is_some_and(|s| s.stage == stage::kind::MATCH) && automenu::lobby_progress().is_some() {
            automenu::end_lobby();
        }
    } else if menus.as_ref().is_some_and(|running| matches!(running.request.kind, kind::PRESS | kind::SELECT)) {
        let finished = menus.take().expect("a running request");
        ended.push((finished.id, menu_act(&finished.request, memory, layout).map(|planned| acts = planned)));
    } else if let Some(outcome) = drive(menus.as_mut().expect("a running request"), current, engine, memory, layout, &mut acts) {
        ended.push((menus.take().map_or(0, |running| running.id), outcome));
    }
    requests.beside.retain_mut(|running| match drive(running, current, engine, memory, layout, &mut acts) {
        Some(outcome) => {
            ended.push((running.id, outcome));
            false
        }
        None => true,
    });
    // A reader that sees the outcome sees the lobby it left.
    if let Some(view) = automenu::lobby_view() {
        mailbox.block.set_slots(&view);
    }
    mailbox.block.set_lobby_state(match automenu::lobby_progress() {
        None => lobby_state::NONE,
        Some((_, true)) => lobby_state::STARTING,
        Some((Progress::Ready, false)) => lobby_state::READY,
        Some(_) => lobby_state::SETTING_UP,
    });
    for (id, outcome) in ended {
        match outcome {
            Ok(()) => mailbox.finish(id, state::OK, ""),
            Err(reason) => mailbox.finish(id, state::FAILED, &reason),
        }
    }
    automenu::set_driving(requests.menus.is_some() || releasing);
    BUSY.store(requests.busy(), Relaxed);
    // An event can open a screen whose own message loop runs inside it; the request is ended and the lock released first.
    drop(requests);
    Dialogs::new(memory, layout).perform(&acts);
}

/// `None` while the request goes on, else how it ended.
type Step = Option<Result<(), String>>;

/// What the game reports about where it is.
#[derive(Clone, Copy)]
struct At {
    in_menus: bool,
    images: bool,
    in_match: bool,
    loading: bool,
}

impl At {
    fn of(current: Option<stage::Stage>) -> Self {
        Self {
            in_menus: current.is_some_and(|s| s.stage == stage::kind::MENU),
            images: current.is_some_and(|s| s.flags & stage_flag::IMAGES_READY != 0),
            in_match: current.is_some_and(|s| s.stage == stage::kind::MATCH),
            loading: current.is_some_and(|s| s.stage == stage::kind::LOADING),
        }
    }

    fn began(self) -> bool {
        self.in_match || self.loading
    }
}

fn drive(
    running: &mut Running,
    current: Option<stage::Stage>,
    engine: &Mutex<Engine>,
    memory: &InProcessMemory,
    layout: &Layout,
    acts: &mut Vec<Act>,
) -> Step {
    let at = At::of(current);
    match running.request.kind {
        kind::CREATE => create(running, current, at),
        kind::SET_SLOT => set_slot(running, at, memory, layout),
        kind::MOVE => move_player(running, at, memory, layout),
        kind::START => start(running, at, engine, memory, layout),
        kind::CANCEL => cancel(running, at),
        kind::READ_FILE => read_file(running, memory, layout),
        kind::CONFIG => Some(crate::bwapi::apply(memory, layout)),
        kind::SAVE => save(running, current, memory, layout),
        kind::MATCH => crate::direct::drive(&mut running.setup, &running.request, current, memory, layout, acts),
        other => Some(Err(format!("unknown request kind {other}"))),
    }
}

fn create(running: &mut Running, current: Option<stage::Stage>, at: At) -> Step {
    if !running.begun {
        if let Some(reason) = unoffered(&running.request).map(str::to_owned).or_else(|| beyond_create_screen(&running.request)) {
            return Some(Err(reason));
        }
        // No request is taken before the game is ready.
        let starting = current.is_none_or(|s| s.stage == stage::kind::STARTUP) || (at.in_menus && !at.images);
        if starting {
            return None;
        }
        if at.began() {
            return Some(Err("a match is running".to_owned()));
        }
        let lobby = lobby_of(&running.request);
        let scan = running.scan.get_or_insert_with(|| {
            let map = lobby.map.clone();
            std::thread::spawn(move || Maps::scan(&map))
        });
        if !scan.is_finished() {
            return None;
        }
        let Ok(scanned) = running.scan.take()?.join() else {
            return Some(Err("the map folders could not be searched".to_owned()));
        };
        if let Err(reason) = automenu::begin_lobby(lobby, scanned) {
            return Some(Err(reason));
        }
        running.begun = true;
        return None;
    }
    if at.began() {
        automenu::end_lobby();
        return Some(Err("a match began before the lobby was ready".to_owned()));
    }
    match automenu::lobby_progress() {
        Some((Progress::Ready, _)) => Some(Ok(())),
        Some((Progress::Failed(reason), _)) => {
            automenu::end_lobby();
            Some(Err(reason))
        }
        Some((Progress::Working, _)) => None,
        None => Some(Err("the lobby was closed".to_owned())),
    }
}

fn set_slot(running: &mut Running, at: At, memory: &InProcessMemory, layout: &Layout) -> Step {
    if !running.begun {
        let set = automenu::open_lobby(memory, layout).and_then(|()| wish_of(&running.request));
        if let Err(reason) = set.and_then(|(slot, wish)| automenu::set_slot(memory, layout, slot, wish)) {
            return Some(Err(reason));
        }
        running.begun = true;
        return None;
    }
    if at.began() {
        automenu::end_lobby();
        return Some(Err("a match began before the slot changed".to_owned()));
    }
    match automenu::lobby_progress() {
        Some((Progress::Ready, _)) => Some(Ok(())),
        Some((Progress::Failed(reason), _)) => {
            automenu::clear_lobby_failure();
            Some(Err(reason))
        }
        Some((Progress::Working, _)) => None,
        None => Some(Err("the lobby was closed".to_owned())),
    }
}

fn move_player(running: &mut Running, at: At, memory: &InProcessMemory, layout: &Layout) -> Step {
    let (from, to) = (running.request.slot as usize, running.request.index as usize);
    let Some(moved) = running.moved else {
        match automenu::open_lobby(memory, layout).and_then(|()| automenu::move_player(memory, layout, from, to)) {
            Ok(moved) => running.moved = Some(moved),
            Err(reason) => return Some(Err(reason)),
        }
        running.since = Some(Instant::now());
        return None;
    };
    if at.began() {
        automenu::end_lobby();
        return Some(Err("a match began before the player moved".to_owned()));
    }
    if automenu::lobby_progress().is_none() {
        return Some(Err("the lobby was closed".to_owned()));
    }
    let seats = bwrapi_engine::lobby::seats(memory, layout).unwrap_or_default();
    if moved.shows(&seats, bwrapi_engine::lobby::local_slot(memory, layout)) {
        return Some(Ok(()));
    }
    running
        .since
        .is_some_and(|since| since.elapsed() > MOVE_WAIT)
        .then(|| Err(format!("the lobby did not move the player of slot {from} to slot {to}")))
}

fn start(running: &mut Running, at: At, engine: &Mutex<Engine>, memory: &InProcessMemory, layout: &Layout) -> Step {
    if !running.begun {
        if let Err(reason) = automenu::open_lobby(memory, layout).and_then(|()| automenu::start_lobby()) {
            return Some(Err(reason));
        }
        running.begun = true;
        return None;
    }
    if at.in_match {
        let since = *running.since.get_or_insert_with(Instant::now);
        return match played_map_is_requested(engine) {
            None if since.elapsed() > MAP_WAIT => {
                automenu::end_lobby();
                Some(Err("the map of the running match could not be read".to_owned()))
            }
            None => None,
            Some(true) => {
                automenu::end_lobby();
                Some(Ok(()))
            }
            Some(false) => {
                automenu::end_lobby();
                Some(Err("the match began on another map than the lobby's".to_owned()))
            }
        };
    }
    match automenu::lobby_progress() {
        Some((Progress::Failed(reason), _)) => {
            automenu::clear_lobby_failure();
            Some(Err(reason))
        }
        Some(_) => None,
        None => Some(Err("the lobby was closed".to_owned())),
    }
}

fn cancel(running: &mut Running, at: At) -> Step {
    if at.began() {
        if running.begun {
            automenu::stop_cancelling();
        }
        return Some(Err(if at.in_match { "a match is running" } else { "a match is starting" }.to_owned()));
    }
    if !running.begun {
        automenu::cancel_lobby();
        running.begun = true;
        return None;
    }
    match automenu::lobby_progress() {
        Some((Progress::Ready, _)) | None => {
            automenu::end_lobby();
            Some(Ok(()))
        }
        Some(_) => None,
    }
}

fn menu_act(request: &Request, memory: &InProcessMemory, layout: &Layout) -> Result<Vec<Act>, String> {
    let screen = mailbox::text_of(&request.game);
    let id = request.slot as i32;
    let dialogs = Dialogs::recording(memory, layout);
    let dialog = dialogs.find(&screen).ok_or_else(|| format!("the screen {screen} is not open"))?;
    let control =
        i16::try_from(id).ok().and_then(|id| dialogs.child(dialog, id)).ok_or_else(|| format!("the screen {screen} has no control {id}"))?;
    if dialogs.handler(control).is_none() {
        return Err(format!("control {id} of {screen} takes no event"));
    }
    if request.kind == kind::PRESS {
        if !dialogs.is_pressable(control) {
            return Err(format!("control {id} of {screen} takes no press"));
        }
        if dialogs.is_disabled(control) {
            return Err(format!("control {id} of {screen} is disabled"));
        }
        dialogs.press(control);
    } else {
        let index = request.index as usize;
        if !dialogs.has_entries(control) || index >= dialogs.count(control) {
            return Err(format!("control {id} of {screen} has no entry {index}"));
        }
        dialogs.select_index(control, index);
    }
    Ok(dialogs.take_plan())
}

const SAVE_WAIT: Duration = Duration::from_secs(6);
const SAVE_CHECK: Duration = Duration::from_millis(250);

/// A single player save is `Save\<character>\<name>.snx`; the host of a network game saves `Maps\Save\<name>.mlx`.
fn saved_at(name: &str) -> Option<SystemTime> {
    use bwrapi_layout::save::{NETWORK_EXTENSION, SINGLE_PLAYER_EXTENSION};
    let starcraft = ini::documents_directory()?.join("StarCraft");
    let modified = |file: std::path::PathBuf| std::fs::metadata(file).ok()?.modified().ok();
    let characters = std::fs::read_dir(starcraft.join("Save")).into_iter().flatten().flatten();
    characters
        .filter_map(|folder| modified(folder.path().join(format!("{name}.{SINGLE_PLAYER_EXTENSION}"))))
        .chain(modified(starcraft.join("Maps").join("Save").join(format!("{name}.{NETWORK_EXTENSION}"))))
        .max()
}

/// Saved as the save dialog saves a name it was given: the name goes into the dialog's name, the game's save command
/// sends it, and the dialog's tick is set. The game takes the command with its next turn's commands and replaces a save
/// of the same name.
fn save(running: &mut Running, current: Option<stage::Stage>, memory: &InProcessMemory, layout: &Layout) -> Option<Result<(), String>> {
    let name = mailbox::text_of(&running.request.map);
    if !running.begun {
        match current {
            Some(stage) if stage.stage == stage::kind::MATCH && stage.flags & stage_flag::REPLAY == 0 => {}
            _ => return Some(Err("no match is running".to_owned())),
        }
        let module = memory.main_module().base_address;
        let save = &layout.save;
        if unsafe { save.allowed.at(module)() } == 0 {
            return Some(Err("only the host of a network game saves it".to_owned()));
        }
        let before = probed(running, &name)?;
        running.saved_before = before;
        let mut field = vec![0u8; save.name_bytes];
        field[..name.len()].copy_from_slice(name.as_bytes());
        unsafe {
            std::ptr::copy_nonoverlapping(field.as_ptr(), (module + save.name) as *mut u8, field.len());
            save.command.at(module)((module + save.name) as *const u8);
            ((module + save.tick) as *mut u32).write_unaligned(windows_sys::Win32::System::SystemInformation::GetTickCount());
        }
        running.begun = true;
        running.since = Some(Instant::now());
        running.checked = Instant::now();
        return None;
    }
    if running.probe.is_some() || running.checked.elapsed() >= SAVE_CHECK {
        if let Some(saved) = probed(running, &name) {
            running.checked = Instant::now();
            if saved != running.saved_before {
                return Some(Ok(()));
            }
        }
    }
    running.since.is_some_and(|since| since.elapsed() > SAVE_WAIT).then(|| Err("the game did not save".to_owned()))
}

fn probed(running: &mut Running, name: &str) -> Option<Option<SystemTime>> {
    let probe = running.probe.get_or_insert_with(|| {
        let name = name.to_owned();
        std::thread::spawn(move || saved_at(&name))
    });
    if !probe.is_finished() {
        return None;
    }
    Some(running.probe.take()?.join().unwrap_or(None))
}

/// The archives are read on the game thread; the game data and the file are read and written by another.
fn read_file(running: &mut Running, memory: &InProcessMemory, layout: &Layout) -> Option<Result<(), String>> {
    let Some(write) = running.write.as_ref() else {
        let name = mailbox::text_of(&running.request.map);
        let path = mailbox::text_of(&running.request.path);
        let archived = crate::scenario::archive_file(memory, layout, name.as_bytes());
        running.write = Some(std::thread::spawn(move || {
            let file = match archived {
                Some(file) => file,
                None => crate::open_game_data()
                    .and_then(|storage| storage.read(&name).map_err(|error| error.to_string()))
                    .map_err(|error| format!("the game's archives hold no file {name}, and its data gave none: {error}"))?,
            };
            std::fs::write(&path, file).map_err(|error| format!("{path}: {error}"))
        }));
        return None;
    };
    if !write.is_finished() {
        return None;
    }
    let written = running.write.take()?.join();
    Some(written.unwrap_or_else(|_| Err("the file could not be written".to_owned())))
}

/// A replay or a joined game names no map, so it counts as the requested one.
fn played_map_is_requested(engine: &Mutex<Engine>) -> Option<bool> {
    let wanted = automenu::lobby_map();
    if wanted.is_empty() || automenu::lobby_plays_replay() {
        return Some(true);
    }
    let mut engine = crate::lock(engine);
    let frame = crate::events::acquire_with(&mut engine, source::GAME).ok()?;
    let played = frame.game.text_of(*frame.game.map_file.first()?);
    (!played.is_empty()).then(|| same_name(played.as_bytes(), &wanted))
}

/// Non-ASCII file names are compared as UTF-8 and as the system code page the game takes them in.
fn same_name(played: &[u8], wanted: &str) -> bool {
    if played.eq_ignore_ascii_case(wanted.as_bytes()) {
        return true;
    }
    if played.is_ascii() && wanted.is_ascii() {
        return false;
    }
    ansi_bytes(wanted).is_some_and(|ansi| played.eq_ignore_ascii_case(&ansi))
}

pub(crate) fn ansi_bytes(text: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::Globalization::{WideCharToMultiByte, CP_ACP};

    let wide: Vec<u16> = text.encode_utf16().collect();
    let size =
        unsafe { WideCharToMultiByte(CP_ACP, 0, wide.as_ptr(), wide.len() as i32, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null_mut()) };
    if size <= 0 {
        return None;
    }
    let mut bytes = vec![0u8; size as usize];
    let written =
        unsafe { WideCharToMultiByte(CP_ACP, 0, wide.as_ptr(), wide.len() as i32, bytes.as_mut_ptr(), size, std::ptr::null(), std::ptr::null_mut()) };
    (written == size).then_some(bytes)
}

fn lobby_of(request: &Request) -> Lobby {
    let network = match request.network {
        network::SINGLE_PLAYER => Network::SinglePlayer,
        network::LAN_HOST | network::BATTLE_NET_HOST => Network::Host,
        _ => Network::Join,
    };
    let game = mailbox::text_of(&request.game);
    let settings = Settings {
        name: game.clone(),
        password: mailbox::text_of(&request.password),
        private: request.visibility == bwrapi_protocol::requests::visibility::PRIVATE,
        turn_rate: request.turn_rate,
    };
    Lobby {
        network,
        battle_net_entry: matches!(request.network, network::BATTLE_NET_HOST | network::BATTLE_NET_JOIN),
        map: mailbox::text_of(&request.map),
        game_type: request.game_type,
        subtype: request.roster.subtype,
        game,
        settings,
        race: request.race,
    }
}

/// The kinds the lobby's slot menus set; an observer slot's open kind is the open kind of a slot there.
fn wish_of(request: &Request) -> Result<(usize, SlotWish), String> {
    use crate::lobby::slot_type;
    let slot = request.slot as usize;
    let kind = match u8::try_from(request.slot_kind) {
        Ok(slot_type::HUMAN) => SlotKind::Human,
        Ok(slot_type::COMPUTER) => SlotKind::Computer,
        Ok(slot_type::OPEN) => SlotKind::Open,
        Ok(slot_type::OBSERVER_OPEN) if slot >= PLAYER_SLOTS => SlotKind::Open,
        Ok(slot_type::OBSERVER_OPEN) => {
            return Err(format!("slot {slot} is a player slot, which no lobby opens for an observer: an observer slot (8 to 11) is open for one"))
        }
        Ok(slot_type::CLOSED) => SlotKind::Closed,
        _ => {
            return Err(format!(
                "the lobby's slot menus set a slot to the local player, a computer, open or closed, and no slot to kind {}",
                request.slot_kind
            ))
        }
    };
    Ok((slot, SlotWish { kind, race: Some(request.race) }))
}

/// Only the create screen of a Battle.net game names the game and sets its visibility and turn rate, and only Battle.net
/// games have a password.
fn unoffered(request: &Request) -> Option<&'static str> {
    let joins = matches!(request.network, network::LAN_JOIN | network::BATTLE_NET_JOIN);
    let named = !joins && !request.game.is_empty();
    let password = !request.password.is_empty() && request.network != network::BATTLE_NET_JOIN;
    let settings = named || request.visibility != 0 || request.turn_rate != 0 || password;
    (request.network != network::BATTLE_NET_HOST && settings).then_some(
        "only the create screen of a Battle.net game names the game and sets its visibility and turn rate, and only a Battle.net game has a password",
    )
}

/// The UTF-16 units the Battle.net create screen's boxes take of a game's name and of its password; a game listed to
/// join was named there too.
const CREATE_SCREEN_NAME_UNITS: usize = 31;
const CREATE_SCREEN_PASSWORD_UNITS: usize = 32;

fn beyond_create_screen(request: &Request) -> Option<String> {
    let units = |text: &[u8]| String::from_utf8_lossy(text).encode_utf16().count();
    if units(&request.game) > CREATE_SCREEN_NAME_UNITS {
        return Some(format!("the create screen names a game in at most {CREATE_SCREEN_NAME_UNITS} UTF-16 units"));
    }
    if units(&request.password) > CREATE_SCREEN_PASSWORD_UNITS {
        return Some(format!("the create screen takes a password of at most {CREATE_SCREEN_PASSWORD_UNITS} UTF-16 units"));
    }
    let private = request.visibility == bwrapi_protocol::requests::visibility::PRIVATE;
    (request.network == network::BATTLE_NET_HOST && private == request.password.is_empty())
        .then(|| "the create screen makes a game private exactly when it has a password".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_create_screen_refuses_what_its_boxes_do_not_take() {
        let host = |game: &str, password: &str, visibility: u32| {
            let mut request = Request::new(bwrapi_protocol::requests::kind::CREATE);
            request.network = network::BATTLE_NET_HOST;
            (request.game, request.password, request.visibility) = (game.into(), password.into(), visibility);
            beyond_create_screen(&request)
        };
        let private = bwrapi_protocol::requests::visibility::PRIVATE;
        assert_eq!(host(&"가".repeat(31), "pw", private), None);
        assert!(host(&"가".repeat(32), "pw", private).unwrap().contains("31"));
        assert!(host("game", &"p".repeat(33), private).unwrap().contains("32"));
        assert!(host("game", "pw", 0).unwrap().contains("private exactly"));
        assert!(host("game", "", private).unwrap().contains("private exactly"));
        assert_eq!(host("game", "", 0), None);
    }

    #[test]
    fn a_played_name_is_compared_as_bytes() {
        assert!(same_name(b"(2)Boxer.SCM", "(2)boxer.scm"));
        assert!(!same_name(b"(2)Boxer.scm", "(2)Other.scm"));
        assert!(same_name("\u{d55c}\u{ae00}.scx".as_bytes(), "\u{d55c}\u{ae00}.scx"));
        assert!(!same_name(&[0xc7, 0xd1, 0xb1, 0xdb, 0xff], "ascii.scx"));
    }
}
