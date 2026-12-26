use bwrapi_layout::bwgame::victory_status;
use bwrapi_layout::bwgame::{
    BWGAME_FORCE_COUNT, BWGAME_FORCE_NAME_BYTES, BWGAME_LEADERBOARD_BYTES, BWGAME_LOCATION_BYTES, BWGAME_LOCATION_COUNT, BWGAME_MAP_FILE_NAME_BYTES,
    BWGAME_MAP_TITLE_BYTES, BWGAME_NEUTRAL_PLAYER, BWGAME_PLAYER_COUNT, BWGAME_PLAYER_SLOTS, BWGAME_SWITCH_COUNT, BWGAME_UNIT_COUNT_TYPE_COUNT,
    GAME_SPEED_PRIMARY_DELAYS_BYTES, LEADERBOARD_ACTION, LEADERBOARD_COMPUTERS, LEADERBOARD_GOAL, LEADERBOARD_LABEL, LEADERBOARD_SUBJECT,
    PLAYER_IDENTITY_ENTRY_STRIDE, PLAYER_IDENTITY_RACE_OFFSET,
};
use bwrapi_layout::BwgameLayout;

use super::players::{Place, Slots};
use super::{i32_at, u16_at, u32_at};
use crate::columns::{flag, Cell};
use crate::decode::bwgame::canonical_start_tile;
use crate::decode::scalars::{id_slots, session_flag, session_latency_raw};
use crate::decode::text::decode;
use crate::engine::{Scenario, State, Target};
use crate::tables::*;

fn tileset(layout: &BwgameLayout) -> (usize, usize) {
    (layout.tileset_offset, size_of::<u16>())
}

fn map_path(layout: &BwgameLayout) -> (usize, usize) {
    (layout.map_file_name_offset, BWGAME_MAP_FILE_NAME_BYTES)
}

fn map_title(layout: &BwgameLayout) -> (usize, usize) {
    (layout.map_title_offset, BWGAME_MAP_TITLE_BYTES)
}

fn neutral_color(layout: &BwgameLayout) -> (usize, usize) {
    (layout.player_color_index_offset + BWGAME_NEUTRAL_PLAYER, size_of::<u8>())
}

fn countdown_seconds(layout: &BwgameLayout) -> (usize, usize) {
    (layout.countdown_seconds_offset, size_of::<u32>())
}

fn elapsed_time(layout: &BwgameLayout) -> (usize, usize) {
    (layout.elapsed_time_offset, size_of::<u32>())
}

fn campaign_mission(layout: &BwgameLayout) -> (usize, usize) {
    (layout.campaign_mission_offset, size_of::<u16>())
}

fn objectives_string(layout: &BwgameLayout) -> (usize, usize) {
    (layout.objectives_string_offset, size_of::<u32>())
}

fn leaderboard(layout: &BwgameLayout) -> (usize, usize) {
    (layout.leaderboard_offset, BWGAME_LEADERBOARD_BYTES)
}

fn countdown_paused(layout: &BwgameLayout) -> (usize, usize) {
    (layout.countdown_paused_offset, size_of::<u8>())
}

fn victory_status(layout: &BwgameLayout) -> (usize, usize) {
    (layout.player_victory_status_offset, BWGAME_PLAYER_SLOTS)
}

fn switches_and_locations(layout: &BwgameLayout) -> (usize, usize) {
    (layout.switches_offset, layout.locations_offset + BWGAME_LOCATION_COUNT * BWGAME_LOCATION_BYTES - layout.switches_offset)
}

/// The (offset, length) of one field of the BWGame root.
type FieldSpan = fn(&BwgameLayout) -> (usize, usize);

/// What `game` reads of the root, a field each.
const GAME_SPANS: [FieldSpan; 11] = [
    tileset,
    campaign_mission,
    map_path,
    map_title,
    neutral_color,
    objectives_string,
    countdown_seconds,
    elapsed_time,
    leaderboard,
    countdown_paused,
    victory_status,
];
const MAX_SPANS: usize = GAME_SPANS.len() + 1;

