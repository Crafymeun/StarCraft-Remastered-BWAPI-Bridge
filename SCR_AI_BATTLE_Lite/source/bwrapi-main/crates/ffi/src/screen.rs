use super::{control_id, elements, guarded, invalid, platform, slice, write_sized, BwrSession, BwrStatus, Extensible, SHAPE_TARGETS};

constants! {
    /// `bwr_filter_set` kinds.
    /// - `NONE`: No filter; clears the session's filter.
    /// - `TINT`: A translucent color over the whole screen: `values` are red, green, blue and alpha, each 0 to 1, and the alpha is scaled by `strength` (all four 0 or missing is opaque black).
    /// - `SCANLINE`: Every second row of the window darkened, black at `strength` alpha.
    /// - `VIGNETTE`: The screen darkened toward its corners, black at up to `strength` alpha.
    pub const FILTER_KINDS: [(&str, u32); 4] = {
        use bwrapi_protocol::draw::filter_kind::*;
        [("NONE", 0), ("TINT", TINT), ("SCANLINE", SCANLINE), ("VIGNETTE", VIGNETTE)]
    };
}
pub(crate) use bwrapi_protocol::draw::FILTER_PARAMS;

constants! {
    /// Parts of the game's screen, a bit each, OR them to give several. `bwr_ui_hide` takes them, a `BwrTint` picks what it reaches by them, and a `BWR_TARGET_PART` shape or tint names one.
    /// - `WORLD`: The game's own world (terrain, units, sprites, fog); what is hidden shows black.
    /// - `HUD`: The game's own on-screen interface (console, minimap, command card, portrait, resource bar and its text). The world, the overlay and the cursor stay. The console's place stays dark unless `bwr_world_height` draws the world behind it.
    /// - `MINIMAP`: The minimap, its black ground and its buttons; its place shows what is under it, the console frame or, with
    ///   `bwr_world_height`, the world. The game still takes the clicks there as the minimap's.
    /// - `PORTRAIT`: The selected unit's portrait.
    /// - `UNIT_INFO`: The selected units' name, wireframe, hit points and counts in the console's middle.
    /// - `COMMAND_CARD`: The command buttons; the console art of their slots stays.
    /// - `MENU_BUTTON`: The console's menu button.
    /// - `RESOURCES`: The minerals, gas and supply at the top right.
    /// - `SCOREBOARD`: The list at the top left the game shows in some modes.
    /// - `CHAT_INPUT`: The line a player types a message into.
    /// - `CONSOLE_FRAME`: The console's own art, the frame around the minimap, the unit information, the portrait and
    ///   the command card, the background of the unit information and the boxes above it (the game time).
    /// - `CURSOR`: The game's cursor. A program that draws its own cursor in `BWR_COORDINATES_MOUSE` shapes keeps the
    ///   point the game clicks at: the mouse point of the same screen update.
    /// - `SHADOWS`: The shadows of units and buildings.
    /// - `SELECTION_CIRCLES`: The circles under selected units.
    /// - `HEALTH_BARS`: The bars under selected units.
    /// - `TEXT`: The game's own text on the screen (console, resources, menus).
    /// - `MINIMAP_TERRAIN`: The minimap's black ground, terrain, creep, the fog and the unexplored black the game draws into the map's picture, and the lines along the map's edges.
    /// - `MINIMAP_UNITS`: The dots of units and buildings on the minimap, all in one picture the game redraws about once a
    ///   second: their color and size are the game's. A program that draws its own dots in `BWR_TARGET_MINIMAP` shapes
    ///   picks both.
    /// - `MINIMAP_ALERTS`: The pings and the flashes of units under attack on the minimap.
    /// - `MINIMAP_VIEW`: The outline of the part of the map the screen shows.
    ///
    /// The console dialogs (`MINIMAP` to `CHAT_INPUT`) are hidden as the game hides a dialog, by its visible flag, which
    /// is given back once no session hides it; opening and closing the game menu keeps them hidden, and a dialog the
    /// game makes again (a new match) is hidden again at the next screen update. A hidden dialog's place still takes
    /// the player's clicks: a click where the hidden menu button is opens the game menu.
    pub const PART_BITS: [(&str, u32); 20] = {
        use bwrapi_protocol::scene::*;
        [
            ("WORLD", WORLD),
            ("HUD", HUD),
            ("MINIMAP", MINIMAP),
            ("PORTRAIT", PORTRAIT),
            ("UNIT_INFO", UNIT_INFO),
            ("COMMAND_CARD", COMMAND_CARD),
            ("MENU_BUTTON", MENU_BUTTON),
            ("RESOURCES", RESOURCES),
            ("SCOREBOARD", SCOREBOARD),
            ("CHAT_INPUT", CHAT_INPUT),
            ("CONSOLE_FRAME", CONSOLE_FRAME),
            ("CURSOR", CURSOR),
            ("SHADOWS", SHADOWS),
            ("SELECTION_CIRCLES", SELECTION_CIRCLES),
            ("HEALTH_BARS", HEALTH_BARS),
            ("TEXT", TEXT),
            ("MINIMAP_TERRAIN", MINIMAP_TERRAIN),
            ("MINIMAP_UNITS", MINIMAP_UNITS),
            ("MINIMAP_ALERTS", MINIMAP_ALERTS),
            ("MINIMAP_VIEW", MINIMAP_VIEW),
        ]
    };
}

