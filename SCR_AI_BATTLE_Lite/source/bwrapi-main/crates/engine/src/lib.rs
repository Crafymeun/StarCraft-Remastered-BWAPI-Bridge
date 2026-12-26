//! Reads the game's memory through its `Layout`, decodes it into the column tables of the sources, and encodes
//! commands.

mod columns;
pub mod command;
pub mod decode;
mod engine;
pub mod events;
pub mod game_font;
mod identity;
mod le;
pub mod lobby;
pub mod menu;
pub mod publish;
mod read;
pub mod recorder;
pub mod shape;
pub mod sight;
pub mod stage;
pub mod tables;

pub use columns::{CellKind, Columns};
pub use engine::{
    begin_pass, depth_source, detect_layout, forget_pass_read, frame_flag, match_basis, match_goes_on, net_link, read_dat_files, replay_paused,
    CommandBasis, Engine, Error, Frame, InitialUnitsInput, LobbyTable, MatchBasis, NetInput, NetPeer, Pass, RenderInput, ResourceTotals, Scenario,
    LOBBY_RACE_SLOTS, RESOURCE_SLOTS,
};
pub use identity::{unit_id, unit_slot};
pub use read::rules::{check_dat_write, dat_cell, DatCell, DatCellError, DAT_TABLES};

#[cfg(any(test, feature = "test-support"))]
pub mod fake;
#[cfg(test)]
mod groups_tests;
#[cfg(test)]
mod orders_tests;
#[cfg(test)]
mod pool_tests;
#[cfg(test)]
mod publish_tests;
#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod step_tests;
#[cfg(test)]
mod terrain_tests;
#[cfg(test)]
mod tests;
