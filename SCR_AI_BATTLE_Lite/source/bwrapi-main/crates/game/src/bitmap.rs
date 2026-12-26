use crate::draw::{coordinates, shape_kind, Colors, DrawShape, Pen};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    dirty: Option<Rect>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, pixels: vec![0; width * height], dirty: None }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    #[cfg(test)]
    pub fn get(&self, x: usize, y: usize) -> Option<u32> {
        (x < self.width && y < self.height).then(|| self.pixels[y * self.width + x])
    }

    /// Bounding rectangle of everything drawn since the last clear; right and bottom exclusive.
    pub fn dirty(&self) -> Option<Rect> {
        self.dirty
    }

    pub fn clear(&mut self) -> Option<Rect> {
        let dirty = self.dirty.take();
        if let Some(rect) = dirty {
            for y in rect.top as usize..rect.bottom as usize {
                let row = y * self.width;
                self.pixels[row + rect.left as usize..row + rect.right as usize].fill(0);
            }
        }
        dirty
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.pixels.clear();
        self.pixels.resize(width * height, 0);
        self.dirty = None;
    }

    /// As [`Canvas::resize`], but a size the memory cannot hold leaves the canvas empty and gives false.
    pub fn try_resize(&mut self, width: usize, height: usize) -> bool {
        self.pixels.clear();
        self.dirty = None;
        let fits = width.checked_mul(height).is_some_and(|pixels| self.pixels.try_reserve_exact(pixels).is_ok());
        let (width, height) = if fits { (width, height) } else { (0, 0) };
        self.width = width;
        self.height = height;
        self.pixels.resize(width * height, 0);
        fits
    }

    pub fn plot(&mut self, x: i64, y: i64, pixel: u32) {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return;
        }
        self.pixels[y as usize * self.width + x as usize] = pixel;
        self.touch(x, y, x + 1, y + 1);
    }

    /// Copies `bytes`, RGBA rows of `width` pixels that lie on the canvas, to (`left`, `top`) as they are.
    pub fn copy(&mut self, left: usize, top: usize, width: usize, bytes: &[u8]) {
        for (row, line) in bytes.chunks_exact(width * 4).enumerate() {
            let start = (top + row) * self.width + left;
            for (pixel, rgba) in self.pixels[start..start + width].iter_mut().zip(line.chunks_exact(4)) {
                *pixel = u32::from_le_bytes([rgba[0], rgba[1], rgba[2], rgba[3]]);
            }
        }
    }

    fn run(&mut self, y: i64, left: i64, right: i64, pixel: u32) {
        if left >= right {
            return;
        }
        let row = y as usize * self.width;
        self.pixels[row + left as usize..row + right as usize].fill(pixel);
        self.touch(left, y, right, y + 1);
    }

    /// Lays `image` into the rectangle `left`, `top`, `width` by `height` (it may reach past the canvas), each pixel
    /// taking the source pixel that holds its center, by its alpha (see [`put`]). The dirty rectangle grows by the
    /// clipped rectangle when any pixel was written.
    fn image(&mut self, image: &Image, left: i64, top: i64, width: i64, height: i64) {
        if width <= 0 || height <= 0 {
            return;
        }
        let (x0, x1) = (left.max(0), left.saturating_add(width).min(self.width as i64));
        let (y0, y1) = (top.max(0), top.saturating_add(height).min(self.height as i64));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (source_width, source_height) = (image.width as i64, image.height as i64);
        let columns: Vec<usize> = if width == source_width { Vec::new() } else { (x0..x1).map(|x| nearest(x - left, source_width, width)).collect() };
        let mut row = Vec::new();
        let mut decoded = usize::MAX;
        let mut drawn = false;
        for y in y0..y1 {
            let source_y = nearest(y - top, source_height, height);
            let line = &image.bytes[source_y * image.width * 4..][..image.width * 4];
            let start = y as usize * self.width + x0 as usize;
            let target = &mut self.pixels[start..start + (x1 - x0) as usize];
            if columns.is_empty() {
                let source = line[(x0 - left) as usize * 4..].chunks_exact(4);
                for (pixel, bytes) in target.iter_mut().zip(source) {
                    drawn |= put(pixel, u32::from_le_bytes(bytes.try_into().unwrap()));
                }
            } else {
                if decoded != source_y {
                    row.clear();
                    row.extend(line.chunks_exact(4).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap())));
                    decoded = source_y;
                }
                for (pixel, &column) in target.iter_mut().zip(&columns) {
                    drawn |= put(pixel, row[column]);
                }
            }
        }
        if drawn {
            self.touch(x0, y0, x1, y1);
        }
    }

    fn touch(&mut self, left: i64, top: i64, right: i64, bottom: i64) {
        let (left, top, right, bottom) = (left as i32, top as i32, right as i32, bottom as i32);
        self.dirty = Some(match self.dirty {
            Some(d) => Rect { left: d.left.min(left), top: d.top.min(top), right: d.right.max(right), bottom: d.bottom.max(bottom) },
            None => Rect { left, top, right, bottom },
        });
    }
}

struct Image<'a> {
    bytes: &'a [u8],
    width: usize,
    height: usize,
}

impl<'a> Image<'a> {
    fn new(bytes: &'a [u8], width: i32, height: i32) -> Option<Self> {
        let (width, height) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
        (width > 0 && height > 0 && width.checked_mul(height)?.checked_mul(4)? == bytes.len()).then_some(Self { bytes, width, height })
    }
}

/// Source index of the pixel at `offset` of `extent` destination pixels: the source pixel holding its center.
fn nearest(offset: i64, source: i64, extent: i64) -> usize {
    ((2 * i128::from(offset) + 1) * i128::from(source) / (2 * i128::from(extent))) as usize
}

/// Alpha 0 leaves the pixel, 255 replaces it and an alpha between lies over it (straight alpha). Whether the pixel was written.
fn put(pixel: &mut u32, value: u32) -> bool {
    match value >> 24 {
        0 => return false,
        0xff => *pixel = value,
        alpha => *pixel = over(*pixel, value, alpha),
    }
    true
}

fn over(below: u32, above: u32, alpha: u32) -> u32 {
    let kept = (below >> 24) * (255 - alpha) / 255;
    let total = alpha + kept;
    let channel = |shift: u32| (((above >> shift & 0xff) * alpha + (below >> shift & 0xff) * kept + total / 2) / total) << shift;
    channel(0) | channel(8) | channel(16) | total << 24
}

struct Glyph {
    width: u8,
    height: u8,
    x: u8,
    y: u8,
    runs: Box<[u8]>,
}

/// A bitmap font of the original format: a 32-bit tag, low and high character, maximum width and height, an absolute
/// offset per character (0 for none), and per glyph its size, offset and run bytes (pixel gap << 3 | color step).
pub struct Font {
    low: u8,
    max_width: u8,
    max_height: u8,
    glyphs: Vec<Option<Glyph>>,
}

impl Font {
    pub fn parse(bytes: &[u8]) -> Option<Font> {
        if bytes.get(..4)? != b"FONT" {
            return None;
        }
        let (low, high, max_width, max_height) = (*bytes.get(4)?, *bytes.get(5)?, *bytes.get(6)?, *bytes.get(7)?);
        if high < low {
            return None;
        }
        let count = usize::from(high - low) + 1;
        let table = bytes.get(8..8 + count * 4)?;
        let glyphs = table
            .chunks_exact(4)
            .map(|offset| {
                let offset = u32::from_le_bytes([offset[0], offset[1], offset[2], offset[3]]) as usize;
                if offset == 0 {
                    return None;
                }
                let head = bytes.get(offset..offset.checked_add(4)?)?;
                let area = usize::from(head[0]) * usize::from(head[1]);
                let data = &bytes[offset + 4..];
                let (mut used, mut pos) = (0, 0);
                while pos < area && used < data.len() {
                    pos += usize::from(data[used] >> 3) + 1;
                    used += 1;
                }
                Some(Glyph { width: head[0], height: head[1], x: head[2], y: head[3], runs: data[..used].into() })
            })
            .collect();
        Some(Font { low, max_width, max_height, glyphs })
    }

    pub fn max_width(&self) -> i32 {
        i32::from(self.max_width)
    }

    pub fn max_height(&self) -> i32 {
        i32::from(self.max_height)
    }

    fn glyph(&self, character: u8) -> Option<&Glyph> {
        self.glyphs.get(usize::from(character.checked_sub(self.low)?))?.as_ref()
    }

    /// Tab and space have synthetic widths.
    pub fn char_width(&self, character: u8) -> i32 {
        match character {
            b'\t' => self.max_width() * 2,
            b' ' => self.max_width() / 2,
            _ => self.glyph(character).map_or(0, |glyph| i32::from(glyph.width)),
        }
    }
}

/// Where each coordinate system sits on the canvas: the map as the game screen shows it, scaled by `zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub map: (i32, i32),
    pub mouse: (i32, i32),
    pub zoom: f32,
}

impl View {
    /// Where (`x`, `y`) of `shape` lies: in its coordinate system, or that far from where its map anchor shows.
    pub fn place(&self, shape: &DrawShape, x: i32, y: i32) -> (i64, i64) {
        if shape.coordinates == coordinates::MAP_ANCHOR {
            let anchor = self.point(coordinates::MAP, i64::from(shape.anchor_x), i64::from(shape.anchor_y));
            (anchor.0 + i64::from(x), anchor.1 + i64::from(y))
        } else {
            self.point(shape.coordinates, i64::from(x), i64::from(y))
        }
    }

    pub fn point(&self, coordinates: u8, x: i64, y: i64) -> (i64, i64) {
        match coordinates {
            coordinates::MAP => (self.scaled(x - i64::from(self.map.0)), self.scaled(y - i64::from(self.map.1))),
            coordinates::MOUSE => (x + i64::from(self.mouse.0), y + i64::from(self.mouse.1)),
            _ => (x, y),
        }
    }

    pub fn length(&self, coordinates: u8, length: i64) -> i64 {
        if coordinates == coordinates::MAP {
            self.scaled(length)
        } else {
            length
        }
    }

    fn scaled(&self, value: i64) -> i64 {
        if self.zoom == 1.0 {
            value
        } else {
            (value as f64 * f64::from(self.zoom) + 0.5).floor() as i64
        }
    }
}

/// A character above U+00FF, left for another path to draw at this pen position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideGlyph {
    pub font: u8,
    pub character: char,
    pub x: i32,
    pub y: i32,
    pub pen: Pen,
}

/// The official loop still draws the invisible color codes, reading the row past the font color table; the 8 bytes
/// below are what the official 4.4 release holds there.
pub(crate) const INVISIBLE_PIXELS: [u8; 8] = [9, 0, 0, 0, 7, 0, 0, 0];

/// The control codes of the game's text, which both renderers read.
pub(crate) mod text_code {
    pub const PREVIOUS: u32 = 1;
    pub const DEFAULT: usize = 2;
    pub const TAB: u32 = 9;
    pub const NEWLINE: u32 = 10;
    pub const INVISIBLE: u32 = 11;
    pub const ALIGN_RIGHT: u32 = 18;
    pub const ALIGN_CENTER: u32 = 19;
    pub const INVISIBLE2: u32 = 20;
    pub const SPACE: u32 = 32;

