use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use bwrapi_protocol::draw::{coordinates, shape_kind, target, DrawShape, TEXT_COLORS};

use crate::anchor::{self, Depth};
use crate::bitmap::{Canvas, Font, Rect, Renderer, WideGlyph};
use crate::font;
use crate::gpu::{self, Prim};

use super::builder::Builder;
use super::colors::Colors;

use super::images::Sent;
use super::letters::LetterPages;
use super::mesh::Mesh;
use super::motion::Motion;
use super::sheets::{Item, Overflow, Reference, Sheets, Work};

use super::atlas::{union, Atlas};
use super::figure::{Figure, Style};
use super::space::{Point, Space, View};
use super::text::{text_prim, Glyphs, Texts};
use super::{in_font, next_serial, DrawList, GameColors, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scene {
    pub(super) generation: u64,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) target_height: u32,
    pub(super) map: Option<((i32, i32), u32)>,
    pub(super) mouse: Option<(i32, i32)>,
    pub(super) fonts: bool,
    /// Changes at every update that moves a shape drawn into the canvas.
    pub(super) motion: u64,
}

pub(super) struct Drawn {
    scene: Scene,
    used: [u64; 4],
    palette: Palette,
}

/// The lists drawn into one canvas and the quads that show it, above it the shapes the renderer draws and above those
/// the TrueType glyphs. While `layered` the renderer's shapes become `prims` the game's device composes into sheets,
/// each relative to its item's origin, else quads of the atlas. The prims of a shape are kept while it shows the same
/// relative to what it is placed on; the sheets keep the groups that did not change.
#[derive(Default)]
pub(super) struct Picture {
    pub(super) canvas: Option<Canvas>,
    pub(super) layers: Vec<(Arc<DrawList>, Vec<WideGlyph>)>,
    pub(super) missing: Vec<(usize, char)>,
    pub(super) bitmap_fonts: bool,
    pub(super) mesh: Mesh,
    pub(super) drawn: Option<Drawn>,
    pub(super) pending: Option<Rect>,
    pub(super) atlas: Atlas,
    pub(super) layered: bool,
    pub(super) prims: Vec<Prim>,
    pub(super) items: Vec<Item>,
    pub(super) pieces: HashMap<usize, Vec<Option<Piece>>>,
    pub(super) sheets: Sheets,
    /// What each sheet composes again at this update.
    pub(super) work: Vec<Work>,
    /// The sheets whose game textures hold what they showed at the last update.
    pub(super) known: Vec<bool>,
    /// Every group is composed again: the images they draw changed.
    pub(super) everything: bool,
    /// The sheets could not hold the groups, so the renderer's shapes became quads of the atlas.
    pub(super) overflowed: bool,
    /// The images of other processes, which may change at any time.
    pub(super) shared: Vec<gpu::ImageKey>,
    pub(super) image_changes: Option<u64>,
    /// The generation of the lists the sheets could not take, which the atlas draws.
    pub(super) fallback: Option<u64>,
    pub(super) motion: Motion,
    pub(super) shown_pixels: Vec<(usize, u64)>,
    pub(super) canvas_motion: u64,
    /// What the last composed prims were made from.
    pub(super) inputs: Option<Inputs>,
    pub(super) sent: Sent,
    pub(super) texts: Texts,
    pub(super) letters: LetterPages,
}

/// What the renderer's shapes of a screen update are made from: the lists, each by its serial and whether a shape of
/// it moves, the screen, the palette and the sheets whose textures hold what they showed.
#[derive(PartialEq)]
pub(super) struct Inputs {
    lists: Vec<(u64, bool)>,
    view: View,
    palette: Palette,
    known: Vec<bool>,
    fonts: u64,
}

/// The prims of a shape relative to what it is placed on, what they were made from (the list by its serial, the
/// record, the list's pixels and text colors and a text's bytes), their bounds and a number that changes whenever they
/// do.
pub(super) struct Piece {
    serial: u64,
    check: Check,
    prims: Vec<Prim>,
    bounds: Vec<Option<[f32; 4]>>,
    version: u64,
    record: DrawShape,
    pixels: u64,
    text_colors: [u32; TEXT_COLORS],
    bytes: Vec<u8>,
}

/// What a shape's prims depend on besides its record.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Check {
    reference: Reference,
    window: [u64; 2],
    unit: [u64; 2],
    span: [u64; 2],
    turn: u64,
    opacity: u64,
    zoom: u32,
    font: u64,
    palette: u64,
}

