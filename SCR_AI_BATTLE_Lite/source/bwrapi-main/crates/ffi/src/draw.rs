use super::{
    elements, guarded, invalid, platform, read_sized, slice, BwrSession, BwrShape, BwrStatus, DRAW_LAYERS, EASES, SHAPE_COORDINATES, SHAPE_KINDS,
    SHAPE_TARGETS, TARGET_BOXES, TARGET_EDGES, TEXT_ALIGNS, TEXT_VALIGNS, WAVES,
};

constants! {
    /// `BwrDrawList.resolution` values: the pixels the list's Screen, Mouse and map anchor coordinates and its lengths count.
    /// - `GAME`: The 480 rows of the game screen (`Viewport.screen_width` by `screen_height`), which the window stretches: BWAPI's shapes, drawn pixel for pixel as BWAPI draws them.
    /// - `RENDER`: The pixels the game renders the screen in (`Viewport.render_width` by `render_height`): every shape is drawn by the game's renderer at that resolution, in the list's order, each blended over what lies below it by its alpha; text in the game's fonts goes above the other shapes of every list (see `BwrShape`).
    pub const DRAW_RESOLUTIONS: [(&str, u32); 2] = {
        use bwrapi_protocol::draw::resolution::*;
        [("GAME", GAME), ("RENDER", RENDER)]
    };
}
constants! {
    /// `BwrDrawList.colors` values, what `BwrShape.color` holds.
    /// - `RGBA`: Color bytes R, G, B, A in memory order, the alpha not multiplied into the colors (straight alpha). A text starts in its shape's `color`, or in the game's default text color when `color` is 0; a color code in the text switches to that code's entry of `text_colors`, or to the color the game gives the code when the entry is 0.
    /// - `PALETTE`: The low byte is an index of the game's current palette, as BWAPI's colors are; text takes the game's own text colors and `text_colors` is ignored.
    pub const DRAW_COLORS: [(&str, u32); 2] = [("RGBA", 0), ("PALETTE", 1)];
}

abi_struct! {
    /// The shapes [`bwr_draw`] draws, in drawing order, their text, what their
    /// colors hold, and for RGBA colors the color of each text color code
    /// (BWAPI's Text codes).
    #[repr(C)]
    pub struct BwrDrawList {
        /// The caller's `sizeof(BwrDrawList)` (see `bwr_abi_version`).
        pub size: u32,
        /// Shapes at `shapes`.
        pub count: u32,
        /// The shapes, in drawing order, `shape_size` bytes apart.
        pub shapes: *const BwrShape,
        /// UTF-8 bytes the text shapes point into; need not be NUL-terminated.
        #[abi(text)]
        pub text: *const u8,
        /// RGBA pixel bytes the image shapes point into, whatever `colors` is.
        pub pixels: *const u8,
        /// The caller's `sizeof(BwrShape)` (see `bwr_abi_version`).
        pub shape_size: u32,
        /// Bytes at `text`.
        pub text_bytes: u32,
        /// Bytes at `pixels`.
        pub pixel_bytes: u32,
        /// `BWR_COLORS_*`.
        #[csharp = "BwrDrawColors"]
        pub colors: u32,
        /// RGBA colors: the RGBA of each text color code, 0 for the color the
        /// game gives the code; the glyph pixels of a bitmap font are shaded
        /// from it as the game shades its white text.
        pub text_colors: [u32; 32],
        /// `BWR_RESOLUTION_*`.
        #[csharp = "BwrDrawResolution"]
        pub resolution: u32,
        /// 0.
        pub reserved: u32,
    }
}

