#[derive(Clone, Copy, Debug)]
pub struct BwgameLayout {
    pub frame_count_offset: usize,
    pub minerals_offset: usize,
    pub gas_offset: usize,
    pub cumulative_gas_offset: usize,
    pub cumulative_minerals_offset: usize,
    pub elapsed_time_offset: usize,
    pub supply_table_offset: usize,
    pub map_file_name_offset: usize,
    pub map_title_offset: usize,
    pub map_width_offset: usize,
    pub player_unit_colors_offset: usize,
    pub player_color_index_offset: usize,
    pub player_units_lost_offset: usize,
    pub player_units_killed_offset: usize,
    pub player_units_total_offset: usize,
    pub player_units_completed_offset: usize,
    pub player_units_produced_offset: usize,
    pub player_buildings_total_offset: usize,
    pub player_buildings_completed_offset: usize,
    pub player_buildings_constructed_offset: usize,
    pub player_factories_total_offset: usize,
    pub player_factories_completed_offset: usize,
    pub player_buildings_lost_offset: usize,
    pub player_buildings_razed_offset: usize,
    pub player_factories_lost_offset: usize,
    pub player_factories_razed_offset: usize,
    pub player_score_unit_offset: usize,
    pub player_score_kill_offset: usize,
    pub player_score_building_offset: usize,
    pub player_score_razing_offset: usize,
    pub player_score_custom_offset: usize,
    pub player_unit_availability_offset: usize,
    pub force_names_offset: usize,
    /// One flag byte per force 1..4; bit 0 gives its players random start locations.
    pub force_flags_offset: usize,
    pub player_alliances_offset: usize,
    pub player_vision_offset: usize,
    /// u8 per player slot 0..7.
    pub pauses_left_offset: usize,
    /// u16.
    pub tileset_offset: usize,
    /// u16: the campaign mission's game number, 0 outside a campaign.
    pub campaign_mission_offset: usize,
    /// u32: the map string number of the mission objectives, 0 for none.
    pub objectives_string_offset: usize,
    /// `BWGAME_LEADERBOARD_BYTES` from here: `LEADERBOARD_*` fields.
    pub leaderboard_offset: usize,
    /// u8: 1 after a Pause Timer action, 0 after Unpause Timer.
    pub countdown_paused_offset: usize,
    /// `BWGAME_SWITCH_COUNT` bits, switch `i` in bit `i & 7` of byte `i >> 3`.
    pub switches_offset: usize,
    /// `BWGAME_LOCATION_COUNT` records of `BWGAME_LOCATION_BYTES`.
    pub locations_offset: usize,
    /// u8: 1 while the match starts from a single-player custom lobby.
    pub single_player_custom_offset: usize,
    /// One race byte per single-player lobby slot, slot 0 the local player; 7 where no computer was picked.
    pub lobby_race_picks_offset: usize,
    /// The player table's eight rows as the match start had them before it drew Random races and shuffled the players:
    /// their player types, and their races once drawn.
    pub start_row_types_offset: usize,
    pub start_row_races_offset: usize,
    /// One color byte per lobby row, `BWGAME_RANDOM_LOBBY_COLOR` for Random; a network match draws each Random one
    /// after the races and before it shuffles the players, and writes the players' rows over with their colors.
    pub lobby_colors_offset: usize,
    /// u8: 1 when the match plays Brood War, 0 for the original game.
    pub expansion_offset: usize,
    pub countdown_seconds_offset: usize,
    pub player_victory_status_offset: usize,
    pub start_positions_offset: usize,
    pub tech_available_sc_offset: usize,
    pub tech_researched_sc_offset: usize,
    pub max_upgrade_sc_offset: usize,
    pub current_upgrade_sc_offset: usize,
    pub tech_available_bw_offset: usize,
    pub tech_researched_bw_offset: usize,
    /// One bit per tech id, `tech_bitset_stride` bytes per player.
    pub tech_researching_bitset_offset: usize,
    pub tech_bitset_stride: usize,
    pub max_upgrade_bw_offset: usize,
    pub current_upgrade_bw_offset: usize,
    /// One bit per upgrade id, `upgrade_in_progress_stride` bytes per player, covering upgrade ids 0..=60.
    pub upgrade_in_progress_offset: usize,
    pub upgrade_in_progress_stride: usize,
    /// `BWGame::unitCounts` is four adjacent [unit type][player] i32 tables.
    pub unit_count_all_offset: usize,
    pub unit_count_completed_offset: usize,
    pub unit_count_killed_offset: usize,
    pub unit_count_dead_offset: usize,
    /// `u32[BWGAME_PLAYER_COUNT][GROUP_COUNT][SELECTION_SLOTS]` game unit ids, 0 an empty place.
    pub groups_offset: usize,
}

