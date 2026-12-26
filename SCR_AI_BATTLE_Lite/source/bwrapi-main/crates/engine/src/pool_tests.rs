use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bwrapi_layout::Layout;
use bwrapi_memory::{MemoryResult, ProcessMemory, ProcessModule};

use crate::columns::Cell;
use crate::fake::{each_layout, encode_pointer, engine, in_game, put_unit, FakeMemory, FakeUnit};
use crate::tables::source;
use crate::Engine;

const DATA: usize = 0x6000_0000;

struct Borrowing(Arc<FakeMemory>, Arc<AtomicUsize>);

impl ProcessMemory for Borrowing {
    fn main_module(&self) -> ProcessModule {
        self.0.main_module()
    }
    fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
        self.0.read_into(address, buffer)
    }
    fn is_alive(&self) -> MemoryResult<bool> {
        self.0.is_alive()
    }
    fn borrow(&self, address: usize, len: usize) -> Option<&[u8]> {
        self.1.fetch_add(1, Ordering::Relaxed);
        let mut bytes = vec![0; len];
        self.0.read_into(address, &mut bytes).ok()?;
        Some(Vec::leak(bytes))
    }
}

fn sprite_scene(layout: &Layout) -> Arc<FakeMemory> {
    let (pools, sprite, image) = (&layout.sprite_pools, &layout.csprite, &layout.cimage);
    let memory = in_game(layout, 1);
    let (sprites, images) = (DATA, DATA + 0x10_0000);
    memory.put_module(pools.sprites, &encode_pointer(layout, sprites));
    memory.put_module(pools.sprite_capacity, &4u32.to_le_bytes());
    memory.put_module(pools.images, &encode_pointer(layout, images));
    memory.put_module(pools.image_capacity, &4u32.to_le_bytes());
    let mut sprite_pool = vec![0u8; 4 * pools.sprite_bytes];
    let mut image_pool = vec![0u8; 4 * pools.image_bytes];
    let sprite_at = |index: usize| sprites + index * pools.sprite_bytes;
    let image_at = |index: usize| images + index * pools.image_bytes;
    for (index, kind, player, next, first, main) in
        [(1usize, 301u16, 7u8, 0usize, 0usize, 0usize), (2, 55, 1, sprite_at(1), image_at(0), image_at(0))]
    {
        let record = &mut sprite_pool[index * pools.sprite_bytes..][..pools.sprite_bytes];
        record[sprite.sprite_id_offset..][..2].copy_from_slice(&kind.to_le_bytes());
        record[sprite.player_offset] = player;
        record[sprite.visibility_flags_offset] = 0b101;
        record[sprite.next_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, next));
        record[sprite.first_image_ptr_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, first));
        record[sprite.main_image_ptr_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, main));
    }
    for (index, kind, next, x) in [(0usize, 445u16, image_at(3), 100i16), (3, 446, 0, 120)] {
        let record = &mut image_pool[index * pools.image_bytes..][..pools.image_bytes];
        record[image.image_id_offset..][..2].copy_from_slice(&kind.to_le_bytes());
        record[image.next_offset..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, next));
        record[image.map_x_offset..][..2].copy_from_slice(&x.to_le_bytes());
        record[image.offset_y_offset] = (-3i8) as u8;
    }
    memory.put(sprites, &sprite_pool);
    memory.put(images, &image_pool);
    let mut heads = vec![0u8; pools.rows * layout.pointer_bytes];
    heads[3 * layout.pointer_bytes..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, sprite_at(2)));
    memory.put_module(pools.row_heads, &heads);
    memory
}

