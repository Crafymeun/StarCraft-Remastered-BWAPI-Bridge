//! Keyed shapes move between the lists of their session: a new list says where they go, and every screen update draws
//! them on the way there. A key a list brings comes in, a key it leaves out goes away, and a repeating shape swings to
//! its far state and back, all on the screen's clock.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use bwrapi_protocol::draw::{ease, target, wave};

use super::anchor::Wanted;
use super::sheets::QuickHasher;
use super::{next_serial, shape_kind, DrawList, DrawShape};

type Quick = std::hash::BuildHasherDefault<QuickHasher>;
type Keyed<T> = HashMap<u32, T, Quick>;

/// Seconds on the screen's clock.
pub(crate) fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// The columns of a record that place it, before they were rounded: `x1`, `y1`, `x2`, `y2`, `extra1`, `extra2`,
/// `anchor_x`, `anchor_y`, `radius`, `feather` and `stroke`.
pub(crate) const EXACT: usize = 11;

/// What a screen update draws a shape with beyond its record: its places unrounded, and how it is moved, sized, faded
/// and turned over them. `moving` while it changes from one update to the next; `pixels` the pixels of the list an
/// image block lies in, 0 for its own list's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Live {
    pub(crate) exact: [f64; EXACT],
    pub(crate) look: Pose,
    pub(crate) moving: bool,
    pub(crate) pixels: u64,
}

impl Live {
    pub(crate) fn of(shape: &DrawShape) -> Self {
        Self { exact: exact(shape), look: Pose::REST, moving: false, pixels: 0 }
    }
}

/// A shape moved by `offset` pixels of its list, sized by `scale` around its middle, its alpha multiplied by `alpha`
/// and turned by `turn` degrees more; a text drawn in `ink`, not the color it is laid out in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub(crate) offset: [f64; 2],
    pub(crate) scale: f64,
    pub(crate) alpha: f64,
    pub(crate) turn: f64,
    pub(crate) ink: Option<u32>,
}

impl Pose {
    pub(crate) const REST: Self = Self { offset: [0.0; 2], scale: 1.0, alpha: 1.0, turn: 0.0, ink: None };
}

fn exact(shape: &DrawShape) -> [f64; EXACT] {
    [shape.x1, shape.y1, shape.x2, shape.y2, shape.extra1, shape.extra2, shape.anchor_x, shape.anchor_y, shape.radius, shape.feather, shape.stroke]
        .map(f64::from)
}

const NUMBERS: usize = 33;
const DASH: usize = 12;
const SOURCE: usize = 18;
/// `rotation`, `angle` and `arc_start`, which turn the short way.
const TURNS: std::ops::Range<usize> = 25..28;
const SWEEP: usize = 28;

/// The columns of a shape that move, its colors premultiplied (`color`, `color2`, `outline_color`, `shadow_color`), and
/// its look's alpha, offset and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Values {
    numbers: [f64; NUMBERS],
    colors: [[f64; 4]; 4],
    look: [f64; 4],
}

const REST: [f64; 4] = [1.0, 0.0, 0.0, 1.0];

impl Values {
    fn of(shape: &DrawShape, look: [f64; 4]) -> Self {
        let sweep = if shape.arc_sweep == 0.0 { 360.0 } else { shape.arc_sweep };
        let ints = [
            shape.slice,
            shape.dash,
            shape.gap,
            shape.outline,
            shape.shadow_x,
            shape.shadow_y,
            shape.shadow_blur,
            shape.source_x,
            shape.source_y,
            shape.source_width,
            shape.source_height,
            i32::from(shape.backdrop_blur),
            i32::from(shape.backdrop_darken),
            i32::from(shape.backdrop_desaturate),
        ];
        let floats = [shape.rotation, shape.angle, shape.arc_start, sweep, shape.target_x, shape.target_y, shape.span_x, shape.span_y];
        let mut numbers = [0.0; NUMBERS];
        numbers[..EXACT].copy_from_slice(&exact(shape));
        numbers[EXACT..EXACT + ints.len()].copy_from_slice(&ints.map(f64::from));
        numbers[EXACT + ints.len()..].copy_from_slice(&floats.map(f64::from));
        let second = if shape.color2 == 0 { shape.color } else { shape.color2 };
        let colors = [shape.color, second, shape.outline_color, shape.shadow_color].map(premultiplied);
        Self { numbers, colors, look }
    }

