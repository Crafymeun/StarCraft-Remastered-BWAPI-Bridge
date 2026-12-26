//! Generates the C header, the C#/Python declarations and `docs/C-ABI.md` from the engine tables and the ABI's
//! declarations (`abi`).

use std::fmt::Write;

use bwrapi_engine::tables::{TableInfo, MATCH_SOURCES, TABLES};
use bwrapi_engine::CellKind;

use crate::abi::{text, AbiStruct, Constants, Documented, Export, Struct};
use crate::command::{Field, CHEATS, COMMAND_FLAGS, COMMAND_KINDS, COMMAND_PARAMETERS, GAME_COMMAND_KINDS, RESULT_STATES};
use crate::lobby::{
    BwrLobby, BwrLobbyConfig, BwrLobbySlot, BwrMatchConfig, BwrMatchPlayer, BwrMenuControl, BwrRunningGame, BwrStage, BwrStartOptions, CAPABILITIES,
    GAME_TYPES, LOBBY_MODES, LOBBY_STATES, MENU_FLAGS, MENU_KINDS, RACES, SLOT_KINDS, STAGE_FLAGS, STAGE_KINDS, START_FLAGS, VISIBILITIES,
};
use crate::{
    BwrChat, BwrCommand, BwrCursor, BwrDrawList, BwrFont, BwrFrame, BwrGameFace, BwrInput, BwrInputCallback, BwrPicture, BwrPictures, BwrResult,
    BwrShape, BwrStatus, BwrTargetRect, BwrTint, CHAT_KINDS, DRAW_COLORS, DRAW_LAYERS, DRAW_RESOLUTIONS, EASES, FILTER_KINDS, FONT_SOURCES,
    FRAME_FLAGS, GAME_IMAGES, IMAGE_FLAGS, IMAGE_STATES, INPUT_BUTTONS, INPUT_CAPTURE_FLAGS, INPUT_KINDS, INTERNAL_EXPORTS, KEY_ACTIONS,
    MOUSE_ACTIONS, PART_BITS, SHAPE_COORDINATES, SHAPE_KINDS, SHAPE_TARGETS, TARGET_BOXES, TARGET_EDGES, TEXT_ALIGNS, TEXT_VALIGNS, VALUE_ENCODINGS,
    WAVES,
};

use crate::type_numbers::{ORDER, PLAYER_TYPE, TECH_TYPE, UNIT_TYPE, UPGRADE_TYPE, WEAPON_TYPE};

mod signal_items;

const REGENERATE: &str = "cargo xtask build";

const WIDTH: usize = 100;

const LOBBY_STRUCTS: [Struct; 9] = [
    BwrStartOptions::STRUCT,
    BwrRunningGame::STRUCT,
    BwrStage::STRUCT,
    BwrLobbyConfig::STRUCT,
    BwrLobbySlot::STRUCT,
    BwrLobby::STRUCT,
    BwrMenuControl::STRUCT,
    BwrMatchPlayer::STRUCT,
    BwrMatchConfig::STRUCT,
];

/// The functions in the order the reference lists them.
const FUNCTIONS: &[Export] = {
    use crate::lobby::*;
    use crate::*;
    &[
        bwr_abi_version::EXPORT,
        bwr_open::EXPORT,
        bwr_open_self::EXPORT,
        bwr_close::EXPORT,
        bwr_subscribe::EXPORT,
        bwr_step::EXPORT,
        bwr_acquire::EXPORT,
        bwr_acquire_last::EXPORT,
        bwr_dat_read::EXPORT,
        bwr_release::EXPORT,
        bwr_last_error::EXPORT,
        bwr_frame_callback_set::EXPORT,
        bwr_loop_callback_set::EXPORT,
        bwr_input_callback_set::EXPORT,
        bwr_input_text::EXPORT,
        bwr_input_capture::EXPORT,
        bwr_input_poll::EXPORT,
        bwr_render_callback_set::EXPORT,
        bwr_render_wait::EXPORT,
        bwr_submit::EXPORT,
        bwr_result_poll::EXPORT,
        bwr_result_wait::EXPORT,
        bwr_result_message::EXPORT,
        bwr_inject::EXPORT,
        bwr_key::EXPORT,
        bwr_mouse::EXPORT,
        bwr_chat_capture::EXPORT,
        bwr_chat_next::EXPORT,
        bwr_replay_commands::EXPORT,
        bwr_config_apply::EXPORT,
        bwr_config_string::EXPORT,
        bwr_config_int::EXPORT,
        bwr_instance_number::EXPORT,
        bwr_draw::EXPORT,
        bwr_image_set::EXPORT,
        bwr_image_share::EXPORT,
        bwr_image_state::EXPORT,
        bwr_font_set::EXPORT,
        bwr_game_font_read::EXPORT,
        bwr_text_size::EXPORT,
        bwr_ui_hide::EXPORT,
        bwr_tint_set::EXPORT,
        bwr_cursor_scale::EXPORT,
        bwr_world_height::EXPORT,
        bwr_unexplored_shade::EXPORT,
        bwr_cursor_read::EXPORT,
        bwr_target_read::EXPORT,
        bwr_target_unwatch::EXPORT,
        bwr_image_game::EXPORT,
        bwr_picture_read::EXPORT,
        bwr_picture_release::EXPORT,
        bwr_filter_set::EXPORT,
        bwr_start::EXPORT,
        bwr_games::EXPORT,
        bwr_stage::EXPORT,
        bwr_capabilities::EXPORT,
        bwr_lobby_create::EXPORT,
        bwr_lobby_set_slot::EXPORT,
        bwr_lobby_move::EXPORT,
        bwr_lobby_start::EXPORT,
        bwr_lobby_cancel::EXPORT,
        bwr_match_start::EXPORT,
        bwr_file_copy::EXPORT,
        bwr_game_save::EXPORT,
        bwr_lobby_read::EXPORT,
        bwr_menu_read::EXPORT,
        bwr_menu_entry::EXPORT,
        bwr_menu_press::EXPORT,
        bwr_menu_select::EXPORT,
        bwr_menu_hide::EXPORT,
        bwr_panel_open::EXPORT,
        bwr_panel_send::EXPORT,
        bwr_panel_next::EXPORT,
        bwr_panel_close::EXPORT,
        bwr_panel_html_set::EXPORT,
    ]
};

const TEXT_CELL_DOC: &str = "A text cell of a frame table: the text is `length` bytes of UTF-8 at `offset` in its table's `text`, followed by a NUL, so `text + offset` is a NUL-terminated string. An empty text, and the text of a cell that could not be read, is offset 0 and length 0.";
const TABLE_TEXT_DOC: &str = "The text the table's text cells point into; never NULL. Valid while the frame lease is held.";

