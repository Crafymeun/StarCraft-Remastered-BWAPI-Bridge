use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bwrapi_layout::function::Convention;
use bwrapi_layout::{render_target, FontLayout, Layout, RenderLayout};
use bwrapi_layout::{Entry, Thiscall};
use bwrapi_memory::{GameThreadReads, InProcessMemory, ProcessMemory, ProcessMemoryExt};

use crate::bitmap::{self, Canvas, Rect};
use crate::slots::{read_word, write_word, VtableCopy};
use crate::{gpu, hook};

use super::atlas::Atlas;
use super::filter::{filter_pixels, filter_size, Filter};

use super::letters::LetterPages;

use super::{
    current_filter, lock, motion, placed, show_pixels, taken_lists, Depth, DrawError, Font, FontColors, GameColors, Palette, GENERATION, PLACED,
    RENDER_HD, RENDER_SIZE, SHAPES,
};

mod lent_sort;
use super::images::{Device, IMAGES};
use super::mesh::{Ink, Mesh, Vertex};
use super::picture::{Picture, Scene};
use super::space::{Space, View};
use super::text::{measure, Glyph, Glyphs};
use lent_sort::LENT_SORT;

/// Whether a list holds a shape, or a shape its list left out still goes away.
fn any() -> bool {
    SHAPES.load(Ordering::Acquire) != 0 || MOVING.load(Ordering::Acquire)
}

static MOVING: AtomicBool = AtomicBool::new(false);

static FONTS: OnceLock<[Font; 4]> = OnceLock::new();

/// Until the game's bitmap fonts are read, or when they cannot be, text takes the TrueType path.
pub(crate) fn load_fonts() {
    let read = || -> Option<[Font; 4]> {
        let storage = crate::game_data()?;
        let font = |name: &str| Font::parse(&storage.read(&format!("SD/font/{name}.fnt")).ok()?);
        Some([font("font8")?, font("font10")?, font("font16")?, font("font16x")?])
    };
    if let Some(fonts) = read() {
        let _ = FONTS.set(fonts);
    }
}

impl Scene {
    fn now(view: &View, target_height: u32, fonts: bool, motion: u64) -> Self {
        let placed = PLACED.load(Ordering::Acquire);
        Self {
            generation: GENERATION.load(Ordering::Acquire),
            width: view.width as usize,
            height: view.height as usize,
            target_height,
            map: (placed & placed::MAP != 0).then_some((view.place.map, view.place.zoom.to_bits())),
            mouse: (placed & placed::MOUSE != 0).then_some(view.place.mouse),
            fonts,
            motion,
        }
    }
}

static COPY: VtableCopy<Thiscall, (usize, usize, u32, u32), usize> = VtableCopy::new();
static PICTURE: Mutex<Option<Picture>> = Mutex::new(None);
static TEXTURE: Mutex<Texture> = Mutex::new(Texture::none());
static FILTER_TEXTURE: Mutex<Texture> = Mutex::new(Texture::none());
static FILTER_PICTURE: Mutex<Option<FilterPicture>> = Mutex::new(None);
/// The texture of each atlas page, by page.
static ATLAS_TEXTURES: Mutex<Vec<Texture>> = Mutex::new(Vec::new());
/// The texture of each glyph page, by page.
static LETTER_TEXTURES: Mutex<Vec<Texture>> = Mutex::new(Vec::new());
/// The game texture of each composed sheet, by sheet.
static LAYERS: Mutex<Vec<Layer>> = Mutex::new(Vec::new());

#[cfg(test)]
mod append_tests {
    use super::*;
    use crate::anchor::{self, Frame, Unit};

