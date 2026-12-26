use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Release},
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{deletes, password_reply, same_name, string_text, CreateState, Entry, GameList, Listing, Settings, INVALID_PASSWORD};
use bwrapi_client::json::Value;
use bwrapi_client::Panel;

const OPEN_WAIT: Duration = Duration::from_secs(15);
const OPEN_RETRY: Duration = Duration::from_millis(500);
/// A panel sends its state as single messages with no last one marked, so the state is whole once the panel goes quiet.
const QUIET: Duration = Duration::from_millis(500);
const ANSWER_WAIT: Duration = Duration::from_secs(5);
const PROBE_WAIT: Duration = Duration::from_millis(1500);
const LIST_WAIT: Duration = Duration::from_secs(3);
const TYPE_ANSWER_WAIT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(200);
const REFRESH: Duration = Duration::from_secs(10);
const STOPPED: &str = "stopped";

pub(crate) struct Driver {
    failure: Arc<Mutex<Option<String>>>,
    refusal: Arc<Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
    password: Arc<AtomicBool>,
}

impl Driver {
    pub(crate) fn host(game_type: u32, settings: Settings, map: String, folders: Vec<String>, root: &'static str) -> Self {
        Self::spawn(move |worker| host(worker, Hosting { game_type, settings: &settings, map: &map, folders: &folders, root }))
    }

    /// An empty `game` joins the first game listed; a `rejoin` fails once a refreshed list no longer holds the game.
    pub(crate) fn join(game: String, password: String, rejoin: bool) -> Self {
        Self::spawn(move |worker| join(worker, &game, &password, rejoin))
    }

    pub(crate) fn failure(&self) -> Option<String> {
        crate::lock(&self.failure).clone()
    }

    pub(crate) fn refusal(&self) -> Option<String> {
        crate::lock(&self.refusal).clone()
    }

    /// Whether the game shows its password screen, which a join answers.
    pub(crate) fn show_password(&self, shown: bool) {
        self.password.store(shown, Release);
    }

    fn spawn(work: impl FnOnce(&Worker) -> Result<(), String> + Send + 'static) -> Self {
        let failure = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let refusal = Arc::new(Mutex::new(None));
        let password = Arc::new(AtomicBool::new(false));
        let worker = Worker { stop: stop.clone(), refusal: refusal.clone(), password: password.clone(), pid: std::process::id() };
        let slot = failure.clone();
        let spawned = std::thread::Builder::new().name("bwrapi-battlenet".to_owned()).spawn(move || {
            if let Err(reason) = work(&worker) {
                if !worker.stopped() {
                    *crate::lock(&slot) = Some(reason);
                }
            }
        });
        if let Err(error) = spawned {
            *crate::lock(&failure) = Some(error.to_string());
        }
        Self { failure, refusal, stop, password }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.stop.store(true, Release);
    }
}

