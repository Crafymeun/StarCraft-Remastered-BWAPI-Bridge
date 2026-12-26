use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use bwrapi_protocol::draw::DrawShape;

use crate::bitmap::{self, text_code, Font};
use crate::font::{self, Flow, FontSpec, Grown, TextLayout};
use crate::gpu::{Prim, Shadow, TextPrim};

use super::colors::{Colors, Pen};
use super::motion::Live;

use super::space::{Point, Space};
use super::DrawList;

/// Offsets and advance in game pixels; size and position in atlas pixels ([`Glyphs::pixel_scale`] of them to a game pixel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glyph {
    pub(super) page: u32,
    pub(super) bearing: [f32; 2],
    pub(super) size: [f32; 2],
    pub(super) atlas: [f32; 2],
    pub(super) advance: f32,
}

pub(super) trait Glyphs {
    fn glyph(&mut self, font: usize, character: char) -> Option<Glyph>;
    fn line_height(&mut self, font: usize) -> f32;
    fn atlas_size(&self) -> f32;
    /// Atlas pixels per game pixel of a font: the game steps the glyph scale with the window size, not the screen's scale.
    fn pixel_scale(&mut self, font: usize) -> f32;
}

/// A tab is four spaces wide, as in the bitmap fonts (twice their widest glyph, a space half of it).
const TAB_SPACES: f64 = 4.0;

pub(super) fn tab_width(font: usize, unit: f64, glyphs: &mut impl Glyphs) -> f64 {
    glyphs.glyph(font, ' ').map_or(0.0, |glyph| f64::from(glyph.advance) * unit) * TAB_SPACES
}

/// The width of the widest line and the height of all lines of `text` in `font`, in the pixels `Builder::text` draws it in
/// at `unit` pixels to a game pixel; the codes that only color or align take no width.
pub(super) fn text_extent(text: &str, font: usize, unit: Point, glyphs: &mut impl Glyphs) -> Point {
    let tab = tab_width(font, unit.0, glyphs);
    let widest = text.split('\n').map(|line| text_width(line, font, tab, unit.0, glyphs)).fold(0.0, f64::max);
    let lines = text.matches('\n').count() + 1;
    (widest, lines as f64 * f64::from(glyphs.line_height(font)) * unit.1)
}

/// What `text` takes in a list: in the bitmap font `bitmap` when the list is drawn into the canvas with one, else in the
/// TrueType font at `unit` pixels to a game pixel.
pub(super) fn measure(text: &[u8], font: usize, unit: Point, bitmap: Option<&Font>, glyphs: &mut impl Glyphs) -> Point {
    let Some(bitmap) = bitmap else {
        return text_extent(&String::from_utf8_lossy(text), font, unit, glyphs);
    };
    let glyphs = RefCell::new(glyphs);
    let wide = |font: usize, character: char| glyphs.borrow_mut().glyph(font, character).map_or(0, |glyph| glyph.advance.round() as i32);
    let (width, height) = bitmap::text_extent(bitmap, font as u8, text, &wide);
    (width as f64, height as f64)
}

/// The advance of the whole text, every line together, as the bitmap fonts align by it; `unit` pixels to a game pixel.
pub(super) fn text_width(text: &str, font: usize, tab: f64, unit: f64, glyphs: &mut impl Glyphs) -> f64 {
    text.chars()
        .map(|character| match character as u32 {
            text_code::TAB => tab,
            0..=31 => 0.0,
            _ => glyphs.glyph(font, character).map_or(0.0, |glyph| f64::from(glyph.advance) * unit),
        })
        .sum()
}

/// A text shape's outline and shadow in pixels of the window, `scale` of them to a pixel of its list, and their colors
/// as the list's colors.
pub(super) struct Decor {
    pub(super) scale: [f32; 2],
    pub(super) outline: f32,
    pub(super) outline_rgba: u32,
    pub(super) shadow: Option<([f32; 2], f32, u32)>,
}

