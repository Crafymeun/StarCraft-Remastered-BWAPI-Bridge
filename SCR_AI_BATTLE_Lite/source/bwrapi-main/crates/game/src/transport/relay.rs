//! A relay transport that stands in for Storm; the frames and the `[relay]` settings are in
//! `docs/BWAPI-INI.md`. Turn `n` of the match is the `n`-th local turn sent to the relay and step `n` every
//! slot's turn `n`, the `n`-th step the game takes from the relay, so the numbers hold whatever depth and turn rate each
//! game runs at. A link thread connects, reads the relay and, when the connection drops or brings nothing for the
//! silence limit, connects again, for as long as the game runs; a match the relay was told of asks for the steps after
//! the last one run (`REJOIN`), and one it was not told of joins (`HELLO`). Each connection has a writer thread that
//! sends the frames the game and the link queue, in the order queued, so no thread waits for the relay to read.

use std::collections::{BTreeMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU16, AtomicU32, AtomicU64, AtomicU8};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bwrapi_engine::tables::NetRow;
use bwrapi_engine::{depth_source, net_link as link, NetInput, NetPeer};
use bwrapi_layout::packet::SYNC_RECORDS;
use bwrapi_layout::LEAVE_PLAYERS as SLOTS;

use crate::leaves::{DROPPED, LEFT};
use crate::lock;
use crate::tcp::connect;

const HELLO: u8 = b'H';
const REJOIN: u8 = b'R';
const TURN: u8 = b'T';
const LEAVE: u8 = b'L';
const ACCEPTED: u8 = b'A';
const STEP: u8 = b'S';
const DEPART: u8 = b'D';
const REFUSED: u8 = b'E';
const ALIVE: u8 = b'K';
const DEPTH: u8 = b'B';
const PING: u8 = b'P';
const ECHO: u8 = b'Q';
const PEERS: u8 = b'N';
const REPORT: u8 = b'M';
/// The `DEPTH` slot that names every slot.
const EVERY_SLOT: u8 = 0xFF;
/// The relay protocol version, which every `ALIVE` names.
const PROTOCOL: u8 = 1;
/// How often a `PING` goes out, at the `ALIVE` that comes after this long.
const PING_EVERY: Duration = Duration::from_secs(1);
/// The `last_ping` of a connection that sent none.
const NEVER: u64 = u64::MAX;
/// The bytes of one slot in `PEERS`: `[slot u8, late_us u32, rtt_us u32, state u8]`.
const PEER_BYTES: usize = 10;
/// A measured microsecond count that tells no more than "that long or longer"; `u32::MAX` is the unknown.
const LONGEST_US: u32 = u32::MAX - 1;

/// The `last` of a rejoin that ran no step of the match yet.
const NO_STEP: u32 = u32::MAX;
/// The longest `STEP` frame: every player's turn at the longest a `u16` length tells.
const MAX_FRAME: usize = 6 + SLOTS * (3 + u16::MAX as usize);
/// How long the relay gets to take a connection, and to take what a writer hands it before the writer closes the
/// connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const TRY_EVERY: Duration = Duration::from_millis(500);
const REJOIN_ANSWER: Duration = Duration::from_secs(1);
/// How often the end of the match is looked for, to tell the relay.
const WATCH_EVERY: Duration = Duration::from_millis(100);
/// Local turns kept to send again after a rejoin: past the last step run are those in flight, the depth and the few
/// that a long list of commands sends ahead of it.
const KEPT_TURNS: usize = 32;
/// Steps and depths the relay may have given past the step run: it steps only turns this game sent, and no more of
/// those are in flight than the game keeps.
const KEPT_STEPS: usize = KEPT_TURNS;

#[derive(Debug, PartialEq, Eq)]
enum Incoming {
    Step(u32, Vec<(u8, Vec<u8>)>),
    Departure {
        slot: u8,
        reason: u8,
        apply: u32,
    },
    Accepted,
    Refused(u8),
    Alive(Option<u8>),
    Depth {
        slot: u8,
        from: u32,
        depth: u8,
    },
    /// The `t_us` of the `PING` the relay answers.
    Echo(u64),
    /// What the relay says of each slot: `(slot, late_us, rtt_us, state)`.
    Peers(Vec<(u8, u32, u32, u8)>),
}

/// `STEP` is `[turn u32, count u8, (player u8, len u16, bytes)*]`, `DEPART` `[slot u8, reason u8, apply u32]`,
/// `REFUSED` `[code u8]`, `ALIVE` `[version u8]` (`None` without it), `DEPTH` `[slot u8, from u32, depth u8]`, `ECHO`
/// `[id u32, t_us u64]`, `PEERS` `[count u8, (slot u8, late_us u32, rtt_us u32, state u8)*]`. A frame of another
/// kind or shorter than its fields is no frame the game takes.
fn parse(payload: &[u8]) -> Option<Incoming> {
    let (&kind, body) = payload.split_first()?;
    let u32_at = |at: usize| Some(u32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?));
    match kind {
        STEP => {
            let turn = u32_at(0)?;
            let count = *body.get(4)?;
            let mut at = 5;
            let mut turns = Vec::with_capacity(usize::from(count));
            for _ in 0..count {
                let player = *body.get(at)?;
                let len = usize::from(u16::from_le_bytes(body.get(at + 1..at + 3)?.try_into().ok()?));
                turns.push((player, body.get(at + 3..at + 3 + len)?.to_vec()));
                at += 3 + len;
            }
            Some(Incoming::Step(turn, turns))
        }
        DEPART => {
            let reason = if *body.get(1)? == LEFT { LEFT } else { DROPPED };
            Some(Incoming::Departure { slot: *body.first()?, reason, apply: u32_at(2)? })
        }
        ACCEPTED => Some(Incoming::Accepted),
        REFUSED => Some(Incoming::Refused(*body.first()?)),
        ALIVE => Some(Incoming::Alive(body.first().copied())),
        DEPTH => Some(Incoming::Depth { slot: *body.first()?, from: u32_at(1)?, depth: *body.get(5)? }),
        ECHO => Some(Incoming::Echo(u64::from_le_bytes(body.get(4..12)?.try_into().ok()?))),
        PEERS => {
            let count = usize::from(*body.first()?);
            let peers = body.get(1..1 + count * PEER_BYTES)?;
            let u32_in = |peer: &[u8], at: usize| u32::from_le_bytes(peer[at..at + 4].try_into().expect("4 bytes"));
            Some(Incoming::Peers(peers.chunks_exact(PEER_BYTES).map(|peer| (peer[0], u32_in(peer, 1), u32_in(peer, 5), peer[9])).collect()))
        }
        _ => None,
    }
}

/// Appends the length-prefixed frame of `parts` to `into`.
fn frame(into: &mut Vec<u8>, parts: &[&[u8]]) {
    let len: usize = parts.iter().map(|part| part.len()).sum();
    into.extend_from_slice(&(len as u32).to_le_bytes());
    for part in parts {
        into.extend_from_slice(part);
    }
}

/// Appends the `TURN` frame of the local turn to `into`; false for a turn longer than its `u16` length tells.
fn turn_frame(into: &mut Vec<u8>, turn: u32, slot: u8, bytes: &[u8]) -> bool {
    let Ok(len) = u16::try_from(bytes.len()) else {
        return false;
    };
    frame(into, &[&[TURN], &turn.to_le_bytes(), &[slot], &len.to_le_bytes(), bytes]);
    true
}

/// The local turns last sent, oldest first.
struct Sent {
    turns: [(u32, Vec<u8>); KEPT_TURNS],
    count: usize,
}

impl Sent {
    const fn new() -> Self {
        Self { turns: [const { (0, Vec::new()) }; KEPT_TURNS], count: 0 }
    }

    /// Keeps the turn; the turn number it puts out of the kept ones, if any.
    fn push(&mut self, turn: u32, bytes: &[u8]) -> Option<u32> {
        let entry = &mut self.turns[self.count % KEPT_TURNS];
        let dropped = (self.count >= KEPT_TURNS).then_some(entry.0);
        entry.0 = turn;
        entry.1.clear();
        entry.1.extend_from_slice(bytes);
        self.count += 1;
        dropped
    }

    fn iter(&self) -> impl Iterator<Item = &(u32, Vec<u8>)> {
        let kept = self.count.min(KEPT_TURNS);
        (self.count - kept..self.count).map(move |index| &self.turns[index % KEPT_TURNS])
    }

    fn get(&self, turn: u32) -> Option<&[u8]> {
        self.iter().find(|(kept, _)| *kept == turn).map(|(_, bytes)| bytes.as_slice())
    }

    fn last(&self) -> Option<u32> {
        self.count.checked_sub(1).map(|index| self.turns[index % KEPT_TURNS].0)
    }
}

struct Outbox {
    /// The connection whose writer sends `pending`, while the link is connected.
    connection: Option<Arc<TcpStream>>,
    /// The frames queued for the connection that its writer has not taken yet, in the order they go out.
    pending: Vec<u8>,
    /// `pending` holds a `LEAVE` that tells the relay the end of the match.
    leave_pending: bool,
    /// Counts each match begun and ended, so a `LEAVE` written clears `end_untold` only when no match began or ended
    /// since it was taken.
    changes: u32,
    sent: Sent,
}