struct Worker {
    stop: Arc<AtomicBool>,
    refusal: Arc<Mutex<Option<String>>>,
    password: Arc<AtomicBool>,
    pid: u32,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.load(Acquire)
    }

    /// The panel's page loads after its screen opens, so it is looked for a while.
    fn open(&self, name: &str) -> Result<Panel, String> {
        let started = Instant::now();
        loop {
            let error = match Panel::open(self.pid, name) {
                Ok(panel) => return Ok(panel),
                Err(error) => error,
            };
            if started.elapsed() > OPEN_WAIT {
                return Err(format!("the game's {name} panel cannot be reached: {error}"));
            }
            self.pause(OPEN_RETRY)?;
        }
    }

    fn pause(&self, time: Duration) -> Result<(), String> {
        std::thread::sleep(time);
        if self.stopped() {
            return Err(STOPPED.to_owned());
        }
        Ok(())
    }

    fn wait_for<T>(&self, panel: &mut Panel, wait: Duration, mut take: impl FnMut(&str, &Value) -> Option<T>) -> Result<Option<T>, String> {
        let deadline = Instant::now() + wait;
        while !self.stopped() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            if let Some(message) = panel.next(left.min(POLL))? {
                if let Some(found) = take(endpoint(&message), payload(&message)) {
                    return Ok(Some(found));
                }
            }
        }
        Err(STOPPED.to_owned())
    }

    /// The game answers only the newest connection to a panel, so one is cut off once the panel's own page connects after it.
    fn open_answering(&self, name: &str, mut take: impl FnMut(&str, &Value)) -> Result<Panel, String> {
        self.open_with(name, |worker, panel| worker.answers(panel, &mut take))
    }

    /// The state a panel sends on connecting, read until it goes quiet; each attempt starts from a fresh `S`.
    fn open_ready<S: Default>(&self, name: &str, mut take: impl FnMut(&mut S, &str, &Value)) -> Result<(Panel, S), String> {
        let mut state = S::default();
        let panel = self.open_with(name, |worker, panel| {
            state = S::default();
            if !worker.answers(panel, |endpoint, data| take(&mut state, endpoint, data))? {
                return Ok(false);
            }
            worker.settle(panel, |endpoint, data| take(&mut state, endpoint, data))?;
            Ok(true)
        })?;
        Ok((panel, state))
    }

    fn open_with(&self, name: &str, mut ready: impl FnMut(&Self, &mut Panel) -> Result<bool, String>) -> Result<Panel, String> {
        let started = Instant::now();
        loop {
            let mut panel = self.open(name)?;
            if ready(self, &mut panel)? {
                return Ok(panel);
            }
            if started.elapsed() > OPEN_WAIT {
                return Err(format!("the game's {name} panel does not answer"));
            }
        }
    }

    /// The game answers a strings request on a live connection; other messages read meanwhile go to `take`.
    fn answers(&self, panel: &mut Panel, mut take: impl FnMut(&str, &Value)) -> Result<bool, String> {
        panel.send("GetStrings", Value::object([("ids", Value::Array(Vec::new()))]))?;
        let answer = self.wait_for(panel, PROBE_WAIT, |endpoint, data| {
            if endpoint == "GetStrings.response" {
                return Some(());
            }
            take(endpoint, data);
            None
        })?;
        Ok(answer.is_some())
    }

    /// The game answers only while its screen is open.
    fn string(&self, panel: &mut Panel, id: &str) -> Result<Option<String>, String> {
        panel.send("GetStrings", Value::object([("ids", Value::Array(vec![Value::string(id)]))]))?;
        self.wait_for(panel, PROBE_WAIT, |endpoint, data| (endpoint == "GetStrings.response").then(|| string_text(data, id))).map(Option::flatten)
    }

    fn settle(&self, panel: &mut Panel, mut take: impl FnMut(&str, &Value)) -> Result<(), String> {
        while !self.stopped() {
            match panel.next(QUIET)? {
                Some(message) => take(endpoint(&message), payload(&message)),
                None => return Ok(()),
            }
        }
        Err(STOPPED.to_owned())
    }

    /// A connection the game closes is its screen being left.
    fn hold(&self, panels: &mut [&mut Panel]) -> Result<(), String> {
        let each = POLL / panels.len().max(1) as u32;
        while !self.stopped() {
            for panel in panels.iter_mut() {
                if panel.next(each).is_err() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

fn endpoint(message: &Value) -> &str {
    message.get("endpoint").and_then(Value::as_str).unwrap_or_default()
}

fn payload(message: &Value) -> &Value {
    message.get("data").unwrap_or(&Value::Null)
}

#[derive(Clone, Copy)]
struct Hosting<'a> {
    game_type: u32,
    settings: &'a Settings,
    map: &'a str,
    folders: &'a [String],
    root: &'a str,
}

fn host(worker: &Worker, hosting: Hosting) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let (mut create, mut state) = worker.open_ready("GameCreatePanel", CreateState::take)?;
        match host_once(worker, &mut create, &mut state, hosting)? {
            HostStep::Started(Some(mut browser)) => return worker.hold(&mut [&mut create, &mut browser]),
            HostStep::Started(None) => return worker.hold(&mut [&mut create]),
            HostStep::Retry if started.elapsed() > OPEN_WAIT => return Err("the game's GameCreatePanel panel stopped answering".to_owned()),
            HostStep::Retry => {}
        }
    }
}

enum HostStep {
    Started(Option<Panel>),
    /// The game stopped answering the connection, so the changes sent through it did not take.
    Retry,
}

