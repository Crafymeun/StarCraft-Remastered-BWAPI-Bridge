use windows_sys::Win32::Globalization::{MultiByteToWideChar, MB_ERR_INVALID_CHARS};

const KOREAN: u32 = 949;
const WESTERN: u32 = 1252;
const RIGHT_QUOTE_BYTE: u8 = 0x92;

pub fn decode(bytes: &[u8]) -> Option<String> {
    korean(bytes).or_else(|| convert(WESTERN, bytes))
}

fn convert(code_page: u32, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    let length = i32::try_from(bytes.len()).ok()?;
    let call =
        |output: *mut u16, capacity: i32| unsafe { MultiByteToWideChar(code_page, MB_ERR_INVALID_CHARS, bytes.as_ptr(), length, output, capacity) };
    let wide = usize::try_from(call(std::ptr::null_mut(), 0)).ok().filter(|wide| *wide != 0)?;
    let mut text = vec![0u16; wide];
    call(text.as_mut_ptr(), wide as i32);
    String::from_utf16(&text).ok()
}

/// The game takes byte 0x92 for a right quote, and any other byte from 0x80 up only as the lead of a pair.
fn korean(bytes: &[u8]) -> Option<String> {
    let mut text = String::new();
    let mut run = 0;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            0..=0x7f => at += 1,
            RIGHT_QUOTE_BYTE => {
                text.push_str(&convert(KOREAN, &bytes[run..at])?);
                text.push('\u{2019}');
                at += 1;
                run = at;
            }
            0x81..=0xfe if matches!(bytes.get(at + 1), Some(0x41..=0xfe)) => at += 2,
            _ => return None,
        }
    }
    text.push_str(&convert(KOREAN, &bytes[run..])?);
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::decode;
    use crate::tables::Forces;

    #[test]
    fn a_pair_in_code_page_949_reads_as_korean() {
        assert_eq!(decode(b"\xb5\xa8\xc5\xb8 \xba\xd0\xb4\xeb").as_deref(), Some("델타 분대"));
    }

    #[test]
    fn byte_0x92_is_a_right_quote_beside_korean_text() {
        assert_eq!(decode(b"\xb5\xa8\x92s").as_deref(), Some("델\u{2019}s"));
    }

    #[test]
    fn a_bad_pair_reads_as_windows_1252() {
        assert_eq!(decode(b"caf\xe9").as_deref(), Some("café"));
        assert_eq!(decode(b"\xb5\x20x").as_deref(), Some("\u{b5} x"));
    }

    #[test]
    fn game_text_keeps_every_character_however_long_its_utf8() {
        let mut forces = Forces::default();
        let cell = forces.add_game_text(b"\xb5\xa8\xc5\xb8 \xba\xd0\xb4\xeb \xb5\xa8\xc5\xb8 \xba\xd0\xb4\xeb \xb5\xa8\xc5\xb8 \xba\xd0\xb4\xeb");
        assert_eq!(forces.text_of(cell), "델타 분대 델타 분대 델타 분대");
    }
}
