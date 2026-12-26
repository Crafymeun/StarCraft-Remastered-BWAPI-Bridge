use bwrapi_layout::bwgame::{
    ALLIANCE_ALLIED_VICTORY, ALLIANCE_NONE, BWGAME_FORCE_COUNT, BWGAME_PLAYER_COUNT, BWGAME_PLAYER_SLOTS, BWGAME_PLAYER_UNIT_COLOR_BYTES,
    BWGAME_UNIT_COUNT_TYPE_COUNT, PLAYER_IDENTITY_ENTRY_STRIDE, PLAYER_IDENTITY_NAME_BYTES, PLAYER_IDENTITY_NAME_OFFSET, PLAYER_IDENTITY_RACE_OFFSET,
    PLAYER_IDENTITY_STORM_OFFSET, PLAYER_IDENTITY_TABLE_BYTES, PLAYER_IDENTITY_TEAM_OFFSET, PLAYER_IDENTITY_TYPE_OFFSET, SUPPLY_TABLE_BYTES,
};
use bwrapi_layout::slot_type;
use bwrapi_layout::trigger::{node_bytes, MAX_TRIGGERS, TRIGGER_BYTES, TRIGGER_MODE_FLAG_BYTES};
use bwrapi_layout::{read_pointer, BwgameLayout, Layout};
use bwrapi_memory::ProcessMemoryExt;

use super::game::start_tiles;
use super::lobby_races;
use super::{i32_at, u32_at};
use crate::columns::{flag, Cell};
use crate::decode::bwgame::{read_current_resources, read_gathered_resources};
use crate::decode::participation::read_participation;
use crate::decode::scalars::{
    game_screen_width, id_slots, read_supply_max_by_race_from_tables, read_supply_provided_by_race_from_tables, read_supply_used_by_race_from_tables,
    slot_ids, waits_for, PlayerSlotBinding,
};
use crate::engine::{RenderInput, State, Target};
use crate::tables::*;

pub(super) type Identities = [u8; PLAYER_IDENTITY_TABLE_BYTES];

pub(super) struct Slots {
    pub identities: Identities,
    pub ids: [Option<u8>; BWGAME_PLAYER_COUNT],
}

/// A game slot and the player id its rows carry.
pub(super) type Place = (usize, u8);

impl Slots {
    /// The slots players hold.
    pub fn players(&self) -> Vec<Place> {
        self.ids.iter().enumerate().filter_map(|(slot, id)| Some((slot, (*id)?))).collect()
    }

    /// Every slot an id maps to, the id being the slot's number in the game's 12.
    pub fn every_slot(&self) -> Vec<Place> {
        id_slots(&self.identities).iter().enumerate().filter_map(|(id, slot)| Some((usize::from((*slot)?), id as u8))).collect()
    }
}

pub(super) fn read_slots(target: &Target) -> Option<Slots> {
    let mut identities = [0; PLAYER_IDENTITY_TABLE_BYTES];
    target.read_module(target.layout.scalars.player_identity_table_offset, &mut identities).ok()?;
    Some(Slots { ids: slot_ids(&identities), identities })
}

/// Each playable identity slot's network flags; `None` for a slot no network player holds, and every slot outside a
/// network match.
fn network_flags(target: &Target) -> Option<[Option<u32>; BWGAME_PLAYER_COUNT]> {
    let mut slots = [None; BWGAME_PLAYER_COUNT];
    let mut in_match = [0; 1];
    target.read_module(target.layout.scalars.session_network_in_match_offset, &mut in_match).ok()?;
    if in_match[0] != 1 {
        return Some(slots);
    }
    let mut to_game = [0; BWGAME_PLAYER_COUNT * 4];
    let mut flags = [0; BWGAME_PLAYER_COUNT * 4];
    target.read_module(target.layout.players.net_player_to_game, &mut to_game).ok()?;
    target.read_module(target.layout.players.net_player_flags, &mut flags).ok()?;
    for net in 0..BWGAME_PLAYER_COUNT {
        let slot = u32_at(&to_game, net * 4) as usize;
        if slot < BWGAME_PLAYER_COUNT {
            slots[slot] = Some(u32_at(&flags, net * 4));
        }
    }
    Some(slots)
}

