use bwrapi_layout::{read_pointer, CunitLayout};

use super::pool::Pool;
use super::{i16_at, i32_at, u16_at, u32_at};
use crate::columns::{flag, Cell, Table};
use crate::decode::cunit::*;
use crate::tables::*;
use bwrapi_layout::unit_class::{self, is_worker};
use bwrapi_layout::unit_type;

/// Rows are built in batches that stay in the L1 cache, then each column takes a batch in one pass.
const BATCH: usize = 64;

/// The supported builds with a layout fixed at compile time read faster; any other build reads through its layout at run time.
pub(super) fn units(pool: &Pool, table: &mut Units) {
    match pool.build {
        0 => rows(&pool.of_build::<0>(), table),
        1 => rows(&pool.of_build::<1>(), table),
        _ => rows(pool, table),
    }
}

fn rows<const BUILD: usize>(pool: &Pool<BUILD>, table: &mut Units) {
    table.reserve_rows(pool.live.len());
    let mut rows = [UnitRow::UNKNOWN; BATCH];
    for batch in pool.live.chunks(BATCH) {
        for (row, &slot) in rows.iter_mut().zip(batch) {
            *row = unit_row(pool, pool.record(slot as usize), slot as usize);
        }
        table.extend(&rows[..batch.len()]);
    }
}

