use std::ffi::{c_char, CStr};

use super::{
    fail, guarded, hold_texts, invalid, platform, read_prefix, read_sized, refused_column, require_running, slice, status, write_prefix, BwrSession,
    BwrShape, BwrStatus, Extensible, DRAW_RESOLUTIONS,
};

constants! {
    /// `BwrFont.source` values: where a font's faces come from.
    /// - `SYSTEM`: The family installed in Windows that `name` names, in any of the languages it is named in, such as
    ///   `Segoe UI`; a weight or slant the family has no face of is simulated.
    /// - `GAME`: The faces of the game's TrueType font `game_font` (0 to 3, as `BwrShape.text_size` numbers the game's
    ///   fonts), read from the game's memory as it holds them now (see `bwr_game_font_read`). Each character is drawn
    ///   in the face the game draws it in: a Hangul character in face 1 when face 1 has it, else in the first face of
    ///   the game's order that has it, else in face 0, the face whose em `pixel_size` is; every other face is as big
    ///   beside face 0 as the game draws it, which sizes its faces by the height from their ascender to their
    ///   descender.
    /// - `GAME_DATA`: The first face of the font file of the game's data at the path `name` (TrueType or OpenType;
    ///   case and slash direction do not matter), such as `font/<file>.ttf`.
    pub const FONT_SOURCES: [(&str, u32); 3] = {
        use bwrapi_protocol::overlay::font_source::*;
        [("SYSTEM", SYSTEM), ("GAME", GAME), ("GAME_DATA", GAME_DATA)]
    };
}

abi_struct! {
    /// The font `bwr_font_set` sets.
    #[repr(C)]
    pub struct BwrFont {
        /// The caller's `sizeof(BwrFont)` (see `bwr_abi_version`).
        pub size: u32,
        /// `BWR_FONT_SOURCE_*`: where the font's faces come from.
        #[csharp = "BwrFontSource"]
        pub source: u32,
        /// `BWR_FONT_SOURCE_GAME`: the game's font, 0 to 3; 0 for the other sources.
        pub game_font: u32,
        /// The font's em in pixels of the list that draws it, above 0 and at most 2048.
        pub pixel_size: f32,
        /// 1 to 999: 400 regular, 700 bold; 0 is 400. The faces of the game and of its data are drawn bold from 600 on,
        /// simulated.
        pub weight: u32,
        /// 1 draws the font italic (simulated for the faces of the game and of its data), 0 upright.
        pub italic: u32,
        /// NUL-terminated UTF-8: the family for `BWR_FONT_SOURCE_SYSTEM`, the path for `BWR_FONT_SOURCE_GAME_DATA`;
        /// NULL for `BWR_FONT_SOURCE_GAME`.
        pub name: *const c_char,
    }
}

extensible!(BwrFont, name);