    #[cfg(target_pointer_width = "64")]
    fn layout() -> &'static Layout {
        &Layout::X64
    }

    #[cfg(target_pointer_width = "32")]
    fn layout() -> &'static Layout {
        &Layout::X86
    }

    #[test]
    fn each_run_goes_to_the_target_sort_layer_and_order_of_its_place() {
        let _turn = crate::scene::WISHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let layout = layout();
        let (render, width) = (&layout.render, layout.pointer_bytes);
        let scene = render.scene.unwrap();
        let mut module = vec![0u8; render.vertices + render.index_buffer + 4 * width];
        let (mut vertex_data, mut index_data) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
        let mut queue = vec![0u8; render.queue_count + 16];
        let mut sort = vec![0u8; 16 * render.sort_entry_bytes];
        let (module_at, queue_at, sort_at) = (module.as_mut_ptr() as usize, queue.as_mut_ptr() as usize, sort.as_mut_ptr() as usize);
        let (vertices, indices) = (module_at + render.vertices, module_at + render.vertices + render.index_buffer);
        unsafe {
            write_word(vertices, vertex_data.len() / 4, width);
            write_word(vertices + 2 * width, vertex_data.as_mut_ptr() as usize, width);
            write_word(indices, index_data.len() / 2, width);
            write_word(indices + 2 * width, index_data.as_mut_ptr() as usize, width);
            std::ptr::write_unaligned(sort_at as *mut u16, scene.sprite_layer);
            std::ptr::write_unaligned((sort_at + 2) as *mut u16, 3);
            write_word(sort_at + render.sort_entry_bytes - width, queue_at, width);
            write_word(queue_at + render.queue_sort, sort_at, width);
            write_word(queue_at + render.queue_sort + width, 1, width);
            write_word(queue_at + render.queue_sort + 2 * width, 16, width);
            std::ptr::write_unaligned((queue_at + render.queue_count) as *mut u16, 1);
        }
        let unit = Unit { id: 9, collision: [10.0, 10.0, 50.0, 50.0], picture: None, orders: Some((3, 3)) };
        anchor::set_frame(Some(Frame { size: [640.0, 480.0], game: [640.0, 480.0], units: vec![unit], ..Frame::default() }));
        let mut mesh = Mesh::default();
        let quad = [Vertex::default(); 4];
        let places = [
            Depth::Console,
            Depth::Layer(bwrapi_protocol::draw::layer::CURSOR),
            Depth::Under(9),
            Depth::Over(9),
            Depth::Layer(bwrapi_protocol::draw::layer::TERRAIN),
            Depth::Under(8),
        ];
        let inks =
            [Ink::Canvas, Ink::Atlas { page: 0 }, Ink::Layer { sheet: 0 }, Ink::Layer { sheet: 1 }, Ink::Letters { page: 0 }, Ink::Atlas { page: 0 }];
        for (place, ink) in places.into_iter().zip(inks) {
            mesh.place = place;
            mesh.push(ink, quad);
        }
        let textures = Textures { canvas: 0x11, layers: &[0x22, 0x23], filter: 0, atlas: &[0x33], letters: &[0x44] };
        unsafe { append(&mesh, module_at, layout, render, queue_at, [1.0; 2], textures) };
        anchor::set_frame(None);
        let entry = |at: usize| sort_at + at * render.sort_entry_bytes;
        let read = |at: usize| unsafe {
            let command = read_word(entry(at) + render.sort_entry_bytes - width, width);
            let layer = std::ptr::read_unaligned(entry(at) as *const u16);
            let order = std::ptr::read_unaligned((entry(at) + 2) as *const u16);
            (read_u32(command + render.command.render_target), layer, order, read_word(command + render.command.textures, width))
        };
        assert_eq!(unsafe { read_word(queue_at + render.queue_sort + width, width) }, 6, "a unit whose pictures were not found is left out");
        assert_eq!(read(0).2, 7, "the game's sprite spread to leave room under and over it");
        assert_eq!(read(1), (render_target::SCREEN, render.layer, 1, 0x11));
        assert_eq!(read(2), (render_target::SCREEN, scene.cursor_over_layer, 2, 0x33));
        assert_eq!(read(3), (render_target::WORLD, scene.sprite_layer, 6, 0x22));
        assert_eq!(read(4), (render_target::WORLD, scene.sprite_layer, 8, 0x23));
        assert_eq!(read(5), (render_target::WORLD, scene.terrain_layer, 5, 0x44));
        assert_eq!(unsafe { std::ptr::read_unaligned((queue_at + render.queue_count) as *const u16) }, 6);
    }
}

/// The game texture a sheet is copied into, made while the device of `generation` was in use, and the device's
/// texture behind it. A layer made without the device's texture, the game's having failed or being of another
/// kind, leaves the atlas to draw, and is not made again for that renderer and size. Once the window changed size
/// the game fills a new texture with the pixels it was made from only when it next draws, over what was copied into
/// it at the update that made it: `fresh` until the next update.
struct Layer {
    texture: Texture,
    generation: u64,
    device: Option<gpu::GameTexture>,
    fresh: bool,
}

impl Layer {
    const fn new() -> Self {
        Self { texture: Texture::none(), generation: 0, device: None, fresh: false }
    }

    fn holds(&self, renderer: usize, size: (u32, u32), generation: u64) -> bool {
        self.made_for(renderer, size, generation) && self.device.is_some() && !self.fresh
    }

    fn made_for(&self, renderer: usize, size: (u32, u32), generation: u64) -> bool {
        let texture = &self.texture;
        texture.renderer == renderer && (texture.width, texture.height) == (size.0 as usize, size.1 as usize) && self.generation == generation
    }

    fn usable(&self, renderer: usize, size: (u32, u32), generation: u64) -> bool {
        !self.made_for(renderer, size, generation) || self.device.is_some()
    }
}

/// The renderer's texture filter: the canvas shows its pixels as they are, the atlas smooths a scaled image.
mod sampling {
    pub const NEAREST: u8 = 0;
    pub const LINEAR: u8 = 1;
}

/// The textures a mesh's inks draw from; 0 for one it has none of.
struct Textures<'a> {
    canvas: usize,
    layers: &'a [usize],
    filter: usize,
    atlas: &'a [usize],
    letters: &'a [usize],
}

/// The texture of the filter shown last; it is made again only when the filter or the window height changes.
struct FilterPicture {
    shown: Option<(Filter, (usize, usize))>,
    canvas: Canvas,
    pending: Option<Rect>,
    mesh: Mesh,
}

/// A game texture and the `sampling` it was made with.
struct Texture {
    renderer: usize,
    handle: usize,
    width: usize,
    height: usize,
    filter: u8,
}

