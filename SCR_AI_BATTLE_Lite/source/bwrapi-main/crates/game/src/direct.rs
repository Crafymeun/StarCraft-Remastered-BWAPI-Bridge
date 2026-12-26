//! A network match started from the menus without the lobby: the game's own functions set up a local session, the map,
//! the players and the seed as its lobby would have, one step a pass, and the menus are then left for the match loop.
//! A game function that fails can put up a message inside the call and not come back, so each step checks what its
//! call needs before it makes it, and a call's result decides whether the next step comes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bwrapi_engine::stage::{self, stage_flag};
use bwrapi_layout::bwgame::{
    BWGAME_PLAYER_COUNT, BWGAME_PLAYER_SLOTS, BWGAME_RANDOM_LOBBY_COLOR, LOBBY_NAMES_OFFSET, LOBBY_NAME_BYTES, LOBBY_OBSERVER_FIRST_ID,
    LOBBY_OBSERVER_FIRST_ROW, LOBBY_OBSERVER_SLOTS, LOBBY_TABLE_BYTES, PLAYER_IDENTITY_ENTRY_STRIDE as ROW, PLAYER_IDENTITY_ID_OFFSET,
    PLAYER_IDENTITY_NAME_BYTES, PLAYER_IDENTITY_NAME_OFFSET, PLAYER_IDENTITY_RACE_OFFSET, PLAYER_IDENTITY_STORM_OFFSET, PLAYER_IDENTITY_TEAM_OFFSET,
    PLAYER_IDENTITY_TYPE_OFFSET,
};
use bwrapi_layout::setup::{
    game_data, lobby_state, main_state, net_player, DEFAULT_TURN_RATE, DESCRIPTION_BYTES, FASTEST_SPEED, LAN_PROVIDER, LEAVE_CODE, MAP_INFO_BYTES,
    MODE_STARTED, NO_SAVE, NO_SESSION_SLOT, SEED_COMMAND, SEED_COMMAND_BYTES, SESSION_INFO_BYTES, SESSION_KIND, SESSION_MODE, UNSEATED,
};
use bwrapi_layout::{game_type, race, slot_type, Layout, USE_MAP_SETTINGS_FLAGS};
use bwrapi_memory::{ProcessMemory, ProcessMemoryExt};
use bwrapi_protocol::requests::{Request, Seat};

/// A provider just chosen may refuse a session for a moment, and its refusal reads the same as a lasting one.
const SESSION_WAIT: Duration = Duration::from_secs(5);
/// The screens the game leaves by itself (its title, a sign-in) stand for some seconds before the main menu, and the
/// game shows no difference between one of them and a screen it stays on.
const MENUS_WAIT: Duration = Duration::from_secs(20);

/// The game's functions a match setup calls; `Game::call` runs one and returns what it returns.
pub(crate) enum Call<'a> {
    StartNetworking,
    ChooseProvider(u32),
    LoadMap {
        path: &'a [u8],
        info: &'a mut [u8; MAP_INFO_BYTES],
    },
    GameTypeSettings {
        game_type: u32,
        subtype: u32,
    },
    DescribeGame {
        part: &'a [u8],
        out: &'a mut [u8; DESCRIPTION_BYTES],
    },
    CreateSession {
        name: &'a [u8],
        description: &'a [u8],
        kind: u32,
        category: u32,
        settings: usize,
        players: u32,
        info: &'a [u8; SESSION_INFO_BYTES],
    },
    LocalSessionPlayer,
    NameSessionPlayer(u8),
    StartGameNetwork,
    SessionMode,
    SetSessionMode(u32),
    LobbyCommands(&'a [u8]),
    LeaveSession(usize),
    SetMainState(u32),
    EndScreen(usize),
}

pub(crate) trait Game {
    fn memory(&self) -> &dyn ProcessMemory;
    fn write(&self, address: usize, bytes: &[u8]);
    fn call(&self, call: Call<'_>) -> usize;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Menus,
    Name,
    Networking,
    Provider,
    Map,
    Settings,
    Session,
    OwnSlot,
    GameData,
    Network,
    Seats,
    Closing,
    Seed,
    Starting,
    Escape,
    Loading,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::Menus => "the menus",
            Self::Name => "the player's name",
            Self::Networking => "the network providers",
            Self::Provider => "the local network provider",
            Self::Map => "the map",
            Self::Settings => "the game type",
            Self::Session => "the session",
            Self::OwnSlot => "the local player's storm id",
            Self::GameData => "the game's data",
            Self::Network => "the game network",
            Self::Seats => "the players",
            Self::Closing => "closing the game to joins",
            Self::Seed => "the seed",
            Self::Starting => "the start",
            Self::Escape => "leaving the menus",
            Self::Loading => "the match's start",
        }
    }
}

/// A request's match as the game takes it: names stay UTF-8, as the game keeps them; only the map's path, which the game
/// opens as a file, is written in the system code page (by `drive`).
pub(crate) struct Plan {
    pub map: PathBuf,
    pub game_name: Vec<u8>,
    pub game_type: u32,
    pub subtype: u32,
    pub seed: u32,
    pub turn_rate: u32,
    pub latency: u32,
    pub local: u8,
    pub seats: Vec<Seat>,
    /// The network id each seat sits at while the lobby's state stands: a person's own, and an observer's the lowest id no
    /// person has, which the game moves to the observer's own id of 8 and above when the match starts.
    nets: Vec<u8>,
}

impl Plan {
    pub(crate) fn of(request: &Request) -> Result<Self, String> {
        if let Some(problem) = bwrapi_protocol::requests::match_problem(request) {
            return Err(problem);
        }
        let roster = &request.roster;
        if !roster.seats().iter().any(|seat| seat.kind == slot_type::HUMAN) {
            return Err("no person sits in a player slot, and the game plays no match without one".to_owned());
        }
        let mut plan = Self {
            map: PathBuf::from(crate::mailbox::text_of(&request.map)),
            game_name: crate::mailbox::text_of(&request.game).into_bytes(),
            game_type: request.game_type,
            subtype: roster.subtype,
            seed: roster.seed,
            turn_rate: if request.turn_rate == 0 { DEFAULT_TURN_RATE } else { request.turn_rate },
            latency: roster.latency,
            local: roster.local as u8,
            seats: roster.seats().to_vec(),
            nets: Vec::new(),
        };
        plan.nets = plan.lobby_ids();
        if plan.game_name.is_empty() {
            plan.game_name = name_bytes(plan.creator()).to_vec();
        }
        Ok(plan)
    }

    fn lobby_ids(&self) -> Vec<u8> {
        let mut taken = self.seats.iter().filter(|seat| seat.kind == slot_type::HUMAN).fold(0u16, |taken, seat| taken | 1 << seat.storm);
        let mut observers: Vec<usize> = (0..self.seats.len()).filter(|&index| self.seats[index].kind == slot_type::OBSERVER).collect();
        observers.sort_by_key(|&index| self.seats[index].slot);
        let mut ids: Vec<u8> = self.seats.iter().map(|seat| seat.storm).collect();
        for index in observers {
            let id = (0..BWGAME_PLAYER_SLOTS as u8).find(|id| taken & 1 << id == 0).expect("a checked roster has at most 12 people");
            taken |= 1 << id;
            ids[index] = id;
        }
        ids
    }

    fn local_seat(&self) -> &Seat {
        self.seats.iter().find(|seat| is_person(seat) && seat.storm == self.local).expect("a checked roster seats its local person")
    }

    /// The network id the local person sits at while the lobby's state stands.
    fn local_net(&self) -> u8 {
        self.people().find(|(seat, _)| seat.storm == self.local).map(|(_, net)| net).expect("a checked roster seats its local person")
    }

    /// Every game names its creator the same: the player with the lowest network id.
    fn creator(&self) -> &Seat {
        self.seats.iter().filter(|seat| seat.kind == slot_type::HUMAN).min_by_key(|seat| seat.storm).expect("a checked roster has a person")
    }

    /// A team of a type of teams that has a computer is all computers of one race, as the lobby keeps it: the team's
    /// other slots take a computer of that race.
    fn fill_computer_teams(&mut self, forces: &[u8; BWGAME_PLAYER_COUNT]) -> Result<(), Stop> {
        let force = |seat: &Seat| forces[usize::from(seat.slot)];
        let computers: Vec<Seat> = self.seats.iter().filter(|seat| seat.kind == slot_type::COMPUTER && force(seat) != 0).copied().collect();
        for computer in computers {
            let team = force(&computer);
            if self
                .seats
                .iter()
                .any(|seat| seat.kind != slot_type::OBSERVER && force(seat) == team && (seat.kind, seat.race) != (computer.kind, computer.race))
            {
                return Err(Stop::Failed(format!("team {team} holds a computer with a person or with a computer of another race")));
            }
            for slot in (0..BWGAME_PLAYER_COUNT as u8).filter(|slot| forces[usize::from(*slot)] == team) {
                if !self.seats.iter().any(|seat| seat.kind != slot_type::OBSERVER && seat.slot == slot) {
                    self.seats.push(Seat { slot, ..computer });
                    self.nets.push(computer.storm);
                }
            }
        }
        Ok(())
    }

    /// The seats of people, players and observers, with the network id each sits at.
    fn people(&self) -> impl Iterator<Item = (&Seat, u8)> {
        self.seats.iter().zip(self.nets.iter().copied()).filter(|(seat, _)| is_person(seat))
    }
}

fn is_person(seat: &Seat) -> bool {
    matches!(seat.kind, slot_type::HUMAN | slot_type::OBSERVER)
}

/// The game's player id of a seat: a player's slot, an observer's from `LOBBY_OBSERVER_FIRST_ID`.
fn player_id(seat: &Seat) -> u32 {
    if seat.kind == slot_type::OBSERVER {
        u32::from(LOBBY_OBSERVER_FIRST_ID) + u32::from(seat.slot)
    } else {
        u32::from(seat.slot)
    }
}

