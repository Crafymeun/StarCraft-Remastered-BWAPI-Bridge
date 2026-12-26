//! An engine reads frames from the game's process memory, or copies the frames the game thread published (see [`crate::publish`]).

use std::cell::Cell;
use std::marker::PhantomData;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bwrapi_layout::bwgame::{BWGAME_PLAYER_COUNT, BWGAME_PLAYER_SLOTS};
use bwrapi_layout::{Layout, LEAVE_PLAYERS};
use bwrapi_memory::{MemoryError, ProcessMemory, ProcessMemoryExt, ProcessModule};

use crate::publish::{self, Missing, Publication};
use crate::tables::*;
use crate::{read, recorder};

pub mod frame_flag {
    /// The game frame advanced during the read twice in a row; rows may mix two frames.
    pub const TORN: u32 = 1;
    /// A replay file was chosen in the create screen and the match plays it.
    pub const REPLAY: u32 = 2;
    /// The local player watches the match from an observer slot.
    pub const OBSERVER: u32 = 4;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NotInGame,
    Timeout,
    /// The game is in a match but its state could not be read just now; not a change of match.
    Unread,
    Gone,
    UnsupportedBuild {
        module_size: usize,
        build_timestamp: Option<u32>,
    },
    Memory(MemoryError),
}

pub fn detect_layout(memory: &dyn ProcessMemory) -> Result<&'static Layout, Error> {
    let module_size = memory.main_module().size;
    let build_timestamp = memory.module_build_timestamp().ok();
    build_timestamp.and_then(|timestamp| Layout::detect(module_size, timestamp)).ok_or(Error::UnsupportedBuild { module_size, build_timestamp })
}

impl From<MemoryError> for Error {
    fn from(error: MemoryError) -> Self {
        match error {
            MemoryError::Ended => Self::Gone,
            error => Self::Memory(error),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInGame => f.write_str("the game is not in a match; start or join one"),
            Self::Timeout => f.write_str("no new game frame arrived before the timeout; the game may be paused or loading"),
            Self::Unread => f.write_str("the game's state could not be read just now; try again"),
            Self::Gone => f.write_str("the game process has exited"),
            Self::UnsupportedBuild { module_size, build_timestamp } => {
                write!(f, "unsupported game build (image size {module_size:#x}, ")?;
                match build_timestamp {
                    Some(timestamp) => write!(f, "build time {timestamp:#x}")?,
                    None => f.write_str("build time unreadable")?,
                }
                f.write_str("): this bwrapi reads StarCraft: Remastered ")?;
                for (index, layout) in Layout::SUPPORTED.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    f.write_str(layout.build_name)?;
                }
                Ok(())
            }
            Self::Memory(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub match_id: u32,
    pub game_frame: u32,
    pub flags: u32,
    /// Local player id; `u8::MAX` when unknown (replays, observers).
    pub local_player: u8,
    pub map_width: u16,
    pub map_height: u16,
    pub sources: u64,
    pub players: Players,
    pub units: Units,
    pub unit_counts: UnitCounts,
    pub upgrades: Upgrades,
    pub techs: Techs,
    pub bullets: Bullets,
    pub vision: Vision,
    pub viewport: Viewport,
    pub selection: Selection,
    pub orders: Orders,
    pub render: Render,
    pub game: Game,
    pub forces: Forces,
    pub start_locations: StartLocations,
    pub unit_availability: UnitAvailability,
    pub player_selections: PlayerSelections,
    pub replay_header: ReplayHeader,
    pub sprites: Sprites,
    pub images: Images,
    pub unit_finder: UnitFinder,
    pub groups: Groups,
    pub switches: Switches,
    pub locations: Locations,
    pub paths: Paths,
    pub path_points: PathPoints,
    pub fog_sprites: FogSprites,
    pub shared: MatchTables,
    pub slot_players: Players,
    pub slot_upgrades: Upgrades,
    pub slot_techs: Techs,
    pub slot_unit_availability: UnitAvailability,
    pub slot_unit_counts: UnitCounts,
    pub initial_units: InitialUnits,
    pub net: Net,
    /// The sources whose tables may hold rows; the next fill clears them.
    pub(crate) dirty: u64,
    /// The `State::shared_stamp` of the match tables in `shared`.
    pub(crate) shared_stamp: u64,
}

impl Frame {
    fn reset(&mut self, sources: u64) {
        self.clear_tables(self.dirty | sources);
        self.dirty = sources;
        self.map_width = 0;
        self.map_height = 0;
    }

    fn set_header(&mut self, header: &publish::Header) {
        self.match_id = header.match_id;
        self.game_frame = header.game_frame;
        self.flags = header.flags;
        self.local_player = header.local_player;
        self.map_width = header.map_width;
        self.map_height = header.map_height;
    }
}

pub(crate) struct Target<'a> {
    pub memory: &'a dyn ProcessMemory,
    pub layout: &'static Layout,
    pub module: ProcessModule,
    pub root: usize,
}

impl Target<'_> {
    pub fn read(&self, address: usize, buffer: &mut [u8]) -> Result<(), MemoryError> {
        self.memory.read_into(address, buffer)
    }

