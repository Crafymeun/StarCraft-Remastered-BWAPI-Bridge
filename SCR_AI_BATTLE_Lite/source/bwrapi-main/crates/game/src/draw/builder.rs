use bwrapi_protocol::draw::{shape_kind, target, DrawShape};

use crate::bitmap::text_code;
use crate::font::{self, Flow};

use super::colors::{Colors, Pen};

use super::letters::LetterPages;

use super::motion::{Live, Pose};

use super::atlas::{Atlas, Place};
use super::figure::{ramp, Figure, Style};
use super::mesh::{Ink, Mesh, Vertex};
use super::space::{Point, Space};
use super::text::{tab_width, text_width, Decor, Glyph, Glyphs, Texts};
use super::DrawList;

/// A corner of a quad in the pixels of a list's space, with its atlas point and color.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Corner {
    at: Point,
    uv: (f32, f32),
    rgba: u32,
}

impl Corner {
    fn toward(&self, other: &Self, share: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * share;
        let uv = (mix(f64::from(self.uv.0), f64::from(other.uv.0)) as f32, mix(f64::from(self.uv.1), f64::from(other.uv.1)) as f32);
        Self { at: (mix(self.at.0, other.at.0), mix(self.at.1, other.at.1)), uv, rgba: blend(self.rgba, other.rgba, share) }
    }
}

fn blend(a: u32, b: u32, share: f64) -> u32 {
    let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
    u32::from_le_bytes(std::array::from_fn(|channel| (f64::from(a[channel]) + (f64::from(b[channel]) - f64::from(a[channel])) * share).round() as u8))
}

/// The part of the convex polygon `corners` inside `clip` (left, top, right, bottom).
fn clipped(corners: &[Corner], clip: [f64; 4]) -> Vec<Corner> {
    let mut polygon = corners.to_vec();
    for edge in 0..4 {
        let (axis, bound, low) = match edge {
            0 => (0, clip[0], true),
            1 => (1, clip[1], true),
            2 => (0, clip[2], false),
            _ => (1, clip[3], false),
        };
        let along = |corner: &Corner| if axis == 0 { corner.at.0 } else { corner.at.1 };
        let inside = |corner: &Corner| if low { along(corner) >= bound } else { along(corner) <= bound };
        let mut kept = Vec::with_capacity(polygon.len() + 2);
        for (index, current) in polygon.iter().enumerate() {
            let previous = &polygon[(index + polygon.len() - 1) % polygon.len()];
            let cross = || previous.toward(current, (bound - along(previous)) / (along(current) - along(previous)));
            match (inside(previous), inside(current)) {
                (true, true) => kept.push(*current),
                (true, false) => kept.push(cross()),
                (false, true) => kept.extend([cross(), *current]),
                (false, false) => {}
            }
        }
        polygon = kept;
    }
    polygon
}

/// A color fading from the builder's to `rgba` between the points `from` and `to`.
#[derive(Clone, Copy, Debug)]
struct Fade {
    from: Point,
    to: Point,
    rgba: u32,
}

/// A turn clockwise by the angle of `sin` and `cos` around `center`.
#[derive(Clone, Copy, Debug)]
struct Turn {
    center: Point,
    sin: f64,
    cos: f64,
}

/// Coordinates are the pixels of the list's space; pixel (x, y) covers [x, x + 1) x [y, y + 1). The list's clip and
/// opacity so far act on every quad, a figure's fade and turn on its own.
pub(super) struct Builder<'a> {
    pub(super) mesh: &'a mut Mesh,
    space: &'a Space<'a>,
    pub(super) rgba: u32,
    fade: Option<Fade>,
    turn: Option<Turn>,
    pub(super) clip: Option<[f64; 4]>,
    pub(super) opacity: f64,
    /// How far the last opacity's motion moves the shapes after it.
    pub(super) shift: [f64; 2],
}

impl<'a> Builder<'a> {
    pub(super) fn new(mesh: &'a mut Mesh, space: &'a Space<'a>) -> Self {
        Self { mesh, space, rgba: 0, fade: None, turn: None, clip: None, opacity: 1.0, shift: [0.0; 2] }
    }

    pub(super) fn shifted(&self, live: Live) -> Live {
        let offset = [live.look.offset[0] + self.shift[0], live.look.offset[1] + self.shift[1]];
        Live { look: Pose { offset, ..live.look }, ..live }
    }

