use super::Refusal;

pub(super) fn u16_from_i32(value: i32, name: Refusal) -> Result<u16, Refusal> {
    u16::try_from(value).map_err(|_| name)
}

pub(super) fn u16_from_u32(value: u32, name: Refusal) -> Result<u16, Refusal> {
    u16::try_from(value).map_err(|_| name)
}

pub(super) fn fit_u8(value: u32) -> Result<u8, Refusal> {
    u8::try_from(value).map_err(|_| Refusal::TypeRange8)
}

pub(super) fn fit_i16(value: i32, name: Refusal) -> Result<i16, Refusal> {
    i16::try_from(value).map_err(|_| name)
}