    pub fn borrow(&self, address: usize, len: usize) -> Option<&[u8]> {
        self.memory.borrow(address, len)
    }

    pub fn read_module(&self, rva: usize, buffer: &mut [u8]) -> Result<(), MemoryError> {
        self.memory.read_module(rva, buffer)
    }

    pub fn module_u32(&self, rva: usize) -> Option<u32> {
        self.memory.module_u32(rva).ok()
    }

    pub fn module_u8(&self, rva: usize) -> Option<u8> {
        self.memory.module_u8(rva).ok()
    }

    /// The non-null pointer at `rva`.
    pub fn module_pointer(&self, rva: usize) -> Option<usize> {
        self.memory.module_pointer(rva, self.layout.pointer_bytes)
    }

    /// The pointer-width value at `rva`, which a pointer to nothing makes 0.
    pub fn module_word(&self, rva: usize) -> Option<usize> {
        self.memory.module_word(rva, self.layout.pointer_bytes).ok()
    }

    pub fn u32_at(&self, address: usize) -> Option<u32> {
        self.memory.u32_at(address).ok()
    }
}

pub const RESOURCE_SLOTS: usize = BWGAME_PLAYER_SLOTS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceTotals {
    pub repaired_minerals: i32,
    pub repaired_gas: i32,
    pub refunded_minerals: i32,
    pub refunded_gas: i32,
}

#[derive(Default)]
pub(crate) struct State {
    /// Copy of the CUnit pool at full capacity for targets that cannot lend it; only the bands the lists reach are refreshed each frame.
    pub cunits: Vec<u8>,
    pub pool_base: usize,
    /// Pool base `cunits` was last read for; a change or a new match (the address repeats) starts a fresh buffer.
    pub pool_base_of: usize,
    pub reached: Vec<u8>,
    /// Slots of the live units, ascending.
    pub live: Vec<u32>,
    pub live_flags: Vec<bool>,
    pub bands: Vec<(usize, usize)>,
    /// Per slot: whether this frame's band reads covered it.
    pub fetched: Vec<bool>,
    /// The BWGame object up to `BwgameLayout::read_bytes`, read once per frame; empty when it could not be read.
    pub root: Vec<u8>,
    pub tiles: Vec<u8>,
    pub bullets: Vec<u8>,
    pub finder: Vec<u8>,
    pub map_size: Option<(u16, u16)>,
    pub map_buffers: read::terrain::MapBuffers,
    /// The in-game watcher's latest (turn-send count, QPC of its change); used only while the count matches the read's.
    pub turn_watch: Option<(u32, u64)>,
    pub tech_progress: Vec<(u8, u16, u32)>,
    pub upgrade_progress: Vec<(u8, u16, u32)>,
    pub resource_totals: Option<[ResourceTotals; RESOURCE_SLOTS]>,
    pub lobby_races: Option<LobbyTable>,
    /// The lobby races by identity slot, worked out once per match; `None` until then.
    pub lobby_picks: Option<[Option<u8>; BWGAME_PLAYER_COUNT]>,
    /// BWAPI's match-start participation by player id, as game frame 0 showed it; `None` until a read of that frame.
    pub start_participation: Option<u8>,
    pub scenario: Option<Scenario>,
    pub initial_units: Option<InitialUnitsInput>,
    pub net: Option<NetInput>,
    pub render: Option<RenderInput>,
    /// Match-long tables and the sources among them that were read; a new match clears both.
    pub shared: MatchTables,
    pub shared_have: u64,
    /// Changes whenever `shared` may differ from what a frame copied.
    pub shared_stamp: u64,
    pub replay_window: Vec<u8>,
    pub sprite_pool: Vec<u8>,
    pub image_pool: Vec<u8>,
    pub sprite_heads: Vec<u8>,
    pub sprite_seen: Vec<bool>,
    pub path_pool: Vec<u8>,
    pub fog_pool: Vec<u8>,
}

impl State {
    pub fn root(&self) -> Option<&[u8]> {
        (!self.root.is_empty()).then_some(self.root.as_slice())
    }

    pub fn left_match(&mut self) {
        self.pool_base_of = 0;
        self.map_size = None;
        self.lobby_picks = None;
        self.start_participation = None;
        self.shared = MatchTables::default();
        self.shared_have = 0;
        self.shared_stamp += 1;
    }
}

pub const LOBBY_RACE_SLOTS: usize = BWGAME_PLAYER_COUNT;

