//! The game reads a saved game straight into the BWGame root page with `NtReadFile`.
//! That call fails on a read-only page instead of faulting, so a detour opens the watched pages for a read that reaches them.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Acquire;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::SwitchToThread;

type NtReadFile = unsafe extern "system" fn(HANDLE, HANDLE, *mut c_void, *mut c_void, *mut IoStatus, *mut c_void, u32, *mut i64, *mut u32) -> i32;

const STATUS_PENDING: i32 = 0x103;

#[repr(C)]
struct IoStatus {
    status: isize,
    information: usize,
}

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn install() {
    if ORIGINAL.load(Acquire) != 0 {
        return;
    }
    if let Err(refusal) = crate::detour::detour("ntdll.dll", b"NtReadFile\0", nt_read_file as *const () as usize, &ORIGINAL) {
        crate::bwapi::log(&format!("saved games: cannot detour NtReadFile: {refusal}"));
    }
}

unsafe extern "system" fn nt_read_file(
    file: HANDLE,
    event: HANDLE,
    apc: *mut c_void,
    apc_context: *mut c_void,
    status_block: *mut IoStatus,
    buffer: *mut c_void,
    length: u32,
    offset: *mut i64,
    key: *mut u32,
) -> i32 {
    let original: NtReadFile = std::mem::transmute(ORIGINAL.load(Acquire));
    let read = Cell::new(None);
    let status = crate::contained("saved games", || {
        crate::resources::around_read(buffer as usize, length as usize, |opened| {
            let status = original(file, event, apc, apc_context, status_block, buffer, length, offset, key);
            read.set(Some(status));
            // Only a read into the opened pages is waited for: any other pending read, a pipe's among them, may never complete.
            if opened && status == STATUS_PENDING && !status_block.is_null() {
                while std::ptr::read_volatile(status_block.cast::<i32>()) == STATUS_PENDING {
                    SwitchToThread();
                }
            }
            status
        })
    });
    // A read that ran is never run again.
    status.or(read.get()).unwrap_or_else(|| original(file, event, apc, apc_context, status_block, buffer, length, offset, key))
}
