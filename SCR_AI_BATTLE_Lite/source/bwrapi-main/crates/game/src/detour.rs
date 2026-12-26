//! Detours at the entry of system DLL and game functions: the entry jumps to a slot near it, whose thunk reaches the
//! replacement, and the slot's trampoline runs the moved entry instructions and jumps back past them.

use std::ffi::c_void;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Release;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_SIGNAL_REFUSED, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, GetThreadContext, SetThreadContext, CONTEXT};
use windows_sys::Win32::System::Memory::{
    VirtualAlloc, VirtualFree, VirtualProtect, VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE, PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, GetThreadId, ResumeThread, SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SET_CONTEXT, THREAD_SUSPEND_RESUME,
};

use crate::instruction::{jump_bytes, relocatable_prefix, relocated_prefix, JUMP_BYTES, WIDE};

const READ: usize = 32;
const GRANULE: usize = 0x10000;
const SLOT_BYTES: usize = 0x100;
use bwrapi_client::system::procedure;

const REGION_STEPS: usize = 0x8000;
const PAGE: usize = 0x1000;

/// Detours the function `name` of the loaded `module` to `replacement`. `original` holds the trampoline before the entry jump goes in, so the replacement can call through it from the first call on.
pub(crate) fn detour(module: &str, name: &[u8], replacement: usize, original: &AtomicUsize) -> Result<(), Refusal> {
    let target = procedure(module, name).ok_or(Refusal::NoProcedure)?;
    let (trampoline, entry, moved) = unsafe { prepare(target, replacement) }.map_err(|()| Refusal::Entry)?;
    original.store(trampoline, Release);
    if let Err(refusal) = unsafe { activate(target, entry, trampoline, moved) } {
        original.store(0, Release);
        return Err(refusal);
    }
    Ok(())
}

/// Why the other threads were not stopped for a write, or the detour was not made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Refusal {
    NoProcedure,
    Entry,
    NoThreadList,
    ThreadsMade,
    Suspend(u32),
    GetContext(u32),
    SetContext(u32),
    Write,
}

impl Refusal {
    /// The refusal in one word, for a place that cannot log: it comes back through [`Refusal::unpack`].
    pub(crate) fn pack(self) -> u64 {
        let (kind, error): (u32, u32) = match self {
            Refusal::NoProcedure => (1, 0),
            Refusal::Entry => (2, 0),
            Refusal::NoThreadList => (3, 0),
            Refusal::ThreadsMade => (4, 0),
            Refusal::Suspend(error) => (5, error),
            Refusal::GetContext(error) => (6, error),
            Refusal::SetContext(error) => (7, error),
            Refusal::Write => (8, 0),
        };
        u64::from(kind) << 32 | u64::from(error)
    }

    pub(crate) fn unpack(word: u64) -> Option<Refusal> {
        let error = word as u32;
        Some(match word >> 32 {
            1 => Refusal::NoProcedure,
            2 => Refusal::Entry,
            3 => Refusal::NoThreadList,
            4 => Refusal::ThreadsMade,
            5 => Refusal::Suspend(error),
            6 => Refusal::GetContext(error),
            7 => Refusal::SetContext(error),
            8 => Refusal::Write,
            _ => return None,
        })
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NoProcedure => write!(out, "the function is not in its module"),
            Refusal::Entry => write!(out, "its entry cannot be moved or no memory lies within reach"),
            Refusal::NoThreadList => write!(out, "the process's threads cannot be listed"),
            Refusal::ThreadsMade => write!(out, "more threads started than the list of stopped threads has room for"),
            Refusal::Suspend(error) => write!(out, "a thread could not be suspended (error {error})"),
            Refusal::GetContext(error) => write!(out, "the state of a stopped thread could not be read (error {error})"),
            Refusal::SetContext(error) => write!(out, "a stopped thread could not be moved (error {error})"),
            Refusal::Write => write!(out, "the write itself failed"),
        }
    }
}

/// Detours `target`, an absolute code address in the game image, to `replacement`. The entry jump goes in at `write_at`,
/// the writable copy of `target` (`boot::writable`). It stands with the code patches' jumps (`codehook::stand`).
/// `original` holds the trampoline so the replacement can call through to the moved entry from the first call on.
pub(crate) fn detour_game(target: usize, replacement: usize, original: &AtomicUsize, write_at: usize) -> Option<GameDetour> {
    let (trampoline, entry, moved) = unsafe { prepare(target, replacement) }.ok()?;
    original.store(trampoline, Release);
    if unsafe { crate::codehook::stand(target, write_at, entry, trampoline, moved) }.is_err() {
        original.store(0, Release);
        return None;
    }
    Some(GameDetour { target })
}

