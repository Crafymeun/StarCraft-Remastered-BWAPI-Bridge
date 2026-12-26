use super::*;
use bwrapi_engine::game_font::FaceFile;

const PLAIN: Flow = Flow { wrap: 0.0, max_lines: 0, line_gap: 0.0, letter_gap: 0.0, align: align::LEFT, valign: valign::TOP };

fn font(owner: usize, name: &str, size: f32) -> Arc<FontSpec> {
    set(owner, 1, Some(name), size, 400, false).expect("an installed family");
    spec(owner, 1).expect("the font just set")
}

fn laid(spec: &FontSpec, text: &str, flow: Flow) -> TextLayout {
    layout(spec, text.as_bytes(), Pen::Code(2), flow)
}

/// The left of the first glyph and the right of the last of each line by its baseline, from the glyphs' advances.
fn lines(spec: &FontSpec, text: &str, flow: Flow) -> Vec<(f32, usize)> {
    let layout = laid(spec, text, flow);
    let mut baselines: Vec<(f32, usize)> = Vec::new();
    for glyph in &layout.glyphs {
        match baselines.last_mut() {
            Some((y, count)) if *y == glyph.y => *count += 1,
            _ => baselines.push((glyph.y, 1)),
        }
    }
    baselines
}

#[test]
fn a_family_windows_lacks_is_refused_and_the_number_keeps_its_font() {
    let owner = 0x1001;
    let first = font(owner, "Segoe UI", 16.0);
    assert_eq!(set(owner, 1, Some("No Such Family Anywhere"), 16.0, 400, false), Err(FontError::FamilyNotFound));
    assert_eq!(spec(owner, 1).map(|spec| spec.serial), Some(first.serial));
    let again = font(owner, "segoe ui", 20.0);
    assert!(again.serial > first.serial, "a font set again is a new font, and a family is named in any case");
    assert_eq!(again.face, first.face, "the same face keeps its number");
    assert!(spec(owner, 2).is_none() && spec(owner + 0x100, 1).is_none(), "each session and number has its own font");
    set(owner, 1, None, 0.0, 0, false).unwrap();
    assert!(spec(owner, 1).is_none());
    font(owner, "Segoe UI", 16.0);
    remove_owner(owner);
    assert!(spec(owner, 1).is_none());
}

#[test]
fn text_lies_on_one_baseline_per_line_and_measures_its_widest_line() {
    let spec = font(0x1002, "Segoe UI", 20.0);
    let one = laid(&spec, "Hello", PLAIN);
    assert_eq!((one.glyphs.len(), one.lines), (5, 1));
    assert!(one.glyphs.windows(2).all(|pair| pair[1].x > pair[0].x && pair[1].y == pair[0].y));
    assert!(one.glyphs[0].y > 10.0 && one.glyphs[0].y < 25.0, "the first baseline lies an ascent below the top: {}", one.glyphs[0].y);
    let two = laid(&spec, "Hello\nHello, world", PLAIN);
    assert_eq!(two.lines, 2);
    assert!(two.width > one.width && (two.height - 2.0 * one.height).abs() < 0.01);
    let gaps = laid(&spec, "Hello\nHello", Flow { line_gap: 7.0, letter_gap: 2.0, ..PLAIN });
    assert!((gaps.height - (2.0 * one.height + 7.0)).abs() < 0.01);
    assert!((gaps.width - (one.width + 8.0)).abs() < 0.01, "a letter gap lies between characters only: {} {}", gaps.width, one.width);
    let empty = laid(&spec, "", PLAIN);
    assert_eq!((empty.glyphs.len(), empty.width, empty.height), (0, 0.0, one.height), "an empty text is one line high");
    let spaced = laid(&spec, "Hello   ", PLAIN);
    assert_eq!(spaced.width, one.width, "spaces at a line's end take no width");
}

#[test]
fn lines_wrap_between_words_and_inside_a_word_too_wide() {
    let spec = font(0x1003, "Segoe UI", 20.0);
    let word = laid(&spec, "wrapping", PLAIN).width;
    let text = "wrapping wrapping wrapping";
    let flow = Flow { wrap: word * 2.2, ..PLAIN };
    let wrapped = laid(&spec, text, flow);
    assert_eq!(wrapped.lines, 2);
    assert!(wrapped.width <= flow.wrap);
    assert_eq!(lines(&spec, text, flow).iter().map(|(_, count)| *count).collect::<Vec<_>>(), [16, 8]);
    let narrow = laid(&spec, "wrapping", Flow { wrap: word / 2.0, ..PLAIN });
    assert!(narrow.lines >= 2 && narrow.width <= word / 2.0, "{} lines {}", narrow.lines, narrow.width);
    assert_eq!(narrow.glyphs.len(), 8);
    let ideographs = laid(&spec, "漢字漢字漢字漢字", Flow { wrap: spec.size * 3.5, ..PLAIN });
    assert!(ideographs.lines >= 2, "ideographs break between any two of them");
}

