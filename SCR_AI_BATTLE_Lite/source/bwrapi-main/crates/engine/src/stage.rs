use bwrapi_layout::{game_mode, Layout};
use bwrapi_memory::{MemoryError, ProcessMemory, ProcessMemoryExt};

pub mod kind {
    pub const STARTUP: u32 = 0;
    pub const MENU: u32 = 1;
    pub const LOADING: u32 = 2;
    pub const MATCH: u32 = 3;
    pub const ENDING: u32 = 4;
    pub const UNKNOWN: u32 = u32::MAX;
}

pub mod stage_flag {
    pub const IMAGES_READY: u32 = 1;
    pub const SESSION: u32 = 2;
    pub const NETWORK: u32 = 4;
    pub const REPLAY: u32 = 8;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub stage: u32,
    pub flags: u32,
    pub game_mode: u32,
}

fn classify(game_mode: u32, loop_running: bool) -> u32 {
    match (game_mode, loop_running) {
        (game_mode::STARTUP, _) => kind::STARTUP,
        (game_mode::MENU, _) => kind::MENU,
        (game_mode::LOADING, _) | (game_mode::RUN, false) => kind::LOADING,
        (game_mode::RUN, true) => kind::MATCH,
        (game_mode::ENDED_VICTORY | game_mode::ENDED_DEFEAT, _) => kind::ENDING,
        _ => kind::UNKNOWN,
    }
}

pub fn read_game_mode(memory: &dyn ProcessMemory, layout: &Layout) -> Result<u32, MemoryError> {
    memory.module_u32(layout.stage.main_state)
}

pub fn read(memory: &dyn ProcessMemory, layout: &Layout) -> Result<Stage, MemoryError> {
    let game_mode = read_game_mode(memory, layout)?;
    let loop_running = memory.module_u8(layout.stage.loop_running)? == 1;
    let mut flags = 0;
    for (rva, flag) in [
        (layout.stage.images_loaded, stage_flag::IMAGES_READY),
        (layout.stage.session_active, stage_flag::SESSION),
        (layout.scalars.session_network_in_match_offset, stage_flag::NETWORK),
    ] {
        if memory.module_u8(rva)? == 1 {
            flags |= flag;
        }
    }
    // Set when a replay file is chosen in the create screen, cleared on return to the menus.
    if memory.module_u8(layout.scenario.is_replay)? == 1 {
        flags |= stage_flag::REPLAY;
    }
    Ok(Stage { stage: classify(game_mode, loop_running), flags, game_mode })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_loop_state_and_the_match_loop_tell_the_stage() {
        assert_eq!(classify(0, false), kind::STARTUP);
        assert_eq!(classify(4, false), kind::MENU);
        assert_eq!(classify(1, false), kind::LOADING);
        assert_eq!(classify(3, false), kind::LOADING);
        assert_eq!(classify(3, true), kind::MATCH);
        assert_eq!(classify(7, false), kind::ENDING);
        assert_eq!(classify(8, false), kind::ENDING);
        assert_eq!(classify(10, false), kind::UNKNOWN);
    }

    #[test]
    fn the_flags_are_the_game_flags_that_are_set() {
        use crate::fake::{each_layout, FakeMemory};

        each_layout(|layout| {
            let memory = FakeMemory::new(layout);
            memory.put_module(layout.stage.main_state, &3u32.to_le_bytes());
            memory.put_module(layout.stage.loop_running, &[1]);
            memory.put_module(layout.stage.images_loaded, &[1]);
            memory.put_module(layout.stage.session_active, &[1]);
            memory.put_module(layout.scalars.session_network_in_match_offset, &[0]);
            memory.put_module(layout.scenario.is_replay, &[1]);
            assert_eq!(
                read(&memory, layout),
                Ok(Stage { stage: kind::MATCH, flags: stage_flag::IMAGES_READY | stage_flag::SESSION | stage_flag::REPLAY, game_mode: 3 })
            );
        });
    }
}
