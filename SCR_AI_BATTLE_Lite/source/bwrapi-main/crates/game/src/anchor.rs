//! Where the targets shapes are placed on lie at one screen update, in render pixels: units, the console's parts, the
//! controls of menu screens, the minimap's map and the screen; and where among the game's draw commands each layer of
//! shapes goes. The lists, the tints and the sessions that read a target's rectangle say what is wanted; the render
//! works out only that, once per screen update: the screen's places before it edits the game's queue, the units and
//! the cursor, which that edit finds, after it, and all of them before the lists are drawn.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bwrapi_layout::{render_target, Layout, SceneLayout};
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};
use bwrapi_protocol::draw::{layer, target, target_box, target_edge, DrawShape};
use bwrapi_protocol::overlay::TargetKey;
use bwrapi_protocol::scene::{self as part, CursorPlace};

use crate::lock;
use crate::scene::{self, SeenUnit};

/// Left, top, right and bottom in render pixels.
pub(crate) type Rect = [f64; 4];

/// The targets wanted: units by id (sorted), part bits, controls by screen name (lowercase) and id, the minimap, the
/// screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Wanted {
    pub(crate) units: Vec<u64>,
    pub(crate) parts: u32,
    pub(crate) controls: Vec<(String, i16)>,
    pub(crate) minimap: bool,
    pub(crate) screen: bool,
}

impl Wanted {
    pub(crate) fn add(&mut self, kind: u8, id: u64, name: &str) {
        match kind {
            target::UNIT => self.units.push(id),
            target::PART => self.parts |= id as u32 & part::PLACEABLE,
            target::CONTROL => self.controls.push((name.to_lowercase(), id as i16)),
            target::MINIMAP => self.minimap = true,
            target::SCREEN => self.screen = true,
            _ => {}
        }
    }

    fn settle(&mut self) {
        self.units.sort_unstable();
        self.units.dedup();
        self.controls.sort();
        self.controls.dedup();
    }

    fn is_empty(&self) -> bool {
        self.units.is_empty() && self.parts == 0 && self.controls.is_empty() && !self.minimap && !self.screen
    }

    fn joined(&self, other: &Self) -> Self {
        let mut joined = Self {
            units: self.units.iter().chain(&other.units).copied().collect(),
            parts: self.parts | other.parts,
            controls: self.controls.iter().chain(&other.controls).cloned().collect(),
            minimap: self.minimap || other.minimap,
            screen: self.screen || other.screen,
        };
        joined.settle();
        joined
    }
}

/// A watch: its owner, its target and the last screen update numbered before it started.
#[derive(Default)]
struct Wants {
    lists: Wanted,
    keyed: Wanted,
    tints: Wanted,
    watches: Vec<(usize, TargetKey, u64)>,
}

static WANTS: Mutex<Option<Wants>> = Mutex::new(None);
static WANTED: Mutex<Option<Arc<Wanted>>> = Mutex::new(None);
static ANY: AtomicBool = AtomicBool::new(false);
static FRAME: Mutex<Option<Arc<Frame>>> = Mutex::new(None);
/// The screen updates numbered so far, counted while `WANTED` is held so that an update numbered after a change of the
/// wanted targets works out the changed ones.
static UPDATES: AtomicU64 = AtomicU64::new(0);

fn change(edit: impl FnOnce(&mut Wants, u64)) {
    let mut wants = lock(&WANTS);
    let wants = wants.get_or_insert_with(Wants::default);
    let mut slot = lock(&WANTED);
    edit(wants, UPDATES.load(Ordering::Acquire));
    let mut watched = Wanted::default();
    for (_, key, _) in &wants.watches {
        watched.add(key.kind, key.id, &key.name);
    }
    let wanted = wants.lists.joined(&wants.keyed).joined(&wants.tints).joined(&watched);
    ANY.store(!wanted.is_empty(), Ordering::Release);
    *slot = Some(Arc::new(wanted));
}

/// What the draw lists place shapes on, all lists together.
pub(crate) fn set_lists(mut wanted: Wanted) {
    wanted.settle();
    change(|wants, _| wants.lists = wanted);
}

/// What the keyed shapes the render last drew are placed on, those going away among them.
pub(crate) fn set_keyed(mut wanted: Wanted) {
    wanted.settle();
    change(|wants, _| wants.keyed = wanted);
}

