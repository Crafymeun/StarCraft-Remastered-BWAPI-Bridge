//! A composer on the game's own D3D11 device. The device comes from the game's next `Present` once [`want`] runs.
//! Registered images become mipmapped textures on a worker thread, and textures other processes share open by handle.
//! [`compose`] draws images, distance-field shapes and glyphs into one layer of the render size with this module's pipeline,
//! leaving the game's device state as it was, and [`copy_into`] copies the layer on the GPU into a texture the game
//! made, which [`capture_created`] hands out.

pub(crate) mod d3d;
mod glass;
mod mips;
mod patch;
#[cfg(test)]
mod tests;
mod unexplored;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use windows_sys::Win32::Foundation::HANDLE;

use d3d::{Com, Context, Device, SubresourceData, TextureDesc, Viewport};

use crate::font::{self, GlyphBitmap, GlyphKey, Shelves, TextLayout};

const GAME_WINDOW_CLASS: &str = "OsWindow";

/// An image of a session: the session and its key there.
pub(crate) type ImageKey = (usize, crate::draw::ImageKey);

/// Coordinates are render pixels, rectangles `[left, top, right, bottom]`, colors straight RGBA in 0..=1, angles
/// radians clockwise. A `stroke` of 0 fills; above 0 it is the width of an outline drawn inside the edge. An image's
/// `source` is a rectangle of its pixels, clamped to the image; `None` takes all of it. Its `slice` is the band of the
/// source each side keeps, in image pixels, and the band's width and height in the target; 0 stretches it all. An
/// ellipse's `arc` is the start and the sweep of its arc from the top; a sweep of 0 is all of it. `Clip` cuts the
/// prims after it to its rectangle, `None` to nothing. `Backdrop` is the game's screen under a box with corners of
/// `radius`, or under the ellipse in `rect` when `round`, blurred over about `blur` pixels, its colors kept by
/// `1 - desaturate` and dimmed by `darken`; the screen's pixel lies `at` pixels from the prim's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Prim {
    Image { image: ImageKey, source: Option<[f32; 4]>, target: [f32; 4], color: [f32; 4], turn: f32, slice: [f32; 3] },
    RoundRect { rect: [f32; 4], radius: f32, stroke: f32, feather: f32, turn: f32, paint: Paint, dash: Dash },
    Ellipse { rect: [f32; 4], stroke: f32, feather: f32, arc: [f32; 2], paint: Paint, dash: Dash },
    Line { from: [f32; 2], to: [f32; 2], width: f32, paint: Paint, dash: Dash },
    Triangle { points: [[f32; 2]; 3], paint: Paint },
    Text(TextPrim),
    Clip(Option<[f32; 4]>),
    Backdrop { rect: [f32; 4], radius: f32, feather: f32, turn: f32, round: bool, blur: f32, darken: f32, desaturate: f32, at: [f32; 2] },
}

/// Text laid out in its list's pixels, drawn from `origin` at `scale` pixels to a pixel of its list and turned by
/// `turn` around `origin`: first its shadow, then its outline `outline` pixels wide, then its glyphs, each in the ink
/// of its pen.
#[derive(Clone, Debug)]
pub(crate) struct TextPrim {
    pub(crate) layout: Arc<TextLayout>,
    pub(crate) origin: [f32; 2],
    pub(crate) scale: [f32; 2],
    pub(crate) turn: f32,
    pub(crate) inks: Arc<[[f32; 4]]>,
    pub(crate) outline: f32,
    pub(crate) outline_color: [f32; 4],
    pub(crate) shadow: Option<Shadow>,
}

/// The text again `offset` pixels away, grown by its outline, its edge faded over a Gaussian of `sigma` pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shadow {
    pub(crate) offset: [f32; 2],
    pub(crate) sigma: f32,
    pub(crate) color: [f32; 4],
}

impl PartialEq for TextPrim {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.layout, &other.layout)
            && (self.origin, self.scale, self.turn, self.outline, self.outline_color, self.shadow)
                == (other.origin, other.scale, other.turn, other.outline, other.outline_color, other.shadow)
            && self.inks == other.inks
    }
}

impl Prim {
    /// The rectangle of render pixels the prim may draw in; `None` for a clip.
    pub(crate) fn bounds(&self) -> Option<[f32; 4]> {
        match self {
            Prim::Image { target, turn, .. } => Some(grown(turned(ordered(*target), *turn), 1.0)),
            Prim::Text(text) => text_bounds(text),
            Prim::Clip(_) => None,
            Prim::Backdrop { rect, feather, turn, .. } => Some(grown(turned(ordered(*rect), *turn), feather * 1.5 + 1.0)),
            prim => shape(prim).map(|instance| instance.bounds),
        }
    }

    /// The prim `shift` render pixels away.
    pub(crate) fn moved(&self, [dx, dy]: [f32; 2]) -> Self {
        let rect = |[x0, y0, x1, y1]: [f32; 4]| [x0 + dx, y0 + dy, x1 + dx, y1 + dy];
        let point = |[x, y]: [f32; 2]| [x + dx, y + dy];
        let paint = |paint: Paint| if paint.fade == paint.color { paint } else { Paint { ramp: rect(paint.ramp), ..paint } };
        match self.clone() {
            Prim::Image { image, source, target, color, turn, slice } => Prim::Image { image, source, target: rect(target), color, turn, slice },
            Prim::RoundRect { rect: area, radius, stroke, feather, turn, paint: p, dash } => {
                Prim::RoundRect { rect: rect(area), radius, stroke, feather, turn, paint: paint(p), dash }
            }
            Prim::Ellipse { rect: area, stroke, feather, arc, paint: p, dash } => {
                Prim::Ellipse { rect: rect(area), stroke, feather, arc, paint: paint(p), dash }
            }
            Prim::Line { from, to, width, paint: p, dash } => Prim::Line { from: point(from), to: point(to), width, paint: paint(p), dash },
            Prim::Triangle { points, paint: p } => Prim::Triangle { points: points.map(point), paint: paint(p) },
            Prim::Text(text) => Prim::Text(TextPrim { origin: point(text.origin), ..text }),
            Prim::Clip(area) => Prim::Clip(area.map(rect)),
            Prim::Backdrop { rect: area, radius, feather, turn, round, blur, darken, desaturate, at } => {
                Prim::Backdrop { rect: rect(area), radius, feather, turn, round, blur, darken, desaturate, at: [at[0] - dx, at[1] - dy] }
            }
        }
    }

