use bwrapi_layout::bwgame::{GROUP_COUNT, GROUP_TABLE_BYTES, SELECTION_SLOTS};

use crate::fake::{each_layout, engine, in_game, put_unit, FakeUnit, ROOT};
use crate::tables::source;
use crate::unit_id;

fn place(player: usize, group: usize, index: usize) -> usize {
    ((player * GROUP_COUNT + group) * SELECTION_SLOTS + index) * 4
}

#[test]
fn groups_name_the_live_units_of_each_place() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 7, owner: 2, x: 10, y: 10, uniqueness: 4 });
        put_unit(layout, &memory, 5, FakeUnit { unit_type: 0, owner: 0, x: 20, y: 20, uniqueness: 9 });
        let game_id = |slot: u32, uniqueness: u32| (slot + 1) | uniqueness << 11;
        let mut table = vec![0u8; GROUP_TABLE_BYTES];
        let mut set = |at: usize, id: u32| table[at..at + 4].copy_from_slice(&id.to_le_bytes());
        set(place(2, 1, 0), game_id(3, 4));
        set(place(2, 1, 1), game_id(5, 8));
        set(place(2, 1, 2), game_id(6, 0));
        set(place(2, 1, 3), game_id(100, 0));
        set(place(2, 1, 4), game_id(5, 9));
        set(place(0, 17, 11), game_id(3, 4));
        set(place(7, 9, 0), game_id(5, 9));
        memory.put(ROOT + layout.bwgame.groups_offset, &table);

        let mut engine = engine(&memory, source::GROUPS);
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.sources, source::GROUPS);
        assert_eq!(frame.groups.player, [0, 2, 2, 7]);
        assert_eq!(frame.groups.group, [17, 1, 1, 9]);
        assert_eq!(frame.groups.unit, [unit_id(3, 4), unit_id(3, 4), unit_id(5, 9), unit_id(5, 9)]);
    });
}