impl Texture {
    const fn none() -> Self {
        Self { renderer: 0, handle: 0, width: 0, height: 0, filter: sampling::NEAREST }
    }
}

unsafe fn read_u32(address: usize) -> u32 {
    std::ptr::read_unaligned(address as *const u32)
}

unsafe fn read_f32(address: usize) -> f32 {
    std::ptr::read_unaligned(address as *const f32)
}

/// The renderer's vtable pointer (first field of the renderer object).
pub(crate) fn renderer_slot(memory: &InProcessMemory, layout: &Layout) -> Option<usize> {
    memory.module_pointer(layout.render.renderer, layout.pointer_bytes)
}

/// Whether the renderer carries the lists, so a new list shows on the next render.
pub(crate) fn hooked() -> bool {
    COPY.source() != 0
}

pub(crate) fn renderer_vtable(current: usize) -> usize {
    let Some((memory, layout)) = hook::game_state() else {
        return current;
    };
    let render = &layout.render;
    let handler = render_hook as *const () as usize;
    let fitted = COPY.fit(memory, layout, current, render.vtable_entries, render.render_entry, handler);
    if fitted != current {
        // A renderer the game built holds the game's own vtable, whatever address it got: no texture of an earlier one is its own.
        lock(&TEXTURE).handle = 0;
        lock(&FILTER_TEXTURE).handle = 0;
        lock(&LAYERS).clear();
        gpu::reset();
    }
    fitted
}

member_fn! {
    unsafe fn render_hook(renderer: usize, queue: usize, width: u32, height: u32) -> usize {
        if let Some((memory, layout)) = hook::game_state() {
            let _ = panic::catch_unwind(AssertUnwindSafe(|| {
                // The renderer runs inside the game's own render call on the game thread, where nothing is freed under a read.
                let _reads = unsafe { GameThreadReads::enter() };
                crate::slots::fit(&crate::slots::LAYER_UPDATE, memory, layout);
                note_screen(&layout.render, queue, width, height);
                crate::callback::invoke_render();
                let targets = crate::anchor::begin(memory, layout, width, height);
                crate::scene::apply(memory, layout, queue, width, height, targets.as_ref().map(crate::anchor::Update::frame));
                if let Some(targets) = targets {
                    crate::anchor::finish(memory, layout, targets);
                }
                let hidden = super::HIDDEN.load(Ordering::Acquire);
                if hidden != 0 {
                    unsafe { hide_parts(layout, queue, hidden) };
                }
                if super::DEVICE_WANTED.load(Ordering::Acquire) {
                    gpu::want();
                }
                draw(memory, layout, renderer, queue, width, height);
                filter(memory, layout, renderer, queue, width, height);
                gpu::shade_unexplored(crate::scene::unexplored_shade());
                crate::outside::rendered();
            }));
        }
        let result = COPY.original()(renderer, queue, width, height);
        let _ = crate::contained("renderer", || unsafe { lock(&LENT_SORT).give_back() });
        result
    }
}

/// What the game's draw commands of this update say of the screen: the size it renders at and whether it draws HD.
fn note_screen(render: &RenderLayout, queue: usize, width: u32, height: u32) {
    let size = if width == 0 || height == 0 { 0 } else { u64::from(width) << 32 | u64::from(height) };
    RENDER_SIZE.store(size, Ordering::Relaxed);
    if let Some(hd) = unsafe { queue_is_hd(render, queue) } {
        RENDER_HD.store(u8::from(hd != 0), Ordering::Relaxed);
    }
}

/// The `is_hd` of the last draw command in the queue; `None` for an empty queue.
unsafe fn queue_is_hd(render: &RenderLayout, queue: usize) -> Option<u32> {
    let count = std::ptr::read_unaligned((queue + render.queue_count) as *const u16) as usize;
    let last = count.checked_sub(1)?;
    Some(read_u32(queue + last * render.command_bytes + render.command.is_hd))
}

/// The size `text` takes in a list of `sharp` or game pixels, as that list draws it, in the font `font`.
pub(crate) fn text_size(text: &[u8], font: usize, sharp: bool) -> Result<(i32, i32), DrawError> {
    if !hook::on_game_thread() {
        return Err(DrawError::OffGameThread);
    }
    let (memory, layout) = hook::game_state().ok_or(DrawError::NoFrameHook)?;
    let window = match sharp {
        true => {
            let size = RENDER_SIZE.load(Ordering::Relaxed);
            (size != 0).then(|| (f64::from((size >> 32) as u32), f64::from(size as u32))).ok_or(DrawError::NoScreen)?
        }
        false => (0.0, 0.0),
    };
    let _reads = unsafe { GameThreadReads::enter() };
    let unit = match sharp {
        true => {
            let view = view(memory, layout, &layout.render, window).ok_or(DrawError::NoScreen)?;
            Space { view: &view, sharp, text: &[], pixels: 0 }.unit()
        }
        false => (1.0, 1.0),
    };
    let mut glyphs = GameGlyphs { module: memory.main_module().base_address, layout, fonts: &layout.fonts, heights: [None; 4], scale: 1.0 };
    let bitmap = if sharp { None } else { FONTS.get().and_then(|fonts| fonts.get(font)) };
    let (width, height) = measure(text, font, unit, bitmap, &mut glyphs);
    Ok((width.round() as i32, height.round() as i32))
}

