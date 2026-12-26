use bwrapi_protocol::draw::{shape_kind, DrawShape};

use crate::anchor;
use crate::gpu::{Dash, Paint, Prim};

use super::colors::Colors;
use super::images::ImageKey;
use super::motion::{Live, Pose};
use super::space::{Point, Space};

/// How the renderer draws a shape other than text, in the pixels of its list's space, or what it does to the shapes after
/// it. An outline's `stroke` is its width inside the edge; `None` fills. `turn` is degrees clockwise around the middle,
/// an `arc` the start and the sweep (0 to 360, not 0) in degrees clockwise from the top, a `slice` the band of image
/// pixels each edge keeps and its width in the list's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Figure {
    Rect { from: Point, to: Point, stroke: Option<f64>, radius: f64, feather: f64, turn: f64 },
    Triangle { corners: [Point; 3], stroke: Option<f64> },
    Ellipse { center: Point, radii: Point, stroke: Option<f64>, feather: f64, arc: Option<(f64, f64)> },
    Line { from: Point, to: Point, stroke: f64 },
    Image { key: ImageKey, source: Option<[f64; 4]>, from: Point, to: Point, turn: f64, slice: Option<(f64, f64)> },
    Clip(Option<(Point, Point)>),
    Opacity(f64),
}

/// A figure's color, the color it fades to along `angle` (degrees) and its dashes `on` long every `period`, in the
/// pixels of its list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Style {
    pub(super) rgba: u32,
    pub(super) fade: Option<u32>,
    pub(super) angle: f64,
    dash: Option<(f64, f64)>,
    /// The blur of the screen under a glass shape in the pixels of its list, and how far it is darkened and grayed.
    pub(super) backdrop: Option<(f64, f32, f32)>,
}

impl Style {
    pub(super) fn of(shape: &DrawShape, colors: &Colors) -> Self {
        let rgba = match shape.kind {
            shape_kind::IMAGE => u32::MAX,
            shape_kind::CLIP | shape_kind::OPACITY => 0,
            _ => colors.shape(shape.color),
        };
        let paints = matches!(shape.kind, shape_kind::BOX | shape_kind::TRIANGLE | shape_kind::CIRCLE | shape_kind::ELLIPSE | shape_kind::LINE);
        let fade = (shape.color2 != 0 && paints).then(|| colors.shape(shape.color2));
        let gap = if shape.gap > 0 { shape.gap } else { shape.dash };
        let dash = (shape.dash > 0).then(|| (f64::from(shape.dash), f64::from(shape.dash + gap)));
        let glass = matches!(shape.kind, shape_kind::BOX | shape_kind::CIRCLE | shape_kind::ELLIPSE) && shape.backdrop_blur > 0;
        let backdrop = glass.then(|| {
            let share = |byte: u8| f32::from(byte) / 255.0;
            (f64::from(shape.backdrop_blur), share(shape.backdrop_darken), share(shape.backdrop_desaturate))
        });
        Self { rgba, fade, angle: f64::from(shape.angle), dash, backdrop }
    }
}