/// The BWGame spans `game` and the switch and location tables read, (offset, length) by ascending offset, and how many there are.
pub(super) fn root_spans(layout: &BwgameLayout, game: bool, tables: bool) -> ([(usize, usize); MAX_SPANS], usize) {
    let mut spans = [(0, 0); MAX_SPANS];
    let mut len = 0;
    if game {
        for field in GAME_SPANS {
            spans[len] = field(layout);
            len += 1;
        }
    }
    if tables {
        spans[len] = switches_and_locations(layout);
        len += 1;
    }
    spans[..len].sort_unstable();
    (spans, len)
}

fn span(root: &[u8], (offset, len): (usize, usize)) -> &[u8] {
    &root[offset..][..len]
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or_default()
}

pub(super) fn start_tiles(layout: &BwgameLayout, root: &[u8]) -> [Option<(i16, i16)>; BWGAME_PLAYER_COUNT] {
    let positions = &root[layout.start_positions_offset..][..BWGAME_PLAYER_COUNT * 4];
    let mut tiles = [None; BWGAME_PLAYER_COUNT];
    for (slot, position) in positions.chunks_exact(4).take(BWGAME_PLAYER_COUNT).enumerate() {
        let x = i16::from_le_bytes([position[0], position[1]]);
        let y = i16::from_le_bytes([position[2], position[3]]);
        tiles[slot] = canonical_start_tile(x, y);
    }
    tiles
}

pub(super) fn game_speed_delay_ms(target: &Target) -> Option<u32> {
    game_speed_entry(target, target.layout.scalars.game_speed_primary_delays_offset)
}

fn game_speed(target: &Target) -> Option<u8> {
    let pointer = target.module_pointer(target.layout.scalars.game_speed_pointer_offset)?;
    // The speed index follows the speed object's vtable pointer.
    let index = target.u32_at(pointer.checked_add(target.layout.pointer_bytes)?)?;
    u8::try_from(index).ok().filter(|index| usize::from(*index) < GAME_SPEED_PRIMARY_DELAYS_BYTES / 4)
}

fn game_speed_entry(target: &Target, table: usize) -> Option<u32> {
    let index = usize::from(game_speed(target)?);
    let mut entries = [0; GAME_SPEED_PRIMARY_DELAYS_BYTES];
    target.read_module(table, &mut entries).ok()?;
    Some(u32_at(&entries, index * 4))
}

/// The local player's result from the victory status the game keeps for its slot, 0 until that is decided and for a player who is none.
fn local_result(target: &Target, root: &[u8], slots: Option<&Slots>) -> Option<u32> {
    let id = super::local_player_and_observing(target).0?;
    let read;
    let slots = match slots {
        Some(slots) => slots,
        None => {
            read = super::players::read_slots(target)?;
            &read
        }
    };
    let (slot, _) = slots.players().into_iter().find(|(_, player)| *player == id)?;
    let status = span(root, victory_status(&target.layout.bwgame)).get(slot).copied()?;
    Some(if status == victory_status::WON {
        1
    } else if victory_status::is_defeat(status) {
        2
    } else {
        0
    })
}

