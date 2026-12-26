//! The hook table's renderer entry puts a copy of the renderer's vtable on the renderer. Its `render` draws the lists of
//! all sessions into one texture the size of the game screen, as BWAPI draws into the game's screen buffer, and adds it
//! to the game's draw queue in the game's own vertex and command layout. Above it go the shapes the renderer draws, the
//! text in the sessions' fonts among them, composed into one layer on the game's D3D11 device when there is one and
//! quads of an image atlas and of glyph pages otherwise, and above those the text in the game's TrueType font.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bwrapi_protocol::draw::target;
pub use bwrapi_protocol::draw::{coordinates, filter_kind, image_flag, shape_kind, DrawShape, FILTER_PARAMS, HIDDEN_HUD, HIDDEN_WORLD, TEXT_COLORS};

use crate::anchor::{self, Depth};

mod atlas;
mod builder;
mod colors;
mod figure;
mod filter;
mod game;
mod images;
mod letters;
mod mesh;
mod motion;
mod picture;
mod sheets;
mod space;
#[cfg(test)]
mod tests;
mod text;

pub(crate) use colors::{Colors, Pen};
pub(crate) use filter::current_filter;
pub use filter::{clear_filter, filter_set};
pub use images::remove_images;
use images::{copied, Image, DEVICE_WANTED, IMAGES};
pub(crate) use images::{game_images_hd, image_state, set_game_image, set_image, set_image_bytes, share_image, show_game_image, Bytes, ImageKey};
use motion::{Live, Pose};

use crate::bitmap::Font;
use crate::font::{self, Flow};
use crate::gpu::Look;
use crate::lock;

pub(crate) type Palette = [u32; 256];
pub(crate) type FontColors = [[u8; 8]; 24];

#[derive(Clone, Copy)]
pub(crate) struct GameColors<'a> {
    pub(crate) palette: &'a Palette,
    pub(crate) font: &'a FontColors,
}

/// `sharp` lists are drawn by the game's renderer at the window's resolution; the others into the canvas, but for
/// their sprites.
pub(crate) struct DrawList {
    owner: usize,
    shapes: Vec<DrawShape>,
    text: Arc<Vec<u8>>,
    pixels: Arc<Vec<u8>>,
    /// A number of `pixels`, the same for every list that has them.
    pixels_id: u64,
    pub(crate) palette: bool,
    sharp: bool,
    pub(crate) text_colors: [u32; TEXT_COLORS],
    /// What each shape is drawn with beyond its record while the list shows its shapes on their way; empty when every
    /// shape shows as its record says.
    live: Vec<Live>,
    /// The same for every list in which the shapes that are not `moving` are the same, in the same order.
    serial: u64,
}

impl DrawList {
    pub(crate) fn new(owner: usize) -> Self {
        Self {
            owner,
            shapes: Vec::new(),
            text: Arc::default(),
            pixels: Arc::default(),
            pixels_id: 0,
            palette: false,
            sharp: false,
            text_colors: [0; TEXT_COLORS],
            live: Vec::new(),
            serial: next_serial(),
        }
    }

    fn live(&self, index: usize) -> Live {
        self.live.get(index).copied().unwrap_or_else(|| Live::of(&self.shapes[index]))
    }