fn unit_row<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], slot: usize) -> UnitRow {
    let c = pool.cunit_layout();
    let unit_type = u16_at(record, c.type_offset);
    let owner = record[c.owner_offset];
    let order = record[c.order_offset];
    let status = u32_at(record, c.status_flags_offset);
    let has = |bit: u32| flag(status & bit != 0);
    let movement_flags = record[c.movement_flags_offset];
    let secondary_order = record[c.secondary_order_offset];
    let build_child = pool.target_slot(record, c.build_unit_ptr_offset);
    let production = production(pool, record, build_child);
    let training = training(pool, record, build_child);
    let (loaded, transport) = loaded_transport(pool, record, unit_type, status);
    let rally = rally(pool, record);
    let (scarabs, interceptors) = hangar_counts(record, c, unit_type);
    UnitRow {
        id: pool.id(slot),
        unit_type,
        owner,
        x: i16_at(record, c.position_x_offset),
        y: i16_at(record, c.position_y_offset),
        hit_points: i32_at(record, c.hit_points_offset),
        shields: if unit_class::has_shields(unit_type) { i32_at(record, c.shields_offset) } else { 0 },
        energy: if unit_class::has_energy(unit_type) { u16_at(record, c.energy_raw_offset) } else { 0 },
        resources: if unit_class::is_resource_container(unit_type) { u16_at(record, c.resource_amount_offset) } else { 0 },
        order,
        order_target: pool.target_id(record, c.order_target_unit_ptr_offset),
        order_target_x: i16_at(record, c.order_target_position_x_offset),
        order_target_y: i16_at(record, c.order_target_position_y_offset),
        secondary_order,
        raw_completed: has(CUNIT_STATUS_COMPLETED),
        requires_detection: has(CUNIT_STATUS_REQUIRES_DETECTION),
        detected_by: u32_at(record, c.detection_player_flags_offset),
        completed: flag(is_bwapi_completed(status & CUNIT_STATUS_COMPLETED != 0, order)),
        burrowed: has(CUNIT_STATUS_BURROWED),
        cloaked: flag(status & CUNIT_STATUS_CLOAKED != 0 && status & CUNIT_STATUS_BURROWED == 0),
        in_air: has(CUNIT_STATUS_IN_AIR),
        hallucination: has(CUNIT_STATUS_HALLUCINATION),
        interruptible: flag(status & CUNIT_STATUS_CANNOT_RECEIVE_ORDERS == 0),
        powered: flag(status & CUNIT_STATUS_PROTOSS_UNPOWERED == 0),
        invincible: has(CUNIT_STATUS_INVINCIBLE),
        loaded,
        transport,
        addon: addon_id(pool, record),
        hatchery: hatchery_id(pool, record),
        build_type: production.build_type.unwrap_or(if production.build_type_known { unit_type::NONE } else { u16::UNKNOWN }),
        remaining_build_frames: production.remaining_build_frames.unwrap_or(u32::UNKNOWN),
        researching: flag(production.researching),
        upgrading: flag(production.upgrading),
        spider_mines: if unit_class::lays_spider_mines(unit_type) { record[c.vulture_spider_mine_count_offset] } else { 0 },
        lockdown_timer: record[c.lockdown_timer_offset],
        maelstrom_timer: record[c.maelstrom_timer_offset],
        stasis_timer: record[c.stasis_timer_offset],
        irradiate_timer: record[c.irradiate_timer_offset],
        plague_timer: record[c.plague_timer_offset],
        ensnare_timer: record[c.ensnare_timer_offset],
        defense_matrix_timer: record[c.defense_matrix_timer_offset],
        remove_timer: u16_at(record, c.remove_timer_offset),
        rally_x: rally.0,
        rally_y: rally.1,
        rally_unit: rally.2,
        gas_building: gas_building_id(pool, record),
        larva_frames: larva_regeneration_frames(pool, record, unit_type),
        remaining_train_frames: training.remaining.unwrap_or(u32::UNKNOWN),
        train_queue_0: training.queue[0],
        train_queue_1: training.queue[1],
        train_queue_2: training.queue[2],
        train_queue_3: training.queue[3],
        train_queue_4: training.queue[4],
        tech: if production.researching { record[c.research_tech_type_offset] } else { CUNIT_TECH_TYPE_NONE },
        remaining_research_frames: if production.researching { production.remaining_frames } else { 0 },
        upgrade: if production.upgrading { record[c.upgrade_type_offset] } else { CUNIT_UPGRADE_TYPE_NONE },
        remaining_upgrade_frames: if production.upgrading { production.remaining_frames } else { 0 },
        build_unit: pool.target_id(record, c.build_unit_ptr_offset),
        move_target: pool.target_id(record, c.move_target_unit_ptr_offset),
        move_target_x: i16_at(record, c.move_target_position_x_offset),
        move_target_y: i16_at(record, c.move_target_position_y_offset),
        sub_unit: pool.target_id(record, c.sub_unit_ptr_offset),
        carrier: carrier_id(pool, record, unit_type),
        nydus_exit: nydus_exit_id(pool, record),
        power_up: power_up_id(pool, record),
        order_timer: u16::from(record[c.order_timer_offset]),
        stim_timer: record[c.stim_timer_offset],
        storm_timer: record[c.storm_timer_offset],
        defense_matrix_damage: u16_at(record, c.defense_matrix_damage_offset),
        ground_cooldown: record[c.ground_weapon_cooldown_offset],
        air_cooldown: record[c.air_weapon_cooldown_offset],
        spell_cooldown: record[c.spell_cooldown_offset],
        kill_count: u16::from(record[c.kill_count_offset]),
        acid_spores: record[c.acid_spore_count_offset],
        scarabs,
        interceptors,
        resource_group: resource_group(record, c, unit_type),
        carry: if is_worker(unit_type) {
            match record[c.worker_resource_type_offset] {
                kind @ 0..=2 => kind,
                _ => u8::UNKNOWN,
            }
        } else {
            0
        },
        last_attacker: record[c.last_attacking_player_id_offset],
        recently_attacked: flag(record[c.last_event_color_offset] == CUNIT_LAST_EVENT_COLOR_UNDER_ATTACK && record[c.last_event_timer_offset] != 0),
        button_set: u16_at(record, c.button_set_id_offset),
        being_healed: flag(record[c.is_being_healed_offset] != 0),
        gathering: flag(is_worker(unit_type) && status & CUNIT_STATUS_IS_GATHERING != 0),
        being_gathered: being_gathered(pool, record, unit_type),
        blind: flag(record[c.is_blind_offset] != 0),
        parasited: flag(record[c.parasite_flags_offset] != 0),
        has_nuke: flag(unit_type == unit_type::NUCLEAR_SILO && record[c.silo_nuke_ready_offset] != 0),
        stuck: flag(record[c.movement_state_offset] == CUNIT_MOVEMENT_STATE_MOVE_TO_LEGAL),
        moving: flag(movement_flags & (CUNIT_MOVEMENT_FLAG_MOVING | CUNIT_MOVEMENT_FLAG_ACCELERATING) != 0),
        accelerating: flag(movement_flags & CUNIT_MOVEMENT_FLAG_ACCELERATING != 0),
        braking: flag(movement_flags & CUNIT_MOVEMENT_FLAG_BRAKING != 0),
        facing: u16::from(record[c.current_direction_1_offset]),
        velocity_x: i32_at(record, c.velocity_x_offset),
        velocity_y: i32_at(record, c.velocity_y_offset),
        movement_waypoint_x: i16_at(record, c.next_movement_waypoint_x_offset),
        movement_waypoint_y: i16_at(record, c.next_movement_waypoint_y_offset),
        target_waypoint_x: i16_at(record, c.next_target_waypoint_x_offset),
        target_waypoint_y: i16_at(record, c.next_target_waypoint_y_offset),
        flingy: u16_at(record, c.flingy_id_offset),
        flingy_movement: record[c.flingy_movement_type_offset],
        turn_radius: record[c.turn_radius_offset],
        halt_x: i32_at(record, c.halt_position_x_offset),
        halt_y: i32_at(record, c.halt_position_y_offset),
        top_speed: u32_at(record, c.flingy_top_speed_offset),
        acceleration: u16_at(record, c.flingy_acceleration_offset),
        ai_flags: record[c.ai_action_flags_offset],
        user_flags: record[c.user_action_flags_offset],
        carry_count: if is_worker(unit_type) { record[c.worker_resource_carry_count_offset] } else { 0 },
    }
}

