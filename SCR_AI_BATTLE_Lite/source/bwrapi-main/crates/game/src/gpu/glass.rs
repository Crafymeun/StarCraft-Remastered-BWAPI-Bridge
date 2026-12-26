//! Glass shapes blur the game's screen under them. Their sheet is composed when the game first binds its texture in an
//! update, which it does once its world is drawn into the screen's render target and before it draws its console and
//! menus there, so the backdrop is the world without them: the target is copied, halved level by level and
//! blurred back up, and the glass is composed over that. Nothing of the sheet's own is in the copy.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use super::d3d::{self, Com, Context, Device, Raw, TextureDesc, Viewport};
use super::{current, lock, patch, GameTexture, Gpu, Prim};

/// The most blur levels: the last spreads the screen over about 128 pixels.
pub(super) const LEVELS: usize = 6;
/// Updates in a row a glass sheet may go without the game binding it before glass is composed without its backdrop.
const MISSES: u32 = 3;
/// Updates glass is then composed without its backdrop before the sheets are waited for again.
const REST: u32 = 60;
const SET_SHADER_RESOURCES: usize = 8;

const VIEW_RESOURCE: usize = 7;

/// The level that blurs over about `blur` render pixels: each halves the screen once more.
pub(super) fn level(blur: f32) -> usize {
    ((blur.max(2.0) / 2.0).log2().round() as usize).clamp(1, LEVELS)
}

struct Level {
    texture: Com,
    target: Com,
    view: Com,
    size: [u32; 2],
}

impl Level {
    fn new(device: &Device, size: [u32; 2]) -> Option<Self> {
        let bind = d3d::BIND_RENDER_TARGET | d3d::BIND_SHADER_RESOURCE;
        let texture = device.create_texture(&TextureDesc::new(size[0], size[1], d3d::RGBA8, d3d::USAGE_DEFAULT, bind), &[])?;
        Some(Self { target: device.create_target(&texture)?, view: device.create_view(&texture)?, texture, size })
    }
}

/// A glass sheet's game texture, its prims and its regions to compose, and the regions whose texture holds what they
/// showed before.
pub(super) type GlassSheet = (GameTexture, Arc<Vec<Prim>>, Vec<[u32; 4]>, Vec<bool>);

/// The glass sheets of a screen update waiting for the game to draw one of them, their size, and for each its game
/// texture and its groups to compose.
struct Armed {
    sheets: Vec<GlassSheet>,
    width: u32,
    height: u32,
    fired: bool,
}

/// The most glass sheets one update waits for.
const WATCHES: usize = 8;

/// The copy of the render target, the levels it is halved to, the levels blurred back up, and the result of each
/// blur level.
#[derive(Default)]
pub(super) struct Glass {
    copy: Option<(Com, Com, TextureDesc)>,
    down: Vec<Level>,
    up: Vec<Level>,
    results: Vec<Option<Level>>,
    armed: Option<Armed>,
    missed: u32,
}

/// The entries of the immediate context vtables of the devices taken so far; a device made anew may have another vtable.
static SET_VIEWS: [patch::Entry; 8] = [const { patch::Entry::new() }; 8];
/// The textures of the armed glass sheets; 0 where none waits.
static WATCHED: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
/// The game's view of each of those textures, once seen.
static KNOWN_VIEWS: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
/// Views bound since the last arming that show none of them, so a view bound again costs no lookup of its texture.
static OTHER_VIEWS: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
static NEXT_OTHER: AtomicUsize = AtomicUsize::new(0);

fn unwatch() {
    WATCHED.iter().for_each(|watched| watched.store(0, Relaxed));
}

thread_local! {
    static FIRING: Cell<bool> = const { Cell::new(false) };
}

