//! The game keeps a picture of a building or resource that left the player's sight: a copy of the unit's sprite and
//! images, drawn under the fog until the place is seen again, and a record of it in a list. This module leaves such a
//! picture of a unit the way the game does: the copy comes out of the game's free sprite and image records, stands in
//! the unit's map row with every player's sight bit set and its image scripts at rest, and it and its record go behind
//! the first of their lists.

use std::iter::successors;
use std::mem::size_of;

use bwrapi_layout::Layout;

unsafe fn word(address: usize) -> usize {
    unsafe { std::ptr::read_volatile(address as *const usize) }
}

unsafe fn set_word(address: usize, value: usize) {
    unsafe { std::ptr::write_volatile(address as *mut usize, value) }
}

unsafe fn short(address: usize) -> u16 {
    unsafe { std::ptr::read_unaligned(address as *const u16) }
}

/// One of the game's doubly linked lists: where it keeps its first and last record, and where a record keeps its
/// neighbors.
#[derive(Clone, Copy)]
struct List {
    first: usize,
    last: usize,
    previous: usize,
    next: usize,
}

impl List {
    unsafe fn records(self) -> impl Iterator<Item = usize> {
        let following = move |address: usize| Some(unsafe { word(address) }).filter(|record| *record != 0);
        successors(following(self.first), move |record| following(record + self.next))
    }

    unsafe fn take(self) -> usize {
        unsafe {
            let record = word(self.first);
            let next = word(record + self.next);
            set_word(self.first, next);
            set_word(if next == 0 { self.last } else { next + self.previous }, 0);
            record
        }
    }

    unsafe fn add_behind_first(self, record: usize) {
        unsafe {
            let first = word(self.first);
            if first == 0 {
                return self.append(record);
            }
            let next = word(first + self.next);
            set_word(record + self.previous, first);
            set_word(record + self.next, next);
            set_word(first + self.next, record);
            set_word(if next == 0 { self.last } else { next + self.previous }, record);
        }
    }

    unsafe fn append(self, record: usize) {
        unsafe {
            let last = word(self.last);
            set_word(record + self.previous, last);
            set_word(record + self.next, 0);
            set_word(if last == 0 { self.first } else { last + self.next }, record);
            set_word(self.last, record);
        }
    }
}

/// Leaves the picture of the unit record at `unit` on the screen that shows the sight of the players in `seen`.
/// `Some(false)` when the screen shows the unit now, when the unit has no picture, and when the game keeps one at its
/// place already; `None` when the game has no free record left for it.
pub(crate) unsafe fn leave(module: usize, layout: &Layout, unit: usize, seen: u8) -> Option<bool> {
    let (pools, fog, sprites, images) = (&layout.sprite_pools, &layout.fog_sprites, &layout.csprite, &layout.cimage);
    let pointer = size_of::<usize>();
    unsafe {
        let main_image = |sprite: usize| if sprite == 0 { 0 } else { word(sprite + sprites.main_image_ptr_offset) };
        let source = word(unit + layout.cunit.sprite_ptr_offset);
        let main = main_image(source);
        if main == 0 || std::ptr::read((source + sprites.visibility_flags_offset) as *const u8) & seen != 0 {
            return Some(false);
        }
        let unit_type = short(unit + layout.cunit.type_offset);
        let place = |sprite: usize| {
            let image = main_image(sprite);
            (image != 0).then(|| [images.image_id_offset, images.map_x_offset, images.map_y_offset].map(|offset| short(image + offset)))
        };
        let kept = List { first: module + fog.head_rva, last: module + fog.tail_rva, previous: fog.prev_offset, next: fog.next_offset };
        let stands = place(source);
        if kept.records().any(|record| short(record + fog.unit_type_offset) == unit_type && place(word(record + fog.sprite_ptr_offset)) == stands) {
            return Some(false);
        }
        let first_of_row =
            successors(Some(source), |sprite| Some(word(sprite + sprites.prev_offset)).filter(|previous| *previous != 0)).last().unwrap_or(source);
        let Some(row) = (0..pools.rows).find(|row| word(module + pools.row_heads + row * pointer) == first_of_row) else { return Some(false) };
        let row = List {
            first: module + pools.row_heads + row * pointer,
            last: module + pools.row_tails + row * pointer,
            previous: sprites.prev_offset,
            next: sprites.next_offset,
        };
        let pictures = |sprite: usize| List {
            first: sprite + sprites.first_image_ptr_offset,
            last: sprite + sprites.last_image_ptr_offset,
            previous: images.prev_offset,
            next: images.next_offset,
        };
        let free = |first: usize, previous: usize, next: usize| List { first: module + first, last: module + first + pointer, previous, next };
        let free_records =
            List { first: module + fog.free_head_rva, last: module + fog.free_tail_rva, previous: fog.prev_offset, next: fog.next_offset };
        let free_sprites = free(pools.free_sprites, sprites.prev_offset, sprites.next_offset);
        let free_images = free(pools.free_images, images.prev_offset, images.next_offset);
        let copied: Vec<usize> = pictures(source).records().collect();
        if word(free_records.first) == 0 || word(free_sprites.first) == 0 || free_images.records().take(copied.len()).count() < copied.len() {
            return None;
        }

        let sprite = free_sprites.take();
        std::ptr::copy_nonoverlapping(source as *const u8, sprite as *mut u8, pools.sprite_bytes);
        std::ptr::write((sprite + sprites.visibility_flags_offset) as *mut u8, u8::MAX);
        let index = (sprite - word(module + pools.sprites)) / pools.sprite_bytes;
        std::ptr::write_unaligned((sprite + sprites.index_offset) as *mut u16, index as u16);
        for emptied in [sprites.main_image_ptr_offset, sprites.first_image_ptr_offset, sprites.last_image_ptr_offset] {
            set_word(sprite + emptied, 0);
        }
        for from in copied {
            let image = free_images.take();
            std::ptr::copy_nonoverlapping(from as *const u8, image as *mut u8, pools.image_bytes);
            std::ptr::write_bytes((image + images.script_position_offset) as *mut u8, 0, images.wait_offset + 1 - images.script_position_offset);
            set_word(image + images.parent_sprite_ptr_offset, sprite);
            pictures(sprite).append(image);
            if from == main {
                set_word(sprite + sprites.main_image_ptr_offset, image);
            }
        }
        row.add_behind_first(sprite);

        let record = free_records.take();
        std::ptr::write_bytes(record as *mut u8, 0, fog.record_bytes);
        std::ptr::write_unaligned((record + fog.unit_type_offset) as *mut u16, unit_type);
        set_word(record + fog.sprite_ptr_offset, sprite);
        kept.add_behind_first(record);
        Some(true)
    }
}