const LIVE_TABLE_BYTES: usize = PLAYER_IDENTITY_ENTRY_STRIDE * BWGAME_PLAYER_SLOTS;

/// The live player table's rows of the 12 slots: the type the game rewrites as a player leaves (the identity table keeps
/// the type the match started with), and past the 8 playable slots the only entry of a slot.
fn live_table(target: &Target) -> Option<[u8; LIVE_TABLE_BYTES]> {
    let table = crate::lobby::live_table(target.memory, target.layout, &target.layout.lobby_races)?;
    let mut raw = [0; LIVE_TABLE_BYTES];
    target.read(table, &mut raw).ok()?;
    Some(raw)
}

fn word(raw: &[u8], base: usize, slot: usize) -> i32 {
    i32_at(raw, base + slot * 4)
}

const NAMES_MAX: usize = 0x480;
const _: () = {
    let (x64, x86) = (Layout::X64.replay, Layout::X86.replay);
    assert!(x64.player_name_rows * x64.player_name_bytes <= NAMES_MAX && x86.player_name_rows * x86.player_name_bytes <= NAMES_MAX);
    assert!(x64.player_name_rows >= BWGAME_PLAYER_COUNT && x86.player_name_rows >= BWGAME_PLAYER_COUNT);
};

/// The name the game keeps in UTF-8 for an identity slot, if it has written one; the identity table's own copy is in the system code page.
fn utf8_name(names: Option<&[u8]>, stride: usize, slot: usize) -> Option<&[u8]> {
    let row = names?.chunks_exact(stride).nth(slot)?;
    (row[0] != 0 && row.contains(&0)).then_some(row)
}

/// What the rows of one read share.
struct Reads<'a> {
    identities: &'a Identities,
    starts: [Option<(i16, i16)>; BWGAME_PLAYER_COUNT],
    network: Option<[Option<u32>; BWGAME_PLAYER_COUNT]>,
    live: Option<[u8; LIVE_TABLE_BYTES]>,
    picked: [Option<u8>; BWGAME_PLAYER_COUNT],
    utf8_names: Option<&'a [u8]>,
    actions: Option<super::actions::Actions>,
}

impl<'a> Reads<'a> {
    fn new(target: &Target, state: &State, root: &[u8], slots: &'a Slots, names: &'a mut [u8; NAMES_MAX]) -> Self {
        let replay = &target.layout.replay;
        let names = &mut names[..replay.player_name_rows * replay.player_name_bytes];
        let utf8_names = target.read_module(replay.header + replay.player_names, names).is_ok().then_some(&*names);
        Reads {
            identities: &slots.identities,
            starts: start_tiles(&target.layout.bwgame, root),
            network: network_flags(target),
            live: live_table(target),
            picked: state.lobby_picks.unwrap_or_default(),
            utf8_names,
            actions: super::actions::read(target),
        }
    }
}

/// BWGame root tables are indexed by game slot; the rows carry the player ids.
pub(super) fn players(target: &Target, state: &State, root: &[u8], slots: &Slots, table: &mut Players) {
    let mut names = [0; NAMES_MAX];
    let reads = Reads::new(target, state, root, slots, &mut names);
    let ids = slots.players();
    for &(slot, id) in &ids {
        let row = player_row(target, state, root, &reads, slot, id, &ids, table);
        table.push(row);
    }
}

