//! Read-only access to process memory, by module offset or address: another process attached by id, or the running one.
//! [`pe`] reads the fields of PE headers.

use std::fmt;

pub mod pe;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessModule {
    pub base_address: usize,
    pub size: usize,
}

impl ProcessModule {
    pub fn range_address(&self, offset: usize, size: usize) -> Option<usize> {
        if size == 0 {
            return None;
        }
        let end = offset.checked_add(size)?;
        if end > self.size {
            return None;
        }
        self.base_address.checked_add(offset)
    }
}

/// A committed range of a process's own read-write memory (heap, stacks, private allocations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryRegion {
    pub base_address: usize,
    pub size: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MemoryError {
    UnsupportedPlatform,
    AttachFailed {
        message: &'static str,
        code: u32,
    },
    OpenFailed {
        code: u32,
    },
    /// The process has exited, or no process has the id.
    Ended,
    /// `code` is the Windows error of the failed read, 0 when it read fewer bytes than asked.
    ReadFailed {
        address: usize,
        size: usize,
        code: u32,
    },
    InvalidRead {
        address: usize,
        size: usize,
    },
    OutOfRange,
}

impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => write!(f, "process memory acquisition requires Windows"),
            Self::AttachFailed { message, code: 0 } => write!(f, "process attach failed: {message}"),
            Self::AttachFailed { message, code } => write!(f, "process attach failed: {message}: {}", windows_error(*code)),
            Self::OpenFailed { code } => {
                write!(f, "process attach failed: failed to open process for read/query access: {}", windows_error(*code))
            }
            Self::Ended => write!(f, "process attach failed: the process has exited"),
            Self::ReadFailed { address, size, code: 0 } => write!(f, "process read failed: {size} bytes at {address:#x}"),
            Self::ReadFailed { address, size, code } => write!(f, "process read failed: {size} bytes at {address:#x}: {}", windows_error(*code)),
            Self::InvalidRead { address, size } => write!(f, "invalid process read: {size} bytes at {address:#x}"),
            Self::OutOfRange => write!(f, "read position is past the end of the readable stream"),
        }
    }
}

impl std::error::Error for MemoryError {}

const ERROR_ACCESS_DENIED: u32 = 5;

/// A Windows error code of opening or hooking the game's process, in words; access denied means the game runs at a higher privilege level.
pub fn windows_error(code: u32) -> String {
    match code {
        ERROR_ACCESS_DENIED => format!(
            "access denied (Windows error {code}): the game runs with higher privileges than this program; run this program as administrator too"
        ),
        _ => format!("Windows error {code}"),
    }
}

pub type MemoryResult<T> = Result<T, MemoryError>;

pub trait ProcessMemory {
    fn main_module(&self) -> ProcessModule;
    fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()>;
    fn is_alive(&self) -> MemoryResult<bool>;

    /// The bytes in place, where reading cannot race the game; `None` means copy with `read_into`.
    fn borrow(&self, _address: usize, _len: usize) -> Option<&[u8]> {
        None
    }
}

pub trait ProcessMemoryExt: ProcessMemory {
    fn read_module(&self, rva: usize, buffer: &mut [u8]) -> MemoryResult<()> {
        match self.main_module().range_address(rva, buffer.len()) {
            Some(address) => self.read_into(address, buffer),
            None => Err(MemoryError::InvalidRead { address: self.main_module().base_address.saturating_add(rva), size: buffer.len() }),
        }
    }

    /// `TimeDateStamp` of the main module's COFF header.
    fn module_build_timestamp(&self) -> MemoryResult<u32> {
        let e_lfanew = self.module_u32(pe::E_LFANEW)? as usize;
        self.module_u32(
            e_lfanew.checked_add(pe::TIME_DATE_STAMP).ok_or(MemoryError::InvalidRead { address: self.main_module().base_address, size: 4 })?,
        )
    }

    fn module_u8(&self, rva: usize) -> MemoryResult<u8> {
        let mut raw = [0; 1];
        self.read_module(rva, &mut raw)?;
        Ok(raw[0])
    }

    fn module_u32(&self, rva: usize) -> MemoryResult<u32> {
        let mut raw = [0; 4];
        self.read_module(rva, &mut raw)?;
        Ok(u32::from_le_bytes(raw))
    }

