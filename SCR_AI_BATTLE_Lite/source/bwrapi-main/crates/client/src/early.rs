//! Early injection: while the game is still suspended, the first TLS callback entry of a 64-bit executable
//! is replaced with shellcode that loads bwrapi.dll on the game thread and calls `bwr_boot` before
//! chaining to the original callback. A 32-bit executable gets bwrapi.dll in front of its imports instead, and
//! the loader maps it in time for its own TLS callback. A failure leaves the game untouched and says why.

use bwrapi_memory::pe;

const IMPORTED: &[u8] = b"bwr_boot";
const BOOT_NAME: &[u8] = b"bwr_boot\0";
const DESCRIPTOR: usize = 20;
const GRANULE: usize = 0x1_0000;
const PAGE: usize = 0x1000;
/// A page for the new import table: the descriptors, the lookup and address tables of the added entry, the name it
/// imports and the name of its DLL.
const IMPORT_TABLE: usize = 0x400;
const IMPORT_ADDRESSES: usize = 0x420;
const IMPORT_NAME: usize = 0x440;
const DLL_NAME: usize = 0x480;
const IMPORT_PAGE: usize = PAGE;
const MAX_DESCRIPTORS: usize = (IMPORT_TABLE - 2 * DESCRIPTOR) / DESCRIPTOR;

fn width(machine: u16) -> String {
    match machine {
        pe::MACHINE_X86 => "x86".to_owned(),
        pe::MACHINE_X64 => "x64".to_owned(),
        other => format!("machine {other:#x}"),
    }
}

/// `rva` of the executable's TLS directory from the mapped PE headers of a 64-bit image.
fn tls_directory(headers: &[u8]) -> Option<usize> {
    if pe::machine(headers)? != pe::MACHINE_X64 || pe::optional_magic(headers)? != pe::MAGIC_PE32_PLUS {
        return None;
    }
    let directory = pe::data_directory(headers, pe::DIRECTORY_TLS)?;
    (directory.rva != 0 && directory.size != 0).then_some(directory.rva as usize)
}

/// `AddressOfCallBacks` of a mapped 64-bit `IMAGE_TLS_DIRECTORY`.
fn callback_array(directory: &[u8]) -> Option<usize> {
    Some(u64::from_le_bytes(directory.get(24..32)?.try_into().unwrap()) as usize)
}

/// The first entry of the callback array; `None` when reading fails or the entry ends the array.
fn first_callback(read: impl Fn(usize, usize) -> Option<Vec<u8>>, callbacks: usize) -> Option<usize> {
    let raw = read(callbacks, 8)?;
    let address = u64::from_le_bytes(raw.as_slice().try_into().ok()?) as usize;
    (address != 0).then_some(address)
}

fn ansi_offset(path_bytes: usize) -> usize {
    (0x28 + path_bytes + 8 - 1) & !(8 - 1)
}

/// The bytes written in one block: the shellcode, then its context.
fn blob_len(path: &[u16]) -> usize {
    shellcode(0, 0, 0, path, 0).len()
}