/// A row for each of the 12 slots in id order; a row whose id maps to no slot has only its id.
pub(super) fn slot_players(target: &Target, state: &State, root: &[u8], slots: &Slots, table: &mut Players) {
    let mut names = [0; NAMES_MAX];
    let reads = Reads::new(target, state, root, slots, &mut names);
    let ids = slots.every_slot();
    for (id, slot) in id_slots(&slots.identities).into_iter().enumerate() {
        let id = id as u8;
        let row = match slot {
            Some(slot) => player_row(target, state, root, &reads, usize::from(slot), id, &ids, table),
            None => PlayerRow { id, ..PlayerRow::UNKNOWN },
        };
        table.push(row);
    }
}

#[allow(clippy::too_many_arguments)]
fn player_row(target: &Target, state: &State, root: &[u8], reads: &Reads, slot: usize, id: u8, ids: &[Place], table: &mut Players) -> PlayerRow {
    let b = &target.layout.bwgame;
    let playable = slot < BWGAME_PLAYER_COUNT;
    let entry = match playable {
        true => Some(&reads.identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE]),
        false => reads.live.as_ref().map(|live| &live[slot * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE]),
    };
    let live_type = reads.live.as_ref().map(|live| live[slot * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_TYPE_OFFSET]);
    let replay = &target.layout.replay;
    let mut row = PlayerRow { id, player_type: live_type.unwrap_or(u8::UNKNOWN), ..PlayerRow::UNKNOWN };
    if let Some(entry) = entry {
        let name = &entry[PLAYER_IDENTITY_NAME_OFFSET..][..PLAYER_IDENTITY_NAME_BYTES];
        let team = entry[PLAYER_IDENTITY_TEAM_OFFSET];
        row.race = entry[PLAYER_IDENTITY_RACE_OFFSET];
        row.lobby_race = lobby_races::storm_lobby_race(target, entry).or(reads.picked.get(slot).copied().flatten()).unwrap_or(u8::UNKNOWN);
        if let Some(name) = utf8_name(reads.utf8_names, replay.player_name_bytes, slot).or_else(|| name.contains(&0).then_some(name)) {
            row.name = table.add_game_text(name);
        }
        row.storm_id = u8::try_from(i32_at(entry, PLAYER_IDENTITY_STORM_OFFSET)).unwrap_or(u8::UNKNOWN);
        row.force = if (1..=BWGAME_FORCE_COUNT as u8).contains(&team) { team } else { 0 };
    }
    row.participating = match state.start_participation {
        Some(mask) if usize::from(id) < BWGAME_PLAYER_COUNT => flag(mask >> id & 1 != 0),
        _ => u8::UNKNOWN,
    };
    resources(&mut row, state, b, root, PlayerSlotBinding { slot_ordinal: slot as u8, player_id: id });
    if let Some(counts) = reads.actions.as_ref().and_then(|actions| actions.player(slot)) {
        (row.actions, row.effective_actions, row.apm, row.effective_apm) = counts;
    }
    appearance(&mut row, b, root, slot);
    row.left_game =
        live_type.map_or(u8::UNKNOWN, |kind| flag(matches!(kind, slot_type::NEUTRAL | slot_type::PLAYER_LEFT | slot_type::COMPUTER_LEFT)));
    row.waiting = match reads.network.map(|network| network.get(slot).copied().flatten()) {
        Some(flags) => flag(flags.is_some_and(waits_for)),
        None => u8::UNKNOWN,
    };
    statistics(&mut row, b, root, slot);
    if playable {
        row.pauses_left = root[b.pauses_left_offset + slot];
        row.victory = root[b.player_victory_status_offset + slot];
    }
    relations(&mut row, b, root, slot, ids);
    if let Some((x, y)) = reads.starts.get(slot).copied().flatten() {
        (row.start_x, row.start_y) = (x, y);
    }
    row
}
fn resources(row: &mut PlayerRow, state: &State, b: &BwgameLayout, root: &[u8], binding: PlayerSlotBinding) {
    let slot = binding.slot_index();
    if let Some(current) = read_current_resources(b, root, binding) {
        row.minerals = current.minerals;
        row.gas = current.gas;
    }
    if let Some(totals) = state.resource_totals.as_ref().and_then(|totals| totals.get(slot)) {
        row.repaired_minerals = totals.repaired_minerals;
        row.repaired_gas = totals.repaired_gas;
        row.refunded_minerals = totals.refunded_minerals;
        row.refunded_gas = totals.refunded_gas;
    }
    if let Some(gathered) = read_gathered_resources(b, root, binding) {
        row.gathered_minerals = gathered.gathered_minerals;
        row.gathered_gas = gathered.gathered_gas;
    }
    let supply = &root[b.supply_table_offset..][..SUPPLY_TABLE_BYTES];
    if let Some([zerg, terran, protoss]) = read_supply_used_by_race_from_tables(supply, slot as u8) {
        (row.supply_used_zerg, row.supply_used_terran, row.supply_used_protoss) = (zerg, terran, protoss);
    }
    if let Some([zerg, terran, protoss]) = read_supply_provided_by_race_from_tables(supply, slot as u8) {
        (row.supply_provided_zerg, row.supply_provided_terran, row.supply_provided_protoss) = (zerg, terran, protoss);
    }
    if let Some([zerg, terran, protoss]) = read_supply_max_by_race_from_tables(supply, slot as u8) {
        (row.supply_max_zerg, row.supply_max_terran, row.supply_max_protoss) = (zerg, terran, protoss);
    }
}