    /// Takes a clip or an opacity shape as the list's state from here on.
    pub(super) fn take_state(&mut self, shape: &DrawShape, live: Live) {
        if shape.kind == shape_kind::OPACITY {
            self.shift = live.look.offset;
        }
        let live = if shape.kind == shape_kind::CLIP { self.shifted(live) } else { live };
        let anchor = match (shape.target, shape.kind) {
            (target::NONE, _) | (_, shape_kind::OPACITY) => None,
            _ => match self.space.anchor(shape) {
                Some(anchor) => Some(anchor),
                None => return,
            },
        };
        if let Some(figure) = Figure::of(shape, &live, anchor.as_ref(), self.space) {
            self.state(&figure);
        }
    }

    /// Takes a clip or an opacity as the list's state from here on; false for a figure that draws.
    fn state(&mut self, figure: &Figure) -> bool {
        match *figure {
            Figure::Clip(area) => self.clip = area.map(|(a, b)| [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]),
            Figure::Opacity(alpha) => self.opacity = alpha,
            _ => return false,
        }
        true
    }

    fn visible(&self, points: &[Point]) -> bool {
        let (mut low_x, mut low_y, mut high_x, mut high_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in points {
            low_x = low_x.min(x);
            low_y = low_y.min(y);
            high_x = high_x.max(x);
            high_y = high_y.max(y);
        }
        let (width, height) = self.space.size();
        high_x >= -1.0 && low_x <= width + 1.0 && high_y >= -1.0 && low_y <= height + 1.0
    }

    /// The color at `at` before the figure turns, its alpha multiplied by the opacity.
    fn color_at(&self, at: Point) -> u32 {
        let rgba = match self.fade {
            Some(Fade { from, to, rgba }) => {
                let axis = (to.0 - from.0, to.1 - from.1);
                let length = axis.0 * axis.0 + axis.1 * axis.1;
                let share = if length > 0.0 { (((at.0 - from.0) * axis.0 + (at.1 - from.1) * axis.1) / length).clamp(0.0, 1.0) } else { 0.0 };
                blend(self.rgba, rgba, share)
            }
            None => self.rgba,
        };
        if self.opacity >= 1.0 {
            return rgba;
        }
        let alpha = (f64::from(rgba >> 24) * self.opacity).round() as u32;
        rgba & 0x00ff_ffff | alpha.min(255) << 24
    }

    fn turned(&self, at: Point) -> Point {
        match self.turn {
            Some(Turn { center, sin, cos }) => {
                let (x, y) = (at.0 - center.0, at.1 - center.1);
                (center.0 + x * cos - y * sin, center.1 + x * sin + y * cos)
            }
            None => at,
        }
    }

    /// Four corners at their atlas points, in drawing order around the shape, turned, faded and cut.
    fn quad(&mut self, ink: Ink, corners: [(Point, (f32, f32)); 4]) {
        let corners = corners.map(|(at, uv)| Corner { at: self.turned(at), uv, rgba: self.color_at(at) });
        if !self.visible(&corners.map(|corner| corner.at)) {
            return;
        }
        let vertex = |corner: &Corner| self.space.vertex(corner.at, corner.uv, corner.rgba);
        let Some(clip) = self.clip else {
            let quad = corners.each_ref().map(vertex);
            self.mesh.push(ink, quad);
            return;
        };
        let polygon = clipped(&corners, clip);
        if polygon.len() < 3 {
            return;
        }
        let last = polygon.len() - 1;
        let quads: Vec<[Vertex; 4]> =
            (1..last).step_by(2).map(|at| [&polygon[0], &polygon[at], &polygon[at + 1], &polygon[(at + 2).min(last)]].map(vertex)).collect();
        for quad in quads {
            self.mesh.push(ink, quad);
        }
    }

    /// Four corners in the atlas's white, in drawing order around the shape.
    fn solid(&mut self, atlas: &Atlas, corners: [Point; 4]) {
        let Some(white) = atlas.white() else {
            return;
        };
        self.quad(Ink::Atlas { page: 0 }, corners.map(|corner| (corner, white)));
    }

    fn fill(&mut self, atlas: &Atlas, a: Point, b: Point) {
        let ((left, right), (top, bottom)) = ((a.0.min(b.0), a.0.max(b.0)), (a.1.min(b.1), a.1.max(b.1)));
        self.solid(atlas, [(left, top), (right, top), (right, bottom), (left, bottom)]);
    }

    /// The outline of the rectangle, `stroke` wide inside it, each pixel once.
    fn frame(&mut self, atlas: &Atlas, a: Point, b: Point, stroke: f64) {
        let ((left, right), (top, bottom)) = ((a.0.min(b.0), a.0.max(b.0)), (a.1.min(b.1), a.1.max(b.1)));
        if right - left <= 2.0 * stroke || bottom - top <= 2.0 * stroke {
            return self.fill(atlas, a, b);
        }
        self.fill(atlas, (left, top), (right, top + stroke));
        self.fill(atlas, (left, bottom - stroke), (right, bottom));
        self.fill(atlas, (left, top + stroke), (left + stroke, bottom - stroke));
        self.fill(atlas, (right - stroke, top + stroke), (right, bottom - stroke));
    }

    /// From `a` to `b`, `stroke` wide with square ends, so a line of whole pixels covers both of its end pixels.
    fn line(&mut self, atlas: &Atlas, a: Point, b: Point, stroke: f64) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        let half = stroke / 2.0;
        let (along, side) = if length > 0.0 {
            ((dx / length * half, dy / length * half), (-dy / length * half, dx / length * half))
        } else {
            ((half, 0.0), (0.0, half))
        };
        let (a, b) = ((a.0 - along.0, a.1 - along.1), (b.0 + along.0, b.1 + along.1));
        self.solid(atlas, [(a.0 + side.0, a.1 + side.1), (b.0 + side.0, b.1 + side.1), (b.0 - side.0, b.1 - side.1), (a.0 - side.0, a.1 - side.1)]);
    }

