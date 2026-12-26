//! Frame callbacks run once per game frame, loop callbacks on every frame-hook pass that does not advance a frame, render
//! callbacks once per screen update before the game draws it.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::LocalKey;

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThreadId, OpenThread, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE, SYNCHRONIZATION_SYNCHRONIZE,
};

pub type FrameCallback = extern "C" fn(*mut c_void);

#[derive(Clone, Copy)]
struct Entry<C> {
    owner: usize,
    number: u64,
    callback: C,
    user: usize,
}

/// The registrations of one kind of callback `C`, called in the order they were first registered.
pub(crate) struct Registry<C: 'static> {
    entries: Mutex<Option<Arc<[Entry<C>]>>>,
    generation: AtomicU64,
    calling: AtomicU64,
    /// The thread of the call `calling` names.
    caller: AtomicIsize,
    /// Set when `calling` changes while a removal waits for it.
    changed: OnceLock<HANDLE>,
    waiting: AtomicUsize,
    any: AtomicBool,
    inside: &'static LocalKey<Cell<bool>>,
}

static FRAME: Registry<FrameCallback> = Registry::new(&RUNNING);
static LOOP: Registry<FrameCallback> = Registry::new(&RUNNING);
static RENDER: Registry<FrameCallback> = Registry::new(&RENDERING);
static NEXT_NUMBER: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// This thread, held open for as long as the process runs: a removal may wait on it after the thread ended.
    static THREAD: HANDLE = unsafe { OpenThread(SYNCHRONIZATION_SYNCHRONIZE, 0, GetCurrentThreadId()) };
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    static RENDERING: Cell<bool> = const { Cell::new(false) };
}

impl<C: Copy> Registry<C> {
    /// `inside` is true on a thread while one of this registry's callbacks runs on it.
    pub(crate) const fn new(inside: &'static LocalKey<Cell<bool>>) -> Self {
        Self {
            entries: Mutex::new(None),
            generation: AtomicU64::new(0),
            calling: AtomicU64::new(0),
            caller: AtomicIsize::new(0),
            changed: OnceLock::new(),
            waiting: AtomicUsize::new(0),
            any: AtomicBool::new(false),
            inside,
        }
    }

    fn snapshot(&self) -> Option<Arc<[Entry<C>]>> {
        crate::lock(&self.entries).clone()
    }

    pub(crate) fn set(&self, owner: usize, callback: Option<C>, user: *mut c_void) {
        let ended = {
            let mut registry = crate::lock(&self.entries);
            let mut entries: Vec<Entry<C>> = registry.as_deref().unwrap_or_default().to_vec();
            let number = NEXT_NUMBER.fetch_add(1, Ordering::Relaxed);
            let index = entries.iter().position(|entry| entry.owner == owner);
            let ended = index.map(|index| entries[index].number);
            match (index, callback) {
                (Some(index), Some(callback)) => entries[index] = Entry { owner, number, callback, user: user as usize },
                (None, Some(callback)) => entries.push(Entry { owner, number, callback, user: user as usize }),
                (Some(index), None) => {
                    entries.remove(index);
                }
                (None, None) => return,
            }
            self.any.store(!entries.is_empty(), Ordering::Release);
            *registry = (!entries.is_empty()).then(|| Arc::from(entries));
            self.generation.fetch_add(1, Ordering::SeqCst);
            ended
        };
        // A pass stores `calling` before it re-reads the generation, so a call that missed this change is seen here.
        if let Some(ended) = ended.filter(|_| !self.inside.get()) {
            if self.calling.load(Ordering::SeqCst) == ended {
                self.await_return(ended);
            }
        }
    }