/// What the tints of every session are placed on.
pub(crate) fn set_tints(mut wanted: Wanted) {
    wanted.settle();
    change(|wants, _| wants.tints = wanted);
}

/// Starts the owner's watch of `key` unless it has one; the rectangle of the last screen update, `None` before an
/// update after the watch started, and `Some(None)` while the target does not show.
pub(crate) fn watch(owner: usize, key: &TargetKey) -> Option<Option<CursorPlace>> {
    let since =
        lock(&WANTS).as_ref().and_then(|wants| wants.watches.iter().find(|(who, watched, _)| *who == owner && watched == key).map(|watch| watch.2));
    let Some(since) = since else {
        change(|wants, since| wants.watches.push((owner, key.clone(), since)));
        return None;
    };
    let frame = frame().filter(|frame| frame.number > since)?;
    Some(read(&frame, key))
}

/// Replaces the owner's watches with `keys`, a key it watched already keeping its start; the
/// start of each, the last screen update numbered before it: an update numbered after it holds its rectangle.
pub(crate) fn set_watches(owner: usize, keys: &[TargetKey]) -> Vec<u64> {
    let mut starts = Vec::new();
    change(|wants, since| {
        let mut old = Vec::new();
        wants.watches.retain(|watch| {
            watch.0 != owner || {
                old.push((watch.1.clone(), watch.2));
                false
            }
        });
        for key in keys {
            let start = old.iter().find(|(known, _)| known == key).map_or(since, |(_, start)| *start);
            wants.watches.push((owner, key.clone(), start));
            starts.push(start);
        }
    });
    starts
}

pub(crate) fn unwatch(owner: usize, key: &TargetKey) {
    let watched = |(who, watched, _): &(usize, TargetKey, u64)| *who == owner && watched == key;
    if lock(&WANTS).as_ref().is_some_and(|wants| wants.watches.iter().any(watched)) {
        change(|wants, _| wants.watches.retain(|watch| !watched(watch)));
    }
}

pub(crate) fn forget(owner: usize) {
    if lock(&WANTS).as_ref().is_some_and(|wants| wants.watches.iter().any(|(who, _, _)| *who == owner)) {
        change(|wants, _| wants.watches.retain(|(who, _, _)| *who != owner));
    }
}

/// The units shapes are placed on, sorted.
pub(crate) fn units() -> Vec<u64> {
    if !ANY.load(Ordering::Acquire) {
        return Vec::new();
    }
    lock(&WANTED).as_ref().map_or_else(Vec::new, |wanted| wanted.units.clone())
}

pub(crate) fn wants_cursor() -> bool {
    ANY.load(Ordering::Acquire) && lock(&WANTED).as_ref().is_some_and(|wanted| wanted.parts & part::CURSOR != 0)
}

/// The targets of the last screen update; `None` before one.
pub(crate) fn frame() -> Option<Arc<Frame>> {
    lock(&FRAME).clone()
}

/// The rectangle of `key` in render and game pixels, `None` while it does not show.
pub(crate) fn read(frame: &Frame, key: &TargetKey) -> Option<CursorPlace> {
    let rect = frame.rect(key.kind, key.target_box, key.id, &key.name)?;
    let scale = [frame.game[0] / frame.size[0].max(1.0), frame.game[1] / frame.size[1].max(1.0)];
    let game = [rect[0] * scale[0], rect[1] * scale[1], rect[2] * scale[0], rect[3] * scale[1]];
    Some(CursorPlace { render: rect.map(|edge| edge as f32), game: game.map(|edge| edge as f32) })
}

/// A unit as shapes are placed on it: its collision box and, once its pictures were found, their box and their first
/// and last sort order in the sprites' layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Unit {
    pub(crate) id: u64,
    pub(crate) collision: Rect,
    pub(crate) picture: Option<Rect>,
    pub(crate) orders: Option<(u16, u16)>,
}

/// The targets of one screen update: its number, the render size and the game screen's size in game pixels, then each
/// target that shows, in render pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Frame {
    pub(crate) number: u64,
    pub(crate) size: [f64; 2],
    pub(crate) game: [f64; 2],
    pub(crate) units: Vec<Unit>,
    pub(crate) parts: Vec<(u32, Rect)>,
    pub(crate) controls: Vec<(String, i16, Rect)>,
    /// The minimap's map and the map's size in map pixels.
    pub(crate) minimap: Option<(Rect, [f64; 2])>,
}

