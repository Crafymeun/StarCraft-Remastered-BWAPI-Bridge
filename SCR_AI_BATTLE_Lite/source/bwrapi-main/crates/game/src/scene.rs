//! Edits of the game's own screen of one screen update, made before the game draws it: parts of the screen and controls
//! of its menu screens hidden, rectangles of the screen and units tinted, the cursor resized, and the cursor's place
//! read back. Each session's wishes are a table; their union is one [`Plan`] that the render applies in one pass over the
//! queue, and the game's update of its dialog layer to the visible flags of the open screens. With no wish and no session
//! reading the cursor neither does anything here.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use bwrapi_engine::menu::Menu;
use bwrapi_layout::{render_target, Cdecl, Layout, RenderLayout, SceneLayout};
use bwrapi_memory::{GameThreadReads, InProcessMemory, ProcessMemory, ProcessMemoryExt};
use bwrapi_protocol::draw::target;
use bwrapi_protocol::overlay::TintEntry;
use bwrapi_protocol::scene::{self as part, CursorPlace};

use crate::lock;
use crate::slots::{read_word, Original};

pub type Rgba = [f32; 4];

/// The console dialogs hidden by their visible flag. The scoreboard and the chat line the game opens and closes itself,
/// so they are hidden by dropping what is drawn in their rectangles, which leaves their flag to the game.
const FLAG_DIALOGS: u32 = part::MINIMAP | part::PORTRAIT | part::UNIT_INFO | part::COMMAND_CARD | part::MENU_BUTTON | part::RESOURCES;
const RECT_DIALOGS: u32 = part::SCOREBOARD | part::CHAT_INPUT;
/// The parts the queue pass hides; the flag dialogs are hidden by their flag, the world and the whole HUD by `draw`.
const QUEUE_HIDDEN: u32 = RECT_DIALOGS
    | part::CONSOLE_FRAME
    | part::CURSOR
    | part::SHADOWS
    | part::SELECTION_CIRCLES
    | part::HEALTH_BARS
    | part::TEXT
    | part::MINIMAP_CONTENT;

/// A unit's pictures multiplied by `multiply` and drawn in `player_color`; `None` leaves that as the game has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UnitTint {
    pub(crate) multiply: Rgba,
    pub(crate) player_color: Option<Rgba>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorScale {
    pub scale: f32,
    /// The point of the cursor's quad that stays, 0 to 1 from its left and top.
    pub anchor: [f32; 2],
}

/// The game cursor of one screen update: its quad, and whether a session's hiding kept it off the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    pub place: CursorPlace,
    pub hidden: bool,
}

#[derive(Default)]
struct Wants {
    hidden: Vec<(usize, u32)>,
    tints: Vec<(usize, TintEntry)>,
    cursor: Vec<(usize, CursorScale)>,
    unexplored: Vec<(usize, f32)>,
    controls: Vec<(usize, String, i16)>,
    watchers: Vec<usize>,
}

/// The union of every session's wishes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Plan {
    pub(crate) hidden: u32,
    /// The tints of rectangles of the screen, in the order of the sessions and their tables.
    pub(crate) tints: Vec<TintEntry>,
    /// The tints of units by id, sorted.
    pub(crate) units: Vec<(u64, UnitTint)>,
    pub(crate) cursor: Option<CursorScale>,
    /// The menu controls hidden by their visible flag: a screen's name in lowercase and the control's id, 0 the screen
    /// itself; sorted.
    pub(crate) controls: Vec<(String, i16)>,
}

impl Plan {
    fn of(wants: &Wants) -> Self {
        let hidden = wants.hidden.iter().fold(0, |union, (_, parts)| union | parts);
        let mut tints = Vec::new();
        let mut units: Vec<(u64, UnitTint)> = Vec::new();
        for (_, tint) in &wants.tints {
            if tint.target != target::UNIT {
                tints.push(tint.clone());
                continue;
            }
            match units.iter_mut().find(|(known, _)| *known == tint.id) {
                Some((_, merged)) => {
                    merged.multiply = multiplied(merged.multiply, tint.multiply);
                    merged.player_color = tint.player_color.or(merged.player_color);
                }
                None => units.push((tint.id, UnitTint { multiply: tint.multiply, player_color: tint.player_color })),
            }
        }
        units.sort_by_key(|(unit, _)| *unit);
        let mut controls: Vec<(String, i16)> = wants.controls.iter().map(|(_, screen, id)| (screen.clone(), *id)).collect();
        controls.sort();
        controls.dedup();
        Self { hidden, tints, units, cursor: wants.cursor.last().map(|(_, scale)| *scale), controls }
    }

    fn is_empty(&self) -> bool {
        !self.edits_queue() && self.hidden == 0 && self.controls.is_empty()
    }

    /// Whether the plan changes a command of the queue; the flag dialogs and the controls it hides by their flag.
    fn edits_queue(&self) -> bool {
        self.hidden & !FLAG_DIALOGS != 0 || !self.tints.is_empty() || !self.units.is_empty() || self.cursor.is_some()
    }

    fn hides_by_flag(&self) -> bool {
        self.hidden & FLAG_DIALOGS != 0 || !self.controls.is_empty()
    }

    fn unit(&self, unit: u64) -> Option<&UnitTint> {
        self.units.binary_search_by_key(&unit, |(known, _)| *known).ok().map(|at| &self.units[at].1)
    }
}

fn multiplied(a: Rgba, b: Rgba) -> Rgba {
    std::array::from_fn(|i| a[i] * b[i])
}

static WANTS: Mutex<Option<Wants>> = Mutex::new(None);
static PLAN: Mutex<Option<Arc<Plan>>> = Mutex::new(None);
static PLANNED: AtomicBool = AtomicBool::new(false);
/// Some control still waits for its visible flag back.
static RESTORING: AtomicBool = AtomicBool::new(false);
static WATCHED: AtomicBool = AtomicBool::new(false);
/// The bits of the f32 shade of unexplored parts the session that set last wants; 1 while none wants one.
static UNEXPLORED: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
/// The cursor of the last screen update while a session watches it: `None` before one, `Some(None)` when that update
/// drew no game cursor.
static CURSOR: Mutex<Option<Option<Cursor>>> = Mutex::new(None);
/// The controls (a screen is one) this module took the visible flag from, which it gives back once no session hides them.
static HELD: Mutex<Vec<Control>> = Mutex::new(Vec::new());
static ORIGINAL_LAYER_UPDATE: Original<Cdecl, (usize, usize, usize, usize, u8), usize> = Original::new();

fn change(edit: impl FnOnce(&mut Wants)) {
    let mut wants = lock(&WANTS);
    let wants = wants.get_or_insert_with(Wants::default);
    edit(wants);
    let plan = Plan::of(wants);
    let planned = !plan.is_empty();
    *lock(&PLAN) = planned.then(|| Arc::new(plan));
    PLANNED.store(planned, Ordering::Release);
    let shade = wants.unexplored.last().map_or(1.0, |(_, shade)| *shade);
    UNEXPLORED.store(shade.to_bits(), Ordering::Release);
    let watched = !wants.watchers.is_empty();
    if !watched {
        *lock(&CURSOR) = None;
    }
    WATCHED.store(watched, Ordering::Release);
}

/// The owner's hidden parts past the world and the whole HUD; 0 shows them again.
pub fn hide(owner: usize, parts: u32) {
    change(|wants| {
        wants.hidden.retain(|(key, _)| *key != owner);
        if parts != 0 {
            wants.hidden.push((owner, parts));
        }
    });
}

/// Replaces all of the owner's tints with `tints`, in one change of the plan. The tints of a unit, of every session,
/// multiply and take the player color named last; a tint of another target multiplies what the game draws in its
/// rectangle.
pub fn set_tints(owner: usize, tints: &[TintEntry]) {
    change(|wants| {
        wants.tints.retain(|(key, _)| *key != owner);
        wants.tints.extend(tints.iter().map(|tint| (owner, tint.clone())));
    });
    place_tints();
}