impl Decor {
    pub(super) fn of(shape: &DrawShape, colors: &Colors, scale: [f32; 2]) -> Self {
        let length = |value: i32| value.max(0) as f32 * scale[1];
        let outline = length(shape.outline);
        let shadow = (shape.shadow_color != 0).then(|| {
            let offset = [shape.shadow_x as f32 * scale[0], shape.shadow_y as f32 * scale[1]];
            (offset, length(shape.shadow_blur) * 0.5, colors.shape(shape.shadow_color))
        });
        Self { scale, outline, outline_rgba: colors.shape(shape.outline_color), shadow }
    }

    pub(super) fn passes(&self) -> Vec<([f32; 2], Option<Grown>, Option<u32>)> {
        font::passes(self.outline, self.outline_rgba, self.shadow)
    }
}

/// The prim of a text shape in a font of its session's, its colors' alpha multiplied by `opacity`; `None` for a font
/// the session has not set.
pub(super) fn text_prim(
    texts: &mut Texts,
    list: &DrawList,
    shape: &DrawShape,
    live: &Live,
    space: &Space,
    colors: &Colors,
    opacity: f64,
) -> Option<Prim> {
    let (spec, text) = (font::spec(list.owner, shape.font)?, list.text_of(shape)?);
    let first = colors.pen(shape.color);
    let layout = texts.get(&spec, text, first, Flow::of(shape));
    let window = space.to_window();
    let (anchor, extra_turn) = space.origin(shape, live)?;
    let decor = Decor::of(shape, colors, [window.0 as f32, window.1 as f32]);
    let opacity = opacity * live.look.alpha;
    let unit = |rgba: u32| {
        let [red, green, blue, alpha] = rgba.to_le_bytes().map(|channel| f32::from(channel) / 255.0);
        [red, green, blue, alpha * opacity as f32]
    };
    let ink = |pen: Pen| match live.look.ink {
        Some(ink) if pen == first => colors.glyph(colors.pen(ink), 1),
        _ => colors.glyph(pen, 1),
    };
    Some(Prim::Text(TextPrim {
        inks: layout.pens.iter().map(|pen| unit(ink(*pen))).collect(),
        layout,
        origin: [(anchor.0 * window.0) as f32, (anchor.1 * window.1) as f32],
        scale: decor.scale,
        turn: (shape.rotation + extra_turn as f32).to_radians(),
        outline: decor.outline,
        outline_color: unit(decor.outline_rgba),
        shadow: decor.shadow.map(|(offset, sigma, rgba)| Shadow { offset, sigma, color: unit(rgba) }),
    }))
}

/// The layouts of the text shapes in fonts of the sessions, kept while the screen updates after the one that laid
/// them out still draw them.
#[derive(Default)]
pub(super) struct Texts {
    now: HashMap<u64, Vec<Laid>>,
    before: HashMap<u64, Vec<Laid>>,
}

struct Laid {
    serial: u64,
    pen: Pen,
    flow: Flow,
    text: Vec<u8>,
    layout: Arc<TextLayout>,
}

impl Texts {
    /// Starts a screen update: what the last one did not draw is dropped at the next.
    pub(super) fn turn(&mut self) {
        self.before = std::mem::take(&mut self.now);
    }

    pub(super) fn get(&mut self, spec: &FontSpec, text: &[u8], pen: Pen, flow: Flow) -> Arc<TextLayout> {
        let mut hasher = DefaultHasher::new();
        (spec.serial, pen, text).hash(&mut hasher);
        (flow.wrap.to_bits(), flow.max_lines, flow.line_gap.to_bits(), flow.letter_gap.to_bits(), flow.align, flow.valign).hash(&mut hasher);
        let hash = hasher.finish();
        let same = |laid: &Laid| laid.serial == spec.serial && laid.pen == pen && laid.flow == flow && laid.text == text;
        if let Some(laid) = self.now.get(&hash).and_then(|all| all.iter().find(|laid| same(laid))) {
            return Arc::clone(&laid.layout);
        }
        let kept = self.before.get_mut(&hash).and_then(|all| all.iter().position(same).map(|at| all.swap_remove(at)));
        let laid = kept.unwrap_or_else(|| Laid {
            serial: spec.serial,
            pen,
            flow,
            text: text.to_vec(),
            layout: Arc::new(font::layout(spec, text, pen, flow)),
        });
        let layout = Arc::clone(&laid.layout);
        self.now.entry(hash).or_default().push(laid);
        layout
    }
}
