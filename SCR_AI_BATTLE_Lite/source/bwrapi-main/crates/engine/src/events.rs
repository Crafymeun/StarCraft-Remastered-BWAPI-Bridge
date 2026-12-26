//! Game events: what a frame of a match changed against the last frame the detector saw of it, in the order a program
//! takes them instead of comparing the tables itself. Each event names the facts the game keeps; no BWAPI rule decides
//! what it means. Units and players already there when a detector starts to follow them, at a match start or a
//! subscription, are its starting state and raise no event.

use crate::engine::frame_flag;
use crate::identity::unit_slot;
use crate::tables::source;
use crate::Frame;

pub mod kind {
    pub const MATCH_START: u32 = 1;
    pub const MATCH_END: u32 = 2;
    pub const PAUSE: u32 = 3;
    pub const RESUME: u32 = 4;
    pub const PLAYER_LEFT: u32 = 5;
    pub const PLAYER_RESULT: u32 = 6;
    pub const REPLAY_SEEK: u32 = 7;
    pub const UNIT_CREATE: u32 = 10;
    pub const UNIT_COMPLETE: u32 = 11;
    pub const UNIT_MORPH: u32 = 12;
    pub const UNIT_DESTROY: u32 = 13;
    pub const UNIT_OWNER: u32 = 14;
    pub const UNIT_LOAD: u32 = 15;
    pub const UNIT_UNLOAD: u32 = 16;
    pub const UNIT_SHOW: u32 = 17;
    pub const UNIT_HIDE: u32 = 18;
    pub const NUKE_DETECT: u32 = 19;
    pub const TRAIN_START: u32 = 20;
    pub const TRAIN_CANCEL: u32 = 21;
    pub const TRAIN_COMPLETE: u32 = 22;
    pub const RESEARCH_START: u32 = 23;
    pub const RESEARCH_CANCEL: u32 = 24;
    pub const RESEARCH_COMPLETE: u32 = 25;
    pub const UPGRADE_START: u32 = 26;
    pub const UPGRADE_CANCEL: u32 = 27;
    pub const UPGRADE_COMPLETE: u32 = 28;
    pub const UNDER_ATTACK: u32 = 30;
    pub const MINIMAP_PING: u32 = 31;
    pub const GAME_SOUND: u32 = 32;
}

use kind::*;

pub const fn bit(kind: u32) -> u64 {
    1 << kind
}

pub const KINDS: u64 = {
    let kinds = [
        MATCH_START,
        MATCH_END,
        PAUSE,
        RESUME,
        PLAYER_LEFT,
        PLAYER_RESULT,
        REPLAY_SEEK,
        UNIT_CREATE,
        UNIT_COMPLETE,
        UNIT_MORPH,
        UNIT_DESTROY,
        UNIT_OWNER,
        UNIT_LOAD,
        UNIT_UNLOAD,
        UNIT_SHOW,
        UNIT_HIDE,
        NUKE_DETECT,
        TRAIN_START,
        TRAIN_CANCEL,
        TRAIN_COMPLETE,
        RESEARCH_START,
        RESEARCH_CANCEL,
        RESEARCH_COMPLETE,
        UPGRADE_START,
        UPGRADE_CANCEL,
        UPGRADE_COMPLETE,
        UNDER_ATTACK,
        MINIMAP_PING,
        GAME_SOUND,
    ];
    let mut mask = 0;
    let mut index = 0;
    while index < kinds.len() {
        mask |= bit(kinds[index]);
        index += 1;
    }
    mask
};

const SIGHT: u64 = bit(UNIT_SHOW) | bit(UNIT_HIDE);
const RESEARCH: u64 = bit(RESEARCH_START) | bit(RESEARCH_CANCEL) | bit(RESEARCH_COMPLETE);
const UPGRADE: u64 = bit(UPGRADE_START) | bit(UPGRADE_CANCEL) | bit(UPGRADE_COMPLETE);
const UNIT_KINDS: u64 = bit(UNIT_CREATE)
    | bit(UNIT_COMPLETE)
    | bit(UNIT_MORPH)
    | bit(UNIT_DESTROY)
    | bit(UNIT_OWNER)
    | bit(UNIT_LOAD)
    | bit(UNIT_UNLOAD)
    | SIGHT
    | bit(NUKE_DETECT)
    | bit(TRAIN_START)
    | bit(TRAIN_CANCEL)
    | bit(TRAIN_COMPLETE)
    | RESEARCH
    | UPGRADE
    | bit(UNDER_ATTACK);