/// Each lobby row's race and color bytes as the menus last showed them, in lobby row order. The match replaces both:
/// it moves the rows and colors the players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LobbyTable {
    pub races: [u8; LOBBY_RACE_SLOTS],
    pub colors: [u8; LOBBY_RACE_SLOTS],
}

/// The last SIDE and OWNR chunks of 12 bytes of a match's `scenario.chk` (by slot, zeros when the file has none), the
/// SHA-1 of the file in lowercase hex, and that of the map file on disk (zeros when none was read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub sides: [u8; 12],
    pub owners: [u8; 12],
    pub sha1: [u8; 40],
    pub map_sha1: [u8; 40],
}

/// The frame a command was submitted against: the game thread runs it only in that match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandBasis {
    pub match_id: u32,
    pub game_frame: u32,
}

/// What the game thread reads of the running match to execute commands: the unit pool's base (0 when the game gives none)
/// and the local player (255 in a replay and when the game names none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchBasis {
    pub pool_base: usize,
    pub local_player: u8,
    /// A replay, or a match the local player watches from an observer slot.
    pub watching: bool,
}

pub fn match_basis(memory: &dyn ProcessMemory, layout: &'static Layout) -> MatchBasis {
    let target = Target { memory, layout, module: memory.main_module(), root: 0 };
    let replay = target.module_u32(layout.scenario.is_replay) == Some(1);
    let (local_player, observing) = read::local_player_and_observing(&target);
    MatchBasis { pool_base: read::pool::base(&target).unwrap_or(0), local_player: local_player.unwrap_or(u8::MAX), watching: replay || observing }
}

/// Whether a replay stands still, which the game's pause flag does not tell when the replay's own pause button holds it.
pub fn replay_paused(memory: &dyn ProcessMemory, layout: &'static Layout) -> bool {
    let target = Target { memory, layout, module: memory.main_module(), root: 0 };
    target.module_u32(layout.scenario.is_replay) == Some(1) && target.module_u32(layout.scenario.replay_paused).is_some_and(|raw| raw != 0)
}

/// What a read takes from the engine besides the game memory; a frame read with other inputs is not shared.
#[derive(Clone, Default, PartialEq)]
struct Inputs {
    match_serial: Option<u32>,
    turn_watch: Option<(u32, u64)>,
    resource_totals: Option<[ResourceTotals; RESOURCE_SLOTS]>,
    lobby_races: Option<LobbyTable>,
    scenario: Option<Scenario>,
    initial_units: Option<InitialUnitsInput>,
    net: Option<NetInput>,
    render: Option<RenderInput>,
}

/// The values of `Net.link`.
pub mod net_link {
    /// No relay carries the game's turns: none is configured, or this game cannot use it.
    pub const ABSENT: u8 = 0;
    pub const CONNECTED: u8 = 1;
    /// A relay is configured and not connected, the first time or again: the game keeps trying, and a match waits.
    pub const CONNECTING: u8 = 2;
    /// The relay refused the running match: it waits and can only be left, whatever the connection.
    pub const LOST: u8 = 3;
}

/// The values of `Net.depth_source`.
pub mod depth_source {
    pub const GAME: u8 = 0;
    pub const RELAY: u8 = 1;
    pub const PROGRAM: u8 = 2;
}

/// What a slot's measurements say, as a relay reported them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetPeer {
    pub late_us: u32,
    pub rtt_us: u32,
    pub state: u8,
}

impl NetPeer {
    pub const UNKNOWN: Self = Self { late_us: u32::MAX, rtt_us: u32::MAX, state: u8::MAX };
}

/// What the in-game DLL measured of the relay that carries the match's turns: the game's own row with the columns the
/// DLL knows (the others unknown), and the slots the relay's last report named with what it said of each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetInput {
    pub own: NetRow,
    pub peers: [NetPeer; LEAVE_PLAYERS],
    /// Bit `n` set: the report named slot `n`.
    pub named: u16,
}

/// How the in-game DLL last saw the game draw its screen: the render size in pixels and the `Viewport.hd` flag, each
/// unknown as its column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderInput {
    pub width: i32,
    pub height: i32,
    pub hd: u8,
}

/// The units the in-game DLL kept from the match's first frame; one copy is one input, whatever it holds.
#[derive(Clone, Debug)]
pub struct InitialUnitsInput(pub Arc<[InitialUnitRow]>);

impl PartialEq for InitialUnitsInput {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What reading the game memory keeps from read to read: the match it follows, the read state and the frame buffers.
#[derive(Default)]
struct Reading {
    state: State,
    frames: Vec<Arc<Frame>>,
    position: Position,
}

/// The match, root and game frame of the last frame read.
#[derive(Default)]
struct Position {
    match_id: u32,
    root: usize,
    game_frame: Option<u32>,
}

impl Position {
    fn left_match(&mut self) {
        self.root = 0;
        self.game_frame = None;
    }
}

struct Order<'a> {
    memory: &'a dyn ProcessMemory,
    layout: &'static Layout,
    module: ProcessModule,
    sources: u64,
    inputs: &'a Inputs,
    verify_tearing: bool,
}

