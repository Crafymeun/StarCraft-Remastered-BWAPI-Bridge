use bwrapi_layout::{read_pointer, Layout};

use super::{i16_at, u16_at};
use crate::columns::{Cell, Table};
use crate::engine::{State, Target};
use crate::tables::*;

const POOL_LIMIT: usize = 1 << 16;

/// Rows are built in batches that stay in the L1 cache, then each column takes a batch in one pass.
const BATCH: usize = 64;

pub(super) struct Records<'a> {
    base: usize,
    record_bytes: usize,
    raw: &'a [u8],
}

impl Records<'_> {
    pub(super) fn record(&self, pointer: usize) -> Option<(usize, &[u8])> {
        let at = pointer.checked_sub(self.base)?;
        (at % self.record_bytes == 0).then_some(())?;
        let index = at / self.record_bytes;
        Some((index, self.raw.get(at..at + self.record_bytes)?))
    }
}

/// The sprite and image pools as the game holds them, lent in place or copied once into the buffers.
pub(super) struct SpritePools<'a> {
    pub(super) sprites: Records<'a>,
    pub(super) images: Records<'a>,
}

fn read_pool<'a>(target: &'a Target, pointer_rva: usize, capacity_rva: usize, record_bytes: usize, buffer: &'a mut Vec<u8>) -> Option<Records<'a>> {
    let base = target.module_pointer(pointer_rva)?;
    let capacity = target.module_u32(capacity_rva)? as usize;
    if capacity > POOL_LIMIT {
        return None;
    }
    let len = capacity * record_bytes;
    if let Some(raw) = target.borrow(base, len) {
        return Some(Records { base, record_bytes, raw });
    }
    buffer.resize(len, 0);
    target.read(base, buffer).ok()?;
    Some(Records { base, record_bytes, raw: buffer })
}

impl<'a> SpritePools<'a> {
    pub(super) fn read(target: &'a Target, sprite_buffer: &'a mut Vec<u8>, image_buffer: &'a mut Vec<u8>) -> Option<Self> {
        let pools = &target.layout.sprite_pools;
        Some(Self {
            sprites: read_pool(target, pools.sprites, pools.sprite_capacity, pools.sprite_bytes, sprite_buffer)?,
            images: read_pool(target, pools.images, pools.image_capacity, pools.image_bytes, image_buffer)?,
        })
    }
}

/// A sprite's owner and the map position and id of its main image, read from the sprite's pool record.
pub(super) struct Placement {
    pub(super) player: u8,
    pub(super) x: i16,
    pub(super) y: i16,
    pub(super) main_image: u32,
}

pub(super) fn placement(layout: &Layout, images: &Records, record: &[u8]) -> Placement {
    let (cs, ci) = (&layout.csprite, &layout.cimage);
    let main = read_pointer(record, cs.main_image_ptr_offset, layout.pointer_bytes).and_then(|pointer| images.record(pointer));
    let (x, y) = main.map_or((i16::UNKNOWN, i16::UNKNOWN), |(_, image)| (i16_at(image, ci.map_x_offset), i16_at(image, ci.map_y_offset)));
    Placement { player: record[cs.player_offset], x, y, main_image: main.map_or(0, |(image, _)| image as u32 + 1) }
}

pub(super) fn read(target: &Target, pools: &SpritePools, state: &mut State, sources: u64, frame: &mut crate::Frame) -> bool {
    let layout = target.layout;
    let row_heads = layout.sprite_pools.rows;
    let width = layout.pointer_bytes;
    let (want_sprites, want_images) = (sources & source::SPRITES != 0, sources & source::IMAGES != 0);
    state.sprite_heads.resize(row_heads * width, 0);
    if target.read_module(layout.sprite_pools.row_heads, &mut state.sprite_heads).is_err() {
        return false;
    }
    let (sprites, images) = (&pools.sprites, &pools.images);
    let (cs, ci) = (&layout.csprite, &layout.cimage);
    let sprite_count = sprites.raw.len() / sprites.record_bytes;
    let image_count = images.raw.len() / images.record_bytes;
    state.sprite_seen.clear();
    state.sprite_seen.resize(sprite_count + image_count, false);
    let seen = &mut state.sprite_seen;
    frame.sprites.reserve_rows(if want_sprites { sprite_count } else { 0 });
    frame.images.reserve_rows(if want_images { image_count } else { 0 });
    let mut sprite_rows = [SpriteRow::UNKNOWN; BATCH];
    let mut image_rows = [ImageRow::UNKNOWN; BATCH];
    let (mut sprite_len, mut image_len) = (0, 0);
    for row in 0..row_heads {
        let mut next = read_pointer(&state.sprite_heads, row * width, width).unwrap_or(0);
        while next != 0 {
            let Some((index, record)) = sprites.record(next) else { break };
            if std::mem::replace(&mut seen[index], true) {
                break;
            }
            let id = index as u32 + 1;
            if want_sprites {
                let placed = placement(layout, images, record);
                sprite_rows[sprite_len] = SpriteRow {
                    id,
                    sprite_type: u16_at(record, cs.sprite_id_offset),
                    player: placed.player,
                    visible_to: u16::from(record[cs.visibility_flags_offset]),
                    elevation: record[cs.elevation_offset],
                    flags: record[cs.flags_offset],
                    x: placed.x,
                    y: placed.y,
                    main_image: placed.main_image,
                };
                sprite_len += 1;
                if sprite_len == BATCH {
                    frame.sprites.extend(&sprite_rows);
                    sprite_len = 0;
                }
            }
            if want_images {
                let mut chain = read_pointer(record, cs.first_image_ptr_offset, width).unwrap_or(0);
                while let Some((image_index, image)) = images.record(chain) {
                    if std::mem::replace(&mut seen[sprite_count + image_index], true) {
                        break;
                    }
                    image_rows[image_len] = ImageRow {
                        id: image_index as u32 + 1,
                        sprite: id,
                        image_type: u16_at(image, ci.image_id_offset),
                        draw_function: image[ci.draw_function_offset],
                        direction: image[ci.direction_offset],
                        flags: u16_at(image, ci.flags_offset),
                        offset_x: i16::from(image[ci.offset_x_offset] as i8),
                        offset_y: i16::from(image[ci.offset_y_offset] as i8),
                        animation: image[ci.animation_offset],
                        wait: image[ci.wait_offset],
                        frame_set: u16_at(image, ci.frame_set_offset),
                        frame: u16_at(image, ci.frame_offset),
                        x: i16_at(image, ci.map_x_offset),
                        y: i16_at(image, ci.map_y_offset),
                    };
                    image_len += 1;
                    if image_len == BATCH {
                        frame.images.extend(&image_rows);
                        image_len = 0;
                    }
                    chain = read_pointer(image, ci.next_offset, width).unwrap_or(0);
                }
            }
            next = read_pointer(record, cs.next_offset, width).unwrap_or(0);
        }
    }
    frame.sprites.extend(&sprite_rows[..sprite_len]);
    frame.images.extend(&image_rows[..image_len]);
    true
}
