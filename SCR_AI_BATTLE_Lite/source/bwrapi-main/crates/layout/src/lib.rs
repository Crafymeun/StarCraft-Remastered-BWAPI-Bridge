//! The supported StarCraft: Remastered builds, x64 and x86: how each is recognized, its module RVAs and the offsets of
//! the game's records. No other crate holds these values.

pub mod bwgame;
pub mod cheat;
pub mod dat;
pub mod dialogs;
pub mod event;
pub mod function;
pub mod game_mode;
pub mod game_type;
pub mod map;
pub mod orders;
pub mod packet;
pub mod path;
pub mod process;
pub mod race;
pub mod save;
pub mod setup;
pub mod slot_type;
pub mod tech;
pub mod trigger;
pub mod unit_class;
pub mod unit_status;
pub mod unit_type;

pub use bwgame::{BwgameLayout, GameString};
pub use function::{entry, function, handler, Cdecl, Entry, Function, Handler, Stdcall, Thiscall};
pub use packet::command_length;

/// The game's own frame delays (ms) per game speed, slowest first, and its second set's multiple of them.
pub mod game_speed {
    pub const DELAYS_MS: [u32; 7] = [167, 111, 83, 67, 56, 48, 42];
    pub const ALT_MULTIPLIER: u32 = 3;
}

/// The chat channels a chat line goes to, as `CommandLayout::send_text` names them.
pub mod chat_channel {
    pub const ALL: &[u8] = b"InGameAll";
    pub const ALLIES: &[u8] = b"InGameAllies";
}

/// `CommandLayout::print_text`'s player that shows a line from no one.
pub const PRINT_FROM_NO_ONE: u32 = 16;

/// `BNET`, and `BNAU` for its matchmaking, which the game treats as Battle.net alike.
pub fn is_battle_net(provider: u32) -> bool {
    provider == u32::from_be_bytes(*b"BNET") || provider == u32::from_be_bytes(*b"BNAU")
}

