use std::sync::Arc;

use bwrapi_layout::Layout;

use crate::columns::{Cell, Table};
use crate::engine::LobbyTable;
use crate::fake::engine;
use crate::fake::{
    each_layout, encode_pointer, in_game, live_player_table_fits, put_live_player_table, put_unit, FakeMemory, FakeUnit, MODULE_BASE, POOL, ROOT,
};
use crate::tables::source;
use bwrapi_layout::bwgame::*;
use bwrapi_layout::USE_MAP_SETTINGS_FLAGS;

const SPEED_OBJECT: usize = 0x5000_0000;

fn root_put(memory: &FakeMemory, offset: usize, bytes: &[u8]) {
    memory.patch(ROOT + offset, bytes);
}

fn root_i32(memory: &FakeMemory, offset: usize, value: i32) {
    root_put(memory, offset, &value.to_le_bytes());
}

fn tile_center(tile_x: i16, tile_y: i16) -> [u8; 4] {
    let [x0, x1] = (tile_x * 32 + 64).to_le_bytes();
    let [y0, y1] = (tile_y * 32 + 48).to_le_bytes();
    [x0, x1, y0, y1]
}

/// Slot 0 is player 0 (Terran human, force 1, "Alpha"); slot 1 is player 3 (Zerg computer, force 2, "Beta").
fn two_players(layout: &Layout) -> Arc<FakeMemory> {
    let memory = in_game(layout, 1);
    let mut identities = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for (slot, (id, kind, race, team, name)) in [(0u32, 2u8, 1u8, 1u8, "Alpha"), (3, 1, 0, 2, "Beta")].into_iter().enumerate() {
        let entry = &mut identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE];
        entry[..4].copy_from_slice(&id.to_le_bytes());
        entry[8..11].copy_from_slice(&[kind, race, team]);
        entry[0x0b..0x0b + name.len()].copy_from_slice(name.as_bytes());
    }
    memory.put_module(layout.scalars.player_identity_table_offset, &identities);
    memory.put_module(layout.scalars.session_network_in_match_offset, &[0]);

    root_i32(&memory, layout.bwgame.minerals_offset, 50);
    root_i32(&memory, layout.bwgame.minerals_offset + 4, 75);
    root_i32(&memory, layout.bwgame.gas_offset, 10);
    root_i32(&memory, layout.bwgame.gas_offset + 4, 20);
    root_i32(&memory, layout.bwgame.cumulative_minerals_offset + 4, 900);
    root_i32(&memory, layout.bwgame.cumulative_gas_offset + 4, 300);
    // Supply: [race][available, used, max][slot]; slot 1 Zerg and Terran.
    for (race, available, used, max) in [(0usize, 18, 9, 400), (1, 230, 12, 200)] {
        let base = layout.bwgame.supply_table_offset + race * 144 + 4;
        root_i32(&memory, base, available);
        root_i32(&memory, base + 48, used);
        root_i32(&memory, base + 96, max);
    }
    root_put(&memory, layout.bwgame.player_color_index_offset, &[6, 7]);
    root_put(&memory, layout.bwgame.player_unit_colors_offset, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
    root_put(&memory, layout.bwgame.player_victory_status_offset + 1, &[3]);
    if live_player_table_fits(layout) {
        put_live_player_table(layout, &memory, &[2, 1]);
    }
    root_i32(&memory, layout.bwgame.player_score_unit_offset + 4, 11);
    root_i32(&memory, layout.bwgame.player_score_kill_offset + 4, 12);
    root_i32(&memory, layout.bwgame.player_score_building_offset + 4, 13);
    root_i32(&memory, layout.bwgame.player_score_razing_offset + 4, 14);
    root_i32(&memory, layout.bwgame.player_score_custom_offset + 4, 15);
    for (offset, value) in [
        (layout.bwgame.player_units_lost_offset, 21),
        (layout.bwgame.player_buildings_lost_offset, 22),
        (layout.bwgame.player_factories_lost_offset, 23),
        (layout.bwgame.player_units_killed_offset, 24),
        (layout.bwgame.player_buildings_razed_offset, 25),
        (layout.bwgame.player_factories_razed_offset, 26),
    ] {
        root_i32(&memory, offset + 4, value);
    }
    for (offset, value) in [
        (layout.bwgame.player_units_total_offset, 31),
        (layout.bwgame.player_units_completed_offset, 32),
        (layout.bwgame.player_units_produced_offset, 33),
        (layout.bwgame.player_buildings_total_offset, 34),
        (layout.bwgame.player_buildings_completed_offset, 35),
        (layout.bwgame.player_buildings_constructed_offset, 36),
        (layout.bwgame.player_factories_total_offset, 37),
        (layout.bwgame.player_factories_completed_offset, 38),
    ] {
        root_i32(&memory, offset + 4, value);
    }
    root_put(&memory, layout.bwgame.pauses_left_offset + 1, &[3]);
    root_i32(&memory, layout.bwgame.player_vision_offset, 0b10);
    root_put(&memory, layout.bwgame.player_alliances_offset + 1, &[2]);
    root_put(&memory, layout.bwgame.player_alliances_offset + BWGAME_PLAYER_SLOTS, &[1, 1]);
    root_put(&memory, layout.bwgame.map_width_offset, &[64, 0, 64, 0]);
    root_put(&memory, layout.bwgame.start_positions_offset, &tile_center(5, 6));
    root_put(&memory, layout.bwgame.start_positions_offset + 4, &tile_center(10, 11));
    memory
}

#[test]
fn the_slot_tables_hold_all_twelve_slots_in_id_order_and_a_player_as_its_players_row() {
    each_layout(|layout| {
        if !live_player_table_fits(layout) {
            return;
        }
        let memory = two_players(layout);
        let mut types = [0u8; 12];
        (types[0], types[1], types[11]) = (2, 1, 7);
        put_live_player_table(layout, &memory, &types);
        root_put(&memory, layout.bwgame.max_upgrade_sc_offset + 9 * 46, &[3]);
        root_put(&memory, layout.bwgame.player_unit_availability_offset + 10 * 228 + 7, &[1]);
        let slot_sources = source::SLOT_PLAYERS | source::SLOT_UPGRADES | source::SLOT_UNIT_AVAILABILITY;
        let frame = engine(&memory, source::PLAYERS | slot_sources).acquire().unwrap();
        assert_eq!(frame.slot_players.id, (0..12).collect::<Vec<u8>>());
        assert_eq!(frame.slot_players.row(0), frame.players.row(0));
        assert_eq!(frame.slot_players.row(3), frame.players.row(1));
        assert_eq!(frame.slot_players.row(1).unwrap(), crate::tables::PlayerRow { id: 1, ..crate::tables::PlayerRow::UNKNOWN });
        let neutral = frame.slot_players.row(11).unwrap();
        assert_eq!((neutral.player_type, neutral.left_game, neutral.victory, neutral.start_x), (7, 1, u8::UNKNOWN, i16::UNKNOWN));
        assert!(frame.slot_upgrades.player.iter().zip(&frame.slot_upgrades.max_level).any(|(player, max)| (*player, *max) == (9, 3)));
        assert!(frame.upgrades.player.iter().all(|player| [0, 3].contains(player)));
        let available = |player| frame.slot_unit_availability.player.iter().filter(|row| **row == player).count();
        assert_eq!((available(10), available(1)), (228, 0));
    });
}

#[test]
fn players_are_decoded_from_slot_indexed_tables_and_published_by_id() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        assert_eq!(frame.players.id, [0, 3]);
        let alpha = frame.players.row(0).unwrap();
        let beta = frame.players.row(1).unwrap();

        assert_eq!((alpha.race, alpha.force, frame.players.text_of(alpha.name)), (1, 1, "Alpha"));
        assert_eq!((beta.race, beta.force, frame.players.text_of(beta.name)), (0, 2, "Beta"));
        assert_eq!((alpha.minerals, alpha.gas), (50, 10));
        assert_eq!((beta.minerals, beta.gas, beta.gathered_minerals, beta.gathered_gas), (75, 20, 900, 300));
        assert_eq!((alpha.color, beta.color), (6, 7));
        assert_eq!((alpha.unit_colors, beta.unit_colors), (0x0807_0605_0403_0201, 0x100f_0e0d_0c0b_0a09));
        assert_eq!((beta.supply_used_zerg, beta.supply_used_terran, beta.supply_used_protoss), (9, 12, 0));
        assert_eq!((beta.supply_provided_zerg, beta.supply_provided_terran, beta.supply_provided_protoss), (18, 230, 0));
        assert_eq!((beta.supply_max_zerg, beta.supply_max_terran, beta.supply_max_protoss), (400, 200, 0));
        assert_eq!((alpha.supply_used_zerg, alpha.supply_provided_zerg, alpha.supply_max_zerg), (0, 0, 0));
        assert_eq!((alpha.start_x, alpha.start_y, beta.start_x, beta.start_y), (5, 6, 10, 11));
        assert_eq!((alpha.victory, beta.victory), (0, 3));
        assert_eq!((beta.unit_score, beta.kill_score, beta.building_score, beta.razing_score, beta.custom_score), (11, 12, 13, 14, 15));
        assert_eq!((beta.units_lost, beta.buildings_lost, beta.factories_lost), (21, 22, 23));
        assert_eq!((beta.units_killed, beta.buildings_razed, beta.factories_razed), (24, 25, 26));
        assert_eq!((alpha.units_lost, alpha.factories_razed), (0, 0));
        assert_eq!((alpha.allies, beta.allies), (1 << 3, 1 << 0 | 1 << 3));
        assert_eq!((alpha.allied_victory, beta.allied_victory), (1 << 3, 0));
        assert_eq!((alpha.shared_vision, beta.shared_vision), (1 << 3, 0));
        assert_eq!((beta.units_total, beta.units_completed, beta.units_produced), (31, 32, 33));
        assert_eq!((beta.buildings_total, beta.buildings_completed, beta.buildings_constructed), (34, 35, 36));
        assert_eq!((beta.factories_total, beta.factories_completed, beta.pauses_left), (37, 38, 3));
        assert_eq!((alpha.pauses_left, alpha.storm_id), (0, 0));
        assert_eq!((alpha.refunded_minerals, beta.repaired_gas), (i32::UNKNOWN, i32::UNKNOWN));
    });
}

/// An eight-slot single-player custom game: a Random human and seven computers.
fn single_player_custom(layout: &Layout) -> Arc<FakeMemory> {
    let memory = in_game(layout, 1);
    let module = |rva: usize, bytes: &[u8]| memory.put_module(rva, bytes);
    let mut map = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for row in 0..8 {
        map[row * PLAYER_IDENTITY_ENTRY_STRIDE + 8..][..2].copy_from_slice(&[6, 7]);
    }
    module(layout.lobby_races.map_players, &map);
    module(layout.network_provider, &0u32.to_le_bytes());
    module(layout.scalars.session_network_in_match_offset, &[0]);
    put_game_type(&memory, layout, false);
    module(layout.scalars.random_seed_source_offset, &0x6af5_3520u32.to_le_bytes());
    root_put(&memory, layout.bwgame.single_player_custom_offset, &[1]);
    root_put(&memory, layout.bwgame.start_row_types_offset, &[2, 6, 5, 5, 5, 5, 5, 5]);
    root_put(&memory, layout.bwgame.start_row_races_offset, &[1, 1, 0, 2, 1, 0, 0, 1]);
    root_put(&memory, layout.bwgame.lobby_race_picks_offset, &[6, 7, 1, 6, 0, 6, 2, 0]);
    // Lobby row -> player slot: 0 -> 7, 2 -> 3, 3 -> 1, 4 -> 0, 5 -> 6, 6 -> 2, 7 -> 4; slot 5 stays empty.
    let mut identities = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for (slot, kind, race) in [(0, 1, 1), (1, 1, 2), (2, 1, 0), (3, 1, 0), (4, 1, 1), (6, 1, 0), (7, 2, 1)] {
        let entry = &mut identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE];
        entry[..4].copy_from_slice(&(slot as u32).to_le_bytes());
        entry[8..10].copy_from_slice(&[kind, race]);
    }
    module(layout.scalars.player_identity_table_offset, &identities);
    memory
}

#[test]
fn single_player_picks_are_worked_out_once_per_match() {
    each_layout(|layout| {
        let memory = single_player_custom(layout);
        let mut engine = engine(&memory, source::PLAYERS);
        engine.set_match_serial(Some(1));
        assert_eq!(engine.acquire().unwrap().players.lobby_race, [6, 2, 6, 0, 1, 0, 6]);

        memory.patch(MODULE_BASE + layout.scalars.random_seed_source_offset, &1u32.to_le_bytes());
        assert_eq!(engine.acquire().unwrap().players.lobby_race, [6, 2, 6, 0, 1, 0, 6]);

        engine.set_match_serial(Some(2));
        assert_eq!(engine.acquire().unwrap().players.lobby_race, [u8::UNKNOWN; 7]);
    });
}