/// Tells the targets the tints of rectangles are placed on to the module that works out where they lie.
fn place_tints() {
    let plan = lock(&PLAN);
    let mut wanted = crate::anchor::Wanted::default();
    for tint in plan.as_deref().map_or(&[][..], |plan| &plan.tints) {
        wanted.add(tint.target, tint.id, &tint.name);
    }
    crate::anchor::set_tints(wanted);
}

/// Hides the control `id` (0 the screen itself) of every open screen named `screen`, any case, for the owner, or with
/// `hidden` false shows it again.
pub fn hide_control(owner: usize, screen: &str, id: i16, hidden: bool) {
    let screen = screen.to_ascii_lowercase();
    change(|wants| {
        wants.controls.retain(|(key, known, known_id)| *key != owner || *known != screen || *known_id != id);
        if hidden {
            wants.controls.push((owner, screen, id));
        }
    });
}

/// Replaces all of the owner's hidden controls with these, each a screen's name and a control's id.
pub fn set_hidden_controls(owner: usize, controls: &[(String, i16)]) {
    change(|wants| {
        wants.controls.retain(|(key, _, _)| *key != owner);
        wants.controls.extend(controls.iter().map(|(screen, id)| (owner, screen.to_ascii_lowercase(), *id)));
    });
}

/// Scales the game cursor for the owner; `None` gives it back its size.
pub fn scale_cursor(owner: usize, scale: Option<CursorScale>) {
    change(|wants| {
        wants.cursor.retain(|(key, _)| *key != owner);
        wants.cursor.extend(scale.map(|scale| (owner, scale)));
    });
}

/// Shades the parts of the map the player has not explored for the owner, 0 to below 1; `None` gives back the game's black.
pub fn shade_unexplored(owner: usize, shade: Option<f32>) {
    change(|wants| {
        wants.unexplored.retain(|(key, _)| *key != owner);
        wants.unexplored.extend(shade.map(|shade| (owner, shade)));
    });
}

/// The shade of the parts of the map the player has not explored that the session that set last wants.
pub(crate) fn unexplored_shade() -> Option<f32> {
    let shade = f32::from_bits(UNEXPLORED.load(Ordering::Acquire));
    (shade != 1.0).then_some(shade)
}

pub fn forget(owner: usize) {
    let mut tinted = false;
    change(|wants| {
        tinted = wants.tints.iter().any(|(key, _)| *key == owner);
        wants.hidden.retain(|(key, _)| *key != owner);
        wants.tints.retain(|(key, _)| *key != owner);
        wants.cursor.retain(|(key, _)| *key != owner);
        wants.unexplored.retain(|(key, _)| *key != owner);
        wants.controls.retain(|(key, _, _)| *key != owner);
        wants.watchers.retain(|key| *key != owner);
    });
    if tinted {
        place_tints();
    }
}

/// The game cursor of the last screen update; the first call of an owner starts the watch, which its `forget` ends.
/// `None` until an update after the watch started, then `Some(None)` while the game draws no cursor.
pub fn cursor_place(owner: usize) -> Option<Option<Cursor>> {
    if !lock(&WANTS).as_ref().is_some_and(|wants| wants.watchers.contains(&owner)) {
        change(|wants| wants.watchers.push(owner));
    }
    *lock(&CURSOR)
}

/// The cursor of the last screen update as [`cursor_place`] gives it, without starting a watch.
pub(crate) fn last_cursor() -> Option<Option<Cursor>> {
    *lock(&CURSOR)
}

/// The tests that change the wishes of every session take turns.
#[cfg(test)]
pub(crate) static WISHING: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn plan_now() -> Option<Plan> {
    lock(&PLAN).as_deref().cloned()
}

#[cfg(test)]
pub(crate) fn set_last_cursor(cursor: Option<Cursor>) {
    *lock(&CURSOR) = Some(cursor);
}

/// What one screen update shows of the game's own screen: the render size, the game screen's width in game pixels and
/// the map pixels it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Screen {
    pub(crate) size: [f32; 2],
    pub(crate) game_width: f32,
    pub(crate) game_height: f32,
    /// The map pixel at the screen's top left, and the map pixels the screen spans across and down.
    pub(crate) map: [f32; 4],
}

impl Screen {
    pub(crate) fn read(memory: &InProcessMemory, layout: &Layout, width: u32, height: u32) -> Option<Self> {
        let scalars = &layout.scalars;
        let map_width = memory.module_u32(scalars.game_screen_offset).unwrap_or(0);
        let zoom = memory.module_u32(scalars.game_screen_zoom_offset).map_or(1.0, f32::from_bits);
        let zoom = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
        let at = memory.main_module().range_address(scalars.screen_position_offset, 8)?;
        let (x, y) = (memory.u32_at(at).ok()? as i32, memory.u32_at(at + 4).ok()? as i32);
        let game_height = layout.render.screen_height as f32;
        // The menus have no game screen and are drawn on the 4:3 screen the game scales to the window.
        let game_width =
            if map_width != 0 { bwrapi_engine::decode::scalars::game_screen_width(map_width, zoom) as f32 } else { game_height * 4.0 / 3.0 };
        Some(Self {
            size: [width as f32, height as f32],
            game_width,
            game_height,
            map: [x as f32, y as f32, (map_width as f32).max(1.0), game_height / zoom],
        })
    }

    /// A map pixel in 0..1 of the targets, from their bottom left.
    pub(crate) fn of_map(&self, x: f32, y: f32) -> [f32; 2] {
        [(x - self.map[0]) / self.map[2], 1.0 - (y - self.map[1]) / self.map[3]]
    }

    /// A game screen rectangle (left, top, right, bottom) in 0..1 of the targets, as (left, bottom, right, top).
    fn of_game(&self, rect: [f32; 4]) -> [f32; 4] {
        [rect[0] / self.game_width, 1.0 - rect[3] / self.game_height, rect[2] / self.game_width, 1.0 - rect[1] / self.game_height]
    }

    fn place(&self, quad: [f32; 4]) -> CursorPlace {
        let [left, bottom, right, top] = quad;
        let scaled = |size: [f32; 2]| [left * size[0], (1.0 - top) * size[1], right * size[0], (1.0 - bottom) * size[1]];
        CursorPlace { render: scaled(self.size), game: scaled([self.game_width, self.game_height]) }
    }
}

/// One image of a tinted unit: its images.dat number and the top left of the frame it draws, in 0..1 of the world target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UnitImage {
    pub(crate) unit: u64,
    pub(crate) image: u32,
    pub(crate) at: [f32; 2],
}

/// A unit shapes are placed on, as the game draws it at one screen update: its place and type, and when its pictures
/// were found in the queue, their box (left, bottom, right, top in 0..1 of the world target) and the first and the
/// last sort order among them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SeenUnit {
    pub(crate) unit: u64,
    pub(crate) x: u16,
    pub(crate) y: u16,
    pub(crate) unit_type: u16,
    pub(crate) picture: Option<[f32; 4]>,
    pub(crate) orders: Option<(u16, u16)>,
}

/// The units shapes are placed on that the last screen update drew, by id.
static SEEN: Mutex<Vec<SeenUnit>> = Mutex::new(Vec::new());
/// The pictures of the last update matched to a unit: its id, the picture's box and its sort order.
static PICTURED: Mutex<Vec<(u64, [f32; 4], u16)>> = Mutex::new(Vec::new());

pub(crate) fn seen() -> Vec<SeenUnit> {
    lock(&SEEN).clone()
}