export! {
    /// Hides the game's own `parts` (`BWR_PART_*`, OR them or 0 to show all) on the screen of the session's game,
    /// from the game thread's next frame on, by dropping the game's own draw commands for them before the game draws them. The
    /// overlay of [`bwr_draw`] stays; a hidden world shows black. Several sessions can hide parts; a part shows again once no
    /// session hides it, which closing the session, or the end of its process, also does. The console dialogs `MINIMAP`
    /// to `RESOURCES` are hidden by their screen's visible flag, as `bwr_menu_hide` hides a screen, and the two count
    /// together.
    /// Fails with `BWR_INVALID` when `parts` has a bit no `BWR_PART_*` sets, with `BWR_UNSUPPORTED` for a
    /// `bwr_open_self` session in a process that runs no frame hook and for a bit past `HUD` while
    /// `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_ui_hide(session: *mut BwrSession, parts: u32) -> BwrStatus {
        guarded(session, |session| {
            let known = PART_BITS.entries.iter().fold(0, |mask, (_, bit)| mask | bit);
            if parts & !known != 0 {
                return invalid(session, "parts has a bit no BWR_PART_ sets");
            }
            platform::ui_hide(session, parts)
        })
    }
}

abi_struct! {
    /// The game cursor of the last screen update, from `bwr_cursor_read`: the quad the game drew, after
    /// `bwr_cursor_scale`, in render pixels (the pixels `BWR_RESOLUTION_RENDER` lists count) and in game screen
    /// pixels (the pixels `BWR_RESOLUTION_GAME` lists and `BwrViewport.mouse_x` count), each from the top left. The
    /// right and bottom edges are past the quad.
    #[repr(C)]
    pub struct BwrCursor {
        /// The caller's `sizeof(BwrCursor)`, set before the call; the call sets it
        /// to the bytes it wrote (see `bwr_abi_version`).
        pub size: u32,
        /// 1 when the game queued its cursor in that update; 0 when it queued none
        /// (a loading screen), and then every edge is 0.
        pub drawn: u32,
        /// 1 when a session's `BWR_PART_CURSOR` kept that cursor off the screen;
        /// its edges are still where the game would have drawn it.
        pub hidden: u32,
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

extensible!(BwrCursor, game_bottom);

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(offset_of!(BwrCursor, render_left) == 12 && offset_of!(BwrCursor, game_left) == 28 && size_of::<BwrCursor>() == 44);
};

abi_struct! {
    /// One tint of `bwr_tint_set`: what the game draws on a target, multiplied by `multiply`. The target is named as a
    /// shape names the one it is placed on (`BwrShape`), and it shows or not as `bwr_target_read` finds it.
    ///
    /// A unit (`BWR_TARGET_UNIT`) is tinted in its own pictures, every image of its sprite and its turret's, wherever it
    /// stands, and `player_color` can replace the color the game draws its owner's parts in; its shadow, selection
    /// circle and health bar stay as the game draws them. A unit the game does not draw for the player (dead, carried,
    /// inside a building, out of the player's sight) is passed over and its tint stays for its id.
    ///
    /// Any other target is tinted in a rectangle of its own: from the point `target_x`, `target_y` of the target's
    /// rectangle over `span_x` and `span_y` (shares of the target's width and height, on `MINIMAP` map pixels), so 0, 0,
    /// 1, 1 is the whole target. Each game draw command is a run of quads; a tint reaches a quad whose centre lies in its
    /// rectangle (the right and bottom edges not inside, so rectangles that meet share no quad), a centre off the screen
    /// counting as the nearest point of the screen, when the command draws a part the tint's `parts` picks. The game
    /// draws the world as one quad over the whole screen, so a rectangle tints all of the world or none of it. A command whose quads all take the same tints is multiplied whole, in the color
    /// the game draws it with (a shadow or selection circle in its own color, the minimap's lines in their color too). A
    /// command whose quads take different tints, as one text runs over several rectangles or one wireframe over its
    /// health and shields, is multiplied quad by quad when its vertices carry their color (text and plain colored
    /// quads), and not at all otherwise. The game draws each slot of the selected units' panel, its background and its
    /// wireframe, in commands of its own, so a rectangle per slot tints one slot. A tint follows its target in the same
    /// screen update.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct BwrTint {
        /// `BWR_TARGET_*` but `NONE`: what the tint is on. A `PART` is one console dialog (`MINIMAP` to `CHAT_INPUT`); the cursor is tinted by `parts`.
        #[csharp = "BwrShapeTarget"]
        pub target: u8,
        /// 0.
        pub reserved: [u8; 3],
        /// Of a rectangle: the `BWR_PART_*` bits of what the game draws that the tint reaches, OR them; 0 reaches every command. A console dialog is a place, which `target` names, and `HEALTH_BARS` take their color from their picture alone, so neither is a bit here. 0 for a unit.
        #[csharp = "BwrPart"]
        pub parts: u32,
        /// The target: a unit's id (`BwrUnits.id`), one `BWR_PART_*` bit of a console dialog, or a control's id (0 for its screen itself); 0 for `MINIMAP` and `SCREEN`.
        pub target_id: u64,
        /// The left of the rectangle, a share of the target's width from its left; on `MINIMAP` a map pixel x. 0 for a unit.
        pub target_x: f32,
        /// The top of the rectangle, a share of the target's height from its top; on `MINIMAP` a map pixel y.
        pub target_y: f32,
        /// The width of the rectangle, a share of the target's width; on `MINIMAP` in map pixels.
        pub span_x: f32,
        /// The height of the rectangle, a share of the target's height; on `MINIMAP` in map pixels.
        pub span_y: f32,
        /// `CONTROL`: the first byte of the name of the control's screen (as `bwr_menu_read` names it, any case) in the call's `text`.
        pub target_name_offset: u32,
        /// `CONTROL`: the bytes of that name.
        pub target_name_len: u32,
        /// Red, green, blue and alpha factors, each 0 or more: below 1 darkens or makes translucent, above 1 brightens; 1, 1, 1, 1 leaves the color.
        pub multiply: [f32; 4],
        /// A unit: red, green, blue and alpha, each 0 or more, 1 the full channel, that replace the color the game draws the owner's parts in; all 0 leaves the game's. 0 for any other target.
        pub player_color: [f32; 4],
    }
}