pub(super) fn game(target: &Target, state: &State, root: Option<&[u8]>, slots: Option<&Slots>, table: &mut Game) {
    let scalars = &target.layout.scalars;
    let mut row = GameRow::UNKNOWN;

    let replay = &target.layout.replay;
    let mut header = [0; 2];
    if target.read_module(replay.header + replay.game_type, &mut header).is_ok() {
        if let Some(game_type) = u8::try_from(u16::from_le_bytes(header)).ok().filter(|value| *value != 0) {
            row.game_type = game_type;
        }
    }
    if let Some(slots) = super::pool::capacity(target).and_then(|slots| u16::try_from(slots).ok()) {
        row.unit_slots = slots;
    }

    if crate::replay_paused(target.memory, target.layout) {
        row.paused = 1;
    } else if let Some(paused) = target.module_u8(scalars.session_paused_offset).and_then(session_flag) {
        row.paused = paused as u8;
    }
    if let Some(multiplayer) = target.module_u8(scalars.session_network_in_match_offset).and_then(session_flag) {
        row.multiplayer = multiplayer as u8;
    }
    if let Some(provider) = target.module_u32(target.layout.network_provider) {
        row.battle_net = bwrapi_layout::is_battle_net(provider) as u8;
    }
    if let Some(latency) = target.module_u32(scalars.session_latency_raw_offset).and_then(session_latency_raw) {
        row.latency = latency;
    }
    if let Some(speed) = game_speed(target) {
        row.game_speed = speed;
    }
    if let Some(value) = game_speed_entry(target, scalars.turn_frames_milli_offset) {
        row.turn_frames_milli = value;
    }
    if let Some(value) = target.module_u32(scalars.turn_send_count_offset) {
        row.turns_sent = value;
        row.last_turn_qpc = state.turn_watch.filter(|&(turns, _)| turns == value).map_or(u64::UNKNOWN, |(_, qpc)| qpc);
    }
    let save = target.layout.save;
    if let Some(tick) = target.module_u32(save.tick) {
        row.save_tick = tick;
    }
    let mut name = vec![0; save.name_bytes];
    if target.read_module(save.name, &mut name).is_ok() {
        row.save_name = table.add_game_text(&name);
    }
    if let Some(value) = target.module_u32(scalars.turn_rate_offset) {
        row.turn_rate = value;
    }
    if let Some(root) = root {
        row.local_result = local_result(target, root, slots).unwrap_or(0);
    }
    if let Some(value) = target.module_u32(scalars.cheat_flags_offset) {
        row.cheat_flags = value;
    }
    if let Some(value) = game_speed_delay_ms(target) {
        row.frame_ms = value;
    }
    if let Some(value) = target.module_u32(replay.header + replay.seed) {
        row.random_seed = value;
    }
    if let Some(value) = target.module_u32(replay.header + replay.frames) {
        row.replay_frames = value;
    }

    let neutral_identity = scalars.player_identity_table_offset + BWGAME_NEUTRAL_PLAYER * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_RACE_OFFSET;
    if let Some(race) = target.module_u8(neutral_identity) {
        row.neutral_race = race;
    }

    if let Some(scenario) = &state.scenario {
        row.scenario_sha1 = table.add_game_text(&scenario.sha1);
        row.map_sha1 = table.add_game_text(&scenario.map_sha1);
    }

    if let Some(root) = root {
        let layout = &target.layout.bwgame;
        let path = span(root, map_path(layout));
        let tileset = span(root, tileset(layout));
        row.tileset = u16::from_le_bytes([tileset[0], tileset[1]]);
        let path = decode(path);
        row.map_path = table.add_text(&path);
        row.map_file = table.add_text(file_name(&path));
        row.map_title = table.add_game_text(span(root, map_title(layout)));
        row.neutral_color = span(root, neutral_color(layout))[0];
        row.countdown_seconds = u32_at(span(root, countdown_seconds(layout)), 0);
        row.countdown_paused = span(root, countdown_paused(layout))[0];
        row.campaign_mission = u16_at(span(root, campaign_mission(layout)), 0);
        row.objectives_string = u32_at(span(root, objectives_string(layout)), 0);
        let board = span(root, leaderboard(layout));
        row.leaderboard_computers = u8::from(u32_at(board, LEADERBOARD_COMPUTERS) != 0);
        row.leaderboard_action = u16_at(board, LEADERBOARD_ACTION);
        row.leaderboard_subject = u16_at(board, LEADERBOARD_SUBJECT);
        row.leaderboard_goal = u32_at(board, LEADERBOARD_GOAL);
        row.leaderboard_label_string = u32_at(board, LEADERBOARD_LABEL);
        row.elapsed_seconds = i32::try_from(u32_at(span(root, elapsed_time(layout)), 0)).unwrap_or(i32::UNKNOWN);
    }
    let replay = target.module_u32(target.layout.scenario.is_replay) == Some(1);
    let watching = replay || super::local_player_and_observing(target).1;
    if watching {
        if let (Some(shown), Some(slots)) = (target.module_u32(target.layout.commands.replay_vision), super::players::read_slots(target)) {
            row.viewed_players = id_slots(&slots.identities)
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.is_some_and(|slot| u32::from(slot) < 32 && shown >> slot & 1 != 0))
                .fold(0, |mask, (id, _)| mask | 1 << id);
        }
    }
    if watching {
        if let Some(reveal) = target.module_u32(target.layout.commands.replay_reveal_all) {
            row.reveal_all = flag(reveal != 0);
        }
    }
    table.push(row);
}

