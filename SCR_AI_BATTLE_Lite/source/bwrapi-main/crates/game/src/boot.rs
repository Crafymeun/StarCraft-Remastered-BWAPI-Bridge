//! The earliest load and the writable copy of the game's code: the boot export stands before the game's own code and
//! sets the watch of its image (`sections`), and the copy is the view the watch kept, which the code patches and the
//! game detours write through.

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Acquire;

/// Base of the writable copy of the game image, 0 while there is none.
pub(crate) static ALIAS_BASE: AtomicUsize = AtomicUsize::new(0);

/// The address a write to the game code at `execute` goes to: its writable copy. No one writes before the copy stands:
/// the code patches take it first, and the game detours stand only in a game whose code carries the patches.
pub(crate) fn writable(execute: usize, module: usize) -> usize {
    ALIAS_BASE.load(Acquire).wrapping_add(execute.wrapping_sub(module))
}

/// Runs on the game thread inside the game's first TLS callback (x64) or before it (x86), under the loader lock: it may
/// wait for no other thread, as a thread that starts or ends needs that lock.
pub fn boot() -> u32 {
    let _ = std::panic::catch_unwind(crate::sections::install_detour);
    0
}

/// The 32-bit game gets this DLL in front of its imports, so its TLS callback is the first code of this DLL to run: the
/// loader calls the callbacks in the order it loaded the modules, the game's own last, and the game remaps its image in
/// the first of them. A program that only loads this DLL gets the callback too, and so does a DLL loaded into a game that
/// is past that moment: neither has anything to watch.
#[cfg(target_pointer_width = "32")]
mod tls {
    use std::ffi::c_void;

    use bwrapi_layout::Layout;
    use bwrapi_memory::pe;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_IMAGE};

    const PROCESS_ATTACH: u32 = 1;

    /// The size of the image and its build time, as its mapped headers state them and the layout names a build by.
    fn build(headers: &[u8]) -> Option<(usize, u32)> {
        Some((pe::size_of_image(headers)? as usize, pe::time_date_stamp(headers)?))
    }

    /// Whether the game's image is still the one the loader mapped: the copy the game lays over it covers its first page too.
    fn image_mapped() -> bool {
        let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let main = unsafe { GetModuleHandleW(std::ptr::null()) };
        let read = unsafe { VirtualQuery(main as *const c_void, &mut region, size_of::<MEMORY_BASIC_INFORMATION>()) };
        read == size_of::<MEMORY_BASIC_INFORMATION>() && region.Type == MEM_IMAGE
    }

    /// Whether the main image is a game build the layout names, still the one the loader mapped.
    fn main_image_waits() -> bool {
        let main = unsafe { GetModuleHandleW(std::ptr::null()) };
        let Some((size, stamp)) = (main != 0).then(|| build(unsafe { std::slice::from_raw_parts(main as *const u8, 0x400) })).flatten() else {
            return false;
        };
        Layout::detect(size, stamp).is_some() && image_mapped()
    }

    unsafe extern "system" fn attach(_: *mut c_void, reason: u32, _: *mut c_void) {
        if reason == PROCESS_ATTACH && std::panic::catch_unwind(main_image_waits).unwrap_or(false) {
            super::boot();
        }
    }

    #[used]
    #[unsafe(link_section = ".CRT$XLB")]
    static CALLBACK: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) = attach;

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_size_and_build_time_are_read_where_both_header_kinds_keep_them() {
            for (machine, magic) in [(0x8664u16, 0x20bu16), (0x14c, 0x10b)] {
                let mut headers = vec![0u8; 0x200];
                headers[..2].copy_from_slice(b"MZ");
                headers[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
                headers[0x80..0x84].copy_from_slice(b"PE\0\0");
                headers[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
                headers[0x88..0x8c].copy_from_slice(&0x1234_5678u32.to_le_bytes());
                headers[0x94..0x96].copy_from_slice(&magic.to_le_bytes());
                headers[0x80 + 24 + 56..0x80 + 24 + 60].copy_from_slice(&0x10ce_0000u32.to_le_bytes());
                assert_eq!(build(&headers), Some((0x10ce_0000, 0x1234_5678)));
            }
            assert_eq!(build(&[0u8; 0x200]), None);
            assert_eq!(build(b"MZ"), None);
        }

        #[test]
        fn the_main_image_of_this_process_is_still_the_one_the_loader_mapped() {
            assert!(image_mapped());
        }

        #[test]
        fn a_program_that_is_no_game_build_waits_for_nothing() {
            assert!(!main_image_waits());
        }
    }
}
