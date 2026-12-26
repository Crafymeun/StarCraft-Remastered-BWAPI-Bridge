use std::cell::Cell;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use bwrapi_protocol::draw::{coordinates, filter_kind, image_flag, shape_kind, target, DrawShape, FILTER_PARAMS, TEXT_COLORS};

use crate::anchor::{self, Depth};
use crate::bitmap::{self, text_code, Canvas, Font, Rect, COLOR_ROWS, INVISIBLE_PIXELS};
use crate::font::{self, Flow, FontSpec, GlyphBitmap, GlyphKey};
use crate::gpu::{Dash, Look, Paint, Prim};
use crate::lock;

use super::colors::{Colors, Pen, WHITE_ROW};

use super::filter::{clear_filter, filter_pixels, filter_set, filter_size, Filter, FILTERED, FILTERS};
use super::images::{buffer, remove_images, set_image, Image, ImageKey, ImageSink, Images, Sent, IMAGES};

use super::motion::{Live, Motion, Pose};

use super::atlas::{Atlas, Place, ATLAS_GRID, ATLAS_PAGE, ATLAS_WHITE};
use super::figure::{box_outline, ellipse_outline, even};
use super::letters::{LetterPages, LETTER_PAGE};
use super::mesh::{Ink, Mesh, Run, Vertex};
use super::picture::{Picture, Scene};
use super::space::{Space, View};
use super::text::{measure, text_extent, Glyph, Glyphs, Texts};
use super::*;

const VIEW: View = View {
    width: 640.0,
    height: 480.0,
    window: (1920.0, 1440.0),
    place: bitmap::View { map: (100, 200), mouse: (10, 20), zoom: 1.0 },
    targets: None,
};

struct Fixed;

impl Glyphs for Fixed {
    fn glyph(&mut self, _font: usize, character: char) -> Option<Glyph> {
        let blank = character == ' ';
        Some(Glyph {
            page: u32::from(('\u{ac00}'..='\u{d7a3}').contains(&character)),
            bearing: [-1.0, -2.0],
            size: if blank { [0.0, 0.0] } else { [20.0, 24.0] },
            atlas: [100.0, 200.0],
            advance: 8.0,
        })
    }
    fn line_height(&mut self, _font: usize) -> f32 {
        10.0
    }
    fn atlas_size(&self) -> f32 {
        1000.0
    }
    fn pixel_scale(&mut self, _font: usize) -> f32 {
        2.0
    }
}

fn shape(kind: u8, coordinates: u8, points: [i32; 6], solid: bool) -> DrawShape {
    let [x1, y1, x2, y2, extra1, extra2] = points;
    DrawShape { kind, coordinates, solid: u8::from(solid), x1, y1, x2, y2, extra1, extra2, ..DrawShape::default() }
}

fn text_shape(coordinates: u8, x: i32, y: i32, text: &str, offset: usize) -> DrawShape {
    let mut shape = shape(shape_kind::TEXT, coordinates, [x, y, 0, 0, 0, 0], false);
    shape.data_offset = offset as u32;
    shape.data_len = text.len() as u32;
    shape
}

fn list(shapes: Vec<DrawShape>, text: &str, palette: bool) -> DrawList {
    let text_colors = std::array::from_fn(|code| code as u32);
    DrawList { shapes, text: text.as_bytes().to_vec().into(), palette, text_colors, ..DrawList::new(1) }
}

fn fallback(shapes: Vec<DrawShape>, text: &str) -> Mesh {
    truetype(&list(shapes, text, false), &VIEW)
}

fn truetype(list: &DrawList, view: &View) -> Mesh {
    let (palette, font) = game_colors();
    let used = Cell::new([0; 4]);
    let colors = Colors::new(list, GameColors { palette: &palette, font: &font }, &used);
    let mut mesh = Mesh::default();
    mesh.text(list, view, &colors, &mut Fixed, true);
    mesh
}

fn corners(quad: &[Vertex; 4]) -> [(f32, f32); 4] {
    quad.each_ref().map(|vertex| {
        let (x, y) = (vertex.x * 640.0, (1.0 - vertex.y) * 480.0);
        ((x * 100.0).round() / 100.0, (y * 100.0).round() / 100.0)
    })
}

fn game_colors() -> (Palette, FontColors) {
    let palette = std::array::from_fn(|index| 0xff00_0000 | ((index as u32) * 0x0001_0101));
    let mut font = [[0; 8]; 24];
    for (row, steps) in font.iter_mut().enumerate() {
        *steps = std::array::from_fn(|step| (row * 8 + step) as u8);
    }
    font[WHITE_ROW] = std::array::from_fn(|step| (step as u8 + 1) * 10);
    (palette, font)
}

fn bitmap_fonts() -> [Font; 4] {
    let mut bytes = b"FONT".to_vec();
    bytes.extend_from_slice(&[b'A', b'A', 4, 5]);
    bytes.extend_from_slice(&12u32.to_le_bytes());
    bytes.extend_from_slice(&[1, 1, 0, 0, 1]);
    std::array::from_fn(|_| Font::parse(&bytes).unwrap())
}

fn scene(generation: u64) -> Scene {
    Scene { generation, width: 16, height: 8, target_height: 480, map: None, mouse: None, fonts: true, motion: 0 }
}

#[test]
fn the_shape_is_the_abi_record() {
    assert_eq!(std::mem::size_of::<DrawShape>(), 232);
    assert_eq!(std::mem::offset_of!(DrawShape, target_id), 160);
    assert_eq!(std::mem::offset_of!(DrawShape, x1), 4);
    assert_eq!(std::mem::offset_of!(DrawShape, color), 28);
    assert_eq!(std::mem::offset_of!(DrawShape, data_len), 36);
    assert_eq!(std::mem::offset_of!(DrawShape, anchor_x), 40);
    assert_eq!(std::mem::offset_of!(DrawShape, image), 48);
    assert_eq!(std::mem::offset_of!(DrawShape, slice), 68);
    assert_eq!(std::mem::offset_of!(DrawShape, stroke), 76);
    assert_eq!(std::mem::offset_of!(DrawShape, color2), 88);
    assert_eq!(std::mem::offset_of!(DrawShape, arc_sweep), 108);
    assert_eq!(std::mem::size_of::<Vertex>(), 20);
}

#[test]
fn palette_colors_take_the_current_palette_and_the_game_text_colors() {
    let (palette, font) = game_colors();
    let used = Cell::new([0; 4]);
    let colors = Colors::new(&list(vec![], "", true), GameColors { palette: &palette, font: &font }, &used);
    assert_eq!(colors.shape(0x1234_5605), palette[5]);
    assert_eq!(colors.glyph(Pen::Code(5), 4), palette[28]);
    assert_eq!(colors.pen(0x1234_5678), Pen::Code(2), "a palette list's text starts in the game's code 2");
    assert_eq!(used.get(), [1 << 5 | 1 << 28, 0, 0, 0]);
}

#[test]
fn rgba_text_steps_are_shaded_like_the_white_row() {
    let (palette, font) = game_colors();
    let used = Cell::new([0; 4]);
    let mut rgba = list(vec![], "", false);
    rgba.text_colors[4] = 0x80c0_4020;
    let colors = Colors::new(&rgba, GameColors { palette: &palette, font: &font }, &used);
    assert_eq!(colors.shape(0x1234_5678), 0x1234_5678);
    assert_eq!(colors.glyph(Pen::Code(4), 1), 0x80c0_4020);
    assert_eq!(colors.glyph(Pen::Code(4), 0), 0x8060_2010);
    assert_eq!(colors.glyph(Pen::Code(4), 3), 0x80ff_8040);
    assert_eq!(colors.glyph(Pen::Own(0x80c0_4020), 0), 0x8060_2010);
    assert_eq!(used.get()[1], 1 << 6 | 1 << 16);
}

#[test]
fn rgba_text_starts_in_its_shape_color_and_a_code_of_color_0_takes_the_game_color() {
    let (palette, font) = game_colors();
    let used = Cell::new([0; 4]);
    let mut rgba = list(vec![], "", false);
    rgba.text_colors = [0; TEXT_COLORS];
    rgba.text_colors[3] = 0xff00_ff00;
    let colors = Colors::new(&rgba, GameColors { palette: &palette, font: &font }, &used);
    assert_eq!(colors.pen(0x8011_2233), Pen::Own(0x8011_2233));
    assert_eq!(colors.pen(0), Pen::Game(2));
    assert_eq!(colors.glyph(colors.pen(0), 1), palette[usize::from(font[0][1])], "color 0 is the game's default text color");
    assert_eq!(colors.glyph(Pen::Code(3), 1), 0xff00_ff00);
    assert_eq!(colors.glyph(Pen::Code(6), 1), palette[usize::from(font[usize::from(COLOR_ROWS[6])][1])]);
    rgba.text_colors[2] = 0xff12_3456;
    let colors = Colors::new(&rgba, GameColors { palette: &palette, font: &font }, &used);
    assert_eq!(colors.glyph(Pen::Game(2), 1), palette[usize::from(font[0][1])], "the starting color is the game's, not code 2's");
    assert_eq!(colors.glyph(Pen::Code(2), 1), 0xff12_3456);
    assert_eq!(colors.glyph(Pen::of_code(text_code::INVISIBLE2), 1), palette[usize::from(INVISIBLE_PIXELS[1])]);
}

#[test]
fn truetype_rgba_text_takes_its_shape_color_then_its_codes_then_goes_back() {
    let text = "a\x03b\x01c\x06d";
    let label = DrawShape { color: 0xff33_2211, ..text_shape(coordinates::SCREEN, 0, 0, text, 0) };
    let mut rgba = DrawList { sharp: true, ..list(vec![label], text, false) };
    rgba.text_colors = [0; TEXT_COLORS];
    rgba.text_colors[3] = 0xff00_00ff;
    let (palette, font) = game_colors();
    let colors: Vec<u32> = truetype(&rgba, &VIEW).quads.iter().map(|quad| quad[0].rgba).collect();
    assert_eq!(colors, [0xff33_2211, 0xff00_00ff, 0xff33_2211, palette[usize::from(font[usize::from(COLOR_ROWS[6])][1])]]);
    let plain = DrawList { shapes: vec![text_shape(coordinates::SCREEN, 0, 0, text, 0)], ..rgba };
    assert_eq!(truetype(&plain, &VIEW).quads[0][0].rgba, palette[usize::from(font[0][1])], "color 0 shows in the game's color");
}

#[test]
fn the_canvas_comes_first_and_wide_characters_go_to_the_truetype_font() {
    let (palette, font) = game_colors();
    let fonts = bitmap_fonts();
    let text = "A\u{d55c}";
    let shapes = vec![shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 3, 3, 0, 0], true), text_shape(coordinates::SCREEN, 5, 4, text, 0)];
    let mut boxes = list(shapes, text, true);
    boxes.shapes[0].color = 9;
    let mut picture = Picture::default();
    let game = GameColors { palette: &palette, font: &font };
    picture.draw(scene(1), &VIEW, game, Some(&fonts), &[Arc::new(boxes)], &mut Fixed);
    let canvas = picture.canvas.as_ref().unwrap();
    assert_eq!((canvas.get(1, 1), canvas.get(5, 4)), (Some(palette[9]), Some(palette[1])));
    let runs: Vec<_> = picture.mesh.runs.iter().map(|run| (run.ink, run.quads)).collect();
    assert_eq!(runs, [(Ink::Canvas, 1), (Ink::Glyphs { font: 0, page: 1 }, 1)]);
    assert_eq!(corners(&picture.mesh.quads[1])[0], (5.0, 2.0));
    assert_eq!(picture.pending, Some(Rect { left: 0, top: 0, right: 16, bottom: 8 }));
    picture.pending = None;
    let moved = list(vec![shape(shape_kind::DOT, coordinates::SCREEN, [10, 6, 0, 0, 0, 0], false)], "", true);
    picture.draw(scene(2), &VIEW, game, Some(&fonts), &[Arc::new(moved)], &mut Fixed);
    assert_eq!(picture.pending, Some(Rect { left: 1, top: 1, right: 11, bottom: 7 }));
    assert_eq!(picture.canvas.as_ref().unwrap().get(1, 1), Some(0));
}

#[test]
fn a_canvas_back_at_an_earlier_size_uploads_all_of_it() {
    let (palette, font) = game_colors();
    let game = GameColors { palette: &palette, font: &font };
    let dot = |x| Arc::new(list(vec![shape(shape_kind::DOT, coordinates::SCREEN, [x, 1, 0, 0, 0, 0], false)], "", true));
    let mut picture = Picture::default();
    picture.draw(scene(1), &VIEW, game, None, &[dot(2)], &mut Fixed);
    picture.pending = None;
    picture.draw(Scene { width: 12, ..scene(2) }, &VIEW, game, None, &[], &mut Fixed);
    picture.draw(scene(3), &VIEW, game, None, &[dot(9)], &mut Fixed);
    assert_eq!(picture.pending, Some(Rect { left: 0, top: 0, right: 16, bottom: 8 }));
}

#[test]
fn without_bitmap_fonts_all_text_takes_the_truetype_font() {
    let (palette, font) = game_colors();
    let text = "A";
    let mut picture = Picture::default();
    let label = list(vec![text_shape(coordinates::SCREEN, 5, 4, text, 0)], text, true);
    let game = GameColors { palette: &palette, font: &font };
    picture.draw(scene(1), &VIEW, game, None, &[Arc::new(label)], &mut Fixed);
    assert_eq!(picture.canvas.as_ref().unwrap().dirty(), None);
    let runs: Vec<_> = picture.mesh.runs.iter().map(|run| (run.ink, run.quads)).collect();
    assert_eq!(runs, [(Ink::Glyphs { font: 0, page: 0 }, 1)]);
    assert_eq!(picture.mesh.quads[0][0].rgba, palette[1]);
}

struct NotReady;

impl Glyphs for NotReady {
    fn glyph(&mut self, _font: usize, _character: char) -> Option<Glyph> {
        None
    }
    fn atlas_size(&self) -> f32 {
        1000.0
    }
    fn pixel_scale(&mut self, _font: usize) -> f32 {
        2.0
    }
    fn line_height(&mut self, _font: usize) -> f32 {
        10.0
    }
}