const OVERVIEW: [(&str, &str); 22] = [
    (
        "Sessions",
        "`bwr_open(pid)` opens a running game from any process; `bwr_open_self` opens the calling process from \
         code running inside the game. A session is used by one thread at a time. A call that can fail returns a \
         `BwrStatus`; every status other than `BWR_OK` comes with that call's message in `bwr_last_error`.",
    ),
    (
        "Versions and sizes",
        "A program works with a `bwrapi.dll` whose major version (`bwr_abi_version() >> 16`) is the header's \
         `BWR_ABI_MAJOR`. A minor version only adds: fields at the end of a struct that starts with `size`, columns \
         at the end of a table, and sources, functions and constants; a program that uses one checks that the DLL's \
         minor version is at least the one that added it. A struct passed alone starts with `size`, the caller's \
         `sizeof`: the DLL reads or writes that many bytes, at most its own struct, so a program built with an older or \
         newer header works with the DLL. An array's elements have no `size`; the call or struct that takes the array \
         takes the caller's `sizeof` of its element once, beside the count. A size below the struct of ABI 1.0 fails \
         with `BWR_INVALID`, and so does a value the DLL does not know: a bit or a value no constant of its field \
         names, or a `reserved` field that is not 0. Only `bwr_subscribe` keeps source bits it does not know.",
    ),
    (
        "Sources and frames",
        "`bwr_subscribe` selects sources (`BWR_SOURCE_*`); each is one column table. `bwr_acquire` reads them \
         into a frame: a header and one table pointer per source, NULL when the frame does not carry it. A \
         table is `rows`, then `text` when it has a text column, then one array per column; cell `i` of every column belongs to row `i`. The frame \
         stays valid and unchanged until `bwr_release`. TERRAIN, WALKABILITY, REGIONS, REGION_NEIGHBORS, \
         SOUND_EFFECTS, the DAT_* rule tables and the TRIGGERS, TRIGGER_CONDITIONS and TRIGGER_ACTIONS \
         tables are read once per match and shared by its frames. SPRITES, \
         IMAGES, the rule tables and the trigger tables cost the most to read; a session that does not subscribe to them pays \
         nothing for them.",
    ),
    (
        "Values",
        "Positions are map pixels unless a column says build tiles (32 pixels) or walk tiles (8 pixels); unit \
         x/y are the unit's center. Unit types, orders, techs, upgrades and bullet types are the game's ids, \
         which are BWAPI's numbering. Unit ids are `(slot + 1) | uniqueness << 16`, the same for a unit's whole \
         life. Flag columns are `uint8_t` 0 or 1.",
    ),
    (
        "None and unknown",
        "A cell says that nothing is there with the none of its kind: 0 for a unit id, an amount, a timer and a \
         flag, and BWAPI's None for an id of the game (228 for a unit type, 44 for a tech, 61 for an upgrade, 130 \
         for a weapon). That is also what a row reads whose unit type never has the thing: the energy of a Marine \
         is 0, its tech 44. A cell that could not be read, or that the game's own table has no entry for, holds \
         the sentinel of its type and is called unknown: unsigned columns the type maximum (`UINT8_MAX`, \
         `UINT16_MAX`, `UINT32_MAX`, `UINT64_MAX`), signed columns the minimum (`INT16_MIN`, `INT32_MIN`), float columns NaN, flags \
         255, text empty. Positions, player ids and indexes have no none of their own, so one that is not there \
         reads the sentinel too; its column or field says when.",
    ),
    (
        "Text",
        "All text is UTF-8 and whole: nothing is cut to a fixed size but text a caller's buffer cannot hold, which the \
         call reports. Text the call takes is NUL-terminated, except `BwrDrawList.text`, which `text_bytes` bounds. A \
         frame table's text cell (`BwrText`) points into its table's `text`, each text followed by a NUL. A row of \
         `bwr_menu_read` (`text`) or `bwr_game_font_read` (`family`) carries its text NUL-terminated beside its length \
         in bytes, held by the session until the next call of the same function on it or `bwr_close`. Text the game keeps in an older code \
         page is converted as the game itself reads it, and text no code page reads is empty. A call that writes text \
         takes `buffer`, `capacity` and `out_length`: it writes what fits, NUL-terminated and cut at a character \
         boundary, and sets `*out_length` to the whole length in bytes without the NUL, so a length of `capacity` \
         or more means the text was cut. `buffer` may be NULL with a `capacity` of 0 to ask for the length. A \
         call that fills an array of rows takes `capacity` and an `out_` count the same way.",
    ),
    (
        "Names",
        "`bwr_<part>_<what>` is a call on one part of the game: `lobby`, `match`, `menu`, `panel`, `result`, \
         `chat`, `config`, `file`, `game`, `replay`, `instance`, `input`, `render`, `events`, `sound`, `image`, \
         `font`, `text`, `cursor`, `target`, `world`. The calls on the session itself (opening, frames, drawing, \
         hiding and tinting the game's screen) have no part. A parameter named `out` or `out_...` is written by the call.",
    ),
    (
        "Step loop",
        "From another process: `bwr_step` waits for the next game frame, `bwr_acquire` reads it, \
         `bwr_release` returns it. Inside the game, `bwr_frame_callback_set` runs a callback once per game \
         frame on the game thread while the game waits, and the callback makes the same calls; `bwr_loop_callback_set` does the same on the passes that advance no frame (menus, pause, waiting for a turn). Replacing or removing a \
         callback from another thread, `bwr_close` among them, returns once a call of it in progress has returned, \
         and it is not called again; inside a callback it returns at once.",
    ),
    (
        "Commands",
        "They need a game running the in-game DLL (`bwrapi.dll` inside the game, for example loaded with \
         `bwr_inject`). `bwr_submit` queues `BwrCommand`s and returns their ids at once; they run at the next \
         frame boundary, or right after the frame callback that queued them. `bwr_result_poll` reads each \
         id's `BwrResult` and `bwr_result_message` why it did not end OK. `BWR_RESULT_OK` means the game's command functions ran; whether the order changes \
         the game shows in later frames. Each session queues on a lane of its own from its first `bwr_submit` \
         until it closes, so a program that stops or exits halfway holds up no other; a session's commands run \
         in the order it submitted them, and any number of sessions submit at once. A timeout of \
         `bwr_result_wait` does not stop a command, so one still `BWR_RESULT_PENDING` may run later. A program that \
         crashed or timed out without a result for an id cannot tell whether the command ran once the game no \
         longer keeps it: the newest 1024 command results are kept, and the outcome of an ended request while its session is \
         open and no session read it, then until more than 64 read ones or ones of closed sessions are kept; an older id may \
         read `BWR_RESULT_EXPIRED`. A command is not sent again on its own.",
    ),
    (
        "Selection and groups",
        "An order (`MOVE` to `PLACE_COP`) that names its units selects them first, 12 at a time; one that names no \
         units goes to the units the local player has selected. `SELECT`, `SELECT_ADD`, `SELECT_REMOVE`, \
         `GROUP_SET`, `GROUP_ADD` and `GROUP_SELECT` are the player's own clicks and group keys: they send the \
         packets that input sends, which the replay records. The screen selection changes at once; the player's \
         selection and the groups change the frame after, when the game runs the packets. The rules of each kind \
         are in the list of `BwrCommand.kind` values. `bwr_replay_commands` lists the packets the match recorded, \
         and `BWR_SOURCE_GROUPS` reads every player's groups.",
    ),
    (
        "Starting and the lobby",
        "`bwr_start` starts a game and loads `bwrapi.dll` into it as it starts up; `bwr_inject` loads \
         into a game already running; from the game's window on both are the same. `bwr_stage` tells where the game \
         is (starting up, in its menus, loading, in a match) from any process, and `bwr_capabilities` what its \
         in-game DLL can do, so a program asks for the stage and the capability, not for how the DLL got there. The \
         lobby calls (`bwr_lobby_create`, `bwr_lobby_set_slot`, `bwr_lobby_move`, `bwr_lobby_start`, `bwr_lobby_cancel`) drive the \
         game's own menus to a single player game or a network game; each returns the id of a request \
         that the game thread runs, those that drive the menus one after another in the order they came, and `bwr_result_poll` and `bwr_result_wait` read how it ended, \
         as for a command. A request ends `BWR_RESULT_OK` only when its effect shows in the game.",
    ),
    (
        "Menu screens",
        "`bwr_menu_read` lists the game's open menu screens and their controls from any process, and \
         `bwr_menu_entry` reads the entries of a list or combo box. `bwr_menu_press` and `bwr_menu_select` press a \
         control and pick an entry as the player's click does; they are requests like the lobby calls and end \
         `BWR_RESULT_OK` once the event was sent. `bwr_menu_hide` hides a control or a whole screen for as long as \
         the session wants, such as a picture the game draws over what a tool shows on the screen.",
    ),
    (
        "Web panels",
        "The Battle.net screens keep some settings in web panels that the game serves on 127.0.0.1. \
         `bwr_panel_open` connects a session to one by name from any process, `bwr_panel_send` sends it a \
         message as the panel's page does, `bwr_panel_next` reads the game's messages, and `bwr_panel_close` \
         closes the connection. A change holds only while its connection is open, and the game answers only the \
         newest connection to a panel, so opening one takes it from the screen's own page until the game loads the \
         panel again. `bwr_panel_html_set` adds a program's HTML to a panel's page each time the game serves it, such as \
         a tab of its own on the settings screen (`OptionsPanel`), while the session is open (`BWR_CAP_PANEL_HTML`).",
    ),
    (
        "Keys, mouse and files",
        "`bwr_key` posts keyboard messages to the game's window from any process, for the menus and the match \
         keys; with the in-game DLL the game sees exactly the shift, control and alt a key names. `bwr_mouse` puts a mouse event at a point of the game screen into the game, so a click, a drag \
         or a hover, with exactly the shift, control and alt an event names, needs neither the player's mouse nor keyboard nor the focus (needs the in-game DLL). A game that runs a BWAPI server with a client whose \
         `UserInput` flag is off, as BWAPI's default is, does not let the orders the player gives through the game's interface reach the game, \
         however they were made, `bwr_key` and `bwr_mouse` among them: selections and control group recalls pass, unit orders, command card \
         buttons and their keys do not. A client enables `UserInput` to let them through. `bwr_file_copy` copies a file of the game's archives, through the game's own archive \
         functions, or of its data storage to a path, and `bwr_game_save` saves the running match by the game's own save command; \
         they are requests like the lobby calls and end the same way.",
    ),
    (
        "Replay commands",
        "`bwr_replay_commands` copies the commands of the match's replay stream (the recorded match's, or the \
         replay's as it plays) from an offset the reader keeps, so several readers each get every command once.",
    ),
    (
        "Chat",
        "`bwr_chat_capture` keeps the lines the local player types (instead of sending them) and the lines \
         the game receives; `bwr_chat_next` takes them, the lines of its own session. Works in a `bwr_open_self` \
         session in a game running the frame hook, and in a `bwr_open` session through the in-game DLL.",
    ),
    (
        "Player input",
        "`bwr_input_callback_set` calls a callback for each mouse, key, focus and IME message the game window gets, \
         before the game handles it, and the callback can keep the message from the game; `bwr_input_text` reads the \
         string an IME composes. `bwr_render_callback_set` calls a callback before each screen update the game draws, \
         for drawing that follows the pointer or moves smoothly between game frames. Both need a `bwr_open_self` \
         session in a game running the frame hook. A session of another process, which a callback cannot reach, names \
         the rectangles and devices it takes with `bwr_input_capture` and reads their events with `bwr_input_poll`, and \
         `bwr_render_wait` waits for the next screen update.",
    ),
    (
        "Drawing",
        "`bwr_draw` draws a list of shapes into every screen update until the next call: BWAPI's shapes on the 480 rows \
         of the game screen, or, for a list of `BWR_RESOLUTION_RENDER`, the same shapes with smooth, rounded or faded \
         edges at the resolution the game renders in, blended by their alpha. Sprites draw the images of \
         `bwr_image_set`, or the textures other processes draw into and share with `bwr_image_share`. `bwr_font_set` \
         sets fonts installed in Windows, the game's own fonts (`bwr_game_font_read` lists their faces) or font \
         files of the game's data for text with outlines, shadows, alignment and wrapping. `bwr_text_size` \
         measures text as a list draws it, and `Viewport.render_width` and `render_height` give the size the game \
         renders at. `bwr_ui_hide` hides the game's own world, interface or a part of them under them, `bwr_tint_set` \
         tints units and rectangles of the screen placed on its targets, `bwr_cursor_scale` and `bwr_cursor_read` resize and place the game cursor, \
         `bwr_world_height` draws the world behind the console, `bwr_unexplored_shade` sets how dark unexplored parts of the map draw, and `bwr_image_state` tells when an image is ready. \
         `bwr_image_game` draws the game's own icons, wireframes and unit pictures. \
         They work the same on a `bwr_open_self` session in a game running the frame hook and on a `bwr_open` session of another process on a game running the in-game DLL, whose \
         lists, images, fonts and wishes the DLL applies among those of the game's own sessions. `bwr_picture_read` hands \
         out the pixels of those game pictures, read from the data of a game install in the calling process, with no \
         session, running game or in-game DLL.",
    ),
    (
        "Events and sounds",
        "`bwr_events_subscribe` names the game event kinds a session follows (units created, completed, morphed, destroyed \
         or seen, training and research, players leaving, pings, alerts, the game's own sounds) and `bwr_events_poll` takes \
         them in order, so a program needs not compare the tables of every frame. `bwr_sound_set` and `bwr_sound_play` \
         play a program's WAV files beside the game's sounds at its effect volume, and `bwr_sound_rule` mutes, rescales or \
         replaces the game's own sounds. They work on a `bwr_open_self` session and on a `bwr_open` session of a game \
         running the in-game DLL.",
    ),
    (
        "Filter",
        "`bwr_filter_set` shows a tint, scanlines or a vignette over the whole game screen until the next call. \
         Needs the in-game DLL, as drawing does.",
    ),
    (
        "BWAPI configuration",
        "`bwr_config_apply` has the in-game DLL read `bwapi-data/bwapi.ini` beside the game's executable (or the file \
         named by `BWAPI_CONFIG_INI`, each key overridden by a `BWAPI_CONFIG_<SECTION>__<KEY>` variable of the game's \
         environment) and apply it: the auto-menu, the random seed override, the lag drop, the window placement and \
         the replay save. The DLL applies nothing until a session asks, from inside the game or from another \
         process; the BWAPI server asks when it starts. `bwr_config_string` reads one value of the \
         same configuration, a key the game does not use among them, as the server reads `ai`; `bwr_config_int` reads an integer the way the game's configuration does. `bwr_instance_number` gives the number of this game process among the running processes of the same executable, BWAPI's instance number.",
    ),
    (
        "In the game or outside",
        "Reading works from another process without injecting anything. When the game runs the in-game DLL, \
         a `bwr_open` session copies the frames its game thread publishes, with the same contents. Commands, \
         drawing and input capture need the in-game DLL; the callbacks and chat capture need a session inside the game.",
    ),
];

const TASKS: [(&str, &str, &str, &str); 33] = [
    (
        "Read the game's state",
        "bwr_open bwr_subscribe bwr_step bwr_acquire bwr_release",
        "`BwrFrame`, `BWR_SOURCE_*`, `BWR_UNIT_TYPE_*`, `BWR_ORDER_*`",
        "[Frames](#frames), [Sources](#sources), [Type numbers](#type-numbers)",
    ),
    (
        "Read a match's result after it ended",
        "bwr_subscribe bwr_acquire_last bwr_stage",
        "`BWR_SOURCE_PLAYERS` (`victory`, `left_game`), `BWR_SOURCE_GAME` (`local_result`)",
        "[Functions](#functions)",
    ),
    (
        "Read unit, weapon, upgrade and tech values and icon numbers from the game's data files, without a match or a running game",
        "bwr_dat_read bwr_release",
        "`BWR_SOURCE_DAT_UNITS` to `BWR_SOURCE_DAT_ORDERS`",
        "[Sources](#sources)",
    ),
    ("Read tiles explored by each player", "bwr_subscribe bwr_acquire", "[`BWR_SOURCE_VISION`](#bwr_source_vision)", "[Sources](#sources)"),
    (
        "Read map triggers",
        "bwr_subscribe bwr_acquire",
        "`BWR_SOURCE_TRIGGERS`, `BWR_SOURCE_TRIGGER_CONDITIONS`, `BWR_SOURCE_TRIGGER_ACTIONS`",
        "[Sources](#sources)",
    ),
    ("Send commands", "bwr_submit bwr_result_poll bwr_result_wait bwr_result_message", "`BwrCommand`, `BwrResult`", "[Commands](#commands)"),
    (
        "Select units, assign and recall groups, order the selection",
        "bwr_submit bwr_result_poll",
        "`BWR_COMMAND_SELECT`, `BWR_COMMAND_GROUP_SET`, `BWR_COMMAND_GROUP_SELECT`, `BWR_SOURCE_GROUPS`",
        "[Commands](#commands)",
    ),
    (
        "Watch a replay or a match from an observer slot: read every player, select units, show a player's vision or the whole map, move the screen, seek, pause and change the speed",
        "bwr_subscribe bwr_acquire bwr_submit bwr_key bwr_mouse",
        "`BWR_FRAME_FLAG_REPLAY`, `BWR_FRAME_FLAG_OBSERVER`, `BWR_COMMAND_SELECT`, `BWR_COMMAND_SET_VISION`, `BWR_COMMAND_SET_REVEAL_ALL`, `BWR_COMMAND_SET_SCREEN_POSITION`, `BWR_COMMAND_SEEK_REPLAY`, `BWR_COMMAND_SET_SPEED`, `BWR_COMMAND_PAUSE`, `BWR_SOURCE_SELECTION`, `BWR_SOURCE_GAME` (`viewed_players`, `reveal_all`)",
        "[Commands](#commands)",
    ),
    (
        "Run code inside the game (an in-game module)",
        "bwr_inject bwr_open_self bwr_frame_callback_set bwr_loop_callback_set bwr_input_callback_set bwr_render_callback_set",
        "`BwrFrame`",
        "[In-game modules](#in-game-modules)",
    ),
    (
        "Start or inject into a game, wait for it to be ready",
        "bwr_start bwr_inject bwr_open bwr_stage bwr_capabilities",
        "`BwrStage`, `BWR_CAP_*`",
        "[Stage and lobby](#stage-and-lobby)",
    ),
    ("List the running games", "bwr_games", "`BwrRunningGame`", "[Stage and lobby](#stage-and-lobby)"),
    (
        "Create, set up and start a lobby (single player, LAN, Battle.net)",
        "bwr_lobby_create bwr_lobby_set_slot bwr_lobby_move bwr_lobby_start bwr_lobby_cancel bwr_lobby_read bwr_result_wait bwr_result_message",
        "`BwrLobbyConfig`, `BwrLobbySlot`, `BwrLobby`, `BwrResult`",
        "[Stage and lobby](#stage-and-lobby)",
    ),
    (
        "Start a network match without the lobby, with the players, slots, races, map and seed a program decides",
        "bwr_match_start bwr_result_wait bwr_result_message",
        "`BwrMatchConfig`, `BwrMatchPlayer`, `BwrResult`",
        "[Stage and lobby](#stage-and-lobby)",
    ),
    (
        "Read, press and hide the menu screens",
        "bwr_menu_read bwr_menu_entry bwr_menu_press bwr_menu_select bwr_menu_hide",
        "`BwrMenuControl`, `BWR_MENU_FLAG_*`",
        "[Stage and lobby](#stage-and-lobby)",
    ),
    ("Talk to the Battle.net web panels", "bwr_panel_open bwr_panel_send bwr_panel_next bwr_panel_close", "JSON text", "[Functions](#functions)"),
    (
        "Add a tab or other HTML of your own to the game's web panel pages, such as the settings screen",
        "bwr_panel_html_set bwr_capabilities",
        "`BWR_CAP_PANEL_HTML`",
        "[Functions](#functions)",
    ),
    ("Read the commands of a replay or match", "bwr_replay_commands", "packed entries (see the function)", "[Functions](#functions)"),
    (
        "Save the match or copy a file out of the game's archives",
        "bwr_game_save bwr_file_copy bwr_result_wait bwr_result_message",
        "`BwrResult`",
        "[Stage and lobby](#stage-and-lobby)",
    ),
    ("Post keyboard input to the game window", "bwr_key", "`BWR_KEY_*`", "[Keys and mouse](#keys-and-mouse)"),
    ("Move the mouse, click and drag in the game without the player's mouse", "bwr_mouse", "`BWR_MOUSE_*`", "[Keys and mouse](#keys-and-mouse)"),
    (
        "Receive the player's mouse, key, focus and IME input, or keep it from the game",
        "bwr_input_callback_set bwr_input_capture bwr_input_poll bwr_input_text",
        "`BwrInput`, `BWR_INPUT_*`, `BWR_BUTTON_*`, `BWR_CAPTURE_FLAG_*`",
        "[Keys and mouse](#keys-and-mouse)",
    ),
    ("Capture or read chat", "bwr_chat_capture bwr_chat_next", "`BwrChat`", "[Chat](#chat)"),
    (
        "Draw shapes, text, images and other processes' textures on the game screen",
        "bwr_draw bwr_image_set bwr_image_share bwr_image_state bwr_font_set bwr_game_font_read bwr_text_size",
        "`BwrDrawList`, `BwrShape`, `BwrFont`, `BWR_FONT_SOURCE_*`, `BwrGameFace`, `BWR_ALIGN_*`, `BWR_VALIGN_*`, `BWR_IMAGE_STATE_*`",
        "[Drawing](#drawing)",
    ),
    (
        "Place shapes on units, buildings, console parts, menu controls or the minimap, under or over the game's own drawing",
        "bwr_draw bwr_target_read bwr_target_unwatch",
        "`BWR_TARGET_*`, `BWR_TARGET_BOX_*`, `BWR_TARGET_EDGE_*`, `BWR_LAYER_*`, `BwrTargetRect`",
        "[Drawing](#drawing)",
    ),
    ("Draw the game's own icons, wireframes and unit pictures", "bwr_image_game bwr_draw", "`BWR_GAME_IMAGE_*`", "[Drawing](#drawing)"),
    (
        "Read the pixels of the game's own icons, wireframes and unit pictures, without the in-game DLL",
        "bwr_picture_read bwr_picture_release",
        "`BWR_GAME_IMAGE_*`, `BwrPictures`, `BwrPicture`",
        "[Drawing](#drawing)",
    ),
    (
        "Draw from another process in step with the game's screen updates",
        "bwr_open bwr_draw bwr_render_wait bwr_capabilities",
        "`BWR_CAP_SCREEN`, `BWR_CAP_COMPOSER`",
        "[Drawing](#drawing)",
    ),
    (
        "Follow what happens in the match, play sounds, and mute or replace the game's own alerts",
        "bwr_events_subscribe bwr_events_poll bwr_sound_set bwr_sound_play bwr_sound_stop bwr_sound_rule",
        "`BwrEvent`, `BWR_EVENT_*`, `BWR_SOUND_FLAG_*`, `BWR_SOUND_RULE_*`, `BWR_CAP_EVENTS`, `BWR_CAP_SOUND`, `BWR_CAP_GAME_SOUNDS`",
        "[Events and sounds](#events-and-sounds)",
    ),
    ("Tint, darken scanlines or vignette the whole game screen", "bwr_filter_set", "none", "[Filter kinds](#filter-kinds)"),
    (
        "Hide or tint the game's own world, interface parts, units or cursor, draw the world behind the console, or show the ground and the resources of unexplored parts of the map",
        "bwr_ui_hide bwr_tint_set bwr_cursor_scale bwr_cursor_read bwr_world_height bwr_unexplored_shade bwr_submit",
        "`BWR_PART_*`, `BwrTint`, `BwrCursor`, `BWR_COMMAND_ADD_FOG_SPRITES`",
        "[Screen parts](#screen-parts)",
    ),
    ("Read or apply bwapi.ini", "bwr_config_apply bwr_config_string bwr_config_int bwr_instance_number", "none", "[Functions](#functions)"),
    (
        "Change a network match's latency, turn rate or depth, or read what a relay measures",
        "bwr_submit bwr_result_poll bwr_subscribe bwr_acquire",
        "`BWR_COMMAND_SET_LATENCY`, `BWR_COMMAND_SET_TURN_RATE`, `BWR_COMMAND_SET_NET_DEPTH`, `BWR_SOURCE_NET`",
        "[Commands](#commands), [Sources](#sources)",
    ),
    (
        "Wait until the game is in the room of your relay, to join LAN games across networks",
        "bwr_capabilities bwr_lobby_create",
        "`BWR_CAP_LAN_TUNNEL`, `BWR_LOBBY_LAN_HOST`, `BWR_LOBBY_LAN_JOIN`",
        "[Stage and lobby](#stage-and-lobby)",
    ),
];