extensible!(BwrTint, player_color);

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(offset_of!(BwrTint, parts) == 4 && offset_of!(BwrTint, target_id) == 8 && offset_of!(BwrTint, target_x) == 16);
    assert!(offset_of!(BwrTint, target_name_offset) == 32 && offset_of!(BwrTint, multiply) == 40 && size_of::<BwrTint>() == 72);
};

/// Why `tint`, the `index`th, cannot be applied; `None` when it can.
fn refused_tint(index: usize, tint: &BwrTint, text: &[u8]) -> Option<String> {
    use bwrapi_protocol::draw::target;
    let on = |kind: u8| tint.target == kind;
    let unit = on(target::UNIT);
    let finite = |values: &[f32]| values.iter().all(|value| value.is_finite());
    let factors = |values: &[f32; 4]| values.iter().all(|value| value.is_finite() && *value >= 0.0);
    let reason = if tint.target == target::NONE || !SHAPE_TARGETS.entries.iter().any(|(_, known)| *known == tint.target) {
        "target is not a BWR_TARGET_* value but NONE"
    } else if tint.reserved != [0; 3] {
        "reserved is not 0"
    } else if tint.parts & !bwrapi_protocol::scene::TINT_FILTER != 0 {
        "parts has a bit no BWR_PART_* sets, of a console dialog (name it as a target PART) or HEALTH_BARS"
    } else if on(target::PART)
        && !u32::try_from(tint.target_id).is_ok_and(|bit| bit.count_ones() == 1 && bit & bwrapi_protocol::scene::CONSOLE_DIALOGS != 0)
    {
        "target_id of a target PART is not one BWR_PART_* bit of a console dialog"
    } else if on(target::CONTROL) && !control_id(tint.target_id) {
        "target_id of a target CONTROL is not a control id, -32768 to 32767 as a signed 64-bit value"
    } else if !finite(&[tint.target_x, tint.target_y, tint.span_x, tint.span_y]) {
        "target_x, target_y, span_x or span_y is not a finite number"
    } else if !factors(&tint.multiply) {
        "a factor of multiply is negative or not a finite number"
    } else if !factors(&tint.player_color) {
        "a channel of player_color is negative or not a finite number"
    } else if let Some(name) = [
        ("parts", tint.parts == 0, !unit),
        ("target_id", tint.target_id == 0, unit || on(target::PART) || on(target::CONTROL)),
        ("target_x", tint.target_x == 0.0, !unit),
        ("target_y", tint.target_y == 0.0, !unit),
        ("span_x", tint.span_x == 0.0, !unit),
        ("span_y", tint.span_y == 0.0, !unit),
        ("target_name_offset", tint.target_name_offset == 0, on(target::CONTROL)),
        ("target_name_len", tint.target_name_len == 0, on(target::CONTROL)),
        ("player_color", tint.player_color == [0.0; 4], unit),
    ]
    .into_iter()
    .find_map(|(name, is_zero, read)| (!is_zero && !read).then_some(name))
    {
        return Some(format!("tints[{index}].{name} is not 0, and a tint of this target does not read it"));
    } else if on(target::CONTROL) && screen_name(tint, text).is_none() {
        "target_name_offset and target_name_len name bytes outside the text or that are not UTF-8"
    } else {
        return None;
    };
    Some(format!("tints[{index}].{reason}"))
}

