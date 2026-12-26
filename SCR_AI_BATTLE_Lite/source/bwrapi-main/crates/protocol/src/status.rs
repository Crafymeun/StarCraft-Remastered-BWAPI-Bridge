//! The game's install state, which every session reads before it uses the other blocks.

use std::sync::atomic::AtomicU32;

/// What the game's frame hook does, as `StatusBlock::features` bits; set before the hook state turns installed.
pub mod feature {
    /// The match loop's steps carry code patches, so a frame callback runs on every game frame.
    pub const EVERY_FRAME: u32 = 1;
    /// The game's turns go through a relay.
    pub const RELAY: u32 = 2;
    /// The tunnel is in its room, so the game's LAN rooms go through the relay.
    pub const LAN_TUNNEL: u32 = 4;
    /// The DLL serves the signal block: game events and sounds for the sessions of other processes.
    pub const SIGNALS: u32 = 8;
    /// The game's code takes patches, so the DLL can detour the game's sound play function: sessions follow, mute and
    /// replace the game's own sounds.
    pub const GAME_SOUNDS: u32 = 16;
    /// The DLL detoured the game's Winsock sends, so sessions add HTML to the pages of the game's web panels.
    pub const PANEL_HTML: u32 = 32;
}

pub mod hook_state {
    pub const NOT_INSTALLED: u32 = 0;
    pub const INSTALLED: u32 = 1;
    pub const FAILED: u32 = 2;
}

pub mod failure {
    pub const MEMORY: u32 = 1;
    pub const BUILD: u32 = 2;
    pub const MESSAGE: u32 = 3;
    pub const TIMER: u32 = 4;
    pub const ENGINE: u32 = 5;
    pub const WINDOW: u32 = 6;
    pub const SHARED: u32 = 7;
    pub const WATCH: u32 = 8;
}

pub fn failure_text(code: u32) -> &'static str {
    match code {
        failure::MEMORY => "the game's memory could not be attached",
        failure::BUILD => "this game build has no layout in bwrapi.dll",
        failure::MESSAGE => "the frame window message could not be registered",
        failure::TIMER => "the watcher timer could not be created",
        failure::ENGINE => "the in-game reader could not start",
        failure::WINDOW => "the game window procedure could not be replaced",
        failure::SHARED => "the shared memory the sessions use could not be created",
        failure::WATCH => "the frame watcher stopped on an error",
        _ => "the install did not finish",
    }
}

/// Stored in the block by the game before anything else, and compared by a session: a game of another build has another.
pub const STATUS_VERSION: u32 = bwrapi_engine::shape::Shape::START
    .numbers(&[feature::EVERY_FRAME as usize, feature::RELAY as usize, feature::LAN_TUNNEL as usize, feature::SIGNALS as usize])
    .numbers(&[feature::GAME_SOUNDS as usize, hook_state::INSTALLED as usize, hook_state::FAILED as usize, failure::WATCH as usize])
    .numbers(&[feature::PANEL_HTML as usize])
    .numbers(bwrapi_engine::layout_of!(StatusBlock: version, hook_state, failure, install_thread_id, last_game_frame, features))
    .version();

/// Shared as `Local\bwrapi_game_<pid>`.
#[repr(C)]
pub struct StatusBlock {
    pub version: AtomicU32,
    pub hook_state: AtomicU32,
    pub failure: AtomicU32,
    pub install_thread_id: AtomicU32,
    /// Game frame at the last frame step; `u32::MAX` outside a match.
    pub last_game_frame: AtomicU32,
    /// `feature` bits.
    pub features: AtomicU32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameStatus {
    pub hook_state: u32,
    pub failure: u32,
    pub features: u32,
}

#[cfg(windows)]
impl GameStatus {
    /// `None` when the game runs no in-game DLL, or one of another build ([`Self::other_build`]).
    pub fn open(pid: u32) -> Option<Self> {
        use std::sync::atomic::Ordering::{Acquire, Relaxed};

        let view = Self::view(pid)?;
        let block = unsafe { &*view.view.Value.cast::<StatusBlock>() };
        if block.version.load(Acquire) != STATUS_VERSION {
            return None;
        }
        Some(GameStatus { hook_state: block.hook_state.load(Acquire), failure: block.failure.load(Relaxed), features: block.features.load(Relaxed) })
    }

    /// Whether the game runs an in-game DLL whose status block has another shape: one of another build. A block the
    /// game made but has not stamped yet is none.
    pub fn other_build(pid: u32) -> bool {
        use std::sync::atomic::Ordering::Acquire;

        Self::view(pid).is_some_and(|view| {
            let version = unsafe { &*view.view.Value.cast::<StatusBlock>() }.version.load(Acquire);
            version != 0 && version != STATUS_VERSION
        })
    }

    fn view(pid: u32) -> Option<crate::mapping::View> {
        use windows_sys::Win32::System::Memory::FILE_MAP_READ;

        crate::mapping::open_view(&crate::names::status_name(pid), FILE_MAP_READ, size_of::<StatusBlock>())
    }
}
