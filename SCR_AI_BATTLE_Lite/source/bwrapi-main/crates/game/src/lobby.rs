//! A computer's race choice stands only in the live player table while the menus run, and the lobby colors only in the
//! menus; at match start the game draws Random races and colors and moves the rows.

use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU8};

use bwrapi_engine::lobby::live_table;
use bwrapi_engine::{stage, LobbyTable, LOBBY_RACE_SLOTS};
use bwrapi_layout::bwgame::{PLAYER_IDENTITY_ENTRY_STRIDE, PLAYER_IDENTITY_RACE_OFFSET, PLAYER_IDENTITY_TABLE_BYTES};
use bwrapi_layout::Layout;
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};

pub(crate) use bwrapi_layout::slot_type;

static SEEN: [AtomicU8; LOBBY_RACE_SLOTS] = [const { AtomicU8::new(0) }; LOBBY_RACE_SLOTS];
static COLORS: [AtomicU8; LOBBY_RACE_SLOTS] = [const { AtomicU8::new(0) }; LOBBY_RACE_SLOTS];
static KNOWN: AtomicBool = AtomicBool::new(false);
static MAP_CHANGED_AFTER_TABLE_READ: AtomicBool = AtomicBool::new(false);

pub(crate) fn in_menus(memory: &InProcessMemory, layout: &Layout) -> bool {
    stage::read_game_mode(memory, layout).is_ok_and(|mode| mode == bwrapi_layout::game_mode::MENU)
}

pub(crate) fn watch(memory: &InProcessMemory, layout: &Layout) {
    if !in_menus(memory, layout) {
        return;
    }
    let Some(table) = live_table(memory, layout, &layout.lobby_races) else { return };
    let mut rows = [0; PLAYER_IDENTITY_TABLE_BYTES];
    let mut colors = [0; LOBBY_RACE_SLOTS];
    let Some(root) = layout.root(|rva, buffer| memory.read_module(rva, buffer).is_ok()) else { return };
    if memory.read_into(table, &mut rows).is_err() || memory.read_into(root + layout.bwgame.lobby_colors_offset, &mut colors).is_err() {
        return;
    }
    for (seen, row) in SEEN.iter().zip(rows.chunks_exact(PLAYER_IDENTITY_ENTRY_STRIDE)) {
        seen.store(row[PLAYER_IDENTITY_RACE_OFFSET], Relaxed);
    }
    for (seen, color) in COLORS.iter().zip(colors) {
        seen.store(color, Relaxed);
    }
    KNOWN.store(true, Release);
    MAP_CHANGED_AFTER_TABLE_READ.store(false, Relaxed);
}

pub(crate) fn map_set() {
    MAP_CHANGED_AFTER_TABLE_READ.store(true, Relaxed);
}

/// A restart on another map has no lobby table behind it.
pub(crate) fn match_started() {
    if MAP_CHANGED_AFTER_TABLE_READ.swap(false, AcqRel) {
        KNOWN.store(false, Release);
    }
}

pub(crate) fn races() -> Option<LobbyTable> {
    KNOWN.load(Acquire).then(|| LobbyTable {
        races: std::array::from_fn(|slot| SEEN[slot].load(Relaxed)),
        colors: std::array::from_fn(|slot| COLORS[slot].load(Relaxed)),
    })
}

/// The local player's player slot and its race; none while it watches from an observer slot.
pub(crate) fn local_slot(memory: &InProcessMemory, layout: &Layout) -> Option<(u8, u8)> {
    let slot = bwrapi_engine::lobby::local_slot(memory, layout)?;
    let (kind, race) = *bwrapi_engine::lobby::rows(memory, layout)?.get(slot)?;
    (kind == slot_type::HUMAN).then_some((slot as u8, race))
}