impl Gpu {
    /// Waits for the game to bind one of the textures of `sheets` to draw it, then composes the regions of each sheet's
    /// prims into it over the blurred screen. False when the game's context cannot be watched, or the sheets armed
    /// before were not drawn for some updates, until [`REST`] updates went by: the caller composes them without
    /// backdrops.
    pub(super) fn arm(&self, sheets: Vec<GlassSheet>, width: u32, height: u32) -> bool {
        let mut glass = lock(&self.glass);
        if glass.armed.as_ref().is_some_and(|armed| !armed.fired) {
            glass.missed += 1;
            KNOWN_VIEWS.iter().for_each(|known| known.store(0, Relaxed));
        } else if glass.armed.is_some() {
            glass.missed = 0;
        } else if glass.missed >= MISSES {
            glass.missed = if glass.missed + 1 >= MISSES + REST { 0 } else { glass.missed + 1 };
        }
        OTHER_VIEWS.iter().for_each(|other| other.store(0, Relaxed));
        if glass.missed >= MISSES || sheets.len() > WATCHES {
            glass.armed = None;
            unwatch();
            return false;
        }
        if !unsafe { watch(self.context.0.raw()) } {
            return false;
        }
        for at in 0..WATCHES {
            let texture = sheets.get(at).map_or(0, |(target, _, _, _)| target.texture.raw() as usize);
            if WATCHED[at].swap(texture, Relaxed) != texture {
                KNOWN_VIEWS[at].store(0, Relaxed);
            }
        }
        glass.armed = Some(Armed { sheets, width, height, fired: false });
        true
    }

    /// Composes the armed sheets over a blur of the render target bound now on `context`. Game thread, inside the
    /// game's drawing.
    fn fire(&self, context: &Context) {
        let Some(pipeline) = self.pipeline.get() else { return };
        let mut glass = lock(&self.glass);
        let Some(mut armed) = glass.armed.take() else { return };
        armed.fired = true;
        let prims = || armed.sheets.iter().flat_map(|(_, prims, _, _)| prims.iter());
        let saved = context.save();
        let mut backdrops = [null_mut(); LEVELS + 1];
        if let Some(source) = saved.targets[0].as_ref().and_then(|view| unsafe { resource_of(view.raw()) }) {
            let wanted: Vec<usize> = (1..=LEVELS)
                .filter(|level| prims().any(|prim| matches!(prim, Prim::Backdrop { blur, .. } if self::level(*blur) == *level)))
                .collect();
            let size = [armed.width.max(1) as f32, armed.height.max(1) as f32];
            let area = prims().filter_map(|prim| match *prim {
                Prim::Backdrop { at, .. } => prim.bounds().map(|bounds| {
                    [(bounds[0] + at[0]) / size[0], (bounds[1] + at[1]) / size[1], (bounds[2] + at[0]) / size[0], (bounds[3] + at[1]) / size[1]]
                }),
                _ => None,
            });
            let area = area.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or([0.0, 0.0, 1.0, 1.0]);
            if let Some(levels) = glass.blur(&self.device, context, pipeline, &source, &wanted, area) {
                for (level, view) in levels {
                    backdrops[level] = view;
                }
            }
        }
        context.restore(saved);
        drop(glass);
        for (target, prims, regions, kept) in &armed.sheets {
            if self.compose_over(context, armed.width, armed.height, prims, regions, kept, &backdrops) {
                self.copy_into_on(context, target, regions);
            }
        }
        lock(&self.glass).armed = Some(armed);
    }
}