#[test]
fn the_slot_rows_alone_carry_the_single_player_picks() {
    each_layout(|layout| {
        let memory = single_player_custom(layout);
        let slot_rows = |sources| engine(&memory, sources).acquire().unwrap().slot_players.lobby_race.clone();
        let with_players = slot_rows(source::PLAYERS | source::SLOT_PLAYERS);
        assert!(with_players.iter().any(|race| *race != u8::UNKNOWN));
        assert_eq!(slot_rows(source::SLOT_PLAYERS), with_players);
    });
}

const N: u8 = u8::UNKNOWN;

/// A network match read after it started: the lobby table the menus last showed (races and colors), the map's rows
/// (type, race), the rows' types, drawn races and colors as the match left them, the races recorded per storm id, and
/// the players' slots (slot, storm id, type, race) with the lobby race expected for each, when the lobby table was seen
/// and when it was not.
struct NetworkCase {
    seed: u32,
    lobby: [u8; 8],
    lobby_colors: [u8; 8],
    map: [(u8, u8); 8],
    types: [u8; 8],
    drawn: [u8; 8],
    colors: [u8; 8],
    storm_races: [u8; 8],
    players: &'static [(usize, i32, u8, u8)],
    seen: &'static [u8],
    unseen: &'static [u8],
}

/// Four- and two-slot maps; players that kept or left their lobby slots; Random and fixed computers and humans; a
/// closed slot; three computers.
const NETWORK_CASES: [NetworkCase; 11] = [
    NetworkCase {
        seed: 0x6afd3b3a,
        lobby: [1, 2, 6, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 6, 0, 0, 0, 0],
        drawn: [1, 2, 0, 2, 0, 2, 1, 0],
        colors: [8, 17, 18, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, -1, 1, 0), (2, 0, 2, 1), (3, -1, 1, 2)],
        seen: &[6, 1, 2],
        unseen: &[6, 1, 2],
    },
    NetworkCase {
        seed: 0x6afd31d2,
        lobby: [0, 2, 2, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 6, 0, 0, 0, 0],
        drawn: [0, 2, 2, 0, 0, 2, 1, 0],
        colors: [3, 8, 16, 22, 22, 22, 22, 22],
        storm_races: [0, 7, 7, 7, 7, 7, 7, 7],
        players: &[(1, -1, 1, 2), (2, -1, 1, 2), (3, 0, 2, 0)],
        seen: &[2, 2, 0],
        unseen: &[2, 2, 0],
    },
    NetworkCase {
        seed: 0x6afd321d,
        lobby: [1, 0, 6, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 6, 0, 0, 0, 0],
        drawn: [1, 0, 2, 0, 0, 2, 1, 0],
        colors: [6, 0, 4, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(1, -1, 1, 0), (2, 0, 2, 1), (3, -1, 1, 2)],
        seen: &[0, 1, 6],
        unseen: &[N, 1, 6],
    },
    NetworkCase {
        seed: 0x6afd3476,
        lobby: [1, 6, 1, 1, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (0, 1), (0, 1), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 0, 0, 0, 0, 0, 0],
        drawn: [1, 1, 1, 1, 0, 2, 1, 0],
        colors: [18, 2, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, 0, 2, 1), (1, -1, 1, 1)],
        seen: &[1, 6],
        unseen: &[1, N],
    },
    NetworkCase {
        seed: 0x6afd342b,
        lobby: [1, 2, 7, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 8, 6, 0, 0, 0, 0],
        drawn: [1, 2, 0, 1, 0, 2, 1, 0],
        colors: [8, 6, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(1, 0, 2, 1), (3, -1, 1, 2)],
        seen: &[1, 2],
        unseen: &[1, 2],
    },
    NetworkCase {
        seed: 0x6afd33e0,
        lobby: [6, 6, 2, 6, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 5, 0, 0, 0, 0],
        drawn: [2, 1, 2, 1, 0, 2, 1, 0],
        colors: [17, 15, 3, 19, 22, 22, 22, 22],
        storm_races: [6, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, -1, 1, 1), (1, -1, 1, 1), (2, 0, 2, 2), (3, -1, 1, 2)],
        seen: &[6, 6, 6, 2],
        unseen: &[N, N, 6, N],
    },
    NetworkCase {
        seed: 0x6afd3742,
        lobby: [6, 6, 6, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 6, 0, 0, 0, 0],
        drawn: [0, 1, 1, 2, 0, 2, 1, 0],
        colors: [3, 7, 19, 22, 22, 22, 22, 22],
        storm_races: [6, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, -1, 1, 1), (2, -1, 1, 1), (3, 0, 2, 0)],
        seen: &[6, 6, 6],
        unseen: &[N, N, 6],
    },
    NetworkCase {
        seed: 0x6afd37d8,
        lobby: [1, 0, 6, 1, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 5, 0, 0, 0, 0],
        drawn: [1, 0, 1, 1, 0, 2, 1, 0],
        colors: [17, 4, 15, 8, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, -1, 1, 1), (1, -1, 1, 0), (2, -1, 1, 1), (3, 0, 2, 1)],
        seen: &[6, 0, 1, 1],
        unseen: &[N, 0, N, 1],
    },
    NetworkCase {
        seed: 0x6afd386e,
        lobby: [1, 2, 7, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 8, 6, 0, 0, 0, 0],
        drawn: [1, 2, 0, 0, 0, 2, 1, 0],
        colors: [15, 19, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(1, -1, 1, 2), (2, 0, 2, 1)],
        seen: &[2, 1],
        unseen: &[2, 1],
    },
    NetworkCase {
        seed: 0x6afd3c0a,
        lobby: [1, 2, 6, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 6, 0, 0, 0, 0],
        drawn: [1, 2, 2, 2, 0, 2, 1, 0],
        colors: [7, 12, 13, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, -1, 1, 2), (1, 0, 2, 1), (3, -1, 1, 2)],
        seen: &[6, 1, 2],
        unseen: &[N, 1, N],
    },
    NetworkCase {
        seed: 0x6afd36f7,
        lobby: [2, 1, 6, 7, 0, 2, 1, 0],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (6, 7), (6, 7), (6, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 5, 6, 0, 0, 0, 0],
        drawn: [2, 1, 1, 0, 0, 2, 1, 0],
        colors: [12, 0, 11, 22, 22, 22, 22, 22],
        storm_races: [2, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, -1, 1, 1), (2, 0, 2, 2), (3, -1, 1, 1)],
        seen: &[6, 2, 1],
        unseen: &[N, 2, N],
    },
];

