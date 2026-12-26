//! Requests to the game thread. A session that posts requests, a poster, takes a number from the block and numbers its
//! own requests from 1; a request's id is the two. It sends the id and the request as one message to the game's request
//! mailslot, which takes whole messages of any length from any number of processes in the order they come, so a poster
//! holds no place, one that stops leaves nothing half sent, and the game gets each poster's requests in the order it
//! numbered them. The game takes only a poster's next number, gives the request a result of the game's results mapping,
//! which it holds until it ends, and then counts it taken for its poster: an id no result holds was taken and its outcome
//! gave way exactly when its number is at most its poster's count. A poster holds a mark of its own
//! (`request_poster_name`) while it is open. An ended outcome is kept while its poster is open and no session read it: it
//! gives its result to a newer request only once it was read, or its poster closed, and more than `ENDED_KEPT` such
//! outcomes are kept, the one that ended first giving way first. A read is a reader's first lookup of the ended outcome,
//! by any session, and marks the result's id with `READ`. When no result can be given, or a poster's count has no place,
//! the game makes the mapping of a later generation, at least twice as large, copies the results and counts into it and
//! names its generation in the block; a reader that held the old one opens the new one. Without memory for it the request
//! waits, not taken, until a result can be given. A message longer than a result holds goes into a mapping of its own,
//! named by the request's id, that lives as long as the result. The block and the results have no pointers, so readers
//! of either pointer width see the same layout. The block is named by the game's process id alone, and a session of an
//! exited game whose id this one got may still hold it, so a starting game resets it; every other object is named by the
//! block's `instance` too, so it is only ever this game's.

use std::cell::UnsafeCell;
use std::collections::{HashMap, VecDeque};
use std::mem::size_of;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst};
use std::sync::atomic::{fence, AtomicU32, AtomicU64};

use crate::Lookup;

use bwrapi_engine::layout_of;
use bwrapi_engine::lobby::SLOTS as LOBBY_SLOTS;
use bwrapi_engine::shape::Shape;

/// Raised by hand when the protocol changes while the shape below does not.
const PROTOCOL: usize = 7;

/// Stored in the block by the game and compared by a poster: any change of a size, a field place or a count of the block or of a result makes it differ.
pub const REQUESTS_VERSION: u32 = Shape::START
    .number(PROTOCOL)
    .numbers(&[FIRST_RESULTS, FIRST_POSTERS, ENDED_KEPT, HELD_MESSAGE_BYTES, LOBBY_SLOTS, NUMBERS])
    .numbers(&[ROSTER_SEATS, SEAT_NAME_BYTES])
    .numbers(layout_of!(Roster: seed, subtype, latency, local, count, seats))
    .numbers(layout_of!(Seat: kind, slot, storm, race, name))
    .numbers(layout_of!(ResultSlot: id, state, length, message))
    .numbers(layout_of!(RequestsBlock: version, lobby_state, instance, posters, generation, slots))
    .version();

const WRITING: u64 = 1 << 63;
const READ: u64 = 1 << 62;
const MARKS: u64 = WRITING | READ;

/// The highest poster number: an id holds it below the marks of a result's id word.
pub const LAST_POSTER: u32 = (1 << 30) - 1;

/// The results of the first generation; each next generation holds twice as many.
const FIRST_RESULTS: usize = 128;
/// The posters whose count the first generation holds; each next generation holds twice as many.
const FIRST_POSTERS: usize = 1024;
/// The read outcomes and those of closed posters kept at least: one gives its result to a new request only while more
/// than this many are kept.
pub const ENDED_KEPT: usize = 64;
/// The bytes of a message a result holds itself; a longer one is in its own mapping.
pub const HELD_MESSAGE_BYTES: usize = 256;

pub mod kind {
    pub const CREATE: u32 = 1;
    pub const SET_SLOT: u32 = 2;
    pub const START: u32 = 3;
    pub const CANCEL: u32 = 4;
    pub const READ_FILE: u32 = 5;
    pub const SAVE: u32 = 6;
    pub const PRESS: u32 = 7;
    pub const SELECT: u32 = 8;
    pub const MOVE: u32 = 9;
    pub const CONFIG: u32 = 10;
    pub const MATCH: u32 = 11;
}

pub mod state {
    pub const PENDING: u32 = 0;
    pub const OK: u32 = 1;
    pub const FAILED: u32 = 2;
}

pub mod lobby_state {
    pub const NONE: u32 = 0;
    pub const SETTING_UP: u32 = 1;
    pub const READY: u32 = 2;
    pub const STARTING: u32 = 3;
}

/// `Request::visibility` of a Battle.net host's game.
pub mod visibility {
    pub const PUBLIC: u32 = 0;
    pub const PRIVATE: u32 = 1;
}

pub mod network {
    pub const SINGLE_PLAYER: u32 = 1;
    pub const LAN_HOST: u32 = 2;
    pub const LAN_JOIN: u32 = 3;
    pub const BATTLE_NET_HOST: u32 = 4;
    pub const BATTLE_NET_JOIN: u32 = 5;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub kind: u32,
    pub network: u32,
    pub game_type: u32,
    pub slot: u32,
    pub slot_kind: u32,
    pub race: u32,
    pub index: u32,
    pub visibility: u32,
    pub turn_rate: u32,
    pub roster: Roster,
    pub map: Vec<u8>,
    pub game: Vec<u8>,
    pub path: Vec<u8>,
    pub password: Vec<u8>,
}

/// Seats a match request names: its people and computers in their player slots, and its observers in their observer slots.
pub const ROSTER_SEATS: usize = bwrapi_engine::lobby::SLOTS;
/// The game's player name: 24 bytes and a NUL.
pub const SEAT_NAME_BYTES: usize = 25;

/// A seat of a match request. `kind` is the game's slot type (`HUMAN`, `COMPUTER` or `OBSERVER`), `slot` the player slot
/// or the observer slot, `storm` the network id of a person, `race` the game's race number.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub kind: u8,
    pub slot: u8,
    pub storm: u8,
    pub race: u8,
    pub name: [u8; SEAT_NAME_BYTES],
}