    fn u8_at(&self, address: usize) -> MemoryResult<u8> {
        let mut raw = [0; 1];
        self.read_into(address, &mut raw)?;
        Ok(raw[0])
    }

    fn u16_at(&self, address: usize) -> MemoryResult<u16> {
        let mut raw = [0; 2];
        self.read_into(address, &mut raw)?;
        Ok(u16::from_le_bytes(raw))
    }

    fn u32_at(&self, address: usize) -> MemoryResult<u32> {
        let mut raw = [0; 4];
        self.read_into(address, &mut raw)?;
        Ok(u32::from_le_bytes(raw))
    }

    /// The value of `width` bytes (4 or 8) at `address`: a pointer of the process it is read from, 0 when null.
    fn word_at(&self, address: usize, width: usize) -> MemoryResult<usize> {
        let mut raw = [0; 8];
        let bytes = match width {
            4 | 8 => &mut raw[..width],
            _ => return Err(MemoryError::InvalidRead { address, size: width }),
        };
        self.read_into(address, bytes)?;
        usize::try_from(u64::from_le_bytes(raw)).map_err(|_| MemoryError::InvalidRead { address, size: width })
    }

    fn module_word(&self, rva: usize, width: usize) -> MemoryResult<usize> {
        let address = self
            .main_module()
            .range_address(rva, width)
            .ok_or(MemoryError::InvalidRead { address: self.main_module().base_address.saturating_add(rva), size: width })?;
        self.word_at(address, width)
    }

    /// The pointer at `address`; `None` when it is null or cannot be read.
    fn pointer_at(&self, address: usize, width: usize) -> Option<usize> {
        self.word_at(address, width).ok().filter(|pointer| *pointer != 0)
    }

    fn module_pointer(&self, rva: usize, width: usize) -> Option<usize> {
        self.module_word(rva, width).ok().filter(|pointer| *pointer != 0)
    }

    /// The `length` bytes at `address`, read a page at a time: a length the process does not hold fails at its
    /// first unreadable page instead of being allocated whole.
    fn bytes_at(&self, address: usize, length: usize) -> MemoryResult<Vec<u8>> {
        const PAGE: usize = 4096;
        let mut bytes = Vec::new();
        while bytes.len() < length {
            let at = address.checked_add(bytes.len()).ok_or(MemoryError::InvalidRead { address, size: length })?;
            let start = bytes.len();
            bytes.resize(start + (length - start).min(PAGE - at % PAGE), 0);
            self.read_into(at, &mut bytes[start..])?;
        }
        Ok(bytes)
    }

    /// The bytes at `address` up to the first NUL, or up to the first unreadable byte.
    fn c_string_at(&self, address: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 32];
        loop {
            let Some(at) = address.checked_add(bytes.len()) else { return bytes };
            let wanted = chunk.len() - at % chunk.len();
            if self.read_into(at, &mut chunk[..wanted]).is_err() {
                return bytes;
            }
            match chunk[..wanted].iter().position(|byte| *byte == 0) {
                Some(end) => {
                    bytes.extend_from_slice(&chunk[..end]);
                    return bytes;
                }
                None => bytes.extend_from_slice(&chunk[..wanted]),
            }
        }
    }
}

