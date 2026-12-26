use std::ffi::{c_void, CStr};
use std::ptr::{null, null_mut, NonNull};
use std::sync::OnceLock;

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{BOOL, HANDLE, HWND};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub(crate) type Raw = *mut c_void;

macro_rules! call {
    ($this:expr, $index:expr, fn($($ty:ty),*) -> $ret:ty $(, $arg:expr)*) => {{
        let this: Raw = $this;
        let entry = *(*(this as *const *const usize)).add($index);
        let function = std::mem::transmute::<usize, unsafe extern "system" fn(Raw $(, $ty)*) -> $ret>(entry);
        function(this $(, $arg)*)
    }};
}

pub(super) const RGBA8: u32 = 28;
pub(super) const RGBA16F: u32 = 10;
pub(super) const RG8: u32 = 49;
const RGBA32F: u32 = 2;

pub(super) const USAGE_DEFAULT: u32 = 0;
pub(super) const USAGE_IMMUTABLE: u32 = 1;
pub(super) const USAGE_DYNAMIC: u32 = 2;
pub(super) const USAGE_STAGING: u32 = 3;

pub(super) const BIND_VERTEX_BUFFER: u32 = 0x1;
pub(super) const BIND_CONSTANT_BUFFER: u32 = 0x4;
pub(super) const BIND_SHADER_RESOURCE: u32 = 0x8;
pub(super) const BIND_RENDER_TARGET: u32 = 0x20;

pub(super) const CPU_WRITE: u32 = 0x10000;
pub(super) const CPU_READ: u32 = 0x20000;

#[cfg(test)]
pub(super) const MISC_SHARED: u32 = 0x2;
#[cfg(test)]
pub(super) const MISC_SHARED_NTHANDLE: u32 = 0x800;

pub(super) const MAP_READ: u32 = 1;
pub(super) const MAP_WRITE_DISCARD: u32 = 4;

pub(super) const TRIANGLE_LIST: u32 = 4;
pub(super) const TRIANGLE_STRIP: u32 = 5;

const BLEND_ONE: u32 = 2;
const BLEND_INV_SRC_ALPHA: u32 = 6;
const BLEND_OP_ADD: u32 = 1;
const FILL_SOLID: u32 = 3;
const CULL_NONE: u32 = 1;
const FILTER_ANISOTROPIC: u32 = 0x55;
const ADDRESS_CLAMP: u32 = 3;
const COMPARISON_NEVER: u32 = 1;
const PER_INSTANCE: u32 = 1;

pub(super) const DRIVER_HARDWARE: u32 = 1;
pub(super) const DRIVER_WARP: u32 = 5;
const SDK_VERSION: u32 = 7;
const RENDER_TARGET_OUTPUT: u32 = 0x20;
pub(super) const PRESENT_TEST: u32 = 1;

const TARGET_SLOTS: usize = 8;
pub(super) const CONSTANT_SLOTS: usize = 14;
const VIEWPORT_SLOTS: usize = 16;

const IID_DEVICE: GUID = GUID::from_u128(0xdb6f6ddb_ac77_4e88_8253_819df9bbf140);
const IID_DEVICE1: GUID = GUID::from_u128(0xa04bfb29_08ef_43d6_a49c_a9bdbdcbe686);
const IID_TEXTURE2D: GUID = GUID::from_u128(0x6f15aaf2_d208_4e89_9ab4_489535d34f9c);
#[cfg(test)]
pub(super) const IID_DXGI_RESOURCE: GUID = GUID::from_u128(0x035f3ab4_482e_4e50_b41f_8a7f8bd8960b);
#[cfg(test)]
pub(super) const IID_DXGI_RESOURCE1: GUID = GUID::from_u128(0x30961379_4609_4a41_998e_54fe567ee0c1);

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct TextureDesc {
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub array_size: u32,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub usage: u32,
    pub bind: u32,
    pub cpu: u32,
    pub misc: u32,
}

impl TextureDesc {
    pub(super) fn new(width: u32, height: u32, format: u32, usage: u32, bind: u32) -> Self {
        Self { width, height, mip_levels: 1, array_size: 1, format, sample_count: 1, usage, bind, ..Self::default() }
    }
}