/// Edits the queue of this screen update, the tints of rectangles where `targets`, this update's, put them. Called on
/// the game thread inside the game's render, before the lists draw.
pub(crate) fn apply(memory: &InProcessMemory, layout: &Layout, queue: usize, width: u32, height: u32, targets: Option<&crate::anchor::Frame>) {
    let anchored = crate::anchor::units();
    let watched = WATCHED.load(Ordering::Acquire) || crate::anchor::wants_cursor();
    if anchored.is_empty() && !lock(&SEEN).is_empty() {
        lock(&SEEN).clear();
    }
    if !PLANNED.load(Ordering::Acquire) && !watched && anchored.is_empty() {
        return;
    }
    let plan = lock(&PLAN).clone().unwrap_or_default();
    if !plan.edits_queue() && !watched && anchored.is_empty() {
        return;
    }
    let Some(scene) = layout.render.scene else { return };
    let in_match = layout.in_match(|rva| memory.module_u32(rva).ok(), |rva| memory.module_u8(rva).ok()).unwrap_or(false);
    if !in_match {
        lock(&PICTURE_NUMBERS).clear();
    }
    let Some(screen) = Screen::read(memory, layout, width, height) else { return };
    let dialog_rects = if plan.hidden & RECT_DIALOGS != 0 { dialog_rects(memory, layout, &scene, &screen) } else { Vec::new() };
    let areas = targets.map_or_else(Vec::new, |frame| areas(&plan, frame));
    let viewer = if in_match { viewer(memory, layout) } else { 0 };
    let mut units: Vec<u64> = plan.units.iter().map(|(unit, _)| *unit).chain(anchored.iter().copied()).collect();
    units.sort_unstable();
    units.dedup();
    let images = if units.is_empty() || !in_match { Vec::new() } else { unit_images(memory, layout, &scene, &units, &screen, viewer) };
    let mut seen = if anchored.is_empty() || !in_match { Vec::new() } else { seen_units(memory, layout, &scene, &anchored, viewer) };
    let queue = unsafe { Queue::of(memory, layout, queue) };
    let cursor = unsafe { edit(&plan, &scene, &layout.render, &queue, &dialog_rects, &areas, &images, &screen) };
    if !seen.is_empty() {
        pictured(&mut seen, &lock(&PICTURED));
    }
    keep_pictures(&mut seen, &mut lock(&KEPT), &screen);
    *lock(&SEEN) = seen;
    if watched {
        *lock(&CURSOR) = Some(cursor);
    }
}

const ONE_BELOW: f32 = 1.0 - f32::EPSILON / 2.0;

/// The rectangle of a tint on the screen, (left, bottom, right, top) in 0..1 of the targets, the parts it picks, 0 for
/// every command, and its factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub(crate) rect: [f32; 4],
    pub(crate) parts: u32,
    pub(crate) multiply: Rgba,
}

impl Area {
    fn reaches(&self, parts: u32) -> bool {
        self.parts == 0 || self.parts & parts != 0
    }

    /// Whether a point (0 to 1 of the target, y up) lies in the rectangle, its right and bottom edges not inside; a point off
    /// the screen counts as the screen's point nearest it.
    fn holds(&self, [x, y]: [f32; 2]) -> bool {
        let (x, y) = (x.clamp(0.0, ONE_BELOW), y.clamp(1.0 - ONE_BELOW, 1.0));
        x >= self.rect[0] && x < self.rect[2] && y > self.rect[1] && y <= self.rect[3]
    }
}

/// The rectangle of each tint of the plan whose target shows at this update.
pub(crate) fn areas(plan: &Plan, frame: &crate::anchor::Frame) -> Vec<Area> {
    let [width, height] = frame.size.map(|side| side.max(1.0));
    plan.tints
        .iter()
        .filter_map(|tint| {
            let [left, top, right, bottom] = frame.area(tint.target, tint.id, &tint.name, tint.area)?;
            let rect = [left / width, 1.0 - bottom / height, right / width, 1.0 - top / height].map(|edge| edge as f32);
            Some(Area { rect, parts: tint.parts, multiply: tint.multiply })
        })
        .collect()
}

/// Adds to each seen unit (sorted by id) the box and the sort orders of the pictures matched to it.
pub(crate) fn pictured(seen: &mut [SeenUnit], pictures: &[(u64, [f32; 4], u16)]) {
    for &(unit, [left, bottom, right, top], order) in pictures {
        let Ok(at) = seen.binary_search_by_key(&unit, |seen| seen.unit) else { continue };
        let seen = &mut seen[at];
        seen.picture = Some(match seen.picture {
            Some(b) => [b[0].min(left), b[1].min(bottom), b[2].max(right), b[3].max(top)],
            None => [left, bottom, right, top],
        });
        seen.orders = Some(seen.orders.map_or((order, order), |(low, high)| (low.min(order), high.max(order))));
    }
}

/// The players whose sight the game's screen shows (`bwrapi_engine::sight::viewer`): the local player and those who
/// share their vision with it, or in a replay and for an observer the players its vision shows.
fn viewer(memory: &InProcessMemory, layout: &Layout) -> u16 {
    let replay = memory.module_u32(layout.scenario.is_replay).is_ok_and(|replay| replay != 0);
    let mut raw = [0u8; bwrapi_layout::bwgame::CURRENT_PLAYER_ID_CLUSTER_BYTES];
    let base = memory.main_module().base_address;
    let local = (!replay && memory.read_into(base + layout.scalars.current_player_id_cluster_offset, &mut raw).is_ok())
        .then(|| bwrapi_engine::decode::scalars::read_current_player_id_cluster(&raw))
        .flatten();
    let all = memory.module_u32(layout.commands.replay_reveal_all).is_ok_and(|reveal| reveal != 0);
    let viewed = memory.module_u32(layout.commands.replay_vision).ok().map(|shown| if all { 0xff } else { shown as u16 & 0xff });
    let root = layout.root(|rva, buffer| memory.read_module(rva, buffer).is_ok());
    let sharing = match (local, root) {
        (Some(local), Some(root)) if local < 8 => (0..8u16).fold(0, |mask, player| {
            let vision = memory.u32_at(root + layout.bwgame.player_vision_offset + usize::from(player) * 4).unwrap_or(0);
            mask | u16::from(vision >> local & 1 != 0) << player
        }),
        _ => 0,
    };
    bwrapi_engine::sight::viewer(local, viewed, sharing)
}

/// The sort list of one queue and the vertex buffer its commands' offsets count from, with the bytes the buffer holds.
/// An entry ends in the command's address, `entry_pointer_bytes` wide; `width` is the width of a command's words.
pub(crate) struct Queue {
    pub(crate) sort: usize,
    pub(crate) len: usize,
    pub(crate) entry_bytes: usize,
    pub(crate) entry_pointer_bytes: usize,
    pub(crate) width: usize,
    pub(crate) vertices: usize,
    pub(crate) vertex_bytes: usize,
}

impl Queue {
    pub(crate) unsafe fn of(memory: &InProcessMemory, layout: &Layout, queue: usize) -> Self {
        let render = &layout.render;
        let width = layout.pointer_bytes;
        let sort = queue + render.queue_sort;
        let vertices = memory.main_module().base_address + render.vertices;
        Self {
            sort: read_word(sort, width),
            len: read_word(sort + width, width),
            entry_bytes: render.sort_entry_bytes,
            entry_pointer_bytes: width,
            width,
            vertices: read_word(vertices + 2 * width, width),
            vertex_bytes: read_word(vertices + width, width),
        }
    }

