use bwrapi_layout::read_pointer;

use super::pool::{Pool, MAX_PLAYER};
use super::{i16_at, i32_at, u16_at};
use crate::columns::Cell;
use crate::decode::bullet::*;
use crate::engine::Target;
use crate::tables::*;

pub(super) fn read(target: &Target, buffer: &mut Vec<u8>) -> bool {
    let layout = &target.layout.bullet;
    buffer.resize(layout.root_block_bytes + layout.capacity * layout.record_bytes, 0);
    let (root, pool) = buffer.split_at_mut(layout.root_block_bytes);
    if target.read_module(layout.root_block_module_offset, root).is_err() {
        return false;
    }
    match bullet_root_identity(target.layout, root) {
        Some(identity) => target.read(identity.pool_base, pool).is_ok(),
        None => false,
    }
}

/// Ids are slot + 1; `visible_to` is the bullet sprite's visibility flag byte. False when the active list does not validate.
pub(super) fn bullets(target: &Target, buffer: &[u8], units: Option<&Pool>, table: &mut Bullets) -> bool {
    let layout = &target.layout.bullet;
    let (root, pool) = buffer.split_at(layout.root_block_bytes);
    let Some(active) = active_bullet_slots(target.layout, root, pool) else { return false };
    for slot in active.iter() {
        let record = &pool[slot * layout.record_bytes..][..layout.record_bytes];
        let relation = |field: usize| units.map_or(u64::UNKNOWN, |units| units.target_id(record, field));
        let source = relation(layout.source_unit_ptr_offset);
        let sprite = read_pointer(record, layout.sprite_ptr_offset, target.layout.pointer_bytes).unwrap_or(0);
        let mut visibility = [0];
        let visible = sprite != 0
            && sprite.checked_add(target.layout.csprite.visibility_flags_offset).is_some_and(|at| target.read(at, &mut visibility).is_ok());
        table.push(BulletRow {
            id: slot as u64 + 1,
            bullet_type: u16_at(record, layout.type_offset),
            owner: match record[layout.source_player_offset] {
                player if source != 0 && player <= MAX_PLAYER => player,
                _ => u8::UNKNOWN,
            },
            x: i16_at(record, layout.position_x_offset),
            y: i16_at(record, layout.position_y_offset),
            source,
            target: relation(layout.target_unit_ptr_offset),
            remove_timer: record[layout.remove_timer_offset],
            visible_to: if visible { u32::from(visibility[0]) } else { u32::UNKNOWN },
            target_x: i16_at(record, layout.target_position_x_offset),
            target_y: i16_at(record, layout.target_position_y_offset),
            velocity_x: i32_at(record, layout.velocity_x_offset),
            velocity_y: i32_at(record, layout.velocity_y_offset),
            direction: record[layout.velocity_direction_offset],
            weapon: record[layout.weapon_offset],
        });
    }
    true
}