/// The screen name a tint of a control names in `text`.
fn screen_name<'a>(tint: &BwrTint, text: &'a [u8]) -> Option<&'a str> {
    let start = tint.target_name_offset as usize;
    let bytes = text.get(start..start.checked_add(tint.target_name_len as usize)?)?;
    std::str::from_utf8(bytes).ok()
}

export! {
    /// Replaces all of the session's tints of the game's own screen with the `count` tints at `tints` (`BwrTint`), from
    /// the next screen update on; `count` 0 takes them all off, which closing the session also does. `text` holds the
    /// UTF-8 bytes the tints of a control name its screen in. The tints of several sessions multiply where they meet, and
    /// a unit tinted by several takes the product of their `multiply` and the `player_color` named last. The session's
    /// tints are its own wishes: no call reads them back.
    ///
    /// Fails with `BWR_INVALID`, naming the tint and its column, when `tints` is NULL with a `count` above 0, `tint_size`
    /// is below the `BwrTint` of ABI 1.0, or a tint holds a value it does not take (see `BwrTint`): a `target` that is
    /// not a `BWR_TARGET_*` value or is `NONE`, a `reserved` other than 0, a bit of `parts` no `BWR_PART_*` sets or of a
    /// console dialog or `HEALTH_BARS`, a `target_id` of a `PART` that is not one console dialog's bit or of a `CONTROL`
    /// not -32768 to 32767, a place that is not a finite number, a factor or channel that is negative or not a finite
    /// number, a column its target does not read that is not 0, or a control's screen name outside `text` or not
    /// UTF-8; with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0; and as `bwr_draw` does when the game cannot be
    /// reached. A refused call keeps the session's earlier tints.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `tints` is NULL or holds `count` tints of `tint_size` bytes each;
    /// `text` is NULL or holds `text_bytes` bytes.
    pub unsafe extern "C" fn bwr_tint_set(
        session: *mut BwrSession,
        tints: *const BwrTint,
        count: u32,
        tint_size: u32,
        text: *const u8,
        text_bytes: u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if tints.is_null() && count != 0 {
                return invalid(session, "tints is NULL with a count above 0");
            }
            let Some(tints) = elements::<BwrTint>(tints.cast(), count, tint_size) else {
                return invalid(session, "tint_size is below the BwrTint of ABI 1.0: set it to sizeof(BwrTint)");
            };
            let text = slice(text, text_bytes as usize);
            if let Some(reason) = tints.iter().enumerate().find_map(|(index, tint)| refused_tint(index, tint, text)) {
                return invalid(session, &reason);
            }
            let entries = tints
                .iter()
                .map(|tint| bwrapi_protocol::overlay::TintEntry {
                    target: tint.target,
                    id: tint.target_id,
                    name: screen_name(tint, text).filter(|_| tint.target == named!(SHAPE_TARGETS, "CONTROL")).unwrap_or_default().to_owned(),
                    area: [tint.target_x, tint.target_y, tint.span_x, tint.span_y],
                    parts: tint.parts,
                    multiply: tint.multiply,
                    player_color: (tint.player_color != [0.0; 4]).then_some(tint.player_color),
                })
                .collect();
            platform::tint_set(session, entries)
        })
    }
}