/// The row of a seat in the lobby's live player table.
fn table_row(seat: &Seat) -> usize {
    if seat.kind == slot_type::OBSERVER {
        LOBBY_OBSERVER_FIRST_ROW + usize::from(seat.slot)
    } else {
        usize::from(seat.slot)
    }
}

fn name_bytes(seat: &Seat) -> &[u8] {
    let end = seat.name.iter().position(|byte| *byte == 0).unwrap_or(seat.name.len());
    &seat.name[..end]
}

fn padded<const N: usize>(text: &[u8]) -> [u8; N] {
    let mut out = [0; N];
    let length = text.len().min(N - 1);
    out[..length].copy_from_slice(&text[..length]);
    out
}

/// What the loaded map says about itself and its slots.
#[derive(Clone, Debug, Default)]
struct MapFacts {
    width: u16,
    height: u16,
    tileset: u16,
    title: Vec<u8>,
    file_name: Vec<u8>,
    /// The map's player table: the slot type, the race and the force of each player slot.
    slot_types: [u8; BWGAME_PLAYER_COUNT],
    races: [u8; BWGAME_PLAYER_COUNT],
    forces: [u8; BWGAME_PLAYER_COUNT],
    selectable: [u8; BWGAME_PLAYER_COUNT],
}

impl MapFacts {
    /// Lays the player slots out as the lobby of the game type does: a type of teams opens every slot and deals them to
    /// its teams in order, Top vs Bottom gives the map's first slots to the first team and the rest to the second, the
    /// map's own settings keep its forces, and any other type has none.
    fn lay_out(&mut self, game_type: u32, settings: &[u8; game_data::SETTINGS_BYTES], map_settings: bool) {
        let teams = usize::from(settings[game_data::SETTINGS_TEAMS]);
        if teams != 0 {
            let mut slot = 0;
            for team in 0..teams {
                for _ in 0..(BWGAME_PLAYER_COUNT - slot).div_ceil(teams - team) {
                    self.slot_types[slot] = slot_type::OPEN;
                    self.races[slot] = race::UNSET;
                    self.forces[slot] = team as u8 + 1;
                    slot += 1;
                }
            }
        } else if game_type == game_type::TOP_VS_BOTTOM {
            let value = game_data::SETTINGS_VALUE;
            let top = u32::from_le_bytes([settings[value], settings[value + 1], settings[value + 2], settings[value + 3]]) as usize;
            let slots = (0..BWGAME_PLAYER_COUNT).filter(|slot| matches!(self.slot_types[*slot], slot_type::OPEN | slot_type::COMPUTER));
            for (seat, slot) in slots.enumerate() {
                self.forces[slot] = if seat < top { 1 } else { 2 };
            }
        } else if !map_settings {
            self.forces = [0; BWGAME_PLAYER_COUNT];
        }
    }

    /// The slot type, race and force of a player slot, as the rows of the game's player tables hold them in a row.
    fn slot_row(&self, slot: usize) -> [u8; 3] {
        [self.slot_types[slot], self.races[slot], self.forces[slot]]
    }

    fn player_slots(&self) -> u8 {
        self.slot_types.iter().filter(|kind| matches!(**kind, slot_type::OPEN | slot_type::COMPUTER)).count() as u8
    }
}

pub(crate) struct Run {
    plan: Plan,
    step: Step,
    map_path: Vec<u8>,
    map: MapFacts,
    settings: usize,
    map_settings: bool,
    data: [u8; game_data::BYTES],
    description: [u8; DESCRIPTION_BYTES],
    leaving: Leaving,
    since: Option<Instant>,
    /// What the setup wrote, as the game held it before, in the order it was written.
    journal: Vec<Undo>,
    name: Option<Undo>,
    session: bool,
    matched: bool,
}

/// A value the setup wrote and what the game held there before.
struct Undo {
    address: usize,
    old: Vec<u8>,
}

fn put(journal: &mut Vec<Undo>, game: &dyn Game, address: usize, bytes: &[u8]) {
    let mut old = vec![0; bytes.len()];
    if game.memory().read_into(address, &mut old).is_ok() {
        journal.push(Undo { address, old });
    }
    game.write(address, bytes);
}

/// The menu screens backed out of down to the main menu, the score screen of a match first.
#[derive(Default)]
pub(crate) struct Leaving {
    started: bool,
    left_score: bool,
    since: Option<Instant>,
}

impl Leaving {
    /// `true` once the main menu stands alone.
    fn step(&mut self, at: &Reads, seen: Seen<'_>) -> Result<(bool, Ask), String> {
        let ready = seen.stage.is_some_and(|stage| stage.stage == stage::kind::MENU && stage.flags & stage_flag::IMAGES_READY != 0);
        if !ready {
            return Ok((false, Ask::Nothing));
        }
        let stands = |this: &Self| this.since.is_some_and(|since| since.elapsed() > MENUS_WAIT);
        let stood = |front: &str| format!("the menus stood on {front} for {} s, which a match does not start from", MENUS_WAIT.as_secs());
        if !self.started {
            self.started = true;
            self.since = Some(Instant::now());
            return Ok((false, Ask::BackOut));
        }
        if !seen.backed_out {
            return if stands(self) { Err(stood(seen.front)) } else { Ok((false, Ask::Nothing)) };
        }
        if seen.front == bwrapi_layout::dialogs::end::NAME && !self.left_score {
            self.left_score = true;
            return Ok((false, Ask::LeaveScore));
        }
        let alone =
            seen.front == bwrapi_layout::dialogs::main_menu::NAME && at.u32(at.layout.match_setup.screens.modal_count).is_ok_and(|count| count == 1);
        if alone {
            return Ok((true, Ask::Nothing));
        }
        if stands(self) {
            return Err(stood(seen.front));
        }
        Ok((false, Ask::Nothing))
    }
}

/// What the game shows outside the setup's own reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen<'a> {
    pub stage: Option<stage::Stage>,
    /// The name of the game's current modal screen.
    pub front: &'a str,
    /// The menus' back-out has ended, or none runs.
    pub backed_out: bool,
}

/// What `advance` asks of the menus besides its own calls.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Nothing,
    BackOut,
    /// Leave the score screen of a match for the screens before it, which the back-out then leaves.
    LeaveScore,
}

type Outcome = Option<Result<(), String>>;

impl Run {
    pub(crate) fn new(plan: Plan, map_path: Vec<u8>, file_name: Vec<u8>) -> Self {
        Self {
            plan,
            step: Step::Menus,
            map_path,
            map: MapFacts { file_name, ..MapFacts::default() },
            settings: 0,
            map_settings: false,
            data: [0; game_data::BYTES],
            description: [0; DESCRIPTION_BYTES],
            leaving: Leaving::default(),
            since: None,
            journal: Vec::new(),
            name: None,
            session: false,
            matched: false,
        }
    }

    /// One step: `None` while the setup goes on. The reason of a failure names the step.
    pub(crate) fn advance(&mut self, game: &dyn Game, layout: &Layout, seen: Seen<'_>) -> (Outcome, Ask) {
        let step = self.step;
        match self.take_step(game, layout, seen) {
            Ok(ask) => (None, ask),
            Err(Stop::Done) => (Some(Ok(())), Ask::Nothing),
            Err(Stop::Failed(reason)) => (Some(Err(format!("{}: {reason}", step.name()))), Ask::Nothing),
        }
    }