/// Use Map Settings matches on a map with fixed slots (forces without random start locations): Terran human, Zerg
/// computer, an open Protoss slot or a second human, and a computer whose race the lobby chose (in the last, Random
/// drew the fixed computer's race).
const USE_MAP_SETTINGS_CASES: [NetworkCase; 3] = [
    NetworkCase {
        seed: 0x6afd5f84,
        lobby: [1, 0, 2, 6, 0, 2, 1, 0],
        lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
        map: [(6, 1), (5, 0), (6, 2), (5, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 6, 5, 0, 0, 0, 0],
        drawn: [1, 0, 2, 2, 0, 2, 1, 0],
        colors: [22, 22, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, 0, 2, 1), (1, -1, 1, 0), (3, -1, 1, 2)],
        seen: &[1, 0, 6],
        unseen: &[1, 0, N],
    },
    NetworkCase {
        seed: 0x6afd5fd6,
        lobby: [1, 0, 2, 6, 0, 2, 1, 0],
        lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
        map: [(6, 1), (5, 0), (6, 2), (5, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 2, 5, 0, 0, 0, 0],
        drawn: [1, 0, 2, 2, 0, 2, 1, 0],
        colors: [22, 22, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 2, 7, 7, 7, 7, 7, 7],
        players: &[(0, 0, 2, 1), (1, -1, 1, 0), (2, 1, 2, 2), (3, -1, 1, 2)],
        seen: &[1, 0, 2, 6],
        unseen: &[1, 0, 2, N],
    },
    NetworkCase {
        seed: 0x6afd6dae,
        lobby: [1, 0, 2, 6, 0, 2, 1, 0],
        lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
        map: [(6, 1), (5, 0), (6, 2), (5, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
        types: [2, 5, 6, 5, 0, 0, 0, 0],
        drawn: [1, 0, 2, 0, 0, 2, 1, 0],
        colors: [22, 22, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, 0, 2, 1), (1, -1, 1, 0), (3, -1, 1, 0)],
        seen: &[1, 0, 6],
        unseen: &[1, 0, N],
    },
];

/// A single-player Use Map Settings match: a computer takes the map's race, 7 where the map lets its slot choose.
const SINGLE_PLAYER_MAP_SETTINGS: NetworkCase = NetworkCase {
    seed: 0x6afd6e73,
    lobby: [1, 0, 2, 7, 0, 2, 1, 0],
    lobby_colors: [22; 8],
    map: [(6, 1), (5, 0), (6, 2), (5, 7), (0, 0), (0, 2), (0, 1), (0, 0)],
    types: [2, 5, 6, 5, 0, 0, 0, 0],
    drawn: [1, 0, 2, 0, 0, 2, 1, 0],
    colors: [22; 8],
    storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
    players: &[(0, 0, 2, 1), (1, -1, 1, 0), (3, -1, 1, 0)],
    seen: &[1, 0, 7],
    unseen: &[1, 0, 7],
};

fn put_game_type(memory: &FakeMemory, layout: &Layout, use_map_settings: bool) {
    let mut template = [0u8; 0x80];
    template[USE_MAP_SETTINGS_FLAGS[0]] = u8::from(!use_map_settings);
    memory.put_module(layout.lobby_races.game_template, &template);
}

fn network_match(layout: &Layout, case: &NetworkCase) -> Arc<FakeMemory> {
    let memory = in_game(layout, 1);
    write_network_match(&memory, layout, case);
    put_game_type(&memory, layout, false);
    memory
}

fn write_network_match(memory: &FakeMemory, layout: &Layout, case: &NetworkCase) {
    let module = |rva: usize, bytes: &[u8]| memory.put_module(rva, bytes);
    let mut map = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for (row, (kind, race)) in case.map.iter().enumerate() {
        map[row * PLAYER_IDENTITY_ENTRY_STRIDE + 8..][..2].copy_from_slice(&[*kind, *race]);
    }
    module(layout.lobby_races.map_players, &map);
    module(layout.network_provider, &1u32.to_le_bytes());
    module(layout.scalars.session_network_in_match_offset, &[1]);
    module(layout.scalars.random_seed_source_offset, &case.seed.to_le_bytes());
    module(layout.lobby_races.by_storm, &case.storm_races);
    module(layout.lobby_races.selectable, &[0; 8]);
    root_put(memory, layout.bwgame.start_row_types_offset, &case.types);
    root_put(memory, layout.bwgame.start_row_races_offset, &case.drawn);
    root_put(memory, layout.bwgame.lobby_colors_offset, &case.colors);
    let mut identities = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for (slot, storm, kind, race) in case.players {
        let entry = &mut identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE];
        entry[..4].copy_from_slice(&(*slot as u32).to_le_bytes());
        entry[4..8].copy_from_slice(&storm.to_le_bytes());
        entry[8..10].copy_from_slice(&[*kind, *race]);
    }
    module(layout.scalars.player_identity_table_offset, &identities);
}

#[test]
fn network_players_keep_the_lobby_races_they_picked_wherever_the_match_moved_them() {
    each_layout(|layout| {
        for case in &NETWORK_CASES {
            let memory = network_match(layout, case);
            let mut engine = engine(&memory, source::PLAYERS);
            engine.set_match_serial(Some(1));
            engine.set_lobby_races(Some(LobbyTable { races: case.lobby, colors: case.lobby_colors }));
            let frame = engine.acquire().unwrap();
            assert_eq!(frame.players.id, case.players.iter().map(|player| player.0 as u8).collect::<Vec<_>>());
            assert_eq!(frame.players.lobby_race, case.seen, "seed {:#x}", case.seed);

            engine.set_match_serial(Some(2));
            engine.set_lobby_races(None);
            assert_eq!(engine.acquire().unwrap().players.lobby_race, case.unseen, "seed {:#x}", case.seed);
        }
    });
}

fn check_lobby_races(engine: &mut crate::Engine, case: &NetworkCase) {
    engine.set_match_serial(Some(1));
    engine.set_lobby_races(Some(LobbyTable { races: case.lobby, colors: case.lobby_colors }));
    assert_eq!(engine.acquire().unwrap().players.lobby_race, case.seen, "seed {:#x}", case.seed);
    engine.set_match_serial(Some(2));
    engine.set_lobby_races(None);
    assert_eq!(engine.acquire().unwrap().players.lobby_race, case.unseen, "seed {:#x}", case.seed);
}

#[test]
fn a_use_map_settings_match_keeps_the_players_in_their_map_slots() {
    each_layout(|layout| {
        for case in &USE_MAP_SETTINGS_CASES {
            let memory = in_game(layout, 1);
            write_network_match(&memory, layout, case);
            put_game_type(&memory, layout, true);
            check_lobby_races(&mut engine(&memory, source::PLAYERS), case);
        }

        let case = &SINGLE_PLAYER_MAP_SETTINGS;
        let memory = in_game(layout, 1);
        write_network_match(&memory, layout, case);
        put_game_type(&memory, layout, true);
        memory.put_module(layout.network_provider, &0u32.to_le_bytes());
        memory.put_module(layout.scalars.session_network_in_match_offset, &[0]);
        root_put(&memory, layout.bwgame.single_player_custom_offset, &[1]);
        root_put(&memory, layout.bwgame.lobby_race_picks_offset, &[6, 6, 6, 6, 6, 6, 6, 6]);
        check_lobby_races(&mut engine(&memory, source::PLAYERS), case);
    });
}

/// A network Use Map Settings match on an eight-slot map: each map slot's force, the slots whose race the map lets
/// players choose, and the forces' flags (bit 0 random start locations).
struct ForceCase {
    base: NetworkCase,
    map_forces: [u8; 8],
    selectable: [u8; 8],
    force_flags: [u8; 4],
}

/// Two forces with random start locations, Random and fixed races; three forces, the middle one fixed in place; one
/// force of eight; a human in a slot whose race the map fixes.
const FORCE_CASES: [ForceCase; 4] = [
    ForceCase {
        base: NetworkCase {
            seed: 0x6afe2595,
            lobby: [6, 2, 0, 6, 1, 0, 2, 6],
            lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
            map: [(6, 7), (5, 7), (5, 0), (5, 6), (5, 1), (5, 7), (5, 2), (5, 7)],
            types: [2, 5, 5, 5, 5, 5, 5, 5],
            drawn: [1, 2, 0, 2, 1, 0, 2, 0],
            colors: [22, 22, 22, 22, 22, 22, 22, 22],
            storm_races: [6, 7, 7, 7, 7, 7, 7, 7],
            players: &[(0, 0, 2, 1), (1, -1, 1, 2), (2, -1, 1, 2), (3, -1, 1, 0), (4, -1, 1, 2), (5, -1, 1, 0), (6, -1, 1, 1), (7, -1, 1, 0)],
            seen: &[6, 2, 6, 0, 2, 6, 1, 0],
            unseen: &[6, 2, 6, 0, 2, N, 1, N],
        },
        map_forces: [1, 1, 1, 1, 2, 2, 2, 2],
        selectable: [1, 1, 0, 0, 0, 1, 0, 1],
        force_flags: [3, 1, 0, 0],
    },
    ForceCase {
        base: NetworkCase {
            seed: 0x6afe26ff,
            lobby: [1, 1, 6, 2, 0, 2, 2, 6],
            lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
            map: [(6, 7), (5, 1), (5, 7), (5, 7), (5, 0), (5, 2), (5, 7), (5, 6)],
            types: [2, 5, 5, 5, 5, 5, 5, 5],
            drawn: [1, 1, 1, 2, 0, 2, 2, 0],
            colors: [22, 22, 22, 22, 22, 22, 22, 22],
            storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
            players: &[(0, 0, 2, 1), (1, -1, 1, 1), (2, -1, 1, 1), (3, -1, 1, 2), (4, -1, 1, 0), (5, -1, 1, 0), (6, -1, 1, 2), (7, -1, 1, 2)],
            seen: &[1, 1, 6, 2, 0, 6, 2, 2],
            unseen: &[1, 1, 6, 2, 0, 6, 2, 2],
        },
        map_forces: [1, 1, 1, 2, 2, 3, 3, 3],
        selectable: [1, 0, 1, 1, 0, 0, 1, 0],
        force_flags: [1, 0, 3, 0],
    },
    ForceCase {
        base: NetworkCase {
            seed: 0x6afe27a4,
            lobby: [6, 1, 0, 1, 1, 2, 6, 1],
            lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
            map: [(6, 7), (6, 7), (5, 0), (5, 1), (5, 7), (5, 2), (5, 6), (5, 7)],
            types: [2, 5, 5, 5, 5, 5, 5, 5],
            drawn: [0, 1, 0, 1, 1, 2, 1, 1],
            colors: [22, 22, 22, 22, 22, 22, 22, 22],
            storm_races: [6, 7, 7, 7, 7, 7, 7, 7],
            players: &[(0, 0, 2, 0), (1, -1, 1, 1), (2, -1, 1, 1), (3, -1, 1, 0), (4, -1, 1, 1), (5, -1, 1, 2), (6, -1, 1, 1), (7, -1, 1, 1)],
            seen: &[6, 1, 1, 0, 1, 2, 6, 1],
            unseen: &[6, 1, 1, 0, 1, 2, 6, 1],
        },
        map_forces: [1, 1, 1, 1, 1, 1, 1, 1],
        selectable: [1, 1, 0, 0, 1, 0, 0, 1],
        force_flags: [1, 0, 0, 0],
    },
    ForceCase {
        base: NetworkCase {
            seed: 0x6afe27fc,
            lobby: [1, 6, 1, 1, 0, 0, 2, 0],
            lobby_colors: [23, 23, 23, 23, 23, 23, 23, 23],
            map: [(6, 1), (5, 7), (5, 1), (5, 7), (5, 0), (5, 0), (5, 2), (6, 7)],
            types: [2, 5, 5, 5, 5, 5, 5, 5],
            drawn: [1, 0, 1, 1, 0, 0, 2, 0],
            colors: [22, 22, 22, 22, 22, 22, 22, 22],
            storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
            players: &[(0, 0, 2, 1), (1, -1, 1, 0), (2, -1, 1, 1), (3, -1, 1, 1), (4, -1, 1, 0), (5, -1, 1, 0), (6, -1, 1, 2), (7, -1, 1, 0)],
            seen: &[1, 6, 1, 1, 0, 0, 2, 0],
            unseen: &[1, N, 1, 1, 0, 0, 2, N],
        },
        map_forces: [1, 1, 1, 1, 2, 2, 2, 2],
        selectable: [0, 1, 0, 1, 0, 0, 0, 1],
        force_flags: [1, 1, 0, 0],
    },
];

/// A single-player game whose local slot offers a race choice: the lobby has already drawn the Random rows, and each
/// computer's lobby race is its map slot's.
const SINGLE_PLAYER_FORCE_CASE: ForceCase = ForceCase {
    base: NetworkCase {
        seed: 0x6afe28e2,
        lobby: [1, 1, 2, 0, 0, 2, 1, 1],
        lobby_colors: [22, 22, 22, 22, 22, 22, 22, 22],
        map: [(6, 7), (5, 1), (5, 7), (5, 7), (5, 0), (5, 2), (5, 7), (5, 6)],
        types: [2, 5, 5, 5, 5, 5, 5, 5],
        drawn: [1, 1, 2, 0, 0, 2, 1, 1],
        colors: [22, 22, 22, 22, 22, 22, 22, 22],
        storm_races: [1, 7, 7, 7, 7, 7, 7, 7],
        players: &[(0, 0, 2, 1), (1, -1, 1, 1), (2, -1, 1, 2), (3, -1, 1, 0), (4, -1, 1, 0), (5, -1, 1, 1), (6, -1, 1, 1), (7, -1, 1, 2)],
        seen: &[1, 1, 7, 7, 0, 6, 7, 2],
        unseen: &[1, 1, 7, 7, 0, 6, 7, 2],
    },
    map_forces: [1, 1, 1, 2, 2, 3, 3, 3],
    selectable: [1, 0, 1, 1, 0, 0, 1, 0],
    force_flags: [1, 0, 3, 0],
};

#[test]
fn a_use_map_settings_match_shuffles_the_players_within_each_force_with_random_start_locations() {
    each_layout(|layout| {
        for case in &FORCE_CASES {
            check_lobby_races(&mut engine(&force_match(layout, case), source::PLAYERS), &case.base);
        }
        let memory = force_match(layout, &SINGLE_PLAYER_FORCE_CASE);
        memory.put_module(layout.network_provider, &0u32.to_le_bytes());
        memory.put_module(layout.scalars.session_network_in_match_offset, &[0]);
        root_put(&memory, layout.bwgame.single_player_custom_offset, &[1]);
        check_lobby_races(&mut engine(&memory, source::PLAYERS), &SINGLE_PLAYER_FORCE_CASE.base);
    });
}

fn force_match(layout: &Layout, case: &ForceCase) -> Arc<FakeMemory> {
    let memory = in_game(layout, 1);
    write_network_match(&memory, layout, &case.base);
    put_game_type(&memory, layout, true);
    let mut map = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
    for (row, ((kind, race), force)) in case.base.map.iter().zip(case.map_forces).enumerate() {
        map[row * PLAYER_IDENTITY_ENTRY_STRIDE + 8..][..3].copy_from_slice(&[*kind, *race, force]);
    }
    memory.put_module(layout.lobby_races.map_players, &map);
    memory.put_module(layout.lobby_races.selectable, &case.selectable);
    root_put(&memory, layout.bwgame.force_flags_offset, &case.force_flags);
    memory
}

#[test]
fn the_next_match_in_the_same_process_reads_its_own_lobby_races_once_the_hook_names_it() {
    each_layout(|layout| {
        let (first, next) = (&NETWORK_CASES[0], &NETWORK_CASES[5]);
        let memory = network_match(layout, first);
        let mut engine = engine(&memory, source::PLAYERS);
        engine.set_match_serial(Some(1));
        engine.set_lobby_races(Some(LobbyTable { races: first.lobby, colors: first.lobby_colors }));
        assert_eq!(engine.acquire().unwrap().players.lobby_race, first.seen);

        write_network_match(&memory, layout, next);
        engine.set_match_serial(Some(2));
        engine.set_lobby_races(Some(LobbyTable { races: next.lobby, colors: next.lobby_colors }));
        assert_eq!(engine.acquire().unwrap().players.lobby_race, next.seen);
    });
}

#[test]
fn a_replay_does_not_take_the_single_player_picks() {
    each_layout(|layout| {
        let memory = single_player_custom(layout);
        memory.patch(MODULE_BASE + layout.scenario.is_replay, &1u32.to_le_bytes());
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        assert_eq!(frame.players.lobby_race, [u8::UNKNOWN; 7]);
    });
}

#[test]
fn players_carry_the_resource_totals_of_their_bwgame_slot() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let mut engine = engine(&memory, source::PLAYERS);
        let mut totals = [crate::ResourceTotals::default(); crate::RESOURCE_SLOTS];
        totals[1] = crate::ResourceTotals { repaired_minerals: 1, repaired_gas: 2, refunded_minerals: 75, refunded_gas: 25 };
        engine.set_resource_totals(Some(totals));
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.players.id, [0, 3]);
        assert_eq!(frame.players.refunded_minerals, [0, 75]);
        assert_eq!((frame.players.repaired_minerals[1], frame.players.repaired_gas[1], frame.players.refunded_gas[1]), (1, 2, 25));
    });
}

#[test]
fn the_unit_finder_table_is_the_games_two_lists() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let finder = layout.unit_finder;
        const X: usize = 0x6000_0000;
        const Y: usize = 0x6100_0000;
        let entries = |edges: [(i32, i32); 4]| edges.iter().flat_map(|(unit, edge)| [*unit, *edge]).flat_map(i32::to_le_bytes).collect::<Vec<u8>>();
        memory.put_module(finder.count, &4u32.to_le_bytes());
        memory.put_module(finder.x, &encode_pointer(layout, X));
        memory.put_module(finder.y, &encode_pointer(layout, Y));
        memory.put(X, &entries([(2, 10), (1, 10), (2, 20), (1, 20)]));
        memory.put(Y, &entries([(1, 5), (2, 5), (1, 9), (2, 9)]));
        let frame = engine(&memory, source::UNIT_FINDER).acquire().unwrap();
        assert_eq!(frame.sources, source::UNIT_FINDER);
        assert_eq!(frame.unit_finder.x_unit, [2, 1, 2, 1]);
        assert_eq!(frame.unit_finder.x_edge, [10, 10, 20, 20]);
        assert_eq!(frame.unit_finder.y_unit, [1, 2, 1, 2]);
        assert_eq!(frame.unit_finder.y_edge, [5, 5, 9, 9]);
    });
}