/// The rest of a match request: the game type's subtype, the seed, the latency setting, the local person's storm id and
/// the first `count` seats.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roster {
    pub seed: u32,
    pub subtype: u32,
    pub latency: u32,
    pub local: u32,
    pub count: u32,
    pub seats: [Seat; ROSTER_SEATS],
}

// A roster is sent as its bytes, so it has no padding.
const _: () = assert!(size_of::<Seat>() == 4 + SEAT_NAME_BYTES);
const _: () = assert!(size_of::<Roster>() == 5 * 4 + ROSTER_SEATS * size_of::<Seat>());

impl Roster {
    pub const EMPTY: Self = Self {
        seed: 0,
        subtype: 0,
        latency: 0,
        local: 0,
        count: 0,
        seats: [Seat { kind: 0, slot: 0, storm: 0, race: 0, name: [0; SEAT_NAME_BYTES] }; ROSTER_SEATS],
    };

    pub fn seats(&self) -> &[Seat] {
        &self.seats[..(self.count as usize).min(ROSTER_SEATS)]
    }
}

impl Request {
    pub fn new(kind: u32) -> Self {
        Self {
            kind,
            network: 0,
            game_type: 0,
            slot: 0,
            slot_kind: 0,
            race: 0,
            index: 0,
            visibility: 0,
            turn_rate: 0,
            roster: Roster::EMPTY,
            map: Vec::new(),
            game: Vec::new(),
            path: Vec::new(),
            password: Vec::new(),
        }
    }

    fn numbers(&self) -> [u32; NUMBERS] {
        [self.kind, self.network, self.game_type, self.slot, self.slot_kind, self.race, self.index, self.visibility, self.turn_rate]
    }
}

const NUMBERS: usize = 9;

/// The id of the request `number` of `poster`.
pub fn request_id(poster: u32, number: u32) -> u64 {
    u64::from(poster) << 32 | u64::from(number)
}

fn poster_of(id: u64) -> u32 {
    (id >> 32) as u32
}

fn number_of(id: u64) -> u32 {
    id as u32
}

/// A message to the game's request mailslot: the request's id, its numbers, its roster as its bytes, then its texts, each
/// its length in bytes and its bytes.
pub fn posted(id: u64, request: &Request) -> Vec<u8> {
    let texts = [&request.map, &request.game, &request.path, &request.password];
    let mut bytes = Vec::with_capacity(8 + NUMBERS * 4 + size_of::<Roster>() + texts.iter().map(|text| 4 + text.len()).sum::<usize>());
    bytes.extend_from_slice(&id.to_le_bytes());
    for number in request.numbers() {
        bytes.extend_from_slice(&number.to_le_bytes());
    }
    bytes.extend_from_slice(unsafe { std::slice::from_raw_parts((&request.roster as *const Roster).cast::<u8>(), size_of::<Roster>()) });
    for text in texts {
        bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
        bytes.extend_from_slice(text);
    }
    bytes
}

/// `None` for a message that is no request; any bytes are a roster, since every field of it is a number.
pub fn posted_of(bytes: &[u8]) -> Option<(u64, Request)> {
    let mut rest = bytes;
    let mut take = |count: usize| -> Option<&[u8]> {
        let (taken, after) = rest.split_at_checked(count)?;
        rest = after;
        Some(taken)
    };
    let id = u64::from_le_bytes(take(8)?.try_into().ok()?);
    let mut numbers = [0u32; NUMBERS];
    for number in &mut numbers {
        *number = u32::from_le_bytes(take(4)?.try_into().ok()?);
    }
    let roster = unsafe { take(size_of::<Roster>())?.as_ptr().cast::<Roster>().read_unaligned() };
    let mut text = || -> Option<Vec<u8>> {
        let length = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        Some(take(length)?.to_vec())
    };
    let (map, game, path, password) = (text()?, text()?, text()?, text()?);
    if !rest.is_empty() {
        return None;
    }
    let [kind, network, game_type, slot, slot_kind, race, index, visibility, turn_rate] = numbers;
    Some((id, Request { kind, network, game_type, slot, slot_kind, race, index, visibility, turn_rate, roster, map, game, path, password }))
}

/// Network ids a session gives its players and observers: the players' below `PLAYER_STORM_IDS`, an observer's that plus its
/// observer slot, as the game's tables of the network players hold them.
pub const STORM_IDS: u8 = 12;
pub const PLAYER_STORM_IDS: u8 = 8;
pub const LATENCY_MAX: u32 = bwrapi_layout::packet::LATENCY_MAX as u32;
pub const TURN_RATE_MAX: u32 = bwrapi_layout::packet::TURN_RATE_MAX as u32;
/// The name field of the game's data of the game it creates, NUL included.
pub const MATCH_NAME_BYTES: usize = bwrapi_layout::setup::game_data::NAME_BYTES;

