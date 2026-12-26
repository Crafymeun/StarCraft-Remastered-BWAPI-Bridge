//! While a client has the match (`SET_LOCAL_ORDERS`), the packets the local player's interface queues go as BWAPI's
//! command filter sends them: its selections stay out, each order goes after the whole screen selection, and with the
//! UserInput flag off the orders stay out too. A game timer on a control of this module looks at the queued packets
//! after input events and before the turn is sent.

use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize};

use bwrapi_layout::bwgame::SELECTION_SLOTS;
use bwrapi_layout::packet::{self, DESELECT_EXTENDED, EXTENDED_ORDER_FIRST, EXTENDED_ORDER_LAST, SELECT_EXTENDED};
use bwrapi_layout::{command_length, read_pointer, FunctionObject, Layout};
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};

use crate::hook;

fn packet_length(packets: &[u8]) -> Option<usize> {
    let length = command_length(*packets.first()?, packets.get(1).copied().unwrap_or(0))?;
    (length <= packets.len()).then_some(length)
}

/// BWAPI's CommandFilter list of what passes without UserInput; packets of the extended unit limits follow the ones they
/// extend: selections pass, orders do not.
fn lets_through(packet: &[u8]) -> bool {
    match packet[0] {
        packet::HOTKEY => packet.get(1) == Some(&packet::HOTKEY_RECALL),
        packet::PLACE..=packet::ALLIANCE
        | packet::RIGHT_CLICK..=packet::STIM_PACK
        | packet::MERGE_DARK_ARCHON
        | EXTENDED_ORDER_FIRST..=EXTENDED_ORDER_LAST => false,
        _ => true,
    }
}

/// The selections BWAPI keeps from the game.
fn is_selection(packet: &[u8]) -> bool {
    match packet[0] {
        packet::SELECT..=packet::DESELECT | SELECT_EXTENDED..=DESELECT_EXTENDED => true,
        packet::HOTKEY => packet.get(1) == Some(&packet::HOTKEY_RECALL),
        _ => false,
    }
}

/// The orders BWAPI sends the screen selection before, with the packets of the extended unit limits that follow them.
fn acts_on_selection(packet: &[u8]) -> bool {
    match packet[0] {
        packet::PLACE
        | packet::RIGHT_CLICK
        | packet::TARGET_ORDER
        | packet::CANCEL_CONSTRUCTION..=packet::STIM_PACK
        | packet::MERGE_DARK_ARCHON
        | EXTENDED_ORDER_FIRST..=EXTENDED_ORDER_LAST => true,
        packet::HOTKEY => packet.get(1).is_some_and(|kind| kind & packet::HOTKEY_RECALL == 0),
        _ => false,
    }
}

#[derive(Debug, PartialEq)]
enum Sent<'a> {
    Plain(&'a [u8]),
    AfterSelection(&'a [u8]),
}

/// The packets as BWAPI's filter sends them; bytes it cannot measure go on with all after them.
fn rewrite(packets: &[u8], blocked: bool) -> Vec<Sent<'_>> {
    let mut sent = Vec::new();
    let mut rest = packets;
    while let Some(length) = packet_length(rest) {
        let packet = &rest[..length];
        rest = &rest[length..];
        if blocked && !lets_through(packet) || is_selection(packet) {
            continue;
        }
        sent.push(if acts_on_selection(packet) { Sent::AfterSelection(packet) } else { Sent::Plain(packet) });
    }
    if !rest.is_empty() {
        sent.push(Sent::Plain(rest));
    }
    sent
}

const OFF: u8 = 0;
const OPEN: u8 = 1;
const BLOCKED: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(OFF);
static TIMER_RAN: AtomicBool = AtomicBool::new(false);
/// Queue bytes this DLL put or looked at already, and the turn count they belong to; a sent turn starts the queue again.
static TRUSTED: AtomicUsize = AtomicUsize::new(0);
static TRUSTED_TURNS: AtomicU32 = AtomicU32::new(0);
/// The game's record of the selection it sent, as it stood with the trusted bytes; the interface writes its own selections
/// there, which then stay out.
static SENT: [AtomicUsize; SELECTION_SLOTS] = [const { AtomicUsize::new(0) }; SELECTION_SLOTS];

/// What the queue already holds, this DLL's packets with them, goes as it is.
pub(crate) fn engage(memory: &InProcessMemory, layout: &Layout, blocked: bool) {
    MODE.store(if blocked { BLOCKED } else { OPEN }, Release);
    trust(memory, layout);
}