/// Where a shape placed on a target starts: its point, the reach of its span, and for a point moved to the screen's
/// edge (`kept`) the turn toward where it was, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub(crate) at: [f64; 2],
    pub(crate) span: [f64; 2],
    pub(crate) turn: f64,
    pub(crate) kept: bool,
}

impl Frame {
    /// A rectangle in game screen pixels, in render pixels.
    fn of_game(&self, rect: [f64; 4]) -> Rect {
        let scale = [self.size[0] / self.game[0].max(1.0), self.size[1] / self.game[1].max(1.0)];
        [rect[0] * scale[0], rect[1] * scale[1], rect[2] * scale[0], rect[3] * scale[1]]
    }

    pub(crate) fn unit(&self, id: u64) -> Option<&Unit> {
        self.units.binary_search_by_key(&id, |unit| unit.id).ok().map(|at| &self.units[at])
    }

    pub(crate) fn rect(&self, kind: u8, unit_box: u8, id: u64, name: &str) -> Option<Rect> {
        match kind {
            target::UNIT => {
                self.unit(id).map(|unit| if unit_box == target_box::PICTURE { unit.picture.unwrap_or(unit.collision) } else { unit.collision })
            }
            target::PART => self.parts.iter().find(|(bit, _)| u64::from(*bit) == id).map(|(_, rect)| *rect),
            target::CONTROL => {
                let control = id as i16;
                self.controls.iter().find(|(screen, known, _)| *known == control && screen.eq_ignore_ascii_case(name)).map(|(_, _, rect)| *rect)
            }
            target::MINIMAP => self.minimap.map(|(rect, _)| rect),
            target::SCREEN => Some([0.0, 0.0, self.size[0], self.size[1]]),
            _ => None,
        }
    }

    /// The point (`x`, `y`) of the target `kind`'s rectangle `rect` and the reach (`span_x`, `span_y`) from it, in
    /// shares of the rectangle, on the minimap in map pixels.
    fn placed(&self, kind: u8, rect: Rect, [x, y, span_x, span_y]: [f32; 4]) -> ([f64; 2], [f64; 2]) {
        let size = [rect[2] - rect[0], rect[3] - rect[1]];
        let share = match (kind, self.minimap) {
            (target::MINIMAP, Some((_, map))) => [1.0 / map[0].max(1.0), 1.0 / map[1].max(1.0)],
            _ => [1.0, 1.0],
        };
        let at = [rect[0] + f64::from(x) * share[0] * size[0], rect[1] + f64::from(y) * share[1] * size[1]];
        (at, [f64::from(span_x) * share[0] * size[0], f64::from(span_y) * share[1] * size[1]])
    }

    /// The rectangle a tint names on the target `kind`, `id`, `name` (a unit's collision box): from the point `place`
    /// starts at over its span, as a shape placed there finds them; `None` while the target does not show.
    pub(crate) fn area(&self, kind: u8, id: u64, name: &str, place: [f32; 4]) -> Option<Rect> {
        let rect = self.rect(kind, target_box::COLLISION, id, name)?;
        let (at, span) = self.placed(kind, rect, place);
        let (left, right) = (at[0].min(at[0] + span[0]), at[0].max(at[0] + span[0]));
        let (top, bottom) = (at[1].min(at[1] + span[1]), at[1].max(at[1] + span[1]));
        Some([left, top, right, bottom])
    }

    /// Where `shape` starts on its target, `name` the screen of a control; `None` while it is not drawn: its target
    /// does not show, or is a unit wholly off the screen that the shape does not keep at the edge.
    pub(crate) fn anchor(&self, shape: &DrawShape, name: &str) -> Option<Anchor> {
        let rect = self.rect(shape.target, shape.target_box, shape.target_id, name)?;
        let (at, span) = self.placed(shape.target, rect, [shape.target_x, shape.target_y, shape.span_x, shape.span_y]);
        let [width, height] = self.size;
        let keep = shape.target_edge & target_edge::KEEP != 0;
        let off = rect[2] < 0.0 || rect[0] > width || rect[3] < 0.0 || rect[1] > height;
        if shape.target == target::UNIT && off && !keep {
            return None;
        }
        let kept = if keep { [at[0].clamp(0.0, width), at[1].clamp(0.0, height)] } else { at };
        let turn = if shape.target_edge & target_edge::TURN != 0 && kept != at { (at[1] - kept[1]).atan2(at[0] - kept[0]).to_degrees() } else { 0.0 };
        Some(Anchor { at: kept, span, turn, kept: kept != at })
    }
}