const fn latest_end(ends: &[usize]) -> usize {
    let mut latest = 0;
    let mut at = 0;
    while at < ends.len() {
        if ends[at] > latest {
            latest = ends[at];
        }
        at += 1;
    }
    latest
}

const fn per_player(offset: usize, bytes: usize) -> usize {
    offset + BWGAME_PLAYER_COUNT * bytes
}

/// A table of the game's 12 player slots.
const fn per_slot(offset: usize, bytes: usize) -> usize {
    offset + BWGAME_PLAYER_SLOTS * bytes
}

const fn unit_counts(offset: usize) -> usize {
    offset + BWGAME_UNIT_COUNT_TYPE_COUNT * BWGAME_PLAYER_SLOTS * 4
}

const fn resources(offset: usize) -> usize {
    offset + BWGAME_PLAYER_SLOTS * 4
}

impl BwgameLayout {
    pub const BUILD_13515: Self = Self {
        frame_count_offset: 0x14c,
        minerals_offset: 0x00,
        gas_offset: 0x30,
        cumulative_gas_offset: 0x60,
        cumulative_minerals_offset: 0x90,
        elapsed_time_offset: 0xe608,
        supply_table_offset: 0x3054,
        map_file_name_offset: 0x0c4c,
        map_title_offset: 0x0d50,
        map_width_offset: 0xe4,
        player_unit_colors_offset: 0x2c86,
        player_color_index_offset: 0x2ce6,
        player_units_lost_offset: 0x2d84,
        player_units_killed_offset: 0x2db4,
        player_units_total_offset: 0x2cf4,
        player_units_completed_offset: 0x2d24,
        player_units_produced_offset: 0x2d54,
        player_buildings_total_offset: 0x2e44,
        player_buildings_completed_offset: 0x2e74,
        player_buildings_constructed_offset: 0x2ea4,
        player_factories_total_offset: 0x2f94,
        player_factories_completed_offset: 0x2fc4,
        player_buildings_lost_offset: 0x2ed4,
        player_buildings_razed_offset: 0x2f04,
        player_factories_lost_offset: 0x2ff4,
        player_factories_razed_offset: 0x3024,
        player_score_unit_offset: 0x2de4,
        player_score_kill_offset: 0x2e14,
        player_score_building_offset: 0x2f34,
        player_score_razing_offset: 0x2f64,
        player_score_custom_offset: 0x3204,
        player_unit_availability_offset: 0x018c,
        force_names_offset: 0xe4cc,
        force_flags_offset: 0xe4c8,
        player_alliances_offset: 0xe544,
        player_vision_offset: 0x0fc,
        pauses_left_offset: 0xe628,
        tileset_offset: 0xec,
        campaign_mission_offset: 0x154,
        objectives_string_offset: 0xe5d4,
        leaderboard_offset: 0xe618,
        countdown_paused_offset: 0xff5c,
        switches_offset: 0xeb50,
        locations_offset: 0xeb70,
        single_player_custom_offset: 0xf3,
        lobby_race_picks_offset: 0x176,
        start_row_types_offset: 0xc4,
        start_row_races_offset: 0xd0,
        lobby_colors_offset: 0x1038a,
        expansion_offset: 0x10350,
        countdown_seconds_offset: 0xe604,
        player_victory_status_offset: 0xe610,
        start_positions_offset: 0xe630,
        tech_available_sc_offset: 0xdd34,
        tech_researched_sc_offset: 0xde54,
        max_upgrade_sc_offset: 0xdf98,
        current_upgrade_sc_offset: 0xe1c0,
        tech_available_bw_offset: 0xff60,
        tech_researched_bw_offset: 0x10050,
        tech_researching_bitset_offset: 0x10140,
        tech_bitset_stride: 6,
        max_upgrade_bw_offset: 0x10188,
        current_upgrade_bw_offset: 0x1023c,
        upgrade_in_progress_offset: 0x102f0,
        upgrade_in_progress_stride: 8,
        unit_count_all_offset: 0x3234,
        unit_count_completed_offset: 0x5cf4,
        unit_count_killed_offset: 0x87b4,
        unit_count_dead_offset: 0xb274,
        groups_offset: 0xd70,
    };

