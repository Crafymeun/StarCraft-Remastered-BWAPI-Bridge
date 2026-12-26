//! Hooks on the game's turn transport seam: the function that sends a finished local turn and the ones that receive the
//! frame's turns and pipe the local turns to the latency depth. While a network match runs and a relay is configured, each
//! local turn goes to the relay instead of Storm, the frame's turns come back from it, and the pipe keeps the local turns
//! in flight to the depth by counting those the relay has not stepped yet; otherwise every hook calls through to the
//! original and the game plays as it did. The turns a match runs on first were sent before it began and still stand in
//! the game's own pipeline, so the game receives those its own way. Every network match takes its turns from the relay,
//! and waits while the relay is not reached. Installed only on the code-patch path (`codehook` active), whose writable
//! alias of the game image the entry jumps go through.

use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};

use bwrapi_layout::setup::UNSEATED;
use bwrapi_layout::{Cdecl, Function, Layout, LEAVE_PLAYERS};
use bwrapi_memory::{GameThreadReads, InProcessMemory, ProcessMemory, ProcessMemoryExt};

use crate::detour::{detour_game, GameDetour};
use crate::slots::Original;

static ORIGINAL_SEND: Original<Cdecl, (usize, usize), usize> = Original::new();
static ORIGINAL_RECEIVE: Original<Cdecl, (u32, u32, usize, usize, usize), u32> = Original::new();
static ORIGINAL_PIPE: Original<Cdecl, (), u32> = Original::new();
static INSTALL_TRIED: AtomicBool = AtomicBool::new(false);
static INSTALLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Stable per-player turn bytes a replaced `receive` points the game at; overwritten each call, read within the frame.
    static TURN_STORE: std::cell::RefCell<[Vec<u8>; LEAVE_PLAYERS]> = std::cell::RefCell::new(std::array::from_fn(|_| Vec::new()));
}

/// The completed local turn bytes, just before Storm. In a relayed match they go to the relay and the turn is counted
/// here, as the game's own send counts it; else through.
unsafe extern "C" fn send_hook(buf: usize, len: usize) -> usize {
    let relayed = std::panic::catch_unwind(|| {
        bridging().then(|| {
            relay::send_turn(unsafe { std::slice::from_raw_parts(buf as *const u8, len) });
            count_turn();
        })
    });
    match relayed {
        Ok(None) => ORIGINAL_SEND.function()(buf, len),
        Ok(Some(())) => 1,
        Err(_) => {
            panicked("send");
            1
        }
    }
}

/// A panic in a hook of the seam is caught at its edge; the first one is logged.
fn panicked(hook: &str) {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if !REPORTED.swap(true, Relaxed) {
        crate::bwapi::log(&format!("relay: the {hook} hook of the game's turn functions panicked; the game goes on without that call's work"));
    }
}

/// Counts the turn just sent, as the game's own sending does: the count names the turn slot of each send and receive.
fn count_turn() {
    let Some((memory, layout)) = crate::hook::game_state() else {
        return;
    };
    let count = (memory.main_module().base_address + layout.scalars.turn_send_count_offset) as *const u32;
    unsafe {
        let next = count.read_volatile().wrapping_add(1);
        (count as *mut u32).write_volatile(next);
    }
}

/// The frame's player turns. In a relayed match the arrays are filled from the relay's next step once the game's own
/// pipeline has run dry, and the game waits (0) for a step the relay has not got whole; the departures the relay set for
/// the step are applied on it. Else the original runs.
unsafe extern "C" fn receive_hook(a: u32, b: u32, c: usize, d: usize, e: usize) -> u32 {
    let relayed = std::panic::catch_unwind(|| {
        let _reads = unsafe { GameThreadReads::enter() };
        let (memory, layout) = crate::hook::game_state()?;
        if !bridging() || storm_in_flight(memory, layout) != 0 {
            return None;
        }
        let tables = Tables { turns: c, sizes: d, flags: e, ready: layout.turn_seam.turn_ready };
        let Some(departures) = relay::serve(|player, bytes| unsafe { fill_player(tables, player, bytes) }) else {
            return Some(0);
        };
        if departures.iter().any(|&departure| departure != 0) {
            apply_departures(&departures);
        }
        Some(1)
    });
    match relayed {
        Ok(Some(ready)) => ready,
        Ok(None) => ORIGINAL_RECEIVE.function()(a, b, c, d, e),
        Err(_) => {
            panicked("receive");
            0
        }
    }
}