#[test]
fn upgrades_and_techs_carry_the_player_id_of_their_slot() {
    each_layout(|layout| {
        let memory = two_players(layout);
        memory.patch(ROOT + layout.bwgame.max_upgrade_sc_offset + BWGAME_SC_UPGRADE_COUNT + 5, &[3]);
        memory.patch(ROOT + layout.bwgame.upgrade_in_progress_offset + layout.bwgame.upgrade_in_progress_stride, &[1 << 5]);
        memory.patch(ROOT + layout.bwgame.tech_researched_sc_offset + BWGAME_SC_TECH_COUNT + 4, &[1]);
        let c = layout.cunit;
        put_unit(layout, &memory, 0, FakeUnit { unit_type: 122, owner: 3, x: 50, y: 50, uniqueness: 1 });
        memory.patch(POOL + c.order_offset, &[76]);
        memory.patch(POOL + c.upgrade_type_offset, &[5]);
        memory.patch(POOL + c.production_remaining_time_offset, &300u16.to_le_bytes());
        let frame = engine(&memory, source::UPGRADES | source::TECHS).acquire().unwrap();
        assert_eq!(frame.upgrades.player, [3]);
        assert_eq!(frame.upgrades.remaining_frames, [300]);
        let researched = (0..frame.techs.rows()).map(|row| frame.techs.row(row).unwrap()).find(|row| row.researched == 1).unwrap();
        assert_eq!((researched.player, researched.tech_type), (3, 4));
        assert!(frame.techs.player.iter().all(|player| [0, 3].contains(player)));
    });
}

fn empty_trigger_lists(layout: &Layout, memory: &FakeMemory) -> (usize, Vec<u8>) {
    let players = layout.players;
    let word = layout.pointer_bytes;
    memory.put_module(players.participation_mode, &vec![0; 4 + word]);
    let table_address = memory.module.base_address + players.participation_table;
    let mut table = vec![0u8; 8 * 3 * word];
    for executor in 0..8 {
        let sentinel = encode_pointer(layout, table_address + executor * 3 * word);
        table[executor * 3 * word..][..word].copy_from_slice(&sentinel);
        table[executor * 3 * word + word..][..word].copy_from_slice(&sentinel);
    }
    memory.put_module(players.participation_table, &table);
    (table_address, table)
}

#[test]
fn the_trigger_tables_list_each_players_triggers_with_their_conditions_and_actions() {
    each_layout(|layout| {
        use bwrapi_layout::trigger::TRIGGER_BYTES;
        const FIRST: usize = 0x6000_0000;
        const SECOND: usize = 0x6001_0000;
        let memory = two_players(layout);
        let (table_address, _) = empty_trigger_lists(layout, &memory);
        let word = layout.pointer_bytes;
        let head_at = table_address + 2 * 3 * word;
        let sentinel = head_at;
        let node = |previous: usize, next: usize, fill: &dyn Fn(&mut [u8])| {
            let mut node = vec![0u8; 2 * word + TRIGGER_BYTES];
            node[..word].copy_from_slice(&encode_pointer(layout, previous));
            node[word..2 * word].copy_from_slice(&encode_pointer(layout, next));
            fill(&mut node[2 * word..]);
            node
        };
        memory.put(
            FIRST,
            &node(sentinel, SECOND, &|record| {
                fn words(record: &mut [u8], at: usize, values: &[u32]) {
                    for (i, value) in values.iter().enumerate() {
                        record[at + i * 4..][..4].copy_from_slice(&value.to_le_bytes());
                    }
                }
                words(record, 0, &[5, 7, 9]);
                record[12..14].copy_from_slice(&0x22u16.to_le_bytes());
                record[14..18].copy_from_slice(&[10, 3, 1, 2]);
                words(record, 320, &[4, 6, 8, 1000, 17, 99]);
                record[320 + 24..320 + 24 + 2].copy_from_slice(&0x10u16.to_le_bytes());
                record[320 + 26..320 + 29].copy_from_slice(&[7, 2, 0]);
                record[320 + 32 + 26] = 9;
                words(record, 2368, &[0x11]);
                record[2372] = 1;
                record[2372 + 26] = 1;
                record[2399] = 1;
            }),
        );
        memory.put(
            SECOND,
            &node(FIRST, sentinel, &|record| {
                record[320 + 26] = 48;
            }),
        );
        let mut head = vec![0u8; 3 * word];
        head[..word].copy_from_slice(&encode_pointer(layout, SECOND));
        head[word..2 * word].copy_from_slice(&encode_pointer(layout, FIRST));
        head[2 * word..].copy_from_slice(&encode_pointer(layout, 2));
        memory.patch(head_at, &head);

        let sources = source::TRIGGERS | source::TRIGGER_CONDITIONS | source::TRIGGER_ACTIONS;
        let frame = engine(&memory, sources).acquire().unwrap();
        assert_eq!(frame.sources, sources);
        let triggers = &frame.shared.triggers;
        assert_eq!(triggers.player, [2, 2]);
        assert_eq!(triggers.index, [0, 1]);
        assert_eq!(triggers.execution_flags, [0x11, 0]);
        assert_eq!(triggers.execute_for, [1 | 1 << 26, 0]);
        assert_eq!(triggers.current_action, [1, 0]);
        assert_eq!((triggers.conditions.as_slice(), triggers.actions.as_slice()), (&[1, 0][..], &[2, 1][..]));

        let conditions = &frame.shared.trigger_conditions;
        assert_eq!(conditions.rows(), 1);
        let condition = conditions.row(0).unwrap();
        assert_eq!((condition.player, condition.trigger, condition.slot), (2, 0, 0));
        assert_eq!((condition.location, condition.group, condition.count, condition.unit_type), (5, 7, 9, 0x22));
        assert_eq!((condition.comparison, condition.condition, condition.extra, condition.flags), (10, 3, 1, 2));

        let actions = &frame.shared.trigger_actions;
        assert_eq!(
            (actions.trigger.as_slice(), actions.slot.as_slice(), actions.action.as_slice()),
            (&[0, 0, 1][..], &[0, 1, 0][..], &[7, 9, 48][..])
        );
        let action = actions.row(0).unwrap();
        assert_eq!((action.source_location, action.text_string, action.wav_string, action.time), (4, 6, 8, 1000));
        assert_eq!((action.source_group, action.extra, action.unit_type, action.modifier, action.flags), (17, 99, 0x10, 2, 0));

        memory.put_module(layout.players.participation_mode, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let frame = engine(&memory, sources).acquire().unwrap();
        assert_eq!(frame.sources & sources, 0);
    });
}

#[test]
fn participation_read_on_frame_zero_stays_for_the_match() {
    each_layout(|layout| {
        let memory = two_players(layout);
        empty_trigger_lists(layout, &memory);
        root_i32(&memory, layout.bwgame.unit_count_all_offset + (7 * BWGAME_PLAYER_SLOTS) * 4, 1);
        let mut engine = engine(&memory, source::PLAYERS);
        assert_eq!(engine.acquire().unwrap().players.participating, [1, 0]);
        root_put(&memory, layout.bwgame.frame_count_offset, &1u32.to_le_bytes());
        root_i32(&memory, layout.bwgame.unit_count_all_offset + (7 * BWGAME_PLAYER_SLOTS) * 4, 0);
        assert_eq!(engine.acquire().unwrap().players.participating, [1, 0]);
    });
}

#[test]
fn participation_is_read_on_frame_zero_from_start_units_and_triggers() {
    each_layout(|layout| {
        use bwrapi_layout::trigger::TRIGGER_BYTES;
        const NODE: usize = 0x6000_0000;
        let memory = two_players(layout);
        let (table_address, table) = empty_trigger_lists(layout, &memory);
        root_i32(&memory, layout.bwgame.unit_count_all_offset + (7 * BWGAME_PLAYER_SLOTS) * 4, 1);
        let participation = |memory: &Arc<FakeMemory>| {
            let frame = engine(memory, source::PLAYERS).acquire().unwrap();
            (frame.players.participating[0], frame.players.participating[1])
        };
        assert_eq!(participation(&memory), (1, 0));

        let word = layout.pointer_bytes;
        let sentinel = table_address;
        let mut node = vec![0u8; 2 * word + TRIGGER_BYTES];
        node[..word].copy_from_slice(&encode_pointer(layout, sentinel));
        node[word..2 * word].copy_from_slice(&encode_pointer(layout, sentinel));
        let action = 2 * word + 320;
        node[action + 16..action + 20].copy_from_slice(&3u32.to_le_bytes());
        node[action + 26] = 44;
        memory.put(NODE, &node);
        let mut head = table[..3 * word].to_vec();
        head[..word].copy_from_slice(&encode_pointer(layout, NODE));
        head[word..2 * word].copy_from_slice(&encode_pointer(layout, NODE));
        head[2 * word..].copy_from_slice(&encode_pointer(layout, 1));
        memory.patch(table_address, &head);
        assert_eq!(participation(&memory), (1, 1));

        memory.patch(NODE + word, &encode_pointer(layout, 0));
        assert_eq!(participation(&memory), (u8::UNKNOWN, u8::UNKNOWN));
        memory.patch(NODE + word, &encode_pointer(layout, sentinel));

        root_put(&memory, layout.bwgame.frame_count_offset, &1u32.to_le_bytes());
        assert_eq!(participation(&memory), (u8::UNKNOWN, u8::UNKNOWN));
    });
}

#[test]
fn upgrade_levels_are_published_as_the_game_holds_them() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let slot_one = |table: usize, index: usize| ROOT + table + BWGAME_SC_UPGRADE_COUNT + index;
        memory.patch(slot_one(layout.bwgame.current_upgrade_sc_offset, 5), &[4]);
        memory.patch(slot_one(layout.bwgame.max_upgrade_sc_offset, 5), &[2]);
        memory.patch(slot_one(layout.bwgame.current_upgrade_sc_offset, 6), &[1]);
        memory.patch(slot_one(layout.bwgame.max_upgrade_sc_offset, 6), &[5]);
        let frame = engine(&memory, source::UPGRADES).acquire().unwrap();
        assert_eq!(frame.upgrades.player, [3, 3]);
        assert_eq!(frame.upgrades.upgrade_type, [5, 6]);
        assert_eq!(frame.upgrades.level, [4, 1]);
        assert_eq!(frame.upgrades.max_level, [2, 5]);
    });
}

fn put_network_players(memory: &FakeMemory, layout: &Layout) {
    memory.put_module(layout.scalars.session_network_in_match_offset, &[1]);
    let to_game: Vec<u8> = [0u32, 1, 8, 8, 8, 8, 8, 8].iter().flat_map(|slot| slot.to_le_bytes()).collect();
    memory.put_module(layout.players.net_player_to_game, &to_game);
}

/// A match of two humans where the player of slot 1 is gone: the live table marks slot 1, whose Storm id is 0, and the identity table keeps the type the match started with.
#[test]
fn a_player_the_live_table_marks_left_has_left_and_no_other_slot_does() {
    each_layout(|layout| {
        let memory = two_players(layout);
        if !live_player_table_fits(layout) {
            let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
            let row = frame.players.row(1).unwrap();
            assert_eq!((row.player_type, row.left_game), (u8::UNKNOWN, u8::UNKNOWN));
            return;
        }
        let stride = PLAYER_IDENTITY_ENTRY_STRIDE;
        let identity = layout.scalars.player_identity_table_offset + memory.module.base_address;
        memory.patch(identity + 8, &[2]);
        memory.patch(identity + 4, &1u32.to_le_bytes());
        memory.patch(identity + stride + 8, &[2]);
        memory.patch(identity + stride + 4, &0u32.to_le_bytes());
        let row = |memory: &Arc<FakeMemory>| {
            let frame = engine(memory, source::PLAYERS).acquire().unwrap();
            let (alpha, beta) = (frame.players.row(0).unwrap(), frame.players.row(1).unwrap());
            ((alpha.player_type, alpha.left_game), (beta.player_type, beta.left_game))
        };
        put_live_player_table(layout, &memory, &[2, 2]);
        assert_eq!(row(&memory), ((2, 0), (2, 0)));
        put_live_player_table(layout, &memory, &[2, 10]);
        assert_eq!(row(&memory), ((2, 0), (10, 1)));
    });
}