    fn take_step(&mut self, game: &dyn Game, layout: &Layout, seen: Seen<'_>) -> Result<Ask, Stop> {
        let at = Reads { game, layout };
        let setup = &layout.match_setup;
        let in_match = seen.stage.is_some_and(|stage| stage.stage == stage::kind::MATCH || stage.stage == stage::kind::LOADING);
        if self.step < Step::Escape && in_match {
            return Err(Stop::Failed("a match is running".to_owned()));
        }
        if self.step > Step::Menus && self.step < Step::Escape {
            at.expect_menus()?;
        }
        match self.step {
            Step::Menus => {
                let (done, ask) = self.leaving.step(&at, seen).map_err(Stop::Failed)?;
                if done {
                    self.step = Step::Name;
                }
                return Ok(ask);
            }
            Step::Name => {
                if at.u8(setup.session_slot)? != NO_SESSION_SLOT {
                    return Err(Stop::Failed("the game holds a network session already".to_owned()));
                }
                let name = name_bytes(self.plan.local_seat());
                let mut field = vec![0; setup.local_name_bytes];
                let length = name.len().min(setup.local_name_bytes - 1);
                field[..length].copy_from_slice(&name[..length]);
                let address = at.module(setup.local_name);
                let mut old = vec![0; setup.local_name_bytes];
                at.read(address, &mut old)?;
                self.name = Some(Undo { address, old });
                game.write(address, &field);
                self.step = Step::Networking;
            }
            Step::Networking => {
                at.call(Call::StartNetworking)?;
                self.step = Step::Provider;
            }
            Step::Provider => {
                let chosen = at.call(Call::ChooseProvider(LAN_PROVIDER))?;
                if chosen == 0 || at.u32(layout.network_provider)? != LAN_PROVIDER {
                    return Err(Stop::Failed("the game did not take its local network provider".to_owned()));
                }
                self.step = Step::Map;
            }
            Step::Map => {
                let root = at.root()?;
                put(&mut self.journal, game, at.module(layout.scalars.session_network_in_match_offset), &[1]);
                put(&mut self.journal, game, root + layout.bwgame.expansion_offset, &[1]);
                let mut info = [0; MAP_INFO_BYTES];
                if at.call(Call::LoadMap { path: &self.map_path, info: &mut info })? == 0 {
                    return Err(Stop::Failed(format!("the game could not load {}", self.plan.map.display())));
                }
                self.map = at.map_facts(std::mem::take(&mut self.map.file_name))?;
                self.step = Step::Settings;
            }
            Step::Settings => {
                let settings = at.call(Call::GameTypeSettings { game_type: self.plan.game_type, subtype: self.plan.subtype })?;
                if settings == 0 {
                    return Err(Stop::Failed(format!("the game has no game type {} with the setting {}", self.plan.game_type, self.plan.subtype)));
                }
                let mut bytes = [0; game_data::SETTINGS_BYTES];
                at.read(settings, &mut bytes)?;
                self.map_settings = uses_map_settings(&bytes);
                self.map.lay_out(self.plan.game_type, &bytes, self.map_settings);
                seats_fit(&self.plan, &self.map, self.map_settings)?;
                if bytes[game_data::SETTINGS_TEAMS] != 0 {
                    self.plan.fill_computer_teams(&self.map.forces)?;
                }
                self.settings = settings;
                self.data = build_game_data(&self.plan, &self.map, &bytes);
                let part = description_input(&self.data);
                let mut out = [0; DESCRIPTION_BYTES];
                if at.call(Call::DescribeGame { part: &part, out: &mut out })? == 0 {
                    return Err(Stop::Failed("the game could not describe the game".to_owned()));
                }
                self.description = out;
                self.step = Step::Session;
            }
            Step::Session => {
                if self.since.is_none() && (at.u8(setup.session_slot)? != NO_SESSION_SLOT || at.u8(setup.local_name)? == 0) {
                    return Err(Stop::Failed("the game holds a session already, or no player name".to_owned()));
                }
                let name = padded::<{ game_data::NAME_BYTES + 1 }>(&self.plan.game_name);
                let mut info = [0; SESSION_INFO_BYTES];
                let file = &self.map.file_name;
                info[..file.len().min(SESSION_INFO_BYTES - 1)].copy_from_slice(&file[..file.len().min(SESSION_INFO_BYTES - 1)]);
                let settings = &self.data[game_data::SETTINGS..];
                let kind = u32::from_le_bytes([settings[0], settings[1], settings[2], settings[3]]);
                let category = game_data::session_category(settings[game_data::SETTINGS_CATEGORY]);
                self.session = true;
                let created = at.call(Call::CreateSession {
                    name: &name,
                    description: &self.description,
                    kind,
                    category,
                    settings: self.settings,
                    players: u32::from(self.map.player_slots()),
                    info: &info,
                })?;
                if created == 0 {
                    if self.since.get_or_insert_with(Instant::now).elapsed() < SESSION_WAIT {
                        return Ok(Ask::Nothing);
                    }
                    return Err(Stop::Failed(format!("the game did not create its session in {} s of asking", SESSION_WAIT.as_secs())));
                }
                self.since = None;
                put(&mut self.journal, game, at.module(layout.stage.session_active), &1u32.to_le_bytes());
                self.step = if self.plan.local_net() == 0 { Step::GameData } else { Step::OwnSlot };
            }
            Step::OwnSlot => {
                let node = at.call(Call::LocalSessionPlayer)?;
                if node == 0 {
                    return Err(Stop::Failed("the session has no local player".to_owned()));
                }
                let local = self.plan.local_net();
                put(&mut self.journal, game, node + setup.session_player_slot, &[local]);
                put(&mut self.journal, game, at.module(setup.session_slot), &[local]);
                put(&mut self.journal, game, at.module(setup.local_storm), &u32::from(local).to_le_bytes());
                at.call(Call::NameSessionPlayer(local))?;
                self.step = Step::GameData;
            }
            Step::GameData => {
                put(&mut self.journal, game, at.module(layout.lobby_races.game_template), &self.data);
                put(&mut self.journal, game, at.module(setup.game_flags), &0u32.to_le_bytes());
                let mut name = vec![0; setup.game_name_bytes];
                let length = self.plan.game_name.len().min(name.len() - 1);
                name[..length].copy_from_slice(&self.plan.game_name[..length]);
                put(&mut self.journal, game, at.module(setup.game_name), &name);
                self.step = Step::Network;
            }
            Step::Network => {
                if at.u32(layout.stage.session_active)? == 0 || at.u32(layout.lobby_races.game_template + game_data::SAVE)? != 0 {
                    return Err(Stop::Failed("the game holds no new session".to_owned()));
                }
                if at.call(Call::StartGameNetwork)? == 0 || at.u8(setup.lobby_state)? != lobby_state::NETWORK {
                    return Err(Stop::Failed("the game did not set up its network".to_owned()));
                }
                self.step = Step::Seats;
            }
            Step::Seats => {
                let table = bwrapi_engine::lobby::live_table(game.memory(), layout, &layout.lobby_races)
                    .ok_or_else(|| Stop::Failed("the game has no player table".to_owned()))?;
                // The game's network start keeps the map's own slot types, which the match start goes back to: the
                // layout comes after it.
                for slot in 0..BWGAME_PLAYER_COUNT {
                    let row = at.module(layout.lobby_races.map_players) + slot * ROW + PLAYER_IDENTITY_TYPE_OFFSET;
                    put(&mut self.journal, game, row, &self.map.slot_row(slot));
                }
                for (address, bytes) in seat_writes(&self.plan, layout, at.module(0), table, &self.map) {
                    put(&mut self.journal, game, address, &bytes);
                }
                self.step = Step::Closing;
            }
            Step::Closing => {
                let mode = at.call(Call::SessionMode)?;
                if mode == usize::MAX || at.call(Call::SetSessionMode(mode as u32 | MODE_STARTED))? == 0 {
                    return Err(Stop::Failed("the session's game could not be closed to joins".to_owned()));
                }
                self.step = Step::Seed;
            }
            Step::Seed => {
                at.call(Call::LobbyCommands(&seed_command(self.plan.seed)))?;
                if at.u32(layout.replay.header + layout.replay.seed)? != self.plan.seed {
                    return Err(Stop::Failed("the game did not take the seed".to_owned()));
                }
                self.step = Step::Starting;
            }
            Step::Starting => {
                put(&mut self.journal, game, at.module(setup.lobby_state), &[lobby_state::STARTING]);
                for (address, bytes) in net_player_writes(&self.plan, layout, at.module(0)) {
                    put(&mut self.journal, game, address, &bytes);
                }
                self.step = Step::Escape;
            }
            Step::Escape => {
                let screen = at.front_screen()?;
                let root = at.root()?;
                for (address, bytes) in escape_writes(layout, at.module(0), root, &self.map.selectable) {
                    put(&mut self.journal, game, address, &bytes);
                }
                at.call(Call::SetMainState(main_state::START_MATCH))?;
                game.call(Call::EndScreen(screen));
                self.step = Step::Loading;
            }
            Step::Loading => {
                let stage = seen.stage.map(|stage| stage.stage);
                if stage == Some(stage::kind::MATCH) {
                    if at.u32(layout.replay.header + layout.replay.seed)? != self.plan.seed {
                        return Err(Stop::Failed("the match runs with another seed".to_owned()));
                    }
                    // The match moves an observer off the row it joined at; a lobby's move to an observer slot leaves that row empty.
                    for (_, net) in self.plan.people().filter(|(seat, _)| seat.kind == slot_type::OBSERVER) {
                        if at.u32(layout.players.net_player_to_game + 4 * usize::from(net))? == UNSEATED {
                            put(
                                &mut self.journal,
                                game,
                                at.module(setup.net_players + usize::from(net) * net_player::BYTES),
                                &[0; net_player::BYTES],
                            );
                        }
                    }
                    self.matched = true;
                    return Err(Stop::Done);
                }
                if stage == Some(stage::kind::MENU) && at.u32(layout.stage.main_state)? == main_state::MENUS {
                    return Err(Stop::Failed("the game did not enter the match".to_owned()));
                }
            }
        }
        Ok(Ask::Nothing)
    }
}

enum Stop {
    Done,
    Failed(String),
}

struct Reads<'a> {
    game: &'a dyn Game,
    layout: &'a Layout,
}