impl Figure {
    /// The figure of `shape` drawn with `live`, placed on `anchor` when it is on a target.
    pub(super) fn of(shape: &DrawShape, live: &Live, anchor: Option<&anchor::Anchor>, space: &Space) -> Option<Self> {
        let [x1, y1, x2, y2, extra1, extra2, _, _, radius, feather, stroke] = live.exact;
        let at = |x: f64, y: f64| space.placed(anchor, shape, x, y, false);
        let far = |x: f64, y: f64| space.placed(anchor, shape, x, y, true);
        let centered = |(x, y): Point| (x + 0.5, y + 0.5);
        let span = anchor.map_or([0.0; 2], |anchor| anchor.span);
        let stroke = stroke.max(1.0);
        let outline = (shape.solid == 0).then_some(stroke);
        let feather = feather.max(0.0);
        let turn = f64::from(shape.rotation) + anchor.map_or(0.0, |anchor| anchor.turn) + live.look.turn;
        let slice = (shape.slice > 0).then(|| (f64::from(shape.slice), space.length(shape, f64::from(shape.slice))));
        let image = |key| Self::Image { key, source: source(shape), from: at(x1, y1), to: far(x2, y2), turn, slice };
        let figure = match shape.kind {
            shape_kind::BOX => {
                let radius = space.length(shape, radius.max(0.0));
                Self::Rect { from: at(x1, y1), to: far(x2, y2), stroke: outline, radius, feather, turn }
            }
            shape_kind::TRIANGLE => {
                Self::Triangle { corners: [centered(at(x1, y1)), centered(far(x2, y2)), centered(far(extra1, extra2))], stroke: outline }
            }
            shape_kind::CIRCLE | shape_kind::ELLIPSE => {
                let across = space.length(shape, extra1) + 0.5 + span[0];
                let down = if shape.kind == shape_kind::CIRCLE { across } else { space.length(shape, extra2) + 0.5 + span[1] };
                let arc = arc(shape).map(|(start, sweep)| ((start + live.look.turn).rem_euclid(360.0), sweep));
                Self::Ellipse { center: centered(at(x1, y1)), radii: (across, down), stroke: outline, feather, arc }
            }
            shape_kind::DOT => {
                let (x, y) = at(x1, y1);
                Self::Rect { from: (x, y), to: (x + 1.0, y + 1.0), stroke: None, radius: 0.0, feather: 0.0, turn: 0.0 }
            }
            shape_kind::LINE => Self::Line { from: centered(at(x1, y1)), to: centered(far(x2, y2)), stroke },
            shape_kind::IMAGE => image(ImageKey::inline(shape, if live.pixels != 0 { live.pixels } else { space.pixels })),
            shape_kind::SPRITE => image(ImageKey::Set(shape.image)),
            shape_kind::CLIP => Self::Clip((x1 != x2 && y1 != y2).then(|| (at(x1, y1), far(x2, y2)))),
            shape_kind::OPACITY => Self::Opacity(f64::from(shape.color >> 24) / 255.0 * live.look.alpha),
            _ => return None,
        };
        let figure = figure.looked(&live.look);
        Some(match (anchor.is_some_and(|anchor| anchor.kept), figure.area()) {
            (true, Some(area)) => {
                let (width, height) = space.size();
                let inward = |low: f64, high: f64, size: f64| {
                    if low < 0.0 {
                        -low
                    } else if high > size {
                        (size - high).max(-low)
                    } else {
                        0.0
                    }
                };
                figure.shifted((inward(area[0], area[2], width), inward(area[1], area[3], height)))
            }
            _ => figure,
        })
    }

    /// The figure sized by the look's scale around its middle and moved by its offset. A clip moves with the shapes it
    /// cuts; an opacity moves nothing.
    fn looked(self, look: &Pose) -> Self {
        let figure = match (look.scale != 1.0, self.area()) {
            (true, Some(area)) => {
                let middle = ((area[0] + area[2]) / 2.0, (area[1] + area[3]) / 2.0);
                let at = |(x, y): Point| (middle.0 + (x - middle.0) * look.scale, middle.1 + (y - middle.1) * look.scale);
                match self {
                    Self::Rect { from, to, stroke, radius, feather, turn } => {
                        Self::Rect { from: at(from), to: at(to), stroke, radius: radius * look.scale, feather, turn }
                    }
                    Self::Triangle { corners, stroke } => Self::Triangle { corners: corners.map(at), stroke },
                    Self::Ellipse { center, radii, stroke, feather, arc } => {
                        Self::Ellipse { center, radii: (radii.0 * look.scale, radii.1 * look.scale), stroke, feather, arc }
                    }
                    Self::Line { from, to, stroke } => Self::Line { from: at(from), to: at(to), stroke },
                    Self::Image { key, source, from, to, turn, slice } => Self::Image { key, source, from: at(from), to: at(to), turn, slice },
                    other => other,
                }
            }
            _ => self,
        };
        let [x, y] = look.offset;
        if x == 0.0 && y == 0.0 {
            figure
        } else {
            figure.shifted((x, y))
        }
    }

    /// The figure moved by `by` pixels of its list.
    fn shifted(self, by: Point) -> Self {
        let at = |(x, y): Point| (x + by.0, y + by.1);
        match self {
            Self::Rect { from, to, stroke, radius, feather, turn } => Self::Rect { from: at(from), to: at(to), stroke, radius, feather, turn },
            Self::Triangle { corners, stroke } => Self::Triangle { corners: corners.map(at), stroke },
            Self::Ellipse { center, radii, stroke, feather, arc } => Self::Ellipse { center: at(center), radii, stroke, feather, arc },
            Self::Line { from, to, stroke } => Self::Line { from: at(from), to: at(to), stroke },
            Self::Image { key, source, from, to, turn, slice } => Self::Image { key, source, from: at(from), to: at(to), turn, slice },
            Self::Clip(area) => Self::Clip(area.map(|(a, b)| (at(a), at(b)))),
            Self::Opacity(alpha) => Self::Opacity(alpha),
        }
    }