fn task_functions(names: &str) -> String {
    names
        .split(' ')
        .map(|name| {
            assert!(FUNCTIONS.iter().chain(&signal_items::FUNCTIONS).any(|function| function.name == name), "no `{name}`");
            format!("[`{name}`](#{name})")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn c_type(kind: CellKind) -> &'static str {
    match kind {
        CellKind::U8 => "uint8_t",
        CellKind::U16 => "uint16_t",
        CellKind::U32 => "uint32_t",
        CellKind::U64 => "uint64_t",
        CellKind::I16 => "int16_t",
        CellKind::I32 => "int32_t",
        CellKind::F32 => "float",
        CellKind::Text => "BwrText",
    }
}

fn cs_type(kind: CellKind) -> &'static str {
    match kind {
        CellKind::U8 => "byte",
        CellKind::U16 => "ushort",
        CellKind::U32 => "uint",
        CellKind::U64 => "ulong",
        CellKind::I16 => "short",
        CellKind::I32 => "int",
        CellKind::F32 => "float",
        CellKind::Text => "BwrText",
    }
}

fn py_type(kind: CellKind) -> &'static str {
    match kind {
        CellKind::U8 => "c_uint8",
        CellKind::U16 => "c_uint16",
        CellKind::U32 => "c_uint32",
        CellKind::U64 => "c_uint64",
        CellKind::I16 => "c_int16",
        CellKind::I32 => "c_int32",
        CellKind::F32 => "c_float",
        CellKind::Text => "Text",
    }
}

fn sources(mut line: impl FnMut(&TableInfo, usize)) {
    for (index, table) in TABLES.iter().enumerate() {
        line(table, index);
    }
}

/// Each row type once, at its first source: a source may take another source's rows.
fn row_types() -> impl Iterator<Item = &'static TableInfo> {
    TABLES
        .iter()
        .enumerate()
        .filter(|(index, table)| TABLES[..*index].iter().all(|earlier| earlier.type_name != table.type_name))
        .map(|(_, table)| table)
}

/// What a source's rows are: its own sentence when it takes another source's row type, else the row type's.
fn source_rows(table: &TableInfo) -> &'static str {
    if table.rows.is_empty() {
        table.doc
    } else {
        table.rows
    }
}

struct Function {
    name: &'static str,
    doc: String,
    c: String,
    csharp: String,
    py_result: &'static str,
    py_args: String,
}

fn functions() -> Vec<Function> {
    FUNCTIONS
        .iter()
        .chain(&signal_items::FUNCTIONS)
        .map(|export| {
            let name = export.name;
            let (mut c, mut csharp, mut python) = (Vec::new(), Vec::new(), Vec::new());
            for param in export.params {
                let names = (param.names)();
                let parameter = param.name;
                c.push(if names.c.contains("{}") { names.c.replace("{}", parameter) } else { format!("{} {parameter}", names.c) });
                csharp.push(match param.csharp {
                    Some(declaration) => declaration.to_string(),
                    None => {
                        let camel = pascal(parameter.strip_prefix("out_").unwrap_or(parameter));
                        format!("{} {}{}", names.csharp, camel[..1].to_ascii_lowercase(), &camel[1..])
                    }
                });
                python.push(names.python);
            }
            let marshalling = if export.params.iter().any(|param| param.utf8) { ", StringMarshalling = StringMarshalling.Utf8" } else { "" };
            Function {
                name,
                doc: text(export.doc),
                c: format!("{} {name}({});", export.result_c, if c.is_empty() { "void".to_string() } else { c.join(", ") }),
                csharp: format!(
                    "[LibraryImport(Library, EntryPoint = \"{name}\"{marshalling})] public static partial {} {}({});",
                    export.result_csharp,
                    pascal(name.strip_prefix("bwr_").unwrap_or(name)),
                    csharp.join(", ")
                ),
                py_result: export.result_python,
                py_args: format!("[{}]", python.join(", ")),
            }
        })
        .collect()
}

/// A struct field's name, C, C# and Python types and description.
struct Member {
    name: &'static str,
    c: String,
    csharp: String,
    python: String,
    doc: String,
}

fn members(abi: &Struct) -> Vec<Member> {
    abi.fields
        .iter()
        .map(|field| {
            let names = (field.names)();
            let doc = text(field.doc);
            let doc = if abi.name == BwrCommand::STRUCT.name { doc + &command_field_readers(field.name) } else { doc };
            Member { name: field.name, c: names.c, csharp: field.csharp.map_or(names.csharp, str::to_owned), python: names.python, doc }
        })
        .collect()
}

/// What a kind's constructor takes besides its parameters: acting units and flags for an order, units for a kind that
/// names them, nothing else for a group or any other game kind.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acting {
    Order,
    Named,
    Nothing,
}

struct CommandKind {
    name: &'static str,
    acting: Acting,
    parameters: &'static [(&'static str, Field)],
}

fn command_kinds() -> Vec<CommandKind> {
    use bwrapi_engine::command::command_kind::{PLACE_COP, SELECT_REMOVE};
    use bwrapi_engine::command::game_command_kind::ADD_FOG_SPRITES;
    COMMAND_KINDS
        .entries
        .iter()
        .chain(GAME_COMMAND_KINDS.entries.iter())
        .zip(COMMAND_PARAMETERS)
        .map(|(&(name, value), (_, parameters))| CommandKind {
            name,
            acting: match value {
                _ if value <= PLACE_COP => Acting::Order,
                _ if value <= SELECT_REMOVE || value == ADD_FOG_SPRITES => Acting::Named,
                _ => Acting::Nothing,
            },
            parameters,
        })
        .collect()
}

/// The `BwrCommand` field, and the C and C# parameter types.
fn field_place(field: Field) -> (&'static str, &'static str, &'static str) {
    match field {
        Field::TypeId => ("type_id", "uint32_t", "uint"),
        Field::Slot => ("slot", "uint32_t", "uint"),
        Field::X => ("x", "int32_t", "int"),
        Field::Y => ("y", "int32_t", "int"),
        Field::Target => ("target", "uint64_t", "ulong"),
        Field::Text => ("text", "const char*", "byte*"),
        Field::Width => ("width", "int32_t", "int"),
        Field::Height => ("height", "int32_t", "int"),
        Field::Shades => ("shades", "uint64_t", "ulong"),
    }
}

/// Each field a kind sets and the parameter it takes.
fn field_values(kind: &CommandKind, name: impl Fn(&str) -> String) -> Vec<(&'static str, String)> {
    kind.parameters.iter().map(|&(parameter, field)| (field_place(field).0, name(parameter))).collect()
}

fn constructor_name(kind: &CommandKind) -> String {
    format!("bwr_command_{}", kind.name.to_ascii_lowercase())
}

fn constructor_parameters(kind: &CommandKind) -> Vec<&'static str> {
    let units: &[&str] = if kind.acting == Acting::Nothing { &[] } else { &["units", "unit_count"] };
    let flags: &[&str] = if kind.acting == Acting::Order { &["flags"] } else { &[] };
    units.iter().copied().chain(kind.parameters.iter().map(|(name, _)| *name)).chain(flags.iter().copied()).collect()
}

const CONSTRUCTORS_DOC: &str = "Constructors: `bwr_command_<kind>` makes the `BwrCommand` of that kind from the \
    fields it reads, under the names the reference gives them, and leaves every other field 0. An order takes its \
    acting units and its `BWR_COMMAND_FLAG_*` bits, a selection kind its units. Pass the commands to `bwr_submit` with `sizeof(BwrCommand)`.";

fn c_constructors(o: &mut String) {
    c_comment(o, "", &paragraphs(CONSTRUCTORS_DOC));
    for kind in command_kinds() {
        let mut parameters: Vec<String> = Vec::new();
        if kind.acting != Acting::Nothing {
            parameters.extend(["const uint64_t* units".to_owned(), "uint32_t unit_count".to_owned()]);
        }
        parameters.extend(kind.parameters.iter().map(|&(name, field)| format!("{} {name}", field_place(field).1)));
        if kind.acting == Acting::Order {
            parameters.push("uint32_t flags".to_owned());
        }
        let parameters = if parameters.is_empty() { "void".to_owned() } else { parameters.join(", ") };
        writeln!(o, "static inline BwrCommand {}({parameters}) {{", constructor_name(&kind)).unwrap();
        writeln!(o, "    BwrCommand command = {{0}};\n    command.kind = BWR_COMMAND_{};", kind.name).unwrap();
        if kind.acting != Acting::Nothing {
            writeln!(o, "    command.units = units;\n    command.unit_count = unit_count;").unwrap();
        }
        if kind.acting == Acting::Order {
            writeln!(o, "    command.flags = flags;").unwrap();
        }
        for (field, value) in field_values(&kind, str::to_owned) {
            writeln!(o, "    command.{field} = {value};").unwrap();
        }
        writeln!(o, "    return command;\n}}\n").unwrap();
    }
}

fn camel(name: &str) -> String {
    let pascal = pascal(name);
    pascal[..1].to_ascii_lowercase() + &pascal[1..]
}

