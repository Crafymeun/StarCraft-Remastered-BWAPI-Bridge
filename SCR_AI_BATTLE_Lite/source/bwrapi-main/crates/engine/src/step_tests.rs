use std::sync::Arc;
use std::time::Duration;

use crate::fake::{each_layout, encode_pointer, engine, in_game, Shared, ROOT};
use crate::Error;

#[test]
fn step_returns_once_the_game_frame_moves_past_the_acquired_one() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        memory.patch(ROOT + layout.bwgame.frame_count_offset, &10u32.to_le_bytes());
        let mut engine = engine(&memory, 0);
        assert_eq!(engine.acquire().unwrap().game_frame, 10);
        assert_eq!(engine.step(Duration::from_millis(5)), Err(Error::Timeout));

        let writer = Arc::clone(&memory);
        let advance = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            writer.patch(ROOT + layout.bwgame.frame_count_offset, &11u32.to_le_bytes());
        });
        assert_eq!(engine.step(Duration::from_secs(5)), Ok(()));
        advance.join().unwrap();
        assert_eq!(engine.acquire().unwrap().game_frame, 11);

        memory.patch(memory.module.base_address + layout.scalars.session_is_in_game_offset, &0u32.to_le_bytes());
        assert_eq!(engine.step(Duration::from_millis(5)), Err(Error::NotInGame));
    });
}

#[test]
fn the_match_basis_finds_the_pool_and_the_local_player_without_an_acquire() {
    each_layout(|layout| {
        use crate::fake::POOL;
        use crate::{match_basis, MatchBasis};

        let memory = in_game(layout, 4);
        let shared = Shared(Arc::clone(&memory));
        assert_eq!(match_basis(&shared, layout), MatchBasis { pool_base: POOL, local_player: u8::MAX, watching: false });
        memory.patch(memory.module.base_address + layout.cunit.array_pointer_rva, &encode_pointer(layout, 0));
        assert_eq!(match_basis(&shared, layout).pool_base, 0);
    });
}

#[test]
fn an_acquire_that_finds_no_match_ends_the_command_basis() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, 0);
        engine.set_match_serial(Some(3));
        engine.acquire().unwrap();
        assert!(engine.command_basis().is_some());
        memory.patch(memory.module.base_address + layout.scalars.session_is_in_game_offset, &0u32.to_le_bytes());
        assert_eq!(engine.acquire().err(), Some(Error::NotInGame));
        assert_eq!(engine.command_basis(), None);
    });
}

#[test]
fn a_replay_has_no_local_player() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let scalars = layout.scalars;
        let mut cluster = [0u8; 0x14];
        for offset in [0x00, 0x04, 0x0c, 0x10] {
            cluster[offset..offset + 4].copy_from_slice(&3i32.to_le_bytes());
        }
        memory.put_module(scalars.current_player_id_cluster_offset, &cluster);
        let mut engine = engine(&memory, 0);
        assert_eq!(engine.acquire().unwrap().local_player, 3);
        memory.patch(memory.module.base_address + layout.scenario.is_replay, &1u32.to_le_bytes());
        assert_eq!(engine.acquire().unwrap().local_player, u8::MAX);
    });
}

#[test]
fn a_player_in_an_observer_slot_is_flagged_and_is_no_local_player() {
    each_layout(|layout| {
        use crate::engine::frame_flag::OBSERVER;

        let memory = in_game(layout, 4);
        let mut cluster = [0u8; 0x14];
        let mut seat = |id: i32| {
            for offset in [0x00, 0x04, 0x0c, 0x10] {
                cluster[offset..offset + 4].copy_from_slice(&id.to_le_bytes());
            }
            memory.put_module(layout.scalars.current_player_id_cluster_offset, &cluster);
        };
        seat(3);
        let mut engine = engine(&memory, 0);
        assert_eq!(engine.acquire().unwrap().flags & OBSERVER, 0);
        seat(0x81);
        let frame = engine.acquire().unwrap();
        assert_eq!((frame.flags & OBSERVER, frame.local_player), (OBSERVER, u8::MAX));
        memory.patch(memory.module.base_address + layout.scenario.is_replay, &1u32.to_le_bytes());
        assert_eq!(engine.acquire().unwrap().flags & OBSERVER, 0);
    });
}