#[repr(C)]
pub(super) struct SubresourceData {
    pub pixels: *const c_void,
    pub pitch: u32,
    pub slice_pitch: u32,
}

#[repr(C)]
#[derive(Default)]
struct BufferDesc {
    bytes: u32,
    usage: u32,
    bind: u32,
    cpu: u32,
    misc: u32,
    stride: u32,
}

#[repr(C)]
pub(super) struct Mapped {
    pub data: *mut c_void,
    pub row_pitch: u32,
    pub depth_pitch: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TargetBlend {
    enable: BOOL,
    source: u32,
    destination: u32,
    operation: u32,
    source_alpha: u32,
    destination_alpha: u32,
    operation_alpha: u32,
    write_mask: u8,
}

#[repr(C)]
#[derive(Default)]
struct BlendDesc {
    alpha_to_coverage: BOOL,
    independent: BOOL,
    targets: [TargetBlend; 8],
}

#[repr(C)]
#[derive(Default)]
struct RasterizerDesc {
    fill: u32,
    cull: u32,
    front_counter_clockwise: BOOL,
    depth_bias: i32,
    depth_bias_clamp: f32,
    slope_scaled_depth_bias: f32,
    depth_clip: BOOL,
    scissor: BOOL,
    multisample: BOOL,
    antialiased_line: BOOL,
}

#[repr(C)]
#[derive(Default)]
struct SamplerDesc {
    filter: u32,
    address: [u32; 3],
    mip_lod_bias: f32,
    max_anisotropy: u32,
    comparison: u32,
    border: [f32; 4],
    min_lod: f32,
    max_lod: f32,
}

#[repr(C)]
struct InputElement {
    semantic: *const u8,
    semantic_index: u32,
    format: u32,
    slot: u32,
    offset: u32,
    class: u32,
    step_rate: u32,
}

#[repr(C)]
struct Box3 {
    left: u32,
    top: u32,
    front: u32,
    right: u32,
    bottom: u32,
    back: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct SwapChainDesc {
    pub width: u32,
    pub height: u32,
    refresh: [u32; 2],
    pub format: u32,
    scanline_ordering: u32,
    scaling: u32,
    sample_count: u32,
    sample_quality: u32,
    usage: u32,
    buffers: u32,
    pub window: HWND,
    windowed: BOOL,
    swap_effect: u32,
    flags: u32,
}

fn succeeded(result: HRESULT) -> bool {
    result >= 0
}

/// One counted reference to a COM object, released on drop.
pub(crate) struct Com(NonNull<c_void>);

// D3D11 device children and devices without the single-threaded flag may be referenced and released from any thread.
unsafe impl Send for Com {}
unsafe impl Sync for Com {}

impl Com {
    /// # Safety
    /// `raw` is null or a COM object one of whose references the result takes over.
    pub(crate) unsafe fn take(raw: Raw) -> Option<Self> {
        NonNull::new(raw).map(Self)
    }

    /// # Safety
    /// `raw` is null or a live COM object; the result holds a new reference.
    pub(super) unsafe fn borrowed(raw: Raw) -> Option<Self> {
        let object = NonNull::new(raw)?;
        unsafe { call!(raw, 1, fn() -> u32) };
        Some(Self(object))
    }

    pub(crate) fn raw(&self) -> Raw {
        self.0.as_ptr()
    }

    pub(crate) fn query(&self, iid: &GUID) -> Option<Com> {
        let mut out = null_mut();
        let result = unsafe { call!(self.raw(), 0, fn(*const GUID, *mut Raw) -> HRESULT, iid, &mut out) };
        if succeeded(result) {
            unsafe { Com::take(out) }
        } else {
            None
        }
    }