export! {
    /// Draws `list` into the game screen on `session`: every screen update the game draws until the session's next call
    /// shows the list, above the game screen and its console and below the cursor. The list is copied before the call
    /// returns; `NULL` or an empty list draws nothing and takes the session's shapes off at once, keyed ones without
    /// their exit.
    ///
    /// A `bwr_open` session of another process hands its list whole to the game's in-game DLL in shared memory: a thread
    /// of the DLL takes it as it comes, reads it as this call reads it, and draws it with the lists of the game's own
    /// sessions by the same rules, so a screen update shows the earlier list or the new one, never a part. That session's
    /// list, images, fonts, hidden parts, filter and input capture end when it closes or its process ends.
    ///
    /// A session's list replaces only its own earlier list: the lists of the other sessions (the BWAPI server's among
    /// them) are drawn too, and closing the session ends its list. All lists are drawn in three layers,
    /// each holding the lists in the order the sessions first drew: at the bottom the shapes of `BWR_RESOLUTION_GAME`
    /// lists drawn pixel for pixel, with their text in the bitmap fonts; above them the sprites and the text in fonts of
    /// `bwr_font_set` of every list and the shapes of `BWR_RESOLUTION_RENDER` lists; at the top the text in the game's
    /// TrueType font of every list. The shapes stay
    /// until the session's next call, over the menus and after the match too. A game whose screen updates are off
    /// (`BWR_COMMAND_SET_GUI` with `x` 0) draws nothing until they are on again.
    ///
    /// Fails with `BWR_INVALID`, naming the shape and its column, when `shapes` is NULL with a `count` above 0, a shape's
    /// `kind` is not a `BWR_SHAPE_*` value, its `coordinates` not a `BWR_COORDINATES_*` value (but for an `OPACITY`
    /// shape, which has no place), its `solid` above 1, its `text_size` above 3, its `align`, `valign`, `ease` or
    /// `wave` not a `BWR_ALIGN_*`, `BWR_VALIGN_*`, `BWR_EASE_*` or `BWR_WAVE_*` value, its `enter_scale` or
    /// `pulse_scale` below -100, an angle of it or its `spin` not a finite number, or a column it does not read not 0
    /// (see `BwrShape`), a
    /// text shape names bytes outside the text, an image shape names bytes outside the pixels or has an `extra1` or
    /// `extra2` of 0 or less or a `data_len` other than `extra1 * extra2 * 4`, `colors` is not a `BWR_COLORS_*` value,
    /// `resolution` is not a `BWR_RESOLUTION_*` value, `reserved` is not 0 or `shape_size` is below the `BwrShape` of
    /// ABI 1.0; with `BWR_FAILED`, keeping the session's earlier list, when the memory cannot hold a copy of the list's
    /// pixels; with `BWR_NO_DLL` for a `bwr_open` session on a game that runs no in-game DLL; and with `BWR_UNSUPPORTED`
    /// for a `bwr_open_self` session in a process that runs no frame hook. Any number of sessions draw on a game.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `list` is NULL or holds
    /// `count` shapes, `text_bytes` bytes of text and `pixel_bytes` bytes of
    /// pixels.
    pub unsafe extern "C" fn bwr_draw(session: *mut BwrSession, list: *const BwrDrawList) -> BwrStatus {
        guarded(session, |session| match checked_list(list) {
            Ok(checked) => platform::draw(session, list, &checked),
            Err(reason) => invalid(session, &reason),
        })
    }
}

/// A list `bwr_draw` takes: its shapes as this DLL's own, and the bytes they point into. Other systems draw none.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct CheckedList<'a> {
    pub(crate) shapes: std::borrow::Cow<'a, [BwrShape]>,
    pub(crate) text: &'a [u8],
    pub(crate) pixels: &'a [u8],
    pub(crate) colors: u32,
    pub(crate) resolution: u32,
    pub(crate) text_colors: [u32; 32],
}