#[test]
fn a_root_the_game_does_not_give_for_a_moment_is_unread_and_not_a_new_match_or_frame() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, 0);
        let first = engine.acquire().unwrap().match_id;

        let menu = layout.menu_root;
        let pointer = memory.module.base_address + menu.pointer;
        memory.patch(pointer, &encode_pointer(layout, menu.xor_key as usize));
        assert_eq!(engine.acquire().err(), Some(Error::Unread));
        assert_eq!(engine.step(Duration::from_millis(5)), Err(Error::Timeout));

        memory.patch(pointer, &encode_pointer(layout, (ROOT as u64 ^ menu.xor_key) as usize));
        assert_eq!(engine.acquire().unwrap().match_id, first);
    });
}

#[test]
fn the_loading_before_a_match_loop_runs_is_not_in_game() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, 0);
        let running = memory.module.base_address + layout.stage.loop_running;
        memory.patch(running, &[0]);
        assert_eq!(engine.acquire().err(), Some(Error::NotInGame));
        memory.patch(running, &[1]);
        assert!(engine.acquire().is_ok());
    });
}

#[test]
fn a_frame_count_that_cannot_be_read_is_unread_and_a_dead_process_gone() {
    each_layout(|layout| {
        let memory = in_game(layout, 4);
        let mut engine = engine(&memory, 0);
        let first = engine.acquire().unwrap().match_id;

        let menu = layout.menu_root;
        let unmapped = 0x10usize;
        memory.patch(memory.module.base_address + menu.pointer, &encode_pointer(layout, (unmapped as u64 ^ menu.xor_key) as usize));
        assert_eq!(engine.acquire().err(), Some(Error::Unread));

        memory.patch(memory.module.base_address + menu.pointer, &encode_pointer(layout, (ROOT as u64 ^ menu.xor_key) as usize));
        assert_eq!(engine.acquire().unwrap().match_id, first);

        memory.patch(memory.module.base_address + menu.pointer, &encode_pointer(layout, (unmapped as u64 ^ menu.xor_key) as usize));
        memory.kill();
        assert_eq!(engine.acquire().err(), Some(Error::Gone));
    });
}

#[test]
fn the_hooks_match_counter_names_the_match_of_the_command_basis() {
    each_layout(|layout| {
        use crate::CommandBasis;

        let memory = in_game(layout, 4);
        memory.patch(ROOT + layout.bwgame.frame_count_offset, &500u32.to_le_bytes());
        let mut engine = engine(&memory, 0);
        engine.acquire().unwrap();
        assert_eq!(engine.command_basis(), None);
        engine.set_match_serial(Some(7));
        assert_eq!(engine.acquire().unwrap().match_id, 7);
        assert_eq!(engine.command_basis(), Some(CommandBasis { match_id: 7, game_frame: 500 }));

        // The hook counted another match at the same root and at a frame beyond the last read one.
        engine.set_match_serial(Some(8));
        memory.patch(ROOT + layout.bwgame.frame_count_offset, &600u32.to_le_bytes());
        assert_eq!(engine.command_basis().unwrap().match_id, 7);
        assert_eq!(engine.acquire().unwrap().match_id, 8);
        assert_eq!(engine.command_basis(), Some(CommandBasis { match_id: 8, game_frame: 600 }));

        engine.set_match_serial(None);
        memory.patch(ROOT + layout.bwgame.frame_count_offset, &3u32.to_le_bytes());
        assert_eq!(engine.acquire().unwrap().match_id, 9);
        assert_eq!(engine.command_basis(), None);
    });
}
