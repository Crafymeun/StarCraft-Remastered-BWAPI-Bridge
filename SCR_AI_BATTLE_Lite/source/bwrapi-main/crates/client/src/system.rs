//! What both sides of a game take from the system: the functions of a loaded module, the running processes, a lock.

#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

/// A lock a panic poisoned still opens.
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(windows)]
pub fn procedure(module: &str, name: &[u8]) -> Option<usize> {
    let module: Vec<u16> = bwrapi_protocol::names::wide(module);
    let module = unsafe { GetModuleHandleW(module.as_ptr()) };
    if module == 0 {
        return None;
    }
    unsafe { GetProcAddress(module, name.as_ptr()) }.map(|address| address as usize)
}

#[cfg(windows)]
pub fn visit_processes(mut visit: impl FnMut(u32, u32, &str) -> bool) {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            if visit(entry.th32ProcessID, entry.th32ParentProcessID, &String::from_utf16_lossy(&entry.szExeFile[..end])) {
                break;
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
}