/// Lets the local turns through to the latency depth. In a relayed match the turns in flight are the game's own still
/// in Storm and those sent to the relay past its last step run, and the depth is the one set for this game, else the
/// relay's directive, else the game's own; the original counts Storm's turns alone, which the relay's never reach.
unsafe extern "C" fn pipe_hook() -> u32 {
    match std::panic::catch_unwind(relayed_pipe) {
        Ok(Some(in_flight)) => in_flight,
        Ok(None) => ORIGINAL_PIPE.function()(),
        Err(_) => {
            panicked("pipe");
            0
        }
    }
}

fn relayed_pipe() -> Option<u32> {
    let _reads = unsafe { GameThreadReads::enter() };
    let (memory, layout) = crate::hook::game_state()?;
    if !bridging() {
        return None;
    }
    let target = relay::depth(game_depth(memory, layout));
    let flush = unsafe { layout.turn_seam.flush.at(memory.main_module().base_address) };
    let mut in_flight = storm_in_flight(memory, layout) + relay::in_flight();
    while in_flight < target {
        in_flight += 1;
        unsafe { flush() };
    }
    Some(in_flight)
}

/// The depth the game's own `pipe` keeps: its provider's turns in transit, and the latency setting once the match runs.
fn game_depth(memory: &InProcessMemory, layout: &Layout) -> u32 {
    let scalars = &layout.scalars;
    let read = |offset| memory.module_u32(offset).unwrap_or(0);
    let setting = if read(scalars.session_sync_active_offset) != 0 { read(scalars.session_latency_raw_offset) } else { 0 };
    read(scalars.session_builtin_turn_latency_offset) + setting
}

/// The local turns Storm sent and has not received back; none once the match's first turns have all run.
fn storm_in_flight(memory: &InProcessMemory, layout: &Layout) -> u32 {
    let mut count = 0;
    unsafe { layout.turn_seam.in_flight.at(memory.main_module().base_address)(&mut count) };
    count
}

/// Whether the match the relay carries waits for a step the relay has not given.
pub(crate) fn waiting() -> bool {
    relay::waiting()
}

/// What the relay link measures, for the frame's `Net` table.
pub(crate) fn measured() -> bwrapi_engine::NetInput {
    relay::measured()
}

/// Sets how far ahead this game keeps its turns for the rest of the match; 0 follows the relay and the game again.
pub(crate) fn set_depth(depth: u8) {
    relay::set_depth(depth);
}

/// The local player ended the match: from now on a step the relay cannot give is played on the local turns alone.
pub(crate) fn leaving() {
    relay::leaving();
}

/// `Some(true)`/`Some(false)` when the in-game flag could be read, `None` when it could not — kept apart so a read that
/// fails never looks like "no match" and ends the match the relay carries.
fn read_in_match() -> Option<bool> {
    let (memory, layout) = crate::hook::game_state()?;
    Some(memory.module_u32(layout.scalars.session_is_in_game_offset).ok()? != 0)
}

/// What the game thread finds: `Some(Some(frame))` in a match, `Some(None)` outside one, `None` when it cannot read.
fn found_match() -> Option<Option<u32>> {
    let (memory, layout) = crate::hook::game_state()?;
    if !read_in_match()? {
        return Some(None);
    }
    let root = layout.root(|rva, buffer| memory.read_module(rva, buffer).is_ok())?;
    Some(Some(memory.u32_at(layout.frame_address(root)?).ok()?))
}