impl<M: ProcessMemory + ?Sized> ProcessMemoryExt for M {}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::ffi::OsString;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, ERROR_PARTIAL_COPY, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Memory::{
        VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_PRIVATE, PAGE_EXECUTE_READWRITE, PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE,
        PAGE_WRITECOPY,
    };
    use windows_sys::Win32::System::ProcessStatus::{EnumProcessModulesEx, GetModuleFileNameExW, GetModuleInformation, LIST_MODULES_ALL, MODULEINFO};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE,
        PROCESS_VM_READ,
    };

    #[derive(Debug)]
    pub struct WindowsProcessAttachment {
        handle: Handle,
        main_module: ProcessModule,
    }

    impl WindowsProcessAttachment {
        pub fn attach_by_pid(process_id: ProcessId) -> MemoryResult<Self> {
            let handle = open_read_only(process_id)?;
            let main_module = main_module(handle.raw())?;
            Ok(Self { handle, main_module })
        }

        pub fn image_path(&self) -> MemoryResult<String> {
            process_image_path(self.handle.raw())
        }

        pub fn private_writable_regions(&self) -> Vec<MemoryRegion> {
            let handle = self.handle.raw();
            walk_regions(|address, info| unsafe { VirtualQueryEx(handle, address as *const _, info, size_of::<MEMORY_BASIC_INFORMATION>()) })
        }
    }

    fn walk_regions(mut query: impl FnMut(usize, &mut MEMORY_BASIC_INFORMATION) -> usize) -> Vec<MemoryRegion> {
        let mut regions = Vec::new();
        let mut address = 0usize;
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { zeroed() };
        while query(address, &mut info) != 0 {
            let base = info.BaseAddress as usize;
            let size = info.RegionSize;
            let protect = info.Protect;
            let readable = protect & (PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE) != 0 && protect & (PAGE_GUARD | PAGE_NOACCESS) == 0;
            if info.State == MEM_COMMIT && info.Type == MEM_PRIVATE && readable {
                regions.push(MemoryRegion { base_address: base, size });
            }
            match base.checked_add(size) {
                Some(next) if next > address => address = next,
                _ => break,
            }
        }
        regions
    }

    impl ProcessMemory for WindowsProcessAttachment {
        fn main_module(&self) -> ProcessModule {
            self.main_module
        }

        fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
            let size = buffer.len();
            if size == 0 {
                return Ok(());
            }
            if address.checked_add(size).is_none() {
                return Err(MemoryError::InvalidRead { address, size });
            }
            let mut bytes_read = 0;
            let ok = unsafe { ReadProcessMemory(self.handle.raw(), address as *const _, buffer.as_mut_ptr().cast(), size, &mut bytes_read) };
            if ok == 0 || bytes_read != size {
                let code = if ok == 0 { unsafe { GetLastError() } } else { 0 };
                return Err(MemoryError::ReadFailed { address, size, code });
            }
            Ok(())
        }

        fn is_alive(&self) -> MemoryResult<bool> {
            Ok(!has_exited(self.handle.raw()))
        }
    }

    #[derive(Debug)]
    struct Handle(HANDLE);

    impl Handle {
        fn raw(&self) -> HANDLE {
            self.0
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    /// Whether the process behind `handle`, which needs `SYNCHRONIZE` access, has exited. The exit code is set when the
    /// process starts to end, while its memory stays readable and the handle signals only after the address space is torn
    /// down; a process that ended with the code of a running one (259) shows only by the signal.
    pub fn has_exited(handle: HANDLE) -> bool {
        let mut code = 0;
        if unsafe { GetExitCodeProcess(handle, &mut code) } != 0 && code != STILL_ACTIVE as u32 {
            return true;
        }
        unsafe { WaitForSingleObject(handle, 0) == WAIT_OBJECT_0 }
    }

    /// Whether opening a process failed because no process has the id.
    pub fn no_such_process(code: u32) -> bool {
        code == ERROR_INVALID_PARAMETER
    }

    fn open_read_only(process_id: ProcessId) -> MemoryResult<Handle> {
        let access = PROCESS_VM_READ | PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE;
        let handle = unsafe { OpenProcess(access, 0, process_id.0) };
        if handle == 0 {
            let code = unsafe { GetLastError() };
            return Err(if no_such_process(code) { MemoryError::Ended } else { MemoryError::OpenFailed { code } });
        }
        let handle = Handle(handle);
        // A process that ended opens as long as any handle to it is held somewhere.
        if has_exited(handle.raw()) {
            return Err(MemoryError::Ended);
        }
        Ok(handle)
    }

    fn main_module(handle: HANDLE) -> MemoryResult<ProcessModule> {
        let mut modules = [0isize; 1024];
        let mut needed = 0;
        let ok =
            unsafe { EnumProcessModulesEx(handle, modules.as_mut_ptr(), (modules.len() * size_of::<isize>()) as u32, &mut needed, LIST_MODULES_ALL) };
        if ok == 0 || modules[0] == 0 {
            let last_error = unsafe { GetLastError() };
            let message = if last_error == ERROR_PARTIAL_COPY {
                "failed to enumerate process modules for this architecture"
            } else {
                "failed to enumerate process modules"
            };
            return Err(MemoryError::AttachFailed { message, code: last_error });
        }
        // The list starts with the executable; the path check is the guard for that order, which the API does not document.
        let main_module = modules[0];
        if needed == 0 || module_path(handle, main_module) != Some(process_image_path(handle)?) {
            return Err(MemoryError::AttachFailed { message: "failed to identify the process main module", code: 0 });
        }

        let mut info: MODULEINFO = unsafe { zeroed() };
        let ok = unsafe { GetModuleInformation(handle, main_module, &mut info, size_of::<MODULEINFO>() as u32) };
        if ok == 0 || info.lpBaseOfDll.is_null() || info.SizeOfImage == 0 {
            return Err(MemoryError::AttachFailed { message: "failed to inspect process main module", code: unsafe { GetLastError() } });
        }
        Ok(ProcessModule { base_address: info.lpBaseOfDll as usize, size: info.SizeOfImage as usize })
    }

    fn process_image_path(handle: HANDLE) -> MemoryResult<String> {
        let mut buffer = vec![0_u16; 32768];
        let mut length = buffer.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length) };
        if ok == 0 || length == 0 {
            return Err(MemoryError::AttachFailed { message: "failed to query the process image path", code: unsafe { GetLastError() } });
        }
        Ok(normalize_windows_path(&buffer[..length as usize]))
    }

    fn module_path(handle: HANDLE, module: isize) -> Option<String> {
        let mut buffer = vec![0_u16; 32768];
        let length = unsafe { GetModuleFileNameExW(handle, module, buffer.as_mut_ptr(), buffer.len() as u32) };
        if length == 0 || length as usize >= buffer.len() {
            return None;
        }
        Some(normalize_windows_path(&buffer[..length as usize]))
    }

    fn normalize_windows_path(path: &[u16]) -> String {
        OsString::from_wide(path).to_string_lossy().replace('/', "\\").to_lowercase()
    }

    #[cfg(test)]
    mod windows_tests {
        use super::*;

        #[test]
        fn attach_by_pid_can_read_current_process_main_module_header() {
            let attachment = WindowsProcessAttachment::attach_by_pid(ProcessId(std::process::id())).expect("current process should be readable");
            assert!(attachment.main_module().base_address > 0);
            assert!(attachment.main_module().size > 0);
            assert!(attachment.is_alive().expect("process liveness should be queryable"));

            let mut dos_header = [0_u8; 2];
            attachment.read_into(attachment.main_module().base_address, &mut dos_header).expect("main module header should be readable");
            assert_eq!(&dos_header, b"MZ");
        }

        #[test]
        fn private_writable_regions_hold_a_heap_buffer() {
            let attachment = WindowsProcessAttachment::attach_by_pid(ProcessId(std::process::id())).expect("current process should be readable");
            let buffer = vec![7_u8; 1 << 20];
            let address = buffer.as_ptr() as usize;
            assert!(attachment
                .private_writable_regions()
                .iter()
                .any(|region| region.base_address <= address && address < region.base_address + region.size));
        }
    }
}

