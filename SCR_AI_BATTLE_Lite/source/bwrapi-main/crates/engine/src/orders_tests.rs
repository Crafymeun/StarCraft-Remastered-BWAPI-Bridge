use crate::fake::{each_layout, encode_pointer, engine, in_game, put_unit, FakeUnit, MODULE_BASE, POOL};
use crate::tables::source;
use crate::unit_id;

const NODES: usize = 0x5000_0000;

#[test]
fn selection_names_the_selected_units() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 4 });
        let mut table = vec![0u8; 12 * layout.pointer_bytes];
        let pointer = POOL + 3 * layout.cunit.record_stride + layout.cunit.selection_ptr_adjustment;
        table[..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, pointer));
        memory.put(MODULE_BASE + layout.selection.ui_table, &table);
        let mut engine = engine(&memory, source::SELECTION);
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.selection.unit, [unit_id(3, 4)]);
        assert_eq!(frame.sources, source::SELECTION);
    });
}

#[test]
fn an_unreadable_selection_table_leaves_the_source_out() {
    each_layout(|layout| {
        let mut engine = engine(&in_game(layout, 4), source::SELECTION | source::UNITS);
        assert_eq!(engine.acquire().unwrap().sources, source::UNITS);
    });
}

#[test]
fn orders_follow_each_queue_from_head_to_tail() {
    each_layout(|layout| {
        let (c, o) = (&layout.cunit, &layout.corder);
        let width = layout.pointer_bytes;
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 1, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 2 });
        put_unit(layout, &memory, 2, FakeUnit { unit_type: 0, owner: 0, x: 20, y: 20, uniqueness: 5 });
        let node = |next: usize, order: u8, x: i16, target: usize| {
            let mut raw = vec![0; o.read_bytes];
            raw[o.next_offset..][..width].copy_from_slice(&encode_pointer(layout, next));
            raw[o.order_offset] = order;
            raw[o.target_x_offset..][..2].copy_from_slice(&x.to_le_bytes());
            raw[o.target_unit_ptr_offset..][..width].copy_from_slice(&encode_pointer(layout, target));
            raw
        };
        let target = POOL + 2 * c.record_stride + c.selection_ptr_adjustment;
        memory.put(NODES, &node(NODES + 0x100, 6, 100, 0));
        memory.put(NODES + 0x100, &node(0, 10, 200, target));
        let record = POOL + c.record_stride;
        memory.patch(record + c.order_queue_head_offset, &encode_pointer(layout, NODES));
        memory.patch(record + c.order_queue_tail_offset, &encode_pointer(layout, NODES + 0x100));
        memory.patch(record + c.order_queue_count_offset, &[2]);

        let mut engine = engine(&memory, source::ORDERS);
        let frame = engine.acquire().unwrap();
        assert_eq!(frame.orders.unit, [unit_id(1, 2); 2]);
        assert_eq!(frame.orders.index, [0, 1]);
        assert_eq!(frame.orders.order, [6, 10]);
        assert_eq!(frame.orders.x, [100, 200]);
        assert_eq!(frame.orders.target, [0, unit_id(2, 5)]);
    });
}

#[test]
fn every_players_selection_is_read_by_command_player() {
    each_layout(|layout| {
        let memory = in_game(layout, 8);
        put_unit(layout, &memory, 3, FakeUnit { unit_type: 7, owner: 0, x: 10, y: 10, uniqueness: 4 });
        put_unit(layout, &memory, 4, FakeUnit { unit_type: 7, owner: 2, x: 20, y: 20, uniqueness: 5 });
        let record = |slot: usize| POOL + slot * layout.cunit.record_stride + layout.cunit.selection_ptr_adjustment;
        let width = layout.pointer_bytes;
        let mut table = vec![0u8; 8 * 12 * width];
        table[..width].copy_from_slice(&encode_pointer(layout, record(3)));
        table[(2 * 12 + 1) * width..][..width].copy_from_slice(&encode_pointer(layout, record(4)));
        memory.put_module(layout.selection.player_selections, &table);
        let frame = engine(&memory, source::PLAYER_SELECTIONS).acquire().unwrap();
        assert_eq!(frame.player_selections.player, [0, 2]);
        assert_eq!(frame.player_selections.unit, [unit_id(3, 4), unit_id(4, 5)]);
    });
}