    /// Waits until the call of registration `ended` in progress returned, or its thread ended inside it (a process exits
    /// from another thread by ending the others first).
    fn await_return(&self, ended: u64) {
        let changed = *self.changed.get_or_init(|| unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) });
        let handles = [self.caller.load(Ordering::SeqCst), changed];
        if handles.contains(&0) {
            return;
        }
        self.waiting.fetch_add(1, Ordering::SeqCst);
        loop {
            unsafe { ResetEvent(changed) };
            if self.calling.load(Ordering::SeqCst) != ended || unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } == WAIT_OBJECT_0 {
                break;
            }
        }
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }

    fn call(&self, number: u64) {
        self.calling.store(number, Ordering::SeqCst);
        if self.waiting.load(Ordering::SeqCst) != 0 {
            if let Some(&changed) = self.changed.get() {
                unsafe { SetEvent(changed) };
            }
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        !self.any.load(Ordering::Acquire)
    }

    /// Calls each registration with `call`, until one returns true; the result is whether one did.
    pub(crate) fn invoke(&self, mut call: impl FnMut(C, *mut c_void) -> bool) -> bool {
        let generation = self.generation.load(Ordering::SeqCst);
        let Some(entries) = self.snapshot() else { return false };
        let mut stopped = false;
        self.inside.set(true);
        self.caller.store(THREAD.with(|thread| *thread), Ordering::SeqCst);
        for entry in entries.iter() {
            self.call(entry.number);
            if self.generation.load(Ordering::SeqCst) != generation
                && !self.snapshot().is_some_and(|now| now.iter().any(|current| current.number == entry.number))
            {
                continue;
            }
            if call(entry.callback, entry.user as *mut c_void) {
                stopped = true;
                break;
            }
        }
        self.call(0);
        self.inside.set(false);
        stopped
    }
}

/// A replacement or removal from outside the game thread's callbacks returns once a call in progress of the registration it
/// ends has returned; that registration is not called again. One from inside a callback returns at once.
pub fn set(owner: usize, callback: Option<FrameCallback>, user: *mut c_void) {
    FRAME.set(owner, callback, user);
}

/// A registration removed or replaced earlier in the pass is not run.
pub fn invoke() {
    FRAME.invoke(|callback, user| {
        callback(user);
        false
    });
}

pub fn set_loop(owner: usize, callback: Option<FrameCallback>, user: *mut c_void) {
    LOOP.set(owner, callback, user);
}

pub fn invoke_loop() {
    LOOP.invoke(|callback, user| {
        callback(user);
        false
    });
}

pub fn has_loop() -> bool {
    !LOOP.is_empty()
}

pub fn set_render(owner: usize, callback: Option<FrameCallback>, user: *mut c_void) {
    RENDER.set(owner, callback, user);
}

/// A screen update the game draws inside a frame or loop callback (one that presses a menu button runs the game's dialog
/// loop), or inside a render callback, calls none.
pub fn invoke_render() {
    if RENDER.is_empty() || running() || RENDERING.get() {
        return;
    }
    RENDER.invoke(|callback, user| {
        callback(user);
        false
    });
}

