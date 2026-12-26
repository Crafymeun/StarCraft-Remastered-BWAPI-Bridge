//! Fields of the PE headers of an image, read from the bytes of its first page.

pub const MACHINE_X86: u16 = 0x14c;
pub const MACHINE_X64: u16 = 0x8664;
pub const MAGIC_PE32: u16 = 0x10b;
pub const MAGIC_PE32_PLUS: u16 = 0x20b;

pub const DIRECTORY_EXPORT: usize = 0;
pub const DIRECTORY_IMPORT: usize = 1;
pub const DIRECTORY_TLS: usize = 9;

/// Where the DOS header holds the offset of the NT headers.
pub const E_LFANEW: usize = 0x3c;
/// Where the NT headers hold the build time of the image.
pub const TIME_DATE_STAMP: usize = 8;

const MACHINE: usize = 4;
const OPTIONAL_HEADER: usize = 24;
const SIZE_OF_IMAGE: usize = 56;
const PE32_DIRECTORIES: usize = 0x60;
const PE32_PLUS_DIRECTORIES: usize = 0x70;
const DIRECTORY_ENTRY: usize = 8;

/// An entry of the data directories: where its two fields start in the headers, and what they hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataDirectory {
    pub field: usize,
    pub rva: u32,
    pub size: u32,
}

pub fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at.checked_add(2)?).map(|raw| u16::from_le_bytes(raw.try_into().unwrap()))
}

pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).map(|raw| u32::from_le_bytes(raw.try_into().unwrap()))
}

/// The offset of the NT headers, when `headers` start with a DOS header that points at a PE signature.
pub fn nt_headers(headers: &[u8]) -> Option<usize> {
    if !headers.starts_with(b"MZ") {
        return None;
    }
    let nt = u32_at(headers, E_LFANEW)? as usize;
    headers.get(nt..)?.starts_with(b"PE\0\0").then_some(nt)
}

pub fn machine(headers: &[u8]) -> Option<u16> {
    u16_at(headers, nt_headers(headers)? + MACHINE)
}

pub fn optional_magic(headers: &[u8]) -> Option<u16> {
    u16_at(headers, nt_headers(headers)? + OPTIONAL_HEADER)
}

pub fn time_date_stamp(headers: &[u8]) -> Option<u32> {
    u32_at(headers, nt_headers(headers)? + TIME_DATE_STAMP)
}

/// Where PE32 and PE32+ alike keep it.
pub fn size_of_image(headers: &[u8]) -> Option<u32> {
    u32_at(headers, nt_headers(headers)? + OPTIONAL_HEADER + SIZE_OF_IMAGE)
}

pub fn data_directory(headers: &[u8], index: usize) -> Option<DataDirectory> {
    let directories = match optional_magic(headers)? {
        MAGIC_PE32_PLUS => PE32_PLUS_DIRECTORIES,
        _ => PE32_DIRECTORIES,
    };
    let field = nt_headers(headers)? + OPTIONAL_HEADER + directories + index * DIRECTORY_ENTRY;
    Some(DataDirectory { field, rva: u32_at(headers, field)?, size: u32_at(headers, field + 4)? })
}
