use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW};

use super::d3d::{self, Com, Context, Device, SubresourceData, TextureDesc, Viewport};
use super::*;
use crate::draw::ImageKey::Set;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];
const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

fn test_device() -> (Device, Context) {
    static DRIVER: OnceLock<u32> = OnceLock::new();
    let driver = *DRIVER.get_or_init(|| if d3d::create_device(d3d::DRIVER_HARDWARE).is_some() { d3d::DRIVER_HARDWARE } else { d3d::DRIVER_WARP });
    d3d::create_device(driver).expect("a D3D11 device")
}

#[test]
fn the_shader_of_the_unexplored_mask_is_told_by_what_it_draws() {
    let (device, context) = test_device();
    unexplored::tests::tells_the_mask_shader(&device, &context);
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ready_gpu() -> Arc<Gpu> {
    if let Err(error) = shaders() {
        panic!("shaders: {error}");
    }
    let (device, _) = test_device();
    let gpu = Gpu::new(device).expect("an immediate context");
    wait_until(|| gpu.ready());
    gpu
}

struct Pixels {
    width: u32,
    bytes: Vec<u8>,
}

impl Pixels {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * self.width + x) * 4) as usize;
        self.bytes[at..at + 4].try_into().unwrap()
    }
}

fn read(gpu: &Gpu, texture: &Com) -> Pixels {
    let desc = texture.texture_desc();
    let staging = TextureDesc { usage: d3d::USAGE_STAGING, bind: 0, cpu: d3d::CPU_READ, misc: 0, mip_levels: 1, ..desc };
    let staging = gpu.device.create_texture(&staging, &[]).expect("a staging texture");
    gpu.context.copy_resource(&staging, texture);
    let mapped = gpu.context.map(&staging, d3d::MAP_READ).expect("mapped");
    let row = desc.width as usize * 4;
    let mut bytes = Vec::with_capacity(row * desc.height as usize);
    for y in 0..desc.height as usize {
        let line = unsafe { std::slice::from_raw_parts(mapped.data.cast::<u8>().add(y * mapped.row_pitch as usize), row) };
        bytes.extend_from_slice(line);
    }
    gpu.context.unmap(&staging);
    Pixels { width: desc.width, bytes }
}

fn layer(gpu: &Gpu) -> Pixels {
    let frame = lock(&gpu.frame);
    read(gpu, &frame.layer.as_ref().expect("a layer").straight)
}

fn near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) -> bool {
    actual.iter().zip(expected).all(|(&a, e)| a.abs_diff(e) <= tolerance)
}

fn assert_near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    assert!(near(actual, expected, tolerance), "{actual:?} is not near {expected:?}");
}

fn partial(pixels: &Pixels, xs: std::ops::Range<u32>, y: u32) -> Vec<[u8; 4]> {
    xs.map(|x| pixels.at(x, y)).filter(|pixel| pixel[3] > 0 && pixel[3] < 255).collect()
}

impl Gpu {
    fn compose_all(&self, width: u32, height: u32, prims: &[Prim]) -> bool {
        self.compose(width, height, prims, &[[0, 0, width, height]], &[])
    }

    fn copy_all(&self, target: &GameTexture) -> bool {
        self.copy_into(target, &[[0, 0, target.width, target.height]])
    }
}

#[test]
fn shapes_fill_inside_stay_clear_outside_and_shade_their_edges() {
    let gpu = ready_gpu();
    let prims = [
        Prim::round_rect([10.5, 8.0, 40.0, 30.0], 4.0, 0.0, 0.0, RED),
        Prim::round_rect([10.0, 34.0, 40.0, 52.0], 3.0, 2.0, 0.0, YELLOW),
        Prim::ellipse([50.0, 4.0, 90.0, 44.0], 0.0, 0.0, GREEN),
        Prim::line([4.0, 56.0], [60.0, 56.0], 3.0, BLUE),
        Prim::triangle([[64.0, 46.0], [92.0, 46.0], [78.0, 62.0]], WHITE),
    ];
    assert!(gpu.compose_all(96, 64, &prims));
    let pixels = layer(&gpu);

    assert_eq!(pixels.at(25, 19), [255, 0, 0, 255]);
    assert_eq!(pixels.at(2, 2)[3], 0);
    let edge = pixels.at(10, 19);
    assert!((100..156).contains(&edge[3]), "{edge:?}");
    assert_near([edge[0], edge[1], edge[2], 255], [255, 0, 0, 255], 2);

    assert_eq!(pixels.at(10, 43), [255, 255, 0, 255]);
    assert_eq!(pixels.at(25, 43)[3], 0);

    assert_eq!(pixels.at(70, 24), [0, 255, 0, 255]);
    let rim = partial(&pixels, 46..56, 24);
    assert!(!rim.is_empty());
    assert!(rim.iter().all(|pixel| near([pixel[0], pixel[1], pixel[2], 255], [0, 255, 0, 255], 2)), "{rim:?}");
    assert_eq!(pixels.at(52, 6)[3], 0);

    assert_eq!(pixels.at(30, 56), [0, 0, 255, 255]);
    assert_eq!(pixels.at(30, 60)[3], 0);
    assert!(!partial(&pixels, 30..31, 54).is_empty() || !partial(&pixels, 30..31, 58).is_empty());

    assert_eq!(pixels.at(78, 50), [255, 255, 255, 255]);
    assert_eq!(pixels.at(65, 60)[3], 0);
}

#[test]
fn overlapping_translucent_shapes_blend_and_come_out_straight() {
    let gpu = ready_gpu();
    let half = |color: [f32; 4]| [color[0], color[1], color[2], 0.5];
    let square = |color| Prim::round_rect([0.0, 0.0, 16.0, 16.0], 0.0, 0.0, 0.0, color);
    assert!(gpu.compose_all(16, 16, &[square(half(RED)), square(half(BLUE))]));
    assert_near(layer(&gpu).at(8, 8), [85, 0, 170, 191], 2);

    let shadow = Prim::round_rect([20.0, 20.0, 40.0, 40.0], 2.0, 0.0, 4.0, [0.0, 0.0, 0.0, 1.0]);
    assert!(gpu.compose_all(64, 48, &[shadow]));
    let pixels = layer(&gpu);
    assert_eq!(pixels.at(30, 30)[3], 255);
    let soft = pixels.at(18, 30)[3];
    assert!((20..120).contains(&soft), "{soft}");
    assert_eq!(pixels.at(13, 30)[3], 0);
}