    /// The enter look of `shape`: where it comes in from and goes away to.
    fn away(shape: &DrawShape) -> [f64; 4] {
        [f64::from(shape.enter_alpha) / 255.0, f64::from(shape.enter_x), f64::from(shape.enter_y), 1.0 + f64::from(shape.enter_scale) / 100.0]
    }

    fn toward(&self, other: &Self, share: f64, from: &DrawShape, to: &DrawShape, palette: bool) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * share;
        let mut numbers: [f64; NUMBERS] = std::array::from_fn(|at| mix(self.numbers[at], other.numbers[at]));
        for at in TURNS {
            let turn = (other.numbers[at] - self.numbers[at] + 180.0).rem_euclid(360.0) - 180.0;
            numbers[at] = self.numbers[at] + turn * share;
        }
        if from.dash == 0 || to.dash == 0 {
            numbers[DASH..DASH + 2].copy_from_slice(&other.numbers[DASH..DASH + 2]);
        }
        let whole = |shape: &DrawShape| shape.source_width == 0 && shape.source_height == 0;
        if whole(from) || whole(to) {
            numbers[SOURCE..SOURCE + 4].copy_from_slice(&other.numbers[SOURCE..SOURCE + 4]);
        }
        let text_default = to.kind == shape_kind::TEXT && (from.color == 0 || to.color == 0);
        let colors = std::array::from_fn(|at| match palette || (at == 0 && text_default) {
            true => other.colors[at],
            false => std::array::from_fn(|channel| mix(self.colors[at][channel], other.colors[at][channel])),
        });
        Self { numbers, colors, look: std::array::from_fn(|at| mix(self.look[at], other.look[at])) }
    }

    /// The record `shape` with these values, and its look; a text keeps the color it is laid out in and is drawn in
    /// its ink.
    fn applied(&self, shape: &DrawShape, palette: bool, turn: f64) -> (DrawShape, Live) {
        let n = &self.numbers;
        let int = |at: usize| n[at].round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
        let byte = |at: usize| n[at].round().clamp(0.0, 255.0) as u8;
        let float = |at: usize| n[at] as f32;
        let mut out = DrawShape {
            x1: int(0),
            y1: int(1),
            x2: int(2),
            y2: int(3),
            extra1: int(4),
            extra2: int(5),
            anchor_x: int(6),
            anchor_y: int(7),
            radius: int(8),
            feather: int(9),
            stroke: int(10),
            slice: int(11),
            dash: int(12),
            gap: int(13),
            outline: int(14),
            shadow_x: int(15),
            shadow_y: int(16),
            shadow_blur: int(17),
            source_x: int(18),
            source_y: int(19),
            source_width: int(20),
            source_height: int(21),
            backdrop_blur: n[22].round().clamp(0.0, f64::from(u16::MAX)) as u16,
            backdrop_darken: byte(23),
            backdrop_desaturate: byte(24),
            rotation: float(25),
            angle: float(26),
            arc_start: float(27),
            arc_sweep: if shape.arc_sweep == 0.0 && n[SWEEP] >= 360.0 { 0.0 } else { float(SWEEP) },
            target_x: float(29),
            target_y: float(30),
            span_x: float(31),
            span_y: float(32),
            ..*shape
        };
        if shape.kind == shape_kind::IMAGE {
            (out.extra1, out.extra2) = (shape.extra1, shape.extra2);
        }
        let mut ink = None;
        if !palette {
            let [color, second, outline, shadow] = self.colors.map(straight);
            if shape.kind == shape_kind::TEXT {
                ink = (color != shape.color).then_some(color);
            } else {
                out.color = color;
            }
            out.color2 = if shape.color2 == 0 && second == color { 0 } else { second };
            (out.outline_color, out.shadow_color) = (outline, shadow);
        }
        let mut exact = [0.0; EXACT];
        exact.copy_from_slice(&n[..EXACT]);
        if shape.kind == shape_kind::IMAGE {
            exact[4..6].copy_from_slice(&[f64::from(shape.extra1), f64::from(shape.extra2)]);
        }
        let look = Pose { offset: [self.look[1], self.look[2]], scale: self.look[3], alpha: self.look[0], turn, ink };
        (out, Live { exact, look, moving: false, pixels: 0 })
    }
}