/// Why a match request is malformed, `None` when it is not: seats out of range or taken twice, ids that do not fit. What
/// the game makes of a well-formed one, and what the map holds, is the game's to tell once it runs.
pub fn match_problem(request: &Request) -> Option<String> {
    use bwrapi_layout::{race, slot_type};
    let roster = &request.roster;
    let seats = roster.seats();
    if seats.is_empty() || roster.count as usize > ROSTER_SEATS {
        return Some(format!("a match has 1 to {ROSTER_SEATS} seats"));
    }
    if roster.latency > LATENCY_MAX || request.turn_rate > TURN_RATE_MAX {
        return Some(format!("the latency is 0 to {LATENCY_MAX} and the turn rate 0 to {TURN_RATE_MAX}"));
    }
    if text_of(&request.game).len() >= MATCH_NAME_BYTES {
        return Some(format!("the game's data holds a game name of less than {MATCH_NAME_BYTES} bytes"));
    }
    let mut player_slots = 0u16;
    let mut observer_slots = 0u16;
    let mut storm_ids = 0u16;
    for (index, seat) in seats.iter().enumerate() {
        let person = matches!(seat.kind, slot_type::HUMAN | slot_type::OBSERVER);
        let named = seat.name.contains(&0) && seat.name[0] != 0;
        let problem = match seat.kind {
            slot_type::HUMAN | slot_type::COMPUTER if seat.slot >= bwrapi_engine::lobby::PLAYER_SLOTS as u8 => Some("a player slot is 0 to 7"),
            slot_type::HUMAN | slot_type::COMPUTER if player_slots & 1 << seat.slot != 0 => Some("its player slot is taken"),
            slot_type::HUMAN | slot_type::COMPUTER if ![race::ZERG, race::TERRAN, race::PROTOSS, race::RANDOM].contains(&seat.race) => {
                Some("its race is not Zerg, Terran, Protoss or Random")
            }
            slot_type::OBSERVER if seat.slot >= bwrapi_layout::bwgame::LOBBY_OBSERVER_SLOTS as u8 => Some("an observer slot is 0 to 3"),
            slot_type::OBSERVER if observer_slots & 1 << seat.slot != 0 => Some("its observer slot is taken"),
            slot_type::OBSERVER if seat.storm != PLAYER_STORM_IDS + seat.slot => Some("an observer's network id is 8 plus its observer slot"),
            slot_type::OBSERVER => None,
            slot_type::HUMAN | slot_type::COMPUTER => None,
            _ => Some("its kind is not a person or a computer"),
        }
        .or_else(|| (seat.kind == slot_type::HUMAN && seat.storm >= PLAYER_STORM_IDS).then_some("a player's storm id is 0 to 7"))
        .or_else(|| (person && storm_ids & 1 << seat.storm.min(15) != 0).then_some("its storm id is taken"))
        .or_else(|| (person && !named).then_some("a person needs a name of less than 25 bytes"));
        if let Some(problem) = problem {
            return Some(format!("seat {index}: {problem}"));
        }
        if seat.kind == slot_type::OBSERVER {
            observer_slots |= 1 << seat.slot;
        } else {
            player_slots |= 1 << seat.slot;
        }
        if person {
            storm_ids |= 1 << seat.storm;
        }
    }
    if roster.local >= u32::from(STORM_IDS) || storm_ids & 1 << roster.local == 0 {
        return Some("the local storm id is no person's of the match".to_owned());
    }
    None
}

pub fn copy_text(out: &mut [u8], text: &[u8]) {
    let length = text.len().min(out.len() - 1);
    out[..length].copy_from_slice(&text[..length]);
    out[length..].fill(0);
}

pub fn text_of(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// The game thread marks `id` with `WRITING` while it seats a request in the result and clears it after, so a reader that
/// sees the same unmarked id before and after reading the result read that request's. An outcome is written once, its
/// message before its state leaves `PENDING`, so a reader that sees it ended sees its message. A reader that read an
/// ended outcome marks `id` with `READ` while it still holds that request; seating a new one clears it. An `id` of 0 is a
/// result never used.
#[repr(C)]
pub struct ResultSlot {
    pub id: AtomicU64,
    pub state: AtomicU32,
    /// The message's whole length; it is held here up to `HELD_MESSAGE_BYTES`.
    length: AtomicU32,
    message: UnsafeCell<[u8; HELD_MESSAGE_BYTES]>,
}

const _: () = assert!(size_of::<ResultSlot>() == 16 + HELD_MESSAGE_BYTES);

// A result's message is reached only between its id stores, or after its state ended.
unsafe impl Sync for ResultSlot {}

/// A results mapping: its results, then per poster number the count of that poster's requests the game took.
#[derive(Clone, Copy)]
pub struct Generation<'a> {
    results: &'a [ResultSlot],
    taken: &'a [AtomicU32],
}

/// The bytes of the results mapping of `generation`; `None` past what an address holds.
pub fn generation_bytes(generation: u32) -> Option<usize> {
    1usize.checked_shl(generation)?.checked_mul(FIRST_RESULTS * size_of::<ResultSlot>() + FIRST_POSTERS * size_of::<AtomicU32>())
}

/// The results mapping of `generation` at `base`.
///
/// # Safety
/// `generation_bytes(generation)` is `Some`, and `base` is a mapped view of at least that many bytes that outlives the
/// generation.
pub unsafe fn generation<'a>(base: *const u8, generation: u32) -> Generation<'a> {
    let results = FIRST_RESULTS << generation;
    Generation {
        results: std::slice::from_raw_parts(base.cast(), results),
        taken: std::slice::from_raw_parts(base.add(results * size_of::<ResultSlot>()).cast(), FIRST_POSTERS << generation),
    }
}

impl Generation<'_> {
    fn taken(&self, poster: u32) -> u32 {
        self.taken.get(poster as usize).map_or(0, |taken| taken.load(Acquire))
    }

    /// The place of the result that holds `id`, and its id word as read, marked while the game seats it.
    fn holder(&self, id: u64) -> Option<(usize, u64)> {
        self.results.iter().enumerate().find_map(|(place, slot)| {
            let held = slot.id.load(Acquire);
            (held & !MARKS == id).then_some((place, held))
        })
    }
}

#[repr(C)]
pub struct RequestsBlock {
    pub version: AtomicU32,
    pub lobby_state: AtomicU32,
    /// What names the game's objects beside its process id; no other game of that id had it.
    instance: AtomicU64,
    /// The newest poster number handed to a session.
    posters: AtomicU32,
    /// The generation of the results mapping the game writes.
    generation: AtomicU32,
    /// Per lobby slot: kind in the low byte, race in the next.
    slots: [AtomicU32; LOBBY_SLOTS],
}

impl RequestsBlock {
    /// Everything a game that had the process id before left is cleared; the version is stored last.
    pub fn init(&self, instance: u64) {
        self.lobby_state.store(lobby_state::NONE, Relaxed);
        self.posters.store(0, Relaxed);
        self.generation.store(0, Relaxed);
        for slot in &self.slots {
            slot.store(0, Relaxed);
        }
        self.instance.store(instance, Relaxed);
        self.version.store(REQUESTS_VERSION, Release);
    }

    pub fn instance(&self) -> u64 {
        self.instance.load(Acquire)
    }

    /// The number of a new poster; `None` once every number was handed out.
    pub fn new_poster(&self) -> Option<u32> {
        let previous = self.posters.fetch_update(AcqRel, Acquire, |posters| (posters < LAST_POSTER).then_some(posters + 1)).ok()?;
        Some(previous + 1)
    }

    /// Whether `id` names a request a poster the block numbered may have posted.
    fn names_a_request(&self, id: u64) -> bool {
        let poster = poster_of(id);
        poster != 0 && poster <= self.posters.load(Acquire) && number_of(id) != 0
    }