#[test]
fn truetype_text_appears_when_its_glyphs_become_ready_without_a_new_scene() {
    let (palette, font) = game_colors();
    let fonts = bitmap_fonts();
    let text = "\u{d55c}";
    let label = list(vec![text_shape(coordinates::SCREEN, 5, 4, text, 0)], text, true);
    let mut picture = Picture::default();
    let game = GameColors { palette: &palette, font: &font };
    picture.draw(scene(1), &VIEW, game, Some(&fonts), &[Arc::new(label)], &mut NotReady);
    assert!(picture.mesh.quads.is_empty());
    assert!(!picture.blank());
    picture.compose(&VIEW, game, &mut Fixed);
    assert_eq!(picture.mesh.quads.len(), 1);
}

#[test]
fn bitmap_text_after_a_wide_character_without_a_width_moves_once_the_width_is_there() {
    let (palette, font) = game_colors();
    let fonts = bitmap_fonts();
    let text = "\u{d55c}A";
    let label = Arc::new(list(vec![text_shape(coordinates::SCREEN, 5, 4, text, 0)], text, true));
    let mut picture = Picture::default();
    let game = GameColors { palette: &palette, font: &font };
    picture.draw(scene(1), &VIEW, game, Some(&fonts), &[Arc::clone(&label)], &mut NotReady);
    assert_eq!(picture.canvas.as_ref().unwrap().get(5, 4), Some(palette[1]));
    assert!(!picture.arrived(&mut NotReady));
    assert!(picture.arrived(&mut Fixed));
    picture.draw(scene(1), &VIEW, game, Some(&fonts), &[label], &mut Fixed);
    let canvas = picture.canvas.as_ref().unwrap();
    assert_eq!((canvas.get(5, 4), canvas.get(13, 4)), (Some(0), Some(palette[1])));
    assert!(!picture.arrived(&mut Fixed));
}

#[test]
fn a_drawn_canvas_is_kept_until_the_scene_or_a_palette_color_it_uses_changes() {
    let (palette, font) = game_colors();
    let mut dot = list(vec![shape(shape_kind::DOT, coordinates::SCREEN, [1, 1, 0, 0, 0, 0], false)], "", true);
    dot.shapes[0].color = 7;
    let mut picture = Picture::default();
    assert!(!picture.shows(&scene(1), &palette));
    let game = GameColors { palette: &palette, font: &font };
    picture.draw(scene(1), &VIEW, game, None, &[Arc::new(dot)], &mut Fixed);
    assert!(picture.shows(&scene(1), &palette));
    assert!(!picture.shows(&scene(2), &palette));
    assert!(!picture.shows(&Scene { map: Some(((0, 0), 1.0f32.to_bits())), ..scene(1) }, &palette));
    let mut cycled = palette;
    cycled[8] = 0;
    assert!(picture.shows(&scene(1), &cycled));
    cycled[7] = 0;
    assert!(!picture.shows(&scene(1), &cycled));
}

#[test]
fn truetype_text_follows_its_control_codes() {
    let text = ["a", "\x06b", "\x01c", "\n\x0fd", "\x0be", "\x01\u{d55c}"].concat();
    let mesh = fallback(vec![text_shape(coordinates::SCREEN, 100, 50, &text, 0)], &text);
    let glyphs: Vec<_> = mesh.quads.iter().map(|quad| (corners(quad)[0], quad[0].rgba, quad[0].u, quad[2].v)).collect();
    assert_eq!(
        glyphs,
        vec![
            ((99.0, 48.0), GAME_TEXT, 0.1, 0.224),
            ((107.0, 48.0), 6, 0.1, 0.224),
            ((115.0, 48.0), GAME_TEXT, 0.1, 0.224),
            ((99.0, 58.0), 15, 0.1, 0.224),
            ((107.0, 58.0), 0xff00_0000, 0.1, 0.224),
            ((115.0, 58.0), GAME_TEXT, 0.1, 0.224),
        ]
    );
    assert_eq!(
        mesh.runs,
        vec![
            Run { ink: Ink::Glyphs { font: 0, page: 0 }, place: Depth::Console, first: 0, quads: 5 },
            Run { ink: Ink::Glyphs { font: 0, page: 1 }, place: Depth::Console, first: 5, quads: 1 },
        ]
    );
}

#[test]
fn truetype_text_moves_with_its_coordinates_and_aligns_across_the_screen_by_its_whole_width() {
    let text = "\x12ab\nabcd";
    let center_text = "\x13ab";
    let tabbed = "\tx";
    let x_at = text.len() + center_text.len();
    let shapes = vec![
        text_shape(coordinates::SCREEN, 0, 0, text, 0),
        text_shape(coordinates::SCREEN, 0, 0, center_text, text.len()),
        text_shape(coordinates::MAP, 101, 201, "x", x_at),
        text_shape(coordinates::MOUSE, 1, 1, "x", x_at),
        text_shape(coordinates::SCREEN, 0, 0, tabbed, x_at + 1),
    ];
    let mesh = fallback(shapes, &format!("{text}{center_text}x{tabbed}"));
    let x: Vec<f32> = mesh.quads.iter().map(|quad| corners(quad)[0].0).collect();
    assert_eq!(x, vec![591.0, 599.0, -1.0, 7.0, 15.0, 23.0, 311.0, 319.0, 0.0, 10.0, 31.0]);
}

#[test]
fn truetype_map_text_starts_where_the_zoomed_map_puts_it() {
    let shapes = vec![
        text_shape(coordinates::MAP, 103, 203, "x", 0),
        text_shape(coordinates::SCREEN, 1, 1, "x", 0),
        text_shape(coordinates::MOUSE, 1, 1, "x", 0),
    ];
    let list = list(shapes, "x", false);
    let at = |zoom: f32| {
        let view = View { place: bitmap::View { zoom, ..VIEW.place }, ..VIEW };
        truetype(&list, &view).quads.iter().map(|quad| corners(quad)[0]).collect::<Vec<_>>()
    };
    assert_eq!(at(1.0), [(2.0, 1.0), (0.0, -1.0), (10.0, 19.0)]);
    assert_eq!(at(2.0), [(5.0, 4.0), (0.0, -1.0), (10.0, 19.0)]);
    assert_eq!(at(0.5), [(1.0, 0.0), (0.0, -1.0), (10.0, 19.0)]);
}

/// Where the pen stands after `text` in the window pixels of a list on the screen's corner: the text drawn with one more
/// character after it, whose quad starts one bearing before the pen.
fn pen_after(text: &str, sharp: bool) -> f64 {
    let marked = format!("{text}x");
    let list = DrawList { sharp, ..list(vec![text_shape(coordinates::SCREEN, 0, 0, &marked, 0)], &marked, false) };
    let mesh = truetype(&list, &VIEW);
    let unit = Space { view: &VIEW, sharp, text: &[], pixels: 0 }.unit().0;
    let width = Space { view: &VIEW, sharp, text: &[], pixels: 0 }.size().0;
    f64::from(mesh.quads.last().unwrap()[0].x) * width + unit
}

#[test]
fn truetype_text_measures_the_pen_travel_it_draws_with() {
    for text in ["a", "abc", "a\tb", "\x06a\x01b\x0b\x14c", "a\u{d55c}b", "\ta\t"] {
        let game = text_extent(text, 0, (1.0, 1.0), &mut Fixed);
        assert_eq!((round(game.0), game.1), (round(pen_after(text, false)), 10.0), "{text:?}");
        let unit = Space { view: &VIEW, sharp: true, text: &[], pixels: 0 }.unit();
        assert_eq!(unit, (3.0, 3.0));
        let render = text_extent(text, 0, unit, &mut Fixed);
        assert_eq!((round(render.0), render.1), (round(pen_after(text, true)), 30.0), "{text:?}");
    }
    assert_eq!(text_extent("", 0, (1.0, 1.0), &mut Fixed), (0.0, 10.0));
}

#[test]
fn truetype_text_measures_its_widest_line_and_its_lines() {
    let extent = |text: &str| text_extent(text, 0, (1.0, 1.0), &mut Fixed);
    assert_eq!(extent("ab\nabcd\nabc"), (32.0, 30.0));
    assert_eq!(extent("a\n\n"), (8.0, 30.0));
    assert_eq!(extent("a\tb\nabc"), (48.0, 20.0));
    assert_eq!(text_extent("a\tb\nabc", 0, (2.0, 1.5), &mut Fixed), (96.0, 30.0));
}

#[test]
fn a_list_with_bitmap_fonts_measures_the_canvas_pen_and_sends_wide_characters_to_the_truetype_font() {
    let fonts = bitmap_fonts();
    let bitmap = |text: &str| measure(text.as_bytes(), 0, (1.0, 1.0), Some(&fonts[0]), &mut Fixed);
    assert_eq!(bitmap("AA\nA"), (2.0, 10.0));
    assert_eq!(bitmap("A\u{d55c}"), (9.0, 5.0));
    assert_eq!(bitmap("\x06A\x12"), (1.0, 5.0));
    assert_eq!(measure(b"AA\nA", 0, (1.0, 1.0), None, &mut Fixed), (16.0, 20.0));
}

#[test]
fn a_text_shape_outside_the_text_is_refused() {
    let mut text_shape = shape(shape_kind::TEXT, coordinates::SCREEN, [0; 6], false);
    text_shape.data_offset = 2;
    text_shape.data_len = 2;
    assert!(set(1, &[text_shape], b"abc", &[], false, false, &[0; TEXT_COLORS]).is_err());
    assert!(shapes_of(1).is_empty());
    text_shape.data_offset = 1;
    assert!(set(1, &[text_shape], b"abc", &[], false, false, &[0; TEXT_COLORS]).is_ok());
    assert_eq!(shapes_of(1), vec![text_shape]);
    assert!(set(1, &[], b"", &[], false, false, &[0; TEXT_COLORS]).is_ok());
    assert!(shapes_of(1).is_empty());
    remove(1);
}

#[test]
fn an_image_shape_needs_its_pixels_and_a_matching_size() {
    let pixels = [7u8; 24];
    let mut image = shape(shape_kind::IMAGE, coordinates::SCREEN, [0, 0, 4, 4, 3, 2], false);
    image.data_len = 24;
    assert_eq!(set(2, &[image], b"", &pixels, false, false, &[0; TEXT_COLORS]), Ok(()));
    assert_eq!(shapes_of(2), vec![image]);
    let refused = |image: DrawShape, pixels: &[u8]| set(2, &[image], b"", pixels, false, false, &[0; TEXT_COLORS]);
    assert_eq!(refused(image, &pixels[..23]), Err(DrawError::PixelsOutside));
    assert_eq!(refused(DrawShape { data_offset: 1, ..image }, &pixels), Err(DrawError::PixelsOutside));
    assert_eq!(refused(DrawShape { data_offset: u32::MAX, ..image }, &pixels), Err(DrawError::PixelsOutside));
    assert_eq!(refused(DrawShape { data_len: 20, ..image }, &pixels), Err(DrawError::ImageSize));
    assert_eq!(refused(DrawShape { extra1: 0, ..image }, &pixels), Err(DrawError::ImageSize));
    assert_eq!(refused(DrawShape { extra2: -2, extra1: -3, ..image }, &pixels), Err(DrawError::ImageSize));
    assert_eq!(shapes_of(2), vec![image]);
    remove(2);
}

fn shapes_of(owner: usize) -> Vec<DrawShape> {
    let lists = lock(&LISTS);
    lists.iter().find(|(key, _)| *key == owner).map(|(_, list)| list.shapes.clone()).unwrap_or_default()
}

#[test]
fn each_session_replaces_only_its_own_list_and_closing_drops_it() {
    let dot = shape(shape_kind::DOT, coordinates::SCREEN, [1, 1, 0, 0, 0, 0], false);
    let other = shape(shape_kind::DOT, coordinates::SCREEN, [2, 2, 0, 0, 0, 0], false);
    set(20, &[dot], b"", &[], true, false, &[0; TEXT_COLORS]).unwrap();
    set(21, &[other, other], b"", &[], false, false, &[0; TEXT_COLORS]).unwrap();
    assert_eq!((shapes_of(20).len(), shapes_of(21).len()), (1, 2));
    set(20, &[other], b"", &[], true, false, &[0; TEXT_COLORS]).unwrap();
    assert_eq!((shapes_of(20), shapes_of(21).len()), (vec![other], 2));
    remove(20);
    assert_eq!((shapes_of(20).len(), shapes_of(21).len()), (0, 2));
    remove(21);
    assert!(shapes_of(21).is_empty());
}

fn top_filter() -> Option<Filter> {
    FILTERS.top()
}

#[test]
fn the_last_filter_set_shows_and_closing_a_session_drops_its_own() {
    filter_set(30, filter_kind::TINT, 0.5, &[1.0, 0.0, 0.0, 1.0]);
    filter_set(31, filter_kind::SCANLINE, 2.0, &[]);
    assert_eq!(top_filter().map(|filter| (filter.kind, filter.strength)), Some((filter_kind::SCANLINE, 1.0)));
    clear_filter(31);
    assert_eq!(top_filter().map(|filter| filter.kind), Some(filter_kind::TINT));
    filter_set(30, filter_kind::VIGNETTE, 0.0, &[]);
    assert!(top_filter().is_none());
    assert!(!FILTERED.load(Ordering::Acquire));
    filter_set(30, filter_kind::TINT, 0.5, &[f32::NAN, 1.0, 0.0, 1.0]);
    let shown = top_filter();
    assert_eq!(shown, top_filter(), "a filter with a NaN param is never the one already shown");
    assert_eq!(shown.map(|filter| filter.params), Some([0.0, 1.0, 0.0, 1.0]));
    clear_filter(30);
}