fn premultiplied(rgba: u32) -> [f64; 4] {
    let [red, green, blue, alpha] = rgba.to_le_bytes().map(|channel| f64::from(channel) / 255.0);
    [red * alpha, green * alpha, blue * alpha, alpha]
}

fn straight([red, green, blue, alpha]: [f64; 4]) -> u32 {
    let byte = |value: f64| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    if alpha <= 0.0 {
        return u32::from_le_bytes([byte(red), byte(green), byte(blue), 0]);
    }
    u32::from_le_bytes([byte(red / alpha), byte(green / alpha), byte(blue / alpha), byte(alpha)])
}

/// How far along its motion a shape is at `share` of its duration.
fn eased(kind: u8, share: f64) -> f64 {
    match kind {
        ease::IN => share.powi(3),
        ease::OUT => 1.0 - (1.0 - share).powi(3),
        ease::IN_OUT if share < 0.5 => 4.0 * share.powi(3),
        ease::IN_OUT => 1.0 - (2.0 - 2.0 * share).powi(3) / 2.0,
        ease::SPRING => 1.0 - (-7.0 * share).exp() * (3.0 * std::f64::consts::PI * share).cos(),
        _ => share,
    }
}

/// How far toward its far state a shape `elapsed` seconds after it came in lies, 0 once its repeats are done.
fn swing(shape: &DrawShape, elapsed: f64) -> f64 {
    if shape.pulse_period == 0 {
        return 0.0;
    }
    let period = f64::from(shape.pulse_period) / 1000.0;
    if shape.pulse_count != 0 && elapsed >= period * f64::from(shape.pulse_count) {
        return 0.0;
    }
    let share = ((elapsed + f64::from(shape.pulse_phase) / 1000.0) / period).rem_euclid(1.0);
    match shape.wave {
        wave::TRIANGLE => 1.0 - (2.0 * share - 1.0).abs(),
        wave::SQUARE => f64::from(u8::from(share >= 0.5)),
        wave::SAW => share,
        _ => (1.0 - (std::f64::consts::TAU * share).cos()) / 2.0,
    }
}

fn repeating(shape: &DrawShape, elapsed: f64) -> bool {
    shape.spin != 0.0
        || shape.pulse_period != 0 && (shape.pulse_count == 0 || elapsed * 1000.0 < f64::from(shape.pulse_period) * f64::from(shape.pulse_count))
}

/// `values` with the shape's repeat at `elapsed` seconds put over them, and the turn of its spin.
fn swung(shape: &DrawShape, mut values: Values, elapsed: f64, palette: bool) -> (Values, f64) {
    let share = swing(shape, elapsed);
    if share > 0.0 {
        values.look[0] *= 1.0 - share * f64::from(shape.pulse_fade) / 255.0;
        values.look[1] += share * f64::from(shape.pulse_x);
        values.look[2] += share * f64::from(shape.pulse_y);
        values.look[3] *= 1.0 + share * f64::from(shape.pulse_scale) / 100.0;
        if shape.pulse_color != 0 && !palette {
            let far = premultiplied(shape.pulse_color);
            for color in &mut values.colors[..2] {
                *color = std::array::from_fn(|channel| color[channel] + (far[channel] - color[channel]) * share);
            }
        }
    }
    (values, (f64::from(shape.spin) * elapsed).rem_euclid(360.0))
}