pub(crate) fn release() {
    MODE.store(OFF, Release);
    TRUSTED.store(0, Relaxed);
}

fn queue(memory: &InProcessMemory, layout: &Layout) -> Option<(usize, *mut u32, usize, u32)> {
    let orders = layout.local_orders;
    let module = memory.main_module();
    let length_at = module.range_address(orders.outgoing_length, 4)?;
    let buffer = module.range_address(orders.outgoing_buffer, 1)?;
    let turns_at = module.range_address(layout.scalars.turn_send_count_offset, 4)?;
    let mut raw = [0; 4];
    memory.read_into(turns_at, &mut raw).ok()?;
    let turns = u32::from_le_bytes(raw);
    memory.read_into(length_at, &mut raw).ok()?;
    Some((buffer, length_at as *mut u32, u32::from_le_bytes(raw) as usize, turns))
}

/// The packets the interface queued since this DLL last put or looked at the queue.
fn fresh(memory: &InProcessMemory, layout: &Layout) -> Option<(&'static [u8], *mut u32, usize)> {
    let (buffer, length_at, length, turns) = queue(memory, layout)?;
    let trusted = if turns == TRUSTED_TURNS.load(Relaxed) { TRUSTED.load(Relaxed) } else { 0 };
    let trusted = if length < trusted { 0 } else { trusted };
    let packets = unsafe { std::slice::from_raw_parts((buffer + trusted) as *const u8, length - trusted) };
    Some((packets, length_at, trusted))
}

fn screen_selection(memory: &InProcessMemory, layout: &Layout) -> Vec<usize> {
    let mut raw = [0u8; SELECTION_SLOTS * 8];
    let bytes = SELECTION_SLOTS * layout.pointer_bytes;
    let read = memory.main_module().range_address(layout.selection.ui_table, bytes).and_then(|at| memory.read_into(at, &mut raw[..bytes]).ok());
    if read.is_none() {
        return Vec::new();
    }
    (0..SELECTION_SLOTS)
        .filter_map(|place| read_pointer(&raw, place * layout.pointer_bytes, layout.pointer_bytes))
        .filter(|unit| *unit != 0)
        .collect()
}

pub(crate) fn review(memory: &InProcessMemory, layout: &Layout) {
    let mode = MODE.load(Acquire);
    if mode == OFF {
        return;
    }
    let Some((packets, length_at, trusted)) = fresh(memory, layout) else { return };
    let packets = packets.to_vec();
    let sent = rewrite(&packets, mode == BLOCKED);
    let unchanged = sent.iter().map(|packet| if let Sent::Plain(bytes) = packet { Some(bytes.len()) } else { None }).sum::<Option<usize>>();
    if unchanged == Some(packets.len()) {
        trust(memory, layout);
        return;
    }
    unsafe {
        std::ptr::write_volatile(length_at, trusted as u32);
        restore_sent(memory, layout);
        for packet in sent {
            match packet {
                Sent::Plain(bytes) => crate::commands::enqueue(memory, layout, bytes),
                Sent::AfterSelection(bytes) => {
                    select_whole(memory, layout, &screen_selection(memory, layout));
                    crate::commands::enqueue(memory, layout, bytes);
                }
            }
        }
    }
    trust(memory, layout);
}

/// The whole selection, as BWAPI sends it, not the game's change from the selection it sent last.
unsafe fn select_whole(memory: &InProcessMemory, layout: &Layout, units: &[usize]) {
    let Some(at) = sent_at(memory, layout) else { return };
    std::ptr::write_bytes(at as *mut u8, 0, SELECTION_SLOTS * layout.pointer_bytes);
    layout.commands.select_units.at(memory.main_module().base_address)(units.len() as u32, units.as_ptr());
}

fn sent_at(memory: &InProcessMemory, layout: &Layout) -> Option<usize> {
    memory.main_module().range_address(layout.selection.sent, SELECTION_SLOTS * layout.pointer_bytes)
}

unsafe fn restore_sent(memory: &InProcessMemory, layout: &Layout) {
    let Some(at) = sent_at(memory, layout) else { return };
    for (place, unit) in SENT.iter().enumerate() {
        let address = at + place * layout.pointer_bytes;
        let unit = unit.load(Relaxed);
        if layout.pointer_bytes == 8 {
            std::ptr::write_unaligned(address as *mut u64, unit as u64);
        } else {
            std::ptr::write_unaligned(address as *mut u32, unit as u32);
        }
    }
}