#[test]
fn a_feathered_square_box_fades_outward_without_creases_along_its_diagonals() {
    let gpu = ready_gpu();
    let shadow = Prim::round_rect([16.0, 16.0, 64.0, 64.0], 0.0, 0.0, 12.0, [0.0, 0.0, 0.0, 1.0]);
    assert!(gpu.compose_all(80, 80, &[shadow]));
    let pixels = layer(&gpu);
    let alpha = |x: u32, y: u32| i32::from(pixels.at(x, y)[3]);
    assert_eq!(alpha(40, 40), 255);
    assert_eq!(alpha(0, 0), 0);

    let diagonal: Vec<i32> = (0..=40).map(|k| alpha(40 - k, 40 - k)).collect();
    let across: Vec<i32> = (0..=40).map(|k| alpha(40 - k, 40)).collect();
    for line in [&diagonal, &across] {
        assert!(line.windows(2).all(|pair| pair[1] <= pair[0]), "{line:?}");
    }

    for y in [16, 20, 24, 28] {
        let row: Vec<i32> = (0..80).map(|x| alpha(x, y)).collect();
        assert!(row.windows(3).all(|three| (three[0] - 2 * three[1] + three[2]).abs() <= 4), "row {y}: {row:?}");
    }
    assert!(diagonal.windows(3).all(|three| (three[0] - 2 * three[1] + three[2]).abs() <= 4), "{diagonal:?}");
}

#[test]
fn a_triangle_of_no_area_draws_nothing() {
    let gpu = ready_gpu();
    let on_a_line = Prim::triangle([[4.0, 4.0], [12.0, 12.0], [28.0, 28.0]], WHITE);
    let one_point = Prim::triangle([[20.0, 6.0]; 3], WHITE);
    assert!(gpu.compose_all(32, 32, &[on_a_line, one_point]));
    assert!(layer(&gpu).bytes.chunks_exact(4).all(|pixel| pixel[3] == 0));
}

fn stripes(size: u32) -> Vec<u8> {
    (0..size * size).flat_map(|at| if at % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] }).collect()
}

fn white_then_transparent_red(size: u32, white_columns: u32) -> Vec<u8> {
    (0..size * size).flat_map(|at| if at % size < white_columns { [255; 4] } else { [255, 0, 0, 0] }).collect()
}

#[test]
fn images_shrink_through_mips_without_bleeding_transparent_color() {
    let gpu = ready_gpu();
    let (fine, edged) = ((1, Set(1)), (1, Set(2)));
    assert!(gpu.set_image(fine, 256, 256, Box::new(stripes(256)), Look::default()));
    assert!(gpu.set_image(edged, 64, 64, Box::new(white_then_transparent_red(64, 30)), Look::default()));
    assert!(!gpu.set_image(fine, 4, 4, Box::new(vec![0u8; 3]), Look::default()));
    wait_until(|| gpu.has_image(fine) && gpu.has_image(edged));

    let image = |image, target| Prim::image(image, None, target, WHITE);
    let prims = [image(fine, [0.0, 0.0, 16.0, 16.0]), image(edged, [32.0, 0.0, 48.0, 16.0])];
    assert!(gpu.compose_all(64, 32, &prims));
    let pixels = layer(&gpu);
    let gray = pixels.at(8, 8);
    assert!(gray[..3].iter().all(|&channel| (118..138).contains(&channel)) && gray[3] == 255, "{gray:?}");

    assert_eq!(pixels.at(34, 8), [255, 255, 255, 255]);
    assert_eq!(pixels.at(46, 8)[3], 0);
    let edge = partial(&pixels, 32..48, 8);
    assert!(!edge.is_empty());
    assert!(edge.iter().all(|pixel| pixel[0].abs_diff(pixel[1]) <= 3 && pixel[0].abs_diff(pixel[2]) <= 3 && pixel[1] >= 245), "{edge:?}");

    assert!(gpu.set_image(fine, 2, 2, Box::new([0u8, 0, 0, 255].repeat(4)), Look::default()));
    assert!(gpu.has_image(fine));
    wait_until(|| {
        assert!(gpu.compose_all(64, 32, &prims));
        layer(&gpu).at(8, 8) == [0, 0, 0, 255]
    });

    gpu.remove_owner(1);
    assert!(!gpu.has_image(fine) && !gpu.has_image(edged));
}

fn shared_texture(device: &Device, misc: u32, color: [u8; 4]) -> Com {
    let pixels = color.repeat(8 * 8);
    let desc = TextureDesc { misc, ..TextureDesc::new(8, 8, d3d::RGBA8, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE | d3d::BIND_RENDER_TARGET) };
    device.create_texture(&desc, &[SubresourceData { pixels: pixels.as_ptr().cast(), pitch: 32, slice_pitch: 0 }]).expect("a shared texture")
}

#[test]
fn textures_shared_by_another_device_open_and_draw() {
    let gpu = ready_gpu();
    let (other, other_context) = test_device();
    let legacy = shared_texture(&other, d3d::MISC_SHARED, [0, 255, 0, 255]);
    let nt = shared_texture(&other, d3d::MISC_SHARED | d3d::MISC_SHARED_NTHANDLE, [255, 0, 255, 255]);
    let (legacy_key, nt_key) = ((2, Set(1)), (2, Set(2)));
    let legacy_handle = legacy.query(&d3d::IID_DXGI_RESOURCE).and_then(|resource| d3d::shared_handle(&resource)).expect("a shared handle");
    let nt_handle = nt.query(&d3d::IID_DXGI_RESOURCE1).and_then(|resource| d3d::create_nt_handle(&resource)).expect("an NT handle");
    drop(other_context);

    assert!(!gpu.open_shared(legacy_key, legacy_handle, Look::default()), "a GetSharedHandle handle is not taken");
    assert!(gpu.open_shared(nt_key, nt_handle, Look::default()));
    unsafe { CloseHandle(nt_handle) };

    let image = |image, target| Prim::image(image, None, target, WHITE);
    assert!(gpu.compose_all(16, 8, &[image(nt_key, [8.0, 0.0, 16.0, 8.0])]));
    let pixels = layer(&gpu);
    assert_eq!(pixels.at(12, 4), [255, 0, 255, 255]);
}