fn host_once(worker: &Worker, create: &mut Panel, state: &mut CreateState, hosting: Hosting) -> Result<HostStep, String> {
    let Hosting { game_type, settings, map, folders, root } = hosting;
    if state.types.as_ref().is_some_and(|types| !types.contains(&i64::from(game_type))) {
        return Err(format!("the create screen does not offer game type {game_type}"));
    }
    // The browser only walks the folders: a map it picks itself leaves the screen deaf to the game type.
    let mut browser = None;
    if !state.selected.as_ref().is_some_and(|entry| entry.names(map)) {
        let id = match state.recent.iter().find(|entry| !entry.folder && entry.names(map)).map(|entry| entry.id.clone()) {
            Some(id) => id,
            None => {
                let (panel, id) = browse(worker, create, map, folders, root)?;
                browser = Some(panel);
                worker.settle(create, |_, _| {})?;
                id
            }
        };
        create.send("OnFileSelectionChanged", Value::object([("id", id)]))?;
        let taken = worker.wait_for(create, ANSWER_WAIT, |endpoint, data| {
            (endpoint == "OnFileBrowserSelectionChanged").then(|| Entry::read(data)).flatten().filter(|entry| entry.names(map))
        })?;
        if taken.is_none() {
            return Ok(HostStep::Retry);
        }
    }
    worker.settle(create, |endpoint, data| state.take(endpoint, data))?;
    if state.game_type != Some(i64::from(game_type)) {
        create.send("OnGameTypeSelectionChanged", Value::object([("id", Value::number(i64::from(game_type)))]))?;
        let shown = worker.wait_for(create, TYPE_ANSWER_WAIT, |endpoint, data| {
            (endpoint == "OnGameTypeChanged").then(|| data.get("id").and_then(Value::as_i64)).flatten().filter(|id| *id == i64::from(game_type))
        })?;
        if shown.is_none() {
            return Ok(HostStep::Retry);
        }
    }
    if !set_up(worker, create, state, settings)? {
        return Ok(HostStep::Retry);
    }
    if !worker.answers(create, |_, _| {})? {
        return Ok(HostStep::Retry);
    }
    create.send("StartGame", Value::Object(Vec::new()))?;
    Ok(HostStep::Started(browser))
}

/// The screen answers only a turn rate, while a new connection is told the whole state, so one is opened to check the
/// settings took; false when they did not.
fn set_up(worker: &Worker, create: &mut Panel, state: &mut CreateState, settings: &Settings) -> Result<bool, String> {
    worker.settle(create, |endpoint, data| state.take(endpoint, data))?;
    let changes = settings.changes(state)?;
    if changes.is_empty() {
        return Ok(true);
    }
    for (endpoint, data) in changes {
        create.send(endpoint, data)?;
    }
    worker.settle(create, |endpoint, data| state.take(endpoint, data))?;
    let (_check, shown) = worker.open_ready("GameCreatePanel", CreateState::take)?;
    Ok(settings.changes(&shown)?.is_empty())
}

fn browse(worker: &Worker, create: &mut Panel, map: &str, folders: &[String], root: &str) -> Result<(Panel, Value), String> {
    let mut browser = match Panel::open(worker.pid, "MapBrowserPanel") {
        Ok(browser) => browser,
        Err(_) => {
            create.send("ShowFileBrowser", Value::Object(Vec::new()))?;
            worker.open("MapBrowserPanel")?
        }
    };
    let mut listing = Listing::default();
    worker.wait_for(&mut browser, ANSWER_WAIT, |endpoint, data| listing.take(endpoint, data).then_some(()))?;
    if listing.entries.is_empty() {
        return Err("the map browser lists nothing".to_owned());
    }
    let folder = folders.last().map_or(root, String::as_str);
    let here = same_name(&listing.location, folder)
        .then(|| listing.entries.iter().find(|entry| !entry.folder && entry.names(map)).map(|entry| entry.id.clone()))
        .flatten();
    if let Some(id) = here {
        return Ok((browser, id));
    }
    let activate = |browser: &mut Panel, listing: &mut Listing, id: Value| -> Result<(), String> {
        *listing = Listing::default();
        browser.send("OnFileActivated", Value::object([("id", id)]))?;
        worker.wait_for(browser, ANSWER_WAIT, |endpoint, data| listing.take(endpoint, data).then_some(()))?;
        if !listing.complete {
            return Err("the map browser did not open the folder".to_owned());
        }
        Ok(())
    };
    let mut climbed: Vec<String> = Vec::new();
    while !same_name(&listing.location, root) {
        if climbed.iter().any(|seen| same_name(seen, &listing.location)) {
            return Err(format!("the map browser does not reach the {root} folder"));
        }
        climbed.push(listing.location.to_string());
        let up = listing.entries.first().filter(|entry| entry.folder).map(|entry| entry.id.clone());
        let up = up.ok_or_else(|| format!("the map browser shows no way up from {}", listing.location))?;
        activate(&mut browser, &mut listing, up)?;
    }
    for folder in folders {
        let entry = listing.entries.iter().find(|entry| entry.names_folder(folder));
        let id = entry.map(|entry| entry.id.clone()).ok_or_else(|| format!("the map browser has no folder {folder} in {}", listing.location))?;
        activate(&mut browser, &mut listing, id)?;
    }
    let entry = listing.entries.iter().find(|entry| !entry.folder && entry.names(map));
    let id = entry.map(|entry| entry.id.clone()).ok_or_else(|| format!("the map browser has no {map} in {}", listing.location))?;
    Ok((browser, id))
}