#[test]
fn the_last_line_kept_ends_in_an_ellipsis_cut_to_the_width() {
    let spec = font(0x1004, "Segoe UI", 20.0);
    let word = laid(&spec, "wrapping", PLAIN).width;
    let flow = Flow { wrap: word * 1.5, max_lines: 2, ..PLAIN };
    let text = "wrapping wrapping wrapping wrapping";
    let cut = laid(&spec, text, flow);
    assert_eq!(cut.lines, 2);
    assert!(cut.width <= flow.wrap);
    let ellipsis = glyph_of(&spec, &face(spec.face).unwrap(), ELLIPSIS).unwrap().1;
    assert_eq!(cut.glyphs.last().map(|glyph| glyph.glyph), Some(ellipsis));
    let second: Vec<_> = cut.glyphs.iter().filter(|glyph| glyph.y > cut.glyphs[0].y).collect();
    assert!(second.len() > 9, "the last line takes the rest of the paragraph up to the width: {}", second.len());
    let kept = laid(&spec, "short\nlines\nhere", Flow { max_lines: 2, ..PLAIN });
    assert_eq!((kept.lines, kept.glyphs.last().map(|glyph| glyph.glyph)), (2, Some(ellipsis)), "lines cut by newlines end in one too");
    let fits = laid(&spec, "short\nlines", Flow { max_lines: 2, ..PLAIN });
    assert_ne!(fits.glyphs.last().map(|glyph| glyph.glyph), Some(ellipsis));
}

#[test]
fn alignment_places_each_line_and_the_lines_around_the_anchor() {
    let spec = font(0x1005, "Segoe UI", 20.0);
    let text = "Hi\nHello there";
    let left = laid(&spec, text, PLAIN);
    let ends = |layout: &TextLayout, line: f32| {
        let row: Vec<_> = layout.glyphs.iter().filter(|glyph| glyph.y == line).collect();
        (row[0].x, row.len())
    };
    let (top, bottom) = (left.glyphs[0].y, left.glyphs.last().unwrap().y);
    let centered = laid(&spec, text, Flow { align: align::CENTER, ..PLAIN });
    let right = laid(&spec, text, Flow { align: align::RIGHT, ..PLAIN });
    let hi = laid(&spec, "Hi", PLAIN).width;
    assert_eq!(ends(&left, top), (0.0, 2));
    assert!((ends(&centered, top).0 + hi / 2.0).abs() < 0.01);
    assert!((ends(&right, top).0 + hi).abs() < 0.01);
    assert!((ends(&right, bottom).0 + right.width).abs() < 0.01, "the widest line ends at the anchor too");
    let middle = laid(&spec, text, Flow { valign: valign::MIDDLE, ..PLAIN });
    let low = laid(&spec, text, Flow { valign: valign::BOTTOM, ..PLAIN });
    let baseline = laid(&spec, text, Flow { valign: valign::BASELINE, ..PLAIN });
    assert!((middle.glyphs[0].y - (top - left.height / 2.0)).abs() < 0.01);
    assert!((low.glyphs[0].y - (top - left.height)).abs() < 0.01);
    assert_eq!(baseline.glyphs[0].y, 0.0);
}

#[test]
fn characters_the_font_lacks_come_from_another_installed_font() {
    let spec = font(0x1006, "Segoe UI", 20.0);
    let mixed = laid(&spec, "A가漢", PLAIN);
    assert_eq!(mixed.glyphs.len(), 3);
    assert!(mixed.glyphs.iter().all(|glyph| glyph.glyph != 0));
    assert_eq!(mixed.glyphs[0].face, spec.face);
    assert_ne!(mixed.glyphs[1].face, spec.face, "Segoe UI has no Hangul");
    assert!(mixed.glyphs[2].x > mixed.glyphs[1].x + spec.size * 0.5, "a fallback glyph advances by its own width");
    let unknown = laid(&spec, "A\u{10FFFD}B", PLAIN);
    assert_eq!(unknown.glyphs.len(), 2, "a character no font has is left out, not drawn as a box");
}

