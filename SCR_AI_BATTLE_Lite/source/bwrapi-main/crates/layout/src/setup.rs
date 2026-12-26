//! What a network match started without the lobby takes: the game's functions that set up its local session, its map
//! and its players, and the state its lobby would have written. The structures are the same on both builds.

use crate::function::{Cdecl, Entry, Function, Stdcall, Thiscall};

/// The game's local network provider, which `choose_provider` takes and `ConnectionLayout` lists.
pub const LAN_PROVIDER: u32 = u32::from_be_bytes(*b"UDPA");
/// `session_slot` while the game holds no session.
pub const NO_SESSION_SLOT: u8 = u8::MAX;
/// A player id in `net_player_to_game` and `net_player_to_unique` for a storm id no player sits in.
pub const UNSEATED: u32 = 8;

/// The main loop's states (`StageLayout::main_state`): the menus run in 4, and 1 sets up the match the menus leave for.
pub mod main_state {
    pub const MENUS: u32 = 4;
    pub const START_MATCH: u32 = 1;
}

/// The code a screen is ended with when the game shows the main menu again; the main menu's own result does nothing with it.
pub const SCREEN_END_CODE: u32 = 0xffe0;

/// `lobby_state` values: 4 once the game network is set up, 8 while the players are set and the seed command is taken, 9
/// once the match starts.
pub mod lobby_state {
    pub const NETWORK: u8 = 4;
    pub const SEATED: u8 = 8;
    pub const STARTING: u8 = 9;
}

/// The lobby command that gives every game the match's seed: `[SEED_COMMAND, seed (u32), save slot of each of 8
/// players]`, a save slot `NO_SAVE` for a new game. Taken from the lobby's sender 0 while `lobby_state` is `SEATED`;
/// the game writes it into the replay header too.
pub const SEED_COMMAND: u8 = 0x48;
pub const SEED_COMMAND_BYTES: usize = 13;
/// The command's save slot of a player who plays a new game.
pub const NO_SAVE: u8 = 0x08;

/// The game's data of the game it creates or joins, packed, at `LobbyRacesLayout::game_template`.
pub mod game_data {
    pub const BYTES: usize = 0x8d;
    pub const NAME: usize = 0x04;
    pub const NAME_BYTES: usize = 24;
    /// u32: the saved game a game continues, 0 for a new one.
    pub const SAVE: usize = 0x1c;
    pub const MAP_WIDTH: usize = 0x20;
    pub const MAP_HEIGHT: usize = 0x22;
    /// Four bytes: the people in the game, the player slots the map has, the game's speed and `CREATED` for a game that
    /// is set up.
    pub const ACTIVE_PLAYERS: usize = 0x24;
    pub const CREATED: u8 = 1;
    /// u16: the game type, then u16 its setting.
    pub const GAME_TYPE: usize = 0x28;
    pub const SUBTYPE: usize = 0x2a;
    /// u32 turns a second; 0 takes the provider's own.
    pub const TURN_RATE: usize = 0x2c;
    pub const TILESET: usize = 0x30;
    pub const CREATOR: usize = 0x34;
    pub const CREATOR_BYTES: usize = 25;
    pub const MAP_TITLE: usize = 0x4d;
    pub const MAP_TITLE_BYTES: usize = 0x20;
    /// The game type's settings, `SETTINGS_BYTES` copied from `MatchSetupLayout::game_type_settings`.
    pub const SETTINGS: usize = 0x6d;
    pub const SETTINGS_BYTES: usize = 0x20;
    /// The settings' u32 the setting stands for: the players of the first team in Top vs Bottom.
    pub const SETTINGS_VALUE: usize = 0x04;
    /// The settings' u8 number of teams, 0 for a type without them.
    pub const SETTINGS_TEAMS: usize = 0x10;
    /// The settings' u8 that gives `create_session` its category.
    pub const SETTINGS_CATEGORY: usize = 0x12;

    /// The category `create_session` takes for the settings' byte at `SETTINGS_CATEGORY`: 1, 2 and 3 take 1, 3 and 5,
    /// anything else 0.
    pub const fn session_category(setting: u8) -> u32 {
        match setting {
            1 => 1,
            2 => 3,
            3 => 5,
            _ => 0,
        }
    }
    /// The part `describe_game` reads, followed by `DESCRIPTION_TAIL`.
    pub const DESCRIBED: core::ops::Range<usize> = SAVE..SETTINGS;
    pub const DESCRIPTION_TAIL: [u32; 3] = [0, 4, 0];
}

/// The session game's info that `session_info` reads: its mode, a set of flags.
pub const SESSION_MODE: usize = 4;
/// The mode flag the lobby's start sets, which closes the game to joins.
pub const MODE_STARTED: u32 = 8;

/// The game's speed of a network game.
pub const FASTEST_SPEED: u8 = 6;
/// The turn rate a network game is created with.
pub const DEFAULT_TURN_RATE: u32 = 24;
/// The description `describe_game` writes and `create_session` takes.
pub const DESCRIPTION_BYTES: usize = 0x80;
/// The session's details `create_session` takes: the map's file name, NUL-padded.
pub const SESSION_INFO_BYTES: usize = 0xa8;
/// `create_session`'s argument after the most players, as the game's own create passes it.
pub const SESSION_KIND: usize = 4;
/// `load_map`'s second argument: what it writes about the map.
pub const MAP_INFO_BYTES: usize = 0x24;