/// The game sends the whole list only when asked; a connection that went quiet is replaced when the game no longer answers it.
fn join(worker: &Worker, game: &str, password: &str, rejoin: bool) -> Result<(), String> {
    let mut list = GameList::default();
    let mut search = worker.open_answering("GameSearchPanel", |endpoint, data| list.take(endpoint, data))?;
    search.send("RefreshGameList", Value::Object(Vec::new()))?;
    let started = Instant::now();
    let mut refreshed = Instant::now();
    let mut heard = Instant::now();
    let id = loop {
        if worker.stopped() {
            return Err(STOPPED.to_owned());
        }
        if let Some(message) = search.next(POLL)? {
            heard = Instant::now();
            list.take(endpoint(&message), payload(&message));
        }
        if let Some(id) = list.pick(game) {
            break id;
        }
        if rejoin && !list.games.is_empty() && started.elapsed() > REFRESH + LIST_WAIT {
            return Err("the game is no longer listed: it started or closed".to_owned());
        }
        if heard.elapsed() > LIST_WAIT {
            if !worker.answers(&mut search, |endpoint, data| list.take(endpoint, data))? {
                search = worker.open_answering("GameSearchPanel", |endpoint, data| list.take(endpoint, data))?;
                search.send("RefreshGameList", Value::Object(Vec::new()))?;
                refreshed = Instant::now();
            }
            heard = Instant::now();
        }
        if refreshed.elapsed() > REFRESH {
            refreshed = Instant::now();
            search.send("RefreshGameList", Value::Object(Vec::new()))?;
        }
    };
    if !worker.answers(&mut search, |_, _| {})? {
        search = worker.open_answering("GameSearchPanel", |_, _| {})?;
    }
    search.send("OnSelectedGameChanged", Value::object([("selectedId", id.clone())]))?;
    search.send("JoinGameLobby", Value::Object(Vec::new()))?;
    let mut screen_left = false;
    let mut passworded: Option<Panel> = None;
    // The worker runs until the join's screens give way to the lobby or to a message, which drops the driver.
    while !worker.stopped() {
        if screen_left {
            std::thread::sleep(POLL);
        } else {
            match search.next(POLL) {
                Ok(Some(message)) if deletes(endpoint(&message), payload(&message), &id) => {
                    return Err("the game started or closed before it let us in".to_owned());
                }
                Ok(_) => {}
                Err(_) => screen_left = true,
            }
        }
        if passworded.is_none() && worker.password.load(Acquire) {
            if let Ok(mut panel) = Panel::open(worker.pid, "PasswordPanel") {
                if worker.answers(&mut panel, |_, _| {})? {
                    let (reply, data, failure) = password_reply(password);
                    let text = worker.string(&mut panel, INVALID_PASSWORD)?;
                    *crate::lock(&worker.refusal) = text;
                    panel.send(reply, data)?;
                    if let Some(failure) = failure {
                        return Err(failure.to_owned());
                    }
                    passworded = Some(panel);
                }
            }
        }
    }
    Ok(())
}