#[test]
fn a_texture_made_inside_the_capture_is_handed_out_and_takes_the_layer() {
    let gpu = ready_gpu();
    let desc = TextureDesc::new(32, 24, d3d::RGBA8, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE);
    let (made, captured) = gpu.capture_created(32, 24, || gpu.device.create_texture(&desc, &[]));
    let (made, captured) = (made.expect("a texture"), captured.expect("a captured texture"));
    assert_eq!(captured.texture, made);
    assert_eq!((captured.width, captured.height), (32, 24));

    let (_, none) = gpu.capture_created(32, 24, || ());
    assert!(none.is_none());
    let (_, other_size) = gpu.capture_created(16, 24, || gpu.device.create_texture(&desc, &[]));
    assert!(other_size.is_none());
    let wide = TextureDesc { format: d3d::RGBA16F, ..desc };
    let (_, other_format) = gpu.capture_created(32, 24, || gpu.device.create_texture(&wide, &[]));
    assert!(other_format.is_none());
    let uncaptured = gpu.device.create_texture(&desc, &[]);
    assert!(uncaptured.is_some(), "a texture made outside a capture is made as before");

    assert!(gpu.compose_all(32, 24, &[Prim::ellipse([2.0, 2.0, 30.0, 22.0], 3.0, 0.0, [0.2, 0.6, 1.0, 0.7])]));
    assert!(gpu.copy_all(&captured));
    assert_eq!(read(&gpu, &captured.texture).bytes, layer(&gpu).bytes);
    assert!(gpu.compose_all(16, 16, &[]));
    assert!(!gpu.copy_all(&captured));
}

#[test]
fn composing_leaves_the_bound_state_as_it_was() {
    let gpu = ready_gpu();
    let bind = d3d::BIND_RENDER_TARGET | d3d::BIND_SHADER_RESOURCE;
    let texture = gpu.device.create_texture(&TextureDesc::new(8, 8, d3d::RGBA8, d3d::USAGE_DEFAULT, bind), &[]).unwrap();
    let target = gpu.device.create_target(&texture).unwrap();
    let blend = gpu.device.create_over_blend().unwrap();
    let rasterizer = gpu.device.create_solid_rasterizer(false).unwrap();
    let sampler = gpu.device.create_anisotropic_sampler().unwrap();
    let viewport = Viewport { x: 1.0, y: 2.0, width: 5.0, height: 6.0, min_depth: 0.0, max_depth: 1.0 };
    const POINT_LIST: u32 = 1;
    let context = &gpu.context;
    context.om_set_render_targets(&[target.raw()], std::ptr::null_mut());
    context.om_set_blend_state(blend.raw(), &[0.25; 4], 0xff);
    context.rs_set_state(rasterizer.raw());
    context.rs_set_viewports(&[viewport]);
    context.ia_set_topology(POINT_LIST);
    context.ps_set_samplers(&[sampler.raw()]);

    assert!(gpu.compose_all(8, 8, &[Prim::line([0.0, 0.0], [8.0, 8.0], 2.0, RED)]));
    let after = context.save();
    assert_eq!(after.targets[0].as_ref(), Some(&target));
    assert!(after.targets[1..].iter().all(Option::is_none));
    assert_eq!(after.blend.as_ref(), Some(&blend));
    assert_eq!((after.blend_factor, after.sample_mask), ([0.25; 4], 0xff));
    assert_eq!(after.rasterizer.as_ref(), Some(&rasterizer));
    assert_eq!(after.viewports[..after.viewport_count as usize], [viewport]);
    assert_eq!(after.topology, POINT_LIST);
    assert_eq!(after.pixel_sampler.as_ref(), Some(&sampler));
    assert!(after.vertex_shader.is_none() && after.pixel_shader.is_none() && after.input_layout.is_none());
    assert!(after.vertex_buffer.is_none() && after.vertex_constants.is_none() && after.pixel_view.is_none());
}

fn fading(color: [f32; 4], fade: [f32; 4], ramp: [f32; 4]) -> Paint {
    Paint { color, fade, ramp }
}

#[test]
fn a_fade_runs_from_its_first_color_to_its_second_along_its_ramp() {
    let gpu = ready_gpu();
    let across = Prim::RoundRect {
        rect: [0.0, 0.0, 64.0, 16.0],
        radius: 0.0,
        stroke: 0.0,
        feather: 0.0,
        turn: 0.0,
        paint: fading(RED, BLUE, [0.0, 8.0, 64.0, 8.0]),
        dash: Dash::default(),
    };
    let down = Prim::Ellipse {
        rect: [0.0, 16.0, 64.0, 48.0],
        stroke: 0.0,
        feather: 0.0,
        arc: [0.0; 2],
        paint: fading(GREEN, [0.0, 1.0, 0.0, 0.0], [32.0, 16.0, 32.0, 48.0]),
        dash: Dash::default(),
    };
    assert!(gpu.compose_all(64, 48, &[across, down]));
    let pixels = layer(&gpu);
    assert_near(pixels.at(0, 8), [255, 0, 0, 255], 8);
    assert_near(pixels.at(31, 8), [129, 0, 126, 255], 4);
    assert_near(pixels.at(63, 8), [0, 0, 255, 255], 8);
    let (top, middle, bottom) = (pixels.at(32, 17), pixels.at(32, 32), pixels.at(32, 46));
    assert!(top[3] > 230 && (110..146).contains(&middle[3]) && bottom[3] < 25, "{top:?} {middle:?} {bottom:?}");
    assert!(middle[1] == 255 && middle[0] == 0, "a fade of alpha keeps its color: {middle:?}");
}