pub fn running() -> bool {
    RUNNING.get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static LOG: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    static REMOVE_OTHER: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn mark(user: *mut c_void) {
        LOG.lock().unwrap().push(user as usize);
    }

    extern "C" fn remove_owner_two(user: *mut c_void) {
        LOG.lock().unwrap().push(user as usize);
        set(REMOVE_OTHER.load(Ordering::SeqCst), None, std::ptr::null_mut());
    }

    extern "C" fn replace_owner_three(user: *mut c_void) {
        LOG.lock().unwrap().push(user as usize);
        set(3, Some(mark), 33 as *mut c_void);
    }

    fn run() -> Vec<usize> {
        LOG.lock().unwrap().clear();
        invoke();
        LOG.lock().unwrap().clone()
    }

    #[test]
    fn registrations_run_in_order_replace_by_owner_and_end_with_it() {
        assert_eq!(run(), Vec::<usize>::new());

        set(1, Some(mark), 10 as *mut c_void);
        set(2, Some(mark), 20 as *mut c_void);
        set(3, Some(mark), 30 as *mut c_void);
        assert_eq!(run(), [10, 20, 30]);

        set(2, Some(mark), 21 as *mut c_void);
        assert_eq!(run(), [10, 21, 30]);

        set(1, None, std::ptr::null_mut());
        set(9, None, std::ptr::null_mut());
        assert_eq!(run(), [21, 30]);

        REMOVE_OTHER.store(3, Ordering::SeqCst);
        set(2, Some(remove_owner_two), 22 as *mut c_void);
        assert_eq!(run(), [22]);
        assert_eq!(run(), [22]);

        set(3, Some(mark), 30 as *mut c_void);
        set(2, Some(replace_owner_three), 23 as *mut c_void);
        assert_eq!(run(), [23]);
        set(2, Some(mark), 24 as *mut c_void);
        assert_eq!(run(), [24, 33]);

        set(2, None, std::ptr::null_mut());
        set(3, None, std::ptr::null_mut());
        assert_eq!(run(), Vec::<usize>::new());
    }

    fn call(callback: FrameCallback, user: *mut c_void) -> bool {
        callback(user);
        false
    }

    static WAITED: Registry<FrameCallback> = Registry::new(&RUNNING);
    static ENTERED: AtomicUsize = AtomicUsize::new(0);
    static PROCEED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    extern "C" fn held(_user: *mut c_void) {
        ENTERED.fetch_add(1, Ordering::SeqCst);
        while !PROCEED.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn a_removal_from_another_thread_returns_once_the_call_in_progress_returned_and_none_follows() {
        WAITED.set(1, Some(held), std::ptr::null_mut());
        let removed = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| WAITED.invoke(call));
            while ENTERED.load(Ordering::SeqCst) == 0 {
                std::thread::yield_now();
            }
            let remover = scope.spawn(|| {
                WAITED.set(1, None, std::ptr::null_mut());
                removed.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(!removed.load(Ordering::SeqCst), "the removal returned while its callback ran");
            PROCEED.store(true, Ordering::SeqCst);
            remover.join().unwrap();
        });
        assert!(removed.load(Ordering::SeqCst));
        WAITED.invoke(call);
        assert_eq!(ENTERED.load(Ordering::SeqCst), 1);
    }

    static ORPHANED: Registry<FrameCallback> = Registry::new(&RUNNING);
    static ORPHAN_ENTERED: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn never_returns(_user: *mut c_void) {
        ORPHAN_ENTERED.store(1, Ordering::SeqCst);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn a_removal_returns_when_the_thread_of_the_call_ended_inside_it() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::TerminateThread;

        ORPHANED.set(1, Some(never_returns), std::ptr::null_mut());
        let caller = std::thread::spawn(|| ORPHANED.invoke(call));
        while ORPHAN_ENTERED.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        assert_ne!(unsafe { TerminateThread(caller.as_raw_handle() as _, 0) }, 0);
        std::mem::forget(caller);
        ORPHANED.set(1, None, std::ptr::null_mut());
        assert!(ORPHANED.is_empty());
    }

    static SELF_REMOVED: Registry<FrameCallback> = Registry::new(&RUNNING);
    static SELF_CALLS: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn remove_itself(_user: *mut c_void) {
        SELF_CALLS.fetch_add(1, Ordering::SeqCst);
        SELF_REMOVED.set(1, None, std::ptr::null_mut());
    }

    #[test]
    fn a_removal_inside_the_callback_returns_at_once_and_none_follows() {
        SELF_REMOVED.set(1, Some(remove_itself), std::ptr::null_mut());
        SELF_REMOVED.invoke(call);
        SELF_REMOVED.invoke(call);
        assert_eq!(SELF_CALLS.load(Ordering::SeqCst), 1);
    }

    thread_local! {
        static TAKING: Cell<bool> = const { Cell::new(false) };
    }

    static TAKERS: Registry<extern "C" fn(*mut c_void) -> i32> = Registry::new(&TAKING);
    static TAKEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    extern "C" fn pass(user: *mut c_void) -> i32 {
        TAKEN.lock().unwrap().push(user as usize);
        0
    }

    extern "C" fn take(user: *mut c_void) -> i32 {
        TAKEN.lock().unwrap().push(user as usize);
        1
    }

    fn offer() -> (bool, Vec<usize>) {
        TAKEN.lock().unwrap().clear();
        let stopped = TAKERS.invoke(|callback, user| callback(user) != 0);
        (stopped, TAKEN.lock().unwrap().clone())
    }

    #[test]
    fn a_registration_that_stops_the_pass_keeps_the_later_ones_from_being_called() {
        assert!(TAKERS.is_empty());
        assert_eq!(offer(), (false, vec![]));

        TAKERS.set(1, Some(pass), 10 as *mut c_void);
        TAKERS.set(2, Some(take), 20 as *mut c_void);
        TAKERS.set(3, Some(pass), 30 as *mut c_void);
        assert!(!TAKERS.is_empty());
        assert_eq!(offer(), (true, vec![10, 20]));

        TAKERS.set(2, Some(pass), 21 as *mut c_void);
        assert_eq!(offer(), (false, vec![10, 21, 30]));

        TAKERS.set(1, Some(take), 11 as *mut c_void);
        TAKERS.set(1, None, std::ptr::null_mut());
        assert_eq!(offer(), (false, vec![21, 30]));

        TAKERS.set(2, None, std::ptr::null_mut());
        TAKERS.set(3, None, std::ptr::null_mut());
        assert!(TAKERS.is_empty());
        assert_eq!(offer(), (false, vec![]));
    }

    extern "C" fn noop(_user: *mut c_void) {}

    static LOOP_LOG: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    extern "C" fn mark_loop(user: *mut c_void) {
        LOOP_LOG.lock().unwrap().push(user as usize);
    }

    fn run_loop() -> Vec<usize> {
        LOOP_LOG.lock().unwrap().clear();
        invoke_loop();
        LOOP_LOG.lock().unwrap().clone()
    }

    #[test]
    fn loop_registrations_are_independent_of_frame_registrations() {
        assert!(!has_loop());
        set_loop(101, Some(mark_loop), std::ptr::dangling_mut::<c_void>());
        set_loop(102, Some(mark_loop), 2 as *mut c_void);
        assert!(has_loop());
        assert_eq!(run_loop(), [1, 2]);

        set_loop(101, Some(mark_loop), 3 as *mut c_void);
        assert_eq!(run_loop(), [3, 2]);

        set(101, Some(noop), 7 as *mut c_void);
        set(101, None, std::ptr::null_mut());
        assert_eq!(run_loop(), [3, 2]);

        set_loop(101, None, std::ptr::null_mut());
        assert_eq!(run_loop(), [2]);
        set_loop(102, None, std::ptr::null_mut());
        assert!(!has_loop());
        assert_eq!(run_loop(), Vec::<usize>::new());
    }

    static RENDER_LOG: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    extern "C" fn mark_render(user: *mut c_void) {
        RENDER_LOG.lock().unwrap().push(user as usize);
    }

    /// Changes its draw list and reads the render size as a tool that follows the cursor does, and renders again inside.
    extern "C" fn draw_inside(user: *mut c_void) {
        RENDER_LOG.lock().unwrap().push(user as usize);
        crate::draw::remove(user as usize);
        let _ = crate::draw::render_input();
        invoke_render();
    }

    extern "C" fn remove_itself_from_render(user: *mut c_void) {
        RENDER_LOG.lock().unwrap().push(user as usize);
        set_render(203, None, std::ptr::null_mut());
    }

    fn run_render() -> Vec<usize> {
        RENDER_LOG.lock().unwrap().clear();
        invoke_render();
        RENDER_LOG.lock().unwrap().clone()
    }

    #[test]
    fn render_registrations_run_in_order_and_not_inside_another_callback() {
        assert_eq!(run_render(), Vec::<usize>::new());
        set_render(201, Some(mark_render), 11 as *mut c_void);
        set_render(202, Some(draw_inside), 12 as *mut c_void);
        set_render(203, Some(mark_render), 13 as *mut c_void);
        assert_eq!(run_render(), [11, 12, 13]);

        set_render(201, Some(mark_render), 14 as *mut c_void);
        assert_eq!(run_render(), [14, 12, 13]);

        RUNNING.set(true);
        assert_eq!(run_render(), Vec::<usize>::new());
        RUNNING.set(false);

        set_render(203, Some(remove_itself_from_render), 15 as *mut c_void);
        assert_eq!(run_render(), [14, 12, 15]);
        assert_eq!(run_render(), [14, 12]);

        set_render(201, None, std::ptr::null_mut());
        set_render(202, None, std::ptr::null_mut());
        assert_eq!(run_render(), Vec::<usize>::new());
    }
}