impl Reads<'_> {
    fn module(&self, rva: usize) -> usize {
        self.game.memory().main_module().base_address + rva
    }

    fn read(&self, address: usize, out: &mut [u8]) -> Result<(), Stop> {
        self.game.memory().read_into(address, out).map_err(|error| Stop::Failed(format!("the game's memory could not be read: {error}")))
    }

    fn u8(&self, rva: usize) -> Result<u8, Stop> {
        let mut byte = [0];
        self.read(self.module(rva), &mut byte)?;
        Ok(byte[0])
    }

    fn u32(&self, rva: usize) -> Result<u32, Stop> {
        let mut bytes = [0; 4];
        self.read(self.module(rva), &mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn pointer(&self, address: usize) -> Result<usize, Stop> {
        self.game
            .memory()
            .word_at(address, self.layout.pointer_bytes)
            .map_err(|error| Stop::Failed(format!("the game's memory could not be read: {error}")))
    }

    fn root(&self) -> Result<usize, Stop> {
        self.layout
            .root(|rva, buffer| self.game.memory().read_module(rva, buffer).is_ok())
            .ok_or_else(|| Stop::Failed("the game has no game data".to_owned()))
    }

    /// The setup's steps run in the menus with no other screen over the one it started from.
    fn expect_menus(&self) -> Result<(), Stop> {
        let setup = &self.layout.match_setup;
        if self.u32(self.layout.stage.main_state)? != main_state::MENUS || self.u32(setup.screens.modal_count)? != 1 {
            return Err(Stop::Failed("the game left the screen the match starts from".to_owned()));
        }
        Ok(())
    }

    /// A call that put up a message fails the step.
    fn call(&self, call: Call<'_>) -> Result<usize, Stop> {
        let result = self.game.call(call);
        if self.u32(self.layout.match_setup.screens.modal_count)? != 1 {
            return Err(Stop::Failed("the game put up a message".to_owned()));
        }
        Ok(result)
    }

    fn map_facts(&self, file_name: Vec<u8>) -> Result<MapFacts, Stop> {
        let layout = self.layout;
        let root = self.root()?;
        let mut size = [0; 4];
        self.read(root + layout.bwgame.map_width_offset, &mut size)?;
        let mut tileset = [0; 2];
        self.read(root + layout.bwgame.tileset_offset, &mut tileset)?;
        let mut title = [0; game_data::MAP_TITLE_BYTES];
        self.read(root + layout.bwgame.map_title_offset, &mut title)?;
        let title_end = title.iter().position(|byte| *byte == 0).unwrap_or(title.len());
        let mut rows = [0; ROW * BWGAME_PLAYER_COUNT];
        self.read(self.module(layout.lobby_races.map_players), &mut rows)?;
        let mut selectable = [0; BWGAME_PLAYER_COUNT];
        self.read(self.module(layout.lobby_races.selectable), &mut selectable)?;
        Ok(MapFacts {
            width: u16::from_le_bytes([size[0], size[1]]),
            height: u16::from_le_bytes([size[2], size[3]]),
            tileset: u16::from_le_bytes(tileset),
            title: title[..title_end].to_vec(),
            file_name,
            slot_types: std::array::from_fn(|slot| rows[slot * ROW + PLAYER_IDENTITY_TYPE_OFFSET]),
            races: std::array::from_fn(|slot| rows[slot * ROW + PLAYER_IDENTITY_RACE_OFFSET]),
            forces: std::array::from_fn(|slot| rows[slot * ROW + PLAYER_IDENTITY_TEAM_OFFSET]),
            selectable,
        })
    }

    /// The modern screen whose dialog is the current modal one.
    fn front_screen(&self) -> Result<usize, Stop> {
        let screens = &self.layout.match_setup.screens;
        let width = self.layout.pointer_bytes;
        let current = self.pointer(self.module(screens.current_modal))?;
        let count = (self.u32(screens.count)? as usize).min(screens.capacity);
        for index in 0..count {
            let screen = self.pointer(self.module(screens.table + index * width))?;
            if screen != 0 && self.pointer(screen + screens.dialog)? == current {
                return Ok(screen);
            }
        }
        Err(Stop::Failed("no screen of the game is in front".to_owned()))
    }
}

/// The type's settings play the map's own slots and forces, as Use Map Settings does.
fn uses_map_settings(settings: &[u8; game_data::SETTINGS_BYTES]) -> bool {
    USE_MAP_SETTINGS_FLAGS.iter().all(|flag| settings[flag - game_data::SETTINGS] == 0)
}

/// A player sits in a slot the map gives players; with the map's settings a person takes only a slot the map leaves open.
fn seats_fit(plan: &Plan, map: &MapFacts, map_settings: bool) -> Result<(), Stop> {
    for seat in plan.seats.iter().filter(|seat| seat.kind != slot_type::OBSERVER) {
        let kind = map.slot_types[usize::from(seat.slot)];
        let fits = match kind {
            slot_type::OPEN => true,
            slot_type::COMPUTER => !map_settings || seat.kind == slot_type::COMPUTER,
            _ => false,
        };
        if !fits {
            let held = if kind == slot_type::COMPUTER { "the map's computer" } else { "no player" };
            return Err(Stop::Failed(format!("slot {} of the map holds {held}", seat.slot)));
        }
    }
    Ok(())
}

fn build_game_data(plan: &Plan, map: &MapFacts, settings: &[u8; game_data::SETTINGS_BYTES]) -> [u8; game_data::BYTES] {
    use game_data::*;
    let mut data = [0; BYTES];
    let mut put = |at: usize, bytes: &[u8]| data[at..at + bytes.len()].copy_from_slice(bytes);
    put(NAME, &padded::<NAME_BYTES>(&plan.game_name));
    put(MAP_WIDTH, &map.width.to_le_bytes());
    put(MAP_HEIGHT, &map.height.to_le_bytes());
    put(ACTIVE_PLAYERS, &[plan.seats.iter().filter(|seat| seat.kind == slot_type::HUMAN).count() as u8, map.player_slots(), FASTEST_SPEED, CREATED]);
    put(GAME_TYPE, &(plan.game_type as u16).to_le_bytes());
    put(SUBTYPE, &(plan.subtype as u16).to_le_bytes());
    put(TURN_RATE, &plan.turn_rate.to_le_bytes());
    put(TILESET, &map.tileset.to_le_bytes());
    put(CREATOR, &padded::<CREATOR_BYTES>(name_bytes(plan.creator())));
    put(MAP_TITLE, &padded::<MAP_TITLE_BYTES>(&map.title));
    put(SETTINGS, settings);
    data
}

fn description_input(data: &[u8; game_data::BYTES]) -> Vec<u8> {
    let mut part = data[game_data::DESCRIBED].to_vec();
    for word in game_data::DESCRIPTION_TAIL {
        part.extend_from_slice(&word.to_le_bytes());
    }
    part
}

fn seed_command(seed: u32) -> [u8; SEED_COMMAND_BYTES] {
    let mut command = [NO_SAVE; SEED_COMMAND_BYTES];
    command[0] = SEED_COMMAND;
    command[1..5].copy_from_slice(&seed.to_le_bytes());
    command
}

fn net_player_writes(plan: &Plan, layout: &Layout, module: usize) -> Vec<(usize, Vec<u8>)> {
    let table = module + layout.match_setup.net_players;
    plan.people()
        .map(|(seat, net)| {
            let mut row = vec![0; net_player::BYTES];
            row[net_player::STATE] = net_player::JOINED;
            for (index, value) in net_player::JOINED_FLAGS.iter().enumerate() {
                row[net_player::FLAGS + 2 * index..][..2].copy_from_slice(&value.to_le_bytes());
            }
            let name = name_bytes(seat);
            row[net_player::NAME..net_player::NAME + name.len()].copy_from_slice(name);
            (table + usize::from(net) * net_player::BYTES, row)
        })
        .collect()
}

/// The writes that seat the players as the lobby leaves them for the seed command, in the order the game wants them:
/// the network players, the player table (the rows' full names, every player slot as the game type lays it out, then the
/// seats over them, a player's team its slot's force), then the lobby's state around the id tables and the local ids.
fn seat_writes(plan: &Plan, layout: &Layout, module: usize, table: usize, map: &MapFacts) -> Vec<(usize, Vec<u8>)> {
    let setup = &layout.match_setup;
    let mut writes = net_player_writes(plan, layout, module);
    for slot in 0..BWGAME_PLAYER_COUNT {
        writes.push((table + slot * ROW + PLAYER_IDENTITY_TYPE_OFFSET, map.slot_row(slot).to_vec()));
    }
    let forces = &map.forces;
    let mut names = vec![0; LOBBY_NAME_BYTES * (LOBBY_OBSERVER_FIRST_ROW + LOBBY_OBSERVER_SLOTS)];
    for seat in &plan.seats {
        let name = name_bytes(seat);
        names[table_row(seat) * LOBBY_NAME_BYTES..][..name.len()].copy_from_slice(name);
    }
    writes.push((table + LOBBY_NAMES_OFFSET, names));
    for (index, seat) in plan.seats.iter().enumerate() {
        let mut row = vec![0; ROW];
        row[PLAYER_IDENTITY_ID_OFFSET..][..4].copy_from_slice(&player_id(seat).to_le_bytes());
        let storm = if is_person(seat) { u32::from(plan.nets[index]) } else { u32::MAX };
        row[PLAYER_IDENTITY_STORM_OFFSET..][..4].copy_from_slice(&storm.to_le_bytes());
        row[PLAYER_IDENTITY_TYPE_OFFSET] = seat.kind;
        row[PLAYER_IDENTITY_RACE_OFFSET] = seat.race;
        row[PLAYER_IDENTITY_TEAM_OFFSET] = if seat.kind == slot_type::OBSERVER { 0 } else { forces[usize::from(seat.slot)] };
        let name = name_bytes(seat);
        row[PLAYER_IDENTITY_NAME_OFFSET..PLAYER_IDENTITY_NAME_OFFSET + name.len().min(PLAYER_IDENTITY_NAME_BYTES - 1)]
            .copy_from_slice(&name[..name.len().min(PLAYER_IDENTITY_NAME_BYTES - 1)]);
        debug_assert!(table_row(seat) * ROW + ROW <= LOBBY_TABLE_BYTES);
        writes.push((table + table_row(seat) * ROW, row));
    }
    writes.push((module + setup.lobby_state, vec![lobby_state::NETWORK]));
    let mut to_game = [UNSEATED; BWGAME_PLAYER_SLOTS];
    for (seat, net) in plan.people() {
        to_game[usize::from(net)] = player_id(seat);
    }
    let ids: Vec<u8> = to_game.iter().flat_map(|id| id.to_le_bytes()).collect();
    writes.push((module + layout.players.net_player_to_game, ids.clone()));
    writes.push((module + setup.net_player_to_unique, ids));
    let local = player_id(plan.local_seat());
    writes.push((module + setup.local_player, local.to_le_bytes().to_vec()));
    writes.push((module + setup.local_unique, local.to_le_bytes().to_vec()));
    writes.push((module + setup.local_storm, u32::from(plan.local_net()).to_le_bytes().to_vec()));
    writes.push((module + layout.scalars.session_latency_raw_offset, plan.latency.to_le_bytes().to_vec()));
    writes.push((module + setup.lobby_state, vec![lobby_state::SEATED]));
    writes
}

/// What the lobby's start leaves that the menus do not keep between passes: the network flag, Brood War, the random
/// lobby colors (other colors move the start locations) and the slots whose race the player chose.
fn escape_writes(layout: &Layout, module: usize, root: usize, selectable: &[u8; BWGAME_PLAYER_COUNT]) -> Vec<(usize, Vec<u8>)> {
    vec![
        (module + layout.scalars.session_network_in_match_offset, vec![1]),
        (root + layout.bwgame.expansion_offset, vec![1]),
        (root + layout.bwgame.lobby_colors_offset, vec![BWGAME_RANDOM_LOBBY_COLOR; BWGAME_PLAYER_SLOTS]),
        (module + layout.replay.header + layout.replay.race_choices, selectable.to_vec()),
    ]
}

/// A match request in the game: its map is looked up away from the game thread first.
pub(crate) enum Setup {
    Finding(Plan, JoinHandle<Option<PathBuf>>),
    Running(Box<Run>),
}

impl Setup {
    /// The menus have been left for the match, which nothing can take back.
    pub(crate) fn loading(&self) -> bool {
        matches!(self, Self::Running(run) if run.step == Step::Loading)
    }
}

/// One pass of a match request; `None` while it goes on. A failure leaves the menus where it stopped.
pub(crate) fn drive(
    setup: &mut Option<Setup>,
    request: &Request,
    current: Option<stage::Stage>,
    memory: &bwrapi_memory::InProcessMemory,
    layout: &Layout,
    acts: &mut Vec<crate::dialog::Act>,
) -> Outcome {
    match setup.take() {
        None => {
            crate::transport::find_match();
            let plan = match Plan::of(request) {
                Ok(plan) => plan,
                Err(reason) => return Some(Err(reason)),
            };
            if let Some(missing) = (plan.people().count() > 1).then(crate::transport::relay_missing).flatten() {
                return Some(Err(format!("a match of more than one person takes its turns from the relay, and {missing}")));
            }
            let map = plan.map.clone();
            *setup = Some(Setup::Finding(plan, std::thread::spawn(move || crate::automenu::map_file(&map))));
            None
        }
        Some(Setup::Finding(plan, finding)) if !finding.is_finished() => {
            *setup = Some(Setup::Finding(plan, finding));
            None
        }
        Some(Setup::Finding(plan, finding)) => {
            let Some(file) = finding.join().ok().flatten() else {
                return Some(Err(format!("no map file {} is found", plan.map.display())));
            };
            let (Some(path), Some(name)) = (file.to_str(), file.file_name().and_then(|name| name.to_str())) else {
                return Some(Err(format!("{} is no Unicode path, and the game reads paths as UTF-8", file.display())));
            };
            let mut path = path.as_bytes().to_vec();
            path.push(0);
            let name = name.as_bytes().to_vec();
            *setup = Some(Setup::Running(Box::new(Run::new(plan, path, name))));
            None
        }
        Some(Setup::Running(mut run)) => {
            let dialogs = crate::dialog::Dialogs::new(memory, layout);
            let (front, backed_out) = match menus_seen(&dialogs, memory, layout) {
                Ok(seen) => seen,
                Err(reason) => return Some(Err(reason)),
            };
            let game = InGame { memory, layout };
            let (outcome, ask) = run.advance(&game, layout, Seen { stage: current, front: &front, backed_out });
            ask_menus(ask, memory, layout, acts);
            let Some(outcome) = outcome else {
                *setup = Some(Setup::Running(run));
                return None;
            };
            if run.leaving.started {
                crate::automenu::end_lobby();
            }
            Some(outcome.map_err(|reason| match message(&dialogs, layout, memory) {
                Some(text) => format!("{reason}: {text}"),
                None => reason,
            }))
        }
    }
}

/// What a setup that has begun hands back: it ends with the request, whether the match runs, the setup failed or a new
/// request cancelled it.
enum Release {
    /// The setup ended before the match: what it wrote goes back as the game held it and its session is left.
    Undo { journal: Vec<Undo>, name: Option<Undo>, session: bool },
    /// The match runs: once the menus are back, the player's name goes back and the menus back out to the main menu,
    /// where the next lobby starts from the screens the game itself walks.
    Match { name: Option<Undo>, leaving: Leaving },
}

static RELEASE: Mutex<Option<Release>> = Mutex::new(None);
static PHASE: AtomicU8 = AtomicU8::new(phase::NONE);

pub(crate) mod phase {
    pub const NONE: u8 = 0;
    /// A match runs, whose end the release waits for.
    pub const WAITING: u8 = 1;
    /// The release holds the menus.
    pub const ACTIVE: u8 = 2;
}

pub(crate) fn release_phase() -> u8 {
    PHASE.load(Relaxed)
}

impl Run {
    fn take_release(&mut self) -> Option<Release> {
        let name = self.name.take();
        if std::mem::take(&mut self.matched) {
            self.journal.clear();
            self.session = false;
            return Some(Release::Match { name, leaving: Leaving::default() });
        }
        let journal = std::mem::take(&mut self.journal);
        (name.is_some() || !journal.is_empty() || self.session).then(|| Release::Undo { journal, name, session: std::mem::take(&mut self.session) })
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let Some(release) = self.take_release() else { return };
        let waiting = matches!(release, Release::Match { .. });
        *crate::lock(&RELEASE) = Some(release);
        PHASE.store(if waiting { phase::WAITING } else { phase::ACTIVE }, Relaxed);
    }
}

/// One pass of the release; `true` while it holds the menus.
pub(crate) fn release(
    current: Option<stage::Stage>,
    memory: &bwrapi_memory::InProcessMemory,
    layout: &Layout,
    acts: &mut Vec<crate::dialog::Act>,
) -> bool {
    if PHASE.load(Relaxed) == phase::NONE {
        return false;
    }
    let Some(release) = crate::lock(&RELEASE).take() else {
        PHASE.store(phase::NONE, Relaxed);
        return false;
    };
    let game = InGame { memory, layout };
    let (kept, held) = match release {
        Release::Undo { journal, name, session } => {
            give_back(&game, layout, journal, name, session);
            (None, false)
        }
        Release::Match { name, leaving } => after_match(&game, layout, current, name, leaving, acts),
    };
    PHASE.store(
        if held {
            phase::ACTIVE
        } else if kept.is_some() {
            phase::WAITING
        } else {
            phase::NONE
        },
        Relaxed,
    );
    *crate::lock(&RELEASE) = kept;
    held
}

/// The session the setup made is left as the lobby's cancel leaves it, then every value the setup wrote goes back.
fn give_back(game: &dyn Game, layout: &Layout, journal: Vec<Undo>, name: Option<Undo>, session: bool) {
    let setup = &layout.match_setup;
    let slot = Reads { game, layout }.u8(setup.session_slot);
    if session && slot.is_ok_and(|slot| slot != NO_SESSION_SLOT) {
        game.call(Call::LeaveSession(LEAVE_CODE));
    }
    for undo in journal.iter().rev().chain(name.iter()) {
        game.write(undo.address, &undo.old);
    }
}

fn after_match(
    game: &InGame,
    layout: &Layout,
    current: Option<stage::Stage>,
    name: Option<Undo>,
    mut leaving: Leaving,
    acts: &mut Vec<crate::dialog::Act>,
) -> (Option<Release>, bool) {
    if current.is_none_or(|stage| stage.stage != stage::kind::MENU) {
        return (Some(Release::Match { name, leaving }), false);
    }
    if let Some(name) = &name {
        game.write(name.address, &name.old);
    }
    let dialogs = crate::dialog::Dialogs::new(game.memory, layout);
    let (front, backed_out) = match menus_seen(&dialogs, game.memory, layout) {
        Ok(seen) => seen,
        Err(_) => return (None, false),
    };
    let at = Reads { game, layout };
    match leaving.step(&at, Seen { stage: current, front: &front, backed_out }) {
        Ok((false, ask)) => {
            ask_menus(ask, game.memory, layout, acts);
            (Some(Release::Match { name: None, leaving }), true)
        }
        Ok((true, _)) | Err(_) => {
            crate::automenu::end_lobby();
            (None, false)
        }
    }
}

/// The name of the game's front screen and whether the menus' back-out has ended or none runs.
fn menus_seen(dialogs: &crate::dialog::Dialogs, memory: &bwrapi_memory::InProcessMemory, layout: &Layout) -> Result<(String, bool), String> {
    let current_modal = dialogs.pointer(memory.main_module().base_address + layout.match_setup.screens.current_modal).unwrap_or(0);
    let front = if current_modal == 0 { String::new() } else { dialogs.name(current_modal) };
    match crate::automenu::lobby_progress() {
        None | Some((crate::automenu::Progress::Ready, _)) => Ok((front, true)),
        Some((crate::automenu::Progress::Failed(reason), _)) => {
            crate::automenu::end_lobby();
            Err(reason)
        }
        Some(_) => Ok((front, false)),
    }
}

fn ask_menus(ask: Ask, memory: &bwrapi_memory::InProcessMemory, layout: &Layout, acts: &mut Vec<crate::dialog::Act>) {
    match ask {
        Ask::BackOut => crate::automenu::cancel_lobby(),
        Ask::LeaveScore => *acts = leave_score(memory, layout),
        Ask::Nothing => {}
    }
}

/// The score screen's continue, pressed once the request's lock is released: it opens the screen before the match.
fn leave_score(memory: &bwrapi_memory::InProcessMemory, layout: &Layout) -> Vec<crate::dialog::Act> {
    use bwrapi_layout::dialogs::end;
    let dialogs = crate::dialog::Dialogs::recording(memory, layout);
    if let Some(button) = dialogs.find(end::NAME).and_then(|screen| dialogs.child(screen, end::RESTART)) {
        dialogs.press(button);
    }
    dialogs.take_plan()
}

/// The text of a message the game put up over the setup's screen.
fn message(dialogs: &crate::dialog::Dialogs, layout: &Layout, memory: &bwrapi_memory::InProcessMemory) -> Option<String> {
    let screens = &layout.match_setup.screens;
    let module = memory.main_module().base_address;
    if memory.u32_at(module + screens.modal_count).ok()? <= 1 {
        return None;
    }
    let modal = dialogs.pointer(module + screens.current_modal)?;
    Some(dialogs.message(modal, i16::MIN)).filter(|text| !text.is_empty())
}

/// The empty text the game's own create passes for the player's description.
static EMPTY: [u8; 1] = [0];

struct InGame<'a> {
    memory: &'a bwrapi_memory::InProcessMemory,
    layout: &'a Layout,
}