#[test]
fn dashes_turn_on_and_off_along_a_line_and_around_an_outline() {
    let gpu = ready_gpu();
    let dashed =
        |phase| Prim::Line { from: [0.0, 8.0], to: [64.0, 8.0], width: 4.0, paint: Paint::solid(WHITE), dash: Dash { on: 8.0, period: 16.0, phase } };
    assert!(gpu.compose_all(64, 16, &[dashed(0.0)]));
    let pixels = layer(&gpu);
    let alpha = |x| pixels.at(x, 8)[3];
    assert_eq!([alpha(4), alpha(7), alpha(8), alpha(12), alpha(15), alpha(16), alpha(20)], [255, 255, 0, 0, 0, 255, 255]);
    assert!(gpu.compose_all(64, 16, &[dashed(0.5)]));
    let edge = layer(&gpu).at(7, 8)[3];
    assert!((100..156).contains(&edge), "a dash end between pixels is smoothed: {edge}");

    let frame = Prim::RoundRect {
        rect: [8.0, 8.0, 72.0, 72.0],
        radius: 0.0,
        stroke: 2.0,
        feather: 0.0,
        turn: 0.0,
        paint: Paint::solid(WHITE),
        dash: Dash { on: 7.75, period: 15.5, phase: 0.0 },
    };
    assert!(gpu.compose_all(80, 80, &[frame]));
    let pixels = layer(&gpu);
    let top = |x| pixels.at(x, 8)[3];
    let right = |y| pixels.at(71, y)[3];
    assert_eq!([top(12), top(20), top(28), top(36)], [255, 0, 255, 0]);
    assert_eq!([right(12), right(20)], [255, 0]);
    assert_eq!(pixels.at(40, 40)[3], 0);

    let ring = Prim::Ellipse {
        rect: [0.0, 0.0, 64.0, 64.0],
        stroke: 4.0,
        feather: 0.0,
        arc: [0.0; 2],
        paint: Paint::solid(WHITE),
        dash: Dash { on: 2.0 * std::f32::consts::PI * 30.0 / 32.0, period: 2.0 * std::f32::consts::PI * 30.0 / 16.0, phase: 0.0 },
    };
    assert!(gpu.compose_all(64, 64, &[ring]));
    let pixels = layer(&gpu);
    let lit: Vec<bool> = (0..720)
        .map(|step| {
            let angle = step as f32 / 720.0 * std::f32::consts::TAU;
            let (x, y) = (32.0 + 30.0 * angle.sin(), 32.0 - 30.0 * angle.cos());
            pixels.at(x as u32, y as u32)[3] > 128
        })
        .collect();
    let starts = (0..lit.len()).filter(|&at| lit[at] && !lit[(at + lit.len() - 1) % lit.len()]).count();
    assert_eq!(starts, 16, "the dashes are spread evenly around the circle");
}

#[test]
fn an_arc_fills_its_pie_slice_and_strokes_its_reach_with_round_ends() {
    let gpu = ready_gpu();
    let quarter = std::f32::consts::FRAC_PI_2;
    let pie = Prim::Ellipse {
        rect: [0.0, 0.0, 64.0, 64.0],
        stroke: 0.0,
        feather: 0.0,
        arc: [0.0, quarter],
        paint: Paint::solid(WHITE),
        dash: Dash::default(),
    };
    assert!(gpu.compose_all(64, 64, &[pie]));
    let pixels = layer(&gpu);
    let alpha = |x, y| pixels.at(x, y)[3];
    assert_eq!([alpha(48, 16), alpha(16, 16), alpha(16, 48), alpha(48, 48)], [255, 0, 0, 0]);
    assert!(alpha(33, 10) > 200 && alpha(30, 10) < 60, "the slice starts at the top: {} {}", alpha(33, 10), alpha(30, 10));

    let half = Prim::Ellipse {
        rect: [0.0, 0.0, 64.0, 64.0],
        stroke: 6.0,
        feather: 0.0,
        arc: [0.0, 2.0 * quarter],
        paint: Paint::solid(WHITE),
        dash: Dash::default(),
    };
    assert!(gpu.compose_all(64, 64, &[half]));
    let pixels = layer(&gpu);
    let alpha = |x, y| pixels.at(x, y)[3];
    assert_eq!([alpha(32, 3), alpha(61, 32), alpha(32, 60), alpha(3, 32), alpha(32, 32)], [255, 255, 255, 0, 0]);
    assert!(alpha(29, 3) > 180, "the start is rounded: {}", alpha(29, 3));
    assert_eq!(alpha(22, 4), 0);
}

#[test]
fn a_turned_box_turns_clockwise_around_its_middle() {
    let gpu = ready_gpu();
    let turned =
        |rect, turn| Prim::RoundRect { rect, radius: 0.0, stroke: 0.0, feather: 0.0, turn, paint: Paint::solid(WHITE), dash: Dash::default() };
    assert!(gpu.compose_all(64, 64, &[turned([20.0, 20.0, 44.0, 44.0], std::f32::consts::FRAC_PI_4)]));
    let pixels = layer(&gpu);
    let alpha = |x, y| pixels.at(x, y)[3];
    assert!(alpha(31, 16) > 128 && alpha(31, 13) == 0 && alpha(47, 31) > 128 && alpha(50, 31) == 0);
    assert_eq!([alpha(21, 21), alpha(42, 42), alpha(32, 32)], [0, 0, 255]);

    assert!(gpu.compose_all(64, 64, &[turned([12.0, 28.0, 52.0, 36.0], 30f32.to_radians())]));
    let pixels = layer(&gpu);
    assert_eq!((pixels.at(44, 39)[3], pixels.at(44, 24)[3]), (255, 0), "the right end goes down");
}

fn framed(size: u32) -> Vec<u8> {
    (0..size * size)
        .flat_map(|at| {
            let (x, y) = (at % size, at / size);
            if x < 2 || y < 2 || x >= size - 2 || y >= size - 2 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 0, 255]
            }
        })
        .collect()
}