/// The sources a frame must carry for the detector to tell the kinds of `mask`.
pub const fn sources(mask: u64) -> u64 {
    let mut sources = 0;
    if mask & UNIT_KINDS != 0 {
        sources |= source::UNITS;
    }
    if mask & SIGHT != 0 {
        sources |= source::RENDER | source::GAME | source::PLAYERS;
    }
    if mask & (bit(PAUSE) | bit(RESUME) | bit(MATCH_END)) != 0 {
        sources |= source::GAME;
    }
    if mask & (bit(PLAYER_LEFT) | bit(PLAYER_RESULT) | bit(MINIMAP_PING)) != 0 {
        sources |= source::PLAYERS;
    }
    if mask & RESEARCH != 0 {
        sources |= source::TECHS;
    }
    if mask & UPGRADE != 0 {
        sources |= source::UPGRADES;
    }
    sources
}

pub const NO_PLAYER: u32 = u32::MAX;
pub const NO_TYPE: u32 = u32::MAX;
pub const NO_POSITION: i32 = i32::MIN;

/// One event. `size` is 0 here; the ABI's copy sets it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameEvent {
    pub size: u32,
    pub kind: u32,
    pub match_id: u32,
    pub game_frame: u32,
    pub unit: u64,
    pub other_unit: u64,
    pub player: u32,
    pub other_player: u32,
    pub type_id: u32,
    pub value: i32,
    pub x: i32,
    pub y: i32,
}

impl Default for GameEvent {
    fn default() -> Self {
        Self::new(0, 0, 0)
    }
}

impl GameEvent {
    pub const fn new(kind: u32, match_id: u32, game_frame: u32) -> Self {
        Self {
            size: 0,
            kind,
            match_id,
            game_frame,
            unit: 0,
            other_unit: 0,
            player: NO_PLAYER,
            other_player: NO_PLAYER,
            type_id: NO_TYPE,
            value: 0,
            x: NO_POSITION,
            y: NO_POSITION,
        }
    }
}

const PLAYER_IDS: usize = 12;
/// What the game keeps as the last attacker of a unit nobody has attacked.
const NO_ATTACKER: u8 = 8;
use bwrapi_layout::orders::{
    CUNIT_ORDER_CAST_NUCLEAR_STRIKE as ORDER_CAST_NUCLEAR_STRIKE, CUNIT_ORDER_NUKE_PAINT as ORDER_NUKE_PAINT,
    CUNIT_ORDER_NUKE_TRACK as ORDER_NUKE_TRACK,
};
use bwrapi_layout::packet::MINIMAP_PING as PACKET_MINIMAP_PING;
use bwrapi_layout::unit_class::is_building;
use bwrapi_layout::unit_status::{CUNIT_TECH_TYPE_NONE as TECH_NONE, CUNIT_UPGRADE_TYPE_NONE as UPGRADE_NONE};
use bwrapi_layout::unit_type::{GHOST as UNIT_TYPE_GHOST, NONE as UNIT_TYPE_NONE};
const UNKNOWN_FLAG: u8 = u8::MAX;

fn player(id: u8) -> u32 {
    if (id as usize) < PLAYER_IDS {
        u32::from(id)
    } else {
        NO_PLAYER
    }
}

fn attacker(id: u8) -> u32 {
    if id == NO_ATTACKER {
        NO_PLAYER
    } else {
        player(id)
    }
}

fn position(value: i16) -> i32 {
    if value == i16::MIN {
        NO_POSITION
    } else {
        i32::from(value)
    }
}

fn type_of(unit_type: u16) -> u32 {
    if unit_type == u16::MAX {
        NO_TYPE
    } else {
        u32::from(unit_type)
    }
}