    /// The layer, order and command of each sort entry that names a command.
    unsafe fn entries(&self) -> impl Iterator<Item = (u16, u16, usize)> + '_ {
        (0..if self.sort == 0 { 0 } else { self.len })
            .map(|i| self.sort + i * self.entry_bytes)
            .map(|entry| {
                (
                    std::ptr::read_unaligned(entry as *const u16),
                    std::ptr::read_unaligned((entry + 2) as *const u16),
                    read_word(entry + self.entry_bytes - self.entry_pointer_bytes, self.entry_pointer_bytes),
                )
            })
            .filter(|(_, _, command)| *command != 0)
    }

    /// The offset of a command's quad: four vertices the buffer holds.
    unsafe fn quad(&self, scene: &SceneLayout, render: &RenderLayout, command: usize) -> Option<usize> {
        let fields = &render.command;
        let offset = read_word(command + fields.vertex_offset, self.width);
        let four = offset.checked_add(4 * scene.quad_vertex_bytes)?;
        (self.vertices != 0 && u32_at(command + fields.vertex_count) == 4 && four <= self.vertex_bytes).then_some(offset)
    }
}

unsafe fn u32_at(address: usize) -> u32 {
    std::ptr::read_unaligned(address as *const u32)
}

unsafe fn f32_at(address: usize) -> f32 {
    std::ptr::read_unaligned(address as *const f32)
}

unsafe fn scale_constants(at: usize, rgba: Rgba) {
    for (i, factor) in rgba.into_iter().enumerate() {
        std::ptr::write_unaligned((at + i * 4) as *mut f32, f32_at(at + i * 4) * factor);
    }
}

unsafe fn scale_color(at: usize, rgba: Rgba) {
    for (i, factor) in rgba.into_iter().enumerate() {
        let channel = (at + i) as *mut u8;
        channel.write((f32::from(channel.read()) * factor).round().min(255.0) as u8);
    }
}

/// A shadow is drawn black and translucent; a selection circle in the color of its owner's relation to the player.
unsafe fn overlay_part(scene: &SceneLayout, render: &RenderLayout, command: usize) -> u32 {
    let at = command + render.command.constants + scene.overlay_color_constant * 4;
    let [red, green, blue, alpha] = std::array::from_fn::<f32, 4, _>(|i| f32_at(at + i * 4));
    if red == 0.0 && green == 0.0 && blue == 0.0 && alpha < 1.0 {
        part::SHADOWS
    } else {
        part::SELECTION_CIRCLES
    }
}

/// What the commands that came before tell of the next, in the order the game queued them. The console queues its
/// frame, its panels' backgrounds and the boxes on them before the world. The part of the minimap each command of the
/// minimap layer draws is told by where it comes in the layer: what comes before the second pass's shader and that command itself is the terrain, the first
/// textured quad after it the dots, the further ones the pings and alerts, and an untextured one the screen's outline.
/// The minimap's black ground comes on a lower layer between its first command and its terrain.
#[derive(Default)]
struct Pass {
    console: bool,
    world: bool,
    minimap: bool,
    second_pass: bool,
    dots: bool,
}

impl Pass {
    fn minimap_part(&mut self, scene: &SceneLayout, shader: u32, textured: bool) -> u32 {
        self.minimap = true;
        if shader == scene.minimap_second_pass_shader {
            self.second_pass = true;
            part::MINIMAP_TERRAIN
        } else if !self.second_pass {
            part::MINIMAP_TERRAIN
        } else if !textured {
            part::MINIMAP_VIEW
        } else if !self.dots {
            self.dots = true;
            part::MINIMAP_UNITS
        } else {
            part::MINIMAP_ALERTS
        }
    }
}

/// The parts one command draws, and whether it is a sprite picture a unit may own.
unsafe fn parts_of(
    scene: &SceneLayout,
    render: &RenderLayout,
    queue: &Queue,
    layer: u16,
    command: usize,
    dialog_rects: &[(u32, [f32; 4])],
    pass: &mut Pass,
) -> (u32, bool) {
    let fields = &render.command;
    let shader = u32_at(command + fields.shader);
    let target = u32_at(command + fields.render_target);
    pass.world |= target == render_target::WORLD;
    match target {
        render_target::WORLD if layer == scene.sprite_layer => {
            if shader == scene.overlay_shader {
                (overlay_part(scene, render, command), false)
            } else if shader == scene.health_bar_shader {
                (part::HEALTH_BARS, false)
            } else {
                (0, shader == scene.sprite_shader)
            }
        }
        render_target::SCREEN if layer == scene.world_layer => (part::WORLD, false),
        render_target::SCREEN if layer == scene.cursor_layer => (part::CURSOR, false),
        render_target::SCREEN if layer >= render.hud_layer => {
            let mut parts = part::HUD;
            let textured = read_word(command + fields.textures, queue.width) != 0;
            if layer == scene.minimap_layer {
                parts |= pass.minimap_part(scene, shader, textured);
            } else if layer == scene.console_frame_layer {
                pass.console = true;
                parts |= part::CONSOLE_FRAME;
            } else if pass.console && !pass.world {
                parts |= part::CONSOLE_FRAME;
            } else if pass.minimap && !pass.second_pass && shader == render.color_shader && !textured {
                parts |= part::MINIMAP_TERRAIN;
            }
            if layer > scene.console_frame_layer && shader == render.text_shader {
                parts |= part::TEXT;
            }
            if layer != scene.console_frame_layer && !dialog_rects.is_empty() {
                if let Some([x, y]) = first_quad_centre(scene, render, queue, command, shader) {
                    parts |=
                        dialog_rects.iter().filter(|(_, r)| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]).fold(0, |bits, (bit, _)| bits | bit);
                }
            }
            (parts, false)
        }
        _ => (0, false),
    }
}

/// The centre of a command's first four vertices, the first glyph of a text: where on the screen the command draws.
unsafe fn first_quad_centre(scene: &SceneLayout, render: &RenderLayout, queue: &Queue, command: usize, shader: u32) -> Option<[f32; 2]> {
    let stride = if shader == render.text_shader || shader == render.color_shader { scene.color_vertex_bytes } else { scene.quad_vertex_bytes };
    let offset = read_word(command + render.command.vertex_offset, queue.width);
    let four = offset.checked_add(4 * stride)?;
    if queue.vertices == 0 || u32_at(command + render.command.vertex_count) < 4 || four > queue.vertex_bytes {
        return None;
    }
    let corner = |v: usize, axis: usize| f32_at(queue.vertices + offset + v * stride + axis * 4);
    Some([0, 1].map(|axis| (0..4).map(|v| corner(v, axis)).sum::<f32>() / 4.0))
}

/// The box (left, bottom, right, top) of a quad's four vertices.
unsafe fn quad_box(scene: &SceneLayout, vertices: usize, offset: usize) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for v in 0..4 {
        let at = vertices + offset + v * scene.quad_vertex_bytes;
        let (x, y) = (f32_at(at), f32_at(at + 4));
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    b
}

