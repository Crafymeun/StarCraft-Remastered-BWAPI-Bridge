//! The share of the game screen's height the world takes, as sessions ask for it. The session that asked last counts.
//! The game thread sets it at its passes through a match, sets it again after the game set its own, and gives the game
//! its own share back once no session asks, unless the game set another since.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use bwrapi_layout::Layout;
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};

use crate::lock;

static WANTS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());
static HELD: Mutex<Option<Held>> = Mutex::new(None);
/// A session asks, or the game still holds a share this module set.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// The share this module set and the game's own from before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    pub(crate) game: f32,
    pub(crate) written: f32,
}

/// Sets the owner's share, 0.5 to 1; `None` takes the owner's off.
pub fn set(owner: usize, share: Option<f32>) {
    let mut wants = lock(&WANTS);
    wants.retain(|(key, _)| *key != owner);
    wants.extend(share.map(|share| (owner, share)));
    if !wants.is_empty() {
        ACTIVE.store(true, Ordering::Release);
    }
}

#[cfg(test)]
pub(crate) fn wanted() -> Option<f32> {
    lock(&WANTS).last().map(|(_, share)| *share)
}

/// Called on the game thread at each of its passes.
pub(crate) fn apply(memory: &InProcessMemory, layout: &Layout, in_match: bool) {
    if !in_match || !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let Some(scene) = layout.render.scene else { return };
    let Ok(current) = memory.module_u32(scene.world_share).map(f32::from_bits) else { return };
    let next = {
        let wants = lock(&WANTS);
        let mut held = lock(&HELD);
        let next = step(wants.last().map(|(_, share)| *share), current, &mut held);
        ACTIVE.store(!wants.is_empty() || held.is_some(), Ordering::Release);
        next
    };
    if let Some(share) = next {
        unsafe { scene.set_world_share.at(memory.main_module().base_address)(share) };
    }
}

/// The share to set at a pass that finds `current`, if any, keeping what `held` tells of the game's own.
pub(crate) fn step(wanted: Option<f32>, current: f32, held: &mut Option<Held>) -> Option<f32> {
    match (wanted, *held) {
        (Some(share), Some(Held { game, written })) if current == written => {
            *held = Some(Held { game, written: share });
            (share != written).then_some(share)
        }
        (Some(share), _) => {
            *held = Some(Held { game: current, written: share });
            (share != current).then_some(share)
        }
        (None, Some(Held { game, written })) => {
            *held = None;
            (current == written && game != written).then_some(game)
        }
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests;