export! {
    /// Sets font `font` of `session` to `*spec` (`spec->size` set before the call, see `bwr_abi_version`). The text
    /// shapes of the session's lists whose `font` is the number draw in it from the next screen update on, with every
    /// size, outline, shadow and alignment a text shape takes. A character the font's faces lack is drawn in the
    /// installed font Windows takes for it in the user's language, scaled to the font; a character no installed font
    /// has is left out.
    ///
    /// A font of the game (`BWR_FONT_SOURCE_GAME`) is read from the game's memory at the call: the game may load other
    /// faces for its menus than for a match, so a program that wants the faces the game draws with
    /// now sets the font again when the stage changes. A font of the game's data is read from the game's install
    /// where it runs, never copied elsewhere.
    ///
    /// Setting a number again replaces its font in the shapes already drawn too; a NULL `spec` removes it, and closing
    /// the session removes all of its fonts. Every session has its own numbers. Font 0 is the game's own font and is
    /// not set. The call can be made on any thread. A `bwr_open` session of another process sets the font in its own
    /// process too, reading the game's memory and data the same way, where `bwr_text_size` measures it, and the
    /// in-game DLL sets the same font for the game.
    ///
    /// Fails with `BWR_INVALID` when `font` is 0, `spec->size` is below the `BwrFont` of ABI 1.0, `source` is not a
    /// `BWR_FONT_SOURCE_*` value, `game_font` is above 3 or not 0 for another source, `name` is NULL or not UTF-8
    /// for `SYSTEM` and `GAME_DATA` or not NULL for `GAME`, `pixel_size` is not above 0 and at most 2048, `weight` is
    /// above 999 or `italic` above 1; with `BWR_FAILED`, keeping the font the number had, when no family installed in
    /// Windows has the name (no other family is taken in its place: the program chooses another), the game's data
    /// holds no font file of the path or cannot be read, the game has not loaded `game_font` or its face 0 is empty or
    /// no font, or this Windows cannot load a font from memory (before Windows 10 1703); with `BWR_UNSUPPORTED` for a
    /// `bwr_open_self` session in a process that runs no frame hook and when DirectWrite 2 (Windows 8.1 and later)
    /// cannot be loaded; and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `spec` is NULL or valid for the reads its `size` names, and its
    /// `name` NULL or a NUL-terminated string.
    pub unsafe extern "C" fn bwr_font_set(session: *mut BwrSession, font: u32, #[csharp = "BwrFont* spec"] spec: *const BwrFont) -> BwrStatus {
        guarded(session, |session| {
            if font == 0 {
                return invalid(session, "font 0 is the game's font: number the fonts from 1");
            }
            if spec.is_null() {
                return platform::font_set(session, font, None);
            }
            let Some(spec) = read_sized(spec) else {
                return invalid(session, "BwrFont.size is below the BwrFont of ABI 1.0: set it to sizeof(BwrFont)");
            };
            match font_entry(font, &spec) {
                Ok(entry) => platform::font_set(session, font, Some(entry)),
                Err(reason) => invalid(session, reason),
            }
        })
    }
}

/// The font `spec` describes for font `number`, or why `bwr_font_set` refuses it.
///
/// # Safety
/// `spec.name` is NULL or a NUL-terminated string.
unsafe fn font_entry(number: u32, spec: &BwrFont) -> Result<bwrapi_protocol::overlay::FontEntry, &'static str> {
    use bwrapi_protocol::overlay::{font_source, FontEntry};
    let name = (!spec.name.is_null()).then(|| CStr::from_ptr(spec.name).to_str());
    let name = match (spec.source, name) {
        (font_source::GAME, None) if spec.game_font <= 3 => String::new(),
        (font_source::GAME, Some(_)) => return Err("BwrFont.name is NULL for BWR_FONT_SOURCE_GAME"),
        (font_source::GAME, None) => return Err("BwrFont.game_font is 0 to 3"),
        (font_source::SYSTEM | font_source::GAME_DATA, _) if spec.game_font != 0 => {
            return Err("BwrFont.game_font is 0 but for BWR_FONT_SOURCE_GAME")
        }
        (font_source::SYSTEM | font_source::GAME_DATA, Some(Ok(name))) => name.to_owned(),
        (font_source::SYSTEM | font_source::GAME_DATA, _) => return Err("BwrFont.name is a UTF-8 family or path"),
        _ => return Err("BwrFont.source is not a BWR_FONT_SOURCE_* value"),
    };
    if !(spec.pixel_size > 0.0 && spec.pixel_size <= FONT_SIZE_LIMIT) {
        return Err("BwrFont.pixel_size is above 0 and at most 2048");
    }
    if spec.weight > 999 {
        return Err("BwrFont.weight is 1 to 999, or 0 for 400");
    }
    if spec.italic > 1 {
        return Err("BwrFont.italic is 0 or 1");
    }
    let weight = if spec.weight == 0 { 400 } else { spec.weight };
    Ok(FontEntry { number, source: spec.source, game_font: spec.game_font, size: spec.pixel_size, weight, italic: spec.italic == 1, name })
}