    pub fn is_color(code: u32) -> bool {
        matches!(code, 2..=8 | 14..=17 | 21..=31)
    }
}

pub(crate) const COLOR_ROWS: [u8; 32] = [0, 0, 0, 1, 2, 3, 4, 5, 8, 0, 0, 0, 0, 0, 9, 10, 11, 12, 0, 0, 0, 13, 14, 15, 16, 17, 0, 18, 19, 20, 21, 23];

#[derive(Clone, Copy)]
enum Ch {
    Byte(u8),
    Wide(char),
}

#[derive(Clone)]
struct Chars<'a> {
    rest: &'a [u8],
}

impl Iterator for Chars<'_> {
    type Item = Ch;

    fn next(&mut self) -> Option<Ch> {
        let &lead = self.rest.first()?;
        if lead == 0 {
            self.rest = &[];
            return None;
        }
        let len = match lead {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => 1,
        };
        if len > 1 {
            let decoded = self.rest.get(..len).and_then(|s| std::str::from_utf8(s).ok()).and_then(|s| s.chars().next());
            if let Some(character) = decoded {
                self.rest = &self.rest[len..];
                return Some(match u8::try_from(u32::from(character)) {
                    Ok(byte) => Ch::Byte(byte),
                    Err(_) => Ch::Wide(character),
                });
            }
        }
        self.rest = &self.rest[1..];
        Some(Ch::Byte(lead))
    }
}

fn saturate(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Smallest `n` in `lo..=hi` for which `holds` is true, for a predicate that turns true at some `n` and stays true.
fn first_true(lo: i64, hi: i64, holds: impl Fn(i64) -> bool) -> Option<i64> {
    if lo > hi {
        return None;
    }
    if holds(lo) {
        return Some(lo);
    }
    let (mut below, mut step) = (lo, 1);
    loop {
        let probe = below.saturating_add(step).min(hi);
        if holds(probe) {
            let (mut left, mut right) = (below + 1, probe);
            while left < right {
                let middle = left + (right - left) / 2;
                if holds(middle) {
                    right = middle;
                } else {
                    left = middle + 1;
                }
            }
            return Some(left);
        }
        if probe == hi {
            return None;
        }
        below = probe;
        step *= 2;
    }
}

/// The offsets `k >= 0` (inclusive, gaps included) at which `center + k` or `center - k` lies in `0..size`.
fn reach(center: i64, size: i64) -> Option<(i64, i64)> {
    [(-center, size - 1 - center), (center - size + 1, center)]
        .into_iter()
        .map(|(low, high)| (low.max(0), high))
        .filter(|(low, high)| low <= high)
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

fn advance(font: &Font, size: u8, character: Ch, wide_advance: &dyn Fn(usize, char) -> i32) -> i64 {
    match character {
        Ch::Byte(byte) => i64::from(font.char_width(byte)),
        Ch::Wide(character) => i64::from(wide_advance(usize::from(size), character)),
    }
}

/// The width of the widest line and the height of all lines of `bytes` drawn in `font` of `size`, in game pixels: the
/// pen's travel along each line and the lines' count times the font's height. Codes that only color or align move the pen
/// by nothing.
pub fn text_extent(font: &Font, size: u8, bytes: &[u8], wide_advance: &dyn Fn(usize, char) -> i32) -> (i64, i64) {
    let (mut widest, mut pen, mut lines) = (0, 0, 1);
    for character in (Chars { rest: bytes }) {
        match character {
            Ch::Byte(byte) if byte <= b' ' && byte != 12 => match u32::from(byte) {
                text_code::TAB | text_code::SPACE => pen += i64::from(font.char_width(byte)),
                text_code::NEWLINE => {
                    widest = widest.max(pen);
                    pen = 0;
                    lines += 1;
                }
                _ => {}
            },
            character => pen += advance(font, size, character, wide_advance),
        }
    }
    (widest.max(pen), i64::from(font.max_height()) * lines)
}

pub struct Renderer<'a> {
    pub colors: Colors<'a>,
    pub pixels: &'a [u8],
    pub fonts: [Option<&'a Font>; 4],
    pub view: View,
    pub wide_advance: &'a dyn Fn(usize, char) -> i32,
}

impl Renderer<'_> {
    pub fn draw(&self, canvas: &mut Canvas, shapes: &[DrawShape], text: &[u8], wide: &mut Vec<WideGlyph>) {
        if canvas.width == 0 || canvas.height == 0 {
            return;
        }
        for shape in shapes.iter().filter(|shape| !crate::draw::placed(shape)) {
            let at = |x: i32, y: i32| self.view.place(shape, x, y);
            let across = |length: i32| self.view.length(shape.coordinates, i64::from(length));
            let ((x1, y1), (x2, y2)) = (at(shape.x1, shape.y1), at(shape.x2, shape.y2));
            let solid = shape.solid != 0;
            let start = shape.data_offset as usize;
            if shape.kind == shape_kind::TEXT {
                if shape.font != 0 {
                    continue;
                }
                if let Some(bytes) = text.get(start..start.saturating_add(shape.data_len as usize)) {
                    self.text(canvas, (x1, y1), bytes, shape.text_size, self.colors.pen(shape.color), wide);
                }
                continue;
            }
            if shape.kind == shape_kind::IMAGE {
                let bytes = self.pixels.get(start..start.saturating_add(shape.data_len as usize));
                if let Some(image) = bytes.and_then(|bytes| Image::new(bytes, shape.extra1, shape.extra2)) {
                    canvas.image(&image, x1, y1, x2 - x1, y2 - y1);
                }
                continue;
            }
            let mut target = Target { canvas: &mut *canvas, ink: self.colors.shape(shape.color) };
            match shape.kind {
                shape_kind::BOX => target.rectangle(x1, y1, x2, y2, solid),
                shape_kind::TRIANGLE => target.triangle([(x1, y1), (x2, y2), at(shape.extra1, shape.extra2)], at(0, 0), solid),
                shape_kind::CIRCLE => target.circle(x1, y1, across(shape.extra1), solid),
                shape_kind::ELLIPSE => target.ellipse(x1, y1, across(shape.extra1), across(shape.extra2), solid),
                shape_kind::DOT => target.dot(x1, y1),
                shape_kind::LINE => target.straight_or_line(x1, y1, x2, y2),
                _ => {}
            }
        }
    }

    fn advance(&self, font: &Font, size: u8, character: Ch) -> i64 {
        advance(font, size, character, self.wide_advance)
    }

    fn text(&self, canvas: &mut Canvas, (x, y): (i64, i64), bytes: &[u8], size: u8, pen: Pen, wide: &mut Vec<WideGlyph>) {
        let Some(font) = self.fonts.get(usize::from(size)).copied().flatten() else {
            return;
        };
        let (screen_width, screen_height) = (canvas.width as i64, canvas.height as i64);
        let chars = Chars { rest: bytes };
        let text_width: i64 = chars.clone().map(|c| self.advance(font, size, c)).sum();
        let lines = chars.clone().filter(|c| matches!(c, Ch::Byte(b'\n'))).count() as i64;
        let text_height = i64::from(font.max_height()) * (1 + lines);
        if x + text_width < 0 || y + text_height < 0 || x >= screen_width || y >= screen_height {
            return;
        }
        let mut color = pen;
        let mut previous = pen;
        let (mut pen_x, mut pen_y) = (x, y);
        for character in chars {
            let byte = match character {
                Ch::Byte(byte) => byte,
                Ch::Wide(character) => {
                    if color.visible() {
                        wide.push(WideGlyph { font: size, character, x: saturate(pen_x), y: saturate(pen_y), pen: color });
                    }
                    pen_x += self.advance(font, size, Ch::Wide(character));
                    continue;
                }
            };
            if byte <= b' ' && byte != 12 {
                match u32::from(byte) {
                    text_code::PREVIOUS => color = previous,
                    text_code::TAB => pen_x += i64::from(font.char_width(byte)),
                    text_code::NEWLINE => {
                        pen_x = x;
                        pen_y += i64::from(font.max_height());
                    }
                    code @ (text_code::INVISIBLE | text_code::INVISIBLE2) => color = Pen::of_code(code),
                    13 | 26 => {}
                    text_code::ALIGN_RIGHT => pen_x += screen_width - text_width - x,
                    text_code::ALIGN_CENTER => pen_x += (screen_width - text_width) / 2 - x,
                    text_code::SPACE => pen_x += i64::from(font.max_width() / 2),
                    code => {
                        previous = color;
                        color = Pen::of_code(code);
                    }
                }
                continue;
            }
            let Some(glyph) = font.glyph(byte) else {
                continue;
            };
            self.blit_glyph(canvas, glyph, (pen_x, pen_y), color);
            pen_x += i64::from(glyph.width);
        }
    }

    /// A pixel past the right or bottom edge ends the glyph; one before the left or top edge only skips that pixel.
    fn blit_glyph(&self, canvas: &mut Canvas, glyph: &Glyph, (pen_x, pen_y): (i64, i64), pen: Pen) {
        let width = i64::from(glyph.width);
        let area = width * i64::from(glyph.height);
        let (mut index, mut pos) = (0, 0i64);
        while pos < area {
            let Some(&run) = glyph.runs.get(index) else {
                break;
            };
            pos += i64::from(run >> 3);
            let px = pen_x + i64::from(glyph.x) + pos % width;
            if px >= canvas.width as i64 {
                break;
            }
            if px >= 0 {
                let py = pen_y + i64::from(glyph.y) + pos / width;
                if py >= canvas.height as i64 {
                    break;
                }
                if py >= 0 {
                    canvas.plot(px, py, self.colors.glyph(pen, run & 7));
                }
            }
            index += 1;
            pos += 1;
        }
    }
}

struct Target<'c> {
    canvas: &'c mut Canvas,
    ink: u32,
}