    /// The state and message of the request `id`. A request the game took reads `Kept` with its state, `PENDING` with no
    /// message until it ends; one it did not take yet reads `Pending`; one it took whose outcome gave way reads `Expired`;
    /// an id no poster could have posted reads `Unknown`. An ended outcome read is marked read. `generation_of` opens the
    /// results mapping of a generation, and is asked again when the game made a newer one meanwhile. `long` reads a
    /// message longer than the result holds, of the length given, from its own mapping. `None` when the mapping the block
    /// names, or the long message of a result that still holds it, cannot be mapped.
    pub fn result<'a>(
        &self,
        mut generation_of: impl FnMut(u32) -> Option<Generation<'a>>,
        id: u64,
        mut long: impl FnMut(usize) -> Option<Vec<u8>>,
    ) -> Option<Lookup<(u32, String)>> {
        if !self.names_a_request(id) {
            return Some(Lookup::Unknown);
        }
        loop {
            let generation = self.generation.load(Acquire);
            let lookup = generation_of(generation).and_then(|results| Self::read(results, id, &mut long));
            fence(Acquire);
            if self.generation.load(SeqCst) == generation {
                return lookup;
            }
        }
    }

    /// The poster's count is loaded before the results: the game seats a request before it counts it, so a request
    /// counted and not found gave way. The read mark and the generation load after it are sequentially consistent, as
    /// the game's generation store and its loads of the old marks after it, so a mark the game's copy missed is either
    /// carried over or made again in the new generation.
    fn read(results: Generation, id: u64, long: impl FnOnce(usize) -> Option<Vec<u8>>) -> Option<Lookup<(u32, String)>> {
        let taken = results.taken(poster_of(id));
        let Some((place, held)) = results.holder(id) else {
            return Some(if number_of(id) <= taken { Lookup::Expired } else { Lookup::Pending });
        };
        if held & WRITING != 0 {
            return Some(Lookup::Pending);
        }
        let slot = &results.results[place];
        let state = slot.state.load(Acquire);
        let message = match slot.length.load(Relaxed) as usize {
            _ if state == state::PENDING => Some(Vec::new()),
            length if length <= HELD_MESSAGE_BYTES => Some(unsafe { slot.message.get().read_volatile() }[..length].to_vec()),
            length => long(length),
        };
        fence(Acquire);
        let again = slot.id.load(Relaxed);
        if again & !READ != id {
            return Some(Lookup::Expired);
        }
        let message = message?;
        if state != state::PENDING && again & READ == 0 {
            let _ = slot.id.compare_exchange(id, id | READ, SeqCst, Relaxed);
        }
        Some(Lookup::Kept((state, String::from_utf8_lossy(&message).into_owned())))
    }

    pub fn set_lobby_state(&self, value: u32) {
        self.lobby_state.store(value, Release);
    }

    pub fn set_slots(&self, view: &[(u8, u8); LOBBY_SLOTS]) {
        for (cell, (kind, race)) in self.slots.iter().zip(view) {
            cell.store(u32::from(*kind) | u32::from(*race) << 8, Relaxed);
        }
    }

    pub fn slots(&self) -> [(u8, u8); LOBBY_SLOTS] {
        std::array::from_fn(|slot| {
            let value = self.slots[slot].load(Relaxed);
            (value as u8, (value >> 8) as u8)
        })
    }
}

/// What became of a request the game took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begun {
    /// It got a result never used, or one of a new generation.
    Seated,
    /// It got the result of the request this id names, whose outcome gave way.
    Displaced(u64),
    /// No result could be given: it is to be begun again before any other request is taken.
    Waits,
}

/// The game's own account of its results: how many were ever used, which result holds each request, and the ended
/// outcomes in the order they ended. Game thread only; it stays in the game's memory.
#[derive(Default)]
pub struct Seating {
    used: usize,
    places: HashMap<u64, usize>,
    ended: VecDeque<Ended>,
    asked: Vec<(u32, bool)>,
}

/// An ended outcome a result holds: the result's place, and whether its poster was seen closed.
struct Ended {
    place: usize,
    closed: bool,
}

impl Seating {
    /// Whether `id` is the next request of a poster the block numbered: the only request of it the game takes.
    pub fn is_next(block: &RequestsBlock, results: Generation, id: u64) -> bool {
        block.names_a_request(id) && results.taken(poster_of(id)).checked_add(1) == Some(number_of(id))
    }

