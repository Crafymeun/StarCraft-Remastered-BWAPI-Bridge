use bwrapi_layout::bwgame::{BWGAME_PLAYER_COUNT, SELECTION_SLOTS};
use bwrapi_layout::{read_pointer, Layout};

use super::pool::Pool;
use super::{i16_at, u16_at};
use crate::engine::Target;
use crate::tables::*;

const NODE_MAX: usize = 0x40;
const _: () = assert!(Layout::X64.corder.read_bytes <= NODE_MAX && Layout::X86.corder.read_bytes <= NODE_MAX);

pub(super) fn selection(target: &Target, pool: &Pool, table: &mut Selection) -> bool {
    let width = target.layout.pointer_bytes;
    let mut raw = [0; SELECTION_SLOTS * 8];
    let raw = &mut raw[..SELECTION_SLOTS * width];
    if target.read_module(target.layout.selection.ui_table, raw).is_err() {
        return false;
    }
    for slot in 0..SELECTION_SLOTS {
        match read_pointer(raw, slot * width, width) {
            Some(0) | None => {}
            Some(pointer) => table.push(SelectionRow { unit: pool.pointer_id(pointer) }),
        }
    }
    true
}

pub(super) fn player_selections(target: &Target, pool: &Pool, table: &mut PlayerSelections) -> bool {
    let width = target.layout.pointer_bytes;
    let mut raw = [0; BWGAME_PLAYER_COUNT * SELECTION_SLOTS * 8];
    let raw = &mut raw[..BWGAME_PLAYER_COUNT * SELECTION_SLOTS * width];
    if target.read_module(target.layout.selection.player_selections, raw).is_err() {
        return false;
    }
    for (at, pointer) in raw.chunks_exact(width).enumerate() {
        if let Some(pointer) = read_pointer(pointer, 0, width).filter(|pointer| *pointer != 0) {
            table.push(PlayerSelectionRow { player: (at / SELECTION_SLOTS) as u8, unit: pool.pointer_id(pointer) });
        }
    }
    true
}

/// The list can hold more nodes than the queue count; only the counted ones are orders.
pub(super) fn orders(target: &Target, pool: &Pool, table: &mut Orders) {
    let c = pool.cunit;
    let corder = &target.layout.corder;
    let width = target.layout.pointer_bytes;
    let mut node = [0; NODE_MAX];
    let node = &mut node[..corder.read_bytes];
    for slot in pool.live_slots() {
        let record = pool.record(slot);
        let (Some(mut at), Some(tail)) =
            (read_pointer(record, c.order_queue_head_offset, width), read_pointer(record, c.order_queue_tail_offset, width))
        else {
            continue;
        };
        let unit = pool.id(slot);
        let count = usize::from(record[c.order_queue_count_offset]);
        let mut index = 0;
        while at != 0 && index < count && target.read(at, node).is_ok() {
            table.push(OrderRow {
                unit,
                index: index as u8,
                order: node[corder.order_offset],
                unit_type: u16_at(node, corder.unit_type_offset),
                x: i16_at(node, corder.target_x_offset),
                y: i16_at(node, corder.target_y_offset),
                target: read_pointer(node, corder.target_unit_ptr_offset, width).map_or(0, |pointer| pool.pointer_id(pointer)),
            });
            if at == tail {
                break;
            }
            at = read_pointer(node, corder.next_offset, width).unwrap_or(0);
            index += 1;
        }
    }
}