impl Order<'_> {
    fn target(&self, root: usize) -> Target<'_> {
        Target { memory: self.memory, layout: self.layout, module: self.module, root }
    }
}

impl Reading {
    fn left_match(&mut self) {
        self.position.left_match();
        self.state.left_match();
    }

    /// The frame and the BWGame root it was read at.
    fn read(&mut self, order: &Order) -> Result<(Arc<Frame>, usize), Error> {
        let root = match in_game_root(&order.target(0)) {
            Ok(root) => root,
            Err(error) => {
                if error == Error::NotInGame {
                    self.left_match();
                }
                return Err(error);
            }
        };
        let target = order.target(root);
        let Some(mut before) = game_frame(&target) else {
            return Err(unread(&target));
        };
        let replay = target.module_u32(order.layout.scenario.is_replay) == Some(1);
        note_match(&mut self.position, &mut self.state, root, before, replay, order.inputs.match_serial);
        let inputs = order.inputs;
        self.state.turn_watch = inputs.turn_watch;
        self.state.resource_totals = inputs.resource_totals;
        self.state.lobby_races = inputs.lobby_races;
        self.state.scenario = inputs.scenario;
        self.state.initial_units = inputs.initial_units.clone();
        self.state.net = inputs.net;
        self.state.render = inputs.render;

        let index = free_frame(&mut self.frames);
        let frame = Arc::get_mut(&mut self.frames[index]).expect("frame has no other owner");

        let mut torn = false;
        let mut read = 0;
        if order.verify_tearing {
            for attempt in 0..2 {
                frame.reset(order.sources);
                read = read::fill(&target, &mut self.state, order.sources, frame);
                let Some(after) = game_frame(&target) else {
                    return Err(unread(&target));
                };
                frame.game_frame = after;
                torn = before != after;
                if !torn || attempt == 1 {
                    break;
                }
                note_match(&mut self.position, &mut self.state, root, after, replay, order.inputs.match_serial);
                before = after;
            }
        } else {
            frame.reset(order.sources);
            read = read::fill(&target, &mut self.state, order.sources, frame);
            frame.game_frame = before;
        }

        let (local_player, observing) = read::local_player_and_observing(&target);
        let local_player = local_player.unwrap_or(u8::MAX);
        frame.match_id = self.position.match_id;
        frame.sources = read;
        frame.flags =
            if torn { frame_flag::TORN } else { 0 } | if replay { frame_flag::REPLAY } else { 0 } | if observing { frame_flag::OBSERVER } else { 0 };
        frame.local_player = local_player;
        self.position.game_frame = Some(frame.game_frame);
        Ok((Arc::clone(&self.frames[index]), root))
    }
}

/// The most frames a live match can go back and stay the same match: a rollback netcode puts the game back a moment
/// and plays those frames again, while a restart starts over from the first frame.
const MATCH_STEP_BACK_FRAMES: u32 = 24;

/// Whether a match last seen at `last` goes on at `frame`: a replay that goes back is built anew, a live match only
/// when it goes back more than a moment.
pub fn match_goes_on(last: u32, frame: u32, replay: bool) -> bool {
    frame >= last || !replay && last - frame <= MATCH_STEP_BACK_FRAMES
}

/// A new match is another root, a game frame the match does not go on to (see [`match_goes_on`]), or a moved hook
/// match counter (a process reuses one root).
fn note_match(position: &mut Position, state: &mut State, root: usize, game_frame: u32, replay: bool, match_serial: Option<u32>) {
    let stepped_off = position.game_frame.is_some_and(|last| !match_goes_on(last, game_frame, replay));
    let counted = match_serial.is_some_and(|serial| serial != position.match_id);
    if root != position.root || stepped_off || counted {
        position.match_id = match_serial.unwrap_or_else(|| position.match_id.wrapping_add(1));
        position.left_match();
        state.left_match();
        position.root = root;
    }
}

/// The in-process reads of the game thread's passes (see [`begin_pass`]): one reading for all its engines, and what
/// the current pass read.
#[derive(Default)]
struct Passes {
    reading: Reading,
    read: Option<PassRead>,
    wanted: u64,
    wanted_last: u64,
}

struct PassRead {
    frame: Arc<Frame>,
    root: usize,
    asked: u64,
    inputs: Inputs,
}

