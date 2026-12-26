//! Counts the game's repair and refund writes to the BWGame root page: through the stubs of the code patches where the game's code
//! carries them (`codehook`), else with the page read-only while the game steps frames, each faulting write running out of line.
//! The game reads a saved game into the page with a system call that cannot fault: `fileread` opens the pages for that one read (`around_read`).
//! No single-step trap: the x86 build's network games stop when the game thread takes single-step exceptions.

use std::cell::Cell;
use std::sync::atomic::AtomicI32;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, MutexGuard, OnceLock};

use bwrapi_engine::{ResourceTotals, RESOURCE_SLOTS};
use bwrapi_layout::{Layout, ResourceWrite};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, FlushInstructionCache, EXCEPTION_POINTERS};
use windows_sys::Win32::System::Memory::{
    VirtualAlloc, VirtualProtect, VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READONLY,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::detour::{instruction, set_instruction};
use crate::instruction::{call_register, relocatable_length, relocated_code, restore_state, save_state, LONGEST, RELOCATED_MAX, WIDE};

const PAGE: usize = 0x1000;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const WRITE_OPERATION: usize = 1;
const CODE_BYTES: usize = 0x10000;
const BEFORE_EXIT: usize = 0x80;
const EXIT_BYTES: usize = 0x100;
const SLOT_BYTES: usize = 0x40;
const SLOTS: usize = (CODE_BYTES - EXIT_BYTES) / SLOT_BYTES;
const _: () = assert!(RELOCATED_MAX <= SLOT_BYTES);

/// Nothing that holds this lock writes to the watched pages, so the exception handler can wait for it.
static PAGES: Mutex<Pages> = Mutex::new(Pages {
    first: 0,
    end: 0,
    root: 0,
    minerals: 0,
    gas: 0,
    own: 0,
    armed: false,
    open: false,
    openers: 0,
    relocated: [0; SLOTS],
    relocated_count: 0,
});
static SITES: OnceLock<Sites> = OnceLock::new();
/// Per BWGame player slot: repaired minerals, repaired gas, refunded minerals, refunded gas.
static TOTALS: [[AtomicI32; 4]; RESOURCE_SLOTS] = [const { [const { AtomicI32::new(0) }; 4] }; RESOURCE_SLOTS];
/// The totals at the last frames of the match: a match the game puts back to one of them counts on from there, as
/// the frames it plays again write their repairs and refunds once more.
static KEPT: Mutex<Kept> = Mutex::new(Kept { frames: [u32::MAX; KEPT_FRAMES], totals: [[[0; 4]; RESOURCE_SLOTS]; KEPT_FRAMES], next: 0 });
const KEPT_FRAMES: usize = 32;

type Totals = [[i32; 4]; RESOURCE_SLOTS];

struct Kept {
    frames: [u32; KEPT_FRAMES],
    totals: [Totals; KEPT_FRAMES],
    next: usize,
}

/// The pages stay known after a stop: a write that faulted before they opened still reaches the handler and runs again.
struct Pages {
    first: usize,
    end: usize,
    root: usize,
    minerals: usize,
    gas: usize,
    own: u32,
    armed: bool,
    /// An unrelocatable write left the pages writable.
    open: bool,
    /// Reads and single writes running while the pages are writable.
    openers: usize,
    relocated: [usize; SLOTS],
    relocated_count: usize,
}

impl Pages {
    fn reprotect(&self) -> bool {
        let protection = if self.armed && !self.open && self.openers == 0 { PAGE_READONLY } else { self.own };
        let mut previous = 0;
        unsafe { VirtualProtect(self.first as _, self.end - self.first, protection, &mut previous) != 0 }
    }

    fn arrays(&self) -> [i32; RESOURCE_SLOTS * 2] {
        let minerals = (self.root + self.minerals) as *const i32;
        let gas = (self.root + self.gas) as *const i32;
        std::array::from_fn(|index| unsafe {
            if index < RESOURCE_SLOTS {
                minerals.add(index).read_volatile()
            } else {
                gas.add(index - RESOURCE_SLOTS).read_volatile()
            }
        })
    }
}

fn pages() -> MutexGuard<'static, Pages> {
    crate::lock(&PAGES)
}

