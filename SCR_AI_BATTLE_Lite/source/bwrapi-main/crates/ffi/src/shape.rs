constants! {
    /// `BwrShape.kind` values, BWAPI's shape types.
    /// - `TEXT`: Text at (`x1`, `y1`).
    /// - `BOX`: Rectangle from (`x1`, `y1`) to (`x2`, `y2`).
    /// - `TRIANGLE`: Corners (`x1`, `y1`), (`x2`, `y2`), (`extra1`, `extra2`).
    /// - `CIRCLE`: Center (`x1`, `y1`), radius `extra1`.
    /// - `ELLIPSE`: Center (`x1`, `y1`), radii `extra1` (x) and `extra2` (y).
    /// - `DOT`: One pixel at (`x1`, `y1`).
    /// - `LINE`: From (`x1`, `y1`) to (`x2`, `y2`).
    /// - `IMAGE`: The `extra1` by `extra2` RGBA pixels at `data_offset` of the list's `pixels`, drawn into the rectangle from (`x1`, `y1`) to (`x2`, `y2`).
    /// - `SPRITE`: The image `image` of `bwr_image_set`, or its `source_*` rectangle, drawn into the rectangle from (`x1`, `y1`) to (`x2`, `y2`) and multiplied by `color`.
    /// - `CLIP`: Draws nothing; the shapes after it in its list are cut to the rectangle from (`x1`, `y1`) to (`x2`, `y2`) in its `coordinates`, until the next `CLIP` takes its place or the list ends. A rectangle of no width or height cuts nothing.
    /// - `OPACITY`: Draws nothing; the alpha of the shapes after it in its list is multiplied by the alpha byte of `color` (its fourth byte, whatever the list's `colors`), until the next `OPACITY` takes its place or the list ends. 255 multiplies by 1.
    pub const SHAPE_KINDS: [(&str, u8); 11] = {
        use bwrapi_protocol::draw::shape_kind::*;
        [
            ("TEXT", TEXT),
            ("BOX", BOX),
            ("TRIANGLE", TRIANGLE),
            ("CIRCLE", CIRCLE),
            ("ELLIPSE", ELLIPSE),
            ("DOT", DOT),
            ("LINE", LINE),
            ("IMAGE", IMAGE),
            ("SPRITE", SPRITE),
            ("CLIP", CLIP),
            ("OPACITY", OPACITY),
        ]
    };
}
constants! {
    /// `BwrShape.coordinates` values: BWAPI's coordinate types and the map anchor. The pixels of `SCREEN`, `MOUSE` and
    /// `MAP_ANCHOR` are those of the list's `resolution`.
    /// - `SCREEN`: Pixels from the top-left of the game screen.
    /// - `MAP`: Map pixels, placed and scaled as the game screen shows the map.
    /// - `MOUSE`: Pixels from the cursor.
    /// - `MAP_ANCHOR`: Pixels from where the game screen shows the map pixel (`anchor_x`, `anchor_y`): a shape that stays on its place of the map and keeps its size on the screen.
    pub const SHAPE_COORDINATES: [(&str, u8); 4] = {
        use bwrapi_protocol::draw::coordinates::*;
        [("SCREEN", SCREEN), ("MAP", MAP), ("MOUSE", MOUSE), ("MAP_ANCHOR", MAP_ANCHOR)]
    };
}
constants! {
    /// `BwrShape.target` values: what a shape is placed on (see `BwrShape`).
    /// - `NONE`: Nothing: the shape lies in its `coordinates`.
    /// - `UNIT`: The unit or building of id `target_id`, its rectangle as `target_box` says.
    /// - `PART`: The part `target_id` (one `BWR_PART_*` bit) of the game's console: `MINIMAP`, `PORTRAIT`, `UNIT_INFO`, `COMMAND_CARD`, `MENU_BUTTON`, `RESOURCES`, `SCOREBOARD` or `CHAT_INPUT` (while it shows, or while a session hides it), or `CURSOR`, the game cursor's quad.
    /// - `CONTROL`: The control of id `target_id` of the menu screen named by `target_name_offset` and `target_name_len`, as `bwr_menu_read` lists them, the id read as a signed 64-bit value (-32768 to 32767); id 0 is the screen itself.
    /// - `MINIMAP`: The minimap's map, the part of the minimap that shows the map, which the game shapes to the map's sides; `target_x`, `target_y`, `span_x` and `span_y` are map pixels.
    /// - `SCREEN`: The whole screen the game draws.
    pub const SHAPE_TARGETS: [(&str, u8); 6] = {
        use bwrapi_protocol::draw::target::*;
        [("NONE", NONE), ("UNIT", UNIT), ("PART", PART), ("CONTROL", CONTROL), ("MINIMAP", MINIMAP), ("SCREEN", SCREEN)]
    };
}
constants! {
    /// `BwrShape.target_box` values: the rectangle of a unit.
    /// - `COLLISION`: The box the unit takes on the map (its type's dimensions around its place).
    /// - `PICTURE`: The pictures the game draws the unit with this screen update, turret included, with the empty margin of their frames; the collision box until they are found.
    pub const TARGET_BOXES: [(&str, u8); 2] = {
        use bwrapi_protocol::draw::target_box::*;
        [("COLLISION", COLLISION), ("PICTURE", PICTURE)]
    };
}
constants! {
    /// `BwrShape.target_edge` bits, OR them to give several.
    /// - `KEEP`: A shape whose point lies off the screen is drawn with that point moved to the nearest place on the screen's edge and the shape moved inward until it lies on the screen (a text only by its point), and a unit wholly off the screen is drawn too: an arrow toward it.
    /// - `TURN`: A shape `KEEP` moved is turned by the direction from its point to where the point would be, 0 to the right: a box, image, sprite or text turned toward the unit.
    pub const TARGET_EDGES: [(&str, u8); 2] = {
        use bwrapi_protocol::draw::target_edge::*;
        [("KEEP", KEEP), ("TURN", TURN)]
    };
}
constants! {
    /// `BwrShape.layer` values: where among the game's own drawing a shape is drawn, bottom to top `TERRAIN`, `UNDER_UNIT`, `OVER_UNIT`, `SPRITES`, `WORLD`, `CONSOLE`, `CURSOR`.
    /// - `CONSOLE`: Over the game screen and its console, under the cursor.
    /// - `TERRAIN`: Over the terrain and the creep, under every unit, building and sprite; under the fog of war and the console.
    /// - `SPRITES`: Over every unit, building and sprite; under the fog of war and the console.
    /// - `WORLD`: Over the world and its fog of war, under the console and the game menu.
    /// - `CURSOR`: Over the cursor and everything else.
    /// - `UNDER_UNIT`: Just under the pictures of the unit the shape is placed on (`target` `UNIT`), over the shadows and the units drawn before it; not drawn until its pictures are found.
    /// - `OVER_UNIT`: Just over the unit's pictures, under the units drawn after it.
    pub const DRAW_LAYERS: [(&str, u8); 7] = {
        use bwrapi_protocol::draw::layer::*;
        [
            ("CONSOLE", CONSOLE),
            ("TERRAIN", TERRAIN),
            ("SPRITES", SPRITES),
            ("WORLD", WORLD),
            ("CURSOR", CURSOR),
            ("UNDER_UNIT", UNDER_UNIT),
            ("OVER_UNIT", OVER_UNIT),
        ]
    };
}