#[test]
fn filters_make_their_pattern() {
    let filter = |kind, strength, params| Filter { kind, strength, params };
    let tint = filter(filter_kind::TINT, 0.5, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(filter_pixels(&tint, filter_size(tint.kind, 1080)), vec![0x8000_00ff]);
    let black = filter(filter_kind::TINT, 1.0, [0.0; FILTER_PARAMS]);
    assert_eq!(filter_pixels(&black, (1, 1)), vec![0xff00_0000]);
    let lines = filter(filter_kind::SCANLINE, 1.0, [0.0; FILTER_PARAMS]);
    assert_eq!(filter_size(lines.kind, 1080), (1, 1080));
    assert_eq!(filter_pixels(&lines, (1, 4)), vec![0, 0xff00_0000, 0, 0xff00_0000]);
    let vignette = filter(filter_kind::VIGNETTE, 1.0, [0.0; FILTER_PARAMS]);
    let size = filter_size(vignette.kind, 1080);
    let pixels = filter_pixels(&vignette, size);
    let alpha = |x: usize, y: usize| pixels[y * size.0 + x] >> 24;
    assert_eq!(alpha(size.0 / 2, size.1 / 2), 0);
    assert!(alpha(0, 0) > 200 && alpha(0, 0) > alpha(size.0 / 4, size.1 / 4));
}

const INK: u32 = 0x8033_6699;
/// The game's default text color in [`game_colors`].
const GAME_TEXT: u32 = 0xff01_0101;
const WHITE_UV: f32 = 2.0 / 64.0;

fn sharp(shapes: Vec<DrawShape>) -> DrawList {
    DrawList { sharp: true, ..list(shapes, "", false) }
}

fn inked(kind: u8, coordinates: u8, points: [i32; 6], solid: bool, stroke: i32) -> DrawShape {
    DrawShape { color: INK, stroke, ..shape(kind, coordinates, points, solid) }
}

fn sprite(image: u32, corners: [i32; 4], source: [i32; 4]) -> DrawShape {
    let [x1, y1, x2, y2] = corners;
    let [source_x, source_y, source_width, source_height] = source;
    DrawShape {
        kind: shape_kind::SPRITE,
        coordinates: coordinates::SCREEN,
        x1,
        y1,
        x2,
        y2,
        image,
        source_x,
        source_y,
        source_width,
        source_height,
        color: INK,
        ..DrawShape::default()
    }
}

fn image_of(width: usize, height: usize, seed: u8) -> Arc<Image> {
    let pixels: Vec<u8> = (0..width * height * 4).map(|at| (at as u8).wrapping_mul(7).wrapping_add(seed)).collect();
    Arc::new(Image { width, height, bytes: Arc::new(pixels), offset: 0, look: Look::default() })
}

fn pixel_of(image: &Image, x: usize, y: usize) -> u32 {
    let at = (y * image.width + x) * 4;
    u32::from_le_bytes(image.pixels()[at..at + 4].try_into().unwrap())
}

fn atlas_of(entries: Vec<((usize, ImageKey), Arc<Image>)>) -> Atlas {
    let mut atlas = Atlas::default();
    atlas.follow(&Images { version: 1, entries, ..Images::default() });
    atlas
}

fn quads_of(list: &DrawList, view: &View, atlas: &Atlas) -> Mesh {
    let (palette, font) = game_colors();
    let used = Cell::new([0; 4]);
    let colors = Colors::new(list, GameColors { palette: &palette, font: &font }, &used);
    let mut mesh = Mesh::default();
    mesh.quads(list, view, &colors, atlas, &mut LetterPages::default(), &mut Texts::default());
    mesh
}

fn drawn(shapes: Vec<DrawShape>) -> Mesh {
    quads_of(&sharp(shapes), &VIEW, &atlas_of(vec![]))
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn window(quad: &[Vertex; 4]) -> [(f64, f64); 4] {
    quad.each_ref().map(|vertex| (round(f64::from(vertex.x) * 1920.0), round((1.0 - f64::from(vertex.y)) * 1440.0)))
}

/// Left, top, right and bottom in window pixels.
fn bounds(quad: &[Vertex; 4]) -> (f64, f64, f64, f64) {
    let corners = window(quad);
    let low = |pick: fn(&(f64, f64)) -> f64| corners.iter().map(pick).fold(f64::MAX, f64::min);
    let high = |pick: fn(&(f64, f64)) -> f64| corners.iter().map(pick).fold(f64::MIN, f64::max);
    (low(|p| p.0), low(|p| p.1), high(|p| p.0), high(|p| p.1))
}

fn uv(quad: &[Vertex; 4]) -> [(f32, f32); 4] {
    quad.each_ref().map(|vertex| (vertex.u, vertex.v))
}

#[test]
fn a_sharp_filled_box_is_one_quad_of_window_pixels_in_the_atlas_white() {
    let box_quads =
        |corners: [i32; 4]| drawn(vec![inked(shape_kind::BOX, coordinates::SCREEN, [corners[0], corners[1], corners[2], corners[3], 0, 0], true, 0)]);
    for corners in [[10, 20, 50, 40], [50, 40, 10, 20]] {
        let mesh = box_quads(corners);
        assert_eq!(mesh.quads.len(), 1);
        assert_eq!(window(&mesh.quads[0]), [(10.0, 20.0), (50.0, 20.0), (50.0, 40.0), (10.0, 40.0)]);
        assert!(mesh.quads[0].iter().all(|vertex| vertex.rgba == INK));
        assert_eq!(uv(&mesh.quads[0]), [(WHITE_UV, WHITE_UV); 4]);
        assert_eq!(mesh.runs, [Run { ink: Ink::Atlas { page: 0 }, place: Depth::Console, first: 0, quads: 1 }]);
    }
}

#[test]
fn a_sharp_box_outline_is_four_quads_that_do_not_overlap_and_a_thin_one_is_filled() {
    let frame = |corners: [i32; 4], stroke| {
        let mesh = drawn(vec![inked(shape_kind::BOX, coordinates::SCREEN, [corners[0], corners[1], corners[2], corners[3], 0, 0], false, stroke)]);
        mesh.quads.iter().map(bounds).collect::<Vec<_>>()
    };
    let sorted = |mut quads: Vec<(f64, f64, f64, f64)>| {
        quads.sort_by(|a, b| a.partial_cmp(b).unwrap());
        quads
    };
    let ring = sorted(frame([10, 20, 110, 70], 4));
    assert_eq!(ring, sorted(vec![(10.0, 20.0, 110.0, 24.0), (10.0, 66.0, 110.0, 70.0), (10.0, 24.0, 14.0, 66.0), (106.0, 24.0, 110.0, 66.0)]));
    let area: f64 = ring.iter().map(|(l, t, r, b)| (r - l) * (b - t)).sum();
    assert_eq!(area, 100.0 * 50.0 - 92.0 * 42.0);
    for (index, a) in ring.iter().enumerate() {
        for b in &ring[index + 1..] {
            assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1, "{a:?} overlaps {b:?}");
        }
    }
    assert_eq!(frame([10, 20, 110, 70], 0), frame([10, 20, 110, 70], 1));
    assert_eq!(sorted(frame([10, 20, 110, 70], 1))[0], (10.0, 20.0, 110.0, 21.0));
    assert_eq!(frame([10, 20, 18, 70], 4), [(10.0, 20.0, 18.0, 70.0)]);
    assert_eq!(frame([10, 20, 19, 70], 4).len(), 4);
}

#[test]
fn a_sharp_dot_is_one_window_pixel() {
    let mesh = drawn(vec![inked(shape_kind::DOT, coordinates::SCREEN, [7, 9, 0, 0, 0, 0], false, 0)]);
    assert_eq!(mesh.quads.iter().map(bounds).collect::<Vec<_>>(), [(7.0, 9.0, 8.0, 10.0)]);
}

#[test]
fn a_sharp_line_is_as_wide_as_its_stroke_and_covers_both_end_pixels() {
    let line = |points: [i32; 4], stroke| {
        let mesh = drawn(vec![inked(shape_kind::LINE, coordinates::SCREEN, [points[0], points[1], points[2], points[3], 0, 0], false, stroke)]);
        assert_eq!(mesh.quads.len(), 1);
        mesh.quads[0]
    };
    assert_eq!(bounds(&line([10, 20, 50, 20], 0)), (10.0, 20.0, 51.0, 21.0));
    assert_eq!(bounds(&line([10, 20, 50, 20], 3)), (9.0, 19.0, 52.0, 22.0));
    assert_eq!(bounds(&line([5, 5, 5, 30], 1)), (5.0, 5.0, 6.0, 31.0));
    assert_eq!(bounds(&line([50, 20, 10, 20], 1)), (10.0, 20.0, 51.0, 21.0));
    let slanted = window(&line([0, 0, 10, 10], 2));
    let distance = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    assert!((distance(slanted[0], slanted[3]) - 2.0).abs() < 0.02);
    assert!((distance(slanted[0], slanted[1]) - (200.0f64.sqrt() + 2.0)).abs() < 0.02);
    assert!((distance(slanted[0], slanted[2]) - distance(slanted[1], slanted[3])).abs() < 0.05);
}

#[test]
fn a_sharp_triangle_is_one_quad_filled_or_three_lines() {
    let triangle = |solid| drawn(vec![inked(shape_kind::TRIANGLE, coordinates::SCREEN, [0, 0, 40, 0, 0, 30], solid, 0)]);
    let filled = triangle(true);
    assert_eq!(filled.quads.len(), 1);
    assert_eq!(window(&filled.quads[0]), [(0.5, 0.5), (40.5, 0.5), (0.5, 30.5), (0.5, 30.5)]);
    assert!(filled.quads[0].iter().all(|vertex| vertex.rgba == INK));
    let outline = triangle(false);
    let outline: Vec<_> = outline.quads.iter().map(bounds).collect();
    assert_eq!(outline.len(), 3);
    assert_eq!((outline[0], outline[2]), ((0.0, 0.0, 41.0, 1.0), (0.0, 0.0, 1.0, 31.0)));
}

const CENTER: (f64, f64) = (900.5, 700.5);

fn ellipse_quads(kind: u8, radii: (i32, i32), solid: bool, stroke: i32) -> Vec<[(f64, f64); 4]> {
    let shape = inked(kind, coordinates::SCREEN, [900, 700, 0, 0, radii.0, radii.1], solid, stroke);
    drawn(vec![shape]).quads.iter().map(window).collect()
}

fn at_center(point: (f64, f64)) -> bool {
    (point.0 - CENTER.0).hypot(point.1 - CENTER.1) < 0.02
}

fn on_ellipse(point: (f64, f64), radii: (f64, f64)) -> bool {
    let (x, y) = ((point.0 - CENTER.0) / radii.0, (point.1 - CENTER.1) / radii.1);
    (x * x + y * y - 1.0).abs() < 3e-3
}

#[test]
fn a_sharp_filled_circle_is_fans_of_triangles_from_its_center_to_a_circle_around_it() {
    let quads = ellipse_quads(shape_kind::CIRCLE, (100, 0), true, 0);
    assert!(!quads.is_empty());
    for quad in &quads {
        assert!(at_center(quad[0]));
        assert!(quad[1..].iter().all(|&point| on_ellipse(point, (100.5, 100.5))), "{quad:?}");
    }
    assert!(ellipse_quads(shape_kind::CIRCLE, (400, 0), true, 0).len() > quads.len());
}

#[test]
fn a_sharp_circle_outline_is_an_even_number_of_quads_between_two_circles() {
    let ring = ellipse_quads(shape_kind::CIRCLE, (100, 0), false, 10);
    assert!(!ring.is_empty() && ring.len().is_multiple_of(2));
    for quad in &ring {
        let outer = quad.iter().filter(|&&point| on_ellipse(point, (100.5, 100.5))).count();
        let inner = quad.iter().filter(|&&point| on_ellipse(point, (90.5, 90.5))).count();
        assert_eq!((outer, inner), (2, 2), "{quad:?}");
    }
    let large = ellipse_quads(shape_kind::CIRCLE, (400, 0), false, 10);
    assert!(large.len().is_multiple_of(2) && large.len() > ring.len());
}

#[test]
fn a_sharp_ellipse_follows_its_two_radii_and_a_stroke_beyond_the_smaller_one_fills_it() {
    let fill = ellipse_quads(shape_kind::ELLIPSE, (80, 40), true, 0);
    for quad in &fill {
        assert!(at_center(quad[0]));
        assert!(quad[1..].iter().all(|&point| on_ellipse(point, (80.5, 40.5))), "{quad:?}");
    }
    let ring = ellipse_quads(shape_kind::ELLIPSE, (80, 40), false, 10);
    assert!(ring.len().is_multiple_of(2));
    for quad in &ring {
        let outer = quad.iter().filter(|&&point| on_ellipse(point, (80.5, 40.5))).count();
        let inner = quad.iter().filter(|&&point| on_ellipse(point, (70.5, 30.5))).count();
        assert_eq!((outer, inner), (2, 2), "{quad:?}");
    }
    let thick = ellipse_quads(shape_kind::ELLIPSE, (80, 40), false, 41);
    assert_eq!(thick.len(), fill.len());
    assert!(thick.iter().all(|quad| at_center(quad[0])));
}

fn place_dot(view: &View, coordinates: u8, at: (i32, i32), anchor: (i32, i32)) -> (f64, f64) {
    let dot = DrawShape { anchor_x: anchor.0, anchor_y: anchor.1, ..inked(shape_kind::DOT, coordinates, [at.0, at.1, 0, 0, 0, 0], false, 0) };
    let mesh = quads_of(&sharp(vec![dot]), view, &atlas_of(vec![]));
    let (left, top, right, bottom) = bounds(&mesh.quads[0]);
    assert_eq!((right - left, bottom - top), (1.0, 1.0));
    (left, top)
}

#[test]
fn sharp_coordinates_are_window_pixels_the_cursor_and_the_map_scaled_by_the_zoom() {
    let zoomed = View { place: bitmap::View { zoom: 2.0, ..VIEW.place }, ..VIEW };
    let moved = View { place: bitmap::View { map: (110, 190), mouse: (4, 5), zoom: 2.0 }, ..VIEW };
    let places = |view: &View| {
        [
            place_dot(view, coordinates::SCREEN, (7, 9), (0, 0)),
            place_dot(view, coordinates::MOUSE, (5, 6), (0, 0)),
            place_dot(view, coordinates::MAP, (130, 250), (0, 0)),
            place_dot(view, coordinates::MAP_ANCHOR, (4, 5), (110, 230)),
        ]
    };
    assert_eq!(places(&VIEW), [(7.0, 9.0), (35.0, 66.0), (90.0, 150.0), (34.0, 95.0)]);
    assert_eq!(places(&zoomed), [(7.0, 9.0), (35.0, 66.0), (180.0, 300.0), (64.0, 185.0)]);
    assert_eq!(places(&moved), [(7.0, 9.0), (17.0, 21.0), (120.0, 360.0), (4.0, 245.0)]);
}

#[test]
fn a_sharp_map_radius_grows_with_the_zoom_and_the_others_do_not() {
    let zoomed = View { place: bitmap::View { zoom: 2.0, ..VIEW.place }, ..VIEW };
    let width = |view: &View, coordinates: u8| {
        let circle = inked(shape_kind::CIRCLE, coordinates, [300, 300, 0, 0, 10, 0], true, 0);
        let mesh = quads_of(&sharp(vec![circle]), view, &atlas_of(vec![]));
        let bounds: Vec<_> = mesh.quads.iter().map(bounds).collect();
        bounds.iter().map(|b| b.2).fold(f64::MIN, f64::max) - bounds.iter().map(|b| b.0).fold(f64::MAX, f64::min)
    };
    assert_eq!(width(&VIEW, coordinates::SCREEN), 21.0);
    assert_eq!(width(&zoomed, coordinates::SCREEN), 21.0);
    assert_eq!(width(&zoomed, coordinates::MOUSE), 21.0);
    assert_eq!(width(&VIEW, coordinates::MAP), 61.0);
    assert_eq!(width(&zoomed, coordinates::MAP), 121.0);
}

#[test]
fn sprites_of_a_canvas_list_are_quads_in_game_pixels_between_the_canvas_and_its_glyphs() {
    let (palette, font) = game_colors();
    let game = GameColors { palette: &palette, font: &font };
    let fonts = bitmap_fonts();
    let text = "\u{d55c}";
    let mut flying = sprite(5, [10, 20, 30, 40], [0; 4]);
    flying.color = 3;
    let mut square = shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 3, 3, 0, 0], true);
    square.color = 9;
    let mixed = list(vec![flying, square, text_shape(coordinates::SCREEN, 5, 4, text, 0)], text, true);
    let mut picture = Picture { atlas: atlas_of(vec![((1, ImageKey::Set(5)), image_of(4, 2, 0))]), ..Picture::default() };
    picture.draw(scene(1), &VIEW, game, Some(&fonts), &[Arc::new(mixed)], &mut Fixed);
    let runs: Vec<_> = picture.mesh.runs.iter().map(|run| (run.ink, run.quads)).collect();
    assert_eq!(runs, [(Ink::Canvas, 1), (Ink::Atlas { page: 0 }, 1), (Ink::Glyphs { font: 0, page: 1 }, 1)]);
    assert_eq!(corners(&picture.mesh.quads[1]), [(10.0, 20.0), (30.0, 20.0), (30.0, 40.0), (10.0, 40.0)]);
    assert!(picture.mesh.quads[1].iter().all(|vertex| vertex.rgba == palette[3]));
    let canvas = picture.canvas.as_ref().unwrap();
    assert_eq!(canvas.get(1, 1), Some(palette[9]));
    assert_eq!(canvas.pixels().iter().filter(|&&pixel| pixel != 0).count(), 4);
}