impl Game for InGame<'_> {
    fn memory(&self) -> &dyn ProcessMemory {
        self.memory
    }

    fn write(&self, address: usize, bytes: &[u8]) {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len()) };
    }

    fn call(&self, call: Call<'_>) -> usize {
        let setup = &self.layout.match_setup;
        let module = self.memory.main_module().base_address;
        unsafe {
            match call {
                Call::StartNetworking => setup.start_networking.at(module)() as usize,
                Call::ChooseProvider(provider) => setup.choose_provider.at(module)(provider) as usize,
                Call::LoadMap { path, info } => setup.load_map.at(module)(path.as_ptr(), info.as_mut_ptr(), 0, 0) as usize,
                Call::GameTypeSettings { game_type, subtype } => setup.game_type_settings.at(module)(game_type as usize, 0, subtype as usize),
                Call::DescribeGame { part, out } => setup.describe_game.at(module)(part.as_ptr(), out.as_mut_ptr(), out.len()) as usize,
                Call::CreateSession { name, description, kind, category, settings, players, info } => setup.create_session.at(module)(
                    name.as_ptr(),
                    0,
                    description.as_ptr(),
                    kind as usize,
                    category as usize,
                    0,
                    settings,
                    game_data::SETTINGS_BYTES,
                    players as usize,
                    SESSION_KIND,
                    (module + setup.local_name) as *const u8,
                    EMPTY.as_ptr() as usize,
                    (module + setup.local_storm) as *mut u32,
                    info.as_ptr(),
                    0,
                ) as usize,
                Call::LocalSessionPlayer => setup.local_session_player.at(module)(),
                Call::NameSessionPlayer(storm) => {
                    setup.name_session_player.at(module)(usize::from(storm), (module + setup.local_name) as *const u8);
                    0
                }
                Call::StartGameNetwork => setup.start_game_network.at(module)(0) as usize,
                Call::SessionMode => {
                    let (mut mode, mut bytes) = (0u32, 0u32);
                    let read = setup.session_info.at(module)(SESSION_MODE, &mut mode, size_of::<u32>(), &mut bytes);
                    if read == 0 {
                        usize::MAX
                    } else {
                        mode as usize
                    }
                }
                Call::SetSessionMode(mode) => setup.set_session_mode.at(module)(mode as usize, 0, 0) as usize,
                Call::LobbyCommands(commands) => setup.lobby_commands.at(module)(commands.as_ptr(), commands.len(), 0) as usize,
                Call::LeaveSession(code) => setup.leave_session.at(module)(code) as usize,
                Call::SetMainState(state) => setup.set_main_state.at(module)(state as usize) as usize,
                Call::EndScreen(screen) => {
                    let width = self.layout.pointer_bytes;
                    let Some(end) = self
                        .memory
                        .pointer_at(screen, width)
                        .and_then(|vtable| self.memory.pointer_at(vtable + setup.screens.end.index * width, width))
                    else {
                        return 0;
                    };
                    setup.screens.end.at(end)(screen, bwrapi_layout::setup::SCREEN_END_CODE)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use bwrapi_memory::{MemoryResult, ProcessModule};
    use bwrapi_protocol::requests::{kind, Roster, SEAT_NAME_BYTES};

    use super::*;

    /// `network_provider` before any provider was chosen.
    const NO_PROVIDER: u32 = u32::MAX;
    const BASE: usize = 0x1000_0000;
    const ROOT: usize = 0x0200_0000;
    const TABLE: usize = 0x0300_0000;
    const SETTINGS: usize = 0x0400_0000;
    const NODE: usize = 0x0500_0000;
    const SCREEN: usize = 0x0600_0000;
    const DIALOG: usize = 0x0700_0000;

    struct Fake {
        layout: &'static Layout,
        bytes: RefCell<BTreeMap<usize, u8>>,
        calls: RefCell<Vec<&'static str>>,
        created: usize,
        message_at: Option<&'static str>,
        map_types: [u8; 8],
        map_settings: bool,
        teams: u8,
        first_team: u32,
        /// Sessions the game refuses before it makes one.
        refusals: std::cell::Cell<u32>,
    }

    impl ProcessMemory for Fake {
        fn main_module(&self) -> ProcessModule {
            ProcessModule { base_address: BASE, size: self.layout.module_size as usize }
        }

        fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
            let bytes = self.bytes.borrow();
            for (index, byte) in buffer.iter_mut().enumerate() {
                *byte = bytes.get(&(address + index)).copied().unwrap_or(0);
            }
            Ok(())
        }

        fn is_alive(&self) -> MemoryResult<bool> {
            Ok(true)
        }
    }

    impl Fake {
        fn new(layout: &'static Layout) -> Self {
            let fake = Self {
                layout,
                bytes: RefCell::new(BTreeMap::new()),
                calls: RefCell::new(Vec::new()),
                created: 1,
                message_at: None,
                map_types: [slot_type::OPEN, slot_type::OPEN, slot_type::COMPUTER, 0, 0, 0, 0, 0],
                map_settings: false,
                teams: 0,
                first_team: 0,
                refusals: std::cell::Cell::new(0),
            };
            let width = layout.pointer_bytes;
            let mask = u64::MAX >> (64 - 8 * width);
            let word = |value: u64| value.to_le_bytes()[..width].to_vec();
            let setup = &layout.match_setup;
            fake.put(BASE + layout.stage.main_state, &main_state::MENUS.to_le_bytes());
            fake.put(BASE + setup.screens.modal_count, &1u32.to_le_bytes());
            fake.put(BASE + setup.session_slot, &[NO_SESSION_SLOT]);
            fake.put(BASE + layout.network_provider, &NO_PROVIDER.to_le_bytes());
            fake.put(BASE + layout.menu_root.pointer, &word((ROOT as u64 ^ layout.menu_root.xor_key) & mask));
            fake.put(BASE + layout.lobby_races.live_pointer, &word((TABLE as u64 ^ layout.lobby_races.live_key) & mask));
            fake.put(BASE + setup.screens.current_modal, &word(DIALOG as u64));
            fake.put(BASE + setup.screens.table, &word(SCREEN as u64));
            fake.put(BASE + setup.screens.count, &1u32.to_le_bytes());
            fake.put(SCREEN + setup.screens.dialog, &word(DIALOG as u64));
            fake.put(ROOT + layout.bwgame.map_width_offset, &[96, 0, 128, 0]);
            fake.put(ROOT + layout.bwgame.tileset_offset, &[4, 0]);
            fake.put(ROOT + layout.bwgame.map_title_offset, b"Arena\0");
            fake
        }

        fn put(&self, address: usize, bytes: &[u8]) {
            let mut map = self.bytes.borrow_mut();
            for (index, byte) in bytes.iter().enumerate() {
                map.insert(address + index, *byte);
            }
        }

        fn get(&self, address: usize, length: usize) -> Vec<u8> {
            let mut out = vec![0; length];
            self.read_into(address, &mut out).unwrap();
            out
        }

        fn called(&self, name: &str) -> bool {
            self.calls.borrow().contains(&name)
        }
    }

    impl Game for Fake {
        fn memory(&self) -> &dyn ProcessMemory {
            self
        }

        fn write(&self, address: usize, bytes: &[u8]) {
            self.put(address, bytes);
        }

        fn call(&self, call: Call<'_>) -> usize {
            let layout = self.layout;
            let setup = &layout.match_setup;
            let (name, result) = match call {
                Call::StartNetworking => ("start networking", 1),
                Call::ChooseProvider(provider) => {
                    self.put(BASE + layout.network_provider, &provider.to_le_bytes());
                    ("choose provider", 1)
                }
                Call::LoadMap { path, .. } => {
                    assert_eq!(path.last(), Some(&0));
                    for (slot, kind) in self.map_types.iter().enumerate() {
                        self.put(BASE + layout.lobby_races.map_players + slot * ROW + PLAYER_IDENTITY_TYPE_OFFSET, &[*kind]);
                    }
                    for (slot, force) in [1, 2, 1, 2, 0, 0, 0, 0].iter().enumerate() {
                        self.put(BASE + layout.lobby_races.map_players + slot * ROW + PLAYER_IDENTITY_TEAM_OFFSET, &[*force]);
                    }
                    self.put(BASE + layout.lobby_races.selectable, &[1, 1, 0, 0, 0, 0, 0, 0]);
                    ("load map", 1)
                }
                Call::GameTypeSettings { .. } => {
                    let mut settings = [0x11u8; game_data::SETTINGS_BYTES];
                    settings[..4].copy_from_slice(&[2, 0, 1, 0]);
                    settings[game_data::SETTINGS_CATEGORY] = 2;
                    settings[game_data::SETTINGS_TEAMS] = self.teams;
                    settings[game_data::SETTINGS_VALUE..][..4].copy_from_slice(&self.first_team.to_le_bytes());
                    if self.map_settings {
                        for flag in USE_MAP_SETTINGS_FLAGS {
                            settings[flag - game_data::SETTINGS] = 0;
                        }
                    }
                    self.put(SETTINGS, &settings);
                    ("game type settings", SETTINGS)
                }
                Call::DescribeGame { part, .. } => {
                    assert_eq!(part.len(), 0x5d);
                    ("describe game", 3)
                }
                Call::CreateSession { players, kind, category, .. } => {
                    assert_eq!((players, kind, category), (if self.teams == 0 { 3 } else { 8 }, 2 | 1 << 16, if self.map_settings { 0 } else { 3 }));
                    let refused = self.refusals.get();
                    self.refusals.set(refused.saturating_sub(1));
                    if self.created != 0 && refused == 0 {
                        self.put(BASE + setup.session_slot, &[0]);
                        ("create session", self.created)
                    } else {
                        ("create session", 0)
                    }
                }
                Call::LocalSessionPlayer => ("local session player", NODE),
                Call::NameSessionPlayer(_) => ("name session player", 0),
                Call::StartGameNetwork => {
                    self.put(BASE + setup.lobby_state, &[lobby_state::NETWORK]);
                    ("start game network", 1)
                }
                Call::SessionMode => ("session mode", 2),
                Call::SetSessionMode(mode) => {
                    assert_eq!(mode, 2 | MODE_STARTED);
                    ("set session mode", 1)
                }
                Call::LobbyCommands(commands) => {
                    assert_eq!(commands[0], SEED_COMMAND);
                    self.put(BASE + layout.replay.header + layout.replay.seed, &commands[1..5]);
                    ("lobby commands", 0x87)
                }
                Call::LeaveSession(_) => {
                    self.put(BASE + setup.session_slot, &[NO_SESSION_SLOT]);
                    ("leave session", 1)
                }
                Call::SetMainState(state) => {
                    self.put(BASE + layout.stage.main_state, &state.to_le_bytes());
                    ("set main state", 1)
                }
                Call::EndScreen(screen) => {
                    assert_eq!(screen, SCREEN);
                    ("end screen", 0)
                }
            };
            if self.message_at == Some(name) {
                self.put(BASE + setup.screens.modal_count, &2u32.to_le_bytes());
            }
            self.calls.borrow_mut().push(name);
            result
        }
    }

    fn seat(kind: u8, slot: u8, storm: u8, race: u8, name: &str) -> Seat {
        let mut seat = Seat { kind, slot, storm, race, name: [0; SEAT_NAME_BYTES] };
        seat.name[..name.len()].copy_from_slice(name.as_bytes());
        seat
    }

    fn request(seats: &[Seat], local: u32) -> Request {
        let mut request = Request::new(kind::MATCH);
        request.game_type = 2;
        request.map = b"maps\\arena.scm".to_vec();
        request.game = b"ladder".to_vec();
        let mut roster = Roster::EMPTY;
        roster.seed = 0x6b09_97f0;
        roster.subtype = 1;
        roster.local = local;
        roster.count = seats.len() as u32;
        roster.seats[..seats.len()].copy_from_slice(seats);
        request.roster = roster;
        request
    }

    fn duel() -> Vec<Seat> {
        vec![seat(slot_type::HUMAN, 0, 0, 1, "alpha"), seat(slot_type::HUMAN, 1, 1, 2, "beta"), seat(slot_type::COMPUTER, 2, 0, 6, "")]
    }

    fn menus(stage: u32) -> Seen<'static> {
        Seen { stage: Some(stage::Stage { stage, flags: stage_flag::IMAGES_READY, game_mode: 0 }), front: "MainMenu", backed_out: true }
    }

    /// Runs passes until the run ends; a run in `Loading` sees the match.
    fn run_to_end(game: &Fake, run: &mut Run) -> Option<Result<(), String>> {
        assert_eq!(run.advance(game, game.layout, menus(stage::kind::MENU)), (None, Ask::BackOut));
        for _ in 0..30 {
            if run.step == Step::Loading {
                return run.advance(game, game.layout, menus(stage::kind::MATCH)).0;
            }
            if let (Some(outcome), _) = run.advance(game, game.layout, menus(stage::kind::MENU)) {
                return Some(outcome);
            }
        }
        None
    }

    /// The layouts whose pointers this process's own pointers hold.
    fn each_layout(case: impl Fn(&'static Layout)) {
        bwrapi_engine::fake::each_layout(|layout| {
            if bwrapi_engine::fake::live_player_table_fits(layout) {
                case(layout);
            }
        });
    }

    fn new_run(request: &Request) -> Run {
        Run::new(Plan::of(request).unwrap(), b"C:\\maps\\arena.scm\0".to_vec(), b"arena.scm".to_vec())
    }

    #[test]
    fn a_match_is_set_up_in_the_games_order_and_ends_once_the_match_runs_with_its_seed() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            let mut run = new_run(&request(&duel(), 1));
            assert_eq!(run_to_end(&game, &mut run), Some(Ok(())));
            let order = [
                "start networking",
                "choose provider",
                "load map",
                "game type settings",
                "describe game",
                "create session",
                "local session player",
                "name session player",
                "start game network",
                "session mode",
                "set session mode",
                "lobby commands",
                "set main state",
                "end screen",
            ];
            assert_eq!(*game.calls.borrow(), order);
            let setup = &layout.match_setup;
            let rows = game.get(TABLE, 3 * ROW);
            assert_eq!(&rows[..12], &[0, 0, 0, 0, 0, 0, 0, 0, slot_type::HUMAN, 1, 0, b'a']);
            assert_eq!(&rows[ROW..ROW + 11], &[1, 0, 0, 0, 1, 0, 0, 0, slot_type::HUMAN, 2, 0]);
            assert_eq!(&rows[2 * ROW..2 * ROW + 10], &[2, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, slot_type::COMPUTER, 6]);
            let names = game.get(TABLE + LOBBY_NAMES_OFFSET, 3 * LOBBY_NAME_BYTES);
            assert_eq!((&names[..6], &names[LOBBY_NAME_BYTES..][..5], names[2 * LOBBY_NAME_BYTES]), (&b"alpha\0"[..], &b"beta\0"[..], 0));
            let ids = game.get(BASE + layout.players.net_player_to_game, 12);
            assert_eq!(ids, [0, 0, 0, 0, 1, 0, 0, 0, UNSEATED as u8, 0, 0, 0]);
            assert_eq!(game.get(BASE + setup.local_player, 12), [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
            assert_eq!(game.get(NODE + setup.session_player_slot, 1), [1]);
            assert_eq!(game.get(BASE + setup.lobby_state, 1), [lobby_state::STARTING]);
            let data = game.get(BASE + layout.lobby_races.game_template, game_data::BYTES);
            assert_eq!(&data[game_data::NAME..game_data::NAME + 7], b"ladder\0");
            assert_eq!(&data[game_data::MAP_WIDTH..game_data::MAP_WIDTH + 4], &[96, 0, 128, 0]);
            assert_eq!(&data[game_data::ACTIVE_PLAYERS..game_data::ACTIVE_PLAYERS + 4], &[2, 3, FASTEST_SPEED, game_data::CREATED]);
            assert_eq!(&data[game_data::CREATOR..game_data::CREATOR + 6], b"alpha\0");
            assert_eq!(&data[game_data::MAP_TITLE..game_data::MAP_TITLE + 6], b"Arena\0");
            assert_eq!(game.get(ROOT + layout.bwgame.lobby_colors_offset, 12), [BWGAME_RANDOM_LOBBY_COLOR; 12]);
            assert_eq!(game.get(BASE + layout.replay.header + layout.replay.race_choices, 8), [1, 1, 0, 0, 0, 0, 0, 0]);
        });
    }

    #[test]
    fn an_observer_sits_where_the_lobby_seats_it_before_the_match_moves_it() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            let seats = [
                seat(slot_type::HUMAN, 0, 0, 1, "alpha"),
                seat(slot_type::HUMAN, 1, 5, 2, "beta"),
                seat(slot_type::COMPUTER, 2, 0, 6, ""),
                seat(slot_type::OBSERVER, 1, 9, 0, "watcher"),
            ];
            assert_eq!(run_to_end(&game, &mut new_run(&request(&seats, 9))), Some(Ok(())));
            let setup = &layout.match_setup;
            let ids = game.get(BASE + layout.players.net_player_to_game, 24);
            let id = |net: usize| u32::from_le_bytes(ids[net * 4..net * 4 + 4].try_into().unwrap());
            assert_eq!((id(0), id(1), id(5), id(2)), (0, 0x81, 1, UNSEATED));
            let row = game.get(TABLE + (BWGAME_PLAYER_SLOTS + 1) * ROW, ROW);
            assert_eq!(&row[..4], &[0x81, 0, 0, 0]);
            assert_eq!(&row[4..8], &[1, 0, 0, 0]);
            assert_eq!(&row[8..10], &[slot_type::OBSERVER, 0]);
            assert_eq!(game.get(TABLE + LOBBY_NAMES_OFFSET + (BWGAME_PLAYER_SLOTS + 1) * LOBBY_NAME_BYTES, 8), b"watcher\0");
            assert_eq!(game.get(BASE + setup.local_player, 12), [0x81, 0, 0, 0, 0x81, 0, 0, 0, 1, 0, 0, 0]);
            assert_eq!(game.get(BASE + setup.net_players + net_player::BYTES + net_player::NAME, 8), b"watcher\0");
            assert_eq!(game.get(BASE + setup.net_players + 2 * net_player::BYTES + net_player::NAME, 1), [0]);
            let data = game.get(BASE + layout.lobby_races.game_template, game_data::BYTES);
            assert_eq!(data[game_data::ACTIVE_PLAYERS], 2);
        });
    }

    #[test]
    fn a_seed_command_carries_the_seed_and_no_saved_game() {
        assert_eq!(seed_command(0x6b09_97f0), [SEED_COMMAND, 0xf0, 0x97, 0x09, 0x6b, 8, 8, 8, 8, 8, 8, 8, 8]);
    }

    #[test]
    fn a_game_without_a_name_is_named_after_its_creator() {
        let mut named = request(&duel(), 1);
        named.game.clear();
        assert_eq!(Plan::of(&named).unwrap().game_name, b"alpha");
    }

    #[test]
    fn a_session_the_game_never_creates_ends_the_setup_before_its_network() {
        each_layout(|layout| {
            let mut game = Fake::new(layout);
            game.created = 0;
            let mut run = new_run(&request(&duel(), 0));
            assert_eq!(run_to_end(&game, &mut run), None);
            run.since = Instant::now().checked_sub(SESSION_WAIT);
            let (outcome, _) = run.advance(&game, layout, menus(stage::kind::MENU));
            assert_eq!(outcome, Some(Err("the session: the game did not create its session in 5 s of asking".to_owned())));
            assert!(!game.called("start game network") && !game.called("end screen"));
        });
    }

    #[test]
    fn a_session_the_game_refuses_at_first_is_asked_again() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            game.refusals.set(2);
            assert_eq!(run_to_end(&game, &mut new_run(&request(&duel(), 0))), Some(Ok(())));
            assert_eq!(game.calls.borrow().iter().filter(|call| **call == "create session").count(), 3);
        });
    }

    #[test]
    fn a_setup_that_fails_after_its_session_leaves_it_and_gives_back_what_it_wrote() {
        each_layout(|layout| {
            let mut game = Fake::new(layout);
            game.message_at = Some("start game network");
            let setup = &layout.match_setup;
            game.put(BASE + setup.local_name, b"before\0");
            game.put(BASE + layout.stage.session_active, &0u32.to_le_bytes());
            let mut run = new_run(&request(&duel(), 0));
            assert!(matches!(run_to_end(&game, &mut run), Some(Err(_))));
            assert_eq!(game.get(BASE + setup.session_slot, 1), [0]);
            let Some(Release::Undo { journal, name, session }) = run.take_release() else { panic!("a release that undoes") };
            assert!(session);
            give_back(&game, layout, journal, name, session);
            assert!(game.called("leave session"));
            assert_eq!(game.get(BASE + setup.session_slot, 1), [NO_SESSION_SLOT]);
            assert_eq!(game.get(BASE + setup.local_name, 7), b"before\0");
            assert_eq!(game.get(BASE + layout.stage.session_active, 4), [0; 4]);
            assert_eq!(game.get(BASE + layout.lobby_races.game_template + game_data::NAME, 8), [0; 8]);
            assert_eq!(game.get(BASE + layout.scalars.session_network_in_match_offset, 1), [0]);
            assert_eq!(game.get(ROOT + layout.bwgame.expansion_offset, 1), [0]);
        });
    }

    #[test]
    fn a_setup_that_fails_before_its_session_leaves_none() {
        each_layout(|layout| {
            let mut game = Fake::new(layout);
            game.message_at = Some("load map");
            let mut run = new_run(&request(&duel(), 0));
            assert!(matches!(run_to_end(&game, &mut run), Some(Err(_))));
            let Some(Release::Undo { journal, name, session }) = run.take_release() else { panic!("a release that undoes") };
            assert!(!session);
            give_back(&game, layout, journal, name, session);
            assert!(!game.called("leave session"));
            assert_eq!(game.get(BASE + layout.match_setup.local_name, 6), [0; 6]);
        });
    }

    #[test]
    fn a_match_that_runs_keeps_the_game_its_own_and_gives_the_name_back_after_it() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            game.put(BASE + layout.match_setup.local_name, b"before\0");
            let mut run = new_run(&request(&duel(), 1));
            assert_eq!(run_to_end(&game, &mut run), Some(Ok(())));
            assert_eq!(game.get(BASE + layout.match_setup.local_name, 6), b"beta\0\0");
            let Some(Release::Match { name: Some(name), .. }) = run.take_release() else { panic!("a release that waits for the match") };
            assert_eq!((name.address, name.old.starts_with(b"before\0")), (BASE + layout.match_setup.local_name, true));
            assert!(run.take_release().is_none());
        });
    }

    #[test]
    fn a_setup_that_made_no_write_has_nothing_to_give_back() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            game.put(BASE + layout.match_setup.session_slot, &[0]);
            let mut run = new_run(&request(&duel(), 0));
            assert!(run_to_end(&game, &mut run).is_some_and(|outcome| outcome.is_err()));
            assert!(run.take_release().is_none());
        });
    }

    #[test]
    fn the_players_of_the_maps_settings_take_the_forces_of_their_slots() {
        each_layout(|layout| {
            let forces = |map_settings| {
                let mut game = Fake::new(layout);
                game.map_settings = map_settings;
                assert_eq!(run_to_end(&game, &mut new_run(&request(&duel(), 0))), Some(Ok(())));
                (0..3).map(|slot| game.get(TABLE + slot * ROW + PLAYER_IDENTITY_TEAM_OFFSET, 1)[0]).collect::<Vec<_>>()
            };
            assert_eq!(forces(true), [1, 2, 1]);
            assert_eq!(forces(false), [0, 0, 0]);
        });
    }

    fn slot_rows(game: &Fake, table: usize) -> Vec<[u8; 3]> {
        (0..8).map(|slot| game.get(table + slot * ROW + PLAYER_IDENTITY_TYPE_OFFSET, 3).try_into().unwrap()).collect()
    }

    #[test]
    fn a_type_of_teams_opens_every_slot_and_deals_them_to_its_teams() {
        each_layout(|layout| {
            for (teams, forces) in [(2, [1, 1, 1, 1, 2, 2, 2, 2]), (3, [1, 1, 1, 2, 2, 2, 3, 3]), (4, [1, 1, 2, 2, 3, 3, 4, 4])] {
                let mut game = Fake::new(layout);
                game.teams = teams;
                let seats =
                    [seat(slot_type::HUMAN, 0, 0, 1, "alpha"), seat(slot_type::HUMAN, 3, 1, 2, "beta"), seat(slot_type::COMPUTER, 6, 0, 0, "")];
                assert_eq!(run_to_end(&game, &mut new_run(&request(&seats, 0))), Some(Ok(())));
                let open = |slot: usize| [slot_type::OPEN, race::UNSET, forces[slot]];
                assert_eq!(slot_rows(&game, BASE + layout.lobby_races.map_players), (0..8).map(open).collect::<Vec<_>>());
                let computers: Vec<usize> = (0..8).filter(|slot| forces[*slot] == forces[6]).collect();
                for (slot, row) in slot_rows(&game, TABLE).into_iter().enumerate() {
                    let seated = match slot {
                        0 => [slot_type::HUMAN, 1, forces[0]],
                        3 => [slot_type::HUMAN, 2, forces[3]],
                        slot if computers.contains(&slot) => [slot_type::COMPUTER, 0, forces[6]],
                        slot => open(slot),
                    };
                    assert_eq!(row, seated, "{teams} teams, slot {slot}");
                }
                assert_eq!(game.get(BASE + layout.lobby_races.game_template + game_data::ACTIVE_PLAYERS, 2), [2, 8]);
            }
        });
    }

    #[test]
    fn a_team_keeps_its_computer_from_a_person_and_from_another_race() {
        each_layout(|layout| {
            for other in [seat(slot_type::HUMAN, 5, 1, 2, "beta"), seat(slot_type::COMPUTER, 5, 0, 1, "")] {
                let mut game = Fake::new(layout);
                game.teams = 2;
                let seats = [seat(slot_type::HUMAN, 0, 0, 1, "alpha"), other, seat(slot_type::COMPUTER, 6, 0, 0, "")];
                let outcome = run_to_end(&game, &mut new_run(&request(&seats, 0))).expect("an end");
                assert_eq!(outcome, Err("the game type: team 2 holds a computer with a person or with a computer of another race".to_owned()));
                assert!(!game.called("create session"));
            }
        });
    }

    #[test]
    fn top_vs_bottom_gives_the_maps_first_slots_to_the_first_team() {
        each_layout(|layout| {
            let mut game = Fake::new(layout);
            game.first_team = 1;
            let mut request = request(&duel(), 0);
            request.game_type = game_type::TOP_VS_BOTTOM;
            assert_eq!(run_to_end(&game, &mut new_run(&request)), Some(Ok(())));
            let forces: Vec<u8> = slot_rows(&game, TABLE).iter().map(|row| row[2]).collect();
            let playable: Vec<u8> = (0..8).filter(|slot| game.map_types[*slot] != 0).map(|slot| forces[slot]).collect();
            assert_eq!(playable[0], 1);
            assert!(playable[1..].iter().all(|force| *force == 2));
        });
    }

    #[test]
    fn a_game_that_holds_a_session_is_left_alone() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            game.put(BASE + layout.match_setup.session_slot, &[0]);
            let outcome = run_to_end(&game, &mut new_run(&request(&duel(), 0))).expect("an end");
            assert!(outcome.unwrap_err().starts_with("the player's name:"));
            assert!(game.calls.borrow().is_empty());
        });
    }

    #[test]
    fn a_message_a_call_puts_up_ends_the_setup_at_that_call() {
        each_layout(|layout| {
            let mut game = Fake::new(layout);
            game.message_at = Some("choose provider");
            let outcome = run_to_end(&game, &mut new_run(&request(&duel(), 0)));
            assert_eq!(outcome, Some(Err("the local network provider: the game put up a message".to_owned())));
            assert!(!game.called("load map"));
        });
    }

    #[test]
    fn the_maps_settings_keep_its_computer_slot_from_a_person() {
        each_layout(|layout| {
            let mut seats = duel();
            seats[1].slot = 2;
            seats[2].slot = 1;
            let mut game = Fake::new(layout);
            game.map_settings = true;
            let outcome = run_to_end(&game, &mut new_run(&request(&seats, 0))).expect("an end");
            assert_eq!(outcome, Err("the game type: slot 2 of the map holds the map's computer".to_owned()));
            assert!(!game.called("create session"));
            let melee = Fake::new(layout);
            assert_eq!(run_to_end(&melee, &mut new_run(&request(&seats, 0))), Some(Ok(())));
        });
    }

    #[test]
    fn a_slot_the_map_gives_no_player_is_refused_before_the_session() {
        each_layout(|layout| {
            let mut seats = duel();
            seats[2].slot = 5;
            let game = Fake::new(layout);
            let outcome = run_to_end(&game, &mut new_run(&request(&seats, 0))).expect("an end");
            assert_eq!(outcome, Err("the game type: slot 5 of the map holds no player".to_owned()));
            assert!(!game.called("create session"));
        });
    }

    #[test]
    fn menus_that_stay_on_another_screen_end_the_setup() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            let mut run = new_run(&request(&duel(), 0));
            let elsewhere = |backed_out| Seen { front: "Options", backed_out, ..menus(stage::kind::MENU) };
            assert_eq!(run.advance(&game, layout, elsewhere(false)), (None, Ask::BackOut));
            assert_eq!(run.advance(&game, layout, elsewhere(false)), (None, Ask::Nothing));
            assert_eq!(run.advance(&game, layout, elsewhere(true)), (None, Ask::Nothing));
            run.leaving.since = Instant::now().checked_sub(MENUS_WAIT + Duration::from_millis(1));
            let (outcome, _) = run.advance(&game, layout, elsewhere(true));
            assert_eq!(outcome, Some(Err("the menus: the menus stood on Options for 20 s, which a match does not start from".to_owned())));
        });
    }

    #[test]
    fn the_providers_load_again_after_the_single_player_menus_as_the_connection_screen_loads_them() {
        each_layout(|layout| {
            let game = Fake::new(layout);
            game.put(BASE + layout.network_provider, &LAN_PROVIDER.to_le_bytes());
            game.put(BASE + layout.stage.session_active, &1u32.to_le_bytes());
            assert_eq!(run_to_end(&game, &mut new_run(&request(&duel(), 0))), Some(Ok(())));
            assert!(game.called("start networking") && game.called("choose provider") && !game.called("local session player"));
        });
    }
}