    /// Prims in window pixels of a figure `scale` window pixels to a pixel of its list, its alpha multiplied by `opacity`.
    pub(super) fn prims(&self, owner: usize, style: &Style, opacity: f64, scale: Point, prims: &mut Vec<Prim>) {
        let unit = |rgba: u32| {
            let [red, green, blue, alpha] = rgba.to_le_bytes().map(|channel| f32::from(channel) / 255.0);
            [red, green, blue, alpha * opacity as f32]
        };
        let color = unit(style.rgba);
        let point = |(x, y): Point| [(x * scale.0) as f32, (y * scale.1) as f32];
        let rect = |a: Point, b: Point| {
            let (a, b) = (point(a), point(b));
            [a[0], a[1], b[0], b[1]]
        };
        let length = |length: f64| (length * scale.1) as f32;
        let paint = |bounds: [f32; 4]| match style.fade {
            Some(fade) => Paint { color, fade: unit(fade), ramp: ramp(bounds, style.angle) },
            None => Paint::solid(color),
        };
        let dash = |path: f32, closed: bool| style.dash.map_or(Dash::default(), |(on, period)| even(length(on), length(period), path, closed));
        match *self {
            Self::Rect { from, to, stroke, radius, feather, turn } => {
                let (rect, radius, stroke) = (rect(from, to), length(radius), stroke.map_or(0.0, length));
                let dash = if stroke > 0.0 { dash(box_outline(rect, radius, stroke), true) } else { Dash::default() };
                let (feather, turn) = (length(feather), turn.to_radians() as f32);
                if let Some((blur, darken, desaturate)) = style.backdrop {
                    let blur = length(blur);
                    prims.push(Prim::Backdrop { rect, radius, feather, turn, round: false, blur, darken, desaturate, at: [0.0; 2] });
                }
                prims.push(Prim::RoundRect { rect, radius, stroke, feather, turn, paint: paint(rect), dash });
            }
            Self::Triangle { corners, stroke: None } => {
                let points = corners.map(point);
                prims.push(Prim::Triangle { points, paint: paint(bounds(&points)) });
            }
            Self::Triangle { corners, stroke: Some(stroke) } => {
                let points = corners.map(point);
                let sides = [(0, 1), (1, 2), (2, 0)];
                let side = |(from, to): (usize, usize)| (points[to][0] - points[from][0]).hypot(points[to][1] - points[from][1]);
                let pattern = dash(sides.into_iter().map(side).sum(), true);
                let mut phase = 0.0;
                for (from, to) in sides {
                    let dash = if pattern.period > 0.0 { Dash { phase, ..pattern } } else { pattern };
                    let paint = paint(bounds(&points));
                    prims.push(Prim::Line { from: points[from], to: points[to], width: length(stroke), paint, dash });
                    phase += side((from, to));
                }
            }
            Self::Ellipse { center, radii, stroke, feather, arc } => {
                let rect = rect((center.0 - radii.0, center.1 - radii.1), (center.0 + radii.0, center.1 + radii.1));
                if let Some((blur, darken, desaturate)) = style.backdrop {
                    let (blur, feather) = (length(blur), length(feather));
                    prims.push(Prim::Backdrop { rect, radius: 0.0, feather, turn: 0.0, round: true, blur, darken, desaturate, at: [0.0; 2] });
                }
                let stroke = stroke.map_or(0.0, length);
                let arc = arc.map_or([0.0; 2], |(start, sweep)| [start.to_radians() as f32, sweep.to_radians() as f32]);
                let dash = if stroke > 0.0 { dash(ellipse_outline(rect, stroke, arc), arc[1] == 0.0) } else { Dash::default() };
                prims.push(Prim::Ellipse { rect, stroke, feather: length(feather), arc, paint: paint(rect), dash });
            }
            Self::Line { from, to, stroke } => {
                let (from, to) = (point(from), point(to));
                let line = [from[0], from[1], to[0], to[1]];
                let dash = dash((to[0] - from[0]).hypot(to[1] - from[1]), false);
                prims.push(Prim::Line { from, to, width: length(stroke), paint: paint(line), dash });
            }
            Self::Image { key, source, from, to, turn, slice } => {
                let source = source.map(|source| source.map(|edge| edge as f32));
                let slice = slice.map_or([0.0; 3], |(texels, size)| [texels as f32, (size * scale.0) as f32, (size * scale.1) as f32]);
                let turn = turn.to_radians() as f32;
                prims.push(Prim::Image { image: (owner, key), source, target: rect(from, to), color, turn, slice });
            }
            Self::Clip(area) => prims.push(Prim::Clip(area.map(|(a, b)| rect(a, b)))),
            Self::Opacity(_) => {}
        }
    }