impl Reference {
    /// The reference of `shape`, on `anchor` when it is on a target, and where it lies in its list's pixels.
    fn of(shape: &DrawShape, anchor: Option<&anchor::Anchor>, space: &Space) -> (Self, Point) {
        if let Some(anchor) = anchor {
            let name = match shape.target {
                target::CONTROL => {
                    let mut name = DefaultHasher::new();
                    anchor::screen_name(shape, space.text).to_lowercase().hash(&mut name);
                    name.finish()
                }
                _ => 0,
            };
            let at = [shape.target_x.to_bits(), shape.target_y.to_bits()];
            let reference = Self::Target { kind: shape.target, unit_box: shape.target_box, edge: shape.target_edge, id: shape.target_id, name, at };
            return (reference, (anchor.at[0], anchor.at[1]));
        }
        match shape.coordinates {
            coordinates::MAP | coordinates::MAP_ANCHOR => (Self::Map, space.point(&DrawShape { coordinates: coordinates::MAP, ..*shape }, 0.0, 0.0)),
            coordinates::MOUSE => (Self::Mouse, space.point(shape, 0.0, 0.0)),
            _ => (Self::Screen, (0.0, 0.0)),
        }
    }
}

impl Picture {
    pub(super) fn shows(&self, scene: &Scene, palette: &Palette) -> bool {
        self.drawn.as_ref().is_some_and(|drawn| {
            let unused = |index: usize| drawn.used[index >> 6] >> (index & 63) & 1 == 0;
            drawn.scene == *scene && (0..palette.len()).all(|index| unused(index) || drawn.palette[index] == palette[index])
        })
    }

    pub(super) fn blank(&self) -> bool {
        let inked = self.canvas.as_ref().is_some_and(|canvas| canvas.dirty().is_some());
        let text = |list: &DrawList| list.shapes.iter().any(|shape| shape.kind == shape_kind::TEXT);
        let quads = |list: &DrawList| list.shapes.iter().any(|shape| list.quad(shape));
        self.drawn.is_some()
            && !inked
            && self.missing.is_empty()
            && self.layers.iter().all(|(list, wide)| wide.is_empty() && !quads(list) && (self.bitmap_fonts || !text(list)))
    }

    /// Whether a character laid out without its width has one now, so the lines after it move.
    pub(super) fn arrived(&self, glyphs: &mut impl Glyphs) -> bool {
        self.missing.iter().any(|&(font, character)| glyphs.glyph(font, character).is_some())
    }

    pub(super) fn draw(
        &mut self,
        scene: Scene,
        view: &View,
        game: GameColors,
        fonts: Option<&[Font; 4]>,
        lists: &[Arc<DrawList>],
        glyphs: &mut impl Glyphs,
    ) {
        let canvas = self.canvas.get_or_insert_with(|| Canvas::new(0, 0));
        if (canvas.width(), canvas.height()) != (scene.width, scene.height) {
            canvas.resize(scene.width, scene.height);
            self.pending = Some(Rect { left: 0, top: 0, right: scene.width as i32, bottom: scene.height as i32 });
        }
        let cleared = canvas.clear();
        let used = Cell::new([0; 4]);
        let glyphs = RefCell::new(glyphs);
        self.layers.clear();
        self.bitmap_fonts = fonts.is_some();
        let missing = RefCell::new(std::mem::take(&mut self.missing));
        missing.borrow_mut().clear();
        let wide_advance = |font: usize, character: char| match glyphs.borrow_mut().glyph(font, character) {
            Some(glyph) => glyph.advance.round() as i32,
            None => {
                let mut missing = missing.borrow_mut();
                if !missing.contains(&(font, character)) {
                    missing.push((font, character));
                }
                0
            }
        };
        for list in lists {
            let mut wide = Vec::new();
            if !list.sharp {
                let renderer = Renderer {
                    colors: Colors::new(list, game, &used),
                    pixels: &list.pixels,
                    fonts: fonts.map_or([None; 4], |fonts| fonts.each_ref().map(Some)),
                    view: view.place,
                    wide_advance: &wide_advance,
                };
                renderer.draw(canvas, &list.canvas_shapes(), &list.text, &mut wide);
            }
            self.layers.push((Arc::clone(list), wide));
        }
        let glyphs = glyphs.into_inner();
        self.missing = missing.into_inner();
        self.pending = union(self.pending, union(cleared, canvas.dirty()));
        self.drawn = Some(Drawn { scene, used: used.get(), palette: *game.palette });
        self.compose(view, game, glyphs);
    }

