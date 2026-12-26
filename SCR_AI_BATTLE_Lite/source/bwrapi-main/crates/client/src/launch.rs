//! What a start sets up around the game process: its environment and room for one more game.

use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentProcessId, OpenEventW, OpenProcess, ReleaseMutex, WaitForSingleObject, PROCESS_DUP_HANDLE,
    PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};

/// The caller's environment with `additions` put in, a name of the caller's replaced, as `CreateProcessW` takes it
/// with `CREATE_UNICODE_ENVIRONMENT`: sorted by name, each `NAME=value` NUL-terminated, and one more NUL.
pub fn environment_block(additions: &[(OsString, OsString)]) -> Vec<u16> {
    let key = |name: &OsStr| name.to_string_lossy().to_uppercase();
    let mut variables: Vec<(OsString, OsString)> =
        std::env::vars_os().filter(|(name, _)| additions.iter().all(|(added, _)| key(added) != key(name))).chain(additions.iter().cloned()).collect();
    variables.sort_by_key(|(name, _)| key(name));
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

const SYSTEM_EXTENDED_HANDLE_INFORMATION: u32 = 64;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const OBJECT_NAME_INFORMATION: u32 = 1;
const OBJECT_TYPE_INFORMATION: u32 = 2;

#[repr(C)]
struct HandleEntry {
    object: usize,
    process_id: usize,
    handle: usize,
    granted_access: u32,
    creator_back_trace_index: u16,
    object_type_index: u16,
    attributes: u32,
    reserved: u32,
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

type QuerySystemInformation = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
type QueryObject = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;

/// Closes, in every running process of `executable`'s file name but this one and `kept`, its handle to the game's
/// single-instance event, so a game started next does not end at once. False when a game's handles could not be looked
/// through or its event not closed, so its event may still be there.
pub fn close_instance_events(executable: &Path, kept: Option<u32>) -> bool {
    let Some(file) = executable.file_name().map(|name| name.to_string_lossy().to_lowercase()) else {
        return false;
    };
    let own = unsafe { GetCurrentProcessId() };
    let mut games = Vec::new();
    crate::system::visit_processes(|pid, _, name| {
        if pid != own && Some(pid) != kept && name.to_lowercase() == file {
            games.push(pid);
        }
        false
    });
    if games.is_empty() {
        return true;
    }
    let Some(handles) = Handles::read() else {
        return false;
    };
    let mut all = true;
    for pid in games {
        let owner = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, pid) };
        if owner == 0 {
            all = false;
            continue;
        }
        if let Some(handle) = handles.instance_event(pid, owner) {
            let mut ignored = 0;
            all &= unsafe { DuplicateHandle(owner, handle as HANDLE, 0, &mut ignored, 0, 0, DUPLICATE_CLOSE_SOURCE) } != 0;
        }
        unsafe { CloseHandle(owner) };
    }
    all
}

/// Whether the game `pid` holds the single-instance event.
fn holds_instance_event(pid: u32) -> bool {
    let owner = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, pid) };
    if owner == 0 {
        return false;
    }
    let holds = Handles::read().is_some_and(|handles| handles.instance_event(pid, owner).is_some());
    unsafe { CloseHandle(owner) };
    holds
}

/// The handle table of the whole system, as one read of it gives it.
struct Handles {
    table: Vec<usize>,
    query_object: QueryObject,
}

impl Handles {
    fn read() -> Option<Self> {
        let query_system: QuerySystemInformation =
            unsafe { std::mem::transmute(crate::system::procedure("ntdll.dll", b"NtQuerySystemInformation\0")?) };
        let query_object: QueryObject = unsafe { std::mem::transmute(crate::system::procedure("ntdll.dll", b"NtQueryObject\0")?) };
        Some(Self { table: handle_table(query_system)?, query_object })
    }

