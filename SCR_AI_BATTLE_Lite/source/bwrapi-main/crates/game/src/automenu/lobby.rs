use std::sync::atomic::Ordering::Release;
use std::time::Instant;

use bwrapi_engine::lobby::{open_type, slot_id, Seat, PLAYER_SLOTS, SLOTS};
use bwrapi_layout::{packet, Layout};
use bwrapi_memory::InProcessMemory;
use windows_sys::Win32::System::SystemInformation::GetTickCount;

use crate::battlenet::Settings;
use crate::config::{race, Race};
use crate::dialog::Dialogs;
use crate::lobby::slot_type;
use crate::menu_flow::{rule, CreateStep, Deadline, Due, LobbyStep, Network, Phase, Seen, RECOVER};
use crate::screen::{self, Screen};

use super::config::{Config, Mode};
use super::create::create_slot;
use super::maps::{Maps, Saved};
use super::{Menu, Send, Tick, ENABLED, LOBBY_SETTLE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotKind {
    Human,
    Computer,
    Open,
    Closed,
}

impl SlotKind {
    pub(super) fn slot_type(self) -> u8 {
        match self {
            Self::Human => slot_type::HUMAN,
            Self::Computer => slot_type::COMPUTER,
            Self::Open => slot_type::OPEN,
            Self::Closed => slot_type::CLOSED,
        }
    }
}

/// `race` is BWAPI's race number; `None` leaves the race the screen shows, as BWAPI leaves it for a name that is no race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SlotWish {
    pub kind: SlotKind,
    pub race: Option<u32>,
}

