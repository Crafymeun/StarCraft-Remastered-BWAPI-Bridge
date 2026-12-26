//! Watches the game remap its own image through the memory manager and keeps a read-write view of the section it maps
//! at the base of its image, so the code patches can write through a second view of the same section.

use std::ffi::c_void;

use bwrapi_layout::Layout;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Memory::PAGE_READWRITE;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

type NtMapViewOfSection = unsafe extern "system" fn(HANDLE, HANDLE, *mut *mut c_void, usize, usize, *mut i64, *mut usize, u32, u32, u32) -> i32;
type NtUnmapViewOfSection = unsafe extern "system" fn(HANDLE, *const c_void) -> i32;

const VIEW_SHARE: u32 = 1;
/// Bytes of the first code site that identify the game's image in a view.
const SIGNATURE: usize = 16;

mod watch {
    use std::ffi::c_void;
    use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};

    use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::PAGE_READWRITE;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use super::{NtMapViewOfSection, VIEW_SHARE};

    const HANDLE_SLOTS: usize = 8;
    static SECTIONS: [AtomicUsize; HANDLE_SLOTS] = [const { AtomicUsize::new(0) }; HANDLE_SLOTS];
    static SECTION_COUNT: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    /// The watch only serves the patch install: once that ran, the detour stands by and passes everything through.
    static WATCHING: AtomicBool = AtomicBool::new(false);

    const VIEW_SLOTS: usize = 3;
    static VIEWS: [AtomicUsize; VIEW_SLOTS] = [const { AtomicUsize::new(0) }; VIEW_SLOTS];
    static VIEW_COUNT: AtomicUsize = AtomicUsize::new(0);
    /// The sections the game mapped at the base of its image while the watch stood, kept or not.
    static IMAGE_VIEWS: AtomicUsize = AtomicUsize::new(0);
    /// The section each kept view shows.
    static VIEW_SECTIONS: [AtomicUsize; VIEW_SLOTS] = [const { AtomicUsize::new(0) }; VIEW_SLOTS];

    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    /// Why the detour was not made, as `Refusal::pack` has it; 0 when it was. The install runs where nothing can be logged.
    static REFUSED: AtomicU64 = AtomicU64::new(0);

    /// A free slot of the table, taken for good by the caller; `None` once all are taken.
    fn take_slot(count: &AtomicUsize, slots: usize) -> Option<usize> {
        if count.load(Relaxed) >= slots {
            return None;
        }
        let index = count.fetch_add(1, AcqRel);
        (index < slots).then_some(index)
    }

    /// Runs on the game's initialization thread: no allocation and no lock, only the fixed tables.
    fn keep(section: HANDLE) {
        let Some(index) = take_slot(&SECTION_COUNT, HANDLE_SLOTS) else {
            return;
        };
        let process = unsafe { GetCurrentProcess() };
        let mut saved: HANDLE = 0;
        if unsafe { DuplicateHandle(process, section, process, &mut saved, 0, 0, DUPLICATE_SAME_ACCESS) } != 0 {
            SECTIONS[index].store(saved as usize, Release);
        }
    }

    unsafe extern "system" fn nt_map_view_of_section(
        section: HANDLE,
        process: HANDLE,
        base: *mut *mut c_void,
        zero_bits: usize,
        commit: usize,
        offset: *mut i64,
        view_size: *mut usize,
        inherit: u32,
        allocation: u32,
        protect: u32,
    ) -> i32 {
        let original: NtMapViewOfSection = std::mem::transmute(ORIGINAL.load(Acquire));
        let status = original(section, process, base, zero_bits, commit, offset, view_size, inherit, allocation, protect);
        if WATCHING.load(Relaxed)
            && status == 0
            && !base.is_null()
            && process == unsafe { GetCurrentProcess() }
            && *base as usize == unsafe { GetModuleHandleW(std::ptr::null()) } as usize
        {
            grab(section);
        }
        status
    }

    /// Keeps a private read-write view of the section the game just mapped at the base of its own image, while its
    /// handle is still at hand. Sections the game or others map elsewhere are no copy of the image, however large. The
    /// game maps such a section in several views and one is enough: a section whose view is kept is left alone.
    fn grab(section: HANDLE) {
        let trampoline = ORIGINAL.load(Acquire);
        if trampoline == 0 || VIEW_SECTIONS.iter().any(|seen| seen.load(Acquire) == section as usize) {
            return;
        }
        IMAGE_VIEWS.fetch_add(1, Relaxed);
        let Some(index) = take_slot(&VIEW_COUNT, VIEW_SLOTS) else {
            return;
        };
        let map: NtMapViewOfSection = unsafe { std::mem::transmute(trampoline) };
        let process = unsafe { GetCurrentProcess() };
        let mut view: *mut c_void = std::ptr::null_mut();
        let mut size: usize = 0;
        let status = unsafe { map(section, process, &mut view, 0, 0, std::ptr::null_mut(), &mut size, VIEW_SHARE, 0, PAGE_READWRITE) };
        if status != 0 || view.is_null() {
            return;
        }
        VIEWS[index].store(view as usize, Release);
        VIEW_SECTIONS[index].store(section as usize, Release);
        keep(section);
    }

    pub(super) fn views() -> impl Iterator<Item = usize> {
        VIEWS.iter().map(|view| view.load(Acquire)).filter(|&view| view != 0)
    }

    pub(super) fn sections() -> impl Iterator<Item = HANDLE> {
        SECTIONS.iter().map(|section| section.load(Acquire) as HANDLE).filter(|&section| section != 0)
    }

    pub(crate) fn install_detour() {
        if INSTALLED.swap(true, AcqRel) {
            return;
        }
        let map = crate::detour::detour("ntdll.dll", b"NtMapViewOfSection\0", nt_map_view_of_section as *const () as usize, &ORIGINAL);
        if let Err(refusal) = map {
            REFUSED.store(refusal.pack(), Release);
            INSTALLED.store(false, Release);
        }
        WATCHING.store(map.is_ok(), Release);
    }

    /// What the watch of the game's remap came to, for the log.
    pub(crate) fn describe() -> String {
        let detour = match crate::detour::Refusal::unpack(REFUSED.load(Acquire)) {
            Some(refusal) => format!("refused, {refusal}"),
            None if ORIGINAL.load(Acquire) != 0 => "standing".to_owned(),
            None => "not made".to_owned(),
        };
        format!(
            "NtMapViewOfSection detour {detour}, {} sections mapped at the image base, {} views and {} section handles kept",
            IMAGE_VIEWS.load(Relaxed),
            views().count(),
            sections().count()
        )
    }

    /// The detour stands by and passes everything through: the views and handles the patches needed are already kept.
    pub(crate) fn stop() {
        WATCHING.store(false, Release);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn slots_are_taken_once_each_and_never_past_the_table() {
            let count = AtomicUsize::new(0);
            assert_eq!((0..5).map(|_| take_slot(&count, 3)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), None, None]);
        }
    }
}

