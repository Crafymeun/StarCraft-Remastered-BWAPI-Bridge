use bwrapi_layout::{read_pointer, Layout};

use super::pool::Pool;
use super::sprites::SpritePools;
use super::{i16_at, u16_at};
use crate::columns::Table;
use crate::tables::*;

/// Rows are built in batches that stay in the L1 cache, then each column takes a batch in one pass.
const BATCH: usize = 64;

pub(super) fn render(layout: &Layout, pool: &Pool, pools: Option<&SpritePools>, table: &mut Render) {
    table.reserve_rows(pool.live.len());
    let mut rows = [RenderRow::UNKNOWN; BATCH];
    for batch in pool.live.chunks(BATCH) {
        for (row, &slot) in rows.iter_mut().zip(batch) {
            *row = render_row(layout, pool, pools, slot as usize);
        }
        table.extend(&rows[..batch.len()]);
    }
}

/// The sprite's own position field is encoded in SCR, so the read chain is
/// CUnit -> CSprite -> CImage, and the image's parent link must name the sprite.
fn render_row(layout: &Layout, pool: &Pool, pools: Option<&SpritePools>, slot: usize) -> RenderRow {
    let mut row = RenderRow { unit: pool.id(slot), ..RenderRow::UNKNOWN };
    let width = pool.pointer_bytes;
    let Some(pools) = pools else { return row };
    let Some(pointer) = read_pointer(pool.record(slot), pool.cunit.sprite_ptr_offset, width) else { return row };
    let Some((index, sprite)) = pools.sprites.record(pointer) else { return row };
    let (cs, ci) = (&layout.csprite, &layout.cimage);
    row.sprite = index as u32 + 1;
    row.visible_to = u16::from(sprite[cs.visibility_flags_offset]);
    let Some((_, image)) = read_pointer(sprite, cs.main_image_ptr_offset, width).and_then(|image| pools.images.record(image)) else {
        return row;
    };
    if read_pointer(image, ci.parent_sprite_ptr_offset, width) != Some(pointer) {
        return row;
    }
    row.x = i16_at(image, ci.map_x_offset);
    row.y = i16_at(image, ci.map_y_offset);
    row.animation = image[ci.animation_offset];
    row.frame_set = u16_at(image, ci.frame_set_offset);
    row
}