    /// The ellipse of `radii` around `center` over `arc` (degrees from the top, all of it for `None`): filled from the
    /// center, or a ring `stroke` wide inside it.
    fn ellipse(&mut self, atlas: &Atlas, center: Point, radii: Point, stroke: Option<f64>, arc: Option<(f64, f64)>) {
        let largest = radii.0.max(radii.1);
        if largest <= 0.0 || !self.visible(&[(center.0 - radii.0, center.1 - radii.1), (center.0 + radii.0, center.1 + radii.1)]) {
            return;
        }
        let (start, sweep) = arc.map_or((0.0, std::f64::consts::TAU), |(start, sweep)| (start.to_radians(), sweep.to_radians()));
        // An arc of a segment leaves its chord by less than a quarter pixel.
        let whole = ((std::f64::consts::PI * (2.0 * largest).sqrt()).ceil() as usize).clamp(12, 720);
        // A multiple of four puts a corner at each end of the radii.
        let segments = ((whole as f64 * sweep / std::f64::consts::TAU).ceil() as usize).max(4).next_multiple_of(4);
        let on = |radii: Point, index: usize| {
            let angle = start + sweep * index as f64 / segments as f64;
            (center.0 + radii.0 * angle.sin(), center.1 - radii.1 * angle.cos())
        };
        match stroke.filter(|stroke| *stroke < radii.0.min(radii.1)) {
            Some(stroke) => {
                let inner = (radii.0 - stroke, radii.1 - stroke);
                for index in 0..segments {
                    self.solid(atlas, [on(radii, index), on(radii, index + 1), on(inner, index + 1), on(inner, index)]);
                }
            }
            None => {
                for index in (0..segments).step_by(2) {
                    self.solid(atlas, [center, on(radii, index), on(radii, index + 1), on(radii, index + 2)]);
                }
            }
        }
    }

    pub(super) fn figure(&mut self, atlas: &Atlas, owner: usize, figure: &Figure, style: &Style) {
        let area = figure.area();
        self.rgba = style.rgba;
        self.fade = style.fade.zip(area).map(|(rgba, area)| {
            let ramp = ramp(area.map(|edge| edge as f32), style.angle).map(f64::from);
            Fade { from: (ramp[0], ramp[1]), to: (ramp[2], ramp[3]), rgba }
        });
        self.turn = figure.turn().filter(|turn| *turn != 0.0).zip(area).map(|(turn, area)| {
            let (sin, cos) = turn.to_radians().sin_cos();
            Turn { center: ((area[0] + area[2]) / 2.0, (area[1] + area[3]) / 2.0), sin, cos }
        });
        match *figure {
            Figure::Rect { from, to, stroke: None, .. } => self.fill(atlas, from, to),
            Figure::Rect { from, to, stroke: Some(stroke), .. } => self.frame(atlas, from, to, stroke),
            Figure::Triangle { corners: [a, b, c], stroke: None } => self.solid(atlas, [a, b, c, c]),
            Figure::Triangle { corners, stroke: Some(stroke) } => {
                for (from, to) in [(0, 1), (1, 2), (2, 0)] {
                    self.line(atlas, corners[from], corners[to], stroke);
                }
            }
            Figure::Ellipse { center, radii, stroke, arc, .. } => self.ellipse(atlas, center, radii, stroke, arc),
            Figure::Line { from, to, stroke } => self.line(atlas, from, to, stroke),
            Figure::Image { key, source, from, to, slice, .. } => {
                if let Some(place) = atlas.place(owner, key) {
                    self.sliced(atlas, &place, source, from, to, slice);
                }
            }
            Figure::Clip(_) | Figure::Opacity(_) => {}
        }
        self.fade = None;
        self.turn = None;
    }