impl Passes {
    /// Reads what the engines of this pass and the last one subscribe, so an engine that reads first serves the later ones.
    fn acquire(&mut self, order: &Order) -> Result<(Arc<Frame>, usize), Error> {
        self.wanted |= order.sources;
        if let Some(read) = self.read.as_ref().filter(|read| order.sources & !read.asked == 0 && read.inputs == *order.inputs) {
            return Ok((Arc::clone(&read.frame), read.root));
        }
        let asked = self.wanted | self.wanted_last;
        let (frame, root) = self.reading.read(&Order { sources: asked, ..*order })?;
        self.read = Some(PassRead { frame: Arc::clone(&frame), root, asked, inputs: order.inputs.clone() });
        Ok((frame, root))
    }
}

static PASSES: LazyLock<Mutex<Passes>> = LazyLock::new(Mutex::default);

fn passes() -> MutexGuard<'static, Passes> {
    PASSES.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    static PASS_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Starts a pass of the game thread at its frame boundary, which lasts until the returned guard drops. The game does
/// not change during it, so the in-process engines that acquire on this thread share one read of the game memory.
pub fn begin_pass() -> Pass {
    PASS_DEPTH.set(PASS_DEPTH.get() + 1);
    let mut passes = passes();
    passes.read = None;
    passes.wanted_last = std::mem::take(&mut passes.wanted);
    Pass { _thread: PhantomData }
}

/// Makes the next read of this pass read the game again, after something within the pass changed it.
pub fn forget_pass_read() {
    passes().read = None;
}

/// Ends its pass when dropped: the game runs on after it.
pub struct Pass {
    _thread: PhantomData<*const ()>,
}

impl Drop for Pass {
    fn drop(&mut self) {
        PASS_DEPTH.set(PASS_DEPTH.get() - 1);
        passes().read = None;
    }
}

pub struct Engine {
    memory: Box<dyn ProcessMemory + Send>,
    layout: &'static Layout,
    module: ProcessModule,
    sources: u64,
    sequence: u64,
    inputs: Inputs,
    /// The last frame this engine acquired.
    position: Position,
    reading: Reading,
    /// The game thread reads at its frame boundary, where the frame does not advance under a read and its passes share reads.
    in_process: bool,
    published: Option<publish::Reader>,
    replay_edge: Option<ReplayEdge>,
    /// An engine that reads the game itself: the last frame it read of the running match, and of the match that ended last.
    running: Option<Arc<Frame>>,
    ended: Option<Arc<Frame>>,
}

/// Where the records of the frames a playing replay has reached end in its stream, which the game loads whole.
struct ReplayEdge {
    buffer: usize,
    used: usize,
    frame: u32,
    offset: usize,
}

impl Engine {
    #[cfg(windows)]
    pub fn open(pid: u32) -> Result<Self, Error> {
        let memory = bwrapi_memory::WindowsProcessAttachment::attach_by_pid(bwrapi_memory::ProcessId(pid))?;
        Self::with_memory(Box::new(memory))
    }

    pub fn in_process() -> Result<Self, Error> {
        Self::in_process_with(Box::new(bwrapi_memory::InProcessMemory::attach()?))
    }

    pub(crate) fn in_process_with(memory: Box<dyn ProcessMemory + Send>) -> Result<Self, Error> {
        let mut engine = Self::with_memory(memory)?;
        engine.in_process = true;
        Ok(engine)
    }

    pub fn with_memory(memory: Box<dyn ProcessMemory + Send>) -> Result<Self, Error> {
        let module = memory.main_module();
        let layout = detect_layout(&*memory)?;
        Ok(Self {
            layout,
            module,
            memory,
            sources: 0,
            sequence: 0,
            inputs: Inputs::default(),
            position: Position::default(),
            reading: Reading::default(),
            in_process: false,
            published: None,
            replay_edge: None,
            running: None,
            ended: None,
        })
    }