    /// The shapes as the canvas draws them, in whole pixels: a moving one moved, sized and faded as it shows.
    fn canvas_shapes(&self) -> std::borrow::Cow<'_, [DrawShape]> {
        if !self.live.iter().any(|live| live.moving) {
            return std::borrow::Cow::Borrowed(&self.shapes);
        }
        let shapes = self.shapes.iter().zip(&self.live).map(|(shape, live)| match live.moving && !self.quad(shape) {
            true => baked(shape, &live.look, self.palette),
            false => *shape,
        });
        std::borrow::Cow::Owned(shapes.collect())
    }

    /// Whether the renderer, not the canvas, draws `shape`; the clip and the opacity act on what the renderer draws.
    fn quad(&self, shape: &DrawShape) -> bool {
        self.sharp || matches!(shape.kind, shape_kind::SPRITE | shape_kind::CLIP | shape_kind::OPACITY) || in_font(shape) || placed(shape)
    }

    fn text_of(&self, shape: &DrawShape) -> Option<&[u8]> {
        self.text.get(shape.data_offset as usize..(shape.data_offset as usize).checked_add(shape.data_len as usize)?)
    }

    /// The blocks of the list's pixels its window-resolution image shapes draw, each once.
    fn inline_keys(&self) -> Vec<ImageKey> {
        let mut keys = Vec::new();
        for shape in self.shapes.iter().filter(|shape| self.sharp && shape.kind == shape_kind::IMAGE) {
            let key = ImageKey::inline(shape, self.pixels_id);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    /// The image of the block `key` of [`DrawList::inline_keys`], which shares the list's pixels.
    fn inline_image(&self, key: ImageKey) -> Option<Image> {
        let ImageKey::Inline { offset, width, height, .. } = key else { return None };
        Some(Image {
            width: width as usize,
            height: height as usize,
            bytes: Arc::clone(&self.pixels) as Bytes,
            offset: offset as usize,
            look: Look::default(),
        })
    }
}

/// `shape` with its pose put into its whole-pixel columns: its points moved, its size around its middle and its alpha.
fn baked(shape: &DrawShape, pose: &Pose, palette: bool) -> DrawShape {
    let round = |value: f64| value.round() as i32;
    let [dx, dy] = pose.offset;
    let (points, radii) = match shape.kind {
        shape_kind::TRIANGLE => (3, false),
        shape_kind::CIRCLE | shape_kind::ELLIPSE => (1, true),
        shape_kind::TEXT | shape_kind::DOT => (1, false),
        _ => (2, false),
    };
    let mut xs = [shape.x1, shape.x2, shape.extra1].map(f64::from);
    let mut ys = [shape.y1, shape.y2, shape.extra2].map(f64::from);
    if pose.scale != 1.0 && points > 1 {
        let middle = (xs[..points].iter().sum::<f64>() / points as f64, ys[..points].iter().sum::<f64>() / points as f64);
        for at in 0..points {
            xs[at] = middle.0 + (xs[at] - middle.0) * pose.scale;
            ys[at] = middle.1 + (ys[at] - middle.1) * pose.scale;
        }
    }
    let mut out = DrawShape { x1: round(xs[0] + dx), y1: round(ys[0] + dy), ..*shape };
    if points > 1 {
        (out.x2, out.y2) = (round(xs[1] + dx), round(ys[1] + dy));
    }
    if points > 2 {
        (out.extra1, out.extra2) = (round(xs[2] + dx), round(ys[2] + dy));
    }
    if radii {
        (out.extra1, out.extra2) = (round(f64::from(shape.extra1) * pose.scale), round(f64::from(shape.extra2) * pose.scale));
    }
    out.color = pose.ink.unwrap_or(shape.color);
    if !palette && pose.alpha < 1.0 {
        let alpha = (f64::from(out.color >> 24) * pose.alpha).round() as u32;
        out.color = out.color & 0x00ff_ffff | alpha << 24;
    }
    out
}

/// A text shape in a font of its session's, which the renderer draws in the list's order.
fn in_font(shape: &DrawShape) -> bool {
    shape.kind == shape_kind::TEXT && shape.font != 0
}

/// A shape placed on a target or in a layer of its own, which the renderer draws whatever its list's resolution.
pub(crate) fn placed(shape: &DrawShape) -> bool {
    shape.target != target::NONE || shape.layer != 0
}

/// One list per session, in the order the sessions first drew. A render takes the lists as `Arc`s, so it draws without the lock.
static LISTS: Mutex<Vec<(usize, Arc<DrawList>)>> = Mutex::new(Vec::new());
/// The owners and the numbers of the pixels the render shows: of the lists it took and of their shapes going away.
/// Their image blocks stay while it does; taken after `LISTS`.
static SHOWN_PIXELS: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
static SHAPES: AtomicUsize = AtomicUsize::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn next_serial() -> u64 {
    SERIAL.fetch_add(1, Ordering::Relaxed) + 1
}
static PLACED: AtomicU8 = AtomicU8::new(0);
/// The size the game last rendered at, width in the high half; 0 until its first screen update.
static RENDER_SIZE: AtomicU64 = AtomicU64::new(0);
/// 1 while the game's draw commands are HD, 0 while SD, 255 until one was seen.
static RENDER_HD: AtomicU8 = AtomicU8::new(u8::MAX);

pub(crate) fn render_input() -> Option<bwrapi_engine::RenderInput> {
    let size = RENDER_SIZE.load(Ordering::Relaxed);
    (size != 0).then(|| bwrapi_engine::RenderInput { width: (size >> 32) as i32, height: size as u32 as i32, hd: RENDER_HD.load(Ordering::Relaxed) })
}

mod placed {
    pub const MAP: u8 = 1;
    pub const MOUSE: u8 = 2;
}

/// What each session set, the last set on top; a session's entry is dropped when it clears or closes.
struct Owned<T>(Mutex<Vec<(usize, T)>>);

impl<T> Owned<T> {
    const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// Replaces the owner's entry (`None` drops it) and runs `publish` on the table under the lock, so the last writer publishes last.
    fn set(&self, owner: usize, value: Option<T>, publish: impl FnOnce(&[(usize, T)])) {
        let mut entries = lock(&self.0);
        entries.retain(|(key, _)| *key != owner);
        entries.extend(value.map(|value| (owner, value)));
        publish(&entries);
    }

    fn top(&self) -> Option<T>
    where
        T: Copy,
    {
        lock(&self.0).last().map(|(_, value)| *value)
    }
}

/// The parts hidden for each session that asked, and their union the render reads.
static HIDE: Owned<u32> = Owned::new();
static HIDDEN: AtomicU32 = AtomicU32::new(0);

pub fn ui_hide(owner: usize, parts: u32) {
    HIDE.set(owner, (parts != 0).then_some(parts), |hide| {
        HIDDEN.store(hide.iter().fold(0, |union, (_, parts)| union | parts), Ordering::Release);
    });
}

pub fn unhide_ui(owner: usize) {
    ui_hide(owner, 0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawError {
    NoFrameHook,
    TextOutside,
    PixelsOutside,
    ImageSize,
    NoDevice,
    NoComposer,
    SharedTexture,
    OffGameThread,
    NoScreen,
    OutOfMemory,
    NoFont,
    NoFontFamily,
    NoTextEngine,
    GameFontOutside,
    NoFontFile,
    NoGameFont,
}

impl DrawError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoFrameHook => "the frame hook is not installed",
            Self::TextOutside => "a text shape names bytes outside the text",
            Self::PixelsOutside => "an image shape names bytes outside the pixels",
            Self::ImageSize => "an image shape's data_len is not extra1 * extra2 * 4 of positive extra1 and extra2",
            Self::NoDevice => {
                "the game's Direct3D 11 device is not known yet: this call started taking it at the game's next screen update; call again after that update"
            }
            Self::NoComposer => "the game renders without Direct3D 11, or its Direct3D 11 device cannot draw the shared texture",
            Self::OutOfMemory => "not enough memory for a copy of the pixels",
            Self::SharedTexture => "the game's device could not open a texture by the handle",
            Self::OffGameThread => "the game's fonts can be measured on the game's thread only: call from a frame, loop or input callback",
            Self::NoScreen => "the size the game renders at is not known yet: it is from the game's first screen update on",
            Self::NoFont => "the session has set no font of the shape's font number: set it with bwr_font_set",
            Self::NoFontFamily => "no font family installed in Windows has the name",
            Self::NoTextEngine => "DirectWrite 2 (Windows 8.1 and later) cannot be loaded in this process",
            Self::NoFontFile => {
                "the font file is missing or no font: the game's data holds no font file of the path or cannot be read, the game font's face 0 is empty or no font, or this Windows cannot load a font from memory (it can from Windows 10 1703 on)"
            }
            Self::NoGameFont => "the game has not loaded the game font, or its memory cannot be read: set the font again once the game shows text",
            Self::GameFontOutside => {
                "the game's fonts are measured by the game's own font functions on its thread, which another process cannot run: measure text in a font of bwr_font_set, or from a session inside the game"
            }
        }
    }
}