fn assert_sprite_scene(mut engine: Engine) {
    let frame = engine.acquire().unwrap();
    assert_eq!(frame.sprites.id, [3, 2]);
    assert_eq!(frame.sprites.sprite_type, [55, 301]);
    assert_eq!(frame.sprites.visible_to, [0b101, 0b101]);
    assert_eq!((frame.sprites.main_image[0], frame.sprites.x[0]), (1, 100));
    assert_eq!(frame.sprites.main_image[1], 0);
    assert_eq!(frame.sprites.x[1], i16::UNKNOWN);
    assert_eq!(frame.images.id, [1, 4]);
    assert_eq!(frame.images.sprite, [3, 3]);
    assert_eq!(frame.images.image_type, [445, 446]);
    assert_eq!(frame.images.offset_y, [-3, -3]);
}

#[test]
fn sprites_are_walked_by_row_and_their_images_by_chain() {
    each_layout(|layout| {
        assert_sprite_scene(engine(&sprite_scene(layout), source::SPRITES | source::IMAGES));
    });
}

#[test]
fn sprite_pools_are_walked_in_place_when_memory_lends_them() {
    each_layout(|layout| {
        let borrows = Arc::new(AtomicUsize::new(0));
        let mut engine = Engine::with_memory(Box::new(Borrowing(sprite_scene(layout), Arc::clone(&borrows)))).unwrap();
        engine.subscribe(source::SPRITES | source::IMAGES);
        assert_sprite_scene(engine);
        assert_eq!(borrows.load(Ordering::Relaxed), 2);
    });
}

#[test]
fn the_unit_pool_is_walked_in_place_when_memory_lends_it() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 7, owner: 0, x: 100, y: 200, uniqueness: 3 });
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 37, owner: 1, x: 300, y: 400, uniqueness: 4 });
        let copied = engine(&memory, source::UNITS).acquire().unwrap();
        let borrows = Arc::new(AtomicUsize::new(0));
        let mut lending = Engine::with_memory(Box::new(Borrowing(Arc::clone(&memory), Arc::clone(&borrows)))).unwrap();
        lending.subscribe(source::UNITS);
        let lent = lending.acquire().unwrap();
        assert!(borrows.load(Ordering::Relaxed) > 0);
        assert_eq!(lent.units.unit_type, [7, 37]);
        assert_eq!(lent.units.id, copied.units.id);
        assert_eq!(lent.units.owner, copied.units.owner);
        assert_eq!(lent.units.x, copied.units.x);
        assert_eq!(lent.units.y, copied.units.y);
    });
}

#[test]
fn sprite_and_image_records_of_all_ones_decode_without_panicking() {
    each_layout(|layout| {
        let (pools, sprite, image, width) = (&layout.sprite_pools, &layout.csprite, &layout.cimage, layout.pointer_bytes);
        let memory = in_game(layout, 1);
        let (sprites, images) = (DATA, DATA + 0x10_0000);
        memory.put_module(pools.sprites, &encode_pointer(layout, sprites));
        memory.put_module(pools.sprite_capacity, &2u32.to_le_bytes());
        memory.put_module(pools.images, &encode_pointer(layout, images));
        memory.put_module(pools.image_capacity, &2u32.to_le_bytes());
        let mut sprite_pool = vec![0xFF; 2 * pools.sprite_bytes];
        let mut image_pool = vec![0xFF; 2 * pools.image_bytes];
        for (at, target) in [(sprite.next_offset, 0), (sprite.first_image_ptr_offset, images), (sprite.main_image_ptr_offset, images)] {
            sprite_pool[at..at + width].copy_from_slice(&encode_pointer(layout, target));
        }
        image_pool[image.next_offset..][..width].copy_from_slice(&encode_pointer(layout, 0));
        memory.put(sprites, &sprite_pool);
        memory.put(images, &image_pool);
        let mut heads = vec![0u8; pools.rows * width];
        heads[..width].copy_from_slice(&encode_pointer(layout, sprites));
        memory.put_module(pools.row_heads, &heads);
        let frame = engine(&memory, source::SPRITES | source::IMAGES).acquire().unwrap();
        assert_eq!((frame.sprites.id.len(), frame.images.id.len()), (1, 1));
    });
}