#[test]
fn a_sliced_image_keeps_its_edges_and_stretches_its_middle() {
    let gpu = ready_gpu();
    let key = (3, Set(1));
    assert!(gpu.set_image(key, 8, 8, Box::new(framed(8)), Look::default()));
    wait_until(|| gpu.has_image(key));
    let sliced = Prim::Image { image: key, source: None, target: [0.0, 0.0, 32.0, 16.0], color: WHITE, turn: 0.0, slice: [2.0, 2.0, 2.0] };
    assert!(gpu.compose_all(32, 16, &[sliced]));
    let pixels = layer(&gpu);
    assert_near(pixels.at(1, 8), [255, 0, 0, 255], 2);
    assert_near(pixels.at(6, 8), [0, 255, 0, 255], 2);
    assert_near(pixels.at(16, 1), [255, 0, 0, 255], 2);
    assert_near(pixels.at(30, 8), [255, 0, 0, 255], 2);
    assert_near(pixels.at(25, 8), [0, 255, 0, 255], 2);
    assert!(gpu.compose_all(32, 16, &[Prim::image(key, None, [0.0, 0.0, 32.0, 16.0], WHITE)]));
    assert!(layer(&gpu).at(6, 8)[0] > 200, "unsliced, the edge stretches with the rest");
}

#[test]
fn a_clip_cuts_what_follows_until_it_is_let_go() {
    let gpu = ready_gpu();
    let prims = [
        Prim::Clip(Some([8.0, 8.0, 24.0, 24.0])),
        Prim::round_rect([0.0, 0.0, 32.0, 32.0], 0.0, 0.0, 0.0, RED),
        Prim::Clip(None),
        Prim::round_rect([0.0, 40.0, 32.0, 48.0], 0.0, 0.0, 0.0, GREEN),
    ];
    assert!(gpu.compose_all(32, 48, &prims));
    let pixels = layer(&gpu);
    assert_eq!([pixels.at(8, 8), pixels.at(23, 23)], [[255, 0, 0, 255]; 2]);
    assert_eq!([pixels.at(7, 16)[3], pixels.at(24, 16)[3], pixels.at(16, 7)[3], pixels.at(16, 24)[3]], [0; 4]);
    assert_eq!(pixels.at(2, 44), [0, 255, 0, 255]);
}

#[test]
fn premultiplied_pixels_draw_as_their_straight_twin_and_nearest_ones_keep_their_blocks() {
    let gpu = ready_gpu();
    let (straight, premultiplied) = ((4, Set(1)), (4, Set(2)));
    assert!(gpu.set_image(straight, 1, 1, Box::new(vec![200u8, 100, 50, 128]), Look::default()));
    assert!(gpu.set_image(premultiplied, 1, 1, Box::new(vec![100u8, 50, 25, 128]), Look { premultiplied: true, nearest: false }));
    let (smooth, blocky) = ((4, Set(3)), (4, Set(4)));
    let two = vec![0u8, 0, 0, 255, 255, 255, 255, 255];
    assert!(gpu.set_image(smooth, 2, 1, Box::new(two.clone()), Look::default()));
    assert!(gpu.set_image(blocky, 2, 1, Box::new(two), Look { premultiplied: false, nearest: true }));
    wait_until(|| [straight, premultiplied, smooth, blocky].iter().all(|key| gpu.has_image(*key)));
    let prims = [
        Prim::image(straight, None, [0.0, 0.0, 8.0, 8.0], WHITE),
        Prim::image(premultiplied, None, [8.0, 0.0, 16.0, 8.0], WHITE),
        Prim::image(smooth, None, [0.0, 8.0, 16.0, 16.0], WHITE),
        Prim::image(blocky, None, [0.0, 16.0, 16.0, 24.0], WHITE),
    ];
    assert!(gpu.compose_all(16, 24, &prims));
    let pixels = layer(&gpu);
    assert_near(pixels.at(4, 4), pixels.at(12, 4), 2);
    assert_near(pixels.at(4, 4), [200, 100, 50, 128], 3);
    assert_eq!([pixels.at(6, 20), pixels.at(9, 20)], [[0, 0, 0, 255], [255, 255, 255, 255]]);
    let between = pixels.at(6, 12);
    assert!((20..235).contains(&between[0]), "a smoothed image blends its pixels: {between:?}");
}

fn window(class: &str) -> isize {
    let class: Vec<u16> = class.encode_utf16().chain([0]).collect();
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let window_class = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: instance, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&window_class);
        CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 64, 64, 0, 0, instance, std::ptr::null())
    }
}

#[test]
fn the_present_of_a_chain_on_the_watched_window_gives_its_device() {
    let class = "bwrapi_gpu_test_game";
    let hwnd = window(class);
    assert_ne!(hwnd, 0);
    let (chain, chain_device) = d3d::create_swap_chain(hwnd).expect("a swap chain");

    assert!(patch::watch_presents("bwrapi_gpu_no_such_window"));
    let slot = patch::PRESENT_ENTRY.slot() as *const usize;
    let ours = unsafe { slot.read_volatile() };
    assert_ne!(ours, patch::PRESENT_ENTRY.original());
    d3d::present(&chain);
    assert!(current().is_none());

    assert!(patch::watch_presents(class));
    d3d::present(&chain);
    let taken = current().expect("the chain's device");
    assert_eq!(taken.device, chain_device);
    wait_until(|| taken.ready());
    assert_eq!(state(), State::Ready(taken.generation));
    d3d::present(&chain);
    assert!(Arc::ptr_eq(&current().expect("the same device"), &taken), "a device taken is not taken again on every Present");

    WANTED.store(true, Relaxed);
    reset();
    assert!(current().is_none());
    d3d::present(&chain);
    let again = current().expect("the device again");
    assert!(again.generation > taken.generation);
    assert_eq!(unsafe { slot.read_volatile() }, ours, "the entry is written once");

    lock(&CURRENT).take();
    drop((chain, again, taken));
    unsafe { DestroyWindow(hwnd) };
}

const PLAIN: font::Flow = font::Flow { wrap: 0.0, max_lines: 0, line_gap: 0.0, letter_gap: 0.0, align: 0, valign: 0 };

fn font_spec(owner: usize, name: &str, size: f32) -> Arc<font::FontSpec> {
    font::set(owner, 1, Some(name), size, 400, false).expect("an installed family");
    font::spec(owner, 1).expect("the font just set")
}

fn text(spec: &font::FontSpec, words: &str, flow: font::Flow, origin: [f32; 2], ink: [f32; 4]) -> TextPrim {
    TextPrim {
        layout: Arc::new(font::layout(spec, words.as_bytes(), crate::draw::Pen::Own(0), flow)),
        origin,
        scale: [1.0; 2],
        turn: 0.0,
        inks: vec![ink].into(),
        outline: 0.0,
        outline_color: [0.0; 4],
        shadow: None,
    }
}

