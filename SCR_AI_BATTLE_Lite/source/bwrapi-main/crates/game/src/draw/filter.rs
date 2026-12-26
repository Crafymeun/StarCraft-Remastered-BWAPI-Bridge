use std::sync::atomic::{AtomicBool, Ordering};

use bwrapi_protocol::draw::{filter_kind, FILTER_PARAMS};

use super::Owned;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Filter {
    pub(crate) kind: u32,
    pub(crate) strength: f32,
    pub(crate) params: [f32; FILTER_PARAMS],
}

/// The filter of each session that set one. A render shows the top one over everything it drew.
pub(super) static FILTERS: Owned<Filter> = Owned::new();
pub(super) static FILTERED: AtomicBool = AtomicBool::new(false);

/// Kind 0 or a strength of 0 clears the owner's filter. `params` past [`FILTER_PARAMS`] are ignored, missing and NaN ones are 0.
pub fn filter_set(owner: usize, kind: u32, strength: f32, params: &[f32]) {
    let filter = (kind != 0 && strength > 0.0).then(|| {
        let mut values = [0.0; FILTER_PARAMS];
        for (value, param) in values.iter_mut().zip(params) {
            *value = if param.is_nan() { 0.0 } else { *param };
        }
        Filter { kind, strength: strength.min(1.0), params: values }
    });
    FILTERS.set(owner, filter, |filters| FILTERED.store(!filters.is_empty(), Ordering::Release));
}

pub fn clear_filter(owner: usize) {
    filter_set(owner, 0, 0.0, &[]);
}

pub(crate) fn current_filter() -> Option<Filter> {
    if !FILTERED.load(Ordering::Acquire) {
        return None;
    }
    FILTERS.top()
}

const SCANLINE_ROWS: usize = 4096;
const VIGNETTE_SIDE: usize = 64;

/// The size of the texture one full-screen quad stretches over the window: a tint is one pixel, scanlines one column of
/// window rows, a vignette a small grid the sampler smooths.
pub(crate) fn filter_size(kind: u32, window_height: u32) -> (usize, usize) {
    match kind {
        filter_kind::SCANLINE => (1, (window_height as usize).clamp(2, SCANLINE_ROWS)),
        filter_kind::VIGNETTE => (VIGNETTE_SIDE, VIGNETTE_SIDE),
        _ => (1, 1),
    }
}

fn channel(value: f32) -> u32 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u32
}

fn black(alpha: f32) -> u32 {
    channel(alpha) << 24
}

/// RGBA pixels (R in the low byte, straight alpha) of a filter at `size`. A tint takes red, green, blue and alpha from
/// its params (black and opaque when all are 0), scanlines darken every second window row, a vignette darkens toward
/// the corners.
pub(crate) fn filter_pixels(filter: &Filter, size: (usize, usize)) -> Vec<u32> {
    let strength = filter.strength;
    match filter.kind {
        filter_kind::TINT => {
            let [red, green, blue, alpha] = filter.params;
            let alpha = if filter.params == [0.0; FILTER_PARAMS] { 1.0 } else { alpha };
            vec![channel(red) | channel(green) << 8 | channel(blue) << 16 | channel(alpha * strength) << 24; size.0 * size.1]
        }
        filter_kind::SCANLINE => (0..size.1).map(|row| if row % 2 == 1 { black(strength) } else { 0 }).collect(),
        filter_kind::VIGNETTE => {
            let centered = |index: usize| (index as f32 + 0.5) / size.0 as f32 * 2.0 - 1.0;
            (0..size.0 * size.1)
                .map(|at| {
                    let (x, y) = (centered(at % size.0), centered(at / size.0));
                    let edge = ((x * x + y * y).sqrt() / std::f32::consts::SQRT_2).clamp(0.0, 1.0);
                    let ramp = ((edge - 0.4) / 0.6).clamp(0.0, 1.0);
                    black(strength * ramp * ramp * (3.0 - 2.0 * ramp))
                })
                .collect()
        }
        _ => vec![0; size.0 * size.1],
    }
}
