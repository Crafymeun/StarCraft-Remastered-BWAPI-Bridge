//! What a program does to a game from outside the game's own code: starts it with `bwrapi.dll` or loads DLLs into it,
//! posts keys and mouse events to its window, opens the blocks its in-game DLL shares, and talks to its web panels.
//! Other platforms build it only to run its tests.

#![cfg(any(windows, test))]

#[cfg(windows)]
mod commands;
#[cfg(windows)]
mod early;
#[cfg(windows)]
mod games;
#[cfg(windows)]
mod inject;
pub mod json;
#[cfg(windows)]
mod launch;
#[cfg(windows)]
mod overlay;
pub mod panel;
#[cfg(windows)]
mod publication;
#[cfg(windows)]
mod requests;
#[cfg(windows)]
mod signals;
pub mod system;

#[cfg(windows)]
pub use commands::{GameCommands, NotTaken, WhenFull};
#[cfg(windows)]
pub use games::{in_game_dll, other_build, running_games, RunningGame};
#[cfg(windows)]
pub use inject::{inject, inject_module, library_path, post_key, post_mouse, same_pointer_width, start, unreachable, Unreachable, HOOK_EXPORT};
#[cfg(windows)]
pub use launch::{close_instance_events, environment_block, instance_event_exists, EventWait, StartTurn};
#[cfg(windows)]
pub use overlay::{Overlay, OverlayError};
pub use panel::Panel;
#[cfg(windows)]
pub use publication::GamePublication;
#[cfg(windows)]
pub use requests::Mailbox;
#[cfg(windows)]
pub use signals::{SignalError, Signals, SignalsError};