    /// Counts the frames this engine acquired.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn sources(&self) -> u64 {
        self.sources
    }

    pub fn read_published(&mut self, publication: Box<dyn Publication>) {
        let mut reader = publish::Reader::new(publication);
        reader.subscribe(self.sources);
        self.published = Some(reader);
        self.running = None;
    }

    pub fn reads_published(&self) -> bool {
        self.published.is_some()
    }

    pub fn layout(&self) -> &'static Layout {
        self.layout
    }

    pub fn is_alive(&self) -> bool {
        self.memory.is_alive().unwrap_or(false)
    }

    pub fn stage(&self) -> Result<crate::stage::Stage, MemoryError> {
        crate::stage::read(self.memory.as_ref(), self.layout)
    }

    /// Entries: `u32` game frame, `u8` storm slot, `u8` length, command bytes (id first); only whole game frames, as many as fit.
    /// Returns bytes written and the next offset, or `None` when `from` is past the end of the stream (a new match started over).
    pub fn replay_commands(&mut self, from: usize, out: &mut [u8]) -> Result<Option<(usize, usize)>, Error> {
        let mut target = Target { memory: self.memory.as_ref(), layout: self.layout, module: self.module, root: 0 };
        target.root = in_game_root(&target)?;
        let frame = game_frame(&target).ok_or_else(|| unread(&target))?;
        let view = recorder::view(target.memory, target.layout).ok_or_else(|| unread(&target))?;
        let closed = if view.recording {
            view.closed(frame)
        } else {
            let known = self.replay_edge.as_ref().filter(|edge| edge.buffer == view.buffer && edge.used == view.used && edge.frame <= frame);
            let end = recorder::for_records(
                target.memory,
                &view,
                frame,
                known.map_or(0, |edge| edge.offset),
                &mut self.reading.state.replay_window,
                |_| true,
            )
            .map_err(|_| unread(&target))?;
            self.replay_edge = Some(ReplayEdge { buffer: view.buffer, used: view.used, frame, offset: end });
            end
        };
        if from > closed {
            return Ok(None);
        }
        let (mut written, mut at, mut record_frame, mut refused) = (0, from, None, false);
        let mut whole = (0, from);
        let next = recorder::for_records(target.memory, &view, frame, from, &mut self.reading.state.replay_window, |record| {
            let size: usize = record.commands().map(|(_, command)| 6 + command.len()).sum();
            if record_frame != Some(record.frame) {
                (whole, record_frame) = ((written, at), Some(record.frame));
            }
            if written + size > out.len() {
                refused = true;
                return false;
            }
            at += record.bytes();
            for (slot, command) in record.commands() {
                out[written..written + 4].copy_from_slice(&record.frame.to_le_bytes());
                out[written + 4] = slot;
                out[written + 5] = command.len() as u8;
                out[written + 6..written + 6 + command.len()].copy_from_slice(command);
                written += 6 + command.len();
            }
            true
        });
        let next = next.map_err(|_| unread(&target))?;
        // A frame's records that do not all fit wait for the next call; a first frame that never fits is handed out in parts instead of stalling the reader.
        Ok(Some(if refused && whole.1 > from { whole } else { (written, next) }))
    }

    pub fn menu(&self) -> crate::menu::Menu<'_, dyn ProcessMemory> {
        crate::menu::Menu::new(self.memory.as_ref(), self.layout)
    }

    /// The faces of game font `font` (0 to 3) as the game holds them now; `None` when it is not loaded or cannot be
    /// read.
    pub fn game_faces(&self, font: usize) -> Result<Vec<crate::game_font::GameFace>, Error> {
        Ok(crate::game_font::faces(self.memory.as_ref(), self.layout, font)?)
    }

    /// The slots of the network lobby whose screen stands, read now.
    pub fn lobby_rows(&self) -> Option<Vec<(u8, u8)>> {
        crate::lobby::open_rows(self.memory.as_ref(), self.layout)
    }

    pub fn lobby_local_slot(&self) -> Option<usize> {
        crate::lobby::open_local_slot(self.memory.as_ref(), self.layout)
    }

    /// Makes the next frame read the match tables of `sources` again, after the game's data behind them was written.
    pub fn reread(&mut self, sources: u64) {
        self.reading.state.shared_have &= !sources;
        if self.in_process {
            let mut passes = passes();
            passes.reading.state.shared_have &= !sources;
            passes.read = None;
        }
    }

    /// With the frame hook's match counter, `match_id` is that counter, so readers and the game thread that executes their commands agree.
    pub fn set_match_serial(&mut self, serial: Option<u32>) {
        self.inputs.match_serial = serial;
    }

    pub fn subscribe(&mut self, sources: u64) {
        let changed = sources != self.sources;
        self.sources = sources;
        if let (true, Some(reader)) = (changed, &mut self.published) {
            reader.subscribe(sources);
        }
    }

    /// The next `acquire` publishes this QPC as the game table's send time while the count still matches.
    pub fn set_turn_watch(&mut self, watch: Option<(u32, u64)>) {
        self.inputs.turn_watch = watch;
    }

    pub fn set_resource_totals(&mut self, totals: Option<[ResourceTotals; RESOURCE_SLOTS]>) {
        self.inputs.resource_totals = totals;
    }

    /// Used for computers, whose race the game keeps no record of.
    pub fn set_lobby_races(&mut self, races: Option<LobbyTable>) {
        self.inputs.lobby_races = races;
    }

    pub fn set_scenario(&mut self, scenario: Option<Scenario>) {
        self.inputs.scenario = scenario;
    }

    pub fn set_initial_units(&mut self, units: Option<InitialUnitsInput>) {
        self.inputs.initial_units = units;
    }

    pub fn set_net(&mut self, net: Option<NetInput>) {
        self.inputs.net = net;
    }

    pub fn set_render(&mut self, render: Option<RenderInput>) {
        self.inputs.render = render;
    }

    /// Polls the frame counter of a game in another process; the game thread calls `acquire` at its frame boundary instead.
    pub fn step(&mut self, timeout: Duration) -> Result<(), Error> {
        let deadline = Instant::now() + timeout;
        if self.published.is_some() {
            return self.step_published(deadline);
        }
        loop {
            let mut target = Target { memory: self.memory.as_ref(), layout: self.layout, module: self.module, root: 0 };
            match in_game_root(&target) {
                Ok(root) => {
                    target.root = root;
                    if root != self.position.root || game_frame(&target).is_some_and(|frame| Some(frame) != self.position.game_frame) {
                        return Ok(());
                    }
                }
                Err(Error::Unread) => {}
                Err(error) => return Err(error),
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            std::thread::sleep(Duration::from_micros(250));
        }
    }

    /// The basis of the commands submitted now: the last acquired frame. `None` before an acquire, after an acquire found
    /// no match, and when the frame hook's match count did not name the frame's match, so the game thread could not tell it.
    pub fn command_basis(&self) -> Option<CommandBasis> {
        let game_frame = self.position.game_frame?;
        (self.published.is_some() || self.inputs.match_serial.is_some()).then_some(CommandBasis { match_id: self.position.match_id, game_frame })
    }

    /// The frame may carry more sources than this engine subscribes: in a pass it is the one the pass read for all its engines.
    pub fn acquire(&mut self) -> Result<Arc<Frame>, Error> {
        if self.published.is_some() {
            return self.acquire_published();
        }
        let in_pass = self.in_process && PASS_DEPTH.get() > 0;
        let order = Order {
            memory: self.memory.as_ref(),
            layout: self.layout,
            module: self.module,
            sources: self.sources,
            inputs: &self.inputs,
            verify_tearing: !in_pass,
        };
        let read = if in_pass { passes().acquire(&order) } else { self.reading.read(&order) };
        let (frame, root) = match read {
            Ok(read) => read,
            Err(error) => {
                if error == Error::NotInGame {
                    self.position.left_match();
                    if let Some(running) = self.running.take() {
                        self.ended = Some(running);
                    }
                }
                return Err(error);
            }
        };
        self.sequence += 1;
        self.position = Position { match_id: frame.match_id, root, game_frame: Some(frame.game_frame) };
        if self.published.is_none() {
            if self.running.as_ref().is_some_and(|running| running.match_id != frame.match_id) {
                self.ended = self.running.take();
            }
            self.running = Some(Arc::clone(&frame));
        }
        Ok(frame)
    }

    /// An engine that reads the game itself holds a frame of a match that may have ended since: a read tells.
    pub fn holds_running_match(&self) -> bool {
        self.running.is_some()
    }

    /// After a subscription change, waits up to [`publish::COVER_TIMEOUT`] for the game to publish the new sources.
    fn acquire_published(&mut self) -> Result<Arc<Frame>, Error> {
        // A game that exited leaves its last publication readable: only `acquire_last` hands it out.
        if !alive(self.memory.as_ref()) {
            return Err(Error::Gone);
        }
        let index = free_frame(&mut self.reading.frames);
        let deadline = Instant::now() + publish::COVER_TIMEOUT;
        let mut retries = 0u32;
        let (header, carried) = loop {
            let reader = self.published.as_mut().expect("published engine");
            let frame = Arc::get_mut(&mut self.reading.frames[index]).expect("frame has no other owner");
            let now = Instant::now();
            match reader.read(self.sources, frame, now >= deadline) {
                Ok((header, carried)) => break (header, carried),
                Err(Missing::NotInGame) => {
                    self.position.left_match();
                    // The last publication of a closed game stays readable.
                    return Err(if alive(self.memory.as_ref()) { Error::NotInGame } else { Error::Gone });
                }
                Err(Missing::Nothing | Missing::Uncovered) => {
                    if now >= deadline {
                        return Err(if alive(self.memory.as_ref()) { Error::Timeout } else { Error::Gone });
                    }
                    reader.wait((deadline - now).min(WAIT_SLICE));
                    if !alive(self.memory.as_ref()) {
                        return Err(Error::Gone);
                    }
                }
                Err(Missing::Retry) => {
                    // A writer that stays mid-write is a game that died there.
                    retries += 1;
                    if retries & 63 == 0 && !alive(self.memory.as_ref()) {
                        return Err(Error::Gone);
                    }
                    if now >= deadline {
                        return Err(Error::Timeout);
                    }
                    std::thread::yield_now();
                }
            }
        };
        let frame = Arc::get_mut(&mut self.reading.frames[index]).expect("frame has no other owner");
        self.sequence += 1;
        frame.set_header(&header);
        frame.sources = carried;
        self.position.match_id = header.match_id;
        self.position.game_frame = Some(header.game_frame);
        Ok(Arc::clone(&self.reading.frames[index]))
    }

    /// The last frame of the match that ended last: the one the game published, with the frame tables of the subscribed
    /// sources it carried, or for an engine that reads the game itself the last one it read before a read found no match
    /// or another match. `NotInGame` before a match ended.
    pub fn acquire_last(&mut self) -> Result<Arc<Frame>, Error> {
        if self.published.is_none() {
            return match &self.ended {
                Some(ended) => {
                    self.sequence += 1;
                    Ok(Arc::clone(ended))
                }
                None => Err(if alive(self.memory.as_ref()) { Error::NotInGame } else { Error::Gone }),
            };
        }
        let index = free_frame(&mut self.reading.frames);
        let deadline = Instant::now() + publish::COVER_TIMEOUT;
        let header = loop {
            let reader = self.published.as_mut().ok_or(Error::NotInGame)?;
            let frame = Arc::get_mut(&mut self.reading.frames[index]).expect("frame has no other owner");
            match reader.read_last(self.sources, frame) {
                Ok((header, carried)) => {
                    frame.sources = carried;
                    break header;
                }
                Err(Missing::NotInGame | Missing::Nothing | Missing::Uncovered) => {
                    return Err(if alive(self.memory.as_ref()) { Error::NotInGame } else { Error::Gone });
                }
                Err(Missing::Retry) if Instant::now() >= deadline => return Err(Error::Timeout),
                Err(Missing::Retry) => std::thread::yield_now(),
            }
        };
        let frame = Arc::get_mut(&mut self.reading.frames[index]).expect("frame has no other owner");
        self.sequence += 1;
        frame.set_header(&header);
        Ok(Arc::clone(&self.reading.frames[index]))
    }

    fn step_published(&mut self, deadline: Instant) -> Result<(), Error> {
        let mut retries = 0u32;
        loop {
            let reader = self.published.as_mut().expect("published engine");
            match reader.peek() {
                Err(Missing::NotInGame) => return Err(if alive(self.memory.as_ref()) { Error::NotInGame } else { Error::Gone }),
                Ok((header, _)) if header.match_id != self.position.match_id || Some(header.game_frame) != self.position.game_frame => return Ok(()),
                Err(Missing::Retry) => {
                    // A slot that stays mid-write is a game that died there.
                    retries += 1;
                    if retries & 63 == 0 {
                        if !alive(self.memory.as_ref()) {
                            return Err(Error::Gone);
                        }
                        if Instant::now() >= deadline {
                            return Err(Error::Timeout);
                        }
                    }
                    std::thread::yield_now();
                    continue;
                }
                _ => {}
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(if alive(self.memory.as_ref()) { Error::Timeout } else { Error::Gone });
            }
            reader.wait((deadline - now).min(WAIT_SLICE));
            if !alive(self.memory.as_ref()) {
                return Err(Error::Gone);
            }
        }
    }
}