/// What the detector keeps of a unit from the last frame it saw.
#[derive(Clone, Copy, Debug, Default)]
struct Known {
    stamp: u32,
    id: u64,
    unit_type: u16,
    owner: u8,
    completed: u8,
    loaded: u8,
    transport: u64,
    /// 0 or 1; `UNKNOWN_FLAG` when the frame told no sight.
    visible: u8,
    attacked: u8,
    last_attacker: u8,
    train: [u16; 5],
    train_left: u32,
    tech: u8,
    upgrade: u8,
    order: u8,
    x: i16,
    y: i16,
    nuke: Option<(i16, i16)>,
}

fn keep<T: PartialEq + Copy>(now: T, before: T, unknown: T) -> T {
    if now == unknown {
        before
    } else {
        now
    }
}

impl Known {
    fn merged(mut self, before: &Known) -> Self {
        self.unit_type = keep(self.unit_type, before.unit_type, u16::MAX);
        self.owner = keep(self.owner, before.owner, u8::MAX);
        self.completed = keep(self.completed, before.completed, UNKNOWN_FLAG);
        self.loaded = keep(self.loaded, before.loaded, UNKNOWN_FLAG);
        self.transport = keep(self.transport, before.transport, u64::MAX);
        self.attacked = keep(self.attacked, before.attacked, UNKNOWN_FLAG);
        self.tech = keep(self.tech, before.tech, u8::MAX);
        self.upgrade = keep(self.upgrade, before.upgrade, u8::MAX);
        self.order = keep(self.order, before.order, u8::MAX);
        if self.train[0] == u16::MAX {
            (self.train, self.train_left) = (before.train, before.train_left);
        }
        if self.nuke.is_none() {
            self.nuke = before.nuke;
        }
        self
    }

    fn event(&self, kind: u32, at: GameEvent) -> GameEvent {
        GameEvent {
            kind,
            unit: self.id,
            player: player(self.owner),
            type_id: type_of(self.unit_type),
            x: position(self.x),
            y: position(self.y),
            ..at
        }
    }
}

/// The units a build queue trains, up to its first empty entry: none for a building at its front, the building a
/// worker goes to build, an addon or a building's next form, which come as the units they make.
fn queue(train: &[u16; 5]) -> &[u16] {
    let end = train.iter().position(|&entry| entry == UNIT_TYPE_NONE || entry == u16::MAX).unwrap_or(train.len());
    match train.first() {
        Some(&front) if end > 0 && is_building(front) => &[],
        _ => &train[..end],
    }
}

/// A unit whose train queue changed this frame: the unit now, and its queue and frames left before.
struct Requeued {
    unit: Known,
    was: [u16; 5],
    was_left: u32,
}

/// A research or upgrade a unit stopped.
struct Stopped {
    unit: Known,
    what: u8,
    upgrade: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PlayerKnown {
    left: u8,
    victory: u8,
}

#[derive(Default)]
pub struct Detector {
    match_id: Option<u32>,
    last_frame: u32,
    stepped_back: bool,
    replay: bool,
    paused: Option<bool>,
    local_result: Option<u32>,
    players: [Option<PlayerKnown>; PLAYER_IDS],
    researched: Option<[u64; PLAYER_IDS]>,
    levels: Option<Box<[[u8; 64]; PLAYER_IDS]>>,
    units_known: bool,
    units: Vec<Known>,
    live: Vec<u16>,
    next_live: Vec<u16>,
    stamp: u32,
    sight: Vec<(u32, u64, u16)>,
    queues: Vec<Requeued>,
    stopped: Vec<Stopped>,
    completed: Vec<(u8, u16)>,
}

impl Detector {
    /// Adds what `frame` changed to `out`, for the kinds of `mask`. A frame of another match than the last starts the
    /// state anew; so does a source the last frame did not carry, for what it tells.
    pub fn observe(&mut self, frame: &Frame, mask: u64, out: &mut Vec<GameEvent>) {
        let at = GameEvent::new(0, frame.match_id, frame.game_frame);
        let replay = frame.flags & frame_flag::REPLAY != 0;
        if self.match_id != Some(frame.match_id) {
            let rewound = self.match_id.is_some() && replay && self.replay && frame.game_frame < self.last_frame;
            if rewound {
                if mask & bit(REPLAY_SEEK) != 0 {
                    out.push(GameEvent { kind: REPLAY_SEEK, type_id: frame.game_frame, value: self.last_frame as i32, ..at });
                }
            } else if mask & bit(MATCH_START) != 0 {
                out.push(GameEvent { kind: MATCH_START, player: player(frame.local_player), ..at });
            }
            self.start_match(frame.match_id, replay);
        }
        let elapsed = frame.game_frame.saturating_sub(self.last_frame);
        self.stepped_back = frame.game_frame < self.last_frame;
        self.last_frame = frame.game_frame;
        self.game(frame, mask, out);
        self.players(frame, mask, at, out);
        let flips = self.progress(frame);
        self.units(frame, mask, at, out);
        self.resolve(mask, at, elapsed, flips, out);
    }