export! {
    /// Draws the game's cursor `scale` times its size on the screen of the session's game, from the next screen
    /// update on, keeping the point `anchor_x`, `anchor_y` of the cursor's quad (0 to 1 from its left and top) where
    /// it is. The game's arrow clicks at its quad's top left (0, 0); its other cursors (a unit under the pointer,
    /// a target to pick) click at their middle (0.5, 0.5); `bwr_cursor_read` gives the quad. A `scale` of 1 gives the
    /// cursor back its size. Of several sessions the one that set last counts; closing the session takes its scale off.
    /// Fails with `BWR_INVALID` when `scale` is not above 0 or it or an anchor is not a finite number, with
    /// `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_cursor_scale(session: *mut BwrSession, scale: f32, anchor_x: f32, anchor_y: f32) -> BwrStatus {
        guarded(session, |session| {
            if !(scale.is_finite() && scale > 0.0 && anchor_x.is_finite() && anchor_y.is_finite()) {
                return invalid(session, "scale is not above 0, or it or an anchor is not a finite number");
            }
            let scale = (scale != 1.0).then_some((scale, [anchor_x, anchor_y]));
            platform::cursor_scale(session, scale)
        })
    }
}

export! {
    /// Draws the game's world on the top `share` (0.5 to 1) of the game screen's height of the session's game: 1 draws
    /// it to the screen's bottom, behind the console, as the game does under its observer interface. The game lays out
    /// the world's height, the map view, the scroll limits and the mouse's world area again, at its next pass through a
    /// match (in a match the session joins later too), and again after it sets its own share (a match's start, a
    /// change of interface); `BwrViewport.height` and `screen_max_y` follow. The console stays drawn over the world;
    /// `bwr_ui_hide` hides it (`CONSOLE_FRAME` with the dialog parts), but the game keeps taking the clicks in the
    /// console's place as its own, also while hidden: there the world takes no click. 0 takes
    /// the session's share off. Of several sessions the one that set last counts; once none sets one, closing the
    /// session or the end of its process too, the game gets back the share it had before, unless it set another since.
    /// Fails with `BWR_INVALID` when `share` is neither 0 nor 0.5 to 1, the shares the game's own layout of the world
    /// keeps (it moves any other share into that range), with `BWR_UNSUPPORTED` while
    /// `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_world_height(session: *mut BwrSession, share: f32) -> BwrStatus {
        guarded(session, |session| {
            if share != 0.0 && !bwrapi_layout::WORLD_SHARES.contains(&share) {
                return invalid(session, "share is neither 0 nor 0.5 to 1, the shares the game lays its world out at");
            }
            platform::world_share(session, (share != 0.0).then_some(share))
        })
    }
}

export! {
    /// Sets how dark the game draws the parts of the map its player has not explored yet, on the game screen and the
    /// minimap of the session's game, from the next screen update on. `shade` runs from 0 to 1: 1 is the game's own
    /// black, 0 is as dark as explored parts out of sight, and a value between lies between the two. Below 1 the ground
    /// the game draws under that black shows through. Only the darkness changes: what the game knows (which parts are
    /// explored) stays, and what the game does not draw there stays unseen. A `shade` below 1 asks for the game's
    /// Direct3D 11 device at the next screen update, as a sprite does, and shows once the device is taken, which sets
    /// `BWR_CAP_COMPOSER`; a game that draws with another renderer takes the call and keeps its screen as it is. A
    /// `shade` of 1 gives the game back its black. Of several sessions the one that set last counts; closing the session
    /// takes its shade off.
    /// Fails with `BWR_INVALID` when `shade` is not a finite number from 0 to 1, with `BWR_UNSUPPORTED` while
    /// `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_unexplored_shade(session: *mut BwrSession, shade: f32) -> BwrStatus {
        guarded(session, |session| {
            if !(0.0..=1.0).contains(&shade) {
                return invalid(session, "shade is not a finite number from 0 to 1");
            }
            platform::unexplored_shade(session, (shade != 1.0).then_some(shade))
        })
    }
}