#[cfg(windows)]
pub use windows_impl::{has_exited, no_such_process, WindowsProcessAttachment};

#[cfg(windows)]
use windows_sys::Win32::Foundation::GetLastError;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(windows)]
use windows_sys::Win32::System::ProcessStatus::{GetModuleInformation, MODULEINFO};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// The memory of the process this code runs in. On a thread inside a [`GameThreadReads`] scope its reads and borrows go
/// straight to the address, which faults on an address that is not mapped; on any other thread a read goes through the
/// system, which fails instead of faulting, and nothing is borrowed.
#[derive(Debug)]
pub struct InProcessMemory {
    module: ProcessModule,
}

impl InProcessMemory {
    #[cfg(windows)]
    pub fn attach() -> MemoryResult<Self> {
        let image = unsafe { GetModuleHandleW(std::ptr::null()) };
        let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
        let ok = unsafe { GetModuleInformation(GetCurrentProcess(), image, &mut info, std::mem::size_of::<MODULEINFO>() as u32) };
        if image == 0 || ok == 0 || info.SizeOfImage == 0 {
            return Err(MemoryError::AttachFailed { message: "failed to locate the current process image", code: unsafe { GetLastError() } });
        }
        Ok(Self { module: ProcessModule { base_address: info.lpBaseOfDll as usize, size: info.SizeOfImage as usize } })
    }

