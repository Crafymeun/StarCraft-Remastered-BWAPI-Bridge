use bwrapi_layout::{read_pointer, ActionsLayout, Layout, ACTION_KINDS, ACTION_KIND_ALL, ACTION_KIND_EFFECTIVE, ACTION_PLAYERS};

use super::game::game_speed_delay_ms;
use super::{i32_at, u32_at};
use crate::columns::Cell;
use crate::engine::Target;

const COUNTS_BYTES: usize = ACTION_PLAYERS * ACTION_KINDS * 4;
const READ_MAX: usize = 0x100;

/// Where the newest node's read starts, and how long it is.
const fn node_span(layout: &ActionsLayout) -> (usize, usize) {
    let start = if layout.node_time < layout.node_totals { layout.node_time } else { layout.node_totals };
    let end = if layout.node_time + 4 > layout.node_totals + COUNTS_BYTES { layout.node_time + 4 } else { layout.node_totals + COUNTS_BYTES };
    (start, end - start)
}

const _: () = {
    let (x64, x86) = (&Layout::X64.actions, &Layout::X86.actions);
    assert!(x64.weighted + COUNTS_BYTES <= READ_MAX && x86.weighted + COUNTS_BYTES <= READ_MAX);
    assert!(node_span(x64).1 <= READ_MAX && node_span(x86).1 <= READ_MAX);
};

pub(super) struct Actions {
    layout: &'static ActionsLayout,
    weighted: [u8; COUNTS_BYTES],
    totals: [u8; COUNTS_BYTES],
    elapsed_ms: Option<u32>,
}

/// The counter and its newest node, one read each.
pub(super) fn read(target: &Target) -> Option<Actions> {
    let layout = &target.layout.actions;
    let width = target.layout.pointer_bytes;
    let mut head = [0; READ_MAX];
    let head = &mut head[..layout.weighted + COUNTS_BYTES];
    target.read_module(layout.counter, head).ok()?;
    if read_pointer(head, layout.node_count, width)? == 0 {
        return None;
    }
    let node = read_pointer(head, layout.first_node, width)?;
    let (start, len) = node_span(layout);
    let mut raw = [0; READ_MAX];
    let raw = &mut raw[..len];
    target.read(node.checked_add(start)?, raw).ok()?;
    let time = u32_at(raw, layout.node_time - start);
    Some(Actions {
        layout,
        weighted: head[layout.weighted..][..COUNTS_BYTES].try_into().ok()?,
        totals: raw[layout.node_totals - start..][..COUNTS_BYTES].try_into().ok()?,
        elapsed_ms: frame_ms(target).map(|ms| time.wrapping_add(ms)),
    })
}

/// The frame duration the game's APM display takes.
fn frame_ms(target: &Target) -> Option<u32> {
    let layout = &target.layout.actions;
    if target.module_u32(target.layout.scenario.is_replay)? != 0 {
        let speed = usize::from(target.module_u8(layout.replay_speed)?);
        return target.module_u32(layout.replay_frame_ms + speed * 4);
    }
    match target.module_u32(layout.frame_ms_mode)? {
        0 => game_speed_delay_ms(target),
        mode => target.module_u32(layout.mode_frame_ms.checked_add((mode as usize).checked_mul(4)?)?),
    }
}

impl Actions {
    /// Actions, effective actions, APM and effective APM of the counter's player index.
    pub fn player(&self, index: usize) -> Option<(i32, i32, i32, i32)> {
        if index >= ACTION_PLAYERS {
            return None;
        }
        let at = |kind| (index * ACTION_KINDS + kind) * 4;
        let rate = |kind| self.elapsed_ms.map_or(i32::UNKNOWN, |ms| self.rate(f32::from_bits(u32_at(&self.weighted, at(kind))), ms));
        Some((
            i32_at(&self.totals, at(ACTION_KIND_ALL)),
            i32_at(&self.totals, at(ACTION_KIND_EFFECTIVE)),
            rate(ACTION_KIND_ALL),
            rate(ACTION_KIND_EFFECTIVE),
        ))
    }

    fn rate(&self, weighted: f32, elapsed_ms: u32) -> i32 {
        let layout = self.layout;
        let fresh = f64::from(-(elapsed_ms as f32 / layout.time_constant_ms)).exp() as f32;
        let covered = 1.0 - fresh;
        let coverage = if covered > layout.least_coverage { covered } else { layout.least_coverage };
        (weighted / (coverage * layout.minutes_per_time_constant)) as i32
    }
}