#[test]
fn a_network_player_whose_turn_is_late_is_waited_for() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let players = layout.players;
        put_network_players(&memory, layout);
        let waiting = |flags: [u32; 2]| {
            let mut raw = vec![0u8; 32];
            raw[..4].copy_from_slice(&flags[0].to_le_bytes());
            raw[4..8].copy_from_slice(&flags[1].to_le_bytes());
            memory.put_module(players.net_player_flags, &raw);
            let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
            let row = |slot| frame.players.row(slot).unwrap();
            (row(0).waiting, row(1).waiting)
        };
        assert_eq!(waiting([0x70000, 0x70000]), (0, 0));
        assert_eq!(waiting([0x70000, 0x50000]), (0, 1));
        assert_eq!(waiting([0x70000, 0x10000]), (0, 1));
        assert_eq!(waiting([0x70000, 0]), (0, 0));
    });
}

#[test]
fn network_flags_and_a_live_table_that_cannot_be_read_leave_their_values_unknown() {
    each_layout(|layout| {
        let memory = two_players(layout);
        memory.put_module(layout.scalars.session_network_in_match_offset, &[1]);
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        let row = frame.players.row(1).unwrap();
        assert_eq!(row.waiting, u8::UNKNOWN);
        let blank = in_game(layout, 1);
        let mut identities = vec![0u8; 8 * PLAYER_IDENTITY_ENTRY_STRIDE];
        identities[8] = 2;
        blank.put_module(layout.scalars.player_identity_table_offset, &identities);
        let frame = engine(&blank, source::PLAYERS).acquire().unwrap();
        let row = frame.players.row(0).unwrap();
        assert_eq!((row.player_type, row.left_game), (u8::UNKNOWN, u8::UNKNOWN));
    });
}

#[test]
fn player_values_the_game_rejects_stay_unknown() {
    each_layout(|layout| {
        let memory = two_players(layout);
        root_i32(&memory, layout.bwgame.minerals_offset, -1);
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        let alpha = frame.players.row(0).unwrap();
        assert_eq!((alpha.minerals, alpha.gas), (i32::UNKNOWN, i32::UNKNOWN));
    });
}

#[test]
fn scores_and_totals_are_published_as_the_game_holds_them() {
    each_layout(|layout| {
        let memory = two_players(layout);
        root_i32(&memory, layout.bwgame.player_score_kill_offset, -5);
        root_i32(&memory, layout.bwgame.player_score_custom_offset, -7);
        root_i32(&memory, layout.bwgame.player_units_lost_offset, i32::MIN);
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        let alpha = frame.players.row(0).unwrap();
        assert_eq!((alpha.kill_score, alpha.custom_score), (-5, -7));
        assert_eq!(alpha.units_lost, i32::UNKNOWN);
    });
}

#[test]
fn a_neutral_player_left_or_computer_left_slot_type_counts_as_left() {
    each_layout(|layout| {
        let memory = two_players(layout);
        if !live_player_table_fits(layout) {
            let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
            let row = frame.players.row(1).unwrap();
            assert_eq!((row.player_type, row.left_game), (u8::UNKNOWN, u8::UNKNOWN));
            return;
        }
        let left = |memory: &Arc<FakeMemory>| {
            let frame = engine(memory, source::PLAYERS).acquire().unwrap();
            (frame.players.row(0).unwrap().left_game, frame.players.row(1).unwrap().left_game)
        };
        for (types, expected) in [([7, 2], (1, 0)), ([2, 10], (0, 1)), ([11, 1], (1, 0)), ([5, 2], (0, 0))] {
            put_live_player_table(layout, &memory, &types);
            assert_eq!(left(&memory), expected, "{types:?}");
        }
    });
}

#[test]
fn unit_counts_read_all_four_tables_by_slot_and_skip_all_zero_rows() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let at = |table: usize, unit_type: usize, slot: usize| table + (unit_type * BWGAME_PLAYER_SLOTS + slot) * 4;
        root_i32(&memory, at(layout.bwgame.unit_count_all_offset, 37, 1), 3);
        root_i32(&memory, at(layout.bwgame.unit_count_completed_offset, 37, 1), 2);
        root_i32(&memory, at(layout.bwgame.unit_count_killed_offset, 37, 1), 5);
        root_i32(&memory, at(layout.bwgame.unit_count_dead_offset, 37, 1), 7);
        root_i32(&memory, at(layout.bwgame.unit_count_killed_offset, 40, 0), 1);
        root_i32(&memory, at(layout.bwgame.unit_count_all_offset, 41, 2), 4);
        let frame = engine(&memory, source::UNIT_COUNTS).acquire().unwrap();
        assert_eq!(frame.unit_counts.rows(), 2);
        let first = frame.unit_counts.row(0).unwrap();
        let second = frame.unit_counts.row(1).unwrap();
        assert_eq!((first.player, first.unit_type, first.all, first.completed, first.killed, first.dead), (0, 40, 0, 0, 1, 0));
        assert_eq!((second.player, second.unit_type, second.all, second.completed, second.killed, second.dead), (3, 37, 3, 2, 5, 7));
    });
}

#[test]
fn a_replay_that_stands_on_its_pause_button_reads_paused_and_a_match_does_not() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let paused = |memory: &Arc<FakeMemory>| engine(memory, source::GAME).acquire().unwrap().game.row(0).unwrap().paused;
        memory.put_module(layout.scalars.session_paused_offset, &[0]);
        memory.put_module(layout.scenario.replay_paused, &1u32.to_le_bytes());
        assert_eq!(paused(&memory), 0);
        memory.put_module(layout.scenario.is_replay, &1u32.to_le_bytes());
        assert_eq!(paused(&memory), 1);
        memory.put_module(layout.scenario.replay_paused, &0u32.to_le_bytes());
        assert_eq!(paused(&memory), 0);
    });
}

#[test]
fn game_row_decodes_session_timing_seed_and_map_names() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let scalars = &layout.scalars;
        memory.put_module(layout.replay.header + 0x3c, &10u16.to_le_bytes());
        memory.put_module(scalars.session_paused_offset, &[1]);
        memory.put_module(scalars.session_network_in_match_offset, &[1]);
        memory.put_module(scalars.session_latency_raw_offset, &1u32.to_le_bytes());
        memory.put_module(scalars.session_builtin_turn_latency_offset, &4u32.to_le_bytes());
        memory.put_module(scalars.session_sync_active_offset, &1u32.to_le_bytes());
        memory.put_module(layout.network_provider, b"TENB");
        memory.put_module(scalars.game_speed_pointer_offset, &encode_pointer(layout, SPEED_OBJECT));
        memory.put(SPEED_OBJECT + layout.pointer_bytes, &2u32.to_le_bytes());
        let delays: Vec<u8> = [167u32, 111, 83, 67, 56, 48, 42].iter().flat_map(|value| value.to_le_bytes()).collect();
        memory.put_module(scalars.game_speed_primary_delays_offset, &delays);
        let turn_frames: Vec<u8> = [1000u32, 1000, 1488, 1000, 1000, 1000, 1000].iter().flat_map(|value| value.to_le_bytes()).collect();
        memory.put_module(scalars.turn_frames_milli_offset, &turn_frames);
        memory.put_module(layout.replay.header + layout.replay.seed, &0xdead_beefu32.to_le_bytes());
        memory.put_module(layout.replay.header + layout.replay.frames, &4321u32.to_le_bytes());
        root_put(&memory, layout.bwgame.map_file_name_offset, b"C:\\maps\\Fighting Spirit.scx\0");
        root_put(&memory, layout.bwgame.map_title_offset, b"  Fighting Spirit \0");
        root_put(&memory, layout.bwgame.countdown_seconds_offset, &7u32.to_le_bytes());
        root_put(&memory, layout.bwgame.elapsed_time_offset, &123u32.to_le_bytes());
        root_put(&memory, layout.bwgame.tileset_offset, &6u16.to_le_bytes());
        put_mission_state(&memory, layout);
        let mut identities = vec![0u8; (BWGAME_NEUTRAL_PLAYER + 1) * PLAYER_IDENTITY_ENTRY_STRIDE];
        identities[BWGAME_NEUTRAL_PLAYER * PLAYER_IDENTITY_ENTRY_STRIDE + 9] = 4;
        memory.put_module(scalars.player_identity_table_offset, &identities);
        root_put(&memory, layout.bwgame.player_color_index_offset + BWGAME_NEUTRAL_PLAYER, &[51]);

        let frame = engine(&memory, source::GAME).acquire().unwrap();
        assert_eq!(frame.game.rows(), 1);
        let game = frame.game.row(0).unwrap();
        assert_eq!((game.game_type, game.multiplayer, game.paused), (10, 1, 1));
        assert_eq!((game.latency, game.game_speed, game.turn_frames_milli), (1, 2, 1488));
        assert_eq!(game.battle_net, 1);
        assert_eq!((game.frame_ms, game.elapsed_seconds, game.countdown_seconds), (83, 123, 7));
        assert_eq!((game.random_seed, game.replay_frames), (0xdead_beef, 4321));
        assert_eq!(frame.game.text_of(game.map_path), "C:\\maps\\Fighting Spirit.scx");
        assert_eq!(frame.game.text_of(game.map_file), "Fighting Spirit.scx");
        assert_eq!(frame.game.text_of(game.map_title), "  Fighting Spirit ");
        assert_eq!((game.neutral_race, game.neutral_color), (4, 51));
        assert_eq!(game.tileset, 6);
        assert_mission_state(&game);
    });
}

#[test]
fn the_local_result_is_the_status_of_the_local_players_slot() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let mut cluster = [0u8; 0x14];
        let mut seat = |id: i32| {
            for offset in [0x00, 0x04, 0x0c, 0x10] {
                cluster[offset..offset + 4].copy_from_slice(&id.to_le_bytes());
            }
            memory.put_module(layout.scalars.current_player_id_cluster_offset, &cluster);
        };
        let mut engine = engine(&memory, source::GAME);
        let result = |engine: &mut crate::Engine| engine.acquire().unwrap().game.row(0).unwrap().local_result;
        seat(3);
        assert_eq!(result(&mut engine), 1);
        root_put(&memory, layout.bwgame.player_victory_status_offset + 1, &[2]);
        assert_eq!(result(&mut engine), 2);
        root_put(&memory, layout.bwgame.player_victory_status_offset + 1, &[0]);
        assert_eq!(result(&mut engine), 0);
        seat(0);
        assert_eq!(result(&mut engine), 0);
        seat(3);
        root_put(&memory, layout.bwgame.player_victory_status_offset + 1, &[2]);
        assert_eq!(result(&mut engine), 2);
        memory.put_module(layout.scenario.is_replay, &1u32.to_le_bytes());
        assert_eq!(result(&mut engine), 0, "a replay has no local player");
    });
}

fn put_mission_state(memory: &FakeMemory, layout: &Layout) {
    let bw = &layout.bwgame;
    root_put(memory, bw.campaign_mission_offset, &40u16.to_le_bytes());
    root_put(memory, bw.objectives_string_offset, &12u32.to_le_bytes());
    let mut board = [0u8; BWGAME_LEADERBOARD_BYTES];
    board[LEADERBOARD_COMPUTERS..][..4].copy_from_slice(&5u32.to_le_bytes());
    board[LEADERBOARD_ACTION..][..2].copy_from_slice(&36u16.to_le_bytes());
    board[LEADERBOARD_SUBJECT..][..2].copy_from_slice(&37u16.to_le_bytes());
    board[LEADERBOARD_GOAL..][..4].copy_from_slice(&99u32.to_le_bytes());
    board[LEADERBOARD_LABEL..][..4].copy_from_slice(&13u32.to_le_bytes());
    root_put(memory, bw.leaderboard_offset, &board);
    root_put(memory, bw.countdown_paused_offset, &[1]);
}

fn assert_mission_state(game: &crate::tables::GameRow) {
    assert_eq!((game.campaign_mission, game.objectives_string, game.countdown_paused), (40, 12, 1));
    assert_eq!((game.leaderboard_computers, game.leaderboard_action, game.leaderboard_subject), (1, 36, 37));
    assert_eq!((game.leaderboard_goal, game.leaderboard_label_string), (99, 13));
}

