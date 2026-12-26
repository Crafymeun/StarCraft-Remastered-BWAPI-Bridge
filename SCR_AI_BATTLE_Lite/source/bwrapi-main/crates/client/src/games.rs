//! The StarCraft processes that run on this machine, and what a program learns about each without opening it.

use bwrapi_protocol::status::{hook_state, GameStatus};

use crate::{commands::GameCommands, inject, publication::GamePublication, requests::Mailbox, system::visit_processes};

const EXECUTABLE: &str = "StarCraft.exe";

pub struct RunningGame {
    pub pid: u32,
    /// 64 or 32; 0 when the system does not let this process query the game.
    pub bits: u32,
    pub in_game_dll: bool,
    /// The game window's handle; 0 while the game has none.
    pub window: u64,
}

pub fn running_games() -> Vec<RunningGame> {
    let mut pids = Vec::new();
    visit_processes(|pid, _, name| {
        if name.eq_ignore_ascii_case(EXECUTABLE) {
            pids.push(pid);
        }
        false
    });
    pids.into_iter()
        .map(|pid| RunningGame { pid, bits: inject::pointer_bits(pid), in_game_dll: in_game_dll(pid), window: inject::window_handle(pid) })
        .collect()
}

/// The shared memory of the game's in-game DLL has another shape than this program expects.
pub fn other_build(pid: u32) -> bool {
    GameStatus::other_build(pid) || GameCommands::other_build(pid) || Mailbox::other_build(pid) || GamePublication::other_build(pid)
}

/// Whether the game runs an in-game DLL of this build with its frame hook installed.
pub fn in_game_dll(pid: u32) -> bool {
    GameStatus::open(pid).is_some_and(|status| status.hook_state == hook_state::INSTALLED) && !other_build(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_no_game() {
        let own = std::process::id();
        assert!(running_games().iter().all(|game| game.pid != own && game.pid != 0));
    }
}