    /// Builds the mesh and the prims anew; once more when the glyph pages were emptied on the way, and as quads of the
    /// atlas when the sheets cannot hold the groups.
    pub(super) fn compose(&mut self, view: &View, game: GameColors, glyphs: &mut impl Glyphs) {
        let inputs = Inputs {
            lists: self.layers.iter().map(|(list, _)| (list.serial, list.live.iter().any(|live| live.moving))).collect(),
            view: view.clone(),
            palette: *game.palette,
            known: self.known.clone(),
            fonts: font::changes(),
        };
        let same = self.layered && !self.everything && self.shared.is_empty() && !self.sheets.pending() && !self.overflowed;
        if same && self.inputs.as_ref() == Some(&inputs) && !inputs.lists.iter().any(|(_, moving)| *moving) {
            for (sheet, work) in self.work.iter_mut().enumerate() {
                if !self.sheets.glassy(sheet) {
                    *work = Work::default();
                }
            }
            return;
        }
        self.inputs = Some(inputs);
        self.texts.turn();
        self.letters.turn();
        self.overflowed = false;
        for _ in 0..3 {
            self.letters.again = false;
            self.compose_once(view, game, glyphs);
            if self.overflowed && self.layered {
                self.layered = false;
                continue;
            }
            if !self.letters.again {
                break;
            }
        }
    }

    fn compose_once(&mut self, view: &View, game: GameColors, glyphs: &mut impl Glyphs) {
        self.mesh.clear();
        self.prims.clear();
        self.items.clear();
        self.work.clear();
        if self.canvas.as_ref().is_some_and(|canvas| canvas.dirty().is_some()) {
            self.mesh.canvas();
        }
        let used = Cell::new([0; 4]);
        if self.layered {
            self.pieces.retain(|owner, _| self.layers.iter().any(|(list, _)| list.owner == *owner));
        }
        for (list, _) in &self.layers {
            let colors = Colors::new(list, game, &used);
            if self.layered {
                let pieces = self.pieces.entry(list.owner).or_default();
                let mut out = Out { prims: &mut self.prims, items: &mut self.items, texts: &mut self.texts, shared: &self.shared };
                out.list(list, view, &colors, game.palette, pieces);
            } else {
                self.mesh.quads(list, view, &colors, &self.atlas, &mut self.letters, &mut self.texts);
            }
        }
        if !self.prims.is_empty() {
            let size = [view.window.0 as u32, view.window.1 as u32];
            match self.sheets.arrange(&self.prims, &self.items, size, &self.known, self.everything) {
                Ok((parts, work)) => {
                    for part in &parts {
                        self.mesh.layer(part);
                    }
                    self.work = work;
                }
                Err(Overflow) => self.overflowed = true,
            }
        }
        for (list, wide) in &self.layers {
            let colors = Colors::new(list, game, &used);
            let space = Space { view, sharp: false, text: &[], pixels: 0 };
            for glyph in wide {
                let font = usize::from(glyph.font);
                let Some(game_glyph) = glyphs.glyph(font, glyph.character) else {
                    continue;
                };
                let pen = (f64::from(glyph.x), f64::from(glyph.y));
                let mut builder = Builder::new(&mut self.mesh, &space);
                builder.rgba = colors.glyph(glyph.pen, 1);
                builder.glyph(font, &game_glyph, pen, glyphs);
            }
            self.mesh.text(list, view, &colors, glyphs, list.sharp || !self.bitmap_fonts);
        }
    }
}

/// Where the prims of a screen update go while they are made, with the layouts of its text and the images of other
/// processes.
struct Out<'a> {
    prims: &'a mut Vec<Prim>,
    items: &'a mut Vec<Item>,
    texts: &'a mut Texts,
    shared: &'a [gpu::ImageKey],
}