fn appearance(row: &mut PlayerRow, b: &BwgameLayout, root: &[u8], slot: usize) {
    row.color = root[b.player_color_index_offset + slot];
    let colors = root[b.player_unit_colors_offset + slot * BWGAME_PLAYER_UNIT_COLOR_BYTES..][..BWGAME_PLAYER_UNIT_COLOR_BYTES].try_into().unwrap();
    row.unit_colors = u64::from_le_bytes(colors);
}

fn statistics(row: &mut PlayerRow, b: &BwgameLayout, root: &[u8], slot: usize) {
    let fields: [(&mut i32, usize); 17] = [
        (&mut row.unit_score, b.player_score_unit_offset),
        (&mut row.kill_score, b.player_score_kill_offset),
        (&mut row.building_score, b.player_score_building_offset),
        (&mut row.razing_score, b.player_score_razing_offset),
        (&mut row.custom_score, b.player_score_custom_offset),
        (&mut row.units_lost, b.player_units_lost_offset),
        (&mut row.buildings_lost, b.player_buildings_lost_offset),
        (&mut row.factories_lost, b.player_factories_lost_offset),
        (&mut row.units_killed, b.player_units_killed_offset),
        (&mut row.buildings_razed, b.player_buildings_razed_offset),
        (&mut row.factories_razed, b.player_factories_razed_offset),
        (&mut row.units_total, b.player_units_total_offset),
        (&mut row.units_completed, b.player_units_completed_offset),
        (&mut row.units_produced, b.player_units_produced_offset),
        (&mut row.buildings_total, b.player_buildings_total_offset),
        (&mut row.buildings_completed, b.player_buildings_completed_offset),
        (&mut row.buildings_constructed, b.player_buildings_constructed_offset),
    ];
    for (field, base) in fields {
        *field = word(root, base, slot);
    }
    row.factories_total = word(root, b.player_factories_total_offset, slot);
    row.factories_completed = word(root, b.player_factories_completed_offset, slot);
}

/// The places of `ids` a player is allied to, allied in victory to and shares vision with, as masks of their ids.
fn relations(row: &mut PlayerRow, b: &BwgameLayout, root: &[u8], slot: usize, ids: &[Place]) {
    let id_mask =
        |include: &dyn Fn(usize) -> bool| ids.iter().filter(|(other, _)| include(*other)).fold(0, |mask: u16, (_, other_id)| mask | 1 << other_id);
    let alliances = &root[b.player_alliances_offset + slot * BWGAME_PLAYER_SLOTS..];
    row.allies = id_mask(&|other| alliances[other] != ALLIANCE_NONE);
    row.allied_victory = id_mask(&|other| alliances[other] == ALLIANCE_ALLIED_VICTORY);
    let vision = u32_at(root, b.player_vision_offset + slot * 4);
    row.shared_vision = id_mask(&|other| vision >> other & 1 != 0);
}