/// Shellcode for a 64-bit game. The first TLS callback arrives with a standard call frame
/// (rsp % 16 == 8); the arguments stay in the pushed rcx, rdx, r8 and the original callback is
/// reached with a tail jump, so the loader sees its own call through.
fn shellcode(ldr_load_dll: usize, ldr_get_proc: usize, original: usize, path: &[u16], remote: usize) -> Vec<u8> {
    let path_bytes = path.len() * 2;
    let ansi = ansi_offset(path_bytes);
    let mut code: Vec<u8> = Vec::new();
    let mut jumps: Vec<usize> = Vec::new();
    code.extend_from_slice(&[0x51, 0x52]); // push rcx; push rdx
    code.extend_from_slice(&[0x41, 0x50, 0x41, 0x57]); // push r8; push r15
    code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x58]); // sub rsp, 0x58
    code.extend_from_slice(&[0x4C, 0x8D, 0x3D]); // lea r15, [rip+rel32]
    let reach = code.len() + 4;
    code.extend_from_slice(&[0, 0, 0, 0]);
    code.extend_from_slice(&[0x49, 0x8B, 0x47, 0x18]); // mov rax, [r15+0x18]
    code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x20]); // mov [rsp+0x20], rax
    code.extend_from_slice(&[0x49, 0x8B, 0x47, 0x20]); // mov rax, [r15+0x20]
    code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x28]); // mov [rsp+0x28], rax
    code.extend_from_slice(&[0x31, 0xC9, 0x31, 0xD2]); // xor ecx, ecx; xor edx, edx
    code.extend_from_slice(&[0x4C, 0x8D, 0x44, 0x24, 0x20]); // lea r8, [rsp+0x20]
    code.extend_from_slice(&[0x4C, 0x8D, 0x4C, 0x24, 0x40]); // lea r9, [rsp+0x40]
    code.extend_from_slice(&[0x41, 0xFF, 0x17]); // call [r15]
    code.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    jumps.push(code.len() + 1);
    code.extend_from_slice(&[0x75, 0x00]); // jnz fail
    code.extend_from_slice(&[0x49, 0x8B, 0x87]); // mov rax, [r15+ansi]
    code.extend_from_slice(&(ansi as u32).to_le_bytes());
    code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x30]); // mov [rsp+0x30], rax
    code.extend_from_slice(&[0x49, 0x8B, 0x87]); // mov rax, [r15+ansi+8]
    code.extend_from_slice(&((ansi + 8) as u32).to_le_bytes());
    code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x38]); // mov [rsp+0x38], rax
    code.extend_from_slice(&[0x48, 0x8B, 0x4C, 0x24, 0x40]); // mov rcx, [rsp+0x40]
    code.extend_from_slice(&[0x48, 0x8D, 0x54, 0x24, 0x30]); // lea rdx, [rsp+0x30]
    code.extend_from_slice(&[0x45, 0x31, 0xC0]); // xor r8d, r8d
    code.extend_from_slice(&[0x4C, 0x8D, 0x4C, 0x24, 0x48]); // lea r9, [rsp+0x48]
    code.extend_from_slice(&[0x41, 0xFF, 0x57, 0x08]); // call [r15+8]
    code.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    jumps.push(code.len() + 1);
    code.extend_from_slice(&[0x75, 0x00]); // jnz fail
    code.extend_from_slice(&[0x48, 0x8B, 0x44, 0x24, 0x48]); // mov rax, [rsp+0x48]
    code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax, rax
    jumps.push(code.len() + 1);
    code.extend_from_slice(&[0x74, 0x00]); // jz fail
    code.extend_from_slice(&[0xFF, 0xD0]); // call rax
    let fail = code.len();
    code.extend_from_slice(&[0x49, 0x8B, 0x47, 0x10]); // mov rax, [r15+0x10]
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x58]); // add rsp, 0x58
    code.extend_from_slice(&[0x41, 0x5F, 0x41, 0x58, 0x5A, 0x59]); // pop r15; pop r8; pop rdx; pop rcx
    code.extend_from_slice(&[0xFF, 0xE0]); // jmp rax
    let context = code.len();
    fixups(&mut code, &jumps, reach, fail, context);
    code.extend_from_slice(&(ldr_load_dll as u64).to_le_bytes());
    code.extend_from_slice(&(ldr_get_proc as u64).to_le_bytes());
    code.extend_from_slice(&(original as u64).to_le_bytes());
    code.extend_from_slice(&((path_bytes - 2) as u16).to_le_bytes());
    code.extend_from_slice(&(path_bytes as u16).to_le_bytes());
    code.extend_from_slice(&0u32.to_le_bytes());
    code.extend_from_slice(&((remote + context + 0x28) as u64).to_le_bytes());
    for &unit in path {
        code.extend_from_slice(&unit.to_le_bytes());
    }
    code.resize(context + ansi, 0);
    code.extend_from_slice(&8u16.to_le_bytes());
    code.extend_from_slice(&9u16.to_le_bytes());
    code.extend_from_slice(&0u32.to_le_bytes());
    code.extend_from_slice(&((remote + context + ansi + 0x10) as u64).to_le_bytes());
    code.extend_from_slice(BOOT_NAME);
    code
}

/// Fills the recorded rel32 of the context reference and every rel8 to the fail block.
fn fixups(code: &mut [u8], jumps: &[usize], reach: usize, fail: usize, context: usize) {
    code[reach - 4..reach].copy_from_slice(&((context as i32) - (reach as i32)).to_le_bytes());
    for &jump in jumps {
        code[jump] = (fail - jump - 1) as u8;
    }
}

