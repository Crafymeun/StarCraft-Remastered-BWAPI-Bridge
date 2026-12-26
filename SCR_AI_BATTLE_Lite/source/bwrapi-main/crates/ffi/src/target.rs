use std::ffi::{c_char, CStr};

use super::{control_id, guarded, invalid, placeable_part, platform, write_sized, BwrSession, BwrStatus, Extensible, SHAPE_TARGETS, TARGET_BOXES};

abi_struct! {
    /// The rectangle of a target shapes are placed on at the last screen update, from `bwr_target_read`: in render
    /// pixels (the pixels `BWR_RESOLUTION_RENDER` lists count) and in game screen pixels (the pixels
    /// `BWR_RESOLUTION_GAME` lists count), each from the top left. The right and bottom edges are past the rectangle.
    #[repr(C)]
    pub struct BwrTargetRect {
        /// The caller's `sizeof(BwrTargetRect)`, set before the call; the call sets it
        /// to the bytes it wrote (see `bwr_abi_version`).
        pub size: u32,
        /// 1 when the target showed in that update; 0 when it did not (a unit dead, carried, out
        /// of sight; a part or a screen not shown), and then every edge is 0. A unit off the
        /// screen shows, with edges past the screen.
        pub shown: u32,
        /// The left edge in render pixels.
        pub render_left: f32,
        /// The top edge in render pixels.
        pub render_top: f32,
        /// The right edge in render pixels.
        pub render_right: f32,
        /// The bottom edge in render pixels.
        pub render_bottom: f32,
        /// The left edge in game screen pixels.
        pub game_left: f32,
        /// The top edge in game screen pixels.
        pub game_top: f32,
        /// The right edge in game screen pixels.
        pub game_right: f32,
        /// The bottom edge in game screen pixels.
        pub game_bottom: f32,
    }
}

extensible!(BwrTargetRect, game_bottom);

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(offset_of!(BwrTargetRect, render_left) == 8 && offset_of!(BwrTargetRect, game_left) == 24 && size_of::<BwrTargetRect>() == 40);
};

export! {
    /// Writes to `*out_rect` (`BwrTargetRect`) the rectangle at the last screen update of the target `target`
    /// (`BWR_TARGET_*` but `NONE`) as a shape placed on it finds it: of a unit as `target_box` (`BWR_TARGET_BOX_*`) says,
    /// `id` its `target_id`, and `screen` the name of a control's menu screen (UTF-8, NUL-terminated; NULL for the other
    /// targets). A program that lays out its own interface around a target reads it here. The session's first call for a
    /// target starts its watch, and fails with `BWR_FAILED` until the game draws its next screen; from then on each call
    /// gives the last update's rectangle. A session watches every target it asked for, each until `bwr_target_unwatch`
    /// ends its watch or the session closes. Any thread may call. For a `bwr_open` session of another process
    /// the in-game DLL copies the rectangles into shared memory at each screen update.
    /// Fails with `BWR_INVALID` when `out_rect` is NULL, `out_rect->size` is below the `BwrTargetRect` of ABI 1.0, `target`
    /// or `target_box` is not one of their values or `NONE`, `id` of a `PART` is not one bit of a part shapes are placed
    /// on or of a `CONTROL` not -32768 to 32767, or `screen` is NULL for a `CONTROL` or not UTF-8; with `BWR_FAILED` as above; with `BWR_UNSUPPORTED` while
    /// `BWR_CAP_SCREEN_PARTS` is 0; and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `screen` is NULL or a NUL-terminated string; `out_rect` is valid for
    /// `out_rect->size` bytes, `size` set.
    pub unsafe extern "C" fn bwr_target_read(
        session: *mut BwrSession,
        #[csharp = "BwrShapeTarget target"] target: u32,
        #[csharp = "BwrTargetBox targetBox"] target_box: u32,
        id: u64,
        #[csharp = "string? screen"] screen: *const c_char,
        out_rect: *mut BwrTargetRect,
    ) -> BwrStatus {
        guarded(session, |session| {
            if out_rect.is_null() {
                return invalid(session, "out_rect is NULL");
            }
            if (out_rect.cast::<u32>().read_unaligned() as usize) < <BwrTargetRect as Extensible>::MIN_SIZE {
                return invalid(session, "BwrTargetRect.size is below the BwrTargetRect of ABI 1.0: set it to sizeof(BwrTargetRect)");
            }
            let key = match target_key(session, target, target_box, id, screen) {
                Ok(key) => key,
                Err(status) => return status,
            };
            let place = match platform::target_read(session, &key) {
                Ok(place) => place,
                Err(status) => return status,
            };
            let [render_left, render_top, render_right, render_bottom] = place.map_or([0.0; 4], |place| place.render);
            let [game_left, game_top, game_right, game_bottom] = place.map_or([0.0; 4], |place| place.game);
            let rect = BwrTargetRect {
                size: 0,
                shown: u32::from(place.is_some()),
                render_left,
                render_top,
                render_right,
                render_bottom,
                game_left,
                game_top,
                game_right,
                game_bottom,
            };
            if write_sized(out_rect, rect) {
                BwrStatus::Ok
            } else {
                invalid(session, "BwrTargetRect.size is below the BwrTargetRect of ABI 1.0: set it to sizeof(BwrTargetRect)")
            }
        })
    }
}