/// A shape on its way from `from` to `to`, set at `start`; `born` is when its key came in, `taken` the last list that
/// held it.
#[derive(Clone)]
struct Track {
    record: DrawShape,
    list: Arc<DrawList>,
    before: DrawShape,
    from: Values,
    to: Values,
    start: f64,
    born: f64,
    taken: u64,
}

impl Track {
    fn end(&self) -> f64 {
        self.start + (f64::from(self.record.delay) + f64::from(self.record.duration)) / 1000.0
    }

    fn at(&self, now: f64) -> Values {
        if now >= self.end() {
            return self.to;
        }
        let begun = now - self.start - f64::from(self.record.delay) / 1000.0;
        if begun <= 0.0 {
            return self.from;
        }
        let share = eased(self.record.ease, begun / (f64::from(self.record.duration) / 1000.0));
        self.from.toward(&self.to, share, &self.before, &self.record, self.list.palette)
    }

    fn entering(record: DrawShape, list: &Arc<DrawList>, now: f64) -> Self {
        let to = Values::of(&record, REST);
        let from = Values { look: Values::away(&record), ..to };
        Self { record, list: Arc::clone(list), before: record, from, to, start: now, born: now, taken: 0 }
    }

    /// The track going away from where it shows at `now`, or held there when `frozen`.
    fn leaving(&self, now: f64, frozen: bool) -> Self {
        let from = self.at(now);
        let to = if frozen { from } else { Values { look: Values::away(&self.record), ..from } };
        Self { from, to, start: now, before: self.record, ..self.clone() }
    }

    /// Goes from where it shows at `now` to where `shape` of `list` puts it; a track already going there keeps its
    /// motion.
    fn retarget(&mut self, shape: &DrawShape, list: &Arc<DrawList>, now: f64) {
        let to = Values::of(shape, REST);
        if to != self.to {
            (self.from, self.before, self.to, self.start) = (self.at(now), self.record, to, now);
        }
        self.record = *shape;
        if !Arc::ptr_eq(&self.list, list) {
            self.list = Arc::clone(list);
        }
    }
}

/// A shape its list left out, drawn until `until` after the kept shape of key `after` (at the list's start for none);
/// `key` the key it goes away with: its own, or that of the `OPACITY` or `CLIP` shape it goes with.
struct Ghost {
    track: Track,
    until: f64,
    after: Option<u32>,
    key: u32,
}

/// Whether `new` of `list` takes on the motion of `old` of `before`: the same kind of shape on the same place, picture
/// and text.
fn continues(old: &DrawShape, before: &DrawList, new: &DrawShape, list: &DrawList) -> bool {
    fn bytes<'a>(shape: &DrawShape, list: &'a DrawList) -> Option<&'a [u8]> {
        (shape.kind == shape_kind::TEXT).then(|| list.text_of(shape).unwrap_or(&[]))
    }
    fn name<'a>(shape: &DrawShape, list: &'a DrawList) -> &'a str {
        super::anchor::screen_name(shape, &list.text)
    }
    let block = |shape: &DrawShape| (shape.kind == shape_kind::IMAGE).then_some((shape.data_offset, shape.extra1, shape.extra2));
    (old.kind, old.coordinates, old.target, old.target_box, old.target_id, old.image, old.font)
        == (new.kind, new.coordinates, new.target, new.target_box, new.target_id, new.image, new.font)
        && block(old) == block(new)
        && bytes(old, before) == bytes(new, list)
        && name(old, before) == name(new, list)
}

struct Session {
    source: Arc<DrawList>,
    /// Whether each shape of `source` is the first of its key.
    firsts: Vec<bool>,
    began: f64,
    tracks: Keyed<Track>,
    ghosts: Vec<Ghost>,
    moving: Vec<bool>,
    serial: u64,
    takes: u64,
}

impl Session {
    fn new(source: &Arc<DrawList>, now: f64) -> Self {
        let mut session = Self {
            source: Arc::new(DrawList::new(source.owner)),
            firsts: Vec::new(),
            began: now,
            tracks: Keyed::default(),
            ghosts: Vec::new(),
            moving: Vec::new(),
            serial: 0,
            takes: 0,
        };
        session.take(source, now);
        session
    }