#[test]
fn a_canvas_list_with_only_sprites_leaves_the_canvas_empty_and_places_map_sprites_by_the_zoom() {
    let (palette, font) = game_colors();
    let game = GameColors { palette: &palette, font: &font };
    let on_map = DrawShape { coordinates: coordinates::MAP, ..sprite(5, [110, 205, 114, 207], [0; 4]) };
    let at = |zoom: f32| {
        let view = View { place: bitmap::View { zoom, ..VIEW.place }, ..VIEW };
        let mut picture = Picture { atlas: atlas_of(vec![((1, ImageKey::Set(5)), image_of(4, 2, 0))]), ..Picture::default() };
        picture.draw(scene(1), &view, game, None, &[Arc::new(list(vec![on_map], "", true))], &mut Fixed);
        assert_eq!(picture.canvas.as_ref().unwrap().dirty(), None);
        let runs: Vec<_> = picture.mesh.runs.iter().map(|run| (run.ink, run.quads)).collect();
        assert_eq!(runs, [(Ink::Atlas { page: 0 }, 1)]);
        corners(&picture.mesh.quads[0])
    };
    assert_eq!(at(1.0), [(10.0, 5.0), (14.0, 5.0), (14.0, 7.0), (10.0, 7.0)]);
    assert_eq!(at(2.0), [(20.0, 10.0), (28.0, 10.0), (28.0, 14.0), (20.0, 14.0)]);
}

#[test]
fn a_sprite_samples_the_whole_image_or_the_source_part_of_it_inside_the_image() {
    let atlas = atlas_of(vec![((1, ImageKey::Set(5)), image_of(4, 2, 0))]);
    assert_eq!(atlas.place(1, ImageKey::Set(5)), Some(Place { page: 0, left: 5, top: 0, width: 4, height: 2 }));
    let sampled = |source: [i32; 4]| {
        let mesh = quads_of(&sharp(vec![sprite(5, [10, 20, 30, 40], source)]), &VIEW, &atlas);
        assert_eq!(mesh.quads.len(), 1);
        assert_eq!(window(&mesh.quads[0]), [(10.0, 20.0), (30.0, 20.0), (30.0, 40.0), (10.0, 40.0)]);
        assert!(mesh.quads[0].iter().all(|vertex| vertex.rgba == INK));
        uv(&mesh.quads[0])
    };
    let rect = |u0: f32, v0: f32, u1: f32, v1: f32| [(u0 / 64.0, v0 / 64.0), (u1 / 64.0, v0 / 64.0), (u1 / 64.0, v1 / 64.0), (u0 / 64.0, v1 / 64.0)];
    assert_eq!(sampled([0, 0, 0, 0]), rect(5.0, 0.0, 9.0, 2.0));
    assert_eq!(sampled([1, 0, 2, 1]), rect(6.0, 0.0, 8.0, 1.0));
    assert_eq!(sampled([-3, 0, 5, 5]), rect(5.0, 0.0, 7.0, 2.0));
    assert_eq!(sampled([2, 1, 10, 10]), rect(7.0, 1.0, 9.0, 2.0));
}

#[test]
fn a_sprite_of_an_image_nobody_set_draws_nothing() {
    let atlas = atlas_of(vec![((1, ImageKey::Set(5)), image_of(4, 2, 0)), ((2, ImageKey::Set(9)), image_of(2, 2, 0))]);
    let mesh = quads_of(&sharp(vec![sprite(9, [10, 20, 30, 40], [0; 4]), sprite(6, [10, 20, 30, 40], [0; 4])]), &VIEW, &atlas);
    assert!(mesh.quads.is_empty() && mesh.runs.is_empty());
}

#[test]
fn a_sharp_image_block_is_drawn_white_from_the_atlas_whatever_the_shape_color() {
    let pixels: Vec<u8> = (0..8).collect();
    let image =
        DrawShape { kind: shape_kind::IMAGE, color: INK, x1: 10, y1: 20, x2: 30, y2: 40, extra1: 2, extra2: 1, data_len: 8, ..DrawShape::default() };
    let list = DrawList { pixels: Arc::new(pixels), ..sharp(vec![image]) };
    let atlas = atlas_of(list.inline_keys().into_iter().map(|key| ((1, key), Arc::new(list.inline_image(key).unwrap()))).collect());
    let mesh = quads_of(&list, &VIEW, &atlas);
    assert_eq!(mesh.quads.len(), 1);
    assert_eq!(window(&mesh.quads[0]), [(10.0, 20.0), (30.0, 20.0), (30.0, 40.0), (10.0, 40.0)]);
    assert!(mesh.quads[0].iter().all(|vertex| vertex.rgba == u32::MAX));
    assert_eq!(uv(&mesh.quads[0]), [(5.0 / 64.0, 0.0), (7.0 / 64.0, 0.0), (7.0 / 64.0, 1.0 / 64.0), (5.0 / 64.0, 1.0 / 64.0)]);
}

fn entry(owner: usize, image: u32, width: usize, height: usize, seed: u8) -> ((usize, ImageKey), Arc<Image>) {
    ((owner, ImageKey::Set(image)), image_of(width, height, seed))
}

fn apart(a: &Place, b: &Place) -> bool {
    a.page != b.page || a.left + a.width < b.left || b.left + b.width < a.left || a.top + a.height < b.top || b.top + b.height < a.top
}

fn stored(atlas: &Atlas, key: (usize, ImageKey), image: &Image) -> bool {
    let place = atlas.place(key.0, key.1).unwrap();
    let canvas = &atlas.pages[place.page].canvas;
    (0..image.height).all(|y| (0..image.width).all(|x| canvas.get(place.left + x, place.top + y) == Some(pixel_of(image, x, y))))
}

#[test]
fn atlas_images_sit_a_pixel_apart_clear_of_the_white_block_in_pages_of_whole_grid_cells() {
    let entries: Vec<_> =
        [(10, 10), (20, 6), (8, 12), (30, 3), (4, 4), (70, 9)].iter().enumerate().map(|(at, &(w, h))| entry(at, 1, w, h, at as u8)).collect();
    let atlas = atlas_of(entries.clone());
    let white = Place { page: 0, left: 0, top: 0, width: ATLAS_WHITE, height: ATLAS_WHITE };
    let places: Vec<_> = entries.iter().map(|(key, _)| atlas.place(key.0, key.1).unwrap()).collect();
    for (index, place) in places.iter().enumerate() {
        let (width, height) = atlas.page_size(place.page).unwrap();
        assert!(place.left + place.width <= width && place.top + place.height <= height);
        assert!(apart(place, &white), "{place:?}");
        for other in &places[index + 1..] {
            assert!(apart(place, other), "{place:?} {other:?}");
        }
    }
    assert!(atlas.pages.iter().all(|page| page.canvas.width() % ATLAS_GRID == 0 && page.canvas.height() % ATLAS_GRID == 0));
    assert_eq!(atlas.pages[0].canvas.get(0, 0), Some(u32::MAX));
    assert_eq!(atlas.pages[0].canvas.get(ATLAS_WHITE - 1, ATLAS_WHITE - 1), Some(u32::MAX));
    assert!(entries.iter().all(|(key, image)| stored(&atlas, *key, image)));
}

#[test]
fn an_image_larger_than_a_page_has_a_page_of_its_own_and_a_full_page_starts_the_next() {
    let big = entry(2, 1, ATLAS_PAGE + 52, 10, 3);
    let atlas = atlas_of(vec![entry(1, 1, 10, 10, 1), big.clone()]);
    assert_eq!(atlas.place(2, ImageKey::Set(1)), Some(Place { page: 1, left: 0, top: 0, width: ATLAS_PAGE + 52, height: 10 }));
    assert_eq!(atlas.place(1, ImageKey::Set(1)).map(|place| place.page), Some(0));
    assert_eq!(atlas.page_size(1), Some((ATLAS_PAGE + 64, 64)));
    assert!(stored(&atlas, big.0, &big.1));
    let wide = |owner| entry(owner, 1, 1100, 1000, owner as u8);
    let full = atlas_of(vec![wide(1), wide(2), wide(3)]);
    let pages: Vec<_> = (1..=3).map(|owner| full.place(owner, ImageKey::Set(1)).unwrap()).collect();
    assert_eq!(pages.iter().map(|place| place.page).collect::<Vec<_>>(), [0, 0, 1]);
    assert_eq!(full.pages.len(), 2);
    assert!(apart(&pages[0], &pages[1]));
}

#[test]
fn an_image_changed_only_in_its_pixels_is_written_in_place_and_only_its_rectangle_is_pending() {
    let small = entry(1, 1, 10, 10, 1);
    let big = entry(2, 1, ATLAS_PAGE + 52, 10, 2);
    let mut atlas = atlas_of(vec![small.clone(), big.clone()]);
    let before = [atlas.place(1, small.0 .1).unwrap(), atlas.place(2, big.0 .1).unwrap()];
    atlas.pages.iter_mut().for_each(|page| page.pending = None);
    let changed_big = image_of(ATLAS_PAGE + 52, 10, 90);
    atlas.follow(&Images { version: 2, entries: vec![small.clone(), (big.0, Arc::clone(&changed_big))], ..Images::default() });
    assert_eq!([atlas.place(1, small.0 .1).unwrap(), atlas.place(2, big.0 .1).unwrap()], before);
    assert_eq!(atlas.pages[0].pending, None);
    assert_eq!(atlas.pages[1].pending, Some(Rect { left: 0, top: 0, right: (ATLAS_PAGE + 52) as i32, bottom: 10 }));
    assert!(stored(&atlas, big.0, &changed_big));
    atlas.pages.iter_mut().for_each(|page| page.pending = None);
    let changed_small = image_of(10, 10, 50);
    atlas.follow(&Images { version: 3, entries: vec![(small.0, Arc::clone(&changed_small)), (big.0, changed_big)], ..Images::default() });
    let at = before[0];
    assert_eq!(
        atlas.pages[0].pending,
        Some(Rect { left: at.left as i32, top: at.top as i32, right: (at.left + 10) as i32, bottom: (at.top + 10) as i32 })
    );
    assert_eq!(atlas.pages[1].pending, None);
    assert!(stored(&atlas, small.0, &changed_small));
}

#[test]
fn a_change_in_the_images_sizes_or_number_packs_all_of_them_anew() {
    let (first, second) = (entry(1, 1, 10, 10, 1), entry(2, 1, 20, 6, 2));
    let mut atlas = atlas_of(vec![first.clone(), second.clone()]);
    atlas.pages.iter_mut().for_each(|page| page.pending = None);
    let grown = entry(1, 1, 12, 10, 7);
    atlas.follow(&Images { version: 2, entries: vec![grown.clone(), second.clone()], ..Images::default() });
    assert_eq!(atlas.pages[0].pending, Some(Rect { left: 0, top: 0, right: 64, bottom: 64 }));
    assert!(stored(&atlas, grown.0, &grown.1) && stored(&atlas, second.0, &second.1));
    atlas.pages[0].pending = None;
    let added = entry(3, 4, 5, 5, 9);
    atlas.follow(&Images { version: 3, entries: vec![grown.clone(), second.clone(), added.clone()], ..Images::default() });
    assert_eq!(atlas.pages[0].pending, Some(Rect { left: 0, top: 0, right: 64, bottom: 64 }));
    assert!(stored(&atlas, added.0, &added.1) && stored(&atlas, grown.0, &grown.1) && stored(&atlas, second.0, &second.1));
    atlas.follow(&Images { version: 4, entries: vec![second.clone()], ..Images::default() });
    assert_eq!((atlas.place(1, grown.0 .1), atlas.place(3, added.0 .1)), (None, None));
    assert!(stored(&atlas, second.0, &second.1));
}