    /// The rectangle a figure that draws lies in before it turns, left, top, right and bottom.
    pub(super) fn area(&self) -> Option<[f64; 4]> {
        let span = |a: Point, b: Point| [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        Some(match *self {
            Self::Rect { from, to, .. } | Self::Line { from, to, .. } | Self::Image { from, to, .. } => span(from, to),
            Self::Triangle { corners: [a, b, c], .. } => {
                let [left, top, right, bottom] = span(a, b);
                [left.min(c.0), top.min(c.1), right.max(c.0), bottom.max(c.1)]
            }
            Self::Ellipse { center, radii, .. } => span((center.0 - radii.0, center.1 - radii.1), (center.0 + radii.0, center.1 + radii.1)),
            Self::Clip(_) | Self::Opacity(_) => return None,
        })
    }

    pub(super) fn turn(&self) -> Option<f64> {
        match *self {
            Self::Rect { turn, .. } | Self::Image { turn, .. } => Some(turn),
            _ => None,
        }
    }
}

/// The `source_*` rectangle of an image shape as left, top, right and bottom; `None` for the whole image.
fn source(shape: &DrawShape) -> Option<[f64; 4]> {
    let [x, y, width, height] = [shape.source_x, shape.source_y, shape.source_width, shape.source_height].map(f64::from);
    (shape.source_width != 0 || shape.source_height != 0).then_some([x, y, x + width, y + height])
}

/// The arc of a circle or ellipse as a start from 0 to 360 and a sweep clockwise; `None` for all of it.
fn arc(shape: &DrawShape) -> Option<(f64, f64)> {
    let sweep = f64::from(shape.arc_sweep);
    (sweep != 0.0 && sweep.abs() < 360.0).then(|| ((f64::from(shape.arc_start) + sweep.min(0.0)).rem_euclid(360.0), sweep.abs()))
}

fn bounds(points: &[[f32; 2]]) -> [f32; 4] {
    points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |[left, top, right, bottom], [x, y]| {
        [left.min(*x), top.min(*y), right.max(*x), bottom.max(*y)]
    })
}

/// Where a fade along `angle` degrees starts and ends over the rectangle `rect`: the rectangle's farthest points along
/// that direction.
pub(super) fn ramp(rect: [f32; 4], angle: f64) -> [f32; 4] {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (sin, cos) = (sin as f32, cos as f32);
    let center = [(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5];
    let half = [(rect[2] - rect[0]).abs() * 0.5, (rect[3] - rect[1]).abs() * 0.5];
    let reach = half[0] * cos.abs() + half[1] * sin.abs();
    [center[0] - cos * reach, center[1] - sin * reach, center[0] + cos * reach, center[1] + sin * reach]
}

/// Dashes `on` long every `period` stretched evenly over a path `length` long: a closed path holds a whole number of
/// periods, an open one starts and ends on a dash.
pub(super) fn even(on: f32, period: f32, length: f32, closed: bool) -> Dash {
    if on <= 0.0 || period <= on || length <= 0.0 {
        return Dash::default();
    }
    let span = if closed {
        (length / period).round().max(1.0) * period
    } else {
        let gap = period - on;
        (((length + gap) / period).round().max(1.0)) * period - gap
    };
    let scale = length / span;
    Dash { on: on * scale, period: period * scale, phase: 0.0 }
}

/// The length of the middle line of the outline `stroke` wide of a box `rect` with corners of `radius`.
pub(super) fn box_outline(rect: [f32; 4], radius: f32, stroke: f32) -> f32 {
    let half = [((rect[2] - rect[0]).abs() * 0.5), ((rect[3] - rect[1]).abs() * 0.5)];
    let radius = radius.min(half[0]).min(half[1]);
    let line = [(half[0] - stroke * 0.5).max(0.0), (half[1] - stroke * 0.5).max(0.0)];
    let curve = (radius - stroke * 0.5).clamp(0.0, line[0].min(line[1]));
    4.0 * (line[0] - curve) + 4.0 * (line[1] - curve) + std::f32::consts::TAU * curve
}

/// The length of the middle line of the outline `stroke` wide of the ellipse in `rect`, over its `arc` (start and
/// sweep in radians, a sweep of 0 for all of it).
pub(super) fn ellipse_outline(rect: [f32; 4], stroke: f32, arc: [f32; 2]) -> f32 {
    let radii = [((rect[2] - rect[0]).abs() * 0.5 - stroke * 0.5).max(0.0), ((rect[3] - rect[1]).abs() * 0.5 - stroke * 0.5).max(0.0)];
    let (start, sweep) = if arc[1] > 0.0 { (arc[0], arc[1]) } else { (0.0, std::f32::consts::TAU) };
    const STEPS: usize = 256;
    let step = sweep / STEPS as f32;
    (0..STEPS)
        .map(|index| {
            let (sin, cos) = (start + step * (index as f32 + 0.5)).sin_cos();
            (radii[0] * cos).hypot(radii[1] * sin)
        })
        .sum::<f32>()
        * step
}