/// Drops from the queue, before the game draws it, the game's own commands for the parts in `hidden`: the world (its
/// offscreen target) or the HUD (the screen commands above the world's layers, keeping the overlay and the cursor).
unsafe fn hide_parts(layout: &Layout, queue: usize, hidden: u32) {
    let render = &layout.render;
    let width = layout.pointer_bytes;
    let fields = &render.command;
    let sort = queue + render.queue_sort;
    let sort_data = read_word(sort, width);
    let sort_len = read_word(sort + width, width);
    if sort_data == 0 {
        return;
    }
    let world = hidden & super::HIDDEN_WORLD != 0;
    let hud = hidden & super::HIDDEN_HUD != 0;
    for i in 0..sort_len {
        let entry = sort_data + i * render.sort_entry_bytes;
        let layer = std::ptr::read_unaligned(entry as *const u16);
        let command = read_word(entry + render.sort_entry_bytes - width, width);
        if command == 0 {
            continue;
        }
        let target = read_u32(command + fields.render_target);
        let drop = match target {
            render_target::SCREEN => hud && layer >= render.hud_layer && layer != render.layer,
            render_target::WORLD => world,
            _ => false,
        };
        if drop {
            std::ptr::write_unaligned((command + fields.vertex_count) as *mut u32, 0);
            std::ptr::write_unaligned((command + fields.used_count) as *mut u32, 0);
        }
    }
}