    /// Follows the match of `frame` from where it stands, without `MATCH_START`: the detector came in during it.
    pub fn join(&mut self, frame: &Frame) {
        if self.match_id != Some(frame.match_id) {
            self.start_match(frame.match_id, frame.flags & frame_flag::REPLAY != 0);
            self.last_frame = frame.game_frame;
        }
    }

    fn start_match(&mut self, match_id: u32, replay: bool) {
        let (units, sight) = (std::mem::take(&mut self.units), std::mem::take(&mut self.sight));
        *self = Self { match_id: Some(match_id), replay, units, sight, stamp: self.stamp, ..Self::default() };
    }

    /// The match the detector followed ended; `MATCH_END` carries the local player's last known result.
    pub fn end_match(&mut self, mask: u64, out: &mut Vec<GameEvent>) {
        let Some(match_id) = self.match_id else { return };
        if mask & bit(MATCH_END) != 0 {
            let result = self.local_result.unwrap_or(NO_TYPE);
            out.push(GameEvent { kind: MATCH_END, type_id: result, ..GameEvent::new(MATCH_END, match_id, self.last_frame) });
        }
        self.start_match(0, false);
        self.match_id = None;
    }

    /// The game's pause flag, read between the frames a paused match does not step.
    pub fn set_paused(&mut self, paused: bool, mask: u64, out: &mut Vec<GameEvent>) {
        let Some(match_id) = self.match_id else { return };
        let before = self.paused.replace(paused);
        if before.is_some_and(|before| before != paused) {
            let kind = if paused { PAUSE } else { RESUME };
            if mask & bit(kind) != 0 {
                out.push(GameEvent::new(kind, match_id, self.last_frame));
            }
        }
    }

    pub fn match_id(&self) -> Option<u32> {
        self.match_id
    }

    pub fn last_frame(&self) -> u32 {
        self.last_frame
    }

    fn game(&mut self, frame: &Frame, mask: u64, out: &mut Vec<GameEvent>) {
        if frame.sources & source::GAME == 0 {
            return;
        }
        if let Some(&paused) = frame.game.paused.first().filter(|&&paused| paused != UNKNOWN_FLAG) {
            self.set_paused(paused != 0, mask, out);
        }
        if let Some(&result) = frame.game.local_result.first().filter(|&&result| result != u32::MAX) {
            self.local_result = Some(result);
        }
    }

    fn players(&mut self, frame: &Frame, mask: u64, at: GameEvent, out: &mut Vec<GameEvent>) {
        if frame.sources & source::PLAYERS == 0 {
            self.players = [None; PLAYER_IDS];
            return;
        }
        let rows = &frame.players;
        for index in 0..rows.id.len() {
            let id = rows.id[index] as usize;
            if id >= PLAYER_IDS {
                continue;
            }
            let before = self.players[id];
            let now = PlayerKnown {
                left: keep(rows.left_game[index], before.map_or(UNKNOWN_FLAG, |known| known.left), UNKNOWN_FLAG),
                victory: keep(rows.victory[index], before.map_or(UNKNOWN_FLAG, |known| known.victory), UNKNOWN_FLAG),
            };
            if let Some(before) = before {
                if before.left == 0 && now.left == 1 && mask & bit(PLAYER_LEFT) != 0 {
                    out.push(GameEvent { kind: PLAYER_LEFT, player: id as u32, ..at });
                }
                if before.victory != now.victory && now.victory != UNKNOWN_FLAG && before.victory != UNKNOWN_FLAG && mask & bit(PLAYER_RESULT) != 0 {
                    out.push(GameEvent { kind: PLAYER_RESULT, player: id as u32, value: i32::from(now.victory), ..at });
                }
            }
            self.players[id] = Some(now);
        }
    }