impl Out<'_> {
    /// The prims of the shapes of `list` the renderer draws, each relative to what it is placed on, made again only
    /// for a shape that moves or is drawn otherwise than its piece of `pieces` was made.
    fn list(&mut self, list: &DrawList, view: &View, colors: &Colors, palette: &Palette, pieces: &mut Vec<Option<Piece>>) {
        let space = Space::of(view, list);
        let (window, unit) = (space.to_window(), space.unit());
        let palette = match list.palette {
            true => {
                let mut hasher = DefaultHasher::new();
                palette.hash(&mut hasher);
                hasher.finish()
            }
            false => 0,
        };
        pieces.resize_with(list.shapes.len(), || None);
        let (mut opacity, mut fade, mut shift, mut clipped) = (1.0_f64, 1.0_f64, [0.0_f64; 2], false);
        for (index, shape) in list.shapes.iter().enumerate() {
            if !list.quad(shape) {
                continue;
            }
            let mut live = list.live(index);
            if shape.kind == shape_kind::OPACITY {
                (opacity, fade, shift) = (f64::from(shape.color >> 24) / 255.0, live.look.alpha, live.look.offset);
                continue;
            }
            let offset = [live.look.offset[0] + shift[0], live.look.offset[1] + shift[1]];
            let alpha = (live.look.alpha * fade) as f32;
            (live.look.offset, live.look.alpha) = ([0.0; 2], 1.0);
            let anchor = match shape.target {
                target::NONE => None,
                _ => match space.anchor(shape) {
                    Some(anchor) => Some(anchor),
                    None => continue,
                },
            };
            let (reference, origin) = Reference::of(shape, anchor.as_ref(), &space);
            let reference = if live.moving { Reference::Moving(index as u32) } else { reference };
            let base = [(origin.0 * window.0) as f32, (origin.1 * window.1) as f32];
            let origin = [((origin.0 + offset[0]) * window.0) as f32, ((origin.1 + offset[1]) * window.1) as f32];
            let check = Check {
                reference,
                window: [window.0.to_bits(), window.1.to_bits()],
                unit: [unit.0.to_bits(), unit.1.to_bits()],
                span: anchor.map_or([0; 2], |anchor| anchor.span.map(|span| (span * 1024.0).round().to_bits())),
                turn: anchor.map_or(0, |anchor| anchor.turn.to_bits()),
                opacity: opacity.to_bits(),
                zoom: view.place.zoom.to_bits(),
                font: if in_font(shape) { font::spec(list.owner, shape.font).map_or(0, |spec| spec.serial) } else { 0 },
                palette,
            };
            let slot = &mut pieces[index];
            let kept = anchor.is_some_and(|anchor| anchor.kept);
            let bytes = || if shape.kind == shape_kind::TEXT { list.text_of(shape).unwrap_or(&[]) } else { &[] };
            let same = |piece: &Piece| {
                piece.serial == list.serial
                    || (piece.record == *shape
                        && piece.pixels == list.pixels_id
                        && piece.text_colors == list.text_colors
                        && piece.bytes[..] == *bytes())
            };
            let fresh = slot.as_ref().is_some_and(|piece| piece.check == check && same(piece));
            if live.moving || kept || !fresh {
                let mut made = Vec::new();
                if in_font(shape) {
                    made.extend(text_prim(self.texts, list, shape, &live, &space, colors, opacity));
                } else if let Some(figure) = Figure::of(shape, &live, anchor.as_ref(), &space) {
                    let mut style = Style::of(shape, colors);
                    if Depth::of(shape).on_world() {
                        style.backdrop = None;
                    }
                    figure.prims(list.owner, &style, opacity, window, &mut made);
                }
                let made: Vec<Prim> = made.iter().map(|prim| prim.moved([-base[0], -base[1]])).collect();
                let version = match slot {
                    Some(piece) if piece.prims == made => piece.version,
                    _ => next_serial(),
                };
                let bounds = made.iter().map(Prim::bounds).collect();
                let (record, pixels, text_colors, bytes) = (*shape, list.pixels_id, list.text_colors, bytes().to_vec());
                *slot = Some(Piece { serial: list.serial, check, prims: made, bounds, version, record, pixels, text_colors, bytes });
            } else if let Some(piece) = slot.as_mut() {
                piece.serial = list.serial;
            }
            let Some(piece) = slot.as_ref() else { continue };
            let place = (shape.kind != shape_kind::CLIP).then(|| Depth::of(shape));
            if shape.kind == shape_kind::CLIP {
                clipped = matches!(piece.prims.first(), Some(Prim::Clip(Some(_))));
            }
            let glass = piece.prims.iter().any(|prim| matches!(prim, Prim::Backdrop { .. }));
            for (prim, bounds) in piece.prims.iter().zip(&piece.bounds) {
                let live = glass || matches!(prim, Prim::Image { image, .. } if self.shared.contains(image));
                self.prims.push(prim.clone());
                self.items.push(Item {
                    place,
                    reference,
                    origin,
                    alpha,
                    bounds: *bounds,
                    version: piece.version,
                    shape: (list.owner, index as u32),
                    live,
                    glass,
                });
            }
        }
        if clipped {
            self.prims.push(Prim::Clip(None));
            let shape = (list.owner, u32::MAX);
            let item = Item {
                place: None,
                reference: Reference::Screen,
                origin: [0.0; 2],
                alpha: 1.0,
                bounds: None,
                version: 0,
                shape,
                live: false,
                glass: false,
            };
            self.items.push(item);
        }
    }
}