impl Outbox {
    fn is_connection(&self, connection: &Arc<TcpStream>) -> bool {
        self.connection.as_ref().is_some_and(|current| Arc::ptr_eq(current, connection))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Departure {
    reason: u8,
    apply: u32,
}

/// A step as the relay delivered it, and when: microseconds on the relay link's own clock.
struct Delivered {
    turns: Vec<(u8, Vec<u8>)>,
    at: u64,
}

/// The slots of the match, from the lowest.
fn members(slots: u16) -> impl Iterator<Item = usize> {
    (0..SLOTS).filter(move |slot| slots >> slot & 1 != 0)
}

/// The slots of a set as the log names them: `0, 1, 8`.
fn listed(slots: u16) -> String {
    members(slots).map(|slot| slot.to_string()).collect::<Vec<_>>().join(", ")
}

/// What the relay delivered for the current match and the departures applied so far.
struct Match {
    steps: BTreeMap<u32, Delivered>,
    departures: [Option<Departure>; SLOTS],
    left: [bool; SLOTS],
    /// The relay is out of the match: the local turns alone are played.
    local_only: bool,
    /// The relay's depths not yet in force, in the order it sent them, each with the step after which it holds.
    directives: VecDeque<(u32, u8)>,
    /// The relay's depth in force, 0 for none.
    directed: u8,
    /// When the game first asked for the step it takes next, until it has taken it.
    asked: Option<u64>,
    /// The game found that step missing when it asked.
    stalled: bool,
}

impl Match {
    const fn new() -> Self {
        Self {
            steps: BTreeMap::new(),
            departures: [None; SLOTS],
            left: [false; SLOTS],
            local_only: false,
            directives: VecDeque::new(),
            directed: 0,
            asked: None,
            stalled: false,
        }
    }

    /// The relay's depth in force once the steps up to `last_run` ran: every directive due by then holds in turn, so
    /// one the relay sends again after a rejoin ends where it ended the first time.
    fn directed(&mut self, last_run: u32) -> u8 {
        while let Some(&(_, depth)) = self.directives.front().filter(|(from, _)| last_run != NO_STEP && *from <= last_run) {
            self.directed = depth;
            self.directives.pop_front();
        }
        self.directed
    }

    /// False when the relay has given more steps past the one run than it can have turns for.
    fn step(&mut self, turn: u32, turns: Vec<(u8, Vec<u8>)>, last_run: u32, at: u64) -> bool {
        if last_run != NO_STEP && turn <= last_run {
            return true;
        }
        self.steps.insert(turn, Delivered { turns, at });
        self.steps.len() <= KEPT_STEPS
    }

    /// A directive the relay sends again after a rejoin names the same step, so the first one stands; whether this one
    /// is new.
    fn depart(&mut self, slot: u8, reason: u8, apply: u32) -> bool {
        let slot = usize::from(slot);
        match self.departures.get_mut(slot) {
            Some(entry @ None) if !self.left[slot] => {
                *entry = Some(Departure { reason, apply });
                true
            }
            _ => false,
        }
    }

    /// Whether `step` can run, and the departures it applies (the relay's reason per slot, 0 for none). The step runs
    /// once the relay's turns for it hold every slot of `slots` not out of the match by then, the local one included; a
    /// step the relay cannot give runs on the local turns alone when `give_up`, with every other slot out from it.
    fn take(&mut self, step: u32, local: u8, slots: u16, give_up: bool) -> Option<[u8; SLOTS]> {
        let local = usize::from(local);
        let mut due = [0u8; SLOTS];
        for (slot, departure) in self.departures.iter().enumerate() {
            if let Some(departure) = departure.filter(|departure| departure.apply <= step && slot != local && !self.left[slot]) {
                due[slot] = departure.reason;
            }
        }
        let out = |slot: usize, due: &[u8; SLOTS]| self.left[slot] || due[slot] != 0;
        let ready = self.local_only
            || self.steps.get(&step).is_some_and(|delivered| {
                members(slots).all(|slot| out(slot, &due) || delivered.turns.iter().any(|(player, _)| usize::from(*player) == slot))
            });
        if !ready {
            if !give_up {
                return None;
            }
            for slot in members(slots).filter(|&slot| slot != local) {
                if !out(slot, &due) {
                    due[slot] = LEFT;
                }
            }
            self.local_only = true;
        }
        for ((departure, left), due) in self.departures.iter_mut().zip(&mut self.left).zip(due) {
            if departure.is_some_and(|departure| departure.apply <= step) {
                *departure = None;
            }
            *left |= due != 0;
        }
        while self.steps.first_key_value().is_some_and(|(&kept, _)| kept < step) {
            self.steps.pop_first();
        }
        Some(due)
    }
}

/// Reads length-prefixed frames off one connection.
struct Frames {
    stream: TcpStream,
    buffer: Vec<u8>,
}

impl Frames {
    fn new(stream: TcpStream) -> std::io::Result<Self> {
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
        Ok(Self { stream, buffer: Vec::new() })
    }

    /// The next frame; `None` when a read timeout set on the stream passed first. A length past any frame the relay
    /// sends ends the connection instead of taking the game's memory.
    fn next(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        loop {
            if let Some(len) = self.buffer.get(..4).map(|len| u32::from_le_bytes(len.try_into().expect("4 bytes")) as usize) {
                if len > MAX_FRAME {
                    return Err(ErrorKind::InvalidData.into());
                }
                if self.buffer.len() >= 4 + len {
                    let payload = self.buffer[4..4 + len].to_vec();
                    self.buffer.drain(..4 + len);
                    return Ok(Some(payload));
                }
            }
            let mut chunk = [0u8; 4096];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(read) => self.buffer.extend_from_slice(&chunk[..read]),
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

enum Failure {
    Refused(u8),
    /// The protocol version the relay's `ALIVE` names, if any, which is not this game's.
    Version(Option<u8>),
    /// What the relay sent that no relay of the protocol sends.
    Broken(String),
}

/// The error a link whose relay sent nothing for its silence limit ends with.
fn silent(limit: Duration) -> std::io::Error {
    std::io::Error::new(ErrorKind::TimedOut, format!("the relay sent nothing for {} seconds", limit.as_secs()))
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Refused(1) => f.write_str("the relay refused the connection: this player left the match"),
            Failure::Refused(2) => f.write_str("the relay refused the connection: it holds no session of these slots"),
            Failure::Refused(3) => f.write_str("the relay refused the connection: it no longer keeps the steps this game missed"),
            Failure::Refused(code) => write!(f, "the relay refused the connection (code {code})"),
            Failure::Version(Some(version)) => {
                write!(f, "the relay speaks relay protocol version {version} and this game version {PROTOCOL}, so it cannot use the relay")
            }
            Failure::Version(None) => write!(f, "the relay names no relay protocol version; this game speaks version {PROTOCOL} and cannot use it"),
            Failure::Broken(what) => write!(f, "the relay broke the relay protocol: {what}"),
        }
    }
}

enum Attempt {
    Joined(Frames),
    Refused(u8),
    Failed(String),
}

/// What the game counts of the link and the steps: atomics the link thread and the game thread write and the frame's
/// publication reads without a lock.
struct Measure {
    /// The round trip of the last `PING`, `u32::MAX` while there is none.
    rtt_us: AtomicU32,
    reconnects: AtomicU32,
    stalls: AtomicU32,
    stall_us: AtomicU64,
    last_stall_us: AtomicU32,
    /// The slack of the last step taken, `i32::MIN` while there is none.
    slack_us: AtomicI32,
    /// The least slack of the match, `i32::MAX` while there is none.
    slack_min_us: AtomicI32,
    /// Bit `n` set: the last `PEERS` named slot `n`, whose `late_us << 32 | rtt_us` is `peers[n]` and state `states[n]`.
    named: AtomicU16,
    peers: [AtomicU64; SLOTS],
    states: [AtomicU8; SLOTS],
}

impl Measure {
    const fn new() -> Self {
        Self {
            rtt_us: AtomicU32::new(u32::MAX),
            reconnects: AtomicU32::new(0),
            stalls: AtomicU32::new(0),
            stall_us: AtomicU64::new(0),
            last_stall_us: AtomicU32::new(0),
            slack_us: AtomicI32::new(i32::MIN),
            slack_min_us: AtomicI32::new(i32::MAX),
            named: AtomicU16::new(0),
            peers: [const { AtomicU64::new(0) }; SLOTS],
            states: [const { AtomicU8::new(0) }; SLOTS],
        }
    }

    /// A new match counts from nothing; the round trip belongs to the connection and stays.
    fn match_began(&self) {
        self.stalls.store(0, Relaxed);
        self.stall_us.store(0, Relaxed);
        self.last_stall_us.store(0, Relaxed);
        self.slack_us.store(i32::MIN, Relaxed);
        self.slack_min_us.store(i32::MAX, Relaxed);
        self.named.store(0, Release);
    }

    /// The game asked for a step the relay had not given. The match's first step waits for every player to join, which
    /// no depth shortens, so it is not counted.
    fn stall_began(&self, step: u32) {
        if step != 0 {
            self.stalls.fetch_add(1, Relaxed);
        }
    }

    /// The game took a step it first asked for at `asked`, that was whole at the game at `arrived`; `now` is the
    /// time it took it.
    fn step_taken(&self, step: u32, asked: u64, now: u64, arrived: Option<u64>, stalled: bool) {
        if step == 0 {
            return;
        }
        if stalled {
            let waited = now.saturating_sub(asked);
            self.stall_us.fetch_add(waited, Relaxed);
            self.last_stall_us.store(u32::try_from(waited).unwrap_or(LONGEST_US), Relaxed);
        }
        if let Some(arrived) = arrived {
            let slack = (asked as i64 - arrived as i64).clamp(i64::from(i32::MIN) + 1, i64::from(i32::MAX) - 1) as i32;
            self.slack_us.store(slack, Relaxed);
            self.slack_min_us.fetch_min(slack, Relaxed);
        }
    }

    fn round_trip(&self, micros: u64) -> u32 {
        let rtt = u32::try_from(micros).map_or(LONGEST_US, |micros| micros.min(LONGEST_US));
        self.rtt_us.store(rtt, Relaxed);
        rtt
    }

    fn peers_told(&self, told: &[(u8, u32, u32, u8)]) {
        let mut named = 0u16;
        for &(slot, late_us, rtt_us, state) in told {
            if let (Some(peer), Some(kept)) = (self.peers.get(usize::from(slot)), self.states.get(usize::from(slot))) {
                peer.store(u64::from(late_us) << 32 | u64::from(rtt_us), Relaxed);
                kept.store(state, Relaxed);
                named |= 1 << slot;
            }
        }
        self.named.store(named, Release);
    }

    fn peers(&self) -> ([NetPeer; SLOTS], u16) {
        let named = self.named.load(Acquire);
        let peers = std::array::from_fn(|slot| {
            let both = self.peers[slot].load(Relaxed);
            NetPeer { late_us: (both >> 32) as u32, rtt_us: both as u32, state: self.states[slot].load(Relaxed) }
        });
        (peers, named)
    }
}

struct Relay {
    address: String,
    /// The slot the game gives the local player and the slots of the match, both set at the start of each match.
    slot: AtomicU8,
    slots: AtomicU16,
    /// How long a connection may bring nothing before it counts as ended; the relay sends `ALIVE` well within it.
    silence: Duration,
    log: fn(&str),
    link: AtomicU8,
    game: Mutex<Match>,
    out: Mutex<Outbox>,
    /// Wakes the writer of the connection when a frame is queued or the connection changes.
    wake: Condvar,
    /// Counts the matches begun, so a rejoin knows whether the match it lost the connection in still runs.
    matches: AtomicU32,
    /// Odd from the game thread's first call in a match, carried or not, until the game thread or the watcher finds it
    /// ended. Each change adds one, so an end applies only to the match it was found for.
    begun: AtomicU32,
    /// The last frame the game thread found the running match at.
    frame: AtomicU32,
    /// The relay refused the running match or broke the protocol in it: the relay does not carry it any more.
    dropped: AtomicBool,
    /// The game asked for the next step and the relay has not given it.
    waiting: AtomicBool,
    /// The match count when the link last heard from the relay: the relay knows the matches up to it. A match begun
    /// after that sent its `HELLO` to a connection that may never have carried it, so a rejoin says it again.
    heard: AtomicU32,
    /// A match runs that has not told the relay of its end yet.
    running: AtomicBool,
    /// A match ended and no `LEAVE` of it was written yet; the next connection tells the relay.
    end_untold: AtomicBool,
    last_run: AtomicU32,
    leaving: AtomicBool,
    local_only: AtomicBool,
    overflowed: AtomicBool,
    /// The local turns sent to the relay in this match; the next one's number.
    turns_sent: AtomicU32,
    /// The `[relay] depth` each match starts with, and the depth set for this game in the match, 0 for none.
    configured_depth: u8,
    depth: AtomicU8,
    /// The relay's depth in force, as `Match::directed` last gave it.
    directed: AtomicU8,
    /// When the last `PING` of this connection went out, `NEVER` before one, and the id of the next.
    last_ping: AtomicU64,
    ping_id: AtomicU32,
    measure: Measure,
    started: Instant,
}

static RELAY: OnceLock<Relay> = OnceLock::new();

/// The server address of the `[relay]` config, empty when none is set.
fn server() -> String {
    crate::config_string("relay", "server")
}

/// Whether a relay server is configured for this game; the seam is hooked only then.
pub(super) fn configured() -> bool {
    !server().is_empty()
}

/// Starts the link thread, which connects to the configured relay; false when no relay can be used. A match that runs
/// at `running`, its frame, is not carried.
pub(super) fn init(running: Option<u32>) -> bool {
    let address = server();
    if address.is_empty() {
        return false;
    }
    let silence = match super::relay_silence() {
        Ok(silence) => silence,
        Err(reason) => {
            crate::bwapi::log(&format!("relay: {reason}, so the game does not join the relay"));
            return false;
        }
    };
    let depth = crate::config_int("relay", "depth", 0).clamp(0, i32::from(SYNC_RECORDS) - 1) as u8;
    let relay = RELAY.get_or_init(|| Relay::new(address, silence, depth, crate::bwapi::log));
    if let Some(frame) = running {
        relay.begin(frame, None);
        crate::bwapi::log("relay: a match runs already and keeps the game's own network; the next one takes its turns from the relay");
    }
    relay.start();
    true
}

/// The game thread found a match at a frame, or none: whether the relay carries it. `join` gives the slot and slots of
/// a match that begins, `None` for one the relay does not carry.
pub(super) fn carries(found: Option<u32>, join: impl FnOnce() -> Option<(u8, u16)>) -> bool {
    RELAY.get().is_some_and(|relay| relay.carries(found, join))
}

/// Whether the relay carries the running match, as last found.
pub(super) fn carrying() -> bool {
    RELAY.get().is_some_and(|relay| relay.running.load(Acquire))
}

pub(super) fn send_turn(bytes: &[u8]) {
    if let Some(relay) = RELAY.get() {
        relay.send_turn(bytes);
    }
}

pub(super) fn serve(fill: impl FnMut(usize, Option<&[u8]>)) -> Option<[u8; SLOTS]> {
    RELAY.get()?.serve(fill)
}

pub(super) fn waiting() -> bool {
    RELAY.get().is_some_and(|relay| relay.running.load(Acquire) && relay.waiting.load(Acquire))
}

pub(super) fn in_flight() -> u32 {
    RELAY.get().map_or(0, Relay::in_flight)
}

pub(super) fn depth(game: u32) -> u32 {
    RELAY.get().map_or(game, |relay| relay.depth(game))
}

pub(super) fn measured() -> NetInput {
    RELAY.get().map_or_else(
        || NetInput { own: NetRow { link: link::ABSENT, ..NetRow::UNKNOWN }, peers: [NetPeer::UNKNOWN; SLOTS], named: 0 },
        Relay::measured,
    )
}

pub(super) fn set_depth(depth: u8) {
    if let Some(relay) = RELAY.get() {
        relay.depth.store(depth, Relaxed);
    }
}

pub(super) fn leaving() {
    if let Some(relay) = RELAY.get() {
        relay.leaving.store(true, Release);
    }
}

/// Why the link's last read ended, for the log.
fn ended(error: &std::io::Error) -> String {
    if error.kind() == ErrorKind::UnexpectedEof {
        "the relay closed it".to_owned()
    } else {
        error.to_string()
    }
}

impl Relay {
    fn new(address: String, silence: Duration, depth: u8, log: fn(&str)) -> Self {
        Self {
            address,
            slot: AtomicU8::new(0),
            slots: AtomicU16::new(0),
            silence,
            log,
            link: AtomicU8::new(link::CONNECTING),
            game: Mutex::new(Match::new()),
            out: Mutex::new(Outbox { connection: None, pending: Vec::new(), leave_pending: false, changes: 0, sent: Sent::new() }),
            wake: Condvar::new(),
            matches: AtomicU32::new(0),
            begun: AtomicU32::new(0),
            frame: AtomicU32::new(0),
            dropped: AtomicBool::new(false),
            waiting: AtomicBool::new(false),
            heard: AtomicU32::new(0),
            running: AtomicBool::new(false),
            end_untold: AtomicBool::new(false),
            last_run: AtomicU32::new(NO_STEP),
            leaving: AtomicBool::new(false),
            local_only: AtomicBool::new(false),
            overflowed: AtomicBool::new(false),
            turns_sent: AtomicU32::new(0),
            configured_depth: depth,
            depth: AtomicU8::new(depth),
            directed: AtomicU8::new(0),
            last_ping: AtomicU64::new(NEVER),
            ping_id: AtomicU32::new(0),
            measure: Measure::new(),
            started: Instant::now(),
        }
    }

    fn log(&self, text: &str) {
        (self.log)(text);
    }

    /// The link thread connects, so the game does not wait for it. The watcher ends a match when the game has left it and
    /// no call of the game thread comes to find that, as on the score screen, so the relay hears of the end soon.
    fn start(&'static self) {
        std::thread::spawn(move || loop {
            std::thread::sleep(WATCH_EVERY);
            let begun = self.begun.load(Acquire);
            self.watch_end(begun, super::read_in_match());
        });
        std::thread::spawn(move || self.follow());
    }

    /// Connects every `TRY_EVERY` until the relay takes a connection; the match the relay was told of up to `lost_in`
    /// asks for its steps again. A refusal drops that match. Why it cannot connect is logged when it changes.
    fn reach(&'static self, lost_in: u32, said: &mut String) -> Frames {
        let mut failed = false;
        loop {
            let started = Instant::now();
            match self.try_attach(lost_in) {
                Attempt::Joined(frames) => {
                    if failed {
                        self.say(said, format!("relay: reached {}", self.address));
                    }
                    return frames;
                }
                Attempt::Refused(code) => {
                    failed = false;
                    let line = self.drop_match(lost_in, Failure::Refused(code));
                    self.say(said, line);
                }
                Attempt::Failed(why) => {
                    failed = true;
                    self.say(said, format!("relay: cannot reach {} ({why}); trying until it can, and a network match waits for it", self.address));
                }
            }
            std::thread::sleep((started + TRY_EVERY).saturating_duration_since(Instant::now()));
        }
    }

    /// Logs a line of the link thread unless it repeats the last one, as a relay that keeps failing the same way would.
    fn say(&self, said: &mut String, line: String) {
        if *said != line {
            self.log(&line);
            *said = line;
        }
    }

    /// The relay will not carry match `which`, if it runs: it waits and can only be left, and the relay hears nothing
    /// more of it. The line to log.
    fn drop_match(&self, which: u32, failure: Failure) -> String {
        let out = lock(&self.out);
        let runs = self.matches.load(Acquire) == which && self.in_match();
        if runs {
            self.dropped.store(true, Release);
            self.end_untold.store(false, Release);
        }
        drop(out);
        if runs {
            format!("relay: {failure}; the match waits for the relay and can only be left")
        } else {
            format!("relay: {failure}")
        }
    }

    fn dropped(&self) -> bool {
        self.dropped.load(Acquire)
    }

    /// Makes `frames` the link's connection: the `HELLO` of a match begun since the link was lost in match `lost_in`,
    /// the local turns of the match past the last step run again until the relay is told its end, and a `LEAVE` for a
    /// match that ended while the link was down; nothing of a match the relay dropped.
    fn attach(&'static self, frames: Frames, lost_in: u32) -> std::io::Result<Frames> {
        frames.stream.set_read_timeout(Some(self.silence))?;
        let connection = Arc::new(frames.stream.try_clone()?);
        let mut out = lock(&self.out);
        let Outbox { pending, sent, leave_pending, .. } = &mut *out;
        pending.clear();
        let slot = self.slot.load(Acquire);
        let matches = self.matches.load(Acquire);
        if matches != lost_in && !self.dropped() {
            frame(pending, &[&[HELLO, slot], &self.slots.load(Acquire).to_le_bytes()]);
        }
        if self.in_match() && !self.local_only.load(Acquire) && !self.dropped() {
            let last_run = self.last_run.load(Acquire);
            for (turn, bytes) in sent.iter().filter(|(turn, _)| last_run == NO_STEP || *turn > last_run) {
                turn_frame(pending, *turn, slot, bytes);
            }
        }
        *leave_pending = self.end_untold.load(Acquire);
        if *leave_pending {
            frame(pending, &[&[LEAVE, slot], &sent.last().unwrap_or(0).to_le_bytes()]);
        }
        out.connection = Some(Arc::clone(&connection));
        self.heard.store(matches, Release);
        self.last_ping.store(NEVER, Relaxed);
        self.link.store(link::CONNECTED, Release);
        drop(out);
        self.wake.notify_all();
        std::thread::spawn(move || self.write_out(&connection));
        Ok(frames)
    }

    /// The writer of `connection`: writes what is queued for it, outside the lock, until the link moves off it or a
    /// write fails. A failed write closes the connection, which ends the link thread's read and so starts a rejoin.
    fn write_out(&self, connection: &Arc<TcpStream>) {
        let mut chunk = Vec::new();
        loop {
            let mut out = lock(&self.out);
            while out.is_connection(connection) && out.pending.is_empty() {
                out = self.wake.wait(out).unwrap_or_else(PoisonError::into_inner);
            }
            if !out.is_connection(connection) {
                return;
            }
            std::mem::swap(&mut out.pending, &mut chunk);
            let told = std::mem::take(&mut out.leave_pending).then_some(out.changes);
            drop(out);
            if let Err(error) = (&**connection).write_all(&chunk) {
                let _ = connection.shutdown(Shutdown::Both);
                let mut out = lock(&self.out);
                if out.is_connection(connection) {
                    out.connection = None;
                    out.pending.clear();
                    out.leave_pending = false;
                }
                drop(out);
                self.log(&format!("relay: the relay did not take what this game sent ({error}); the connection is closed"));
                return;
            }
            chunk.clear();
            if told.is_some_and(|changes| lock(&self.out).changes == changes) {
                self.end_untold.store(false, Release);
            }
        }
    }

    /// Queues the frame of `parts` for the connection's writer; nothing while the link has no connection.
    fn queue(&self, out: &mut Outbox, parts: &[&[u8]]) -> bool {
        if out.connection.is_none() {
            return false;
        }
        frame(&mut out.pending, parts);
        self.wake.notify_all();
        true
    }

    /// The link thread: connects, reads the relay's frames, and connects again when the connection ends, for as long as
    /// the game runs.
    fn follow(&'static self) {
        let mut said = String::new();
        let mut frames = self.reach(0, &mut said);
        loop {
            let line = loop {
                // A relay that went silent with its connection open, as across a split the system does not report,
                // has its read time out: the link ends as when the connection closes.
                match frames.next().and_then(|frame| frame.ok_or_else(|| silent(self.silence))) {
                    Ok(payload) => {
                        self.heard.store(self.matches.load(Acquire), Release);
                        if let Some(failure) = self.take(&payload) {
                            break self.drop_match(self.matches.load(Acquire), failure);
                        }
                    }
                    Err(error) => break format!("relay: the connection ended ({}); reconnecting", ended(&error)),
                }
            };
            self.link.store(link::CONNECTING, Release);
            self.cut();
            self.say(&mut said, line);
            frames = self.reach(self.heard.load(Acquire), &mut said);
            self.measure.reconnects.fetch_add(1, Relaxed);
        }
    }

    fn cut(&self) {
        self.measure.rtt_us.store(u32::MAX, Relaxed);
        let mut out = lock(&self.out);
        if let Some(connection) = out.connection.take() {
            let _ = connection.shutdown(Shutdown::Both);
        }
        out.pending.clear();
        out.leave_pending = false;
        drop(out);
        self.wake.notify_all();
    }

    /// Microseconds on the link's own clock, which stamps a `PING` and the steps as they come.
    fn micros(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    /// A frame of the relay; why the connection ends, if it does.
    fn take(&self, payload: &[u8]) -> Option<Failure> {
        match parse(payload)? {
            Incoming::Step(turn, turns) => {
                if self.running.load(Acquire) && !lock(&self.game).step(turn, turns, self.last_run.load(Acquire), self.micros()) {
                    return Some(Failure::Broken(format!("it sent more than {KEPT_STEPS} steps past the step run")));
                }
            }
            Incoming::Departure { slot, reason, apply } => {
                if self.running.load(Acquire) && lock(&self.game).depart(slot, reason, apply) {
                    let how = if reason == LEFT { "left" } else { "dropped" };
                    self.log(&format!("relay: player {slot} {how} from step {apply}"));
                }
            }
            Incoming::Alive(Some(PROTOCOL)) => self.ping(),
            Incoming::Alive(version) => return Some(Failure::Version(version)),
            Incoming::Echo(sent) => {
                let rtt = self.measure.round_trip(self.micros().saturating_sub(sent));
                self.report(rtt);
            }
            Incoming::Peers(told) => self.measure.peers_told(&told),
            Incoming::Depth { slot, from, depth } => {
                if self.running.load(Acquire) && (slot == EVERY_SLOT || slot == self.slot.load(Acquire)) {
                    return self.direct(from, depth);
                }
            }
            Incoming::Accepted => {}
            Incoming::Refused(code) => return Some(Failure::Refused(code)),
        }
        None
    }

    /// Asks the relay to echo `[id u32, microseconds u64]`, once a second at the most; the time the echo takes to come
    /// back is the round trip.
    fn ping(&self) {
        let at = self.micros();
        let last = self.last_ping.load(Relaxed);
        if last != NEVER && at.saturating_sub(last) < PING_EVERY.as_micros() as u64 {
            return;
        }
        self.last_ping.store(at, Relaxed);
        self.queue(&mut lock(&self.out), &[&[PING], &self.ping_id.fetch_add(1, Relaxed).to_le_bytes(), &at.to_le_bytes()]);
    }

    /// Tells the relay this game's round trip to it: `[rtt_us u32]`.
    fn report(&self, rtt: u32) {
        self.queue(&mut lock(&self.out), &[&[REPORT], &rtt.to_le_bytes()]);
    }

    /// The relay's depth for this game from the step after `from`; 0 gives it back to the game. Why the connection ends,
    /// if it does.
    fn direct(&self, from: u32, depth: u8) -> Option<Failure> {
        // A turn that runs SYNC_RECORDS steps or more behind overwrites the sync record its check reads.
        if depth >= SYNC_RECORDS {
            return Some(Failure::Broken(format!("it asked for depth {depth}; a depth is 0 (the game's own) or 1 to {}", SYNC_RECORDS - 1)));
        }
        let mut game = lock(&self.game);
        if game.directives.len() >= KEPT_STEPS {
            return Some(Failure::Broken(format!("it set more than {KEPT_STEPS} depths past the step run")));
        }
        let changed = game.directives.back().map_or(game.directed, |&(_, last)| last) != depth;
        game.directives.push_back((from, depth));
        self.directed.store(game.directed(self.last_run.load(Acquire)), Release);
        drop(game);
        if changed {
            self.log(&format!("relay: the relay sets the depth to {depth} after step {from}"));
        }
        None
    }

    /// The local turns sent to the relay that no step run yet holds.
    fn in_flight(&self) -> u32 {
        self.turns_sent.load(Relaxed).wrapping_sub(self.last_run.load(Relaxed).wrapping_add(1))
    }

    /// What this game knows of the relay, for the frame's `Net` table: the link always, lost while the relay refused
    /// the running match, and the rest while a match is carried by the relay.
    fn measured(&self) -> NetInput {
        let measure = &self.measure;
        let mut own = NetRow {
            link: if self.dropped() { link::LOST } else { self.link.load(Acquire) },
            reconnects: measure.reconnects.load(Relaxed),
            rtt_us: measure.rtt_us.load(Relaxed),
            ..NetRow::UNKNOWN
        };
        let mut peers = [NetPeer::UNKNOWN; SLOTS];
        let mut named = 0;
        if self.running.load(Acquire) {
            let directed = [(self.depth.load(Relaxed), depth_source::PROGRAM), (self.directed.load(Acquire), depth_source::RELAY)];
            if let Some(&(depth, source)) = directed.iter().find(|(depth, _)| *depth != 0) {
                (own.depth, own.depth_source) = (u32::from(depth), source);
            }
            let steps_run = self.last_run.load(Acquire).wrapping_add(1);
            (own.slot, own.in_flight, own.steps_run) = (self.slot.load(Acquire), self.in_flight(), steps_run);
            (own.stalls, own.stall_us, own.last_stall_us) =
                (measure.stalls.load(Relaxed), measure.stall_us.load(Relaxed), measure.last_stall_us.load(Relaxed));
            own.slack_us = measure.slack_us.load(Relaxed);
            own.slack_min_us = Some(measure.slack_min_us.load(Relaxed)).filter(|&least| least != i32::MAX).unwrap_or(i32::MIN);
            (peers, named) = measure.peers();
        }
        NetInput { own, peers, named }
    }

    /// How far ahead the local turns go: the depth set for this game, else the relay's, else the game's own.
    fn depth(&self, game: u32) -> u32 {
        [self.depth.load(Relaxed), self.directed.load(Acquire)].into_iter().find(|&depth| depth != 0).map_or(game, u32::from)
    }

    /// A match runs, or ended without the relay being told.
    fn in_match(&self) -> bool {
        self.running.load(Acquire) || self.end_untold.load(Acquire)
    }

    /// One connection: a `REJOIN` for the steps after the last one run while the relay knows the match that runs and has
    /// not been told its end, answered within `REJOIN_ANSWER`, then [`Relay::attach`].
    fn try_attach(&'static self, lost_in: u32) -> Attempt {
        let mut frames = match connect(&self.address, CONNECT_TIMEOUT).and_then(Frames::new) {
            Ok(frames) => frames,
            Err(error) => return Attempt::Failed(error.to_string()),
        };
        let rejoins = self.matches.load(Acquire) == lost_in && self.in_match() && !self.dropped();
        if rejoins {
            let mut request = Vec::new();
            frame(
                &mut request,
                &[&[REJOIN, self.slot.load(Acquire)], &self.slots.load(Acquire).to_le_bytes(), &self.last_run.load(Acquire).to_le_bytes()],
            );
            if let Err(error) = frames.stream.write_all(&request).and_then(|()| frames.stream.set_read_timeout(Some(REJOIN_ANSWER))) {
                return Attempt::Failed(error.to_string());
            }
            // A read that timed out leaves the socket unfit for reading, so the answer ends the attempt either way.
            let until = Instant::now() + REJOIN_ANSWER;
            loop {
                match frames.next().ok().flatten().as_deref().and_then(parse) {
                    Some(Incoming::Accepted) => break,
                    Some(Incoming::Refused(code)) => return Attempt::Refused(code),
                    Some(Incoming::Alive(_)) if Instant::now() < until => {}
                    _ => return Attempt::Failed("the relay did not answer the reconnection".to_owned()),
                }
            }
        }
        let frames = match self.attach(frames, lost_in) {
            Ok(frames) => frames,
            Err(error) => return Attempt::Failed(error.to_string()),
        };
        if rejoins {
            let step = self.last_run.load(Acquire);
            if step == NO_STEP {
                self.log("relay: reconnected; the match takes its steps from the relay from its first one");
            } else {
                self.log(&format!("relay: reconnected; the match goes on after step {step}"));
            }
        }
        Attempt::Joined(frames)
    }

    /// Ends the match `begun` names when the watcher finds none running.
    fn watch_end(&self, begun: u32, in_match: Option<bool>) {
        if in_match == Some(false) && !begun.is_multiple_of(2) {
            self.end(begun);
        }
    }

    /// Ends the match `begun` names, unless it ended or another began since, and tells the relay once that a match it
    /// carries ended; a `LEAVE` not written before the connection ends is sent on the next one.
    fn end(&self, begun: u32) {
        let mut out = lock(&self.out);
        if self.begun.compare_exchange(begun, begun + 1, AcqRel, Acquire).is_err() || !self.running.swap(false, AcqRel) {
            return;
        }
        out.changes = out.changes.wrapping_add(1);
        if self.dropped.swap(false, AcqRel) {
            return;
        }
        self.end_untold.store(true, Release);
        let last = out.sent.last().unwrap_or(0);
        let queued = self.queue(&mut out, &[&[LEAVE, self.slot.load(Acquire)], &last.to_le_bytes()]);
        out.leave_pending |= queued;
    }

    /// The game thread found a match at `frame`, or none: whether the relay carries it. The running match goes on while
    /// the frame does not go back; a frame below the last one found is a new match, for the one before ended unseen.
    fn carries(&self, found: Option<u32>, join: impl FnOnce() -> Option<(u8, u16)>) -> bool {
        loop {
            let begun = self.begun.load(Acquire);
            let runs = !begun.is_multiple_of(2);
            if let Some(frame) = found.filter(|&frame| runs && frame >= self.frame.load(Relaxed)) {
                self.frame.store(frame, Relaxed);
                let carried = self.running.load(Acquire);
                // The watcher may have ended the match meanwhile: the call then begins the next one.
                if self.begun.load(Acquire) == begun {
                    return carried;
                }
                continue;
            }
            if runs {
                self.end(begun);
            }
            let Some(frame) = found else {
                return false;
            };
            return self.begin(frame, join());
        }
    }

    /// Begins a match at `frame`, carried as `joined` (slot, slots) or not carried. Only the game thread begins one, and
    /// the install before any call of the seam.
    fn begin(&self, frame: u32, joined: Option<(u8, u16)>) -> bool {
        self.frame.store(frame, Relaxed);
        if let Some((slot, slots)) = joined {
            self.match_started(slot, slots);
        }
        self.begun.fetch_add(1, AcqRel);
        joined.is_some()
    }

    /// Joins the relay as `slot` of the match's `slots`, now or once the relay is reached. A match ends under the
    /// outbox lock before the next begins, so the relay is told the end of one before the next one's `HELLO`.
    fn match_started(&self, slot: u8, slots: u16) {
        let mut out = lock(&self.out);
        self.running.store(false, Release);
        self.dropped.store(false, Release);
        self.waiting.store(false, Release);
        *lock(&self.game) = Match::new();
        self.matches.fetch_add(1, AcqRel);
        out.sent.count = 0;
        self.turns_sent.store(0, Relaxed);
        self.last_run.store(NO_STEP, Release);
        self.depth.store(self.configured_depth, Relaxed);
        self.directed.store(0, Release);
        self.measure.match_began();
        self.leaving.store(false, Release);
        self.local_only.store(false, Release);
        self.overflowed.store(false, Release);
        self.end_untold.store(false, Release);
        self.running.store(true, Release);
        self.slot.store(slot, Release);
        self.slots.store(slots, Release);
        out.changes = out.changes.wrapping_add(1);
        self.queue(&mut out, &[&[HELLO, slot], &slots.to_le_bytes()]);
        drop(out);
        self.log(&format!("relay: the match takes its turns from the relay as slot {slot} of the slots {}", listed(slots)));
    }

    fn send_turn(&self, bytes: &[u8]) {
        let mut out = lock(&self.out);
        let Outbox { connection, sent, pending, .. } = &mut *out;
        let turn = sent.count as u32;
        let dropped = sent.push(turn, bytes);
        self.turns_sent.store(turn.wrapping_add(1), Relaxed);
        if connection.is_none() {
            let last_run = self.last_run.load(Acquire);
            if dropped.is_some_and(|dropped| last_run == NO_STEP || dropped > last_run) && !self.overflowed.swap(true, Relaxed) {
                self.log(&format!("relay: more than {KEPT_TURNS} turns wait for the relay; a reconnection cannot send the oldest again"));
            }
            return;
        }
        if self.local_only.load(Relaxed) || self.dropped() {
            return;
        }
        if !turn_frame(pending, turn, self.slot.load(Relaxed), bytes) {
            self.log(&format!("relay: turn {turn} is longer than a TURN frame carries and was not sent"));
            return;
        }
        self.wake.notify_all();
    }

    /// Whether the relay steps the match now: it is connected, carries the match and gave its first step.
    fn stepping(&self) -> bool {
        self.link.load(Acquire) == link::CONNECTED && !self.dropped() && self.last_run.load(Acquire) != NO_STEP
    }

    /// Fills the player tables for the step after the last one run and gives the departures to apply on it, or
    /// `None` while it cannot run yet. A game that leaves while the relay does not step the match plays on alone.
    fn serve(&self, mut fill: impl FnMut(usize, Option<&[u8]>)) -> Option<[u8; SLOTS]> {
        let now = self.micros();
        let give_up = self.leaving.load(Acquire) && !self.stepping();
        let mut game = lock(&self.game);
        let step = self.last_run.load(Relaxed).wrapping_add(1);
        let asked = *game.asked.get_or_insert(now);
        let was_local_only = game.local_only;
        let slot = self.slot.load(Relaxed);
        let Some(departures) = game.take(step, slot, self.slots.load(Acquire), give_up) else {
            if !std::mem::replace(&mut game.stalled, true) {
                self.measure.stall_began(step);
            }
            self.waiting.store(true, Release);
            return None;
        };
        let local = usize::from(slot);
        if game.local_only {
            if !was_local_only {
                self.local_only.store(true, Release);
                self.log(&format!("relay: this game leaves the match without the relay; from step {step} it plays its own turns alone"));
            }
            let out = lock(&self.out);
            let own = out.sent.get(step).unwrap_or(&[]);
            for slot in 0..SLOTS {
                fill(slot, (slot == local).then_some(own));
            }
        } else {
            let delivered = game.steps.get(&step).expect("`take` ran a step only with its delivery");
            for slot in 0..SLOTS {
                let bytes = delivered.turns.iter().find(|(player, _)| usize::from(*player) == slot).map(|(_, bytes)| bytes.as_slice());
                fill(slot, bytes.filter(|_| !game.left[slot]));
            }
        }
        let arrived = game.steps.get(&step).filter(|_| !game.local_only).map(|delivered| delivered.at);
        self.measure.step_taken(step, asked, now, arrived, game.stalled);
        (game.asked, game.stalled) = (None, false);
        self.waiting.store(false, Release);
        self.last_run.store(step, Release);
        self.directed.store(game.directed(step), Release);
        Some(departures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn quiet(_: &str) {}

    fn relay_at(listener: &TcpListener, slot: u8, slots: u16) -> &'static Relay {
        let relay: &'static Relay = Box::leak(Box::new(Relay::new(listener.local_addr().unwrap().to_string(), Duration::from_secs(5), 0, quiet)));
        relay.slot.store(slot, Relaxed);
        relay.slots.store(slots, Relaxed);
        relay
    }

    fn peer(listener: &TcpListener) -> Frames {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        Frames::new(stream).unwrap()
    }

    fn send(frames: &mut Frames, payload: &[u8]) {
        let mut out = Vec::new();
        frame(&mut out, &[payload]);
        frames.stream.write_all(&out).unwrap();
    }

    fn turn_frame(turn: u32, player: u8, bytes: &[u8]) -> Vec<u8> {
        [&[TURN][..], &turn.to_le_bytes(), &[player], &(bytes.len() as u16).to_le_bytes(), bytes].concat()
    }

    fn connected(relay: &Relay) {
        wait_until("the link did not connect", || relay.link.load(Acquire) == link::CONNECTED);
    }

    fn read(frames: &mut Frames) -> Vec<u8> {
        frames.next().unwrap().expect("a frame within the time")
    }

    fn step(turns: &[(u8, &[u8])]) -> Vec<(u8, Vec<u8>)> {
        turns.iter().map(|(player, bytes)| (*player, bytes.to_vec())).collect()
    }

    #[test]
    fn the_relay_frames_are_read_and_others_are_not() {
        let mut payload = vec![STEP, 7, 0, 0, 0, 2, 0, 2, 0, 0xaa, 0xbb, 1, 0, 0];
        assert_eq!(parse(&payload), Some(Incoming::Step(7, step(&[(0, &[0xaa, 0xbb]), (1, &[])]))));
        payload.pop();
        assert_eq!(parse(&payload), None);
        assert_eq!(parse(&[DEPART, 2, 1, 9, 0, 0, 0]), Some(Incoming::Departure { slot: 2, reason: LEFT, apply: 9 }));
        assert_eq!(parse(&[DEPART, 2, 2, 9, 0, 0, 0]), Some(Incoming::Departure { slot: 2, reason: DROPPED, apply: 9 }));
        assert_eq!(parse(&[DEPART, 2, 2, 9, 0, 0]), None);
        assert_eq!(parse(&[ACCEPTED]), Some(Incoming::Accepted));
        assert_eq!(parse(&[REFUSED, 3]), Some(Incoming::Refused(3)));
        assert_eq!(parse(&[REFUSED]), None);
        assert_eq!(parse(&[ALIVE]), Some(Incoming::Alive(None)));
        assert_eq!(parse(&[ALIVE, PROTOCOL]), Some(Incoming::Alive(Some(PROTOCOL))));
        assert_eq!(parse(&[DEPTH, 0xff, 9, 0, 0, 0, 4]), Some(Incoming::Depth { slot: 0xff, from: 9, depth: 4 }));
        assert_eq!(parse(&[DEPTH, 0xff, 9, 0, 0, 0]), None);
        assert_eq!(parse(&[b'X', 0]), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn a_step_runs_once_every_player_in_the_match_has_its_turn_in_it() {
        let mut game = Match::new();
        assert_eq!(game.take(0, 0, 0b111, false), None);
        game.step(0, step(&[(0, b"a"), (1, b"b")]), NO_STEP, 0);
        assert_eq!(game.take(0, 0, 0b111, false), None);
        game.step(0, step(&[(0, b"a"), (1, b"b"), (2, b"c")]), NO_STEP, 0);
        assert_eq!(game.take(0, 0, 0b111, false), Some([0; SLOTS]));
    }

    #[test]
    fn a_step_waits_for_the_slots_of_the_match_whatever_their_numbers() {
        let observer = 1 << 8;
        let mut game = Match::new();
        game.step(0, step(&[(0, b"a"), (1, b"b")]), NO_STEP, 0);
        assert_eq!(game.take(0, 0, 0b11 | observer, false), None);
        game.step(0, step(&[(0, b"a"), (1, b"b"), (8, b"")]), NO_STEP, 0);
        assert_eq!(game.take(0, 8, 0b11 | observer, false), Some([0; SLOTS]));

        let mut game = Match::new();
        game.step(0, step(&[(0, b"a")]), NO_STEP, 0);
        assert_eq!(game.take(0, 0, 1 | 1 << 5, false), None);
        game.step(0, step(&[(0, b"a"), (5, b"b")]), NO_STEP, 0);
        assert_eq!(game.take(0, 5, 1 | 1 << 5, false), Some([0; SLOTS]));
    }

    #[test]
    fn an_observer_that_leaves_is_no_longer_waited_for_and_is_applied_like_a_player() {
        let slots = 0b11 | 1 << 8;
        let mut game = Match::new();
        game.depart(8, LEFT, 1);
        game.step(0, step(&[(0, b"a"), (1, b"b"), (8, b"")]), NO_STEP, 0);
        assert_eq!(game.take(0, 0, slots, false), Some([0; SLOTS]));
        game.step(1, step(&[(0, b"a"), (1, b"b")]), 0, 0);
        let mut expected = [0; SLOTS];
        expected[8] = LEFT;
        assert_eq!(game.take(1, 0, slots, false), Some(expected));
    }

    #[test]
    fn a_game_that_gives_up_leaves_every_other_slot_of_the_match_out() {
        let mut game = Match::new();
        let mut expected = [0; SLOTS];
        expected[0] = LEFT;
        expected[8] = LEFT;
        assert_eq!(game.take(0, 1, 0b11 | 1 << 8, true), Some(expected));
    }

    #[test]
    fn the_slots_of_a_match_are_listed_from_the_lowest_and_none_past_the_last_slot_counts() {
        assert_eq!(listed(0b1_0000_0011 | 1 << 11), "0, 1, 8, 11");
        assert_eq!(members(u16::MAX).count(), SLOTS);
        assert_eq!(listed(0), "");
    }

    #[test]
    fn a_departure_is_applied_on_its_step_and_the_player_is_no_longer_waited_for() {
        let mut game = Match::new();
        game.depart(2, DROPPED, 4);
        game.step(2, step(&[(0, b"a"), (1, b"b"), (2, b"c")]), NO_STEP, 0);
        assert_eq!(game.take(2, 0, 0b111, false), Some([0; SLOTS]));
        game.step(4, step(&[(0, b"a"), (1, b"b")]), 2, 0);
        let mut expected = [0; SLOTS];
        expected[2] = DROPPED;
        assert_eq!(game.take(4, 0, 0b111, false), Some(expected));
        game.step(6, step(&[(0, b"a"), (1, b"b")]), 4, 0);
        assert_eq!(game.take(6, 0, 0b111, false), Some([0; SLOTS]));
    }

    #[test]
    fn a_departure_of_a_skipped_step_is_applied_on_the_next_step_run() {
        let mut game = Match::new();
        game.depart(1, LEFT, 3);
        game.step(4, step(&[(0, b"a")]), NO_STEP, 0);
        let mut expected = [0; SLOTS];
        expected[1] = LEFT;
        assert_eq!(game.take(4, 0, 0b11, false), Some(expected));
    }

    #[test]
    fn the_local_players_own_departure_and_a_repeated_one_change_nothing() {
        let mut game = Match::new();
        game.depart(0, LEFT, 1);
        game.depart(1, DROPPED, 1);
        game.depart(1, LEFT, 5);
        game.step(1, step(&[(0, b"a")]), NO_STEP, 0);
        let mut expected = [0; SLOTS];
        expected[1] = DROPPED;
        assert_eq!(game.take(1, 0, 0b11, false), Some(expected));
        game.depart(1, DROPPED, 1);
        game.step(2, step(&[(0, b"a")]), 1, 0);
        assert_eq!(game.take(2, 0, 0b11, false), Some([0; SLOTS]));
    }

    #[test]
    fn a_game_that_gives_up_on_the_relay_plays_on_with_every_other_player_out() {
        let mut game = Match::new();
        game.left[2] = true;
        assert_eq!(game.take(5, 1, 0b1111, false), None);
        let mut expected = [0; SLOTS];
        expected[0] = LEFT;
        expected[3] = LEFT;
        assert_eq!(game.take(5, 1, 0b1111, true), Some(expected));
        assert!(game.local_only);
        assert_eq!(game.take(6, 1, 0b1111, false), Some([0; SLOTS]));
    }

    #[test]
    fn steps_already_run_are_dropped_and_more_past_the_step_run_than_the_turns_in_flight_are_refused() {
        let mut game = Match::new();
        assert!(game.step(3, step(&[(0, b"a")]), 3, 0));
        assert!(game.steps.is_empty());
        for turn in 0..KEPT_STEPS as u32 {
            assert!(game.step(turn, step(&[(0, b"a")]), NO_STEP, 0));
        }
        assert!(game.step(0, step(&[(0, b"a")]), NO_STEP, 0));
        assert!(!game.step(KEPT_STEPS as u32, step(&[(0, b"a")]), NO_STEP, 0));
        game.take(1, 0, 0b1, false).unwrap();
        assert_eq!(game.steps.first_key_value().map(|(&turn, _)| turn), Some(1));
    }

    #[test]
    fn the_last_turns_sent_are_kept_oldest_first() {
        let mut sent = Sent::new();
        assert_eq!(sent.last(), None);
        for turn in 0..KEPT_TURNS as u32 {
            assert_eq!(sent.push(turn, &[turn as u8]), None);
        }
        assert_eq!(sent.push(100, b"x"), Some(0));
        assert_eq!(sent.iter().map(|(turn, _)| *turn).next(), Some(1));
        assert_eq!((sent.last(), sent.get(100), sent.get(0)), (Some(100), Some(&b"x"[..]), None));
        assert_eq!(sent.get(5), Some(&[5u8][..]));
    }

    #[test]
    fn frames_are_cut_where_their_lengths_say_and_an_oversized_one_ends_the_reading() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = connect(&listener.local_addr().unwrap().to_string(), Duration::from_secs(5)).unwrap();
        let mut server = peer(&listener);
        let mut bytes = Vec::new();
        frame(&mut bytes, &[&[ACCEPTED]]);
        let mut second = Vec::new();
        frame(&mut second, &[&[REFUSED, 2]]);
        bytes.extend_from_slice(&second[..3]);
        client.write_all(&bytes).unwrap();
        assert_eq!(read(&mut server), [ACCEPTED]);
        client.write_all(&second[3..]).unwrap();
        assert_eq!(read(&mut server), [REFUSED, 2]);
        client.write_all(&(MAX_FRAME as u32 + 1).to_le_bytes()).unwrap();
        assert_eq!(server.next().unwrap_err().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn a_rejoin_asks_for_the_steps_after_the_last_one_run_and_sends_the_turns_past_it_again() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 1, 0b11);
        relay.running.store(true, Relaxed);
        relay.last_run.store(4, Relaxed);
        for turn in 0..7 {
            relay.send_turn(&[turn as u8]);
        }
        let answering = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            let request = read(&mut relay_side);
            send(&mut relay_side, &[ALIVE, PROTOCOL]);
            send(&mut relay_side, &[ACCEPTED]);
            let resent = [read(&mut relay_side), read(&mut relay_side)];
            (request, resent)
        });
        assert!(matches!(relay.try_attach(0), Attempt::Joined(_)));
        let (request, resent) = answering.join().unwrap();
        assert_eq!(request, [&[REJOIN, 1, 0b11, 0][..], &4u32.to_le_bytes()].concat());
        assert_eq!(resent, [turn_frame(5, 1, &[5]), turn_frame(6, 1, &[6])]);
        assert_eq!(relay.link.load(Relaxed), link::CONNECTED);
    }

    #[test]
    fn a_refused_rejoin_is_told_apart_from_one_that_got_no_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        relay.running.store(true, Relaxed);
        let refusing = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            read(&mut relay_side);
            send(&mut relay_side, &[REFUSED, 2]);
            let mut silent = peer(&listener);
            read(&mut silent);
            std::thread::sleep(REJOIN_ANSWER + Duration::from_millis(300));
        });
        assert!(matches!(relay.try_attach(0), Attempt::Refused(2)));
        let started = Instant::now();
        assert!(matches!(relay.try_attach(0), Attempt::Failed(_)));
        assert!(started.elapsed() < REJOIN_ANSWER + Duration::from_millis(250));
        refusing.join().unwrap();
        assert_eq!(relay.link.load(Relaxed), link::CONNECTING);
    }

    #[test]
    fn a_link_lost_outside_a_match_connects_again_and_says_nothing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        let answering = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            relay_side.stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            relay_side.next().unwrap()
        });
        assert!(matches!(relay.try_attach(0), Attempt::Joined(_)));
        assert_eq!(answering.join().unwrap(), None);
    }

    #[test]
    fn a_link_lost_after_the_relay_was_told_the_end_sends_none_of_the_matchs_turns_again() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        let attaching =
            std::thread::spawn(move || relay.attach(Frames::new(connect(&relay.address, Duration::from_secs(5)).unwrap()).unwrap(), 0).map(|_| ()));
        let mut relay_side = peer(&listener);
        attaching.join().unwrap().unwrap();
        relay.begin(0, Some((0, 0b11)));
        relay.send_turn(b"a");
        relay.send_turn(b"b");
        relay.last_run.store(0, Relaxed);
        relay.watch_end(relay.begun.load(Acquire), Some(false));
        let told: Vec<u8> = (0..4).map(|_| read(&mut relay_side)).last().unwrap();
        assert_eq!(told, [&[LEAVE, 0][..], &1u32.to_le_bytes()].concat());
        wait_until("the written LEAVE did not count as told", || !relay.end_untold.load(Acquire));
        drop(relay_side);
        relay.cut();
        let answering = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            relay_side.stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            relay_side.next().unwrap()
        });
        assert!(matches!(relay.try_attach(relay.matches.load(Acquire)), Attempt::Joined(_)));
        assert_eq!(answering.join().unwrap(), None);
    }

    #[test]
    fn a_match_begun_while_the_link_was_down_joins_with_a_hello() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 1, 0b111);
        relay.match_started(1, 0b111);
        relay.send_turn(b"t");
        let answering = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            [read(&mut relay_side), read(&mut relay_side)]
        });
        assert!(matches!(relay.try_attach(0), Attempt::Joined(_)));
        assert_eq!(answering.join().unwrap(), [vec![HELLO, 1, 0b111, 0], turn_frame(0, 1, b"t")]);
    }

    #[test]
    fn a_relay_not_listening_at_first_is_reached_once_it_listens() {
        let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let relay: &'static Relay = Box::leak(Box::new(Relay::new(address.to_string(), Duration::from_secs(5), 0, quiet)));
        relay.start();
        std::thread::sleep(TRY_EVERY * 2);
        assert_eq!(relay.link.load(Acquire), link::CONNECTING);
        let listener = TcpListener::bind(address).unwrap();
        connected(relay);
        peer(&listener);
    }

    #[test]
    fn a_match_begun_before_the_relay_is_reached_waits_and_is_told_to_it_with_its_turns_once_reached() {
        let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let relay: &'static Relay = Box::leak(Box::new(Relay::new(address.to_string(), Duration::from_secs(5), 0, quiet)));
        relay.start();
        assert!(relay.carries(Some(0), || Some((1, 0b11))));
        relay.send_turn(b"a");
        relay.send_turn(b"b");
        std::thread::sleep(TRY_EVERY * 2);
        assert!(relay.serve(|_, _| {}).is_none());
        assert_eq!(relay.measured().own.link, link::CONNECTING);
        let listener = TcpListener::bind(address).unwrap();
        let mut relay_side = peer(&listener);
        assert_eq!(read(&mut relay_side), [HELLO, 1, 0b11, 0]);
        assert_eq!([read(&mut relay_side), read(&mut relay_side)], [turn_frame(0, 1, b"a"), turn_frame(1, 1, b"b")]);
        send(&mut relay_side, &[&[STEP][..], &0u32.to_le_bytes(), &[2, 0, 1, 0, b'x', 1, 1, 0, b'a']].concat());
        wait_until("the step did not come", || relay.serve(|_, _| {}).is_some());
    }

    #[test]
    fn a_link_lost_mid_match_is_reached_again_and_the_match_goes_on_after_its_last_step() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        relay.start();
        let mut first = peer(&listener);
        connected(relay);
        assert!(relay.carries(Some(0), || Some((0, 0b1))));
        relay.send_turn(b"a");
        relay.send_turn(b"b");
        assert_eq!(read(&mut first), [HELLO, 0, 0b1, 0]);
        read(&mut first);
        send(&mut first, &[&[STEP][..], &0u32.to_le_bytes(), &[1, 0, 1, 0, b'a']].concat());
        wait_until("the step did not come", || relay.serve(|_, _| {}).is_some());
        drop(first);
        wait_until("the link did not see the end", || relay.link.load(Acquire) != link::CONNECTED);
        let mut second = peer(&listener);
        assert_eq!(read(&mut second), [&[REJOIN, 0, 0b1, 0][..], &0u32.to_le_bytes()].concat());
        send(&mut second, &[ACCEPTED]);
        assert_eq!(read(&mut second), turn_frame(1, 0, b"b"));
        connected(relay);
        assert!(relay.carries(Some(9), || panic!("no match begins")));
    }

    #[test]
    fn a_match_the_relay_refuses_waits_is_left_alone_and_the_link_connects_again_for_the_next() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        relay.start();
        let mut first = peer(&listener);
        connected(relay);
        assert!(relay.carries(Some(0), || Some((0, 0b11))));
        assert_eq!(read(&mut first), [HELLO, 0, 0b11, 0]);
        drop(first);
        let mut second = peer(&listener);
        assert_eq!(read(&mut second), [HELLO, 0, 0b11, 0]);
        send(&mut second, &[REFUSED, 1]);
        let mut third = peer(&listener);
        connected(relay);
        assert_eq!(relay.measured().own.link, link::LOST);
        relay.send_turn(b"t");
        relay.leaving.store(true, Relaxed);
        let mut expected = [0; SLOTS];
        expected[1] = LEFT;
        assert_eq!(relay.serve(|_, _| {}), Some(expected));
        assert!(!relay.carries(None, || None));
        assert_eq!(relay.measured().own.link, link::CONNECTED);
        third.stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        assert!(third.next().unwrap().is_none());
        assert!(relay.carries(Some(0), || Some((0, 0b11))));
        assert_eq!(read(&mut third), [HELLO, 0, 0b11, 0]);
        assert_eq!(relay.measured().own.link, link::CONNECTED);
    }

    #[test]
    fn a_match_begun_before_the_link_noticed_it_was_lost_joins_with_a_hello() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        relay.start();
        let silent = peer(&listener);
        connected(relay);
        relay.match_started(0, 0b11);
        relay.send_turn(b"t");
        drop(silent);
        let mut relay_side = peer(&listener);
        assert_eq!(read(&mut relay_side), [HELLO, 0, 0b11, 0]);
        assert_eq!(read(&mut relay_side), turn_frame(0, 0, b"t"));
    }

    #[test]
    fn a_match_that_ended_while_the_link_was_down_is_left_on_the_rejoin() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        relay.begin(0, Some((0, 0b11)));
        relay.send_turn(b"t");
        relay.last_run.store(0, Relaxed);
        relay.watch_end(relay.begun.load(Acquire), Some(false));
        let answering = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            read(&mut relay_side);
            send(&mut relay_side, &[ACCEPTED]);
            read(&mut relay_side)
        });
        assert!(matches!(relay.try_attach(1), Attempt::Joined(_)));
        assert_eq!(answering.join().unwrap(), [&[LEAVE, 0][..], &0u32.to_le_bytes()].concat());
    }

    #[test]
    fn an_observer_joins_as_its_row_and_names_the_slots_of_the_match() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0);
        let attaching =
            std::thread::spawn(move || relay.attach(Frames::new(connect(&relay.address, Duration::from_secs(5)).unwrap()).unwrap(), 0).map(|_| ()));
        let mut relay_side = peer(&listener);
        attaching.join().unwrap().unwrap();
        relay.match_started(9, 1 << 9 | 1 << 2 | 1);
        assert_eq!(read(&mut relay_side), [HELLO, 9, 0b0000_0101, 0b0000_0010]);
        assert_eq!(relay.slot.load(Relaxed), 9);
    }

    #[test]
    fn the_end_of_a_match_is_told_once_and_the_turns_go_out_while_it_runs() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        let attaching =
            std::thread::spawn(move || relay.attach(Frames::new(connect(&relay.address, Duration::from_secs(5)).unwrap()).unwrap(), 0).map(|_| ()));
        let mut relay_side = peer(&listener);
        attaching.join().unwrap().unwrap();
        assert!(relay.begin(0, Some((1, 0b11))));
        assert_eq!(read(&mut relay_side), [HELLO, 1, 0b11, 0]);
        relay.send_turn(b"ab");
        assert_eq!(read(&mut relay_side), turn_frame(0, 1, b"ab"));
        let begun = relay.begun.load(Acquire);
        relay.watch_end(begun, Some(true));
        relay.watch_end(begun, Some(false));
        relay.watch_end(begun, Some(false));
        assert_eq!(read(&mut relay_side), [&[LEAVE, 1][..], &0u32.to_le_bytes()].concat());
        relay_side.stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        assert!(relay_side.next().unwrap().is_none());
    }

    fn joined(slot: u8, slots: u16) -> impl FnOnce() -> Option<(u8, u16)> {
        move || Some((slot, slots))
    }

    fn not_joined() -> Option<(u8, u16)> {
        panic!("no match begins")
    }

    #[test]
    fn a_match_begun_after_the_watcher_looked_for_one_is_not_ended_by_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        let attaching =
            std::thread::spawn(move || relay.attach(Frames::new(connect(&relay.address, Duration::from_secs(5)).unwrap()).unwrap(), 0).map(|_| ()));
        let mut relay_side = peer(&listener);
        attaching.join().unwrap().unwrap();
        assert!(relay.carries(Some(0), joined(0, 0b11)));
        relay.watch_end(relay.begun.load(Acquire), Some(false));
        assert_eq!(read(&mut relay_side), [HELLO, 0, 0b11, 0]);
        assert_eq!(read(&mut relay_side)[0], LEAVE);
        let looked = relay.begun.load(Acquire);
        assert!(relay.carries(Some(0), joined(0, 0b11)));
        assert_eq!(read(&mut relay_side), [HELLO, 0, 0b11, 0]);
        relay.watch_end(looked, Some(false));
        assert!(relay.running.load(Acquire));
        assert!(relay.carries(Some(3), not_joined));
        relay_side.stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        assert!(relay_side.next().unwrap().is_none());
    }

    #[test]
    fn the_game_thread_ends_a_match_it_finds_gone_or_begun_again_and_none_carries_the_last_ones_state() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        let attaching =
            std::thread::spawn(move || relay.attach(Frames::new(connect(&relay.address, Duration::from_secs(5)).unwrap()).unwrap(), 0).map(|_| ()));
        let mut relay_side = peer(&listener);
        attaching.join().unwrap().unwrap();
        assert!(relay.carries(Some(0), joined(1, 0b11)));
        relay.send_turn(b"a");
        relay.depth.store(4, Relaxed);
        relay.leaving.store(true, Relaxed);
        assert!(relay.carries(Some(40), not_joined));
        assert!(relay.carries(Some(8), joined(0, 0b101)));
        assert_eq!(read(&mut relay_side), [HELLO, 1, 0b11, 0]);
        assert_eq!(read(&mut relay_side), turn_frame(0, 1, b"a"));
        assert_eq!(read(&mut relay_side), [&[LEAVE, 1][..], &0u32.to_le_bytes()].concat());
        assert_eq!(read(&mut relay_side), [HELLO, 0, 0b101, 0]);
        assert_eq!((relay.in_flight(), relay.depth(2), relay.leaving.load(Relaxed)), (0, 2, false));
        relay.send_turn(b"b");
        assert_eq!(read(&mut relay_side), turn_frame(0, 0, b"b"));
        assert!(!relay.carries(None, not_joined));
        assert_eq!(read(&mut relay_side), [&[LEAVE, 0][..], &0u32.to_le_bytes()].concat());
        assert!(!relay.carries(Some(5), || None));
        assert!(!relay.running.load(Acquire));
        assert!(relay.carries(Some(0), joined(0, 0b11)));
        assert_eq!(read(&mut relay_side), [HELLO, 0, 0b11, 0]);
    }

    #[test]
    fn a_match_that_runs_when_the_relay_starts_is_never_carried() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        relay.begin(30, None);
        assert!(!relay.carries(Some(31), not_joined));
        assert!(!relay.carries(Some(900), not_joined));
        assert!(relay.carries(Some(0), joined(0, 0b11)));
    }

    #[test]
    fn a_served_step_fills_the_players_in_the_match_and_clears_the_rest() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b111);
        relay.match_started(0, 0b111);
        lock(&relay.game).left[2] = true;
        lock(&relay.game).step(0, step(&[(0, b"a"), (1, b"b"), (2, b"c")]), NO_STEP, 0);
        let mut filled = Vec::new();
        assert_eq!(relay.serve(|slot, bytes| filled.push((slot, bytes.map(<[u8]>::to_vec)))), Some([0; SLOTS]));
        assert_eq!(filled[..3], [(0, Some(b"a".to_vec())), (1, Some(b"b".to_vec())), (2, None)]);
        assert!(filled[3..].iter().all(|(_, bytes)| bytes.is_none()));
        assert_eq!(relay.last_run.load(Relaxed), 0);
    }

    #[test]
    fn a_leaving_game_without_the_relay_plays_its_own_turns() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 1, 0b11);
        relay.match_started(1, 0b11);
        relay.send_turn(b"own");
        assert!(relay.serve(|_, _| {}).is_none());
        relay.leaving.store(true, Relaxed);
        let mut filled = Vec::new();
        let mut expected = [0; SLOTS];
        expected[0] = LEFT;
        assert_eq!(relay.serve(|slot, bytes| filled.push((slot, bytes.map(<[u8]>::to_vec)))), Some(expected));
        assert_eq!(filled[..2], [(0, None), (1, Some(b"own".to_vec()))]);
        assert!(relay.local_only.load(Relaxed));
    }

    /// The test's end of a `stepping_relay`: what to hand the game, and what the game sent.
    type Hand = std::sync::mpsc::Sender<Vec<u8>>;
    type RelaySide = std::thread::JoinHandle<Vec<Vec<u8>>>;

    /// A relay of one slot that steps every turn as it comes in. It sends `ALIVE` first, passes on what the test hands
    /// it, answers a `PING` with its `ECHO`, and gives back every frame the game sent once the test lets go of it.
    fn stepping_relay(listener: TcpListener) -> (Hand, RelaySide) {
        let (hand, handed) = std::sync::mpsc::channel::<Vec<u8>>();
        let relay = std::thread::spawn(move || {
            let mut game = peer(&listener);
            game.stream.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
            send(&mut game, &[ALIVE, PROTOCOL]);
            let mut frames = Vec::new();
            loop {
                match handed.try_recv() {
                    Ok(payload) => send(&mut game, &payload),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return frames,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
                let Some(payload) = game.next().unwrap() else {
                    continue;
                };
                frames.push(payload.clone());
                if payload[0] == PING {
                    send(&mut game, &[&[ECHO][..], &payload[1..13]].concat());
                }
                if payload[0] == TURN {
                    let bytes = &payload[8..];
                    send(&mut game, &[&[STEP][..], &payload[1..5], &[1, payload[5]], &(bytes.len() as u16).to_le_bytes(), bytes].concat());
                }
            }
        });
        (hand, relay)
    }

    fn depth_frame(slot: u8, from: u32, depth: u8) -> Vec<u8> {
        [&[DEPTH, slot][..], &from.to_le_bytes(), &[depth]].concat()
    }

    /// The game's side of the seam: each local turn carries its own number, and `pipe` sends turns until the depth
    /// is in flight, as the game's flushes do.
    struct Game {
        relay: &'static Relay,
        next: u32,
        depth: u32,
    }

    impl Game {
        fn send(&mut self) {
            self.relay.send_turn(&self.next.to_le_bytes());
            self.next += 1;
        }

        fn pipe(&mut self) -> u32 {
            let target = self.relay.depth(self.depth);
            let mut in_flight = self.relay.in_flight();
            let mut sent = 0;
            while in_flight < target {
                in_flight += 1;
                self.send();
                sent += 1;
            }
            assert_eq!(self.relay.in_flight(), in_flight);
            sent
        }

        /// The number of the local turn the next step runs, once the relay has it.
        fn receive(&mut self) -> u32 {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let mut ran = None;
                if self
                    .relay
                    .serve(|slot, bytes| ran = ran.or(bytes.filter(|_| slot == 0).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))))
                    .is_some()
                {
                    return ran.expect("the step holds the local turn");
                }
                assert!(Instant::now() < until, "no step came");
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        /// Plays `frames` frames after the match's first pipe: a step, then `each`, then the pipe. The turns each
        /// step ran and the turns each pipe sent.
        fn play(&mut self, frames: usize, mut each: impl FnMut(usize, &mut Game)) -> (Vec<u32>, Vec<u32>) {
            let mut ran = Vec::new();
            let mut sent = Vec::new();
            for frame in 0..frames {
                ran.push(self.receive());
                each(frame, self);
                sent.push(self.pipe());
            }
            (ran, sent)
        }
    }

    fn started_match(depth: u32) -> (Game, Hand, RelaySide) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        let (hand, stepping) = stepping_relay(listener);
        relay.start();
        connected(relay);
        relay.match_started(0, 0b1);
        (Game { relay, next: 0, depth }, hand, stepping)
    }

    /// Hands the relay's `DEPTH` over and waits until the game holds it.
    fn direct(game: &Game, hand: &std::sync::mpsc::Sender<Vec<u8>>, from: u32, depth: u8) {
        hand.send(depth_frame(EVERY_SLOT, from, depth)).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while lock(&game.relay.game).directives.back() != Some(&(from, depth)) {
            assert!(Instant::now() < until, "the directive did not come");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_steps_go_on_unbroken_while_the_relay_moves_the_depth_and_a_frame_sends_one_turn_otherwise() {
        let (mut game, hand, stepping) = started_match(2);
        assert_eq!(game.pipe(), 2);
        let (ran, sent) = game.play(45, |frame, game| match frame {
            3 => direct(game, &hand, 10, 4),
            20 => direct(game, &hand, 30, 1),
            _ => {}
        });
        assert_eq!(ran, (0..45).collect::<Vec<u32>>());
        let mut expected = vec![1; 45];
        expected[10] = 3;
        expected[30..33].fill(0);
        assert_eq!(sent, expected);
        assert_eq!((game.relay.depth(2), game.relay.in_flight()), (1, 1));
        drop(hand);
        assert_eq!(stepping.join().unwrap().iter().filter(|frame| frame[0] == PING).count(), 1);
    }

    #[test]
    fn a_turn_sent_ahead_of_the_pipe_runs_on_the_next_step_and_the_depth_comes_back() {
        let (mut game, hand, _stepping) = started_match(2);
        game.pipe();
        let (ran, sent) = game.play(12, |frame, game| {
            if frame == 5 {
                game.send();
            }
        });
        assert_eq!(ran, (0..12).collect::<Vec<u32>>());
        let mut expected = vec![1; 12];
        expected[5] = 0;
        assert_eq!(sent, expected);
        assert_eq!(game.relay.in_flight(), 2);
        drop(hand);
    }

    #[test]
    fn a_relay_of_another_protocol_version_or_none_ends_the_link() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        assert!(relay.take(&[ALIVE, PROTOCOL]).is_none());
        assert!(matches!(relay.take(&[ALIVE, PROTOCOL + 1]), Some(Failure::Version(Some(version))) if version == PROTOCOL + 1));
        assert!(matches!(relay.take(&[ALIVE]), Some(Failure::Version(None))));
    }

    static DEPTHS_LOGGED: AtomicU32 = AtomicU32::new(0);

    fn count_depths(text: &str) {
        if text.contains("sets the depth") {
            DEPTHS_LOGGED.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn a_depth_given_again_is_logged_once_and_more_past_the_step_run_than_the_turns_in_flight_end_the_link() {
        let relay: &'static Relay = Box::leak(Box::new(Relay::new("127.0.0.1:1".into(), Duration::from_secs(5), 0, count_depths)));
        relay.match_started(0, 0b1);
        for _ in 0..KEPT_STEPS {
            assert!(relay.direct(u32::MAX, 2).is_none());
        }
        assert_eq!((lock(&relay.game).directives.len(), DEPTHS_LOGGED.load(Relaxed)), (KEPT_STEPS, 1));
        assert!(matches!(relay.direct(u32::MAX, 3), Some(Failure::Broken(_))));
    }

    #[test]
    fn the_depth_set_for_the_game_comes_before_the_relays_and_that_before_the_games_own() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        relay.match_started(0, 0b1);
        assert_eq!(relay.depth(3), 3);
        relay.direct(0, 6);
        assert_eq!(relay.depth(3), 3);
        lock(&relay.game).step(0, step(&[(0, b"a")]), NO_STEP, 0);
        relay.send_turn(b"a");
        relay.serve(|_, _| {}).unwrap();
        assert_eq!(relay.depth(3), 6);
        relay.depth.store(1, Relaxed);
        assert_eq!(relay.depth(3), 1);
        relay.depth.store(0, Relaxed);
        relay.direct(0, 0);
        assert_eq!(relay.depth(3), 3);
        assert!(matches!(relay.direct(0, SYNC_RECORDS), Some(Failure::Broken(_))));
        assert_eq!(relay.depth(3), 3);
        let configured: &'static Relay = Box::leak(Box::new(Relay::new(relay.address.clone(), Duration::from_secs(5), 2, quiet)));
        configured.depth.store(7, Relaxed);
        configured.match_started(0, 0b1);
        assert_eq!(configured.depth(3), 2);
    }

    #[test]
    fn the_relays_frames_after_a_rejoin_hold_in_the_order_sent_and_a_depth_sent_again_ends_the_same() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        relay.match_started(0, 0b11);
        for _ in 0..8 {
            relay.send_turn(b"t");
        }
        relay.direct(3, 4);
        for turn in 0..5 {
            lock(&relay.game).step(turn, step(&[(0, b"t"), (1, b"u")]), NO_STEP, 0);
            relay.serve(|_, _| {}).unwrap();
        }
        relay.direct(5, 1);
        assert_eq!(relay.depth(2), 4);
        let two = |turn: u32| [&[STEP][..], &turn.to_le_bytes(), &[2, 0, 1, 0, b't', 1, 1, 0, b'u']].concat();
        let answering = std::thread::spawn(move || {
            let mut relay_side = peer(&listener);
            let request = read(&mut relay_side);
            send(&mut relay_side, &[ACCEPTED]);
            send(&mut relay_side, &two(5));
            send(&mut relay_side, &[DEPART, 1, LEFT, 6, 0, 0, 0]);
            send(&mut relay_side, &depth_frame(0, 5, 1));
            send(&mut relay_side, &[&[STEP][..], &6u32.to_le_bytes(), &[1, 0, 1, 0, b't']].concat());
            (request, relay_side)
        });
        let Attempt::Joined(mut frames) = relay.try_attach(1) else {
            panic!("the rejoin was not taken");
        };
        let (request, _relay_side) = answering.join().unwrap();
        assert_eq!(request, [&[REJOIN, 0, 0b11, 0][..], &4u32.to_le_bytes()].concat());
        for _ in 0..4 {
            let payload = read(&mut frames);
            assert!(relay.take(&payload).is_none());
        }
        relay.serve(|_, _| {}).unwrap();
        assert_eq!(relay.depth(2), 1);
        let mut expected = [0; SLOTS];
        expected[1] = LEFT;
        assert_eq!(relay.serve(|_, _| {}), Some(expected));
        assert_eq!((relay.depth(2), lock(&relay.game).directives.len()), (1, 0));
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn peers_frame(peers: &[(u8, u32, u32, u8)]) -> Vec<u8> {
        let mut frame = vec![PEERS, peers.len() as u8];
        for &(slot, late, rtt, state) in peers {
            frame.extend_from_slice(&[&[slot][..], &late.to_le_bytes(), &rtt.to_le_bytes(), &[state]].concat());
        }
        frame
    }

    #[test]
    fn the_relays_echo_and_peer_report_are_read_and_a_short_one_is_not() {
        let echo = [&[ECHO][..], &7u32.to_le_bytes(), &123_456u64.to_le_bytes()].concat();
        assert_eq!(parse(&echo), Some(Incoming::Echo(123_456)));
        assert_eq!(parse(&echo[..12]), None);
        let peers = peers_frame(&[(0, 5, 200_000, 1), (3, u32::MAX, u32::MAX, 0)]);
        assert_eq!(parse(&peers), Some(Incoming::Peers(vec![(0, 5, 200_000, 1), (3, u32::MAX, u32::MAX, 0)])));
        assert_eq!(parse(&peers[..peers.len() - 1]), None);
        assert_eq!(parse(&[PEERS, 0]), Some(Incoming::Peers(Vec::new())));
    }

    #[test]
    fn the_round_trip_is_the_time_a_ping_takes_to_come_back_and_a_relay_that_takes_it_is_told() {
        let (game, hand, stepping) = started_match(2);
        let relay = game.relay;
        wait_until("no round trip was taken", || relay.measure.rtt_us.load(Relaxed) != u32::MAX);
        let rtt = relay.measure.rtt_us.load(Relaxed);
        assert!(rtt < 1_000_000);
        assert_eq!(relay.measured().own.rtt_us, rtt);
        drop(hand);
        let frames = stepping.join().unwrap();
        let ping_at = frames.iter().position(|frame| frame[0] == PING).expect("a ping");
        let report = frames.iter().find(|frame| frame[0] == REPORT).expect("a report");
        assert_eq!(report.len(), 5);
        assert_eq!(u32::from_le_bytes(report[1..].try_into().unwrap()), rtt);
        assert!(frames[ping_at..].iter().any(|frame| frame[0] == REPORT));
        relay.cut();
        assert_eq!(relay.measure.rtt_us.load(Relaxed), u32::MAX);
    }

    #[test]
    fn a_ping_goes_out_once_a_second_however_often_the_relay_says_it_is_alive() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        relay.start();
        let mut relay_side = peer(&listener);
        connected(relay);
        for _ in 0..5 {
            relay.take(&[ALIVE, PROTOCOL]);
        }
        assert_eq!(read(&mut relay_side)[0], PING);
        relay_side.stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        assert!(relay_side.next().unwrap().is_none());
        std::thread::sleep(PING_EVERY);
        relay.take(&[ALIVE, PROTOCOL]);
        assert_eq!(relay_side.next().unwrap().unwrap()[0], PING);
    }

    #[test]
    fn the_peers_the_relay_names_are_kept_and_cleared_with_the_match() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 1, 0b111);
        relay.match_started(1, 0b111);
        assert_eq!(relay.measured().named, 0);
        relay.take(&peers_frame(&[(0, 0, 90_000, 1), (1, 3_000, 200_000, 1), (2, u32::MAX, u32::MAX, 0), (40, 1, 2, 3)]));
        let measured = relay.measured();
        assert_eq!(measured.named, 0b111);
        assert_eq!(measured.peers[1], NetPeer { late_us: 3_000, rtt_us: 200_000, state: 1 });
        assert_eq!(measured.peers[0].rtt_us, 90_000);
        assert_eq!(measured.peers[2], NetPeer { late_us: u32::MAX, rtt_us: u32::MAX, state: 0 });
        relay.take(&peers_frame(&[(0, 8, 9, 2)]));
        assert_eq!(relay.measured().named, 0b1);
        relay.match_started(1, 0b111);
        assert_eq!(relay.measured().named, 0);
    }

    #[test]
    fn a_game_that_waits_for_a_step_counts_the_wait_and_the_slack_goes_negative() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        relay.match_started(0, 0b1);
        let deliver = |number: u32| lock(&relay.game).step(number, step(&[(0, b"t")]), relay.last_run.load(Relaxed), relay.micros());
        let own = || relay.measured().own;
        deliver(0);
        assert!(relay.serve(|_, _| {}).is_some());
        assert_eq!((own().stalls, own().stall_us, own().last_stall_us), (0, 0, 0));
        assert_eq!(own().steps_run, 1);

        assert!(!relay.waiting.load(Acquire));
        assert!(relay.serve(|_, _| {}).is_none());
        assert!(relay.serve(|_, _| {}).is_none());
        assert!(relay.waiting.load(Acquire));
        std::thread::sleep(Duration::from_millis(30));
        deliver(1);
        assert!(relay.serve(|_, _| {}).is_some());
        assert!(!relay.waiting.load(Acquire));
        let waited = own();
        assert_eq!((waited.stalls, waited.steps_run), (1, 2));
        assert!((30_000..2_000_000).contains(&waited.last_stall_us), "{}", waited.last_stall_us);
        assert_eq!(u64::from(waited.last_stall_us), waited.stall_us);
        assert!(waited.slack_us < 0 && waited.slack_us == waited.slack_min_us, "{}", waited.slack_us);

        deliver(2);
        std::thread::sleep(Duration::from_millis(20));
        assert!(relay.serve(|_, _| {}).is_some());
        let early = own();
        assert_eq!((early.stalls, early.stall_us), (1, waited.stall_us));
        assert!((20_000..2_000_000).contains(&early.slack_us), "{}", early.slack_us);
        assert_eq!(early.slack_min_us, waited.slack_us);
    }

    #[test]
    fn a_match_that_starts_counts_from_nothing_and_the_waits_for_its_first_step_are_not_counted() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b1);
        relay.match_started(0, 0b1);
        assert!(relay.serve(|_, _| {}).is_none());
        std::thread::sleep(Duration::from_millis(5));
        lock(&relay.game).step(0, step(&[(0, b"t")]), NO_STEP, relay.micros());
        assert!(relay.serve(|_, _| {}).is_some());
        let own = relay.measured().own;
        assert_eq!((own.stalls, own.stall_us, own.last_stall_us, own.slack_us, own.slack_min_us), (0, 0, 0, i32::MIN, i32::MIN));
        relay.measure.stalls.store(4, Relaxed);
        relay.match_started(0, 0b1);
        assert_eq!(relay.measured().own.stalls, 0);
    }

    #[test]
    fn the_table_shows_the_link_always_and_the_match_values_only_while_the_relay_carries_one() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 2, 0b1);
        let outside = relay.measured();
        assert_eq!(
            (outside.own.link, outside.own.slot, outside.own.in_flight, outside.own.steps_run),
            (link::CONNECTING, u8::MAX, u32::MAX, u32::MAX)
        );
        assert_eq!((outside.own.depth, outside.own.depth_source, outside.own.stalls, outside.named), (u32::MAX, u8::MAX, u32::MAX, 0));
        relay.match_started(0, 0b1);
        relay.send_turn(b"a");
        relay.send_turn(b"b");
        let own = relay.measured().own;
        assert_eq!((own.slot, own.in_flight, own.steps_run, own.stalls), (0, 2, 0, 0));
        assert_eq!((own.depth, own.depth_source), (u32::MAX, u8::MAX));
        relay.direct(0, 3);
        lock(&relay.game).step(0, step(&[(0, b"a")]), NO_STEP, 0);
        relay.serve(|_, _| {});
        let directed = relay.measured().own;
        assert_eq!((directed.depth, directed.depth_source), (3, depth_source::RELAY));
        relay.depth.store(1, Relaxed);
        let program = relay.measured().own;
        assert_eq!((program.depth, program.depth_source), (1, depth_source::PROGRAM));
        relay.depth.store(0, Relaxed);
        relay.direct(0, 0);
        assert_eq!(relay.measured().own.depth, u32::MAX);
        relay.running.store(false, Relaxed);
        assert_eq!(relay.measured().own.steps_run, u32::MAX);
    }

    static SILENCE_LOGGED: AtomicBool = AtomicBool::new(false);

    fn note_silence(text: &str) {
        if text.contains("sent nothing") {
            SILENCE_LOGGED.store(true, Release);
        }
    }

    #[test]
    fn a_relay_that_goes_silent_with_its_connection_open_ends_the_link() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let silence = Duration::from_millis(300);
        let relay: &'static Relay = Box::leak(Box::new(Relay::new(listener.local_addr().unwrap().to_string(), silence, 0, note_silence)));
        relay.start();
        let mut relay_side = peer(&listener);
        connected(relay);
        let started = Instant::now();
        for _ in 0..3 {
            std::thread::sleep(silence / 2);
            send(&mut relay_side, &[ALIVE, PROTOCOL]);
        }
        assert!(!SILENCE_LOGGED.load(Acquire));
        while !SILENCE_LOGGED.load(Acquire) {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(started.elapsed() >= silence * 3 / 2 + silence / 2);
        peer(&listener);
    }

    #[test]
    fn the_first_connection_is_made_on_the_link_thread_and_the_link_is_absent_until_then() {
        let relay: &'static Relay = Box::leak(Box::new(Relay::new("192.0.2.1:9".into(), Duration::from_secs(5), 0, quiet)));
        let started = Instant::now();
        relay.start();
        assert!(started.elapsed() < Duration::from_millis(100));
        assert_eq!(relay.link.load(Acquire), link::CONNECTING);
        relay.match_started(0, 0b11);
        relay.send_turn(b"t");
        assert!(lock(&relay.out).pending.is_empty());
    }

    #[test]
    fn a_relay_that_listens_is_connected() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        assert!(connect(&address, Duration::from_secs(5)).is_ok());
        assert!(listener.accept().is_ok());
    }

    #[test]
    fn a_relay_that_refuses_the_connection_is_reported_at_once() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let started = Instant::now();
        let error = connect(&format!("127.0.0.1:{port}"), CONNECT_TIMEOUT).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_relay_that_does_not_answer_gives_up_after_the_time() {
        // 192.0.2.0/24 is reserved for documentation and routes nowhere.
        let started = Instant::now();
        assert!(connect("192.0.2.1:9", Duration::from_millis(300)).is_err());
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_closed_connection_and_a_failed_one_are_told_apart() {
        let closed = std::io::Error::from(ErrorKind::UnexpectedEof);
        assert_eq!(ended(&closed), "the relay closed it");
        assert!(ended(&std::io::Error::from(ErrorKind::TimedOut)).contains("timed out"));
    }

    #[test]
    fn a_relay_that_stops_reading_holds_up_no_turn_and_its_connection_is_closed_within_the_time() {
        // The loopback takes what its buffers hold, some megabytes, before a write waits for the receiver.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = relay_at(&listener, 0, 0b11);
        let frames = Frames::new(connect(&relay.address, Duration::from_secs(5)).unwrap()).unwrap();
        frames.stream.set_write_timeout(Some(Duration::from_millis(200))).unwrap();
        let _stops_reading = listener.accept().unwrap();
        let _frames = relay.attach(frames, relay.matches.load(Acquire)).unwrap();
        relay.match_started(0, 0b11);
        let turn = vec![0; u16::MAX as usize];
        let started = Instant::now();
        while lock(&relay.out).connection.is_some() {
            let sending = Instant::now();
            relay.send_turn(&turn);
            assert!(sending.elapsed() < Duration::from_millis(100), "a turn waited {:?} for the relay", sending.elapsed());
            assert!(started.elapsed() < Duration::from_secs(20), "the relay still takes everything it is handed");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(lock(&relay.out).pending.is_empty());
    }
}
