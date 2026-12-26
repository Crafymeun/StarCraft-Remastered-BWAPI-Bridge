use bwrapi_layout::{read_pointer, FOG_SPRITE_CAPACITY};

use super::sprites::{placement, SpritePools};
use super::u16_at;
use crate::engine::Target;
use crate::tables::*;

/// The game's fog sprite records, lent in place or copied once into `buffer`.
fn array<'a>(target: &'a Target, capacity: usize, base: usize, buffer: &'a mut Vec<u8>) -> Option<&'a [u8]> {
    let len = capacity * target.layout.fog_sprites.record_bytes;
    if let Some(raw) = target.borrow(base, len) {
        return Some(raw);
    }
    buffer.resize(len, 0);
    target.read(base, buffer).ok()?;
    Some(buffer)
}

/// The record indexes of the active list in list order; `None` when the list breaks (a torn read).
fn active(target: &Target, base: usize, capacity: usize, array: &[u8]) -> Option<([u16; FOG_SPRITE_CAPACITY], usize)> {
    let fog = &target.layout.fog_sprites;
    let width = target.layout.pointer_bytes;
    let mut indexes = [0; FOG_SPRITE_CAPACITY];
    let (head, tail) = (target.module_word(fog.head_rva)?, target.module_word(fog.tail_rva)?);
    if head == 0 || tail == 0 {
        return (head == 0 && tail == 0).then_some((indexes, 0));
    }
    let (mut previous, mut current, mut len) = (0, head, 0);
    loop {
        if len == capacity {
            return None;
        }
        let offset = current.checked_sub(base).filter(|offset| offset % fog.record_bytes == 0)?;
        let index = offset / fog.record_bytes;
        let record = array.get(offset..)?.get(..fog.record_bytes).filter(|_| index < capacity)?;
        let next = read_pointer(record, fog.next_offset, width)?;
        if read_pointer(record, fog.prev_offset, width)? != previous {
            return None;
        }
        indexes[len] = index as u16;
        len += 1;
        if current == tail {
            return (next == 0).then_some((indexes, len));
        }
        if next == 0 {
            return None;
        }
        (previous, current) = (current, next);
    }
}

/// One `FogSprites` row per active record, in list order. False when the list does not validate.
pub(super) fn read(target: &Target, pools: &SpritePools, buffer: &mut Vec<u8>, table: &mut FogSprites) -> bool {
    let layout = target.layout;
    let fog = &layout.fog_sprites;
    let Some(base) = target.module_pointer(fog.array_pointer_rva) else { return false };
    let Some(capacity) = target.module_u32(fog.capacity_rva).map(|capacity| (capacity as usize).min(FOG_SPRITE_CAPACITY)) else { return false };
    let Some(array) = array(target, capacity, base, buffer) else { return false };
    let Some((indexes, len)) = active(target, base, capacity, array) else { return false };
    for &index in &indexes[..len] {
        let record = &array[usize::from(index) * fog.record_bytes..][..fog.record_bytes];
        let sprite = read_pointer(record, fog.sprite_ptr_offset, layout.pointer_bytes).and_then(|pointer| pools.sprites.record(pointer));
        let mut row = FogSpriteRow::UNKNOWN;
        row.unit_type = u16_at(record, fog.unit_type_offset);
        row.sprite = 0;
        if let Some((slot, sprite_record)) = sprite {
            let placed = placement(layout, &pools.images, sprite_record);
            (row.sprite, row.player, row.x, row.y) = (slot as u32 + 1, placed.player, placed.x, placed.y);
        }
        table.push(row);
    }
    true
}
