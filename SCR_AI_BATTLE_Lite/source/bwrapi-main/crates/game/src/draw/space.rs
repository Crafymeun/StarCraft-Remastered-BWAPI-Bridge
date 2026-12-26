use std::sync::Arc;

use bwrapi_protocol::draw::{coordinates, target, DrawShape};

use crate::anchor;
use crate::bitmap;

use super::mesh::Vertex;
use super::motion::Live;
use super::DrawList;

/// The game screen in game pixels, the window pixels it is drawn into, where the map and the cursor lie on it, and
/// where the targets shapes are placed on lie.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct View {
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) window: (f64, f64),
    pub(super) place: bitmap::View,
    pub(super) targets: Option<Arc<anchor::Frame>>,
}

pub(super) type Point = (f64, f64);

/// The pixels a list measures in: the game screen's, or the window's for a window-resolution list; `text` the list's
/// text, which names the screens of the controls its shapes are placed on.
pub(super) struct Space<'a> {
    pub(super) view: &'a View,
    pub(super) sharp: bool,
    pub(super) text: &'a [u8],
    pub(super) pixels: u64,
}

impl<'a> Space<'a> {
    pub(super) fn of(view: &'a View, list: &'a DrawList) -> Self {
        Self { view, sharp: list.sharp, text: &list.text, pixels: list.pixels_id }
    }

    /// Where a shape placed on a target starts, in the list's pixels; `None` while it is not drawn.
    pub(super) fn anchor(&self, shape: &DrawShape) -> Option<anchor::Anchor> {
        let found = self.view.targets.as_deref()?.anchor(shape, anchor::screen_name(shape, self.text))?;
        let (x, y) = self.to_window();
        Some(anchor::Anchor { at: [found.at[0] / x, found.at[1] / y], span: [found.span[0] / x, found.span[1] / y], ..found })
    }

    /// The point (`x`, `y`) of a shape: from its target's point, or past its span when `far`, for a shape placed on a
    /// target, else in its coordinates.
    pub(super) fn placed(&self, anchor: Option<&anchor::Anchor>, shape: &DrawShape, x: f64, y: f64, far: bool) -> Point {
        match anchor {
            Some(anchor) => {
                let span = if far { anchor.span } else { [0.0; 2] };
                (anchor.at[0] + span[0] + x, anchor.at[1] + span[1] + y)
            }
            None => self.point(shape, x, y),
        }
    }

    /// The point a text shape starts at, moved as its look says, and the turn its target and its look add; `None`
    /// while it is not drawn.
    pub(super) fn origin(&self, shape: &DrawShape, live: &Live) -> Option<(Point, f64)> {
        let [x, y] = [live.exact[0], live.exact[1]];
        let offset = live.look.offset;
        let (point, turn) = match shape.target {
            target::NONE => (self.point(shape, x, y), 0.0),
            _ => {
                let anchor = self.anchor(shape)?;
                (self.placed(Some(&anchor), shape, x, y, false), anchor.turn)
            }
        };
        Some(((point.0 + offset[0], point.1 + offset[1]), turn + live.look.turn))
    }

    pub(super) fn size(&self) -> Point {
        if self.sharp {
            self.view.window
        } else {
            (self.view.width, self.view.height)
        }
    }

    /// The list's pixels to a game pixel.
    pub(super) fn unit(&self) -> Point {
        let (width, height) = self.size();
        (width / self.view.width, height / self.view.height)
    }

    fn on_map(&self, x: f64, y: f64) -> Point {
        let (place, unit) = (&self.view.place, self.unit());
        let zoom = f64::from(place.zoom);
        ((x - f64::from(place.map.0)) * zoom * unit.0, (y - f64::from(place.map.1)) * zoom * unit.1)
    }

    /// A canvas list places whole pixels as the canvas does, and the rest of a moving shape's place on top.
    pub(super) fn point(&self, shape: &DrawShape, x: f64, y: f64) -> Point {
        if !self.sharp {
            let (whole_x, whole_y) = (x.round(), y.round());
            let (left, top) = self.view.place.place(shape, whole_x as i32, whole_y as i32);
            let scale = if shape.coordinates == coordinates::MAP { f64::from(self.view.place.zoom) } else { 1.0 };
            return (left as f64 + (x - whole_x) * scale, top as f64 + (y - whole_y) * scale);
        }
        let from = match shape.coordinates {
            coordinates::MAP => return self.on_map(x, y),
            coordinates::MOUSE => self.mouse(),
            coordinates::MAP_ANCHOR => self.on_map(f64::from(shape.anchor_x), f64::from(shape.anchor_y)),
            _ => (0.0, 0.0),
        };
        (from.0 + x, from.1 + y)
    }

    fn mouse(&self) -> Point {
        let (mouse, unit) = (self.view.place.mouse, self.unit());
        (f64::from(mouse.0) * unit.0, f64::from(mouse.1) * unit.1)
    }

    pub(super) fn length(&self, shape: &DrawShape, length: f64) -> f64 {
        if shape.target != target::NONE {
            return length;
        }
        match (self.sharp, shape.coordinates) {
            (false, coordinates::MAP) if length.fract() == 0.0 => self.view.place.length(coordinates::MAP, length as i64) as f64,
            (_, coordinates::MAP) => length * f64::from(self.view.place.zoom) * if self.sharp { self.unit().1 } else { 1.0 },
            (_, _) => length,
        }
    }

    pub(super) fn vertex(&self, (x, y): Point, (u, v): (f32, f32), rgba: u32) -> Vertex {
        let (width, height) = self.size();
        Vertex { x: (x / width) as f32, y: (1.0 - y / height) as f32, u, v, rgba }
    }

    /// Window pixels to one of the list's pixels.
    pub(super) fn to_window(&self) -> Point {
        let (width, height) = self.size();
        (self.view.window.0 / width, self.view.window.1 / height)
    }
}