    /// The researches and upgrade levels the frame finished: player, tech or upgrade, upgrade or not, level.
    fn progress(&mut self, frame: &Frame) -> Vec<(u8, u8, bool, u8)> {
        let mut flips = Vec::new();
        if frame.sources & source::TECHS == 0 {
            self.researched = None;
        } else {
            let mut now = self.researched.unwrap_or_default();
            let techs = &frame.techs;
            for index in 0..techs.player.len() {
                let (player, tech) = (techs.player[index] as usize, techs.tech_type[index] as usize);
                if player >= PLAYER_IDS || tech >= 64 || techs.researched[index] == UNKNOWN_FLAG {
                    continue;
                }
                let researched = techs.researched[index] == 1;
                if researched && now[player] & 1 << tech == 0 && self.researched.is_some() {
                    flips.push((player as u8, tech as u8, false, 1));
                }
                now[player] = now[player] & !(1 << tech) | u64::from(researched) << tech;
            }
            self.researched = Some(now);
        }
        if frame.sources & source::UPGRADES == 0 {
            self.levels = None;
        } else {
            let known = self.levels.is_some();
            let levels = self.levels.get_or_insert_with(|| Box::new([[0; 64]; PLAYER_IDS]));
            let upgrades = &frame.upgrades;
            for index in 0..upgrades.player.len() {
                let (player, upgrade, level) = (upgrades.player[index] as usize, upgrades.upgrade_type[index] as usize, upgrades.level[index]);
                if player >= PLAYER_IDS || upgrade >= 64 || level == UNKNOWN_FLAG {
                    continue;
                }
                if known && level > levels[player][upgrade] {
                    flips.push((player as u8, upgrade as u8, true, level));
                }
                levels[player][upgrade] = level;
            }
        }
        flips
    }

    fn viewer(frame: &Frame) -> u16 {
        let local = Some(frame.local_player).filter(|player| *player < 8);
        let viewed = frame.game.viewed_players.first().copied().filter(|viewed| *viewed != u16::MAX);
        let players = &frame.players;
        let sharing = local.map_or(0, |local| {
            (0..players.id.len())
                .filter(|&row| players.shared_vision[row] != u16::MAX && players.shared_vision[row] >> local & 1 != 0 && players.id[row] < 16)
                .fold(0, |mask, row| mask | 1 << players.id[row])
        });
        crate::sight::viewer(local, viewed, sharing)
    }