/// The list at `list` as `bwr_draw` takes it, or why it refuses it; the in-game DLL reads the lists of other processes
/// with it too.
///
/// # Safety
/// `list` is NULL or holds `count` shapes, `text_bytes` bytes of text and `pixel_bytes` bytes of pixels, alive for `'a`.
pub(crate) unsafe fn checked_list<'a>(list: *const BwrDrawList) -> Result<CheckedList<'a>, String> {
    let list = if list.is_null() { None } else { Some(read_sized(list)) };
    match list {
        None => Ok(CheckedList { shapes: std::borrow::Cow::Borrowed(&[]), text: &[], pixels: &[], colors: 0, resolution: 0, text_colors: [0; 32] }),
        Some(None) => Err("BwrDrawList.size is below the BwrDrawList of ABI 1.0".to_owned()),
        Some(Some(list)) if !DRAW_COLORS.entries.iter().any(|(_, value)| *value == list.colors) => {
            Err("BwrDrawList.colors is not a BWR_COLORS_* value".to_owned())
        }
        Some(Some(list)) if !DRAW_RESOLUTIONS.entries.iter().any(|(_, value)| *value == list.resolution) => {
            Err("BwrDrawList.resolution is not a BWR_RESOLUTION_* value".to_owned())
        }
        Some(Some(list)) if list.reserved != 0 => Err("BwrDrawList.reserved is not 0".to_owned()),
        Some(Some(list)) if list.shapes.is_null() && list.count != 0 => Err("BwrDrawList.shapes is NULL with a count above 0".to_owned()),
        Some(Some(list)) => {
            let Some(shapes) = elements::<BwrShape>(list.shapes.cast(), list.count, list.shape_size) else {
                return Err("BwrDrawList.shape_size is below the BwrShape of ABI 1.0: set it to sizeof(BwrShape)".to_owned());
            };
            if let Some(reason) = shapes.iter().enumerate().find_map(|(index, shape)| refused_shape(index, shape)) {
                return Err(reason);
            }
            let (text, pixels) = (slice(list.text, list.text_bytes as usize), slice(list.pixels, list.pixel_bytes as usize));
            if let Some(reason) = refused_name(&shapes, text) {
                return Err(reason);
            }
            Ok(CheckedList { shapes, text, pixels, colors: list.colors, resolution: list.resolution, text_colors: list.text_colors })
        }
    }
}

export! {
    /// Waits up to `timeout_ms` milliseconds for the game to draw a screen update this call has not yet returned for,
    /// and writes the game's count of screen updates to `*out_count`. The first call on a session waits for the next
    /// update. A `bwr_open` session of another process, which no render callback reaches, draws in step with the
    /// screen this way: it waits, then draws its list for the next update. The game does not wait for the session, and
    /// updates that come while it does not wait are counted, not queued.
    ///
    /// Fails with `BWR_TIMEOUT` when no update came in the time, with `BWR_INVALID` for a NULL `out_count` and on the
    /// game thread (which draws the updates), and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out_count` is valid for one write.
    pub unsafe extern "C" fn bwr_render_wait(session: *mut BwrSession, timeout_ms: u32, out_count: *mut u64) -> BwrStatus {
        guarded(session, |session| {
            if out_count.is_null() {
                return invalid(session, "out_count is NULL");
            }
            *out_count = 0;
            match platform::render_wait(session, std::time::Duration::from_millis(u64::from(timeout_ms))) {
                Ok(count) => {
                    *out_count = count;
                    BwrStatus::Ok
                }
                Err(status) => status,
            }
        })
    }
}

/// Why `shape`, the `index`th of a list, cannot be drawn; `None` when it can.
fn refused_shape(index: usize, shape: &BwrShape) -> Option<String> {
    refused_column(shape, true).map(|reason| format!("BwrDrawList.shapes[{index}].{reason}"))
}

