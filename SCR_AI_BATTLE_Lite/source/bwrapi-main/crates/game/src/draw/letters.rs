use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use crate::bitmap::{Canvas, Rect};
use crate::font::{self, GlyphBitmap, GlyphKey, Shelves, TextLayout};

use super::atlas::{union, AtlasPage, Place};
use super::text::Decor;

/// The side of a glyph page of the renderer's textures; a wider or taller glyph takes a page of its own size.
pub(super) const LETTER_PAGE: usize = 1024;
/// The pages glyphs are kept in across screen updates before full pages are emptied.
const LETTER_PAGES_KEPT: usize = 4;

/// Glyph bitmaps as white pixels of alpha for the renderer, in pages packed in rows, each bitmap once for each way a
/// text draws it, and the quads of each text drawn last, kept while the screen updates draw it unchanged. Full pages
/// are emptied once a screen update, which then is drawn again; a screen update that needs more adds pages.
#[derive(Default)]
pub(super) struct LetterPages {
    pub(super) pages: Vec<(AtlasPage, Shelves)>,
    placed: HashMap<(GlyphKey, [u32; 3]), Place>,
    emptied: bool,
    pub(super) again: bool,
    now: HashMap<LetterRun, (Arc<TextLayout>, Arc<[LetterQuad]>)>,
    before: HashMap<LetterRun, (Arc<TextLayout>, Arc<[LetterQuad]>)>,
}

/// A text as the glyph pages draw it: its layout, from where and at what scale, turned how far, inside which pixels of
/// the window, and its outline and shadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct LetterRun {
    layout: usize,
    at: [u32; 4],
    turn: u32,
    area: [u32; 4],
    outline: [u32; 2],
    shadow: Option<[u32; 4]>,
}

/// A glyph quad from page `page`: its pixels of the window before the text turns, its texels, and its color, `None`
/// for its glyph's pen.
#[derive(Clone, Copy, Debug)]
pub(super) struct LetterQuad {
    pub(super) page: usize,
    pub(super) rect: [f32; 4],
    pub(super) uv: [f32; 4],
    pub(super) rgba: Option<u32>,
    pub(super) pen: u16,
}

impl LetterPages {
    /// Starts a screen update: a text the last one did not draw is dropped at the next.
    pub(super) fn turn(&mut self) {
        self.before = std::mem::take(&mut self.now);
        self.emptied = false;
    }

    /// The quads of `layout` drawn from `origin` as `decor` says, turned by `turn` around `origin`, of the glyphs that
    /// may show in `area`; `None` while one of them is not rasterized, which is asked for.
    pub(super) fn quads(
        &mut self,
        layout: &Arc<TextLayout>,
        origin: [f32; 2],
        decor: &Decor,
        turn: f32,
        area: [f32; 4],
    ) -> Option<Arc<[LetterQuad]>> {
        let run = LetterRun {
            layout: Arc::as_ptr(layout) as usize,
            at: [origin[0], origin[1], decor.scale[0], decor.scale[1]].map(f32::to_bits),
            turn: turn.to_bits(),
            area: area.map(f32::to_bits),
            outline: [decor.outline.to_bits(), decor.outline_rgba],
            shadow: decor.shadow.map(|([x, y], sigma, rgba)| [x.to_bits(), y.to_bits(), sigma.to_bits(), rgba]),
        };
        if let Some((_, quads)) = self.now.get(&run) {
            return Some(Arc::clone(quads));
        }
        if let Some(kept) = self.before.remove(&run) {
            let quads = Arc::clone(&kept.1);
            self.now.insert(run, kept);
            return Some(quads);
        }
        let (sin, cos) = turn.sin_cos();
        let emptied = self.emptied;
        let mut quads = Vec::new();
        let mut missing = false;
        for (offset, grown, rgba) in decor.passes() {
            let start = [origin[0] + offset[0], origin[1] + offset[1]];
            for (placed, em, at) in font::glyph_points(layout, start, decor.scale) {
                let raster = font::raster(em, grown);
                let reach = font::glyph_reach(em, &raster, at);
                let reach = if turn == 0.0 { reach } else { font::turned_about(reach, origin, sin, cos) };
                if reach[0] >= area[2] || reach[1] >= area[3] || reach[2] <= area[0] || reach[3] <= area[1] {
                    continue;
                }
                let (key, point) = font::glyph_key(placed, &raster, at);
                let Some(bitmap) = font::ready(key) else {
                    font::want(key);
                    missing = true;
                    continue;
                };
                if missing || bitmap.width == 0 {
                    continue;
                }
                let Some(place) = self.place(key, &raster, &bitmap) else { continue };
                let canvas = &self.pages[place.page].0.canvas;
                let (page_width, page_height) = (canvas.width() as f32, canvas.height() as f32);
                let uv = [
                    place.left as f32 / page_width,
                    place.top as f32 / page_height,
                    (place.left + place.width) as f32 / page_width,
                    (place.top + place.height) as f32 / page_height,
                ];
                quads.push(LetterQuad { page: place.page, rect: font::glyph_rect(&bitmap, &raster, point), uv, rgba, pen: placed.pen });
            }
        }
        if missing {
            return None;
        }
        let quads: Arc<[LetterQuad]> = quads.into();
        if self.emptied == emptied {
            self.now.insert(run, (Arc::clone(layout), Arc::clone(&quads)));
        }
        Some(quads)
    }