export! {
    /// Ends the session's watch of the target `bwr_target_read` started for the same `target`, `target_box`, `id` and
    /// `screen`: the in-game DLL stops working out its rectangle at each screen update, and the next `bwr_target_read`
    /// of it starts a new watch. Does nothing when the session does not watch it. Any thread may call.
    /// Fails with `BWR_INVALID` for the arguments `bwr_target_read` refuses, with `BWR_UNSUPPORTED` while
    /// `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `screen` is NULL or a NUL-terminated string.
    pub unsafe extern "C" fn bwr_target_unwatch(
        session: *mut BwrSession,
        #[csharp = "BwrShapeTarget target"] target: u32,
        #[csharp = "BwrTargetBox targetBox"] target_box: u32,
        id: u64,
        #[csharp = "string? screen"] screen: *const c_char,
    ) -> BwrStatus {
        guarded(session, |session| match target_key(session, target, target_box, id, screen) {
            Ok(key) => platform::target_unwatch(session, &key),
            Err(status) => status,
        })
    }
}

/// The target `bwr_target_read` and `bwr_target_unwatch` name; `Err` with the status of an argument they refuse.
///
/// # Safety
/// `screen` is NULL or a NUL-terminated string.
unsafe fn target_key(
    session: &mut BwrSession,
    target: u32,
    target_box: u32,
    id: u64,
    screen: *const c_char,
) -> Result<bwrapi_protocol::overlay::TargetKey, BwrStatus> {
    let kind = u8::try_from(target)
        .ok()
        .filter(|kind| *kind != named!(SHAPE_TARGETS, "NONE") && SHAPE_TARGETS.entries.iter().any(|(_, known)| known == kind));
    let Some(kind) = kind else {
        return Err(invalid(session, "target is not a BWR_TARGET_* value but NONE"));
    };
    let Some(unit_box) = u8::try_from(target_box).ok().filter(|known| TARGET_BOXES.entries.iter().any(|(_, value)| value == known)) else {
        return Err(invalid(session, "target_box is not a BWR_TARGET_BOX_* value"));
    };
    if kind == named!(SHAPE_TARGETS, "PART") && !placeable_part(id) {
        return Err(invalid(session, "id of a target PART is not one BWR_PART_* bit of a part shapes are placed on"));
    }
    if kind == named!(SHAPE_TARGETS, "CONTROL") && !control_id(id) {
        return Err(invalid(session, "id of a target CONTROL is not a control id, -32768 to 32767 as a signed 64-bit value"));
    }
    let name = match (kind == named!(SHAPE_TARGETS, "CONTROL"), screen.is_null()) {
        (true, true) => return Err(invalid(session, "screen is NULL for a target CONTROL")),
        (true, false) => match CStr::from_ptr(screen).to_str() {
            Ok(name) => name.to_owned(),
            Err(_) => return Err(invalid(session, "screen must be UTF-8")),
        },
        (false, _) => String::new(),
    };
    Ok(bwrapi_protocol::overlay::TargetKey { kind, target_box: unit_box, id, name })
}