constants! {
    /// `BwrShape.align` values: which point of each line of a text in a font lies at the shape's `x1`.
    /// - `LEFT`: The line's left end.
    /// - `CENTER`: The line's middle.
    /// - `RIGHT`: The line's right end.
    pub const TEXT_ALIGNS: [(&str, u8); 3] = {
        use bwrapi_protocol::draw::align::*;
        [("LEFT", LEFT), ("CENTER", CENTER), ("RIGHT", RIGHT)]
    };
}
constants! {
    /// `BwrShape.valign` values: which point of the lines of a text in a font lies at the shape's `y1`.
    /// - `TOP`: The top of the first line.
    /// - `MIDDLE`: The middle of all lines.
    /// - `BOTTOM`: The bottom of the last line.
    /// - `BASELINE`: The baseline of the first line.
    pub const TEXT_VALIGNS: [(&str, u8); 4] = {
        use bwrapi_protocol::draw::valign::*;
        [("TOP", TOP), ("MIDDLE", MIDDLE), ("BOTTOM", BOTTOM), ("BASELINE", BASELINE)]
    };
}
constants! {
    /// `BwrShape.ease` values: how a keyed shape's motion goes over its `duration`.
    /// - `LINEAR`: At one speed.
    /// - `IN`: Starts slowly and speeds up.
    /// - `OUT`: Starts fast and slows down to its end.
    /// - `IN_OUT`: Starts and ends slowly.
    /// - `SPRING`: Goes past its end by about a tenth and swings back to it.
    pub const EASES: [(&str, u8); 5] = {
        use bwrapi_protocol::draw::ease::*;
        [("LINEAR", LINEAR), ("IN", IN), ("OUT", OUT), ("IN_OUT", IN_OUT), ("SPRING", SPRING)]
    };
}
constants! {
    /// `BwrShape.wave` values: how a repeating shape goes from its rest to its far state in each `pulse_period`.
    /// - `SINE`: Smoothly there and back.
    /// - `TRIANGLE`: There and back at one speed.
    /// - `SQUARE`: At rest for the first half, in the far state for the second: a blink.
    /// - `SAW`: From its rest to the far state over the period, then back at once: a ripple.
    pub const WAVES: [(&str, u8); 4] = {
        use bwrapi_protocol::draw::wave::*;
        [("SINE", SINE), ("TRIANGLE", TRIANGLE), ("SQUARE", SQUARE), ("SAW", SAW)]
    };
}