fn within(shape: &DrawShape, bytes: usize) -> bool {
    (shape.data_offset as usize).checked_add(shape.data_len as usize).is_some_and(|end| end <= bytes)
}

/// Fails when a text shape names bytes outside `text` or an image shape names bytes outside `pixels` or a size other
/// than its `extra1` by `extra2` pixels.
pub(crate) fn check(shapes: &[DrawShape], text: &[u8], pixels: &[u8]) -> Result<(), DrawError> {
    for shape in shapes {
        match shape.kind {
            shape_kind::TEXT if !within(shape, text.len()) => return Err(DrawError::TextOutside),
            shape_kind::IMAGE => {
                if shape.extra1 <= 0 || shape.extra2 <= 0 || i64::from(shape.extra1) * i64::from(shape.extra2) * 4 != i64::from(shape.data_len) {
                    return Err(DrawError::ImageSize);
                }
                if !within(shape, pixels.len()) {
                    return Err(DrawError::PixelsOutside);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Fails, leaving the owner's list, as [`check`] does, or when the memory cannot hold a copy of new `pixels`; the image
/// blocks share the list's copy. `palette` lists hold game palette indices; the others hold RGBA and take `text_colors`.
pub(crate) fn set(
    owner: usize,
    shapes: &[DrawShape],
    text: &[u8],
    pixels: &[u8],
    palette: bool,
    sharp: bool,
    text_colors: &[u32; TEXT_COLORS],
) -> Result<(), DrawError> {
    check(shapes, text, pixels)?;
    // The render takes the lock too, so the list is compared and copied outside it; one owner sets from one thread.
    let current = lock(&LISTS).iter().find(|(key, _)| *key == owner).map(|(_, list)| Arc::clone(list));
    let current = match current {
        Some(current) => current,
        None if shapes.is_empty() => return Ok(()),
        None => Arc::new(DrawList::new(owner)),
    };
    let same_pixels = current.pixels[..] == *pixels;
    if same_pixels
        && current.shapes == shapes
        && current.text[..] == *text
        && current.palette == palette
        && current.sharp == sharp
        && current.text_colors == *text_colors
    {
        return Ok(());
    }
    let (pixels, pixels_id) = if same_pixels { (Arc::clone(&current.pixels), current.pixels_id) } else { (Arc::new(copied(pixels)?), next_serial()) };
    let text = Arc::new(text.to_vec());
    let list = DrawList { shapes: shapes.to_vec(), text, pixels, pixels_id, palette, sharp, text_colors: *text_colors, ..DrawList::new(owner) };
    let blocks = list.inline_keys();
    let mut lists = lock(&LISTS);
    if !same_pixels || blocks != current.inline_keys() {
        let images = blocks.into_iter().filter_map(|key| Some(((owner, key), Arc::new(list.inline_image(key)?))));
        let shown = lock(&SHOWN_PIXELS);
        let unused = |pixels: u64| pixels != pixels_id && !shown.contains(&(owner, pixels));
        lock(&IMAGES).replace(|(known, key)| *known == owner && matches!(*key, ImageKey::Inline { pixels, .. } if unused(pixels)), images);
    }
    let list = Arc::new(list);
    match lists.iter().position(|(key, _)| *key == owner) {
        Some(index) => lists[index].1 = list,
        None => lists.push((owner, list)),
    }
    changed(&lists);
    Ok(())
}

/// The lists to draw now; their pixels are shown from here on.
fn taken_lists() -> Vec<Arc<DrawList>> {
    let lists = lock(&LISTS);
    let mut shown = lock(&SHOWN_PIXELS);
    for (owner, list) in lists.iter() {
        if !shown.contains(&(*owner, list.pixels_id)) {
            shown.push((*owner, list.pixels_id));
        }
    }
    lists.iter().map(|(_, list)| Arc::clone(list)).collect()
}

/// Lets go of the image blocks of the pixels the lists of a render no longer show and no session's list holds; `last`
/// the pixels the render before showed.
fn show_pixels(lists: &[Arc<DrawList>], last: &mut Vec<(usize, u64)>) {
    let mut now: Vec<(usize, u64)> = Vec::new();
    for list in lists {
        let going = list.live.iter().map(|live| live.pixels).filter(|pixels| *pixels != 0);
        for pixels in std::iter::once(list.pixels_id).chain(going) {
            if !now.contains(&(list.owner, pixels)) {
                now.push((list.owner, pixels));
            }
        }
    }
    if now == *last {
        return;
    }
    let dropped: Vec<(usize, u64)> = {
        let lists = lock(&LISTS);
        let mut shown = lock(&SHOWN_PIXELS);
        let held = |entry: &(usize, u64)| now.contains(entry) || lists.iter().any(|(owner, list)| (*owner, list.pixels_id) == *entry);
        let dropped = shown.iter().filter(|entry| !held(entry)).copied().collect();
        shown.retain(held);
        dropped
    };
    if !dropped.is_empty() {
        lock(&IMAGES).replace(|(owner, key)| matches!(*key, ImageKey::Inline { pixels, .. } if dropped.contains(&(*owner, pixels))), []);
    }
    *last = now;
}

#[cfg(test)]
pub(crate) fn lists_now() -> Vec<(usize, Vec<DrawShape>, Vec<u8>)> {
    lock(&LISTS).iter().map(|(owner, list)| (*owner, list.shapes.clone(), list.text.to_vec())).collect()
}

#[cfg(test)]
pub(crate) fn hidden_now() -> u32 {
    HIDDEN.load(Ordering::Acquire)
}

pub fn remove(owner: usize) {
    let mut lists = lock(&LISTS);
    lists.retain(|(key, _)| *key != owner);
    changed(&lists);
}

/// What the canvas depends on counts only the shapes drawn into it: the quads are placed anew on every screen update.
fn changed(lists: &[(usize, Arc<DrawList>)]) {
    let shapes = || lists.iter().flat_map(|(_, list)| list.shapes.iter().map(move |shape| (list, shape)));
    let placed = shapes().filter(|(list, shape)| !list.quad(shape)).fold(0, |placed, (_, shape)| {
        placed
            | match shape.coordinates {
                coordinates::MAP | coordinates::MAP_ANCHOR => placed::MAP,
                coordinates::MOUSE => placed::MOUSE,
                _ => 0,
            }
    });
    PLACED.store(placed, Ordering::Release);
    let mut wanted = anchor::Wanted::default();
    for (list, shape) in shapes().filter(|(_, shape)| shape.target != target::NONE) {
        wanted.add(shape.target, shape.target_id, anchor::screen_name(shape, &list.text));
    }
    anchor::set_lists(wanted);
    if shapes().any(|(list, shape)| list.quad(shape)) {
        DEVICE_WANTED.store(true, Ordering::Release);
    }
    SHAPES.store(shapes().count(), Ordering::Release);
    GENERATION.fetch_add(1, Ordering::Release);
}

pub(crate) use game::{hooked, load_fonts, renderer_slot, renderer_vtable};

/// The size `text` takes as the text shape `shape` of `owner` draws it in a list of `sharp` or game pixels: in the game's
/// font of `text_size` on the game's thread only, in a font of the session's on any thread (rounded up).
pub(crate) fn text_size(owner: usize, shape: &DrawShape, text: &[u8], sharp: bool) -> Result<(i32, i32), DrawError> {
    if shape.font == 0 {
        return game::text_size(text, usize::from(shape.text_size), sharp);
    }
    let (width, height) = font::measure(owner, shape.font, text, Flow::of(shape)).ok_or(DrawError::NoFont)?;
    Ok((width.ceil() as i32, height.ceil() as i32))
}

pub(crate) fn font_error(error: font::FontError) -> DrawError {
    match error {
        font::FontError::WriterUnavailable => DrawError::NoTextEngine,
        font::FontError::FamilyNotFound => DrawError::NoFontFamily,
        font::FontError::FontFileNotFound => DrawError::NoFontFile,
    }
}

pub fn remove_fonts(owner: usize) {
    font::remove_owner(owner);
}