impl Target<'_> {
    fn rows(&self, y: i64) -> Option<(i64, i64)> {
        reach(y, self.canvas.height as i64)
    }

    fn columns(&self, x: i64) -> Option<(i64, i64)> {
        reach(x, self.canvas.width as i64)
    }

    fn dot(&mut self, x: i64, y: i64) {
        self.canvas.plot(x, y, self.ink);
    }

    fn boxed(&mut self, x: i64, y: i64, w: i64, h: i64) {
        let first = y.max(0);
        let last = (y + h).min(self.canvas.height as i64);
        for row in first..last {
            self.bitmap_line(x, row, x + w, row);
        }
    }

    fn line(&mut self, x1: i64, y1: i64, x2: i64, y2: i64) {
        self.bitmap_line(x1, y1, x2, y2);
    }

    fn straight_or_line(&mut self, x1: i64, y1: i64, x2: i64, y2: i64) {
        if x1 == x2 && y1 == y2 {
            self.dot(x1, y1);
        } else if x1 == x2 {
            self.boxed(x1, y1.min(y2), 1, (y2 - y1).abs());
        } else if y1 == y2 {
            self.boxed(x1.min(x2), y1, (x2 - x1).abs(), 1);
        } else {
            self.line(x1, y1, x2, y2);
        }
    }

    /// Horizontal runs leave out their last pixel and the screen's last column; vertical runs their last row.
    fn bitmap_line(&mut self, x1: i64, y1: i64, x2: i64, y2: i64) {
        let (width, height) = (self.canvas.width as i64, self.canvas.height as i64);
        if x1.max(x2) < 0 || y1.max(y2) < 0 || x1.min(x2) >= width || y1.min(y2) >= height {
            return;
        }
        if x1 == x2 {
            let top = y1.min(y2).clamp(0, height - 1);
            let bottom = y1.max(y2).clamp(0, height - 1);
            for row in top..bottom {
                self.canvas.plot(x1, row, self.ink);
            }
            return;
        }
        if y1 == y2 {
            let left = x1.min(x2).clamp(0, width - 1);
            let right = x1.max(x2).clamp(0, width - 1);
            self.canvas.run(y1, left, right, self.ink);
            return;
        }
        let (dx, dy) = ((x2 - x1).abs(), (y2 - y1).abs());
        let (sx, sy) = (if x1 < x2 { 1 } else { -1 }, if y1 < y2 { 1 } else { -1 });
        let (long, short) = (i128::from(dx.max(dy)), i128::from(dx.min(dy)));
        // The short axis after `i` long-axis steps: `ceil((2 i short - long) / (2 long))`.
        let moved = |i: i64| {
            let across = -(long - 2 * i128::from(i) * short).div_euclid(2 * long) as i64;
            if dx >= dy {
                (i, across)
            } else {
                (across, i)
            }
        };
        let inside = |i: i64| {
            let (n, m) = moved(i);
            let (x, y) = (x1 + sx * n, y1 + sy * m);
            (if sx > 0 { x >= 0 } else { x < width }) && (if sy > 0 { y >= 0 } else { y < height })
        };
        let Some(start) = first_true(0, dx.max(dy), inside) else {
            return;
        };
        let (n, m) = moved(start);
        let (mut x1, mut y1) = (x1 + sx * n, y1 + sy * m);
        let mut err = (i128::from(dx) - i128::from(dy) - i128::from(n) * i128::from(dy) + i128::from(m) * i128::from(dx)) as i64;
        loop {
            if (sx > 0 && x1 >= width) || (sx < 0 && x1 < 0) || (sy > 0 && y1 >= height) || (sy < 0 && y1 < 0) {
                break;
            }
            self.canvas.plot(x1, y1, self.ink);
            if x1 == x2 && y1 == y2 {
                break;
            }
            let e2 = 2 * err;
            if e2 > -dy {
                err -= dy;
                x1 += sx;
            }
            if e2 < dx {
                err += dx;
                y1 += sy;
            }
        }
    }

    /// The outline is built from the first corner, whichever side the second one lies on.
    fn rectangle(&mut self, x1: i64, y1: i64, x2: i64, y2: i64, solid: bool) {
        let (w, h) = ((x2 - x1).abs(), (y2 - y1).abs());
        if solid {
            self.boxed(x1, y1, w, h);
        } else {
            self.boxed(x1, y1, 1, h);
            self.boxed(x1, y1, w, 1);
            self.boxed(x2 - 1, y1, 1, h);
            self.boxed(x1, y2 - 1, w, 1);
        }
    }

    /// A solid triangle is filled in the coordinates of its shape, `origin` being where their (0, 0) lies on the canvas: the
    /// fixed-point rounding toward zero falls on the same side of 0 as the official fill.
    fn triangle(&mut self, corners: [(i64, i64); 3], origin: (i64, i64), solid: bool) {
        if !solid {
            let [(x1, y1), (x2, y2), (x3, y3)] = corners;
            self.line(x1, y1, x2, y2);
            self.line(x1, y1, x3, y3);
            self.line(x2, y2, x3, y3);
            return;
        }
        let [(mut x1, mut y1), (mut x2, mut y2), (mut x3, mut y3)] = corners.map(|(x, y)| (x - origin.0, y - origin.1));
        if y1 > y2 {
            (x1, y1, x2, y2) = (x2, y2, x1, y1);
        }
        if y1 > y3 {
            (x1, y1, x3, y3) = (x3, y3, x1, y1);
        }
        if y2 > y3 {
            (x2, y2, x3, y3) = (x3, y3, x2, y2);
        }
        let fixed = |v: i64| v * 65536;
        let (mut dx1, mut dx2, mut dx3) = (fixed(x2 - x1), fixed(x3 - x1), fixed(x3 - x2));
        if y2 - y1 > 0 {
            dx1 /= y2 - y1;
        }
        if y3 - y1 > 0 {
            dx2 /= y3 - y1;
        }
        if y3 - y2 > 0 {
            dx3 /= y3 - y2;
        }
        let lx = fixed(x1);
        let rx = lx;
        if dx1 > dx2 {
            let (lx, _) = self.spans(y1, y2, (lx, dx2), (rx, dx1), origin);
            self.spans(y2 + 1, y3, (lx, dx2), (fixed(x2), dx3), origin);
        } else {
            let (_, rx) = self.spans(y1, y2, (lx, dx1), (rx, dx2), origin);
            self.spans(y2, y3, (fixed(x2), dx3), (rx, dx2), origin);
        }
    }

    /// Draws rows `first..=last` of a solid triangle between its left and right edge (position and step per row), visiting
    /// only rows on the canvas; returns the edges' positions after `last`.
    fn spans(&mut self, first: i64, last: i64, (lx, dl): (i64, i64), (rx, dr): (i64, i64), (ox, oy): (i64, i64)) -> (i64, i64) {
        let integer = |v: i64| (v + 32768) / 65536;
        let count = (last - first + 1).max(0);
        let skipped = (-first - oy).clamp(0, count);
        let (mut left, mut right) = (lx + skipped * dl, rx + skipped * dr);
        for row in first + skipped..=last.min(self.canvas.height as i64 - 1 - oy) {
            self.boxed(integer(left) + ox, row + oy, (integer(right) - integer(left)).max(1), 1);
            left += dl;
            right += dr;
        }
        (lx + count * dl, rx + count * dr)
    }

    /// The official midpoint loop in closed form until a few steps before it ends, which run as the loop itself; only
    /// rows and columns on the canvas are drawn, each row once at its widest. The strokes of a circle share one color,
    /// so their order does not matter.
    fn circle(&mut self, x: i64, y: i64, radius: i64, solid: bool) {
        // Far past any canvas; keeps every product below within 64 bits except the midpoint's, which is 128.
        let radius = radius.clamp(-(1 << 40), 1 << 40);
        self.dot(x, y + radius);
        self.dot(x, y - radius);
        if solid {
            self.boxed(x - radius, y, radius * 2, 1);
        } else {
            self.dot(x + radius, y);
            self.dot(x - radius, y);
        }
        if radius < 1 {
            return;
        }
        let r2 = u128::from(radius.unsigned_abs()).pow(2);
        let height = |k: i64| ((4 * (r2 - u128::from(k.unsigned_abs()).pow(2))).isqrt() as i64 + 1) / 2;
        let safe = ((r2 / 2).isqrt() as i64 - 2).max(0);
        if let (Some(rows), true) = (self.rows(y), safe > 0) {
            let lowest = height(safe);
            let widest = |v: i64| ((r2 - u128::from(v.unsigned_abs()).pow(2) + v as u128 - 1).isqrt() as i64).min(safe);
            for k in rows.0.max(1)..=rows.1.min(safe) {
                let across = height(k);
                if solid {
                    self.boxed(x - across, y - k, across * 2 + 1, 1);
                    self.boxed(x - across, y + k, across * 2 + 1, 1);
                } else {
                    for (px, py) in [(across, k), (-across, k), (across, -k), (-across, -k)] {
                        self.dot(x + px, y + py);
                    }
                }
            }
            let columns = self.columns(x);
            for v in rows.0.max(lowest)..=rows.1.min(radius) {
                let last = widest(v);
                if solid {
                    self.boxed(x - last, y - v, last * 2 + 1, 1);
                    self.boxed(x - last, y + v, last * 2 + 1, 1);
                } else if let Some(columns) = columns {
                    let first = if v == radius { 1 } else { widest(v + 1) + 1 };
                    for k in first.max(columns.0)..=last.min(columns.1) {
                        for (px, py) in [(k, v), (-k, v), (k, -v), (-k, -v)] {
                            self.dot(x + px, y + py);
                        }
                    }
                }
            }
        }
        let (mut xi, mut yi) = (safe, height(safe));
        let wide = |value: i64| i128::from(value);
        let mut f = (wide(xi) + 1) * (wide(xi) + 1) + wide(yi) * wide(yi) - wide(yi) - wide(radius) * wide(radius);
        let mut ddf_x = 1 + 2 * wide(xi);
        let mut ddf_y = -2 * wide(yi);
        while xi < yi {
            if f >= 0 {
                yi -= 1;
                ddf_y += 2;
                f += ddf_y;
            }
            xi += 1;
            ddf_x += 2;
            f += ddf_x;
            if solid {
                self.boxed(x - xi, y - yi, xi * 2 + 1, 1);
                self.boxed(x - xi, y + yi, xi * 2 + 1, 1);
                self.boxed(x - yi, y - xi, yi * 2 + 1, 1);
                self.boxed(x - yi, y + xi, yi * 2 + 1, 1);
            } else {
                for (px, py) in [(xi, yi), (yi, xi)] {
                    self.dot(x + px, y + py);
                    self.dot(x - px, y + py);
                    self.dot(x + px, y - py);
                    self.dot(x - px, y - py);
                }
            }
        }
    }

    fn ellipse(&mut self, x: i64, y: i64, xrad: i64, yrad: i64, solid: bool) {
        if xrad == 0 && yrad == 0 {
            self.dot(x, y);
        } else if xrad == 0 {
            self.boxed(x, y - yrad, 1, yrad * 2);
        } else if yrad == 0 {
            self.boxed(x - xrad, y, xrad * 2, 1);
        } else if solid {
            self.ellipse_fill(x, y, xrad, yrad);
        } else {
            self.ellipse_outline(x, y, xrad, yrad);
        }
    }

    /// The official scan line loop leaves each row at a point found by search, so only rows on the canvas are visited.
    /// Rows the loop never reaches (`px` past `xrad`) are not drawn, and a radius that is not positive draws nothing.
    fn ellipse_fill(&mut self, x: i64, y: i64, xrad: i64, yrad: i64) {
        let Some((low, high)) = self.rows(y) else {
            return;
        };
        if xrad < 1 || yrad < 1 {
            return;
        }
        let (a2, b2) = (i128::from(xrad).pow(2), i128::from(yrad).pow(2));
        let crit1 = -(a2 / 4 + i128::from(xrad % 2) + b2);
        let crit2 = -(b2 / 4 + i128::from(yrad % 2) + a2);
        let crit3 = -(b2 / 4 + i128::from(yrad % 2));
        let error = |px: i64, py: i64| {
            let (p, q) = (i128::from(px), i128::from(py));
            b2 * p * p + a2 * q * q - a2 * b2 + b2 * p - a2 * q
        };
        let sideways = |px: i64, py: i64| {
            let t = error(px, py);
            t + b2 * i128::from(px) <= crit1 || t + a2 * i128::from(py) <= crit3
        };
        let down = |px: i64, py: i64| error(px, py) - a2 * i128::from(py) > crit2;
        let mut from = 0;
        for py in (low..=high.min(yrad)).rev() {
            let settled = first_true(from, xrad, |px| !sideways(px, py));
            let turned = if py == yrad { Some(0) } else { first_true(from, xrad, |px| down(px, py + 1)) };
            let (Some(settled), Some(turned)) = (settled, turned) else {
                break;
            };
            from = settled.max(turned);
            self.boxed(x - from, y - py, from * 2 + 1, 1);
            if py != 0 {
                self.boxed(x - from, y + py, from * 2 + 1, 1);
            }
        }
    }

    /// A negative radius leaves out the loop on its own axis.
    fn ellipse_outline(&mut self, x: i64, y: i64, xrad: i64, yrad: i64) {
        if xrad > 0 {
            self.arc(x, y, xrad, yrad.abs(), false);
        }
        if yrad > 0 {
            self.arc(x, y, yrad, xrad.abs(), true);
        }
    }

    fn arc(&mut self, x: i64, y: i64, slow_rad: i64, fast_rad: i64, swapped: bool) {
        let (ss, ff) = (i128::from(slow_rad).pow(2), i128::from(fast_rad).pow(2));
        let Some((low, high)) = (if swapped { self.columns(x) } else { self.rows(y) }) else {
            return;
        };
        let high = high.min(fast_rad + 2);
        if low > high {
            return;
        }
        let pressure = |slow: i64, fast: i64| {
            let (s, f) = (i128::from(slow), i128::from(fast));
            2 * (ff * s * s + ss * f * f - ss * ff) + ff * (1 - 2 * s)
        };
        let mut slow = slow_rad;
        if low > 0 {
            match first_true(0, slow_rad, |s| pressure(s, low) > 0) {
                Some(0) => return,
                Some(s) => slow = s - 1,
                None => {}
            }
        }
        let mut fast = low;
        while fast <= high && ff * i128::from(slow) >= ss * i128::from(fast) {
            for (a, b) in [(slow, fast), (-slow, fast), (-slow, -fast), (slow, -fast)] {
                let (px, py) = if swapped { (b, a) } else { (a, b) };
                self.dot(x + px, y + py);
            }
            fast += 1;
            if pressure(slow, fast) > 0 {
                slow -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::draw::{DrawList, GameColors};
    use crate::random::Xorshift;

    const fn ink_table() -> [[u8; 8]; 24] {
        let mut table = [[0u8; 8]; 24];
        let mut row = 0;
        while row < 24 {
            let mut step = 0;
            while step < 8 {
                table[row][step] = (row * 8 + step) as u8;
                step += 1;
            }
            row += 1;
        }
        table
    }

    static INK: [[u8; 8]; 24] = ink_table();

    const fn identity_palette() -> [u32; 256] {
        let mut palette = [0u32; 256];
        let mut index = 0;
        while index < 256 {
            palette[index] = index as u32;
            index += 1;
        }
        palette
    }

    static PALETTE: [u32; 256] = identity_palette();
    static WIDE: fn(usize, char) -> i32 = |_, _| 7;

    fn glyph_bytes(width: u8, height: u8, x: u8, y: u8, runs: &[u8]) -> Vec<u8> {
        let mut bytes = vec![width, height, x, y];
        bytes.extend_from_slice(runs);
        bytes
    }

    fn font_bytes(low: u8, high: u8, max_width: u8, max_height: u8, glyphs: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let count = usize::from(high - low) + 1;
        let mut bytes = b"FONT".to_vec();
        bytes.extend_from_slice(&[low, high, max_width, max_height]);
        let mut offsets = vec![0u32; count];
        let mut body = Vec::new();
        let first = 8 + count * 4;
        for (character, data) in glyphs {
            offsets[usize::from(character - low)] = (first + body.len()) as u32;
            body.extend_from_slice(data);
        }
        for offset in offsets {
            bytes.extend_from_slice(&offset.to_le_bytes());
        }
        bytes.extend_from_slice(&body);
        bytes
    }

    fn test_font() -> Font {
        let a = glyph_bytes(3, 3, 0, 0, &[9, 10, 10, 3, 3, 3]);
        let b = glyph_bytes(2, 2, 1, 1, &[1, 1, 1, 1]);
        Font::parse(&font_bytes(0x20, 0x7F, 4, 5, &[(b'A', a), (b'B', b)])).unwrap()
    }

    fn renderer<'a>(font: &'a Font, used: &'a Cell<[u64; 4]>) -> Renderer<'a> {
        let mut list = DrawList::new(1);
        list.palette = true;
        Renderer {
            colors: Colors::new(&list, GameColors { palette: &PALETTE, font: &INK }, used),
            pixels: &[],
            fonts: [Some(font), Some(font), None, None],
            view: View { map: (0, 0), mouse: (0, 0), zoom: 1.0 },
            wide_advance: &WIDE,
        }
    }

    fn shape(kind: u8, coordinates: u8, points: [i32; 6], solid: bool) -> DrawShape {
        let [x1, y1, x2, y2, extra1, extra2] = points;
        DrawShape { kind, coordinates, solid: u8::from(solid), x1, y1, x2, y2, extra1, extra2, color: 1, ..DrawShape::default() }
    }

    fn text_shape(coordinates: u8, x: i32, y: i32, size: u8, text: &[u8]) -> DrawShape {
        DrawShape { kind: shape_kind::TEXT, coordinates, x1: x, y1: y, text_size: size, data_len: text.len() as u32, ..DrawShape::default() }
    }

    fn render(width: usize, height: usize, shapes: &[DrawShape]) -> Canvas {
        let font = test_font();
        let mut canvas = Canvas::new(width, height);
        renderer(&font, &Cell::default()).draw(&mut canvas, shapes, &[], &mut Vec::new());
        canvas
    }

    fn render_text(width: usize, height: usize, x: i32, y: i32, text: &[u8]) -> (Canvas, Vec<WideGlyph>) {
        let font = test_font();
        let mut canvas = Canvas::new(width, height);
        let mut wide = Vec::new();
        renderer(&font, &Cell::default()).draw(&mut canvas, &[text_shape(coordinates::SCREEN, x, y, 0, text)], text, &mut wide);
        (canvas, wide)
    }

    fn rows(canvas: &Canvas) -> Vec<String> {
        canvas
            .pixels()
            .chunks(canvas.width())
            .map(|row| {
                row.iter()
                    .map(|&v| match v as u8 {
                        0 => '.',
                        v @ 1..=9 => char::from(b'0' + v),
                        v => char::from(b'a' + v - 10),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn diagonal_and_shallow_line_include_both_endpoints() {
        let canvas = render(
            5,
            5,
            &[
                shape(shape_kind::LINE, coordinates::SCREEN, [0, 0, 3, 3, 0, 0], false),
                shape(shape_kind::LINE, coordinates::SCREEN, [0, 4, 4, 2, 0, 0], false),
            ],
        );
        assert_eq!(rows(&canvas), ["1....", ".1...", "..1.1", "..11.", "11..."].map(String::from));
    }

    #[test]
    fn line_clips_to_the_canvas_and_misses_when_outside() {
        let canvas = render(4, 4, &[shape(shape_kind::LINE, coordinates::SCREEN, [-3, -3, 2, 2, 0, 0], false)]);
        assert_eq!(rows(&canvas), ["1...", ".1..", "..1.", "...."].map(String::from));
        let outside = render(4, 4, &[shape(shape_kind::LINE, coordinates::SCREEN, [-9, 2, -1, 3, 0, 0], false)]);
        assert_eq!(outside.dirty(), None);
        let far = render(4, 4, &[shape(shape_kind::LINE, coordinates::SCREEN, [-100_000, 1, 100_000, 2, 0, 0], false)]);
        assert_eq!(far.get(0, 1), Some(1));
        assert_eq!(far.get(3, 2), Some(1));
    }

    #[test]
    fn straight_lines_leave_out_their_last_pixel() {
        let canvas = render(
            6,
            5,
            &[
                shape(shape_kind::LINE, coordinates::SCREEN, [1, 1, 4, 1, 0, 0], false),
                shape(shape_kind::LINE, coordinates::SCREEN, [0, 2, 0, 5, 0, 0], false),
                shape(shape_kind::LINE, coordinates::SCREEN, [5, 4, 5, 4, 0, 0], false),
            ],
        );
        assert_eq!(rows(&canvas), ["......", ".111..", "1.....", "1.....", "1....1"].map(String::from));
    }

    #[test]
    fn horizontal_run_never_reaches_the_last_column() {
        let canvas = render(4, 2, &[shape(shape_kind::BOX, coordinates::SCREEN, [0, 0, 9, 1, 0, 0], true)]);
        assert_eq!(rows(&canvas), ["111.", "...."].map(String::from));
    }

    #[test]
    fn hollow_and_solid_box() {
        let hollow = render(8, 6, &[shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 5, 4, 0, 0], false)]);
        assert_eq!(rows(&hollow), ["........", ".1111...", ".1..1...", ".1111...", "........", "........"].map(String::from));
        let solid = render(8, 6, &[shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 5, 4, 0, 0], true)]);
        assert_eq!(rows(&solid), ["........", ".1111...", ".1111...", ".1111...", "........", "........"].map(String::from));
    }

    #[test]
    fn box_given_in_reverse_order_extends_from_the_first_corner() {
        let canvas = render(8, 6, &[shape(shape_kind::BOX, coordinates::SCREEN, [5, 4, 1, 1, 0, 0], true)]);
        assert_eq!(rows(&canvas)[4], ".....11.");
        assert_eq!(rows(&canvas)[5], ".....11.");
        assert_eq!(rows(&canvas)[3], "........");
    }

    #[test]
    fn hollow_circle_radius_two() {
        let canvas = render(9, 9, &[shape(shape_kind::CIRCLE, coordinates::SCREEN, [4, 4, 0, 0, 2, 0], false)]);
        assert_eq!(
            rows(&canvas),
            [".........", ".........", "...111...", "..1...1..", "..1...1..", "..1...1..", "...111...", ".........", ".........",].map(String::from)
        );
    }

    #[test]
    fn solid_circle_radius_two_is_one_pixel_short_on_the_right_of_its_middle_row() {
        let canvas = render(9, 9, &[shape(shape_kind::CIRCLE, coordinates::SCREEN, [4, 4, 0, 0, 2, 0], true)]);
        assert_eq!(
            rows(&canvas),
            [".........", ".........", "...111...", "..11111..", "..1111...", "..11111..", "...111...", ".........", ".........",].map(String::from)
        );
    }

    #[test]
    fn hollow_ellipse() {
        let canvas = render(7, 6, &[shape(shape_kind::ELLIPSE, coordinates::SCREEN, [3, 3, 0, 0, 2, 1], false)]);
        assert_eq!(rows(&canvas), [".......", ".......", "..111..", ".1...1.", "..111..", "......."].map(String::from));
    }

    #[test]
    fn solid_ellipse() {
        let canvas = render(7, 6, &[shape(shape_kind::ELLIPSE, coordinates::SCREEN, [3, 3, 0, 0, 2, 1], true)]);
        assert_eq!(rows(&canvas), [".......", ".......", "..111..", ".11111.", "..111..", "......."].map(String::from));
    }

    #[test]
    fn degenerate_ellipses() {
        let canvas = render(
            8,
            8,
            &[
                shape(shape_kind::ELLIPSE, coordinates::SCREEN, [1, 1, 0, 0, 0, 0], true),
                shape(shape_kind::ELLIPSE, coordinates::SCREEN, [4, 3, 0, 0, 0, 2], false),
                shape(shape_kind::ELLIPSE, coordinates::SCREEN, [3, 6, 0, 0, 2, 0], false),
            ],
        );
        assert_eq!(
            rows(&canvas),
            ["........", ".1..1...", "....1...", "....1...", "....1...", "........", ".1111...", "........",].map(String::from)
        );
    }

    #[test]
    fn solid_triangle_starts_with_a_single_pixel_row() {
        let canvas = render(6, 6, &[shape(shape_kind::TRIANGLE, coordinates::SCREEN, [0, 0, 4, 0, 0, 4], true)]);
        assert_eq!(rows(&canvas), ["1.....", "1111..", "111...", "11....", "1.....", "......"].map(String::from));
    }

    #[test]
    fn a_solid_triangle_rounds_its_edges_in_its_own_coordinates() {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.view = View { map: (0, 0), mouse: (6, 0), zoom: 1.0 };
        let mut canvas = Canvas::new(8, 6);
        renderer.draw(&mut canvas, &[shape(shape_kind::TRIANGLE, coordinates::MOUSE, [0, 0, 0, 4, -5, 4], true)], &[], &mut Vec::new());
        assert_eq!(rows(&canvas), ["......1.", "......1.", "....11..", "...111..", "..1111..", "........"].map(String::from));
    }

    #[test]
    fn hollow_triangle_uses_three_lines() {
        let canvas = render(6, 6, &[shape(shape_kind::TRIANGLE, coordinates::SCREEN, [0, 0, 4, 0, 0, 4], false)]);
        assert_eq!(rows(&canvas), ["11111.", "1..1..", "1.1...", "11....", "1.....", "......"].map(String::from));
    }

    #[test]
    fn dot_in_each_coordinate_system() {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.view = View { map: (10, 20), mouse: (5, 5), zoom: 1.0 };
        let mut canvas = Canvas::new(8, 8);
        renderer.draw(
            &mut canvas,
            &[
                shape(shape_kind::DOT, coordinates::SCREEN, [1, 1, 0, 0, 0, 0], false),
                shape(shape_kind::DOT, coordinates::MAP, [12, 23, 0, 0, 0, 0], false),
                shape(shape_kind::DOT, coordinates::MOUSE, [1, 2, 0, 0, 0, 0], false),
                shape(shape_kind::DOT, coordinates::SCREEN, [8, 0, 0, 0, 0, 0], false),
            ],
            &[],
            &mut Vec::new(),
        );
        assert_eq!(canvas.get(1, 1), Some(1));
        assert_eq!(canvas.get(2, 3), Some(1));
        assert_eq!(canvas.get(6, 7), Some(1));
        assert_eq!(canvas.pixels().iter().filter(|&&v| v != 0).count(), 3);
    }

    #[test]
    fn map_and_mouse_move_boxes() {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.view = View { map: (100, 200), mouse: (2, 1), zoom: 1.0 };
        let mut canvas = Canvas::new(8, 4);
        renderer.draw(
            &mut canvas,
            &[
                shape(shape_kind::BOX, coordinates::MAP, [101, 200, 103, 201, 0, 0], true),
                shape(shape_kind::BOX, coordinates::MOUSE, [3, 2, 5, 3, 0, 0], true),
            ],
            &[],
            &mut Vec::new(),
        );
        assert_eq!(rows(&canvas), [".11.....", "........", "........", ".....11."].map(String::from));
    }

    fn render_zoomed(zoom: f32, shapes: &[DrawShape], pixels: &[u8]) -> Canvas {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.pixels = pixels;
        renderer.view = View { map: (100, 200), mouse: (3, 2), zoom };
        let mut canvas = Canvas::new(16, 12);
        renderer.draw(&mut canvas, shapes, &[], &mut Vec::new());
        canvas
    }

    fn on_the_map(shape: &DrawShape, zoom: f32) -> DrawShape {
        let point = |v: i32, origin: i32| (v as f32 / zoom).round() as i32 + origin;
        let length = |v: i32| (v as f32 / zoom).round() as i32;
        let mut mapped = *shape;
        mapped.coordinates = coordinates::MAP;
        (mapped.x1, mapped.y1) = (point(shape.x1, 100), point(shape.y1, 200));
        (mapped.x2, mapped.y2) = (point(shape.x2, 100), point(shape.y2, 200));
        match shape.kind {
            shape_kind::TRIANGLE => (mapped.extra1, mapped.extra2) = (point(shape.extra1, 100), point(shape.extra2, 200)),
            shape_kind::CIRCLE | shape_kind::ELLIPSE => (mapped.extra1, mapped.extra2) = (length(shape.extra1), length(shape.extra2)),
            _ => {}
        }
        mapped
    }

    fn zoom_pixels() -> Vec<u8> {
        pixels_of(&[color(1, 255), color(2, 255), color(3, 255), color(4, 255)])
    }

    fn screen_shapes() -> Vec<DrawShape> {
        let pixels = zoom_pixels();
        vec![
            shape(shape_kind::BOX, coordinates::SCREEN, [2, 2, 8, 6, 0, 0], false),
            shape(shape_kind::BOX, coordinates::SCREEN, [4, 2, 6, 4, 0, 0], true),
            shape(shape_kind::CIRCLE, coordinates::SCREEN, [8, 6, 0, 0, 4, 0], false),
            shape(shape_kind::ELLIPSE, coordinates::SCREEN, [8, 6, 0, 0, 6, 4], true),
            shape(shape_kind::TRIANGLE, coordinates::SCREEN, [2, 2, 6, 2, 4, 8], false),
            shape(shape_kind::LINE, coordinates::SCREEN, [0, 0, 14, 10, 0, 0], false),
            shape(shape_kind::DOT, coordinates::SCREEN, [12, 4, 0, 0, 0, 0], false),
            image_shape(coordinates::SCREEN, [10, 6, 14, 10], [2, 2], &pixels),
        ]
    }

    #[test]
    fn map_shapes_are_placed_and_scaled_as_the_game_screen_shows_the_map() {
        let pixels = zoom_pixels();
        for zoom in [2.0, 0.5, 1.0] {
            let screen = render_zoomed(1.0, &screen_shapes(), &pixels);
            let map: Vec<_> = screen_shapes().iter().map(|shape| on_the_map(shape, zoom)).collect();
            let zoomed = render_zoomed(zoom, &map, &pixels);
            assert_eq!(rows(&zoomed), rows(&screen), "zoom {zoom}");
            assert_ne!(zoomed.dirty(), None);
        }
    }

    #[test]
    fn a_map_box_scales_from_the_screen_position() {
        let at = |zoom| render_zoomed(zoom, &[shape(shape_kind::BOX, coordinates::MAP, [101, 200, 103, 201, 0, 0], true)], &[]);
        let row = |ink: &str| format!("{ink:.<16}");
        assert_eq!(rows(&at(2.0))[..3], [row("..1111"), row("..1111"), row("")]);
        assert_eq!(rows(&at(1.0))[..2], [row(".11"), row("")]);
        assert_eq!(rows(&at(0.5))[..2], [row(".1"), row("")]);
    }

    #[test]
    fn a_map_circle_stays_round_and_an_image_changes_size_with_the_zoom() {
        let circle = |zoom| {
            let circle = shape(shape_kind::CIRCLE, coordinates::MAP, [104, 203, 0, 0, 2, 0], false);
            let canvas = render_zoomed(zoom, &[circle], &[]);
            let ink: Vec<_> = (0..12).flat_map(|y| (0..16).map(move |x| (x, y))).filter(|&(x, y)| canvas.get(x, y) == Some(1)).collect();
            let extent = |axis: fn(&(usize, usize)) -> usize| {
                let values: Vec<_> = ink.iter().map(axis).collect();
                values.iter().max().unwrap() - values.iter().min().unwrap() + 1
            };
            (extent(|p| p.0), extent(|p| p.1))
        };
        assert_eq!((circle(2.0), circle(1.0), circle(0.5)), ((9, 9), (5, 5), (3, 3)));
        let one = pixels_of(&[color(1, 255)]);
        let at = |zoom| render_zoomed(zoom, &[image_shape(coordinates::MAP, [101, 201, 102, 202], [1, 1], &one)], &one);
        let size = |canvas: &Canvas| canvas.pixels().iter().filter(|&&p| p != 0).count();
        assert_eq!((size(&at(1.0)), size(&at(2.0)), size(&at(0.5))), (1, 4, 0));
        assert_eq!(at(2.0).get(2, 2), Some(value(1, 255)));
        assert_eq!(at(2.0).get(3, 3), Some(value(1, 255)));
    }

    #[test]
    fn screen_and_mouse_shapes_ignore_the_zoom() {
        let mouse: Vec<_> = screen_shapes().into_iter().map(|shape| DrawShape { coordinates: coordinates::MOUSE, ..shape }).collect();
        for shapes in [screen_shapes(), mouse] {
            let pixels = zoom_pixels();
            let base = render_zoomed(1.0, &shapes, &pixels);
            for zoom in [2.0, 0.5, 0.25] {
                assert_eq!(rows(&render_zoomed(zoom, &shapes, &pixels)), rows(&base), "zoom {zoom}");
            }
        }
    }

    fn image_shape(coordinates: u8, corners: [i32; 4], size: [i32; 2], pixels: &[u8]) -> DrawShape {
        let [x1, y1, x2, y2] = corners;
        let mut image = shape(shape_kind::IMAGE, coordinates, [x1, y1, x2, y2, size[0], size[1]], false);
        image.data_len = pixels.len() as u32;
        image
    }

    fn render_images(width: usize, height: usize, shapes: &[DrawShape], pixels: &[u8]) -> Canvas {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.pixels = pixels;
        renderer.view = View { map: (10, 20), mouse: (3, 2), zoom: 1.0 };
        let mut canvas = Canvas::new(width, height);
        renderer.draw(&mut canvas, shapes, &[], &mut Vec::new());
        canvas
    }

    fn pixels_of(colors: &[[u8; 4]]) -> Vec<u8> {
        colors.concat()
    }

    fn color(red: u8, alpha: u8) -> [u8; 4] {
        [red, 0, 0, alpha]
    }

    fn value(red: u8, alpha: u8) -> u32 {
        u32::from_le_bytes(color(red, alpha))
    }

    #[test]
    fn an_image_copies_rgba_bytes_row_by_row_and_skips_alpha_zero() {
        let pixels = pixels_of(&[color(1, 255), color(2, 128), color(3, 0), color(4, 1)]);
        let image = image_shape(coordinates::SCREEN, [1, 1, 3, 3], [2, 2], &pixels);
        let boxed = shape(shape_kind::BOX, coordinates::SCREEN, [0, 0, 4, 4, 0, 0], true);
        let canvas = render_images(4, 4, &[boxed, image], &pixels);
        assert_eq!(canvas.get(1, 1), Some(value(1, 255)));
        assert_eq!(canvas.get(2, 1), Some(value(2, 128)));
        assert_eq!(canvas.get(1, 2), Some(1));
        assert_eq!(canvas.get(2, 2), Some(value(4, 1)));
        let canvas = render_images(4, 4, &[image], &pixels);
        assert_eq!(canvas.get(1, 2), Some(0));
        assert_eq!(canvas.dirty(), Some(Rect { left: 1, top: 1, right: 3, bottom: 3 }));
    }

    #[test]
    fn an_image_of_another_size_takes_the_nearest_source_pixel() {
        let pixels = pixels_of(&[color(1, 255), color(2, 255), color(3, 255), color(4, 255)]);
        let up = image_shape(coordinates::SCREEN, [0, 0, 4, 4], [2, 2], &pixels);
        let canvas = render_images(4, 4, &[up], &pixels);
        let row = |canvas: &Canvas, y| (0..4).map(|x| canvas.get(x, y).unwrap() as u8).collect::<Vec<_>>();
        assert_eq!([row(&canvas, 0), row(&canvas, 1)], [[1, 1, 2, 2], [1, 1, 2, 2]]);
        assert_eq!([row(&canvas, 2), row(&canvas, 3)], [[3, 3, 4, 4], [3, 3, 4, 4]]);
        let wide = pixels_of(&[color(1, 255), color(2, 255), color(3, 255), color(4, 255)]);
        let down = image_shape(coordinates::SCREEN, [0, 0, 2, 1], [4, 1], &wide);
        let canvas = render_images(4, 2, &[down], &wide);
        assert_eq!((canvas.get(0, 0), canvas.get(1, 0), canvas.get(2, 0)), (Some(value(2, 255)), Some(value(4, 255)), Some(0)));
        assert_eq!(canvas.get(0, 1), Some(0));
    }

    #[test]
    fn an_image_is_clipped_to_the_canvas_before_it_is_copied() {
        let pixels = pixels_of(&[color(1, 255), color(2, 255), color(3, 255), color(4, 255)]);
        let at = |corners| image_shape(coordinates::SCREEN, corners, [2, 2], &pixels);
        let canvas = render_images(3, 3, &[at([-1, -1, 1, 1])], &pixels);
        assert_eq!(canvas.get(0, 0), Some(value(4, 255)));
        assert_eq!(canvas.dirty(), Some(Rect { left: 0, top: 0, right: 1, bottom: 1 }));
        let canvas = render_images(3, 3, &[at([2, 2, 4, 4])], &pixels);
        assert_eq!(canvas.get(2, 2), Some(value(1, 255)));
        assert_eq!(canvas.dirty(), Some(Rect { left: 2, top: 2, right: 3, bottom: 3 }));
        let canvas = render_images(3, 3, &[at([-100_000, -100_000, 100_000, 100_000])], &pixels);
        assert_eq!((canvas.get(0, 0), canvas.get(2, 2)), (Some(value(4, 255)), Some(value(4, 255))));
        for outside in [[-2, 0, 0, 2], [3, 0, 5, 2], [0, -2, 2, 0], [0, 3, 2, 5], [1, 1, 1, 2], [1, 1, 2, 1], [2, 2, 1, 1]] {
            assert_eq!(render_images(3, 3, &[at(outside)], &pixels).dirty(), None, "{outside:?}");
        }
    }

    #[test]
    fn an_image_follows_its_coordinates_and_needs_matching_pixels() {
        let pixels = pixels_of(&[color(9, 255)]);
        let map = image_shape(coordinates::MAP, [11, 21, 12, 22], [1, 1], &pixels);
        let mouse = image_shape(coordinates::MOUSE, [4, 5, 5, 6], [1, 1], &pixels);
        let canvas = render_images(8, 8, &[map, mouse], &pixels);
        assert_eq!((canvas.get(1, 1), canvas.get(7, 7)), (Some(value(9, 255)), Some(value(9, 255))));
        let mut wrong = map;
        wrong.extra1 = 2;
        assert_eq!(render_images(8, 8, &[wrong], &pixels).dirty(), None);
        wrong = map;
        wrong.data_offset = 4;
        assert_eq!(render_images(8, 8, &[wrong], &pixels).dirty(), None);
        assert_eq!(render_images(8, 8, &[map], &[]).dirty(), None);
        let transparent = pixels_of(&[color(9, 0)]);
        assert_eq!(render_images(8, 8, &[image_shape(coordinates::SCREEN, [0, 0, 8, 8], [1, 1], &transparent)], &transparent).dirty(), None);
    }

    #[test]
    fn a_pixel_put_on_another_keeps_it_replaces_it_or_lies_over_it_by_its_alpha() {
        let mut pixel = value(100, 255);
        assert!(!put(&mut pixel, value(200, 0)));
        assert_eq!(pixel, value(100, 255));
        assert!(put(&mut pixel, value(7, 255)));
        assert_eq!(pixel, value(7, 255));
        let mut pixel = value(100, 255);
        assert!(put(&mut pixel, value(200, 128)));
        assert_eq!(pixel, value(150, 255));
        let mut empty = 0;
        assert!(put(&mut empty, value(200, 128)));
        assert_eq!(empty, value(200, 128));
    }

    #[test]
    fn images_put_on_the_canvas_by_their_alpha_lie_over_what_is_drawn_there() {
        let pixels = pixels_of(&[color(100, 255), color(200, 128), color(50, 0), color(30, 255)]);
        let at = |x: i32, offset: u32| DrawShape { data_offset: offset, ..image_shape(coordinates::SCREEN, [x, 0, x + 1, 1], [1, 1], &[0; 4]) };
        let shapes = [at(0, 0), at(0, 4), at(1, 4), at(2, 0), at(2, 8), at(3, 0), at(3, 12)];
        let canvas = render_images(4, 1, &shapes, &pixels);
        let row: Vec<_> = (0..4).map(|x| canvas.get(x, 0)).collect();
        assert_eq!(row, [Some(value(150, 255)), Some(value(200, 128)), Some(value(100, 255)), Some(value(30, 255))]);
    }

    fn anchored_box(map: (i32, i32), zoom: f32) -> Canvas {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.view = View { map, mouse: (0, 0), zoom };
        let mut anchored = shape(shape_kind::BOX, coordinates::MAP_ANCHOR, [1, 1, 3, 3, 0, 0], true);
        (anchored.anchor_x, anchored.anchor_y) = (104, 203);
        let mut canvas = Canvas::new(16, 12);
        renderer.draw(&mut canvas, &[anchored], &[], &mut Vec::new());
        canvas
    }

    #[test]
    fn a_map_anchor_shape_is_measured_from_where_the_map_point_shows_and_keeps_its_size() {
        let rect = |left, top| Some(Rect { left, top, right: left + 2, bottom: top + 2 });
        assert_eq!(anchored_box((100, 200), 1.0).dirty(), rect(5, 4));
        assert_eq!(anchored_box((102, 201), 1.0).dirty(), rect(3, 3));
        assert_eq!(anchored_box((100, 200), 2.0).dirty(), rect(9, 7));
        assert_eq!(anchored_box((102, 201), 2.0).dirty(), rect(5, 5));
        assert_eq!(anchored_box((100, 200), 0.5).dirty(), rect(3, 3));
    }

    #[test]
    fn painted_pixels_are_tracked() {
        let mut canvas = render(4, 4, &[shape(shape_kind::BOX, coordinates::SCREEN, [1, 1, 3, 3, 0, 0], true)]);
        assert_eq!(canvas.dirty(), Some(Rect { left: 1, top: 1, right: 3, bottom: 3 }));
        assert_eq!(canvas.clear(), Some(Rect { left: 1, top: 1, right: 3, bottom: 3 }));
        assert!(canvas.pixels().iter().all(|&v| v == 0));
        assert_eq!(canvas.dirty(), None);
    }

    #[test]
    fn rgba_lists_keep_shape_colors_and_give_glyphs_their_text_color() {
        let font = test_font();
        let mut list = DrawList::new(1);
        list.text_colors[3] = 0x8040_2010;
        let used = Cell::default();
        let renderer = Renderer {
            colors: Colors::new(&list, GameColors { palette: &PALETTE, font: &INK }, &used),
            pixels: &[],
            fonts: [Some(&font), None, None, None],
            view: View { map: (0, 0), mouse: (0, 0), zoom: 1.0 },
            wide_advance: &WIDE,
        };
        let mut dot = shape(shape_kind::DOT, coordinates::SCREEN, [0, 0, 0, 0, 0, 0], false);
        dot.color = 0x1122_3344;
        let glyph_pixel = |text: &[u8], color: u32| {
            let mut canvas = Canvas::new(8, 3);
            let label = DrawShape { color, ..text_shape(coordinates::SCREEN, 2, 0, 0, text) };
            renderer.draw(&mut canvas, &[dot, label], text, &mut Vec::new());
            assert_eq!(canvas.get(0, 0), Some(0x1122_3344));
            canvas.get(3, 0)
        };
        assert_eq!(glyph_pixel(b"A", 0x8055_6677), Some(0x8055_6677), "the text starts in its shape's color");
        assert_eq!(glyph_pixel(b"A", 0), Some(PALETTE[usize::from(INK[0][1])]), "color 0 starts in the game's default text color");
        assert_eq!(glyph_pixel(b"\x03A", 0x8055_6677), Some(0x8040_2010));
        assert_eq!(glyph_pixel(b"\x06A", 0x8055_6677), Some(PALETTE[usize::from(INK[usize::from(COLOR_ROWS[6])][1])]), "code 6 is 0: the game's");
    }

    #[test]
    fn font_parse_checks_the_header_and_skips_missing_glyphs() {
        assert!(Font::parse(b"FONX\x20\x21\x04\x05").is_none());
        assert!(Font::parse(b"FONT\x20\x30\x04\x05\0\0\0\0").is_none());
        assert!(Font::parse(b"FONT\x30\x20\x04\x05").is_none());
        let font = test_font();
        assert_eq!((font.max_width(), font.max_height()), (4, 5));
        assert_eq!(font.char_width(b'A'), 3);
        assert_eq!(font.char_width(b'B'), 2);
        assert_eq!(font.char_width(b'C'), 0);
        assert_eq!((font.char_width(b' '), font.char_width(b'\t')), (2, 8));
        assert_eq!(font.char_width(0x10), 0);
    }

    #[test]
    fn glyph_runs_decode_to_pixels() {
        let (canvas, _) = render_text(8, 6, 1, 1, b"A");
        assert_eq!(rows(&canvas), ["........", "..1.....", ".2.2....", ".333....", "........", "........"].map(String::from));
    }

    #[test]
    fn glyph_offset_and_advance() {
        let (canvas, _) = render_text(8, 4, 0, 0, b"AB");
        assert_eq!(rows(&canvas), [".1......", "2.2.11..", "333.11..", "........"].map(String::from));
    }

    #[test]
    fn color_codes_restore_and_invisible() {
        let (canvas, _) = render_text(12, 4, 0, 0, b"\x03A\x01A");
        assert_eq!(rows(&canvas)[..3], [".9..1.......", "a.a2.2......", "bbb333......"].map(String::from));
        let (hidden, _) = render_text(12, 4, 0, 0, b"\x0bA\x03A\x14A\x01A");
        assert_eq!(rows(&hidden)[2], "...bbb......");
        assert_eq!(hidden.pixels().iter().filter(|&&v| v != 0).count(), 6);
        assert_eq!(hidden.dirty().map(|rect| rect.left), Some(0));
    }

    #[test]
    fn invisible_codes_draw_the_row_past_the_color_table() {
        let c = glyph_bytes(2, 2, 0, 0, &[0, 4, 0, 4]);
        let font = Font::parse(&font_bytes(0x20, 0x7F, 4, 5, &[(b'C', c)])).unwrap();
        let mut canvas = Canvas::new(6, 3);
        let text = b"\x0bC\x14C";
        let mut wide = Vec::new();
        renderer(&font, &Cell::default()).draw(&mut canvas, &[text_shape(coordinates::SCREEN, 0, 0, 0, text)], text, &mut wide);
        assert_eq!(rows(&canvas)[..2], ["9797..", "9797.."].map(String::from));
    }

    #[test]
    fn space_tab_and_newline_move_the_pen() {
        let (canvas, _) = render_text(12, 8, 0, 0, b" A");
        assert_eq!(canvas.get(3, 0), Some(1));
        let (canvas, _) = render_text(12, 8, 0, 0, b"\tA");
        assert_eq!(canvas.get(9, 0), Some(1));
        let (canvas, _) = render_text(12, 8, 1, 0, b"A\nA");
        assert_eq!(canvas.get(2, 0), Some(1));
        assert_eq!(canvas.get(2, 5), Some(1));
    }

    #[test]
    fn right_and_center_alignment_use_the_screen_width() {
        let (canvas, _) = render_text(10, 4, 0, 0, b"\x12A");
        assert_eq!(rows(&canvas)[0], "........1.");
        let (canvas, _) = render_text(11, 4, 2, 0, b"\x13A");
        assert_eq!(rows(&canvas)[0], ".....1.....");
    }

    #[test]
    fn text_extent_is_the_pen_travel_of_the_widest_line_and_the_height_of_the_lines() {
        let font = test_font();
        let extent = |text: &[u8]| text_extent(&font, 0, text, &WIDE);
        assert_eq!(extent(b""), (0, 5));
        assert_eq!(extent(b"AB"), (5, 5));
        assert_eq!(extent(b"A B"), (7, 5));
        assert_eq!(extent(b"A\tB\nBB\nA"), (13, 15));
        assert_eq!(extent(b"\x03A\x01\x12\x13\x0b\x14B"), (5, 5));
        assert_eq!(extent("A한B".as_bytes()), (12, 5));
        let (aligned, _) = render_text(20, 4, 0, 0, b"\x12A\tB");
        let (placed, _) = render_text(20, 4, 20 - extent(b"A\tB").0 as i32, 0, b"A\tB");
        assert_eq!(rows(&aligned), rows(&placed));
    }

    #[test]
    fn text_is_clipped_per_pixel_at_every_edge() {
        let (canvas, _) = render_text(8, 6, -1, 0, b"A");
        assert_eq!(rows(&canvas)[..3], ["1.......", ".2......", "33......"].map(String::from));
        let (canvas, _) = render_text(8, 6, 6, 0, b"A");
        assert_eq!(rows(&canvas)[..3], [".......1", "......2.", "........"].map(String::from));
        let (canvas, _) = render_text(8, 6, 0, 5, b"A");
        assert_eq!(canvas.get(1, 5), Some(1));
        assert_eq!(canvas.pixels().iter().filter(|&&v| v != 0).count(), 1);
        let (canvas, _) = render_text(8, 6, -10, 0, b"A");
        assert_eq!(canvas.dirty(), None);
        let (canvas, _) = render_text(8, 6, 0, -6, b"A");
        assert_eq!(canvas.dirty(), None);
    }

    #[test]
    fn text_in_map_and_mouse_coordinates() {
        let font = test_font();
        let used = Cell::default();
        let mut renderer = renderer(&font, &used);
        renderer.view = View { map: (50, 60), mouse: (3, 2), zoom: 1.0 };
        let mut canvas = Canvas::new(10, 6);
        let mut mouse_text = text_shape(coordinates::MOUSE, 4, 1, 0, b"B");
        mouse_text.data_offset = 1;
        renderer.draw(&mut canvas, &[text_shape(coordinates::MAP, 51, 61, 0, b"A"), mouse_text], b"AB", &mut Vec::new());
        assert_eq!(canvas.get(2, 1), Some(1));
        assert_eq!(canvas.get(8, 4), Some(1));
    }

    #[test]
    fn text_shapes_slice_the_shared_text_and_need_a_font() {
        let font = test_font();
        let used = Cell::default();
        let renderer = renderer(&font, &used);
        let mut canvas = Canvas::new(8, 4);
        let mut shape = text_shape(coordinates::SCREEN, 0, 0, 0, b"xBA");
        shape.data_offset = 1;
        shape.data_len = 3;
        renderer.draw(&mut canvas, &[shape], b"xB\0A", &mut Vec::new());
        assert_eq!(rows(&canvas), ["........", ".11.....", ".11.....", "........"].map(String::from));
        let mut canvas = Canvas::new(8, 4);
        renderer.draw(&mut canvas, &[text_shape(coordinates::SCREEN, 0, 0, 2, b"A")], b"A", &mut Vec::new());
        renderer.draw(&mut canvas, &[text_shape(coordinates::SCREEN, 0, 0, 0, b"A")], b"", &mut Vec::new());
        assert_eq!(canvas.dirty(), None);
    }

    #[test]
    fn characters_above_latin_one_are_returned_not_drawn() {
        let (canvas, wide) = render_text(16, 4, 0, 0, "A\u{20AC}B\x03\u{AC00}".as_bytes());
        assert_eq!(
            wide,
            [
                WideGlyph { font: 0, character: '\u{20AC}', x: 3, y: 0, pen: Pen::Code(2) },
                WideGlyph { font: 0, character: '\u{AC00}', x: 12, y: 0, pen: Pen::Code(3) },
            ]
        );
        assert_eq!(canvas.get(11, 1), Some(1));
        let (_, hidden) = render_text(16, 4, 0, 0, "\x0b\u{20AC}".as_bytes());
        assert!(hidden.is_empty());
        let (canvas, _) = render_text(16, 4, 0, 0, "\x12\u{20AC}A".as_bytes());
        assert_eq!(canvas.get(14, 0), Some(1));
    }

    #[test]
    fn latin_one_characters_and_invalid_bytes_are_single_bytes() {
        let bytes = |text: &[u8]| -> Vec<u8> {
            Chars { rest: text }
                .map(|c| match c {
                    Ch::Byte(b) => b,
                    Ch::Wide(_) => 0,
                })
                .collect()
        };
        assert_eq!(bytes("A\u{E9}\u{FF}".as_bytes()), [0x41, 0xE9, 0xFF]);
        assert_eq!(bytes(&[0xC3, 0x41, 0xE2, 0x82]), [0xC3, 0x41, 0xE2, 0x82]);
        assert_eq!(bytes(b"ab\0cd"), *b"ab");
    }

    mod walked {
        use super::*;

        pub fn bitmap_line(t: &mut Target<'_>, mut x1: i64, mut y1: i64, x2: i64, y2: i64) {
            let (width, height) = (t.canvas.width as i64, t.canvas.height as i64);
            if x1.max(x2) < 0 || y1.max(y2) < 0 || x1.min(x2) >= width || y1.min(y2) >= height {
                return;
            }
            if x1 == x2 || y1 == y2 {
                t.bitmap_line(x1, y1, x2, y2);
                return;
            }
            let (dx, dy) = ((x2 - x1).abs(), (y2 - y1).abs());
            let (sx, sy) = (if x1 < x2 { 1 } else { -1 }, if y1 < y2 { 1 } else { -1 });
            let mut err = dx - dy;
            loop {
                t.canvas.plot(x1, y1, t.ink);
                if x1 == x2 && y1 == y2 {
                    break;
                }
                let e2 = 2 * err;
                if e2 > -dy {
                    err -= dy;
                    x1 += sx;
                }
                if e2 < dx {
                    err += dx;
                    y1 += sy;
                }
            }
        }

        pub fn triangle_fill(t: &mut Target<'_>, [(mut x1, mut y1), (mut x2, mut y2), (mut x3, mut y3)]: [(i64, i64); 3], (ox, oy): (i64, i64)) {
            if y1 > y2 {
                (x1, y1, x2, y2) = (x2, y2, x1, y1);
            }
            if y1 > y3 {
                (x1, y1, x3, y3) = (x3, y3, x1, y1);
            }
            if y2 > y3 {
                (x2, y2, x3, y3) = (x3, y3, x2, y2);
            }
            let fixed = |v: i64| v * 65536;
            let integer = |v: i64| (v + 32768) / 65536;
            let (mut dx1, mut dx2, mut dx3) = (fixed(x2 - x1), fixed(x3 - x1), fixed(x3 - x2));
            if y2 - y1 > 0 {
                dx1 /= y2 - y1;
            }
            if y3 - y1 > 0 {
                dx2 /= y3 - y1;
            }
            if y3 - y2 > 0 {
                dx3 /= y3 - y2;
            }
            let mut lx = fixed(x1);
            let mut rx = lx;
            let mut ly = y1;
            let span = |t: &mut Target<'_>, lx: i64, rx: i64, ly: i64| t.boxed(integer(lx) + ox, ly + oy, (integer(rx) - integer(lx)).max(1), 1);
            if dx1 > dx2 {
                while ly <= y2 {
                    span(t, lx, rx, ly);
                    ly += 1;
                    lx += dx2;
                    rx += dx1;
                }
                rx = fixed(x2);
                while ly <= y3 {
                    span(t, lx, rx, ly);
                    ly += 1;
                    lx += dx2;
                    rx += dx3;
                }
            } else {
                while ly <= y2 {
                    span(t, lx, rx, ly);
                    ly += 1;
                    lx += dx1;
                    rx += dx2;
                }
                lx = fixed(x2);
                ly = y2;
                while ly <= y3 {
                    span(t, lx, rx, ly);
                    ly += 1;
                    lx += dx3;
                    rx += dx2;
                }
            }
        }

        pub fn circle(t: &mut Target<'_>, x: i64, y: i64, radius: i64, solid: bool) {
            let mut f = 1 - radius;
            let mut ddf_x = 1;
            let mut ddf_y = -2 * radius;
            let (mut xi, mut yi) = (0, radius);
            t.dot(x, y + radius);
            t.dot(x, y - radius);
            if solid {
                t.boxed(x - radius, y, radius * 2, 1);
            } else {
                t.dot(x + radius, y);
                t.dot(x - radius, y);
            }
            while xi < yi {
                if f >= 0 {
                    yi -= 1;
                    ddf_y += 2;
                    f += ddf_y;
                }
                xi += 1;
                ddf_x += 2;
                f += ddf_x;
                if solid {
                    t.boxed(x - xi, y - yi, xi * 2 + 1, 1);
                    t.boxed(x - xi, y + yi, xi * 2 + 1, 1);
                    t.boxed(x - yi, y - xi, yi * 2 + 1, 1);
                    t.boxed(x - yi, y + xi, yi * 2 + 1, 1);
                } else {
                    for (px, py) in [(xi, yi), (yi, xi)] {
                        t.dot(x + px, y + py);
                        t.dot(x - px, y + py);
                        t.dot(x + px, y - py);
                        t.dot(x - px, y - py);
                    }
                }
            }
        }

        pub fn ellipse(t: &mut Target<'_>, x: i64, y: i64, xrad: i64, yrad: i64, solid: bool) {
            if xrad == 0 && yrad == 0 {
                t.dot(x, y);
            } else if xrad == 0 {
                t.boxed(x, y - yrad, 1, yrad * 2);
            } else if yrad == 0 {
                t.boxed(x - xrad, y, xrad * 2, 1);
            } else if solid {
                fill(t, x, y, xrad, yrad);
            } else {
                outline(t, x, y, xrad, yrad);
            }
        }

        fn fill(t: &mut Target<'_>, x: i64, y: i64, xrad: i64, yrad: i64) {
            let (mut px, mut py, mut w) = (0, yrad, 1);
            let a2 = xrad * xrad;
            let b2 = yrad * yrad;
            let crit1 = -(a2 / 4 + xrad % 2 + b2);
            let crit2 = -(b2 / 4 + yrad % 2 + a2);
            let crit3 = -(b2 / 4 + yrad % 2);
            let mut e = -a2 * py;
            let mut dxt = 2 * b2 * px;
            let mut dyt = -2 * a2 * py;
            let (d2xt, d2yt) = (2 * b2, 2 * a2);
            while py >= 0 && px <= xrad {
                if e + b2 * px <= crit1 || e + a2 * py <= crit3 {
                    px += 1;
                    dxt += d2xt;
                    e += dxt;
                    w += 2;
                } else if e - a2 * py > crit2 {
                    t.boxed(x - px, y - py, w, 1);
                    if py != 0 {
                        t.boxed(x - px, y + py, w, 1);
                    }
                    py -= 1;
                    dyt += d2yt;
                    e += dyt;
                } else {
                    t.boxed(x - px, y - py, w, 1);
                    if py != 0 {
                        t.boxed(x - px, y + py, w, 1);
                    }
                    px += 1;
                    dxt += d2xt;
                    e += dxt;
                    py -= 1;
                    dyt += d2yt;
                    e += dyt;
                    w += 2;
                }
            }
        }

        fn outline(t: &mut Target<'_>, x: i64, y: i64, xrad: i64, yrad: i64) {
            let two_a = 2 * xrad * xrad;
            let two_b = 2 * yrad * yrad;
            let quad = |t: &mut Target<'_>, px: i64, py: i64| {
                t.dot(x + px, y + py);
                t.dot(x - px, y + py);
                t.dot(x - px, y - py);
                t.dot(x + px, y - py);
            };
            let (mut px, mut py) = (xrad, 0);
            let mut xchange = yrad * yrad * (1 - 2 * xrad);
            let mut ychange = xrad * xrad;
            let mut error = 0;
            let mut stop_x = two_b * xrad;
            let mut stop_y = 0;
            while stop_x >= stop_y {
                quad(t, px, py);
                py += 1;
                stop_y += two_a;
                error += ychange;
                ychange += two_a;
                if 2 * error + xchange > 0 {
                    px -= 1;
                    stop_x -= two_b;
                    error += xchange;
                    xchange += two_b;
                }
            }
            (px, py) = (0, yrad);
            xchange = yrad * yrad;
            ychange = xrad * xrad * (1 - 2 * yrad);
            error = 0;
            stop_x = 0;
            stop_y = two_a * yrad;
            while stop_x <= stop_y {
                quad(t, px, py);
                px += 1;
                stop_x += two_b;
                error += xchange;
                xchange += two_b;
                if 2 * error + ychange > 0 {
                    py -= 1;
                    stop_y -= two_a;
                    error += ychange;
                    ychange += two_a;
                }
            }
        }
    }

    const CANVAS: (usize, usize) = (37, 23);

    fn stroke(draw: impl FnOnce(&mut Target<'_>)) -> (Vec<u32>, Option<Rect>) {
        let mut canvas = Canvas::new(CANVAS.0, CANVAS.1);
        draw(&mut Target { canvas: &mut canvas, ink: 7 });
        (canvas.pixels().to_vec(), canvas.dirty())
    }

    struct Random(Xorshift);

    impl Random {
        fn new(seed: u64) -> Self {
            Self(Xorshift::new(seed))
        }

        fn below(&mut self, bound: i64) -> i64 {
            (self.0.next() % bound as u64) as i64
        }

        fn between(&mut self, low: i64, high: i64) -> i64 {
            low + self.below(high - low + 1)
        }
    }

    fn same_as_walk(at: &[(i64, i64)], context: &str, shape: impl Fn(&mut Target<'_>, &[(i64, i64)]), walk: impl Fn(&mut Target<'_>, &[(i64, i64)])) {
        assert_eq!(stroke(|t| shape(t, at)), stroke(|t| walk(t, at)), "{context} at {at:?}");
    }

    #[test]
    fn diagonal_lines_match_the_stepped_walk_wherever_they_cross_the_canvas() {
        let mut random = Random::new(0x9E3779B97F4A7C15);
        for round in 0..6000 {
            let reach = [40, 120, 3000][round % 3];
            let mut point = || (random.between(-reach, reach + 37), random.between(-reach, reach + 23));
            let at = [point(), point()];
            assert_eq!(
                stroke(|t| t.line(at[0].0, at[0].1, at[1].0, at[1].1)),
                stroke(|t| walked::bitmap_line(t, at[0].0, at[0].1, at[1].0, at[1].1)),
                "line {at:?}"
            );
        }
    }

    #[test]
    fn solid_triangles_match_the_row_by_row_walk() {
        let mut random = Random::new(0xD1B54A32D192ED03);
        for round in 0..4000 {
            let reach = [40, 150, 4000][round % 3];
            let origin = (random.between(-60, 60), random.between(-60, 60));
            let mut point = || (random.between(-reach, reach + 37), random.between(-reach, reach + 23));
            let at = [point(), point(), point()];
            let shape = at.map(|(x, y)| (x - origin.0, y - origin.1));
            assert_eq!(
                stroke(|t| t.triangle(at, origin, true)),
                stroke(|t| walked::triangle_fill(t, shape, origin)),
                "triangle {at:?} from {origin:?}"
            );
        }
    }

    #[test]
    fn circles_match_the_stepped_loop() {
        let mut random = Random::new(0xA24BAED4963EE407);
        for radius in -2..=70 {
            for solid in [false, true] {
                for _ in 0..40 {
                    let at = [(random.between(-90, 130), random.between(-90, 110))];
                    same_as_walk(
                        &at,
                        &format!("circle r{radius} solid={solid}"),
                        |t, c| t.circle(c[0].0, c[0].1, radius, solid),
                        |t, c| walked::circle(t, c[0].0, c[0].1, radius, solid),
                    );
                }
            }
        }
        for _ in 0..300 {
            let radius = random.between(71, 100_000);
            let angle = random.below(4000) as f64 * std::f64::consts::TAU / 4000.0;
            let at =
                [((radius as f64 * angle.cos()) as i64 + random.between(-10, 47), (radius as f64 * angle.sin()) as i64 + random.between(-10, 33))];
            let solid = random.below(2) == 0;
            same_as_walk(
                &at,
                &format!("circle r{radius} solid={solid}"),
                |t, c| t.circle(c[0].0, c[0].1, radius, solid),
                |t, c| walked::circle(t, c[0].0, c[0].1, radius, solid),
            );
        }
    }

    #[test]
    fn ellipses_match_the_stepped_loops() {
        let mut random = Random::new(0x2545F4914F6CDD1D);
        for xrad in -2..=34 {
            for yrad in -2..=34 {
                for solid in [false, true] {
                    for _ in 0..6 {
                        let at = [(random.between(-50, 90), random.between(-50, 70))];
                        same_as_walk(
                            &at,
                            &format!("ellipse {xrad}x{yrad} solid={solid}"),
                            |t, c| t.ellipse(c[0].0, c[0].1, xrad, yrad, solid),
                            |t, c| walked::ellipse(t, c[0].0, c[0].1, xrad, yrad, solid),
                        );
                    }
                }
            }
        }
        for _ in 0..600 {
            let pick = |random: &mut Random| match random.below(3) {
                0 => random.between(1, 40),
                1 => random.between(1, 3000),
                _ => random.between(1, 40_000),
            };
            let (xrad, yrad) = (pick(&mut random), pick(&mut random));
            let angle = random.below(4000) as f64 * std::f64::consts::TAU / 4000.0;
            let at = [((xrad as f64 * angle.cos()) as i64 + random.between(-10, 47), (yrad as f64 * angle.sin()) as i64 + random.between(-10, 33))];
            let solid = random.below(2) == 0;
            same_as_walk(
                &at,
                &format!("ellipse {xrad}x{yrad} solid={solid}"),
                |t, c| t.ellipse(c[0].0, c[0].1, xrad, yrad, solid),
                |t, c| walked::ellipse(t, c[0].0, c[0].1, xrad, yrad, solid),
            );
        }
    }

    #[test]
    fn shapes_with_huge_extents_finish_at_once() {
        let big = i64::from(i32::MAX);
        let inside = (CANVAS.0 - 1) * CANVAS.1;
        let filled = |draw: &dyn Fn(&mut Target<'_>, i64, i64)| stroke(|t| draw(t, 0, 0)).0.iter().filter(|&&p| p != 0).count();
        assert_eq!(filled(&|t, x, y| t.circle(x + 10, y + 8, big, true)), inside);
        assert_eq!(filled(&|t, x, y| t.ellipse(x + 10, y + 8, big, big, true)), inside);
        assert_eq!(filled(&|t, x, y| t.ellipse(x + 10, y + 8, big, 5, true)), (CANVAS.0 - 1) * 11);
        assert_eq!(filled(&|t, x, y| t.circle(x + 10, y + 8, big, false)), 0);
        assert_eq!(filled(&|t, x, y| t.circle(x + 10, y + big + 15, big, false)), CANVAS.0);
        assert_eq!(filled(&|t, x, y| t.circle(x + 10, y + big + 15, big, true)), (CANVAS.0 - 1) * 8);
        assert_eq!(filled(&|t, x, y| t.circle(x + big + 15, y + 8, big, false)), CANVAS.1);
        assert_eq!(filled(&|t, x, y| t.ellipse(x + 10, y + big + 15, big, big, false)), CANVAS.0);
        assert_eq!(filled(&|t, x, y| t.ellipse(x + big + 15, y + 8, big, big, false)), CANVAS.1);
        assert_eq!(filled(&|t, x, y| t.ellipse(x + 10, y + 8, big, 5, false)), CANVAS.0 * 2);
        assert!(filled(&|t, x, y| t.ellipse(x + 10, y + 8, 5, big, false)) > 0);
        assert!(filled(&|t, x, y| t.ellipse(x + 10, y + 8, 5, big, true)) > 0);
        assert!(filled(&|t, x, y| t.line(x - big, y - big + 7, x + big, y + big)) > 0);
        assert!(filled(&|t, x, y| t.line(x - big * 2, y + 3, x + big * 2, y + 19)) > 0);
        assert!(filled(&|t, x, y| t.triangle([(x - big, y - big), (x + big, y + 4), (x + 3, y + big)], (0, 0), true)) > 0);
        assert!(filled(&|t, x, y| t.triangle([(x, y - big * 2), (x + 36, y + 22), (x + 5, y + big * 2)], (0, 0), true)) > 0);
    }
}