struct Sites {
    module: usize,
    repairs: &'static [ResourceWrite],
    refunds: &'static [ResourceWrite],
    frame_step: usize,
    code: usize,
}

impl Sites {
    /// First TOTALS column the kind adds to: 0 repair, 2 refund.
    fn kind(&self, address: usize) -> Option<usize> {
        let rva = address.checked_sub(self.module)?;
        let written = |writes: &[ResourceWrite]| writes.iter().any(|write| write.at == rva);
        if written(self.repairs) {
            Some(0)
        } else if written(self.refunds) {
            Some(2)
        } else {
            None
        }
    }

    fn is_frame_step(&self, address: usize) -> bool {
        address.wrapping_sub(self.module) == self.frame_step
    }

    unsafe fn relocated(&self, pages: &mut Pages, address: usize) -> Option<usize> {
        let slot_address = |slot: usize| self.code + EXIT_BYTES + slot * SLOT_BYTES;
        if let Some(slot) = pages.relocated[..pages.relocated_count].iter().position(|&seen| seen == address) {
            return Some(slot_address(slot));
        }
        let slot = pages.relocated_count;
        if self.code == 0 || slot == SLOTS {
            return None;
        }
        let mut region: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        if VirtualQuery(address as _, &mut region, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
            return None;
        }
        let region_end = region.BaseAddress as usize + region.RegionSize;
        let bytes = std::slice::from_raw_parts(address as *const u8, LONGEST.min(region_end - address));
        let length = relocatable_length(bytes, WIDE)?;
        let at = slot_address(slot);
        let mut code = [0; RELOCATED_MAX];
        let before = self.is_frame_step(address).then_some(self.code + BEFORE_EXIT);
        let code_length = relocated_code(before, &bytes[..length], at, self.code, address + length, WIDE, &mut code);
        write_code(at, &code[..code_length])?;
        pages.relocated[slot] = address;
        pages.relocated_count = slot + 1;
        Some(at)
    }
}

fn exit_code(after: usize, wide: bool) -> Vec<u8> {
    let mut code = save_state(wide);
    code.extend(call_register(after, wide));
    code.extend(restore_state(wide));
    code.push(0xc3);
    code
}

/// The memory stays executable for other threads running it meanwhile.
unsafe fn write_code(at: usize, code: &[u8]) -> Option<()> {
    crate::detour::with_writable(at, code.len(), |at| {
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
    })?;
    FlushInstructionCache(GetCurrentProcess(), at as _, code.len());
    Some(())
}

#[derive(Clone, Copy)]
struct Pending {
    /// `None` when the write counts nothing.
    kind: Option<usize>,
    before: [i32; RESOURCE_SLOTS * 2],
}

thread_local! {
    static PENDING: Cell<Option<Pending>> = const { Cell::new(None) };
}