pub(super) fn forces(layout: &BwgameLayout, root: &[u8], table: &mut Forces) {
    let names = &root[layout.force_names_offset..][..BWGAME_FORCE_COUNT * BWGAME_FORCE_NAME_BYTES];
    for (index, name) in names.chunks_exact(BWGAME_FORCE_NAME_BYTES).enumerate() {
        let name = table.add_game_text(name);
        table.push(ForceRow { id: index as u8 + 1, name });
    }
}

pub(super) fn start_locations(layout: &BwgameLayout, root: &[u8], scenario: Option<&Scenario>, slots: Option<&Slots>, table: &mut StartLocations) {
    let chunk = |bytes: Option<[u8; 12]>, slot: usize| bytes.map_or(u8::UNKNOWN, |bytes| bytes[slot]);
    for (slot, tile) in start_tiles(layout, root).into_iter().enumerate() {
        let Some((x, y)) = tile else { continue };
        table.push(StartLocationRow {
            x,
            y,
            slot: slot as u8,
            player: slots.and_then(|slots| slots.ids[slot]).unwrap_or(u8::UNKNOWN),
            map_race: chunk(scenario.map(|scenario| scenario.sides), slot),
            map_owner: chunk(scenario.map(|scenario| scenario.owners), slot),
        });
    }
}

pub(super) fn unit_availability(layout: &BwgameLayout, root: &[u8], places: &[Place], table: &mut UnitAvailability) {
    let raw = &root[layout.player_unit_availability_offset..];
    for &(slot, id) in places {
        let row = &raw[slot * BWGAME_UNIT_COUNT_TYPE_COUNT..][..BWGAME_UNIT_COUNT_TYPE_COUNT];
        for (unit_type, available) in row.iter().enumerate() {
            table.push(UnitAvailabilityRow { player: id, unit_type: unit_type as u16, available: *available });
        }
    }
}

pub(super) fn switches(layout: &BwgameLayout, root: &[u8], table: &mut Switches) {
    let bits = &root[layout.switches_offset..][..BWGAME_SWITCH_COUNT / 8];
    for switch in 0..BWGAME_SWITCH_COUNT {
        table.push(SwitchRow { id: switch as u8, set: bits[switch >> 3] >> (switch & 7) & 1 });
    }
}

pub(super) fn locations(layout: &BwgameLayout, root: &[u8], table: &mut Locations) {
    let records = &root[layout.locations_offset..][..BWGAME_LOCATION_COUNT * BWGAME_LOCATION_BYTES];
    for (location, record) in records.chunks_exact(BWGAME_LOCATION_BYTES).enumerate() {
        table.push(LocationRow {
            id: location as u8,
            left: i32_at(record, 0),
            top: i32_at(record, 4),
            right: i32_at(record, 8),
            bottom: i32_at(record, 12),
            name_string: u16_at(record, 16),
            flags: u16_at(record, 18),
        });
    }
}