abi_struct! {
    /// One face of a game font, from `bwr_game_font_read`. An element of the array `bwr_game_font_read` fills, whose
    /// `row_size` is its size.
    #[repr(C)]
    pub struct BwrGameFace {
        /// The face's place in the game font: 0 Latin, 1 Korean, 2 Chinese, 3 Japanese, 4 Traditional Chinese.
        pub face: u32,
        /// The face's place in the order the game tries the faces in for a character, 0 first; `UINT32_MAX` for a face
        /// the order leaves out (the game still takes face 1 first for Hangul and face 0 when no face of the order has
        /// a character).
        pub rank: u32,
        /// The bytes of the face's font file in the game's memory, to the end of its last table.
        pub bytes: u32,
        /// The bytes of `family`, without its NUL.
        pub family_bytes: u32,
        /// NUL-terminated UTF-8 family name of the face, from its font file's names (the US English Windows name
        /// first); empty when the file names none. The session holds it until its next `bwr_game_font_read` or
        /// `bwr_close`.
        #[abi(text)]
        pub family: *const u8,
    }
}

extensible!(BwrGameFace, family);

export! {
    /// Reads the faces of the game's TrueType font `game_font` (0 to 3, as `BwrShape.text_size` numbers the game's
    /// fonts) into `rows`, one `BwrGameFace` each: the faces in the order the game tries them for a character, then the
    /// faces the order leaves out by their place. Only faces that hold a font file are listed. `BWR_FONT_SOURCE_GAME`
    /// of `bwr_font_set` draws in these faces. The rows are `row_size` bytes apart, the program's
    /// `sizeof(BwrGameFace)` (see `bwr_abi_version`). At most `capacity` rows are written, and `*out_count` is the
    /// number of rows there are, so a call with `capacity` 0 sizes the buffer; `rows` may be NULL when `capacity` is
    /// 0. The game loads its fonts as it starts and may load other faces between its menus and a match, so the rows
    /// may change between two calls. It reads the game's memory, so it works from any process and for a game that
    /// runs no in-game DLL; `*out_count` is 0 while the game has not loaded the font.
    ///
    /// Fails with `BWR_INVALID` for a NULL `out_count`, a `game_font` above 3, a NULL `rows` with a `capacity` above 0
    /// or a `row_size` below the `BwrGameFace` of ABI 1.0, and with `BWR_GONE` when the process exited.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `rows` is valid for `capacity` rows of `row_size` bytes;
    /// `out_count` is valid for one write.
    pub unsafe extern "C" fn bwr_game_font_read(
        session: *mut BwrSession,
        game_font: u32,
        #[csharp = "BwrGameFace* rows"] rows: *mut BwrGameFace,
        capacity: u32,
        row_size: u32,
        out_count: *mut u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if out_count.is_null() {
                return invalid(session, "out_count is NULL");
            }
            *out_count = 0;
            if game_font > 3 {
                return invalid(session, "game_font is 0 to 3");
            }
            if rows.is_null() && capacity != 0 {
                return invalid(session, "rows is NULL");
            }
            let row_size = row_size as usize;
            if capacity != 0 && row_size < BwrGameFace::MIN_SIZE {
                return invalid(session, "row_size is below the BwrGameFace of ABI 1.0: pass sizeof(BwrGameFace)");
            }
            if let Err(status) = require_running(session) {
                return status;
            }
            let faces = match session.engine.game_faces(game_font as usize) {
                Ok(faces) => faces,
                Err(error) => return fail(session, status(&error), error),
            };
            let shown = &faces[..faces.len().min(capacity as usize)];
            let names = hold_texts(&mut session.face_text, shown.iter().map(|face| face.family.as_deref().unwrap_or_default()));
            for (index, (face, (family, family_bytes))) in shown.iter().zip(names).enumerate() {
                let rank = face.rank.map_or(u32::MAX, |rank| rank as u32);
                let row = BwrGameFace { face: face.face as u32, rank, bytes: face.bytes as u32, family_bytes, family };
                write_prefix(rows.cast::<u8>().add(index * row_size), row_size, &row);
            }
            *out_count = faces.len() as u32;
            BwrStatus::Ok
        })
    }
}

const FONT_SIZE_LIMIT: f32 = 2048.0;