    /// The `source` rectangle of the placed image (all of it for `None`) from `a` to `b`, its edges kept `slice` image
    /// pixels wide at the given width in the list's pixels.
    fn sliced(&mut self, atlas: &Atlas, place: &Place, source: Option<[f64; 4]>, a: Point, b: Point, slice: Option<(f64, f64)>) {
        let [left, top, right, bottom] = source.unwrap_or([0.0, 0.0, place.width as f64, place.height as f64]);
        let Some((texels, size)) = slice else {
            return self.sprite(atlas, place, [left, top, right, bottom], a, b);
        };
        let cuts = |from: f64, to: f64, band: f64| {
            let band = band.min((to - from).abs() / 2.0).copysign(to - from);
            [from, from + band, to - band, to]
        };
        let (xs, ys) = (cuts(a.0, b.0, size), cuts(a.1, b.1, size));
        let (us, vs) = (cuts(left, right, texels), cuts(top, bottom, texels));
        for row in 0..3 {
            for column in 0..3 {
                if xs[column] != xs[column + 1] && ys[row] != ys[row + 1] {
                    let source = [us[column], vs[row], us[column + 1], vs[row + 1]];
                    self.sprite(atlas, place, source, (xs[column], ys[row]), (xs[column + 1], ys[row + 1]));
                }
            }
        }
    }

    /// The `source` rectangle of the placed image from `a` to `b`.
    fn sprite(&mut self, atlas: &Atlas, place: &Place, [left, top, right, bottom]: [f64; 4], a: Point, b: Point) {
        let Some((width, height)) = atlas.page_size(place.page) else {
            return;
        };
        let u = |offset: f64| ((place.left as f64 + offset.clamp(0.0, place.width as f64)) / width as f64) as f32;
        let v = |offset: f64| ((place.top as f64 + offset.clamp(0.0, place.height as f64)) / height as f64) as f32;
        let (u0, u1, v0, v1) = (u(left), u(right), v(top), v(bottom));
        self.quad(Ink::Atlas { page: place.page }, [(a, (u0, v0)), ((b.0, a.1), (u1, v0)), (b, (u1, v1)), ((a.0, b.1), (u0, v1))]);
    }

    pub(super) fn shape_text(&mut self, list: &DrawList, shape: &DrawShape, live: &Live, colors: &Colors, glyphs: &mut impl Glyphs) {
        let (Some((origin, _)), Some(text)) = (self.space.origin(shape, live), list.text_of(shape)) else { return };
        let pen = colors.pen(live.look.ink.unwrap_or(shape.color));
        let opacity = self.opacity;
        self.opacity *= live.look.alpha;
        self.text(usize::from(shape.text_size), origin, text, colors, pen, glyphs);
        self.opacity = opacity;
    }