    pub(super) fn place(&mut self, key: GlyphKey, raster: &font::Raster, bitmap: &GlyphBitmap) -> Option<Place> {
        let look = raster.grown.map_or([u32::MAX; 2], |grown| [grown.width.to_bits(), grown.sigma.to_bits()]);
        let look = [look[0], look[1], raster.magnify.to_bits()];
        if let Some(place) = self.placed.get(&(key, look)) {
            return Some(*place);
        }
        let (width, height) = (bitmap.width, bitmap.height);
        let free = |pages: &mut Vec<(AtlasPage, Shelves)>| {
            pages.iter_mut().enumerate().find_map(|(page, (_, shelves))| shelves.place(width as u32, height as u32).map(|at| (page, at)))
        };
        let (page, at) = match free(&mut self.pages) {
            Some(found) => found,
            None => {
                if self.pages.len() >= LETTER_PAGES_KEPT && !self.emptied {
                    self.pages.iter_mut().for_each(|(_, shelves)| shelves.clear());
                    self.placed.clear();
                    self.now.clear();
                    self.before.clear();
                    (self.emptied, self.again) = (true, true);
                }
                match free(&mut self.pages) {
                    Some(found) => found,
                    None => {
                        self.add_page(width.max(LETTER_PAGE), height.max(LETTER_PAGE))?;
                        free(&mut self.pages)?
                    }
                }
            }
        };
        let alpha = |at: usize| (font::cover(bitmap, raster, at).clamp(0.0, 1.0) * 255.0).round() as u8;
        let pixels: Vec<u8> = (0..width * height).flat_map(|at| [255, 255, 255, alpha(at)]).collect();
        let place = Place { page, left: at[0] as usize, top: at[1] as usize, width, height };
        let (atlas_page, _) = &mut self.pages[page];
        atlas_page.canvas.copy(place.left, place.top, width, &pixels);
        let rect = Rect { left: place.left as i32, top: place.top as i32, right: (place.left + width) as i32, bottom: (place.top + height) as i32 };
        atlas_page.pending = union(atlas_page.pending, Some(rect));
        self.placed.insert((key, look), place);
        Some(place)
    }

    /// Adds an empty page; `None` when the memory cannot hold it.
    fn add_page(&mut self, width: usize, height: usize) -> Option<()> {
        let mut canvas = Canvas::new(0, 0);
        if !canvas.try_resize(width, height) {
            return None;
        }
        let full = Rect { left: 0, top: 0, right: width as i32, bottom: height as i32 };
        self.pages.push((AtlasPage { canvas, pending: Some(full), nearest: false }, Shelves::new(width as u32, height as u32)));
        Some(())
    }
}
