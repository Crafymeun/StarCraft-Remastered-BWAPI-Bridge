//! Outside the game: starts a game with `bwrapi.dll` in it or loads DLLs into a running game through a window hook.
//! A hook DLL loads only into a process of its own pointer width; a game of the other width goes through `bwrapi-inject.exe`.

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, FreeLibrary, GetLastError, HANDLE, HMODULE, HWND, LPARAM, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};
use windows_sys::Win32::System::ProcessStatus::{EnumProcessModulesEx, GetModuleFileNameExW, LIST_MODULES_ALL};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, CreateRemoteThread, GetCurrentProcess, GetExitCodeThread, IsWow64Process, OpenProcess, ResumeThread, TerminateProcess,
    WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, STARTUPINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx, SMTO_BLOCK, WH_CALLWNDPROC, WM_NULL,
};

use bwrapi_memory::{pe, MemoryError, ProcessId, WindowsProcessAttachment};

use bwrapi_protocol::input::{messages, pack, Keyboard, KEY_MESSAGE, MOUSE_MESSAGE};
use bwrapi_protocol::names::wide_os as wide;
use bwrapi_protocol::status::{failure_text, hook_state, GameStatus};
use bwrapi_protocol::window::{is_game_window, register_message, scan_code};

use crate::early;

/// The window hook `bwrapi.dll` exports for `inject`.
pub const HOOK_EXPORT: &str = "bwr_callwndproc";

const LOAD_TIMEOUT_MS: u32 = 5000;
const START_TIMEOUT_MS: u32 = 30_000;

type HookProcedure = unsafe extern "system" fn(i32, usize, isize) -> isize;

const INJECT_HELPER: &str = "bwrapi-inject.exe";

pub fn library_path() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };

    let mut module = 0;
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            library_path as *const () as *const u16,
            &mut module,
        )
    };
    if found == 0 {
        return None;
    }
    let mut buffer = vec![0u16; 1024];
    loop {
        let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if length == 0 {
            return None;
        }
        if length < buffer.len() {
            return Some(std::path::PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&buffer[..length])));
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

const EARLY_HOOK_EXPORT: &str = "bwr_early_hook";

