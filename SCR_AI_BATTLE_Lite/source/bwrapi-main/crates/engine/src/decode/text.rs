//! Text the game keeps, as the game reads it for the screen: valid UTF-8 as it is, otherwise Korean code page 949 when every byte
//! fits it, otherwise Windows-1252. The code pages are read through the Windows API, so off Windows only valid UTF-8 decodes and any other text is empty.

use std::borrow::Cow;

#[cfg(windows)]
#[path = "text_windows.rs"]
mod legacy;

#[cfg(not(windows))]
mod legacy {
    pub fn decode(_: &[u8]) -> Option<String> {
        None
    }
}

/// The text up to the first NUL; empty when no code page reads it. UTF-8 cut short by the end of the game's field
/// reads up to its last whole character.
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = &bytes[..bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len())];
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(error) if error.error_len().is_none() && error.valid_up_to() > 0 => {
            Cow::Borrowed(std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default())
        }
        Err(_) => legacy::decode(bytes).map_or(Cow::Borrowed(""), Cow::Owned),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn utf8_cut_inside_a_character_keeps_the_whole_characters_before_it() {
        let title = "한글 지도".as_bytes();
        assert_eq!(super::decode(&title[..title.len() - 1]), "한글 지");
    }
}