    /// Takes `list` as where the shapes go from `now` on. A key going away that comes back comes back from where it
    /// shows, and a key goes away as one shape however often it went.
    fn take(&mut self, list: &Arc<DrawList>, now: f64) {
        self.takes += 1;
        let takes = self.takes;
        let mut left: Keyed<Track> = Keyed::default();
        let mut firsts = Vec::with_capacity(list.shapes.len());
        let going: Keyed<usize> =
            self.ghosts.iter().enumerate().filter(|(_, ghost)| ghost.track.record.key == ghost.key).map(|(at, ghost)| (ghost.key, at)).collect();
        let mut back: HashSet<u32, Quick> = HashSet::default();
        for shape in &list.shapes {
            let known = self.tracks.get_mut(&shape.key).filter(|_| shape.key != 0);
            let first = shape.key != 0 && known.as_ref().is_none_or(|track| track.taken != takes);
            firsts.push(first);
            if !first {
                continue;
            }
            match known {
                Some(track) if continues(&track.record, &track.list, shape, list) => {
                    track.retarget(shape, list, now);
                    track.taken = takes;
                }
                Some(track) => {
                    let old = std::mem::replace(track, Track { taken: takes, ..Track::entering(*shape, list, now) });
                    left.insert(shape.key, old);
                }
                None => {
                    let ghost =
                        going.get(&shape.key).map(|&at| &self.ghosts[at].track).filter(|ghost| continues(&ghost.record, &ghost.list, shape, list));
                    let track = match ghost {
                        Some(ghost) => {
                            back.insert(shape.key);
                            let mut track = ghost.clone();
                            track.retarget(shape, list, now);
                            track
                        }
                        None => Track::entering(*shape, list, now),
                    };
                    self.tracks.insert(shape.key, Track { taken: takes, ..track });
                }
            }
        }
        let old = std::mem::replace(&mut self.source, Arc::clone(list));
        let old_firsts = std::mem::replace(&mut self.firsts, firsts);
        let mut after = None;
        let mut groups: [Option<(f64, u32)>; 2] = [None; 2];
        let mut gone: Keyed<Option<u32>> = Keyed::default();
        let mut fresh = Vec::new();
        for (shape, &first) in old.shapes.iter().zip(&old_firsts) {
            let replaced = if first { left.remove(&shape.key) } else { None };
            let kept = first && replaced.is_none() && self.tracks.get(&shape.key).is_some_and(|track| track.taken == takes);
            let state = match shape.kind {
                shape_kind::OPACITY => Some(0),
                shape_kind::CLIP => Some(1),
                _ => None,
            };
            if kept {
                after = Some(shape.key);
                if let Some(state) = state {
                    groups[state] = None;
                }
                continue;
            }
            if first {
                gone.insert(shape.key, after);
            }
            let group = groups.iter().flatten().copied().reduce(|a, b| if b.0 > a.0 { b } else { a });
            let track = match replaced {
                Some(track) => Some(track),
                None if first => self.tracks.remove(&shape.key),
                None => None,
            };
            let ghost = match (track, group) {
                (Some(track), None) => {
                    let track = track.leaving(now, false);
                    Some(Ghost { until: track.end(), track, after, key: shape.key })
                }
                (Some(track), Some((until, _))) => Some(Ghost { track: track.leaving(now, true), until, after, key: shape.key }),
                (None, Some((until, key))) => {
                    let values = Values::of(shape, REST);
                    Some(Ghost { track: Track { from: values, to: values, ..Track::entering(*shape, &old, now) }, until, after, key })
                }
                (None, None) => None,
            };
            if let Some(state) = state {
                groups[state] = ghost.as_ref().filter(|_| first).map(|ghost| (ghost.until, shape.key));
            }
            fresh.extend(ghost);
        }
        let mut moved: Keyed<Vec<Ghost>> = Keyed::default();
        let older = std::mem::take(&mut self.ghosts);
        for ghost in older.into_iter().filter(|ghost| !back.contains(&ghost.key) && !gone.contains_key(&ghost.key)) {
            match ghost.after.and_then(|key| Some((key, *gone.get(&key)?))) {
                Some((key, stood)) => moved.entry(key).or_default().push(Ghost { after: stood, ..ghost }),
                None => self.ghosts.push(ghost),
            }
        }
        for ghost in fresh {
            let key = ghost.key;
            let own = ghost.track.record.key == key;
            self.ghosts.push(ghost);
            if own {
                self.ghosts.extend(moved.remove(&key).into_iter().flatten());
            }
        }
        self.ghosts.extend(moved.into_values().flatten());
    }