/// Whether the relay carries the match that runs, as the game thread finds it in a call of the seam or a command: every
/// network match is carried from its first such call, whether the relay is reached or not. A call that finds no match
/// (the lobby runs the same turn functions and syncs through the game's own transport), or a match at a frame below the
/// last one found, ends the match before. A state that cannot be read leaves the answer as it was. Game thread only.
pub(crate) fn bridging() -> bool {
    let _reads = unsafe { GameThreadReads::enter() };
    match found_match() {
        Some(found) => relay::carries(found, join_relay),
        None => relay::carrying(),
    }
}

/// A game-thread pass outside the seam's calls that finds the match as a call would: a direct match's request starts in
/// the menus, so the match before it ends here even when it never left frame 0, as the next one starts at.
pub(crate) fn find_match() {
    bridging();
}

/// The slot and slots a match begun takes on the relay; `None` for one the relay does not carry. A match without
/// network players has nothing for a relay to carry.
fn join_relay() -> Option<(u8, u16)> {
    let (memory, layout) = crate::hook::game_state()?;
    if !crate::commands::in_network_match(memory, layout) {
        crate::bwapi::log("relay: this match has no network players, so its turns do not go through the relay");
        return None;
    }
    let seats = match_seats();
    if seats.is_none() {
        crate::bwapi::log("relay: the game's player table seats this game nowhere, so its turns do not go through the relay");
    }
    seats
}

/// The relay slot of the local player and the slots of the match, which the game's tables give alike in every game of
/// it. A player's slot is its network id and an observer's the row of its observer slot (8 to 11), which is also the
/// network id the game seats it by. The match's slots are the network ids the game seats a player or observer at;
/// computer players take none.
fn match_seats() -> Option<(u8, u16)> {
    use bwrapi_engine::lobby;
    let (memory, layout) = crate::hook::game_state()?;
    let row = lobby::local_slot(memory, layout)?;
    let slot = if row >= lobby::PLAYER_SLOTS { row } else { lobby::seats(memory, layout)?.get(row)?.storm as usize };
    let seated = |net: usize| memory.module_u32(layout.players.net_player_to_game + net * 4).is_ok_and(|player| player != UNSEATED);
    let slots = (0..LEAVE_PLAYERS).filter(|&net| seated(net)).fold(0u16, |slots, net| slots | 1 << net);
    Some((u8::try_from(slot).ok()?, slots))
}

fn apply_departures(departures: &[u8; LEAVE_PLAYERS]) {
    let Some((memory, layout)) = crate::hook::game_state() else {
        return;
    };
    if crate::leaves::queue(memory, &layout.leave, departures).is_some() {
        crate::leaves::apply_pending(memory, &layout.leave);
    }
}

/// The tables a replaced `receive` fills, in the shape its own receive fills them: a pointer per player, a 4-byte length
/// per player, then 4 bytes of flags per player.
#[derive(Clone, Copy)]
struct Tables {
    turns: usize,
    sizes: usize,
    flags: usize,
    /// The flags of a player whose turn is in and ready.
    ready: u32,
}

/// Points the player's entry at this DLL's own copy of the turn the relay delivered, with its length and ready flags; a
/// player without a turn on the step gets no flags, so the game runs nothing of it.
unsafe fn fill_player(tables: Tables, player: usize, bytes: Option<&[u8]>) {
    let flags = (tables.flags + player * 4) as *mut u32;
    let Some(bytes) = bytes else {
        flags.write_unaligned(0);
        return;
    };
    TURN_STORE.with(|store| {
        let mut store = store.borrow_mut();
        let copy = &mut store[player];
        copy.clear();
        copy.extend_from_slice(bytes);
        ((tables.turns + player * size_of::<usize>()) as *mut usize).write_unaligned(copy.as_ptr() as usize);
        ((tables.sizes + player * 4) as *mut u32).write_unaligned(bytes.len() as u32);
        flags.write_unaligned(tables.ready);
    });
}

/// Whether the game's network matches take their turns from the relay: one is configured and the seam is hooked. A
/// match waits while the relay is not reached.
pub(crate) fn installed() -> bool {
    INSTALLED.load(Acquire)
}

