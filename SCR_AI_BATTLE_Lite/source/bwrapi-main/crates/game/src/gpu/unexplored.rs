//! The game darkens its screen and its minimap with one pixel shader, which reads a mask (0 in sight, 170/255 explored
//! and out of sight, 1 unexplored) and writes black with the mask's value as alpha. While a shade is wanted, the
//! game's context binds this module's shader in that one's place, which holds the alpha of the unexplored part down.
//! The game's shader is told from its others by what it draws: each shader the game binds is drawn once over a mask
//! of two known values into two pixels of this module's own.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

use super::d3d::{self, Com, Context, Device, Raw, SubresourceData, TextureDesc, Viewport};
use super::{current, lock, patch};

const SOURCE: &str = include_str!("unexplored.hlsl");
const SET_SHADER: usize = 9;
/// The shaders drawn before one reading of their pixels.
const BATCH: usize = 32;
const LOW: [u8; 4] = [64, 201, 37, 119];
const HIGH: [u8; 4] = [192, 23, 151, 77];
const STEPS: f32 = 255.0;

/// The entries of the immediate context vtables of the devices taken so far; a device made anew may have another vtable.
/// Every context of every device in the process with that vtable comes through the entry.
static SET: [patch::Entry; 8] = [const { patch::Entry::new() }; 8];
/// Each entry's hook, which calls on that entry's original.
static HOOKS: [SetShader; 8] =
    [set_shader::<0>, set_shader::<1>, set_shader::<2>, set_shader::<3>, set_shader::<4>, set_shader::<5>, set_shader::<6>, set_shader::<7>];
/// The game's immediate context, the one context whose shaders are told and replaced.
static CONTEXT: AtomicUsize = AtomicUsize::new(0);
/// A shade is wanted and the shaders below are those of the device in use.
static WATCHING: AtomicBool = AtomicBool::new(false);
static REPLACEMENT: AtomicUsize = AtomicUsize::new(0);
static MASKS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
/// Shaders told to be others. This module holds a reference to each, so none of the addresses names another shader.
static OTHERS: [AtomicUsize; 128] = [const { AtomicUsize::new(0) }; 128];
static NEXT_OTHER: AtomicUsize = AtomicUsize::new(0);
static UNSEEN: Mutex<Vec<Com>> = Mutex::new(Vec::new());
static STATE: Mutex<Option<State>> = Mutex::new(None);

struct State {
    generation: u64,
    tools: Option<Tools>,
    masks: Vec<Com>,
    others: Vec<Com>,
    shader: Option<(u32, Com)>,
}

/// Draws the unexplored part `shade` (0 to 1) of the way from the darkness of an explored part out of sight to the
/// game's black; `None` leaves the game's own. Game thread, once a screen update.
pub(super) fn update(shade: Option<f32>) {
    let Some(step) = shade.map(|shade| (shade.clamp(0.0, 1.0) * STEPS).round() as u32).filter(|step| *step < STEPS as u32) else {
        WATCHING.store(false, Relaxed);
        return;
    };
    super::want();
    let Some(gpu) = current() else {
        WATCHING.store(false, Relaxed);
        return;
    };
    let mut state = lock(&STATE);
    if state.as_ref().is_some_and(|state| state.generation != gpu.generation) {
        forget(&mut state);
    }
    let state = state.get_or_insert_with(|| State {
        generation: gpu.generation,
        tools: Tools::new(&gpu.device),
        masks: Vec::new(),
        others: Vec::new(),
        shader: None,
    });
    let Some(tools) = &state.tools else { return };
    let context = gpu.context.0.raw();
    let slot = unsafe { slot_of(context) };
    if !SET.iter().zip(HOOKS).any(|(entry, hook)| unsafe { entry.install(slot, hook as usize) }) {
        return;
    }
    WATCHING.store(false, Relaxed);
    CONTEXT.store(context as usize, Relaxed);
    let (told, unseen): (Vec<Com>, Vec<Com>) =
        std::mem::take(&mut *lock(&UNSEEN)).into_iter().partition(|shader| state.others.contains(shader) || state.masks.contains(shader));
    told.iter().filter(|shader| state.others.contains(shader)).for_each(note_other);
    for (shader, mask) in unseen.iter().zip(tools.tell(&gpu.context, &unseen)) {
        if !mask {
            state.others.push(shader.clone());
            note_other(shader);
            continue;
        }
        state.masks.push(shader.clone());
        if let Some(free) = MASKS.iter().find(|known| known.load(Relaxed) == 0) {
            free.store(shader.raw() as usize, Relaxed);
        }
    }
    if state.shader.as_ref().is_none_or(|(known, _)| *known != step) {
        state.shader = shade_shader(&gpu.device, step).map(|shader| (step, shader));
    }
    let Some((_, shader)) = &state.shader else { return };
    REPLACEMENT.store(shader.raw() as usize, Relaxed);
    WATCHING.store(true, Relaxed);
}