/// Whether each player takes part in the match: a unit owner, or a player a trigger creates or gives units to.
/// Only game frame 0 still holds the match's start units and trigger lists.
pub(super) fn start_participation(target: &Target, root: &[u8], slots: &Slots) -> Option<u8> {
    let Slots { identities, ids } = slots;
    if root.len() < target.layout.bwgame.frame_count_offset + 4 || u32_at(root, target.layout.bwgame.frame_count_offset) != 0 {
        return None;
    }
    let records = trigger_records(target)?;
    let mut counts = [[0u32; BWGAME_UNIT_COUNT_TYPE_COUNT]; BWGAME_PLAYER_COUNT];
    let mut teams = [0u8; BWGAME_PLAYER_COUNT];
    for (slot, id) in ids.iter().enumerate().take(BWGAME_PLAYER_COUNT) {
        let Some(id) = id.map(usize::from).filter(|id| *id < BWGAME_PLAYER_COUNT) else { continue };
        teams[id] = identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_TEAM_OFFSET];
        for (unit_type, count) in counts[id].iter_mut().enumerate() {
            let at = target.layout.bwgame.unit_count_all_offset + (unit_type * BWGAME_PLAYER_SLOTS + slot) * 4;
            *count = u32::try_from(i32_at(root, at)).ok()?;
        }
    }
    let lists: [Vec<&[u8]>; BWGAME_PLAYER_COUNT] = std::array::from_fn(|executor| records[executor].chunks_exact(TRIGGER_BYTES).collect());
    Some(read_participation(&counts, &lists, &teams))
}

/// The records of each executor's list, back to back; `None` while the lists do not hold the map's triggers or a list fails its checks.
/// Per executor: last node, first node, count; a node is prev/next then the trigger record; the list closes on the head.
pub(super) fn trigger_records(target: &Target) -> Option<[Vec<u8>; BWGAME_PLAYER_COUNT]> {
    let mut mode = [0u8; TRIGGER_MODE_FLAG_BYTES + 8];
    let mode = &mut mode[..TRIGGER_MODE_FLAG_BYTES + target.layout.pointer_bytes];
    target.read_module(target.layout.players.participation_mode, mode).ok()?;
    if mode.iter().any(|byte| *byte != 0) {
        return None;
    }
    let word = target.layout.pointer_bytes;
    let rva = target.layout.players.participation_table;
    let mut table = vec![0u8; BWGAME_PLAYER_COUNT * 3 * word];
    target.read_module(rva, &mut table).ok()?;
    let table_address = target.module.range_address(rva, table.len())?;
    let mut records: [Vec<u8>; BWGAME_PLAYER_COUNT] = Default::default();
    let mut node_raw = vec![0u8; node_bytes(word)];
    let mut walked = 0usize;
    for (executor, list) in records.iter_mut().enumerate() {
        let head = executor * 3 * word;
        let sentinel = table_address + head;
        let last = read_pointer(&table, head, word)?;
        let mut node = read_pointer(&table, head + word, word)?;
        let count = read_pointer(&table, head + 2 * word, word)?;
        walked = walked.checked_add(count).filter(|total| *total <= MAX_TRIGGERS)?;
        let mut previous = sentinel;
        for _ in 0..count {
            if node == sentinel || node == 0 {
                return None;
            }
            target.read(node, &mut node_raw).ok()?;
            if read_pointer(&node_raw, 0, word)? != previous {
                return None;
            }
            list.extend_from_slice(&node_raw[2 * word..]);
            previous = node;
            node = read_pointer(&node_raw, word, word)?;
        }
        if node != sentinel || last != previous {
            return None;
        }
    }
    Some(records)
}