fn draw(memory: &InProcessMemory, layout: &Layout, renderer: usize, queue: usize, target_width: u32, target_height: u32) {
    if !any() {
        return;
    }
    let render = &layout.render;
    let module = memory.main_module().base_address;
    let Some(view) = view(memory, layout, render, (f64::from(target_width), f64::from(target_height))) else {
        return;
    };
    let mut palette_bytes = [0u8; 1024];
    if memory.read_into(module + render.palette, &mut palette_bytes).is_err() {
        return;
    }
    let palette: Palette = std::array::from_fn(|index| {
        let [red, green, blue, _] = std::array::from_fn(|byte| palette_bytes[index * 4 + byte]);
        u32::from_le_bytes([red, green, blue, 0xff])
    });
    let fonts = FONTS.get();
    let mut picture = lock(&PICTURE);
    let picture = picture.get_or_insert_with(Picture::default);
    let sources = taken_lists();
    let lists = picture.motion.frame(motion::now(), &sources);
    if let Some(wanted) = picture.motion.targets() {
        crate::anchor::set_keyed(wanted);
    }
    show_pixels(&lists, &mut picture.shown_pixels);
    MOVING.store(lists.iter().any(|list| list.live.iter().any(|live| live.moving)), Ordering::Release);
    if lists.iter().any(|list| list.live.iter().zip(&list.shapes).any(|(live, shape)| live.moving && !list.quad(shape))) {
        picture.canvas_motion += 1;
    }
    let scene = Scene::now(&view, target_height, fonts.is_some(), picture.canvas_motion);
    let width = layout.pointer_bytes;
    let size = (target_width, target_height);
    let mut layers = lock(&LAYERS);
    let generation = GENERATION.load(Ordering::Acquire);
    let device = gpu::device()
        .filter(|device| layers.iter().all(|layer| layer.usable(renderer, size, *device)))
        .filter(|_| picture.fallback != Some(generation));
    picture.layered = device.is_some();
    match device {
        Some(device) => {
            picture.sent.follow(device, &lock(&IMAGES), &mut Device);
            if !picture.atlas.pages.is_empty() {
                picture.atlas = Atlas::default();
                unsafe { release_all(&mut lock(&ATLAS_TEXTURES), render, renderer, width) };
            }
            if !picture.letters.pages.is_empty() {
                picture.letters = LetterPages::default();
                unsafe { release_all(&mut lock(&LETTER_TEXTURES), render, renderer, width) };
            }
        }
        None => picture.atlas.follow(&lock(&IMAGES)),
    }
    let redraw = !picture.shows(&scene, &palette);
    if !redraw {
        for ((list, _), now) in picture.layers.iter_mut().zip(&lists) {
            *list = Arc::clone(now);
        }
    }
    if !redraw && picture.blank() {
        return;
    }
    let mut font_colors: FontColors = [[0; 8]; 24];
    if memory.read_into(module + render.font_colors, font_colors.as_flattened_mut()).is_err() {
        return;
    }
    let game = GameColors { palette: &palette, font: &font_colors };
    let scale = target_height as f32 / view.height as f32;
    let mut glyphs = GameGlyphs { module, layout, fonts: &layout.fonts, heights: [None; 4], scale };
    picture.known = layers.iter().map(|layer| device.is_some_and(|device| layer.holds(renderer, size, device))).collect();
    layers.iter_mut().for_each(|layer| layer.fresh = false);
    let changes = gpu::image_changes();
    picture.everything = changes != picture.image_changes;
    picture.image_changes = changes;
    picture.shared = gpu::shared_images();
    if redraw || picture.arrived(&mut glyphs) {
        picture.draw(scene, &view, game, fonts, &lists, &mut glyphs);
    } else {
        picture.compose(&view, game, &mut glyphs);
    }
    let mut layer_textures = Vec::new();
    if let (true, Some(device)) = (picture.layered, device) {
        let count = picture.sheets.count();
        let kept = count.min(layers.len());
        for mut layer in layers.drain(kept..) {
            unsafe { release(&mut layer.texture, render, renderer, width) };
        }
        layers.resize_with(count, Layer::new);
        layer_textures = layers.iter_mut().map(|layer| unsafe { sheet_texture(layer, render, renderer, width, size, device) }).collect();
        if layer_textures.contains(&None) {
            picture.fallback = Some(generation);
            picture.layered = false;
            picture.atlas.follow(&lock(&IMAGES));
            picture.compose(&view, game, &mut glyphs);
        } else {
            let glass: Vec<_> = (picture.work.iter().enumerate())
                .filter(|(sheet, work)| picture.sheets.glassy(*sheet) && !work.regions.is_empty())
                .filter_map(|(sheet, work)| Some((layers[sheet].device.as_ref()?, Arc::clone(&work.prims), work.regions.clone(), work.kept.clone())))
                .collect();
            let armed = !glass.is_empty() && gpu::arm_glass(glass, size.0, size.1);
            for (sheet, work) in picture.work.iter().enumerate().filter(|(_, work)| !work.regions.is_empty()) {
                if armed && picture.sheets.glassy(sheet) {
                    continue;
                }
                let composed = gpu::compose(size.0, size.1, &work.prims, &work.regions, &work.kept);
                let copied = composed.is_some() && layers[sheet].device.as_ref().is_some_and(|target| gpu::copy_into(target, &work.regions));
                if !copied || composed == Some(true) {
                    picture.sheets.forget(work);
                }
            }
        }
    }
    if picture.overflowed {
        picture.fallback = Some(generation);
    }
    if picture.mesh.quads.is_empty() {
        return;
    }
    let texture = match picture.canvas.as_ref() {
        Some(canvas) => unsafe { show(canvas, &mut picture.pending, &mut lock(&TEXTURE), render, renderer, width, sampling::NEAREST) },
        None => 0,
    };
    let layer_textures: Vec<usize> = layer_textures.into_iter().map(|texture| texture.unwrap_or(0)).collect();
    let mut pages = lock(&ATLAS_TEXTURES);
    pages.resize_with(picture.atlas.pages.len(), Texture::none);
    let used = |page: usize| picture.mesh.runs.iter().any(|run| run.ink == Ink::Atlas { page });
    let atlas: Vec<usize> = (picture.atlas.pages.iter_mut().zip(pages.iter_mut()).enumerate())
        .map(|(index, (page, texture))| match used(index) {
            true => {
                let filter = if page.nearest { sampling::NEAREST } else { sampling::LINEAR };
                unsafe { show(&page.canvas, &mut page.pending, texture, render, renderer, width, filter) }
            }
            false => 0,
        })
        .collect();
    let mut letter_textures = lock(&LETTER_TEXTURES);
    letter_textures.resize_with(picture.letters.pages.len(), Texture::none);
    let drawn = |page: usize| picture.mesh.runs.iter().any(|run| run.ink == Ink::Letters { page });
    let letters: Vec<usize> = (picture.letters.pages.iter_mut().zip(letter_textures.iter_mut()).enumerate())
        .map(|(index, ((page, _), texture))| match drawn(index) {
            true => unsafe { show(&page.canvas, &mut page.pending, texture, render, renderer, width, sampling::LINEAR) },
            false => 0,
        })
        .collect();
    let target = [1.0 / target_width.max(1) as f32, 1.0 / target_height.max(1) as f32];
    let textures = Textures { canvas: texture, layers: &layer_textures, filter: 0, atlas: &atlas, letters: &letters };
    unsafe { append(&picture.mesh, module, layout, render, queue, target, textures) };
}

/// The game texture of a sheet, made the first time for this renderer, size and device; `None` when the device's
/// texture behind it could not be had.
unsafe fn sheet_texture(layer: &mut Layer, render: &RenderLayout, renderer: usize, width: usize, size: (u32, u32), generation: u64) -> Option<usize> {
    if !layer.made_for(renderer, size, generation) {
        release(&mut layer.texture, render, renderer, width);
        let mut blank = Vec::new();
        let bytes = size.0 as usize * size.1 as usize * 4;
        let (handle, device) = match blank.try_reserve_exact(bytes) {
            Ok(()) => {
                blank.resize(bytes, 0u8);
                let create = renderer_entry(render.create_texture_entry, width);
                gpu::capture_created(size.0, size.1, || create(renderer, 0, blank.as_ptr().cast(), bytes, size.0, size.1, sampling::NEAREST, 0))
            }
            Err(_) => (0, None),
        };
        let device = device.filter(|_| handle != 0);
        *layer = Layer {
            texture: Texture { renderer, handle, width: size.0 as usize, height: size.1 as usize, filter: sampling::NEAREST },
            generation,
            device,
            fresh: true,
        };
    }
    layer.device.as_ref().map(|_| layer.texture.handle)
}