    pub const fn read_bytes(&self) -> usize {
        latest_end(&[
            self.metadata_read_bytes(),
            self.supply_table_offset + SUPPLY_TABLE_BYTES,
            self.map_file_name_offset + BWGAME_MAP_FILE_NAME_BYTES,
            self.map_title_offset + BWGAME_MAP_TITLE_BYTES,
            self.map_width_offset + BWGAME_MAP_DIMENSIONS_BYTES,
            self.player_unit_colors_offset + BWGAME_PLAYER_SLOTS * BWGAME_PLAYER_UNIT_COLOR_BYTES,
            self.player_color_index_offset + BWGAME_PLAYER_SLOTS,
            per_slot(self.player_units_lost_offset, 4),
            per_slot(self.player_units_killed_offset, 4),
            per_slot(self.player_units_total_offset, 4),
            per_slot(self.player_units_completed_offset, 4),
            per_slot(self.player_units_produced_offset, 4),
            per_slot(self.player_buildings_total_offset, 4),
            per_slot(self.player_buildings_completed_offset, 4),
            per_slot(self.player_buildings_constructed_offset, 4),
            per_slot(self.player_factories_total_offset, 4),
            per_slot(self.player_factories_completed_offset, 4),
            per_player(self.pauses_left_offset, 1),
            self.tileset_offset + 2,
            self.campaign_mission_offset + 2,
            self.objectives_string_offset + 4,
            self.leaderboard_offset + BWGAME_LEADERBOARD_BYTES,
            self.countdown_paused_offset + 1,
            self.switches_offset + BWGAME_SWITCH_BYTES,
            self.locations_offset + BWGAME_LOCATION_COUNT * BWGAME_LOCATION_BYTES,
            per_slot(self.player_buildings_lost_offset, 4),
            per_slot(self.player_buildings_razed_offset, 4),
            per_slot(self.player_factories_lost_offset, 4),
            per_slot(self.player_factories_razed_offset, 4),
            per_slot(self.player_score_unit_offset, 4),
            per_slot(self.player_score_kill_offset, 4),
            per_slot(self.player_score_building_offset, 4),
            per_slot(self.player_score_razing_offset, 4),
            per_slot(self.player_score_custom_offset, 4),
            per_slot(self.player_unit_availability_offset, BWGAME_UNIT_COUNT_TYPE_COUNT),
            self.force_names_offset + BWGAME_FORCE_COUNT * BWGAME_FORCE_NAME_BYTES,
            self.force_flags_offset + BWGAME_FORCE_COUNT,
            self.single_player_custom_offset + 1,
            self.lobby_race_picks_offset + BWGAME_LOBBY_RACE_PICKS_BYTES,
            self.start_row_types_offset + BWGAME_PLAYER_COUNT,
            self.start_row_races_offset + BWGAME_PLAYER_COUNT,
            self.lobby_colors_offset + BWGAME_PLAYER_COUNT,
            unit_counts(self.unit_count_all_offset),
            unit_counts(self.unit_count_completed_offset),
            unit_counts(self.unit_count_killed_offset),
            unit_counts(self.unit_count_dead_offset),
            per_slot(self.tech_available_sc_offset, BWGAME_SC_TECH_COUNT),
            per_slot(self.tech_researched_sc_offset, BWGAME_SC_TECH_COUNT),
            per_slot(self.max_upgrade_sc_offset, BWGAME_SC_UPGRADE_COUNT),
            per_slot(self.current_upgrade_sc_offset, BWGAME_SC_UPGRADE_COUNT),
            per_slot(self.tech_available_bw_offset, BWGAME_BW_TECH_COUNT),
            per_slot(self.tech_researched_bw_offset, BWGAME_BW_TECH_COUNT),
            per_slot(self.max_upgrade_bw_offset, BWGAME_BW_UPGRADE_COUNT),
            per_slot(self.current_upgrade_bw_offset, BWGAME_BW_UPGRADE_COUNT),
            per_slot(self.tech_researching_bitset_offset, self.tech_bitset_stride),
            per_slot(self.upgrade_in_progress_offset, self.upgrade_in_progress_stride),
        ])
    }