    /// A text shape in a font of its session's as quads of the glyph pages, each glyph at its pixels of the window: its
    /// shadow, its outline, then its glyphs; nothing until all of its glyphs that may show are rasterized.
    pub(super) fn font_text(
        &mut self,
        list: &DrawList,
        shape: &DrawShape,
        live: &Live,
        colors: &Colors,
        letters: &mut LetterPages,
        texts: &mut Texts,
    ) {
        let (Some(spec), Some(text)) = (font::spec(list.owner, shape.font), list.text_of(shape)) else { return };
        let layout = texts.get(&spec, text, colors.pen(shape.color), Flow::of(shape));
        let scale = self.space.to_window();
        let Some((anchor, extra_turn)) = self.space.origin(shape, live) else { return };
        let rotation = shape.rotation + extra_turn as f32;
        let look = Decor::of(shape, colors, [scale.0 as f32, scale.1 as f32]);
        let origin = [(anchor.0 * scale.0) as f32, (anchor.1 * scale.1) as f32];
        let size = self.space.size();
        let window = |x: f64, y: f64| [(x * scale.0) as f32, (y * scale.1) as f32];
        let mut area = [0.0, 0.0, (size.0 * scale.0) as f32, (size.1 * scale.1) as f32];
        if let Some(clip) = self.clip {
            let ([left, top], [right, bottom]) = (window(clip[0], clip[1]), window(clip[2], clip[3]));
            area = [area[0].max(left), area[1].max(top), area[2].min(right), area[3].min(bottom)];
        }
        let Some(quads) = letters.quads(&layout, origin, &look, rotation.to_radians(), area) else { return };
        self.turn = (rotation != 0.0).then(|| {
            let (sin, cos) = f64::from(rotation).to_radians().sin_cos();
            Turn { center: anchor, sin, cos }
        });
        self.fade = None;
        let at = |x: f32, y: f32| (f64::from(x) / scale.0, f64::from(y) / scale.1);
        let opacity = self.opacity;
        self.opacity *= live.look.alpha;
        let first = colors.pen(shape.color);
        let ink = |pen: Pen| match live.look.ink {
            Some(ink) if pen == first => colors.glyph(colors.pen(ink), 1),
            _ => colors.glyph(pen, 1),
        };
        for quad in quads.iter() {
            self.rgba = quad.rgba.unwrap_or_else(|| layout.pens.get(usize::from(quad.pen)).map_or(0, |pen| ink(*pen)));
            let ([left, top, right, bottom], [u0, v0, u1, v1]) = (quad.rect, quad.uv);
            let corners = [(at(left, top), (u0, v0)), (at(right, top), (u1, v0)), (at(right, bottom), (u1, v1)), (at(left, bottom), (u0, v1))];
            self.quad(Ink::Letters { page: quad.page }, corners);
        }
        self.turn = None;
        self.opacity = opacity;
    }

    fn text(&mut self, font: usize, origin: Point, text: &[u8], colors: &Colors, pen: Pen, glyphs: &mut impl Glyphs) {
        if font > 3 {
            return;
        }
        let text = String::from_utf8_lossy(text);
        let unit = self.space.unit();
        let line_height = f64::from(glyphs.line_height(font)) * unit.1;
        let advance = |glyph: &Glyph| f64::from(glyph.advance) * unit.0;
        let tab = tab_width(font, unit.0, glyphs);
        let width = self.space.size().0;
        let mut color = pen;
        let mut previous = color;
        let (mut pen_x, mut pen_y) = origin;
        for character in text.chars() {
            let code = character as u32;
            match code {
                text_code::PREVIOUS => color = previous,
                text_code::TAB => pen_x += tab,
                text_code::NEWLINE => {
                    pen_x = origin.0;
                    pen_y += line_height;
                }
                text_code::INVISIBLE | text_code::INVISIBLE2 => color = Pen::of_code(code),
                text_code::ALIGN_RIGHT => pen_x += width - text_width(&text, font, tab, unit.0, glyphs) - origin.0,
                text_code::ALIGN_CENTER => {
                    pen_x += (width - text_width(&text, font, tab, unit.0, glyphs)) / 2.0 - origin.0;
                }
                code if text_code::is_color(code) => {
                    previous = color;
                    color = Pen::of_code(code);
                }
                0..=31 => {}
                _ => {
                    let Some(glyph) = glyphs.glyph(font, character) else {
                        continue;
                    };
                    self.rgba = colors.glyph(color, 1);
                    self.glyph(font, &glyph, (pen_x, pen_y), glyphs);
                    pen_x += advance(&glyph);
                }
            }
        }
    }

    pub(super) fn glyph(&mut self, font: usize, glyph: &Glyph, pen: Point, glyphs: &mut impl Glyphs) {
        let (atlas, scale, unit) = (glyphs.atlas_size(), f64::from(glyphs.pixel_scale(font)), self.space.unit());
        let (w, h) = (f64::from(glyph.size[0]) / scale * unit.0, f64::from(glyph.size[1]) / scale * unit.1);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let x0 = pen.0 + f64::from(glyph.bearing[0]) * unit.0;
        let y0 = pen.1 + f64::from(glyph.bearing[1]) * unit.1;
        let (x1, y1) = (x0 + w, y0 + h);
        let (u0, v0) = (glyph.atlas[0] / atlas, glyph.atlas[1] / atlas);
        let (u1, v1) = ((glyph.atlas[0] + glyph.size[0]) / atlas, (glyph.atlas[1] + glyph.size[1]) / atlas);
        self.quad(Ink::Glyphs { font, page: glyph.page }, [((x0, y0), (u0, v0)), ((x1, y0), (u1, v0)), ((x1, y1), (u1, v1)), ((x0, y1), (u0, v1))]);
    }
}