/// The column of `shape` that holds a value it cannot take, and why; its kind and its place only when it is `placed`.
pub(crate) fn refused_column(shape: &BwrShape, placed: bool) -> Option<String> {
    let known = |table: &[(&str, u8)], value: u8| table.iter().any(|(_, known)| *known == value);
    let opacity = shape.kind == named!(SHAPE_KINDS, "OPACITY");
    let on_target = shape.target != named!(SHAPE_TARGETS, "NONE");
    let edges = TARGET_EDGES.entries.iter().fold(0, |mask, (_, bit)| mask | bit);
    let by_unit = shape.layer == named!(DRAW_LAYERS, "UNDER_UNIT") || shape.layer == named!(DRAW_LAYERS, "OVER_UNIT");
    let reason = if placed && !known(&SHAPE_KINDS.entries, shape.kind) {
        "kind is not a BWR_SHAPE_* value"
    } else if placed && !opacity && !on_target && !known(&SHAPE_COORDINATES.entries, shape.coordinates) {
        "coordinates is not a BWR_COORDINATES_* value"
    } else if !known(&SHAPE_TARGETS.entries, shape.target) {
        "target is not a BWR_TARGET_* value"
    } else if !known(&TARGET_BOXES.entries, shape.target_box) {
        "target_box is not a BWR_TARGET_BOX_* value"
    } else if shape.target_edge & !edges != 0 {
        "target_edge has a bit no BWR_TARGET_EDGE_* sets"
    } else if !known(&DRAW_LAYERS.entries, shape.layer) {
        "layer is not a BWR_LAYER_* value"
    } else if by_unit && shape.target != named!(SHAPE_TARGETS, "UNIT") {
        "layer UNDER_UNIT or OVER_UNIT needs a target UNIT"
    } else if shape.target == named!(SHAPE_TARGETS, "PART") && !placeable_part(shape.target_id) {
        "target_id of a target PART is not one BWR_PART_* bit of a part shapes are placed on"
    } else if shape.target == named!(SHAPE_TARGETS, "CONTROL") && !control_id(shape.target_id) {
        "target_id of a target CONTROL is not a control id, -32768 to 32767 as a signed 64-bit value"
    } else if shape.solid > 1 {
        "solid is above 1"
    } else if shape.text_size > 3 {
        "text_size is above 3"
    } else if !known(&TEXT_ALIGNS.entries, shape.align) {
        "align is not a BWR_ALIGN_* value"
    } else if !known(&TEXT_VALIGNS.entries, shape.valign) {
        "valign is not a BWR_VALIGN_* value"
    } else if !known(&EASES.entries, shape.ease) {
        "ease is not a BWR_EASE_* value"
    } else if !known(&WAVES.entries, shape.wave) {
        "wave is not a BWR_WAVE_* value"
    } else if shape.enter_scale < -100 {
        "enter_scale is below -100"
    } else if shape.pulse_scale < -100 {
        "pulse_scale is below -100"
    } else if let Some(name) = [
        ("rotation", shape.rotation),
        ("angle", shape.angle),
        ("arc_start", shape.arc_start),
        ("arc_sweep", shape.arc_sweep),
        ("target_x", shape.target_x),
        ("target_y", shape.target_y),
        ("span_x", shape.span_x),
        ("span_y", shape.span_y),
        ("spin", shape.spin),
    ]
    .into_iter()
    .find_map(|(name, value)| (!value.is_finite()).then_some(name))
    {
        return Some(format!("{name} is not a finite number"));
    } else if let Some(name) = unread_column(shape, placed) {
        return Some(format!("{name} is not 0, and a shape of this kind and place does not read it"));
    } else {
        return None;
    };
    Some(reason.to_owned())
}