/// The name of the screen of the control a shape is placed on, the bytes of its list's text it names.
pub(crate) fn screen_name<'a>(shape: &DrawShape, text: &'a [u8]) -> &'a str {
    if shape.target != target::CONTROL {
        return "";
    }
    let start = shape.target_name_offset as usize;
    text.get(start..start.saturating_add(shape.target_name_len as usize)).and_then(|bytes| std::str::from_utf8(bytes).ok()).unwrap_or("")
}

/// A screen update's targets while the render works them out: the screen's places, found before the game's queue is
/// edited, then the units and the cursor that edit finds.
pub(crate) struct Update {
    frame: Frame,
    wanted: Arc<Wanted>,
    screen: scene::Screen,
}

impl Update {
    pub(crate) fn frame(&self) -> &Frame {
        &self.frame
    }
}

/// Works out the places of the screen wanted for this screen update: the console's parts, the controls of menu screens,
/// the minimap's map and the screen, before the scene edits the queue. Game thread.
pub(crate) fn begin(memory: &InProcessMemory, layout: &Layout, width: u32, height: u32) -> Option<Update> {
    if !ANY.load(Ordering::Acquire) {
        if lock(&FRAME).is_some() {
            *lock(&FRAME) = None;
        }
        return None;
    }
    let (number, wanted) = {
        let wanted = lock(&WANTED);
        (UPDATES.fetch_add(1, Ordering::AcqRel) + 1, wanted.clone())
    };
    let (Some(wanted), Some(scene_layout)) = (wanted, layout.render.scene) else { return None };
    let screen = scene::Screen::read(memory, layout, width, height)?;
    let mut frame = Frame {
        number,
        size: [f64::from(width), f64::from(height)],
        game: [f64::from(screen.game_width), f64::from(screen.game_height)],
        ..Frame::default()
    };
    if wanted.parts & !part::CURSOR != 0 || !wanted.controls.is_empty() || wanted.minimap {
        let menu = bwrapi_engine::menu::Menu::new(memory, layout);
        let area = |control: usize| -> Option<[f64; 4]> {
            let mut bytes = [0u8; 8];
            memory.read_into(control + layout.dialogs.control_area, &mut bytes).ok()?;
            Some(std::array::from_fn(|i| f64::from(i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]))))
        };
        let dialogs = menu.list();
        for &dialog in &dialogs {
            let name = menu.name(dialog);
            let Some(index) = scene_layout.dialogs.iter().position(|known| *known == name) else { continue };
            let shows = menu.is_visible(dialog) || scene::held_hidden(&scene::Control { address: dialog, screen: name, id: 0 });
            let bit = part::DIALOGS[index];
            if wanted.parts & bit != 0 && shows {
                if let Some(rect) = area(dialog) {
                    frame.parts.push((bit, frame.of_game(inclusive(rect))));
                }
            }
            if index == 0 && wanted.minimap && shows {
                let control = menu.child(dialog, scene_layout.minimap_control);
                let map = map_size(memory, layout);
                if let (Some(origin), Some(rect), Some(map)) = (area(dialog), control.and_then(area), map) {
                    frame.minimap = Some((frame.of_game(within(origin, rect)), map));
                }
            }
        }
        for (screen_name, id) in &wanted.controls {
            let Some(&dialog) = dialogs.iter().find(|dialog| menu.name(**dialog).eq_ignore_ascii_case(screen_name)) else { continue };
            let Some(control) = (if *id == 0 { Some(dialog) } else { menu.child(dialog, *id) }) else { continue };
            let held = |address: usize, id: i16| scene::held_hidden(&scene::Control { address, screen: menu.name(dialog), id });
            let shows = (menu.is_visible(dialog) || held(dialog, 0)) && (control == dialog || menu.is_visible(control) || held(control, *id));
            if let (true, Some(origin), Some(rect)) = (shows, area(dialog), area(control)) {
                let rect = frame.of_game(if *id == 0 { inclusive(origin) } else { within(origin, rect) });
                frame.controls.push((screen_name.clone(), *id, rect));
            }
        }
    }
    Some(Update { frame, wanted, screen })
}

