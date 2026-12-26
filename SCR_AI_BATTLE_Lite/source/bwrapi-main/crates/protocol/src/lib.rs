//! What the in-game DLL and the programs that use a game agree on: the blocks they share between processes, the names
//! those go by, the values the ABI hands the in-game DLL, and how a game window and its owner are told.

pub mod chat;
pub mod commands;
pub mod draw;
pub mod input;
#[cfg(windows)]
pub mod mailslot;
#[cfg(windows)]
pub mod mapping;
pub mod names;
pub mod overlay;
pub mod owner;
pub mod requests;
pub mod scene;
pub mod signals;
pub mod status;
pub mod wave;
#[cfg(windows)]
pub mod window;

/// Ids are issued in order, so an id behind the game's result history (`Expired`) is told from one never issued (`Unknown`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup<T> {
    Kept(T),
    Pending,
    Expired,
    Unknown,
}

impl<T> Lookup<T> {
    pub fn map<U>(self, convert: impl FnOnce(T) -> U) -> Lookup<U> {
        match self {
            Self::Kept(kept) => Lookup::Kept(convert(kept)),
            Self::Pending => Lookup::Pending,
            Self::Expired => Lookup::Expired,
            Self::Unknown => Lookup::Unknown,
        }
    }
}