#[test]
fn color_codes_switch_the_pen_and_the_previous_code_goes_back() {
    let spec = font(0x1007, "Segoe UI", 20.0);
    let layout = layout(&spec, b"a\x06b\x01c\nd", Pen::Own(0xff00_00ff), PLAIN);
    let pens: Vec<Pen> = layout.glyphs.iter().map(|glyph| layout.pens[usize::from(glyph.pen)]).collect();
    assert_eq!(pens, [Pen::Own(0xff00_00ff), Pen::Code(6), Pen::Own(0xff00_00ff), Pen::Own(0xff00_00ff)]);
}

#[test]
fn a_glyph_bitmap_keeps_its_coverage_and_its_distance_to_the_edge() {
    let spec = font(0x1008, "Segoe UI", 40.0);
    let (face, glyph, _) = glyph_of(&spec, &face(spec.face).unwrap(), 'O').unwrap();
    let plain = bitmap(GlyphKey { face, em: 40 * 64, glyph, sub: 0, spread: 0 });
    let spread = bitmap(GlyphKey { face, em: 40 * 64, glyph, sub: 0, spread: 8 });
    assert_eq!((spread.width - plain.width, spread.height - plain.height), (16, 16));
    assert_eq!(spread.left, plain.left - 8);
    let at = |bitmap: &GlyphBitmap, x: usize, y: usize| y * bitmap.width + x;
    assert!((0..plain.width).all(|x| plain.pixels[at(&plain, x, 0) * 2] == 0), "a transparent border");
    let middle = spread.height / 2;
    let drawn = |grown| Raster { em: 40.0, magnify: 1.0, spread: 8, grown, sub: false };
    let row: Vec<f32> = (0..spread.width).map(|x| cover(&spread, &drawn(None), at(&spread, x, middle))).collect();
    let first_ink = row.iter().position(|alpha| *alpha > 0.5).unwrap();
    let grown =
        |width| (0..spread.width).position(|x| cover(&spread, &drawn(Some(Grown { width, sigma: 0.0 })), at(&spread, x, middle)) > 0.5).unwrap();
    assert!(grown(3.0) + 2 <= first_ink && grown(3.0) + 4 >= first_ink, "an outline of 3 starts 3 pixels out: {} {first_ink}", grown(3.0));
    let soft = cover(&spread, &drawn(Some(Grown { width: 0.0, sigma: 2.0 })), at(&spread, first_ink - 3, middle));
    assert!(soft > 0.0 && soft < 0.3, "a shadow fades out past the edge: {soft}");
    let hollow = cover(&spread, &drawn(Some(Grown { width: 0.0, sigma: 2.0 })), at(&spread, spread.width / 2, middle));
    assert!(hollow < 0.5, "the hole of the O stays clear of its shadow's core: {hollow}");
}

#[test]
fn measuring_takes_the_sessions_font_and_needs_one() {
    let owner = 0x1009;
    assert!(measure(owner, 1, b"Hello", PLAIN).is_none());
    let spec = font(owner, "Segoe UI", 20.0);
    let layout = laid(&spec, "Hello\nworld", Flow { wrap: 30.0, ..PLAIN });
    assert_eq!(measure(owner, 1, b"Hello\nworld", Flow { wrap: 30.0, ..PLAIN }), Some((layout.width, layout.height)));
}

#[test]
fn a_large_glyph_is_rasterized_small_and_magnified_and_a_wide_growth_too() {
    let plain = raster(48.0, None);
    assert_eq!((plain.em, plain.magnify, plain.spread, plain.sub), (48.0, 1.0, 0, true));
    let outlined = raster(48.0, Some(Grown { width: 3.0, sigma: 0.0 }));
    assert_eq!((outlined.em, outlined.magnify, outlined.spread, outlined.sub), (48.0, 1.0, 8, false));
    let huge = raster(4096.0, None);
    assert!(huge.em <= RASTER_EM && huge.magnify == 16.0 && huge.spread == 2, "{huge:?}");
    let wide = raster(40.0, Some(Grown { width: 120.0, sigma: 10.0 }));
    assert!(wide.spread <= 32 && wide.magnify > 1.0 && wide.grown == Some(Grown { width: 120.0, sigma: 10.0 }), "{wide:?}");
    let widest = raster(40.0, Some(Grown { width: 100_000.0, sigma: 0.0 }));
    assert_eq!(widest.em, RASTER_LEAST);
    let held = widest.grown.unwrap().width;
    assert!(
        held < 100_000.0 && held / widest.magnify <= f32::from(widest.spread) - 2.0 + 0.01,
        "a growth the distance cannot hold is cut: {widest:?}"
    );
}