fn images_of(owner: usize) -> Vec<(ImageKey, Arc<Image>)> {
    lock(&IMAGES).entries.iter().filter(|((known, _), _)| *known == owner).map(|((_, key), image)| (*key, Arc::clone(image))).collect()
}

fn block_of(key: ImageKey) -> Option<(u32, i32, i32)> {
    match key {
        ImageKey::Inline { offset, width, height, .. } => Some((offset, width, height)),
        ImageKey::Set(_) => None,
    }
}

fn block(x: i32, offset: u32) -> DrawShape {
    DrawShape {
        kind: shape_kind::IMAGE,
        x1: x,
        y1: 0,
        x2: x + 4,
        y2: 2,
        extra1: 2,
        extra2: 1,
        data_offset: offset,
        data_len: 8,
        ..DrawShape::default()
    }
}

#[test]
fn a_sharp_list_uploads_each_image_block_once_and_keeps_it_while_its_pixels_stay() {
    let owner = 40;
    let colors = [0; TEXT_COLORS];
    let pixels: Vec<u8> = (1..=8).collect();
    set(owner, &[block(0, 0)], b"", &pixels, false, true, &colors).unwrap();
    let first = images_of(owner);
    assert_eq!(first.len(), 1);
    assert!(matches!(first[0].0, ImageKey::Inline { offset: 0, width: 2, height: 1, .. }));
    assert_eq!((first[0].1.width, first[0].1.height, first[0].1.pixels()), (2, 1, &pixels[..]));
    set(owner, &[block(30, 0)], b"", &pixels, false, true, &colors).unwrap();
    assert!(Arc::ptr_eq(&images_of(owner)[0].1, &first[0].1));
    let version = lock(&IMAGES).version;
    let changed: Vec<u8> = (11..=18).collect();
    set(owner, &[block(30, 0)], b"", &changed, false, true, &colors).unwrap();
    let second = images_of(owner);
    assert!(!Arc::ptr_eq(&second[0].1, &first[0].1) && second[0].1.pixels() == changed);
    assert!(lock(&IMAGES).version > version);
    let both: Vec<u8> = (1..=16).collect();
    set(owner, &[block(0, 0), block(10, 8), block(20, 0)], b"", &both, false, true, &colors).unwrap();
    let keys: Vec<_> = images_of(owner).into_iter().map(|(key, _)| block_of(key)).collect();
    assert_eq!(keys, [Some((0, 2, 1)), Some((8, 2, 1))]);
    set(owner, &[], b"", &[], false, true, &colors).unwrap();
    assert!(images_of(owner).is_empty());
    remove(owner);
}

#[test]
fn only_a_sharp_list_uploads_its_image_blocks_and_dropping_images_leaves_the_others() {
    let owner = 41;
    let colors = [0; TEXT_COLORS];
    let pixels: Vec<u8> = (1..=8).collect();
    set(owner, &[block(0, 0)], b"", &pixels, false, false, &colors).unwrap();
    assert!(images_of(owner).is_empty());
    set(owner, &[block(0, 0)], b"", &pixels, false, true, &colors).unwrap();
    set_image(owner, 3, 2, 1, Some(&pixels), 0).unwrap();
    set_image(owner, 4, 2, 1, Some(&pixels), 0).unwrap();
    assert_eq!(images_of(owner).len(), 3);
    set_image(owner, 3, 0, 0, None, 0).unwrap();
    let keys: Vec<_> = images_of(owner).into_iter().map(|(key, _)| (key, block_of(key))).collect();
    assert!(matches!(keys[..], [(ImageKey::Inline { .. }, Some((0, 2, 1))), (ImageKey::Set(4), None)]), "{keys:?}");
    remove_images(owner);
    assert!(images_of(owner).is_empty());
    remove(owner);
}

/// The prims of a picture where they show on the screen.
fn absolute(picture: &Picture) -> Vec<Prim> {
    picture.prims.iter().zip(&picture.items).map(|(prim, item)| prim.moved(item.origin)).collect()
}

fn layered(lists: Vec<DrawList>, view: &View) -> Picture {
    let (palette, font) = game_colors();
    let mut picture = Picture { layered: true, ..Picture::default() };
    let lists: Vec<_> = lists.into_iter().map(Arc::new).collect();
    picture.draw(scene(1), view, GameColors { palette: &palette, font: &font }, None, &lists, &mut Fixed);
    picture
}

fn unit_color(rgba: u32) -> [f32; 4] {
    rgba.to_le_bytes().map(|channel| f32::from(channel) / 255.0)
}

#[test]
fn render_shapes_become_prims_in_window_pixels_with_their_color_radius_and_feather() {
    let rounded = DrawShape { radius: 6, feather: 3, ..inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0) };
    let soft = DrawShape { feather: 1, ..inked(shape_kind::ELLIPSE, coordinates::SCREEN, [900, 700, 0, 0, 80, 40], false, 4) };
    let shapes = vec![
        rounded,
        inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], false, 2),
        soft,
        inked(shape_kind::LINE, coordinates::SCREEN, [10, 20, 50, 20, 0, 0], false, 3),
        inked(shape_kind::TRIANGLE, coordinates::SCREEN, [0, 0, 40, 0, 0, 30], false, 0),
        inked(shape_kind::TRIANGLE, coordinates::SCREEN, [0, 0, 40, 0, 0, 30], true, 0),
        inked(shape_kind::DOT, coordinates::SCREEN, [7, 9, 0, 0, 0, 0], false, 0),
        sprite(5, [10, 20, 30, 40], [1, 0, 2, 1]),
        sprite(6, [10, 20, 30, 40], [0; 4]),
    ];
    let color = unit_color(INK);
    let line = |from: [f32; 2], to: [f32; 2], width: f32| Prim::line(from, to, width, color);
    let (a, b, c) = ([0.5, 0.5], [40.5, 0.5], [0.5, 30.5]);
    let image = |id, source| Prim::image((1, ImageKey::Set(id)), source, [10.0, 20.0, 30.0, 40.0], color);
    assert_eq!(
        layered(vec![sharp(shapes)], &VIEW).prims,
        [
            Prim::round_rect([10.0, 20.0, 50.0, 40.0], 6.0, 0.0, 3.0, color),
            Prim::round_rect([10.0, 20.0, 50.0, 40.0], 0.0, 2.0, 0.0, color),
            Prim::ellipse([820.0, 660.0, 981.0, 741.0], 4.0, 1.0, color),
            line([10.5, 20.5], [50.5, 20.5], 3.0),
            line(a, b, 1.0),
            line(b, c, 1.0),
            line(c, a, 1.0),
            Prim::triangle([a, b, c], color),
            Prim::round_rect([7.0, 9.0, 8.0, 10.0], 0.0, 0.0, 0.0, color),
            image(5, Some([1.0, 0.0, 3.0, 1.0])),
            image(6, None),
        ]
    );
}

#[test]
fn a_render_image_block_is_a_white_prim_of_its_pixels_and_map_lengths_follow_the_zoom() {
    let block =
        DrawShape { kind: shape_kind::IMAGE, color: INK, x1: 10, y1: 20, x2: 30, y2: 40, extra1: 2, extra2: 1, data_len: 8, ..DrawShape::default() };
    let rounded = DrawShape { radius: 4, ..inked(shape_kind::BOX, coordinates::MAP, [110, 210, 120, 220, 0, 0], true, 0) };
    let zoomed = View { place: bitmap::View { zoom: 2.0, ..VIEW.place }, ..VIEW };
    let list = DrawList { pixels: Arc::new((0..8).collect()), ..sharp(vec![block, rounded]) };
    let key = (1, ImageKey::Inline { pixels: 0, offset: 0, width: 2, height: 1 });
    assert_eq!(
        absolute(&layered(vec![list], &zoomed)),
        [Prim::image(key, None, [10.0, 20.0, 30.0, 40.0], [1.0; 4]), Prim::round_rect([60.0, 60.0, 120.0, 120.0], 24.0, 0.0, 0.0, unit_color(INK)),]
    );
}

#[test]
fn sprites_of_a_canvas_list_become_prims_stretched_from_game_to_window_pixels() {
    let mut flying = sprite(5, [10, 20, 30, 40], [0; 4]);
    flying.color = 3;
    let square = shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 3, 3, 0, 0], true);
    let picture = layered(vec![list(vec![flying, square], "", true)], &VIEW);
    let (palette, _) = game_colors();
    let color = unit_color(palette[3]);
    assert_eq!(picture.prims, [Prim::image((1, ImageKey::Set(5)), None, [30.0, 60.0, 90.0, 120.0], color)]);
    assert_eq!(picture.canvas.as_ref().unwrap().get(1, 1), Some(palette[0]));
}

#[test]
fn the_layer_lies_between_the_canvas_and_the_text_and_the_atlas_takes_its_place_without_a_device() {
    let text = "ab";
    let label = DrawShape { color: INK, ..text_shape(coordinates::SCREEN, 5, 4, text, 0) };
    let shapes = vec![label, inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0)];
    let render = || DrawList { text: text.as_bytes().to_vec().into(), ..sharp(shapes.clone()) };
    let game = || list(vec![shape(shape_kind::DOT, coordinates::SCREEN, [1, 1, 0, 0, 0, 0], false)], "", true);
    let runs = |picture: &Picture| picture.mesh.runs.iter().map(|run| (run.ink, run.quads)).collect::<Vec<_>>();
    let glyphs = (Ink::Glyphs { font: 0, page: 0 }, 2);

    let with_device = layered(vec![game(), render()], &VIEW);
    assert_eq!(runs(&with_device), [(Ink::Canvas, 1), (Ink::Layer { sheet: 0 }, 1), glyphs]);
    assert_eq!(with_device.prims.len(), 1);
    let layer = with_device.mesh.quads[1];
    let round = |(x, y): (f32, f32)| ((x * 100.0).round() / 100.0, (y * 100.0).round() / 100.0);
    assert_eq!(
        (round(corners(&layer)[0]), round(corners(&layer)[2]), layer[2].u, layer[2].v),
        ((3.0, 6.33), (17.0, 13.67), 42.0 / 1920.0, 22.0 / 1440.0),
        "the box and its edge, from the top left of its sheet"
    );

    let (palette, font) = game_colors();
    let mut without = Picture { atlas: atlas_of(vec![]), ..Picture::default() };
    without.draw(scene(1), &VIEW, GameColors { palette: &palette, font: &font }, None, &[Arc::new(game()), Arc::new(render())], &mut Fixed);
    assert_eq!(runs(&without), [(Ink::Canvas, 1), (Ink::Atlas { page: 0 }, 1), glyphs]);
    assert!(without.prims.is_empty());

    let only_text = layered(vec![DrawList { text: text.as_bytes().to_vec().into(), ..sharp(vec![label]) }], &VIEW);
    assert_eq!(runs(&only_text), [glyphs]);
}

#[derive(Default)]
struct Recorded {
    set: Vec<(usize, ImageKey)>,
    removed: Vec<(usize, ImageKey)>,
}

impl ImageSink for Recorded {
    fn set(&mut self, key: (usize, ImageKey), _image: &Arc<Image>) {
        self.set.push(key);
    }
    fn remove(&mut self, key: (usize, ImageKey)) {
        self.removed.push(key);
    }
}

#[test]
fn the_device_gets_each_change_of_the_images_once_and_a_new_device_gets_them_all() {
    let (first, second, third) = (entry(1, 1, 2, 2, 0), entry(1, 2, 2, 2, 1), entry(2, 1, 2, 2, 2));
    let mut sent = Sent::default();
    let follow = |sent: &mut Sent, generation: u64, images: &Images| {
        let mut sink = Recorded::default();
        sent.follow(generation, images, &mut sink);
        (sink.set, sink.removed)
    };
    let images = Images { version: 1, entries: vec![first.clone(), second.clone()], ..Images::default() };
    assert_eq!(follow(&mut sent, 1, &images), (vec![first.0, second.0], vec![]));
    assert_eq!(follow(&mut sent, 1, &images), (vec![], vec![]));
    let changed = (second.0, image_of(2, 2, 9));
    let images = Images { version: 2, entries: vec![first.clone(), changed.clone(), third.clone()], ..Images::default() };
    assert_eq!(follow(&mut sent, 1, &images), (vec![second.0, third.0], vec![]));
    let images = Images { version: 3, entries: vec![changed.clone()], shared: vec![third.0] };
    assert_eq!(follow(&mut sent, 1, &images), (vec![], vec![first.0]), "a shared image stays on the device");
    assert_eq!(follow(&mut sent, 2, &images), (vec![second.0], vec![]));
}

#[test]
fn setting_or_dropping_a_shared_image_makes_it_an_image_of_pixels_or_none() {
    let owner = 43;
    let key = |image| (owner, ImageKey::Set(image));
    lock(&IMAGES).shared.extend([key(1), key(2), key(3)]);
    set_image(owner, 1, 1, 1, Some(&[1, 2, 3, 4]), 0).unwrap();
    set_image(owner, 2, 0, 0, None, 0).unwrap();
    assert_eq!(lock(&IMAGES).shared.iter().filter(|(known, _)| *known == owner).collect::<Vec<_>>(), [&key(3)]);
    assert_eq!(images_of(owner).into_iter().map(|(image, _)| image).collect::<Vec<_>>(), [ImageKey::Set(1)]);
    remove_images(owner);
    assert!(lock(&IMAGES).shared.iter().all(|(known, _)| *known != owner) && images_of(owner).is_empty());
}