/// The description of each command kind, by name.
fn kind_docs() -> Vec<(&'static str, Vec<String>)> {
    unit_kinds().1.into_iter().chain(game_kinds().1).map(|(name, _, doc)| (name, doc)).collect()
}

fn cs_kind_doc(o: &mut String, docs: &[(&'static str, Vec<String>)], kind: &CommandKind) {
    let doc = &docs.iter().find(|(name, _)| *name == kind.name).expect("a doc per kind").1;
    let mut paragraphs = vec![format!("BWR_COMMAND_{}: {}", kind.name, doc.first().map_or("", String::as_str))];
    paragraphs.extend(doc.iter().skip(1).cloned());
    cs_doc(o, "    ", &paragraphs);
}

fn cs_constructors(o: &mut String) {
    let docs = kind_docs();
    cs_doc(o, "", &paragraphs(CONSTRUCTORS_DOC));
    writeln!(o, "public static unsafe class BwrCommands\n{{").unwrap();
    for kind in command_kinds() {
        cs_kind_doc(o, &docs, &kind);
        let mut parameters: Vec<String> = Vec::new();
        if kind.acting != Acting::Nothing {
            parameters.extend(["ulong* units".to_owned(), "uint unitCount".to_owned()]);
        }
        parameters.extend(kind.parameters.iter().map(|&(name, field)| format!("{} {}", field_place(field).2, camel(name))));
        if kind.acting == Acting::Order {
            parameters.push("BwrCommandFlags flags = BwrCommandFlags.None".to_owned());
        }
        let mut fields = vec![format!("Kind = BwrCommandKind.{}", pascal(kind.name))];
        if kind.acting != Acting::Nothing {
            fields.extend(["Units = units".to_owned(), "UnitCount = unitCount".to_owned()]);
        }
        if kind.acting == Acting::Order {
            fields.push("Flags = flags".to_owned());
        }
        fields.extend(field_values(&kind, camel).into_iter().map(|(field, value)| format!("{} = {value}", pascal(field))));
        writeln!(o, "    public static BwrCommand {}({}) => new() {{ {} }};", pascal(kind.name), parameters.join(", "), fields.join(", ")).unwrap();
    }
    writeln!(o, "}}\n").unwrap();
}

const BATCH_DOC: &str = "Commands to submit together, as the BwrCommands constructor of the same name makes each: \
    the batch keeps a copy of their units and text, so a program needs no pointers, and Submit hands them to bwr_submit.";

fn cs_batch(o: &mut String) {
    let docs = kind_docs();
    cs_doc(o, "", &paragraphs(BATCH_DOC));
    writeln!(o, "public sealed unsafe class BwrCommandBatch\n{{").unwrap();
    writeln!(o, "    private readonly System.Collections.Generic.List<BwrCommand> _commands = new();").unwrap();
    writeln!(o, "    private readonly System.Collections.Generic.List<(int Start, int Count, int Text)> _places = new();").unwrap();
    writeln!(o, "    private readonly System.Collections.Generic.List<ulong> _units = new();").unwrap();
    writeln!(o, "    private readonly System.Collections.Generic.List<byte> _text = new();\n").unwrap();
    writeln!(o, "    /// <summary>The commands added since the batch was made or cleared.</summary>\n    public int Count => _commands.Count;\n")
        .unwrap();
    writeln!(o, "    /// <summary>Drops every command.</summary>\n    public void Clear()\n    {{\n        _commands.Clear();\n        _places.Clear();\n        _units.Clear();\n        _text.Clear();\n    }}\n").unwrap();
    writeln!(o, "    private BwrCommandBatch Add(BwrCommand command, ReadOnlySpan<ulong> units, string? text)").unwrap();
    writeln!(o, "    {{\n        int textAt = -1;\n        if (text != null)\n        {{\n            textAt = _text.Count;\n            _text.AddRange(System.Text.Encoding.UTF8.GetBytes(text));\n            _text.Add(0);\n        }}").unwrap();
    writeln!(o, "        _places.Add((_units.Count, units.Length, textAt));\n        foreach (ulong unit in units)\n        {{\n            _units.Add(unit);\n        }}").unwrap();
    writeln!(o, "        command.UnitCount = (uint)units.Length;\n        _commands.Add(command);\n        return this;\n    }}\n").unwrap();
    for kind in command_kinds() {
        let mut parameters: Vec<String> = Vec::new();
        let mut arguments: Vec<String> = Vec::new();
        if kind.acting != Acting::Nothing {
            parameters.push("ReadOnlySpan<ulong> units".to_owned());
            arguments.extend(["null".to_owned(), "0".to_owned()]);
        }
        let mut text = "null";
        for &(name, field) in kind.parameters {
            if field == Field::Text {
                parameters.push(format!("string {}", camel(name)));
                arguments.push("null".to_owned());
                text = name;
            } else {
                parameters.push(format!("{} {}", field_place(field).2, camel(name)));
                arguments.push(camel(name));
            }
        }
        if kind.acting == Acting::Order {
            parameters.push("BwrCommandFlags flags = BwrCommandFlags.None".to_owned());
            arguments.push("flags".to_owned());
        }
        let units = if kind.acting == Acting::Nothing { "ReadOnlySpan<ulong>.Empty" } else { "units" };
        let text = if text == "null" { "null".to_owned() } else { camel(text) };
        cs_kind_doc(o, &docs, &kind);
        writeln!(
            o,
            "    public BwrCommandBatch {}({}) => Add(BwrCommands.{}({}), {units}, {text});",
            pascal(kind.name),
            parameters.join(", "),
            pascal(kind.name),
            arguments.join(", ")
        )
        .unwrap();
    }
    writeln!(o).unwrap();
    cs_doc(
        o,
        "    ",
        &paragraphs(
            "Submits the commands with bwr_submit, one id per command into `ids`, which holds at least Count ids; the statuses are bwr_submit's.",
        ),
    );
    writeln!(o, "    public BwrStatus Submit(nint session, Span<ulong> ids)\n    {{").unwrap();
    writeln!(o, "        if (ids.Length < _commands.Count)\n        {{\n            throw new ArgumentException(\"ids holds fewer ids than the batch has commands\", nameof(ids));\n        }}").unwrap();
    writeln!(
        o,
        "        BwrCommand[] commands = _commands.ToArray();\n        ulong[] units = _units.ToArray();\n        byte[] text = _text.ToArray();"
    )
    .unwrap();
    writeln!(o, "        fixed (BwrCommand* first = commands)\n        fixed (ulong* unit = units)\n        fixed (byte* bytes = text)\n        fixed (ulong* id = ids)\n        {{").unwrap();
    writeln!(o, "            for (int index = 0; index < commands.Length; index++)\n            {{\n                (int start, int count, int at) = _places[index];").unwrap();
    writeln!(o, "                commands[index].Units = count == 0 ? null : unit + start;\n                commands[index].Text = at < 0 ? null : bytes + at;\n            }}").unwrap();
    writeln!(
        o,
        "            return BwrNative.Submit(session, first, (uint)commands.Length, (uint)sizeof(BwrCommand), id);\n        }}\n    }}\n}}\n"
    )
    .unwrap();
}

fn py_constructors(o: &mut String) {
    writeln!(o, "\n").unwrap();
    py_doc(o, "", &paragraphs(CONSTRUCTORS_DOC));
    writeln!(o, "def _set_units(command, units):\n    ids = (c_uint64 * len(units))(*units)\n    command.units = cast(ids, POINTER(c_uint64))\n    command.unit_count = len(units)").unwrap();
    for kind in command_kinds() {
        let mut parameters: Vec<String> = Vec::new();
        if kind.acting != Acting::Nothing {
            parameters.push("units".to_owned());
        }
        parameters.extend(kind.parameters.iter().map(|(name, _)| name.to_string()));
        if kind.acting == Acting::Order {
            parameters.push("flags=0".to_owned());
        }
        let mut fields = vec![format!("kind=COMMAND_{}", kind.name)];
        if kind.acting == Acting::Order {
            fields.push("flags=flags".to_owned());
        }
        let text = |name: &str| if name == "text" || name == "path" { format!("{name}.encode(\"utf-8\")") } else { name.to_owned() };
        for (field, value) in field_values(&kind, text) {
            fields.push(format!("{field}={value}"));
        }
        writeln!(o, "\n\ndef command_{}({}):", kind.name.to_ascii_lowercase(), parameters.join(", ")).unwrap();
        writeln!(o, "    command = Command({})", fields.join(", ")).unwrap();
        if kind.acting != Acting::Nothing {
            writeln!(o, "    _set_units(command, units)").unwrap();
        }
        writeln!(o, "    return command").unwrap();
    }
}

/// The kinds that read a `BwrCommand` field, each with the name its constructor gives the field.
fn command_field_readers(field: &str) -> String {
    let readers: Vec<String> = command_kinds()
        .iter()
        .flat_map(|kind| {
            kind.parameters.iter().filter(|&&(_, place)| field_place(place).0 == field).map(|(name, _)| format!("`{}` ({name})", kind.name))
        })
        .collect();
    if readers.is_empty() {
        String::new()
    } else {
        format!(" Read by {}.", readers.join(", "))
    }
}

fn md_command_kinds(o: &mut String, constants: &Listed) {
    writeln!(o, "| Name | Value | Constructor | Meaning |\n|---|---|---|---|").unwrap();
    let kinds = command_kinds();
    for (name, value, doc) in constants {
        let kind = kinds.iter().find(|kind| kind.name == *name).expect("a constructor per kind");
        let constructor = format!("`{}({})`", constructor_name(kind), constructor_parameters(kind).join(", "));
        writeln!(o, "| `BWR_COMMAND_{name}` | {value} | {constructor} | {} |", md_cell(doc)).unwrap();
    }
    writeln!(o).unwrap();
}

fn list_intro(doc: &str) -> String {
    doc.lines().take_while(|line| !line.starts_with("- ")).collect::<Vec<_>>().join("\n")
}

fn list_entry(doc: &str, name: &str) -> String {
    let head = format!("- `{name}`:");
    let mut lines = doc.lines().skip_while(|line| !line.starts_with(&head));
    let Some(first) = lines.next() else { return String::new() };
    let mut text = first[head.len()..].trim().to_owned();
    for line in lines.take_while(|line| line.starts_with("  ")) {
        text.push(' ');
        text.push_str(line.trim());
    }
    text
}

fn paragraphs(doc: &str) -> Vec<String> {
    let doc = doc.replace("[`", "`").replace("`]", "`");
    let mut out = Vec::new();
    let mut current = String::new();
    for line in doc.lines().map(str::trim) {
        if line.is_empty() || line == "# Safety" {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            if line == "# Safety" {
                current.push_str("Safety:");
            }
            continue;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(line);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn comment_lines(paragraphs: &[String], width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, paragraph) in paragraphs.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.extend(wrap(paragraph, width));
    }
    lines
}

fn c_comment(o: &mut String, indent: &str, doc: &[String]) {
    let doc: Vec<String> = doc.iter().map(|text| text.replace("*/", "* /")).collect();
    let lines = comment_lines(&doc, WIDTH - indent.len() - 3);
    for (index, line) in lines.iter().enumerate() {
        let lead = if index == 0 { "/* " } else { "   " };
        let tail = if index + 1 == lines.len() { " */" } else { "" };
        writeln!(o, "{}", format!("{indent}{lead}{line}{tail}").trim_end()).unwrap();
    }
}

fn c_member(o: &mut String, indent: &str, declaration: &str, doc: &[String]) {
    match doc {
        [] => writeln!(o, "{indent}{declaration}").unwrap(),
        [text] if indent.len() + declaration.len() + text.len() + 7 <= WIDTH => {
            writeln!(o, "{indent}{declaration} /* {} */", text.replace("*/", "* /")).unwrap()
        }
        _ => {
            c_comment(o, indent, doc);
            writeln!(o, "{indent}{declaration}").unwrap();
        }
    }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn cs_doc(o: &mut String, indent: &str, doc: &[String]) {
    let doc: Vec<String> = doc.iter().map(|text| xml(text)).collect();
    match doc.as_slice() {
        [] => {}
        [text] if indent.len() + text.len() + 24 <= WIDTH => writeln!(o, "{indent}/// <summary>{text}</summary>").unwrap(),
        _ => {
            writeln!(o, "{indent}/// <summary>").unwrap();
            for line in comment_lines(&doc, WIDTH - indent.len() - 4) {
                writeln!(o, "{}", format!("{indent}/// {line}").trim_end()).unwrap();
            }
            writeln!(o, "{indent}/// </summary>").unwrap();
        }
    }
}

fn py_doc(o: &mut String, indent: &str, doc: &[String]) {
    for line in comment_lines(doc, WIDTH - indent.len() - 2) {
        writeln!(o, "{}", format!("{indent}# {line}").trim_end()).unwrap();
    }
}

fn md_cell(doc: &[String]) -> String {
    doc.join(" ").replace('|', "\\|")
}

type Listed = Vec<(&'static str, u64, Vec<String>)>;

struct TypeNumbers {
    name: &'static str,
    c: &'static str,
    python: &'static str,
    csharp: &'static str,
    base: &'static str,
    column: &'static str,
    entries: &'static [crate::type_numbers::TypeNumber],
}

const TYPE_NUMBERS: [TypeNumbers; 6] = [
    TypeNumbers {
        name: "Unit types",
        c: "BWR_UNIT_TYPE_",
        python: "UNIT_TYPE_",
        csharp: "UnitType",
        base: "ushort",
        column: "`unit_type`",
        entries: UNIT_TYPE,
    },
    TypeNumbers { name: "Orders", c: "BWR_ORDER_", python: "ORDER_", csharp: "Order", base: "byte", column: "`order`", entries: ORDER },
    TypeNumbers {
        name: "Weapon types",
        c: "BWR_WEAPON_TYPE_",
        python: "WEAPON_TYPE_",
        csharp: "WeaponType",
        base: "byte",
        column: "`weapon`",
        entries: WEAPON_TYPE,
    },
    TypeNumbers {
        name: "Upgrade types",
        c: "BWR_UPGRADE_TYPE_",
        python: "UPGRADE_TYPE_",
        csharp: "UpgradeType",
        base: "ushort",
        column: "`upgrade_type`",
        entries: UPGRADE_TYPE,
    },
    TypeNumbers {
        name: "Tech types",
        c: "BWR_TECH_TYPE_",
        python: "TECH_TYPE_",
        csharp: "TechType",
        base: "ushort",
        column: "`tech_type`",
        entries: TECH_TYPE,
    },
    TypeNumbers {
        name: "Player types",
        c: "BWR_PLAYER_TYPE_",
        python: "PLAYER_TYPE_",
        csharp: "PlayerType",
        base: "byte",
        column: "`player_type`",
        entries: PLAYER_TYPE,
    },
];

impl TypeNumbers {
    fn intro(&self) -> Vec<String> {
        paragraphs(&format!("{} as BWAPI 4.4 numbers them: the values of {} and the other columns that name one.", self.name, self.column))
    }

    fn listed(&self) -> Listed {
        self.entries.iter().map(|&(name, value, doc)| (name, u64::from(value), vec![doc.to_string()])).collect()
    }
}

fn listed<T: Copy + Into<u64>, const N: usize>(constants: &Constants<T, N>) -> (Vec<String>, Listed) {
    let doc = text(constants.doc);
    let entries = constants.entries.iter().map(|(name, value)| (*name, (*value).into(), paragraphs(&list_entry(&doc, name)))).collect();
    (paragraphs(&list_intro(&doc)), entries)
}

fn statuses() -> Listed {
    BwrStatus::VARIANTS
        .iter()
        .map(|&(variant, value, doc)| {
            let name: &'static str = screaming(variant).leak();
            (name, u64::from(value), paragraphs(&text(doc)))
        })
        .collect()
}

fn screaming(pascal: &str) -> String {
    let mut name = String::new();
    for (at, letter) in pascal.char_indices() {
        if at > 0 && letter.is_ascii_uppercase() {
            name.push('_');
        }
        name.push(letter.to_ascii_uppercase());
    }
    name
}

fn frame_flags() -> Listed {
    listed(&FRAME_FLAGS).1
}

macro_rules! listed_constants {
    ($($name:ident: $item:ident;)*) => {
        $(
            fn $name() -> (Vec<String>, Listed) {
                listed(&$item)
            }
        )*
    };
}

listed_constants! {
    command_flags: COMMAND_FLAGS;
    unit_kinds: COMMAND_KINDS;
    game_kinds: GAME_COMMAND_KINDS;
    result_states: RESULT_STATES;
    cheats: CHEATS;
    stage_kinds: STAGE_KINDS;
    stage_flags: STAGE_FLAGS;
    capabilities: CAPABILITIES;
    start_flags: START_FLAGS;
    lobby_modes: LOBBY_MODES;
    visibilities: VISIBILITIES;
    game_types: GAME_TYPES;
    races: RACES;
    slot_kinds: SLOT_KINDS;
    lobby_states: LOBBY_STATES;
    menu_flags: MENU_FLAGS;
    menu_kinds: MENU_KINDS;
    chat_kinds: CHAT_KINDS;
    key_actions: KEY_ACTIONS;
    mouse_actions: MOUSE_ACTIONS;
    input_kinds: INPUT_KINDS;
    input_buttons: INPUT_BUTTONS;
    shape_kinds: SHAPE_KINDS;
    shape_coordinates: SHAPE_COORDINATES;
    draw_colors: DRAW_COLORS;
    draw_resolutions: DRAW_RESOLUTIONS;
    part_bits: PART_BITS;
    image_flags: IMAGE_FLAGS;
    image_states: IMAGE_STATES;
    input_capture_flags: INPUT_CAPTURE_FLAGS;
    text_aligns: TEXT_ALIGNS;
    text_valigns: TEXT_VALIGNS;
    shape_targets: SHAPE_TARGETS;
    target_boxes: TARGET_BOXES;
    target_edges: TARGET_EDGES;
    draw_layers: DRAW_LAYERS;
    eases: EASES;
    waves: WAVES;
    game_images: GAME_IMAGES;
    filter_kinds: FILTER_KINDS;
    font_sources: FONT_SOURCES;
    value_encodings: VALUE_ENCODINGS;
}

fn source_doc(index: usize) -> String {
    let table = &TABLES[index];
    let shared = if MATCH_SOURCES & 1 << index != 0 { " Read once per match and shared by its frames." } else { "" };
    let rows = if table.rows.is_empty() { String::new() } else { format!("{} ", table.rows) };
    format!("{rows}`Bwr{}` table at `frame->{}`.{shared}", table.type_name, table.name)
}

fn c_defines(o: &mut String, prefix: &str, constants: &Listed) {
    for (name, value, doc) in constants {
        c_member(o, "", &format!("#define {prefix}{name} {value}u"), doc);
    }
}

const INPUT_CALLBACK_C: &str = "typedef int32_t (*BwrInputCallback)(const BwrInput* event, void* user);";

fn c_declaration(member: &Member) -> String {
    let (c, name) = (&member.c, member.name);
    match c.split_once('[') {
        Some((ty, count)) => format!("{ty} {name}[{count};"),
        None => format!("{c} {name};"),
    }
}

fn c_struct(o: &mut String, abi: &Struct) {
    c_comment(o, "", &paragraphs(&text(abi.doc)));
    writeln!(o, "typedef struct {} {{", abi.name).unwrap();
    for member in members(abi) {
        c_member(o, "    ", &c_declaration(&member), &paragraphs(&member.doc));
    }
    writeln!(o, "}} {};\n", abi.name).unwrap();
}

pub fn c_header() -> String {
    let mut out = String::new();
    let o = &mut out;
    writeln!(o, "/* Generated from the bwrapi engine tables and the bwrapi crate's doc comments. Do not edit. */").unwrap();
    writeln!(o, "/* bwrapi.h: C ABI {}.{} of bwrapi.dll. Reference: docs/C-ABI.md. */\n", super::ABI_MAJOR, super::ABI_MINOR).unwrap();
    for (title, text) in OVERVIEW {
        c_comment(o, "", &paragraphs(&format!("{title}: {text}")));
    }
    writeln!(o, "\n#ifndef BWRAPI_H\n#define BWRAPI_H\n\n#include <stddef.h>\n#include <stdint.h>\n").unwrap();
    writeln!(o, "#ifdef __cplusplus\nextern \"C\" {{\n#endif\n").unwrap();
    writeln!(o, "/* The ABI version this header declares; see bwr_abi_version. */").unwrap();
    writeln!(o, "#define BWR_ABI_MAJOR {}\n#define BWR_ABI_MINOR {}\n", super::ABI_MAJOR, super::ABI_MINOR).unwrap();
    c_comment(o, "", &paragraphs(&text(<BwrStatus as Documented>::DOC)));
    writeln!(o, "typedef enum BwrStatus {{").unwrap();
    for (name, value, doc) in statuses() {
        c_member(o, "    ", &format!("BWR_{name} = {value},"), &doc);
    }
    writeln!(o, "}} BwrStatus;\n").unwrap();
    c_comment(o, "", &paragraphs("BwrFrame.flags bits."));
    c_defines(o, "BWR_FRAME_FLAG_", &frame_flags());
    writeln!(o).unwrap();
    let (intro, values) = value_encodings();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_", &values);
    writeln!(o).unwrap();
    c_comment(o, "", &paragraphs("Sources for bwr_subscribe and BwrFrame.sources: source bit `i` is table `i` of BwrFrame."));
    sources(|table, index| {
        c_member(o, "", &format!("#define BWR_SOURCE_{} (1ull << {index})", table.name.to_ascii_uppercase()), &paragraphs(&source_doc(index)))
    });
    writeln!(o).unwrap();
    c_comment(o, "", &paragraphs(TEXT_CELL_DOC));
    writeln!(o, "typedef struct BwrText {{ uint32_t offset; uint32_t length; }} BwrText;\n").unwrap();
    for table in row_types() {
        c_comment(o, "", &paragraphs(table.doc));
        writeln!(o, "typedef struct Bwr{} {{\n    size_t rows;", table.type_name).unwrap();
        if table.has_text() {
            c_member(o, "    ", "const char* text;", &paragraphs(TABLE_TEXT_DOC));
        }
        for column in table.columns {
            c_member(o, "    ", &format!("const {}* {};", c_type(column.kind), column.name), &paragraphs(column.doc));
        }
        writeln!(o, "}} Bwr{};\n", table.type_name).unwrap();
    }
    c_comment(o, "", &paragraphs(&text(BwrFrame::STRUCT.doc)));
    writeln!(o, "typedef struct BwrFrame {{").unwrap();
    for member in members(&BwrFrame::STRUCT) {
        c_member(o, "    ", &c_declaration(&member), &paragraphs(&member.doc));
    }
    writeln!(o, "    /* NULL when the frame does not carry the source. */").unwrap();
    for table in TABLES {
        writeln!(o, "    const Bwr{}* {};", table.type_name, table.name).unwrap();
    }
    writeln!(o, "}} BwrFrame;\n").unwrap();
    writeln!(o, "/* A session from bwr_open or bwr_open_self; used by one thread at a time. */").unwrap();
    writeln!(o, "typedef struct BwrSession BwrSession;\n").unwrap();
    let (intro, flags) = command_flags();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_COMMAND_FLAG_", &flags);
    writeln!(o).unwrap();
    let (intro, kinds) = unit_kinds();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_COMMAND_", &kinds);
    writeln!(o).unwrap();
    let (intro, kinds) = game_kinds();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_COMMAND_", &kinds);
    writeln!(o).unwrap();
    let (intro, states) = result_states();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_RESULT_", &states);
    writeln!(o).unwrap();
    let (intro, cheats) = cheats();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_CHEAT_", &cheats);
    writeln!(o).unwrap();
    c_struct(o, &BwrCommand::STRUCT);
    c_constructors(o);
    c_struct(o, &BwrResult::STRUCT);
    c_struct(o, &BwrCursor::STRUCT);
    c_struct(o, &BwrTint::STRUCT);
    let (intro, kinds) = chat_kinds();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_CHAT_", &kinds);
    writeln!(o).unwrap();
    c_struct(o, &BwrChat::STRUCT);
    let (intro, actions) = key_actions();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_KEY_", &actions);
    writeln!(o).unwrap();
    let (intro, actions) = mouse_actions();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_MOUSE_", &actions);
    writeln!(o).unwrap();
    let (intro, kinds) = input_kinds();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_INPUT_", &kinds);
    writeln!(o).unwrap();
    let (intro, buttons) = input_buttons();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_BUTTON_", &buttons);
    writeln!(o).unwrap();
    let (intro, flags) = input_capture_flags();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_CAPTURE_FLAG_", &flags);
    writeln!(o).unwrap();
    c_struct(o, &BwrInput::STRUCT);
    c_comment(o, "", &paragraphs(&text(<BwrInputCallback as Documented>::DOC)));
    writeln!(o, "{INPUT_CALLBACK_C}\n").unwrap();
    let (intro, kinds) = shape_kinds();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_SHAPE_", &kinds);
    let (intro, coordinates) = shape_coordinates();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_COORDINATES_", &coordinates);
    let (intro, colors) = draw_colors();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_COLORS_", &colors);
    let (intro, resolutions) = draw_resolutions();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_RESOLUTION_", &resolutions);
    let (intro, kinds) = filter_kinds();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_FILTER_", &kinds);
    writeln!(o).unwrap();
    let (intro, font_kinds) = font_sources();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_FONT_SOURCE_", &font_kinds);
    writeln!(o).unwrap();
    let (intro, parts) = part_bits();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_PART_", &parts);
    writeln!(o).unwrap();
    let (intro, flags) = image_flags();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_IMAGE_FLAG_", &flags);
    writeln!(o).unwrap();
    let (intro, states) = image_states();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_IMAGE_STATE_", &states);
    writeln!(o).unwrap();
    let (intro, aligns) = text_aligns();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_ALIGN_", &aligns);
    let (intro, aligns) = text_valigns();
    c_comment(o, "", &intro);
    c_defines(o, "BWR_VALIGN_", &aligns);
    writeln!(o).unwrap();
    for ((intro, constants), prefix) in [
        (shape_targets(), "BWR_TARGET_"),
        (target_boxes(), "BWR_TARGET_BOX_"),
        (target_edges(), "BWR_TARGET_EDGE_"),
        (draw_layers(), "BWR_LAYER_"),
        (game_images(), "BWR_GAME_IMAGE_"),
        (eases(), "BWR_EASE_"),
        (waves(), "BWR_WAVE_"),
    ] {
        c_comment(o, "", &intro);
        c_defines(o, prefix, &constants);
        writeln!(o).unwrap();
    }
    c_struct(o, &BwrTargetRect::STRUCT);
    c_struct(o, &BwrPicture::STRUCT);
    c_struct(o, &BwrPictures::STRUCT);
    c_struct(o, &BwrFont::STRUCT);
    c_struct(o, &BwrGameFace::STRUCT);
    c_struct(o, &BwrShape::STRUCT);
    c_struct(o, &BwrDrawList::STRUCT);
    for ((intro, constants), prefix) in [
        (stage_kinds(), "BWR_STAGE_"),
        (stage_flags(), "BWR_STAGE_FLAG_"),
        (capabilities(), "BWR_CAP_"),
        (start_flags(), "BWR_START_FLAG_"),
        (lobby_modes(), "BWR_LOBBY_"),
        (visibilities(), "BWR_VISIBILITY_"),
        (game_types(), "BWR_GAME_TYPE_"),
        (races(), "BWR_RACE_"),
        (slot_kinds(), "BWR_SLOT_"),
        (lobby_states(), "BWR_LOBBY_STATE_"),
        (menu_flags(), "BWR_MENU_FLAG_"),
        (menu_kinds(), "BWR_MENU_KIND_"),
    ] {
        c_comment(o, "", &intro);
        c_defines(o, prefix, &constants);
        writeln!(o).unwrap();
    }
    for abi in LOBBY_STRUCTS {
        c_struct(o, &abi);
    }
    signal_items::c(o);
    for numbers in &TYPE_NUMBERS {
        c_comment(o, "", &numbers.intro());
        c_defines(o, numbers.c, &numbers.listed());
        writeln!(o).unwrap();
    }
    for function in functions() {
        c_comment(o, "", &paragraphs(&function.doc));
        writeln!(o, "{}\n", function.c).unwrap();
    }
    writeln!(o, "#ifdef __cplusplus\n}}\n#endif\n\n#endif").unwrap();
    out
}

fn cs_enum(o: &mut String, constants: &Listed) {
    for (name, value, doc) in constants {
        cs_doc(o, "    ", doc);
        writeln!(o, "    {} = {value},", pascal(name)).unwrap();
    }
}

fn cs_struct(o: &mut String, abi: &Struct) {
    cs_doc(o, "", &paragraphs(&text(abi.doc)));
    let members = members(abi);
    let unsafe_ = members.iter().any(|member| member.csharp.contains('*') || member.csharp.starts_with("fixed"));
    writeln!(o, "[StructLayout(LayoutKind.Sequential)]\npublic {}struct {}\n{{", if unsafe_ { "unsafe " } else { "" }, abi.name).unwrap();
    for member in &members {
        cs_doc(o, "    ", &paragraphs(&member.doc));
        let (cs, name) = (&member.csharp, member.name);
        match cs.split_once('[') {
            Some((ty, count)) => writeln!(o, "    public {ty} {}[{count};", pascal(name)).unwrap(),
            None => writeln!(o, "    public {cs} {};", pascal(name)).unwrap(),
        }
    }
    writeln!(o, "}}\n").unwrap();
}

pub fn csharp() -> String {
    let mut out = String::new();
    let o = &mut out;
    writeln!(o, "// Generated from the bwrapi engine tables and the bwrapi crate's doc comments. Do not edit.\n// Reference: docs/C-ABI.md.\n#nullable enable\nusing System;\nusing System.Runtime.CompilerServices;\nusing System.Runtime.InteropServices;\n").unwrap();
    writeln!(o, "namespace BwrApi.Native;\n").unwrap();
    cs_doc(o, "", &paragraphs(&text(<BwrStatus as Documented>::DOC)));
    writeln!(o, "public enum BwrStatus : uint\n{{").unwrap();
    cs_enum(o, &statuses());
    let (intro, flags) = command_flags();
    writeln!(o, "}}\n").unwrap();
    cs_doc(o, "", &intro);
    writeln!(o, "[Flags]\npublic enum BwrCommandFlags : uint\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    cs_enum(o, &flags);
    writeln!(o, "}}\n\n/// <summary>Command kinds: the unit kinds, then the game kinds.</summary>\npublic enum BwrCommandKind : uint\n{{").unwrap();
    cs_enum(o, &unit_kinds().1);
    cs_enum(o, &game_kinds().1);
    let (intro, states) = result_states();
    writeln!(o, "}}\n").unwrap();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrResultState : uint\n{{").unwrap();
    cs_enum(o, &states);
    writeln!(o, "}}\n").unwrap();
    let (intro, cheats) = cheats();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrCheat : uint\n{{").unwrap();
    cs_enum(o, &cheats);
    writeln!(o, "}}\n").unwrap();
    cs_struct(o, &BwrCommand::STRUCT);
    cs_constructors(o);
    cs_batch(o);
    cs_struct(o, &BwrResult::STRUCT);
    cs_struct(o, &BwrCursor::STRUCT);
    cs_struct(o, &BwrTint::STRUCT);
    let (intro, kinds) = chat_kinds();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrChatKind : uint\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    cs_enum(o, &kinds);
    writeln!(o, "}}\n").unwrap();
    cs_struct(o, &BwrChat::STRUCT);
    let (intro, actions) = key_actions();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrKeyAction : uint\n{{").unwrap();
    cs_enum(o, &actions);
    writeln!(o, "}}\n").unwrap();
    let (intro, actions) = mouse_actions();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrMouseAction : uint\n{{").unwrap();
    cs_enum(o, &actions);
    writeln!(o, "}}\n").unwrap();
    let (intro, kinds) = input_kinds();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrInputKind : byte\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    cs_enum(o, &kinds);
    writeln!(o, "}}\n").unwrap();
    let (intro, buttons) = input_buttons();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrButton : byte\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    cs_enum(o, &buttons);
    writeln!(o, "}}\n").unwrap();
    cs_struct(o, &BwrInput::STRUCT);
    signal_items::cs(o);
    let (intro, kinds) = shape_kinds();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrShapeKind : byte\n{{").unwrap();
    cs_enum(o, &kinds);
    let (intro, coordinates) = shape_coordinates();
    writeln!(o, "}}\n").unwrap();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrShapeCoordinates : byte\n{{").unwrap();
    cs_enum(o, &coordinates);
    writeln!(o, "}}\n").unwrap();
    let (intro, colors) = draw_colors();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrDrawColors : uint\n{{").unwrap();
    cs_enum(o, &colors);
    writeln!(o, "}}\n").unwrap();
    let (intro, resolutions) = draw_resolutions();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrDrawResolution : uint\n{{").unwrap();
    cs_enum(o, &resolutions);
    writeln!(o, "}}\n").unwrap();
    let (intro, kinds) = filter_kinds();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrFilterKind : uint\n{{").unwrap();
    cs_enum(o, &kinds);
    writeln!(o, "}}\n").unwrap();
    let (intro, font_kinds) = font_sources();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrFontSource : uint\n{{").unwrap();
    cs_enum(o, &font_kinds);
    writeln!(o, "}}\n").unwrap();
    for ((intro, aligns), name) in [
        (text_aligns(), "BwrTextAlign"),
        (text_valigns(), "BwrTextVAlign"),
        (shape_targets(), "BwrShapeTarget"),
        (target_boxes(), "BwrTargetBox"),
        (draw_layers(), "BwrDrawLayer"),
        (eases(), "BwrEase"),
        (waves(), "BwrWave"),
    ] {
        cs_doc(o, "", &intro);
        writeln!(o, "public enum {name} : byte\n{{").unwrap();
        cs_enum(o, &aligns);
        writeln!(o, "}}\n").unwrap();
    }
    cs_struct(o, &BwrTargetRect::STRUCT);
    cs_struct(o, &BwrPicture::STRUCT);
    cs_struct(o, &BwrPictures::STRUCT);
    cs_struct(o, &BwrFont::STRUCT);
    cs_struct(o, &BwrGameFace::STRUCT);
    cs_struct(o, &BwrShape::STRUCT);
    cs_struct(o, &BwrDrawList::STRUCT);
    for (intro, constants, name, base, flags) in [
        {
            let (intro, constants) = stage_kinds();
            (intro, constants, "BwrStageKind", "uint", false)
        },
        {
            let (intro, constants) = stage_flags();
            (intro, constants, "BwrStageFlags", "uint", true)
        },
        {
            let (intro, constants) = capabilities();
            (intro, constants, "BwrCapabilities", "ulong", true)
        },
        {
            let (intro, constants) = start_flags();
            (intro, constants, "BwrStartFlags", "uint", true)
        },
        {
            let (intro, constants) = lobby_modes();
            (intro, constants, "BwrLobbyMode", "uint", false)
        },
        {
            let (intro, constants) = visibilities();
            (intro, constants, "BwrVisibility", "uint", false)
        },
        {
            let (intro, constants) = game_types();
            (intro, constants, "BwrGameType", "uint", false)
        },
        {
            let (intro, constants) = races();
            (intro, constants, "BwrRace", "uint", false)
        },
        {
            let (intro, constants) = slot_kinds();
            (intro, constants, "BwrSlotKind", "uint", false)
        },
        {
            let (intro, constants) = lobby_states();
            (intro, constants, "BwrLobbyState", "uint", false)
        },
        {
            let (intro, constants) = menu_flags();
            (intro, constants, "BwrMenuFlags", "uint", true)
        },
        {
            let (intro, constants) = menu_kinds();
            (intro, constants, "BwrMenuKind", "uint", false)
        },
        {
            let (intro, constants) = part_bits();
            (intro, constants, "BwrPart", "uint", true)
        },
        {
            let (intro, constants) = image_flags();
            (intro, constants, "BwrImageFlags", "uint", true)
        },
        {
            let (intro, constants) = image_states();
            (intro, constants, "BwrImageState", "uint", false)
        },
        {
            let (intro, constants) = input_capture_flags();
            (intro, constants, "BwrCaptureFlags", "uint", true)
        },
        {
            let (intro, constants) = target_edges();
            (intro, constants, "BwrTargetEdge", "byte", true)
        },
        {
            let (intro, constants) = game_images();
            (intro, constants, "BwrGameImage", "uint", false)
        },
    ] {
        cs_doc(o, "", &intro);
        if flags {
            writeln!(o, "[Flags]").unwrap();
        }
        writeln!(o, "public enum {name} : {base}\n{{").unwrap();
        if flags {
            writeln!(o, "    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
        }
        cs_enum(o, &constants);
        writeln!(o, "}}\n").unwrap();
    }
    for numbers in &TYPE_NUMBERS {
        cs_doc(o, "", &numbers.intro());
        writeln!(o, "public enum {} : {}\n{{", numbers.csharp, numbers.base).unwrap();
        cs_enum(o, &numbers.listed());
        writeln!(o, "}}\n").unwrap();
    }
    for abi in LOBBY_STRUCTS {
        cs_struct(o, &abi);
    }
    writeln!(o, "/// <summary>Sources for Subscribe and BwrFrame.Sources: bit i is table i of BwrFrame.</summary>\n[Flags]\npublic enum BwrSource : ulong\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    sources(|table, index| {
        cs_doc(o, "    ", &paragraphs(&source_doc(index)));
        writeln!(o, "    {} = 1UL << {index},", pascal(table.name)).unwrap()
    });
    writeln!(o, "}}\n\n/// <summary>BwrFrame.Flags bits.</summary>\n[Flags]\npublic enum BwrFrameFlags : uint\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    cs_enum(o, &frame_flags());
    writeln!(o, "}}\n").unwrap();
    let (intro, values) = value_encodings();
    cs_doc(o, "", &intro);
    writeln!(o, "public enum BwrValueEncoding : uint\n{{").unwrap();
    cs_enum(o, &values);
    writeln!(o, "}}\n").unwrap();
    cs_doc(o, "", &paragraphs(TEXT_CELL_DOC));
    writeln!(o, "[StructLayout(LayoutKind.Sequential)]\npublic readonly struct BwrText\n{{\n    /// <summary>The first byte of the text in its table's text.</summary>\n    public readonly uint Offset;\n    /// <summary>The bytes of the text, without its NUL.</summary>\n    public readonly uint Length;\n}}\n").unwrap();
    writeln!(o, "/// <summary>A text column of a frame table: the text of each row, valid while the frame lease is held.</summary>\npublic readonly unsafe ref struct BwrTextColumn\n{{\n    private readonly byte* _text;\n    private readonly BwrText* _cells;\n\n    internal BwrTextColumn(byte* text, BwrText* cells, int length)\n    {{\n        _text = text;\n        _cells = cells;\n        Length = length;\n    }}\n\n    /// <summary>The rows of the column.</summary>\n    public int Length {{ get; }}\n\n    /// <summary>The cells of the column: where each row's text lies in its table's text.</summary>\n    public ReadOnlySpan<BwrText> Cells => new(_cells, Length);\n\n    /// <summary>The UTF-8 bytes of row <paramref name=\"row\"/>'s text.</summary>\n    public ReadOnlySpan<byte> Utf8(int row)\n    {{\n        BwrText cell = Cells[row];\n        return new(_text + cell.Offset, checked((int)cell.Length));\n    }}\n\n    /// <summary>Row <paramref name=\"row\"/>'s text.</summary>\n    public string this[int row] => System.Text.Encoding.UTF8.GetString(Utf8(row));\n}}\n").unwrap();
    for table in row_types() {
        cs_doc(o, "", &paragraphs(table.doc));
        writeln!(o, "[StructLayout(LayoutKind.Sequential)]\npublic readonly unsafe struct Bwr{}\n{{\n    /// <summary>The cells of each column.</summary>\n    public readonly nuint Rows;", table.type_name).unwrap();
        if table.has_text() {
            writeln!(o, "    private readonly byte* _text;").unwrap();
        }
        for column in table.columns {
            writeln!(o, "    private readonly {}* _{};", cs_type(column.kind), column.name).unwrap();
        }
        for column in table.columns {
            cs_doc(o, "    ", &paragraphs(column.doc));
            if column.kind == CellKind::Text {
                writeln!(o, "    public BwrTextColumn {} => new(_text, _{}, checked((int)Rows));", pascal(column.name), column.name).unwrap();
                continue;
            }
            writeln!(
                o,
                "    public ReadOnlySpan<{ty}> {} => new(_{}, checked((int)Rows));",
                pascal(column.name),
                column.name,
                ty = cs_type(column.kind)
            )
            .unwrap();
        }
        writeln!(o, "}}\n").unwrap();
    }
    cs_doc(o, "", &paragraphs(&text(BwrFrame::STRUCT.doc)));
    writeln!(o, "[StructLayout(LayoutKind.Sequential)]\npublic readonly unsafe struct BwrFrame\n{{").unwrap();
    for member in members(&BwrFrame::STRUCT) {
        let name = member.name;
        if member.csharp.starts_with("fixed byte") {
            writeln!(o, "    private readonly byte _{name}0, _{name}1, _{name}2;").unwrap();
        } else {
            cs_doc(o, "    ", &paragraphs(&member.doc));
            writeln!(o, "    public readonly {} {};", member.csharp, pascal(name)).unwrap();
        }
    }
    for table in TABLES {
        writeln!(o, "    private readonly Bwr{}* _{};", table.type_name, table.name).unwrap();
    }
    for table in TABLES {
        writeln!(
            o,
            "    /// <summary>Null when the frame does not carry the source.</summary>\n    public Bwr{ty}? {} => _{} == null ? null : *_{};",
            pascal(table.name),
            table.name,
            table.name,
            ty = table.type_name
        )
        .unwrap();
    }
    writeln!(o, "}}\n").unwrap();
    writeln!(o, "/// <summary>The functions of bwrapi.dll.</summary>\npublic static unsafe partial class BwrNative\n{{\n    /// <summary>The library the functions load from.</summary>\n    public const string Library = \"bwrapi\";\n    /// <summary>The major ABI version of these declarations; see bwr_abi_version.</summary>\n    public const uint AbiMajor = {};", super::ABI_MAJOR).unwrap();
    for function in functions() {
        cs_doc(o, "    ", &paragraphs(&function.doc));
        writeln!(o, "    [UnmanagedCallConv(CallConvs = new[] {{ typeof(CallConvCdecl) }})]\n    {}", function.csharp).unwrap();
    }
    writeln!(o, "}}").unwrap();
    out
}

fn py_constants(o: &mut String, prefix: &str, constants: &Listed) {
    for (name, value, doc) in constants {
        py_doc(o, "", doc);
        writeln!(o, "{prefix}{name} = {value}").unwrap();
    }
}

fn py_struct(o: &mut String, abi: &Struct) {
    writeln!(o, "\n").unwrap();
    py_doc(o, "", &paragraphs(&text(abi.doc)));
    writeln!(o, "class {}(Structure):\n    _fields_ = [", abi.python()).unwrap();
    for member in members(abi) {
        py_doc(o, "        ", &paragraphs(&member.doc));
        writeln!(o, "        (\"{}\", {}),", member.name, member.python).unwrap();
    }
    writeln!(o, "    ]").unwrap();
}

/// The ctypes names the bindings import: those the wrapper takes from them, and every ctypes type `body` names.
fn ctypes_imports(body: &str) -> String {
    const TYPES: [&str; 18] = [
        "c_bool",
        "c_byte",
        "c_char",
        "c_char_p",
        "c_double",
        "c_float",
        "c_int8",
        "c_int16",
        "c_int32",
        "c_int64",
        "c_size_t",
        "c_ubyte",
        "c_uint8",
        "c_uint16",
        "c_uint32",
        "c_uint64",
        "c_void_p",
        "c_wchar_p",
    ];
    let mut names = vec!["CFUNCTYPE", "POINTER", "Structure", "cast", "c_char", "c_char_p", "c_size_t", "c_void_p"];
    for word in body.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if TYPES.contains(&word) && !names.contains(&word) {
            names.push(word);
        }
    }
    names[4..].sort_unstable();
    names.join(", ")
}

pub fn python() -> String {
    let mut body = String::new();
    let o = &mut body;
    writeln!(o, "ABI_MAJOR = {}\n", super::ABI_MAJOR).unwrap();

    py_constants(o, "STATUS_", &statuses());
    py_constants(o, "FRAME_FLAG_", &frame_flags());
    py_constants(o, "", &value_encodings().1);
    sources(|table, index| {
        py_doc(o, "", &paragraphs(&source_doc(index)));
        writeln!(o, "SOURCE_{} = 1 << {index}", table.name.to_ascii_uppercase()).unwrap()
    });
    py_constants(o, "COMMAND_FLAG_", &command_flags().1);
    py_constants(o, "COMMAND_", &unit_kinds().1);
    py_constants(o, "COMMAND_", &game_kinds().1);
    py_constants(o, "RESULT_", &result_states().1);
    py_constants(o, "CHEAT_", &cheats().1);
    py_constants(o, "CHAT_", &chat_kinds().1);
    py_constants(o, "KEY_", &key_actions().1);
    py_constants(o, "MOUSE_", &mouse_actions().1);
    py_constants(o, "INPUT_", &input_kinds().1);
    py_constants(o, "BUTTON_", &input_buttons().1);
    py_constants(o, "SHAPE_", &shape_kinds().1);
    py_constants(o, "COORDINATES_", &shape_coordinates().1);
    py_constants(o, "COLORS_", &draw_colors().1);
    py_constants(o, "RESOLUTION_", &draw_resolutions().1);
    py_constants(o, "PART_", &part_bits().1);
    py_constants(o, "IMAGE_FLAG_", &image_flags().1);
    py_constants(o, "IMAGE_STATE_", &image_states().1);
    py_constants(o, "CAPTURE_FLAG_", &input_capture_flags().1);
    py_constants(o, "ALIGN_", &text_aligns().1);
    py_constants(o, "VALIGN_", &text_valigns().1);
    py_constants(o, "TARGET_", &shape_targets().1);
    py_constants(o, "TARGET_BOX_", &target_boxes().1);
    py_constants(o, "TARGET_EDGE_", &target_edges().1);
    py_constants(o, "LAYER_", &draw_layers().1);
    py_constants(o, "GAME_IMAGE_", &game_images().1);
    py_constants(o, "EASE_", &eases().1);
    py_constants(o, "WAVE_", &waves().1);
    py_constants(o, "FILTER_", &filter_kinds().1);
    py_constants(o, "FONT_SOURCE_", &font_sources().1);
    py_constants(o, "STAGE_", &stage_kinds().1);
    py_constants(o, "STAGE_FLAG_", &stage_flags().1);
    py_constants(o, "CAP_", &capabilities().1);
    py_constants(o, "START_FLAG_", &start_flags().1);
    py_constants(o, "LOBBY_", &lobby_modes().1);
    py_constants(o, "VISIBILITY_", &visibilities().1);
    py_constants(o, "GAME_TYPE_", &game_types().1);
    py_constants(o, "RACE_", &races().1);
    py_constants(o, "SLOT_", &slot_kinds().1);
    py_constants(o, "LOBBY_STATE_", &lobby_states().1);
    py_constants(o, "MENU_FLAG_", &menu_flags().1);
    py_constants(o, "MENU_KIND_", &menu_kinds().1);
    for numbers in &TYPE_NUMBERS {
        py_constants(o, numbers.python, &numbers.listed());
    }
    py_struct(o, &BwrCommand::STRUCT);
    py_constructors(o);
    py_struct(o, &BwrResult::STRUCT);
    py_struct(o, &BwrCursor::STRUCT);
    py_struct(o, &BwrTint::STRUCT);
    py_struct(o, &BwrTargetRect::STRUCT);
    py_struct(o, &BwrPicture::STRUCT);
    py_struct(o, &BwrPictures::STRUCT);
    py_struct(o, &BwrFont::STRUCT);
    py_struct(o, &BwrGameFace::STRUCT);
    py_struct(o, &BwrChat::STRUCT);
    py_struct(o, &BwrInput::STRUCT);
    signal_items::py(o);
    py_struct(o, &BwrShape::STRUCT);
    py_struct(o, &BwrDrawList::STRUCT);
    for abi in LOBBY_STRUCTS {
        py_struct(o, &abi);
    }
    writeln!(o, "\n").unwrap();
    py_doc(o, "", &paragraphs(TEXT_CELL_DOC));
    writeln!(o, "class Text(Structure):\n    _fields_ = [(\"offset\", c_uint32), (\"length\", c_uint32)]").unwrap();
    for table in row_types() {
        writeln!(o, "\n").unwrap();
        py_doc(o, "", &paragraphs(table.doc));
        writeln!(o, "class {}(Structure):\n    _fields_ = [\n        (\"rows\", c_size_t),", table.type_name).unwrap();
        if table.has_text() {
            py_doc(o, "        ", &paragraphs(TABLE_TEXT_DOC));
            writeln!(o, "        (\"text\", c_void_p),").unwrap();
        }
        for column in table.columns {
            py_doc(o, "        ", &paragraphs(column.doc));
            writeln!(o, "        (\"{}\", POINTER({})),", column.name, py_type(column.kind)).unwrap();
        }
        writeln!(o, "    ]").unwrap();
    }
    writeln!(o, "\n").unwrap();
    py_doc(o, "", &paragraphs(&text(BwrFrame::STRUCT.doc)));
    writeln!(o, "class Frame(Structure):\n    _fields_ = [").unwrap();
    for member in members(&BwrFrame::STRUCT) {
        py_doc(o, "        ", &paragraphs(&member.doc));
        writeln!(o, "        (\"{}\", {}),", member.name, member.python).unwrap();
    }
    writeln!(o, "        # NULL when the frame does not carry the source.").unwrap();
    for table in TABLES {
        writeln!(o, "        (\"{}\", POINTER({})),", table.name, table.type_name).unwrap();
    }
    writeln!(o, "    ]\n\n\nSIGNATURES = {{").unwrap();
    for function in functions() {
        py_doc(o, "    ", &paragraphs(&function.doc));
        writeln!(o, "    \"{}\": ({}, {}),", function.name, function.py_result, function.py_args).unwrap();
    }
    writeln!(o, "}}").unwrap();
    let mut out = String::new();
    writeln!(
        out,
        "\"\"\"Generated from the bwrapi engine tables and the bwrapi crate's doc comments. Do not edit.\n\nReference: docs/C-ABI.md.\n\"\"\"\n"
    )
    .unwrap();
    writeln!(out, "from ctypes import {}\n", ctypes_imports(&body)).unwrap();
    out + &body
}

fn md_constants(o: &mut String, prefix: &str, constants: &Listed) {
    writeln!(o, "| Name | Value | Meaning |\n|---|---|---|").unwrap();
    for (name, value, doc) in constants {
        writeln!(o, "| `{prefix}{name}` | {value} | {} |", md_cell(doc)).unwrap();
    }
    writeln!(o).unwrap();
}

fn md_paragraphs(o: &mut String, doc: &[String]) {
    for paragraph in doc {
        writeln!(o, "{paragraph}\n").unwrap();
    }
}

fn md_struct(o: &mut String, abi: &Struct) {
    writeln!(o, "### `{}`\n", abi.name).unwrap();
    md_paragraphs(o, &paragraphs(&text(abi.doc)));
    writeln!(o, "| Field | Type | Meaning |\n|---|---|---|").unwrap();
    for member in members(abi) {
        writeln!(o, "| `{}` | `{}` | {} |", member.name, member.c, md_cell(&paragraphs(&member.doc))).unwrap();
    }
    writeln!(o).unwrap();
}

pub fn markdown() -> String {
    let mut out = String::new();
    let o = &mut out;
    writeln!(
        o,
        "<!-- Generated from crates/ffi and the engine table definitions. Do not edit.\n     Regenerate from the repository root: {REGENERATE} -->\n"
    )
    .unwrap();
    writeln!(o, "# BWRAPI C ABI {}.{} reference\n", super::ABI_MAJOR, super::ABI_MINOR).unwrap();
    writeln!(
        o,
        "`bwrapi.h` declares the C ABI of `bwrapi.dll`, one header for x64 and x86 games. The same definitions \
                 generate this page, the header, the Python declarations (`bwrapi/_native.py`) and the .NET declarations \
                 (`Native.g.cs`), so their comments match it.\n"
    )
    .unwrap();
    writeln!(o, "Contents: [Overview](#overview) · [Find a call by task](#find-a-call-by-task) · [Functions](#functions) · [Status codes](#status-codes) · \
                 [Frames](#frames) · [Sources](#sources) · [Commands](#commands) · [Chat](#chat) · [Keys and mouse](#keys-and-mouse) · [Drawing](#drawing) · \
                 [Events and sounds](#events-and-sounds) · [In-game modules](#in-game-modules) · [Stage and lobby](#stage-and-lobby) · [Type numbers](#type-numbers)\n").unwrap();

    writeln!(o, "## Overview\n").unwrap();
    for (title, text) in OVERVIEW {
        writeln!(o, "**{title}.** {}\n", paragraphs(text).join(" ")).unwrap();
    }

    writeln!(o, "## Find a call by task\n").unwrap();
    writeln!(o, "| Task | Functions | Types | Section |\n|---|---|---|---|").unwrap();
    for (task, functions, types, section) in TASKS {
        writeln!(o, "| {task} | {} | {types} | {section} |", task_functions(functions)).unwrap();
    }
    writeln!(o).unwrap();

    writeln!(o, "## Functions\n").unwrap();
    for function in functions() {
        writeln!(o, "### `{}`\n\n```c\n{}\n```\n", function.name, function.c).unwrap();
        md_paragraphs(o, &paragraphs(&function.doc));
        if function.name == "bwr_panel_close" {
            writeln!(
                o,
                "#### Panel messages

{}",
                include_str!("panel_messages.md")
            )
            .unwrap();
        }
    }

    writeln!(o, "## Status codes\n").unwrap();
    md_paragraphs(o, &paragraphs(&text(<BwrStatus as Documented>::DOC)));
    md_constants(o, "BWR_", &statuses());

    writeln!(o, "## Frames\n\n### `BwrFrame`\n").unwrap();
    md_paragraphs(o, &paragraphs(&text(BwrFrame::STRUCT.doc)));
    writeln!(o, "| Field | Type | Meaning |\n|---|---|---|").unwrap();
    for member in members(&BwrFrame::STRUCT) {
        writeln!(o, "| `{}` | `{}` | {} |", member.name, member.c, md_cell(&paragraphs(&member.doc))).unwrap();
    }
    let last = TABLES.last().map_or("", |table| table.name);
    writeln!(o, "| `players` .. `{last}` | `const Bwr*Table*` | One table pointer per source, in source bit order; NULL when the frame does not carry the source. |\n").unwrap();
    writeln!(o, "### Frame flags\n").unwrap();
    md_constants(o, "BWR_FRAME_FLAG_", &frame_flags());
    let (intro, values) = value_encodings();
    writeln!(o, "### Value encodings\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_", &values);
    writeln!(o, "### Text\n").unwrap();
    md_paragraphs(o, &paragraphs(TEXT_CELL_DOC));
    md_paragraphs(o, &paragraphs(&format!("A table with a text column has `const char* text` after `rows`: {TABLE_TEXT_DOC} .NET: a text column is a `BwrTextColumn`, whose indexer gives a row's text. Python: `bwrapi.native.text(table, cell)`.")));
    writeln!(o, "## In-game modules\n").unwrap();
    writeln!(o, "`bwr_open_self`, `bwr_frame_callback_set`, `bwr_loop_callback_set`, `bwr_input_callback_set`, `bwr_render_callback_set` work only in a DLL running inside the game (`BWR_CAP_CALLBACKS`), and `bwr_text_size` measures the game's own font (font 0) only there. The drawing and input calls (`bwr_draw`, `bwr_image_*`, `bwr_font_set`, `bwr_text_size`, `bwr_filter_set`, `bwr_ui_hide`, `bwr_tint_set`, `bwr_cursor_*`, `bwr_target_read`, `bwr_target_unwatch`, `bwr_input_capture`, `bwr_input_poll`, `bwr_render_wait`) and chat capture (`bwr_chat_capture`, `bwr_chat_next`, `BWR_CAP_CHAT`) work in a `bwr_open` session of another process too, which hands them to the in-game DLL (`BWR_CAP_SCREEN`; `BWR_CAP_SCREEN_PARTS` for the parts past the HUD, the tints, the cursor and the targets). Load one with `bwrapi-inject <pid> <module>.dll <export>` or `bwr_inject`; the `bwrapi.dll` beside it is injected first when the game does not run one yet (a game started with `bwr_start` has it already).\n").unwrap();
    writeln!(o, "`bwrapi-inject.exe` ships beside `bwrapi.dll` in the `x64` and `x86` folders of `bwrapi-windows.zip`; use the one of the game's bit width, with the module beside it.\n").unwrap();
    writeln!(o, "`<export>` is a `WH_CALLWNDPROC` hook procedure, called on the game thread. It pins its own DLL so the module stays loaded, opens a session with `bwr_open_self`, subscribes, sets the frame callback once, and passes the message on with `CallNextHookEx`. A complete module: `in_game_module.c`, in C, which draws text and a box and sends a chat line, with its build and injection lines (`examples/c/` in the repository, `examples/` in `bwrapi-windows.zip`).\n").unwrap();

    let internal: Vec<String> = INTERNAL_EXPORTS.iter().map(|name| format!("`{name}`")).collect();
    writeln!(
        o,
        "`bwrapi.dll` also exports {}: the entry points the window hook, `bwr_start` and the start-up code of a game call. They are not in the header, and a program does not call them.\n",
        internal.join(", ")
    )
    .unwrap();

    writeln!(o, "## Sources\n").unwrap();
    writeln!(o, "`bwr_subscribe` takes the `BWR_SOURCE_*` bits; source bit `i` is table `i` of `BwrFrame`. The numbers in columns such as `unit_type`, `order` and `tech_type` are named in [Type numbers](#type-numbers).\n").unwrap();
    writeln!(o, "| Bit | Source | Table | Rows |\n|---|---|---|---|").unwrap();
    sources(|table, index| {
        writeln!(
            o,
            "| {index} | [`BWR_SOURCE_{}`](#bwr_source_{}) | `Bwr{}` at `frame->{}` | {} |",
            table.name.to_ascii_uppercase(),
            table.name,
            table.type_name,
            table.name,
            md_cell(&paragraphs(source_rows(table)))
        )
        .unwrap()
    });
    writeln!(o).unwrap();
    sources(|table, index| {
        writeln!(o, "### BWR_SOURCE_{}\n", table.name.to_ascii_uppercase()).unwrap();
        md_paragraphs(o, &paragraphs(source_rows(table)));
        md_paragraphs(o, &paragraphs(&source_doc(index)));
        writeln!(o, "| Column | Type | Meaning |\n|---|---|---|").unwrap();
        for column in table.columns {
            writeln!(o, "| `{}` | `{}` | {} |", column.name, c_type(column.kind), md_cell(&paragraphs(column.doc))).unwrap();
        }
        writeln!(o).unwrap();
    });

    writeln!(o, "## Commands\n").unwrap();
    md_struct(o, &BwrCommand::STRUCT);
    md_paragraphs(o, &paragraphs(CONSTRUCTORS_DOC));
    let (intro, flags) = command_flags();
    writeln!(o, "### Command flags\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_COMMAND_FLAG_", &flags);
    let (intro, kinds) = unit_kinds();
    writeln!(o, "### Unit commands\n").unwrap();
    md_paragraphs(o, &intro);
    md_command_kinds(o, &kinds);
    let (intro, kinds) = game_kinds();
    writeln!(o, "### Game commands\n").unwrap();
    md_paragraphs(o, &intro);
    md_command_kinds(o, &kinds);
    md_struct(o, &BwrResult::STRUCT);
    let (intro, states) = result_states();
    writeln!(o, "### Result states\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_RESULT_", &states);
    let (intro, cheats) = cheats();
    writeln!(o, "### Cheats\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_CHEAT_", &cheats);

    writeln!(o, "## Chat\n").unwrap();
    md_struct(o, &BwrChat::STRUCT);
    let (intro, kinds) = chat_kinds();
    writeln!(o, "### Chat kinds\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_CHAT_", &kinds);

    writeln!(o, "## Keys and mouse\n").unwrap();
    let (intro, actions) = key_actions();
    writeln!(o, "### Key actions\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_KEY_", &actions);
    let (intro, actions) = mouse_actions();
    writeln!(o, "### Mouse actions\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_MOUSE_", &actions);
    md_struct(o, &BwrInput::STRUCT);
    md_paragraphs(o, &paragraphs(&text(<BwrInputCallback as Documented>::DOC)));
    writeln!(o, "```c\n{INPUT_CALLBACK_C}\n```\n").unwrap();
    let (intro, kinds) = input_kinds();
    writeln!(o, "### Input kinds\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_INPUT_", &kinds);
    let (intro, buttons) = input_buttons();
    writeln!(o, "### Mouse buttons\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_BUTTON_", &buttons);
    let (intro, flags) = input_capture_flags();
    writeln!(o, "### Capture flags\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_CAPTURE_FLAG_", &flags);

    writeln!(o, "## Drawing\n").unwrap();
    md_struct(o, &BwrShape::STRUCT);
    let (intro, kinds) = shape_kinds();
    writeln!(o, "### Shape kinds\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_SHAPE_", &kinds);
    let (intro, coordinates) = shape_coordinates();
    writeln!(o, "### Coordinates\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_COORDINATES_", &coordinates);
    md_struct(o, &BwrDrawList::STRUCT);
    let (intro, colors) = draw_colors();
    writeln!(o, "### Colors\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_COLORS_", &colors);
    let (intro, resolutions) = draw_resolutions();
    writeln!(o, "### Resolutions\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_RESOLUTION_", &resolutions);
    let (intro, parts) = part_bits();
    writeln!(o, "### Screen parts\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_PART_", &parts);
    md_struct(o, &BwrCursor::STRUCT);
    md_struct(o, &BwrTint::STRUCT);
    let (intro, flags) = image_flags();
    writeln!(o, "### Image flags\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_IMAGE_FLAG_", &flags);
    let (intro, states) = image_states();
    writeln!(o, "### Image states\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_IMAGE_STATE_", &states);
    for ((intro, constants), title, prefix) in [
        (shape_targets(), "Targets", "BWR_TARGET_"),
        (target_boxes(), "Target boxes", "BWR_TARGET_BOX_"),
        (target_edges(), "Target edges", "BWR_TARGET_EDGE_"),
        (draw_layers(), "Layers", "BWR_LAYER_"),
        (game_images(), "Game images", "BWR_GAME_IMAGE_"),
        (eases(), "Eases", "BWR_EASE_"),
        (waves(), "Waves", "BWR_WAVE_"),
    ] {
        writeln!(o, "### {title}\n").unwrap();
        md_paragraphs(o, &intro);
        md_constants(o, prefix, &constants);
    }
    md_struct(o, &BwrTargetRect::STRUCT);
    md_struct(o, &BwrPicture::STRUCT);
    md_struct(o, &BwrPictures::STRUCT);
    md_struct(o, &BwrFont::STRUCT);
    let (intro, font_kinds) = font_sources();
    writeln!(o, "### Font sources\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_FONT_SOURCE_", &font_kinds);
    md_struct(o, &BwrGameFace::STRUCT);
    for ((intro, aligns), title, prefix) in
        [(text_aligns(), "Text alignment", "BWR_ALIGN_"), (text_valigns(), "Text vertical alignment", "BWR_VALIGN_")]
    {
        writeln!(o, "### {title}\n").unwrap();
        md_paragraphs(o, &intro);
        md_constants(o, prefix, &aligns);
    }
    let (intro, kinds) = filter_kinds();
    writeln!(o, "### Filter kinds\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_FILTER_", &kinds);

    signal_items::md(o);

    writeln!(o, "## Stage and lobby\n").unwrap();
    md_struct(o, &BwrStage::STRUCT);
    for (title, prefix, (intro, constants)) in
        [("Stages", "BWR_STAGE_", stage_kinds()), ("Stage flags", "BWR_STAGE_FLAG_", stage_flags()), ("Capabilities", "BWR_CAP_", capabilities())]
    {
        writeln!(o, "### {title}\n").unwrap();
        md_paragraphs(o, &intro);
        md_constants(o, prefix, &constants);
    }
    md_struct(o, &BwrStartOptions::STRUCT);
    let (intro, constants) = start_flags();
    writeln!(o, "### Start flags\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_START_FLAG_", &constants);
    md_struct(o, &BwrRunningGame::STRUCT);
    md_struct(o, &BwrLobbyConfig::STRUCT);
    for (title, prefix, (intro, constants)) in [
        ("Lobby modes", "BWR_LOBBY_", lobby_modes()),
        ("Visibilities", "BWR_VISIBILITY_", visibilities()),
        ("Game types", "BWR_GAME_TYPE_", game_types()),
        ("Races", "BWR_RACE_", races()),
    ] {
        writeln!(o, "### {title}\n").unwrap();
        md_paragraphs(o, &intro);
        md_constants(o, prefix, &constants);
    }
    md_struct(o, &BwrLobbySlot::STRUCT);
    md_struct(o, &BwrLobby::STRUCT);
    for (title, prefix, (intro, constants)) in [("Slot kinds", "BWR_SLOT_", slot_kinds()), ("Lobby states", "BWR_LOBBY_STATE_", lobby_states())] {
        writeln!(o, "### {title}\n").unwrap();
        md_paragraphs(o, &intro);
        md_constants(o, prefix, &constants);
    }
    md_struct(o, &BwrMatchConfig::STRUCT);
    md_struct(o, &BwrMatchPlayer::STRUCT);
    md_struct(o, &BwrMenuControl::STRUCT);
    let (intro, flags) = menu_flags();
    writeln!(o, "### Menu flags\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_MENU_FLAG_", &flags);
    let (intro, kinds) = menu_kinds();
    writeln!(o, "### Menu kinds\n").unwrap();
    md_paragraphs(o, &intro);
    md_constants(o, "BWR_MENU_KIND_", &kinds);

    writeln!(o, "## Type numbers\n").unwrap();
    writeln!(
        o,
        "Columns such as `unit_type`, `order`, `weapon`, `upgrade_type`, `tech_type` and `player_type` hold the numbers BWAPI 4.4 gives its unit types, \
         orders, weapon types, upgrade types, tech types and player types. Each constant below is the BWAPI name in capitals, words separated by `_`.\n"
    )
    .unwrap();
    for numbers in &TYPE_NUMBERS {
        writeln!(o, "### {}\n", numbers.name).unwrap();
        md_paragraphs(o, &numbers.intro());
        md_constants(o, numbers.c, &numbers.listed());
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let lower = part.to_ascii_lowercase();
            let mut chars = lower.chars();
            chars.next().map_or(String::new(), |first| first.to_ascii_uppercase().to_string() + chars.as_str())
        })
        .collect()
}