fn being_gathered<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], unit_type: u16) -> u8 {
    let c = pool.cunit_layout();
    if !unit_class::is_resource_container(unit_type) {
        return flag(false);
    }
    match read_pointer(record, c.resource_next_gatherer_ptr_offset, pool.width()) {
        Some(next) => flag(record[c.resource_gather_queue_count_offset] != 0 || next != 0),
        None => u8::UNKNOWN,
    }
}

fn rally<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8]) -> (i16, i16, u64) {
    let c = pool.cunit_layout();
    if !unit_class::produces_units(u16_at(record, c.type_offset)) {
        return (i16::UNKNOWN, i16::UNKNOWN, 0);
    }
    (i16_at(record, c.rally_position_x_offset), i16_at(record, c.rally_position_y_offset), pool.target_id(record, c.rally_unit_ptr_offset))
}

fn gas_building_id<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8]) -> u64 {
    let c = pool.cunit_layout();
    if !is_worker(u16_at(record, c.type_offset)) || !is_gas_worker_order(record[c.order_offset]) {
        return 0;
    }
    match pool.target_slot(record, c.gas_resource_ptr_offset) {
        Some(slot)
            if pool.is_live(slot)
                && pool.record(slot)[c.owner_offset] == record[c.owner_offset]
                && unit_class::is_gas_building(u16_at(pool.record(slot), c.type_offset)) =>
        {
            pool.id(slot)
        }
        _ => 0,
    }
}

/// BWAPI publishes this for every Hatchery, Lair and Hive in any state.
fn larva_regeneration_frames<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], unit_type: u16) -> u32 {
    let c = pool.cunit_layout();
    if !unit_class::is_hatchery_family(unit_type) {
        return 0;
    }
    u32::from(record[c.larva_timer_offset]) * HATCHERY_LARVA_TIMER_FRAMES
        + ((u32::from(record[c.order_queue_timer_offset]) + HATCHERY_LARVA_TIMER_FRAMES - 1) % HATCHERY_LARVA_TIMER_FRAMES)
}