    /// The handle of process `pid`, opened as `owner`, to the single-instance event.
    fn instance_event(&self, pid: u32, owner: HANDLE) -> Option<usize> {
        let count = unsafe { self.table.as_ptr().cast::<usize>().read_unaligned() };
        let entries = unsafe { self.table.as_ptr().cast::<u8>().add(2 * size_of::<usize>()).cast::<HandleEntry>() };
        (0..count)
            .map(|index| unsafe { entries.add(index).read_unaligned() })
            .find(|entry| entry.process_id == pid as usize && is_instance_event(self.query_object, owner, entry.handle))
            .map(|entry| entry.handle)
    }
}

/// The table grows between the size query and the read, so it is asked for again until it fits.
fn handle_table(query: QuerySystemInformation) -> Option<Vec<usize>> {
    let mut words = 1 << 17;
    loop {
        let mut table = vec![0usize; words];
        let mut needed = 0u32;
        let bytes = (words * size_of::<usize>()) as u32;
        let status = unsafe { query(SYSTEM_EXTENDED_HANDLE_INFORMATION, table.as_mut_ptr().cast(), bytes, &mut needed) };
        match status {
            0 => return Some(table),
            STATUS_INFO_LENGTH_MISMATCH => words = (needed as usize / size_of::<usize>()).max(words) + (1 << 14),
            _ => return None,
        }
    }
}

/// Only an event's name is asked for: asking the name of some other kinds of handle can block.
fn is_instance_event(query: QueryObject, owner: HANDLE, handle: usize) -> bool {
    let mut copy = 0;
    let duplicated = unsafe { DuplicateHandle(owner, handle as HANDLE, GetCurrentProcess(), &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) };
    if duplicated == 0 {
        return false;
    }
    let found = object_text(query, copy, OBJECT_TYPE_INFORMATION).as_deref() == Some("Event")
        && object_text(query, copy, OBJECT_NAME_INFORMATION).is_some_and(|name| name.ends_with(bwrapi_layout::process::INSTANCE_EVENT));
    unsafe { CloseHandle(copy) };
    found
}

fn object_text(query: QueryObject, handle: HANDLE, class: u32) -> Option<String> {
    let mut buffer = vec![0usize; 512];
    let mut length = 0u32;
    let bytes = (buffer.len() * size_of::<usize>()) as u32;
    if unsafe { query(handle, class, buffer.as_mut_ptr().cast(), bytes, &mut length) } != 0 {
        return None;
    }
    let text = unsafe { &*buffer.as_ptr().cast::<UnicodeString>() };
    if text.buffer.is_null() || text.length == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text.buffer, usize::from(text.length) / 2) }))
}

/// Whether a running game holds the single-instance event, which ends a game started beside it at once.
pub fn instance_event_exists() -> bool {
    let name = bwrapi_protocol::names::wide(bwrapi_layout::process::INSTANCE_EVENT);
    let event = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if event != 0 {
        unsafe { CloseHandle(event) };
    }
    event != 0
}

/// How long a started game gets to make its single-instance event.
const EVENT_WAIT: Duration = Duration::from_secs(20);

/// How long a start waits for the turn of the starts before it: longer than each of them takes at most.
const TURN_WAIT_MS: u32 = 120_000;

/// What became of a started game's single-instance event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventWait {
    /// The game holds the event and no other game of its executable does.
    Held,
    /// The game ended before it held the event, as it does at once beside a game that holds it.
    Ended,
    /// The game ran for [`EVENT_WAIT`] without being seen to hold the event.
    TimedOut,
}

/// One game starts at a time on the machine, from the closing of the other games' single-instance event until the new
/// game holds its own: a game started inside that gap would find no event to close and then end on finding the new
/// game's. Held until dropped, on the thread that took it.
pub struct StartTurn {
    mutex: HANDLE,
    thread: std::marker::PhantomData<*const ()>,
}