#[test]
fn a_bitmap_stays_small_whatever_the_size_and_growth_it_is_drawn_at() {
    let spec = font(0x100a, "Segoe UI", 2048.0);
    let (face, glyph, _) = glyph_of(&spec, &face(spec.face).unwrap(), 'W').unwrap();
    let placed = Placed { face, glyph, pen: 0, x: 0.0, y: 0.0, em: 2048.0 };
    for grown in [None, Some(Grown { width: 600.0, sigma: 0.0 }), Some(Grown { width: 30.0, sigma: 200.0 })] {
        let drawn = raster(2048.0 * 4.5, grown);
        let (key, at) = glyph_key(&placed, &drawn, [0.0; 2]);
        let made = bitmap(key);
        assert!(made.width > 0 && made.pixels.len() < 1 << 20, "{grown:?}: {}x{}", made.width, made.height);
        let rect = glyph_rect(&made, &drawn, at);
        assert!(rect[2] - rect[0] > 2048.0 * 4.5 * 0.6, "it is drawn at its size: {rect:?}");
        let edge = (0..made.width).map(|x| cover(&made, &drawn, made.height / 2 * made.width + x)).collect::<Vec<_>>();
        assert!(edge[0] < 0.01 && edge.iter().any(|alpha| *alpha > 0.5), "its border is clear and its body is ink");
    }
}

#[test]
fn a_glyph_asked_for_is_rasterized_on_the_glyph_thread() {
    let spec = font(0x100b, "Segoe UI", 31.0);
    let (face, glyph, _) = glyph_of(&spec, &face(spec.face).unwrap(), 'Q').unwrap();
    let key = GlyphKey { face, em: 31 * 64 + 7, glyph, sub: 3, spread: 4 };
    assert!(ready(key).is_none());
    want(key);
    want(key);
    let start = std::time::Instant::now();
    while ready(key).is_none() {
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "timed out");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(ready(key).unwrap().width > 0);
}

#[test]
fn a_long_paragraph_cut_to_one_line_ends_soon() {
    let spec = font(0x100c, "Segoe UI", 16.0);
    let text = "가".repeat(100_000);
    let start = std::time::Instant::now();
    let cut = laid(&spec, &text, Flow { wrap: 200.0, max_lines: 1, ..PLAIN });
    assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
    let ellipsis = glyph_of(&spec, &face(spec.face).unwrap(), ELLIPSIS).unwrap().1;
    assert_eq!((cut.lines, cut.glyphs.last().map(|glyph| glyph.glyph)), (1, Some(ellipsis)));
    assert!(cut.width <= 200.0 && cut.glyphs.len() > 5);
}

#[test]
fn a_negative_gap_measures_no_less_than_nothing() {
    let owner = 0x100d;
    font(owner, "Segoe UI", 16.0);
    let (width, height) = measure(owner, 1, b"ab\ncd", Flow { line_gap: -1000.0, letter_gap: -1000.0, ..PLAIN }).unwrap();
    assert_eq!((width, height), (0.0, 0.0));
}
#[test]
fn shelves_fill_rows_of_about_the_same_height_and_grow() {
    let mut shelves = Shelves::new(64, 32);
    assert_eq!(shelves.place(30, 10), Some([0, 0]));
    assert_eq!(shelves.place(30, 9), Some([30, 0]));
    assert_eq!(shelves.place(30, 10), Some([0, 10]));
    assert_eq!(shelves.place(10, 20), None);
    assert_eq!(shelves.place(65, 1), None);
    shelves.grow(128, 64);
    assert_eq!(shelves.place(60, 10), Some([60, 0]), "a row reaches the new width");
    assert_eq!(shelves.place(10, 20), Some([0, 20]));
    shelves.clear();
    assert_eq!(shelves.place(10, 20), Some([0, 0]));
}