/// (loaded flag, transport id) as BWAPI: a fighter's transport is its parent while docked or carried, any other unit's its connected unit while carried.
fn loaded_transport<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], unit_type: u16, status: u32) -> (u8, u64) {
    let c = pool.cunit_layout();
    let carried = status & (CUNIT_STATUS_IN_BUILDING | CUNIT_STATUS_IN_TRANSPORT) != 0;
    let field = if matches!(unit_type, unit_type::INTERCEPTOR | unit_type::SCARAB | unit_type::SPIDER_MINE) {
        if record[c.hangar_launched_offset] != 0 && !carried {
            return (flag(false), 0);
        }
        c.hangar_in_head_ptr_offset
    } else if carried {
        c.connected_unit_ptr_offset
    } else {
        return (flag(false), 0);
    };
    match pool.target_id(record, field) {
        0 => (flag(false), 0),
        u64::UNKNOWN => (u8::UNKNOWN, u64::UNKNOWN),
        transport => (flag(true), transport),
    }
}

fn addon_id<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8]) -> u64 {
    let c = pool.cunit_layout();
    if !unit_class::is_building(u16_at(record, c.type_offset)) {
        return 0;
    }
    [c.build_unit_ptr_offset, c.building_addon_ptr_offset]
        .into_iter()
        .find_map(|field| {
            let slot = pool.target_slot(record, field)?;
            (pool.is_live(slot) && unit_class::is_addon(u16_at(pool.record(slot), c.type_offset))).then(|| pool.id(slot))
        })
        .unwrap_or(0)
}

fn hatchery_id<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8]) -> u64 {
    if u16_at(record, pool.cunit_layout().type_offset) != unit_type::LARVA {
        return 0;
    }
    pool.target_id(record, pool.cunit_layout().connected_unit_ptr_offset)
}

/// BWAPI exposes the carrier of interceptors only.
fn carrier_id<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], unit_type: u16) -> u64 {
    if unit_type == unit_type::INTERCEPTOR {
        pool.target_id(record, pool.cunit_layout().hangar_in_head_ptr_offset)
    } else {
        0
    }
}

fn nydus_exit_id<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8]) -> u64 {
    let c = pool.cunit_layout();
    if u16_at(record, c.type_offset) != unit_type::NYDUS_CANAL {
        return 0;
    }
    match pool.target_slot(record, c.resource_amount_offset) {
        Some(slot) if pool.is_live(slot) && u16_at(pool.record(slot), c.type_offset) == unit_type::NYDUS_CANAL => pool.id(slot),
        _ => 0,
    }
}

/// The flag or mineral chunk a worker carries.
fn power_up_id<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8]) -> u64 {
    match pool.target_slot(record, pool.cunit_layout().worker_power_up_ptr_offset) {
        Some(slot) if pool.is_live(slot) => pool.id(slot),
        _ => 0,
    }
}

fn resource_group(record: &[u8], c: &CunitLayout, unit_type: u16) -> u8 {
    if unit_class::is_resource_container(unit_type) {
        record[c.resource_group_offset]
    } else {
        0
    }
}

/// (scarabs, interceptors): a Reaver's scarabs are its docked count, a Carrier's interceptors the docked and launched.
fn hangar_counts(record: &[u8], c: &CunitLayout, unit_type: u16) -> (u8, u8) {
    let (docked, launched) = (record[c.hangar_in_count_offset], record[c.hangar_out_count_offset]);
    if unit_class::is_reaver(unit_type) {
        (docked, 0)
    } else if unit_class::is_carrier(unit_type) {
        (0, docked.saturating_add(launched))
    } else {
        (0, 0)
    }
}

struct Production {
    build_type: Option<u16>,
    build_type_known: bool,
    remaining_build_frames: Option<u32>,
    researching: bool,
    upgrading: bool,
    remaining_frames: u32,
}