impl StartTurn {
    /// Waits for the turn of the starts before this one; an abandoned mutex (its owner ended) is taken all the same.
    pub fn take() -> Result<Self, String> {
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, bwrapi_protocol::names::start_turn_name().as_ptr()) };
        if mutex == 0 {
            return Err(format!("the turn to start a game cannot be made: {}", bwrapi_memory::windows_error(unsafe { GetLastError() })));
        }
        match unsafe { WaitForSingleObject(mutex, TURN_WAIT_MS) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self { mutex, thread: std::marker::PhantomData }),
            WAIT_TIMEOUT => {
                unsafe { CloseHandle(mutex) };
                Err(format!("another game start kept its turn for {} s", TURN_WAIT_MS / 1000))
            }
            _ => {
                let error = unsafe { GetLastError() };
                unsafe { CloseHandle(mutex) };
                Err(format!("waiting for the turn to start a game failed: {}", bwrapi_memory::windows_error(error)))
            }
        }
    }

    /// Returns when the game `pid` of `executable` holds its single-instance event, ended, or [`EVENT_WAIT`] passed.
    /// Until then the event is closed in any other game as soon as it shows, so a game started outside a turn, by hand
    /// among them, does not end this one.
    pub fn wait_for_event(&self, executable: &Path, pid: u32) -> EventWait {
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if process == 0 && bwrapi_memory::no_such_process(unsafe { GetLastError() }) {
            return EventWait::Ended;
        }
        let deadline = Instant::now() + EVENT_WAIT;
        let result = loop {
            if instance_event_exists() && close_instance_events(executable, Some(pid)) && holds_instance_event(pid) {
                break EventWait::Held;
            }
            let ended = if process == 0 {
                std::thread::sleep(Duration::from_millis(5));
                false
            } else {
                (unsafe { WaitForSingleObject(process, 5) }) == WAIT_OBJECT_0
            };
            if ended {
                break EventWait::Ended;
            }
            if Instant::now() >= deadline {
                break EventWait::TimedOut;
            }
        };
        if process != 0 {
            unsafe { CloseHandle(process) };
        }
        result
    }
}

impl Drop for StartTurn {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.mutex);
            CloseHandle(self.mutex);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};

    use super::*;

    const HOLDER_PARENT: &str = "BWRAPI_TEST_EVENT_HOLDER";

    /// Child entry of the test below: holds the single-instance event, and says after a line from its parent whether its handle is still open.
    #[test]
    #[ignore]
    fn event_holder() {
        if std::env::var(HOLDER_PARENT).is_err() {
            return;
        }
        let name = bwrapi_protocol::names::wide(bwrapi_layout::process::INSTANCE_EVENT);
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
        println!("held {}", u8::from(event != 0));
        std::io::stdout().flush().unwrap();
        std::io::stdin().lines().next();
        println!("handle {}", if unsafe { SetEvent(event) } != 0 { "open" } else { "closed" });
        std::io::stdout().flush().unwrap();
    }

    #[test]
    fn the_instance_event_closes_in_another_process_of_the_same_executable() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "launch::tests::event_holder", "--ignored", "--nocapture", "--test-threads=1"])
            .env(HOLDER_PARENT, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok);
        assert!(lines.by_ref().any(|line| line.ends_with("held 1")), "the child holds the event");
        assert!(holds_instance_event(child.id()) && !holds_instance_event(std::process::id()));
        assert!(close_instance_events(&std::env::current_exe().unwrap(), None));
        writeln!(child.stdin.take().unwrap()).unwrap();
        assert!(lines.any(|line| line.ends_with("handle closed")), "the child's handle is closed");
        child.wait().unwrap();
    }

    #[test]
    fn a_game_that_is_gone_is_ended() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "launch::tests::absent", "--test-threads=1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        drop(child);
        let turn = StartTurn::take().expect("a turn");
        assert_eq!(turn.wait_for_event(Path::new("StarCraft.exe"), pid), EventWait::Ended);
    }

    #[test]
    fn a_start_waits_for_the_turn_of_the_one_before() {
        let first = StartTurn::take().expect("the first turn");
        let second = std::thread::spawn(|| StartTurn::take().map(drop));
        std::thread::sleep(Duration::from_millis(150));
        assert!(!second.is_finished());
        drop(first);
        assert_eq!(second.join().unwrap(), Ok(()));
    }
}