    #[cfg(not(windows))]
    pub fn attach() -> MemoryResult<Self> {
        Err(MemoryError::UnsupportedPlatform)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_module(module: ProcessModule) -> Self {
        Self { module }
    }
}

thread_local! {
    static GAME_THREAD_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The scope in which the thread that entered it reads [`InProcessMemory`] directly. It ends on that thread, so it cannot
/// be sent to another.
pub struct GameThreadReads {
    previous: bool,
    thread: std::marker::PhantomData<*const ()>,
}

impl GameThreadReads {
    /// Makes this thread's reads of [`InProcessMemory`] direct, and lets it `borrow`. This is the one place that vouches for
    /// every address a safe `read_into` or `borrow` on this thread receives while the guard lives; a nested guard hands the
    /// thread back to its outer scope.
    ///
    /// # Safety
    /// For as long as the guard lives, every address this thread reads or borrows through [`InProcessMemory`] must be mapped
    /// and stay so: the game must not free or move the memory it points to. The addresses come from the game's own
    /// structures, so the guard may live only where those are consistent, as on the game thread between two steps of its
    /// loop; a thread the game does not pause does not meet that.
    pub unsafe fn enter() -> Self {
        Self { previous: GAME_THREAD_READS.with(|flag| flag.replace(true)), thread: std::marker::PhantomData }
    }
}

impl Drop for GameThreadReads {
    fn drop(&mut self) {
        GAME_THREAD_READS.with(|flag| flag.set(self.previous));
    }
}

impl ProcessMemory for InProcessMemory {
    fn main_module(&self) -> ProcessModule {
        self.module
    }

    fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
        let size = buffer.len();
        if size == 0 {
            return Ok(());
        }
        if address == 0 || address.checked_add(size).is_none() {
            return Err(MemoryError::InvalidRead { address, size });
        }
        if GAME_THREAD_READS.with(|flag| flag.get()) {
            unsafe { std::ptr::copy_nonoverlapping(address as *const u8, buffer.as_mut_ptr(), size) };
            return Ok(());
        }
        checked_self_read(address, buffer)
    }

    fn is_alive(&self) -> MemoryResult<bool> {
        Ok(true)
    }

    fn borrow(&self, address: usize, len: usize) -> Option<&[u8]> {
        if address == 0 || address.checked_add(len).is_none() || !GAME_THREAD_READS.with(|flag| flag.get()) {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(address as *const u8, len) })
    }
}

#[cfg(windows)]
fn checked_self_read(address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    let mut read = 0;
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), address as *const _, buffer.as_mut_ptr().cast(), buffer.len(), &mut read) };
    if ok == 0 || read != buffer.len() {
        return Err(MemoryError::ReadFailed { address, size: buffer.len(), code: if ok == 0 { unsafe { GetLastError() } } else { 0 } });
    }
    Ok(())
}