#[inline]
pub fn read_pointer(bytes: &[u8], offset: usize, pointer_bytes: usize) -> Option<usize> {
    let raw = bytes.get(offset..offset.checked_add(pointer_bytes)?)?;
    match pointer_bytes {
        4 => u32::from_le_bytes(raw.try_into().ok()?).try_into().ok(),
        8 => usize::try_from(u64::from_le_bytes(raw.try_into().ok()?)).ok(),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CunitLayout {
    pub record_stride: usize,
    pub record_count: usize,
    pub array_pointer_rva: usize,
    pub capacity_pointer_rva: usize,
    /// Module RVA of the pointer to the path array of `path::PATH_COUNT` records.
    pub path_array_pointer_rva: usize,
    pub native_unit_list_header_module_offset: usize,
    pub native_unit_list_header_bytes: usize,
    pub unit_lists: NativeUnitListsLayout,
    pub selection_ptr_adjustment: usize,
    pub hit_points_offset: usize,
    pub sprite_ptr_offset: usize,
    pub move_target_position_x_offset: usize,
    pub move_target_position_y_offset: usize,
    pub move_target_unit_ptr_offset: usize,
    pub next_movement_waypoint_x_offset: usize,
    pub next_movement_waypoint_y_offset: usize,
    pub next_target_waypoint_x_offset: usize,
    pub next_target_waypoint_y_offset: usize,
    pub movement_flags_offset: usize,
    pub current_direction_1_offset: usize,
    pub turn_radius_offset: usize,
    pub velocity_direction_offset: usize,
    pub flingy_id_offset: usize,
    pub flingy_movement_type_offset: usize,
    pub position_x_offset: usize,
    pub position_y_offset: usize,
    pub halt_position_x_offset: usize,
    pub halt_position_y_offset: usize,
    pub flingy_top_speed_offset: usize,
    pub velocity_x_offset: usize,
    pub velocity_y_offset: usize,
    pub flingy_acceleration_offset: usize,
    pub owner_offset: usize,
    pub order_offset: usize,
    pub order_timer_offset: usize,
    pub ground_weapon_cooldown_offset: usize,
    pub air_weapon_cooldown_offset: usize,
    pub spell_cooldown_offset: usize,
    pub order_target_position_x_offset: usize,
    pub order_target_position_y_offset: usize,
    pub order_target_unit_ptr_offset: usize,
    pub shields_offset: usize,
    pub type_offset: usize,
    pub sub_unit_ptr_offset: usize,
    pub order_queue_head_offset: usize,
    pub order_queue_tail_offset: usize,
    pub connected_unit_ptr_offset: usize,
    pub order_queue_count_offset: usize,
    pub order_queue_timer_offset: usize,
    pub last_event_timer_offset: usize,
    pub last_event_color_offset: usize,
    pub kill_count_offset: usize,
    pub last_attacking_player_id_offset: usize,
    pub ai_action_flags_offset: usize,
    pub user_action_flags_offset: usize,
    pub button_set_id_offset: usize,
    pub movement_state_offset: usize,
    pub build_queue_type_offset: usize,
    pub energy_raw_offset: usize,
    pub build_queue_slot_offset: usize,
    pub uniqueness_identifier_offset: usize,
    pub secondary_order_offset: usize,
    pub build_unit_remaining_time_offset: usize,
    pub production_remaining_time_offset: usize,
    pub research_tech_type_offset: usize,
    pub upgrade_type_offset: usize,
    pub larva_timer_offset: usize,
    pub gas_resource_ptr_offset: usize,
    pub hangar_in_count_offset: usize,
    pub hangar_out_count_offset: usize,
    pub hangar_launched_offset: usize,
    pub resource_gather_queue_count_offset: usize,
    pub worker_resource_carry_count_offset: usize,
    pub resource_amount_offset: usize,
    pub silo_nuke_ready_offset: usize,
    pub status_flags_offset: usize,
    pub worker_resource_type_offset: usize,
    pub detection_player_flags_offset: usize,
    pub build_unit_ptr_offset: usize,
    pub rally_position_x_offset: usize,
    pub rally_position_y_offset: usize,
    pub rally_unit_ptr_offset: usize,
    pub remove_timer_offset: usize,
    pub path_ptr_offset: usize,
    pub defense_matrix_damage_offset: usize,
    pub defense_matrix_timer_offset: usize,
    pub stim_timer_offset: usize,
    pub ensnare_timer_offset: usize,
    pub lockdown_timer_offset: usize,
    pub irradiate_timer_offset: usize,
    pub stasis_timer_offset: usize,
    pub plague_timer_offset: usize,
    pub storm_timer_offset: usize,
    pub parasite_flags_offset: usize,
    pub is_blind_offset: usize,
    pub maelstrom_timer_offset: usize,
    pub acid_spore_count_offset: usize,
    // Fields that share record bytes with others; the reader takes them for the unit types that own them.
    pub worker_power_up_ptr_offset: usize,
    pub vulture_spider_mine_count_offset: usize,
    pub resource_next_gatherer_ptr_offset: usize,
    pub resource_group_offset: usize,
    pub building_addon_ptr_offset: usize,
    pub hangar_in_head_ptr_offset: usize,
    pub is_being_healed_offset: usize,
}

/// Where the lists of the header stand in `NativeUnitListsLayout`'s offset arrays, and the order a pool walk takes them.
pub mod header_list {
    pub const ACTIVE: usize = 0;
    pub const HIDDEN: usize = 1;
    pub const DYING: usize = 2;
    pub const REVEALER: usize = 3;
    pub const COUNT: usize = 4;
}

/// Nodes are native Units (CUnit record + `selection_ptr_adjustment`); the first four lists share one header block.
#[derive(Clone, Copy, Debug)]
pub struct NativeUnitListsLayout {
    /// Indexed by [`header_list`].
    pub header_list_first_offsets: [usize; header_list::COUNT],
    pub header_list_last_offsets: [usize; header_list::COUNT],
    pub header_list_prev_link_offset: usize,
    pub header_list_next_link_offset: usize,
    pub invisible_list_first_module_rva: usize,
    pub invisible_list_prev_link_offset: usize,
    pub invisible_list_next_link_offset: usize,
    pub pylon_list_first_module_rva: usize,
    pub pylon_list_prev_link_offset: usize,
    pub pylon_list_next_link_offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct CorderLayout {
    pub read_bytes: usize,
    pub prev_offset: usize,
    pub next_offset: usize,
    pub order_offset: usize,
    pub unit_type_offset: usize,
    pub target_x_offset: usize,
    pub target_y_offset: usize,
    pub target_unit_ptr_offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct CspriteLayout {
    pub prev_offset: usize,
    pub next_offset: usize,
    pub sprite_id_offset: usize,
    pub player_offset: usize,
    pub visibility_flags_offset: usize,
    pub elevation_offset: usize,
    pub flags_offset: usize,
    /// u16: the record's place in the sprite pool.
    pub index_offset: usize,
    pub main_image_ptr_offset: usize,
    pub first_image_ptr_offset: usize,
    pub last_image_ptr_offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct CimageLayout {
    pub prev_offset: usize,
    pub next_offset: usize,
    pub image_id_offset: usize,
    pub draw_function_offset: usize,
    pub direction_offset: usize,
    pub flags_offset: usize,
    pub offset_x_offset: usize,
    pub offset_y_offset: usize,
    /// The script's place, return place, animation and wait, which run on to `wait_offset`.
    pub script_position_offset: usize,
    pub animation_offset: usize,
    pub wait_offset: usize,
    pub frame_set_offset: usize,
    pub frame_offset: usize,
    pub map_x_offset: usize,
    pub map_y_offset: usize,
    pub parent_sprite_ptr_offset: usize,
}

/// The game's records of the buildings and resources the player saw and that left sight, drawn under the fog: an array of
/// `FOG_SPRITE_CAPACITY` records in a doubly linked active list.
#[derive(Clone, Copy, Debug)]
pub struct FogSpritesLayout {
    /// Module RVA of the pointer to the record array.
    pub array_pointer_rva: usize,
    /// Module RVA of the u32 record capacity.
    pub capacity_rva: usize,
    /// Module RVA of the pointer to the first active record.
    pub head_rva: usize,
    /// Module RVA of the pointer to the last active record.
    pub tail_rva: usize,
    /// Module RVAs of the pointers to the first and last free record.
    pub free_head_rva: usize,
    pub free_tail_rva: usize,
    pub record_bytes: usize,
    pub prev_offset: usize,
    pub next_offset: usize,
    /// u16 unit type.
    pub unit_type_offset: usize,
    /// Pointer to the record's sprite in the sprite pool.
    pub sprite_ptr_offset: usize,
}

pub const FOG_SPRITE_CAPACITY: usize = 1000;

/// `row_heads`: 256 pointers, one per 32-pixel map row, to the row's first sprite; sprites chain through `CspriteLayout::next_offset`.
/// `row_tails`: as many pointers to each row's last sprite. `free_sprites`, `free_images`: the pointer to the first free
/// record of the pool, followed by the pointer to the last. Every list is doubly linked, the previous record first.
#[derive(Clone, Copy, Debug)]
pub struct SpritePoolsLayout {
    pub sprites: usize,
    pub sprite_capacity: usize,
    pub sprite_bytes: usize,
    pub images: usize,
    pub image_capacity: usize,
    pub image_bytes: usize,
    pub row_heads: usize,
    pub row_tails: usize,
    pub rows: usize,
    pub free_sprites: usize,
    pub free_images: usize,
}

/// Each field: module RVA of load descriptors {destination pointer, u32 element width, u32 count}, ended by an all-zero one.
#[derive(Clone, Copy, Debug)]
pub struct DatLayout {
    pub units: usize,
    pub weapons: usize,
    pub upgrades: usize,
    pub tech: usize,
    pub flingy: usize,
    pub sprites: usize,
    pub images: usize,
    pub orders: usize,
    pub descriptor_bytes: usize,
}

/// `name_offset` is a game string (data pointer, length, capacity, 16 inline bytes); `play(id, volume, unit, x, y)`.
#[derive(Clone, Copy, Debug)]
pub struct SoundLayout {
    pub table: usize,
    pub count: usize,
    pub entry_bytes: usize,
    pub name_offset: usize,
    pub play: Function<Cdecl, (u32, f32, usize, *mut i32, *mut i32), u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct ScalarsLayout {
    pub session_is_in_game_offset: usize,
    pub session_paused_offset: usize,
    pub session_network_in_match_offset: usize,
    pub session_latency_raw_offset: usize,
    pub session_builtin_turn_latency_offset: usize,
    pub session_sync_active_offset: usize,
    pub turn_send_count_offset: usize,
    pub game_speed_pointer_offset: usize,
    pub game_speed_primary_delays_offset: usize,
    /// Per game speed, the frames a turn lasts times 1000 (u32 each, indexed like the primary delays); 1000 outside network games.
    pub turn_frames_milli_offset: usize,
    pub random_seed_source_offset: usize,
    pub player_identity_table_offset: usize,
    pub current_player_id_cluster_offset: usize,
    pub viewport_map_x_offset: usize,
    pub viewport_map_y_offset: usize,
    pub chat_box_mode_offset: usize,
    pub screen_position_offset: usize,
    pub game_screen_offset: usize,
    /// f32: the game screen's zoom factor.
    pub game_screen_zoom_offset: usize,
    /// 0 when the game picks the turn rate.
    pub turn_rate_offset: usize,
    pub cheat_flags_offset: usize,
}

/// An active record holds 1 in its u32 marker.
#[derive(Clone, Copy, Debug)]
pub struct BulletLayout {
    pub root_block_module_offset: usize,
    pub root_block_bytes: usize,
    pub record_bytes: usize,
    pub capacity: usize,
    pub root_pool_base_offset: usize,
    pub root_active_head_offset: usize,
    pub root_active_tail_offset: usize,
    pub prev_offset: usize,
    pub next_offset: usize,
    pub active_marker_offset: usize,
    pub sprite_ptr_offset: usize,
    pub type_offset: usize,
    pub position_x_offset: usize,
    pub position_y_offset: usize,
    pub velocity_x_offset: usize,
    pub velocity_y_offset: usize,
    pub velocity_direction_offset: usize,
    pub source_player_offset: usize,
    pub target_position_x_offset: usize,
    pub target_position_y_offset: usize,
    pub target_unit_ptr_offset: usize,
    pub remove_timer_offset: usize,
    pub weapon_offset: usize,
    pub source_unit_ptr_offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct MapLayout {
    pub active_tile_pointer_module_offset: usize,
    pub sai_pathing_pointer_module_offset: usize,
    pub sai_pathing_allocation_bytes: usize,
    pub tile_grid: usize,
    pub split_table: usize,
    pub region_table: usize,
    pub region_stride: usize,
    /// Center is 8.8 fixed-point (x then y, u32); bounds are left, top, right, bottom u16.
    pub region_neighbors_offset: usize,
    pub region_center_offset: usize,
    pub region_bounds_offset: usize,
    pub region_properties_offset: usize,
    pub region_group_offset: usize,
    pub region_neighbor_count_offset: usize,
    pub split_entry_bytes: usize,
    pub tileset: TilesetLayout,
}

#[derive(Clone, Copy, Debug)]
pub struct TilesetLayout {
    /// Tile ids are u16 per build tile, row-major; minitile flags are 16 u16 per megatile.
    pub tile_ids_pointer_module_offset: usize,
    pub tile_types_pointer_module_offset: usize,
    pub minitile_flags_pointer_module_offset: usize,
    pub tile_type_bytes: usize,
    pub tile_type_megatile_refs_offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct PlayersLayout {
    pub net_player_to_game: usize,
    pub net_player_flags: usize,
    pub participation_table: usize,
    /// A u32 flag and a pointer in either order; all zero while the per-player trigger lists hold the map's triggers.
    pub participation_mode: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct SelectionLayout {
    pub ui_table: usize,
    /// 8 rows (command player id) of 12 unit pointers, followed by `ui_table`.
    pub player_selections: usize,
    /// The 12 unit pointers the local interface last sent as its selection; the next command packet acts on them.
    pub sent: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct ReplayLayout {
    pub header: usize,
    pub bytes: usize,
    pub engine: usize,
    pub frames: usize,
    pub seed: usize,
    pub title: usize,
    pub title_bytes: usize,
    pub map_width: usize,
    pub map_height: usize,
    pub slots: usize,
    pub speed: usize,
    pub game_type: usize,
    pub game_sub_type: usize,
    pub host: usize,
    pub host_bytes: usize,
    pub map_name: usize,
    pub map_name_bytes: usize,
    /// The players' UTF-8 names, one NUL-terminated row per identity slot; the game fills them at the match's start.
    pub player_names: usize,
    pub player_name_bytes: usize,
    pub player_name_rows: usize,
    /// u8 per player slot (8): 1 where the player chose the race, as the lobby lets the map's slot be chosen.
    pub race_choices: usize,
}

impl ReplayLayout {
    const fn at(header: usize) -> Self {
        Self {
            header,
            bytes: 0x279,
            engine: 0x00,
            frames: 0x01,
            seed: 0x08,
            title: 0x18,
            title_bytes: 28,
            map_width: 0x34,
            map_height: 0x36,
            slots: 0x39,
            speed: 0x3a,
            game_type: 0x3c,
            game_sub_type: 0x3e,
            host: 0x48,
            host_bytes: 24,
            map_name: 0x61,
            map_name_bytes: 26,
            player_names: 0x280,
            player_name_bytes: 0x60,
            player_name_rows: 12,
            race_choices: 0x271,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RecorderLayout {
    pub object: usize,
    pub enabled: usize,
    /// The game moves the buffer when it grows, so re-read it every walk.
    pub buffer: usize,
    pub used: usize,
    /// The open frame's header is the five bytes before this pointer.
    pub open_frame: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct MenuRootLayout {
    pub pointer: usize,
    pub xor_key: u64,
}

/// Cursor in game screen pixels: `read(read(module + pointer)) + offset` holds x then y as i32.
/// `event(window, kind, buttons, x, y)` is the game's entry for one mouse event of its window, with x and y in client pixels of the window.
#[derive(Clone, Copy, Debug)]
pub struct MouseLayout {
    pub pointer: usize,
    pub offset: usize,
    pub event: Function<Cdecl, (usize, u32, usize, isize, isize)>,
    /// `read(read(module + pointer)) + keys`: the input object's key table, one byte per virtual key, not 0 while the key is
    /// down. The game fills it from key messages and reads the modifiers of a click from it.
    pub keys: usize,
    /// The input object's vtable has `vtable_entries` entries; `cursor_entry` reads the pointer in client pixels, `cursor(this, out)` filling two i32 and returning `out`.
    pub vtable_entries: usize,
    pub cursor_entry: Entry<Thiscall, (usize, *mut i32), *mut i32>,
}

#[derive(Clone, Copy, Debug)]
pub struct CommandLayout {
    /// `select(count, unit pointers)`
    pub select_units: Function<Cdecl, (u32, *const usize)>,
    /// `show(count, unit pointers, sound, send)`: the interface's selection; makes the units the screen selection, plays
    /// the selection sound when `sound` (u8) is not 0, and `select`s them when `send` (u32) is not 0.
    pub show_selection: Function<Cdecl, (u32, *mut usize, u8, u32)>,
    /// `group(kind, group, unit pointers, count)`, u8 but the pointers: sends the group packet; recalling (kind 1) also
    /// takes the units as the sent selection, and a second recall of the group within 500 ms centers the screen on it.
    pub group_packet: Function<Cdecl, (u8, u8, *const usize, u8)>,
    /// `recall(group)`: the group key; shows the group's units the local player owns and sends the recall.
    pub recall_group: Function<Cdecl, (u8,)>,
    /// `hidden(unit pointer) -> u32`: the unit's sprite is hidden; a selection packet's handler drops such a unit.
    pub unit_hidden: Function<Thiscall, (usize,), u32>,
    /// `shares(unit pointer) -> u32`: the unit's type and state let it be selected with others. A selection packet's
    /// handler keeps a unit past the first place only when this holds and the sender owns it; the interface's clicks and
    /// boxes ask the same.
    pub unit_shares_selection: Function<Thiscall, (usize,), u32>,
    /// `enqueue(bytes, len)`
    pub enqueue: Function<Cdecl, (*const u8, u32)>,
    /// `allowed(slot, race, asking slot) -> u32`: the lobby lets the asking slot's player give the slot that race, as
    /// the race lobby command's handler asks it.
    pub lobby_race_allowed: Function<Cdecl, (u32, u32, u32), u32>,
    /// `drop(storm id, 0)`: tells that player it was removed from the lobby and drops it, as the host's slot menus do
    /// before they change a slot a player sits in.
    pub lobby_drop: Function<Cdecl, (u32, u32)>,
    /// `team() -> u32`: the lobby's game type plays in teams, where a team's slots change together.
    pub lobby_team_game: Function<Cdecl, (), u32>,
    /// `target_order(x, y, target unit pointer, marker, order, queued)`
    pub target_order_builder: Function<Cdecl, (u16, u16, usize, u16, u8, u8)>,
    /// `encode(unit selection pointer) -> wire id`
    pub target_encoder: Function<Cdecl, (usize,), u32>,
    /// `move(x, y)` in map pixels.
    pub move_screen: Function<Cdecl, (u32, u32)>,
    pub screen_max_x: usize,
    pub screen_max_y: usize,
    /// `print(text, player, 0)`; player `PRINT_FROM_NO_ONE` shows it from no one.
    pub print_text: Function<Cdecl, (*const u8, u32, u32)>,
    /// `send(chat context, recipient string, text string)`
    pub send_text: Function<Thiscall, (usize, *const GameString, *const GameString)>,
    /// `read(read(pointer) ^ xor_key + offset)`
    pub chat_context: ChatContextLayout,
    /// `end_game(code)`; the game's quit passes 4 in single player, 7 or 8 in a network match.
    pub end_game: Function<Cdecl, (u32,)>,
    /// `leave_screen()`: picks the menu screen the game goes to after a single player quit.
    pub leave_screen: Function<Cdecl, ()>,
    /// `recompute(delays)`: seven per-speed frame delays (ms).
    pub recompute_turn_durations: Function<Cdecl, (*const u32,)>,
    pub alt_speed_modifiers: usize,
    pub step_game_frames: usize,
    /// Player-slot masks the game writes as u32; the vision toggles of a replay and of an observer set both.
    pub replay_vision: usize,
    pub local_vision: usize,
    /// The local vision mask shifted 8 bits left, which the game's vision toggles write beside local_vision.
    pub local_vision_shifted: usize,
    pub replay_reveal_all: usize,
    /// An update is skipped while the u8 is 1 until the u32 ms have passed since the last one.
    pub draw_limit_enabled: usize,
    pub draw_limit_interval: usize,
    /// `seek(frame)`: the game's replay timeline click. Past the replay's end it stops at the end; behind the current
    /// frame it restarts the match and plays on to the frame.
    pub seek_replay: Function<Cdecl, (u32,)>,
    /// The replay pause button: flips `ScenarioLayout.replay_paused`. A replay that has played to its end starts again from
    /// its first frame, running.
    pub toggle_replay_stop: Function<Cdecl, ()>,
    /// `controls()`: the replay controls' state. The u32 at `pointer_bytes` in it and the u32 at `replay_speed` go into the
    /// packet the pause button sends: `0x56`, the stop byte, then the two.
    pub replay_controls: Function<Cdecl, (), usize>,
    pub replay_speed: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct ChatContextLayout {
    pub pointer: usize,
    pub xor_key: u64,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub pointer_bytes: usize,
    pub module_size: u32,
    pub build_timestamp: u32,
    pub build_name: &'static str,
    pub bwgame: BwgameLayout,
    pub cunit: CunitLayout,
    pub corder: CorderLayout,
    pub csprite: CspriteLayout,
    pub cimage: CimageLayout,
    pub scalars: ScalarsLayout,
    pub bullet: BulletLayout,
    pub map: MapLayout,
    pub players: PlayersLayout,
    pub selection: SelectionLayout,
    pub replay: ReplayLayout,
    pub recorder: RecorderLayout,
    pub menu_root: MenuRootLayout,
    pub commands: CommandLayout,
    pub mouse: MouseLayout,
    pub chat: ChatLayout,
    /// u32 provider id: `BNET`/`BNAU` Battle.net, `UDPA` LAN, 0 single player.
    pub network_provider: usize,
    /// The procedure the game registers for its window's class.
    pub window_procedure: Function<Stdcall, (usize, u32, usize, isize), isize>,
    pub unit_finder: UnitFinderLayout,
    pub save: SaveLayout,
    pub fonts: FontLayout,
    pub render: RenderLayout,
    pub resource_writes: ResourceWriteLayout,
    /// Cells of the game's integrity checks: a key, a pointer to the state object its checkpoints read and the value they expect.
    /// A build names them when its checks are met by keeping that state at the expected value; the 32-bit build names none,
    /// for its checks read its code and are shut before a patch goes in (`CodeSiteLayout::page_checks`).
    pub integrity: IntegrityLayout,
    pub code_sites: CodeSiteLayout,
    pub turn_seam: TurnSeamLayout,
    pub leave: LeaveLayout,
    /// Return addresses of the C runtime `time()` calls of kernelbase's `GetSystemTimePreciseAsFileTime`.
    pub crt_clock_returns: &'static [usize],
    pub local_orders: LocalOrdersLayout,
    pub lobby_races: LobbyRacesLayout,
    pub stage: StageLayout,
    pub scenario: ScenarioLayout,
    pub dialogs: DialogLayout,
    pub connection: ConnectionLayout,
    pub sprite_pools: SpritePoolsLayout,
    pub fog_sprites: FogSpritesLayout,
    pub dat: DatLayout,
    pub sound: SoundLayout,
    pub actions: ActionsLayout,
    pub match_setup: setup::MatchSetupLayout,
}

pub const ACTION_PLAYERS: usize = 12;
pub const ACTION_KINDS: usize = 4;
/// Every command the game ran for the player.
pub const ACTION_KIND_ALL: usize = 0;
/// The commands that changed something; each also counts in `ACTION_KIND_ALL`.
pub const ACTION_KIND_EFFECTIVE: usize = 1;

/// The action counter the game's APM display reads, at module RVA `counter`: a list head (first node pointer at `first_node`,
/// pointer-width node count at `node_count`) and f32 `[ACTION_PLAYERS][ACTION_KINDS]` counts at `weighted`, which every action
/// raises by one and every frame of `ms` game milliseconds multiplies by `exp(-ms / time_constant_ms)`. The first node is the
/// newest, one per frame: u32 game milliseconds at `node_time` and the match's i32 `[ACTION_PLAYERS][ACTION_KINDS]` totals at
/// `node_totals`. The shown rate is `weighted / (minutes_per_time_constant * max(1 - exp(-t / time_constant_ms), least_coverage))`,
/// truncated, with `t` the first node's milliseconds plus one frame. A frame lasts the u32 at `mode_frame_ms + 4 * mode` while
/// the u32 mode at `frame_ms_mode` is not 0, else the game speed's delay; in a replay, the u32 at
/// `replay_frame_ms + 4 * speed` for the u8 speed at `replay_speed`.
#[derive(Clone, Copy, Debug)]
pub struct ActionsLayout {
    pub counter: usize,
    pub first_node: usize,
    pub node_count: usize,
    pub weighted: usize,
    pub node_time: usize,
    pub node_totals: usize,
    pub frame_ms_mode: usize,
    pub mode_frame_ms: usize,
    pub replay_speed: usize,
    pub replay_frame_ms: usize,
    pub time_constant_ms: f32,
    pub minutes_per_time_constant: f32,
    pub least_coverage: f32,
}

/// The game's unit finder: `count` is the u32 number of entries of both tables, `x` and `y` the pointers to the tables. An entry is an i32
/// unit index (a pool slot plus one) and an i32 edge position; each unit has two entries per axis, sorted by edge.
#[derive(Clone, Copy, Debug)]
pub struct UnitFinderLayout {
    pub entry_bytes: usize,
    pub count: usize,
    pub x: usize,
    pub y: usize,
}

/// A dialog is a control whose `next` links the dialog list; children link through their own `next`.
#[derive(Clone, Copy, Debug)]
pub struct DialogLayout {
    pub first_dialog: usize,
    pub control_next: usize,
    /// Four i16: left, top, right, bottom, in the dialog's own pixels.
    pub control_area: usize,
    pub control_flags: usize,
    pub control_flags2: usize,
    pub control_text: usize,
    pub control_id: usize,
    /// A u16 right after the id: 1 and 2 for buttons, 3 for an option, 4 for a check box, 14 for a light-up button (the glue screens' buttons), 12 for a
    /// list box and 13 for a combo box, which are the controls that have entries; 5 is a picture and 9 to 11 are labels, which take no press.
    pub control_type: usize,
    /// `handler(control, event) -> u32`: called with every event the control or dialog takes.
    pub control_event: Handler<Cdecl, (usize, usize), u32>,
    pub dialog_first_control: usize,
    pub list_entry_strings: usize,
    pub list_entry_data: usize,
    pub list_entries: usize,
    pub list_selected: usize,
    pub event_bytes: usize,
    pub event_ext_type: usize,
    pub event_ext_param: usize,
    pub event_kind: usize,
    pub event_x: usize,
    pub event_y: usize,
    pub event_time: usize,
    /// The pointer, in the game's table of screen layers, to the update of the layer the open dialogs are drawn on:
    /// `update(0, 0, surface, bounds, byte)` at each screen update, which draws the dialogs and controls whose visible
    /// flag is set; `bounds` is four i16 (left, top, right, bottom). The game clears the table and writes the pointer
    /// again when it sets its screen layers up for a match, not when a menu screen opens.
    pub layer_update: usize,
}

/// The connection screen (`ConnSel`) lists the providers it holds, in their order and under their names; the game takes the
/// provider whose name is the text of the chosen entry. `screen` is the module's pointer to the open screen, whose `providers`
/// is a ring of nodes linked through `provider_next` back to the ring itself. A node's name is a pointer and a length.
#[derive(Clone, Copy, Debug)]
pub struct ConnectionLayout {
    pub screen: usize,
    pub providers: usize,
    pub provider_next: usize,
    pub provider_id: usize,
    pub provider_name: usize,
    pub provider_name_length: usize,
}

/// Each instruction changes one entry of the BWGame resource array (minerals at root + 4 * slot, gas at +0x30); the value before and after is the amount.
/// `frame_step` advances the frame count; what stands before it is the last finished frame.
#[derive(Clone, Copy, Debug)]
pub struct ResourceWriteLayout {
    pub repairs: &'static [ResourceWrite],
    pub refunds: &'static [ResourceWrite],
    pub frame_step: usize,
}

/// A write at `at`. A code patch over it starts `lead` bytes earlier, at the whole instructions right before it, where the
/// bytes past the write are entered from elsewhere: a branch lands right behind it, or a return ends the function there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceWrite {
    pub at: usize,
    pub lead: usize,
}

const fn write(at: usize, lead: usize) -> ResourceWrite {
    ResourceWrite { at, lead }
}

/// The checkpoints the game scatters over its own code all pass while `(state ^ mix) == expected`,
/// where `mix` is `(key.rotate_left(mix_shift) * mix_multiplier).wrapping_add(mix_constant)` over the
/// pointer-wide key, and `state` is the dword at `state_field` of the object the `state_cell` pointer names.
/// `expected_writes` are the game's instructions that write `expected_cell` (it rises with every turn the game takes
/// in, a step of the match loop or an idle pass, and returns to 0 between matches); the state is mended in a code patch
/// right behind each of them.
/// All-zero fields and no writes mark a build nothing is mended in: the x86 game's checks read its code instead.
#[derive(Clone, Copy, Debug)]
pub struct IntegrityLayout {
    pub key_cell: usize,
    pub state_cell: usize,
    pub expected_cell: usize,
    pub state_field: usize,
    pub mix_shift: u32,
    pub mix_multiplier: u32,
    pub mix_constant: u64,
    pub expected_writes: &'static [ResourceWrite],
}

/// Places in the game's own code the code patches use. `step` runs on every step of the match loop that took its turns
/// in, paused or not, right before the step asks whether a replay is paused, for a paused or ended replay leaves the
/// step there; `trigger_delay` hands the frame's milliseconds in the
/// accumulator to the trigger run; `leave` comes before the leave call of the match cleanup, which the restart of a
/// replay seek skips. `page_checks` are where every copy of the game's check of its code pages starts: its
/// `and eax, 0x3ff`, behind `rdtsc` and before the compare and the jump that leave the check whenever the masked count
/// stands at 0x92 or more. The code patches make it `or eax, 0x100`, so no copy reads a page and a patch may stand in
/// any of them. A build names every copy or none, for a copy left as it is reads the patches. Empty in a build whose
/// checks read cells (`integrity`).
#[derive(Clone, Copy, Debug)]
pub struct CodeSiteLayout {
    pub step: usize,
    pub trigger_delay: usize,
    pub leave: usize,
    pub page_checks: &'static [usize],
}

/// The game's turn transport, the seam a replacement network path hooks. `send(buf, len)` takes the finished local
/// turn bytes just before Storm and falls through to the original when no transport session is open.
/// `receive(_, _, player_turns, player_turns_size, net_player_flags)` fills the three tables for the frame and returns
/// 1 when every player's turn is ready, 0 to stall. `pipe()` lets the local turns through to the latency depth and
/// returns the depth. `flush()` runs one turn's outgoing flush: keep-alive seed, `send`, then sync. `in_flight(&count)`
/// writes how many local turns Storm has sent and not yet received back, the count `pipe` tops up, and returns 1; it
/// returns 0 and writes 0 outside a Storm session. `turn_ready` is the value `receive` writes in a player's flags when
/// it has that player's turn and the turn is ready to run.
#[derive(Clone, Copy, Debug)]
pub struct TurnSeamLayout {
    pub send: Function<Cdecl, (usize, usize), usize>,
    pub receive: Function<Cdecl, (u32, u32, usize, usize, usize), u32>,
    pub pipe: Function<Cdecl, (), u32>,
    pub flush: Function<Cdecl, ()>,
    pub in_flight: Function<Stdcall, (*mut u32,), u32>,
    pub turn_ready: u32,
}

/// Rows of the pending-leave reason table: the network player ids. The game reads row `i` for the session slot that
/// is `i` below 8 and `i + 0x78` from 8 on.
pub const LEAVE_PLAYERS: usize = 12;

/// The network players' pending leaves: i32 reasons at `pending_reasons`, one row per network player id, where a
/// nonzero reason is a leave the game has not applied yet. `apply` is the pass that drains the table, a call that takes
/// no arguments; the game's `receive` runs it on a step whose turns are all ready, inside the window every
/// deterministic pass runs in: the synchronized-random flag `rng_enabled` (u32) held at 1 across the call, its saved
/// value back after, for applying a leave consumes random numbers the peers must draw alike. `left` is the reason the
/// game writes for a player that leaves on its own and `dropped` the one its own timeout detection writes for a peer
/// that went silent.
#[derive(Clone, Copy, Debug)]
pub struct LeaveLayout {
    pub pending_reasons: usize,
    pub apply: Function<Cdecl, ()>,
    pub rng_enabled: usize,
    pub left: i32,
    pub dropped: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct LocalOrdersLayout {
    pub outgoing_buffer: usize,
    pub outgoing_length: usize,
    /// `set_timer(control, id, ms, function)`
    pub set_timer: Function<Cdecl, (usize, usize, u32, FunctionObject)>,
}

/// The game's function object, taken by value: a tag, 1 for none, and the inline bytes of the callable.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FunctionObject {
    pub tag: usize,
    pub inline: [u8; 16],
}

impl FunctionObject {
    pub const NONE: Self = Self { tag: 1, inline: [0; 16] };
}

#[derive(Clone, Copy, Debug)]
pub struct LobbyRacesLayout {
    /// u8 chosen race by storm id (8 rows), refilled at each draw; humans only.
    pub by_storm: usize,
    /// u8 per map slot (8 rows): 1 where the map lets the slot's race be chosen, set as the map loads.
    pub selectable: usize,
    pub map_players: usize,
    /// `(key - read(subtrahend)) ^ read(pointer)`; holds a computer's chosen race while the menus run.
    pub live_pointer: usize,
    pub live_subtrahend: usize,
    pub live_key: u64,
    /// The game type's settings; its bytes at `USE_MAP_SETTINGS_FLAGS` are all 0 for Use Map Settings, where the match
    /// keeps each player in its map slot unless the player's force has random start locations.
    pub game_template: usize,
}

pub const USE_MAP_SETTINGS_FLAGS: [usize; 3] = [0x75, 0x79, 0x7f];

/// `images_loaded` is set once animations are loaded, after the main menu is up; clearing `loop_running` ends the match loop.
#[derive(Clone, Copy, Debug)]
pub struct StageLayout {
    pub main_state: usize,
    pub loop_running: usize,
    pub images_loaded: usize,
    pub session_active: usize,
}

pub type ReadWholeFile = Function<Stdcall, (usize, *const u8, *mut *mut u8, *mut u32, u32, u32, usize), u32>;

#[derive(Clone, Copy, Debug)]
pub struct ScenarioLayout {
    pub map_archive: usize,
    /// `read(archive, name, &data, &size, 0, 0, 0)`: nonzero on success.
    pub read_whole_file: ReadWholeFile,
    /// `free(data, 0, 0, 0)`: frees it.
    pub free: Function<Cdecl, (*mut u8, usize, u32, u32), u32>,
    pub replay_data: usize,
    pub replay_size: usize,
    /// u32: 1 from the moment a replay file is chosen in the create screen until the menus return.
    pub is_replay: usize,
    /// u32: nonzero while a replay stands still, from its pause button as from a paused game.
    pub replay_paused: usize,
    /// u32: the frame a seek sends the replay to. While it is past the current frame the replay plays ahead at full
    /// speed, and its pause button stops it only once it got there.
    pub replay_seek_target: usize,
}

/// `table`: font objects in BWAPI Text::Size order; `glyphs` → FONT header, line height at `height_byte`.
/// The f32 after `outline` is the outline width and atlas pixels per game pixel (it follows the window size).
/// Glyph tree at `glyph_tree`: bearing, size, atlas position as f32 pairs, advance f32 in game pixels.
/// The glyph set holds `face_count` faces from `faces`, `face_bytes` apart (0 Latin, 1 Korean, 2 Chinese, 3 Japanese,
/// 4 Traditional Chinese), each a TrueType reader whose `face_data` points at the font file's bytes and whose u32
/// `face_start` is the face's offset in them. The int array at pointer `priority` with the word count `priority_count`
/// is the order the faces are tried in for a character the Korean face does not take.
#[derive(Clone, Copy, Debug)]
pub struct FontLayout {
    pub table: usize,
    pub count: usize,
    pub glyphs: usize,
    pub height_byte: usize,
    pub glyph_set: usize,
    pub faces: usize,
    pub face_count: usize,
    pub face_bytes: usize,
    pub face_data: usize,
    pub face_start: usize,
    pub priority: usize,
    pub priority_count: usize,
    pub outline: usize,
    pub outline_edge: f32,
    pub glyph_tree: usize,
    pub node_left: usize,
    pub node_right: usize,
    pub node_key: usize,
    pub node_glyph: usize,
    pub cache_glyph: Function<Thiscall, (usize, u32), u8>,
    pub glyph_page: usize,
    pub glyph_bearing: usize,
    pub glyph_size: usize,
    pub glyph_atlas: usize,
    pub glyph_advance: usize,
    pub pages: usize,
    pub page_texture: Function<Thiscall, (usize, u32), usize>,
    pub holder_texture: usize,
    pub atlas_size: u32,
}

/// The render targets a draw command names: the screen the interface and overlay draw on, and the offscreen world.
pub mod render_target {
    pub const SCREEN: u32 = 1;
    pub const WORLD: u32 = 2;
}

pub type CreateTextureEntry = Entry<Thiscall, (usize, u32, *const u8, usize, u32, u32, u8, u32), usize>;
pub type UpdateTextureEntry = Entry<Thiscall, (usize, usize, u32, u32, u32, u32, *const u8, u32, u32, u8, u32)>;

/// Vtable entries after the type info: `render(renderer, queue, w, h)`,
/// `create(renderer, format, pixels, bytes, w, h, u8 filter, u32 address) -> texture` (format 0 RGBA, filter 0 nearest, address 0 clamp),
/// `update(renderer, texture, x, y, w, h, pixels, source_row_pixels, format, u8 filter, u32 address)`, `release(renderer, &texture)` (zeroes the slot).
/// `palette` is the current game palette, 256 RGBX; `font_colors` the game's 24 text color rows of 8 palette indices.
/// Sort entry `{u16 layer, u16 order, command*}` of `sort_entry_bytes`, the pointer at the entry's end, drawn by layer then order; `layer` sits above screen and console, below the cursor.
/// Vertex `{f32 x, y, u, v, u32 RGBA}` in 0..1 of the screen, y up; a command's vertices start at a multiple of their size, u16 indices from the first.
/// `text_shader` draws the atlas in vertex color with `blank_texture` as second texture.
#[derive(Clone, Copy, Debug)]
pub struct RenderLayout {
    pub renderer: usize,
    pub vtable_entries: usize,
    pub render_entry: Entry<Thiscall, (usize, usize, u32, u32), usize>,
    pub create_texture_entry: CreateTextureEntry,
    pub update_texture_entry: UpdateTextureEntry,
    pub release_texture_entry: Entry<Thiscall, (usize, *mut usize)>,
    pub queue_capacity: usize,
    pub command_bytes: usize,
    pub queue_sort: usize,
    pub sort_entry_bytes: usize,
    pub queue_count: usize,
    pub layer: u16,
    /// The lowest sort layer of the game's on-screen interface; its world and the world's composite sit below this, so
    /// `bwr_ui_hide` drops the screen commands at or above it to hide the interface and keeps the ones below to keep the world.
    pub hud_layer: u16,
    pub vertices: usize,
    pub vertex_padding: usize,
    pub index_buffer: usize,
    pub command: DrawCommandLayout,
    pub triangle_mode: u32,
    pub color_shader: u32,
    pub text_shader: u32,
    pub blank_texture: usize,
    pub screen_height: u32,
    pub palette: usize,
    pub font_colors: usize,
    pub scene: Option<SceneLayout>,
}

/// Where the game's own draw commands of each part of the screen sit in the queue. The world is drawn on its own target
/// and laid on the screen by one command of `world_layer`; on the screen the console frame takes `console_frame_layer`,
/// the console's dialogs (minimap, unit information, command card, menu button) and the game menus the layers above it
/// up to `cursor_layer`, and the game cursor one quad of `cursor_layer`. On the world target every image of every
/// sprite is one quad of `sprite_layer` in the sprites' draw order: `sprite_shader` for a picture, with the number of the
/// picture set it draws from (the game's own, not the images.dat number) in constant `image_constant` and the player color in the four from `player_color_constant`;
/// `overlay_shader` for a shadow (its color constants from `overlay_color_constant` black, alpha below one) and for a
/// selection circle (those constants its color); `health_bar_shader` for a selected unit's bars, whose color is in its
/// texture. A cursor or sprite quad's four vertices are `quad_vertex_bytes` apart, x and y first, in 0..1 of the target
/// from its bottom left. `dialogs` are the names of the console dialogs in the order of `bwrapi_protocol::scene::DIALOGS`.
/// The game queues nothing on the world target between the creep and the sprites (`terrain_layer`) nor after the
/// sprites (`sprites_over_layer`), nor on the screen between the fog of war and the black of the unexplored map, which
/// it lays one layer over the world's composite, and the console (`world_over_layer`), nor past the cursor (`cursor_over_layer`). The minimap's control `minimap_control` of the dialog `dialogs[0]` is the minimap's
/// map, which the game shapes to the map's sides. The minimap's content is `minimap_layer` on the screen, in this
/// order: the map's edge lines, its terrain, creep and fog, one quad of `minimap_second_pass_shader` that ends the
/// map's picture, one textured quad of every unit's dot, a textured quad of each ping and attack alert while it
/// shows, and the screen's outline.
/// The world takes the share of the game screen's height from its top that the f32 at module RVA `world_share` holds:
/// the game sets it to its own share when a match's screen is laid out and to 1 under its observer interface.
/// `set_world_share(share) -> share` keeps a share within `WORLD_SHARES`, stores it, and lays out the world's height, the map
/// view and the mouse's world area again; only the game thread calls it, and only while a match's screen is laid out.
#[derive(Clone, Copy, Debug)]
pub struct SceneLayout {
    pub world_share: usize,
    pub set_world_share: Function<Cdecl, (f32,), f32>,
    pub minimap_layer: u16,
    pub minimap_second_pass_shader: u32,
    pub terrain_layer: u16,
    pub sprites_over_layer: u16,
    pub world_over_layer: u16,
    pub cursor_over_layer: u16,
    pub minimap_control: i16,
    pub world_layer: u16,
    pub console_frame_layer: u16,
    pub cursor_layer: u16,
    pub sprite_layer: u16,
    pub sprite_shader: u32,
    pub overlay_shader: u32,
    pub health_bar_shader: u32,
    pub quad_vertex_bytes: usize,
    /// The vertices of the text and color shaders, which carry a color after x, y, u and v.
    pub color_vertex_bytes: usize,
    /// Where that color lies in such a vertex: red, green, blue and alpha bytes.
    pub vertex_color: usize,
    pub image_constant: usize,
    /// The sprite flag of a sprite the game does not draw (a unit inside a transport or a building).
    pub sprite_hidden_flag: u8,
    /// The image flag of an image the game does not draw.
    pub image_hidden_flag: u16,
    pub player_color_constant: usize,
    pub overlay_color_constant: usize,
    pub dialogs: [&'static str; 8],
}

/// The shares of the game screen's height the game's `SceneLayout::set_world_share` lays the world out at.
pub const WORLD_SHARES: std::ops::RangeInclusive<f32> = 0.5..=1.0;

/// The draw queue's places are the same in both builds; the world share's are not.
const fn scene(world_share: usize, set_world_share: usize) -> SceneLayout {
    SceneLayout {
        world_share,
        set_world_share: function(set_world_share),
        minimap_layer: 26,
        minimap_second_pass_shader: 27,
        terrain_layer: 7,
        sprites_over_layer: 9,
        world_over_layer: 14,
        cursor_over_layer: 30,
        minimap_control: 1,
        world_layer: 11,
        console_frame_layer: 20,
        cursor_layer: 29,
        sprite_layer: 8,
        sprite_shader: 12,
        overlay_shader: 16,
        health_bar_shader: 14,
        quad_vertex_bytes: 16,
        color_vertex_bytes: 20,
        vertex_color: 16,
        sprite_hidden_flag: 0x20,
        image_hidden_flag: 0x40,
        image_constant: 12,
        player_color_constant: 8,
        overlay_color_constant: 4,
        dialogs: ["Minimap", "StatPort", "StatData", "StatBtn", "Stat_F10", "StatRes", "StatLB", "TextBox"],
    }
}

/// `render_target` 1 is the screen; the game writes `order_mark` 0xffff; `constants` are 20 f32: color factor at 0..4, then 0, 0, 0, 1 and 1, 1, 1, 1,
/// reciprocal render target or texture size at 14 and 15, glyph outline at 16..19; everything else is zero.
#[derive(Clone, Copy, Debug)]
pub struct DrawCommandLayout {
    pub render_target: usize,
    pub is_hd: usize,
    pub textures: usize,
    pub draw_mode: usize,
    pub shader: usize,
    pub vertex_offset: usize,
    pub index_offset: usize,
    pub vertex_count: usize,
    pub used_count: usize,
    pub order_mark: usize,
    pub constants: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct SaveLayout {
    /// The save dialog's name, which it copies the typed name into before it saves; the game keeps the last one.
    pub name: usize,
    pub name_bytes: usize,
    /// u32 `GetTickCount` the save dialog writes once it has sent the save.
    pub tick: usize,
    /// Sends the save command of the name it is given; it sends nothing where `allowed` says no.
    pub command: Function<Cdecl, (*const u8,)>,
    /// Non-zero where the local game saves: a single player game, or the host of a network game.
    pub allowed: Function<Cdecl, (), u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct ChatLayout {
    /// Null outside a match; `ScalarsLayout::chat_box_mode_offset` is non-zero while it is open.
    pub dialog: usize,
    pub control_text_length: usize,
    pub text_box_id: u16,
    /// `close(dialog, event, send)`: with `send` 0 it drops the typed line, as Escape does.
    pub close: Function<Cdecl, (usize, usize, u8)>,
    pub event_key: usize,
    pub event_kind: usize,
    pub event_kind_char: u16,
}

impl Layout {
    /// A match runs once its loop does: the in-game flag is set for the loading before it. `None` when a value cannot be read.
    pub fn in_match(&self, read_u32: impl Fn(usize) -> Option<u32>, read_u8: impl Fn(usize) -> Option<u8>) -> Option<bool> {
        Some(read_u32(self.scalars.session_is_in_game_offset)? != 0 && read_u8(self.stage.loop_running)? == 1)
    }

    /// The BWGame root; `read_module(rva, buffer)` fills `buffer` from the game module and says whether it could.
    pub fn root(&self, read_module: impl Fn(usize, &mut [u8]) -> bool) -> Option<usize> {
        let mut raw = [0; 8];
        let raw = &mut raw[..self.pointer_bytes];
        if !read_module(self.menu_root.pointer, raw) {
            return None;
        }
        let root = (read_pointer(raw, 0, self.pointer_bytes)? as u64 ^ self.menu_root.xor_key) as usize;
        (root != 0).then_some(root)
    }

    pub fn frame_address(&self, root: usize) -> Option<usize> {
        root.checked_add(self.bwgame.frame_count_offset)
    }

    pub const SUPPORTED: [&'static Layout; 2] = [&Self::X64, &Self::X86];

    pub fn detect(module_size: usize, build_timestamp: u32) -> Option<&'static Layout> {
        Self::SUPPORTED.into_iter().find(|layout| layout.module_size as usize == module_size && layout.build_timestamp == build_timestamp)
    }

    pub const X64: Self = Self {
        pointer_bytes: 8,
        module_size: 0x145_0000,
        build_timestamp: 0x6747_C80C,
        build_name: "1.23.10.13515 x64",
        bwgame: BwgameLayout::BUILD_13515,
        cunit: CunitLayout {
            record_stride: 0x1e8,
            record_count: 3400,
            array_pointer_rva: 0xe7_8060,
            capacity_pointer_rva: 0xe7_8068,
            path_array_pointer_rva: 0x10a_1878,
            native_unit_list_header_module_offset: 0xe7_7fc8,
            native_unit_list_header_bytes: 0xd0,
            // Links are record-relative.
            unit_lists: NativeUnitListsLayout {
                header_list_first_offsets: [0x00, 0x20, 0xb8, 0x28],
                header_list_last_offsets: [0xb0, 0xc0, 0x08, 0xc8],
                header_list_prev_link_offset: 0x10,
                header_list_next_link_offset: 0x18,
                invisible_list_first_module_rva: 0xe7_8450,
                invisible_list_prev_link_offset: 0x170,
                invisible_list_next_link_offset: 0x178,
                pylon_list_first_module_rva: 0xe7_80c0,
                pylon_list_prev_link_offset: 0x180,
                pylon_list_next_link_offset: 0x188,
            },
            selection_ptr_adjustment: 0x10,
            hit_points_offset: 0x20,
            sprite_ptr_offset: 0x28,
            move_target_position_x_offset: 0x30,
            move_target_position_y_offset: 0x32,
            move_target_unit_ptr_offset: 0x38,
            next_movement_waypoint_x_offset: 0x40,
            next_movement_waypoint_y_offset: 0x42,
            next_target_waypoint_x_offset: 0x44,
            next_target_waypoint_y_offset: 0x46,
            movement_flags_offset: 0x48,
            current_direction_1_offset: 0x49,
            turn_radius_offset: 0x4a,
            velocity_direction_offset: 0x4b,
            flingy_id_offset: 0x4c,
            flingy_movement_type_offset: 0x4f,
            position_x_offset: 0x50,
            position_y_offset: 0x52,
            halt_position_x_offset: 0x54,
            halt_position_y_offset: 0x58,
            flingy_top_speed_offset: 0x5c,
            velocity_x_offset: 0x68,
            velocity_y_offset: 0x6c,
            flingy_acceleration_offset: 0x70,
            owner_offset: 0x78,
            order_offset: 0x79,
            order_timer_offset: 0x80,
            ground_weapon_cooldown_offset: 0x81,
            air_weapon_cooldown_offset: 0x82,
            spell_cooldown_offset: 0x83,
            order_target_position_x_offset: 0x88,
            order_target_position_y_offset: 0x8a,
            order_target_unit_ptr_offset: 0x90,
            shields_offset: 0x98,
            type_offset: 0x9c,
            sub_unit_ptr_offset: 0xb0,
            order_queue_head_offset: 0xb8,
            order_queue_tail_offset: 0xc0,
            connected_unit_ptr_offset: 0xd0,
            order_queue_count_offset: 0xd8,
            order_queue_timer_offset: 0xd9,
            last_event_timer_offset: 0xde,
            last_event_color_offset: 0xdf,
            kill_count_offset: 0xe3,
            last_attacking_player_id_offset: 0xe4,
            ai_action_flags_offset: 0xe6,
            user_action_flags_offset: 0xe7,
            button_set_id_offset: 0xe8,
            movement_state_offset: 0xeb,
            build_queue_type_offset: 0xec,
            energy_raw_offset: 0xf6,
            build_queue_slot_offset: 0xf8,
            uniqueness_identifier_offset: 0xf9,
            secondary_order_offset: 0xfa,
            build_unit_remaining_time_offset: 0x100,
            production_remaining_time_offset: 0x122,
            research_tech_type_offset: 0x124,
            upgrade_type_offset: 0x125,
            larva_timer_offset: 0x126,
            gas_resource_ptr_offset: 0x128,
            hangar_in_count_offset: 0x128,
            hangar_out_count_offset: 0x129,
            hangar_launched_offset: 0x130,
            resource_gather_queue_count_offset: 0x13b,
            worker_resource_carry_count_offset: 0x133,
            resource_amount_offset: 0x138,
            silo_nuke_ready_offset: 0x140,
            status_flags_offset: 0x150,
            worker_resource_type_offset: 0x154,
            detection_player_flags_offset: 0x158,
            build_unit_ptr_offset: 0x168,
            rally_position_x_offset: 0x180,
            rally_position_y_offset: 0x182,
            rally_unit_ptr_offset: 0x188,
            remove_timer_offset: 0x1ac,
            path_ptr_offset: 0x198,
            defense_matrix_damage_offset: 0x1ae,
            defense_matrix_timer_offset: 0x1b0,
            stim_timer_offset: 0x1b1,
            ensnare_timer_offset: 0x1b2,
            lockdown_timer_offset: 0x1b3,
            irradiate_timer_offset: 0x1b4,
            stasis_timer_offset: 0x1b5,
            plague_timer_offset: 0x1b6,
            storm_timer_offset: 0x1b7,
            parasite_flags_offset: 0x1c1,
            is_blind_offset: 0x1c3,
            maelstrom_timer_offset: 0x1c4,
            acid_spore_count_offset: 0x1c6,
            worker_power_up_ptr_offset: 0x118,
            vulture_spider_mine_count_offset: 0x118,
            resource_next_gatherer_ptr_offset: 0x140,
            resource_group_offset: 0x148,
            building_addon_ptr_offset: 0x118,
            hangar_in_head_ptr_offset: 0x118,
            is_being_healed_offset: 0x1a3,
        },
        corder: CorderLayout {
            read_bytes: 0x28,
            prev_offset: 0x00,
            next_offset: 0x08,
            order_offset: 0x10,
            unit_type_offset: 0x12,
            target_x_offset: 0x18,
            target_y_offset: 0x1a,
            target_unit_ptr_offset: 0x20,
        },
        csprite: CspriteLayout {
            prev_offset: 0x00,
            next_offset: 0x08,
            sprite_id_offset: 0x10,
            player_offset: 0x12,
            visibility_flags_offset: 0x14,
            elevation_offset: 0x15,
            flags_offset: 0x16,
            index_offset: 0x18,
            main_image_ptr_offset: 0x30,
            first_image_ptr_offset: 0x38,
            last_image_ptr_offset: 0x40,
        },
        cimage: CimageLayout {
            prev_offset: 0x00,
            next_offset: 0x08,
            image_id_offset: 0x10,
            draw_function_offset: 0x12,
            direction_offset: 0x13,
            flags_offset: 0x14,
            offset_x_offset: 0x16,
            offset_y_offset: 0x17,
            script_position_offset: 0x1a,
            animation_offset: 0x1e,
            wait_offset: 0x1f,
            frame_set_offset: 0x20,
            frame_offset: 0x22,
            map_x_offset: 0x24,
            map_y_offset: 0x26,
            parent_sprite_ptr_offset: 0x50,
        },
        scalars: ScalarsLayout {
            session_is_in_game_offset: 0xDAF178,
            session_paused_offset: 0xE7FA7C,
            session_network_in_match_offset: 0x10908DC,
            session_latency_raw_offset: 0x10924A8,
            session_builtin_turn_latency_offset: 0x10908D8,
            session_sync_active_offset: 0x10924A4,
            turn_send_count_offset: 0xDDF340,
            game_speed_pointer_offset: 0x10C53A8,
            game_speed_primary_delays_offset: 0xDCF050,
            turn_frames_milli_offset: 0x1067BF0,
            random_seed_source_offset: 0x10936a4,
            player_identity_table_offset: 0x1095911,
            current_player_id_cluster_offset: 0xDD5B50,
            viewport_map_x_offset: 0xED3BB8,
            viewport_map_y_offset: 0xED3BBC,
            chat_box_mode_offset: 0x10A4AB0,
            screen_position_offset: 0xED3BC0,
            game_screen_offset: 0xDADDC0,
            game_screen_zoom_offset: 0xDADDD0,
            turn_rate_offset: 0x1091FCC,
            cheat_flags_offset: 0x1053E30,
        },
        bullet: BulletLayout {
            root_block_module_offset: 0xe5f660,
            root_block_bytes: 0x50,
            record_bytes: 0xa8,
            capacity: 400,
            root_pool_base_offset: 0x28,
            root_active_head_offset: 0x40,
            root_active_tail_offset: 0x48,
            prev_offset: 0x00,
            next_offset: 0x08,
            active_marker_offset: 0x10,
            sprite_ptr_offset: 0x18,
            type_offset: 0x3c,
            position_x_offset: 0x40,
            position_y_offset: 0x42,
            velocity_x_offset: 0x58,
            velocity_y_offset: 0x5c,
            velocity_direction_offset: 0x62,
            source_player_offset: 0x68,
            target_position_x_offset: 0x78,
            target_position_y_offset: 0x7a,
            target_unit_ptr_offset: 0x80,
            remove_timer_offset: 0x89,
            weapon_offset: 0x88,
            source_unit_ptr_offset: 0x90,
        },
        map: MapLayout {
            active_tile_pointer_module_offset: 0xe7e460,
            sai_pathing_pointer_module_offset: 0x1097780,
            sai_pathing_allocation_bytes: 0xa1670,
            tile_grid: 0x18,
            split_table: 0x20018,
            region_table: 0x44a08,
            region_stride: 0x48,
            region_neighbors_offset: 0x10,
            region_center_offset: 0x18,
            region_bounds_offset: 0x20,
            region_properties_offset: 0x28,
            region_group_offset: 2,
            region_neighbor_count_offset: 7,
            split_entry_bytes: 6,
            tileset: TilesetLayout {
                tile_ids_pointer_module_offset: 0xe7e478,
                tile_types_pointer_module_offset: 0x10cc240,
                minitile_flags_pointer_module_offset: 0xe7e450,
                tile_type_bytes: 52,
                tile_type_megatile_refs_offset: 20,
            },
        },
        players: PlayersLayout {
            net_player_to_game: 0x10908a8,
            net_player_flags: 0x10908e8,
            participation_table: 0x10b0d40,
            participation_mode: 0x105423c,
        },
        selection: SelectionLayout { ui_table: 0x10a1e20, player_selections: 0x10a1b20, sent: 0x10907f0 },
        replay: ReplayLayout::at(0x1095870),
        recorder: RecorderLayout { object: 0x1093ab0, enabled: 0x00, buffer: 0x08, used: 0x10, open_frame: 0x18 },
        menu_root: MenuRootLayout { pointer: 0xdb00d8, xor_key: 0x3703_db00_831b_dfe2 },
        commands: CommandLayout {
            select_units: function(0x37e930),
            show_selection: function(0x3d8e20),
            group_packet: function(0x37db30),
            recall_group: function(0x341210),
            unit_hidden: function(0x1c7510),
            unit_shares_selection: function(0x1c7690),
            enqueue: function(0x3921a0),
            lobby_race_allowed: function(0x327af0),
            lobby_drop: function(0x375600),
            lobby_team_game: function(0x27f120),
            target_order_builder: function(0x37a850),
            target_encoder: function(0x1c6410),
            move_screen: function(0x2ad310),
            screen_max_x: 0xed3b74,
            screen_max_y: 0xed3b78,
            print_text: function(0x35d5c0),
            send_text: function(0x4b4160),
            chat_context: ChatContextLayout { pointer: 0xde0088, xor_key: 0x4564d796a638067d, offset: 0xb0 },
            end_game: function(0x3072f0),
            leave_screen: function(0x33dd30),
            recompute_turn_durations: function(0x31c6b0),
            alt_speed_modifiers: 0xdcf098,
            step_game_frames: 0xdcf048,
            replay_vision: 0x109585c,
            local_vision: 0x10908e0,
            local_vision_shifted: 0x10908e4,
            replay_reveal_all: 0x1095860,
            draw_limit_enabled: 0x1067d20,
            draw_limit_interval: 0x1067d28,
            seek_replay: function(0x3bab90),
            toggle_replay_stop: function(0x3bad60),
            replay_controls: function(0x61ef40),
            replay_speed: 0xdd6880,
        },
        mouse: MouseLayout { pointer: 0xE7E4A8, offset: 0x140, event: function(0x607d00), keys: 8, vtable_entries: 45, cursor_entry: entry(17) },
        chat: ChatLayout {
            dialog: 0x10a4ab8,
            control_text_length: 0x28,
            text_box_id: 7,
            close: function(0x40c3d0),
            event_key: 0x10,
            event_kind: 0x18,
            event_kind_char: 0x0f,
        },
        network_provider: 0x10920c4,
        window_procedure: function(0x6064d0),
        unit_finder: UnitFinderLayout { entry_bytes: 8, count: 0xe77e48, x: 0xe77e50, y: 0xe77e68 },
        save: SaveLayout { name: 0x10a1898, name_bytes: 0x1c, tick: 0x10a18b4, command: function(0x37e880), allowed: function(0x397110) },
        fonts: FontLayout {
            table: 0x10c4518,
            count: 4,
            glyphs: 0,
            height_byte: 11,
            glyph_set: 0x20,
            faces: 0,
            face_count: 5,
            face_bytes: 0xc8,
            face_data: 0x08,
            face_start: 0x10,
            priority: 0x410,
            priority_count: 0x418,
            outline: 0x28,
            outline_edge: 0.75,
            glyph_tree: 0x3e8,
            node_left: 0x08,
            node_right: 0x10,
            node_key: 0x20,
            node_glyph: 0x24,
            cache_glyph: function(0x621dc0),
            glyph_page: 0x04,
            glyph_bearing: 0x08,
            glyph_size: 0x10,
            glyph_atlas: 0x18,
            glyph_advance: 0x20,
            pages: 0x10c6040,
            page_texture: function(0x6287c0),
            holder_texture: 0x08,
            atlas_size: 1024,
        },
        render: RenderLayout {
            renderer: 0x12cbaf0,
            vtable_entries: 28,
            render_entry: entry(7),
            create_texture_entry: entry(12),
            update_texture_entry: entry(14),
            release_texture_entry: entry(15),
            queue_capacity: 0x2000,
            command_bytes: 0xd8,
            queue_sort: 0x1d0008,
            sort_entry_bytes: 16,
            queue_count: 0x1d0050,
            layer: 28,
            hud_layer: 14,
            vertices: 0xdef8d0,
            vertex_padding: 0x48,
            index_buffer: 0x60,
            command: DrawCommandLayout {
                render_target: 0x00,
                is_hd: 0x04,
                textures: 0x08,
                draw_mode: 0x40,
                shader: 0x44,
                vertex_offset: 0x48,
                index_offset: 0x50,
                vertex_count: 0x58,
                used_count: 0x5c,
                order_mark: 0x60,
                constants: 0x88,
            },
            triangle_mode: 1,
            color_shader: 4,
            text_shader: 6,
            blank_texture: 0x10fb948,
            screen_height: 480,
            palette: 0x10c46e0,
            font_colors: 0x10c4560,
            scene: Some(scene(0xDADDCC, 0x2291e0)),
        },
        resource_writes: ResourceWriteLayout {
            repairs: &[write(0x1a6d2d, 0), write(0x1a6d3e, 3)],
            refunds: &[
                // A cancelled unit, queue slot, egg or cocoon: its full cost.
                write(0x2a7a13, 0),
                write(0x2a7a2c, 9),
                // A cancelled building or Zerg building morph: 3/4.
                write(0x2a7a6f, 0),
                write(0x2a7a94, 3),
                // A cancelled research and a cancelled upgrade.
                write(0x1e7ea9, 0),
                write(0x1e7ec2, 0),
                write(0x1e7fbe, 0),
                write(0x1e7fec, 0),
                // A research and an upgrade lost with their destroyed building: 3/4.
                write(0x1e82c5, 0),
                write(0x1e82eb, 0),
                write(0x1e83c8, 0),
                write(0x1e8402, 0),
            ],
            frame_step: 0x319f42,
        },
        integrity: IntegrityLayout {
            key_cell: 0xe42c82,
            state_cell: 0xe41340,
            expected_cell: 0x1090870,
            state_field: 0x18c,
            mix_shift: 10,
            mix_multiplier: 2,
            mix_constant: 0x4dc159aa63455b8b,
            // The two rises, each closing a turn receive, then the three resets to 0.
            expected_writes: &[write(0x39217c, 0), write(0x391e44, 0), write(0x31cf1a, 0), write(0x3917e4, 0), write(0x39184a, 0)],
        },
        code_sites: CodeSiteLayout { step: 0x319cca, trigger_delay: 0x319fe1, leave: 0x30017c, page_checks: &[] },
        turn_seam: TurnSeamLayout {
            send: function(0x380240),
            receive: function(0x3800f0),
            pipe: function(0x391760),
            flush: function(0x392830),
            in_flight: function(0x4071e0),
            turn_ready: 0x70000,
        },
        leave: LeaveLayout { pending_reasons: 0x1093178, apply: function(0x397ca0), rng_enabled: 0x10936ac, left: 3, dropped: 0x4000_0006 },
        crt_clock_returns: &[0xa1fbe4, 0xa1fc78],
        local_orders: LocalOrdersLayout { outgoing_buffer: 0x10922a0, outgoing_length: 0x1092294, set_timer: function(0x6418d0) },
        lobby_races: LobbyRacesLayout {
            by_storm: 0x1094300,
            selectable: 0x1094318,
            map_players: 0x1093ac0,
            live_pointer: 0x1091f60,
            live_subtrahend: 0xe42afc,
            live_key: 0x3cdb_939d_3f07_aaa4,
            game_template: 0x1091fa0,
        },
        stage: StageLayout { main_state: 0x106d748, loop_running: 0x1067d0d, images_loaded: 0x106d758, session_active: 0x10920c0 },
        scenario: ScenarioLayout {
            map_archive: 0x106d788,
            read_whole_file: function(0x5e7f00),
            free: function(0x5e1db0),
            replay_data: 0x1095848,
            replay_size: 0x1095840,
            is_replay: 0x1095864,
            replay_paused: 0x1095850,
            replay_seek_target: 0x1095858,
        },
        dialogs: DialogLayout {
            first_dialog: 0x10c6da8,
            control_next: 0x00,
            control_area: 0x08,
            control_flags: 0x48,
            control_flags2: 0x4c,
            control_text: 0x20,
            control_id: 0x52,
            control_type: 0x54,
            control_event: handler(0x60),
            dialog_first_control: 0x90,
            list_entry_strings: 0x80,
            list_entry_data: 0x90,
            list_entries: 0x98,
            list_selected: 0x9a,
            event_bytes: 0x28,
            event_ext_type: 0x00,
            event_ext_param: 0x08,
            event_kind: 0x18,
            event_x: 0x1a,
            event_y: 0x1c,
            event_time: 0x20,
            layer_update: 0x10c4438,
        },
        connection: ConnectionLayout {
            screen: 0x10b2230,
            providers: 0x3f0,
            provider_next: 0x08,
            provider_id: 0x14,
            provider_name: 0x20,
            provider_name_length: 0x28,
        },
        sprite_pools: SpritePoolsLayout {
            sprites: 0xe76c70,
            sprite_capacity: 0xe76c78,
            sprite_bytes: 0x48,
            images: 0xe61c08,
            image_capacity: 0xe61c10,
            image_bytes: 0x58,
            row_heads: 0xe76c90,
            row_tails: 0xe77490,
            rows: 256,
            free_sprites: 0xe76950,
            free_images: 0xe61bd8,
        },
        fog_sprites: FogSpritesLayout {
            array_pointer_rva: 0xe7_7de0,
            capacity_rva: 0xe7_7de8,
            head_rva: 0xe7_7e28,
            tail_rva: 0xe7_7e30,
            free_head_rva: 0xe7_7e18,
            free_tail_rva: 0xe7_7e20,
            record_bytes: 0x20,
            prev_offset: 0x00,
            next_offset: 0x08,
            unit_type_offset: 0x10,
            sprite_ptr_offset: 0x18,
        },
        dat: DatLayout {
            units: 0xda9820,
            weapons: 0xdaa0a0,
            upgrades: 0xda9f00,
            tech: 0xda9700,
            flingy: 0xda9000,
            sprites: 0xda95d0,
            images: 0xda9100,
            orders: 0xda92a0,
            descriptor_bytes: 0x18,
        },
        sound: SoundLayout { table: 0xeaec08, count: 0xeaec10, entry_bytes: 0xf8, name_offset: 0x28, play: function(0x3e2c50) },
        actions: ActionsLayout {
            counter: 0xdab8e0,
            first_node: 0x00,
            node_count: 0x10,
            weighted: 0x18,
            node_time: 0x14,
            node_totals: 0x18,
            frame_ms_mode: 0xe7df70,
            mode_frame_ms: 0xdada00,
            replay_speed: 0x109756a,
            replay_frame_ms: 0xae85b0,
            time_constant_ms: 45000.0,
            minutes_per_time_constant: 0.75,
            least_coverage: 0.01,
        },
        match_setup: setup::MatchSetupLayout {
            start_networking: function(0x385650),
            choose_provider: function(0x385280),
            load_map: function(0x357bf0),
            game_type_settings: function(0x328490),
            describe_game: function(0x3a2640),
            create_session: function(0x4062b0),
            local_session_player: function(0x402390),
            session_player_slot: 0x2be,
            name_session_player: function(0x403380),
            start_game_network: function(0x3830e0),
            session_info: function(0x406c30),
            set_session_mode: function(0x40a3a0),
            leave_session: function(0x407f50),
            lobby_commands: function(0x38ac40),
            set_main_state: function(0x351af0),
            screens: setup::ScreensLayout {
                table: 0x10b2070,
                count: 0x10b20f0,
                dialog: 0x08,
                capacity: 16,
                end: entry(30),
                modal_count: 0x10c6e60,
                current_modal: 0x10c6da0,
            },
            local_name: 0x1090920,
            local_name_bytes: 25,
            session_slot: 0xddf520,
            local_player: 0xdd5b5c,
            local_unique: 0xdd5b60,
            local_storm: 0xdd5b64,
            game_flags: 0x1091f9c,
            game_name: 0x1092030,
            game_name_bytes: 0x80,
            net_players: 0x10931b0,
            lobby_state: 0x1090690,
            net_player_to_unique: 0x1090878,
        },
    };

    pub const X86: Self = Self {
        pointer_bytes: 4,
        module_size: 0x10CE000,
        build_timestamp: 0x6747_C7E3,
        build_name: "1.23.10.13515 x86",
        bwgame: BwgameLayout::BUILD_13515,
        cunit: CunitLayout {
            record_stride: 0x150,
            record_count: 3400,
            array_pointer_rva: 0xba36f0,
            capacity_pointer_rva: 0xba36f4,
            path_array_pointer_rva: 0xdaf8c8,
            native_unit_list_header_module_offset: 0xba36a4,
            native_unit_list_header_bytes: 0x68,
            // Links are record-relative.
            unit_lists: NativeUnitListsLayout {
                header_list_first_offsets: [0x00, 0x10, 0x5c, 0x14],
                header_list_last_offsets: [0x58, 0x60, 0x04, 0x64],
                header_list_prev_link_offset: 0x00,
                header_list_next_link_offset: 0x04,
                invisible_list_first_module_rva: 0xba_3918,
                invisible_list_prev_link_offset: 0xf0,
                invisible_list_next_link_offset: 0xf4,
                pylon_list_first_module_rva: 0xba_3724,
                pylon_list_prev_link_offset: 0xf8,
                pylon_list_next_link_offset: 0xfc,
            },
            selection_ptr_adjustment: 0x0,
            hit_points_offset: 0x8,
            sprite_ptr_offset: 0xc,
            move_target_position_x_offset: 0x10,
            move_target_position_y_offset: 0x12,
            move_target_unit_ptr_offset: 0x14,
            next_movement_waypoint_x_offset: 0x18,
            next_movement_waypoint_y_offset: 0x1a,
            next_target_waypoint_x_offset: 0x1c,
            next_target_waypoint_y_offset: 0x1e,
            movement_flags_offset: 0x20,
            current_direction_1_offset: 0x21,
            turn_radius_offset: 0x22,
            velocity_direction_offset: 0x23,
            flingy_id_offset: 0x24,
            flingy_movement_type_offset: 0x27,
            position_x_offset: 0x28,
            position_y_offset: 0x2a,
            halt_position_x_offset: 0x2c,
            halt_position_y_offset: 0x30,
            flingy_top_speed_offset: 0x34,
            velocity_x_offset: 0x40,
            velocity_y_offset: 0x44,
            flingy_acceleration_offset: 0x48,
            owner_offset: 0x4c,
            order_offset: 0x4d,
            order_timer_offset: 0x54,
            ground_weapon_cooldown_offset: 0x55,
            air_weapon_cooldown_offset: 0x56,
            spell_cooldown_offset: 0x57,
            order_target_position_x_offset: 0x58,
            order_target_position_y_offset: 0x5a,
            order_target_unit_ptr_offset: 0x5c,
            shields_offset: 0x60,
            type_offset: 0x64,
            sub_unit_ptr_offset: 0x70,
            order_queue_head_offset: 0x74,
            order_queue_tail_offset: 0x78,
            connected_unit_ptr_offset: 0x80,
            order_queue_count_offset: 0x84,
            order_queue_timer_offset: 0x85,
            last_event_timer_offset: 0x8a,
            last_event_color_offset: 0x8b,
            kill_count_offset: 0x8f,
            last_attacking_player_id_offset: 0x90,
            ai_action_flags_offset: 0x92,
            user_action_flags_offset: 0x93,
            button_set_id_offset: 0x94,
            movement_state_offset: 0x97,
            build_queue_type_offset: 0x98,
            energy_raw_offset: 0xa2,
            build_queue_slot_offset: 0xa4,
            uniqueness_identifier_offset: 0xa5,
            secondary_order_offset: 0xa6,
            build_unit_remaining_time_offset: 0xac,
            production_remaining_time_offset: 0xc6,
            research_tech_type_offset: 0xc8,
            upgrade_type_offset: 0xc9,
            larva_timer_offset: 0xca,
            gas_resource_ptr_offset: 0xc8,
            hangar_in_count_offset: 0xc8,
            hangar_out_count_offset: 0xc9,
            hangar_launched_offset: 0xcc,
            resource_gather_queue_count_offset: 0xd3,
            worker_resource_carry_count_offset: 0xcf,
            resource_amount_offset: 0xd0,
            silo_nuke_ready_offset: 0xd4,
            status_flags_offset: 0xdc,
            worker_resource_type_offset: 0xe0,
            detection_player_flags_offset: 0xe4,
            build_unit_ptr_offset: 0xec,
            // The rally point shares the pylon list links, as on x64.
            rally_position_x_offset: 0xf8,
            rally_position_y_offset: 0xfa,
            rally_unit_ptr_offset: 0xfc,
            remove_timer_offset: 0x110,
            path_ptr_offset: 0x100,
            defense_matrix_damage_offset: 0x112,
            defense_matrix_timer_offset: 0x114,
            stim_timer_offset: 0x115,
            ensnare_timer_offset: 0x116,
            lockdown_timer_offset: 0x117,
            irradiate_timer_offset: 0x118,
            stasis_timer_offset: 0x119,
            plague_timer_offset: 0x11a,
            storm_timer_offset: 0x11b,
            parasite_flags_offset: 0x121,
            is_blind_offset: 0x123,
            maelstrom_timer_offset: 0x124,
            acid_spore_count_offset: 0x126,
            worker_power_up_ptr_offset: 0xc0,
            vulture_spider_mine_count_offset: 0xc0,
            resource_next_gatherer_ptr_offset: 0xd4,
            resource_group_offset: 0xd8,
            building_addon_ptr_offset: 0xc0,
            hangar_in_head_ptr_offset: 0xc0,
            is_being_healed_offset: 0x107,
        },
        corder: CorderLayout {
            read_bytes: 0x18,
            prev_offset: 0x0,
            next_offset: 0x4,
            order_offset: 0x8,
            unit_type_offset: 0xa,
            target_x_offset: 0x10,
            target_y_offset: 0x12,
            target_unit_ptr_offset: 0x14,
        },
        csprite: CspriteLayout {
            prev_offset: 0x00,
            next_offset: 0x04,
            sprite_id_offset: 0x08,
            player_offset: 0x0a,
            visibility_flags_offset: 0xc,
            elevation_offset: 0xd,
            flags_offset: 0xe,
            index_offset: 0x10,
            main_image_ptr_offset: 0x1c,
            first_image_ptr_offset: 0x20,
            last_image_ptr_offset: 0x24,
        },
        cimage: CimageLayout {
            prev_offset: 0x00,
            next_offset: 0x04,
            image_id_offset: 0x08,
            draw_function_offset: 0x0a,
            direction_offset: 0x0b,
            flags_offset: 0x0c,
            offset_x_offset: 0x0e,
            offset_y_offset: 0x0f,
            script_position_offset: 0x12,
            animation_offset: 0x16,
            wait_offset: 0x17,
            frame_set_offset: 0x18,
            frame_offset: 0x1a,
            map_x_offset: 0x1c,
            map_y_offset: 0x1e,
            parent_sprite_ptr_offset: 0x3c,
        },
        scalars: ScalarsLayout {
            session_is_in_game_offset: 0xB05860,
            session_paused_offset: 0xBAA1CC,
            session_network_in_match_offset: 0xD9F7BC,
            session_latency_raw_offset: 0xDA1288,
            session_builtin_turn_latency_offset: 0xD9F7B8,
            session_sync_active_offset: 0xDA1284,
            turn_send_count_offset: 0xB30960,
            game_speed_pointer_offset: 0xDCC3E8,
            game_speed_primary_delays_offset: 0xB24D7C,
            turn_frames_milli_offset: 0xD774B4,
            random_seed_source_offset: 0xDA2434,
            player_identity_table_offset: 0xDA4629,
            current_player_id_cluster_offset: 0xB2ACE8,
            viewport_map_x_offset: 0xBE5B80,
            viewport_map_y_offset: 0xBE5B84,
            chat_box_mode_offset: 0xDB24C0,
            screen_position_offset: 0xBE5B88,
            game_screen_offset: 0xB04AC0,
            game_screen_zoom_offset: 0xB04AD0,
            turn_rate_offset: 0xDA0E84,
            cheat_flags_offset: 0xD65D00,
        },
        bullet: BulletLayout {
            root_block_module_offset: 0xb94a4c,
            root_block_bytes: 0x34,
            record_bytes: 0x70,
            capacity: 400,
            root_pool_base_offset: 0x20,
            root_active_head_offset: 0x2c,
            root_active_tail_offset: 0x30,
            prev_offset: 0x00,
            next_offset: 0x04,
            active_marker_offset: 0x08,
            sprite_ptr_offset: 0x0c,
            type_offset: 0x24,
            position_x_offset: 0x28,
            position_y_offset: 0x2a,
            velocity_x_offset: 0x40,
            velocity_y_offset: 0x44,
            velocity_direction_offset: 0x4a,
            source_player_offset: 0x4c,
            target_position_x_offset: 0x58,
            target_position_y_offset: 0x5a,
            target_unit_ptr_offset: 0x5c,
            remove_timer_offset: 0x61,
            weapon_offset: 0x60,
            source_unit_ptr_offset: 0x64,
        },
        map: MapLayout {
            active_tile_pointer_module_offset: 0xba9478,
            sai_pathing_pointer_module_offset: 0xda6478,
            sai_pathing_allocation_bytes: 0x97a20,
            tile_grid: 0xc,
            split_table: 0x2000c,
            region_table: 0x449fc,
            region_stride: 0x40,
            region_neighbors_offset: 0xc,
            region_center_offset: 0x10,
            region_bounds_offset: 0x18,
            region_properties_offset: 0x20,
            region_group_offset: 2,
            region_neighbor_count_offset: 7,
            split_entry_bytes: 6,
            tileset: TilesetLayout {
                tile_ids_pointer_module_offset: 0xba948c,
                tile_types_pointer_module_offset: 0xdd3020,
                minitile_flags_pointer_module_offset: 0xba9470,
                tile_type_bytes: 52,
                tile_type_megatile_refs_offset: 20,
            },
        },
        players: PlayersLayout {
            net_player_to_game: 0xd9f780,
            net_player_flags: 0xd9f7c8,
            participation_table: 0xdb8698,
            // The pointer comes first and the flag at +4.
            participation_mode: 0xd65f54,
        },
        selection: SelectionLayout { ui_table: 0xdafc08, player_selections: 0xdafa88, sent: 0xd9f710 },
        replay: ReplayLayout::at(0xda4588),
        recorder: RecorderLayout { object: 0xda2840, enabled: 0x00, buffer: 0x08, used: 0x0c, open_frame: 0x14 },
        menu_root: MenuRootLayout { pointer: 0xb063cc, xor_key: 0x10fa_e560 },
        commands: CommandLayout {
            select_units: function(0x32ca30),
            show_selection: function(0x376f90),
            group_packet: function(0x32c590),
            recall_group: function(0x2fc940),
            unit_hidden: function(0x1b5d40),
            unit_shares_selection: function(0x1b5eb0),
            enqueue: function(0x33a250),
            lobby_race_allowed: function(0x2e5860),
            lobby_drop: function(0x3272d0),
            lobby_team_game: function(0x25a7d0),
            target_order_builder: function(0x32b9f0),
            target_encoder: function(0x1b4e00),
            move_screen: function(0x281ad0),
            screen_max_x: 0xbe5b4c,
            screen_max_y: 0xbe5b50,
            print_text: function(0x313200),
            send_text: function(0x42efc0),
            chat_context: ChatContextLayout { pointer: 0xb31320, xor_key: 0xbf65_2b26, offset: 0x58 },
            end_game: function(0x2cdfb0),
            leave_screen: function(0x2f96f0),
            recompute_turn_durations: function(0x2df8c0),
            alt_speed_modifiers: 0xb24dac,
            step_game_frames: 0xb24d78,
            replay_vision: 0xda4578,
            local_vision: 0xd9f7c0,
            local_vision_shifted: 0xd9f7c4,
            replay_reveal_all: 0xda457c,
            draw_limit_enabled: 0xd7759c,
            draw_limit_interval: 0xd775a4,
            seek_replay: function(0x35c260),
            toggle_replay_stop: function(0x35c420),
            replay_controls: function(0x559d20),
            replay_speed: 0xb2b600,
        },
        mouse: MouseLayout { pointer: 0xba94ac, offset: 0x130, event: function(0x5468e0), keys: 4, vtable_entries: 45, cursor_entry: entry(17) },
        chat: ChatLayout {
            dialog: 0xdb24c4,
            control_text_length: 0x18,
            text_box_id: 7,
            close: function(0x39dde0),
            event_key: 0x08,
            event_kind: 0x10,
            event_kind_char: 0x0f,
        },
        network_provider: 0xda0f7c,
        window_procedure: function(0x545050),
        unit_finder: UnitFinderLayout { entry_bytes: 8, count: 0xba356c, x: 0xba357c, y: 0xba3570 },
        save: SaveLayout { name: 0xdaf8d8, name_bytes: 0x1c, tick: 0xdaf8f8, command: function(0x32c9a0), allowed: function(0x33cbd0) },
        fonts: FontLayout {
            table: 0xdcb5d4,
            count: 4,
            glyphs: 0,
            height_byte: 11,
            glyph_set: 0x14,
            faces: 0,
            face_count: 5,
            face_bytes: 0xa0,
            face_data: 0x04,
            face_start: 0x08,
            priority: 0x334,
            priority_count: 0x338,
            outline: 0x18,
            outline_edge: 0.75,
            glyph_tree: 0x320,
            node_left: 0x04,
            node_right: 0x08,
            node_key: 0x10,
            node_glyph: 0x14,
            cache_glyph: function(0x55c680),
            glyph_page: 0x04,
            glyph_bearing: 0x08,
            glyph_size: 0x10,
            glyph_atlas: 0x18,
            glyph_advance: 0x20,
            pages: 0xdcd038,
            page_texture: function(0x562fc0),
            holder_texture: 0x08,
            atlas_size: 1024,
        },
        render: RenderLayout {
            renderer: 0xf5e348,
            vtable_entries: 28,
            render_entry: entry(7),
            create_texture_entry: entry(12),
            update_texture_entry: entry(14),
            release_texture_entry: entry(15),
            queue_capacity: 0x2000,
            command_bytes: 0xa0,
            queue_sort: 0x160004,
            sort_entry_bytes: 8,
            queue_count: 0x160028,
            layer: 28,
            hud_layer: 14,
            vertices: 0xb3cb18,
            vertex_padding: 0x24,
            index_buffer: 0x30,
            command: DrawCommandLayout {
                render_target: 0x00,
                is_hd: 0x04,
                textures: 0x08,
                draw_mode: 0x24,
                shader: 0x28,
                vertex_offset: 0x2c,
                index_offset: 0x30,
                vertex_count: 0x34,
                used_count: 0x38,
                order_mark: 0x3c,
                constants: 0x50,
            },
            triangle_mode: 1,
            color_shader: 4,
            text_shader: 6,
            blank_texture: 0xdfe240,
            screen_height: 480,
            palette: 0xdcb760,
            font_colors: 0xdcb608,
            scene: Some(scene(0xB04ACC, 0x20d8f0)),
        },
        resource_writes: ResourceWriteLayout {
            repairs: &[write(0x18dac6, 0), write(0x18dad7, 5)],
            refunds: &[
                write(0x27ce4e, 0),
                write(0x27ce64, 0),
                write(0x27ce9d, 0),
                write(0x27cec1, 0),
                write(0x1d9fa7, 0),
                write(0x1d9fbc, 0),
                write(0x1da076, 0),
                write(0x1da0a1, 0),
                write(0x1da324, 0),
                write(0x1da347, 0),
                write(0x1da3f3, 0),
                write(0x1da42c, 0),
            ],
            frame_step: 0x2dc918,
        },
        integrity: IntegrityLayout {
            key_cell: 0,
            state_cell: 0,
            expected_cell: 0,
            state_field: 0,
            mix_shift: 0,
            mix_multiplier: 0,
            mix_constant: 0,
            expected_writes: &[],
        },
        // Seven copies of one check of the code pages, one of them the function that starts a worker's harvest.
        code_sites: CodeSiteLayout {
            step: 0x2dc6f6,
            trigger_delay: 0x2dc9a8,
            leave: 0x2c7e99,
            page_checks: &[0x191cd7, 0x192e76, 0x1ac6da, 0x1cf469, 0x2173a4, 0x23e97d, 0x32ce4a],
        },
        turn_seam: TurnSeamLayout {
            send: function(0x32fa80),
            receive: function(0x32f0b0),
            pipe: function(0x3396f0),
            flush: function(0x33a8d0),
            in_flight: function(0x3997b0),
            turn_ready: 0x70000,
        },
        leave: LeaveLayout { pending_reasons: 0xda1f14, apply: function(0x33d790), rng_enabled: 0xda243c, left: 3, dropped: 0x4000_0006 },
        crt_clock_returns: &[0x8b0b3c],
        local_orders: LocalOrdersLayout { outgoing_buffer: 0xda1080, outgoing_length: 0xda107c, set_timer: function(0x578540) },
        lobby_races: LobbyRacesLayout {
            by_storm: 0xda3090,
            selectable: 0xda30a8,
            map_players: 0xda2850,
            live_pointer: 0xda0e38,
            live_subtrahend: 0xb7f0e4,
            live_key: 0xfb59_69c2,
            game_template: 0xda0e58,
        },
        stage: StageLayout { main_state: 0xd7c810, loop_running: 0xd7758d, images_loaded: 0xd7c81c, session_active: 0xda0f78 },
        scenario: ScenarioLayout {
            map_archive: 0xd7c838,
            read_whole_file: function(0x52a740),
            free: function(0x524220),
            replay_data: 0xda4564,
            replay_size: 0xda4560,
            is_replay: 0xda4580,
            replay_paused: 0xda456c,
            replay_seek_target: 0xda4574,
        },
        dialogs: DialogLayout {
            first_dialog: 0xdcdd4c,
            control_next: 0x00,
            control_area: 0x04,
            control_flags: 0x30,
            control_flags2: 0x34,
            control_text: 0x14,
            control_id: 0x3a,
            control_type: 0x3c,
            control_event: handler(0x44),
            dialog_first_control: 0x5c,
            list_entry_strings: 0x54,
            list_entry_data: 0x5c,
            list_entries: 0x60,
            list_selected: 0x62,
            event_bytes: 0x1c,
            event_ext_type: 0x00,
            event_ext_param: 0x04,
            event_kind: 0x10,
            event_x: 0x12,
            event_y: 0x14,
            event_time: 0x18,
            layer_update: 0xdcb540,
        },
        connection: ConnectionLayout {
            screen: 0xdb9934,
            providers: 0x24c,
            provider_next: 0x04,
            provider_id: 0x0c,
            provider_name: 0x14,
            provider_name_length: 0x18,
        },
        sprite_pools: SpritePoolsLayout {
            sprites: 0xba2bf0,
            sprite_capacity: 0xba2bf4,
            sprite_bytes: 0x28,
            images: 0xb95f60,
            image_capacity: 0xb95f64,
            image_bytes: 0x40,
            row_heads: 0xba2c00,
            row_tails: 0xba3000,
            rows: 256,
            free_sprites: 0xba28e0,
            free_images: 0xb95f38,
        },
        fog_sprites: FogSpritesLayout {
            array_pointer_rva: 0xba3534,
            capacity_rva: 0xba3538,
            head_rva: 0xba3558,
            tail_rva: 0xba355c,
            free_head_rva: 0xba3550,
            free_tail_rva: 0xba3554,
            record_bytes: 0x10,
            prev_offset: 0x00,
            next_offset: 0x04,
            unit_type_offset: 0x08,
            sprite_ptr_offset: 0x0c,
        },
        dat: DatLayout {
            units: 0xb01528,
            weapons: 0xb01ad0,
            upgrades: 0xb019a0,
            tech: 0xb01468,
            flingy: 0xb01000,
            sprites: 0xb013b0,
            images: 0xb010a0,
            orders: 0xb011b0,
            descriptor_bytes: 0x10,
        },
        sound: SoundLayout { table: 0xbc9b74, count: 0xbc9b78, entry_bytes: 0xb0, name_offset: 0x1c, play: function(0x37ed70) },
        actions: ActionsLayout {
            counter: 0xb02ea0,
            first_node: 0x00,
            node_count: 0x08,
            weighted: 0x0c,
            node_time: 0x0c,
            node_totals: 0x10,
            frame_ms_mode: 0xba8ff0,
            mode_frame_ms: 0xb04838,
            replay_speed: 0xda6282,
            replay_frame_ms: 0x9508e0,
            time_constant_ms: 45000.0,
            minutes_per_time_constant: 0.75,
            least_coverage: 0.01,
        },
        match_setup: setup::MatchSetupLayout {
            start_networking: function(0x3314e0),
            choose_provider: function(0x3311b0),
            load_map: function(0x30f4b0),
            game_type_settings: function(0x2e6160),
            describe_game: function(0x347fd0),
            create_session: function(0x398b00),
            local_session_player: function(0x3957b0),
            session_player_slot: 0x21a,
            name_session_player: function(0x396570),
            start_game_network: function(0x330410),
            session_info: function(0x399270),
            set_session_mode: function(0x39c060),
            leave_session: function(0x39a320),
            lobby_commands: function(0x336570),
            set_main_state: function(0x30a410),
            screens: setup::ScreensLayout {
                table: 0xdb97c8,
                count: 0xdb9808,
                dialog: 0x04,
                capacity: 16,
                end: entry(30),
                modal_count: 0xdcdde4,
                current_modal: 0xdcdd48,
            },
            local_name: 0xd9f7f8,
            local_name_bytes: 25,
            session_slot: 0xb30b1c,
            local_player: 0xb2acf4,
            local_unique: 0xb2acf8,
            local_storm: 0xb2acfc,
            game_flags: 0xda0ee8,
            game_name: 0xda0ef0,
            game_name_bytes: 0x80,
            net_players: 0xda1f48,
            lobby_state: 0xd9f658,
            net_player_to_unique: 0xd9f750,
        },
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_needs_both_the_image_size_and_the_build_time() {
        for layout in Layout::SUPPORTED {
            let found = Layout::detect(layout.module_size as usize, layout.build_timestamp);
            assert_eq!(found.map(|found| found.build_name), Some(layout.build_name));
            assert!(Layout::detect(layout.module_size as usize, layout.build_timestamp ^ 1).is_none());
            assert!(Layout::detect(0x2000, layout.build_timestamp).is_none());
        }
    }

    #[test]
    fn supported_builds_are_told_apart() {
        let [a, b] = Layout::SUPPORTED;
        assert_ne!((a.module_size, a.build_timestamp), (b.module_size, b.build_timestamp));
        assert_ne!(a.build_name, b.build_name);
    }

    #[test]
    fn both_builds_leave_with_the_same_reasons() {
        for layout in Layout::SUPPORTED {
            let leave = layout.leave;
            assert!(leave.pending_reasons > 0 && leave.apply.rva > 0 && leave.rng_enabled > 0);
            assert_eq!((leave.left, leave.dropped), (3, 0x4000_0006));
        }
    }

    #[test]
    fn pointers_decode_little_endian_at_the_width_of_each_build() {
        for layout in Layout::SUPPORTED {
            let width = layout.pointer_bytes;
            let value = 0x0000_55aa_bbcc_ddee_u64 & (u64::MAX >> (64 - 8 * width));
            let bytes = value.to_le_bytes();
            assert_eq!(read_pointer(&bytes, 0, width), usize::try_from(value).ok());
            assert_eq!(read_pointer(&bytes[..width - 1], 0, width), None);
        }
    }

    #[test]
    fn unit_lists_fit_their_blocks_on_both_builds() {
        for layout in Layout::SUPPORTED {
            let c = &layout.cunit;
            let width = layout.pointer_bytes;
            let lists = c.unit_lists;
            for offset in lists.header_list_first_offsets.iter().chain(lists.header_list_last_offsets.iter()) {
                assert!(offset + width <= c.native_unit_list_header_bytes);
            }
            assert_eq!(lists.header_list_prev_link_offset, c.selection_ptr_adjustment);
            assert_eq!(lists.header_list_next_link_offset, c.selection_ptr_adjustment + width);
            for offset in [
                lists.header_list_prev_link_offset,
                lists.header_list_next_link_offset,
                lists.invisible_list_prev_link_offset,
                lists.invisible_list_next_link_offset,
                lists.pylon_list_prev_link_offset,
                lists.pylon_list_next_link_offset,
            ] {
                assert!(offset + width <= c.record_stride);
            }
            assert_eq!(c.rally_position_x_offset, lists.pylon_list_prev_link_offset);
            assert_eq!(c.rally_unit_ptr_offset, lists.pylon_list_next_link_offset);
            assert!(c.rally_position_x_offset >= lists.invisible_list_next_link_offset + width);
        }
    }

    #[test]
    fn the_carrier_interceptor_and_gas_worker_unions_have_the_same_shape_on_both_builds() {
        for layout in Layout::SUPPORTED {
            let c = &layout.cunit;
            let width = layout.pointer_bytes;
            // Carrier: in and out list heads, two counts. Interceptor: carrier, prev and next link, flag byte.
            assert_eq!(c.hangar_in_count_offset, c.hangar_in_head_ptr_offset + 2 * width);
            assert_eq!(c.hangar_out_count_offset, c.hangar_in_count_offset + 1);
            assert_eq!(c.hangar_launched_offset, c.hangar_in_count_offset + width);
            assert_eq!(c.gas_resource_ptr_offset, c.hangar_in_count_offset);
        }
    }

    #[test]
    fn command_lengths_cover_their_payload() {
        use super::command_length as length;
        assert_eq!(length(0x5c, 0), Some(82));
        assert_eq!(length(0x09, 3), Some(8));
        assert_eq!(length(0x63, 1), Some(6));
        assert_eq!(length(0x18, 0), Some(1));
        assert_eq!(length(0x0f, 0), Some(2));
        assert_eq!(length(0x1f, 0), Some(3));
        assert_eq!(length(0x0c, 0), Some(8));
        assert_eq!(length(0x14, 0), Some(10));
        assert_eq!(length(0x60, 0), Some(12));
        for id in [0x06, 0x07, 0x08, 0x10, 0x11, 0x37] {
            assert!(length(id, 0).is_some(), "command {id:#x}");
        }
        assert_eq!(length(0x03, 0), None);
        assert_eq!(length(0x67, 0), None);
    }
}