fn note_other(shader: &Com) {
    let address = shader.raw() as usize;
    if !OTHERS.iter().any(|known| known.load(Relaxed) == address) {
        OTHERS[NEXT_OTHER.fetch_add(1, Relaxed) % OTHERS.len()].store(address, Relaxed);
    }
}

fn shade_shader(device: &Device, step: u32) -> Option<Com> {
    let code = d3d::compile(&format!("static const float SHADE = {step}.0 / {STEPS:.1};\n{SOURCE}"), c"shade_ps", c"ps_4_0").ok()?;
    device.create_pixel_shader(&code)
}

/// Drops everything made on the device and every shader of it held.
pub(super) fn reset() {
    forget(&mut lock(&STATE));
}

fn forget(state: &mut Option<State>) {
    WATCHING.store(false, Relaxed);
    CONTEXT.store(0, Relaxed);
    REPLACEMENT.store(0, Relaxed);
    MASKS.iter().chain(&OTHERS).for_each(|known| known.store(0, Relaxed));
    lock(&UNSEEN).clear();
    *state = None;
}

unsafe fn slot_of(context: Raw) -> *mut usize {
    unsafe { (*(context as *const *mut usize)).add(SET_SHADER) }
}

type SetShader = unsafe extern "system" fn(Raw, Raw, *const Raw, u32);

/// Entry `N` points here only once it holds its original.
unsafe extern "system" fn set_shader<const N: usize>(context: Raw, shader: Raw, instances: *const Raw, count: u32) {
    let original = unsafe { std::mem::transmute::<usize, SetShader>(SET[N].original()) };
    let address = shader as usize;
    if address != 0 && context as usize == CONTEXT.load(Relaxed) && WATCHING.load(Relaxed) {
        let replacement = REPLACEMENT.load(Relaxed);
        if MASKS.iter().any(|mask| mask.load(Relaxed) == address) {
            return unsafe { original(context, replacement as Raw, std::ptr::null(), 0) };
        }
        if address != replacement && !OTHERS.iter().any(|other| other.load(Relaxed) == address) {
            let _ = crate::contained("unexplored shader", || {
                let mut unseen = lock(&UNSEEN);
                if unseen.len() < 4 * BATCH && !unseen.iter().any(|known| known.raw() == shader) {
                    unseen.extend(unsafe { Com::borrowed(shader) });
                }
            });
        }
    }
    unsafe { original(context, shader, instances, count) }
}

struct Tools {
    vertex_shader: Com,
    rasterizer: Com,
    sampler: Com,
    mask: Com,
    texture: Com,
    target: Com,
    staging: Com,
}

impl Tools {
    fn new(device: &Device) -> Option<Self> {
        let code = d3d::compile(&format!("static const float SHADE = 1;\n{SOURCE}"), c"told_vs", c"vs_4_0").ok()?;
        let texels = [LOW, HIGH];
        let initial = [SubresourceData { pixels: texels.as_ptr().cast(), pitch: 8, slice_pitch: 0 }];
        let mask = device.create_texture(&TextureDesc::new(2, 1, d3d::RGBA8, d3d::USAGE_IMMUTABLE, d3d::BIND_SHADER_RESOURCE), &initial)?;
        let width = 2 * BATCH as u32;
        let texture = device.create_texture(&TextureDesc::new(width, 1, d3d::RGBA8, d3d::USAGE_DEFAULT, d3d::BIND_RENDER_TARGET), &[])?;
        let staging = TextureDesc { cpu: d3d::CPU_READ, ..TextureDesc::new(width, 1, d3d::RGBA8, d3d::USAGE_STAGING, 0) };
        Some(Self {
            vertex_shader: device.create_vertex_shader(&code)?,
            rasterizer: device.create_solid_rasterizer(false)?,
            sampler: device.create_anisotropic_sampler()?,
            mask: device.create_view(&mask)?,
            target: device.create_target(&texture)?,
            texture,
            staging: device.create_texture(&staging, &[])?,
        })
    }