#[cfg(not(windows))]
fn checked_self_read(address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
    // Only tests build this off Windows; they read their own live buffers.
    unsafe { std::ptr::copy_nonoverlapping(address as *const u8, buffer.as_mut_ptr(), buffer.len()) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bytes(Vec<u8>);

    impl ProcessMemory for Bytes {
        fn main_module(&self) -> ProcessModule {
            ProcessModule { base_address: 0, size: self.0.len() }
        }

        fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
            let bytes = address.checked_add(buffer.len()).and_then(|end| self.0.get(address..end));
            buffer.copy_from_slice(bytes.ok_or(MemoryError::InvalidRead { address, size: buffer.len() })?);
            Ok(())
        }

        fn is_alive(&self) -> MemoryResult<bool> {
            Ok(true)
        }
    }

    #[test]
    fn a_string_is_read_whole_up_to_its_nul_or_the_end_of_readable_memory() {
        let mut bytes = vec![b'a'; 8192];
        bytes[5000] = 0;
        let memory = Bytes(bytes);
        assert_eq!(memory.c_string_at(3).len(), 4997);
        assert_eq!(memory.c_string_at(5001).len(), 3191);
        assert_eq!(memory.bytes_at(10, 6000).map(|read| read.len()), Ok(6000));
        assert!(memory.bytes_at(10, 9000).is_err(), "a length past the readable memory fails");
    }

    #[test]
    fn module_ranges_reject_zero_oversized_and_overflowing_reads() {
        let module = ProcessModule { base_address: 100, size: 10 };

        assert_eq!(module.range_address(0, 0), None);
        assert_eq!(module.range_address(9, 2), None);
        assert_eq!(module.range_address(usize::MAX, 2), None);
        assert_eq!(module.range_address(0, 10), Some(100));
        assert_eq!(module.range_address(9, 1), Some(109));
    }

    #[test]
    fn a_refused_open_says_when_the_game_runs_with_higher_privileges() {
        let denied = MemoryError::OpenFailed { code: 5 }.to_string();
        assert!(denied.starts_with("process attach failed: failed to open process for read/query access: access denied"));
        assert!(denied.ends_with("run this program as administrator too"));
    }

    #[cfg(windows)]
    #[test]
    fn a_process_that_exited_with_the_code_of_a_running_one_is_still_ended() {
        use std::os::windows::io::AsRawHandle;
        let mut child = std::process::Command::new("cmd").args(["/c", "exit 259"]).spawn().expect("cmd starts");
        child.wait().expect("cmd ends");
        let handle = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
        assert!(has_exited(handle));
    }

    #[cfg(windows)]
    #[test]
    fn attaching_to_an_ended_process_says_it_ended() {
        let mut child = std::process::Command::new("cmd").args(["/c", "exit 0"]).spawn().expect("cmd starts");
        child.wait().expect("cmd ends");
        assert_eq!(WindowsProcessAttachment::attach_by_pid(ProcessId(child.id())).err(), Some(MemoryError::Ended));
    }

    #[test]
    fn in_process_reads_copy_from_the_given_address() {
        let reader = InProcessMemory::with_module(ProcessModule { base_address: 0x1000, size: 0x100 });
        let image = [1_u8, 2, 3, 4, 5, 6, 7, 8];

        let mut buffer = [0_u8; 4];
        reader.read_into(image.as_ptr() as usize + 2, &mut buffer).expect("own buffer address is readable");
        assert_eq!(buffer, [3, 4, 5, 6]);

        assert_eq!(reader.read_into(0, &mut buffer), Err(MemoryError::InvalidRead { address: 0, size: 4 }));
        assert_eq!(reader.read_into(usize::MAX, &mut [0_u8; 2]), Err(MemoryError::InvalidRead { address: usize::MAX, size: 2 }));
        assert_eq!(reader.is_alive(), Ok(true));
    }

    #[test]
    fn a_pointer_is_a_word_that_is_not_null() {
        let reader = InProcessMemory::with_module(ProcessModule { base_address: 0x1000, size: 0x100 });
        let words = [0x1122_3344_u32, 0, 7];
        let at = |index: usize| words.as_ptr() as usize + index * 4;
        assert_eq!(reader.word_at(at(0), 4), Ok(0x1122_3344));
        assert_eq!(reader.word_at(at(1), 4), Ok(0));
        assert_eq!(reader.pointer_at(at(0), 4), Some(0x1122_3344));
        assert_eq!(reader.pointer_at(at(1), 4), None);
        assert_eq!(reader.pointer_at(0, 4), None);
        assert_eq!(reader.word_at(at(0), 3), Err(MemoryError::InvalidRead { address: at(0), size: 3 }));
    }

    #[test]
    fn in_process_memory_lends_bytes_only_on_the_game_thread() {
        let reader = InProcessMemory::with_module(ProcessModule { base_address: 0x1000, size: 0x100 });
        let image = [1_u8, 2, 3, 4];
        let address = image.as_ptr() as usize;
        assert_eq!(reader.borrow(address, 4), None);
        let _reads = unsafe { GameThreadReads::enter() };
        assert_eq!(reader.borrow(address + 1, 2), Some(&image[1..3]));
        assert_eq!(reader.borrow(0, 4), None);
        assert_eq!(reader.borrow(usize::MAX, 2), None);
    }

    #[cfg(windows)]
    #[test]
    fn in_process_attach_reads_the_current_image_header() {
        let reader = InProcessMemory::attach().expect("current image is attached");
        assert!(reader.main_module().base_address > 0);
        assert!(reader.main_module().size > 0);

        let mut dos_header = [0_u8; 2];
        reader.read_into(reader.main_module().base_address, &mut dos_header).expect("main module header should be readable");
        assert_eq!(&dos_header, b"MZ");
    }
}