    fn units(&mut self, frame: &Frame, mask: u64, at: GameEvent, out: &mut Vec<GameEvent>) {
        self.queues.clear();
        self.stopped.clear();
        self.completed.clear();
        if frame.sources & source::UNITS == 0 {
            self.units_known = false;
            self.live.clear();
            return;
        }
        let quiet = !self.units_known;
        self.units_known = true;
        let before_stamp = self.stamp;
        self.stamp = self.stamp.wrapping_add(1).max(1);
        let stamp = self.stamp;
        let sight = frame.sources & source::RENDER != 0;
        let viewer = Self::viewer(frame);
        if sight {
            for (&unit, &visible_to) in frame.render.unit.iter().zip(&frame.render.visible_to) {
                let slot = unit_slot(unit) as usize;
                if self.sight.len() <= slot {
                    self.sight.resize(slot + 1, (0, 0, 0));
                }
                self.sight[slot] = (stamp, unit, visible_to);
            }
        }
        let rows = &frame.units;
        self.next_live.clear();
        for index in 0..rows.id.len() {
            let id = rows.id[index];
            let slot = unit_slot(id) as usize;
            if self.units.len() <= slot {
                self.units.resize(slot + 1, Known::default());
            }
            let visible = match self.sight.get(slot) {
                Some(&(seen, unit, seen_by)) if sight && seen == stamp && unit == id => {
                    let hidden = rows.requires_detection[index] == 1;
                    u8::from(crate::sight::drawn(viewer, rows.owner[index], seen_by, hidden, rows.detected_by[index]))
                }
                _ => UNKNOWN_FLAG,
            };
            let mut now = Known {
                stamp,
                id,
                unit_type: rows.unit_type[index],
                owner: rows.owner[index],
                completed: rows.completed[index],
                loaded: rows.loaded[index],
                transport: rows.transport[index],
                visible,
                attacked: rows.recently_attacked[index],
                last_attacker: rows.last_attacker[index],
                train: [
                    rows.train_queue_0[index],
                    rows.train_queue_1[index],
                    rows.train_queue_2[index],
                    rows.train_queue_3[index],
                    rows.train_queue_4[index],
                ],
                train_left: rows.remaining_train_frames[index],
                tech: rows.tech[index],
                upgrade: rows.upgrade[index],
                order: rows.order[index],
                x: rows.x[index],
                y: rows.y[index],
                nuke: None,
            };
            let before = self.units[slot];
            let held = !quiet && before.stamp == before_stamp && before.stamp != 0;
            if held && before.id == id {
                now = now.merged(&before);
                if now.unit_type == UNIT_TYPE_GHOST {
                    now.nuke = self.nuke(&now, &before, frame, index, mask, at, out);
                }
                self.changes(&before, &now, mask, at, out);
            } else {
                if held {
                    self.destroyed(&before, mask, at, out);
                }
                if !quiet {
                    if now.completed == 1 {
                        self.completed.push((now.owner, now.unit_type));
                    }
                    if mask & bit(UNIT_CREATE) != 0 {
                        out.push(GameEvent { value: i32::from(now.completed == 1), ..now.event(UNIT_CREATE, at) });
                    }
                    if now.visible == 1 && mask & bit(UNIT_SHOW) != 0 {
                        out.push(now.event(UNIT_SHOW, at));
                    }
                }
                if now.unit_type == UNIT_TYPE_GHOST {
                    now.nuke = self.nuke(&now, &Known { order: now.order, ..Known::default() }, frame, index, 0, at, out);
                }
            }
            self.units[slot] = now;
            self.next_live.push(slot as u16);
        }
        if !quiet {
            for at_slot in 0..self.live.len() {
                let before = self.units[self.live[at_slot] as usize];
                if before.stamp == before_stamp {
                    self.destroyed(&before, mask, at, out);
                }
            }
        }
        std::mem::swap(&mut self.live, &mut self.next_live);
    }

    fn destroyed(&mut self, before: &Known, mask: u64, at: GameEvent, out: &mut Vec<GameEvent>) {
        if mask & bit(UNIT_DESTROY) != 0 {
            out.push(GameEvent { other_player: attacker(before.last_attacker), ..before.event(UNIT_DESTROY, at) });
        }
        if mask & bit(TRAIN_CANCEL) != 0 {
            for &entry in queue(&before.train) {
                out.push(GameEvent { kind: TRAIN_CANCEL, type_id: u32::from(entry), ..before.event(0, at) });
            }
        }
    }

    /// A Ghost keeps the target of its nuke order; the first frame it tracks the nuke raises the detection.
    #[allow(clippy::too_many_arguments)]
    fn nuke(
        &self,
        now: &Known,
        before: &Known,
        frame: &Frame,
        index: usize,
        mask: u64,
        at: GameEvent,
        out: &mut Vec<GameEvent>,
    ) -> Option<(i16, i16)> {
        let rows = &frame.units;
        let mut target = before.nuke;
        if matches!(now.order, ORDER_NUKE_PAINT | ORDER_CAST_NUCLEAR_STRIKE) {
            let (x, y) = (rows.order_target_x[index], rows.order_target_y[index]);
            if x != i16::MIN && y != i16::MIN {
                target = Some((x, y));
            }
        }
        if now.order == ORDER_NUKE_TRACK && before.order != ORDER_NUKE_TRACK && mask & bit(NUKE_DETECT) != 0 {
            let (x, y) = target.map_or((NO_POSITION, NO_POSITION), |(x, y)| (position(x), position(y)));
            out.push(GameEvent { x, y, ..now.event(NUKE_DETECT, at) });
        }
        target
    }