    /// A backdrop whose screen pixel lies `at` pixels from its own; any other prim as it is.
    pub(crate) fn on_screen(self, at: [f32; 2]) -> Self {
        match self {
            Prim::Backdrop { rect, radius, feather, turn, round, blur, darken, desaturate, .. } => {
                Prim::Backdrop { rect, radius, feather, turn, round, blur, darken, desaturate, at }
            }
            prim => prim,
        }
    }
}

/// The reach of every glyph of a text with its outline and shadow, turned with it.
fn text_bounds(text: &TextPrim) -> Option<[f32; 4]> {
    let passes = font::passes(text.outline, text.outline_color, text.shadow.map(|shadow| (shadow.offset, shadow.sigma, shadow.color)));
    let (sin, cos) = text.turn.sin_cos();
    let mut bounds: Option<[f32; 4]> = None;
    for (offset, growth, _) in passes {
        let origin = [text.origin[0] + offset[0], text.origin[1] + offset[1]];
        for (_, em, at) in font::glyph_points(&text.layout, origin, text.scale) {
            let reach = font::glyph_reach(em, &font::raster(em, growth), at);
            let reach = if text.turn == 0.0 { reach } else { font::turned_about(reach, text.origin, sin, cos) };
            bounds = Some(bounds.map_or(reach, |b| [b[0].min(reach[0]), b[1].min(reach[1]), b[2].max(reach[2]), b[3].max(reach[3])]));
        }
    }
    bounds
}

#[cfg(test)]
impl Prim {
    pub(crate) fn round_rect(rect: [f32; 4], radius: f32, stroke: f32, feather: f32, color: [f32; 4]) -> Self {
        Self::RoundRect { rect, radius, stroke, feather, turn: 0.0, paint: Paint::solid(color), dash: Dash::default() }
    }

    pub(crate) fn ellipse(rect: [f32; 4], stroke: f32, feather: f32, color: [f32; 4]) -> Self {
        Self::Ellipse { rect, stroke, feather, arc: [0.0; 2], paint: Paint::solid(color), dash: Dash::default() }
    }

    pub(crate) fn line(from: [f32; 2], to: [f32; 2], width: f32, color: [f32; 4]) -> Self {
        Self::Line { from, to, width, paint: Paint::solid(color), dash: Dash::default() }
    }

    pub(crate) fn triangle(points: [[f32; 2]; 3], color: [f32; 4]) -> Self {
        Self::Triangle { points, paint: Paint::solid(color) }
    }

    pub(crate) fn image(image: ImageKey, source: Option<[f32; 4]>, target: [f32; 4], color: [f32; 4]) -> Self {
        Self::Image { image, source, target, color, turn: 0.0, slice: [0.0; 3] }
    }
}

/// A shape's color: `color` at the start of `ramp` (`[x0, y0, x1, y1]`, in the shape's pixels before it turns), fading
/// to `fade` at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Paint {
    pub(crate) color: [f32; 4],
    pub(crate) fade: [f32; 4],
    pub(crate) ramp: [f32; 4],
}

impl Paint {
    pub(crate) const fn solid(color: [f32; 4]) -> Self {
        Self { color, fade: color, ramp: [0.0; 4] }
    }
}

/// Dashes `on` long every `period` along a line or outline, from `phase` into the pattern at its start; a `period` of 0
/// draws it whole.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Dash {
    pub(crate) on: f32,
    pub(crate) period: f32,
    pub(crate) phase: f32,
}

/// A texture the game made on its device, to copy the layer into.
#[derive(Clone)]
pub(crate) struct GameTexture {
    texture: Com,
    width: u32,
    height: u32,
}

/// Starts taking the game's device, the first time only: the swap chains' `Present` comes through this module, and the
/// next one of the chain on the game window gives its device. Game thread.
pub(crate) fn want() {
    if WANTED.load(Relaxed) || WANTED.swap(true, Relaxed) {
        return;
    }
    if !patch::watch_presents(GAME_WINDOW_CLASS) {
        WATCH_FAILED.store(true, Relaxed);
    }
}

/// Whether the composer can be used: with the device of a generation, new each time a device is taken; not yet; or not
/// at all, as the game draws without Direct3D 11 or the composer cannot be built on its device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Ready(u64),
    Pending,
    Unusable,
}

pub(crate) fn state() -> State {
    match current() {
        Some(gpu) if gpu.failed.load(Relaxed) => State::Unusable,
        Some(gpu) => State::Ready(gpu.generation),
        None if patch::not_d3d11() || WATCH_FAILED.load(Relaxed) => State::Unusable,
        None => State::Pending,
    }
}

/// The generation of the device the composer works on; `None` while it cannot be used.
pub(crate) fn device() -> Option<u64> {
    match state() {
        State::Ready(generation) => Some(generation),
        State::Pending | State::Unusable => None,
    }
}

/// Makes `width` by `height` RGBA8 `pixels` (top row first), drawn as `look` says, the image `key` once a worker thread
/// has built its texture; until then the image it replaces, if any, is drawn. False without a device or with a wrong
/// length.
pub(crate) fn set_image(key: ImageKey, width: u32, height: u32, pixels: impl AsRef<[u8]> + Send + 'static, look: Look) -> bool {
    current().is_some_and(|gpu| gpu.set_image(key, width, height, Box::new(pixels), look))
}

pub(crate) fn remove_image(key: ImageKey) {
    if let Some(gpu) = current() {
        gpu.remove_image(key);
    }
}

pub(crate) fn remove_owner(owner: usize) {
    if let Some(gpu) = current() {
        gpu.remove_owner(owner);
    }
}

/// Makes the texture another process shares by `handle` (a legacy shared handle or an NT handle) the image `key`,
/// drawn as `look` says.
pub(crate) fn open_shared(key: ImageKey, handle: HANDLE, look: Look) -> bool {
    current().is_some_and(|gpu| gpu.open_shared(key, handle, look))
}

/// How the device holds the image `key`: `None` when it was not given it, else whether its texture is made yet and
/// whether one could be made.
pub(crate) fn image(key: ImageKey) -> Option<(bool, bool)> {
    let gpu = current()?;
    let images = lock(&gpu.images);
    images.get(&key).map(|slot| (slot.built == slot.serial, slot.texture.is_some()))
}

/// How an image is drawn: whether its colors already hold their alpha, and whether a scaled one takes the nearest
/// pixel rather than smoothed and mipmapped ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look {
    pub(crate) premultiplied: bool,
    pub(crate) nearest: bool,
}

/// A count that changes whenever an image may look different; `None` without a device.
pub(crate) fn image_changes() -> Option<u64> {
    current().map(|gpu| gpu.changes.load(Relaxed))
}