/// Releases `texture` when it is one of `renderer`'s.
unsafe fn release(texture: &mut Texture, render: &RenderLayout, renderer: usize, width: usize) {
    if texture.handle != 0 && texture.renderer == renderer {
        renderer_entry(render.release_texture_entry, width)(renderer, &mut texture.handle);
    }
    texture.handle = 0;
}

/// Releases the textures of `renderer` among `textures` and forgets them all.
unsafe fn release_all(textures: &mut Vec<Texture>, render: &RenderLayout, renderer: usize, width: usize) {
    for texture in textures.iter_mut().filter(|texture| texture.handle != 0 && texture.renderer == renderer) {
        renderer_entry(render.release_texture_entry, width)(renderer, &mut texture.handle);
    }
    textures.clear();
}

/// One full-screen quad over everything the game and the lists drew, on the lists' sort layer and after them.
fn filter(memory: &InProcessMemory, layout: &Layout, renderer: usize, queue: usize, target_width: u32, target_height: u32) {
    let Some(filter) = current_filter() else {
        return;
    };
    let render = &layout.render;
    let size = filter_size(filter.kind, target_height);
    let mut guard = lock(&FILTER_PICTURE);
    let picture = guard.get_or_insert_with(|| {
        let mut mesh = Mesh::default();
        mesh.filter();
        FilterPicture { shown: None, canvas: Canvas::new(0, 0), pending: None, mesh }
    });
    if picture.shown != Some((filter, size)) {
        if (picture.canvas.width(), picture.canvas.height()) != size {
            picture.canvas.resize(size.0, size.1);
        }
        let pixels = filter_pixels(&filter, size);
        for (at, pixel) in pixels.into_iter().enumerate() {
            picture.canvas.plot((at % size.0) as i64, (at / size.0) as i64, pixel);
        }
        picture.pending = Some(Rect { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 });
        picture.shown = Some((filter, size));
    }
    let texture =
        unsafe { show(&picture.canvas, &mut picture.pending, &mut lock(&FILTER_TEXTURE), render, renderer, layout.pointer_bytes, sampling::NEAREST) };
    let target = [1.0 / target_width.max(1) as f32, 1.0 / target_height.max(1) as f32];
    let module = memory.main_module().base_address;
    unsafe {
        append(&picture.mesh, module, layout, render, queue, target, Textures { canvas: 0, layers: &[], filter: texture, atlas: &[], letters: &[] })
    };
}

fn view(memory: &InProcessMemory, layout: &Layout, render: &RenderLayout, window: (f64, f64)) -> Option<View> {
    let module = memory.main_module();
    let width = memory.module_u32(layout.scalars.game_screen_offset).ok()?;
    let screen = module.range_address(layout.scalars.screen_position_offset, 8)?;
    let map = (memory.u32_at(screen).ok()? as i32, memory.u32_at(screen + 4).ok()? as i32);
    let mouse = layout.mouse;
    let mouse = (|| {
        let cell = memory.module_pointer(mouse.pointer, layout.pointer_bytes)?;
        let base = memory.pointer_at(cell, layout.pointer_bytes)?;
        Some((memory.u32_at(base + mouse.offset).ok()? as i32, memory.u32_at(base + mouse.offset + 4).ok()? as i32))
    })()
    .unwrap_or((0, 0));
    let zoom = memory.module_u32(layout.scalars.game_screen_zoom_offset).map_or(1.0, f32::from_bits);
    let zoom = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
    let height = f64::from(render.screen_height);
    // The menus have no game screen and are drawn on the 4:3 screen the game scales to the window.
    let width = if width != 0 { bwrapi_engine::decode::scalars::game_screen_width(width, zoom) } else { height * 4.0 / 3.0 };
    Some(View { width, height, window, place: bitmap::View { map, mouse, zoom }, targets: crate::anchor::frame() })
}

/// The game's own function at `entry` of the renderer's vtable.
unsafe fn renderer_entry<C: Convention<A, R>, A, R>(entry: Entry<C, A, R>, width: usize) -> C::Pointer {
    entry.at(read_word(COPY.source() + entry.index * width, width))
}

unsafe fn show(
    canvas: &Canvas,
    pending: &mut Option<Rect>,
    texture: &mut Texture,
    render: &RenderLayout,
    renderer: usize,
    width: usize,
    filter: u8,
) -> usize {
    let size = (canvas.width(), canvas.height());
    let pixels = canvas.pixels();
    let own = texture.handle != 0 && texture.renderer == renderer;
    if own && (texture.width, texture.height) == size && texture.filter == filter {
        if let Some(rect) = pending.take() {
            let update = renderer_entry(render.update_texture_entry, width);
            let first = rect.top as usize * size.0 + rect.left as usize;
            let (w, h) = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
            let at = pixels[first..].as_ptr().cast::<u8>();
            update(renderer, texture.handle, rect.left as u32, rect.top as u32, w, h, at, size.0 as u32, 0, filter, 0);
        }
        return texture.handle;
    }
    if own {
        renderer_entry(render.release_texture_entry, width)(renderer, &mut texture.handle);
    }
    let create = renderer_entry(render.create_texture_entry, width);
    let handle = create(renderer, 0, pixels.as_ptr().cast(), std::mem::size_of_val(pixels), size.0 as u32, size.1 as u32, filter, 0);
    *texture = Texture { renderer, handle, width: size.0, height: size.1, filter };
    *pending = None;
    handle
}