impl Glass {
    /// Copies `area` of `source` (in shares of its size) and as much around it as the blur reaches, halves it down to
    /// the highest of `wanted` levels and blurs each wanted level back up to half the screen; the view of each. `None`
    /// when the source cannot be copied, as one of several samples.
    fn blur(
        &mut self,
        device: &Device,
        context: &d3d::Context,
        pipeline: &super::Pipeline,
        source: &Com,
        wanted: &[usize],
        area: [f32; 4],
    ) -> Option<Vec<(usize, Raw)>> {
        let top = *wanted.last()?;
        let desc = source.texture_desc();
        if desc.sample_count != 1 || desc.width < 2 || desc.height < 2 {
            return None;
        }
        if self.copy.as_ref().is_none_or(|(_, _, known)| (known.width, known.height, known.format) != (desc.width, desc.height, desc.format)) {
            let copy =
                device.create_texture(&TextureDesc::new(desc.width, desc.height, desc.format, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE), &[])?;
            let view = device.create_view(&copy)?;
            *self = Self { copy: Some((copy, view, desc)), armed: self.armed.take(), missed: self.missed, ..Self::default() };
        }
        let (copy, copy_view) = self.copy.as_ref().map(|(copy, view, _)| (copy.clone(), view.clone()))?;
        let margin = 4.0 * f32::from(1u16 << top);
        let reach = |share: f32, size: u32, out: f32| ((share * size as f32 + out).clamp(0.0, size as f32)) as u32;
        let area = [
            reach(area[0], desc.width, -margin) & !((1 << top) - 1),
            reach(area[1], desc.height, -margin) & !((1 << top) - 1),
            reach(area[2], desc.width, margin),
            reach(area[3], desc.height, margin),
        ];
        if area[0] >= area[2] || area[1] >= area[3] {
            return None;
        }
        context.copy_region(&copy, [area[0], area[1]], source, area);
        let scissor = |level: usize| [area[0] >> level, area[1] >> level, (area[2] >> level) + 1, (area[3] >> level) + 1].map(|edge| edge as i32);
        let size_of = |level: usize| [(desc.width >> level).max(1), (desc.height >> level).max(1)];
        while self.down.len() < top {
            self.down.push(Level::new(device, size_of(self.down.len() + 1))?);
        }
        while self.up.len() < top.saturating_sub(1) {
            self.up.push(Level::new(device, size_of(self.up.len() + 1))?);
        }
        self.results.resize_with(LEVELS + 1, || None);
        let pass = |shader: &Com, from: Raw, from_size: [u32; 2], to: &Level, level: usize| {
            let texel = |size: [u32; 2]| [1.0 / size[0] as f32, 1.0 / size[1] as f32];
            let [source_texel, target_texel] = [texel(from_size), texel(to.size)];
            context.update_subresource(&pipeline.pass_constants, &[source_texel[0], source_texel[1], target_texel[0], target_texel[1]]);
            context.ps_set_shader_resources(&[null_mut()]);
            context.om_set_render_targets(&[to.target.raw()], null_mut());
            context.rs_set_viewports(&[Viewport { width: to.size[0] as f32, height: to.size[1] as f32, max_depth: 1.0, ..Viewport::default() }]);
            context.rs_set_scissor_rects(&[scissor(level)]);
            context.ps_set_shader(shader.raw());
            context.ps_set_shader_resources(&[from]);
            context.draw(3);
        };
        context.rs_set_state(pipeline.scissored.raw());
        context.om_set_blend_state(null_mut(), &[0.0; 4], u32::MAX);
        context.ia_set_input_layout(null_mut());
        context.ia_set_topology(d3d::TRIANGLE_LIST);
        context.vs_set_shader(pipeline.pass_vs.raw());
        context.gs_set_shader(null_mut());
        context.ps_set_samplers(&[pipeline.sampler.raw()]);
        context.ps_set_constant_buffers(&[pipeline.pass_constants.raw()]);
        let mut from = (copy_view.raw(), [desc.width, desc.height]);
        for (at, level) in self.down[..top].iter().enumerate() {
            pass(&pipeline.down_ps, from.0, from.1, level, at + 1);
            from = (level.view.raw(), level.size);
        }
        let mut views = Vec::with_capacity(wanted.len());
        for &wanted in wanted.iter().rev() {
            if wanted == 1 {
                views.push((1, self.down[0].view.raw()));
                continue;
            }
            let mut from = (self.down[wanted - 1].view.raw(), self.down[wanted - 1].size);
            for (at, up) in self.up[..wanted - 1].iter().enumerate().rev() {
                pass(&pipeline.up_ps, from.0, from.1, up, at + 1);
                from = (up.view.raw(), up.size);
            }
            if self.results[wanted].as_ref().is_none_or(|result| result.size != self.up[0].size) {
                self.results[wanted] = Level::new(device, self.up[0].size);
            }
            let Some(result) = self.results[wanted].as_ref() else { continue };
            context.ps_set_shader_resources(&[null_mut()]);
            let [left, top, right, bottom] = scissor(1).map(|edge| edge as u32);
            let region = [left, top, right.min(result.size[0]), bottom.min(result.size[1])];
            context.copy_region(&result.texture, [left, top], &self.up[0].texture, region);
            views.push((wanted, result.view.raw()));
        }
        context.ps_set_shader_resources(&[null_mut()]);
        Some(views)
    }
}