/// The images that are textures another process shares, which may change at any time.
pub(crate) fn shared_images() -> Vec<ImageKey> {
    current().map_or_else(Vec::new, |gpu| {
        lock(&gpu.images).iter().filter(|(_, slot)| slot.texture.as_ref().is_some_and(|texture| texture.shared)).map(|(key, _)| *key).collect()
    })
}

/// Draws `prims` in order, bottom first, into a `width` by `height` layer, of which only `regions` (left, top, right,
/// bottom) are made ready to copy; a region that ends with a `Clip(None)`. Game thread. `None` until the device and
/// the pipeline are ready; else whether a text waits for glyphs not rasterized yet: it is drawn from the bitmaps of
/// its glyphs at a nearby quarter pixel, or else left out, and then a region `kept` (whose target holds what it showed
/// before) is not copied.
pub(crate) fn compose(width: u32, height: u32, prims: &[Prim], regions: &[[u32; 4]], kept: &[bool]) -> Option<bool> {
    let gpu = current()?;
    gpu.compose(width, height, prims, regions, kept).then(|| gpu.waiting.load(Relaxed))
}

/// Runs `make` and hands out the first texture this thread made on the device meanwhile, when it is one the layer
/// copies into: `width` by `height` RGBA8 of one level and one sample, on the GPU only and read by shaders.
pub(crate) fn capture_created<R>(width: u32, height: u32, make: impl FnOnce() -> R) -> (R, Option<GameTexture>) {
    match current() {
        Some(gpu) => gpu.capture_created(width, height, make),
        None => (make(), None),
    }
}

/// Composes the regions of the prims of each of `sheets` into its texture, of `width` by `height`, once the game binds
/// one of them to draw it, their backdrops over a blur of what the game drew under it. False when that cannot be
/// watched: the caller composes them now, without backdrops. Game thread.
type GlassSheet<'a> = (&'a GameTexture, Arc<Vec<Prim>>, Vec<[u32; 4]>, Vec<bool>);

pub(crate) fn arm_glass(sheets: Vec<GlassSheet>, width: u32, height: u32) -> bool {
    let sheets = sheets.into_iter().map(|(target, prims, regions, kept)| (target.clone(), prims, regions, kept)).collect();
    current().is_some_and(|gpu| gpu.pipeline.get().is_some() && gpu.arm(sheets, width, height))
}

/// Copies `regions` of the last composed layer into `target`, which must have its size. Game thread.
pub(crate) fn copy_into(target: &GameTexture, regions: &[[u32; 4]]) -> bool {
    current().is_some_and(|gpu| gpu.copy_into(target, regions))
}

/// Draws the part of the map the player has not explored `shade` (0 to 1) of the way from the darkness of an explored
/// part out of sight to the game's black, on the game's device once it is taken; `None` leaves the game's own. Game
/// thread, each screen update.
pub(crate) fn shade_unexplored(shade: Option<f32>) {
    unexplored::update(shade);
}

/// Drops the device and everything made on it, and takes the next one once it was wanted.
pub(crate) fn reset() {
    unexplored::reset();
    lock(&CURRENT).take();
    if WANTED.load(Relaxed) {
        patch::rewatch_presents();
    }
}

static CURRENT: Mutex<Option<Arc<Gpu>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static WANTED: AtomicBool = AtomicBool::new(false);
static WATCH_FAILED: AtomicBool = AtomicBool::new(false);

fn current() -> Option<Arc<Gpu>> {
    lock(&CURRENT).clone()
}