    fn changes(&mut self, before: &Known, now: &Known, mask: u64, at: GameEvent, out: &mut Vec<GameEvent>) {
        let wants = |kind: u32| mask & bit(kind) != 0;
        if before.unit_type != now.unit_type && wants(UNIT_MORPH) {
            out.push(GameEvent { value: i32::from(before.unit_type), ..now.event(UNIT_MORPH, at) });
        }
        if before.completed == 0 && now.completed == 1 {
            self.completed.push((now.owner, now.unit_type));
            if wants(UNIT_COMPLETE) {
                out.push(now.event(UNIT_COMPLETE, at));
            }
        }
        if before.owner != now.owner && wants(UNIT_OWNER) {
            out.push(GameEvent { other_player: player(before.owner), ..now.event(UNIT_OWNER, at) });
        }
        if before.loaded == 0 && now.loaded == 1 && wants(UNIT_LOAD) {
            out.push(GameEvent { other_unit: now.transport, ..now.event(UNIT_LOAD, at) });
        }
        if before.loaded == 1 && now.loaded == 0 && wants(UNIT_UNLOAD) {
            out.push(GameEvent { other_unit: before.transport, ..now.event(UNIT_UNLOAD, at) });
        }
        if before.visible != UNKNOWN_FLAG && now.visible != UNKNOWN_FLAG && before.visible != now.visible {
            let kind = if now.visible == 1 { UNIT_SHOW } else { UNIT_HIDE };
            if wants(kind) {
                out.push(now.event(kind, at));
            }
        }
        if before.attacked == 0 && now.attacked == 1 && wants(UNDER_ATTACK) {
            out.push(GameEvent { other_player: attacker(now.last_attacker), ..now.event(UNDER_ATTACK, at) });
        }
        self.queue_changes(before, now);
        for (was, is, none, upgrade) in [(before.tech, now.tech, TECH_NONE, false), (before.upgrade, now.upgrade, UPGRADE_NONE, true)] {
            if was == is {
                continue;
            }
            if is != none && is != u8::MAX && wants(if upgrade { UPGRADE_START } else { RESEARCH_START }) {
                out.push(GameEvent { kind: if upgrade { UPGRADE_START } else { RESEARCH_START }, type_id: u32::from(is), ..now.event(0, at) });
            }
            if was != none && was != u8::MAX {
                self.stopped.push(Stopped { unit: *now, what: was, upgrade });
            }
        }
    }

    /// A queue that changed, or whose front started anew (its frames left went up from a running count, not from the 0
    /// of a front that had not begun, nor because the match stepped back), is resolved once the frame's units are known.
    fn queue_changes(&mut self, before: &Known, now: &Known) {
        let restarted = !self.stepped_back && before.train_left != 0 && now.train_left > before.train_left && !queue(&before.train).is_empty();
        let became = before.unit_type != now.unit_type && queue(&before.train).first() == Some(&now.unit_type);
        if before.train != now.train || restarted || became {
            self.queues.push(Requeued { unit: *now, was: before.train, was_left: before.train_left });
        }
    }

