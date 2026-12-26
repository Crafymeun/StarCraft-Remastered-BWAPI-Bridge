use bwrapi_protocol::draw::{shape_kind, target};

use crate::anchor::Depth;

use super::atlas::Atlas;
use super::builder::Builder;
use super::colors::Colors;

use super::letters::LetterPages;
use super::sheets::SheetPart;

use super::figure::{Figure, Style};
use super::space::{Space, View};
use super::text::{Glyphs, Texts};
use super::{in_font, placed, DrawList};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Vertex {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) u: f32,
    pub(super) v: f32,
    pub(super) rgba: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ink {
    Canvas,
    Layer { sheet: usize },
    Filter,
    Glyphs { font: usize, page: u32 },
    Atlas { page: usize },
    Letters { page: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) ink: Ink,
    pub(super) place: Depth,
    pub(super) first: usize,
    pub(super) quads: usize,
}

/// Most quads one command draws: its u16 indices count from its first vertex.
const MAX_COMMAND_QUADS: usize = (u16::MAX as usize + 1) / 4;

/// Game screen coordinates (0..1, y up). `place` is where the quads pushed now go among the game's commands.
#[derive(Default)]
pub(super) struct Mesh {
    pub(super) quads: Vec<[Vertex; 4]>,
    pub(super) runs: Vec<Run>,
    pub(super) place: Depth,
}

impl Mesh {
    pub(super) fn clear(&mut self) {
        self.quads.clear();
        self.runs.clear();
        self.place = Depth::Console;
    }

    pub(super) fn canvas(&mut self) {
        let corner = |x: f32, y: f32| Vertex { x, y: 1.0 - y, u: x, v: y, rgba: u32::MAX };
        self.push(Ink::Canvas, [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)]);
    }

    /// A part of a composed sheet: its rectangle `from` of the sheet laid on the rectangle `to` of the screen, both in
    /// 0..1 from the top left.
    pub(super) fn layer(&mut self, part: &SheetPart) {
        let ([x0, y0, x1, y1], [u0, v0, u1, v1]) = (part.to, part.from);
        let rgba = 0x00ff_ffff | ((part.alpha.clamp(0.0, 1.0) * 255.0).round() as u32) << 24;
        let corner = |x: f32, y: f32, u: f32, v: f32| Vertex { x, y: 1.0 - y, u, v, rgba };
        self.place = part.place;
        self.push(Ink::Layer { sheet: part.sheet }, [corner(x0, y0, u0, v0), corner(x1, y0, u1, v0), corner(x1, y1, u1, v1), corner(x0, y1, u0, v1)]);
        self.place = Depth::Console;
    }

    pub(super) fn filter(&mut self) {
        let corner = |x: f32, y: f32| Vertex { x, y: 1.0 - y, u: x, v: y, rgba: u32::MAX };
        self.push(Ink::Filter, [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)]);
    }

    /// The text shapes of `list` in the TrueType font: all of them while `all`, else the placed ones; the clips and
    /// opacities act on them as on the other shapes the renderer draws: on every text of a window-resolution list, on
    /// the placed text of a game-resolution list.
    pub(super) fn text(&mut self, list: &DrawList, view: &View, colors: &Colors, glyphs: &mut impl Glyphs, all: bool) {
        let space = Space::of(view, list);
        let mut builder = Builder::new(self, &space);
        for (index, shape) in list.shapes.iter().enumerate() {
            match shape.kind {
                shape_kind::TEXT if shape.font == 0 && (all || placed(shape)) => {
                    let state = (builder.clip, builder.opacity, builder.shift);
                    if !list.sharp && !placed(shape) {
                        (builder.clip, builder.opacity, builder.shift) = (None, 1.0, [0.0; 2]);
                    }
                    builder.mesh.place = Depth::of(shape);
                    builder.shape_text(list, shape, &builder.shifted(list.live(index)), colors, glyphs);
                    builder.mesh.place = Depth::Console;
                    (builder.clip, builder.opacity, builder.shift) = state;
                }
                shape_kind::CLIP | shape_kind::OPACITY => {
                    builder.take_state(shape, list.live(index));
                }
                _ => {}
            }
        }
    }

    /// The shapes of `list` the renderer draws but its text in the game's font, in the list's order, as quads of the
    /// atlas and of the glyph pages: all of a window-resolution list, the sprites and the text in fonts of another.
    pub(super) fn quads(&mut self, list: &DrawList, view: &View, colors: &Colors, atlas: &Atlas, letters: &mut LetterPages, texts: &mut Texts) {
        let space = Space::of(view, list);
        let mut builder = Builder::new(self, &space);
        for (index, shape) in list.shapes.iter().enumerate().filter(|(_, shape)| list.quad(shape)) {
            builder.mesh.place = Depth::of(shape);
            if matches!(shape.kind, shape_kind::CLIP | shape_kind::OPACITY) {
                builder.take_state(shape, list.live(index));
                continue;
            }
            let live = builder.shifted(list.live(index));
            if in_font(shape) {
                builder.font_text(list, shape, &live, colors, letters, texts);
                continue;
            }
            let anchor = match shape.target {
                target::NONE => None,
                _ => match space.anchor(shape) {
                    Some(anchor) => Some(anchor),
                    None => continue,
                },
            };
            let Some(figure) = Figure::of(shape, &live, anchor.as_ref(), &space) else { continue };
            let opacity = builder.opacity;
            builder.opacity *= live.look.alpha;
            builder.figure(atlas, list.owner, &figure, &Style::of(shape, colors));
            builder.opacity = opacity;
        }
        builder.mesh.place = Depth::Console;
    }

    pub(super) fn push(&mut self, ink: Ink, quad: [Vertex; 4]) {
        match self.runs.last_mut() {
            Some(run) if run.ink == ink && run.place == self.place && run.quads < MAX_COMMAND_QUADS => run.quads += 1,
            _ => self.runs.push(Run { ink, place: self.place, first: self.quads.len(), quads: 1 }),
        }
        self.quads.push(quad);
    }
}