abi_struct! {
    /// One shape of [`BwrDrawList`]: BWAPI's shape, with its corners, radii and
    /// third triangle corner in `x1`..`extra2` as BWAPI keeps them, its color, and
    /// for text the size and the UTF-8 bytes `data_offset .. data_offset +
    /// data_len` of the list's text. Shapes are drawn as BWAPI draws them, pixel
    /// for pixel on the game screen; text characters up to U+00FF use the game's
    /// bitmap fonts and the others the game's TrueType font, which draws all of
    /// them while the bitmap fonts cannot be read. An image shape
    /// copies the bytes `data_offset .. data_offset + data_len` of the list's
    /// `pixels`, `extra1` by `extra2` pixels of 4 bytes R, G, B, A in memory
    /// order, top row first (`data_len` is `extra1 * extra2 * 4`), into the
    /// rectangle from (`x1`, `y1`) up to but not including (`x2`, `y2`): a
    /// rectangle of another size takes the nearest source pixel of each of its
    /// pixels, a pixel with alpha 0 is skipped and every other pixel replaces the
    /// screen pixel as it is, and a rectangle of no width or height draws
    /// nothing; a pixel with an alpha between lies over the pixels the list
    /// drew before it. A sprite draws an image of `bwr_image_set` or
    /// `bwr_image_share` with the game's renderer, smoothed when its rectangle
    /// is of another size, above the shapes drawn pixel for pixel and below the
    /// characters in the TrueType font.
    ///
    /// In a list of `BWR_RESOLUTION_RENDER` the game's renderer draws every
    /// shape at the resolution the game renders in, in the list's order, each
    /// blended over what lies below it by the alpha of its color or pixels:
    /// boxes with corners rounded by `radius`, triangles, circles, ellipses,
    /// dots and lines with smoothed edges, edges faded over `feather` pixels,
    /// outlines and lines `stroke` pixels wide, and images and sprites
    /// smoothed, a shrunk one without shimmer. The columns from `slice` on
    /// shape them further: a fill or outline that fades from `color` to
    /// `color2`, a dashed line or outline, a circle or ellipse cut to an arc
    /// or a pie slice, a box, image or sprite turned by `rotation`, and an
    /// image or sprite stretched by its middle only. Text in the game's fonts
    /// (`font` 0) is drawn in the game's TrueType font for every character,
    /// above every other shape of every list, whatever its place in its list;
    /// `BWR_SHAPE_CLIP` and `BWR_SHAPE_OPACITY` before it in its list still
    /// cut and fade it. A game whose Direct3D 11 device cannot be used draws
    /// the same shapes from rectangles of the game's renderer: without rounded
    /// corners, faded or smoothed edges, dashes or round arc ends, and with
    /// each color fade blended between the corners of its rectangles.
    ///
    /// A text shape whose `font` is a font of `bwr_font_set` is drawn in that
    /// font by the game's renderer, in a list of either resolution,
    /// in its list's order like the other shapes the renderer draws: a later
    /// shape covers it, `CLIP` and `OPACITY` act on it, and `rotation` turns it
    /// around (`x1`, `y1`). Its glyphs are rasterized at the size they take on
    /// the screen, sharp at any resolution (a glyph above 256 pixels from a
    /// smaller bitmap whose edge stays sharp); a character the font lacks is drawn
    /// in an installed font that has it, and the color codes switch its color
    /// as in the game's text (its first color is that of a text in the game's
    /// fonts). Newlines start a line, a tab is four spaces wide, and the codes
    /// that align the game's text are left out: the columns from `font` on
    /// give it an outline, a shadow, its alignment around (`x1`, `y1`), the
    /// width its lines wrap at, the room between its lines and characters and
    /// the most lines it shows. A game whose Direct3D 11 device cannot be used
    /// draws the same glyphs from textures of the game's renderer. A font the
    /// session has not set draws nothing. Glyphs seen for the first time are
    /// rasterized beside the game's thread: a text shows, whole, from the screen
    /// update after they are ready, a few milliseconds as a rule. Characters are
    /// laid out one by one, each with its own glyph, kerned by the font's
    /// kerning pairs: there are no ligatures, joined or combined characters,
    /// right-to-left lines or reordered scripts.
    ///
    /// A list of `BWR_RESOLUTION_GAME` draws its shapes as BWAPI does and
    /// ignores the columns after `data_len` but for its sprites and its text in
    /// fonts, which take them as in a `RENDER` list; `CLIP` and `OPACITY` act
    /// on those only. Its other shapes take the motion columns (`key` to
    /// `spin`) in whole pixels of the game screen, without turning.
    ///
    /// The columns from `anchor_x` on that a shape does not read are 0: the
    /// columns of other kinds (`image` and `source_*` but in a sprite, `font`
    /// but in a text), the columns of a text in a font while `font` is 0,
    /// `anchor_*` but in `BWR_COORDINATES_MAP_ANCHOR`, the columns of a
    /// target the shape is not placed on, and `duration` to `enter_y` without
    /// a `key`. `bwr_draw` refuses a shape with another value there, as a
    /// later minor version may give such a column a meaning. A column a
    /// `BWR_RESOLUTION_GAME` list passes over (see above) is not held to 0, as
    /// the same shape reads it once it is placed or drawn on another layer.
    ///
    /// Lengths count the list's pixels. `radius`, the radii and `slice` grow
    /// with the map's zoom for `BWR_COORDINATES_MAP` as the coordinates do;
    /// `stroke`, `feather`, `dash`, `gap`, a font's size and the lengths of
    /// text in a font keep their size on the screen.
    /// Angles are degrees, clockwise on the screen.
    ///
    /// A shape with a `target` is placed on it instead of in its `coordinates`, which are not read: a unit or
    /// building, a part of the game's console, a control of a menu screen, the minimap's map or the whole screen. The
    /// in-game DLL works out the target's rectangle at every screen update, so the shape follows it without a new list.
    /// The shape's first point (`x1`, `y1`, a circle's center, a text's place) is measured in the list's pixels from
    /// the point `target_x`, `target_y` of the rectangle (shares of its width and height from its top left: 0.5, 0.5
    /// its middle, 0.5, 1 its bottom middle, and below 0 or above 1 outside it). Its other points (`x2`, `y2`, a
    /// triangle's third corner) are measured from that point moved `span_x`, `span_y` of the rectangle further, and a
    /// circle's or ellipse's radii grow by that much: a bar from (0, 1) with a span of (1, 0) is as wide as the unit, a
    /// sprite from (0, 0) with a span of (1, 1) covers the minimap. Lengths keep their size on the screen. A shape on a
    /// target that does not show is not drawn: a unit that died, is carried, is inside a building or is out of the
    /// player's sight (a replay or an observer sees every unit), a console part or control whose screen is not open.
    /// A unit wholly off the screen is not drawn either, unless `target_edge` keeps it at the screen's edge. A
    /// placed shape, and a shape of another `layer`, of a `BWR_RESOLUTION_GAME` list is drawn by the game's renderer
    /// as the shapes of a `RENDER` list are, in the list's pixels.
    ///
    /// `layer` puts a shape among the game's own drawing: over the console (the default), over the terrain and under
    /// every unit, over every unit, over the world and under the console, over the cursor, or just under or just over
    /// the unit it is placed on. Shapes on the world (`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`) are drawn on the
    /// game's world before its fog of war and its console go over it, so the fog darkens them and the console covers
    /// them. The game draws its ground and air units in one layer in one order, so no layer lies between the two; and
    /// it draws the console's contents and the game menu in one layer, so none lies between those.
    ///
    /// A shape with a `key` moves: the in-game DLL draws every screen update between the lists a session sends, so a
    /// program sends where its shapes go and need not send a list at every update. When a list holds a key the
    /// session's last list held, the shape goes from where it shows at that update to where the new list puts it over
    /// `duration` milliseconds, after `delay`, as `ease` says: its points and lengths, `anchor_x`, `anchor_y`,
    /// `slice`, `dash`, `gap`, the outline and shadow of text, `source_*`, the angles, `target_x`, `target_y`,
    /// `span_x`, `span_y`, the `backdrop_*` columns and its colors (as alpha-weighted RGBA; the indices of a `PALETTE`
    /// list change at once). `rotation`, `angle` and `arc_start` turn the short way round; `arc_sweep` goes from its
    /// number to the new one. Its other columns take their new values at once, and a list that puts a key where it goes
    /// already leaves its motion as it is, so a list sent again at every update costs no motion. A key whose shape has another kind,
    /// `coordinates`, target, image, font or text comes in anew while the shape it had goes away: a text that changes
    /// fades over the old one. A key the last list did not hold comes in from the `enter_*` columns (moved, sized
    /// around its middle and with its alpha multiplied by `enter_alpha`), and a key the new list leaves out goes away to
    /// them, drawn where it stood among the shapes until it is gone; a key that comes back while it goes away comes back
    /// from where it shows, and a key goes away as one shape however often it came and went. An `OPACITY` shape's motion acts on the shapes
    /// after it: they fade and move with it, and when its key goes away the shapes after it that the new list leaves
    /// out (every shape without a key among them) go with it, so a panel comes and goes whole with a key on its
    /// `OPACITY` shape only. A new list that comes while shapes move takes them on from where they show. Text in a
    /// font, its color and its place move; its size does not. The `pulse_*` columns, `wave` and `spin` repeat over
    /// whatever the shape is doing, counted from when its key came in or, without a key, from the session's first
    /// list. The motion runs on the screen's clock, while the game is paused too. Keys are the session's own; a key
    /// that a list holds twice moves its first shape only. A shape at rest costs nothing more than one without a key.
    ///
    /// A box, circle or ellipse with a `backdrop_blur` is glass: the game's screen under it, blurred, is drawn under
    /// its color, which tints it (a `color` of low alpha leaves the blur clear). The screen under glass is the game's
    /// world as this screen update shows it, its units and fog of war included, taken when the game has drawn it and
    /// before it draws its console, its menus and the lists' shapes: glass over the console or a menu blurs the world
    /// behind them, not them, and no shape of any list is in it. Glass on the world (`TERRAIN`, `SPRITES`, `UNDER_UNIT`,
    /// `OVER_UNIT`) draws its color alone: the game is drawing the world there still. Glass needs `BWR_CAP_COMPOSER`
    /// and draws its color alone without it, and while the game does not draw it (a minimized window) the composer
    /// draws its color alone after a few screen updates and waits for it again a while later.
    ///
    /// An element of `BwrDrawList.shapes`, whose `shape_size` is its size.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct BwrShape {
        /// `BWR_SHAPE_*`.
        #[csharp = "BwrShapeKind"]
        pub kind: u8,
        /// `BWR_COORDINATES_*`.
        #[csharp = "BwrShapeCoordinates"]
        pub coordinates: u8,
        /// 1 fills a box, triangle, circle or ellipse; 0 draws its outline. 0 or 1.
        pub solid: u8,
        /// Text size, 0 small .. 3 huge.
        pub text_size: u8,
        /// First corner, center or position x.
        pub x1: i32,
        /// First corner, center or position y.
        pub y1: i32,
        /// Second corner x of a box, triangle or line.
        pub x2: i32,
        /// Second corner y of a box, triangle or line.
        pub y2: i32,
        /// Third triangle corner x, or the x radius of a circle or ellipse.
        pub extra1: i32,
        /// Third triangle corner y, or the y radius of an ellipse.
        pub extra2: i32,
        /// Color, as the list's `colors` says.
        pub color: u32,
        /// First byte of a text shape's UTF-8 in the list's `text`, or of an image shape's pixels in the list's `pixels`.
        pub data_offset: u32,
        /// Bytes of a text shape's UTF-8, or of an image shape's pixels.
        pub data_len: u32,
        /// `BWR_COORDINATES_MAP_ANCHOR`: the map pixel x the shape's coordinates are measured from.
        pub anchor_x: i32,
        /// `BWR_COORDINATES_MAP_ANCHOR`: the map pixel y.
        pub anchor_y: i32,
        /// The image a sprite draws, a number of `bwr_image_set` (1 on); a sprite of 0, or of an image the session has not set, draws nothing.
        pub image: u32,
        /// Left edge of the part of the image a sprite draws, in the image's pixels.
        pub source_x: i32,
        /// Top edge of that part.
        pub source_y: i32,
        /// Width of that part; with a `source_height` of 0 too, the sprite draws the whole image.
        pub source_width: i32,
        /// Height of that part.
        pub source_height: i32,
        /// Image or sprite: the band along each edge of the image (or its `source_*` part), in the image's pixels, that keeps its size while the middle stretches to fill the rectangle: a frame or a speech bubble. The band is drawn one list pixel to an image pixel, and shrinks with a rectangle less than twice its width. 0 stretches the whole image.
        pub slice: i32,
        /// Box, image or sprite: the angle the rectangle is turned by around its middle, in degrees clockwise; 0 is upright.
        pub rotation: f32,
        /// The width of a line and of the outline of a box, triangle, circle or ellipse, in pixels inside the edge; 0 is 1.
        pub stroke: i32,
        /// The radius of a box's rounded corners, in pixels as a circle's radius is; 0 keeps them square.
        pub radius: i32,
        /// The width in pixels over which the edge of a box, circle or ellipse fades out, as for a shadow; 0 smooths the edge over one pixel.
        pub feather: i32,
        /// Box, triangle, circle, ellipse or line: the color the fill or outline fades to, as the list's `colors` says, from `color` on the side `angle` points away from; 0 draws in `color` alone (for a fade to transparent take `color` with alpha 0, which is not 0).
        pub color2: u32,
        /// The direction `color` fades to `color2` along, over the whole shape: 0 from left to right, 90 from top to bottom; it turns with the shape's `rotation`.
        pub angle: f32,
        /// Line or outline: the length of each dash, in pixels along it; 0 draws it whole. The dashes are spread evenly: around a closed outline the pattern fits a whole number of times, and a line or arc starts and ends on a dash.
        pub dash: i32,
        /// The length between two dashes, in pixels; 0 with a `dash` above 0 is as long as `dash`.
        pub gap: i32,
        /// Circle or ellipse with an `arc_sweep`: where the arc starts, in degrees clockwise from the top; an ellipse measures it on the circle it is stretched from.
        pub arc_start: f32,
        /// Circle or ellipse: how far the arc reaches from `arc_start`, in degrees clockwise (counterclockwise below 0). A filled one is a pie slice, an outline an arc with round ends. 0, 360 and beyond draw the whole shape.
        pub arc_sweep: f32,
        /// Text: the font of `bwr_font_set` the text is drawn in; 0 draws it in the game's fonts of `text_size`, which take none of the columns after this one.
        pub font: u32,
        /// Text in a font: the width of the outline around each glyph, in pixels outside its edge; 0 draws none. An outline or shadow that reaches beyond 30 pixels of a glyph's bitmap (rasterized at its size, at most 256 pixels high) is drawn around a smaller bitmap of the glyph, magnified, so its shape follows the glyph less closely; one that would need a bitmap of the glyph below 4 pixels high is cut to what that bitmap holds.
        pub outline: i32,
        /// Text in a font: the outline's color, as the list's `colors` says.
        pub outline_color: u32,
        /// Text in a font: how far right of the text its shadow lies, in pixels.
        pub shadow_x: i32,
        /// Text in a font: how far below the text its shadow lies, in pixels.
        pub shadow_y: i32,
        /// Text in a font: the width in pixels over which the shadow's edge fades out, as `feather` fades a box; 0 keeps it sharp.
        pub shadow_blur: i32,
        /// Text in a font: the shadow's color, as the list's `colors` says; 0 draws no shadow. The shadow has the shape of the text with its outline, below both.
        pub shadow_color: u32,
        /// Text in a font: the width its lines wrap at, in pixels. A line breaks after a space or a hyphen, before or after an ideograph or kana, and between the characters of a word wider than it; 0 breaks lines at newlines only.
        pub wrap_width: i32,
        /// Text in a font: the pixels added between two lines; below 0 takes some away.
        pub line_gap: i32,
        /// Text in a font: the pixels added after each character; below 0 takes some away.
        pub letter_gap: i32,
        /// Text in a font: `BWR_ALIGN_*`, which point of each line lies at `x1`.
        #[csharp = "BwrTextAlign"]
        pub align: u8,
        /// Text in a font: `BWR_VALIGN_*`, which point of the lines lies at `y1`.
        #[csharp = "BwrTextVAlign"]
        pub valign: u8,
        /// Text in a font: the most lines drawn; a text with more ends its last line in an ellipsis (U+2026), cut to fit `wrap_width`. 0 draws all of them.
        pub max_lines: u16,
        /// `BWR_TARGET_*`: what the shape is placed on; `NONE` places it in its `coordinates`.
        #[csharp = "BwrShapeTarget"]
        pub target: u8,
        /// `BWR_TARGET_BOX_*`: the rectangle of a unit the shape is placed on.
        #[csharp = "BwrTargetBox"]
        pub target_box: u8,
        /// `BWR_LAYER_*`: where among the game's own drawing the shape is drawn.
        #[csharp = "BwrDrawLayer"]
        pub layer: u8,
        /// `BWR_TARGET_EDGE_*` bits: a shape on a target off the screen kept at its edge.
        #[csharp = "BwrTargetEdge"]
        pub target_edge: u8,
        /// The target: a unit's id (`BwrUnits.id`), one `BWR_PART_*` bit of a part, or a control's id (0 for its screen itself).
        pub target_id: u64,
        /// The point of the target's rectangle the shape starts at, a share of its width from its left; on `MINIMAP` a map pixel x.
        pub target_x: f32,
        /// The share of the rectangle's height from its top; on `MINIMAP` a map pixel y.
        pub target_y: f32,
        /// How much further than (`target_x`, `target_y`) the shape's other points start, a share of the rectangle's width; on `MINIMAP` in map pixels.
        pub span_x: f32,
        /// How much further down, a share of the rectangle's height; on `MINIMAP` in map pixels.
        pub span_y: f32,
        /// `CONTROL`: the first byte of the name of the control's screen (as `bwr_menu_read` names it, any case) in the list's `text`.
        pub target_name_offset: u32,
        /// `CONTROL`: the bytes of that name.
        pub target_name_len: u32,
        /// The shape's number among the shapes of its session's lists, which carries its motion from one list to the next; 0 has none: the shape shows as its list puts it.
        pub key: u32,
        /// Milliseconds a keyed shape takes to move from where it shows to where a new list puts it, to come in and to go away; 0 moves at once.
        pub duration: u16,
        /// Milliseconds before that motion starts.
        pub delay: u16,
        /// `BWR_EASE_*`: how the motion speeds up and slows down.
        #[csharp = "BwrEase"]
        pub ease: u8,
        /// The alpha a keyed shape comes in from and goes away to, multiplying its own: 0 fades it in and out, 255 shows it at once.
        pub enter_alpha: u8,
        /// The size a keyed shape comes in from and goes away to, in percent more than its own around its middle: -100 grows it from a point. -100 or more.
        pub enter_scale: i8,
        /// `BWR_WAVE_*`: how a repeating shape goes to its far state and back in each `pulse_period`.
        #[csharp = "BwrWave"]
        pub wave: u8,
        /// How far right of its place a keyed shape comes in from and goes away to, in pixels.
        pub enter_x: i16,
        /// How far below its place it comes in from and goes away to.
        pub enter_y: i16,
        /// Milliseconds of one repeat of the shape's far state; 0 does not repeat.
        pub pulse_period: u16,
        /// Milliseconds into the first repeat the shape starts at: shapes of one period and other phases take turns.
        pub pulse_phase: u16,
        /// Repeats before the shape rests; 0 repeats while it shows.
        pub pulse_count: u16,
        /// How far right the far state lies, in pixels.
        pub pulse_x: i16,
        /// How far below the far state lies.
        pub pulse_y: i16,
        /// The far state's size, in percent more than the shape's around its middle. -100 or more.
        pub pulse_scale: i8,
        /// How much of its alpha the shape loses in the far state: 255 blinks it out.
        pub pulse_fade: u8,
        /// The color the shape takes in the far state, as the list's `colors` says; 0 keeps its colors.
        pub pulse_color: u32,
        /// Degrees a second the shape turns clockwise while it shows: a box, image, sprite or text around its middle or its point, a circle's or ellipse's arc around its center.
        pub spin: f32,
        /// Box, circle or ellipse: the game's screen under the shape, blurred over about this many pixels, is drawn under its color, which tints it; 0 draws none.
        pub backdrop_blur: u16,
        /// How much the blurred screen is darkened: 255 to black.
        pub backdrop_darken: u8,
        /// How much the blurred screen loses its colors: 255 to gray.
        pub backdrop_desaturate: u8,
    }
}

extensible!(BwrShape, backdrop_desaturate);