pub(crate) use watch::{describe, install_detour, stop};

fn unmap_view(process: HANDLE, view: *mut c_void) {
    let Some(unmap) = bwrapi_client::system::procedure("ntdll.dll", b"NtUnmapViewOfSection\0") else {
        return;
    };
    let unmap: NtUnmapViewOfSection = unsafe { std::mem::transmute(unmap) };
    unsafe { unmap(process, view) };
}

/// A kept read-write view that shows the game's own code, or one mapped from a kept handle; the winner stays for the
/// life of the process, the views that lose are unmapped.
pub(crate) fn map_alias(module: usize, layout: &Layout) -> Result<usize, String> {
    let step = layout.resource_writes.frame_step;
    let process = unsafe { GetCurrentProcess() };
    let mut seen = Vec::new();
    for view in watch::views() {
        match image_state(view + step, module + step) {
            None => return Ok(view),
            Some(state) => seen.push(format!("view {view:#x} {state}")),
        }
        unmap_view(process, view as *mut c_void);
    }
    let map = bwrapi_client::system::procedure("ntdll.dll", b"NtMapViewOfSection\0").ok_or("NtMapViewOfSection is not in ntdll")?;
    let map: NtMapViewOfSection = unsafe { std::mem::transmute(map) };
    let found = watch::sections().find_map(|section| {
        let mut base: *mut c_void = std::ptr::null_mut();
        let mut size: usize = 0;
        let status = unsafe { map(section, process, &mut base, 0, 0, std::ptr::null_mut(), &mut size, VIEW_SHARE, 0, PAGE_READWRITE) };
        if status != 0 || base.is_null() {
            seen.push(format!("section {section:#x} not mapped ({status:#x})"));
            return None;
        }
        let view = base as usize;
        let state = if size >= step + SIGNATURE { image_state(view + step, module + step) } else { Some("is too small") };
        match state {
            None => Some(view),
            Some(state) => {
                seen.push(format!("section {section:#x} size {size:#x} {state}"));
                unmap_view(process, base);
                None
            }
        }
    });
    found.ok_or_else(|| {
        if seen.is_empty() {
            "no view or section of the game's remapped image was kept".to_owned()
        } else {
            format!("none of the kept views or sections shows the game's code at the first site ({})", seen.join(", "))
        }
    })
}

/// The first code site identifies the view: the remapped copy carries the same bytes there. A view of a section that
/// commits its pages as it goes may have none there. The answer is what keeps a view from being the image; `None` when it is.
fn image_state(view: usize, module: usize) -> Option<&'static str> {
    if !committed(view, SIGNATURE) {
        return Some("holds no committed page at the first site");
    }
    let (view, module) =
        unsafe { (std::slice::from_raw_parts(view as *const u8, SIGNATURE), std::slice::from_raw_parts(module as *const u8, SIGNATURE)) };
    (view != module).then_some("differs from the game's code at the first site")
}

fn committed(at: usize, len: usize) -> bool {
    crate::detour::readable_end(at).is_some_and(|end| at + len <= end)
}