    /// Bytes from the start of the object that cover the resource tables and the control state.
    pub const fn metadata_read_bytes(&self) -> usize {
        latest_end(&[
            self.frame_count_offset + 4,
            resources(self.minerals_offset),
            resources(self.gas_offset),
            resources(self.cumulative_gas_offset),
            resources(self.cumulative_minerals_offset),
            self.countdown_seconds_offset + 4,
            self.elapsed_time_offset + 4,
            self.player_victory_status_offset + BWGAME_PLAYER_SLOTS,
            self.player_vision_offset + BWGAME_PLAYER_COUNT * 4,
            self.player_alliances_offset + BWGAME_PLAYER_COUNT * BWGAME_PLAYER_SLOTS,
            self.start_positions_offset + BWGAME_PLAYER_COUNT * 4,
        ])
    }
}

pub const BWGAME_MAP_FILE_NAME_BYTES: usize = 260;
pub const BWGAME_MAP_TITLE_BYTES: usize = 32;
pub const BWGAME_MAP_DIMENSIONS_BYTES: usize = 4;
pub const BWGAME_FORCE_NAME_BYTES: usize = 30;
pub const BWGAME_FORCE_COUNT: usize = 4;
pub const BWGAME_SWITCH_COUNT: usize = 256;
pub const BWGAME_SWITCH_BYTES: usize = BWGAME_SWITCH_COUNT / 8;
pub const BWGAME_LOCATION_COUNT: usize = 255;
pub const BWGAME_LOCATION_BYTES: usize = 20;
/// Leaderboard block: u32 computers shown, u16 action, u16 subject, u32 goal, u32 label string.
pub const BWGAME_LEADERBOARD_BYTES: usize = 16;
pub const LEADERBOARD_COMPUTERS: usize = 0;
pub const LEADERBOARD_ACTION: usize = 4;
pub const LEADERBOARD_SUBJECT: usize = 6;
pub const LEADERBOARD_GOAL: usize = 8;
pub const LEADERBOARD_LABEL: usize = 12;
pub const BWGAME_LOBBY_RACE_PICKS_BYTES: usize = 8;
pub const BWGAME_RANDOM_LOBBY_COLOR: u8 = 0x16;
pub const BWGAME_CHAT_TEXT_BYTES: usize = 0x100;
pub const SELECTION_SLOTS: usize = 12;
/// Groups of a player: the ten the number keys hold, then the eight the game keeps of earlier selections.
pub const GROUP_COUNT: usize = 18;
pub const GROUP_TABLE_BYTES: usize = BWGAME_PLAYER_COUNT * GROUP_COUNT * SELECTION_SLOTS * 4;