#[test]
fn switches_and_locations_are_the_game_bits_and_records() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let bw = &layout.bwgame;
        root_put(&memory, bw.switches_offset, &[0b0000_0101, 0, 0, 0x80]);
        for (location, (left, top, right, bottom, name, flags)) in
            [(0usize, (1i32, 2i32, 3i32, 4i32, 5u16, 6u16)), (254, (-7, 64, 640, 480, 0, 0x0a))]
        {
            let mut record = Vec::new();
            for value in [left, top, right, bottom] {
                record.extend_from_slice(&value.to_le_bytes());
            }
            record.extend_from_slice(&name.to_le_bytes());
            record.extend_from_slice(&flags.to_le_bytes());
            root_put(&memory, bw.locations_offset + location * BWGAME_LOCATION_BYTES, &record);
        }

        memory.reads.lock().unwrap().clear();
        let frame = engine(&memory, source::SWITCHES | source::LOCATIONS).acquire().unwrap();
        assert!(memory.reads.lock().unwrap().iter().all(|(address, size)| *address != ROOT || *size < bw.read_bytes()));
        assert_eq!(frame.sources, source::SWITCHES | source::LOCATIONS);
        let set: Vec<u8> = (0..frame.switches.rows()).filter(|row| frame.switches.set[*row] == 1).map(|row| frame.switches.id[row]).collect();
        assert_eq!((frame.switches.rows(), set), (256, vec![0, 2, 31]));
        assert_eq!(frame.locations.rows(), 255);
        let first = frame.locations.row(0).unwrap();
        assert_eq!((first.id, first.left, first.top, first.right, first.bottom, first.name_string, first.flags), (0, 1, 2, 3, 4, 5, 6));
        let last = frame.locations.row(254).unwrap();
        assert_eq!((last.id, last.left, last.top, last.right, last.bottom, last.name_string, last.flags), (254, -7, 64, 640, 480, 0, 0x0a));
        assert_eq!(frame.locations.row(1).unwrap().right, 0);
    });
}

const PATH_BASE: usize = 0x6100_0000;

#[test]
fn paths_are_the_records_the_live_units_point_at() {
    use bwrapi_layout::path::*;
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.put_module(layout.cunit.path_array_pointer_rva, &encode_pointer(layout, PATH_BASE));
        let mut array = vec![0u8; PATH_COUNT * PATH_RECORD_BYTES];
        let record = &mut array[3 * PATH_RECORD_BYTES..][..PATH_RECORD_BYTES];
        for (at, (x, y)) in [(PATH_START, (10i16, 11i16)), (PATH_NEXT, (20, 21)), (PATH_END, (30, -31))] {
            record[at..][..2].copy_from_slice(&x.to_le_bytes());
            record[at + 2..][..2].copy_from_slice(&y.to_le_bytes());
        }
        record[PATH_CREATED_FRAME..][..4].copy_from_slice(&777u32.to_le_bytes());
        record[PATH_POINT_COUNT] = 2;
        record[PATH_CURRENT_POINT] = 1;
        for (index, (x, y)) in [(100i16, 101i16), (200, 201)].into_iter().enumerate() {
            record[PATH_POINTS + index * 4..][..2].copy_from_slice(&x.to_le_bytes());
            record[PATH_POINTS + index * 4 + 2..][..2].copy_from_slice(&y.to_le_bytes());
        }
        array[PATH_RECORD_BYTES + PATH_POINT_COUNT] = 200;
        memory.put(PATH_BASE, &array);
        let pointers = [
            PATH_BASE + 3 * PATH_RECORD_BYTES,
            PATH_BASE + PATH_RECORD_BYTES,
            PATH_BASE + PATH_RECORD_BYTES + 4,
            PATH_BASE + PATH_COUNT * PATH_RECORD_BYTES,
        ];
        for (slot, pointer) in pointers.into_iter().enumerate() {
            put_unit(layout, &memory, slot, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: slot as u8 + 1 });
            memory.patch(POOL + slot * layout.cunit.record_stride + layout.cunit.path_ptr_offset, &encode_pointer(layout, pointer));
        }

        let frame = engine(&memory, source::UNITS | source::PATHS | source::PATH_POINTS).acquire().unwrap();
        let (paths, points) = (&frame.paths, &frame.path_points);
        assert_eq!(paths.unit, [frame.units.id[0], frame.units.id[1]]);
        let first = paths.row(0).unwrap();
        assert_eq!((first.start_x, first.start_y, first.next_x, first.next_y, first.end_x, first.end_y), (10, 11, 20, 21, 30, -31));
        assert_eq!((first.created_frame, first.points, first.current), (777, 2, 1));
        assert_eq!(paths.points[1] as usize, PATH_POINTS_MAX);
        assert_eq!(points.unit[..2], [frame.units.id[0]; 2]);
        assert_eq!((points.index[..2].to_vec(), points.x[..2].to_vec(), points.y[..2].to_vec()), (vec![0, 1], vec![100, 200], vec![101, 201]));
        assert_eq!(points.rows(), 2 + PATH_POINTS_MAX);

        let only_paths = engine(&memory, source::PATHS).acquire().unwrap();
        assert_eq!((only_paths.paths.rows(), only_paths.path_points.rows()), (2, 0));
    });
}

#[test]
fn game_alone_reads_only_its_root_spans_and_decodes_the_same_row() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        root_put(&memory, layout.bwgame.map_file_name_offset, b"C:\\maps\\Fighting Spirit.scx\0");
        root_put(&memory, layout.bwgame.map_title_offset, b"  Fighting Spirit \0");
        root_put(&memory, layout.bwgame.player_color_index_offset + BWGAME_NEUTRAL_PLAYER, &[51]);
        root_put(&memory, layout.bwgame.countdown_seconds_offset, &7u32.to_le_bytes());
        root_put(&memory, layout.bwgame.elapsed_time_offset, &123u32.to_le_bytes());
        put_mission_state(&memory, layout);

        memory.reads.lock().unwrap().clear();
        let partial = engine(&memory, source::GAME).acquire().unwrap();
        assert!(memory.reads.lock().unwrap().iter().all(|(address, size)| *address != ROOT || *size < layout.bwgame.read_bytes()));
        let full = engine(&memory, source::GAME | source::FORCES).acquire().unwrap();
        assert!(memory.reads.lock().unwrap().iter().any(|(address, size)| *address == ROOT && *size == layout.bwgame.read_bytes()));
        assert_eq!(partial.game.row(0), full.game.row(0));
        assert_eq!(partial.game.row(0).unwrap().countdown_seconds, 7);
        assert_mission_state(&partial.game.row(0).unwrap());
    });
}

#[test]
fn map_names_are_utf8_with_their_color_codes() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        root_put(&memory, layout.bwgame.map_file_name_offset, "C:\\maps\\\u{b378}\u{d0c0}.scx\0".as_bytes());
        root_put(&memory, layout.bwgame.map_title_offset, "\x07\u{b378}\u{d0c0} 2\0".as_bytes());
        let frame = engine(&memory, source::GAME).acquire().unwrap();
        let game = frame.game.row(0).unwrap();
        assert_eq!(frame.game.text_of(game.map_file), "\u{b378}\u{d0c0}.scx");
        assert_eq!(frame.game.text_of(game.map_title), "\x07\u{b378}\u{d0c0} 2");
    });
}

#[cfg(windows)]
#[test]
fn map_names_in_the_korean_code_page_are_converted() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        root_put(&memory, layout.bwgame.map_file_name_offset, b"C:\\maps\\\xb5\xa8\xc5\xb8.scx\\\xb5\xa8.scx\0");
        root_put(&memory, layout.bwgame.map_title_offset, b"\xb5\xa8\xc5\xb8 \0");
        let frame = engine(&memory, source::GAME).acquire().unwrap();
        let game = frame.game.row(0).unwrap();
        assert_eq!(frame.game.text_of(game.map_file), "\u{b378}.scx");
        assert_eq!(frame.game.text_of(game.map_title), "\u{b378}\u{d0c0} ");
    });
}

#[test]
fn game_row_keeps_unreadable_values_unknown() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let frame = engine(&memory, source::GAME).acquire().unwrap();
        let game = frame.game.row(0).unwrap();
        assert_eq!(
            (game.game_type, game.multiplayer, game.paused, game.latency, game.game_speed, game.turn_frames_milli, game.frame_ms),
            (u8::UNKNOWN, u8::UNKNOWN, u8::UNKNOWN, u8::UNKNOWN, u8::UNKNOWN, u32::UNKNOWN, u32::UNKNOWN)
        );
        assert_eq!((game.random_seed, game.replay_frames), (u32::UNKNOWN, u32::UNKNOWN));
        assert_eq!((game.elapsed_seconds, game.countdown_seconds), (0, 0));
        assert_eq!((frame.game.text_of(game.map_path), frame.game.text_of(game.map_file), frame.game.text_of(game.map_title)), ("", "", ""));
    });
}

#[test]
fn forces_start_locations_and_availability_are_decoded() {
    each_layout(|layout| {
        let memory = two_players(layout);
        for (index, name) in ["Team A", "Team B", "", "Team D"].iter().enumerate() {
            root_put(&memory, layout.bwgame.force_names_offset + index * BWGAME_FORCE_NAME_BYTES, name.as_bytes());
        }
        // A position off the tile grid (288, 180) rounds down to its build tile.
        root_put(&memory, layout.bwgame.start_positions_offset + 8, &tile_center(5, 6));
        root_put(&memory, layout.bwgame.start_positions_offset + 12, &[0, 0, 0, 0]);
        root_put(&memory, layout.bwgame.start_positions_offset + 16, &[1, 0, 1, 0]);
        root_put(&memory, layout.bwgame.start_positions_offset + 20, &tile_center(20, 21));
        root_put(&memory, layout.bwgame.start_positions_offset + 24, &[0x20, 0x01, 0xb4, 0x00]);
        root_put(&memory, layout.bwgame.player_unit_availability_offset + 8, &[1]);
        root_put(&memory, layout.bwgame.player_unit_availability_offset + BWGAME_UNIT_COUNT_TYPE_COUNT + 7, &[1]);

        let sources = source::FORCES | source::START_LOCATIONS | source::UNIT_AVAILABILITY;
        let frame = engine(&memory, sources).acquire().unwrap();

        assert_eq!(frame.forces.id, [1, 2, 3, 4]);
        let names: Vec<&str> = (0..4).map(|index| frame.forces.text_of(frame.forces.name[index])).collect();
        assert_eq!(names, ["Team A", "Team B", "", "Team D"]);

        assert_eq!(frame.start_locations.x, [5, 10, 5, -1, 20, 7]);
        assert_eq!(frame.start_locations.y, [6, 11, 6, -1, 21, 4]);
        let owner = |slot: u8| match slot {
            0 => 0,
            1 => 3,
            _ => u8::UNKNOWN,
        };
        assert!(frame.start_locations.slot.contains(&1));
        assert!(frame.start_locations.slot.iter().zip(&frame.start_locations.player).all(|(slot, player)| *player == owner(*slot)));

        assert_eq!(frame.unit_availability.rows(), 2 * BWGAME_UNIT_COUNT_TYPE_COUNT);
        let available = |player: u8, unit_type: u16| {
            let index = (0..frame.unit_availability.rows())
                .find(|index| frame.unit_availability.player[*index] == player && frame.unit_availability.unit_type[*index] == unit_type)
                .unwrap();
            frame.unit_availability.available[index]
        };
        assert_eq!((available(0, 8), available(0, 7), available(3, 7), available(3, 8)), (1, 0, 1, 0));
        assert!((0..frame.unit_availability.rows()).all(|index| matches!(frame.unit_availability.player[index], 0 | 3)));
    });
}

#[test]
fn a_source_that_is_not_subscribed_reads_none_of_its_memory() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let identities = layout.scalars.player_identity_table_offset + memory.module.base_address;

        let mut units = engine(&memory, source::UNITS);
        units.acquire().unwrap();
        assert_eq!(memory.reads_in(ROOT, 1), 0);
        assert_eq!(memory.reads_in(ROOT + 0x150, layout.bwgame.metadata_read_bytes() - 0x150), 0);
        assert_eq!(memory.reads_in(identities, 8 * PLAYER_IDENTITY_ENTRY_STRIDE), 0);

        memory.reads.lock().unwrap().clear();
        engine(&memory, source::UNIT_COUNTS).acquire().unwrap();
        assert_eq!(memory.reads_in(ROOT, 1), 1);

        memory.reads.lock().unwrap().clear();
        let others = source::PLAYERS | source::FORCES | source::START_LOCATIONS | source::UNIT_AVAILABILITY | source::GAME;
        engine(&memory, others).acquire().unwrap();
        assert_eq!(memory.reads_in(ROOT, 1), 1);

        memory.reads.lock().unwrap().clear();
        engine(&memory, source::GAME).acquire().unwrap();
        assert_eq!(memory.reads_in(identities, 8 * PLAYER_IDENTITY_ENTRY_STRIDE), 0);
    });
}