/// Adds the units and the cursor the scene found in the queue to the targets of `update` and makes them the last
/// screen update's. Game thread.
pub(crate) fn finish(memory: &InProcessMemory, layout: &Layout, update: Update) {
    let Update { mut frame, wanted, screen } = update;
    if !wanted.units.is_empty() {
        let seen = scene::seen();
        let mut known = lock(&DIMENSIONS);
        if known.is_none() && !seen.is_empty() {
            *known = Dimensions::find(memory, layout);
        }
        if let Some(dimensions) = known.as_ref() {
            frame.units.extend(seen.iter().filter_map(|seen| Some(placed_unit(seen, dimensions.of(memory, seen.unit_type)?, &screen))));
        }
    }
    if wanted.parts & part::CURSOR != 0 {
        if let Some(Some(cursor)) = scene::last_cursor() {
            frame.parts.push((part::CURSOR, cursor.place.render.map(f64::from)));
        }
    }
    *lock(&FRAME) = Some(Arc::new(frame));
}

/// The game's areas hold their last column and row.
fn inclusive(rect: [f64; 4]) -> [f64; 4] {
    [rect[0], rect[1], rect[2] + 1.0, rect[3] + 1.0]
}

/// A control's area counts from its dialog's top left.
fn within(dialog: [f64; 4], control: [f64; 4]) -> [f64; 4] {
    inclusive([dialog[0] + control[0], dialog[1] + control[1], dialog[0] + control[2], dialog[1] + control[3]])
}

fn placed_unit(seen: &SeenUnit, [left, up, right, down]: [u16; 4], screen: &scene::Screen) -> Unit {
    let (x, y) = (f32::from(seen.x), f32::from(seen.y));
    let corner = |x: f32, y: f32| {
        let [u, v] = screen.of_map(x, y);
        [f64::from(u * screen.size[0]), f64::from((1.0 - v) * screen.size[1])]
    };
    let ([x0, y0], [x1, y1]) = (corner(x - f32::from(left), y - f32::from(up)), corner(x + f32::from(right) + 1.0, y + f32::from(down) + 1.0));
    let picture = seen.picture.map(|[l, b, r, t]| {
        let [w, h] = screen.size.map(f64::from);
        [f64::from(l) * w, (1.0 - f64::from(t)) * h, f64::from(r) * w, (1.0 - f64::from(b)) * h]
    });
    Unit { id: seen.unit, collision: [x0, y0, x1, y1], picture, orders: seen.orders }
}

/// The places of units.dat's collision boxes, which are the game's own arrays and do not move.
static DIMENSIONS: Mutex<Option<Dimensions>> = Mutex::new(None);

/// Where the units.dat collision boxes lie: the first type's left, up, right and down, in map pixels from a unit's
/// place, and the bytes from one type's to the next.
struct Dimensions {
    first: [usize; 4],
    stride: usize,
}

impl Dimensions {
    fn find(memory: &InProcessMemory, layout: &Layout) -> Option<Self> {
        let source = bwrapi_engine::tables::source::DAT_UNITS;
        let columns = bwrapi_engine::tables::TABLES.get(source.trailing_zeros() as usize)?.columns;
        let left = columns.iter().position(|column| column.name == "dimension_left")?;
        let cell = |side: usize, row: usize| bwrapi_engine::dat_cell(memory, layout, source, left + side, row).ok().map(|cell| cell.address);
        let first = [cell(0, 0)?, cell(1, 0)?, cell(2, 0)?, cell(3, 0)?];
        Some(Self { first, stride: cell(0, 1)?.checked_sub(first[0])? })
    }

    fn of(&self, memory: &InProcessMemory, unit_type: u16) -> Option<[u16; 4]> {
        let row = usize::from(unit_type) * self.stride;
        let mut sides = [0u16; 4];
        for (side, first) in sides.iter_mut().zip(self.first) {
            *side = memory.u16_at(first + row).ok()?;
        }
        Some(sides)
    }
}