/// The build type follows the order, not the unit type.
fn production<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], build_child: Option<usize>) -> Production {
    let c = pool.cunit_layout();
    let unit_type = u16_at(record, c.type_offset);
    let order = record[c.order_offset];
    let status = u32_at(record, c.status_flags_offset);
    let is_completed = is_bwapi_completed(status & CUNIT_STATUS_COMPLETED != 0, order);
    let active_entry = u16_at(record, c.build_queue_type_offset + usize::from(record[c.build_queue_slot_offset]) % CUNIT_BUILD_QUEUE_SLOTS * 2);
    let (build_type, build_type_known) = match order {
        CUNIT_ORDER_INCOMPLETE_BUILDING | CUNIT_ORDER_INCOMPLETE_WARPING => (Some(unit_type), true),
        CUNIT_ORDER_CONSTRUCTING_BUILDING => match build_child {
            Some(child) => (Some(u16_at(pool.record(child), c.type_offset)), true),
            None => (None, read_pointer(record, c.build_unit_ptr_offset, pool.width()) == Some(0)),
        },
        CUNIT_ORDER_INCOMPLETE_MORPHING if active_entry == unit_type::NONE => (Some(unit_type), true),
        CUNIT_ORDER_INCOMPLETE_MORPHING
        | CUNIT_ORDER_PLACE_BUILDING
        | CUNIT_ORDER_PLACE_PROTOSS_BUILDING
        | CUNIT_ORDER_ZERG_UNIT_MORPH
        | CUNIT_ORDER_ZERG_BUILDING_MORPH
        | CUNIT_ORDER_DRONE_LAND => {
            if active_entry > unit_type::NONE {
                (None, false)
            } else {
                (Some(active_entry), true)
            }
        }
        _ => (None, true),
    };
    let remaining_build_frames = if is_completed {
        Some(0)
    } else if !is_morph_order(order) || build_type.is_some_and(|build_type| build_type < unit_type::NONE) {
        Some(u32::from(u16_at(record, c.build_unit_remaining_time_offset)))
    } else {
        build_type_known.then_some(0)
    };
    Production {
        build_type,
        build_type_known,
        remaining_build_frames,
        researching: order == CUNIT_ORDER_RESEARCH,
        upgrading: order == CUNIT_ORDER_UPGRADE,
        remaining_frames: u32::from(u16_at(record, c.production_remaining_time_offset)),
    }
}

struct Training {
    queue: [u16; CUNIT_BUILD_QUEUE_SLOTS],
    remaining: Option<u32>,
}

fn training<const BUILD: usize>(pool: &Pool<BUILD>, record: &[u8], build_child: Option<usize>) -> Training {
    let c = pool.cunit_layout();
    let remaining = match build_child {
        Some(child) => Some(u32::from(u16_at(pool.record(child), c.build_unit_remaining_time_offset))),
        None => (read_pointer(record, c.build_unit_ptr_offset, pool.width()) == Some(0)).then_some(0),
    };
    let mut queue = [unit_type::NONE; CUNIT_BUILD_QUEUE_SLOTS];
    if u16_at(record, c.type_offset) == unit_type::NUCLEAR_SILO && record[c.secondary_order_offset] == CUNIT_ORDER_TRAIN {
        queue[0] = unit_type::NUCLEAR_MISSILE;
        return Training { queue, remaining };
    }
    let active = usize::from(record[c.build_queue_slot_offset]) % CUNIT_BUILD_QUEUE_SLOTS;
    for (index, slot) in queue.iter_mut().enumerate() {
        let queued = u16_at(record, c.build_queue_type_offset + (active + index) % CUNIT_BUILD_QUEUE_SLOTS * 2);
        if queued == unit_type::NONE {
            break;
        }
        if queued > unit_type::NONE {
            return Training { queue: [u16::UNKNOWN; CUNIT_BUILD_QUEUE_SLOTS], remaining };
        }
        *slot = queued;
    }
    Training { queue, remaining }
}