#[test]
fn the_map_is_placed_again_only_for_shapes_the_canvas_draws() {
    let owner = 42;
    let colors = [0; TEXT_COLORS];
    let dot = |coordinates| shape(shape_kind::DOT, coordinates, [1, 1, 0, 0, 0, 0], false);
    let placed_by = |sharp: bool, shapes: &[DrawShape]| {
        set(owner, shapes, b"", &[], false, sharp, &colors).unwrap();
        PLACED.load(Ordering::Acquire)
    };
    let moving = [
        dot(coordinates::MAP),
        dot(coordinates::MAP_ANCHOR),
        dot(coordinates::MOUSE),
        DrawShape { coordinates: coordinates::MAP, ..sprite(1, [0, 0, 4, 4], [0; 4]) },
    ];
    assert_eq!(placed_by(true, &moving), 0);
    assert_eq!(placed_by(false, &moving[3..]), 0);
    assert_eq!(placed_by(false, &[dot(coordinates::SCREEN)]), 0);
    assert_eq!(placed_by(false, &moving[..1]), placed::MAP);
    assert_eq!(placed_by(false, &moving[1..2]), placed::MAP);
    assert_eq!(placed_by(false, &moving[2..3]), placed::MOUSE);
    assert_eq!(placed_by(false, &moving), placed::MAP | placed::MOUSE);
    remove(owner);
}

fn state(kind: u8, corners: [i32; 4], color: u32) -> DrawShape {
    let [x1, y1, x2, y2] = corners;
    DrawShape { kind, coordinates: coordinates::SCREEN, x1, y1, x2, y2, color, ..DrawShape::default() }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-4 * b.abs().max(1.0)
}

#[test]
fn fades_turns_dashes_arcs_and_slices_become_prims_in_window_pixels() {
    let fade = DrawShape { color2: 0xff00_00ff, angle: 90.0, ..inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0) };
    let turned = DrawShape { rotation: 90.0, ..inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0) };
    let dashed_box = DrawShape { dash: 6, gap: 4, ..inked(shape_kind::BOX, coordinates::SCREEN, [0, 0, 100, 50, 0, 0], false, 2) };
    let pie = DrawShape { arc_start: 90.0, arc_sweep: -90.0, ..inked(shape_kind::CIRCLE, coordinates::SCREEN, [100, 100, 0, 0, 20, 0], true, 0) };
    let line = DrawShape { dash: 5, ..inked(shape_kind::LINE, coordinates::SCREEN, [0, 0, 100, 0, 0, 0], false, 1) };
    let sliced = DrawShape { slice: 4, rotation: 45.0, ..sprite(5, [10, 20, 30, 40], [0; 4]) };
    let image = DrawShape { color2: 0xff00_00ff, ..sprite(6, [0, 0, 8, 8], [0; 4]) };
    let prims = layered(vec![sharp(vec![fade, turned, dashed_box, pie, line, sliced, image])], &VIEW).prims;
    let color = unit_color(INK);
    let Prim::RoundRect { paint, .. } = prims[0] else { panic!("{:?}", prims[0]) };
    assert_eq!(paint, Paint { color, fade: [1.0, 0.0, 0.0, 1.0], ramp: [30.0, 20.0, 30.0, 40.0] });
    let Prim::RoundRect { turn, paint, .. } = prims[1] else { panic!("{:?}", prims[1]) };
    assert_eq!((turn, paint), (90f64.to_radians() as f32, Paint::solid(color)));
    let Prim::RoundRect { dash, stroke, .. } = prims[2] else { panic!("{:?}", prims[2]) };
    assert!(stroke == 2.0 && close(dash.period * 29.0, 292.0) && close(dash.on / dash.period, 0.6) && dash.phase == 0.0, "{dash:?}");
    assert_eq!(
        prims[3],
        Prim::Ellipse {
            rect: [80.0, 80.0, 121.0, 121.0],
            stroke: 0.0,
            feather: 0.0,
            arc: [0.0, 90f64.to_radians() as f32],
            paint: Paint::solid(color),
            dash: Dash::default()
        }
    );
    let Prim::Line { dash, .. } = prims[4] else { panic!("{:?}", prims[4]) };
    assert!(
        close(11.0 * dash.period - (dash.period - dash.on), 100.0) && close(dash.on * 2.0, dash.period),
        "a line starts and ends on a dash: {dash:?}"
    );
    let Prim::Image { turn, slice, .. } = prims[5] else { panic!("{:?}", prims[5]) };
    assert_eq!((turn, slice), (45f64.to_radians() as f32, [4.0, 4.0, 4.0]));
    assert_eq!(prims[6], Prim::image((1, ImageKey::Set(6)), None, [0.0, 0.0, 8.0, 8.0], color), "an image takes no fade");
}

#[test]
fn on_the_map_a_slice_grows_with_the_zoom_and_a_dash_keeps_its_size() {
    let zoomed = View { place: bitmap::View { zoom: 2.0, ..VIEW.place }, ..VIEW };
    let on_map = |shape: DrawShape| DrawShape { coordinates: coordinates::MAP, ..shape };
    let sliced = on_map(DrawShape { slice: 4, ..sprite(5, [110, 210, 130, 230], [0; 4]) });
    let line = on_map(DrawShape { dash: 5, ..inked(shape_kind::LINE, coordinates::MAP, [100, 200, 150, 200, 0, 0], false, 1) });
    let render = absolute(&layered(vec![sharp(vec![sliced, line])], &zoomed));
    let Prim::Image { slice, .. } = render[0] else { panic!() };
    assert_eq!(slice, [4.0, 24.0, 24.0], "a map pixel is two game pixels at zoom 2, three window pixels each here");
    let Prim::Line { from, to, dash, .. } = render[1] else { panic!() };
    assert_eq!((from[0], to[0]), (0.5, 300.5));
    assert!(dash.on > 4.0 && dash.on < 6.0, "{dash:?}");
    let game = absolute(&layered(vec![list(vec![sliced], "", false)], &zoomed));
    let Prim::Image { slice, .. } = game[0] else { panic!() };
    assert_eq!(slice, [4.0, 24.0, 24.0], "a game list measures the same slice in game pixels");
}

#[test]
fn a_window_of_another_size_lays_the_map_shapes_of_a_render_list_again() {
    let dot = inked(shape_kind::BOX, coordinates::MAP, [110, 220, 120, 230, 0, 0], true, 0);
    let (palette, font) = game_colors();
    let lists = [Arc::new(sharp(vec![dot]))];
    let mut picture = Picture { layered: true, ..Picture::default() };
    picture.draw(scene(1), &VIEW, GameColors { palette: &palette, font: &font }, None, &lists, &mut Fixed);
    let smaller = View { window: (1280.0, 960.0), ..VIEW };
    picture.draw(scene(2), &smaller, GameColors { palette: &palette, font: &font }, None, &lists, &mut Fixed);
    assert_eq!(absolute(&picture), absolute(&layered(vec![sharp(vec![dot])], &smaller)));
    assert_eq!(absolute(&picture)[0].bounds(), Some([19.0, 39.0, 41.0, 61.0]), "two window pixels a game pixel, and the edge's soft pixel");
}

#[test]
fn a_clip_and_an_opacity_act_on_the_shapes_after_them_until_the_list_ends() {
    let dot = |x| inked(shape_kind::DOT, coordinates::SCREEN, [x, 0, 0, 0, 0, 0], false, 0);
    let clip = state(shape_kind::CLIP, [30, 40, 10, 20], 0);
    let half = state(shape_kind::OPACITY, [0; 4], 0x8000_0000);
    let unclip = state(shape_kind::CLIP, [5, 5, 5, 9], 0);
    let first = sharp(vec![dot(1), clip, half, dot(2), unclip, dot(3)]);
    let second = sharp(vec![clip, dot(4)]);
    let third = sharp(vec![dot(5)]);
    let prims = layered(vec![first, second, third], &VIEW).prims;
    let color = unit_color(INK);
    let faded = [color[0], color[1], color[2], color[3] * (128.0 / 255.0)];
    let at = |x: f32, color| Prim::round_rect([x, 0.0, x + 1.0, 1.0], 0.0, 0.0, 0.0, color);
    let area = Prim::Clip(Some([30.0, 40.0, 10.0, 20.0]));
    assert_eq!(
        prims,
        [at(1.0, color), area.clone(), at(2.0, faded), Prim::Clip(None), at(3.0, faded), area, at(4.0, color), Prim::Clip(None), at(5.0, color)]
    );
}

#[test]
fn a_game_list_takes_its_clip_for_its_sprites_and_leaves_its_canvas_shapes() {
    let clip = state(shape_kind::CLIP, [0, 0, 10, 10], 0);
    let shapes = vec![clip, shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 3, 3, 0, 0], true), sprite(5, [10, 20, 30, 40], [0; 4])];
    let picture = layered(vec![list(shapes, "", true)], &VIEW);
    assert!(matches!(picture.prims[..], [Prim::Clip(Some([0.0, 0.0, 30.0, 30.0])), Prim::Image { .. }, Prim::Clip(None)]), "{:?}", picture.prims);
    let (palette, _) = game_colors();
    assert_eq!(picture.canvas.as_ref().unwrap().get(1, 1), Some(palette[0]));
}

#[test]
fn render_text_is_cut_and_faded_by_the_state_before_it_and_game_text_only_when_placed() {
    let text = "ab";
    let label = DrawShape { color: 0xff11_2233, ..text_shape(coordinates::SCREEN, 0, 0, text, 0) };
    let clip = state(shape_kind::CLIP, [0, 0, 10, 10], 0);
    let half = state(shape_kind::OPACITY, [0; 4], 0x8000_0000);
    let with_text = |list: DrawList| DrawList { text: text.as_bytes().to_vec().into(), ..list };
    assert_eq!(truetype(&with_text(sharp(vec![label])), &VIEW).quads.len(), 2);
    let cut = truetype(&with_text(sharp(vec![clip, half, label])), &VIEW);
    assert_eq!(cut.quads.len(), 1);
    for corner in window(&cut.quads[0]) {
        assert!((0.0..=10.0).contains(&corner.0) && (0.0..=10.0).contains(&corner.1), "{corner:?}");
    }
    assert!(cut.quads[0].iter().all(|vertex| vertex.rgba == 0x8011_2233));
    let game = DrawList { sharp: false, ..with_text(sharp(vec![clip, half, label])) };
    let whole = truetype(&game, &VIEW);
    assert_eq!(whole.quads.len(), 2);
    assert!(whole.quads.iter().flatten().all(|vertex| vertex.rgba == 0xff11_2233));
    let placed = DrawShape { layer: 4, ..label };
    let game_placed = DrawList { sharp: false, ..with_text(sharp(vec![clip, half, placed, label])) };
    let mesh = truetype(&game_placed, &VIEW);
    let (cut, free) = mesh.quads.split_at(mesh.quads.len() - 2);
    let right = |quads: &[[Vertex; 4]]| quads.iter().flat_map(window).map(|corner| corner.0).fold(f64::MIN, f64::max);
    assert!(!cut.is_empty() && right(cut) < right(free), "the placed text, which the renderer draws, is cut");
    assert!(cut.iter().flatten().all(|vertex| vertex.rgba == 0x8011_2233));
    assert!(free.iter().flatten().all(|vertex| vertex.rgba == 0xff11_2233), "and the text after it in the canvas's place is not");
}

#[test]
fn without_a_device_a_box_turns_a_sprite_slices_and_a_clip_cuts() {
    let turned = drawn(vec![DrawShape { rotation: 90.0, ..inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0) }]);
    assert_eq!(window(&turned.quads[0]), [(40.0, 10.0), (40.0, 50.0), (20.0, 50.0), (20.0, 10.0)]);

    let atlas = atlas_of(vec![((1, ImageKey::Set(5)), image_of(4, 2, 0))]);
    let sliced = quads_of(&sharp(vec![DrawShape { slice: 1, ..sprite(5, [10, 20, 30, 40], [0; 4]) }]), &VIEW, &atlas);
    assert_eq!(sliced.quads.len(), 9);
    assert_eq!(bounds(&sliced.quads[0]), (10.0, 20.0, 11.0, 21.0));
    assert_eq!(uv(&sliced.quads[0])[0], (5.0 / 64.0, 0.0));
    assert_eq!(uv(&sliced.quads[0])[2], (6.0 / 64.0, 1.0 / 64.0));
    assert_eq!(bounds(&sliced.quads[4]), (11.0, 21.0, 29.0, 39.0));
    assert_eq!(bounds(&sliced.quads[8]), (29.0, 39.0, 30.0, 40.0));

    let clip = state(shape_kind::CLIP, [15, 25, 25, 35], 0);
    let filled = inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0);
    let outside = inked(shape_kind::BOX, coordinates::SCREEN, [100, 100, 120, 120, 0, 0], true, 0);
    let triangle = inked(shape_kind::TRIANGLE, coordinates::SCREEN, [10, 20, 40, 20, 10, 50], true, 0);
    let cut = drawn(vec![clip, filled, outside, triangle]);
    assert!(cut.quads.len() >= 2);
    assert_eq!(bounds(&cut.quads[0]), (15.0, 25.0, 25.0, 35.0));
    assert!(cut.quads[0].iter().all(|vertex| vertex.u == WHITE_UV && vertex.rgba == INK));
    for corners in cut.quads[1..].iter().map(window) {
        assert!(corners.iter().all(|corner| (15.0..=25.0).contains(&corner.0) && (25.0..=35.0).contains(&corner.1)), "{corners:?}");
    }
}

#[test]
fn without_a_device_fades_color_the_corners_an_opacity_fades_and_an_arc_keeps_its_reach() {
    let red_to_blue =
        DrawShape { color: 0xff00_00ff, color2: 0xffff_0000, ..shape(shape_kind::BOX, coordinates::SCREEN, [0, 0, 100, 50, 0, 0], true) };
    let faded = drawn(vec![red_to_blue]);
    assert_eq!(faded.quads[0].map(|vertex| vertex.rgba), [0xff00_00ff, 0xffff_0000, 0xffff_0000, 0xff00_00ff]);

    let half = state(shape_kind::OPACITY, [0; 4], 0x8000_0000);
    let dimmed = drawn(vec![half, inked(shape_kind::DOT, coordinates::SCREEN, [7, 9, 0, 0, 0, 0], false, 0)]);
    assert_eq!(dimmed.quads[0][0].rgba, 0x4033_6699);

    let quarter = DrawShape { arc_sweep: 90.0, ..inked(shape_kind::CIRCLE, coordinates::SCREEN, [900, 700, 0, 0, 100, 0], true, 0) };
    let pie = drawn(vec![quarter]);
    assert!(!pie.quads.is_empty());
    for quad in pie.quads.iter().map(window) {
        assert!(quad.iter().all(|point| point.0 >= CENTER.0 - 0.01 && point.1 <= CENTER.1 + 0.01), "{quad:?}");
        assert!(at_center(quad[0]) && quad[1..].iter().all(|&point| on_ellipse(point, (100.5, 100.5))));
    }
}

