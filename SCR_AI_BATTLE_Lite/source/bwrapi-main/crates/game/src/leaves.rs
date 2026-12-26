//! A network player's departure queued the way the game queues its own, and the pass that applies the queue.

use std::mem::size_of;

use bwrapi_layout::{LeaveLayout, LEAVE_PLAYERS};
use bwrapi_memory::{InProcessMemory, ProcessMemory};

/// The departure codes a relay's directive carries: a player that ended its own game, one the relay gave up hearing
/// from.
pub(crate) const LEFT: u8 = 1;
pub(crate) const DROPPED: u8 = 2;

/// Sets the whole reason table to these departures: each slot's entry gets the game's own reason for a player leaving
/// on its own or one going silent, and 0 where none is given, so the next pass applies these and only these. The game
/// writes entries of its own when its network sees a peer go; left in the table, the pass would apply them on whichever
/// step it ran on each client.
pub(crate) fn queue(memory: &InProcessMemory, leave: &LeaveLayout, departures: &[u8; LEAVE_PLAYERS]) -> Option<()> {
    let table = memory.main_module().range_address(leave.pending_reasons, LEAVE_PLAYERS * size_of::<i32>())?;
    for (slot, departure) in departures.iter().enumerate() {
        let value = match *departure {
            0 => 0,
            LEFT => leave.left,
            _ => leave.dropped,
        };
        unsafe { std::ptr::write_unaligned((table + slot * size_of::<i32>()) as *mut i32, value) };
    }
    Some(())
}

/// Applies the queued departures where the game applies them: the synchronized-random flag at 1 across the game's
/// own no-argument pass, its saved value back after, so the leaves consume the same random numbers on every client.
pub(crate) fn apply_pending(memory: &InProcessMemory, leave: &LeaveLayout) -> Option<()> {
    let module = memory.main_module();
    let flag = module.range_address(leave.rng_enabled, size_of::<u32>())?;
    unsafe {
        let saved = std::ptr::read_unaligned(flag as *const u32);
        std::ptr::write_unaligned(flag as *mut u32, 1);
        leave.apply.at(module.base_address)();
        std::ptr::write_unaligned(flag as *mut u32, saved);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_memory::ProcessModule;
    use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

    fn memory(size: usize) -> InProcessMemory {
        InProcessMemory::with_module(ProcessModule { base_address: 0, size })
    }

    fn leave(pending_reasons: usize, apply: usize, rng_enabled: usize) -> LeaveLayout {
        LeaveLayout { pending_reasons, apply: bwrapi_layout::function(apply), rng_enabled, left: 3, dropped: 0x4000_0006 }
    }

    #[test]
    fn the_table_holds_the_game_reasons_of_the_departures_and_nothing_else() {
        static REASONS: [AtomicI32; LEAVE_PLAYERS] = [const { AtomicI32::new(7) }; LEAVE_PLAYERS];
        let game = memory(usize::MAX);
        let leave = leave(REASONS.as_ptr() as usize, 0, 0);
        let mut departures = [0; LEAVE_PLAYERS];
        departures[0] = LEFT;
        departures[LEAVE_PLAYERS - 1] = DROPPED;
        assert_eq!(queue(&game, &leave, &departures), Some(()));
        let table: Vec<i32> = REASONS.iter().map(|reason| reason.load(Ordering::Relaxed)).collect();
        assert_eq!(table[0], 3);
        assert_eq!(table[LEAVE_PLAYERS - 1], 0x4000_0006);
        assert!(table[1..LEAVE_PLAYERS - 1].iter().all(|&reason| reason == 0));
    }

    #[test]
    fn the_pass_runs_inside_the_random_window_and_puts_the_flag_back() {
        static FLAG: AtomicU32 = AtomicU32::new(5);
        static SAW: AtomicU32 = AtomicU32::new(0);
        unsafe extern "C" fn apply() {
            SAW.store(FLAG.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
        }
        let game = memory(usize::MAX);
        let leave = leave(0, apply as *const () as usize, &FLAG as *const AtomicU32 as usize);
        assert_eq!(apply_pending(&game, &leave), Some(()));
        // The pass saw the flag at 1, and the value it held before came back.
        assert_eq!((SAW.load(Ordering::Relaxed), FLAG.load(Ordering::Relaxed)), (2, 5));
    }

    #[test]
    fn a_layout_past_the_module_writes_and_calls_nothing() {
        static FLAG: AtomicU32 = AtomicU32::new(0);
        static SAW: AtomicU32 = AtomicU32::new(0);
        unsafe extern "C" fn apply() {
            SAW.store(1, Ordering::Relaxed);
        }
        let game = memory(0x80);
        let leave = leave(0x100, apply as *const () as usize, &FLAG as *const AtomicU32 as usize);
        assert_eq!(queue(&game, &leave, &[LEFT; LEAVE_PLAYERS]), None);
        assert_eq!(apply_pending(&game, &leave), None);
        assert_eq!(SAW.load(Ordering::Relaxed), 0);
        assert_eq!(FLAG.load(Ordering::Relaxed), 0);
    }
}