/// One pass over the queue: hides the parts the plan names, tints what the game draws in the `areas`, scales the cursor,
/// and tints the units' pictures.
/// Returns the cursor as the game queued it, scaled.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn edit(
    plan: &Plan,
    scene: &SceneLayout,
    render: &RenderLayout,
    queue: &Queue,
    dialog_rects: &[(u32, [f32; 4])],
    areas: &[Area],
    images: &[UnitImage],
    screen: &Screen,
) -> Option<Cursor> {
    let fields = &render.command;
    let mut cursor = None;
    let mut scratch = lock(&SCRATCH);
    scratch.pictures.clear();
    let only_cursor = !plan.edits_queue() && images.is_empty();
    let mut pass = Pass::default();
    for (layer, order, command) in queue.entries() {
        if layer == render.layer || (only_cursor && layer != scene.cursor_layer) || u32_at(command + fields.vertex_count) == 0 {
            continue;
        }
        let (parts, picture) = parts_of(scene, render, queue, layer, command, dialog_rects, &mut pass);
        if picture && !images.is_empty() {
            if let Some(offset) = queue.quad(scene, render, command) {
                let bounds = quad_box(scene, queue.vertices, offset);
                let [left, _, _, top] = bounds;
                let number = f32_at(command + fields.constants + scene.image_constant * 4) as u32;
                scratch.pictures.push(Picture { command, number, at: [left, top], bounds, order });
            }
        }
        let hidden = parts & plan.hidden & QUEUE_HIDDEN != 0;
        if parts & part::CURSOR != 0 {
            if let Some(offset) = queue.quad(scene, render, command) {
                if let Some(scale) = plan.cursor {
                    scale_quad(scene, queue.vertices, offset, scale);
                }
                cursor = Some(Cursor { place: screen.place(quad_box(scene, queue.vertices, offset)), hidden });
            }
        }
        if hidden {
            std::ptr::write_unaligned((command + fields.vertex_count) as *mut u32, 0);
            std::ptr::write_unaligned((command + fields.used_count) as *mut u32, 0);
            continue;
        }
        if !areas.is_empty() {
            tint_command(scene, render, queue, command, parts, areas, &mut scratch.tints);
        }
    }
    let mut pictured = lock(&PICTURED);
    pictured.clear();
    if !scratch.pictures.is_empty() {
        let scratch = &mut *scratch;
        let learned = &mut *lock(&PICTURE_NUMBERS);
        for &(picture, image) in match_pictures(&mut scratch.matching, &scratch.pictures, images, learned) {
            let (unit, picture) = (images[image].unit, &scratch.pictures[picture]);
            pictured.push((unit, picture.bounds, picture.order));
            let Some(tint) = plan.unit(unit) else { continue };
            tint_picture(scene, render, picture.command, tint);
        }
        for &(picture, image) in shared_pictures(&mut scratch.matching, scratch.pictures.len(), images) {
            let picture = &scratch.pictures[picture];
            pictured.push((images[image].unit, picture.bounds, picture.order));
        }
    }
    cursor
}

/// Multiplies what `command`, of `parts`, draws where the `areas` that pick those parts reach: an area reaches a quad
/// whose centre, or the point of the screen nearest it, lies in its rectangle, the right and bottom edges not inside. A command whose quads all take the same
/// areas is multiplied in its color constants; one whose quads take different ones, quad by quad in the colors of its
/// vertices when they carry one, and not at all when they do not.
unsafe fn tint_command(
    scene: &SceneLayout,
    render: &RenderLayout,
    queue: &Queue,
    command: usize,
    parts: u32,
    areas: &[Area],
    products: &mut Vec<Option<Rgba>>,
) {
    if !areas.iter().any(|area| area.reaches(parts)) {
        return;
    }
    let fields = &render.command;
    let shader = u32_at(command + fields.shader);
    let colored = shader == render.text_shader || shader == render.color_shader;
    let stride = if colored { scene.color_vertex_bytes } else { scene.quad_vertex_bytes };
    let quads = u32_at(command + fields.vertex_count) as usize / 4;
    let offset = read_word(command + fields.vertex_offset, queue.width);
    let fits = quads.checked_mul(4 * stride).and_then(|bytes| offset.checked_add(bytes)).is_some_and(|end| end <= queue.vertex_bytes);
    if queue.vertices == 0 || quads == 0 || !fits {
        return;
    }
    let first = queue.vertices + offset;
    products.clear();
    products.extend((0..quads).map(|quad| {
        let at = first + quad * 4 * stride;
        let centre = [0, 1].map(|axis| (0..4).map(|v| f32_at(at + v * stride + axis * 4)).sum::<f32>() / 4.0);
        areas.iter().filter(|area| area.reaches(parts) && area.holds(centre)).map(|area| area.multiply).reduce(multiplied)
    }));
    if products.iter().all(|product| *product == products[0]) {
        if let Some(rgba) = products[0] {
            tint_constants(scene, render, queue, command, parts, rgba);
        }
    } else if colored {
        for (quad, product) in products.iter().enumerate() {
            let Some(rgba) = *product else { continue };
            for v in 0..4 {
                scale_color(first + (quad * 4 + v) * stride + scene.vertex_color, rgba);
            }
        }
    }
}

/// Multiplies the color a command of `parts` draws in: a shadow's and a selection circle's own color, the minimap's
/// lines and the screen's outline in their second color too, and every other command its color factor.
unsafe fn tint_constants(scene: &SceneLayout, render: &RenderLayout, queue: &Queue, command: usize, parts: u32, rgba: Rgba) {
    let fields = &render.command;
    let overlay = parts & (part::SHADOWS | part::SELECTION_CIRCLES) != 0;
    let index = if overlay { scene.overlay_color_constant } else { 0 };
    scale_constants(command + fields.constants + index * 4, rgba);
    if parts & part::MINIMAP_CONTENT != 0 && read_word(command + fields.textures, queue.width) == 0 {
        scale_constants(command + fields.constants + scene.overlay_color_constant * 4, rgba);
    }
}

unsafe fn tint_picture(scene: &SceneLayout, render: &RenderLayout, command: usize, tint: &UnitTint) {
    let constant = |index: usize| command + render.command.constants + index * 4;
    scale_constants(constant(0), tint.multiply);
    if let Some(color) = tint.player_color {
        for (k, value) in color.into_iter().enumerate() {
            std::ptr::write_unaligned(constant(scene.player_color_constant + k) as *mut f32, value);
        }
    }
}

unsafe fn scale_quad(scene: &SceneLayout, vertices: usize, offset: usize, scale: CursorScale) {
    let [left, bottom, right, top] = quad_box(scene, vertices, offset);
    let anchor = [left + (right - left) * scale.anchor[0], top - (top - bottom) * scale.anchor[1]];
    for v in 0..4 {
        let at = vertices + offset + v * scene.quad_vertex_bytes;
        for (axis, centre) in anchor.into_iter().enumerate() {
            let p = (at + axis * 4) as *mut f32;
            std::ptr::write_unaligned(p, centre + (f32_at(at + axis * 4) - centre) * scale.scale);
        }
    }
}

/// A sprite picture of this screen update: its command, its picture number, its top left and its box (left, bottom,
/// right, top) in 0..1 of the world target, and its sort order. The game draws a frame cut to its pixels, so the top
/// left is where the image puts it, while the centre moves with the cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Picture {
    pub(crate) command: usize,
    pub(crate) number: u32,
    pub(crate) at: [f32; 2],
    pub(crate) bounds: [f32; 4],
    pub(crate) order: u16,
}

/// The farthest a picture's top left lies from where the image puts its frame, in 0..1 of the world target, once the
/// image's picture number is known; before that a pairing must be this close.
const PICTURE_REACH: f32 = 0.04;
const UNKNOWN_REACH: f32 = 0.02;
/// A pairing this close, with the next picture more than twice as far, teaches which picture number an image draws.
const SURE_PAIR: f32 = 0.015;
/// The screen updates an image drawn near a picture may go without one of its learned number before the pair is dropped.
const MISSES_TO_FORGET: u16 = 60;

/// The picture numbers (the quad's `image_constant`) each images.dat image was seen to draw with, and the updates since a
/// picture of that number was last where an image of it was. A quad carries the number of the picture set it draws
/// from, which is not the image's own number and changes with the way the unit faces; the pairs are learned from
/// pictures that stand alone where an image of a tinted unit is, emptied outside a match, and dropped when they stop
/// holding.
pub(crate) static PICTURE_NUMBERS: Mutex<Vec<Learned>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Learned {
    pub(crate) image: u32,
    pub(crate) number: u32,
    misses: u16,
}

impl Learned {
    pub(crate) fn new(image: u32, number: u32) -> Self {
        Self { image, number, misses: 0 }
    }
}

/// What one screen update's matching works in, kept from update to update.
#[derive(Default)]
struct Scratch {
    pictures: Vec<Picture>,
    matching: Matching,
    tints: Vec<Option<Rgba>>,
}