pub(crate) fn trust(memory: &InProcessMemory, layout: &Layout) {
    if let Some((_, _, length, turns)) = queue(memory, layout) {
        TRUSTED.store(length, Relaxed);
        TRUSTED_TURNS.store(turns, Relaxed);
    }
    let Some(at) = sent_at(memory, layout) else { return };
    for (place, unit) in SENT.iter().enumerate() {
        unit.store(memory.word_at(at + place * layout.pointer_bytes, layout.pointer_bytes).unwrap_or(0), Relaxed);
    }
}

/// A due time always in the past makes the timer run in every round of events.
pub(crate) fn check_timer(memory: &InProcessMemory, layout: &Layout) {
    if TIMER_RAN.swap(false, Relaxed) || MODE.load(Acquire) == OFF {
        return;
    }
    set_timer(memory, layout);
}

const TIMER_ID: usize = 0x4257;
const ALWAYS_DUE: u32 = u32::MAX;
static CONTROL: [AtomicUsize; 0x20] = [const { AtomicUsize::new(0) }; 0x20];

unsafe extern "C" fn timer_event(_control: usize, _event: usize) -> u32 {
    TIMER_RAN.store(true, Relaxed);
    if let Some((memory, layout)) = hook::game_state() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| review(memory, layout)));
    }
    1
}

pub(super) fn set_timer(memory: &InProcessMemory, layout: &Layout) {
    let control = CONTROL.as_ptr() as usize;
    CONTROL[layout.dialogs.control_event.offset / size_of::<usize>()].store(timer_event as *const () as usize, Relaxed);
    let set_timer = unsafe { layout.local_orders.set_timer.at(memory.main_module().base_address) };
    unsafe { set_timer(control, TIMER_ID, ALWAYS_DUE, FunctionObject::NONE) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_stay_out_and_each_order_goes_after_the_selection() {
        let right_click = [packet::RIGHT_CLICK, 1, 2, 3, 4, 5, 6, 7, 8, 0];
        let select = [packet::SELECT, 2, 1, 0, 2, 0];
        let select_extended = [SELECT_EXTENDED, 1, 1, 0, 0, 0];
        let hotkey_recall = [packet::HOTKEY, packet::HOTKEY_RECALL, 3];
        let hotkey_assign = [packet::HOTKEY, packet::HOTKEY_ASSIGN, 3];
        let stop = [packet::STOP, 0];
        let extended_click = [EXTENDED_ORDER_FIRST; 12];
        let pause = [packet::PAUSE];
        let keep_alive = [0x05];
        let packets: Vec<u8> =
            [&right_click[..], &select, &stop, &hotkey_recall, &hotkey_assign, &select_extended, &extended_click, &pause, &keep_alive].concat();
        use Sent::*;
        assert_eq!(rewrite(&packets, true), [Plain(&pause[..]), Plain(&keep_alive)]);
        assert_eq!(
            rewrite(&packets, false),
            [
                AfterSelection(&right_click[..]),
                AfterSelection(&stop),
                AfterSelection(&hotkey_assign),
                AfterSelection(&extended_click),
                Plain(&pause),
                Plain(&keep_alive)
            ]
        );
    }

    #[test]
    fn a_packet_it_cannot_measure_stays_with_all_after_it() {
        let packets = [packet::STOP, 0, 0x00, packet::STOP, 0];
        assert_eq!(rewrite(&packets, true), [Sent::Plain(&[0x00, packet::STOP, 0][..])]);
        let packets = [packet::STOP, 0, packet::RIGHT_CLICK, 1, 2];
        assert_eq!(rewrite(&packets, true), [Sent::Plain(&[packet::RIGHT_CLICK, 1, 2][..])]);
    }

    #[test]
    fn lengths_follow_the_selection_counts() {
        assert_eq!(packet_length(&[packet::SELECT, 12]), None);
        let mut packet = vec![packet::SELECT_ADD, 3];
        packet.extend_from_slice(&[0; 6]);
        assert_eq!(packet_length(&packet), Some(8));
        let mut packet = vec![packet::DESELECT_EXTENDED, 2];
        packet.extend_from_slice(&[0; 8]);
        assert_eq!(packet_length(&packet), Some(10));
    }
}