/// The map's width and height in map pixels.
fn map_size(memory: &InProcessMemory, layout: &Layout) -> Option<[f64; 2]> {
    let root = layout.root(|rva, buffer| memory.read_module(rva, buffer).is_ok())?;
    let mut raw = [0u8; bwrapi_layout::bwgame::BWGAME_MAP_DIMENSIONS_BYTES];
    memory.read_into(root + layout.bwgame.map_width_offset, &mut raw).ok()?;
    let [width, height] = [u16::from_le_bytes([raw[0], raw[1]]), u16::from_le_bytes([raw[2], raw[3]])].map(|tiles| f64::from(tiles) * 32.0);
    (width > 0.0 && height > 0.0).then_some([width, height])
}

/// Where among the game's draw commands a group of shapes goes: one of the named layers, or just under or over a unit's
/// pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Depth {
    #[default]
    Console,
    Layer(u8),
    Under(u64),
    Over(u64),
}

impl Depth {
    pub(crate) fn of(shape: &DrawShape) -> Self {
        match shape.layer {
            layer::UNDER_UNIT => Self::Under(shape.target_id),
            layer::OVER_UNIT => Self::Over(shape.target_id),
            layer::CONSOLE => Self::Console,
            other => Self::Layer(other),
        }
    }

    pub(crate) fn by_unit(self) -> bool {
        matches!(self, Self::Under(_) | Self::Over(_))
    }

    /// Whether the place lies on the world's render target, which the game is still drawing there.
    pub(crate) fn on_world(self) -> bool {
        self.by_unit() || matches!(self, Self::Layer(layer::TERRAIN | layer::SPRITES))
    }

    /// The render target, the sort layer and, by a unit, the sort order of a command of this place, the sprites' orders
    /// doubled (`spread_sprites`); `None` for a unit whose pictures were not found. The other places come after the
    /// game's own commands of their layer.
    pub(crate) fn slot(self, scene: &SceneLayout, console: u16, frame: Option<&Frame>) -> Option<(u32, u16, Option<u16>)> {
        let order = |unit: u64, over: bool| {
            let (low, high) = frame?.unit(unit)?.orders?;
            Some(if over { 2 * high + 2 } else { 2 * low })
        };
        Some(match self {
            Self::Console => (render_target::SCREEN, console, None),
            Self::Layer(layer::TERRAIN) => (render_target::WORLD, scene.terrain_layer, None),
            Self::Layer(layer::SPRITES) => (render_target::WORLD, scene.sprites_over_layer, None),
            Self::Layer(layer::WORLD) => (render_target::SCREEN, scene.world_over_layer, None),
            Self::Layer(layer::CURSOR) => (render_target::SCREEN, scene.cursor_over_layer, None),
            Self::Layer(_) => (render_target::SCREEN, console, None),
            Self::Under(unit) => (render_target::WORLD, scene.sprite_layer, Some(order(unit, false)?)),
            Self::Over(unit) => (render_target::WORLD, scene.sprite_layer, Some(order(unit, true)?)),
        })
    }
}

/// Doubles the sort order of every entry of the sprites' layer and adds one, so that a command of an even order between
/// two of them goes between them; false, changing nothing, when an order would not fit.
///
/// # Safety
/// `sort` holds `len` entries of `entry_bytes`, each starting with its u16 layer and u16 order.
pub(crate) unsafe fn spread_sprites(sort: usize, len: usize, entry_bytes: usize, sprite_layer: u16) -> bool {
    let entry = |i: usize| sort + i * entry_bytes;
    let in_layer = |i: usize| std::ptr::read_unaligned(entry(i) as *const u16) == sprite_layer;
    let order = |i: usize| std::ptr::read_unaligned((entry(i) + 2) as *const u16);
    if (0..len).any(|i| in_layer(i) && order(i) >= u16::MAX / 2 - 1) {
        return false;
    }
    for i in (0..len).filter(|i| in_layer(*i)) {
        std::ptr::write_unaligned((entry(i) + 2) as *mut u16, order(i) * 2 + 1);
    }
    true
}

#[cfg(test)]
pub(crate) fn set_frame(frame: Option<Frame>) {
    *lock(&FRAME) = frame.map(Arc::new);
}

#[cfg(test)]
mod tests;