#[derive(Default)]
pub(crate) struct Matching {
    cells: Vec<u32>,
    fill: Vec<u32>,
    order: Vec<u32>,
    /// (rank, squared distance, picture, image): a picture of a number learned for the image ranks before any other.
    pairs: Vec<(f32, f32, u32, u32)>,
    best: Vec<(f32, f32, u32)>,
    taken: Vec<bool>,
    matched: Vec<(usize, usize)>,
    shared: Vec<(usize, usize)>,
    units: Vec<u64>,
    /// For each learned pair, whether a picture of its number lay where an image of it was this update, and whether a
    /// picture of any number did.
    marks: Vec<(bool, bool)>,
    /// The learned pairs of the image being matched: their index and number.
    numbers: Vec<(usize, u32)>,
}

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch { pictures: Vec::new(), matching: Matching::new(), tints: Vec::new() });

impl Matching {
    const fn new() -> Self {
        Self {
            cells: Vec::new(),
            fill: Vec::new(),
            order: Vec::new(),
            pairs: Vec::new(),
            best: Vec::new(),
            taken: Vec::new(),
            matched: Vec::new(),
            shared: Vec::new(),
            units: Vec::new(),
            marks: Vec::new(),
            numbers: Vec::new(),
        }
    }
}

/// The grid the pictures are sorted into: cells of `UNKNOWN_REACH` over the targets and `PICTURE_REACH` around them, the
/// outer ones taking every place beyond; an image looks `reach / UNKNOWN_REACH` cells around its own.
const GRID: usize = ((1.0 + 2.0 * PICTURE_REACH) / UNKNOWN_REACH) as usize + 1;

fn cell(at: [f32; 2]) -> (usize, usize) {
    let index = |v: f32| (((v + PICTURE_REACH) / UNKNOWN_REACH).max(0.0) as usize).min(GRID - 1);
    (index(at[0]), index(at[1]))
}

/// Pairs every image with at most one picture and every picture with at most one image, nearest pairs first, so that
/// units side by side each keep their own picture; an image pairs with pictures of a number learned for it within
/// `PICTURE_REACH`, those first, and with any picture within `UNKNOWN_REACH`. Learns and forgets picture numbers as it
/// goes. Returns (picture, image) pairs.
pub(crate) fn match_pictures<'m>(
    matching: &'m mut Matching,
    pictures: &[Picture],
    images: &[UnitImage],
    learned: &mut Vec<Learned>,
) -> &'m [(usize, usize)] {
    let Matching { cells, fill, order, pairs, best, taken, matched, marks, numbers, .. } = matching;
    cells.clear();
    cells.resize(GRID * GRID + 1, 0);
    for picture in pictures {
        let (x, y) = cell(picture.at);
        cells[y * GRID + x + 1] += 1;
    }
    for i in 1..cells.len() {
        cells[i] += cells[i - 1];
    }
    order.clear();
    order.resize(pictures.len(), 0);
    fill.clone_from(cells);
    for (p, picture) in pictures.iter().enumerate() {
        let (x, y) = cell(picture.at);
        order[fill[y * GRID + x] as usize] = p as u32;
        fill[y * GRID + x] += 1;
    }
    pairs.clear();
    best.clear();
    marks.clear();
    marks.resize(learned.len(), (false, false));
    let (known_reach, any_reach) = (PICTURE_REACH * PICTURE_REACH, UNKNOWN_REACH * UNKNOWN_REACH);
    for (i, image) in images.iter().enumerate() {
        numbers.clear();
        numbers.extend(learned.iter().enumerate().filter(|(_, pair)| pair.image == image.image).map(|(k, pair)| (k, pair.number)));
        let known = !numbers.is_empty();
        let (mut first, mut second, mut near_any) = (f32::MAX, f32::MAX, f32::MAX);
        let mut first_picture = u32::MAX;
        let (cx, cy) = cell(image.at);
        let around = if known { (PICTURE_REACH / UNKNOWN_REACH).ceil() as usize } else { 1 };
        for y in cy.saturating_sub(around)..(cy + around + 1).min(GRID) {
            for x in cx.saturating_sub(around)..(cx + around + 1).min(GRID) {
                let c = y * GRID + x;
                for &p in &order[cells[c] as usize..cells[c + 1] as usize] {
                    let picture = &pictures[p as usize];
                    let (dx, dy) = (picture.at[0] - image.at[0], picture.at[1] - image.at[1]);
                    let distance = dx * dx + dy * dy;
                    near_any = near_any.min(distance);
                    let learned_number = numbers.iter().find(|(_, number)| *number == picture.number).map(|(k, _)| *k);
                    let rank = match learned_number {
                        Some(k) if distance <= known_reach => {
                            marks[k].0 = true;
                            distance
                        }
                        _ if distance <= any_reach => 1.0 + distance,
                        _ => continue,
                    };
                    pairs.push((rank, distance, p, i as u32));
                    if distance < first {
                        (second, first, first_picture) = (first, distance, p);
                    } else if distance < second {
                        second = distance;
                    }
                }
            }
        }
        best.push((first, second, first_picture));
        if near_any <= any_reach {
            for &(k, _) in numbers.iter() {
                marks[k].1 = true;
            }
        }
    }
    for (pair, &(found, near)) in learned.iter_mut().zip(marks.iter()) {
        if found {
            pair.misses = 0;
        } else if near {
            pair.misses += 1;
        }
    }
    learned.retain(|pair| pair.misses < MISSES_TO_FORGET);
    pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    taken.clear();
    taken.resize(pictures.len() + images.len(), false);
    matched.clear();
    for &(_, distance, p, i) in pairs.iter() {
        let (p, i) = (p as usize, i as usize);
        if taken[p] || taken[pictures.len() + i] {
            continue;
        }
        taken[p] = true;
        taken[pictures.len() + i] = true;
        matched.push((p, i));
        let (first, second, first_picture) = best[i];
        let (image, number) = (images[i].image, pictures[p].number);
        let sure = first_picture as usize == p && distance <= SURE_PAIR * SURE_PAIR && second > 4.0 * first;
        if sure && !learned.iter().any(|pair| pair.image == image && pair.number == number) {
            learned.push(Learned::new(image, number));
        }
    }
    matched
}

/// After `match_pictures`, the nearest picture of each image of a unit that got none, though another image has it: a
/// unit among others whose pictures overlap, as workers at a mineral field, takes the picture it stands in. Only shapes
/// are placed by these; a tint stays on the pictures matched one to one. Returns (picture, image) pairs.
pub(crate) fn shared_pictures<'m>(matching: &'m mut Matching, pictures: usize, images: &[UnitImage]) -> &'m [(usize, usize)] {
    let Matching { pairs, taken, matched, shared, units, .. } = matching;
    units.clear();
    units.extend(matched.iter().map(|&(_, i)| images[i].unit));
    units.sort_unstable();
    shared.clear();
    for &(_, _, p, i) in pairs.iter() {
        let i = i as usize;
        if taken[pictures + i] || units.binary_search(&images[i].unit).is_ok() {
            continue;
        }
        taken[pictures + i] = true;
        shared.push((p as usize, i));
    }
    shared
}

/// The screen updates a unit whose pictures were not found keeps the box they had last, moved with the unit.
const KEEP_PICTURE: u16 = 8;

/// Each unit (by id) whose pictures were found lately, their box less the unit's place, and the updates since.
static KEPT: Mutex<Vec<(u64, [f32; 4], u16)>> = Mutex::new(Vec::new());