/// The import directory of a mapped 32-bit image: the field that names it, in its headers, and the `rva` of its
/// first descriptor.
fn import_directory(headers: &[u8]) -> Option<(usize, usize)> {
    if pe::machine(headers)? != pe::MACHINE_X86 || pe::optional_magic(headers)? != pe::MAGIC_PE32 {
        return None;
    }
    let directory = pe::data_directory(headers, pe::DIRECTORY_IMPORT)?;
    (directory.rva != 0).then_some((directory.field, directory.rva as usize))
}

/// The page that replaces the import table of an image: its own descriptors, all `DESCRIPTOR` bytes long and none
/// all zero, follow the one added, and a descriptor that is all zero ends the table. `page` is the page's `rva`.
fn import_page(page: usize, dll: &[u8], name: &[u8], descriptors: &[u8]) -> Option<Vec<u8>> {
    if !descriptors.len().is_multiple_of(DESCRIPTOR) || descriptors.len() > MAX_DESCRIPTORS * DESCRIPTOR {
        return None;
    }
    let name_end = IMPORT_NAME + 2 + name.len() + 1;
    if name.is_empty() || name_end > DLL_NAME || DLL_NAME + dll.len() >= IMPORT_PAGE || dll.is_empty() || dll.contains(&0) {
        return None;
    }
    let added = [(page + IMPORT_TABLE) as u32, 0, 0, (page + DLL_NAME) as u32, (page + IMPORT_ADDRESSES) as u32];
    let table = added.iter().flat_map(|word| word.to_le_bytes()).chain(descriptors.iter().copied()).collect::<Vec<u8>>();
    let mut bytes = vec![0u8; IMPORT_PAGE];
    bytes[..table.len()].copy_from_slice(&table);
    let lookup = (page + IMPORT_NAME) as u32;
    bytes[IMPORT_TABLE..IMPORT_TABLE + 4].copy_from_slice(&lookup.to_le_bytes());
    bytes[IMPORT_ADDRESSES..IMPORT_ADDRESSES + 4].copy_from_slice(&lookup.to_le_bytes());
    bytes[IMPORT_NAME + 2..IMPORT_NAME + 2 + name.len()].copy_from_slice(name);
    bytes[DLL_NAME..DLL_NAME + dll.len()].copy_from_slice(dll);
    Some(bytes)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::path::Path;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Globalization::{GetACP, WideCharToMultiByte, CP_ACP, CP_UTF8, WC_ERR_INVALID_CHARS, WC_NO_BEST_FIT_CHARS};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, ReadProcessMemory, WriteProcessMemory};
    use windows_sys::Win32::System::Memory::{
        VirtualAllocEx, VirtualFreeEx, VirtualProtectEx, VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_IMAGE, MEM_RELEASE, MEM_RESERVE,
        PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY, PAGE_READWRITE,
    };

    use super::{blob_len, import_directory, import_page, pe, shellcode, tls_directory, width, DESCRIPTOR, GRANULE, IMPORTED, MAX_DESCRIPTORS, PAGE};

    type QueryVirtualMemory = unsafe extern "system" fn(HANDLE, *const c_void, u32, *mut c_void, usize, *mut usize) -> i32;

    const MEMORY_MAPPED_FILENAME: u32 = 2;

    fn read(process: HANDLE, at: usize, length: usize) -> Option<Vec<u8>> {
        let mut bytes = vec![0u8; length];
        let mut done = 0;
        let read = unsafe { ReadProcessMemory(process, at as *const c_void, bytes.as_mut_ptr().cast(), length, &mut done) };
        (read != 0 && done == length).then_some(bytes)
    }

    fn query_virtual_memory() -> Option<QueryVirtualMemory> {
        let address = crate::system::procedure("ntdll.dll", b"NtQueryVirtualMemory\0")?;
        Some(unsafe { std::mem::transmute::<usize, QueryVirtualMemory>(address) })
    }

    /// File name of the mapping that owns `base`, asked through this process's own ntdll.
    fn mapped_name(query: QueryVirtualMemory, process: HANDLE, base: usize) -> Option<String> {
        // The call refuses a buffer that is not pointer-aligned.
        #[repr(C, align(8))]
        struct Aligned([u8; 1088]);
        let mut aligned = Aligned([0; 1088]);
        let buffer = &mut aligned.0;
        let mut returned = 0;
        let status =
            unsafe { query(process, base as *const c_void, MEMORY_MAPPED_FILENAME, buffer.as_mut_ptr().cast(), buffer.len(), &mut returned) };
        if status != 0 {
            return None;
        }
        let length = u16::from_le_bytes([buffer[0], buffer[1]]) as usize;
        let pointer = if std::mem::size_of::<usize>() == 8 {
            u64::from_le_bytes(buffer[8..16].try_into().ok()?) as usize
        } else {
            u32::from_le_bytes(buffer[4..8].try_into().ok()?) as usize
        };
        let start = pointer.checked_sub(buffer.as_ptr() as usize).filter(|at| at + length <= buffer.len())?;
        let path = String::from_utf16_lossy(
            &(start..start + length).step_by(2).map(|at| u16::from_le_bytes([buffer[at], buffer[at + 1]])).collect::<Vec<u16>>(),
        );
        path.rsplit('\\').next().map(str::to_owned)
    }

    struct Image {
        base: usize,
        machine: u16,
        name: String,
    }

    fn image_machine(process: HANDLE, base: usize) -> Option<u16> {
        pe::machine(&read(process, base, PAGE)?)
    }

    fn file_machine(path: &Path) -> Result<u16, String> {
        use std::io::Read;
        let mut headers = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(PAGE as u64).read_to_end(&mut headers))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        pe::machine(&headers).ok_or_else(|| format!("{} is not a DLL", path.display()))
    }

    fn image_list(process: HANDLE) -> Result<Vec<Image>, String> {
        let query = query_virtual_memory().ok_or_else(|| "NtQueryVirtualMemory is unavailable".to_owned())?;
        let mut images = Vec::new();
        let mut address = 0usize;
        loop {
            let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            let found = unsafe { VirtualQueryEx(process, address as *const c_void, &mut region, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
            if found == 0 {
                break;
            }
            let next = region.BaseAddress as usize + region.RegionSize;
            if region.State == MEM_COMMIT && region.Type == MEM_IMAGE {
                if let Some(machine) = image_machine(process, region.BaseAddress as usize) {
                    let name = mapped_name(query, process, region.BaseAddress as usize).unwrap_or_default();
                    images.push(Image { base: region.BaseAddress as usize, machine, name });
                }
            }
            if next <= address {
                break;
            }
            address = next;
        }
        Ok(images)
    }

    /// The name of `dll_path` as an import table spells it, in the code page the loader reads the table with. A path
    /// that page cannot spell goes by its short form, which is ASCII.
    fn dll_name(dll_path: &Path) -> Result<Vec<u8>, String> {
        let wide = bwrapi_protocol::names::wide_os(dll_path.as_os_str());
        let units = wide.len() as i32 - 1;
        // A UTF-8 code page takes no best-fit flag and no default character, and spells every path.
        let utf8 = unsafe { GetACP() } == CP_UTF8;
        let flags = if utf8 { WC_ERR_INVALID_CHARS } else { WC_NO_BEST_FIT_CHARS };
        let convert = |bytes: *mut u8, capacity: i32, defaulted: *mut i32| unsafe {
            let defaulted = if utf8 { std::ptr::null_mut() } else { defaulted };
            WideCharToMultiByte(CP_ACP, flags, wide.as_ptr(), units, bytes, capacity, std::ptr::null(), defaulted)
        };
        let needed = convert(std::ptr::null_mut(), 0, std::ptr::null_mut());
        let mut bytes = vec![0u8; needed.max(0) as usize];
        let mut defaulted = 0;
        if needed > 0 && convert(bytes.as_mut_ptr(), needed, &mut defaulted) == needed && defaulted == 0 {
            return Ok(bytes);
        }
        let mut short = [0u16; 0x400];
        let length = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) } as usize;
        let spelled = (length > 0 && length < short.len())
            .then(|| String::from_utf16(&short[..length]).ok().filter(|path| path.is_ascii()))
            .flatten()
            .ok_or_else(|| format!("{}: the game's loader cannot read this path", dll_path.display()))?;
        Ok(spelled.into_bytes())
    }

    /// A free page right above the image at `base`: the entries of a new import table are offsets from the image.
    fn page_above(process: HANDLE, base: usize, size: usize) -> usize {
        let first = (base + size + GRANULE - 1) & !(GRANULE - 1);
        (0..0x100)
            .map(|step| unsafe { VirtualAllocEx(process, (first + step * GRANULE) as *const c_void, PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) })
            .find(|page| !page.is_null())
            .unwrap_or(std::ptr::null_mut()) as usize
    }

    /// Puts `dll_path`, which exports `name`, in front of the imports of the 32-bit executable at `base`, whose headers
    /// are `headers`. The header that names the table changes last, so a failure leaves the executable as it was.
    fn add_import(process: HANDLE, pid: u32, base: usize, headers: &[u8], dll_path: &Path, name: &[u8]) -> Result<(), String> {
        let Some((field, first)) = import_directory(headers) else {
            return Err(format!("game {pid} shows no import table"));
        };
        let mut descriptors = Vec::new();
        loop {
            let at = base + first + descriptors.len();
            let bytes = read(process, at, DESCRIPTOR).ok_or_else(|| format!("game {pid} hides its import table"))?;
            if bytes.iter().all(|byte| *byte == 0) {
                break;
            }
            if descriptors.len() == MAX_DESCRIPTORS * DESCRIPTOR {
                return Err(format!("the import table of game {pid} does not end"));
            }
            descriptors.extend_from_slice(&bytes);
        }
        let dll = dll_name(dll_path)?;
        let size = pe::size_of_image(headers).ok_or_else(|| format!("game {pid} shows no image size"))?;
        let page = page_above(process, base, size as usize);
        if page == 0 {
            return Err(format!("game {pid} has no free page above its image"));
        }
        let abandon = |reason: String| -> Result<(), String> {
            unsafe { VirtualFreeEx(process, page as *mut c_void, 0, MEM_RELEASE) };
            Err(reason)
        };
        let Some(bytes) = import_page(page - base, &dll, name, &descriptors) else {
            return abandon(format!("the import table of game {pid} leaves no room"));
        };
        let written = unsafe { WriteProcessMemory(process, page as *const c_void, bytes.as_ptr().cast(), bytes.len(), std::ptr::null_mut()) };
        if written == 0 {
            return abandon(format!("game {pid} takes no import table: {}", std::io::Error::last_os_error()));
        }
        // Only the address of the table changes: the size the header gives the directory stays as the executable has it.
        // The game reads it and refuses to start when it differs, the loader reads a table up to the descriptor that ends it.
        let entry = ((page - base) as u32).to_le_bytes();
        let mut previous = 0;
        let unlocked = unsafe { VirtualProtectEx(process, base as *mut c_void, PAGE, PAGE_EXECUTE_WRITECOPY, &mut previous) };
        if unlocked == 0 {
            return abandon(format!("game {pid} keeps the headers of its executable read-only: {}", std::io::Error::last_os_error()));
        }
        let replaced =
            unsafe { WriteProcessMemory(process, (base + field) as *mut c_void, entry.as_ptr().cast(), entry.len(), std::ptr::null_mut()) };
        let mut restored = 0;
        unsafe { VirtualProtectEx(process, base as *mut c_void, PAGE, previous, &mut restored) };
        if replaced == 0 {
            return abandon(format!("game {pid} takes no import table: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }

    /// Loads `dll_path` into the suspended game before its own code runs: a 64-bit game's first TLS callback entry is
    /// replaced with shellcode that loads it on the game thread, a 32-bit game's import table gets it in front.
    pub(crate) fn before_resume(process: HANDLE, pid: u32, executable: &Path, dll_path: &Path) -> Result<(), String> {
        let Some(exe_name) = executable.file_name().map(|name| name.to_string_lossy().into_owned()) else {
            return Err("the executable has no file name".to_owned());
        };
        let images = image_list(process)?;
        let executable_image = images
            .iter()
            .find(|image| image.name.eq_ignore_ascii_case(&exe_name))
            .ok_or_else(|| format!("game {pid} shows no image named {exe_name}"))?;
        let machine = executable_image.machine;
        let dll_machine = file_machine(dll_path)?;
        if dll_machine != machine {
            return Err(format!(
                "{} is the {} bwrapi.dll and game {pid} is {}: start it with the bwrapi.dll of the game's width",
                dll_path.display(),
                width(dll_machine),
                width(machine)
            ));
        }
        let headers = read(process, executable_image.base, PAGE).ok_or_else(|| format!("game {pid} hides the headers of {exe_name}"))?;
        if machine == pe::MACHINE_X86 {
            // The game remaps its image in its own first TLS callback, which the loader calls after those of every
            // module it loaded: a DLL among the executable's imports has its callback before that.
            return add_import(process, pid, executable_image.base, &headers, dll_path, IMPORTED);
        }
        let ntdll = images
            .iter()
            .find(|image| image.machine == machine && image.name.to_ascii_lowercase().contains("ntdll.dll"))
            .ok_or_else(|| format!("game {pid} shows no ntdll for machine {machine:#x}"))?;
        let Some(directory) = tls_directory(&headers) else {
            return Err(format!("{exe_name} has no TLS directory"));
        };
        let bytes = read(process, executable_image.base + directory, 40).ok_or_else(|| format!("game {pid} hides its TLS directory"))?;
        let Some(callbacks) = super::callback_array(&bytes) else {
            return Err(format!("{exe_name} has no TLS callback array"));
        };
        let Some(original) = super::first_callback(|at, length| read(process, at, length), callbacks) else {
            return Err(format!("the first TLS callback entry of {exe_name} is empty"));
        };
        let ldr_load_dll = crate::inject::export_address(process, pid, ntdll.base, "LdrLoadDll")?;
        let ldr_get_proc = crate::inject::export_address(process, pid, ntdll.base, "LdrGetProcedureAddress")?;
        let path = bwrapi_protocol::names::wide_os(dll_path.as_os_str());
        let size = blob_len(&path);
        let remote = unsafe { VirtualAllocEx(process, std::ptr::null(), size, MEM_COMMIT, PAGE_READWRITE) };
        if remote.is_null() {
            return Err(format!("game {pid} gives no memory for the boot shellcode: {}", std::io::Error::last_os_error()));
        }
        let abandon = |text: String| -> Result<(), String> {
            unsafe { VirtualFreeEx(process, remote, 0, MEM_RELEASE) };
            Err(text)
        };
        let blob = shellcode(ldr_load_dll, ldr_get_proc, original, &path, remote as usize);
        let written = unsafe { WriteProcessMemory(process, remote, blob.as_ptr().cast(), blob.len(), std::ptr::null_mut()) };
        if written == 0 {
            return abandon(format!("game {pid} takes no boot shellcode: {}", std::io::Error::last_os_error()));
        }
        let mut protection = 0;
        let executed = unsafe { VirtualProtectEx(process, remote, size, PAGE_EXECUTE_READ, &mut protection) };
        if executed == 0 {
            return abandon(format!("game {pid} keeps its boot shellcode unwritable-execute: {}", std::io::Error::last_os_error()));
        }
        unsafe { FlushInstructionCache(process, remote, size) };
        let page = callbacks & !(PAGE - 1);
        let mut previous = 0;
        let unlocked = unsafe { VirtualProtectEx(process, page as *const c_void, PAGE, PAGE_EXECUTE_WRITECOPY, &mut previous) };
        if unlocked == 0 {
            return abandon(format!("the callback page of game {pid} stays read-only: {}", std::io::Error::last_os_error()));
        }
        let entry = (remote as usize).to_le_bytes();
        let replaced = unsafe { WriteProcessMemory(process, callbacks as *const c_void, entry.as_ptr().cast(), entry.len(), std::ptr::null_mut()) };
        let mut restored = 0;
        unsafe { VirtualProtectEx(process, page as *const c_void, PAGE, previous, &mut restored) };
        if replaced == 0 {
            return abandon(format!("game {pid} takes no boot callback entry: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }
}

#[cfg(windows)]
pub(crate) use imp::before_resume;

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(machine: u16, magic: u16, optional: usize, tls: u32, size: u32, imports: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x120];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        bytes[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
        bytes[0x58..0x5a].copy_from_slice(&magic.to_le_bytes());
        bytes[0x90..0x94].copy_from_slice(&0x10ce_0000u32.to_le_bytes());
        let directory = 0x58 + optional;
        bytes[directory + 8..directory + 12].copy_from_slice(&imports.to_le_bytes());
        bytes[directory + 9 * 8..directory + 9 * 8 + 4].copy_from_slice(&tls.to_le_bytes());
        bytes[directory + 9 * 8 + 4..directory + 9 * 8 + 8].copy_from_slice(&size.to_le_bytes());
        bytes
    }

    #[test]
    fn reads_the_tls_directory_of_a_64_bit_image_only() {
        assert_eq!(tls_directory(&headers(0x8664, 0x20b, 0x70, 0x180, 40, 0)), Some(0x180));
        assert_eq!(tls_directory(&headers(0x14c, 0x10b, 0x60, 0x1c0, 24, 0)), None);
        assert_eq!(tls_directory(&headers(0x8664, 0x20b, 0x70, 0, 40, 0)), None);
        assert_eq!(tls_directory(&headers(0x8664, 0x10b, 0x60, 0x1c0, 24, 0)), None);
        let mut damaged = headers(0x8664, 0x20b, 0x70, 0x180, 40, 0);
        damaged[0] = b'X';
        assert_eq!(tls_directory(&damaged), None);
    }

    #[test]
    fn tells_an_x86_dll_from_an_x64_one() {
        assert_eq!(pe::machine(&headers(0x14c, 0x10b, 0x60, 0, 0, 0)), Some(0x14c));
        assert_eq!(pe::machine(&headers(0x8664, 0x20b, 0x70, 0, 0, 0)), Some(0x8664));
        assert_eq!(pe::machine(&headers(0x8664, 0x20b, 0x70, 0, 0, 0)[..0x44]), None);
    }

    #[test]
    fn reads_the_callback_array_address_from_the_directory() {
        let mut directory = [0u8; 40];
        directory[24..32].copy_from_slice(&0x14001c0u64.to_le_bytes());
        assert_eq!(callback_array(&directory), Some(0x14001c0));
        assert_eq!(callback_array(&directory[..24]), None);
    }

    #[test]
    fn takes_the_first_callback_entry_and_rejects_an_empty_one() {
        let taken = |at: usize, length: usize| (at == 0x14001c0 && length == 8).then(|| 0x1401234u64.to_le_bytes().to_vec());
        assert_eq!(first_callback(taken, 0x14001c0), Some(0x1401234));
        let empty = |at: usize, length: usize| (at == 0x14001c0 && length == 8).then(|| 0u64.to_le_bytes().to_vec());
        assert_eq!(first_callback(empty, 0x14001c0), None);
        let hidden = |_: usize, _: usize| -> Option<Vec<u8>> { None };
        assert_eq!(first_callback(hidden, 0x14001c0), None);
    }

    #[test]
    fn reads_the_import_directory_of_a_32_bit_image_only() {
        assert_eq!(import_directory(&headers(0x14c, 0x10b, 0x60, 0x1c0, 24, 0xa6c_bc1)), Some((0x58 + 0x60 + 8, 0xa6c_bc1)));
        assert_eq!(import_directory(&headers(0x14c, 0x10b, 0x60, 0x1c0, 24, 0)), None);
        assert_eq!(import_directory(&headers(0x8664, 0x20b, 0x70, 0x180, 40, 0x180)), None);
        assert_eq!(pe::size_of_image(&headers(0x14c, 0x10b, 0x60, 0x1c0, 24, 0)), Some(0x10ce_0000));
    }

    #[test]
    fn the_new_import_table_leads_with_the_added_dll_and_keeps_the_rest() {
        // USER32.dll by name and ClientSdk.dll by ordinal, as the 32-bit game lists them.
        let descriptors =
            [0xa6cbfdu32, 0, 0, 0xa6cc36, 0xa6cc0d, 0, 0, 0, 0xa6cc3c, 0xa6cc15].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<u8>>();
        let dll = b"C:\\bwrapi\\x86\\bwrapi.dll";
        let page = import_page(0x11a0_0000, dll, b"bwr_boot", &descriptors).unwrap();
        assert_eq!(page.len(), IMPORT_PAGE);
        let word = |at: usize| u32::from_le_bytes(page[at..at + 4].try_into().unwrap());
        assert_eq!((0..5).map(|index| word(index * 4)).collect::<Vec<_>>(), [0x11a0_0400, 0, 0, 0x11a0_0480, 0x11a0_0420],);
        assert_eq!(&page[DESCRIPTOR..DESCRIPTOR + descriptors.len()], &descriptors);
        assert_eq!(&page[DESCRIPTOR + descriptors.len()..DESCRIPTOR + descriptors.len() + DESCRIPTOR], &[0; DESCRIPTOR]);
        assert_eq!(word(IMPORT_TABLE), 0x11a0_0440);
        assert_eq!(word(IMPORT_TABLE + 4), 0);
        assert_eq!(word(IMPORT_ADDRESSES), 0x11a0_0440);
        assert_eq!(&page[IMPORT_NAME..IMPORT_NAME + 2], &[0, 0]);
        assert_eq!(&page[IMPORT_NAME + 2..IMPORT_NAME + 11], b"bwr_boot\0");
        assert_eq!(&page[DLL_NAME..DLL_NAME + dll.len()], dll);
        assert_eq!(page[DLL_NAME + dll.len()], 0);
    }

    #[test]
    fn a_table_that_does_not_fit_is_refused() {
        let many = vec![0xffu8; (MAX_DESCRIPTORS + 1) * DESCRIPTOR];
        assert!(import_page(0x1000, b"a.dll", b"b", &many).is_none());
        assert!(import_page(0x1000, b"a.dll", b"b", &[0xff; DESCRIPTOR - 1]).is_none());
        assert!(import_page(0x1000, b"a.dll", b"", &[0xff; DESCRIPTOR]).is_none());
        assert!(import_page(0x1000, b"a\0.dll", b"b", &[0xff; DESCRIPTOR]).is_none());
        assert!(import_page(0x1000, b"", b"b", &[0xff; DESCRIPTOR]).is_none());
        assert!(import_page(0x1000, &vec![b'a'; IMPORT_PAGE - DLL_NAME], b"b", &[0xff; DESCRIPTOR]).is_none());
        assert!(import_page(0x1000, &vec![b'a'; IMPORT_PAGE - DLL_NAME - 1], b"b", &[0xff; DESCRIPTOR]).is_some());
        assert!(import_page(0x1000, b"a.dll", b"b", &many[..MAX_DESCRIPTORS * DESCRIPTOR]).is_some());
    }

    fn u32_in(blob: &[u8], at: usize) -> usize {
        u32::from_le_bytes(blob[at..at + 4].try_into().unwrap()) as usize
    }

    fn u64_in(blob: &[u8], at: usize) -> usize {
        u64::from_le_bytes(blob[at..at + 8].try_into().unwrap()) as usize
    }

    #[test]
    fn x64_shellcode_reaches_its_context_and_original() {
        let path: Vec<u16> = "C:\\games\\bwrapi.dll\0".encode_utf16().collect();
        let blob = shellcode(0x7ff00010, 0x7ff00090, 0x1401234, &path, 0x20000000);
        let code = 0x86;
        let ansi = ansi_offset(path.len() * 2);
        assert_eq!(blob.len(), code + ansi + 0x10 + BOOT_NAME.len());
        assert_eq!(blob.len(), blob_len(&path));
        assert_eq!(&blob[0x0a..0x0d], &[0x4c, 0x8d, 0x3d]);
        let reach = 0x11 + i32::from_le_bytes(blob[0x0d..0x11].try_into().unwrap()) as usize;
        assert_eq!(reach, code);
        assert_eq!(&blob[0x76..0x86], &[0x49, 0x8b, 0x47, 0x10, 0x48, 0x83, 0xc4, 0x58, 0x41, 0x5f, 0x41, 0x58, 0x5a, 0x59, 0xff, 0xe0]);
        for at in [0x37, 0x69, 0x73] {
            assert_eq!(at + 1 + blob[at] as usize, 0x76);
        }
        assert_eq!(u32_in(&blob, 0x3b), ansi);
        assert_eq!(u32_in(&blob, 0x47), ansi + 8);
        assert_eq!(u64_in(&blob, code), 0x7ff00010);
        assert_eq!(u64_in(&blob, code + 8), 0x7ff00090);
        assert_eq!(u64_in(&blob, code + 0x10), 0x1401234);
        assert_eq!(u16::from_le_bytes(blob[code + 0x18..code + 0x1a].try_into().unwrap()) as usize, path.len() * 2 - 2);
        assert_eq!(u16::from_le_bytes(blob[code + 0x1a..code + 0x1c].try_into().unwrap()) as usize, path.len() * 2);
        assert_eq!(u64_in(&blob, code + 0x20), 0x20000000 + code + 0x28);
        let mut expected = Vec::new();
        for &unit in &path {
            expected.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(&blob[code + 0x28..code + 0x28 + expected.len()], &expected);
        assert_eq!(u16::from_le_bytes(blob[code + ansi..code + ansi + 2].try_into().unwrap()), 8);
        assert_eq!(u64_in(&blob, code + ansi + 8), 0x20000000 + code + ansi + 0x10);
        assert_eq!(&blob[code + ansi + 0x10..code + ansi + 0x10 + BOOT_NAME.len()], BOOT_NAME);
    }
}