/// A 32-bit process cannot list the modules of a 64-bit game, so it refuses that game before the game runs.
/// `environment` is a block of [`crate::environment_block`]; `None` gives the game the caller's own.
pub fn start(executable: &Path, arguments: &str, directory: Option<&Path>, dll_path: &Path, environment: Option<&[u16]>) -> Result<u32, String> {
    let absolute = |path: &Path| std::path::absolute(path).map_err(|error| format!("{}: {error}", path.display()));
    let executable = absolute(executable)?;
    let dll_path = absolute(dll_path)?;
    let directory = match directory {
        Some(directory) => absolute(directory)?,
        None => executable.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let process = StartedGame::create(&executable, arguments, Some(&directory), environment)?;
    let loaded = process
        .refuse_wider_game()
        .and_then(|()| {
            early::before_resume(process.process, process.pid, &executable, &dll_path).map_err(|reason| {
                format!("bwrapi.dll cannot load into game {} before its own code runs, so the code hooks cannot go in: {reason}", process.pid)
            })
        })
        .and_then(|()| process.resume())
        .and_then(|()| process.load_and_hook(&dll_path));
    match loaded {
        Ok(()) => Ok(process.pid),
        Err(error) => {
            process.kill();
            Err(error)
        }
    }
}

struct StartedGame {
    process: HANDLE,
    thread: HANDLE,
    pid: u32,
    main_thread_id: u32,
}

impl StartedGame {
    fn create(executable: &Path, arguments: &str, directory: Option<&Path>, environment: Option<&[u16]>) -> Result<Self, String> {
        let mut command = wide(std::ffi::OsStr::new(&format!("\"{}\" {arguments}", executable.display())));
        let directory = wide(directory.or_else(|| executable.parent()).unwrap_or(Path::new(".")).as_os_str());
        let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..unsafe { std::mem::zeroed() } };
        let mut information: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let created = unsafe {
            CreateProcessW(
                wide(executable.as_os_str()).as_ptr(),
                command.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_SUSPENDED | if environment.is_some() { CREATE_UNICODE_ENVIRONMENT } else { 0 },
                environment.map_or(std::ptr::null(), |block| block.as_ptr().cast()),
                directory.as_ptr(),
                &startup,
                &mut information,
            )
        };
        if created == 0 {
            return Err(format!("start {}: {}", executable.display(), std::io::Error::last_os_error()));
        }
        Ok(Self { process: information.hProcess, thread: information.hThread, pid: information.dwProcessId, main_thread_id: information.dwThreadId })
    }

    fn refuse_wider_game(&self) -> Result<(), String> {
        if wider_than_this_process(self.process) {
            return Err(format!("this 32-bit process cannot load bwrapi.dll into the 64-bit game {}: start it from a 64-bit process", self.pid));
        }
        Ok(())
    }

    /// A thread started while the process is still initializing runs once its loader has finished.
    fn call(&self, routine: usize, parameter: *const c_void) -> Result<u32, String> {
        let start: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { std::mem::transmute(routine) };
        let thread = unsafe { CreateRemoteThread(self.process, std::ptr::null(), 0, Some(start), parameter, 0, std::ptr::null_mut()) };
        if thread == 0 {
            return Err(format!("start a thread in game {}: {}", self.pid, std::io::Error::last_os_error()));
        }
        let waited = unsafe { WaitForSingleObject(thread, START_TIMEOUT_MS) };
        let mut code = 0;
        let read = unsafe { GetExitCodeThread(thread, &mut code) };
        unsafe { CloseHandle(thread) };
        if waited != WAIT_OBJECT_0 || read == 0 {
            return Err(format!("a thread in game {} did not finish within {START_TIMEOUT_MS} ms", self.pid));
        }
        Ok(code)
    }

    /// The load counts as done when the module list shows the DLL by file name, not by what `LoadLibraryW` returned.
    fn load_and_hook(&self, dll_path: &Path) -> Result<(), String> {
        let kernel32 = self.wait_for_module("kernel32.dll")?;
        let load_library = self.export_address(kernel32, "LoadLibraryW")?;
        let path = wide(dll_path.as_os_str());
        let bytes = path.len() * 2;
        let remote = unsafe { VirtualAllocEx(self.process, std::ptr::null(), bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        if remote.is_null() {
            return Err(format!("allocate in game {}: {}", self.pid, std::io::Error::last_os_error()));
        }
        let written = unsafe { WriteProcessMemory(self.process, remote, path.as_ptr().cast(), bytes, std::ptr::null_mut()) };
        let loaded = if written == 0 {
            Err(format!("write to game {}: {}", self.pid, std::io::Error::last_os_error()))
        } else {
            self.call(load_library, remote)
        };
        // A thread that timed out may still read the path, and a failed start ends the game.
        if loaded.is_ok() {
            unsafe { VirtualFreeEx(self.process, remote, 0, MEM_RELEASE) };
        }
        loaded?;
        let name = dll_path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let base = self.find_module(&name)?.ok_or_else(|| format!("the game could not load {}", dll_path.display()))?;
        let hook = self.export_address(base, EARLY_HOOK_EXPORT)?;
        match self.call(hook, self.main_thread_id as usize as *const c_void)? {
            0 => Ok(()),
            code => Err(format!("hooking the game's main thread failed: {code}")),
        }
    }

    fn find_module(&self, name: &str) -> Result<Option<usize>, String> {
        let modules = self.modules()?;
        Ok(modules.iter().find(|(_, file)| file.eq_ignore_ascii_case(name)).map(|(base, _)| *base))
    }

    /// A game just resumed lists `KERNEL32` within milliseconds and the list fails until then.
    fn wait_for_module(&self, name: &str) -> Result<usize, String> {
        let deadline = Instant::now() + Duration::from_millis(u64::from(LOAD_TIMEOUT_MS));
        loop {
            let reason = match self.find_module(name) {
                Ok(Some(base)) => return Ok(base),
                Ok(None) => "it is not listed".to_owned(),
                Err(reason) => reason,
            };
            if Instant::now() >= deadline {
                return Err(format!("{name} is not among the modules of game {}: {reason}", self.pid));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn export_address(&self, base: usize, name: &str) -> Result<usize, String> {
        export_address(self.process, self.pid, base, name)
    }

    fn modules(&self) -> Result<Vec<(usize, String)>, String> {
        let mut handles = vec![0 as HMODULE; 1024];
        let count = loop {
            let mut needed = 0;
            let listed = unsafe {
                EnumProcessModulesEx(self.process, handles.as_mut_ptr(), (handles.len() * size_of::<HMODULE>()) as u32, &mut needed, LIST_MODULES_ALL)
            };
            if listed == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let count = needed as usize / size_of::<HMODULE>();
            if count <= handles.len() {
                break count;
            }
            handles.resize(count, 0);
        };
        let mut modules = Vec::with_capacity(count);
        for &module in &handles[..count] {
            let mut file = [0u16; 1024];
            let length = unsafe { GetModuleFileNameExW(self.process, module, file.as_mut_ptr(), file.len() as u32) } as usize;
            let path = String::from_utf16_lossy(&file[..length.min(file.len())]);
            if let Some(name) = path.rsplit('\\').next().filter(|name| !name.is_empty()) {
                modules.push((module as usize, name.to_owned()));
            }
        }
        Ok(modules)
    }

    fn resume(&self) -> Result<(), String> {
        if unsafe { ResumeThread(self.thread) } == u32::MAX {
            return Err(format!("resume game {}: {}", self.pid, std::io::Error::last_os_error()));
        }
        Ok(())
    }

    fn kill(&self) {
        unsafe { TerminateProcess(self.process, 1) };
    }
}

impl Drop for StartedGame {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.thread);
            CloseHandle(self.process);
        }
    }
}

const EXPORT_NUMBER_OF_NAMES: usize = 24;
const EXPORT_FUNCTIONS: usize = 28;
const EXPORT_NAMES: usize = 32;
const EXPORT_ORDINALS: usize = 36;

pub(crate) fn export_address(process: HANDLE, pid: u32, base: usize, name: &str) -> Result<usize, String> {
    let read = |at: usize, length: usize| {
        let mut bytes = vec![0u8; length];
        let mut done = 0;
        let read = unsafe { ReadProcessMemory(process, at as *const c_void, bytes.as_mut_ptr().cast(), length, &mut done) };
        (read != 0 && done == length).then_some(bytes)
    };
    let u32_in = |data: &[u8], at: usize| pe::u32_at(data, at).map(|value| value as usize);
    let found = (|| {
        let headers = read(base, 0x1000)?;
        let directory = pe::data_directory(&headers, pe::DIRECTORY_EXPORT)?;
        let (exports, size) = (directory.rva as usize, directory.size as usize);
        let table = read(base + exports, size)?;
        let inside = |rva: usize| rva.checked_sub(exports).filter(|at| *at < size);
        let names = u32_in(&table, EXPORT_NUMBER_OF_NAMES)?;
        let functions = inside(u32_in(&table, EXPORT_FUNCTIONS)?)?;
        let name_table = inside(u32_in(&table, EXPORT_NAMES)?)?;
        let ordinals = inside(u32_in(&table, EXPORT_ORDINALS)?)?;
        (0..names).find_map(|index| {
            let at = inside(u32_in(&table, name_table + 4 * index)?)?;
            let end = at + table.get(at..)?.iter().position(|byte| *byte == 0)?;
            if &table[at..end] != name.as_bytes() {
                return None;
            }
            let rva = u32_in(&table, functions + 4 * pe::u16_at(&table, ordinals + 2 * index)? as usize)?;
            inside(rva).is_none().then_some(base + rva)
        })
    })();
    found.ok_or_else(|| format!("game {pid} has no export {name} in the module at {base:#x}"))
}

pub fn inject(pid: u32, dll_path: &Path) -> Result<(), String> {
    if GameStatus::open(pid).is_some_and(|status| status.hook_state == hook_state::INSTALLED) {
        return Ok(());
    }
    if !same_pointer_width(pid)? {
        return inject_through_helper(pid, dll_path, None);
    }
    let (window, thread_id) = game_window(pid)?;
    hook_window(window, thread_id, dll_path, HOOK_EXPORT)?;
    match GameStatus::open(pid) {
        Some(status) if status.hook_state == hook_state::INSTALLED => Ok(()),
        Some(status) if status.hook_state == hook_state::FAILED => Err(format!("frame hook not installed: {}", failure_text(status.failure))),
        Some(status) => Err(format!("frame hook not installed: hook_state={}", status.hook_state)),
        None => Err(not_started(pid)),
    }
}

/// A hook a process of lower privileges sets into the game goes unloaded without an error, so the access the session needs tells the cause.
fn not_started(pid: u32) -> String {
    match WindowsProcessAttachment::attach_by_pid(ProcessId(pid)) {
        Err(error @ (MemoryError::OpenFailed { .. } | MemoryError::Ended)) => error.to_string(),
        _ => "the DLL did not start in the game".to_owned(),
    }
}

/// Injects `bwrapi.dll` first when the game does not hold it yet.
pub fn inject_module(pid: u32, dll_path: &Path, export: &str) -> Result<(), String> {
    if !same_pointer_width(pid)? {
        return inject_through_helper(pid, dll_path, Some(export));
    }
    let bwrapi = dll_path.parent().map(|directory| directory.join("bwrapi.dll")).unwrap_or_else(|| Path::new("bwrapi.dll").to_path_buf());
    inject(pid, &bwrapi)?;
    let (window, thread_id) = game_window(pid)?;
    hook_window(window, thread_id, dll_path, export)
}

/// Whether process `pid` has the pointer width of this process.
pub fn same_pointer_width(pid: u32) -> Result<bool, String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process == 0 {
        return Err(format!("open process {pid}: {}", bwrapi_memory::windows_error(unsafe { GetLastError() })));
    }
    let mut wow64 = 0;
    let queried = unsafe { IsWow64Process(process, &mut wow64) };
    let error = unsafe { GetLastError() };
    unsafe { CloseHandle(process) };
    if queried == 0 {
        return Err(format!("query process {pid}: {error}"));
    }
    Ok((wow64 != 0) == is_wow64(unsafe { GetCurrentProcess() }))
}

/// 64 or 32, the pointer width of process `pid`; 0 when the system does not let this process query it.
pub fn pointer_bits(pid: u32) -> u32 {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process == 0 {
        return 0;
    }
    let mut wow64 = 0;
    let queried = unsafe { IsWow64Process(process, &mut wow64) };
    unsafe { CloseHandle(process) };
    match (queried, wow64) {
        (0, _) => 0,
        (_, 0) if cfg!(target_pointer_width = "64") || is_wow64(unsafe { GetCurrentProcess() }) => 64,
        _ => 32,
    }
}

/// Why a process that cannot be read or injected is out of reach, when the system says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreachable {
    /// No process has this id, or it ended.
    Gone,
    /// This is a 32-bit process on 64-bit Windows and the process is a 64-bit one, whose modules and memory it cannot list.
    WiderThanThisProcess,
}