struct GameGlyphs<'a> {
    module: usize,
    layout: &'a Layout,
    fonts: &'a FontLayout,
    heights: [Option<f32>; 4],
    scale: f32,
}

impl GameGlyphs<'_> {
    fn font(&self, fonts: &FontLayout, font: usize) -> Option<usize> {
        if font >= fonts.count {
            return None;
        }
        let at = self.module + fonts.table + font * self.layout.pointer_bytes;
        Some(unsafe { read_word(at, self.layout.pointer_bytes) }).filter(|font| *font != 0)
    }

    unsafe fn find(&self, fonts: &FontLayout, set: usize, character: u32) -> Option<usize> {
        let width = self.layout.pointer_bytes;
        let mut node = read_word(set + fonts.glyph_tree, width);
        // A balanced tree of every Unicode character is shallower.
        for _ in 0..64 {
            if node == 0 {
                return None;
            }
            let key = read_u32(node + fonts.node_key);
            if key == character {
                return Some(node + fonts.node_glyph);
            }
            node = read_word(node + if character < key { fonts.node_left } else { fonts.node_right }, width);
        }
        None
    }
}

impl Glyphs for GameGlyphs<'_> {
    fn glyph(&mut self, font: usize, character: char) -> Option<Glyph> {
        let fonts = self.fonts;
        let set = unsafe { read_word(self.font(fonts, font)? + fonts.glyph_set, self.layout.pointer_bytes) };
        if set == 0 {
            return None;
        }
        let code = character as u32;
        let record = match unsafe { self.find(fonts, set, code) } {
            Some(record) => record,
            None => {
                unsafe { fonts.cache_glyph.at(self.module)(set, code) };
                unsafe { self.find(fonts, set, code) }?
            }
        };
        let pair = |offset: usize| unsafe { [read_f32(record + offset), read_f32(record + offset + 4)] };
        Some(Glyph {
            page: unsafe { read_u32(record + fonts.glyph_page) },
            bearing: pair(fonts.glyph_bearing),
            size: pair(fonts.glyph_size),
            atlas: pair(fonts.glyph_atlas),
            advance: unsafe { read_f32(record + fonts.glyph_advance) },
        })
    }

    fn line_height(&mut self, font: usize) -> f32 {
        if let Some(height) = self.heights.get(font).copied().flatten() {
            return height;
        }
        let fonts = self.fonts;
        let height = (|| {
            let glyphs = unsafe { read_word(self.font(fonts, font)? + fonts.glyphs, self.layout.pointer_bytes) };
            (glyphs != 0).then(|| f32::from(unsafe { *((glyphs + fonts.height_byte) as *const u8) }))
        })()
        .unwrap_or(0.0);
        if let Some(slot) = self.heights.get_mut(font) {
            *slot = Some(height);
        }
        height
    }

    fn atlas_size(&self) -> f32 {
        self.fonts.atlas_size as f32
    }
    fn pixel_scale(&mut self, font: usize) -> f32 {
        let fonts = self.fonts;
        self.font(fonts, font).map(|object| unsafe { read_f32(object + fonts.outline + 4) }).filter(|scale| *scale > 0.0).unwrap_or(self.scale)
    }
}