/// Composes `prims` again until no text waits for its glyphs.
fn compose_drawn(gpu: &Gpu, width: u32, height: u32, prims: &[Prim]) -> bool {
    let start = Instant::now();
    loop {
        let composed = gpu.compose_all(width, height, prims);
        if !composed || !gpu.waiting.load(Relaxed) {
            return composed;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The left, top, right and bottom of the pixels whose alpha is above `alpha`; `None` when there are none.
fn inked(pixels: &Pixels, height: u32, alpha: u8) -> Option<[u32; 4]> {
    let mut bounds: Option<[u32; 4]> = None;
    for y in 0..height {
        for x in 0..pixels.width {
            if pixels.at(x, y)[3] > alpha {
                let [left, top, right, bottom] = bounds.get_or_insert([x, y, x, y]);
                (*left, *top, *right, *bottom) = ((*left).min(x), (*top).min(y), (*right).max(x), (*bottom).max(y));
            }
        }
    }
    bounds
}

#[test]
fn text_in_a_font_draws_its_glyphs_in_its_ink_where_its_layout_puts_them() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2001, "Segoe UI", 24.0);
    let hello = text(&spec, "Hello", PLAIN, [10.0, 8.0], GREEN);
    let width = hello.layout.width;
    assert!(compose_drawn(&gpu, 160, 48, &[Prim::Text(hello)]));
    let pixels = layer(&gpu);
    let [left, top, right, bottom] = inked(&pixels, 48, 0).expect("ink");
    assert!((10..=13).contains(&left), "{left}");
    assert!(top >= 8 && bottom < 8 + spec.size as u32 + 8, "{top} {bottom}");
    assert!((right as f32 - (10.0 + width)).abs() <= 2.0, "the ink ends where the measured width does: {right} {width}");
    let solid: Vec<_> = pixels.bytes.chunks_exact(4).filter(|pixel| pixel[3] == 255).collect();
    assert!(!solid.is_empty() && solid.iter().all(|pixel| pixel[..3] == [0, 255, 0]), "glyph stems are solid ink");
    assert!(!partial(&pixels, left..right, (top + bottom) / 2).is_empty(), "edges are smoothed");
}

#[test]
fn text_takes_its_place_in_the_order_of_the_prims_and_their_clip() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2002, "Segoe UI", 32.0);
    let mark = |ink| Prim::Text(text(&spec, "MM", PLAIN, [4.0, 4.0], ink));
    let cover = Prim::round_rect([0.0, 0.0, 80.0, 48.0], 0.0, 0.0, 0.0, BLUE);
    assert!(compose_drawn(&gpu, 80, 48, &[mark(WHITE), cover.clone()]));
    assert!(layer(&gpu).bytes.chunks_exact(4).all(|pixel| pixel == [0, 0, 255, 255]), "a later box covers the text");
    assert!(compose_drawn(&gpu, 80, 48, &[cover.clone(), mark(WHITE)]));
    assert!(layer(&gpu).bytes.chunks_exact(4).any(|pixel| pixel == [255, 255, 255, 255]));
    assert!(compose_drawn(&gpu, 80, 48, &[Prim::Clip(Some([0.0, 0.0, 24.0, 48.0])), mark(WHITE)]));
    let [_, _, right, _] = inked(&layer(&gpu), 48, 0).expect("ink");
    assert!(right < 24, "the clip cuts the text: {right}");
}

#[test]
fn an_outline_rings_each_glyph_below_every_glyph_and_a_shadow_lies_below_both() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2003, "Segoe UI", 32.0);
    let plain = text(&spec, "Il", PLAIN, [8.0, 4.0], WHITE);
    assert!(compose_drawn(&gpu, 96, 56, &[Prim::Text(plain.clone())]));
    let bare = inked(&layer(&gpu), 56, 128).expect("ink");
    let outlined = TextPrim { outline: 3.0, outline_color: RED, ..plain.clone() };
    assert!(compose_drawn(&gpu, 96, 56, &[Prim::Text(outlined.clone())]));
    let pixels = layer(&gpu);
    let ringed = inked(&pixels, 56, 128).expect("ink");
    assert!(ringed[0] + 3 >= bare[0] && ringed[0] + 2 <= bare[0], "the outline is 3 pixels outside: {ringed:?} {bare:?}");
    let middle = (bare[1] + bare[3]) / 2;
    assert_eq!(pixels.at(bare[0] - 2, middle), [255, 0, 0, 255], "outline color around");
    let stem = (bare[0]..bare[2]).find(|&x| pixels.at(x, middle)[..3] == [255, 255, 255]).expect("a white stem");
    assert_eq!(pixels.at(stem, middle), [255; 4], "the glyph lies above its outline");
    let shadowed = TextPrim { shadow: Some(Shadow { offset: [6.0, 6.0], sigma: 1.5, color: BLUE }), ..outlined };
    assert!(compose_drawn(&gpu, 96, 56, &[Prim::Text(shadowed)]));
    let pixels = layer(&gpu);
    let below = pixels.at(stem + 6, bare[3] + 7);
    assert!(below[2] > 200 && below[3] > 150, "the shadow lies offset below the text: {below:?}");
    assert_eq!(pixels.at(stem, middle), [255; 4]);
}

#[test]
fn characters_a_font_lacks_are_drawn_from_another_and_turned_text_turns_around_its_anchor() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2004, "Segoe UI", 28.0);
    assert!(compose_drawn(&gpu, 96, 48, &[Prim::Text(text(&spec, "가나", PLAIN, [4.0, 4.0], WHITE))]));
    let [left, _, right, _] = inked(&layer(&gpu), 48, 128).expect("Hangul from a fallback font");
    assert!(right - left > 40, "{left} {right}");
    let turned = TextPrim { turn: std::f32::consts::FRAC_PI_2, ..text(&spec, "Hello", PLAIN, [48.0, 4.0], WHITE) };
    assert!(compose_drawn(&gpu, 96, 96, &[Prim::Text(turned)]));
    let [left, top, right, bottom] = inked(&layer(&gpu), 96, 128).expect("ink");
    assert!(
        bottom - top > right - left && right <= 48 && top >= 3,
        "turned a quarter clockwise it runs down, left of its anchor: {left} {top} {right} {bottom}"
    );
}