pub fn unreachable(pid: u32) -> Option<Unreachable> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
    if process == 0 {
        return bwrapi_memory::no_such_process(unsafe { GetLastError() }).then_some(Unreachable::Gone);
    }
    let cause = if bwrapi_memory::has_exited(process) {
        Some(Unreachable::Gone)
    } else {
        wider_than_this_process(process).then_some(Unreachable::WiderThanThisProcess)
    };
    unsafe { CloseHandle(process) };
    cause
}

fn wider_than_this_process(process: HANDLE) -> bool {
    is_wow64(unsafe { GetCurrentProcess() }) && !is_wow64(process)
}

fn is_wow64(process: HANDLE) -> bool {
    let mut wow64 = 0;
    let known = unsafe { IsWow64Process(process, &mut wow64) };
    known != 0 && wow64 != 0
}

fn inject_through_helper(pid: u32, dll_path: &Path, export: Option<&str>) -> Result<(), String> {
    let helper = dll_path.parent().unwrap_or(Path::new("")).join(INJECT_HELPER);
    let output = Command::new(&helper)
        .arg(pid.to_string())
        .arg(dll_path)
        .args(export)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| format!("start {}: {error}", helper.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if message.is_empty() {
        Err(format!("{} failed: {}", helper.display(), output.status))
    } else {
        Err(message)
    }
}

fn hook_window(window: HWND, thread_id: u32, dll_path: &Path, export: &str) -> Result<(), String> {
    let library = Library::load(dll_path)?;
    let name = format!("{export}\0");
    let hook_proc = unsafe { GetProcAddress(library.0, name.as_ptr()) }.ok_or_else(|| format!("{} does not export {export}", dll_path.display()))?;
    let hook = unsafe {
        SetWindowsHookExW(
            WH_CALLWNDPROC,
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, HookProcedure>(hook_proc)),
            library.0,
            thread_id,
        )
    };
    if hook == 0 {
        return Err(format!("SetWindowsHookExW failed: {}", bwrapi_memory::windows_error(unsafe { GetLastError() })));
    }
    let mut result = 0;
    // No SMTO_ABORTIFHUNG: a game window busy for a few seconds (lobby turn, loading) counts as hung; the timeout bounds the wait.
    let sent = unsafe { SendMessageTimeoutW(window, WM_NULL, 0, 0, SMTO_BLOCK, LOAD_TIMEOUT_MS, &mut result) };
    unsafe { UnhookWindowsHookEx(hook) };
    if sent == 0 {
        return Err(format!("game window did not answer: {}", unsafe { GetLastError() }));
    }
    Ok(())
}