export! {
    /// Writes the game cursor of the last screen update to `*out_cursor` (`BwrCursor`), also while a session hides it. The
    /// session's first call starts its watch, which closing the session ends, and fails with `BWR_FAILED` until the game
    /// draws its next screen; from then on each call gives the last update's cursor. A program that hides the game
    /// cursor and draws its own keeps the point the game clicks at by drawing `BWR_COORDINATES_MOUSE` shapes, which the
    /// same screen update places at the mouse. Any thread may call. For a `bwr_open` session of another process the in-game
    /// DLL copies the cursor into shared memory at each screen update while such a session watches it.
    /// Fails with `BWR_INVALID` when `out_cursor` is NULL or `out_cursor->size` is below the `BwrCursor` of ABI 1.0, with
    /// `BWR_FAILED` as above, with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the
    /// game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out_cursor` is valid for `out_cursor->size` bytes, `size` set.
    pub unsafe extern "C" fn bwr_cursor_read(session: *mut BwrSession, out_cursor: *mut BwrCursor) -> BwrStatus {
        guarded(session, |session| {
            if out_cursor.is_null() {
                return invalid(session, "out_cursor is NULL");
            }
            if (out_cursor.cast::<u32>().read_unaligned() as usize) < <BwrCursor as Extensible>::MIN_SIZE {
                return invalid(session, "BwrCursor.size is below the BwrCursor of ABI 1.0: set it to sizeof(BwrCursor)");
            }
            let cursor = match platform::cursor_place(session) {
                Ok(cursor) => cursor,
                Err(status) => return status,
            };
            let [render_left, render_top, render_right, render_bottom] = cursor.map_or([0.0; 4], |cursor| cursor.place.render);
            let [game_left, game_top, game_right, game_bottom] = cursor.map_or([0.0; 4], |cursor| cursor.place.game);
            let cursor = BwrCursor {
                size: 0,
                drawn: u32::from(cursor.is_some()),
                hidden: u32::from(cursor.is_some_and(|cursor| cursor.hidden)),
                render_left,
                render_top,
                render_right,
                render_bottom,
                game_left,
                game_top,
                game_right,
                game_bottom,
            };
            if write_sized(out_cursor, cursor) {
                BwrStatus::Ok
            } else {
                invalid(session, "BwrCursor.size is below the BwrCursor of ABI 1.0: set it to sizeof(BwrCursor)")
            }
        })
    }
}

export! {
    /// Shows a filter (`BWR_FILTER_*`) over the whole screen of the session's game: a translucent
    /// layer above everything the game and `bwr_draw` drew, with `strength` 0 to 1 of its darkness or opacity and
    /// the `param_count` floats at `values` the kind reads (`TINT` reads up to 4, the other kinds none). It shows from the
    /// next screen update on, until the session sets `BWR_FILTER_NONE` or strength 0, or closes. A session's filter
    /// replaces its own earlier one; of several sessions the one that set last shows. It adds light or shade over the finished
    /// screen and cannot blur or bend it.
    /// Fails with `BWR_INVALID` when `kind` is not a `BWR_FILTER_*` value, `strength` is not a number from 0 to 1,
    /// `param_count` is above the values the kind reads, a value is not a number from 0 to 1, or `values` is NULL with a
    /// `param_count` above 0; with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook;
    /// and as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `values` is NULL or holds `param_count` floats.
    pub unsafe extern "C" fn bwr_filter_set(
        session: *mut BwrSession,
        kind: u32,
        strength: f32,
        values: *const f32,
        param_count: u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if !FILTER_KINDS.entries.iter().any(|(_, value)| *value == kind) {
                return invalid(session, "kind is not a BWR_FILTER_* value");
            }
            if !(0.0..=1.0).contains(&strength) {
                return invalid(session, "strength is not a number from 0 to 1");
            }
            let read = if kind == named!(FILTER_KINDS, "TINT") { FILTER_PARAMS } else { 0 };
            if param_count as usize > read {
                return invalid(session, "param_count is above the values the kind reads: 4 for BWR_FILTER_TINT, none for the others");
            }
            if values.is_null() && param_count != 0 {
                return invalid(session, "values is NULL with a param_count above 0");
            }
            let values = slice(values, param_count as usize);
            if !values.iter().all(|value| (0.0..=1.0).contains(value)) {
                return invalid(session, "a value is not a number from 0 to 1");
            }
            platform::filter_set(session, kind, strength, values)
        })
    }
}