#[test]
fn shelves_give_back_freed_room_and_empty_rows_at_the_bottom() {
    let mut shelves = Shelves::new(64, 32);
    let first = shelves.place(30, 10).unwrap();
    let second = shelves.place(30, 10).unwrap();
    let below = shelves.place(20, 20).unwrap();
    assert_eq!((first, second, below), ([0, 0], [30, 0], [0, 10]));
    shelves.free(first, 30);
    assert_eq!(shelves.place(20, 9), Some([0, 0]), "the room freed in its row");
    shelves.free(below, 20);
    assert_eq!(shelves.place(60, 20), Some([0, 10]), "the empty bottom row given back whole");
    shelves.free([0, 0], 20);
    shelves.free(second, 30);
    assert_eq!(shelves.place(64, 8), Some([0, 0]), "an empty row takes a lower rectangle");
}

#[test]
fn a_font_file_read_once_draws_and_measures_as_an_installed_family_does() {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let bytes = std::fs::read(std::path::Path::new(&windows).join("Fonts").join("segoeui.ttf")).expect("Segoe UI's file");
    let owner = 0x1501;
    let reads = std::cell::Cell::new(0);
    let read = || {
        reads.set(reads.get() + 1);
        Some(bytes.clone())
    };
    set_file(owner, 1, 1, "fonts/segoeui.ttf", read, 20.0, 400, false).unwrap();
    set_file(owner, 2, 1, "fonts/segoeui.ttf", read, 20.0, 700, true).unwrap();
    assert_eq!(reads.get(), 1, "a file is read once per process");
    set_file(owner, 4, 2, "fonts/segoeui.ttf", read, 20.0, 400, false).unwrap();
    assert_eq!(reads.get(), 2, "the same path of another install is another file");
    let file = measure(owner, 1, "Wi 가".as_bytes(), PLAIN).unwrap();
    let installed = font(owner + 1, "Segoe UI", 20.0);
    let family = measure(owner + 1, 1, "Wi 가".as_bytes(), PLAIN).unwrap();
    assert_eq!(file, family, "the file lays out as its installed family, a fallback for the character it lacks");
    assert!(measure(owner, 2, b"Wi", PLAIN).unwrap().0 >= measure(owner, 1, b"Wi", PLAIN).unwrap().0);
    assert_eq!(set_file(owner, 3, 1, "fonts/none.ttf", || Some(b"not a font".to_vec()), 20.0, 400, false), Err(FontError::FontFileNotFound));
    assert!(spec(owner, 3).is_none() && installed.size == 20.0);
    remove_owner(owner);
    remove_owner(owner + 1);
}

fn system_font_file(name: &str) -> Vec<u8> {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_owned());
    std::fs::read(std::path::Path::new(&windows).join("Fonts").join(name)).expect("a font file of Windows")
}

#[test]
fn game_faces_draw_each_character_in_the_face_the_game_tries_first_that_has_it() {
    let (latin, korean) = (system_font_file("segoeui.ttf"), system_font_file("malgun.ttf"));
    let owner = 0x1601;
    let (latin, korean) = (FaceFile { bytes: latin, index: 0 }, FaceFile { bytes: korean, index: 0 });
    let font = GameFont { faces: vec![Some(latin.clone()), Some(korean.clone()), None, None, None], priority: vec![0] };
    set_game(owner, 1, &font, 20.0, 400, false).unwrap();
    let spec = spec(owner, 1).unwrap();
    let faces = game_faces(spec.faces).unwrap();
    let (korean_face, scale) = faces.faces[1].unwrap();
    assert_eq!(faces.faces[0].map(|(face, _)| face), Some(spec.face));
    let expected = game_font::em_per_height(&korean).unwrap() / game_font::em_per_height(&latin).unwrap();
    assert!((scale - expected).abs() < 1e-6);
    let mixed = laid(&spec, "A가", PLAIN);
    assert_eq!(mixed.glyphs[0].face, spec.face);
    assert_eq!(mixed.glyphs[1].face, korean_face, "Hangul takes the Korean face first");
    assert!((mixed.glyphs[1].em - 20.0 * scale).abs() < 1e-4, "each face at the size the game draws it at");
    let korean_first = GameFont { priority: vec![1, 0], ..font.clone() };
    set_game(owner, 2, &korean_first, 20.0, 400, false).unwrap();
    let spec = super::spec(owner, 2).unwrap();
    assert_eq!(laid(&spec, "A", PLAIN).glyphs[0].face, korean_face, "the order picks the face for other characters");
    let empty = GameFont { faces: vec![None, Some(korean)], priority: vec![1] };
    assert_eq!(set_game(owner, 3, &empty, 20.0, 400, false), Err(FontError::FontFileNotFound), "the last face draws what no face has");
    remove_owner(owner);
}