    /// The request `id`, the next of its poster, gets a result never used; else, while more than `ENDED_KEPT` ended
    /// outcomes were read or have a closed poster, that of the one of them that ended first; else one of the larger
    /// mapping `grow` makes for a later generation, which holds its poster's count too. `open` tells whether a poster is
    /// still open.
    pub fn begin<'a>(
        &mut self,
        block: &RequestsBlock,
        results: Generation<'a>,
        id: u64,
        open: impl FnMut(u32) -> bool,
        grow: impl FnOnce(u32) -> Option<Generation<'a>>,
    ) -> Begun {
        let poster = poster_of(id) as usize;
        if poster < results.taken.len() {
            if self.used < results.results.len() {
                self.seat(results, self.used, id);
                self.used += 1;
                return Begun::Seated;
            }
            if let Some(first) = self.first_free(results.results, open) {
                let place = self.ended.remove(first).expect("a kept outcome").place;
                let gone = results.results[place].id.load(Relaxed) & !MARKS;
                self.places.remove(&gone);
                self.seat(results, place, id);
                return Begun::Displaced(gone);
            }
        }
        let mut generation = block.generation.load(Relaxed) + 1;
        while FIRST_POSTERS << generation <= poster {
            generation += 1;
        }
        let Some(larger) = grow(generation) else { return Begun::Waits };
        for (from, to) in results.results.iter().zip(larger.results) {
            to.id.store(from.id.load(Relaxed), Relaxed);
            to.state.store(from.state.load(Relaxed), Relaxed);
            to.length.store(from.length.load(Relaxed), Relaxed);
            unsafe { to.message.get().write(from.message.get().read()) };
        }
        for (from, to) in results.taken.iter().zip(larger.taken) {
            to.store(from.load(Relaxed), Relaxed);
        }
        block.generation.store(generation, SeqCst);
        for (from, to) in results.results.iter().zip(larger.results) {
            to.id.fetch_or(from.id.load(SeqCst) & READ, Relaxed);
        }
        self.seat(larger, self.used, id);
        self.used += 1;
        Begun::Seated
    }

    /// The place in `ended` of the first outcome that was read or whose poster closed, when more than `ENDED_KEPT` of
    /// them are kept. A poster seen closed stays closed, and each other poster is asked once.
    fn first_free(&mut self, results: &[ResultSlot], mut open: impl FnMut(u32) -> bool) -> Option<usize> {
        let Self { ended, asked, .. } = self;
        asked.clear();
        let (mut first, mut free) = (None, 0);
        for (index, entry) in ended.iter_mut().enumerate() {
            let held = results[entry.place].id.load(Relaxed);
            if !entry.closed && held & READ == 0 {
                let poster = poster_of(held & !MARKS);
                entry.closed = match asked.iter().find(|(asked, _)| *asked == poster) {
                    Some(&(_, closed)) => closed,
                    None => {
                        let closed = !open(poster);
                        asked.push((poster, closed));
                        closed
                    }
                };
                if !entry.closed {
                    continue;
                }
            }
            first.get_or_insert(index);
            free += 1;
            if free > ENDED_KEPT {
                return first;
            }
        }
        None
    }

    /// The request is counted taken for its poster once a result holds it.
    fn seat(&mut self, results: Generation, place: usize, id: u64) {
        let slot = &results.results[place];
        slot.id.store(id | WRITING, Relaxed);
        fence(Release);
        slot.state.store(state::PENDING, Relaxed);
        slot.length.store(0, Relaxed);
        slot.id.store(id, Release);
        self.places.insert(id, place);
        results.taken[poster_of(id) as usize].store(number_of(id), Release);
    }

    /// Whether a result holds `id` and it has not ended.
    pub fn runs(&self, results: Generation, id: u64) -> bool {
        self.places.get(&id).is_some_and(|&place| results.results[place].state.load(Relaxed) == state::PENDING)
    }

    /// The request's first outcome is its outcome. A message longer than `HELD_MESSAGE_BYTES` is in its own mapping
    /// before this call.
    pub fn finish(&mut self, results: Generation, id: u64, outcome: u32, message: &str) {
        if !self.runs(results, id) {
            return;
        }
        let place = self.places[&id];
        let slot = &results.results[place];
        let held = &message.as_bytes()[..message.len().min(HELD_MESSAGE_BYTES)];
        unsafe { (&mut *slot.message.get())[..held.len()].copy_from_slice(held) };
        slot.length.store(message.len() as u32, Relaxed);
        slot.state.store(outcome, Release);
        self.ended.push_back(Ended { place, closed: false });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_travels_whole_as_its_bytes() {
        let mut request = Request::new(kind::MATCH);
        request.slot = 7;
        request.turn_rate = 24;
        request.map = vec![0xa5; 40_000];
        request.password = b"pw".to_vec();
        request.roster.seats[11].name[24] = 9;
        let id = request_id(LAST_POSTER, u32::MAX);
        let bytes = posted(id, &request);
        assert_eq!(posted_of(&bytes), Some((id, request)));
        assert_eq!(posted_of(&bytes[..bytes.len() - 1]), None);
        assert_eq!(posted_of(&[bytes.as_slice(), &[0]].concat()), None);
    }

    /// Zeroed memory of the results mapping of a generation.
    struct Mapping {
        base: *mut u8,
        layout: std::alloc::Layout,
    }

    impl Mapping {
        fn new(generation: u32) -> Self {
            let layout = std::alloc::Layout::from_size_align(generation_bytes(generation).unwrap(), 8).unwrap();
            Self { base: unsafe { std::alloc::alloc_zeroed(layout) }, layout }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            unsafe { std::alloc::dealloc(self.base, self.layout) };
        }
    }

    unsafe impl Send for Mapping {}
    unsafe impl Sync for Mapping {}

    /// The block, the results of each generation the game may make, and per poster the number of its last request.
    struct Game {
        block: Box<RequestsBlock>,
        generations: Vec<Mapping>,
        seating: std::sync::Mutex<Seating>,
        closed: std::sync::Mutex<Vec<u32>>,
        numbered: std::sync::Mutex<HashMap<u32, u32>>,
        poster: u32,
    }

    impl Game {
        fn new(generations: u32) -> Self {
            let block = unsafe { Box::from_raw(std::alloc::alloc_zeroed(std::alloc::Layout::new::<RequestsBlock>()).cast::<RequestsBlock>()) };
            block.init(1);
            let poster = block.new_poster().unwrap();
            Self {
                block,
                generations: (0..generations).map(Mapping::new).collect(),
                seating: Default::default(),
                closed: Default::default(),
                numbered: Default::default(),
                poster,
            }
        }

        fn results(&self, generation: u32) -> Option<Generation<'_>> {
            self.generations.get(generation as usize).map(|mapping| unsafe { super::generation(mapping.base, generation) })
        }

        fn current(&self) -> Generation<'_> {
            self.results(self.block.generation.load(Acquire)).unwrap()
        }

        /// The id of the next request of `poster`, which it has not sent yet.
        fn number(&self, poster: u32) -> u64 {
            let mut numbered = self.numbered.lock().unwrap();
            let number = numbered.entry(poster).or_default();
            *number += 1;
            request_id(poster, *number)
        }

        fn begin(&self, id: u64) -> Begun {
            let closed = self.closed.lock().unwrap();
            let open = |poster| !closed.contains(&poster);
            let current = self.current();
            assert!(Seating::is_next(&self.block, current, id));
            self.seating.lock().unwrap().begin(&self.block, current, id, open, |generation| self.results(generation))
        }

        fn start_of(&self, poster: u32) -> u64 {
            let id = self.number(poster);
            assert_ne!(self.begin(id), Begun::Waits);
            id
        }

        fn start(&self) -> u64 {
            self.start_of(self.poster)
        }

        fn close(&self, poster: u32) {
            self.closed.lock().unwrap().push(poster);
        }

        fn finish(&self, id: u64, outcome: u32, message: &str) {
            self.seating.lock().unwrap().finish(self.current(), id, outcome, message);
        }

        fn result(&self, id: u64) -> Lookup<(u32, String)> {
            self.block.result(|generation| self.results(generation), id, |_| None).unwrap()
        }
    }

    fn kept(state: u32, message: &str) -> Lookup<(u32, String)> {
        Lookup::Kept((state, message.to_owned()))
    }

    #[test]
    fn an_id_is_pending_until_taken_and_kept_once_it_ends() {
        let game = Game::new(1);
        let (first, second) = (game.number(game.poster), game.number(game.poster));
        assert_eq!(game.result(second), Lookup::Pending);
        assert!(!Seating::is_next(&game.block, game.current(), second), "a poster's requests are taken in its order");
        assert_eq!(game.begin(first), Begun::Seated);
        assert_eq!(game.begin(second), Begun::Seated);
        assert_eq!(game.result(first), kept(state::PENDING, ""));
        game.finish(second, state::FAILED, "no lobby is open");
        assert_eq!(game.result(second), kept(state::FAILED, "no lobby is open"));
        game.finish(second, state::OK, "");
        assert_eq!(game.result(second), kept(state::FAILED, "no lobby is open"), "the first outcome stays");
    }

    #[test]
    fn only_ids_a_numbered_poster_may_have_posted_name_a_request() {
        let game = Game::new(1);
        let id = game.start();
        let next_poster = request_id(game.poster + 1, 1);
        for unknown in [0, 1, request_id(game.poster, 0), next_poster, request_id(LAST_POSTER, 1)] {
            assert_eq!(game.result(unknown), Lookup::Unknown, "{unknown:#x}");
        }
        for not_next in [0, id, request_id(game.poster, 3), next_poster, id | READ] {
            assert!(!Seating::is_next(&game.block, game.current(), not_next), "{not_next:#x}");
        }
        assert!(Seating::is_next(&game.block, game.current(), id + 1));
        assert!(game.block.new_poster().is_some_and(|poster| Seating::is_next(&game.block, game.current(), request_id(poster, 1))));
    }

    #[test]
    fn a_reset_block_names_nothing_of_the_game_that_held_it_before() {
        let game = Game::new(2);
        let old: Vec<u64> = (0..FIRST_RESULTS + 1).map(|_| game.start()).collect();
        assert_eq!(game.block.generation.load(Acquire), 1);
        game.block.init(2);
        assert_eq!((game.block.instance(), game.block.generation.load(Acquire)), (2, 0));
        for &id in &old {
            assert_eq!(game.result(id), Lookup::Unknown);
        }
        assert_eq!(game.block.new_poster(), Some(1));
    }

    #[test]
    fn a_request_not_taken_yet_reads_pending_however_many_outcomes_give_way_and_does_not_hold_them() {
        let game = Game::new(2);
        let late = game.block.new_poster().unwrap();
        let unsent = game.number(late);
        for _ in 0..FIRST_RESULTS * 3 {
            let id = game.start();
            game.finish(id, state::OK, "");
            assert_eq!(game.result(id), kept(state::OK, ""));
            assert_eq!(game.result(unsent), Lookup::Pending);
        }
        assert_eq!(game.block.generation.load(Acquire), 0, "an id no poster sent holds no result back");
        assert_eq!(game.begin(unsent), Begun::Displaced(request_id(game.poster, (FIRST_RESULTS * 2 + 1) as u32)));
        assert_eq!(game.result(unsent), kept(state::PENDING, ""));
    }

    #[test]
    fn a_request_that_runs_keeps_its_result_however_many_end_after_it_began() {
        let game = Game::new(2);
        let long = game.start();
        for _ in 0..FIRST_RESULTS * 3 {
            let short = game.start();
            game.finish(short, state::OK, "");
            assert_eq!(game.result(short), kept(state::OK, ""));
            assert_eq!(game.result(long), kept(state::PENDING, ""));
        }
        assert_eq!(game.block.generation.load(Acquire), 0, "short requests take the results of read ones");
        game.finish(long, state::OK, "lobby ready");
        assert_eq!(game.result(long), kept(state::OK, "lobby ready"));
    }

    #[test]
    fn more_requests_than_a_generation_holds_run_at_once_and_each_ends_with_its_own_outcome() {
        let game = Game::new(4);
        let running: Vec<u64> = (0..FIRST_RESULTS * 5).map(|_| game.start()).collect();
        assert_eq!(game.block.generation.load(Acquire), 3);
        for &id in &running {
            assert_eq!(game.result(id), kept(state::PENDING, ""));
        }
        for &id in running.iter().rev() {
            game.finish(id, if id % 2 == 0 { state::OK } else { state::FAILED }, &id.to_string());
        }
        for &id in &running {
            assert_eq!(game.result(id), kept(if id % 2 == 0 { state::OK } else { state::FAILED }, &id.to_string()));
        }
    }

    #[test]
    fn a_poster_beyond_the_counts_a_generation_holds_gets_a_generation_that_holds_it() {
        let game = Game::new(3);
        let first = game.start();
        let posters: Vec<u32> = (0..FIRST_POSTERS * 2).map(|_| game.block.new_poster().unwrap()).collect();
        let late = game.start_of(*posters.last().unwrap());
        assert_eq!(game.block.generation.load(Acquire), 2);
        assert_eq!(game.result(first), kept(state::PENDING, ""));
        assert_eq!(game.result(late), kept(state::PENDING, ""));
        assert_eq!(game.result(request_id(posters[0], 1)), Lookup::Pending);
    }

    #[test]
    fn the_newest_ended_outcomes_stay_while_running_requests_fill_the_results() {
        let game = Game::new(4);
        let ended: Vec<u64> = (0..ENDED_KEPT)
            .map(|_| {
                let id = game.start();
                game.finish(id, state::OK, "done");
                id
            })
            .collect();
        let running: Vec<u64> = (0..FIRST_RESULTS * 3).map(|_| game.start()).collect();
        for &id in &ended {
            assert_eq!(game.result(id), kept(state::OK, "done"));
        }
        for &id in &running {
            assert_eq!(game.result(id), kept(state::PENDING, ""));
        }
    }

    #[test]
    fn read_outcomes_give_way_in_the_order_they_ended_while_more_than_ended_kept_are_read() {
        let game = Game::new(1);
        let ids: Vec<u64> = (0..FIRST_RESULTS)
            .map(|_| {
                let id = game.start();
                game.finish(id, state::OK, &id.to_string());
                id
            })
            .collect();
        for &id in ids.iter().rev() {
            assert_eq!(game.result(id), kept(state::OK, &id.to_string()));
        }
        let newer: Vec<u64> = (0..FIRST_RESULTS - ENDED_KEPT - 1).map(|_| game.start()).collect();
        assert_eq!(game.block.generation.load(Acquire), 0);
        let (gone, kept_ids) = ids.split_at(newer.len());
        for &id in gone {
            assert_eq!(game.result(id), Lookup::Expired);
        }
        for &id in kept_ids {
            assert_eq!(game.result(id), kept(state::OK, &id.to_string()));
        }
        assert_eq!(game.result(newer.last().unwrap() + 1), Lookup::Pending);
    }

    #[test]
    fn a_poster_reads_every_outcome_of_however_many_requests_while_others_end_and_are_read() {
        let game = Game::new(4);
        let other = game.block.new_poster().unwrap();
        let mut posted = Vec::new();
        for round in 0..900u32 {
            let id = game.start();
            game.finish(id, if id.is_multiple_of(3) { state::FAILED } else { state::OK }, &id.to_string());
            posted.push(id);
            if round.is_multiple_of(2) {
                let id = game.start_of(other);
                game.finish(id, state::OK, "");
                assert_eq!(game.result(id), kept(state::OK, ""));
            }
        }
        for &id in &posted {
            assert_eq!(game.result(id), kept(if id.is_multiple_of(3) { state::FAILED } else { state::OK }, &id.to_string()));
        }
        assert_eq!(game.block.generation.load(Acquire), 3);
    }

    #[test]
    fn unread_outcomes_of_a_closed_poster_give_way_and_those_of_an_open_one_stay() {
        let game = Game::new(2);
        let closing = game.block.new_poster().unwrap();
        let ended = |poster| {
            let id = game.start_of(poster);
            game.finish(id, state::OK, "done");
            id
        };
        let open: Vec<u64> = (0..FIRST_RESULTS / 4).map(|_| ended(game.poster)).collect();
        let closed: Vec<u64> = (0..FIRST_RESULTS * 3 / 4).map(|_| ended(closing)).collect();
        game.close(closing);
        let newer: Vec<u64> = (0..closed.len() - ENDED_KEPT).map(|_| game.start()).collect();
        assert_eq!(game.block.generation.load(Acquire), 0, "the closed poster's outcomes gave their results");
        let (gone, kept_ids) = closed.split_at(newer.len());
        game.start();
        assert_eq!(game.block.generation.load(Acquire), 1, "no more than ENDED_KEPT can be given, so the results grow");
        for &id in gone {
            assert_eq!(game.result(id), Lookup::Expired);
        }
        for &id in kept_ids.iter().chain(&open) {
            assert_eq!(game.result(id), kept(state::OK, "done"));
        }
    }

    #[test]
    fn without_a_larger_mapping_a_request_waits_and_every_kept_outcome_stays() {
        let game = Game::new(1);
        let ended: Vec<u64> = (0..FIRST_RESULTS)
            .map(|_| {
                let id = game.start();
                game.finish(id, state::OK, "unread");
                id
            })
            .collect();
        let next = game.number(game.poster);
        assert_eq!(game.begin(next), Begun::Waits);
        assert_eq!(game.result(next), Lookup::Pending);
        for &id in &ended[..ENDED_KEPT] {
            assert_eq!(game.result(id), kept(state::OK, "unread"));
        }
        assert_eq!(game.begin(next), Begun::Waits, "read, they are no more than ENDED_KEPT");
        for &id in &ended[ENDED_KEPT..] {
            assert_eq!(game.result(id), kept(state::OK, "unread"));
        }
        assert_eq!(game.begin(next), Begun::Displaced(ended[0]));
        assert_eq!(game.result(next), kept(state::PENDING, ""));
        assert_eq!(game.result(ended[0]), Lookup::Expired);
    }

    #[test]
    fn a_long_request_keeps_its_outcome_until_it_is_read_however_many_end_and_are_read_after_it() {
        let game = Game::new(1);
        let long = game.start();
        let _running: Vec<u64> = (0..FIRST_RESULTS - 2 - ENDED_KEPT).map(|_| game.start()).collect();
        let short = || {
            let id = game.start();
            game.finish(id, state::OK, "short");
            assert_eq!(game.result(id), kept(state::OK, "short"));
        };
        (0..ENDED_KEPT * 2).for_each(|_| short());
        game.finish(long, state::OK, "long");
        (0..FIRST_RESULTS * 3).for_each(|_| short());
        assert_eq!(game.result(long), kept(state::OK, "long"));
        short();
        assert_eq!(game.result(long), Lookup::Expired, "read, it ended before every other read outcome");
    }

    #[test]
    fn a_result_reads_only_whole_outcomes_of_its_own_request_while_its_slot_is_given_again() {
        let game = Game::new(1);
        let ended = AtomicU64::new(0);
        let done = std::sync::atomic::AtomicBool::new(false);
        let message = |id: u64| id.to_string().repeat(HELD_MESSAGE_BYTES / 20);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _done = Done(&done);
                for _ in 0..100_000 {
                    let id = game.start();
                    game.finish(id, state::OK, &message(id));
                    assert_eq!(game.result(id), kept(state::OK, &message(id)));
                    ended.store(id, Release);
                }
            });
            while !done.load(Acquire) {
                let last = ended.load(Acquire);
                for id in [last.saturating_sub(FIRST_RESULTS as u64), last, last + 1] {
                    match game.result(id) {
                        Lookup::Kept((state::PENDING, text)) => assert_eq!(text, ""),
                        Lookup::Kept(outcome) => assert_eq!(outcome, (state::OK, message(id))),
                        Lookup::Pending | Lookup::Expired | Lookup::Unknown => {}
                    }
                }
            }
        });
    }

    #[test]
    fn a_reader_follows_the_results_into_each_new_generation() {
        let game = Game::new(5);
        let ended = AtomicU64::new(0);
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _done = Done(&done);
                for round in [FIRST_RESULTS, FIRST_RESULTS * 3, FIRST_RESULTS * 5] {
                    let running: Vec<u64> = (0..round).map(|_| game.start()).collect();
                    for id in running {
                        game.finish(id, state::OK, &id.to_string());
                        ended.store(id, Release);
                    }
                }
            });
            while !done.load(Acquire) {
                let numbered = *game.numbered.lock().unwrap().get(&game.poster).unwrap_or(&0);
                for id in (1..=numbered).map(|number| request_id(game.poster, number)) {
                    match game.result(id) {
                        Lookup::Kept((state::PENDING, _)) | Lookup::Pending => {}
                        Lookup::Kept(kept) => assert_eq!(kept, (state::OK, id.to_string())),
                        Lookup::Expired => assert!(id <= ended.load(Acquire), "request {id} expired while it ran"),
                        Lookup::Unknown => panic!("request {id} was numbered"),
                    }
                }
            }
        });
        assert!((3..=4).contains(&game.block.generation.load(Acquire)), "the outcomes the reader did not read yet stay");
    }

    /// Ends a reader's loop however the game's thread ends.
    struct Done<'a>(&'a std::sync::atomic::AtomicBool);

    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Release);
        }
    }

    #[test]
    fn a_message_longer_than_a_result_holds_is_read_whole_from_its_own_place() {
        let game = Game::new(1);
        let id = game.start();
        let long = "x".repeat(HELD_MESSAGE_BYTES + 1);
        game.finish(id, state::FAILED, &long);
        let read = game.block.result(|generation| game.results(generation), id, |length| Some(vec![b'x'; length]));
        assert_eq!(read, Some(Lookup::Kept((state::FAILED, long))));
        assert_eq!(game.block.result(|generation| game.results(generation), id, |_| None), None, "held, it cannot be read");
        assert_eq!(game.block.result(|_| None, id, |_| None), None, "the results cannot be mapped");
    }

    #[test]
    fn text_is_cut_to_fit_and_ends_with_a_nul() {
        let mut out = [1u8; 8];
        copy_text(&mut out, b"0123456789");
        assert_eq!(&out, b"0123456\0");
        assert_eq!(text_of(&out), "0123456");
    }

    fn seat(kind: u8, slot: u8, storm: u8, name: &str) -> Seat {
        let mut seat = Seat { kind, slot, storm, race: 1, name: [0; SEAT_NAME_BYTES] };
        seat.name[..name.len()].copy_from_slice(name.as_bytes());
        seat
    }

    fn roster(seats: &[Seat], local: u32) -> Request {
        let mut request = Request::new(kind::MATCH);
        request.roster.count = seats.len() as u32;
        request.roster.seats[..seats.len()].copy_from_slice(seats);
        request.roster.local = local;
        request
    }

    #[test]
    fn a_match_seats_people_and_computers_once_each() {
        use bwrapi_layout::slot_type::{COMPUTER, HUMAN, OBSERVER, OPEN};
        let fine = [seat(HUMAN, 0, 3, "a"), seat(COMPUTER, 1, 0, ""), seat(HUMAN, 2, 4, "b")];
        assert_eq!(match_problem(&roster(&fine, 4)), None);
        let watched = [seat(HUMAN, 0, 0, "a"), seat(HUMAN, 5, 5, "b"), seat(OBSERVER, 0, 8, "c"), seat(OBSERVER, 3, 11, "d")];
        for local in [0, 5, 8, 11] {
            assert_eq!(match_problem(&roster(&watched, local)), None);
        }
        let only_watched = [seat(COMPUTER, 0, 0, ""), seat(OBSERVER, 0, 8, "c")];
        assert_eq!(match_problem(&roster(&only_watched, 8)), None, "the game tells whether it plays a match without a player");
        let cases: [(&[Seat], u32, &str); 11] = [
            (&[], 0, "a match has 1 to 12 seats"),
            (&[seat(HUMAN, 0, 0, "a"), seat(COMPUTER, 0, 0, "")], 0, "seat 1: its player slot is taken"),
            (&[seat(HUMAN, 8, 0, "a")], 0, "seat 0: a player slot is 0 to 7"),
            (&[seat(HUMAN, 0, 0, "a"), seat(OBSERVER, 4, 12, "b")], 0, "seat 1: an observer slot is 0 to 3"),
            (&[seat(HUMAN, 0, 0, "a"), seat(OBSERVER, 1, 8, "b")], 0, "seat 1: an observer's network id is 8 plus its observer slot"),
            (&[seat(HUMAN, 0, 0, "a"), seat(OBSERVER, 0, 8, "b"), seat(OBSERVER, 0, 8, "c")], 0, "seat 2: its observer slot is taken"),
            (&[seat(HUMAN, 0, 0, "a"), seat(OBSERVER, 0, 8, "")], 0, "seat 1: a person needs a name of less than 25 bytes"),
            (&[seat(HUMAN, 0, 2, "a"), seat(HUMAN, 1, 2, "b")], 2, "seat 1: its storm id is taken"),
            (&[seat(HUMAN, 0, 8, "a")], 8, "seat 0: a player's storm id is 0 to 7"),
            (&[seat(HUMAN, 0, 0, "")], 0, "seat 0: a person needs a name of less than 25 bytes"),
            (&[seat(HUMAN, 0, 0, "a"), seat(COMPUTER, 1, 1, "")], 1, "the local storm id is no person's of the match"),
        ];
        for (seats, local, problem) in cases {
            assert_eq!(match_problem(&roster(seats, local)).as_deref(), Some(problem));
        }
        let mut open = roster(&[seat(HUMAN, 0, 0, "a"), seat(OPEN, 1, 0, "")], 0);
        assert_eq!(match_problem(&open).as_deref(), Some("seat 1: its kind is not a person or a computer"));
        open.roster.count = 1;
        open.roster.latency = 3;
        assert_eq!(match_problem(&open).as_deref(), Some("the latency is 0 to 2 and the turn rate 0 to 24"));
        open.roster.seats[0].race = 3;
        open.roster.latency = 0;
        assert_eq!(match_problem(&open).as_deref(), Some("seat 0: its race is not Zerg, Terran, Protoss or Random"));
    }
}