    /// Whether each of `shaders` writes black with the mask's first channel as alpha, whatever else is bound. The
    /// context is left as it was.
    fn tell(&self, context: &Context, shaders: &[Com]) -> Vec<bool> {
        if shaders.is_empty() {
            return Vec::new();
        }
        let saved = context.save();
        let constants = context.ps_constant_buffers();
        context.om_set_render_targets(&[self.target.raw()], null_mut());
        context.om_set_blend_state(null_mut(), &[0.0; 4], u32::MAX);
        context.rs_set_state(self.rasterizer.raw());
        context.ia_set_input_layout(null_mut());
        context.ia_set_topology(d3d::TRIANGLE_LIST);
        context.vs_set_shader(self.vertex_shader.raw());
        context.gs_set_shader(null_mut());
        context.ps_set_shader_resources(&[self.mask.raw()]);
        context.ps_set_samplers(&[self.sampler.raw()]);
        context.ps_set_constant_buffers(&[null_mut(); d3d::CONSTANT_SLOTS]);
        let mut told = Vec::with_capacity(shaders.len());
        for batch in shaders.chunks(BATCH) {
            context.clear_render_target(&self.target, &[1.0; 4]);
            for (at, shader) in batch.iter().enumerate() {
                context.rs_set_viewports(&[Viewport { x: 2.0 * at as f32, y: 0.0, width: 2.0, height: 1.0, min_depth: 0.0, max_depth: 1.0 }]);
                context.ps_set_shader(shader.raw());
                context.draw(3);
            }
            context.copy_resource(&self.staging, &self.texture);
            let Some(mapped) = context.map(&self.staging, d3d::MAP_READ) else {
                told.resize(told.len() + batch.len(), false);
                continue;
            };
            let pixels = unsafe { std::slice::from_raw_parts(mapped.data.cast::<[u8; 4]>(), 2 * batch.len()) };
            let masked = |pixel: [u8; 4], texel: [u8; 4]| pixel[..3] == [0; 3] && pixel[3].abs_diff(texel[0]) <= 1;
            told.extend(pixels.chunks_exact(2).map(|pair| masked(pair[0], LOW) && masked(pair[1], HIGH)));
            context.unmap(&self.staging);
        }
        let constants = constants.each_ref().map(|buffer| d3d::raw_of(buffer.as_ref()));
        context.ps_set_constant_buffers(&constants);
        context.restore(saved);
        told
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::gpu) fn tells_the_mask_shader(device: &Device, context: &Context) {
        let pixel = |body: &str| {
            let source = format!(
                "Texture2D mask : register(t0); SamplerState smooth : register(s0); cbuffer tint : register(b0) {{ float4 color; }};\n\
                 float4 ps(float4 position : SV_Position, float2 uv : TEXCOORD0) : SV_Target {{ float4 texel = mask.Sample(smooth, uv); {body} }}"
            );
            device.create_pixel_shader(&d3d::compile(&source, c"ps", c"ps_4_0").expect("compiled")).expect("a pixel shader")
        };
        let shade = |step: u32| shade_shader(device, step).expect("a shade shader");
        let shaders = [
            pixel("return float4(0, 0, 0, texel.x);"),
            pixel("return float4(0, 0, 0, texel.w);"),
            pixel("return float4(color.rgb, color.a * texel.x);"),
            pixel("return texel;"),
            shade(255),
            shade(128),
        ];
        let tools = Tools::new(device).expect("tools");
        assert_eq!(tools.tell(context, &shaders), [true, false, false, false, true, false]);
    }
}