/// Gives each seen unit (sorted by id) whose pictures were not found this update the box they had at most
/// `KEEP_PICTURE` updates ago, moved with the unit; its sort orders stay unknown.
pub(crate) fn keep_pictures(seen: &mut [SeenUnit], kept: &mut Vec<(u64, [f32; 4], u16)>, screen: &Screen) {
    kept.retain(|(unit, _, _)| seen.binary_search_by_key(unit, |seen| seen.unit).is_ok());
    for unit in seen.iter_mut() {
        let [x, y] = screen.of_map(f32::from(unit.x), f32::from(unit.y));
        let at = kept.binary_search_by_key(&unit.unit, |(id, _, _)| *id);
        match (unit.picture, at) {
            (Some([left, bottom, right, top]), at) => {
                let entry = (unit.unit, [left - x, bottom - y, right - x, top - y], 0);
                match at {
                    Ok(at) => kept[at] = entry,
                    Err(at) => kept.insert(at, entry),
                }
            }
            (None, Ok(at)) if kept[at].2 < KEEP_PICTURE => {
                kept[at].2 += 1;
                let [left, bottom, right, top] = kept[at].1;
                unit.picture = Some([x + left, y + bottom, x + right, y + top]);
            }
            _ => {}
        }
    }
}

/// Whether the unit record at `record` is of a live unit of id `unit`, as the engine counts one live (its order is not
/// Die, its owner and type are known, it has a sprite) with the id's uniqueness, and the sprite it names.
fn live_sprite<M: ProcessMemoryExt + ?Sized>(memory: &M, layout: &Layout, record: usize, uniqueness: Option<u8>) -> Option<usize> {
    let cunit = &layout.cunit;
    let known = |rva: usize| record.checked_add(rva);
    if let Some(value) = uniqueness {
        if memory.u8_at(known(cunit.uniqueness_identifier_offset)?).ok() != Some(value) {
            return None;
        }
    }
    let owner = memory.u8_at(known(cunit.owner_offset)?).ok()?;
    let unit_type = memory.u16_at(known(cunit.type_offset)?).ok()?;
    let order = memory.u8_at(known(cunit.order_offset)?).ok()?;
    let alive = usize::from(owner) <= bwrapi_layout::bwgame::BWGAME_NEUTRAL_PLAYER && unit_type < bwrapi_layout::unit_type::NONE && order != 0;
    memory.pointer_at(known(cunit.sprite_ptr_offset)?, layout.pointer_bytes).filter(|sprite| alive && *sprite != 0)
}

/// The images of the tinted units, with their sub units (a turret is a unit of its own sprite), that the game draws
/// for the players of `viewer`: a live unit `drawn_for` them, its images not
/// hidden and drawn as the sprite's main image is (shadows and selection circles draw otherwise), each at the map place
/// of the frame it draws.
pub(crate) fn unit_images<M: ProcessMemoryExt + ?Sized>(
    memory: &M,
    layout: &Layout,
    scene: &SceneLayout,
    units: &[u64],
    screen: &Screen,
    viewer: u16,
) -> Vec<UnitImage> {
    let (cunit, csprite, cimage) = (&layout.cunit, &layout.csprite, &layout.cimage);
    let width = layout.pointer_bytes;
    let Some(pool) = Pool::of(memory, layout) else { return Vec::new() };
    let mut images = Vec::new();
    for &unit in units {
        let Some((record, sprite)) = pool.live(memory, layout, unit) else { continue };
        let sub_unit = memory
            .pointer_at(record + cunit.sub_unit_ptr_offset, width)
            .and_then(|pointer| pointer.checked_sub(cunit.selection_ptr_adjustment))
            .filter(|record| pool.holds(layout, *record));
        let sub_unit = sub_unit.and_then(|record| Some((record, live_sprite(memory, layout, record, None)?)));
        for (record, sprite) in std::iter::once((record, sprite)).chain(sub_unit) {
            if !drawn_for(memory, layout, scene, record, sprite, viewer) {
                continue;
            }
            let Some(drawn) = memory
                .pointer_at(sprite + csprite.main_image_ptr_offset, width)
                .and_then(|main| memory.u8_at(main + cimage.draw_function_offset).ok())
            else {
                continue;
            };
            let mut image = memory.pointer_at(sprite + csprite.first_image_ptr_offset, width);
            for _ in 0..32 {
                let Some(at) = image.filter(|at| *at != 0) else { break };
                let read = (
                    memory.u16_at(at + cimage.image_id_offset),
                    memory.u16_at(at + cimage.flags_offset),
                    memory.u8_at(at + cimage.draw_function_offset),
                    memory.u16_at(at + cimage.map_x_offset),
                    memory.u16_at(at + cimage.map_y_offset),
                );
                let (Ok(id), Ok(flags), Ok(function), Ok(x), Ok(y)) = read else { break };
                if function == drawn && flags & scene.image_hidden_flag == 0 {
                    images.push(UnitImage { unit, image: u32::from(id), at: screen.of_map(f32::from(x as i16), f32::from(y as i16)) });
                }
                image = memory.pointer_at(at + cimage.next_offset, width);
            }
        }
    }
    images
}

/// The game's unit records: where the first lies and how many there are.
struct Pool {
    base: usize,
    slots: usize,
}

impl Pool {
    fn of<M: ProcessMemoryExt + ?Sized>(memory: &M, layout: &Layout) -> Option<Self> {
        let cunit = &layout.cunit;
        let base = memory.module_pointer(cunit.array_pointer_rva, layout.pointer_bytes)?.checked_sub(cunit.selection_ptr_adjustment)?;
        let slots = memory.module_u32(cunit.capacity_pointer_rva).map_or(0, |capacity| (capacity as usize).min(cunit.record_count));
        Some(Self { base, slots })
    }

    fn holds(&self, layout: &Layout, record: usize) -> bool {
        let stride = layout.cunit.record_stride;
        record.checked_sub(self.base).is_some_and(|offset| offset % stride == 0 && offset / stride < self.slots)
    }

    /// The record and the sprite of the live unit `unit` (an id: slot in the low half, uniqueness above).
    fn live<M: ProcessMemoryExt + ?Sized>(&self, memory: &M, layout: &Layout, unit: u64) -> Option<(usize, usize)> {
        let slot = (unit & 0xffff) as usize;
        if slot == 0 || slot > self.slots {
            return None;
        }
        let record = self.base + (slot - 1) * layout.cunit.record_stride;
        Some((record, live_sprite(memory, layout, record, Some((unit >> 16) as u8))?))
    }
}

/// Whether the game draws the unit at `record` and its `sprite` for the players of `viewer`: the sprite is not hidden
/// and `bwrapi_engine::sight::drawn` says so.
fn drawn_for<M: ProcessMemoryExt + ?Sized>(memory: &M, layout: &Layout, scene: &SceneLayout, record: usize, sprite: usize, viewer: u16) -> bool {
    let (cunit, csprite) = (&layout.cunit, &layout.csprite);
    let shown = memory.u8_at(sprite + csprite.flags_offset).is_ok_and(|flags| flags & scene.sprite_hidden_flag == 0);
    let read = (
        memory.u8_at(record + cunit.owner_offset),
        memory.u8_at(sprite + csprite.visibility_flags_offset),
        memory.u32_at(record + cunit.status_flags_offset),
        memory.u32_at(record + cunit.detection_player_flags_offset),
    );
    let (Ok(owner), Ok(seen_by), Ok(status), Ok(detected_by)) = read else { return false };
    let hidden = status & bwrapi_layout::unit_status::CUNIT_STATUS_REQUIRES_DETECTION != 0;
    shown && bwrapi_engine::sight::drawn(viewer, owner, u16::from(seen_by), hidden, detected_by)
}