fn put_utf8_names(memory: &FakeMemory, layout: &Layout, names: &[&[u8]]) {
    let replay = &layout.replay;
    let mut block = vec![0u8; replay.player_name_rows * replay.player_name_bytes];
    for (slot, name) in names.iter().enumerate() {
        block[slot * replay.player_name_bytes..][..name.len()].copy_from_slice(name);
    }
    memory.put_module(replay.header + replay.player_names, &block);
}

#[test]
fn viewport_reads_the_screen_and_how_far_it_moves() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        memory.put_module(layout.scalars.viewport_map_x_offset, &320u32.to_le_bytes());
        memory.put_module(layout.scalars.viewport_map_y_offset, &640u32.to_le_bytes());
        let frame = engine(&memory, source::VIEWPORT).acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.x, row.y, row.screen_max_x, row.screen_max_y), (320, 640, i32::UNKNOWN, i32::UNKNOWN));
        assert_eq!((row.width, row.height, row.chat_mode), (i32::UNKNOWN, i32::UNKNOWN, u8::UNKNOWN));
        assert!(row.zoom.is_nan());
        assert_eq!((row.screen_width, row.screen_height), (i32::UNKNOWN, layout.render.screen_height as i32));
        assert_eq!((row.render_width, row.render_height, row.hd), (i32::UNKNOWN, i32::UNKNOWN, u8::UNKNOWN));
        drop(frame);

        memory.put_module(layout.commands.screen_max_x, &3456u32.to_le_bytes());
        memory.put_module(layout.commands.screen_max_y, &3713u32.to_le_bytes());
        let frame = engine(&memory, source::VIEWPORT).acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.x, row.y, row.screen_max_x, row.screen_max_y), (320, 640, 3456, 3713));

        memory.put_module(layout.scalars.game_screen_offset, &[0x80, 2, 0, 0, 0xe0, 1, 0, 0]);
        memory.put_module(layout.scalars.chat_box_mode_offset, &[3]);
        let frame = engine(&memory, source::VIEWPORT).acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.width, row.height, row.chat_mode), (640, 480, 3));
        assert_eq!((row.screen_width, row.screen_height), (i32::UNKNOWN, 480));
        drop(frame);

        memory.put_module(layout.scalars.game_screen_zoom_offset, &1.0f32.to_le_bytes());
        let frame = engine(&memory, source::VIEWPORT).acquire().unwrap();
        assert_eq!(frame.viewport.row(0).unwrap().screen_width, 640);
        drop(frame);

        memory.put_module(layout.scalars.game_screen_offset, &641u32.to_le_bytes());
        memory.put_module(layout.scalars.game_screen_zoom_offset, &1.331f32.to_le_bytes());
        let frame = engine(&memory, source::VIEWPORT).acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.zoom, row.screen_width, row.screen_height), (1.331, 853, 480));
    });
}

#[test]
fn viewport_carries_the_render_size_and_hd_the_dll_gives() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        memory.put_module(layout.scalars.viewport_map_x_offset, &0u32.to_le_bytes());
        memory.put_module(layout.scalars.viewport_map_y_offset, &0u32.to_le_bytes());
        let mut engine = engine(&memory, source::VIEWPORT);
        engine.set_render(Some(crate::RenderInput { width: 3840, height: 2160, hd: 1 }));
        let frame = engine.acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.render_width, row.render_height, row.hd), (3840, 2160, 1));
        drop(frame);

        engine.set_render(Some(crate::RenderInput { width: 1280, height: 960, hd: 0 }));
        let frame = engine.acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.render_width, row.render_height, row.hd), (1280, 960, 0));
        drop(frame);

        engine.set_render(None);
        let frame = engine.acquire().unwrap();
        let row = frame.viewport.row(0).unwrap();
        assert_eq!((row.render_width, row.render_height, row.hd), (i32::UNKNOWN, i32::UNKNOWN, u8::UNKNOWN));
    });
}

const ACTION_NODE: usize = 0x6000_0000;

/// The counter with one node at `time_ms`; `counts` are (slot, all total, effective total, all weighted, effective weighted).
fn put_actions(memory: &FakeMemory, layout: &Layout, nodes: usize, time_ms: u32, counts: &[(usize, i32, i32, f32, f32)]) {
    let actions = &layout.actions;
    let counts_bytes = bwrapi_layout::ACTION_PLAYERS * bwrapi_layout::ACTION_KINDS * 4;
    let mut head = vec![0u8; actions.weighted + counts_bytes];
    let width = layout.pointer_bytes;
    head[actions.first_node..][..width].copy_from_slice(&encode_pointer(layout, ACTION_NODE));
    head[actions.node_count..][..width].copy_from_slice(&encode_pointer(layout, nodes));
    let mut node = vec![0u8; actions.node_totals + counts_bytes];
    node[actions.node_time..][..4].copy_from_slice(&time_ms.to_le_bytes());
    for &(slot, all, effective, weighted_all, weighted_effective) in counts {
        let at = |kind: usize| (slot * bwrapi_layout::ACTION_KINDS + kind) * 4;
        let (all_at, effective_at) = (at(bwrapi_layout::ACTION_KIND_ALL), at(bwrapi_layout::ACTION_KIND_EFFECTIVE));
        node[actions.node_totals + all_at..][..4].copy_from_slice(&all.to_le_bytes());
        node[actions.node_totals + effective_at..][..4].copy_from_slice(&effective.to_le_bytes());
        head[actions.weighted + all_at..][..4].copy_from_slice(&weighted_all.to_le_bytes());
        head[actions.weighted + effective_at..][..4].copy_from_slice(&weighted_effective.to_le_bytes());
    }
    memory.put_module(actions.counter, &head);
    memory.put(ACTION_NODE, &node);
}

fn put_speed(memory: &FakeMemory, layout: &Layout, speed: u32) {
    let scalars = &layout.scalars;
    memory.put_module(scalars.game_speed_pointer_offset, &encode_pointer(layout, SPEED_OBJECT));
    memory.put(SPEED_OBJECT + layout.pointer_bytes, &speed.to_le_bytes());
    let delays: Vec<u8> = [167u32, 111, 83, 67, 56, 48, 42].iter().flat_map(|value| value.to_le_bytes()).collect();
    memory.put_module(scalars.game_speed_primary_delays_offset, &delays);
}

fn beta_actions(memory: &Arc<FakeMemory>) -> (i32, i32, i32, i32) {
    let frame = engine(memory, source::PLAYERS).acquire().unwrap();
    let beta = frame.players.row(1).unwrap();
    (beta.actions, beta.effective_actions, beta.apm, beta.effective_apm)
}

#[test]
fn player_actions_are_unknown_while_the_game_keeps_no_count() {
    each_layout(|layout| {
        let memory = two_players(layout);
        assert_eq!(beta_actions(&memory), (i32::UNKNOWN, i32::UNKNOWN, i32::UNKNOWN, i32::UNKNOWN));
        put_speed(&memory, layout, 6);
        memory.put_module(layout.scenario.is_replay, &0u32.to_le_bytes());
        memory.put_module(layout.actions.frame_ms_mode, &0u32.to_le_bytes());
        put_actions(&memory, layout, 0, 59_958, &[(1, 120, 70, 100.0, 50.0)]);
        assert_eq!(beta_actions(&memory), (i32::UNKNOWN, i32::UNKNOWN, i32::UNKNOWN, i32::UNKNOWN));
    });
}

#[test]
fn player_actions_are_the_game_counts_and_the_rate_it_shows() {
    each_layout(|layout| {
        let memory = two_players(layout);
        memory.put_module(layout.scenario.is_replay, &0u32.to_le_bytes());
        memory.put_module(layout.actions.frame_ms_mode, &0u32.to_le_bytes());
        put_actions(&memory, layout, 3, 59_958, &[(0, 9, 8, 7.0, 6.0), (1, 120, 70, 100.0, 50.0)]);
        assert_eq!(beta_actions(&memory), (120, 70, i32::UNKNOWN, i32::UNKNOWN));

        put_speed(&memory, layout, 6);
        assert_eq!(beta_actions(&memory), (120, 70, 181, 90));

        let modes: Vec<u8> = [0u32, 36, 29].iter().flat_map(|value| value.to_le_bytes()).collect();
        memory.put_module(layout.actions.mode_frame_ms, &modes);
        memory.put_module(layout.actions.frame_ms_mode, &1u32.to_le_bytes());
        put_actions(&memory, layout, 3, 120_000, &[(1, 400, 200, 240.0, 120.0)]);
        assert_eq!(beta_actions(&memory), (400, 200, 343, 171));

        let replay_delays: Vec<u8> = [167u32, 111, 83].iter().flat_map(|value| value.to_le_bytes()).collect();
        memory.put_module(layout.actions.replay_frame_ms, &replay_delays);
        memory.put_module(layout.actions.replay_speed, &[2]);
        memory.put_module(layout.scenario.is_replay, &1u32.to_le_bytes());
        put_actions(&memory, layout, 1, 0, &[(1, 3, 1, 3.0, 1.0)]);
        assert_eq!(beta_actions(&memory), (3, 1, 400, 133));
    });
}

#[test]
fn player_names_come_from_the_utf8_rows() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let long = "\u{b378}\u{d0c0}".repeat(15);
        put_utf8_names(&memory, layout, &[long.as_bytes(), b""]);
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        assert_eq!(frame.players.text_of(frame.players.row(0).unwrap().name), long);
        assert_eq!(frame.players.text_of(frame.players.row(1).unwrap().name), "Beta");

        put_utf8_names(&memory, layout, &[b"\x03Alpha", "\u{ac00}".repeat(31).as_bytes()]);
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        assert_eq!(frame.players.text_of(frame.players.row(0).unwrap().name).as_bytes()[..6], *b"\x03Alpha");
        let full = frame.players.row(1).unwrap().name;
        assert_eq!(frame.players.text_of(full), "\u{ac00}".repeat(31));
    });
}

#[cfg(windows)]
#[test]
fn a_name_only_in_the_system_code_page_reads_as_the_game_does() {
    each_layout(|layout| {
        let memory = two_players(layout);
        memory.patch(MODULE_BASE + layout.scalars.player_identity_table_offset + 0x0b, b"\xb5\xa8\xc5\xb8 \xba\xd0\xb4\xeb\0");
        let frame = engine(&memory, source::PLAYERS).acquire().unwrap();
        assert_eq!(frame.players.text_of(frame.players.row(0).unwrap().name), "\u{b378}\u{d0c0} \u{bd84}\u{b300}");
    });
}

#[test]
fn render_rows_come_from_the_sprite_and_image_pools() {
    each_layout(|layout| {
        let (pools, sprite, image, width) = (&layout.sprite_pools, &layout.csprite, &layout.cimage, layout.pointer_bytes);
        let memory = in_game(layout, 4);
        let (sprites, images) = (0x6000_0000usize, 0x6010_0000usize);
        memory.put_module(pools.sprites, &encode_pointer(layout, sprites));
        memory.put_module(pools.sprite_capacity, &4u32.to_le_bytes());
        memory.put_module(pools.images, &encode_pointer(layout, images));
        memory.put_module(pools.image_capacity, &4u32.to_le_bytes());
        let mut sprite_pool = vec![0u8; 4 * pools.sprite_bytes];
        let mut image_pool = vec![0u8; 4 * pools.image_bytes];
        let sprite_at = |index: usize| sprites + index * pools.sprite_bytes;
        let image_at = |index: usize| images + index * pools.image_bytes;
        for (index, main) in [(1usize, image_at(2)), (2, 0)] {
            let record = &mut sprite_pool[index * pools.sprite_bytes..][..pools.sprite_bytes];
            record[sprite.visibility_flags_offset] = 0b101;
            record[sprite.main_image_ptr_offset..][..width].copy_from_slice(&encode_pointer(layout, main));
        }
        let record = &mut image_pool[2 * pools.image_bytes..][..pools.image_bytes];
        record[image.map_x_offset..][..2].copy_from_slice(&120i16.to_le_bytes());
        record[image.map_y_offset..][..2].copy_from_slice(&130i16.to_le_bytes());
        record[image.animation_offset] = 5;
        record[image.frame_set_offset..][..2].copy_from_slice(&34u16.to_le_bytes());
        record[image.parent_sprite_ptr_offset..][..width].copy_from_slice(&encode_pointer(layout, sprite_at(1)));
        memory.put(sprites, &sprite_pool);
        memory.put(images, &image_pool);
        for (slot, uniqueness, sprite_pointer) in
            [(0usize, 1u8, sprite_at(1)), (1, 2, sprite_at(2)), (2, 3, sprites + 8 * pools.sprite_bytes), (3, 4, sprite_at(1) + 1)]
        {
            put_unit(layout, &memory, slot, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness });
            memory.patch(POOL + slot * layout.cunit.record_stride + layout.cunit.sprite_ptr_offset, &encode_pointer(layout, sprite_pointer));
        }
        let frame = engine(&memory, source::RENDER).acquire().unwrap();
        let rows: Vec<_> = (0..4).map(|row| frame.render.row(row).unwrap()).collect();
        assert_eq!((rows[0].sprite, rows[0].x, rows[0].y, rows[0].visible_to, rows[0].animation, rows[0].frame_set), (2, 120, 130, 0b101, 5, 34));
        assert_eq!(
            (rows[1].sprite, rows[1].x, rows[1].visible_to, rows[1].animation, rows[1].frame_set),
            (3, i16::UNKNOWN, 0b101, u8::UNKNOWN, u16::UNKNOWN)
        );
        for row in &rows[2..] {
            assert_eq!((row.sprite, row.x, row.visible_to, row.animation), (u32::UNKNOWN, i16::UNKNOWN, u16::UNKNOWN, u8::UNKNOWN));
        }

        memory.patch(images + 2 * pools.image_bytes + image.parent_sprite_ptr_offset, &encode_pointer(layout, sprite_at(3)));
        let frame = engine(&memory, source::RENDER).acquire().unwrap();
        assert_eq!((frame.render.x[0], frame.render.visible_to[0], frame.render.sprite[0]), (i16::UNKNOWN, 0b101, 2));
    });
}