impl SlotWish {
    /// What a screen that does not take a wish shows instead.
    fn shown((kind, race): (u8, u8)) -> Self {
        let kind = match kind {
            slot_type::HUMAN | slot_type::OBSERVER => SlotKind::Human,
            slot_type::COMPUTER => SlotKind::Computer,
            slot_type::OPEN | slot_type::OBSERVER_OPEN => SlotKind::Open,
            _ => SlotKind::Closed,
        };
        Self { kind, race: (race != u8::MAX).then_some(u32::from(race)) }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Lobby {
    pub network: Network,
    pub battle_net_entry: bool,
    pub map: String,
    pub game_type: u32,
    /// The game's number of an entry of the create screen's list below the game type; 0 keeps the screen's.
    pub subtype: u32,
    pub game: String,
    pub settings: Settings,
    /// The local player's race.
    pub race: u32,
}

impl Lobby {
    fn opens_as(&self, other: &Lobby) -> bool {
        let key = |lobby: &Lobby| {
            let Settings { password, private, turn_rate, .. } = &lobby.settings;
            (
                lobby.network,
                lobby.battle_net_entry,
                lobby.map.clone(),
                lobby.game_type,
                lobby.subtype,
                lobby.game.clone(),
                password.clone(),
                *private,
                *turn_rate,
            )
        };
        key(self) == key(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Working,
    Ready,
    Failed(String),
}

/// The slot, its wish and whether it was asked before the last `set_slot`, and the local player's race before it.
struct SlotUndo {
    slot: usize,
    before: SlotWish,
    was_asked: bool,
    race: Option<(Option<Race>, Option<u32>)>,
}

/// The slots a lobby is driven to, from the settings or a request, and as the lobby last showed them.
pub(super) struct Seats {
    pub(super) wish: [SlotWish; SLOTS],
    /// The slots asked for and not yet shown, which a lobby's host sends for; a slot shown as asked is the lobby's again,
    /// for the players who join or move into it. A slot no one asked for takes what a screen that fixes it shows.
    pub(super) asked: [bool; SLOTS],
    pub(super) shown: [(u8, u8); SLOTS],
    undo: Option<SlotUndo>,
}

impl Seats {
    pub(super) fn new(wish: [SlotWish; SLOTS]) -> Self {
        Self { wish, asked: [false; SLOTS], shown: [(0, u8::MAX); SLOTS], undo: None }
    }

    fn ask(&mut self, slot: usize, wish: SlotWish) {
        self.wish[slot] = wish;
        self.asked[slot] = true;
    }

    pub(super) fn slots_shown(&mut self) {
        self.undo = None;
        self.asked = [false; SLOTS];
    }
}

pub(super) struct LobbyRun {
    pub(super) lobby: Lobby,
    pub(super) go: bool,
    pub(super) ready: bool,
    pub(super) error: Option<String>,
    /// False while the lobby waits for the next request and leaves the screens to the player.
    pub(super) driving: bool,
    pub(super) lobby_screen: Option<usize>,
    pub(super) rejoins_left: u32,
    /// The refusal popup now open was counted in `rejoins_left`.
    pub(super) refused: bool,
}

pub(super) const REJOINS: u32 = 3;

impl LobbyRun {
    fn new(lobby: Lobby) -> Self {
        Self { lobby, go: false, ready: false, error: None, driving: false, lobby_screen: None, rejoins_left: REJOINS, refused: false }
    }

    /// The first failure stands.
    pub(super) fn fail(&mut self, reason: String) {
        self.error.get_or_insert(reason);
    }

    pub(super) fn progress(&self) -> Progress {
        match (&self.error, self.ready) {
            (Some(reason), _) => Progress::Failed(reason.clone()),
            (None, true) => Progress::Ready,
            (None, false) => Progress::Working,
        }
    }
}

/// A lobby as the game shows it: a network lobby's screen, or a single player game's create screen with its slot boxes.
pub(super) struct ShownLobby {
    pub(super) screen: usize,
    network: Network,
    battle_net: bool,
    slots: [SlotWish; SLOTS],
    shown: [(u8, u8); SLOTS],
}

impl ShownLobby {
    /// A joined player's lobby hides the start button, which the host's shows.
    pub(super) fn of(dialogs: &Dialogs, seen: &Seen, memory: &InProcessMemory, layout: &Layout) -> Option<Self> {
        let mut shown = [(slot_type::NONE, u8::MAX); SLOTS];
        let (screen, network) = match seen.addr(Screen::Chat) {
            Some(chat) => {
                let hosts = dialogs.child(chat, screen::controls::chat::START).is_some_and(|start| dialogs.is_visible(start));
                for (slot, row) in shown.iter_mut().zip(bwrapi_engine::lobby::rows(memory, layout).unwrap_or_default()) {
                    *slot = row;
                }
                (chat, if hosts { Network::Host } else { Network::Join })
            }
            None => {
                let create = seen.addr(Screen::Create).filter(|_| seen.single_create)?;
                for (index, slot) in shown.iter_mut().take(PLAYER_SLOTS).enumerate() {
                    *slot = create_slot(dialogs, create, index);
                }
                (create, Network::SinglePlayer)
            }
        };
        Some(Self { screen, network, battle_net: seen.battle_net(), slots: shown.map(SlotWish::shown), shown })
    }
}

/// The host opens the first closed observer slot when none is open; a player moves toward an open one.
fn watch_command(network: Network, seats: &[Seat], local: Option<usize>) -> Option<Vec<u8>> {
    let local = local?;
    let observer_slots = PLAYER_SLOTS..SLOTS.min(seats.len());
    match observer_slots.clone().find(|slot| seats[*slot].kind == slot_type::OBSERVER_OPEN) {
        Some(to) => plan_move(network, seats, Some(local), local, to).ok().map(|(command, _)| command),
        None if network == Network::Host => {
            let closed = observer_slots.clone().find(|slot| seats[*slot].kind == slot_type::CLOSED)?;
            Some(vec![packet::CHANGE_SLOT, slot_id(closed), packet::SLOT_TO_OPEN])
        }
        None => None,
    }
}

/// The game starts no match without a player in a player slot, an observer's slot not counted.
fn start_players(rows: &[(u8, u8)]) -> Result<(), String> {
    match rows.iter().any(|(kind, _)| *kind == slot_type::HUMAN) {
        true => Ok(()),
        false => Err("no player sits in a player slot, and the game starts no match without one".to_owned()),
    }
}

/// BWAPI's `GetTickCount() > createdTimer + wait_for_time`, in unsigned 32-bit arithmetic: a negative time wraps.
fn wait_over(now: u32, created: u32, wait_ms: i32) -> bool {
    now > created.wrapping_add(wait_ms as u32)
}

/// True when the lobby already has the race, or the local player sits in an observer slot, which has none.
fn choose_race(memory: &InProcessMemory, layout: &Layout, wanted: Race, race: u32, deferred: &mut Vec<Send>) -> bool {
    if bwrapi_engine::lobby::local_slot(memory, layout).is_some_and(|slot| slot >= PLAYER_SLOTS) {
        return true;
    }
    let Some((slot, current)) = crate::lobby::local_slot(memory, layout) else { return false };
    if wanted.accepts(race, u32::from(current)) {
        return true;
    }
    deferred.push(Send::Command(vec![packet::CHANGE_RACE, slot, race as u8]));
    false
}

fn own_race_allowed(memory: &InProcessMemory, layout: &Layout, race: Option<u32>) -> Option<bool> {
    let ((slot, _), race) = crate::lobby::local_slot(memory, layout).zip(race)?;
    Some(crate::commands::lobby_race_allowed(memory, layout, slot, race as u8))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LobbyAct {
    /// The game's own removal of the player with that storm id.
    Drop(u32),
    Command([u8; 3]),
}

/// The host's slots not yet as asked, each with what the lobby's slot menus send for it: they leave the local player's
/// slot, and in a team game its team, as they are; they remove the players who sit in the slot (in a team game, a
/// computer takes the team's every slot) and then send the slot's lobby command, and a computer's race after it.
fn slot_changes(wished: &Seats, hosting: bool, seats: &[Seat], local: Option<usize>, team_game: bool) -> Vec<(usize, Vec<LobbyAct>)> {
    if !hosting {
        return Vec::new();
    }
    let team_of = |slot: usize| seats.get(slot).map(|seat| seat.team);
    let mut changes = Vec::new();
    for slot in (1..SLOTS).filter(|slot| wished.asked[*slot]) {
        let wish = wished.wish[slot];
        let (kind, race) = wished.shown[slot];
        let action = match wish.kind {
            SlotKind::Computer => (kind != slot_type::COMPUTER).then_some(packet::SLOT_TO_COMPUTER),
            SlotKind::Open => (kind != open_type(slot)).then_some(packet::SLOT_TO_OPEN),
            SlotKind::Closed => (kind != slot_type::CLOSED).then_some(packet::SLOT_TO_CLOSED),
            SlotKind::Human => None,
        };
        let race_off = wish.race.filter(|wanted| wish.kind == SlotKind::Computer && u32::from(race) != *wanted);
        if action.is_none() && race_off.is_none() {
            continue;
        }
        let together = team_game && action == Some(packet::SLOT_TO_COMPUTER);
        let local_team = together && local.and_then(team_of).is_some_and(|team| Some(team) == team_of(slot));
        let blocked = local == Some(slot) || local_team;
        let mut acts = Vec::new();
        if let (Some(action), false) = (action, blocked) {
            let leaving: Vec<usize> = if together {
                (0..seats.len()).filter(|other| seats[*other].kind == slot_type::HUMAN && Some(seats[*other].team) == team_of(slot)).collect()
            } else if kind == slot_type::HUMAN || (kind == slot_type::OBSERVER && action != packet::SLOT_TO_COMPUTER) {
                vec![slot]
            } else {
                Vec::new()
            };
            acts.extend(leaving.iter().filter_map(|seat| seats.get(*seat)).map(|seat| LobbyAct::Drop(seat.storm)));
            acts.push(LobbyAct::Command([packet::CHANGE_SLOT, slot_id(slot), action]));
        }
        if let (Some(wanted), false) = (race_off, blocked) {
            acts.push(LobbyAct::Command([packet::CHANGE_RACE, slot_id(slot), wanted as u8]));
        }
        changes.push((slot, acts));
    }
    changes
}

/// How a move shows in the lobby's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Moved {
    /// The host's swap: the player who sat in the first slot sits in `to`.
    Swapped {
        to: usize,
        storm: u32,
    },
    /// A joined player's own move, to the slot the host gives it: an observer slot, or a player slot of `team`.
    Watching,
    Playing {
        team: u8,
    },
}

impl Moved {
    pub(crate) fn shows(self, seats: &[Seat], local: Option<usize>) -> bool {
        match self {
            Self::Swapped { to, storm } => seats.get(to).is_some_and(|seat| seat.storm == storm && seated(seat.kind)),
            Self::Watching => local.is_some_and(|slot| slot >= PLAYER_SLOTS),
            Self::Playing { team } => local.is_some_and(|slot| slot < PLAYER_SLOTS && seats.get(slot).is_some_and(|seat| seat.team == team)),
        }
    }
}

fn seated(kind: u8) -> bool {
    matches!(kind, slot_type::HUMAN | slot_type::OBSERVER)
}

/// The host swaps two slots with the game's swap command; a joined player asks the host to move it between the player
/// and the observer slots, as the lobby's observer heading does.
pub(super) fn plan_move(network: Network, seats: &[Seat], local: Option<usize>, from: usize, to: usize) -> Result<(Vec<u8>, Moved), String> {
    if network == Network::SinglePlayer {
        return Err("a single player game has no observer slots and moves no player".to_owned());
    }
    let seat = |slot: usize| seats.get(slot).copied().ok_or_else(|| format!("the lobby has no slot {slot}"));
    let moving = seat(from)?;
    let to_seat = seat(to)?;
    if !seated(moving.kind) {
        return Err(format!("no player sits in slot {from}"));
    }
    if network == Network::Host {
        return Ok((vec![packet::SWAP_SLOTS, slot_id(from), slot_id(to)], Moved::Swapped { to, storm: moving.storm }));
    }
    if local != Some(from) {
        return Err("only the host moves another player".to_owned());
    }
    match (from < PLAYER_SLOTS, to < PLAYER_SLOTS) {
        (true, false) => Ok((vec![packet::WATCH, packet::ANY_TEAM, 1, slot_id(from)], Moved::Watching)),
        (false, true) => Ok((vec![packet::WATCH, to_seat.team, 0, slot_id(from)], Moved::Playing { team: to_seat.team })),
        _ => Err("a joined player moves between the player and the observer slots, to the slot the host gives it".to_owned()),
    }
}

impl Menu {
    pub(super) fn begin_lobby(&mut self, lobby: Lobby, scanned: Maps) -> Result<(), String> {
        if lobby.network != Network::Join && scanned.pool.is_empty() {
            return Err(format!("no map file matches {}", lobby.map));
        }
        let stands = self.run.as_ref().is_some_and(|run| run.lobby_screen.is_some() && run.lobby.opens_as(&lobby));
        if self.saved.is_none() {
            self.saved = Some(Saved { config: self.config.clone(), maps: std::mem::take(&mut self.maps) });
        }
        self.maps = scanned;
        self.reload(Config::lobby(&lobby), None);
        self.typed = None;
        self.phase = if stands { Phase::Walking } else { Phase::Begin };
        self.run = Some(LobbyRun::new(lobby));
        ENABLED.store(true, Release);
        Ok(())
    }

    /// Takes the lobby as the game shows it: its map, game type, race and slots stand until a request changes them.
    pub(super) fn take_lobby(&mut self, shown: ShownLobby) {
        self.end_lobby();
        let lobby = Lobby {
            network: shown.network,
            battle_net_entry: shown.battle_net,
            map: String::new(),
            game_type: 0,
            subtype: 0,
            game: String::new(),
            settings: Settings::default(),
            race: race::RANDOM,
        };
        self.saved = Some(Saved { config: self.config.clone(), maps: std::mem::take(&mut self.maps) });
        self.reload(Config { race: None, game_type: None, ..Config::lobby(&lobby) }, None);
        self.seats = Seats::new(shown.slots);
        self.seats.shown = shown.shown;
        self.typed = None;
        self.hosting = shown.network == Network::Host;
        self.phase = Phase::Walking;
        let mut run = LobbyRun::new(lobby);
        run.lobby_screen = Some(shown.screen);
        run.ready = true;
        self.run = Some(run);
        ENABLED.store(true, Release);
    }

    pub(super) fn cancel_lobby(&mut self) {
        if self.run.is_none() {
            self.saved = Some(Saved { config: self.config.clone(), maps: std::mem::take(&mut self.maps) });
            self.failures = 0;
            let lobby = Lobby {
                network: Network::SinglePlayer,
                battle_net_entry: false,
                map: String::new(),
                game_type: 0,
                subtype: 0,
                game: String::new(),
                settings: Settings::default(),
                race: race::RANDOM,
            };
            self.run = Some(LobbyRun::new(lobby));
            self.config = Config { mode: Mode::SinglePlayer, ..Config::default() };
            ENABLED.store(true, Release);
        }
        if let Some(run) = self.run.as_mut() {
            run.go = false;
            run.error = None;
        }
        self.phase = Phase::BackingOut;
    }

    /// `local` is the network lobby's slot of the local player; a single player game's create screen has it in slot 0.
    pub(super) fn set_slot(&mut self, slot: usize, wish: SlotWish, local: Option<usize>) -> Result<(), String> {
        let run = self.run.as_mut().ok_or("no lobby is open")?;
        let local = if run.lobby.network == Network::SinglePlayer { Some(0) } else { local };
        let own = local == Some(slot);
        if slot >= PLAYER_SLOTS && run.lobby.network == Network::SinglePlayer {
            return Err("a single player game has no observer slots".to_owned());
        }
        if slot >= PLAYER_SLOTS && !matches!(wish.kind, SlotKind::Open | SlotKind::Closed) {
            return Err("an observer slot is open or closed: it takes no computer and has no race to choose".to_owned());
        }
        if run.lobby.network == Network::Join && !own {
            return Err("only the host changes the other slots of a network lobby".to_owned());
        }
        if run.lobby.network == Network::SinglePlayer && wish.kind == SlotKind::Open {
            return Err("a single player game's slots are a computer or closed".to_owned());
        }
        if own != (wish.kind == SlotKind::Human) {
            return Err(match local {
                _ if own => format!("slot {slot} is the local player's"),
                Some(local) => format!("the only human slot asked for is the local player's, slot {local}"),
                None => "the local player sits in no slot of the lobby".to_owned(),
            });
        }
        let race = own.then_some((self.config.race, self.picked.own));
        let seats = &mut self.seats;
        seats.undo = Some(SlotUndo { slot, before: seats.wish[slot], was_asked: seats.asked[slot], race });
        seats.ask(slot, wish);
        run.ready = false;
        let now = Instant::now();
        match &mut self.phase {
            Phase::Creating { step, deadline, .. } if matches!(step, CreateStep::Settings | CreateStep::Ready) => {
                *step = CreateStep::Settings;
                *deadline = Deadline::start(rule::SINGLE_SLOTS, now);
            }
            Phase::Lobby { step, deadline, .. } if own => {
                *step = LobbyStep::Race;
                *deadline = Deadline::now(rule::RACE, now);
            }
            Phase::Lobby { step, deadline, .. } => {
                *step = LobbyStep::Slots;
                *deadline = Deadline::now(rule::HOST_SLOTS, now);
            }
            _ => {}
        }
        if let Some(race) = wish.race.filter(|_| own) {
            self.config.race = Some(Race::number(race));
            self.picked.own = Some(race);
        }
        Ok(())
    }

    /// Takes back the last `set_slot`; false when there is none.
    fn undo_slot(&mut self) -> bool {
        let Some(SlotUndo { slot, before, was_asked, race }) = self.seats.undo.take() else { return false };
        self.seats.wish[slot] = before;
        self.seats.asked[slot] = was_asked;
        if let Some((config, picked)) = race {
            self.config.race = config;
            self.picked.own = picked;
        }
        true
    }

    /// A slot the lobby does not take goes back to the wish before the last `set_slot`, or else stays as the screen shows it.
    pub(super) fn give_up_slot(&mut self, slot: usize) {
        if !self.undo_slot() {
            self.seats.wish[slot] = SlotWish::shown(self.seats.shown[slot]);
            self.seats.asked[slot] = false;
        }
    }

    pub(super) fn end_lobby(&mut self) {
        self.run = None;
        self.phase = Phase::Walking;
        let Some(Saved { config, maps }) = self.saved.take() else { return };
        ENABLED.store(config.enabled(), Release);
        self.reload(config, Some(maps));
    }

    pub(super) fn lobby(&mut self, dialogs: &Dialogs, memory: &InProcessMemory, layout: &Layout, dialog: usize, now: Instant) {
        let watches = self.config.observer;
        if let Phase::Lobby { step, deadline, .. } = &mut self.phase {
            if matches!(step, LobbyStep::Recovering) && deadline.due(RECOVER, now) == Due::Over {
                *step = LobbyStep::Race;
                *deadline = Deadline::now(rule::RACE, now);
            }
            if watches && matches!(step, LobbyStep::Race) {
                *step = LobbyStep::Watch;
                *deadline = Deadline::now(rule::WATCH, now);
            }
        }
        let counting_out = dialogs
            .child(dialog, screen::controls::chat::COUNTDOWN)
            .is_some_and(|countdown| dialogs.name(countdown).bytes().next().is_some_and(|digit| digit < b'2'));
        if !self.race(memory, layout, counting_out, now) {
            return;
        }
        if let Some(rows) = bwrapi_engine::lobby::rows(memory, layout) {
            for (shown, row) in self.seats.shown.iter_mut().zip(rows) {
                *shown = row;
            }
        }
        if self.lobby_slots(memory, layout, now) {
            self.lobby_start(dialogs, memory, layout, dialog, now);
        }
    }

    /// True once the race is chosen and the slots stand as asked, with no start pressed yet.
    fn lobby_slots(&mut self, memory: &InProcessMemory, layout: &Layout, now: Instant) -> bool {
        let hosting = self.hosts();
        let Phase::Lobby { step, deadline, observers_opened, .. } = &mut self.phase else { return false };
        if matches!(step, LobbyStep::Race | LobbyStep::Watch) {
            return false;
        }
        if matches!(step, LobbyStep::Starting) {
            if let Some(run) = self.run.as_mut() {
                run.ready = true;
            }
            return false;
        }
        let seats = bwrapi_engine::lobby::seats(memory, layout).unwrap_or_default();
        if hosting && self.config.opens_observers && !*observers_opened && !seats.is_empty() {
            *observers_opened = true;
            for slot in (PLAYER_SLOTS..SLOTS.min(seats.len())).filter(|slot| seats[*slot].kind == slot_type::CLOSED) {
                self.seats.ask(slot, SlotWish { kind: SlotKind::Open, race: None });
            }
        }
        let local = bwrapi_engine::lobby::local_slot(memory, layout);
        let team_game = hosting && crate::commands::lobby_team_game(memory, layout);
        let pending = slot_changes(&self.seats, hosting, &seats, local, team_game);
        let ready = pending.is_empty();
        if let Some(run) = self.run.as_mut() {
            run.ready = ready;
        }
        if ready {
            self.seats.slots_shown();
            if matches!(step, LobbyStep::Slots) {
                *step = LobbyStep::Ready;
            }
            return !matches!(step, LobbyStep::Recovering);
        }
        if !matches!(step, LobbyStep::Slots) {
            *step = LobbyStep::Slots;
            *deadline = Deadline::now(rule::HOST_SLOTS, now);
        }
        let left_alone = pending.iter().find(|(_, acts)| acts.is_empty()).map(|(slot, _)| *slot);
        let failure = match (left_alone, deadline.due(rule::HOST_SLOTS, now)) {
            (Some(slot), _) => {
                Some((slot, format!("the lobby leaves slot {slot} as it is: the local player sits in it or, in a team game, in its team")))
            }
            (None, Due::Wait) => None,
            (None, Due::Again) => {
                for act in pending.iter().flat_map(|(_, acts)| acts) {
                    self.deferred.push(match *act {
                        LobbyAct::Drop(storm) => Send::Drop(storm),
                        LobbyAct::Command(command) => Send::Command(command.to_vec()),
                    });
                }
                None
            }
            (None, Due::Over) => Some((pending[0].0, format!("the lobby did not take the request for slot {}", pending[0].0))),
        };
        if let Some((slot, reason)) = failure {
            *deadline = Deadline::now(rule::HOST_SLOTS, now);
            self.give_up_slot(slot);
            self.fail(reason);
        }
        false
    }

    fn lobby_start(&mut self, dialogs: &Dialogs, memory: &InProcessMemory, layout: &Layout, dialog: usize, now: Instant) {
        // A joined player's lobby hides the start button but leaves it enabled for a moment after joining; pressed then, it ends
        // the game for every player.
        let Some(start) = dialogs.child(dialog, screen::controls::chat::START).filter(|start| self.hosts() && dialogs.is_visible(*start)) else {
            return;
        };
        let Some(rows) = bwrapi_engine::lobby::rows(memory, layout) else { return };
        let asked = self.run.as_ref().is_some_and(|run| run.go);
        let rule = self.config.start;
        let Phase::Lobby { step, entered, slots, .. } = &mut self.phase else { return };
        let kinds: Vec<u8> = rows.iter().map(|(kind, _)| *kind).collect();
        if slots.0 != kinds || dialogs.is_disabled(start) {
            *slots = (kinds, now);
        }
        let waited = |wait_ms| {
            let now_tick = unsafe { GetTickCount() };
            wait_over(now_tick, now_tick.wrapping_sub(entered.elapsed().as_millis() as u32), wait_ms)
        };
        if !rule.due(asked, &rows, waited) || now.duration_since(slots.1) < LOBBY_SETTLE {
            return;
        }
        match start_players(&rows) {
            Ok(()) => {
                *step = LobbyStep::Starting;
                dialogs.press(start);
            }
            Err(reason) => self.fail(reason),
        }
    }
    /// True once the local player sits in an observer slot, which has no race to choose.
    fn watch(&mut self, memory: &InProcessMemory, layout: &Layout, now: Instant) -> bool {
        let network = if self.hosts() { Network::Host } else { Network::Join };
        let local = bwrapi_engine::lobby::local_slot(memory, layout);
        let Phase::Lobby { step, deadline, .. } = &mut self.phase else { return true };
        if local.is_some_and(|slot| slot >= PLAYER_SLOTS) {
            *step = LobbyStep::Slots;
            *deadline = Deadline::now(rule::HOST_SLOTS, now);
            return true;
        }
        let command = bwrapi_engine::lobby::seats(memory, layout).and_then(|seats| watch_command(network, &seats, local));
        if let Some(command) = command.filter(|_| deadline.due(rule::WATCH, now) == Due::Again) {
            self.deferred.push(Send::Command(command));
        }
        false
    }

    fn race(&mut self, memory: &InProcessMemory, layout: &Layout, counting_out: bool, now: Instant) -> bool {
        if matches!(&self.phase, Phase::Lobby { step: LobbyStep::Watch, .. }) {
            return self.watch(memory, layout, now);
        }
        let Phase::Lobby { step, deadline, .. } = &mut self.phase else { return true };
        let tick = match step {
            LobbyStep::Race => match deadline.due(rule::RACE, now) {
                Due::Wait => Tick::Idle,
                Due::Again => Tick::Try,
                Due::Over => {
                    *deadline = Deadline::start(rule::RACE, now);
                    // A map that fixes the races takes no other: the lobby does not allow the race asked.
                    match own_race_allowed(memory, layout, self.picked.own) {
                        Some(false) => Tick::Chosen,
                        _ => Tick::Failed,
                    }
                }
            },
            _ => Tick::Idle,
        };
        let chosen = match tick {
            Tick::Idle => false,
            Tick::Chosen => true,
            // A race name the game does not know leaves the lobby's race as it is.
            Tick::Try => match self.config.race.zip(self.picked.own) {
                Some((wanted, race)) => !counting_out && choose_race(memory, layout, wanted, race, &mut self.deferred),
                None => true,
            },
            Tick::Failed => {
                self.undo_slot();
                self.fail("the lobby did not take the race asked for".to_owned());
                if let Phase::Lobby { step, deadline, .. } = &mut self.phase {
                    *step = LobbyStep::Race;
                    *deadline = Deadline::now(rule::RACE, now);
                }
                return false;
            }
        };
        if chosen {
            if let Phase::Lobby { step, deadline, .. } = &mut self.phase {
                *step = LobbyStep::Slots;
                *deadline = Deadline::now(rule::HOST_SLOTS, now);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use bwrapi_engine::lobby::{Seat, SLOTS};
    use bwrapi_layout::packet;

    use crate::automenu::config::Config;
    use crate::automenu::{Menu, Picked};
    use crate::battlenet::Settings;
    use crate::config::race;
    use crate::lobby::slot_type;

    use super::*;

    #[test]
    fn the_wait_is_over_by_unsigned_tick_arithmetic() {
        assert!(!wait_over(1000, 1000, 30000));
        assert!(wait_over(31001, 1000, 30000));
        assert!(!wait_over(31000, 1000, 30000));
        assert!(wait_over(1000, 1000, -1));
        assert!(!wait_over(500, 1000, -1));
        assert!(!wait_over(1, 0, -1));
        assert!(!wait_over(5, u32::MAX - 10, 30000));
        assert!(wait_over(30000, u32::MAX - 10, 30000));
    }

    fn lobby_run(network: Network) -> LobbyRun {
        let lobby = Lobby {
            network,
            battle_net_entry: false,
            map: String::new(),
            game_type: 2,
            subtype: 0,
            game: String::new(),
            settings: Settings::default(),
            race: race::RANDOM,
        };
        LobbyRun::new(lobby)
    }

    fn wished() -> Seats {
        Seats::new(Config::default().slots(&Picked::default()))
    }

    use LobbyAct::{Command, Drop};

    fn seats(shown: &[(u8, u8)], teams: &[u8]) -> Vec<Seat> {
        let team = |slot: usize| teams.get(slot).copied().unwrap_or(0);
        shown.iter().enumerate().map(|(slot, (kind, _))| Seat { kind: *kind, team: team(slot), storm: 10 + slot as u32 }).collect()
    }

    #[test]
    fn the_host_asks_for_each_slot_by_lobby_command_and_then_its_race() {
        let mut run = wished();
        run.shown[..8].copy_from_slice(&[
            (slot_type::HUMAN, 0),
            (slot_type::OPEN, u8::MAX),
            (slot_type::OPEN, u8::MAX),
            (slot_type::COMPUTER, 6),
            (slot_type::CLOSED, 0),
            (slot_type::COMPUTER, 0),
            (slot_type::OPEN, 0),
            (slot_type::OPEN, 0),
        ]);
        run.wish[1] = SlotWish { kind: SlotKind::Computer, race: Some(race::ZERG) };
        run.wish[2] = SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) };
        run.wish[3] = SlotWish { kind: SlotKind::Computer, race: Some(race::PROTOSS) };
        run.wish[4] = SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) };
        run.wish[5] = SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) };
        run.wish[6] = SlotWish { kind: SlotKind::Computer, race: Some(race::TERRAN) };
        run.asked[1..=5].fill(true);
        let table = seats(&run.shown, &[0; 8]);
        assert_eq!(
            slot_changes(&run, true, &table, Some(0), false),
            [
                (1, vec![Command([packet::CHANGE_SLOT, 1, 0]), Command([packet::CHANGE_RACE, 1, 0])]),
                (2, vec![Command([packet::CHANGE_SLOT, 2, 2])]),
                (3, vec![Command([packet::CHANGE_RACE, 3, 2])]),
                (4, vec![Command([packet::CHANGE_SLOT, 4, 1])]),
                (5, vec![Command([packet::CHANGE_SLOT, 5, 1])]),
            ]
        );
        run.shown[1] = (slot_type::COMPUTER, 0);
        run.shown[2] = (slot_type::CLOSED, 0);
        run.shown[3] = (slot_type::COMPUTER, 2);
        run.shown[4] = (slot_type::OPEN, 0);
        run.shown[5] = (slot_type::OPEN, 0);
        assert!(slot_changes(&run, true, &table, Some(0), false).is_empty());
    }

    #[test]
    fn a_player_in_the_slot_is_removed_before_the_slot_changes() {
        let mut run = wished();
        run.shown[0] = (slot_type::HUMAN, 0);
        for slot in 1..4 {
            run.shown[slot] = (slot_type::HUMAN, 1);
            run.asked[slot] = true;
        }
        run.wish[1] = SlotWish { kind: SlotKind::Computer, race: Some(race::TERRAN) };
        run.wish[2] = SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) };
        run.wish[3] = SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) };
        let table = seats(&run.shown, &[0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(
            slot_changes(&run, true, &table, Some(0), false),
            [
                (1, vec![Drop(11), Command([packet::CHANGE_SLOT, 1, 0])]),
                (2, vec![Drop(12), Command([packet::CHANGE_SLOT, 2, 1])]),
                (3, vec![Drop(13), Command([packet::CHANGE_SLOT, 3, 2])]),
            ]
        );
    }

    #[test]
    fn a_team_game_computer_removes_the_team_and_leaves_the_local_team_alone() {
        let mut run = wished();
        run.shown[..8].copy_from_slice(&[
            (slot_type::HUMAN, 0),
            (slot_type::OPEN, 0),
            (slot_type::HUMAN, 0),
            (slot_type::HUMAN, 0),
            (slot_type::OPEN, 0),
            (slot_type::OPEN, 0),
            (slot_type::OPEN, 0),
            (slot_type::OPEN, 0),
        ]);
        let table = seats(&run.shown, &[0, 0, 1, 1, 1, 2, 2, 2]);
        run.wish[1] = SlotWish { kind: SlotKind::Computer, race: Some(race::RANDOM) };
        run.wish[4] = SlotWish { kind: SlotKind::Computer, race: Some(race::RANDOM) };
        run.asked[1] = true;
        run.asked[4] = true;
        assert_eq!(
            slot_changes(&run, true, &table, Some(0), true),
            [(1, vec![]), (4, vec![Drop(12), Drop(13), Command([packet::CHANGE_SLOT, 4, 0]), Command([packet::CHANGE_RACE, 4, 6])])]
        );
    }

    #[test]
    fn the_local_players_slot_is_left_as_it_is() {
        let mut run = wished();
        run.shown[2] = (slot_type::HUMAN, 0);
        run.wish[2] = SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) };
        run.asked[2] = true;
        let table = seats(&run.shown, &[0; 8]);
        assert_eq!(slot_changes(&run, true, &table, Some(2), false), [(2, vec![])]);
    }

    #[test]
    fn only_the_host_sends_slot_commands() {
        let mut run = wished();
        run.asked[1] = true;
        assert!(slot_changes(&run, false, &[], None, false).is_empty());
    }

    #[test]
    fn a_single_player_game_takes_no_open_slot() {
        let mut menu = Menu::new(1, Some(1));
        menu.run = Some(lobby_run(Network::SinglePlayer));
        assert!(menu.set_slot(1, SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) }, Some(0)).is_err());
        menu.run = Some(lobby_run(Network::Host));
        assert!(menu.set_slot(1, SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) }, Some(0)).is_ok());
    }

    #[test]
    fn the_host_opens_and_closes_an_observer_slot_by_its_number_and_removes_the_observer_in_it() {
        let mut run = wished();
        run.shown[0] = (slot_type::HUMAN, 0);
        run.shown[8..].copy_from_slice(&[
            (slot_type::CLOSED, 0),
            (slot_type::OBSERVER_OPEN, 0),
            (slot_type::OBSERVER, 0),
            (slot_type::OBSERVER_OPEN, 0),
        ]);
        run.wish[8] = SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) };
        run.wish[9] = SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) };
        run.wish[10] = SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) };
        run.wish[11] = SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) };
        run.asked[8..].fill(true);
        let table = seats(&run.shown, &[]);
        assert_eq!(
            slot_changes(&run, true, &table, Some(0), true),
            [
                (8, vec![Command([packet::CHANGE_SLOT, 0x80, 1])]),
                (9, vec![Command([packet::CHANGE_SLOT, 0x81, 2])]),
                (10, vec![Drop(20), Command([packet::CHANGE_SLOT, 0x82, 2])]),
            ]
        );
        assert_eq!(
            slot_changes(&run, true, &table, Some(10), true),
            [(8, vec![Command([packet::CHANGE_SLOT, 0x80, 1])]), (9, vec![Command([packet::CHANGE_SLOT, 0x81, 2])]), (10, vec![])]
        );
    }

    #[test]
    fn an_observer_slot_takes_no_computer_and_a_single_player_game_has_none() {
        let mut menu = Menu::new(1, Some(1));
        menu.run = Some(lobby_run(Network::Host));
        assert!(menu.set_slot(8, SlotWish { kind: SlotKind::Computer, race: Some(race::RANDOM) }, Some(0)).is_err());
        assert!(menu.set_slot(11, SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) }, Some(0)).is_ok());
        menu.run = Some(lobby_run(Network::SinglePlayer));
        assert!(menu.set_slot(8, SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) }, Some(0)).is_err());
        menu.run = Some(lobby_run(Network::Join));
        assert!(menu.set_slot(8, SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) }, Some(0)).is_err());
    }

    #[test]
    fn a_slot_request_that_showed_is_not_sent_again_to_the_player_who_then_sits_there() {
        let mut menu = Menu::new(1, Some(1));
        menu.run = Some(lobby_run(Network::Host));
        menu.set_slot(1, SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) }, Some(0)).unwrap();
        menu.set_slot(8, SlotWish { kind: SlotKind::Open, race: Some(race::RANDOM) }, Some(0)).unwrap();
        let run = &mut menu.seats;
        run.shown[0] = (slot_type::HUMAN, 0);
        run.shown[1] = (slot_type::OPEN, 0);
        run.shown[8] = (slot_type::OBSERVER_OPEN, 0);
        assert!(slot_changes(run, true, &seats(&run.shown, &[]), Some(0), false).is_empty());
        run.slots_shown();
        run.shown[1] = (slot_type::HUMAN, 1);
        run.shown[8] = (slot_type::OBSERVER, 0);
        menu.set_slot(2, SlotWish { kind: SlotKind::Computer, race: Some(race::ZERG) }, Some(0)).unwrap();
        let run = &menu.seats;
        assert_eq!(
            slot_changes(run, true, &seats(&run.shown, &[]), Some(0), false),
            [(2, vec![Command([packet::CHANGE_SLOT, 2, 0]), Command([packet::CHANGE_RACE, 2, 0])])]
        );
    }

    #[test]
    fn a_player_who_moved_chooses_the_race_of_the_slot_it_sits_in_now() {
        let human = |race| SlotWish { kind: SlotKind::Human, race: Some(race) };
        let mut menu = Menu::new(1, Some(1));
        menu.run = Some(lobby_run(Network::Join));
        assert!(menu.set_slot(3, human(race::ZERG), Some(3)).is_ok());
        assert_eq!(menu.picked.own, Some(race::ZERG));
        assert!(menu.set_slot(0, human(race::TERRAN), Some(3)).is_err());
        assert!(menu.set_slot(2, SlotWish { kind: SlotKind::Closed, race: Some(race::RANDOM) }, Some(3)).is_err());
        assert!(menu.set_slot(3, human(race::TERRAN), None).is_err());
        menu.undo_slot();
        assert_eq!(menu.picked.own, None);
        menu.run = Some(lobby_run(Network::Host));
        assert!(menu.set_slot(5, human(race::PROTOSS), Some(5)).is_ok());
        assert!(menu.set_slot(0, human(race::PROTOSS), Some(5)).is_err());
        assert!(menu.set_slot(0, SlotWish { kind: SlotKind::Computer, race: Some(race::PROTOSS) }, Some(5)).is_ok());
        assert!(menu.set_slot(9, human(race::PROTOSS), Some(9)).is_err());
        menu.run = Some(lobby_run(Network::SinglePlayer));
        assert!(menu.set_slot(0, human(race::TERRAN), None).is_ok());
    }

    #[test]
    fn a_lobby_whose_players_all_watch_cannot_start_and_a_request_for_its_start_fails() {
        let mut rows = [(slot_type::CLOSED, 0); SLOTS];
        rows[1] = (slot_type::COMPUTER, 0);
        rows[2] = (slot_type::OPEN, 0);
        rows[8] = (slot_type::OBSERVER, 0);
        rows[9] = (slot_type::OBSERVER_OPEN, 0);
        let refused = start_players(&rows).unwrap_err();
        rows[3] = (slot_type::HUMAN, 0);
        assert_eq!(start_players(&rows), Ok(()));
        let mut run = lobby_run(Network::Host);
        run.fail(refused.clone());
        run.fail("later".to_owned());
        assert_eq!(run.progress(), Progress::Failed(refused));
    }

    #[test]
    fn the_settings_seat_their_computers_and_close_the_rest_and_a_slot_no_one_asked_for_takes_what_the_screen_shows() {
        let config = Config { enemy_count: 2, ..Config::default() };
        let picked = Picked { own: None, enemy: [None, Some(race::ZERG), None, None, None, None, None, None] };
        let slots = config.slots(&picked);
        assert_eq!(slots[0], SlotWish { kind: SlotKind::Human, race: None });
        assert_eq!(slots[1], SlotWish { kind: SlotKind::Computer, race: Some(race::ZERG) });
        assert_eq!(slots[2], SlotWish { kind: SlotKind::Computer, race: None });
        assert!(slots[3..].iter().all(|slot| *slot == SlotWish { kind: SlotKind::Closed, race: None }));
        let mut menu = Menu::new(1, Some(1));
        menu.seats = Seats::new(slots);
        menu.seats.shown[2] = (slot_type::CLOSED, u8::MAX);
        menu.give_up_slot(2);
        assert_eq!(menu.seats.wish[2], SlotWish { kind: SlotKind::Closed, race: None });
        menu.run = Some(lobby_run(Network::SinglePlayer));
        menu.set_slot(3, SlotWish { kind: SlotKind::Computer, race: Some(race::TERRAN) }, None).unwrap();
        menu.give_up_slot(3);
        assert_eq!((menu.seats.wish[3].kind, menu.seats.asked[3]), (SlotKind::Closed, false));
    }

    fn seat(kind: u8, team: u8, storm: u32) -> Seat {
        Seat { kind, team, storm }
    }

    #[test]
    fn the_host_swaps_two_slots_and_the_move_shows_once_the_player_sits_in_the_other() {
        let mut table = vec![seat(slot_type::OPEN, 0, 0); SLOTS];
        table[0] = seat(slot_type::HUMAN, 0, 0);
        table[3] = seat(slot_type::HUMAN, 1, 7);
        table[9] = seat(slot_type::OBSERVER_OPEN, 0, 0);
        let (command, moved) = plan_move(Network::Host, &table, Some(0), 3, 9).unwrap();
        assert_eq!((command, moved), (vec![packet::SWAP_SLOTS, 3, 0x81], Moved::Swapped { to: 9, storm: 7 }));
        assert!(!moved.shows(&table, Some(0)));
        table.swap(3, 9);
        table[9].kind = slot_type::OBSERVER;
        assert!(moved.shows(&table, Some(0)));
        assert_eq!(plan_move(Network::Host, &table, Some(0), 0, 8).unwrap().0, [packet::SWAP_SLOTS, 0, 0x80]);
        assert!(plan_move(Network::Host, &table, Some(0), 3, 8).is_err());
        assert!(plan_move(Network::SinglePlayer, &table, Some(0), 0, 8).is_err());
    }

    #[test]
    fn the_host_opens_an_observer_slot_before_it_moves_there() {
        let mut table = vec![seat(slot_type::OPEN, 0, 0); SLOTS];
        table[0] = seat(slot_type::HUMAN, 0, 1);
        table[8..].fill(seat(slot_type::CLOSED, 0, 0));
        assert_eq!(watch_command(Network::Host, &table, Some(0)), Some(vec![packet::CHANGE_SLOT, 0x80, 1]));
        table[8] = seat(slot_type::OBSERVER_OPEN, 0, 0);
        assert_eq!(watch_command(Network::Host, &table, Some(0)), Some(vec![packet::SWAP_SLOTS, 0, 0x80]));
        assert_eq!(watch_command(Network::Host, &table, None), None);
    }

    #[test]
    fn a_joined_player_waits_for_an_open_observer_slot_and_then_asks_to_watch() {
        let mut table = vec![seat(slot_type::OPEN, 0, 0); SLOTS];
        table[2] = seat(slot_type::HUMAN, 1, 5);
        table[8..].fill(seat(slot_type::CLOSED, 0, 0));
        assert_eq!(watch_command(Network::Join, &table, Some(2)), None);
        table[10] = seat(slot_type::OBSERVER_OPEN, 0, 0);
        assert_eq!(watch_command(Network::Join, &table, Some(2)), Some(vec![packet::WATCH, packet::ANY_TEAM, 1, 2]));
    }

    #[test]
    fn a_joined_player_asks_to_watch_or_to_play_for_a_team_and_moves_only_itself() {
        let mut table = vec![seat(slot_type::OPEN, 0, 0); SLOTS];
        table[2] = seat(slot_type::HUMAN, 1, 5);
        table[5] = seat(slot_type::OPEN, 2, 0);
        table[4] = seat(slot_type::HUMAN, 0, 6);
        let (command, moved) = plan_move(Network::Join, &table, Some(2), 2, 10).unwrap();
        assert_eq!((command, moved), (vec![packet::WATCH, packet::ANY_TEAM, 1, 2], Moved::Watching));
        assert!(!moved.shows(&table, Some(2)));
        assert!(moved.shows(&table, Some(8)));
        assert!(plan_move(Network::Join, &table, Some(2), 4, 10).is_err());
        assert!(plan_move(Network::Join, &table, Some(2), 2, 3).is_err());
        table[9] = seat(slot_type::OBSERVER, 0, 5);
        let (command, moved) = plan_move(Network::Join, &table, Some(9), 9, 5).unwrap();
        assert_eq!((command, moved), (vec![packet::WATCH, 2, 0, 0x81], Moved::Playing { team: 2 }));
        assert!(!moved.shows(&table, Some(4)));
        assert!(moved.shows(&table, Some(5)));
        assert!(plan_move(Network::Join, &table, Some(9), 9, 10).is_err());
    }
}