fn looking(width: usize, height: usize, pixels: Vec<u8>, look: Look) -> Arc<Image> {
    Arc::new(Image { width, height, bytes: Arc::new(pixels), offset: 0, look })
}

#[test]
fn the_atlas_puts_nearest_images_on_pages_of_their_own_and_premultiplied_ones_straight() {
    let nearest = Look { premultiplied: false, nearest: true };
    let premultiplied = Look { premultiplied: true, nearest: false };
    let atlas = atlas_of(vec![
        ((1, ImageKey::Set(1)), looking(1, 1, vec![64, 32, 0, 128], premultiplied)),
        ((2, ImageKey::Set(1)), looking(2, 1, vec![9; 8], nearest)),
        ((3, ImageKey::Set(1)), image_of(3, 1, 0)),
    ]);
    let place = |owner| atlas.place(owner, ImageKey::Set(1)).unwrap();
    assert_eq!((place(1).page, place(3).page), (0, 0));
    assert_ne!(place(2).page, 0);
    assert!(atlas.pages[place(2).page].nearest && !atlas.pages[0].nearest);
    assert_eq!(atlas.pages[0].canvas.get(place(1).left, place(1).top), Some(u32::from_le_bytes([128, 64, 0, 128])));

    let mut changed = atlas;
    changed.follow(&Images { version: 2, entries: vec![((2, ImageKey::Set(1)), looking(2, 1, vec![9; 8], Look::default()))], ..Images::default() });
    assert_eq!(changed.place(2, ImageKey::Set(1)).map(|place| place.page), Some(0), "a changed look packs anew");
}

#[test]
fn an_image_keeps_the_look_its_flags_give() {
    let owner = 44;
    set_image(owner, 7, 1, 1, Some(&[1, 2, 3, 4]), image_flag::PREMULTIPLIED | image_flag::NEAREST).unwrap();
    set_image(owner, 8, 1, 1, Some(&[1, 2, 3, 4]), 0).unwrap();
    let looks: Vec<_> = images_of(owner).into_iter().map(|(key, image)| (key, image.look)).collect();
    assert_eq!(looks, [(ImageKey::Set(7), Look { premultiplied: true, nearest: true }), (ImageKey::Set(8), Look::default())]);
    remove_images(owner);
}

#[test]
fn evenly_spread_dashes_fit_a_closed_path_and_end_an_open_one_on_a_dash() {
    let closed = even(6.0, 10.0, 292.0, true);
    assert!(close(closed.period * 29.0, 292.0) && close(closed.on, 6.0 * 292.0 / 290.0));
    let open = even(5.0, 10.0, 100.0, false);
    assert!(close(open.period * 11.0 - (open.period - open.on), 100.0));
    assert_eq!(even(5.0, 10.0, 3.0, false).on, 3.0, "a path shorter than a dash is one dash");
    assert_eq!(even(0.0, 10.0, 100.0, true), Dash::default());
    assert!(close(box_outline([0.0, 0.0, 100.0, 50.0], 10.0, 2.0), 4.0 * 40.0 + 4.0 * 15.0 + std::f32::consts::TAU * 9.0));
    assert!(close(ellipse_outline([0.0, 0.0, 64.0, 64.0], 4.0, [0.0; 2]), std::f32::consts::TAU * 30.0));
    assert!(close(ellipse_outline([0.0, 0.0, 64.0, 64.0], 4.0, [1.0, std::f32::consts::PI]), std::f32::consts::PI * 30.0));
}

fn in_a_font(font: u32, x: i32, y: i32, text: &str) -> DrawShape {
    DrawShape { font, color: INK, ..text_shape(coordinates::SCREEN, x, y, text, 0) }
}

fn set_font(font: u32) -> Arc<FontSpec> {
    font::set(1, font, Some("Segoe UI"), 20.0, 400, false).expect("an installed family");
    font::spec(1, font).unwrap()
}

#[test]
fn text_in_a_font_is_a_prim_in_its_lists_order_in_either_resolution() {
    let spec = set_font(7);
    let text = "Hi";
    let box_at = |x| inked(shape_kind::BOX, coordinates::SCREEN, [x, 0, x + 4, 4, 0, 0], true, 0);
    let half = state(shape_kind::OPACITY, [0; 4], 0x8000_0000);
    let shapes =
        vec![box_at(0), half, DrawShape { rotation: 90.0, outline: 2, outline_color: 0xff00_00ff, ..in_a_font(7, 30, 40, text) }, box_at(10)];
    let render = DrawList { text: text.as_bytes().to_vec().into(), ..sharp(shapes) };
    let picture = layered(vec![render], &VIEW);
    assert!(matches!(picture.prims[..], [Prim::RoundRect { .. }, Prim::Text(_), Prim::RoundRect { .. }]), "{:?}", picture.prims);
    let Prim::Text(ref prim) = picture.prims[1] else { unreachable!() };
    assert_eq!((prim.origin, prim.scale, prim.outline), ([30.0, 40.0], [1.0, 1.0], 2.0));
    assert_eq!(prim.turn, 90f32.to_radians());
    let ink = unit_color(INK);
    assert_eq!(prim.inks[..], [[ink[0], ink[1], ink[2], ink[3] * (128.0 / 255.0)]], "the opacity before it fades it");
    assert_eq!(prim.outline_color[..3], [1.0, 0.0, 0.0]);
    assert_eq!(*prim.layout, font::layout(&spec, text.as_bytes(), Pen::Own(INK), Flow::of(&in_a_font(7, 0, 0, text))));
    assert!(picture.mesh.runs.iter().all(|run| run.ink != (Ink::Glyphs { font: 0, page: 0 })), "the game's font draws none of it");

    let shapes = vec![DrawShape { outline: 1, ..in_a_font(7, 10, 20, text) }, in_a_font(99, 0, 0, text)];
    let game = layered(vec![DrawList { text: text.as_bytes().to_vec().into(), ..list(shapes, text, false) }], &VIEW);
    let [Prim::Text(ref prim)] = game.prims[..] else { panic!("{:?}", game.prims) };
    assert_eq!((prim.origin, prim.scale, prim.outline), ([30.0, 60.0], [3.0, 3.0], 3.0), "a game list's lengths grow to the window's");
    assert_eq!(game.canvas.as_ref().unwrap().dirty(), None, "the canvas draws no text in a font");
}

#[test]
fn a_layout_is_made_once_while_its_text_is_drawn() {
    let spec = set_font(8);
    let mut texts = Texts::default();
    let flow = Flow::of(&in_a_font(8, 0, 0, ""));
    let first = texts.get(&spec, b"same", Pen::Code(2), flow);
    texts.turn();
    assert!(Arc::ptr_eq(&first, &texts.get(&spec, b"same", Pen::Code(2), flow)));
    assert!(!Arc::ptr_eq(&first, &texts.get(&spec, b"same", Pen::Code(3), flow)));
    texts.turn();
    texts.turn();
    assert!(!Arc::ptr_eq(&first, &texts.get(&spec, b"same", Pen::Code(2), flow)), "a text not drawn for a screen update is dropped");
}

#[test]
fn without_a_device_text_in_a_font_is_quads_of_the_glyph_pages_in_order() {
    set_font(9);
    let text = "Hi";
    let shapes = vec![
        inked(shape_kind::BOX, coordinates::SCREEN, [0, 0, 4, 4, 0, 0], true, 0),
        DrawShape { shadow_color: 0xff00_0000, shadow_x: 2, shadow_y: 2, ..in_a_font(9, 100, 50, text) },
    ];
    let list = DrawList { text: text.as_bytes().to_vec().into(), ..sharp(shapes) };
    let start = std::time::Instant::now();
    let mesh = loop {
        let mesh = quads_of(&list, &VIEW, &atlas_of(vec![]));
        if mesh.runs.len() > 1 {
            break mesh;
        }
        assert_eq!(mesh.runs.len(), 1, "a text whose glyphs are not ready is not drawn in part");
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "timed out");
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let runs: Vec<_> = mesh.runs.iter().map(|run| (run.ink, run.quads)).collect();
    assert_eq!(runs, [(Ink::Atlas { page: 0 }, 1), (Ink::Letters { page: 0 }, 4)], "a shadow and a glyph for each character");
    let [shadow, glyph] = [&mesh.quads[1], &mesh.quads[3]].map(bounds);
    assert!(glyph.0 >= 100.0 && glyph.0 < 104.0 && glyph.1 >= 50.0, "{glyph:?}");
    assert_eq!((shadow.0, shadow.1), (glyph.0 + 2.0, glyph.1 + 2.0), "the shadow lies 2 pixels right and down");
    assert!(mesh.quads[3].iter().all(|vertex| vertex.rgba == INK) && mesh.quads[1].iter().all(|vertex| vertex.rgba == 0xff00_0000));
}

#[test]
fn text_in_a_font_measures_on_any_thread_as_it_lays_out() {
    let spec = set_font(10);
    let shape = DrawShape { wrap_width: 30, ..in_a_font(10, 0, 0, "") };
    let layout = font::layout(&spec, b"Hello world", Pen::Code(0), Flow::of(&shape));
    let size = std::thread::spawn(move || text_size(1, &shape, b"Hello world", true)).join().unwrap();
    assert_eq!(size, Ok((layout.width.ceil() as i32, layout.height.ceil() as i32)));
    assert_eq!(text_size(1, &DrawShape { font: 11, ..shape }, b"x", false), Err(DrawError::NoFont));
}

#[test]
fn full_glyph_pages_are_emptied_once_a_screen_update_and_one_that_needs_more_adds_pages() {
    let raster = font::raster(10.0, None);
    let big = GlyphBitmap { left: 0, top: 0, width: 1000, height: 1000, pixels: vec![255; 2_000_000] };
    let key = |glyph| GlyphKey { face: 0, em: 640, glyph, sub: 0, spread: 0 };
    let mut pages = LetterPages::default();
    pages.turn();
    for glyph in 0..4 {
        assert_eq!(pages.place(key(glyph), &raster, &big).map(|place| place.page), Some(usize::from(glyph)));
    }
    assert!(!pages.again);
    assert_eq!(pages.place(key(4), &raster, &big).map(|place| (place.page, place.left, place.top)), Some((0, 0, 0)));
    assert!(pages.again, "what was drawn from the emptied pages is drawn again");
    for glyph in 5..8 {
        assert!(pages.place(key(glyph), &raster, &big).is_some());
    }
    assert_eq!(pages.place(key(8), &raster, &big).map(|place| place.page), Some(4), "emptied once a screen update, then grown");
    assert_eq!(pages.pages.len(), 5);
}

#[test]
fn a_glyph_wider_than_a_page_takes_a_page_of_its_own_size() {
    let raster = font::raster(10.0, None);
    let huge = GlyphBitmap { left: 0, top: 0, width: 2100, height: 1500, pixels: vec![255; 2100 * 1500 * 2] };
    let mut pages = LetterPages::default();
    pages.turn();
    let place = pages.place(GlyphKey { face: 0, em: 640, glyph: 1, sub: 0, spread: 0 }, &raster, &huge).expect("placed");
    assert_eq!((place.page, place.width, place.height), (0, 2100, 1500));
    assert_eq!((pages.pages[0].0.canvas.width(), pages.pages[0].0.canvas.height()), (2100, LETTER_PAGE.max(1500)));
}

#[test]
fn a_font_set_again_shows_in_the_text_already_drawn() {
    set_font(12);
    let text = "Wide words";
    let list = Arc::new(DrawList { text: text.as_bytes().to_vec().into(), ..sharp(vec![in_a_font(12, 0, 0, text)]) });
    let (palette, colors) = game_colors();
    let game = GameColors { palette: &palette, font: &colors };
    let mut picture = Picture { layered: true, ..Picture::default() };
    picture.draw(scene(1), &VIEW, game, None, &[Arc::clone(&list)], &mut Fixed);
    let width = |picture: &Picture| match &picture.prims[..] {
        [Prim::Text(prim)] => prim.layout.width,
        prims => panic!("{prims:?}"),
    };
    let before = width(&picture);
    font::set(1, 12, Some("Consolas"), 40.0, 400, false).expect("an installed family");
    picture.compose(&VIEW, game, &mut Fixed);
    assert!(width(&picture) > before * 1.5, "{before} {}", width(&picture));
}

#[test]
fn memory_that_cannot_be_had_is_an_error_not_an_abort() {
    assert_eq!(buffer(usize::MAX / 2), Err(DrawError::OutOfMemory));
    let mut canvas = Canvas::new(4, 4);
    assert!(!canvas.try_resize(usize::MAX / 8, 1));
    assert_eq!((canvas.width(), canvas.height(), canvas.pixels().len()), (0, 0, 0));
    assert!(canvas.try_resize(3, 2));
    assert_eq!(canvas.pixels().len(), 6);
}

fn on_unit(shape: DrawShape, unit: u64, at: [f32; 2], span: [f32; 2]) -> DrawShape {
    DrawShape { target: target::UNIT, target_id: unit, target_x: at[0], target_y: at[1], span_x: span[0], span_y: span[1], ..shape }
}

fn with_unit() -> View {
    let unit = anchor::Unit { id: 7, collision: [300.0, 600.0, 420.0, 660.0], picture: None, orders: Some((4, 6)) };
    let frame = anchor::Frame { size: [1920.0, 1440.0], game: [640.0, 480.0], units: vec![unit], ..anchor::Frame::default() };
    View { targets: Some(Arc::new(frame)), ..VIEW }
}