/// A network player's row of `net_players`, one per storm id.
pub mod net_player {
    pub const BYTES: usize = 0x68;
    pub const STATE: usize = 0x00;
    pub const JOINED: u8 = 1;
    /// u16 values the game's own join writes at 2, 4 and 6.
    pub const FLAGS: usize = 0x02;
    pub const JOINED_FLAGS: [u16; 3] = [0, 1, 5];
    pub const NAME: usize = 0x08;
}

/// `screens`: the open modern screens, a pointer each, `screen_count` (i32) of them. A screen holds the pointer to its
/// dialog at `screen_dialog`; the one whose dialog is the game's current modal dialog is the screen in front.
#[derive(Clone, Copy, Debug)]
pub struct ScreensLayout {
    pub table: usize,
    pub count: usize,
    pub dialog: usize,
    pub capacity: usize,
    /// `end(screen, code)`: closes the screen and makes `code` its result.
    pub end: Entry<Thiscall, (usize, u32), usize>,
    pub modal_count: usize,
    pub current_modal: usize,
}

/// `create(game name, "", description, settings' first u32, category, 0, settings, settings bytes, most players,
/// SESSION_KIND, player name, "", out storm id, session info, 0) -> 1`: the local session, which the game holds as its own
/// network game with the local player in `session_slot` 0 and storm id 0. 0 when it is not made, as with an empty name.
pub type CreateSession = Function<
    Stdcall,
    (*const u8, usize, *const u8, usize, usize, usize, usize, usize, usize, usize, *const u8, usize, *mut u32, *const u8, usize),
    u32,
>;

#[derive(Clone, Copy, Debug)]
pub struct MatchSetupLayout {
    /// `start() -> u32`: loads the network providers, as the connection screen does when it opens. Ends a game whose
    /// provider is in use.
    pub start_networking: Function<Cdecl, (), u32>,
    /// `choose(provider) -> u32`: 1 once the provider runs, as the connection screen's OK.
    pub choose_provider: Function<Cdecl, (u32,), u32>,
    /// `load(path, info, 0, 0) -> u32`: reads the map file into the game's map and its player table
    /// (`LobbyRacesLayout::map_players`, `selectable`), the size, tileset and title into the BWGame root; nonzero on success.
    pub load_map: Function<Cdecl, (*const u8, *mut u8, u32, u32), u32>,
    /// `settings(game type, 0, subtype) -> pointer`: the game type's settings, null for a type and subtype the game has not.
    pub game_type_settings: Function<Cdecl, (usize, usize, usize), usize>,
    /// `describe(game data part, out, DESCRIPTION_BYTES) -> u32`: the game's description text; 0 when it does not fit.
    pub describe_game: Function<Cdecl, (*const u8, *mut u8, usize), u32>,
    pub create_session: CreateSession,
    /// `player() -> pointer`: the local player's node of the session, whose storm id is the u8 at `session_player_slot`.
    pub local_session_player: Function<Cdecl, (), usize>,
    pub session_player_slot: usize,
    /// `name(storm id, name)`: the session's name of that player.
    pub name_session_player: Function<Cdecl, (usize, *const u8)>,
    /// `start(0) -> u32`: sets up the game network of the session: clears `net_players` and the player table and sets
    /// `lobby_state` to `NETWORK`. Fails with a message the game shows inside the call when the game holds no session.
    pub start_game_network: Function<Cdecl, (usize,), u32>,
    /// `info(SESSION_MODE, &mode, 4, &bytes) -> u32` and `set(mode, 0, 0) -> u32`: the session game's mode, nonzero on
    /// success. The lobby's start sets `MODE_STARTED`, which closes the game to joins; a session left open ends the game
    /// when its next network game is created.
    pub session_info: Function<Stdcall, (usize, *mut u32, usize, *mut u32), u32>,
    pub set_session_mode: Function<Stdcall, (usize, usize, usize), u32>,
    /// `leave(code)`: the local player leaves the session the game holds, which `session_slot` then no longer shows. The
    /// lobby's cancel leaves with `LEAVE_CODE`.
    pub leave_session: Function<Stdcall, (usize,), u32>,
    /// `run(commands, bytes, sender)`: the lobby commands as the game takes them from the network.
    pub lobby_commands: Function<Cdecl, (*const u8, usize, usize), u32>,
    /// `set(state)`: the main loop's next state, with what the game does on the way (the renderer's mode among it).
    pub set_main_state: Function<Cdecl, (usize,), u32>,
    pub screens: ScreensLayout,
    /// char[25]: the local player's name, empty in a game that started and chose no character yet.
    pub local_name: usize,
    pub local_name_bytes: usize,
    /// u8: the local player's slot of the session, `NO_SESSION_SLOT` without one.
    pub session_slot: usize,
    /// u32 each: the local player's player id, unique id and storm id.
    pub local_player: usize,
    pub local_unique: usize,
    pub local_storm: usize,
    /// u32 `create_session` and the game's create write: 0 for a network game.
    pub game_flags: usize,
    /// char[0x80]: the game's name as the game's create keeps it.
    pub game_name: usize,
    pub game_name_bytes: usize,
    pub net_players: usize,
    pub lobby_state: usize,
    /// u32 per storm id: the unique id of each network player, `UNSEATED` for none, as `PlayersLayout::net_player_to_game`
    /// holds its player id.
    pub net_player_to_unique: usize,
}

/// The code the lobby's cancel leaves its session with.
pub const LEAVE_CODE: usize = 3;
