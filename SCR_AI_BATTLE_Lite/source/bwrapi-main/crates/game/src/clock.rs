//! With `seed_override` set, the game's C runtime `time()` answers the override, which the game seeds a new single-player or hosted match with.
//! `time()` reads kernelbase's `GetSystemTimePreciseAsFileTime`, which the game's other clocks read too: its calls are told apart by their return address.

use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicI64, AtomicUsize};
use std::sync::OnceLock;

const UNSET: i64 = i64::MIN;

static SEED: AtomicI64 = AtomicI64::new(UNSET);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static CALLERS: OnceLock<(usize, &'static [usize])> = OnceLock::new();

pub(crate) fn set_seed(seed: Option<i32>) {
    SEED.store(seed.map_or(UNSET, i64::from), Release);
}

/// `returns` are the return addresses of `time()`'s calls, relative to `module`. A detour that did not stand is tried again.
pub(crate) fn install(module: usize, returns: &'static [usize]) -> Result<(), String> {
    let _ = CALLERS.set((module, returns));
    if ORIGINAL.load(Acquire) != 0 {
        return Ok(());
    }
    crate::detour::detour("kernelbase.dll", b"GetSystemTimePreciseAsFileTime\0", entry as *const () as usize, &ORIGINAL)
        .map_err(|refusal| format!("the seed override cannot detour GetSystemTimePreciseAsFileTime: {refusal}"))
}

fn file_time(seed: i32) -> u64 {
    (i64::from(seed) * 10_000_000 + 116_444_736_000_000_000) as u64
}

unsafe extern "system" fn answer(time: *mut u64, caller: usize) {
    let seed = SEED.load(Relaxed);
    let from_time = CALLERS.get().is_some_and(|&(module, returns)| returns.contains(&caller.wrapping_sub(module)));
    if seed != UNSET && from_time {
        time.write_unaligned(file_time(seed as i32));
        return;
    }
    let original: unsafe extern "system" fn(*mut u64) = std::mem::transmute(ORIGINAL.load(Acquire));
    original(time)
}

/// The detour's thunk jumps here with the caller's frame untouched: its return address is on top of the stack.
#[cfg(target_pointer_width = "64")]
#[unsafe(naked)]
unsafe extern "system" fn entry() {
    std::arch::naked_asm!("mov rdx, [rsp]", "jmp {answer}", answer = sym answer)
}

#[cfg(target_pointer_width = "32")]
#[unsafe(naked)]
unsafe extern "system" fn entry() {
    std::arch::naked_asm!(
        "push dword ptr [esp]",
        "push dword ptr [esp + 8]",
        "call {answer}",
        "ret 4",
        answer = sym answer,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calls `clock(time)` and answers the return address of that call.
    #[cfg(target_pointer_width = "64")]
    #[unsafe(naked)]
    unsafe extern "C" fn probe(time: *mut u64, clock: usize) -> usize {
        std::arch::naked_asm!("push rbx", "sub rsp, 32", "lea rbx, [rip + 2f]", "call rdx", "2:", "mov rax, rbx", "add rsp, 32", "pop rbx", "ret",)
    }

    #[cfg(target_pointer_width = "32")]
    #[unsafe(naked)]
    unsafe extern "C" fn probe(time: *mut u64, clock: usize) -> usize {
        std::arch::naked_asm!("push dword ptr [esp + 4]", "call dword ptr [esp + 12]", "call 2f", "2:", "pop eax", "sub eax, 5", "ret",)
    }

    #[test]
    fn the_seed_reads_as_its_file_time() {
        assert_eq!(file_time(0), 116_444_736_000_000_000);
        assert_eq!(file_time(1_700_000_000), 133_444_736_000_000_000);
        assert_eq!(file_time(-1), 116_444_735_990_000_000);
        assert_eq!(file_time(i32::MIN), 94_969_899_520_000_000);
    }

    #[test]
    fn a_listed_caller_reads_the_seed_and_any_other_the_clock() {
        let clock = bwrapi_client::system::procedure("kernelbase.dll", b"GetSystemTimePreciseAsFileTime\0").unwrap();
        let direct: unsafe extern "system" fn(*mut u64) = unsafe { std::mem::transmute(clock) };
        let now = file_time(1_700_000_000);
        let mut time = 0;
        let listed = unsafe { probe(&mut time, clock) };
        install(0, Box::leak(Box::new([listed]))).unwrap();
        assert_ne!(ORIGINAL.load(Acquire), 0);

        set_seed(Some(-5));
        assert_eq!(unsafe { probe(&mut time, clock) }, listed);
        assert_eq!(time, file_time(-5));
        unsafe { direct(&mut time) };
        assert!(time > now);

        set_seed(None);
        unsafe { probe(&mut time, clock) };
        assert!(time > now);
    }
}