/// The texture a view of a render target or shader resource shows.
unsafe fn resource_of(view: Raw) -> Option<Com> {
    let mut resource = null_mut();
    unsafe {
        let function = std::mem::transmute::<usize, unsafe extern "system" fn(Raw, *mut Raw)>(*(*(view as *const *const usize)).add(VIEW_RESOURCE));
        function(view, &mut resource);
        Com::take(resource)
    }
}

unsafe fn slot_of(context: Raw) -> *mut usize {
    unsafe { (*(context as *const *mut usize)).add(SET_SHADER_RESOURCES) }
}

/// Points the `PSSetShaderResources` of `context`'s vtable at this module; false when no entry is left for it.
unsafe fn watch(context: Raw) -> bool {
    let slot = unsafe { slot_of(context) };
    SET_VIEWS.iter().any(|entry| unsafe { entry.install(slot, set_views as *const () as usize) })
}

unsafe extern "system" fn set_views(context: Raw, start: u32, count: u32, views: *const Raw) {
    if WATCHED[0].load(Relaxed) != 0 && !views.is_null() && !FIRING.get() {
        let ours = crate::contained("glass views", || {
            unsafe { std::slice::from_raw_parts(views, count as usize) }.iter().any(|&view| unsafe { shows(view) })
        });
        if ours == Some(true) {
            unwatch();
            FIRING.set(true);
            let _ = panic::catch_unwind(AssertUnwindSafe(|| {
                if let (Some(gpu), Some(context)) = (current(), unsafe { Com::borrowed(context) }) {
                    gpu.fire(&Context(context));
                }
            }));
            FIRING.set(false);
        }
    }
    let slot = unsafe { slot_of(context) } as usize;
    let entry = SET_VIEWS.iter().find(|entry| entry.slot() == slot).or_else(|| SET_VIEWS.iter().find(|entry| entry.original() != 0));
    if let Some(entry) = entry {
        type SetViews = unsafe extern "system" fn(Raw, u32, u32, *const Raw);
        unsafe { std::mem::transmute::<usize, SetViews>(entry.original())(context, start, count, views) }
    }
}

/// Whether `view` shows one of the watched textures: its address once known, else the view's resource.
unsafe fn shows(view: Raw) -> bool {
    if view.is_null() || OTHER_VIEWS.iter().any(|other| other.load(Relaxed) == view as usize) {
        return false;
    }
    let mut resource = None;
    for (watched, known) in WATCHED.iter().zip(&KNOWN_VIEWS) {
        let watched = watched.load(Relaxed);
        if watched == 0 {
            break;
        }
        let known_view = known.load(Relaxed);
        if known_view != 0 && view as usize != known_view {
            continue;
        }
        // The game may free a view and make another at its address, so a known address is checked again.
        let resource = resource.get_or_insert_with(|| unsafe { resource_of(view) }.map_or(0, |resource| resource.raw() as usize));
        if known_view != 0 && *resource != watched {
            known.store(0, Relaxed);
            continue;
        }
        if *resource == watched {
            known.store(view as usize, Relaxed);
            return true;
        }
    }
    if resource.is_some() {
        OTHER_VIEWS[NEXT_OTHER.fetch_add(1, Relaxed) % OTHER_VIEWS.len()].store(view as usize, Relaxed);
    }
    false
}

#[cfg(test)]
pub(super) fn fire_now(gpu: &Gpu) {
    unwatch();
    gpu.fire(&gpu.context);
}