    fn still(&self, now: f64) -> bool {
        self.ghosts.is_empty()
            && self.tracks.values().all(|track| now >= track.end())
            && !self.source.shapes.iter().any(|shape| repeating(shape, now - self.born(shape)))
    }

    fn born(&self, shape: &DrawShape) -> f64 {
        self.tracks.get(&shape.key).filter(|track| track.record == *shape).map_or(self.began, |track| track.born)
    }

    /// The list as it shows at `now`.
    fn show(&mut self, now: f64) -> Arc<DrawList> {
        self.ghosts.retain(|ghost| now < ghost.until);
        if self.still(now) {
            self.moving.clear();
            return Arc::clone(&self.source);
        }
        let list = &self.source;
        let palette = list.palette;
        let mut text = Arc::clone(&list.text);
        let mut borrowed = |bytes: &[u8]| {
            let text = Arc::make_mut(&mut text);
            text.extend_from_slice(bytes);
            (text.len() - bytes.len()) as u32
        };
        let made: Vec<Option<(DrawShape, Live)>> = (self.ghosts.iter())
            .map(|ghost| {
                let track = &ghost.track;
                let mut record = track.record;
                let mut pixels = 0;
                if record.kind == shape_kind::TEXT {
                    record.data_offset = borrowed(track.list.text_of(&record).unwrap_or(&[]));
                }
                if record.target == target::CONTROL {
                    let name = super::anchor::screen_name(&record, &track.list.text).as_bytes();
                    (record.target_name_offset, record.target_name_len) = (borrowed(name), name.len() as u32);
                }
                if record.kind == shape_kind::IMAGE && track.list.pixels_id != list.pixels_id {
                    if !list.sharp {
                        return None;
                    }
                    pixels = track.list.pixels_id;
                }
                let (values, turn) = swung(&track.record, track.at(now), now - track.born, palette);
                let (shape, motion) = values.applied(&record, palette, turn);
                Some((shape, Live { moving: true, pixels, ..motion }))
            })
            .collect();
        let mut start = Vec::new();
        let mut by_after: Keyed<Vec<usize>> = Keyed::default();
        for (at, ghost) in self.ghosts.iter().enumerate() {
            match ghost.after {
                Some(key) => by_after.entry(key).or_default().push(at),
                None => start.push(at),
            }
        }
        let mut shapes = Vec::with_capacity(list.shapes.len() + self.ghosts.len());
        let mut live = Vec::with_capacity(shapes.capacity());
        let mut states: [Option<(DrawShape, Live)>; 2] = [None, None];
        let ghosts = |indices: &[usize], shapes: &mut Vec<DrawShape>, live: &mut Vec<Live>, states: &[Option<(DrawShape, Live)>; 2]| {
            let mut stated = false;
            for (shape, motion) in indices.iter().filter_map(|&at| made[at]) {
                stated |= matches!(shape.kind, shape_kind::OPACITY | shape_kind::CLIP);
                shapes.push(shape);
                live.push(motion);
            }
            if stated {
                for (state, kind) in states.iter().zip([shape_kind::OPACITY, shape_kind::CLIP]) {
                    let reset = DrawShape { kind, coordinates: super::coordinates::SCREEN, color: 0xff00_0000, ..DrawShape::default() };
                    let (shape, motion) = state.unwrap_or((reset, Live::of(&reset)));
                    shapes.push(shape);
                    live.push(motion);
                }
            }
        };
        ghosts(&start, &mut shapes, &mut live, &states);
        for (shape, &first) in list.shapes.iter().zip(&self.firsts) {
            let track = self.tracks.get(&shape.key).filter(|_| first);
            let born = track.map_or(self.began, |track| track.born);
            let moving = track.is_some_and(|track| now < track.end()) || repeating(shape, now - born);
            let (out, motion) = match (track, moving) {
                (_, false) => (*shape, Live::of(shape)),
                (Some(track), true) => {
                    let (values, turn) = swung(shape, track.at(now), now - born, palette);
                    let (out, motion) = values.applied(shape, palette, turn);
                    (out, Live { moving: true, ..motion })
                }
                (None, true) => {
                    let (values, turn) = swung(shape, Values::of(shape, REST), now - born, palette);
                    let (out, motion) = values.applied(shape, palette, turn);
                    (out, Live { moving: true, ..motion })
                }
            };
            match shape.kind {
                shape_kind::OPACITY => states[0] = Some((out, motion)),
                shape_kind::CLIP => states[1] = Some((out, motion)),
                _ => {}
            }
            shapes.push(out);
            live.push(motion);
            if let Some(after) = by_after.remove(&shape.key) {
                ghosts(&after, &mut shapes, &mut live, &states);
            }
        }
        let mut rest: Vec<usize> = by_after.into_values().flatten().collect();
        rest.sort_unstable();
        ghosts(&rest, &mut shapes, &mut live, &states);
        let moving: Vec<bool> = live.iter().map(|motion| motion.moving).collect();
        if moving != self.moving || self.serial == 0 {
            self.serial = next_serial();
            self.moving = moving;
        }
        Arc::new(DrawList {
            owner: list.owner,
            shapes,
            text,
            pixels: Arc::clone(&list.pixels),
            pixels_id: list.pixels_id,
            palette,
            sharp: list.sharp,
            text_colors: list.text_colors,
            live,
            serial: self.serial,
        })
    }
}