/// A game detour that stands. The trampoline stays after its removal: a call already in it runs on.
pub(crate) struct GameDetour {
    target: usize,
}

impl GameDetour {
    /// Puts the entry's own bytes back; false when the other threads could not be stopped for it.
    pub(crate) unsafe fn remove(&self) -> bool {
        crate::codehook::withdraw(self.target)
    }
}

/// The whole instructions at `target` that cover the entry jump.
unsafe fn entry_prefix(target: usize) -> Option<&'static [u8]> {
    let bytes = code_at(target)?;
    let length = relocatable_prefix(bytes, WIDE, JUMP_BYTES)?;
    Some(&bytes[..length])
}

/// The code at `target`, as far as any prefix reaches and its region allows.
pub(crate) unsafe fn code_at(target: usize) -> Option<&'static [u8]> {
    let end = readable_end(target)?;
    Some(std::slice::from_raw_parts(target as *const u8, READ.min(end - target)))
}

/// The end of the committed, readable region `at` lies in; `None` when `at` cannot be read.
pub(crate) fn readable_end(at: usize) -> Option<usize> {
    let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { VirtualQuery(at as _, &mut region, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
        return None;
    }
    let readable = region.State == MEM_COMMIT && region.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0;
    readable.then_some(region.BaseAddress as usize + region.RegionSize)
}

/// Every byte of `[address, end)` stays within a rel32 jump of every byte of the slot region, either way.
fn site_in_reach(at: usize, size: usize, (address, end): (usize, usize)) -> bool {
    let Some(top) = at.checked_add(size) else {
        return false;
    };
    top.max(end) - at.min(address) <= i32::MAX as usize - JUMP_BYTES
}

/// Walks 64 KiB-aligned candidates below and above `near`, alternately, for a region every site reaches.
pub(crate) unsafe fn alloc_region(near: usize, size: usize, sites: &[(usize, usize)]) -> usize {
    let base = near & !(GRANULE - 1);
    for step in 1..=REGION_STEPS {
        let distance = step * GRANULE;
        for candidate in [base.checked_sub(distance), base.checked_add(distance)].into_iter().flatten() {
            if !sites.iter().all(|&site| site_in_reach(candidate, size, site)) {
                continue;
            }
            let at = VirtualAlloc(candidate as *const c_void, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
            if at != 0 {
                return at;
            }
        }
    }
    0
}

/// Writes the thunk that reaches `replacement` through the address register; the number of bytes written follows.
fn write_thunk(out: &mut [u8], replacement: usize, wide: bool) -> usize {
    if wide {
        out[..2].copy_from_slice(&[0x48, 0xb8]);
        out[2..10].copy_from_slice(&(replacement as u64).to_le_bytes());
        out[10..12].copy_from_slice(&[0xff, 0xe0]);
        12
    } else {
        out[0] = 0xb8;
        out[1..5].copy_from_slice(&(replacement as u32).to_le_bytes());
        out[5..7].copy_from_slice(&[0xff, 0xe0]);
        7
    }
}

/// Fills a slot with the thunk to `replacement` and the trampoline over `prefix`;
/// the entry jump aims at the slot's start, the answer is the trampoline address and the bytes written.
fn emit_detour(slot: usize, target: usize, replacement: usize, prefix: &[u8], wide: bool, out: &mut [u8]) -> Option<(usize, usize)> {
    let thunk = write_thunk(out, replacement, wide);
    let trampoline = slot + thunk;
    let tail = out.get_mut(thunk..)?;
    relocated_prefix(prefix, wide, prefix.len(), target, trampoline, tail)?;
    let back = jump_bytes(trampoline + prefix.len(), target + prefix.len())?;
    tail[prefix.len()..prefix.len() + JUMP_BYTES].copy_from_slice(&back);
    Some((trampoline, thunk + prefix.len() + JUMP_BYTES))
}

/// Builds the detour of `target` to `replacement` short of the entry jump: the answer calls the original, and the count of entry bytes it moved follows.
unsafe fn prepare(target: usize, replacement: usize) -> Result<(usize, [u8; JUMP_BYTES], usize), ()> {
    let prefix = entry_prefix(target).ok_or(())?;
    let region = alloc_region(target, SLOT_BYTES, &[(target, target + prefix.len())]);
    if region == 0 {
        return Err(());
    }
    let filled = fill_slot(region, target, replacement, prefix);
    if filled.is_err() {
        VirtualFree(region as _, 0, MEM_RELEASE);
    }
    filled.map(|(trampoline, entry)| (trampoline, entry, prefix.len()))
}

unsafe fn fill_slot(region: usize, target: usize, replacement: usize, prefix: &[u8]) -> Result<(usize, [u8; JUMP_BYTES]), ()> {
    let entry = jump_bytes(target, region).ok_or(())?;
    let mut slot = [0u8; SLOT_BYTES];
    let (trampoline, written) = emit_detour(region, target, replacement, prefix, WIDE, &mut slot).ok_or(())?;
    std::ptr::copy_nonoverlapping(slot.as_ptr(), region as *mut u8, written);
    let mut previous = 0;
    if VirtualProtect(region as _, SLOT_BYTES, PAGE_EXECUTE_READ, &mut previous) == 0 {
        return Err(());
    }
    FlushInstructionCache(GetCurrentProcess(), region as _, SLOT_BYTES);
    Ok((trampoline, entry))
}

/// Other threads stand still while the entry changes: one stopped after the first moved instructions resumes at the same place in the trampoline, which keeps their lengths.
unsafe fn activate(target: usize, entry: [u8; JUMP_BYTES], trampoline: usize, moved: usize) -> Result<(), Refusal> {
    let written = while_others_stopped(
        |context| {
            let at = instruction(context);
            (at > target && at < target + moved).then(|| trampoline + (at - target))
        },
        || with_writable(target, JUMP_BYTES, |at| std::ptr::copy_nonoverlapping(entry.as_ptr(), at as *mut u8, JUMP_BYTES)).is_some(),
    );
    FlushInstructionCache(GetCurrentProcess(), target as _, JUMP_BYTES);
    written
}

/// Suspends every other thread for `write`: a thread standing where `land` says is moved first, for no
/// thread may run half of a replaced instruction sequence. The write happens only when every other thread that runs
/// stood still and could be moved; the answer is then `write`'s own, else what refused.
pub(crate) unsafe fn while_others_stopped(land: impl Fn(&CONTEXT) -> Option<usize>, write: impl FnOnce() -> bool) -> Result<(), Refusal> {
    static ACTIVATING: Mutex<()> = Mutex::new(());
    let _activating = crate::lock(&ACTIVATING);
    let Some(next) = next_thread() else {
        return Err(Refusal::NoThreadList);
    };
    let mut threads = 0;
    each_other_thread(next, |_| {
        threads += 1;
        false
    });
    // A stopped thread may hold the heap lock, so the list of stopped threads has its room before any stops; threads
    // made meanwhile get spare room, and past that the write does not happen.
    let mut stopped: Vec<HANDLE> = Vec::with_capacity(threads + SPARE_THREADS);
    let mut refusal: Option<Refusal> = None;
    each_other_thread(next, |thread| {
        if stopped.len() == stopped.capacity() {
            refusal.get_or_insert(Refusal::ThreadsMade);
            return false;
        }
        if SuspendThread(thread) == u32::MAX {
            // A thread that is ending refuses with access denied, one the game holds at the most suspensions with its
            // count exceeded: neither runs. Any other refusal leaves a thread that could run on through the write.
            let error = GetLastError();
            if !matches!(error, ERROR_ACCESS_DENIED | ERROR_SIGNAL_REFUSED) {
                refusal.get_or_insert(Refusal::Suspend(error));
            }
            return false;
        }
        stopped.push(thread);
        let mut context = ThreadContext(std::mem::zeroed());
        context.0.ContextFlags = CONTEXT_CONTROL;
        if GetThreadContext(thread, &mut context.0) == 0 {
            refusal.get_or_insert(Refusal::GetContext(GetLastError()));
        } else if let Some(to) = land(&context.0) {
            set_instruction(&mut context.0, to);
            if SetThreadContext(thread, &context.0) == 0 {
                refusal.get_or_insert(Refusal::SetContext(GetLastError()));
            }
        }
        true
    });
    let written = match refusal {
        None => write().then_some(()).ok_or(Refusal::Write),
        Some(refusal) => Err(refusal),
    };
    for thread in stopped {
        ResumeThread(thread);
        CloseHandle(thread);
    }
    written
}

const SPARE_THREADS: usize = 64;

#[repr(C, align(16))]
struct ThreadContext(CONTEXT);

type NextThread = unsafe extern "system" fn(HANDLE, HANDLE, u32, u32, u32, *mut HANDLE) -> i32;

unsafe fn next_thread() -> Option<NextThread> {
    static NT_NEXT_THREAD: OnceLock<Option<usize>> = OnceLock::new();
    let address = *NT_NEXT_THREAD.get_or_init(|| procedure("ntdll.dll", b"NtGetNextThread\0"));
    address.map(|address| std::mem::transmute::<usize, NextThread>(address))
}

/// Walks the process's threads in the order they were made, so one made during the walk still comes up, and without the heap.
/// A handle `visit` answers true for is the visitor's to close.
unsafe fn each_other_thread(next: NextThread, mut visit: impl FnMut(HANDLE) -> bool) {
    const ACCESS: u32 = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_SET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION;
    let current = GetCurrentThreadId();
    let mut thread: HANDLE = 0;
    let mut kept = false;
    loop {
        let mut following: HANDLE = 0;
        let status = next(GetCurrentProcess(), thread, ACCESS, 0, 0, &mut following);
        if thread != 0 && !kept {
            CloseHandle(thread);
        }
        if status < 0 {
            return;
        }
        thread = following;
        kept = GetThreadId(thread) != current && visit(thread);
    }
}

#[cfg(target_pointer_width = "64")]
const CONTEXT_CONTROL: u32 = windows_sys::Win32::System::Diagnostics::Debug::CONTEXT_CONTROL_AMD64;

#[cfg(target_pointer_width = "32")]
const CONTEXT_CONTROL: u32 = windows_sys::Win32::System::Diagnostics::Debug::CONTEXT_CONTROL_X86;

#[cfg(target_pointer_width = "64")]
pub(crate) fn instruction(context: &CONTEXT) -> usize {
    context.Rip as usize
}

#[cfg(target_pointer_width = "64")]
pub(crate) fn set_instruction(context: &mut CONTEXT, address: usize) {
    context.Rip = address as u64;
}

#[cfg(target_pointer_width = "32")]
pub(crate) fn instruction(context: &CONTEXT) -> usize {
    context.Eip as usize
}

#[cfg(target_pointer_width = "32")]
pub(crate) fn set_instruction(context: &mut CONTEXT, address: usize) {
    context.Eip = address as u32;
}

/// Runs `write` with the pages of `[at, at + len)` writable, restoring what they were.
pub(crate) unsafe fn with_writable<R>(at: usize, len: usize, write: impl FnOnce(usize) -> R) -> Option<R> {
    let previous = unprotect(at, len)?;
    let result = write(at);
    reprotect(at, len, previous);
    Some(result)
}

fn page_span(at: usize, len: usize) -> (usize, usize) {
    let start = at & !(PAGE - 1);
    let end = (at + len + PAGE - 1) & !(PAGE - 1);
    (start, end - start)
}

unsafe fn unprotect(at: usize, len: usize) -> Option<u32> {
    let (page, span) = page_span(at, len);
    let mut previous = 0;
    (VirtualProtect(page as _, span, PAGE_EXECUTE_READWRITE, &mut previous) != 0).then_some(previous)
}

unsafe fn reprotect(at: usize, len: usize, previous: u32) {
    let (page, span) = page_span(at, len);
    let mut old = 0;
    VirtualProtect(page as _, span, previous, &mut old);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering::{Acquire, Relaxed};

    /// Tests that place slots near their own code take turns: one checks which region the allocator gives back.
    static REGIONS: Mutex<()> = Mutex::new(());

    #[test]
    fn the_thunk_jumps_through_the_address_register() {
        let mut wide = [0u8; SLOT_BYTES];
        assert_eq!(write_thunk(&mut wide, 0x7ff0_1234, true), 12);
        assert_eq!(&wide[..12], &[0x48, 0xb8, 0x34, 0x12, 0xf0, 0x7f, 0, 0, 0, 0, 0xff, 0xe0]);
        let mut narrow = [0u8; SLOT_BYTES];
        assert_eq!(write_thunk(&mut narrow, 0x7ff0_1234, false), 7);
        assert_eq!(&narrow[..7], &[0xb8, 0x34, 0x12, 0xf0, 0x7f, 0xff, 0xe0]);
    }

    #[test]
    fn a_detour_slot_holds_the_thunk_then_the_trampoline() {
        let prefix = [0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a];
        let (target, replacement, slot) = (0x7ff6_1000usize, 0x7ff0_1234usize, 0x7ff6_0000usize);
        let mut wide = [0u8; SLOT_BYTES];
        let (trampoline, written) = emit_detour(slot, target, replacement, &prefix, true, &mut wide).unwrap();
        assert_eq!(trampoline, slot + 12);
        assert_eq!(written, 12 + prefix.len() + JUMP_BYTES);
        assert_eq!(&wide[2..10], &(replacement as u64).to_le_bytes());
        assert_eq!(&wide[10..12], &[0xff, 0xe0]);
        assert_eq!(&wide[12..12 + prefix.len()], &prefix);
        assert_eq!(wide[12 + prefix.len()], 0xe9);
        let rel = i32::from_le_bytes(wide[12 + prefix.len() + 1..12 + prefix.len() + JUMP_BYTES].try_into().unwrap());
        assert_eq!((trampoline + prefix.len() + JUMP_BYTES) as isize + rel as isize, (target + prefix.len()) as isize);

        let mut narrow = [0u8; SLOT_BYTES];
        let (trampoline, written) = emit_detour(slot, target, 0x7ff0_1234, &prefix, false, &mut narrow).unwrap();
        assert_eq!(trampoline, slot + 7);
        assert_eq!(written, 7 + prefix.len() + JUMP_BYTES);
        assert_eq!(&narrow[..7], &[0xb8, 0x34, 0x12, 0xf0, 0x7f, 0xff, 0xe0]);
        assert_eq!(&narrow[7..7 + prefix.len()], &prefix);
        let rel = i32::from_le_bytes(narrow[7 + prefix.len() + 1..7 + prefix.len() + JUMP_BYTES].try_into().unwrap());
        assert_eq!((trampoline + prefix.len() + JUMP_BYTES) as isize + rel as isize, (target + prefix.len()) as isize);
    }

    #[test]
    fn a_site_is_in_reach_only_within_a_rel32_jump_of_the_whole_region() {
        let limit = i32::MAX as usize - JUMP_BYTES;
        assert!(site_in_reach(0x1000, SLOT_BYTES, (0x1000 + limit - 8, 0x1000 + limit)));
        assert!(!site_in_reach(0x1000, SLOT_BYTES, (0x1000 + limit - 8, 0x1001 + limit)));
        assert!(site_in_reach(0x1000 + limit - SLOT_BYTES, SLOT_BYTES, (0x1000, 0x1008)));
        assert!(!site_in_reach(0x1001 + limit - SLOT_BYTES, SLOT_BYTES, (0x1000, 0x1008)));
        assert!(!site_in_reach(usize::MAX - 8, SLOT_BYTES, (usize::MAX - 0x1000, usize::MAX - 0xff8)));
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn a_detour_that_cannot_move_its_entry_gives_its_region_back() {
        let _regions = crate::lock(&REGIONS);
        unsafe {
            let code = VirtualAlloc(std::ptr::null(), PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
            assert_ne!(code, 0);
            let site = [(code, code + 7)];
            let first = alloc_region(code, SLOT_BYTES, &site);
            assert_ne!(first, 0);
            VirtualFree(first as _, 0, MEM_RELEASE);
            let displacement = if first < code { i32::MAX - 0x10 } else { i32::MIN + 0x10 };
            let entry = [&[0x48, 0x8b, 0x05][..], &displacement.to_le_bytes(), &[0xc3]].concat();
            std::ptr::copy_nonoverlapping(entry.as_ptr(), code as *mut u8, entry.len());
            assert!(prepare(code, 0x1000).is_err());
            let again = alloc_region(code, SLOT_BYTES, &site);
            assert_eq!(again, first);
            VirtualFree(again as _, 0, MEM_RELEASE);
            VirtualFree(code as _, 0, MEM_RELEASE);
        }
    }

    static ORIGINAL_PROBE: AtomicUsize = AtomicUsize::new(0);
    static SEEN: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn probe_target(value: u32) -> u32 {
        let mut acc = value;
        for _ in 0..4 {
            acc = acc.wrapping_mul(3).wrapping_add(1);
        }
        acc
    }

    unsafe extern "system" fn probe_replacement(value: u32) -> u32 {
        SEEN.fetch_add(1, Relaxed);
        let original: unsafe extern "system" fn(u32) -> u32 = std::mem::transmute(ORIGINAL_PROBE.load(Acquire));
        original(value).wrapping_add(10)
    }

    #[test]
    fn a_detour_on_an_ordinary_function_round_trips() {
        let _regions = crate::lock(&REGIONS);
        let target = std::hint::black_box(probe_target as *const () as usize);
        let original = unsafe { *(target as *const [u8; JUMP_BYTES]) };
        let (trampoline, entry, moved) = unsafe { prepare(target, probe_replacement as *const () as usize) }.unwrap();
        ORIGINAL_PROBE.store(trampoline, Release);
        unsafe { activate(target, entry, trampoline, moved) }.unwrap();
        let call: unsafe extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(target) };
        let answer = unsafe { call(1) };
        unsafe { activate(target, original, trampoline, moved) }.unwrap();
        let again = unsafe { call(1) };
        assert_eq!(answer, 131);
        assert_eq!(again, 121);
        assert_eq!(SEEN.load(Relaxed), 1);
    }

    static ORIGINAL_STEP: AtomicUsize = AtomicUsize::new(0);
    static STOP: AtomicBool = AtomicBool::new(false);
    static REPLACED: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn step_replacement(value: u32) -> u32 {
        let original: unsafe extern "C" fn(u32) -> u32 = std::mem::transmute(ORIGINAL_STEP.load(Acquire));
        original(value) + 100
    }

    #[test]
    fn threads_calling_the_entry_while_it_changes_keep_their_answers() {
        let _regions = crate::lock(&REGIONS);
        // mov eax, ecx (x86: mov eax, [esp + 4]); add eax, 1; ret: the entry jump covers the first two.
        let code: &[u8] = if WIDE { &[0x89, 0xc8, 0x83, 0xc0, 0x01, 0xc3] } else { &[0x8b, 0x44, 0x24, 0x04, 0x83, 0xc0, 0x01, 0xc3] };
        let target = unsafe { VirtualAlloc(std::ptr::null(), PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) } as usize;
        assert_ne!(target, 0);
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), target as *mut u8, code.len()) };
        let original = unsafe { *(target as *const [u8; JUMP_BYTES]) };
        let (trampoline, entry, moved) = unsafe { prepare(target, step_replacement as *const () as usize) }.unwrap();
        assert!(moved > 2);
        ORIGINAL_STEP.store(trampoline, Release);
        let callers: Vec<_> = (0..2)
            .map(|_| {
                std::thread::spawn(move || {
                    let call: unsafe extern "C" fn(u32) -> u32 = unsafe { std::mem::transmute(target) };
                    let mut value = 0u32;
                    while !STOP.load(Acquire) {
                        let answer = unsafe { call(value) };
                        assert!(answer == value + 1 || answer == value + 101, "{value} gave {answer}");
                        if answer == value + 101 {
                            REPLACED.fetch_add(1, Relaxed);
                        }
                        value = (value + 1) % 1_000_000;
                    }
                })
            })
            .collect();
        for _ in 0..60 {
            unsafe { activate(target, entry, trampoline, moved) }.unwrap();
            unsafe { activate(target, original, trampoline, moved) }.unwrap();
        }
        STOP.store(true, Release);
        for caller in callers {
            caller.join().unwrap();
        }
        assert!(REPLACED.load(Relaxed) > 0);
    }

    #[cfg(target_pointer_width = "64")]
    mod beyond_the_address_space_of_a_jump {
        use super::*;

        #[test]
        fn the_thunk_carries_all_eight_address_bytes() {
            let mut wide = [0u8; SLOT_BYTES];
            assert_eq!(write_thunk(&mut wide, 0x7ff0_1234_5678, true), 12);
            assert_eq!(&wide[..12], &[0x48, 0xb8, 0x78, 0x56, 0x34, 0x12, 0xf0, 0x7f, 0, 0, 0xff, 0xe0]);
        }

        #[test]
        fn a_detour_refuses_a_trampoline_its_jump_cannot_reach() {
            let mut out = [0u8; SLOT_BYTES];
            assert!(emit_detour(0x1000, 0x8000_1010, 0x900, &[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a], false, &mut out).is_none());
            assert!(emit_detour(0x8000_1000, 0, 0x900, &[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a], false, &mut out).is_none());
        }
    }
}