/// Appends one command per run on the sort layer, after the game's own; what no longer fits is left out.
unsafe fn append(mesh: &Mesh, module: usize, layout: &Layout, render: &RenderLayout, queue: usize, target: [f32; 2], textures: Textures) {
    let width = layout.pointer_bytes;
    let fields = &render.command;
    let count_at = queue + render.queue_count;
    let mut count = std::ptr::read_unaligned(count_at as *const u16) as usize;
    let sort = queue + render.queue_sort;
    lock(&LENT_SORT).fit(sort, width, render.sort_entry_bytes, mesh.runs.len());
    let (sort_data, mut sort_len, sort_cap) = (read_word(sort, width), read_word(sort + width, width), read_word(sort + 2 * width, width));
    let scene = render.scene;
    let frame = crate::anchor::frame();
    let spread = match scene {
        Some(scene) if sort_data != 0 && mesh.runs.iter().any(|run| run.place.by_unit()) => {
            crate::anchor::spread_sprites(sort_data, sort_len, render.sort_entry_bytes, scene.sprite_layer)
        }
        _ => false,
    };
    let vertices = module + render.vertices;
    let vertex_capacity = read_word(vertices, width) * 4;
    let mut vertex_used = read_word(vertices + width, width);
    let vertex_data = read_word(vertices + 2 * width, width);
    let indices = vertices + render.index_buffer;
    let index_capacity = read_word(indices, width) * 2;
    let mut index_used = read_word(indices + width, width);
    let index_data = read_word(indices + 2 * width, width);
    let mut padding = 0;
    if sort_data == 0 || vertex_data == 0 || index_data == 0 {
        return;
    }
    // The game's own commands of this update tell the HD state.
    let is_hd = queue_is_hd(render, queue).unwrap_or(0);
    let stride = std::mem::size_of::<Vertex>();
    for run in &mesh.runs {
        let start = vertex_used.div_ceil(stride) * stride;
        let vertex_end = start + run.quads * 4 * stride;
        let index_end = index_used + run.quads * 12;
        if count >= render.queue_capacity || sort_len >= sort_cap || vertex_end > vertex_capacity || index_end > index_capacity {
            break;
        }
        let slot = match (run.place, scene) {
            (Depth::Console, _) => Some((render_target::SCREEN, render.layer, None)),
            (place, Some(scene)) if spread || !place.by_unit() => place.slot(&scene, render.layer, frame.as_deref()),
            _ => None,
        };
        let Some((goes_to, sort_layer, order)) = slot else { continue };
        let (texture, second, shader, constants) = match run.ink {
            Ink::Canvas => (textures.canvas, 0, render.color_shader, color_constants(target)),
            Ink::Layer { sheet } => (textures.layers.get(sheet).copied().unwrap_or(0), 0, render.color_shader, color_constants(target)),
            Ink::Filter => (textures.filter, 0, render.color_shader, color_constants(target)),
            Ink::Atlas { page } => (textures.atlas.get(page).copied().unwrap_or(0), 0, render.color_shader, color_constants(target)),
            Ink::Letters { page } => (textures.letters.get(page).copied().unwrap_or(0), 0, render.color_shader, color_constants(target)),
            Ink::Glyphs { font, page } => {
                let fonts = &layout.fonts;
                let holder = fonts.page_texture.at(module)(module + fonts.pages, page);
                let texture = if holder == 0 { 0 } else { read_word(holder + fonts.holder_texture, width) };
                (texture, read_word(module + render.blank_texture, width), render.text_shader, glyph_constants(module, layout, fonts, font))
            }
        };
        if texture == 0 {
            continue;
        }
        std::ptr::copy_nonoverlapping(mesh.quads[run.first..].as_ptr().cast::<u8>(), (vertex_data + start) as *mut u8, run.quads * 4 * stride);
        let index = (index_data + index_used) as *mut u16;
        for quad in 0..run.quads {
            let base = (quad * 4) as u16;
            for (offset, corner) in [0u16, 1, 2, 0, 2, 3].into_iter().enumerate() {
                index.add(quad * 6 + offset).write_unaligned(base + corner);
            }
        }
        let command = queue + count * render.command_bytes;
        std::ptr::write_bytes(command as *mut u8, 0, render.command_bytes);
        let put_u32 = |offset: usize, value: u32| std::ptr::write_unaligned((command + offset) as *mut u32, value);
        put_u32(fields.render_target, goes_to);
        put_u32(fields.is_hd, is_hd);
        write_word(command + fields.textures, texture, width);
        write_word(command + fields.textures + width, second, width);
        put_u32(fields.draw_mode, render.triangle_mode);
        put_u32(fields.shader, shader);
        write_word(command + fields.vertex_offset, start, width);
        write_word(command + fields.index_offset, index_used, width);
        put_u32(fields.vertex_count, (run.quads * 4) as u32);
        put_u32(fields.used_count, (run.quads * 4) as u32);
        std::ptr::write_unaligned((command + fields.order_mark) as *mut u16, 0xffff);
        for (index, value) in constants.into_iter().enumerate() {
            std::ptr::write_unaligned((command + fields.constants + index * 4) as *mut f32, value);
        }
        let entry = sort_data + sort_len * render.sort_entry_bytes;
        std::ptr::write_bytes(entry as *mut u8, 0, render.sort_entry_bytes);
        std::ptr::write_unaligned(entry as *mut u16, sort_layer);
        std::ptr::write_unaligned((entry + 2) as *mut u16, order.unwrap_or(sort_len as u16));
        write_word(entry + render.sort_entry_bytes - width, command, width);
        padding += start - vertex_used;
        vertex_used = vertex_end;
        index_used = index_end;
        sort_len += 1;
        count += 1;
    }
    write_word(vertices + width, vertex_used, width);
    write_word(vertices + render.vertex_padding, read_word(vertices + render.vertex_padding, width) + padding, width);
    write_word(indices + width, index_used, width);
    write_word(sort + width, sort_len, width);
    std::ptr::write_unaligned(count_at as *mut u16, count as u16);
}

/// Color factor 1, the game's constant pattern, then the reciprocal render target size.
fn color_constants(target: [f32; 2]) -> [f32; 20] {
    let mut constants = [0.0; 20];
    constants[..4].fill(1.0);
    constants[8..12].fill(1.0);
    constants[14] = target[0];
    constants[15] = target[1];
    constants
}

/// As the game's text commands carry them: the reciprocal atlas size and the font's outline.
unsafe fn glyph_constants(module: usize, layout: &Layout, fonts: &FontLayout, font: usize) -> [f32; 20] {
    let mut constants = color_constants([1.0 / fonts.atlas_size as f32; 2]);
    let object = read_word(module + fonts.table + font * layout.pointer_bytes, layout.pointer_bytes);
    if object != 0 && *((object + fonts.outline) as *const u8) != 0 {
        let outline = read_f32(object + fonts.outline + 4);
        constants[16] = outline;
        constants[17] = outline;
        constants[18] = fonts.outline_edge;
    }
    constants
}