    pub(super) fn texture_desc(&self) -> TextureDesc {
        let mut desc = TextureDesc::default();
        unsafe { call!(self.raw(), 10, fn(*mut TextureDesc) -> (), &mut desc) };
        desc
    }
}

impl Clone for Com {
    fn clone(&self) -> Self {
        unsafe { call!(self.raw(), 1, fn() -> u32) };
        Self(self.0)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { call!(self.raw(), 2, fn() -> u32) };
    }
}

impl PartialEq for Com {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl std::fmt::Debug for Com {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Com({:p})", self.0)
    }
}

unsafe fn out(result: HRESULT, raw: Raw) -> Option<Com> {
    if succeeded(result) {
        unsafe { Com::take(raw) }
    } else {
        None
    }
}

pub(super) fn raw_of(object: Option<&Com>) -> Raw {
    object.map_or(null_mut(), Com::raw)
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Device(pub Com);

impl Device {
    pub(super) fn raw(&self) -> Raw {
        self.0.raw()
    }

    pub(super) fn create_texture(&self, desc: &TextureDesc, initial: &[SubresourceData]) -> Option<Com> {
        let initial = if initial.is_empty() { null() } else { initial.as_ptr() };
        let mut raw = null_mut();
        unsafe {
            let result = call!(self.raw(), 5, fn(*const TextureDesc, *const SubresourceData, *mut Raw) -> HRESULT, desc, initial, &mut raw);
            out(result, raw)
        }
    }

    pub(super) fn create_view(&self, resource: &Com) -> Option<Com> {
        let mut raw = null_mut();
        unsafe { out(call!(self.raw(), 7, fn(Raw, *const c_void, *mut Raw) -> HRESULT, resource.raw(), null(), &mut raw), raw) }
    }

    pub(super) fn create_target(&self, resource: &Com) -> Option<Com> {
        let mut raw = null_mut();
        unsafe { out(call!(self.raw(), 9, fn(Raw, *const c_void, *mut Raw) -> HRESULT, resource.raw(), null(), &mut raw), raw) }
    }

    fn create_buffer(&self, desc: &BufferDesc) -> Option<Com> {
        let mut raw = null_mut();
        unsafe { out(call!(self.raw(), 3, fn(*const BufferDesc, *const c_void, *mut Raw) -> HRESULT, desc, null(), &mut raw), raw) }
    }

    pub(super) fn create_dynamic_vertices(&self, bytes: u32) -> Option<Com> {
        self.create_buffer(&BufferDesc { bytes, usage: USAGE_DYNAMIC, bind: BIND_VERTEX_BUFFER, cpu: CPU_WRITE, ..BufferDesc::default() })
    }

    pub(super) fn create_constants(&self, bytes: u32) -> Option<Com> {
        self.create_buffer(&BufferDesc { bytes, usage: USAGE_DEFAULT, bind: BIND_CONSTANT_BUFFER, ..BufferDesc::default() })
    }

    /// Per-instance float4 inputs in slot 0, one after another, named by `semantics`.
    pub(super) fn create_instance_layout(&self, semantics: &[&CStr], code: &[u8]) -> Option<Com> {
        let elements: Vec<InputElement> = semantics
            .iter()
            .enumerate()
            .map(|(index, name)| InputElement {
                semantic: name.as_ptr().cast(),
                semantic_index: 0,
                format: RGBA32F,
                slot: 0,
                offset: (index * 16) as u32,
                class: PER_INSTANCE,
                step_rate: 1,
            })
            .collect();
        let mut raw = null_mut();
        unsafe {
            let result = call!(
                self.raw(),
                11,
                fn(*const InputElement, u32, *const c_void, usize, *mut Raw) -> HRESULT,
                elements.as_ptr(),
                elements.len() as u32,
                code.as_ptr().cast(),
                code.len(),
                &mut raw
            );
            out(result, raw)
        }
    }

    pub(super) fn create_vertex_shader(&self, code: &[u8]) -> Option<Com> {
        self.create_shader(12, code)
    }

    pub(super) fn create_pixel_shader(&self, code: &[u8]) -> Option<Com> {
        self.create_shader(15, code)
    }

    fn create_shader(&self, index: usize, code: &[u8]) -> Option<Com> {
        let mut raw = null_mut();
        unsafe {
            let result =
                call!(self.raw(), index, fn(*const c_void, usize, Raw, *mut Raw) -> HRESULT, code.as_ptr().cast(), code.len(), null_mut(), &mut raw);
            out(result, raw)
        }
    }

    /// Premultiplied source-over on color and alpha.
    pub(super) fn create_over_blend(&self) -> Option<Com> {
        let mut desc = BlendDesc::default();
        desc.targets[0] = TargetBlend {
            enable: 1,
            source: BLEND_ONE,
            destination: BLEND_INV_SRC_ALPHA,
            operation: BLEND_OP_ADD,
            source_alpha: BLEND_ONE,
            destination_alpha: BLEND_INV_SRC_ALPHA,
            operation_alpha: BLEND_OP_ADD,
            write_mask: 0xf,
        };
        let mut raw = null_mut();
        unsafe { out(call!(self.raw(), 20, fn(*const BlendDesc, *mut Raw) -> HRESULT, &desc, &mut raw), raw) }
    }

    pub(super) fn create_solid_rasterizer(&self, scissor: bool) -> Option<Com> {
        let desc = RasterizerDesc { fill: FILL_SOLID, cull: CULL_NONE, depth_clip: 1, scissor: BOOL::from(scissor), ..RasterizerDesc::default() };
        let mut raw = null_mut();
        unsafe { out(call!(self.raw(), 22, fn(*const RasterizerDesc, *mut Raw) -> HRESULT, &desc, &mut raw), raw) }
    }

    pub(super) fn create_anisotropic_sampler(&self) -> Option<Com> {
        let desc = SamplerDesc {
            filter: FILTER_ANISOTROPIC,
            address: [ADDRESS_CLAMP; 3],
            max_anisotropy: 16,
            comparison: COMPARISON_NEVER,
            max_lod: f32::MAX,
            ..SamplerDesc::default()
        };
        let mut raw = null_mut();
        unsafe { out(call!(self.raw(), 23, fn(*const SamplerDesc, *mut Raw) -> HRESULT, &desc, &mut raw), raw) }
    }

    /// A texture another device shared by an NT handle.
    pub(super) fn open_shared(&self, handle: HANDLE) -> Option<Com> {
        let device1 = self.0.query(&IID_DEVICE1)?;
        let mut raw = null_mut();
        unsafe { out(call!(device1.raw(), 48, fn(HANDLE, *const GUID, *mut Raw) -> HRESULT, handle, &IID_TEXTURE2D, &mut raw), raw) }
    }

    pub(super) fn immediate_context(&self) -> Option<Context> {
        let mut raw = null_mut();
        unsafe {
            call!(self.raw(), 40, fn(*mut Raw) -> (), &mut raw);
            Com::take(raw).map(Context)
        }
    }
}

pub(super) struct Context(pub Com);

impl Context {
    fn raw(&self) -> Raw {
        self.0.raw()
    }

    pub(super) fn vs_set_constant_buffers(&self, buffers: &[Raw]) {
        unsafe { call!(self.raw(), 7, fn(u32, u32, *const Raw) -> (), 0, buffers.len() as u32, buffers.as_ptr()) }
    }

    pub(super) fn ps_set_constant_buffers(&self, buffers: &[Raw]) {
        unsafe { call!(self.raw(), 16, fn(u32, u32, *const Raw) -> (), 0, buffers.len() as u32, buffers.as_ptr()) }
    }

    pub(super) fn ps_constant_buffers(&self) -> [Option<Com>; CONSTANT_SLOTS] {
        let mut buffers = [null_mut(); CONSTANT_SLOTS];
        unsafe {
            call!(self.raw(), 77, fn(u32, u32, *mut Raw) -> (), 0, CONSTANT_SLOTS as u32, buffers.as_mut_ptr());
            buffers.map(|buffer| Com::take(buffer))
        }
    }

    pub(super) fn ps_set_shader_resources(&self, views: &[Raw]) {
        unsafe { call!(self.raw(), 8, fn(u32, u32, *const Raw) -> (), 0, views.len() as u32, views.as_ptr()) }
    }

    pub(super) fn ps_set_shader(&self, shader: Raw) {
        unsafe { call!(self.raw(), 9, fn(Raw, *const Raw, u32) -> (), shader, null(), 0) }
    }

    pub(super) fn ps_set_samplers(&self, samplers: &[Raw]) {
        unsafe { call!(self.raw(), 10, fn(u32, u32, *const Raw) -> (), 0, samplers.len() as u32, samplers.as_ptr()) }
    }

    pub(super) fn vs_set_shader(&self, shader: Raw) {
        unsafe { call!(self.raw(), 11, fn(Raw, *const Raw, u32) -> (), shader, null(), 0) }
    }

    pub(super) fn draw(&self, vertices: u32) {
        unsafe { call!(self.raw(), 13, fn(u32, u32) -> (), vertices, 0) }
    }

    pub(super) fn map(&self, resource: &Com, kind: u32) -> Option<Mapped> {
        let mut mapped = Mapped { data: null_mut(), row_pitch: 0, depth_pitch: 0 };
        let result = unsafe { call!(self.raw(), 14, fn(Raw, u32, u32, u32, *mut Mapped) -> HRESULT, resource.raw(), 0, kind, 0, &mut mapped) };
        succeeded(result).then_some(mapped)
    }

    pub(super) fn unmap(&self, resource: &Com) {
        unsafe { call!(self.raw(), 15, fn(Raw, u32) -> (), resource.raw(), 0) }
    }

    pub(super) fn ia_set_input_layout(&self, layout: Raw) {
        unsafe { call!(self.raw(), 17, fn(Raw) -> (), layout) }
    }

    pub(super) fn ia_set_vertex_buffer(&self, buffer: Raw, stride: u32, offset: u32) {
        unsafe { call!(self.raw(), 18, fn(u32, u32, *const Raw, *const u32, *const u32) -> (), 0, 1, &buffer, &stride, &offset) }
    }

    pub(super) fn draw_instanced(&self, vertices: u32, instances: u32, first_instance: u32) {
        unsafe { call!(self.raw(), 21, fn(u32, u32, u32, u32) -> (), vertices, instances, 0, first_instance) }
    }

    pub(super) fn gs_set_shader(&self, shader: Raw) {
        unsafe { call!(self.raw(), 23, fn(Raw, *const Raw, u32) -> (), shader, null(), 0) }
    }

    pub(super) fn ia_set_topology(&self, topology: u32) {
        unsafe { call!(self.raw(), 24, fn(u32) -> (), topology) }
    }

    pub(super) fn om_set_render_targets(&self, targets: &[Raw], depth: Raw) {
        unsafe { call!(self.raw(), 33, fn(u32, *const Raw, Raw) -> (), targets.len() as u32, targets.as_ptr(), depth) }
    }

    pub(super) fn om_set_blend_state(&self, blend: Raw, factor: &[f32; 4], mask: u32) {
        unsafe { call!(self.raw(), 35, fn(Raw, *const [f32; 4], u32) -> (), blend, factor, mask) }
    }

    pub(super) fn rs_set_state(&self, state: Raw) {
        unsafe { call!(self.raw(), 43, fn(Raw) -> (), state) }
    }

    pub(super) fn rs_set_viewports(&self, viewports: &[Viewport]) {
        unsafe { call!(self.raw(), 44, fn(u32, *const Viewport) -> (), viewports.len() as u32, viewports.as_ptr()) }
    }

    pub(super) fn copy_resource(&self, destination: &Com, source: &Com) {
        unsafe { call!(self.raw(), 47, fn(Raw, Raw) -> (), destination.raw(), source.raw()) }
    }

    /// Copies the rectangle `[left, top, right, bottom]` of `source` to `at` of `destination`.
    pub(super) fn copy_region(&self, destination: &Com, at: [u32; 2], source: &Com, [left, top, right, bottom]: [u32; 4]) {
        let region = Box3 { left, top, front: 0, right, bottom, back: 1 };
        unsafe {
            call!(
                self.raw(),
                46,
                fn(Raw, u32, u32, u32, u32, Raw, u32, *const Box3) -> (),
                destination.raw(),
                0,
                at[0],
                at[1],
                0,
                source.raw(),
                0,
                &region
            )
        }
    }

    pub(super) fn rs_set_scissor_rects(&self, rects: &[[i32; 4]]) {
        unsafe { call!(self.raw(), 45, fn(u32, *const [i32; 4]) -> (), rects.len() as u32, rects.as_ptr()) }
    }

    /// Writes `rows` of `pitch` bytes into the rectangle `[left, top, right, bottom]` of `resource`.
    pub(super) fn update_region(&self, resource: &Com, [left, top, right, bottom]: [u32; 4], rows: &[u8], pitch: u32) {
        let region = Box3 { left, top, front: 0, right, bottom, back: 1 };
        unsafe {
            call!(
                self.raw(),
                48,
                fn(Raw, u32, *const Box3, *const c_void, u32, u32) -> (),
                resource.raw(),
                0,
                &region,
                rows.as_ptr().cast(),
                pitch,
                0
            )
        }
    }

    pub(super) fn update_subresource<T>(&self, resource: &Com, data: &T) {
        unsafe {
            call!(
                self.raw(),
                48,
                fn(Raw, u32, *const c_void, *const c_void, u32, u32) -> (),
                resource.raw(),
                0,
                null(),
                (data as *const T).cast(),
                0,
                0
            )
        }
    }

    pub(super) fn clear_render_target(&self, target: &Com, color: &[f32; 4]) {
        unsafe { call!(self.raw(), 50, fn(Raw, *const [f32; 4]) -> (), target.raw(), color) }
    }

    pub(super) fn save(&self) -> Saved {
        let mut saved = Saved { viewport_count: VIEWPORT_SLOTS as u32, ..Saved::default() };
        let mut targets = [null_mut(); TARGET_SLOTS];
        let mut depth = null_mut();
        let mut one = null_mut();
        let mut factor = [0.0; 4];
        unsafe {
            let raw = self.raw();
            call!(raw, 89, fn(u32, *mut Raw, *mut Raw) -> (), TARGET_SLOTS as u32, targets.as_mut_ptr(), &mut depth);
            saved.targets = targets.map(|target| Com::take(target));
            saved.depth = Com::take(depth);
            call!(raw, 95, fn(*mut u32, *mut Viewport) -> (), &mut saved.viewport_count, saved.viewports.as_mut_ptr());
            saved.scissor_count = VIEWPORT_SLOTS as u32;
            call!(raw, 96, fn(*mut u32, *mut [i32; 4]) -> (), &mut saved.scissor_count, saved.scissors.as_mut_ptr());
            saved.scissor_count = saved.scissor_count.min(VIEWPORT_SLOTS as u32);
            saved.viewport_count = saved.viewport_count.min(VIEWPORT_SLOTS as u32);
            call!(raw, 94, fn(*mut Raw) -> (), &mut one);
            saved.rasterizer = Com::take(one);
            call!(raw, 91, fn(*mut Raw, *mut [f32; 4], *mut u32) -> (), &mut one, &mut factor, &mut saved.sample_mask);
            saved.blend = Com::take(one);
            saved.blend_factor = factor;
            call!(raw, 76, fn(*mut Raw, *mut Raw, *mut u32) -> (), &mut one, null_mut(), null_mut());
            saved.vertex_shader = Com::take(one);
            call!(raw, 74, fn(*mut Raw, *mut Raw, *mut u32) -> (), &mut one, null_mut(), null_mut());
            saved.pixel_shader = Com::take(one);
            call!(raw, 82, fn(*mut Raw, *mut Raw, *mut u32) -> (), &mut one, null_mut(), null_mut());
            saved.geometry_shader = Com::take(one);
            call!(raw, 78, fn(*mut Raw) -> (), &mut one);
            saved.input_layout = Com::take(one);
            call!(raw, 83, fn(*mut u32) -> (), &mut saved.topology);
            call!(raw, 79, fn(u32, u32, *mut Raw, *mut u32, *mut u32) -> (), 0, 1, &mut one, &mut saved.stride, &mut saved.offset);
            saved.vertex_buffer = Com::take(one);
            call!(raw, 72, fn(u32, u32, *mut Raw) -> (), 0, 1, &mut one);
            saved.vertex_constants = Com::take(one);
            call!(raw, 73, fn(u32, u32, *mut Raw) -> (), 0, 1, &mut one);
            saved.pixel_view = Com::take(one);
            call!(raw, 75, fn(u32, u32, *mut Raw) -> (), 0, 1, &mut one);
            saved.pixel_sampler = Com::take(one);
            call!(raw, 77, fn(u32, u32, *mut Raw) -> (), 0, 1, &mut one);
            saved.pixel_constants = Com::take(one);
        }
        saved
    }

    pub(super) fn restore(&self, saved: Saved) {
        let targets = saved.targets.each_ref().map(|target| raw_of(target.as_ref()));
        let bound = targets.iter().rposition(|target| !target.is_null()).map_or(0, |last| last + 1);
        self.om_set_render_targets(&targets[..bound], raw_of(saved.depth.as_ref()));
        self.rs_set_viewports(&saved.viewports[..saved.viewport_count as usize]);
        self.rs_set_scissor_rects(&saved.scissors[..saved.scissor_count as usize]);
        self.rs_set_state(raw_of(saved.rasterizer.as_ref()));
        self.om_set_blend_state(raw_of(saved.blend.as_ref()), &saved.blend_factor, saved.sample_mask);
        self.vs_set_shader(raw_of(saved.vertex_shader.as_ref()));
        self.ps_set_shader(raw_of(saved.pixel_shader.as_ref()));
        self.gs_set_shader(raw_of(saved.geometry_shader.as_ref()));
        self.ia_set_input_layout(raw_of(saved.input_layout.as_ref()));
        self.ia_set_topology(saved.topology);
        self.ia_set_vertex_buffer(raw_of(saved.vertex_buffer.as_ref()), saved.stride, saved.offset);
        self.vs_set_constant_buffers(&[raw_of(saved.vertex_constants.as_ref())]);
        self.ps_set_shader_resources(&[raw_of(saved.pixel_view.as_ref())]);
        self.ps_set_samplers(&[raw_of(saved.pixel_sampler.as_ref())]);
        self.ps_set_constant_buffers(&[raw_of(saved.pixel_constants.as_ref())]);
    }
}

/// What the composer changes on the immediate context, as the game left it.
#[derive(Default)]
pub(super) struct Saved {
    pub targets: [Option<Com>; TARGET_SLOTS],
    pub depth: Option<Com>,
    pub viewports: [Viewport; VIEWPORT_SLOTS],
    pub viewport_count: u32,
    pub scissors: [[i32; 4]; VIEWPORT_SLOTS],
    pub scissor_count: u32,
    pub rasterizer: Option<Com>,
    pub blend: Option<Com>,
    pub blend_factor: [f32; 4],
    pub sample_mask: u32,
    pub vertex_shader: Option<Com>,
    pub pixel_shader: Option<Com>,
    pub geometry_shader: Option<Com>,
    pub input_layout: Option<Com>,
    pub topology: u32,
    pub vertex_buffer: Option<Com>,
    pub stride: u32,
    pub offset: u32,
    pub vertex_constants: Option<Com>,
    pub pixel_view: Option<Com>,
    pub pixel_sampler: Option<Com>,
    pub pixel_constants: Option<Com>,
}

pub(super) fn chain_desc(chain: Raw) -> Option<SwapChainDesc> {
    let mut desc = SwapChainDesc::default();
    let result = unsafe { call!(chain, 12, fn(*mut SwapChainDesc) -> HRESULT, &mut desc) };
    succeeded(result).then_some(desc)
}

pub(super) fn chain_device(chain: Raw) -> Option<Device> {
    let mut raw = null_mut();
    unsafe { out(call!(chain, 7, fn(*const GUID, *mut Raw) -> HRESULT, &IID_DEVICE, &mut raw), raw).map(Device) }
}

#[cfg(test)]
pub(super) fn present(chain: &Com) -> HRESULT {
    unsafe { call!(chain.raw(), 8, fn(u32, u32) -> HRESULT, 0, 0) }
}

#[cfg(test)]
pub(super) fn shared_handle(resource: &Com) -> Option<HANDLE> {
    let mut handle = 0;
    let result = unsafe { call!(resource.raw(), 8, fn(*mut HANDLE) -> HRESULT, &mut handle) };
    succeeded(result).then_some(handle)
}

#[cfg(test)]
pub(super) fn create_nt_handle(resource1: &Com) -> Option<HANDLE> {
    const SHARED_READ_WRITE: u32 = 0x8000_0001;
    let mut handle = 0;
    let result = unsafe {
        call!(resource1.raw(), 13, fn(*const c_void, u32, *const u16, *mut HANDLE) -> HRESULT, null(), SHARED_READ_WRITE, null(), &mut handle)
    };
    succeeded(result).then_some(handle)
}

fn blob_bytes(blob: &Com) -> Vec<u8> {
    unsafe {
        let pointer = call!(blob.raw(), 3, fn() -> *const u8);
        let size = call!(blob.raw(), 4, fn() -> usize);
        std::slice::from_raw_parts(pointer, size).to_vec()
    }
}

#[cfg(test)]
type CreateDevice = unsafe extern "system" fn(Raw, u32, isize, u32, *const u32, u32, u32, *mut Raw, *mut u32, *mut Raw) -> HRESULT;
type CreateDeviceAndSwapChain =
    unsafe extern "system" fn(Raw, u32, isize, u32, *const u32, u32, u32, *const SwapChainDesc, *mut Raw, *mut Raw, *mut u32, *mut Raw) -> HRESULT;
type Compile = unsafe extern "system" fn(
    *const c_void,
    usize,
    *const u8,
    *const c_void,
    *const c_void,
    *const u8,
    *const u8,
    u32,
    u32,
    *mut Raw,
    *mut Raw,
) -> HRESULT;

pub(crate) fn export(library: &str, name: &CStr) -> usize {
    let wide: Vec<u16> = library.encode_utf16().chain([0]).collect();
    unsafe {
        let module = LoadLibraryW(wide.as_ptr());
        if module == 0 {
            return 0;
        }
        GetProcAddress(module, name.as_ptr().cast()).map_or(0, |function| function as usize)
    }
}

struct Exports {
    #[cfg(test)]
    create_device: usize,
    create_device_and_swap_chain: usize,
}

fn d3d11() -> &'static Exports {
    static EXPORTS: OnceLock<Exports> = OnceLock::new();
    EXPORTS.get_or_init(|| Exports {
        #[cfg(test)]
        create_device: export("d3d11.dll", c"D3D11CreateDevice"),
        create_device_and_swap_chain: export("d3d11.dll", c"D3D11CreateDeviceAndSwapChain"),
    })
}

#[cfg(test)]
pub(super) fn create_device(driver: u32) -> Option<(Device, Context)> {
    let function = d3d11().create_device;
    if function == 0 {
        return None;
    }
    let (mut device, mut context) = (null_mut(), null_mut());
    unsafe {
        let function = std::mem::transmute::<usize, CreateDevice>(function);
        let result = function(null_mut(), driver, 0, 0, null(), 0, SDK_VERSION, &mut device, null_mut(), &mut context);
        let device = out(result, device)?;
        Some((Device(device), Context(Com::take(context)?)))
    }
}

/// A 64-pixel swap chain on `window` with its own device, hardware first and WARP after.
pub(super) fn create_swap_chain(window: HWND) -> Option<(Com, Device)> {
    let function = d3d11().create_device_and_swap_chain;
    if function == 0 {
        return None;
    }
    let desc = SwapChainDesc {
        width: 64,
        height: 64,
        format: RGBA8,
        sample_count: 1,
        usage: RENDER_TARGET_OUTPUT,
        buffers: 1,
        window,
        windowed: 1,
        ..SwapChainDesc::default()
    };
    [DRIVER_HARDWARE, DRIVER_WARP].into_iter().find_map(|driver| {
        let (mut chain, mut device) = (null_mut(), null_mut());
        unsafe {
            let function = std::mem::transmute::<usize, CreateDeviceAndSwapChain>(function);
            let result = function(null_mut(), driver, 0, 0, null(), 0, SDK_VERSION, &desc, &mut chain, &mut device, null_mut(), null_mut());
            let device = out(result, device);
            Some((out(result, chain)?, Device(device?)))
        }
    })
}

pub(super) fn compile(source: &str, entry: &CStr, target: &CStr) -> Result<Vec<u8>, String> {
    const OPTIMIZATION_LEVEL3: u32 = 1 << 15;
    static FUNCTION: OnceLock<usize> = OnceLock::new();
    let function = *FUNCTION.get_or_init(|| export("d3dcompiler_47.dll", c"D3DCompile"));
    if function == 0 {
        return Err("d3dcompiler_47.dll has no D3DCompile".to_owned());
    }
    let (mut code, mut errors) = (null_mut(), null_mut());
    unsafe {
        let function = std::mem::transmute::<usize, Compile>(function);
        let result = function(
            source.as_ptr().cast(),
            source.len(),
            null(),
            null(),
            null(),
            entry.as_ptr().cast(),
            target.as_ptr().cast(),
            OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            &mut errors,
        );
        let errors = Com::take(errors).map(|blob| String::from_utf8_lossy(&blob_bytes(&blob)).into_owned());
        out(result, code).map(|blob| blob_bytes(&blob)).ok_or_else(|| errors.unwrap_or_else(|| format!("D3DCompile {result:#x}")))
    }
}