/// The game's unit id is `(slot + 1) | uniqueness << shift`, the shift wider when the unit pool holds more than 1700.
pub const fn game_unit_id_shift(pool_capacity: usize) -> u32 {
    if pool_capacity > 1700 {
        13
    } else {
        11
    }
}

pub const BWGAME_SC_UPGRADE_COUNT: usize = 46;
pub const BWGAME_BW_UPGRADE_COUNT: usize = 15;
pub const BWGAME_TOTAL_UPGRADE_COUNT: usize = BWGAME_SC_UPGRADE_COUNT + BWGAME_BW_UPGRADE_COUNT;
pub const BWGAME_SC_TECH_COUNT: usize = 24;
pub const BWGAME_BW_TECH_COUNT: usize = 20;
pub const BWGAME_TOTAL_TECH_COUNT: usize = BWGAME_SC_TECH_COUNT + BWGAME_BW_TECH_COUNT;

pub const BWGAME_UNIT_COUNT_TYPE_COUNT: usize = 228;

pub const BWGAME_PLAYER_COUNT: usize = 8;
/// Player ids 0..12: the eight playable ones, then the extra ones up to the neutral player.
pub const BWGAME_PLAYER_SLOTS: usize = 12;
pub const BWGAME_PLAYER_UNIT_COLOR_BYTES: usize = 8;
pub const BWGAME_NEUTRAL_PLAYER: usize = BWGAME_PLAYER_SLOTS - 1;

/// A player's alliance entry toward another player holds a mode in its low two bits, which the alliance packet carries: 0 none, 1 allied, 2 allied in victory, 3 as the packet takes it.
pub const ALLIANCE_NONE: u8 = 0;
pub const ALLIANCE_ALLIED_VICTORY: u8 = 2;
pub const ALLIANCE_MODE_BITS: u32 = 2;
pub const ALLIANCE_MODE_MASK: u8 = (1 << ALLIANCE_MODE_BITS) - 1;

/// Set in a network player's flags while its turn arrives in time; the game clears it when the turn is late.
pub const NET_PLAYER_TURN_ARRIVED: u32 = 0x20000;

/// Per-race supply tables: available, used and maximum, twelve i32 each.
pub const SUPPLY_ENTRY_STRIDE: usize = 4;
pub const SUPPLY_ARRAY_BYTES: usize = 12 * SUPPLY_ENTRY_STRIDE;
pub const SUPPLY_TABLE_BYTES: usize = 0x1b0;
pub const ZERG_SUPPLY_AVAILABLE_TABLE: usize = 0x000;
pub const ZERG_SUPPLY_USED_TABLE: usize = ZERG_SUPPLY_AVAILABLE_TABLE + SUPPLY_ARRAY_BYTES;
pub const ZERG_SUPPLY_MAX_TABLE: usize = ZERG_SUPPLY_USED_TABLE + SUPPLY_ARRAY_BYTES;
pub const TERRAN_SUPPLY_AVAILABLE_TABLE: usize = ZERG_SUPPLY_MAX_TABLE + SUPPLY_ARRAY_BYTES;
pub const TERRAN_SUPPLY_USED_TABLE: usize = TERRAN_SUPPLY_AVAILABLE_TABLE + SUPPLY_ARRAY_BYTES;
pub const TERRAN_SUPPLY_MAX_TABLE: usize = TERRAN_SUPPLY_USED_TABLE + SUPPLY_ARRAY_BYTES;
pub const PROTOSS_SUPPLY_AVAILABLE_TABLE: usize = TERRAN_SUPPLY_MAX_TABLE + SUPPLY_ARRAY_BYTES;
pub const PROTOSS_SUPPLY_USED_TABLE: usize = PROTOSS_SUPPLY_AVAILABLE_TABLE + SUPPLY_ARRAY_BYTES;
pub const PROTOSS_SUPPLY_MAX_TABLE: usize = PROTOSS_SUPPLY_USED_TABLE + SUPPLY_ARRAY_BYTES;