/// The units of `units` (sorted ids) the game draws for the players of `viewer`, with their place and type.
pub(crate) fn seen_units<M: ProcessMemoryExt + ?Sized>(
    memory: &M,
    layout: &Layout,
    scene: &SceneLayout,
    units: &[u64],
    viewer: u16,
) -> Vec<SeenUnit> {
    let cunit = &layout.cunit;
    let Some(pool) = Pool::of(memory, layout) else { return Vec::new() };
    units
        .iter()
        .filter_map(|&unit| {
            let (record, sprite) = pool.live(memory, layout, unit)?;
            if !drawn_for(memory, layout, scene, record, sprite, viewer) {
                return None;
            }
            let (x, y) = (memory.u16_at(record + cunit.position_x_offset).ok()?, memory.u16_at(record + cunit.position_y_offset).ok()?);
            let unit_type = memory.u16_at(record + cunit.type_offset).ok()?;
            Some(SeenUnit { unit, x, y, unit_type, picture: None, orders: None })
        })
        .collect()
}

/// Whether `control` (a screen is one) is one this module holds hidden by its flag.
pub(crate) fn held_hidden(control: &Control) -> bool {
    lock(&HELD).contains(control)
}

/// A control of an open screen as this module finds it: its address, its screen's name and its id (0 the screen itself).
/// The game can free a screen and place another control at its address, so a control is the same only while all three are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Control {
    pub(crate) address: usize,
    pub(crate) screen: String,
    pub(crate) id: i16,
}

/// One control of the game's open screens (a screen is one) whose visible flag this module keeps: the control, whether a
/// session hides it, and its flags.
pub(crate) struct ControlFlags {
    pub(crate) control: Control,
    pub(crate) hidden: bool,
    pub(crate) flags: u32,
}

/// The flag writes that make the controls follow the sessions, and the controls this module holds hidden afterwards: a
/// control is hidden while a session hides it and given its flag back after, if this module took it; a control no
/// longer on an open screen is forgotten without a write.
pub(crate) fn flag_writes(controls: &[ControlFlags], taken: &[Control], visible: u32) -> (Vec<(usize, u32)>, Vec<Control>) {
    let mut writes = Vec::new();
    let mut still = Vec::new();
    for ControlFlags { control, hidden, flags } in controls {
        let held = taken.contains(control);
        if *hidden {
            if flags & visible != 0 {
                writes.push((control.address, flags & !visible));
                still.push(control.clone());
            } else if held {
                still.push(control.clone());
            }
        } else if held {
            writes.push((control.address, flags | visible));
        }
    }
    (writes, still)
}

/// The controls of the open screens whose visible flag this module keeps, with whether a session hides each: the console
/// dialogs of the plan's flag parts, the plan's controls by screen name and id (0 the screen itself) on every screen of
/// that name, and the controls in `taken` still on an open screen.
pub(crate) fn flagged<M: ProcessMemory + ?Sized>(
    menu: &Menu<M>,
    scene: Option<&SceneLayout>,
    plan: &Plan,
    taken: &[Control],
) -> Vec<(Control, bool)> {
    let parts = plan.hidden & FLAG_DIALOGS;
    let mut found = Vec::new();
    let mut ids = Vec::new();
    for dialog in menu.list() {
        let name = menu.name(dialog);
        let part = scene.and_then(|scene| scene.dialogs.iter().position(|known| *known == name)).map_or(0, |index| part::DIALOGS[index] & parts);
        ids.clear();
        ids.extend(plan.controls.iter().filter(|(screen, _)| screen.eq_ignore_ascii_case(&name)).map(|(_, id)| *id));
        let whole = part != 0 || ids.contains(&0);
        let screen = Control { address: dialog, screen: name, id: 0 };
        let children_taken = taken.iter().any(|held| held.id != 0 && held.screen == screen.screen);
        if whole || taken.contains(&screen) {
            found.push((screen.clone(), whole));
        }
        if ids.iter().all(|id| *id == 0) && !children_taken {
            continue;
        }
        for address in menu.controls(dialog) {
            let Some(id) = menu.id(address) else { continue };
            let control = Control { address, screen: screen.screen.clone(), id };
            let hidden = id != 0 && ids.contains(&id);
            if hidden || taken.contains(&control) {
                found.push((control, hidden));
            }
        }
    }
    found
}

pub(crate) fn layer_update_slot(memory: &InProcessMemory, layout: &Layout) -> Option<usize> {
    memory.main_module().range_address(layout.dialogs.layer_update, layout.pointer_bytes)
}

/// The dialog layer's update the slot must hold: this module's, which sets the visible flags to follow the sessions
/// before the game's own draws a control, so a screen hides its controls from the update it opens in. The game writes
/// the slot again when it sets its layers up for a match, and what it draws before the slot is fitted again (the
/// match's loading screen) goes by its own update. A slot the game cleared stays clear until the game writes it again.
pub(crate) fn layer_update(current: usize) -> usize {
    let hook = layer_update_hook as unsafe extern "C" fn(usize, usize, usize, usize, u8) -> usize as usize;
    if current == 0 || current == hook {
        return current;
    }
    ORIGINAL_LAYER_UPDATE.store(current);
    hook
}

unsafe extern "C" fn layer_update_hook(first: usize, second: usize, surface: usize, bounds: usize, byte: u8) -> usize {
    if let Some((memory, layout)) = crate::hook::game_state() {
        let _ = std::panic::catch_unwind(|| {
            // The layer update runs on the game thread between two steps of its loop, where nothing is freed under a read.
            let _reads = unsafe { GameThreadReads::enter() };
            follow_flags(memory, layout);
        });
    }
    ORIGINAL_LAYER_UPDATE.function()(first, second, surface, bounds, byte)
}

/// Sets the visible flags of the open screens' controls to follow the sessions; with nothing hidden by flag and nothing
/// to give back it costs two loads.
fn follow_flags(memory: &InProcessMemory, layout: &Layout) {
    let restoring = RESTORING.load(Ordering::Acquire);
    if !restoring && !PLANNED.load(Ordering::Acquire) {
        return;
    }
    let plan = lock(&PLAN).clone().unwrap_or_default();
    if restoring || plan.hides_by_flag() {
        unsafe { set_control_flags(memory, layout, layout.render.scene.as_ref(), &plan) };
    }
}

unsafe fn set_control_flags(memory: &InProcessMemory, layout: &Layout, scene: Option<&SceneLayout>, plan: &Plan) {
    let menu = Menu::new(memory, layout);
    let flags_of = |control: usize| (control + layout.dialogs.control_flags) as *mut u32;
    let mut taken = lock(&HELD);
    let controls: Vec<ControlFlags> = flagged(&menu, scene, plan, &taken)
        .into_iter()
        .map(|(control, hidden)| ControlFlags { flags: std::ptr::read_unaligned(flags_of(control.address)), control, hidden })
        .collect();
    let (writes, still) = flag_writes(&controls, &taken, bwrapi_layout::dialogs::control::FLAG_VISIBLE);
    for (control, flags) in writes {
        std::ptr::write_unaligned(flags_of(control), flags);
    }
    RESTORING.store(!still.is_empty(), Ordering::Release);
    *taken = still;
}

/// Each console dialog that shows, as its part and its rectangle in 0..1 of the screen from the bottom left.
fn dialog_rects(memory: &InProcessMemory, layout: &Layout, scene: &SceneLayout, screen: &Screen) -> Vec<(u32, [f32; 4])> {
    let menu = Menu::new(memory, layout);
    let mut rects = Vec::new();
    for dialog in menu.list() {
        let name = menu.name(dialog);
        let Some(index) = scene.dialogs.iter().position(|known| *known == name) else { continue };
        if !menu.is_visible(dialog) && part::DIALOGS[index] & RECT_DIALOGS != 0 {
            continue;
        }
        let mut bytes = [0u8; 8];
        if memory.read_into(dialog + layout.dialogs.control_area, &mut bytes).is_err() {
            continue;
        }
        let rect: [f32; 4] = std::array::from_fn(|i| f32::from(i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]])));
        rects.push((part::DIALOGS[index], screen.of_game([rect[0], rect[1], rect[2] + 1.0, rect[3] + 1.0])));
    }
    rects
}

#[cfg(test)]
mod tests;