/// Why a match of more than one person cannot take its turns from a relay, if it cannot.
pub(crate) fn relay_missing() -> Option<&'static str> {
    if installed() {
        None
    } else if relay::configured() {
        Some("this game does not use the relay named in the [relay] section of bwapi.ini; its log says why")
    } else {
        Some("this game has none: name it in the [relay] section of bwapi.ini")
    }
}

/// Hooks the seam, once, when a relay is configured and the code-patch path carries the game, and starts the link
/// thread that keeps the game connected to the relay. All three hooks stand or none does. A match that runs already
/// keeps the game's own network to its end. It runs on the game thread, so no call of the seam comes before it ends.
pub(crate) fn install(module: usize, layout: &Layout) {
    if !relay::configured() || INSTALL_TRIED.swap(true, AcqRel) {
        return;
    }
    if !crate::codehook::active() {
        crate::bwapi::log("relay: a relay server is configured, but this game takes no code patches, so its turns do not go through the relay");
        return;
    }
    let seam = layout.turn_seam;
    let hooks = [
        hook(module, seam.send, send_hook as *const () as usize, &ORIGINAL_SEND),
        hook(module, seam.receive, receive_hook as *const () as usize, &ORIGINAL_RECEIVE),
        hook(module, seam.pipe, pipe_hook as *const () as usize, &ORIGINAL_PIPE),
    ];
    let stood = hooks.iter().all(Option::is_some);
    let standing: Vec<GameDetour> = hooks.into_iter().flatten().collect();
    let running = {
        let _reads = unsafe { GameThreadReads::enter() };
        found_match().flatten()
    };
    let started = stood && relay::init(running);
    if !stood {
        crate::bwapi::log("relay: the game's turn functions could not be hooked, so its turns do not go through the relay");
    }
    if !started && standing.iter().rev().filter(|hooked| !unsafe { hooked.remove() }).count() > 0 {
        crate::bwapi::log("relay: a hook on the game's turn functions could not be taken out; it passes every turn through");
    }
    INSTALLED.store(started, Release);
}

fn hook<C, A, R>(module: usize, function: Function<C, A, R>, replacement: usize, original: &Original<C, A, R>) -> Option<GameDetour> {
    let target = module + function.rva;
    detour_game(target, replacement, original.cell(), crate::boot::writable(target, module))
}

mod relay;

/// The `[relay] timeout`: how long a connection may bring nothing from the relay before it counts as ended. The relay
/// sends `ALIVE` at least once a second.
pub(crate) fn relay_silence() -> Result<std::time::Duration, String> {
    let seconds = crate::config_int("relay", "timeout", 5);
    u64::try_from(seconds)
        .ok()
        .filter(|seconds| *seconds > 0)
        .map(std::time::Duration::from_secs)
        .ok_or_else(|| format!("[relay] timeout {seconds} is no count of seconds above 0"))
}

#[cfg(test)]
mod table_tests {
    use super::*;

    #[test]
    fn the_tables_take_a_pointer_and_two_four_byte_words_per_player() {
        let pointers = [0usize; 12];
        let lengths = [0u32; 12];
        let flags = [5u32; 12];
        let tables = Tables { turns: pointers.as_ptr() as usize, sizes: lengths.as_ptr() as usize, flags: flags.as_ptr() as usize, ready: 0x70000 };
        unsafe {
            fill_player(tables, 1, Some(&[7u8; 10]));
            fill_player(tables, 0, Some(&[9u8; 16]));
            fill_player(tables, 2, None);
        }
        for (player, byte, len) in [(0usize, 9u8, 16usize), (1, 7, 10)] {
            let bytes = unsafe { std::slice::from_raw_parts(pointers[player] as *const u8, len) };
            assert!(bytes.iter().all(|&found| found == byte));
            assert_eq!((lengths[player], flags[player]), (len as u32, 0x70000));
        }
        assert_eq!((pointers[2], lengths[2], flags[2]), (0, 0, 0));
        assert!(flags[3..].iter().all(|&flag| flag == 5));
    }
}