const FOG_BASE: usize = 0x6200_0000;

type FogRecord = (usize, usize, usize, u16, usize);

fn put_fog(layout: &Layout, memory: &FakeMemory, records: &[FogRecord], head: usize, tail: usize) {
    let (fog, pools, sprite, image, width) = (&layout.fog_sprites, &layout.sprite_pools, &layout.csprite, &layout.cimage, layout.pointer_bytes);
    let (sprites, images) = (0x6000_0000usize, 0x6010_0000usize);
    memory.put_module(pools.sprites, &encode_pointer(layout, sprites));
    memory.put_module(pools.sprite_capacity, &4u32.to_le_bytes());
    memory.put_module(pools.images, &encode_pointer(layout, images));
    memory.put_module(pools.image_capacity, &4u32.to_le_bytes());
    let mut sprite_pool = vec![0u8; 4 * pools.sprite_bytes];
    let mut image_pool = vec![0u8; 4 * pools.image_bytes];
    for (index, player, main) in [(1usize, 3u8, images + 2 * pools.image_bytes), (3, 4, 0)] {
        let record = &mut sprite_pool[index * pools.sprite_bytes..][..pools.sprite_bytes];
        record[sprite.player_offset] = player;
        record[sprite.main_image_ptr_offset..][..width].copy_from_slice(&encode_pointer(layout, main));
    }
    let record = &mut image_pool[2 * pools.image_bytes..][..pools.image_bytes];
    record[image.map_x_offset..][..2].copy_from_slice(&120i16.to_le_bytes());
    record[image.map_y_offset..][..2].copy_from_slice(&130i16.to_le_bytes());
    memory.put(sprites, &sprite_pool);
    memory.put(images, &image_pool);

    memory.put_module(fog.array_pointer_rva, &encode_pointer(layout, FOG_BASE));
    memory.put_module(fog.capacity_rva, &1000u32.to_le_bytes());
    memory.put_module(fog.head_rva, &encode_pointer(layout, head));
    memory.put_module(fog.tail_rva, &encode_pointer(layout, tail));
    let mut array = vec![0u8; 1000 * fog.record_bytes];
    for &(index, prev, next, unit_type, sprite_pointer) in records {
        let record = &mut array[index * fog.record_bytes..][..fog.record_bytes];
        record[fog.prev_offset..][..width].copy_from_slice(&encode_pointer(layout, prev));
        record[fog.next_offset..][..width].copy_from_slice(&encode_pointer(layout, next));
        record[fog.unit_type_offset..][..2].copy_from_slice(&unit_type.to_le_bytes());
        record[fog.sprite_ptr_offset..][..width].copy_from_slice(&encode_pointer(layout, sprite_pointer));
    }
    memory.put(FOG_BASE, &array);
}

#[test]
fn fog_sprites_follow_the_active_list_into_the_sprite_pool() {
    each_layout(|layout| {
        let (fog, pools) = (&layout.fog_sprites, &layout.sprite_pools);
        let memory = in_game(layout, 1);
        let at = |index: usize| FOG_BASE + index * fog.record_bytes;
        let sprite_at = |index: usize| 0x6000_0000usize + index * pools.sprite_bytes;
        put_fog(
            layout,
            &memory,
            &[(5, 0, at(2), 106, sprite_at(1)), (2, at(5), at(9), 176, 0x6000_0000 + 8 * pools.sprite_bytes), (9, at(2), 0, 110, sprite_at(3))],
            at(5),
            at(9),
        );
        let frame = engine(&memory, source::FOG_SPRITES).acquire().unwrap();
        assert_eq!(frame.sources, source::FOG_SPRITES);
        let fog_rows = &frame.fog_sprites;
        assert_eq!(fog_rows.rows(), 3);
        assert_eq!((fog_rows.unit_type.to_vec(), fog_rows.sprite.to_vec()), (vec![106, 176, 110], vec![2, 0, 4]));
        assert_eq!(
            (fog_rows.player.to_vec(), fog_rows.x.to_vec(), fog_rows.y.to_vec()),
            (vec![3, u8::UNKNOWN, 4], vec![120, i16::UNKNOWN, i16::UNKNOWN], vec![130, i16::UNKNOWN, i16::UNKNOWN],)
        );

        memory.put_module(fog.head_rva, &encode_pointer(layout, 0));
        memory.put_module(fog.tail_rva, &encode_pointer(layout, 0));
        let frame = engine(&memory, source::FOG_SPRITES).acquire().unwrap();
        assert_eq!((frame.sources, frame.fog_sprites.rows()), (source::FOG_SPRITES, 0));
    });
}

#[test]
fn a_broken_fog_sprite_list_leaves_the_table_unread() {
    each_layout(|layout| {
        let fog = &layout.fog_sprites;
        let at = |index: usize| FOG_BASE + index * fog.record_bytes;
        let outside = FOG_BASE + 1000 * fog.record_bytes;
        let cases: [(&[FogRecord], usize, usize); 4] = [
            (&[(1, 0, outside, 1, 0), (2, 0, 0, 2, 0)], at(1), at(2)),
            (&[(1, 0, at(2), 1, 0), (2, at(1), at(1), 2, 0)], at(1), at(3)),
            (&[(1, 0, at(2), 1, 0), (2, at(1), 0, 2, 0)], at(1), at(1)),
            (&[(1, at(1), 0, 1, 0)], at(1) + 1, at(1)),
        ];
        for (records, head, tail) in cases {
            let memory = in_game(layout, 1);
            put_fog(layout, &memory, records, head, tail);
            let frame = engine(&memory, source::FOG_SPRITES).acquire().unwrap();
            assert_eq!((frame.sources, frame.fog_sprites.rows()), (0, 0));
        }
    });
}

#[test]
fn the_initial_units_are_the_rows_the_in_game_dll_kept_and_none_without_them() {
    each_layout(|layout| {
        let memory = two_players(layout);
        let mut engine = engine(&memory, source::INITIAL_UNITS);
        let frame = engine.acquire().unwrap();
        assert_eq!((frame.initial_units.unit.len(), frame.sources & source::INITIAL_UNITS), (0, 0));
        let kept = crate::tables::InitialUnitRow { unit: 5 | 1 << 16, unit_type: 176, owner: 11, x: 40, y: 50, hit_points: 256, resources: 1500 };
        engine.set_initial_units(Some(crate::InitialUnitsInput(vec![kept].into())));
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.initial_units.row(0), Some(kept));
        assert_ne!(frame.sources & source::INITIAL_UNITS, 0);
    });
}

#[test]
fn a_replay_or_an_observer_shows_which_players_vision_the_screen_has_by_player_id() {
    each_layout(|layout| {
        let memory = two_players(layout);
        memory.put_module(layout.commands.replay_vision, &0b10u32.to_le_bytes());
        memory.put_module(layout.commands.replay_reveal_all, &1u32.to_le_bytes());
        let game = |memory: &Arc<FakeMemory>| engine(memory, source::GAME).acquire().unwrap().game.row(0).unwrap();
        let live = game(&memory);
        assert_eq!((live.viewed_players, live.reveal_all), (u16::UNKNOWN, u8::UNKNOWN));
        memory.put_module(layout.scenario.is_replay, &1u32.to_le_bytes());
        let replay = game(&memory);
        assert_eq!((replay.viewed_players, replay.reveal_all), (1 << 3, 1));
        memory.put_module(layout.scenario.is_replay, &0u32.to_le_bytes());
        let mut cluster = [0xffu8; 0x14];
        cluster[0x10] = 0x81;
        memory.put_module(layout.scalars.current_player_id_cluster_offset, &cluster);
        let observer = game(&memory);
        assert_eq!((observer.viewed_players, observer.reveal_all), (1 << 3, 1));
    });
}

fn put_turn_timing(memory: &FakeMemory, layout: &Layout, builtin: u32, raw: u32, rate: u32) {
    let scalars = &layout.scalars;
    memory.put_module(scalars.session_builtin_turn_latency_offset, &builtin.to_le_bytes());
    memory.put_module(scalars.session_latency_raw_offset, &raw.to_le_bytes());
    memory.put_module(scalars.session_sync_active_offset, &1u32.to_le_bytes());
    memory.put_module(scalars.turn_rate_offset, &rate.to_le_bytes());
    put_speed(memory, layout, 2);
    let turn_frames: Vec<u8> = [1000u32; 7].iter().flat_map(|value| value.to_le_bytes()).collect();
    memory.put_module(scalars.turn_frames_milli_offset, &turn_frames);
}

#[test]
fn the_net_table_holds_the_games_own_row_and_leaves_the_relay_columns_unknown_without_the_dll() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        put_turn_timing(&memory, layout, 2, 1, 24);
        let frame = engine(&memory, source::NET | source::GAME).acquire().unwrap();
        assert_eq!(frame.net.rows(), 1);
        let own = frame.net.row(0).unwrap();
        assert_eq!(
            own,
            crate::tables::NetRow {
                local: 1,
                turn_rate: 24,
                latency: 1,
                depth: 3,
                depth_source: crate::depth_source::GAME,
                ..crate::tables::NetRow::UNKNOWN
            }
        );
        assert_eq!(frame.game.row(0).unwrap().turn_frames_milli, 1000);
    });
}

#[test]
fn a_depth_the_dll_reports_is_the_depth_of_the_table() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        put_turn_timing(&memory, layout, 2, 1, 24);
        let mut engine = engine(&memory, source::NET | source::GAME);
        let unknown = crate::NetPeer { late_us: u32::UNKNOWN, rtt_us: u32::UNKNOWN, state: u8::UNKNOWN };
        let mut input = crate::NetInput {
            own: crate::tables::NetRow {
                slot: 1,
                link: crate::net_link::CONNECTED,
                rtt_us: 200_000,
                depth: 1,
                depth_source: crate::depth_source::PROGRAM,
                ..crate::tables::NetRow::UNKNOWN
            },
            peers: [unknown; 12],
            named: 0b11,
        };
        input.peers[0] = crate::NetPeer { late_us: 0, rtt_us: 180_000, state: 1 };
        input.peers[1] = crate::NetPeer { late_us: 4_000, rtt_us: 200_000, state: 1 };
        engine.set_net(Some(input));
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.net.rows(), 2);
        let (own, peer) = (frame.net.row(0).unwrap(), frame.net.row(1).unwrap());
        assert_eq!((own.slot, own.local, own.link, own.depth, own.depth_source), (1, 1, 1, 1, 2));
        assert_eq!((own.rtt_us, own.late_us, own.state, own.turn_rate, own.latency), (200_000, 4_000, 1, 24, 1));
        assert_eq!((peer.slot, peer.local, peer.rtt_us, peer.late_us, peer.state), (0, 0, 180_000, 0, 1));
        assert_eq!((peer.link, peer.depth, peer.stalls, peer.slack_us), (u8::UNKNOWN, u32::UNKNOWN, u32::UNKNOWN, i32::UNKNOWN));

        input.own.depth = u32::UNKNOWN;
        input.own.depth_source = u8::UNKNOWN;
        input.named = 0;
        engine.set_net(Some(input));
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.net.rows(), 1);
        assert_eq!(frame.net.row(0).unwrap().depth, 3);
    });
}