struct Library(HMODULE);

impl Library {
    fn load(path: &Path) -> Result<Self, String> {
        let module = unsafe { LoadLibraryW(wide(path.as_os_str()).as_ptr()) };
        if module == 0 {
            return Err(format!("load {}: {}", path.display(), unsafe { GetLastError() }));
        }
        Ok(Self(module))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

/// `action`: 1 key press (down and up), 2 down, 3 up, 4 typed character, with 0x100 shift, 0x200 control, 0x400 alt down for the event.
/// With `in_game_dll` the DLL carries the key out on the game thread with exactly the modifiers it names; without it the plain key
/// messages are posted as Windows makes them with no modifier down (F10 as a system key), they take the modifiers the player
/// holds, and a modifier in `action` is lost.
pub fn post_key(pid: u32, key: u32, action: u32, in_game_dll: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

    let (window, _) = game_window(pid)?;
    let post = |message: u32, wparam: usize, lparam: isize| match unsafe { PostMessageW(window, message, wparam, lparam) } {
        0 => Err(format!("process {pid}'s window takes no message")),
        _ => Ok(()),
    };
    if in_game_dll {
        return post(registered(KEY_MESSAGE)?, action as usize, key as isize);
    }
    messages(action, key, scan_code(key), &mut Keyboard::default()).into_iter().try_for_each(|(message, lparam)| post(message, key as usize, lparam))
}

/// `action`: 1 pointer move, 2 left press, 3 left release, 4 right press, 5 right release, 6 wheel away, 7 wheel toward, with 0x100 shift, 0x200 control, 0x400 alt down for the event; `x` and `y` in game screen pixels.
/// The in-game DLL carries it out on the game thread; a game without it ignores the message.
pub fn post_mouse(pid: u32, x: i32, y: i32, action: u32) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

    let (window, _) = game_window(pid)?;
    let message = registered(MOUSE_MESSAGE)?;
    match unsafe { PostMessageW(window, message, action as usize, pack(x, y)) } {
        0 => Err(format!("process {pid}'s window takes no message")),
        _ => Ok(()),
    }
}

fn registered(name: &str) -> Result<u32, String> {
    match register_message(name) {
        0 => Err(format!("the window message {name} cannot be registered")),
        message => Ok(message),
    }
}

/// The handle of the game window of process `pid`, 0 when it has none.
pub fn window_handle(pid: u32) -> u64 {
    game_window(pid).map_or(0, |(window, _)| window as usize as u64)
}

fn game_window(pid: u32) -> Result<(HWND, u32), String> {
    let mut search = Search { pid, found: None };
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    search.found.ok_or_else(|| format!("process {pid} has no game window"))
}

struct Search {
    pid: u32,
    found: Option<(HWND, u32)>,
}

unsafe extern "system" fn visit(window: HWND, lparam: LPARAM) -> i32 {
    let search = &mut *(lparam as *mut Search);
    let mut pid = 0;
    let thread_id = GetWindowThreadProcessId(window, &mut pid);
    if pid != search.pid || thread_id == 0 {
        return 1;
    }
    if is_game_window(window) {
        search.found = Some((window, thread_id));
        return 0;
    }
    1
}