#[test]
fn a_full_glyph_atlas_grows_and_still_draws_every_glyph() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2005, "Segoe UI", 64.0);
    let many: String = (0..400).map(|at| char::from_u32(0x4E00 + at).unwrap()).collect();
    let flow = font::Flow { wrap: 2000.0, ..PLAIN };
    let prim = Prim::Text(text(&spec, &many, flow, [0.0, 0.0], WHITE));
    assert!(compose_drawn(&gpu, 2048, 1024, &[prim]));
    assert!(lock(&gpu.frame).letters.size() > LETTERS_FIRST, "400 ideographs of 64 pixels do not fit the first atlas");
    let pixels = layer(&gpu);
    let inked_rows = (0..1024).filter(|&y| (0..2048).step_by(4).any(|x| pixels.at(x, y)[3] > 128)).count();
    assert!(inked_rows > 300, "{inked_rows}");
}

#[test]
fn a_text_shows_whole_once_its_glyphs_are_ready_and_glyphs_out_of_sight_are_not_made() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2006, "Segoe UI", 37.0);
    let words = text(&spec, "Fresh glyphs", PLAIN, [4.0, 4.0], WHITE);
    assert!(gpu.compose_all(320, 64, &[Prim::Text(words.clone())]));
    if gpu.waiting.load(Relaxed) {
        assert_eq!(inked(&layer(&gpu), 64, 0), None, "a text whose glyphs are not ready is not drawn in part");
    }
    assert!(compose_drawn(&gpu, 320, 64, &[Prim::Text(words.clone())]));
    assert!(inked(&layer(&gpu), 64, 0).is_some());
    let away = text(&spec, "Zq", PLAIN, [4000.0, 4.0], WHITE);
    assert!(gpu.compose_all(320, 64, &[Prim::Text(away.clone())]));
    assert!(!gpu.waiting.load(Relaxed), "a text off the layer waits for nothing");
    let clipped = [Prim::Clip(Some([0.0, 0.0, 1.0, 1.0])), Prim::Text(text(&spec, "Zq", PLAIN, [100.0, 30.0], WHITE))];
    assert!(gpu.compose_all(320, 64, &clipped));
    assert!(!gpu.waiting.load(Relaxed), "nor one outside its clip");
}

#[test]
fn a_huge_font_with_a_huge_outline_is_drawn_whole_and_sharp() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2007, "Segoe UI", 2048.0);
    let giant = TextPrim { scale: [0.5; 2], outline: 300.0, outline_color: RED, ..text(&spec, "I", PLAIN, [400.0, 0.0], WHITE) };
    assert!(compose_drawn(&gpu, 1200, 1500, &[Prim::Text(giant)]));
    let pixels = layer(&gpu);
    let [left, top, right, bottom] = inked(&pixels, 1500, 128).expect("ink");
    let middle = (top + bottom) / 2;
    let stem = (left..right).find(|&x| pixels.at(x, middle) == [255, 255, 255, 255]).expect("a white stem");
    assert!(stem >= left + 290 && stem <= left + 320, "the outline is 300 pixels wide: {left} {stem}");
    let edge: Vec<u8> = (stem - 3..stem + 3).map(|x| pixels.at(x, middle)[1]).collect();
    assert!(edge.iter().filter(|green| **green > 10 && **green < 245).count() <= 2, "a magnified edge stays sharp: {edge:?}");
    assert_eq!(pixels.at(left - 1, middle)[3], 0);
}

#[test]
fn a_full_glyph_atlas_is_emptied_once_and_the_layer_is_gathered_again() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2008, "Segoe UI", 80.0);
    lock(&gpu.frame).letters.last = 256;
    let first = text(&spec, "ABCDEFGHIJKL", PLAIN, [0.0, 0.0], WHITE);
    let second = text(&spec, "MNOPQRSTUVXZ", PLAIN, [0.0, 0.0], WHITE);
    assert!(compose_drawn(&gpu, 1024, 96, &[Prim::Text(first)]));
    assert!(compose_drawn(&gpu, 1024, 96, &[Prim::Text(second.clone())]));
    assert!(lock(&gpu.frame).letters.emptied, "the second text did not fit beside the first");
    let after = inked(&layer(&gpu), 96, 128).expect("ink");
    let fresh = ready_gpu();
    assert!(compose_drawn(&fresh, 1024, 96, &[Prim::Text(second)]));
    assert_eq!(inked(&layer(&fresh), 96, 128), Some(after), "drawn whole after the atlas was emptied");
}

#[test]
fn a_game_list_text_draws_over_the_size_it_measures() {
    let gpu = ready_gpu();
    let spec = font_spec(0x2009, "Segoe UI", 12.0);
    let flow = font::Flow { wrap: 60.0, ..PLAIN };
    let game = TextPrim { scale: [3.0; 2], ..text(&spec, "Measure the wrapped words", flow, [30.0, 30.0], WHITE) };
    let (width, height) = (game.layout.width * 3.0, game.layout.height * 3.0);
    assert!(compose_drawn(&gpu, 400, 300, &[Prim::Text(game)]));
    let [left, top, right, bottom] = inked(&layer(&gpu), 300, 0).expect("ink");
    assert!(left >= 30 && (right as f32 - (30.0 + width)).abs() <= 4.0, "{left} {right} {width}");
    assert!(top >= 30 && (bottom as f32) < 30.0 + height + 3.0, "{top} {bottom} {height}");
}