/// The motion of every session's keyed shapes.
#[derive(Default)]
pub(crate) struct Motion {
    sessions: HashMap<usize, Session>,
    /// Each session's owner, lists taken and shapes going away when [`Motion::targets`] last worked them out.
    targeted: Vec<(usize, u64, usize)>,
}

impl Motion {
    /// The lists as they show at `now`, `lists` being where their shapes go.
    pub(crate) fn frame(&mut self, now: f64, lists: &[Arc<DrawList>]) -> Vec<Arc<DrawList>> {
        self.sessions.retain(|owner, _| lists.iter().any(|list| list.owner == *owner));
        lists
            .iter()
            .map(|list| {
                let session = self.sessions.entry(list.owner).or_insert_with(|| Session::new(list, now));
                if !Arc::ptr_eq(&session.source, list) {
                    session.take(list, now);
                }
                session.show(now)
            })
            .collect()
    }

    /// The targets of the keyed shapes of the lists last taken and of the shapes going away, when they may have changed
    /// since the last call. The targets of a list's keyed shapes stay wanted until the render takes the list after it,
    /// whose shapes going away are then drawn on them.
    pub(crate) fn targets(&mut self) -> Option<Wanted> {
        let mut targeted: Vec<_> = self.sessions.iter().map(|(owner, session)| (*owner, session.takes, session.ghosts.len())).collect();
        targeted.sort_unstable();
        if targeted == self.targeted {
            return None;
        }
        self.targeted = targeted;
        let mut wanted = Wanted::default();
        for session in self.sessions.values() {
            let keyed = session.source.shapes.iter().filter(|shape| shape.key != 0).map(|shape| (shape, &session.source.text));
            let going = session.ghosts.iter().map(|ghost| (&ghost.track.record, &ghost.track.list.text));
            for (shape, text) in keyed.chain(going).filter(|(shape, _)| shape.target != target::NONE) {
                wanted.add(shape.target, shape.target_id, super::anchor::screen_name(shape, text));
            }
        }
        Some(wanted)
    }
}

#[cfg(test)]
mod tests;