pub(crate) fn watch(module: usize, layout: &Layout, root: Option<usize>, new_match: bool) {
    // The game's own code carries the hooks: no pages to protect, only the root and the totals follow the match.
    if crate::codehook::active() {
        let mut pages = pages();
        pages.minerals = layout.bwgame.minerals_offset;
        pages.gas = layout.bwgame.gas_offset;
        let Some(root) = root else {
            pages.root = 0;
            return;
        };
        if new_match {
            for player in &TOTALS {
                for total in player {
                    total.store(0, Relaxed);
                }
            }
        }
        pages.root = root;
        return;
    }
    {
        let mut pages = pages();
        if !new_match && pages.armed && root == Some(pages.root) {
            if pages.open {
                pages.open = false;
                pages.reprotect();
            }
            return;
        }
        if pages.armed {
            pages.armed = false;
            pages.reprotect();
        }
    }
    let Some(root) = root else { return };
    let sites = layout.resource_writes;
    SITES.get_or_init(|| unsafe {
        let code = VirtualAlloc(std::ptr::null(), CODE_BYTES, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READ) as usize;
        let exits = code != 0
            && write_code(code, &exit_code(after_write as extern "C" fn() as usize, WIDE)).is_some()
            && write_code(code + BEFORE_EXIT, &exit_code(before_frame_step as extern "C" fn() as usize, WIDE)).is_some();
        let code = if exits { code } else { 0 };
        AddVectoredExceptionHandler(1, Some(handler));
        crate::fileread::install();
        Sites { module, repairs: sites.repairs, refunds: sites.refunds, frame_step: sites.frame_step, code }
    });
    if new_match {
        for player in &TOTALS {
            for total in player {
                total.store(0, Relaxed);
            }
        }
    }
    let first = root & !(PAGE - 1);
    let end = (root + layout.bwgame.frame_count_offset + 4 + PAGE - 1) & !(PAGE - 1);
    let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { VirtualQuery(first as _, &mut region, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
        return;
    }
    let mut pages = pages();
    pages.first = first;
    pages.end = end;
    pages.root = root;
    pages.minerals = layout.bwgame.minerals_offset;
    pages.gas = layout.bwgame.gas_offset;
    pages.own = region.Protect;
    pages.armed = true;
    pages.open = false;
    pages.armed = pages.reprotect();
}

pub(crate) fn follow_frame(frame: Option<u32>, new_match: bool) {
    let Some(frame) = frame else { return };
    let now = std::array::from_fn(|player| TOTALS[player].each_ref().map(|total| total.load(Relaxed)));
    if let Some(back) = crate::lock(&KEPT).follow(frame, new_match, now) {
        for (total, value) in TOTALS.iter().flatten().zip(back.iter().flatten()) {
            total.store(*value, Relaxed);
        }
    }
}

impl Kept {
    /// Keeps the totals of `frame`, or gives those of the latest kept frame not after it when the match went back.
    fn follow(&mut self, frame: u32, new_match: bool, now: Totals) -> Option<Totals> {
        if new_match {
            self.frames = [u32::MAX; KEPT_FRAMES];
        }
        let known = |kept: &Self, slot: usize| kept.frames[slot] != u32::MAX;
        let mut back = None;
        if (0..KEPT_FRAMES).any(|slot| known(self, slot) && self.frames[slot] > frame) {
            back = (0..KEPT_FRAMES)
                .filter(|&slot| known(self, slot) && self.frames[slot] <= frame)
                .max_by_key(|&slot| self.frames[slot])
                .map(|slot| self.totals[slot]);
            for slot in 0..KEPT_FRAMES {
                if known(self, slot) && self.frames[slot] >= frame {
                    self.frames[slot] = u32::MAX;
                }
            }
        }
        let latest = (self.next + KEPT_FRAMES - 1) % KEPT_FRAMES;
        let slot = if self.frames[latest] == frame {
            latest
        } else {
            let slot = self.next;
            self.next = (slot + 1) % KEPT_FRAMES;
            slot
        };
        self.frames[slot] = frame;
        self.totals[slot] = back.unwrap_or(now);
        back
    }
}

/// The watcher's close of pages an unrelocatable write opened: a write still running in place faults once more and opens them again.
pub(crate) fn close_opened() {
    let mut pages = pages();
    if pages.armed && pages.open {
        pages.open = false;
        pages.reprotect();
    }
}

pub(crate) fn totals() -> Option<[ResourceTotals; RESOURCE_SLOTS]> {
    let watching = if crate::codehook::active() { pages().root != 0 } else { pages().armed };
    if !watching {
        return None;
    }
    Some(std::array::from_fn(|slot| {
        let [repaired_minerals, repaired_gas, refunded_minerals, refunded_gas] = TOTALS[slot].each_ref().map(|total| total.load(Relaxed));
        ResourceTotals { repaired_minerals, repaired_gas, refunded_minerals, refunded_gas }
    }))
}

/// Runs a system read into `[buffer, buffer + length)`: the watched pages are writable for the call when it reaches them, and `read` is told so.
pub(crate) fn around_read<R>(buffer: usize, length: usize, read: impl FnOnce(bool) -> R) -> R {
    let opened = {
        let mut pages = pages();
        let reaches = pages.armed && buffer < pages.end && buffer.saturating_add(length) > pages.first;
        if reaches {
            pages.openers += 1;
            pages.reprotect();
        }
        reaches
    };
    let result = read(opened);
    if opened {
        let mut pages = pages();
        pages.openers -= 1;
        pages.reprotect();
    }
    result
}

unsafe extern "system" fn handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    let record = &*(*info).ExceptionRecord;
    let context = &mut *(*info).ContextRecord;
    if record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION || record.NumberParameters < 2 || record.ExceptionInformation[0] != WRITE_OPERATION {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let mut pages = pages();
    let target = record.ExceptionInformation[1];
    let Some(sites) = SITES.get().filter(|_| (pages.first..pages.end).contains(&target)) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    let address = instruction(context);
    match crate::contained("resource writes", || sites.relocated(&mut pages, address)).flatten() {
        // The page opens only after the frame hook ran, so the game's writes
        // the hook's commands make are seen like any other.
        Some(relocated) if sites.is_frame_step(address) => set_instruction(context, relocated),
        Some(relocated) => {
            PENDING.set(Some(Pending { kind: sites.kind(address), before: pages.arrays() }));
            pages.openers += 1;
            pages.reprotect();
            set_instruction(context, relocated);
        }
        // Not relocatable: the write runs in place and the pages stay writable, uncounted, until the watcher or a
        // frame boundary closes them. Left open, the frame-count write would not fault and no step would pass.
        None => {
            pages.open = true;
            pages.reprotect();
        }
    }
    EXCEPTION_CONTINUE_EXECUTION
}

extern "C" fn before_frame_step() {
    let _ = crate::contained("frame step", crate::hook::frame_step);
    let mut pages = pages();
    // The pending write only opens the pages; it counts nothing here.
    PENDING.set(Some(Pending { kind: None, before: pages.arrays() }));
    pages.openers += 1;
    pages.reprotect();
}

extern "C" fn after_write() {
    let pending = PENDING.take();
    let mut pages = pages();
    if let Some(Pending { kind: Some(kind), before }) = pending {
        let _ = crate::contained("resource writes", || add(kind, &before, &pages.arrays()));
    }
    pages.openers -= 1;
    pages.reprotect();
}

/// The code-hook stubs: the same snapshot and difference the faulting path takes, with no pages to arm or rearm.
pub(crate) fn economy_before(kind: usize) {
    let before = {
        let pages = pages();
        if pages.root == 0 {
            return;
        }
        pages.arrays()
    };
    PENDING.set(Some(Pending { kind: Some(kind), before }));
}

pub(crate) fn economy_after(kind: usize) {
    let Some(Pending { kind: Some(pending), before }) = PENDING.take() else {
        return;
    };
    let pages = pages();
    if pages.root != 0 && pending == kind {
        add(kind, &before, &pages.arrays());
    }
}

fn add(kind: usize, before: &[i32; RESOURCE_SLOTS * 2], after: &[i32; RESOURCE_SLOTS * 2]) {
    for (index, (after, before)) in after.iter().zip(before).enumerate() {
        let (slot, gas) = (index % RESOURCE_SLOTS, index / RESOURCE_SLOTS);
        let change = after.wrapping_sub(*before);
        // A repair takes from the player, a refund gives back.
        let amount = if kind == 0 { change.wrapping_neg() } else { change };
        if change != 0 {
            TOTALS[slot][kind + gas].fetch_add(amount, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::{Acquire, Release};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Memory::{VirtualFree, MEM_RELEASE, PAGE_READWRITE};

    fn protection(address: usize) -> u32 {
        let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        unsafe { VirtualQuery(address as _, &mut region, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
        region.Protect
    }

    fn write(address: usize, value: usize) {
        unsafe { (address as *mut usize).write_volatile(value) };
    }

    fn read(address: usize) -> usize {
        unsafe { (address as *const usize).read_volatile() }
    }

    fn watch_root(root: Option<usize>) {
        watch(0, Layout::SUPPORTED[0], root, true);
    }

    #[test]
    fn a_match_put_back_counts_on_from_the_totals_it_had_then() {
        let mut kept = Kept { frames: [u32::MAX; KEPT_FRAMES], totals: [[[0; 4]; RESOURCE_SLOTS]; KEPT_FRAMES], next: 0 };
        let totals = |repaired: i32| {
            let mut totals = [[0; 4]; RESOURCE_SLOTS];
            totals[1][0] = repaired;
            totals
        };
        for frame in 100..=110 {
            assert_eq!(kept.follow(frame, frame == 100, totals(frame as i32)), None);
        }
        assert_eq!(kept.follow(110, false, totals(110)), None, "a frame that stands keeps one entry");
        assert_eq!(kept.follow(107, false, totals(130)), Some(totals(107)));
        assert_eq!(kept.follow(108, false, totals(108)), None);
        assert_eq!(kept.follow(106, false, totals(140)), Some(totals(106)));
        assert_eq!(kept.follow(90, false, totals(150)), None, "nothing kept that early");
        assert_eq!(kept.follow(80, true, totals(0)), None, "a new match keeps nothing of the last");
        assert_eq!(kept.follow(81, false, totals(1)), None);
    }

    #[test]
    fn the_pages_follow_the_watch_while_writes_reads_and_stops_race() {
        static STOP: AtomicBool = AtomicBool::new(false);
        static DONE: AtomicUsize = AtomicUsize::new(0);
        static WRITTEN: AtomicUsize = AtomicUsize::new(0);
        let span = (Layout::SUPPORTED[0].bwgame.frame_count_offset + 4 + PAGE - 1) & !(PAGE - 1);
        let memory = unsafe { VirtualAlloc(std::ptr::null(), span + 2 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
        assert_ne!(memory, 0);
        let (root, outside) = (memory, memory + span + PAGE);

        watch_root(Some(root));
        assert_eq!(protection(root), PAGE_READONLY);
        write(root + 0x100, 3);
        assert_eq!((read(root + 0x100), protection(root)), (3, PAGE_READONLY));
        around_read(root + 8, 16, |opened| {
            assert!(opened);
            assert_eq!(protection(root), PAGE_READWRITE);
        });
        assert_eq!(protection(root), PAGE_READONLY);
        let left = |opened: bool| {
            assert!(!opened);
            assert_eq!(protection(root), PAGE_READONLY);
        };
        around_read(outside, PAGE, left);
        around_read(root - 64, 64, left);

        let threads: [fn(usize); 3] = [
            |root| {
                let mut value = 0;
                while !STOP.load(Acquire) {
                    value += 1;
                    write(root + 0x108, value);
                    assert_eq!(read(root + 0x108), value);
                }
                WRITTEN.store(value, Release);
            },
            |root| {
                while !STOP.load(Acquire) {
                    around_read(root + 0x40, 8, |opened| {
                        if opened {
                            assert_eq!(protection(root), PAGE_READWRITE);
                        }
                    });
                }
            },
            |root| {
                while !STOP.load(Acquire) {
                    watch_root(Some(root));
                    watch_root(None);
                }
            },
        ];
        for thread in threads {
            std::thread::spawn(move || {
                thread(root);
                DONE.fetch_add(1, Release);
            });
        }
        std::thread::sleep(Duration::from_millis(300));
        STOP.store(true, Release);
        let deadline = Instant::now() + Duration::from_secs(10);
        while DONE.load(Acquire) < threads.len() {
            assert!(Instant::now() < deadline, "a thread is stuck or failed");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(WRITTEN.load(Acquire) > 0);

        assert_eq!(pages().openers, 0);
        watch_root(Some(root));
        assert_eq!(protection(root), PAGE_READONLY);
        assert!(totals().is_some());
        watch_root(None);
        assert_eq!(protection(root), PAGE_READWRITE);
        assert!(totals().is_none());
        around_read(root, PAGE, |opened| assert!(!opened));
        unsafe { VirtualFree(memory as _, 0, MEM_RELEASE) };
    }
}