/// A screen `width` by `height`, black on its left half and white on its right, bound as the render target.
fn half_lit_screen(gpu: &Gpu, width: u32, height: u32) -> Com {
    let pixels: Vec<u8> = (0..width * height).flat_map(|at| if at % width < width / 2 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
    let initial = [SubresourceData { pixels: pixels.as_ptr().cast(), pitch: width * 4, slice_pitch: 0 }];
    let bind = d3d::BIND_RENDER_TARGET | d3d::BIND_SHADER_RESOURCE;
    let screen = gpu.device.create_texture(&TextureDesc::new(width, height, d3d::RGBA8, d3d::USAGE_DEFAULT, bind), &initial).unwrap();
    let target = gpu.device.create_target(&screen).unwrap();
    gpu.context.om_set_render_targets(&[target.raw()], std::ptr::null_mut());
    target
}

fn glass(blur: f32, darken: f32, desaturate: f32) -> Prim {
    Prim::Backdrop { rect: [16.0, 8.0, 112.0, 56.0], radius: 8.0, feather: 0.0, turn: 0.0, round: false, blur, darken, desaturate, at: [0.0; 2] }
}

#[test]
fn glass_blurs_the_screen_bound_when_its_sheet_is_drawn_and_leaves_the_target_bound() {
    let gpu = ready_gpu();
    let (width, height) = (128, 64);
    let screen = half_lit_screen(&gpu, width, height);
    let texture =
        gpu.device.create_texture(&TextureDesc::new(width, height, d3d::RGBA8, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE), &[]).unwrap();
    let sheet = GameTexture { texture, width, height };
    let tint = Prim::round_rect([16.0, 8.0, 112.0, 56.0], 8.0, 0.0, 0.0, [0.0, 0.0, 1.0, 0.25]);
    assert!(gpu.arm(vec![(sheet.clone(), Arc::new(vec![glass(16.0, 0.0, 0.0), tint]), vec![[0, 0, width, height]], Vec::new())], width, height));
    glass::fire_now(&gpu);
    assert_eq!(gpu.context.save().targets[0].as_ref(), Some(&screen), "the game's target is bound again");
    let pixels = read(&gpu, &sheet.texture);
    assert_eq!(pixels.at(4, 32)[3], 0, "nothing outside the glass");
    let row: Vec<u8> = (20..108).map(|x| pixels.at(x, 32)[0]).collect();
    assert!(row.windows(2).all(|pair| pair[1] + 2 >= pair[0]), "dark to light across the seam: {row:?}");
    let (dark, light) = (pixels.at(22, 32), pixels.at(106, 32));
    assert!(dark[0] < 16 && dark[2] > 50 && dark[3] == 255, "black under a quarter of blue: {dark:?}");
    assert!(light[0] > 180 && light[2] > 240, "white under it: {light:?}");
    let spread = row.iter().filter(|&&red| (24..=168).contains(&red)).count();
    assert!(spread >= 10, "the seam is spread over {spread} pixels");

    assert!(gpu.arm(vec![(sheet.clone(), Arc::new(vec![glass(4.0, 0.5, 1.0)]), vec![[0, 0, width, height]], Vec::new())], width, height));
    glass::fire_now(&gpu);
    let pixels = read(&gpu, &sheet.texture);
    let light = pixels.at(106, 32);
    assert!(light[0].abs_diff(128) <= 3 && light[0] == light[1] && light[1] == light[2], "white darkened by half: {light:?}");
}

#[test]
fn a_glass_sheet_the_game_does_not_draw_stops_waiting_for_it() {
    let gpu = ready_gpu();
    let texture = gpu.device.create_texture(&TextureDesc::new(8, 8, d3d::RGBA8, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE), &[]).unwrap();
    let sheet = GameTexture { texture, width: 8, height: 8 };
    let arm = || gpu.arm(vec![(sheet.clone(), Arc::new(vec![glass(4.0, 0.0, 0.0)]), vec![[0, 0, 8, 8]], Vec::new())], 8, 8);
    assert!(arm() && arm() && arm(), "a few updates may go by");
    assert!(!arm(), "then glass is composed at once, without its backdrop");
    let resting = (0..200).take_while(|_| !arm()).count();
    assert!(resting > 10 && resting < 200, "for a while, then the sheet is waited for again: {resting}");
    glass::fire_now(&gpu);
    assert!(arm() && arm() && arm(), "a sheet drawn again keeps its backdrop");
}

#[test]
fn a_text_waiting_for_glyphs_draws_those_of_a_nearby_quarter_pixel_or_leaves_its_kept_region_as_it_was() {
    let gpu = ready_gpu();
    let spec = font_spec(0x200a, "Segoe UI", 30.0);
    let at = |x: f32| text(&spec, "Quarter", PLAIN, [x, 4.0], WHITE);
    assert!(compose_drawn(&gpu, 200, 48, &[Prim::Text(at(4.0))]));
    assert!(gpu.compose_all(200, 48, &[Prim::Text(at(4.25))]));
    assert!(inked(&layer(&gpu), 48, 0).is_some(), "drawn at once from the glyphs a quarter pixel beside");
    assert!(compose_drawn(&gpu, 200, 48, &[Prim::Text(at(4.25))]));

    let red: Vec<u8> = (0..200 * 48).flat_map(|_| [255, 0, 0, 255]).collect();
    let initial = [SubresourceData { pixels: red.as_ptr().cast(), pitch: 200 * 4, slice_pitch: 0 }];
    let texture = gpu.device.create_texture(&TextureDesc::new(200, 48, d3d::RGBA8, d3d::USAGE_DEFAULT, d3d::BIND_SHADER_RESOURCE), &initial).unwrap();
    let sheet = GameTexture { texture, width: 200, height: 48 };
    let region = [Prim::Clip(Some([0.0, 0.0, 200.0, 48.0])), Prim::Text(text(&spec, "Zygote jinx", PLAIN, [4.0, 4.0], WHITE)), Prim::Clip(None)];
    assert!(gpu.compose(200, 48, &region, &[[0, 0, 200, 48]], &[true]));
    if gpu.waiting.load(Relaxed) && inked(&layer(&gpu), 48, 0).is_none() {
        assert!(gpu.copy_all(&sheet));
        assert_eq!(read(&gpu, &sheet.texture).at(100, 24), [255, 0, 0, 255], "the region keeps what it showed");
    }
    assert!(gpu.compose(200, 48, &region, &[[0, 0, 200, 48]], &[false]));
    assert!(gpu.copy_all(&sheet));
    assert_ne!(read(&gpu, &sheet.texture).at(100, 24), [255, 0, 0, 255], "a region without a drawing of its own is copied");
}