fn adopt(device: Device) {
    if let Some(gpu) = Gpu::new(device) {
        *lock(&CURRENT) = Some(gpu);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const SHAPE_SOURCE: &str = include_str!("gpu/shapes.hlsl");
const BLUR_SOURCE: &str = include_str!("gpu/blur.hlsl");
const INSTANCE_SEMANTICS: [&std::ffi::CStr; 9] = [c"BOUNDS", c"SHAPE", c"EXTRA", c"COLOR", c"PARAMS", c"FADE", c"RAMP", c"STYLE", c"TURN"];

struct Shaders {
    shapes_vs: Vec<u8>,
    shapes_ps: Vec<u8>,
    straight_vs: Vec<u8>,
    straight_ps: Vec<u8>,
    pass_vs: Vec<u8>,
    down_ps: Vec<u8>,
    up_ps: Vec<u8>,
}

fn shaders() -> Result<&'static Shaders, &'static str> {
    static SHADERS: OnceLock<Result<Shaders, String>> = OnceLock::new();
    SHADERS
        .get_or_init(|| {
            let compile = |entry, target| d3d::compile(SHAPE_SOURCE, entry, target);
            Ok(Shaders {
                shapes_vs: compile(c"vs", c"vs_4_0")?,
                shapes_ps: compile(c"ps", c"ps_4_0")?,
                straight_vs: compile(c"straight_vs", c"vs_4_0")?,
                straight_ps: compile(c"straight_ps", c"ps_4_0")?,
                pass_vs: d3d::compile(BLUR_SOURCE, c"pass_vs", c"vs_4_0")?,
                down_ps: d3d::compile(BLUR_SOURCE, c"down_ps", c"ps_4_0")?,
                up_ps: d3d::compile(BLUR_SOURCE, c"up_ps", c"ps_4_0")?,
            })
        })
        .as_ref()
        .map_err(String::as_str)
}

struct Pipeline {
    shapes_vs: Com,
    shapes_ps: Com,
    layout: Com,
    straight_vs: Com,
    straight_ps: Com,
    constants: Com,
    blend: Com,
    rasterizer: Com,
    scissored: Com,
    sampler: Com,
    pass_vs: Com,
    down_ps: Com,
    up_ps: Com,
    pass_constants: Com,
}

impl Pipeline {
    fn new(device: &Device) -> Option<Self> {
        let shaders = shaders().ok()?;
        Some(Self {
            shapes_vs: device.create_vertex_shader(&shaders.shapes_vs)?,
            shapes_ps: device.create_pixel_shader(&shaders.shapes_ps)?,
            layout: device.create_instance_layout(&INSTANCE_SEMANTICS, &shaders.shapes_vs)?,
            straight_vs: device.create_vertex_shader(&shaders.straight_vs)?,
            straight_ps: device.create_pixel_shader(&shaders.straight_ps)?,
            constants: device.create_constants(16)?,
            blend: device.create_over_blend()?,
            rasterizer: device.create_solid_rasterizer(false)?,
            scissored: device.create_solid_rasterizer(true)?,
            sampler: device.create_anisotropic_sampler()?,
            pass_vs: device.create_vertex_shader(&shaders.pass_vs)?,
            down_ps: device.create_pixel_shader(&shaders.down_ps)?,
            up_ps: device.create_pixel_shader(&shaders.up_ps)?,
            pass_constants: device.create_constants(16)?,
        })
    }
}

/// Another process may draw into a shared texture at any time.
struct Texture {
    view: Com,
    shared: bool,
    look: Look,
    width: f32,
    height: f32,
}

struct Slot {
    serial: u64,
    /// The serial of the last image the worker made a texture of, or failed to.
    built: u64,
    texture: Option<Texture>,
}

struct Layer {
    width: u32,
    height: u32,
    sum_target: Com,
    sum_view: Com,
    straight: Com,
    straight_target: Com,
}

impl Layer {
    fn new(device: &Device, width: u32, height: u32) -> Option<Self> {
        let bind = d3d::BIND_RENDER_TARGET | d3d::BIND_SHADER_RESOURCE;
        let sum = device.create_texture(&TextureDesc::new(width, height, d3d::RGBA16F, d3d::USAGE_DEFAULT, bind), &[])?;
        let straight = device.create_texture(&TextureDesc::new(width, height, d3d::RGBA8, d3d::USAGE_DEFAULT, bind), &[])?;
        Some(Self {
            width,
            height,
            sum_target: device.create_target(&sum)?,
            sum_view: device.create_view(&sum)?,
            straight_target: device.create_target(&straight)?,
            straight,
        })
    }
}

/// What `shapes.hlsl` reads of one prim, `INSTANCE_SEMANTICS` in order. `fade` and `ramp` make the color of a shape and
/// `style` its dashes, or the shares of an image's slices; `turn` is the cosine and sine of its angle, then an
/// ellipse's arc.
#[repr(C)]
#[derive(Clone, Copy)]
struct Instance {
    bounds: [f32; 4],
    shape: [f32; 4],
    extra: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
    fade: [f32; 4],
    ramp: [f32; 4],
    style: [f32; 4],
    turn: [f32; 4],
}

impl Default for Instance {
    fn default() -> Self {
        Self {
            bounds: [0.0; 4],
            shape: [0.0; 4],
            extra: [0.0; 4],
            color: [0.0; 4],
            params: [0.0; 4],
            fade: [0.0; 4],
            ramp: [0.0; 4],
            style: [0.0; 4],
            turn: [1.0, 0.0, 0.0, 0.0],
        }
    }
}

const INSTANCE_BYTES: u32 = std::mem::size_of::<Instance>() as u32;

const KIND_IMAGE: f32 = 0.0;
const KIND_ROUND_RECT: f32 = 1.0;
const KIND_ELLIPSE: f32 = 2.0;
const KIND_LINE: f32 = 3.0;
const KIND_TRIANGLE: f32 = 4.0;
const KIND_GLYPH: f32 = 5.0;
const KIND_BACKDROP_BOX: f32 = 6.0;
const KIND_BACKDROP_ELLIPSE: f32 = 7.0;

struct Batch {
    first: u32,
    count: u32,
    view: d3d::Raw,
}

#[derive(Default)]
struct Frame {
    layer: Option<Layer>,
    vertices: Option<Com>,
    capacity: usize,
    instances: Vec<Instance>,
    batches: Vec<Batch>,
    letters: Letters,
    /// The regions of the last composed layer not to copy: a text in them waits for its glyphs and the target holds
    /// what they showed before.
    held: Vec<bool>,
}

/// Gathering starts again: the glyph atlas grew or was emptied, so the instances made so far point at what it was.
struct Restart;

const LETTERS_FIRST: u32 = 1024;
const LETTERS_LAST: u32 = 4096;

/// The glyph bitmaps the layer draws, packed into one texture of two channels that grows to `last` pixels wide and is
/// emptied when full, at most once a layer.
struct Letters {
    texture: Option<Com>,
    view: Option<Com>,
    shelves: Option<Shelves>,
    placed: HashMap<GlyphKey, Spot>,
    emptied: bool,
    last: u32,
}

impl Default for Letters {
    fn default() -> Self {
        Self { texture: None, view: None, shelves: None, placed: HashMap::new(), emptied: false, last: LETTERS_LAST }
    }
}

/// Where a glyph's bitmap lies in the atlas, and where its top-left pixel lies from its origin; a glyph that covers no
/// pixel has no size.
#[derive(Clone, Copy)]
struct Spot {
    at: [u32; 2],
    offset: [i32; 2],
    size: [u32; 2],
}

enum Placing {
    At(Spot),
    Again,
    Skip,
}

impl Letters {
    fn size(&self) -> u32 {
        self.shelves.as_ref().map_or(0, |shelves| shelves.size().0)
    }

    fn make(device: &Device, size: u32) -> Option<(Com, Com)> {
        let texture = device.create_texture(&TextureDesc::new(size, size, d3d::RG8, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE), &[])?;
        let view = device.create_view(&texture)?;
        Some((texture, view))
    }

    fn spot(&self, key: GlyphKey) -> Option<Spot> {
        self.placed.get(&key).copied()
    }

    fn place(&mut self, device: &Device, context: &Context, key: GlyphKey, bitmap: &GlyphBitmap) -> Placing {
        if bitmap.width == 0 {
            let spot = Spot { at: [0; 2], offset: [0; 2], size: [0; 2] };
            self.placed.insert(key, spot);
            return Placing::At(spot);
        }
        if self.texture.is_none() {
            let first = LETTERS_FIRST.min(self.last);
            let Some((texture, view)) = Self::make(device, first) else { return Placing::Skip };
            (self.texture, self.view, self.shelves) = (Some(texture), Some(view), Some(Shelves::new(first, first)));
        }
        let (width, height) = (bitmap.width as u32, bitmap.height as u32);
        let Some(shelves) = self.shelves.as_mut() else { return Placing::Skip };
        let Some(at) = shelves.place(width, height) else {
            let size = self.size();
            if size < self.last && width.max(height) <= self.last {
                return if self.grow(device, context, (size * 2).min(self.last)) { Placing::Again } else { Placing::Skip };
            }
            if !self.emptied && width.max(height) <= size {
                self.placed.clear();
                self.shelves = Some(Shelves::new(size, size));
                self.emptied = true;
                return Placing::Again;
            }
            return Placing::Skip;
        };
        let Some(texture) = &self.texture else { return Placing::Skip };
        context.update_region(texture, [at[0], at[1], at[0] + width, at[1] + height], &bitmap.pixels, width * 2);
        let spot = Spot { at, offset: [bitmap.left, bitmap.top], size: [width, height] };
        self.placed.insert(key, spot);
        Placing::At(spot)
    }

    /// A texture `size` pixels wide with the glyphs placed so far where they were.
    fn grow(&mut self, device: &Device, context: &Context, size: u32) -> bool {
        let (Some((texture, view)), Some(old)) = (Self::make(device, size), &self.texture) else { return false };
        let old_size = self.size();
        context.copy_region(&texture, [0, 0], old, [0, 0, old_size, old_size]);
        (self.texture, self.view) = (Some(texture), Some(view));
        if let Some(shelves) = self.shelves.as_mut() {
            shelves.grow(size, size);
        }
        true
    }
}

// The raw views in `batches` are only read while the image table and the glyph atlas that own them stay locked.
unsafe impl Send for Frame {}

struct Gpu {
    generation: u64,
    device: Device,
    context: Context,
    pipeline: OnceLock<Pipeline>,
    /// The pipeline could not be built, or no worker runs to build it.
    failed: AtomicBool,
    images: Mutex<HashMap<ImageKey, Slot>>,
    serial: AtomicU64,
    changes: AtomicU64,
    frame: Mutex<Frame>,
    /// The last layer left out a text whose glyphs were not rasterized yet.
    waiting: AtomicBool,
    glass: Mutex<glass::Glass>,
}

impl Gpu {
    fn new(device: Device) -> Option<Arc<Self>> {
        let context = device.immediate_context()?;
        let gpu = Arc::new(Self {
            generation: GENERATION.fetch_add(1, Relaxed) + 1,
            device,
            context,
            pipeline: OnceLock::new(),
            failed: AtomicBool::new(false),
            images: Mutex::new(HashMap::new()),
            serial: AtomicU64::new(0),
            changes: AtomicU64::new(0),
            frame: Mutex::new(Frame::default()),
            waiting: AtomicBool::new(false),
            glass: Mutex::new(glass::Glass::default()),
        });
        if !work(Job::Pipeline(Arc::downgrade(&gpu))) {
            gpu.failed.store(true, Relaxed);
        }
        Some(gpu)
    }

    #[cfg(test)]
    fn ready(&self) -> bool {
        self.pipeline.get().is_some()
    }

    fn set_image(self: &Arc<Self>, key: ImageKey, width: u32, height: u32, pixels: Pixels, look: Look) -> bool {
        if width == 0 || height == 0 || (*pixels).as_ref().len() != width as usize * height as usize * 4 {
            return false;
        }
        let serial = self.serial.fetch_add(1, Relaxed) + 1;
        lock(&self.images).entry(key).or_insert(Slot { serial, built: 0, texture: None }).serial = serial;
        work(Job::Image { gpu: Arc::downgrade(self), key, serial, width, height, pixels, look });
        true
    }

    fn wants(&self, key: ImageKey, serial: u64) -> bool {
        lock(&self.images).get(&key).is_some_and(|slot| slot.serial == serial)
    }

    /// The texture holds premultiplied colors whatever the image's look; a nearest image has one level, which the
    /// shader reads texel by texel.
    fn upload(&self, key: ImageKey, serial: u64, width: u32, height: u32, pixels: Pixels, look: Look) {
        if !self.wants(key, serial) {
            return;
        }
        let levels = mips::levels(width, height, (*pixels).as_ref(), mips::Levels { premultiplied: look.premultiplied, all: !look.nearest });
        let view = levels.and_then(|levels| {
            drop(pixels);
            let initial: Vec<SubresourceData> =
                levels.iter().map(|level| SubresourceData { pixels: level.pixels.as_ptr().cast(), pitch: level.width * 4, slice_pitch: 0 }).collect();
            let desc = TextureDesc {
                mip_levels: levels.len() as u32,
                ..TextureDesc::new(width, height, d3d::RGBA8, d3d::USAGE_IMMUTABLE, d3d::BIND_SHADER_RESOURCE)
            };
            self.device.create_texture(&desc, &initial).and_then(|texture| self.device.create_view(&texture))
        });
        // An image the memory or the device cannot hold draws nothing, rather than the one it replaces.
        if let Some(slot) = lock(&self.images).get_mut(&key).filter(|slot| slot.serial == serial) {
            let look = Look { premultiplied: true, ..look };
            slot.texture = view.map(|view| Texture { view, shared: false, look, width: width as f32, height: height as f32 });
            slot.built = serial;
            self.changed();
        }
    }

    fn changed(&self) {
        self.changes.fetch_add(1, Relaxed);
    }

    fn open_shared(&self, key: ImageKey, handle: HANDLE, look: Look) -> bool {
        let Some(texture) = self.device.open_shared(handle) else { return false };
        let desc = texture.texture_desc();
        let Some(view) = self.device.create_view(&texture) else { return false };
        let serial = self.serial.fetch_add(1, Relaxed) + 1;
        let texture = Texture { view, shared: true, look, width: desc.width as f32, height: desc.height as f32 };
        lock(&self.images).insert(key, Slot { serial, built: serial, texture: Some(texture) });
        self.changed();
        true
    }

    #[cfg(test)]
    fn has_image(&self, key: ImageKey) -> bool {
        lock(&self.images).get(&key).is_some_and(|slot| slot.texture.is_some())
    }

    fn remove_image(&self, key: ImageKey) {
        lock(&self.images).remove(&key);
        self.changed();
    }

    fn remove_owner(&self, owner: usize) {
        lock(&self.images).retain(|key, _| key.0 != owner);
        self.changed();
    }

    fn compose(&self, width: u32, height: u32, prims: &[Prim], regions: &[[u32; 4]], kept: &[bool]) -> bool {
        self.compose_over(&self.context, width, height, prims, regions, kept, &[std::ptr::null_mut(); glass::LEVELS + 1])
    }

    /// Composes as [`compose`] does, the backdrops of each blur level from `backdrops` (none where it is null).
    #[allow(clippy::too_many_arguments)]
    fn compose_over(
        &self,
        context: &Context,
        width: u32,
        height: u32,
        prims: &[Prim],
        regions: &[[u32; 4]],
        kept: &[bool],
        backdrops: &[d3d::Raw; glass::LEVELS + 1],
    ) -> bool {
        let Some(pipeline) = self.pipeline.get() else { return false };
        if width == 0 || height == 0 {
            return false;
        }
        let mut frame = lock(&self.frame);
        let frame = &mut *frame;
        if frame.layer.as_ref().is_none_or(|layer| (layer.width, layer.height) != (width, height)) {
            frame.layer = Layer::new(&self.device, width, height);
        }
        let Some(layer) = &frame.layer else { return false };
        let images = lock(&self.images);
        frame.letters.emptied = false;
        let area = [0.0, 0.0, width as f32, height as f32];
        let mut gathering = Gathering {
            device: &self.device,
            context,
            letters: &mut frame.letters,
            area,
            waiting: false,
            made: Vec::new(),
            backdrops,
            region: 0,
            missing: Vec::new(),
        };
        let gathered = (0..4).any(|_| gather(prims, &images, &mut frame.instances, &mut frame.batches, &mut gathering).is_ok());
        if !gathered {
            frame.instances.clear();
            frame.batches.clear();
        }
        self.waiting.store(gathering.waiting, Relaxed);
        frame.held.clear();
        frame.held.resize(regions.len(), false);
        for region in gathering.missing {
            if kept.get(region).copied().unwrap_or(false) {
                frame.held[region] = true;
            }
        }
        if frame.capacity < frame.instances.len() || frame.vertices.is_none() {
            let capacity = frame.instances.len().next_power_of_two().max(256);
            frame.vertices = self.device.create_dynamic_vertices(capacity as u32 * INSTANCE_BYTES);
            frame.capacity = capacity;
        }
        let Some(vertices) = &frame.vertices else { return false };
        let Some(mapped) = context.map(vertices, d3d::MAP_WRITE_DISCARD) else { return false };
        unsafe { std::ptr::copy_nonoverlapping(frame.instances.as_ptr(), mapped.data.cast::<Instance>(), frame.instances.len()) };
        context.unmap(vertices);

        let saved = context.save();
        let viewport = Viewport { width: width as f32, height: height as f32, max_depth: 1.0, ..Viewport::default() };
        context.update_subresource(&pipeline.constants, &[width as f32, height as f32, 0.0, 0.0]);
        context.om_set_render_targets(&[layer.sum_target.raw()], std::ptr::null_mut());
        context.rs_set_viewports(&[viewport]);
        context.rs_set_state(pipeline.rasterizer.raw());
        context.om_set_blend_state(pipeline.blend.raw(), &[0.0; 4], u32::MAX);
        context.ia_set_input_layout(pipeline.layout.raw());
        context.ia_set_topology(d3d::TRIANGLE_STRIP);
        context.ia_set_vertex_buffer(vertices.raw(), INSTANCE_BYTES, 0);
        context.vs_set_shader(pipeline.shapes_vs.raw());
        context.gs_set_shader(std::ptr::null_mut());
        context.ps_set_shader(pipeline.shapes_ps.raw());
        context.vs_set_constant_buffers(&[pipeline.constants.raw()]);
        context.ps_set_samplers(&[pipeline.sampler.raw()]);
        context.clear_render_target(&layer.sum_target, &[0.0; 4]);
        for batch in frame.batches.iter().filter(|batch| batch.count > 0) {
            context.ps_set_shader_resources(&[batch.view]);
            context.draw_instanced(4, batch.count, batch.first);
        }
        drop(images);

        let union = regions.iter().fold([u32::MAX, u32::MAX, 0, 0], |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
        context.rs_set_state(pipeline.scissored.raw());
        context.rs_set_scissor_rects(&[union.map(|edge| edge.min(i32::MAX as u32) as i32)]);
        context.om_set_render_targets(&[layer.straight_target.raw()], std::ptr::null_mut());
        context.om_set_blend_state(std::ptr::null_mut(), &[0.0; 4], u32::MAX);
        context.ia_set_input_layout(std::ptr::null_mut());
        context.ia_set_topology(d3d::TRIANGLE_LIST);
        context.vs_set_shader(pipeline.straight_vs.raw());
        context.ps_set_shader(pipeline.straight_ps.raw());
        context.ps_set_shader_resources(&[layer.sum_view.raw()]);
        context.draw(3);
        context.restore(saved);
        true
    }

    fn capture_created<R>(&self, width: u32, height: u32, make: impl FnOnce() -> R) -> (R, Option<GameTexture>) {
        let Some(capture) = patch::Capture::begin(&self.device) else { return (make(), None) };
        let made = make();
        let fits = |desc: &TextureDesc| {
            (desc.width, desc.height, desc.format, desc.mip_levels, desc.array_size, desc.sample_count, desc.usage)
                == (width, height, d3d::RGBA8, 1, 1, 1, d3d::USAGE_DEFAULT)
                && desc.bind & d3d::BIND_SHADER_RESOURCE != 0
        };
        let texture = capture.finish().filter(|texture| fits(&texture.texture_desc())).map(|texture| GameTexture { texture, width, height });
        (made, texture)
    }

    fn copy_into(&self, target: &GameTexture, regions: &[[u32; 4]]) -> bool {
        self.copy_into_on(&self.context, target, regions)
    }

    fn copy_into_on(&self, context: &Context, target: &GameTexture, regions: &[[u32; 4]]) -> bool {
        let frame = lock(&self.frame);
        let Some(layer) = frame.layer.as_ref().filter(|layer| (layer.width, layer.height) == (target.width, target.height)) else { return false };
        for (at, region) in regions.iter().enumerate() {
            if frame.held.get(at).copied().unwrap_or(false) {
                continue;
            }
            let region = [region[0], region[1], region[2].min(layer.width), region[3].min(layer.height)];
            if region[0] < region[2] && region[1] < region[3] {
                context.copy_region(&target.texture, [region[0], region[1]], &layer.straight, region);
            }
        }
        true
    }
}

/// What gathering writes into besides the instances: the device's glyph atlas, and whether a text waits for its glyphs;
/// with the layer's pixels, outside which no glyph is rasterized.
struct Gathering<'a> {
    device: &'a Device,
    context: &'a Context,
    letters: &'a mut Letters,
    area: [f32; 4],
    waiting: bool,
    made: Vec<Instance>,
    backdrops: &'a [d3d::Raw; glass::LEVELS + 1],
    /// The region the prims gathered now lie in: the `Clip(None)`s before them.
    region: usize,
    /// The regions a text was left out of.
    missing: Vec<usize>,
}

/// Instances for `prims` with the images and glyphs they name, each cut to the clip before it; a batch ends where an
/// image or a glyph needs another texture than the one its batch has bound. Shapes sample nothing and join any batch.
fn gather(
    prims: &[Prim],
    images: &HashMap<ImageKey, Slot>,
    instances: &mut Vec<Instance>,
    batches: &mut Vec<Batch>,
    gathering: &mut Gathering,
) -> Result<(), Restart> {
    instances.clear();
    batches.clear();
    batches.push(Batch { first: 0, count: 0, view: std::ptr::null_mut() });
    gathering.region = 0;
    gathering.missing.clear();
    gathering.waiting = false;
    let mut clip = None;
    for prim in prims {
        match *prim {
            Prim::Clip(None) => {
                clip = None;
                gathering.region += 1;
            }
            Prim::Clip(rect) => clip = rect.map(ordered),
            Prim::Image { image, source, target, color, turn, slice } => {
                let Some(texture) = images.get(&image).and_then(|slot| slot.texture.as_ref()) else { continue };
                let flag = |on: bool| f32::from(u8::from(on));
                let params = [KIND_IMAGE, flag(texture.look.premultiplied), flag(texture.look.nearest), 0.0];
                let instance = Instance {
                    bounds: grown(turned(ordered(target), turn), 1.0),
                    shape: uv(source, texture),
                    extra: target,
                    color,
                    params,
                    fade: color,
                    style: slices(source, target, slice, texture),
                    turn: [turn.cos(), turn.sin(), 0.0, 0.0],
                    ..Instance::default()
                };
                push(instances, batches, clip, texture.view.raw(), instance);
            }
            Prim::Text(ref text) => glyphs(text, clip, instances, batches, gathering)?,
            Prim::Backdrop { rect, radius, feather, turn, round, blur, darken, desaturate, at } => {
                let view = gathering.backdrops[glass::level(blur)];
                if view.is_null() {
                    continue;
                }
                let rect = ordered(rect);
                let size = [gathering.area[2].max(1.0), gathering.area[3].max(1.0)];
                let instance = Instance {
                    bounds: grown(turned(rect, turn), feather * 1.5 + 1.0),
                    shape: [0.0, 0.0, 1.0 / size[0], 1.0 / size[1]],
                    extra: rect,
                    params: [if round { KIND_BACKDROP_ELLIPSE } else { KIND_BACKDROP_BOX }, radius, darken, feather],
                    style: [at[0], at[1], desaturate, 0.0],
                    turn: [turn.cos(), turn.sin(), 0.0, 0.0],
                    ..Instance::default()
                };
                push(instances, batches, clip, view, instance);
            }
            _ => {
                if let Some(instance) = shape(prim) {
                    push(instances, batches, clip, std::ptr::null_mut(), instance);
                }
            }
        }
    }
    Ok(())
}

fn push(instances: &mut Vec<Instance>, batches: &mut Vec<Batch>, clip: Option<[f32; 4]>, view: d3d::Raw, mut instance: Instance) {
    if let Some(clip) = clip {
        let [left, top, right, bottom] = instance.bounds;
        instance.bounds = [left.max(clip[0]), top.max(clip[1]), right.min(clip[2]), bottom.min(clip[3])];
        if instance.bounds[0] >= instance.bounds[2] || instance.bounds[1] >= instance.bounds[3] {
            return;
        }
    }
    let open = batches.last_mut().expect("a batch is open");
    if !view.is_null() && !open.view.is_null() && open.view != view {
        let first = instances.len() as u32;
        batches.push(Batch { first, count: 0, view });
    } else if !view.is_null() {
        open.view = view;
    }
    batches.last_mut().expect("a batch is open").count += 1;
    instances.push(instance);
}

/// The instances of a text: its shadow, its outline and its glyphs, each a pass over all of its glyphs so that no
/// glyph's outline covers its neighbor. Only the glyphs that may show in the layer and its clip are taken; a text one of
/// whose glyphs is not rasterized yet is left out whole, and its glyphs are asked for.
fn glyphs(
    text: &TextPrim,
    clip: Option<[f32; 4]>,
    instances: &mut Vec<Instance>,
    batches: &mut Vec<Batch>,
    gathering: &mut Gathering,
) -> Result<(), Restart> {
    let passes = font::passes(text.outline, text.outline_color, text.shadow.map(|shadow| (shadow.offset, shadow.sigma, shadow.color)));
    let (sin, cos) = text.turn.sin_cos();
    let pivot = text.origin;
    let area = clip.map_or(gathering.area, |clip| {
        let area = gathering.area;
        [area[0].max(clip[0]), area[1].max(clip[1]), area[2].min(clip[2]), area[3].min(clip[3])]
    });
    let mut made = std::mem::take(&mut gathering.made);
    made.clear();
    let mut missing = false;
    for (offset, growth, color) in passes {
        let origin = [text.origin[0] + offset[0], text.origin[1] + offset[1]];
        for (placed, em, at) in font::glyph_points(&text.layout, origin, text.scale) {
            let raster = font::raster(em, growth);
            let reach = font::glyph_reach(em, &raster, at);
            let reach = if text.turn == 0.0 { reach } else { font::turned_about(reach, pivot, sin, cos) };
            if reach[0] >= area[2] || reach[1] >= area[3] || reach[2] <= area[0] || reach[3] <= area[1] {
                continue;
            }
            let (key, point) = font::glyph_key(placed, &raster, at);
            let (spot, point) = match gathering.letters.spot(key) {
                Some(spot) => (spot, point),
                None => match font::ready(key) {
                    Some(bitmap) => match gathering.letters.place(gathering.device, gathering.context, key, &bitmap) {
                        Placing::At(spot) => (spot, point),
                        Placing::Again => {
                            gathering.made = made;
                            return Err(Restart);
                        }
                        Placing::Skip => continue,
                    },
                    None => {
                        font::want(key);
                        gathering.waiting = true;
                        let near = font::glyph_keys_near(key, point).find_map(|(near, point)| Some((gathering.letters.spot(near)?, point)));
                        match near {
                            Some(near) => near,
                            None => {
                                missing = true;
                                continue;
                            }
                        }
                    }
                },
            };
            if missing || spot.size[0] == 0 {
                continue;
            }
            let size = gathering.letters.size() as f32;
            let color = color.unwrap_or_else(|| text.inks.get(usize::from(placed.pen)).copied().unwrap_or([0.0; 4]));
            let [at, [width, height]] = [spot.at, spot.size].map(|pair| pair.map(|value| value as f32));
            let texels = [at[0], at[1], at[0] + width, at[1] + height];
            let magnify = raster.magnify;
            let (left, top) = (point[0] + spot.offset[0] as f32 * magnify, point[1] + spot.offset[1] as f32 * magnify);
            let rect = [left, top, left + width * magnify, top + height * magnify];
            let bounds = if text.turn == 0.0 { rect } else { grown(font::turned_about(rect, pivot, sin, cos), 1.0) };
            let grown = raster.grown;
            made.push(Instance {
                bounds,
                shape: texels.map(|texel| texel / size),
                extra: rect,
                color,
                params: [
                    KIND_GLYPH,
                    f32::from(u8::from(grown.is_some())),
                    grown.map_or(0.0, |grown| grown.width),
                    grown.map_or(0.0, |grown| grown.sigma),
                ],
                style: [f32::from(raster.spread), magnify, 0.0, 0.0],
                turn: [cos, sin, pivot[0], pivot[1]],
                ..Instance::default()
            });
        }
    }
    if missing {
        gathering.missing.push(gathering.region);
    } else if let Some(view) = gathering.letters.view.as_ref() {
        for instance in made.drain(..) {
            push(instances, batches, clip, view.raw(), instance);
        }
    }
    gathering.made = made;
    Ok(())
}

fn uv(source: Option<[f32; 4]>, texture: &Texture) -> [f32; 4] {
    let [left, top, right, bottom] = source.unwrap_or([0.0, 0.0, texture.width, texture.height]);
    let u = |x: f32| x.clamp(0.0, texture.width) / texture.width;
    let v = |y: f32| y.clamp(0.0, texture.height) / texture.height;
    [u(left), v(top), u(right), v(bottom)]
}

/// The shares of the target and of the source each slice of an image takes along x and y; all 0 without slices.
fn slices(source: Option<[f32; 4]>, target: [f32; 4], [texels, width, height]: [f32; 3], texture: &Texture) -> [f32; 4] {
    if texels <= 0.0 {
        return [0.0; 4];
    }
    let [left, top, right, bottom] = source.unwrap_or([0.0, 0.0, texture.width, texture.height]);
    let share = |part: f32, whole: f32| if whole > 0.0 { (part / whole).min(0.5) } else { 0.0 };
    [
        share(width, (target[2] - target[0]).abs()),
        share(height, (target[3] - target[1]).abs()),
        share(texels, (right - left).abs()),
        share(texels, (bottom - top).abs()),
    ]
}

/// The instance of a shape; `None` for a triangle of no area, which covers nothing.
fn shape(prim: &Prim) -> Option<Instance> {
    let painted = |paint: Paint| Instance { color: paint.color, fade: paint.fade, ramp: paint.ramp, ..Instance::default() };
    let dashed = |dash: Dash| [dash.on, dash.period, dash.phase, 0.0];
    Some(match *prim {
        Prim::RoundRect { rect, radius, stroke, feather, turn, paint, dash } => {
            let rect = ordered(rect);
            Instance {
                bounds: grown(turned(rect, turn), feather * 1.5 + 1.0),
                extra: rect,
                params: [KIND_ROUND_RECT, radius, stroke, feather],
                style: dashed(dash),
                turn: [turn.cos(), turn.sin(), 0.0, 0.0],
                ..painted(paint)
            }
        }
        Prim::Ellipse { rect, stroke, feather, arc, paint, dash } => {
            let rect = ordered(rect);
            Instance {
                bounds: grown(rect, feather * 1.5 + 1.0),
                extra: rect,
                params: [KIND_ELLIPSE, 0.0, stroke, feather],
                style: dashed(dash),
                turn: [1.0, 0.0, arc[0], arc[1]],
                ..painted(paint)
            }
        }
        Prim::Line { from, to, width, paint, dash } => Instance {
            bounds: grown(ordered([from[0], from[1], to[0], to[1]]), width * 0.5 + 1.0),
            shape: [from[0], from[1], to[0], to[1]],
            params: [KIND_LINE, width, 0.0, 0.0],
            style: dashed(dash),
            ..painted(paint)
        },
        Prim::Triangle { points: [a, b, c], paint } => {
            if (b[0] - a[0]) * (c[1] - a[1]) == (b[1] - a[1]) * (c[0] - a[0]) {
                return None;
            }
            let (xs, ys) = ([a[0], b[0], c[0]], [a[1], b[1], c[1]]);
            let low = |values: [f32; 3]| values.into_iter().fold(f32::INFINITY, f32::min);
            let high = |values: [f32; 3]| values.into_iter().fold(f32::NEG_INFINITY, f32::max);
            Instance {
                bounds: grown([low(xs), low(ys), high(xs), high(ys)], 1.0),
                shape: [a[0], a[1], b[0], b[1]],
                extra: [c[0], c[1], 0.0, 0.0],
                params: [KIND_TRIANGLE, 0.0, 0.0, 0.0],
                ..painted(paint)
            }
        }
        Prim::Image { .. } | Prim::Text(_) | Prim::Clip(_) | Prim::Backdrop { .. } => return None,
    })
}

fn ordered([x0, y0, x1, y1]: [f32; 4]) -> [f32; 4] {
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

/// The bounds of an ordered rectangle turned by `turn` around its middle.
fn turned(rect: [f32; 4], turn: f32) -> [f32; 4] {
    if turn == 0.0 {
        return rect;
    }
    let (sin, cos) = turn.sin_cos();
    let (center, half) = ([(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5], [(rect[2] - rect[0]) * 0.5, (rect[3] - rect[1]) * 0.5]);
    let reach = [half[0] * cos.abs() + half[1] * sin.abs(), half[0] * sin.abs() + half[1] * cos.abs()];
    [center[0] - reach[0], center[1] - reach[1], center[0] + reach[0], center[1] + reach[1]]
}

fn grown([x0, y0, x1, y1]: [f32; 4], by: f32) -> [f32; 4] {
    [x0 - by, y0 - by, x1 + by, y1 + by]
}

type Pixels = Box<dyn AsRef<[u8]> + Send>;

enum Job {
    Pipeline(Weak<Gpu>),
    Image { gpu: Weak<Gpu>, key: ImageKey, serial: u64, width: u32, height: u32, pixels: Pixels, look: Look },
}

/// False when no worker runs to take `job`.
fn work(job: Job) -> bool {
    static WORKER: OnceLock<Option<Sender<Job>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (sender, receiver) = channel::<Job>();
        std::thread::Builder::new()
            .name("bwrapi-gpu".to_owned())
            .spawn(move || {
                for job in receiver {
                    match job {
                        Job::Pipeline(gpu) => {
                            if let Some(gpu) = gpu.upgrade() {
                                match Pipeline::new(&gpu.device) {
                                    Some(pipeline) => drop(gpu.pipeline.set(pipeline)),
                                    None => gpu.failed.store(true, Relaxed),
                                }
                            }
                        }
                        Job::Image { gpu, key, serial, width, height, pixels, look } => {
                            if let Some(gpu) = gpu.upgrade() {
                                gpu.upload(key, serial, width, height, pixels, look);
                            }
                        }
                    }
                }
            })
            .ok()
            .map(|_| sender)
    });
    worker.as_ref().is_some_and(|sender| sender.send(job).is_ok())
}