pub(super) fn unit_counts(layout: &BwgameLayout, root: &[u8], places: &[Place], table: &mut UnitCounts) {
    let count = |table: usize, at: usize| u32::try_from(i32_at(root, table + at)).unwrap_or(u32::UNKNOWN);
    for &(slot, id) in places {
        for unit_type in 0..BWGAME_UNIT_COUNT_TYPE_COUNT {
            let at = (unit_type * BWGAME_PLAYER_SLOTS + slot) * 4;
            let row = UnitCountRow {
                player: id,
                unit_type: unit_type as u16,
                all: count(layout.unit_count_all_offset, at),
                completed: count(layout.unit_count_completed_offset, at),
                killed: count(layout.unit_count_killed_offset, at),
                dead: count(layout.unit_count_dead_offset, at),
            };
            if [row.all, row.completed, row.killed, row.dead].iter().any(|count| *count != 0) {
                table.push(row);
            }
        }
    }
}

pub(super) fn viewport(target: &Target, state: &State, table: &mut Viewport) -> bool {
    let scalars = &target.layout.scalars;
    let (Some(x), Some(y)) = (target.module_u32(scalars.viewport_map_x_offset), target.module_u32(scalars.viewport_map_y_offset)) else {
        return false;
    };
    let (mouse_x, mouse_y) = mouse(target).unwrap_or((i32::UNKNOWN, i32::UNKNOWN));
    let screen_value = |offset| target.module_u32(offset).map_or(i32::UNKNOWN, |max| max as i32);
    let commands = &target.layout.commands;
    let width = target.module_u32(scalars.game_screen_offset);
    let zoom = target.module_u32(scalars.game_screen_zoom_offset).map_or(f32::UNKNOWN, f32::from_bits);
    let screen_width = match width {
        Some(width) if zoom.is_finite() && zoom > 0.0 => game_screen_width(width, zoom) as i32,
        _ => i32::UNKNOWN,
    };
    let render = state.render.unwrap_or(RenderInput { width: i32::UNKNOWN, height: i32::UNKNOWN, hd: u8::UNKNOWN });
    table.push(ViewportRow {
        x: x as i32,
        y: y as i32,
        mouse_x,
        mouse_y,
        screen_max_x: screen_value(commands.screen_max_x),
        screen_max_y: screen_value(commands.screen_max_y),
        width: width.map_or(i32::UNKNOWN, |width| width as i32),
        height: screen_value(scalars.game_screen_offset + 4),
        zoom,
        chat_mode: target.module_u8(scalars.chat_box_mode_offset).unwrap_or(u8::UNKNOWN),
        screen_width,
        screen_height: target.layout.render.screen_height as i32,
        render_width: render.width,
        render_height: render.height,
        hd: render.hd,
        menu_open: u8::from(menu_open(target)),
    });
    true
}

/// Whether the newest screen the game lists over the match is not a console dialog: a menu opens over them.
fn menu_open(target: &Target) -> bool {
    let Some(scene) = target.layout.render.scene else { return false };
    let menu = crate::menu::Menu::new(target.memory, target.layout);
    let Some(newest) = target.module.range_address(target.layout.dialogs.first_dialog, target.layout.pointer_bytes).and_then(|at| menu.pointer(at))
    else {
        return false;
    };
    let name = menu.name(newest);
    !scene.dialogs.iter().any(|console| console.eq_ignore_ascii_case(&name))
}

fn mouse(target: &Target) -> Option<(i32, i32)> {
    let layout = target.layout.mouse;
    let holder = target.module_pointer(layout.pointer)?;
    let point = target.memory.pointer_at(holder, target.layout.pointer_bytes)?.checked_add(layout.offset)?;
    let mut raw = [0; 8];
    target.read(point, &mut raw).ok()?;
    Some((i32::from_le_bytes(raw[..4].try_into().ok()?), i32::from_le_bytes(raw[4..].try_into().ok()?)))
}