#[test]
fn a_shape_on_a_unit_starts_at_its_point_reaches_by_its_span_and_one_on_an_unseen_unit_draws_nothing() {
    let bar = on_unit(inked(shape_kind::BOX, 0, [0, 2, 0, 6, 0, 0], true, 0), 7, [0.0, 1.0], [1.0, 0.0]);
    let ring = on_unit(inked(shape_kind::CIRCLE, 0, [0, 0, 0, 0, 2, 0], false, 1), 7, [0.5, 0.5], [0.5, 0.5]);
    let lost = on_unit(inked(shape_kind::BOX, 0, [0, 0, 5, 5, 0, 0], true, 0), 8, [0.0, 0.0], [0.0, 0.0]);
    let render = absolute(&layered(vec![sharp(vec![bar, ring, lost])], &with_unit()));
    assert_eq!(render.len(), 2, "{render:?}");
    assert!(matches!(render[0], Prim::RoundRect { rect: [300.0, 662.0, 420.0, 666.0], .. }), "{:?}", render[0]);
    let Prim::Ellipse { rect, .. } = render[1] else { panic!("{:?}", render[1]) };
    assert_eq!(rect, [298.0, 568.0, 423.0, 693.0], "radius 2 plus half the unit, around its middle");
    let game = absolute(&layered(vec![list(vec![bar], "", false)], &with_unit()));
    assert!(matches!(game[..], [Prim::RoundRect { rect: [300.0, 666.0, 420.0, 678.0], .. }]), "game pixels from the point: {game:?}");
    assert!(layered(vec![sharp(vec![bar])], &VIEW).prims.is_empty(), "no target known yet");
}

#[test]
fn a_placed_shape_of_a_game_list_leaves_the_canvas_to_the_renderer() {
    let dot = shape(shape_kind::DOT, coordinates::SCREEN, [3, 3, 0, 0, 0, 0], false);
    let placed =
        DrawShape { layer: bwrapi_protocol::draw::layer::WORLD, ..inked(shape_kind::BOX, coordinates::SCREEN, [10, 10, 20, 20, 0, 0], true, 0) };
    let game = list(vec![dot, placed], "", false);
    assert!(!game.quad(&dot) && game.quad(&placed));
    let picture = layered(vec![game], &VIEW);
    assert!(matches!(picture.prims[..], [Prim::RoundRect { rect: [30.0, 30.0, 60.0, 60.0], .. }]), "{:?}", picture.prims);
    assert_eq!(picture.items.iter().map(|item| item.place).collect::<Vec<_>>(), [Some(Depth::Layer(bwrapi_protocol::draw::layer::WORLD))]);
}

#[test]
fn the_renderers_quads_go_where_their_shapes_layer_puts_them() {
    let over = DrawShape { layer: bwrapi_protocol::draw::layer::CURSOR, ..inked(shape_kind::BOX, coordinates::SCREEN, [0, 0, 4, 4, 0, 0], true, 0) };
    let under = DrawShape { layer: bwrapi_protocol::draw::layer::UNDER_UNIT, ..on_unit(over, 7, [0.0, 0.0], [1.0, 1.0]) };
    let plain = inked(shape_kind::BOX, coordinates::SCREEN, [0, 0, 4, 4, 0, 0], true, 0);
    let mesh = quads_of(&sharp(vec![plain, over, under, plain]), &with_unit(), &atlas_of(vec![]));
    let places: Vec<_> = mesh.runs.iter().map(|run| (run.place, run.quads)).collect();
    assert_eq!(places, [(Depth::Console, 1), (Depth::Layer(bwrapi_protocol::draw::layer::CURSOR), 1), (Depth::Under(7), 1), (Depth::Console, 1)]);
}

#[test]
fn a_kept_shape_of_a_unit_off_the_screen_lies_on_its_edge_turned_toward_it() {
    let unit = anchor::Unit { id: 7, collision: [-900.0, 600.0, -860.0, 640.0], picture: None, orders: None };
    let frame = anchor::Frame { size: [1920.0, 1440.0], game: [640.0, 480.0], units: vec![unit], ..anchor::Frame::default() };
    let view = View { targets: Some(Arc::new(frame)), ..VIEW };
    let arrow = DrawShape {
        target_edge: bwrapi_protocol::draw::target_edge::KEEP | bwrapi_protocol::draw::target_edge::TURN,
        ..on_unit(inked(shape_kind::BOX, 0, [-40, -6, 0, 6, 0, 0], true, 0), 7, [0.5, 0.5], [0.0, 0.0])
    };
    let gone = DrawShape { target_edge: 0, ..arrow };
    let prims = absolute(&layered(vec![sharp(vec![arrow, gone])], &view));
    let [Prim::RoundRect { rect, turn, .. }] = prims[..] else { panic!("{prims:?}") };
    assert_eq!(rect, [0.0, 614.0, 40.0, 626.0], "moved inward onto the screen");
    assert!((f64::from(turn) - std::f64::consts::PI).abs() < 1e-6, "pointing left: {turn}");
}

#[test]
fn only_the_moving_shape_is_composed_again_and_nothing_once_it_rests() {
    let (palette, font) = game_colors();
    let game = GameColors { palette: &palette, font: &font };
    let still = inked(shape_kind::BOX, coordinates::SCREEN, [10, 10, 50, 50, 0, 0], true, 0);
    let moving = |x: i32| DrawShape {
        key: 1,
        duration: 1000,
        enter_alpha: 255,
        ..inked(shape_kind::BOX, coordinates::MOUSE, [x, 0, x + 20, 20, 0, 0], true, 0)
    };
    let mut motion = Motion::default();
    let mut picture = Picture { layered: true, ..Picture::default() };
    let mut frame = |picture: &mut Picture, now: f64, list: &Arc<DrawList>| {
        let lists = motion.frame(now, std::slice::from_ref(list));
        match picture.layers.is_empty() {
            true => picture.draw(scene(1), &VIEW, game, None, &lists, &mut Fixed),
            false => {
                picture.layers[0].0 = Arc::clone(&lists[0]);
                picture.compose(&VIEW, game, &mut Fixed);
            }
        }
        picture.known = vec![true; picture.sheets.count()];
        picture.work.iter().map(|work| work.regions.len()).sum::<usize>()
    };
    let first = Arc::new(sharp(vec![still, moving(0)]));
    assert_eq!(frame(&mut picture, 0.0, &first), 2);
    assert_eq!(frame(&mut picture, 2.0, &first), 0, "at rest");
    let second = Arc::new(sharp(vec![still, moving(100)]));
    assert_eq!(frame(&mut picture, 2.0, &second), 0, "moving from where it was");
    assert_eq!(frame(&mut picture, 2.5, &second), 1, "the moving shape alone, in a group of its own");
    let at = picture.mesh.quads.last().map(|quad| corners(quad)[0]).unwrap();
    assert!((at.0 - 79.0 / 3.0).abs() < 0.01 && (at.1 - 59.0 / 3.0).abs() < 0.01, "halfway, by the cursor: {at:?}");
    assert_eq!(frame(&mut picture, 3.0, &second), 1, "once more where it rests");
    assert_eq!(frame(&mut picture, 3.1, &second), 0);
    let slide = DrawShape { kind: shape_kind::OPACITY, color: 0xff00_0000, key: 2, duration: 1000, enter_y: 300, ..DrawShape::default() };
    let panel = Arc::new(sharp(vec![slide, still, moving(100)]));
    frame(&mut picture, 4.0, &panel);
    assert_eq!(frame(&mut picture, 4.5, &panel), 0, "a panel sliding in moves its quads");
}

#[test]
fn an_opacitys_motion_fades_and_moves_the_shapes_after_it_on_either_path() {
    let opacity = DrawShape { kind: shape_kind::OPACITY, color: 0xff00_0000, ..DrawShape::default() };
    let square = inked(shape_kind::BOX, coordinates::SCREEN, [10, 10, 20, 20, 0, 0], true, 0);
    let pose = Pose { offset: [5.0, -2.0], alpha: 0.5, ..Pose::REST };
    let list = DrawList { live: vec![Live { look: pose, moving: true, ..Live::of(&opacity) }, Live::of(&square)], ..sharp(vec![opacity, square]) };
    let picture = layered(vec![list], &VIEW);
    assert_eq!(absolute(&picture), [Prim::round_rect([15.0, 8.0, 25.0, 18.0], 0.0, 0.0, 0.0, unit_color(INK))]);
    assert_eq!(picture.items[0].alpha, 0.5, "the group's quad fades, not what it composes");
    assert_eq!(picture.mesh.quads[0][0].rgba, 0x80ff_ffff);
    let list = DrawList { live: vec![Live { look: pose, moving: true, ..Live::of(&opacity) }, Live::of(&square)], ..sharp(vec![opacity, square]) };
    let mesh = quads_of(&list, &VIEW, &atlas_of(vec![]));
    assert_eq!(bounds(&mesh.quads[0]), (15.0, 8.0, 25.0, 18.0));
    assert_eq!(mesh.quads[0][0].rgba >> 24, 0x40);
}

#[test]
fn the_queue_path_puts_the_text_after_a_placed_shape_back_on_the_console() {
    let under = DrawShape {
        layer: bwrapi_protocol::draw::layer::UNDER_UNIT,
        ..on_unit(inked(shape_kind::BOX, 0, [0, 0, 4, 4, 0, 0], true, 0), 7, [0.0; 2], [1.0; 2])
    };
    let label = DrawShape { color: INK, ..text_shape(coordinates::SCREEN, 5, 4, "ab", 0) };
    let list = DrawList { text: b"ab".to_vec().into(), ..sharp(vec![under, label]) };
    let (palette, font) = game_colors();
    let mut picture = Picture { atlas: atlas_of(vec![]), ..Picture::default() };
    let view = with_unit();
    picture.draw(scene(1), &view, GameColors { palette: &palette, font: &font }, None, &[Arc::new(list)], &mut Fixed);
    let places: Vec<_> = picture.mesh.runs.iter().map(|run| (run.ink, run.place)).collect();
    assert_eq!(places, [(Ink::Atlas { page: 0 }, Depth::Under(7)), (Ink::Glyphs { font: 0, page: 0 }, Depth::Console)]);
}

#[test]
fn groups_the_sheets_cannot_hold_are_drawn_from_the_atlas() {
    let whole = |unit: u64| {
        let shape =
            DrawShape { layer: bwrapi_protocol::draw::layer::UNDER_UNIT, ..inked(shape_kind::BOX, 0, [-2000, -2000, 2000, 2000, 0, 0], true, 0) };
        on_unit(shape, unit, [0.0; 2], [0.0; 2])
    };
    let units = (0..10).map(|id| anchor::Unit { id, collision: [100.0, 100.0, 140.0, 140.0], picture: None, orders: Some((1, 2)) }).collect();
    let frame = anchor::Frame { size: [1920.0, 1440.0], game: [640.0, 480.0], units, ..anchor::Frame::default() };
    let view = View { targets: Some(Arc::new(frame)), ..VIEW };
    let (palette, font) = game_colors();
    let mut picture = Picture { layered: true, atlas: atlas_of(vec![]), ..Picture::default() };
    let lists = [Arc::new(sharp((0..10).map(whole).collect()))];
    picture.draw(scene(1), &view, GameColors { palette: &palette, font: &font }, None, &lists, &mut Fixed);
    assert!(picture.overflowed && !picture.layered && picture.prims.is_empty());
    assert_eq!(picture.mesh.runs.len(), 10);
    assert!(picture.mesh.runs.iter().all(|run| run.ink == Ink::Atlas { page: 0 }));
}

#[test]
fn a_glass_shape_lays_its_backdrop_under_its_color_on_a_sheet_of_its_own_composed_at_every_update() {
    let panel = DrawShape {
        radius: 6,
        backdrop_blur: 12,
        backdrop_darken: 51,
        backdrop_desaturate: 255,
        ..inked(shape_kind::BOX, coordinates::SCREEN, [10, 20, 50, 40, 0, 0], true, 0)
    };
    let plain = inked(shape_kind::BOX, coordinates::SCREEN, [100, 20, 140, 40, 0, 0], true, 0);
    let mut picture = layered(vec![sharp(vec![panel, plain])], &VIEW);
    let backdrop = Prim::Backdrop {
        rect: [10.0, 20.0, 50.0, 40.0],
        radius: 6.0,
        feather: 0.0,
        turn: 0.0,
        round: false,
        blur: 12.0,
        darken: 0.2,
        desaturate: 1.0,
        at: [0.0; 2],
    };
    assert_eq!(absolute(&picture)[..2], [backdrop, Prim::round_rect([10.0, 20.0, 50.0, 40.0], 6.0, 0.0, 0.0, unit_color(INK))]);
    assert_eq!(picture.sheets.count(), 2);
    let glassy: Vec<bool> = (0..2).map(|sheet| picture.sheets.glassy(sheet)).collect();
    assert_eq!(glassy, [true, false], "the glass first, as its list draws it first");
    let Some(Prim::Backdrop { at, .. }) = picture.work[0].prims.iter().find(|prim| matches!(prim, Prim::Backdrop { .. })) else { panic!() };
    assert_eq!(*at, [9.0, 19.0], "its sheet pixel lies where the screen's is");
    let (palette, font) = game_colors();
    picture.known = vec![true; 2];
    picture.everything = false;
    picture.compose(&VIEW, GameColors { palette: &palette, font: &font }, &mut Fixed);
    assert_eq!((picture.work[0].regions.len(), picture.work[1].regions.len()), (1, 0));
    picture.compose(&VIEW, GameColors { palette: &palette, font: &font }, &mut Fixed);
    assert_eq!((picture.work[0].regions.len(), picture.work[1].regions.len()), (1, 0), "the same lists and screen: the glass again");
    let without = layered(vec![sharp(vec![DrawShape { kind: shape_kind::LINE, ..panel }])], &VIEW);
    assert!(!absolute(&without).iter().any(|prim| matches!(prim, Prim::Backdrop { .. })), "a line has no backdrop");
    let world = layered(vec![sharp(vec![DrawShape { layer: bwrapi_protocol::draw::layer::TERRAIN, ..panel }])], &VIEW);
    assert!(!absolute(&world).iter().any(|prim| matches!(prim, Prim::Backdrop { .. })), "glass on the world draws its color alone");
}