/// The game's player table: eight rows, each starting with the actual player id.
pub const PLAYER_IDENTITY_ENTRY_STRIDE: usize = 0x24;
pub const PLAYER_IDENTITY_TABLE_BYTES: usize = PLAYER_IDENTITY_ENTRY_STRIDE * BWGAME_PLAYER_COUNT;
pub const PLAYER_IDENTITY_ID_OFFSET: usize = 0;
pub const PLAYER_IDENTITY_STORM_OFFSET: usize = 4;
pub const PLAYER_IDENTITY_TYPE_OFFSET: usize = 8;
pub const PLAYER_IDENTITY_RACE_OFFSET: usize = 9;
pub const PLAYER_IDENTITY_TEAM_OFFSET: usize = 10;
pub const PLAYER_IDENTITY_NAME_OFFSET: usize = 0x0b;
pub const PLAYER_IDENTITY_NAME_BYTES: usize = 25;

/// The lobby's live player table has the rows of the player table, then one row per observer slot from row
/// `BWGAME_PLAYER_SLOTS`; the game numbers the observer slots from `LOBBY_OBSERVER_FIRST_ID`.
pub const LOBBY_OBSERVER_SLOTS: usize = 4;
pub const LOBBY_OBSERVER_FIRST_ROW: usize = BWGAME_PLAYER_SLOTS;
pub const LOBBY_OBSERVER_FIRST_ID: u8 = 0x80;
pub const LOBBY_TABLE_BYTES: usize = PLAYER_IDENTITY_ENTRY_STRIDE * (LOBBY_OBSERVER_FIRST_ROW + LOBBY_OBSERVER_SLOTS);
/// After the rows, the full UTF-8 name of each row, NUL-terminated; the match's start takes the players' names from
/// them, not from the rows' short names.
pub const LOBBY_NAMES_OFFSET: usize = LOBBY_TABLE_BYTES;
pub const LOBBY_NAME_BYTES: usize = 0x60;

/// Four i32 that all name the local player; in the menus only the last is set.
pub const CURRENT_PLAYER_ID_CLUSTER_BYTES: usize = 0x14;
pub const CURRENT_PLAYER_ID_CLUSTER_VALUE_OFFSETS: [usize; 4] = [0x00, 0x04, 0x0c, 0x10];

/// Seven per-speed frame delays, u32 each.
pub const GAME_SPEED_PRIMARY_DELAYS_BYTES: usize = 7 * 4;

/// Values of a player's victory status byte; 1, 2, 4 and 6 are the defeats.
pub mod victory_status {
    pub const WON: u8 = 3;

    pub const fn is_defeat(status: u8) -> bool {
        matches!(status, 1 | 2 | 4 | 6)
    }
}

/// The codes the game's quit takes: a single player match ends with `MISSION`, a network match with `NETWORK_WON` once
/// the player has won and with `NETWORK` otherwise.
pub mod quit_code {
    pub const MISSION: u32 = 4;
    pub const NETWORK_WON: u32 = 7;
    pub const NETWORK: u32 = 8;
}

/// The game's string: data, length, capacity, then a 16-byte inline buffer; the top capacity bit marks a caller-owned buffer. Its fields are as wide as the pointer of the process that holds it, so it describes only a string inside the game process the code runs in.
pub const GAME_STRING_CALLER_OWNED: usize = 1 << (usize::BITS - 1);
pub const GAME_STRING_INLINE_CAPACITY: usize = 15;

#[repr(C)]
pub struct GameString {
    pub data: *const u8,
    pub length: usize,
    pub capacity: usize,
    pub inline_buffer: [u8; GAME_STRING_INLINE_CAPACITY + 1],
}