/// A frame of the DAT tables of `sources` (the others are left out) as the game's data files hold them, which `files`
/// reads by name: the values before the game's match start sets any, and before any `SET_DAT`. No game is read.
pub fn read_dat_files(sources: u64, files: &dyn Fn(&str) -> Option<Vec<u8>>) -> Arc<Frame> {
    let mut shared = MatchTables::default();
    let read = crate::read::rules::read_files(sources & crate::read::rules::DAT_TABLES, &mut shared, files);
    Arc::new(Frame { sources: read, local_player: u8::MAX, shared, ..Frame::default() })
}

fn free_frame(frames: &mut Vec<Arc<Frame>>) -> usize {
    match frames.iter_mut().position(|frame| Arc::get_mut(frame).is_some()) {
        Some(index) => index,
        None => {
            frames.push(Arc::default());
            frames.len() - 1
        }
    }
}

fn alive(memory: &dyn ProcessMemory) -> bool {
    memory.is_alive().unwrap_or(false)
}

/// Longest single wait on the publish signal, so a game that exits is seen within it.
const WAIT_SLICE: Duration = Duration::from_millis(50);

fn in_game_root(target: &Target) -> Result<usize, Error> {
    match target.layout.in_match(|rva| target.module_u32(rva), |rva| target.module_u8(rva)) {
        Some(false) => Err(Error::NotInGame),
        Some(true) => target.layout.root(|rva, buffer| target.read_module(rva, buffer).is_ok()).ok_or_else(|| unread(target)),
        None => Err(unread(target)),
    }
}

fn unread(target: &Target) -> Error {
    if alive(target.memory) {
        Error::Unread
    } else {
        Error::Gone
    }
}

pub(crate) fn game_frame(target: &Target) -> Option<u32> {
    target.u32_at(target.layout.frame_address(target.root)?)
}