    /// The front entry of a queue that changed finished when the unit became its type (an egg or a cocoon hatched),
    /// when a unit of its type and owner completed in the frame (the game makes the unit when it begins it), or when
    /// the frames its build unit had left ran out; the rest of the entries pair in order, and those that do not pair
    /// were cancelled or added.
    fn train(&mut self, change: Requeued, mask: u64, at: GameEvent, elapsed: u32, out: &mut Vec<GameEvent>) {
        let unit = change.unit;
        let (mut was, mut is) = (queue(&change.was), queue(&unit.train));
        let emit = |kind: u32, entry: u16, out: &mut Vec<GameEvent>| {
            if mask & bit(kind) != 0 {
                out.push(GameEvent { kind, type_id: u32::from(entry), ..unit.event(0, at) });
            }
        };
        if let Some(&front) = was.first() {
            let became = unit.unit_type == front;
            if became && is.first() == Some(&front) {
                is = &is[1..];
            }
            let made = self.completed.iter().position(|&(owner, unit_type)| owner == unit.owner && unit_type == front).filter(|_| !became);
            let ran_out = change.was_left != 0 && change.was_left <= elapsed.max(1);
            if became || made.is_some() || ran_out {
                if let Some(made) = made {
                    self.completed.swap_remove(made);
                }
                emit(TRAIN_COMPLETE, front, out);
                was = &was[1..];
            } else if change.was == unit.train {
                emit(TRAIN_CANCEL, front, out);
                was = &was[1..];
            }
        }
        let mut kept = 0;
        for &entry in was {
            if is.get(kept) == Some(&entry) {
                kept += 1;
            } else {
                emit(TRAIN_CANCEL, entry, out);
            }
        }
        for &entry in &is[kept..] {
            emit(TRAIN_START, entry, out);
        }
    }

    /// The queue entries and researches that left this frame, against the units the frame completed and the researches
    /// and levels the player's tables finished.
    fn resolve(&mut self, mask: u64, at: GameEvent, elapsed: u32, mut flips: Vec<(u8, u8, bool, u8)>, out: &mut Vec<GameEvent>) {
        for change in std::mem::take(&mut self.queues) {
            self.train(change, mask, at, elapsed, out);
        }
        for stopped in std::mem::take(&mut self.stopped) {
            let known = if stopped.upgrade { self.levels.is_some() } else { self.researched.is_some() };
            let flip = flips
                .iter()
                .position(|&(player, what, upgrade, _)| player == stopped.unit.owner && what == stopped.what && upgrade == stopped.upgrade);
            let (complete, cancel) = if stopped.upgrade { (UPGRADE_COMPLETE, UPGRADE_CANCEL) } else { (RESEARCH_COMPLETE, RESEARCH_CANCEL) };
            let (kind, level) = match flip {
                Some(found) => (complete, flips.swap_remove(found).3),
                None if known => (cancel, 0),
                None => continue,
            };
            if mask & bit(kind) != 0 {
                out.push(GameEvent { kind, type_id: u32::from(stopped.what), value: i32::from(level), ..stopped.unit.event(0, at) });
            }
        }
        for (owner, what, upgrade, level) in flips {
            let kind = if upgrade { UPGRADE_COMPLETE } else { RESEARCH_COMPLETE };
            if mask & bit(kind) != 0 {
                out.push(GameEvent { kind, player: u32::from(owner), type_id: u32::from(what), value: i32::from(level), ..at });
            }
        }
    }

    /// Adds the minimap pings among the entries `Engine::replay_commands` copied (frame, storm slot, length, command
    /// bytes); the player is the one whose storm id is the slot in the frame's player table.
    pub fn commands(&self, entries: &[u8], frame: &Frame, mask: u64, out: &mut Vec<GameEvent>) {
        let Some(match_id) = self.match_id.filter(|_| mask & bit(MINIMAP_PING) != 0) else { return };
        let mut at = 0;
        while let Some(head) = entries.get(at..at + 6) {
            let game_frame = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
            let (slot, length) = (head[4], head[5] as usize);
            let Some(command) = entries.get(at + 6..at + 6 + length) else { break };
            at += 6 + length;
            if command.len() < 5 || command[0] != PACKET_MINIMAP_PING {
                continue;
            }
            let x = i16::from_le_bytes([command[1], command[2]]);
            let y = i16::from_le_bytes([command[3], command[4]]);
            let players = &frame.players;
            let id = players.storm_id.iter().position(|&storm| storm == slot).map_or(NO_PLAYER, |row| u32::from(players.id[row]));
            out.push(GameEvent {
                kind: MINIMAP_PING,
                player: id,
                value: i32::from(slot),
                x: i32::from(x),
                y: i32::from(y),
                ..GameEvent::new(0, match_id, game_frame)
            });
        }
    }
}

#[cfg(test)]
mod tests;
