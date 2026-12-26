//! Little-endian fields of a byte slice: `get_*` return `None` past the end, the others index and panic.

pub(crate) fn get_u16(raw: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(raw.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

pub(crate) fn get_u32(raw: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(raw.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub(crate) fn get_i32(raw: &[u8], at: usize) -> Option<i32> {
    get_u32(raw, at).map(|value| value as i32)
}

pub(crate) fn u16_at(raw: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([raw[at], raw[at + 1]])
}

pub(crate) fn i16_at(raw: &[u8], at: usize) -> i16 {
    u16_at(raw, at) as i16
}

pub(crate) fn u32_at(raw: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(raw[at..at + 4].try_into().unwrap())
}

pub(crate) fn i32_at(raw: &[u8], at: usize) -> i32 {
    u32_at(raw, at) as i32
}