export! {
    /// Measures `text`, `text_bytes` bytes of UTF-8 that need no NUL (as `BwrDrawList.text` is), as the text shape
    /// `shape` draws it in a list of `resolution` (`BWR_RESOLUTION_*`), and writes its width to `*out_width` and its
    /// height to `*out_height`, in that resolution's pixels. `shape_size` is the caller's `sizeof(BwrShape)` (see
    /// `bwr_abi_version`); the shape's place, kind, color and `data_*` are not read, its other columns are checked as
    /// `bwr_draw` checks them. A box of the size so stands behind
    /// the text with no gap.
    ///
    /// In a font of `bwr_font_set` (`font` above 0) the text is measured as the shape lays it out: its lines wrapped at
    /// `wrap_width` and cut to `max_lines`, the room of `letter_gap` and `line_gap` added. The width is that of the
    /// widest line without its spaces at the end, the height the lines' count times the font's line height plus the
    /// gaps between them, both rounded up and no less than 0; the outline and the shadow reach beyond them. An empty
    /// text is one line high. The call can be made on any thread.
    ///
    /// In the game's fonts (`font` 0, `text_size` 0 to 3) the width is that of the widest line and the height the
    /// lines' count times a line's height: the codes that color or align the text take no width, a newline starts a
    /// line, and an empty text is one line high. Each list measures in the fonts it draws in (see `BwrShape`): a `GAME`
    /// list measures characters up to U+00FF in the game's bitmap font and the others in its TrueType font, all of them
    /// in the TrueType font while the bitmap fonts cannot be read, and a `RENDER` list every character in the TrueType
    /// font; a tab is twice the widest character of the bitmap font, or four spaces of the TrueType font. The game's
    /// font functions run, so this call is made on the game's thread only: from a frame, loop or input callback.
    ///
    /// A `bwr_open` session of another process measures in its fonts of `bwr_font_set` in its own process, without
    /// asking the game. It cannot measure in the game's fonts, which only the game's own functions on its thread measure.
    ///
    /// Fails with `BWR_INVALID` when `shape` is NULL, `shape_size` is below the `BwrShape` of ABI 1.0, a column of the
    /// shape holds a value `bwr_draw` refuses, the session has no font of the shape's `font`, `text` is NULL with a
    /// `text_bytes` above 0, `resolution` is not a `BWR_RESOLUTION_*` value, an out pointer is NULL or a call in the
    /// game's fonts is made on another thread; with `BWR_FAILED` for the game's fonts in `BWR_RESOLUTION_RENDER` before
    /// the game's first screen update has told the size it renders at (`Viewport.render_width`); with
    /// `BWR_UNSUPPORTED` for a `bwr_open` session in the game's fonts and for a `bwr_open_self` session in a process
    /// that runs no frame hook; and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `shape` is NULL or holds `shape_size` bytes; `text` is NULL or holds
    /// `text_bytes` bytes; `out_width` and `out_height` are valid for one write each.
    pub unsafe extern "C" fn bwr_text_size(
        session: *mut BwrSession,
        shape: *const BwrShape,
        shape_size: u32,
        text: *const c_char,
        text_bytes: u32,
        resolution: u32,
        out_width: *mut i32,
        out_height: *mut i32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if shape.is_null() {
                return invalid(session, "shape is NULL");
            }
            let Some(shape) = read_prefix::<BwrShape>(shape.cast(), shape_size as usize) else {
                return invalid(session, "shape_size is below the BwrShape of ABI 1.0: set it to sizeof(BwrShape)");
            };
            if let Some(reason) = refused_column(&shape, false) {
                return invalid(session, &format!("shape.{reason}"));
            }
            if text.is_null() && text_bytes != 0 {
                return invalid(session, "text is NULL with a text_bytes above 0");
            }
            if !DRAW_RESOLUTIONS.entries.iter().any(|(_, value)| *value == resolution) {
                return invalid(session, "resolution is not a BWR_RESOLUTION_* value");
            }
            if out_width.is_null() || out_height.is_null() {
                return invalid(session, "out_width and out_height must not be NULL");
            }
            match platform::text_size(session, &shape, slice(text.cast::<u8>(), text_bytes as usize), resolution) {
                Ok((width, height)) => {
                    *out_width = width;
                    *out_height = height;
                    BwrStatus::Ok
                }
                Err(status) => status,
            }
        })
    }
}