/// The first column from `anchor_x` on that is not 0 though `shape` does not read it: one of another kind, a text's
/// columns of a font while `font` is 0, the motion of a shape without a `key`, and, when the shape is `placed`, a
/// column of a place it does not have.
fn unread_column(shape: &BwrShape, placed: bool) -> Option<&'static str> {
    use bwrapi_protocol::draw::{coordinates, shape_kind::*, target};
    let kind = if placed { shape.kind } else { TEXT };
    let of = |kinds: &[u8]| kinds.contains(&kind);
    let lines = of(&[BOX, TRIANGLE, CIRCLE, ELLIPSE, LINE]);
    let rounds = of(&[BOX, CIRCLE, ELLIPSE]);
    let font = kind == TEXT && shape.font != 0;
    let on = |targets: &[u8]| !placed || targets.contains(&shape.target);
    let any_target = !placed || shape.target != target::NONE;
    let anchored = !placed || (shape.target == target::NONE && shape.kind != OPACITY && shape.coordinates == coordinates::MAP_ANCHOR);
    let keyed = shape.key != 0;
    let zero = |value: f32| value == 0.0;
    [
        ("anchor_x", shape.anchor_x == 0, anchored),
        ("anchor_y", shape.anchor_y == 0, anchored),
        ("image", shape.image == 0, kind == SPRITE),
        ("source_x", shape.source_x == 0, kind == SPRITE),
        ("source_y", shape.source_y == 0, kind == SPRITE),
        ("source_width", shape.source_width == 0, kind == SPRITE),
        ("source_height", shape.source_height == 0, kind == SPRITE),
        ("slice", shape.slice == 0, of(&[IMAGE, SPRITE])),
        ("rotation", zero(shape.rotation), of(&[BOX, IMAGE, SPRITE]) || font),
        ("stroke", shape.stroke == 0, lines),
        ("radius", shape.radius == 0, kind == BOX),
        ("feather", shape.feather == 0, rounds),
        ("color2", shape.color2 == 0, lines),
        ("angle", zero(shape.angle), lines),
        ("dash", shape.dash == 0, lines),
        ("gap", shape.gap == 0, lines),
        ("arc_start", zero(shape.arc_start), of(&[CIRCLE, ELLIPSE])),
        ("arc_sweep", zero(shape.arc_sweep), of(&[CIRCLE, ELLIPSE])),
        ("font", shape.font == 0, kind == TEXT),
        ("outline", shape.outline == 0, font),
        ("outline_color", shape.outline_color == 0, font),
        ("shadow_x", shape.shadow_x == 0, font),
        ("shadow_y", shape.shadow_y == 0, font),
        ("shadow_blur", shape.shadow_blur == 0, font),
        ("shadow_color", shape.shadow_color == 0, font),
        ("wrap_width", shape.wrap_width == 0, font),
        ("line_gap", shape.line_gap == 0, font),
        ("letter_gap", shape.letter_gap == 0, font),
        ("align", shape.align == 0, font),
        ("valign", shape.valign == 0, font),
        ("max_lines", shape.max_lines == 0, font),
        ("target_box", shape.target_box == 0, on(&[target::UNIT])),
        ("target_edge", shape.target_edge == 0, any_target),
        ("target_id", shape.target_id == 0, on(&[target::UNIT, target::PART, target::CONTROL])),
        ("target_x", zero(shape.target_x), any_target),
        ("target_y", zero(shape.target_y), any_target),
        ("span_x", zero(shape.span_x), any_target),
        ("span_y", zero(shape.span_y), any_target),
        ("target_name_offset", shape.target_name_offset == 0, on(&[target::CONTROL])),
        ("target_name_len", shape.target_name_len == 0, on(&[target::CONTROL])),
        ("duration", shape.duration == 0, keyed),
        ("delay", shape.delay == 0, keyed),
        ("ease", shape.ease == 0, keyed),
        ("enter_alpha", shape.enter_alpha == 0, keyed),
        ("enter_scale", shape.enter_scale == 0, keyed),
        ("enter_x", shape.enter_x == 0, keyed),
        ("enter_y", shape.enter_y == 0, keyed),
        ("spin", zero(shape.spin), of(&[BOX, IMAGE, SPRITE, TEXT, CIRCLE, ELLIPSE])),
        ("backdrop_blur", shape.backdrop_blur == 0, rounds),
        ("backdrop_darken", shape.backdrop_darken == 0, rounds),
        ("backdrop_desaturate", shape.backdrop_desaturate == 0, rounds),
    ]
    .into_iter()
    .find_map(|(name, is_zero, read)| (!is_zero && !read).then_some(name))
}

/// Whether `id` is one bit of a console part or of the cursor.
pub(crate) fn placeable_part(id: u64) -> bool {
    u32::try_from(id).is_ok_and(|bit| bit.count_ones() == 1 && bit & bwrapi_protocol::scene::PLACEABLE != 0)
}

pub(crate) fn control_id(id: u64) -> bool {
    i16::try_from(id as i64).is_ok()
}

/// Why the `index`th of `shapes` names bytes outside `text` for the screen of its control, or no UTF-8.
fn refused_name(shapes: &[BwrShape], text: &[u8]) -> Option<String> {
    shapes.iter().enumerate().find_map(|(index, shape)| {
        if shape.target != named!(SHAPE_TARGETS, "CONTROL") {
            return None;
        }
        let start = shape.target_name_offset as usize;
        let name = start.checked_add(shape.target_name_len as usize).and_then(|end| text.get(start..end));
        match name.map(std::str::from_utf8) {
            Some(Ok(_)) => None,
            Some(Err(_)) => Some(format!("BwrDrawList.shapes[{index}].target_name_offset names bytes of the text that are not UTF-8")),
            None => Some(format!("BwrDrawList.shapes[{index}].target_name_offset and target_name_len name bytes outside the text")),
        }
    })
}

extensible!(BwrDrawList, reserved);
