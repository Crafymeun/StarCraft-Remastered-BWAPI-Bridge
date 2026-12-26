<!-- Generated from crates/ffi and the engine table definitions. Do not edit.
     Regenerate from the repository root: cargo xtask build -->

# BWRAPI C ABI 1.0 reference

`bwrapi.h` declares the C ABI of `bwrapi.dll`, one header for x64 and x86 games. The same definitions generate this page, the header, the Python declarations (`bwrapi/_native.py`) and the .NET declarations (`Native.g.cs`), so their comments match it.

Contents: [Overview](#overview) · [Find a call by task](#find-a-call-by-task) · [Functions](#functions) · [Status codes](#status-codes) · [Frames](#frames) · [Sources](#sources) · [Commands](#commands) · [Chat](#chat) · [Keys and mouse](#keys-and-mouse) · [Drawing](#drawing) · [Events and sounds](#events-and-sounds) · [In-game modules](#in-game-modules) · [Stage and lobby](#stage-and-lobby) · [Type numbers](#type-numbers)

## Overview

**Sessions.** `bwr_open(pid)` opens a running game from any process; `bwr_open_self` opens the calling process from code running inside the game. A session is used by one thread at a time. A call that can fail returns a `BwrStatus`; every status other than `BWR_OK` comes with that call's message in `bwr_last_error`.

**Versions and sizes.** A program works with a `bwrapi.dll` whose major version (`bwr_abi_version() >> 16`) is the header's `BWR_ABI_MAJOR`. A minor version only adds: fields at the end of a struct that starts with `size`, columns at the end of a table, and sources, functions and constants; a program that uses one checks that the DLL's minor version is at least the one that added it. A struct passed alone starts with `size`, the caller's `sizeof`: the DLL reads or writes that many bytes, at most its own struct, so a program built with an older or newer header works with the DLL. An array's elements have no `size`; the call or struct that takes the array takes the caller's `sizeof` of its element once, beside the count. A size below the struct of ABI 1.0 fails with `BWR_INVALID`, and so does a value the DLL does not know: a bit or a value no constant of its field names, or a `reserved` field that is not 0. Only `bwr_subscribe` keeps source bits it does not know.

**Sources and frames.** `bwr_subscribe` selects sources (`BWR_SOURCE_*`); each is one column table. `bwr_acquire` reads them into a frame: a header and one table pointer per source, NULL when the frame does not carry it. A table is `rows`, then `text` when it has a text column, then one array per column; cell `i` of every column belongs to row `i`. The frame stays valid and unchanged until `bwr_release`. TERRAIN, WALKABILITY, REGIONS, REGION_NEIGHBORS, SOUND_EFFECTS, the DAT_* rule tables and the TRIGGERS, TRIGGER_CONDITIONS and TRIGGER_ACTIONS tables are read once per match and shared by its frames. SPRITES, IMAGES, the rule tables and the trigger tables cost the most to read; a session that does not subscribe to them pays nothing for them.

**Values.** Positions are map pixels unless a column says build tiles (32 pixels) or walk tiles (8 pixels); unit x/y are the unit's center. Unit types, orders, techs, upgrades and bullet types are the game's ids, which are BWAPI's numbering. Unit ids are `(slot + 1) | uniqueness << 16`, the same for a unit's whole life. Flag columns are `uint8_t` 0 or 1.

**None and unknown.** A cell says that nothing is there with the none of its kind: 0 for a unit id, an amount, a timer and a flag, and BWAPI's None for an id of the game (228 for a unit type, 44 for a tech, 61 for an upgrade, 130 for a weapon). That is also what a row reads whose unit type never has the thing: the energy of a Marine is 0, its tech 44. A cell that could not be read, or that the game's own table has no entry for, holds the sentinel of its type and is called unknown: unsigned columns the type maximum (`UINT8_MAX`, `UINT16_MAX`, `UINT32_MAX`, `UINT64_MAX`), signed columns the minimum (`INT16_MIN`, `INT32_MIN`), float columns NaN, flags 255, text empty. Positions, player ids and indexes have no none of their own, so one that is not there reads the sentinel too; its column or field says when.

**Text.** All text is UTF-8 and whole: nothing is cut to a fixed size but text a caller's buffer cannot hold, which the call reports. Text the call takes is NUL-terminated, except `BwrDrawList.text`, which `text_bytes` bounds. A frame table's text cell (`BwrText`) points into its table's `text`, each text followed by a NUL. A row of `bwr_menu_read` (`text`) or `bwr_game_font_read` (`family`) carries its text NUL-terminated beside its length in bytes, held by the session until the next call of the same function on it or `bwr_close`. Text the game keeps in an older code page is converted as the game itself reads it, and text no code page reads is empty. A call that writes text takes `buffer`, `capacity` and `out_length`: it writes what fits, NUL-terminated and cut at a character boundary, and sets `*out_length` to the whole length in bytes without the NUL, so a length of `capacity` or more means the text was cut. `buffer` may be NULL with a `capacity` of 0 to ask for the length. A call that fills an array of rows takes `capacity` and an `out_` count the same way.

**Names.** `bwr_<part>_<what>` is a call on one part of the game: `lobby`, `match`, `menu`, `panel`, `result`, `chat`, `config`, `file`, `game`, `replay`, `instance`, `input`, `render`, `events`, `sound`, `image`, `font`, `text`, `cursor`, `target`, `world`. The calls on the session itself (opening, frames, drawing, hiding and tinting the game's screen) have no part. A parameter named `out` or `out_...` is written by the call.

**Step loop.** From another process: `bwr_step` waits for the next game frame, `bwr_acquire` reads it, `bwr_release` returns it. Inside the game, `bwr_frame_callback_set` runs a callback once per game frame on the game thread while the game waits, and the callback makes the same calls; `bwr_loop_callback_set` does the same on the passes that advance no frame (menus, pause, waiting for a turn). Replacing or removing a callback from another thread, `bwr_close` among them, returns once a call of it in progress has returned, and it is not called again; inside a callback it returns at once.

**Commands.** They need a game running the in-game DLL (`bwrapi.dll` inside the game, for example loaded with `bwr_inject`). `bwr_submit` queues `BwrCommand`s and returns their ids at once; they run at the next frame boundary, or right after the frame callback that queued them. `bwr_result_poll` reads each id's `BwrResult` and `bwr_result_message` why it did not end OK. `BWR_RESULT_OK` means the game's command functions ran; whether the order changes the game shows in later frames. Each session queues on a lane of its own from its first `bwr_submit` until it closes, so a program that stops or exits halfway holds up no other; a session's commands run in the order it submitted them, and any number of sessions submit at once. A timeout of `bwr_result_wait` does not stop a command, so one still `BWR_RESULT_PENDING` may run later. A program that crashed or timed out without a result for an id cannot tell whether the command ran once the game no longer keeps it: the newest 1024 command results are kept, and the outcome of an ended request while its session is open and no session read it, then until more than 64 read ones or ones of closed sessions are kept; an older id may read `BWR_RESULT_EXPIRED`. A command is not sent again on its own.

**Selection and groups.** An order (`MOVE` to `PLACE_COP`) that names its units selects them first, 12 at a time; one that names no units goes to the units the local player has selected. `SELECT`, `SELECT_ADD`, `SELECT_REMOVE`, `GROUP_SET`, `GROUP_ADD` and `GROUP_SELECT` are the player's own clicks and group keys: they send the packets that input sends, which the replay records. The screen selection changes at once; the player's selection and the groups change the frame after, when the game runs the packets. The rules of each kind are in the list of `BwrCommand.kind` values. `bwr_replay_commands` lists the packets the match recorded, and `BWR_SOURCE_GROUPS` reads every player's groups.

**Starting and the lobby.** `bwr_start` starts a game and loads `bwrapi.dll` into it as it starts up; `bwr_inject` loads into a game already running; from the game's window on both are the same. `bwr_stage` tells where the game is (starting up, in its menus, loading, in a match) from any process, and `bwr_capabilities` what its in-game DLL can do, so a program asks for the stage and the capability, not for how the DLL got there. The lobby calls (`bwr_lobby_create`, `bwr_lobby_set_slot`, `bwr_lobby_move`, `bwr_lobby_start`, `bwr_lobby_cancel`) drive the game's own menus to a single player game or a network game; each returns the id of a request that the game thread runs, those that drive the menus one after another in the order they came, and `bwr_result_poll` and `bwr_result_wait` read how it ended, as for a command. A request ends `BWR_RESULT_OK` only when its effect shows in the game.

**Menu screens.** `bwr_menu_read` lists the game's open menu screens and their controls from any process, and `bwr_menu_entry` reads the entries of a list or combo box. `bwr_menu_press` and `bwr_menu_select` press a control and pick an entry as the player's click does; they are requests like the lobby calls and end `BWR_RESULT_OK` once the event was sent. `bwr_menu_hide` hides a control or a whole screen for as long as the session wants, such as a picture the game draws over what a tool shows on the screen.

**Web panels.** The Battle.net screens keep some settings in web panels that the game serves on 127.0.0.1. `bwr_panel_open` connects a session to one by name from any process, `bwr_panel_send` sends it a message as the panel's page does, `bwr_panel_next` reads the game's messages, and `bwr_panel_close` closes the connection. A change holds only while its connection is open, and the game answers only the newest connection to a panel, so opening one takes it from the screen's own page until the game loads the panel again. `bwr_panel_html_set` adds a program's HTML to a panel's page each time the game serves it, such as a tab of its own on the settings screen (`OptionsPanel`), while the session is open (`BWR_CAP_PANEL_HTML`).

**Keys, mouse and files.** `bwr_key` posts keyboard messages to the game's window from any process, for the menus and the match keys; with the in-game DLL the game sees exactly the shift, control and alt a key names. `bwr_mouse` puts a mouse event at a point of the game screen into the game, so a click, a drag or a hover, with exactly the shift, control and alt an event names, needs neither the player's mouse nor keyboard nor the focus (needs the in-game DLL). A game that runs a BWAPI server with a client whose `UserInput` flag is off, as BWAPI's default is, does not let the orders the player gives through the game's interface reach the game, however they were made, `bwr_key` and `bwr_mouse` among them: selections and control group recalls pass, unit orders, command card buttons and their keys do not. A client enables `UserInput` to let them through. `bwr_file_copy` copies a file of the game's archives, through the game's own archive functions, or of its data storage to a path, and `bwr_game_save` saves the running match by the game's own save command; they are requests like the lobby calls and end the same way.

**Replay commands.** `bwr_replay_commands` copies the commands of the match's replay stream (the recorded match's, or the replay's as it plays) from an offset the reader keeps, so several readers each get every command once.

**Chat.** `bwr_chat_capture` keeps the lines the local player types (instead of sending them) and the lines the game receives; `bwr_chat_next` takes them, the lines of its own session. Works in a `bwr_open_self` session in a game running the frame hook, and in a `bwr_open` session through the in-game DLL.

**Player input.** `bwr_input_callback_set` calls a callback for each mouse, key, focus and IME message the game window gets, before the game handles it, and the callback can keep the message from the game; `bwr_input_text` reads the string an IME composes. `bwr_render_callback_set` calls a callback before each screen update the game draws, for drawing that follows the pointer or moves smoothly between game frames. Both need a `bwr_open_self` session in a game running the frame hook. A session of another process, which a callback cannot reach, names the rectangles and devices it takes with `bwr_input_capture` and reads their events with `bwr_input_poll`, and `bwr_render_wait` waits for the next screen update.

**Drawing.** `bwr_draw` draws a list of shapes into every screen update until the next call: BWAPI's shapes on the 480 rows of the game screen, or, for a list of `BWR_RESOLUTION_RENDER`, the same shapes with smooth, rounded or faded edges at the resolution the game renders in, blended by their alpha. Sprites draw the images of `bwr_image_set`, or the textures other processes draw into and share with `bwr_image_share`. `bwr_font_set` sets fonts installed in Windows, the game's own fonts (`bwr_game_font_read` lists their faces) or font files of the game's data for text with outlines, shadows, alignment and wrapping. `bwr_text_size` measures text as a list draws it, and `Viewport.render_width` and `render_height` give the size the game renders at. `bwr_ui_hide` hides the game's own world, interface or a part of them under them, `bwr_tint_set` tints units and rectangles of the screen placed on its targets, `bwr_cursor_scale` and `bwr_cursor_read` resize and place the game cursor, `bwr_world_height` draws the world behind the console, `bwr_unexplored_shade` sets how dark unexplored parts of the map draw, and `bwr_image_state` tells when an image is ready. `bwr_image_game` draws the game's own icons, wireframes and unit pictures. They work the same on a `bwr_open_self` session in a game running the frame hook and on a `bwr_open` session of another process on a game running the in-game DLL, whose lists, images, fonts and wishes the DLL applies among those of the game's own sessions. `bwr_picture_read` hands out the pixels of those game pictures, read from the data of a game install in the calling process, with no session, running game or in-game DLL.

**Events and sounds.** `bwr_events_subscribe` names the game event kinds a session follows (units created, completed, morphed, destroyed or seen, training and research, players leaving, pings, alerts, the game's own sounds) and `bwr_events_poll` takes them in order, so a program needs not compare the tables of every frame. `bwr_sound_set` and `bwr_sound_play` play a program's WAV files beside the game's sounds at its effect volume, and `bwr_sound_rule` mutes, rescales or replaces the game's own sounds. They work on a `bwr_open_self` session and on a `bwr_open` session of a game running the in-game DLL.

**Filter.** `bwr_filter_set` shows a tint, scanlines or a vignette over the whole game screen until the next call. Needs the in-game DLL, as drawing does.

**BWAPI configuration.** `bwr_config_apply` has the in-game DLL read `bwapi-data/bwapi.ini` beside the game's executable (or the file named by `BWAPI_CONFIG_INI`, each key overridden by a `BWAPI_CONFIG_<SECTION>__<KEY>` variable of the game's environment) and apply it: the auto-menu, the random seed override, the lag drop, the window placement and the replay save. The DLL applies nothing until a session asks, from inside the game or from another process; the BWAPI server asks when it starts. `bwr_config_string` reads one value of the same configuration, a key the game does not use among them, as the server reads `ai`; `bwr_config_int` reads an integer the way the game's configuration does. `bwr_instance_number` gives the number of this game process among the running processes of the same executable, BWAPI's instance number.

**In the game or outside.** Reading works from another process without injecting anything. When the game runs the in-game DLL, a `bwr_open` session copies the frames its game thread publishes, with the same contents. Commands, drawing and input capture need the in-game DLL; the callbacks and chat capture need a session inside the game.

## Find a call by task

| Task | Functions | Types | Section |
|---|---|---|---|
| Read the game's state | [`bwr_open`](#bwr_open), [`bwr_subscribe`](#bwr_subscribe), [`bwr_step`](#bwr_step), [`bwr_acquire`](#bwr_acquire), [`bwr_release`](#bwr_release) | `BwrFrame`, `BWR_SOURCE_*`, `BWR_UNIT_TYPE_*`, `BWR_ORDER_*` | [Frames](#frames), [Sources](#sources), [Type numbers](#type-numbers) |
| Read a match's result after it ended | [`bwr_subscribe`](#bwr_subscribe), [`bwr_acquire_last`](#bwr_acquire_last), [`bwr_stage`](#bwr_stage) | `BWR_SOURCE_PLAYERS` (`victory`, `left_game`), `BWR_SOURCE_GAME` (`local_result`) | [Functions](#functions) |
| Read unit, weapon, upgrade and tech values and icon numbers from the game's data files, without a match or a running game | [`bwr_dat_read`](#bwr_dat_read), [`bwr_release`](#bwr_release) | `BWR_SOURCE_DAT_UNITS` to `BWR_SOURCE_DAT_ORDERS` | [Sources](#sources) |
| Read tiles explored by each player | [`bwr_subscribe`](#bwr_subscribe), [`bwr_acquire`](#bwr_acquire) | [`BWR_SOURCE_VISION`](#bwr_source_vision) | [Sources](#sources) |
| Read map triggers | [`bwr_subscribe`](#bwr_subscribe), [`bwr_acquire`](#bwr_acquire) | `BWR_SOURCE_TRIGGERS`, `BWR_SOURCE_TRIGGER_CONDITIONS`, `BWR_SOURCE_TRIGGER_ACTIONS` | [Sources](#sources) |
| Send commands | [`bwr_submit`](#bwr_submit), [`bwr_result_poll`](#bwr_result_poll), [`bwr_result_wait`](#bwr_result_wait), [`bwr_result_message`](#bwr_result_message) | `BwrCommand`, `BwrResult` | [Commands](#commands) |
| Select units, assign and recall groups, order the selection | [`bwr_submit`](#bwr_submit), [`bwr_result_poll`](#bwr_result_poll) | `BWR_COMMAND_SELECT`, `BWR_COMMAND_GROUP_SET`, `BWR_COMMAND_GROUP_SELECT`, `BWR_SOURCE_GROUPS` | [Commands](#commands) |
| Watch a replay or a match from an observer slot: read every player, select units, show a player's vision or the whole map, move the screen, seek, pause and change the speed | [`bwr_subscribe`](#bwr_subscribe), [`bwr_acquire`](#bwr_acquire), [`bwr_submit`](#bwr_submit), [`bwr_key`](#bwr_key), [`bwr_mouse`](#bwr_mouse) | `BWR_FRAME_FLAG_REPLAY`, `BWR_FRAME_FLAG_OBSERVER`, `BWR_COMMAND_SELECT`, `BWR_COMMAND_SET_VISION`, `BWR_COMMAND_SET_REVEAL_ALL`, `BWR_COMMAND_SET_SCREEN_POSITION`, `BWR_COMMAND_SEEK_REPLAY`, `BWR_COMMAND_SET_SPEED`, `BWR_COMMAND_PAUSE`, `BWR_SOURCE_SELECTION`, `BWR_SOURCE_GAME` (`viewed_players`, `reveal_all`) | [Commands](#commands) |
| Run code inside the game (an in-game module) | [`bwr_inject`](#bwr_inject), [`bwr_open_self`](#bwr_open_self), [`bwr_frame_callback_set`](#bwr_frame_callback_set), [`bwr_loop_callback_set`](#bwr_loop_callback_set), [`bwr_input_callback_set`](#bwr_input_callback_set), [`bwr_render_callback_set`](#bwr_render_callback_set) | `BwrFrame` | [In-game modules](#in-game-modules) |
| Start or inject into a game, wait for it to be ready | [`bwr_start`](#bwr_start), [`bwr_inject`](#bwr_inject), [`bwr_open`](#bwr_open), [`bwr_stage`](#bwr_stage), [`bwr_capabilities`](#bwr_capabilities) | `BwrStage`, `BWR_CAP_*` | [Stage and lobby](#stage-and-lobby) |
| List the running games | [`bwr_games`](#bwr_games) | `BwrRunningGame` | [Stage and lobby](#stage-and-lobby) |
| Create, set up and start a lobby (single player, LAN, Battle.net) | [`bwr_lobby_create`](#bwr_lobby_create), [`bwr_lobby_set_slot`](#bwr_lobby_set_slot), [`bwr_lobby_move`](#bwr_lobby_move), [`bwr_lobby_start`](#bwr_lobby_start), [`bwr_lobby_cancel`](#bwr_lobby_cancel), [`bwr_lobby_read`](#bwr_lobby_read), [`bwr_result_wait`](#bwr_result_wait), [`bwr_result_message`](#bwr_result_message) | `BwrLobbyConfig`, `BwrLobbySlot`, `BwrLobby`, `BwrResult` | [Stage and lobby](#stage-and-lobby) |
| Start a network match without the lobby, with the players, slots, races, map and seed a program decides | [`bwr_match_start`](#bwr_match_start), [`bwr_result_wait`](#bwr_result_wait), [`bwr_result_message`](#bwr_result_message) | `BwrMatchConfig`, `BwrMatchPlayer`, `BwrResult` | [Stage and lobby](#stage-and-lobby) |
| Read, press and hide the menu screens | [`bwr_menu_read`](#bwr_menu_read), [`bwr_menu_entry`](#bwr_menu_entry), [`bwr_menu_press`](#bwr_menu_press), [`bwr_menu_select`](#bwr_menu_select), [`bwr_menu_hide`](#bwr_menu_hide) | `BwrMenuControl`, `BWR_MENU_FLAG_*` | [Stage and lobby](#stage-and-lobby) |
| Talk to the Battle.net web panels | [`bwr_panel_open`](#bwr_panel_open), [`bwr_panel_send`](#bwr_panel_send), [`bwr_panel_next`](#bwr_panel_next), [`bwr_panel_close`](#bwr_panel_close) | JSON text | [Functions](#functions) |
| Add a tab or other HTML of your own to the game's web panel pages, such as the settings screen | [`bwr_panel_html_set`](#bwr_panel_html_set), [`bwr_capabilities`](#bwr_capabilities) | `BWR_CAP_PANEL_HTML` | [Functions](#functions) |
| Read the commands of a replay or match | [`bwr_replay_commands`](#bwr_replay_commands) | packed entries (see the function) | [Functions](#functions) |
| Save the match or copy a file out of the game's archives | [`bwr_game_save`](#bwr_game_save), [`bwr_file_copy`](#bwr_file_copy), [`bwr_result_wait`](#bwr_result_wait), [`bwr_result_message`](#bwr_result_message) | `BwrResult` | [Stage and lobby](#stage-and-lobby) |
| Post keyboard input to the game window | [`bwr_key`](#bwr_key) | `BWR_KEY_*` | [Keys and mouse](#keys-and-mouse) |
| Move the mouse, click and drag in the game without the player's mouse | [`bwr_mouse`](#bwr_mouse) | `BWR_MOUSE_*` | [Keys and mouse](#keys-and-mouse) |
| Receive the player's mouse, key, focus and IME input, or keep it from the game | [`bwr_input_callback_set`](#bwr_input_callback_set), [`bwr_input_capture`](#bwr_input_capture), [`bwr_input_poll`](#bwr_input_poll), [`bwr_input_text`](#bwr_input_text) | `BwrInput`, `BWR_INPUT_*`, `BWR_BUTTON_*`, `BWR_CAPTURE_FLAG_*` | [Keys and mouse](#keys-and-mouse) |
| Capture or read chat | [`bwr_chat_capture`](#bwr_chat_capture), [`bwr_chat_next`](#bwr_chat_next) | `BwrChat` | [Chat](#chat) |
| Draw shapes, text, images and other processes' textures on the game screen | [`bwr_draw`](#bwr_draw), [`bwr_image_set`](#bwr_image_set), [`bwr_image_share`](#bwr_image_share), [`bwr_image_state`](#bwr_image_state), [`bwr_font_set`](#bwr_font_set), [`bwr_game_font_read`](#bwr_game_font_read), [`bwr_text_size`](#bwr_text_size) | `BwrDrawList`, `BwrShape`, `BwrFont`, `BWR_FONT_SOURCE_*`, `BwrGameFace`, `BWR_ALIGN_*`, `BWR_VALIGN_*`, `BWR_IMAGE_STATE_*` | [Drawing](#drawing) |
| Place shapes on units, buildings, console parts, menu controls or the minimap, under or over the game's own drawing | [`bwr_draw`](#bwr_draw), [`bwr_target_read`](#bwr_target_read), [`bwr_target_unwatch`](#bwr_target_unwatch) | `BWR_TARGET_*`, `BWR_TARGET_BOX_*`, `BWR_TARGET_EDGE_*`, `BWR_LAYER_*`, `BwrTargetRect` | [Drawing](#drawing) |
| Draw the game's own icons, wireframes and unit pictures | [`bwr_image_game`](#bwr_image_game), [`bwr_draw`](#bwr_draw) | `BWR_GAME_IMAGE_*` | [Drawing](#drawing) |
| Read the pixels of the game's own icons, wireframes and unit pictures, without the in-game DLL | [`bwr_picture_read`](#bwr_picture_read), [`bwr_picture_release`](#bwr_picture_release) | `BWR_GAME_IMAGE_*`, `BwrPictures`, `BwrPicture` | [Drawing](#drawing) |
| Draw from another process in step with the game's screen updates | [`bwr_open`](#bwr_open), [`bwr_draw`](#bwr_draw), [`bwr_render_wait`](#bwr_render_wait), [`bwr_capabilities`](#bwr_capabilities) | `BWR_CAP_SCREEN`, `BWR_CAP_COMPOSER` | [Drawing](#drawing) |
| Follow what happens in the match, play sounds, and mute or replace the game's own alerts | [`bwr_events_subscribe`](#bwr_events_subscribe), [`bwr_events_poll`](#bwr_events_poll), [`bwr_sound_set`](#bwr_sound_set), [`bwr_sound_play`](#bwr_sound_play), [`bwr_sound_stop`](#bwr_sound_stop), [`bwr_sound_rule`](#bwr_sound_rule) | `BwrEvent`, `BWR_EVENT_*`, `BWR_SOUND_FLAG_*`, `BWR_SOUND_RULE_*`, `BWR_CAP_EVENTS`, `BWR_CAP_SOUND`, `BWR_CAP_GAME_SOUNDS` | [Events and sounds](#events-and-sounds) |
| Tint, darken scanlines or vignette the whole game screen | [`bwr_filter_set`](#bwr_filter_set) | none | [Filter kinds](#filter-kinds) |
| Hide or tint the game's own world, interface parts, units or cursor, draw the world behind the console, or show the ground and the resources of unexplored parts of the map | [`bwr_ui_hide`](#bwr_ui_hide), [`bwr_tint_set`](#bwr_tint_set), [`bwr_cursor_scale`](#bwr_cursor_scale), [`bwr_cursor_read`](#bwr_cursor_read), [`bwr_world_height`](#bwr_world_height), [`bwr_unexplored_shade`](#bwr_unexplored_shade), [`bwr_submit`](#bwr_submit) | `BWR_PART_*`, `BwrTint`, `BwrCursor`, `BWR_COMMAND_ADD_FOG_SPRITES` | [Screen parts](#screen-parts) |
| Read or apply bwapi.ini | [`bwr_config_apply`](#bwr_config_apply), [`bwr_config_string`](#bwr_config_string), [`bwr_config_int`](#bwr_config_int), [`bwr_instance_number`](#bwr_instance_number) | none | [Functions](#functions) |
| Change a network match's latency, turn rate or depth, or read what a relay measures | [`bwr_submit`](#bwr_submit), [`bwr_result_poll`](#bwr_result_poll), [`bwr_subscribe`](#bwr_subscribe), [`bwr_acquire`](#bwr_acquire) | `BWR_COMMAND_SET_LATENCY`, `BWR_COMMAND_SET_TURN_RATE`, `BWR_COMMAND_SET_NET_DEPTH`, `BWR_SOURCE_NET` | [Commands](#commands), [Sources](#sources) |
| Wait until the game is in the room of your relay, to join LAN games across networks | [`bwr_capabilities`](#bwr_capabilities), [`bwr_lobby_create`](#bwr_lobby_create) | `BWR_CAP_LAN_TUNNEL`, `BWR_LOBBY_LAN_HOST`, `BWR_LOBBY_LAN_JOIN` | [Stage and lobby](#stage-and-lobby) |

## Functions

### `bwr_abi_version`

```c
uint32_t bwr_abi_version(void);
```

ABI version of this `bwrapi.dll`: `major << 16 | minor`.

A program works with a DLL of the same major number as the header's `BWR_ABI_MAJOR`. Within a major version a minor version only adds: fields at the end of a struct, columns at the end of a table, and new sources, functions and constants. A program that uses something a minor version added checks that the DLL's minor number is at least that one; an older DLL ignores the fields past its own struct and has no such column, source or function.

A struct that goes across alone starts with `size`. One the program passes in carries the program's `sizeof`: the DLL reads that many bytes, at most its own struct, and takes the fields a smaller `size` leaves out as 0. One the DLL writes into the program's memory carries the program's `sizeof` before the call, and the bytes the DLL wrote after it. One the DLL hands out (`BwrFrame`, and the `BwrInput` of an input callback) carries the bytes the DLL wrote. The elements of an array (`BwrCommand`, `BwrShape`, `BwrMenuControl`, `BwrRunningGame`, `BwrMatchPlayer`, and the `BwrInput` and `BwrEvent` a poll writes) are stepped by the program's `sizeof` of the element, which the call or struct that takes the array takes once, beside the count; elements the DLL writes are filled with 0 past the DLL's own struct, and a polled `BwrInput` or `BwrEvent` still carries in its own `size` the bytes the DLL wrote. A size below the struct of ABI 1.0 fails with `BWR_INVALID`.

A value the DLL does not know fails the call with `BWR_INVALID`: a bit no constant of the field sets, a value no constant of the field names, a `reserved` field other than 0. The one exception is `bwr_subscribe`, which keeps the source bits it does not know.

### `bwr_open`

```c
BwrStatus bwr_open(uint32_t pid, BwrSession** out);
```

Opens a session on game `pid`; no match needs to run yet.

`*out` receives the session, which is used by one thread at a time and closed with `bwr_close`. A call that finds another thread inside a call on the session returns `BWR_BUSY` and leaves the other call alone; its message is in `bwr_last_error`. A call the session's own callback makes from inside a call of the same thread is no other thread.

When the game runs the in-game DLL the session copies the frames its game thread publishes, taken at the frame boundary. Otherwise it reads the game memory from this process, where a read can see a frame the game is still updating (`BWR_FRAME_FLAG_TORN` only reports a frame number that changed during the read). The tables are the same either way. A session opened before the game loaded the in-game DLL copies the published frames, and `bwr_submit` and the requests reach the DLL, once the DLL runs.

An in-game DLL of another build than this program shares memory of another shape: the session then reads the game's memory directly as without the DLL, and `bwr_submit` and the requests fail with `BWR_NO_DLL` when the command or request memory differs. `bwr_capabilities` reports the difference as `BWR_NO_DLL` with a message, whichever memory differs.

Returns `BWR_GONE` when no process has the id `pid` or it ended, `BWR_FAILED` when the process cannot be opened (no right to read it), `BWR_UNSUPPORTED` for a 64-bit game opened from a 32-bit process (it cannot list a 64-bit process's modules: open it from a 64-bit process), `BWR_UNSUPPORTED_BUILD` when its build has no layout, and `BWR_UNSUPPORTED` on a system other than Windows; `bwr_last_error(NULL)` gives the message.

Safety: `out` must be valid for one pointer write.

### `bwr_open_self`

```c
BwrStatus bwr_open_self(BwrSession** out);
```

Opens a session on the calling process: the game thread reads its own memory at the frame boundary instead of through another process, once for all the sessions of the process that acquire at that boundary, and `bwr_submit` queues on the in-game command ring when this process runs one. The callbacks take only such a session; drawing, hiding, the filter, input capture and chat capture take a `bwr_open` session too. The session type and lifetime rules are those of `bwr_open`; failures read with `bwr_last_error(NULL)`.

Safety: `out` must be valid for one pointer write.

### `bwr_close`

```c
void bwr_close(BwrSession* session);
```

Closes `session`; NULL does nothing. Frames acquired from it stay valid until they are released. Its frame, loop, input and render callbacks and its draw list end; from another thread the call returns once a call of its callbacks in progress has returned, inside a callback at once (see `bwr_frame_callback_set`).

Safety: `session` is NULL or from `bwr_open`/`bwr_open_self`, and not used afterwards.

### `bwr_subscribe`

```c
BwrStatus bwr_subscribe(BwrSession* session, uint64_t sources);
```

Selects the sources (`BWR_SOURCE_*` bits) the following `bwr_acquire` calls read; a new session reads none. Fewer sources make a faster read. A bit no `BWR_SOURCE_*` of this DLL sets is kept and reads nothing, so a program built with a newer header may ask for a source an older DLL lacks: the frame's `sources` leaves it out.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_step`

```c
BwrStatus bwr_step(BwrSession* session, uint32_t timeout_ms);
```

Waits up to `timeout_ms` for a game frame newer than the one this session acquired last, or a new match; `bwr_acquire` then reads it.

Returns `BWR_OK` at once when there already is one, `BWR_TIMEOUT` when none came, `BWR_NOT_IN_GAME` outside a match and `BWR_GONE` when the process exited. The game may have stepped more than one frame since; compare `game_frame`. A paused game steps no frame, so the call times out; `bwr_acquire` then reads the frame the game publishes again, which shows the pause and the commands the game ran with it.

A frame callback runs once per game frame and needs no step. Nothing waits on the game thread, where no frame can come while it waits: there this call, like `bwr_result_wait`, fails with `BWR_INVALID`.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_acquire`

```c
BwrStatus bwr_acquire(BwrSession* session, const BwrFrame** out);
```

Reads the subscribed sources of the current game frame into a new frame, without waiting for a new game frame (see `bwr_step`).

`*out` receives the frame (NULL on failure). The frame and its tables stay valid and unchanged until `bwr_release`; several frames may be held at once. Its `sources` names the tables it carries: a subscribed source that could not be read is missing and its table pointer is NULL.

A `bwr_open_self` session that acquires on the game thread at a frame boundary shares the one read the boundary makes for every reader in the process; its frame still carries only the session's subscribed tables.

On a game running the in-game DLL the frame is the copy its game thread published at the frame boundary. While a match is paused, or a network game has waited 250 ms for a player's turn (`Players.waiting`), and steps no frame, the same game frame is published again every 50 ms (in a paused game with code patches, on its first paused pass after each 50 ms), and on the next pass when a pause starts or ends. Right after a subscription change the call waits briefly for the new sources; a source still not carried then stays NULL.

Returns `BWR_NOT_IN_GAME` outside a match. Returns `BWR_TIMEOUT` when a match runs but its state could not be read just now (call again; it is no change of match), when nothing was published since the subscription, or when the frame being published stays mid-write within the wait. Returns `BWR_GONE` when the process exited and `BWR_FAILED` when its memory cannot be read.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one pointer write.

### `bwr_acquire_last`

```c
BwrStatus bwr_acquire_last(BwrSession* session, const BwrFrame** out);
```

Reads the last frame the game published of the match that ended last into a new frame, as `bwr_acquire` hands one out: the match's result stays readable after the match, in `BWR_SOURCE_PLAYERS` (`victory`, `left_game`, the scores) and `BWR_SOURCE_GAME` (`local_result`), with `game_frame` its length and `match_id` the match.

A match ends for this call when the game publishes a frame of no match or of another match, so the menus after it, a restart and a replay seeking back all end one. The frame stays readable until the next match ends. It carries the frame tables of the sources the game published then, which are those its readers had subscribed to: a program subscribes to the tables it wants before the match ends. The tables read once per match (`TERRAIN` to `TRIGGER_ACTIONS`) are not kept, and their pointers are NULL.

A session that reads the game's memory itself (`bwr_open_self`, or `bwr_open` on a game without the in-game DLL) keeps instead the last frame it acquired of the match, with the tables that `bwr_acquire` gave it, the match tables among them; for it a match ends once an acquire finds no match or another match, and this call acquires once to tell. Returns `BWR_NOT_IN_GAME` before a match ended, `BWR_TIMEOUT` when the frame was being written for the whole wait (call again) and `BWR_GONE` when the process exited with no match ended. A session that read the game's frames before it exited still gets the last frame of a match that ended.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one pointer write.

### `bwr_dat_read`

```c
BwrStatus bwr_dat_read(const char* game, uint64_t sources, const BwrFrame** out);
```

Reads the DAT tables of `sources` (`BWR_SOURCE_DAT_UNITS` to `BWR_SOURCE_DAT_ORDERS`) from the data files of the game install `game` into a new frame, which `bwr_release` frees, so a program reads unit, weapon, upgrade and tech values and icon numbers without a match or a running game. `game` is the game's executable, as `BwrStartOptions.executable` or the image path of a running game's process names it, or the install folder (the one that holds `.build.info`), UTF-8; NULL is the executable of the calling process, for a module inside the game, as with `bwr_picture_read`.

The values are the data files' own; `BwrDatUnits.requirements` is `0xFFFF` in the files, and the game fills it with offsets into a table of its executable. The game changes some of them when a match starts (it sets each unit type's `target_acquisition_range` from its weapons' ranges) and `BWR_COMMAND_SET_DAT` changes them as a match runs: neither is in this frame, while `bwr_acquire` in a match has both. The frame holds the requested tables only, its `sequence` is 0, its `match_id` and `game_frame` are 0 and its `local_player` 255. A table whose file is missing or is not laid out as the game's DAT format is left out of the frame's `sources`.

It needs no session, no running game and no in-game DLL: it reads the install's data files in the calling thread. Any thread may call; `bwr_last_error(NULL)` on that thread gives the reason of a failure.

Fails with `BWR_INVALID` when `out` is NULL, `game` is not UTF-8 or `sources` has a bit other than `BWR_SOURCE_DAT_UNITS` to `BWR_SOURCE_DAT_ORDERS`, with `BWR_FAILED` when no install holds `game` or its data cannot be opened, and with `BWR_UNSUPPORTED` on a system other than Windows.

Safety: `game` is NULL or NUL-terminated; `out` is NULL or valid for one pointer write.

### `bwr_release`

```c
void bwr_release(const BwrFrame* frame);
```

Releases a frame from `bwr_acquire`, `bwr_acquire_last` or `bwr_dat_read`; NULL does nothing. Any thread may call it, also after the `bwr_close` of the session that acquired it.

Safety: `frame` is NULL or from `bwr_acquire`, `bwr_acquire_last` or `bwr_dat_read` and not released before.

### `bwr_last_error`

```c
const char* bwr_last_error(const BwrSession* session);
```

Message of the last call on `session` that returned a status other than `BWR_OK`; with `session` NULL, of the calling thread's last call that has no session (`bwr_open`, `bwr_open_self`, `bwr_inject`, `bwr_start`, `bwr_config_string`, `bwr_config_int`, `bwr_instance_number`, `bwr_games`, `bwr_picture_read`, `bwr_dat_read`) or was given a NULL session. Every such call sets a message of its own and clears it first, so the message is empty after a call that returned `BWR_OK`. UTF-8, valid until the next call on the same session or thread.

Safety: `session` is NULL or from `bwr_open`/`bwr_open_self`.

### `bwr_frame_callback_set`

```c
BwrStatus bwr_frame_callback_set(BwrSession* session, void (*callback)(void* user), void* user);
```

Registers `callback` with `user` on `session`, which must come from `bwr_open_self`: the frame hook calls it once per game frame on the game thread, and the game waits until it returns. Inside the callback the session may `bwr_acquire`, `bwr_release`, `bwr_submit` and `bwr_result_poll`; what `bwr_submit` queues there runs at the same frame boundary, right after the callback returns.

Every session has its own callback and user value, and the callbacks of all sessions in the process (the BWAPI server's among them) run in the order they were first registered; a session's second registration replaces its own callback and keeps its place. `NULL` removes the session's callback, and closing the session does too. A change made inside a callback takes effect at once: a callback of the same pass that it removed or replaced is not run.

Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook, so nothing would call it.

Safety: `session` is from `bwr_open` or `bwr_open_self`; the callback and `user`, when the callback is not NULL, stay valid until this session registers another callback, removes it or closes. A replacement or removal made from another thread returns once a call of the old callback in progress has returned, and the old callback is not called after it, so its `user` may be freed then; a thread the callback waits for must not make it, or both wait forever. One made inside a callback returns at once, and the old callback is not called after the call in progress returns.

### `bwr_loop_callback_set`

```c
BwrStatus bwr_loop_callback_set(BwrSession* session, void (*callback)(void* user), void* user);
```

Registers `callback` with `user` on `session`, which must come from `bwr_open_self`: the frame hook calls it on the game thread on every pass that does not advance a game frame (a menu, a paused game, a game waiting for a player's turn, a finished replay, or a second pass at the same frame). The game waits until it returns. A callback of `bwr_frame_callback_set` does not run on these passes.

In a menu it runs every 10 ms; in a paused match, a paused replay and a finished replay once per frame time of the game's speed (`BWR_CAP_EVERY_FRAME` tells how the game's loop reaches it).

The rules are those of `bwr_frame_callback_set`: inside the callback the session may `bwr_acquire`, `bwr_release`, `bwr_submit` and `bwr_result_poll`, and what `bwr_submit` queues runs right after the callback returns; every session has its own callback and user value, they run in the order they were first registered, a second registration replaces the first and keeps its place, `NULL` removes it, and closing the session does too. Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook.

Safety: `session` is from `bwr_open` or `bwr_open_self`; the callback and `user` follow the rules of `bwr_frame_callback_set`.

### `bwr_input_callback_set`

```c
BwrStatus bwr_input_callback_set(BwrSession* session, BwrInputCallback callback, void* user);
```

Registers `callback` with `user` on `session`, which must come from `bwr_open_self`, to receive the player's input: for every mouse, key, focus and IME message the game window gets, the game's window procedure calls it on the game thread with the event as a `BwrInput`, before the game handles the message. Mouse points are game screen pixels, as `bwr_mouse` takes them, and render pixels, as a `BWR_RESOLUTION_RENDER` draw list takes them.

A callback that returns nonzero keeps the message from the game, and the callbacks of the sessions after it do not see the event; one that returns 0 lets it go on. `BWR_INPUT_FOCUS_GAINED`, `BWR_INPUT_FOCUS_LOST` and `BWR_INPUT_MOUSE_LEAVE` cannot be kept: the system tells the game of them whatever the callback returns, so every callback sees them and the return value is ignored.

A character typed through an IME (Korean, Chinese, Japanese) comes as the system composes it: `BWR_INPUT_IME_START`, then a `BWR_INPUT_IME_UPDATE` with the string being composed each time it changes, a `BWR_INPUT_IME_RESULT` with the string the player committed, and `BWR_INPUT_IME_END`; `bwr_input_text` reads the string inside the call. One message can commit a string and start the next one: its `BWR_INPUT_IME_RESULT` comes first, then its `BWR_INPUT_IME_UPDATE`, and a callback that keeps either keeps the message. A kept `BWR_INPUT_IME_START` or `BWR_INPUT_IME_UPDATE` keeps the system's composition window and the game's own composition from showing it. The committed string comes once more as `BWR_INPUT_CHAR` events only when its message went on to the game: a text field that keeps the IME events takes the committed string from `BWR_INPUT_IME_RESULT`, and one that lets them go on takes it from `BWR_INPUT_CHAR`, so neither counts it twice.

A message that arrives while a frame or loop callback runs (a callback that presses a menu button makes the game handle messages inside the call) goes to the game without a call. Every key sent with `bwr_key` and every event sent with `bwr_mouse` arrives here as the player's would, a key down's characters between its down and its up.

Every session has its own callback and user value, they are called in the order they were first registered, a second registration replaces the first and keeps its place, `NULL` removes it, and closing the session does too. Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook.

Safety: `session` is from `bwr_open` or `bwr_open_self`; the callback and `user` follow the rules of `bwr_frame_callback_set`, and the event is valid only during the call.

### `bwr_input_text`

```c
BwrStatus bwr_input_text(BwrSession* session, char* buffer, uint32_t capacity, uint32_t* out_length);
```

Writes the text of an input event to `buffer` and its length to `*out_length` (see Text in the overview): inside an input callback, of the event the callback was called with; elsewhere, of the last event `bwr_input_poll` handed out on the session with text. For `BWR_INPUT_IME_UPDATE` it is the string being composed (empty once the player erased it), for `BWR_INPUT_IME_RESULT` the string the player committed, and empty for every other event.

Fails with `BWR_INVALID` outside a call of an input callback on this thread on a session that has never polled a queue, for a NULL `out_length` and for a NULL `buffer` with a `capacity` above 0.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `buffer` is valid for `capacity` bytes of writes and `out_length` for one write.

### `bwr_input_capture`

```c
BwrStatus bwr_input_capture(BwrSession* session, uint32_t flags, uint32_t resolution, const int32_t* rects, uint32_t rect_count);
```

Takes the player's input into a queue of `session` that `bwr_input_poll` reads: for a `bwr_open` session of another process, which no input callback can reach, and for a `bwr_open_self` session that would rather read a queue. The events are `BwrInput` as the input callbacks get them.

The session takes the mouse events inside the `rect_count` rectangles at `rects` (4 `int32_t` each: left, top, right and bottom, the right and bottom edges not inside) in the pixels of `resolution` (`BWR_RESOLUTION_*`: game screen pixels as `BwrInput.x`, or render pixels as `BwrInput.render_x`), the keyboard with `BWR_CAPTURE_FLAG_KEYBOARD` and the whole mouse with `BWR_CAPTURE_FLAG_MOUSE`. What it takes goes to its queue and not to the game. A mouse button or a key that went down in what it takes stays its own until it comes up, wherever the pointer goes and whatever the session takes then; one that went down to the game comes up in the game. With `BWR_CAPTURE_FLAG_WATCH` the events it does not take go to its queue too, and on to the game. Focus and leave events, which nothing keeps from the game, go to every queue that takes anything. The keyboard capture takes the system keys too (F10, alt, alt with F4), which the game's window then does not handle; only the keys Windows handles before the window (alt with tab, the Windows keys, control with alt and delete) cannot be kept from the game.

While a capture keeps the pointer's moves, the game sees the pointer where it saw it last (its last move that reached the game, or the point of a `bwr_mouse` event): the game's own pointer stays there and the screen does not scroll at its edge. The next move that reaches the game shows it the pointer again. A tool that wants a pointer that moves meanwhile hides `BWR_PART_CURSOR` and draws its own at the events' points.

The queues stand among the input callbacks of the game's sessions and in their order: a session's queue comes where the session first set a callback or a capture, and an event kept before it does not reach it. A call replaces the session's capture; no flags and no rectangles end it, and closing the session does too. The events queued before a change stay in the queue. The game window's messages that arrive while a frame or loop callback runs go to the game, as for the callbacks.

Fails with `BWR_INVALID` when `flags` has a bit no `BWR_CAPTURE_FLAG_*` sets, `resolution` is not a `BWR_RESOLUTION_*` value or `rects` is NULL with a `rect_count` above 0; with `BWR_NO_DLL` when the game runs no in-game DLL; and with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `rects` is NULL or holds `rect_count * 4` values.

### `bwr_input_poll`

```c
BwrStatus bwr_input_poll(BwrSession* session, BwrInput* events, uint32_t input_size, uint32_t capacity, uint32_t* out_count, uint64_t* out_lost);
```

Takes the events queued for `session` since its last poll (see `bwr_input_capture`), oldest first: writes up to `capacity` of them to `events`, each `input_size` bytes (the caller's `sizeof(BwrInput)`, see `bwr_abi_version`), their count to `*out_count` and to `*out_lost` the count of events lost before them. The queue holds the last 512 events, a fixed number because the game's window procedure that queues them never waits on a session or makes it room; the older ones are lost when the session does not poll in time, and a session that lost some (`*out_lost` above 0) takes the keys and buttons it holds down as up again. An event with text (`BWR_INPUT_IME_UPDATE`, `BWR_INPUT_IME_RESULT`) is the last of a call, so `bwr_input_text` right after reads its whole text. A session without a capture reads no events.

Fails with `BWR_INVALID` when, with a `capacity` above 0, `events` is NULL or `input_size` is below the `BwrInput` of ABI 1.0, or when an out pointer is NULL, and as `bwr_input_capture` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `events` is NULL or valid for `capacity * input_size` bytes of writes; `out_count` and `out_lost` for one write each.

### `bwr_render_callback_set`

```c
BwrStatus bwr_render_callback_set(BwrSession* session, void (*callback)(void* user), void* user);
```

Registers `callback` with `user` on `session`, which must come from `bwr_open_self`: the game calls it on the game thread once per screen update it draws, right before it draws the update's draw lists, so what the callback draws with `bwr_draw` shows in that same update. Screen updates come as often as the game presents its screen, also between game frames, in the menus and while the game is paused, and not while the game draws nothing (its window minimized). The game waits until the callback returns, so its time is the screen's. A callback that animates measures the time between two calls itself.

Inside the callback the session may make any call but those that wait, which fail on the game thread (see below). `bwr_draw`, `bwr_image_set`, `bwr_image_share`, `bwr_text_size`, `bwr_ui_hide` and `bwr_filter_set` take effect in the update being drawn, the other calls of the screen from the next update on; `bwr_text_size` with `BWR_RESOLUTION_RENDER` measures at that update's render size. `bwr_acquire` reads the game as it stands, the last frame the game stepped, with a read of its own that no frame boundary shares, so it costs a whole read of the subscribed sources each time: keep the frame of the frame callback instead where it will do. `bwr_release`, `bwr_submit` (its commands run at the next frame boundary) and `bwr_result_poll` work as on the game thread elsewhere. `bwr_step`, `bwr_result_wait` and `bwr_render_wait` fail on the game thread; the callback must not wait for another thread either, as the screen does not update until it returns.

A screen update the game draws while a frame, loop or render callback runs (a frame callback that presses a menu button runs the game's dialog loop, which draws) calls no render callback.

The rules are those of `bwr_frame_callback_set`: every session has its own callback and user value, they run in the order they were first registered, a second registration replaces the first and keeps its place, `NULL` removes it, and closing the session does too. Fails with `BWR_UNSUPPORTED` for a `bwr_open` session and when this process runs no frame hook: the game cannot call a function of another process, so a session there waits for the screen updates with `bwr_render_wait` and draws after each.

Safety: `session` is from `bwr_open` or `bwr_open_self`; the callback and `user` follow the rules of `bwr_frame_callback_set`.

### `bwr_render_wait`

```c
BwrStatus bwr_render_wait(BwrSession* session, uint32_t timeout_ms, uint64_t* out_count);
```

Waits up to `timeout_ms` milliseconds for the game to draw a screen update this call has not yet returned for, and writes the game's count of screen updates to `*out_count`. The first call on a session waits for the next update. A `bwr_open` session of another process, which no render callback reaches, draws in step with the screen this way: it waits, then draws its list for the next update. The game does not wait for the session, and updates that come while it does not wait are counted, not queued.

Fails with `BWR_TIMEOUT` when no update came in the time, with `BWR_INVALID` for a NULL `out_count` and on the game thread (which draws the updates), and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_count` is valid for one write.

### `bwr_submit`

```c
BwrStatus bwr_submit(BwrSession* session, const BwrCommand* commands, uint32_t count, uint32_t command_size, uint64_t* out_ids);
```

Queues `count` commands and returns at once; the ids written to `out_ids` (one per command) name them in `bwr_result_poll`.

`commands` is an array of `count` elements of `command_size` bytes each, the program's `sizeof(BwrCommand)` (see `bwr_abi_version`).

Needs a game running the in-game DLL; a session opened before the game loaded it reaches it once it runs. A command is submitted against the session's last acquired frame: it runs only in that frame's match, and its units are the ids of that frame. A session whose last acquire found no match, or that acquired none, submits commands that run in the match running at the frame boundary that executes them. A command that reaches the frame boundary outside its match ends `BWR_RESULT_UNAVAILABLE`, except `BWR_COMMAND_SET_MAP`, which needs no match.

Commands queue on the session's own lane of the game's command queue and run at its next frame boundary. Inside a frame callback that is this very boundary, and a command that finds the lane full (a lane holds a megabyte of queued records: thousands of commands, fewer when they name many units or carry long text; a command larger than half a lane gets a lane of its own) runs the queued ones first, so a callback may submit any number. From another thread a full lane is waited on for a moment, then the command ends `BWR_RESULT_UNAVAILABLE`; the game thread outside a frame callback, which nothing would drain for, does not wait and ends it the same way at once.

A session's commands run in the order it submitted them; commands that reach the same frame boundary run in the order of their ids. The lane is the session's from its first submit until it closes, so a program that stops or exits halfway holds up no other session; the game frees the lane of a program that exited.

A field a command's kind does not read is ignored. What the game thread finds wrong with a field the kind reads (out of range) ends the command `BWR_RESULT_FAILED`, not the call, and `bwr_result_message` says why.

Returns `BWR_GONE` when the game process exited, `BWR_NO_DLL` when the game runs no in-game DLL, `BWR_INSTALL_FAILED` when that DLL could not install its frame hook, and `BWR_FAILED` (`BWR_GONE` once the game exited), queuing none, when the game did not take the session's command lane or there is no memory for one. A session submits any number of commands, each naming any number of units. Returns `BWR_INVALID`, and queues none, for NULL `commands` or `out_ids`, `count` 0, a `command_size` below the `BwrCommand` of ABI 1.0, a `kind` that is no `BWR_COMMAND_*` value (0 among them), a bit of `flags` no `BWR_COMMAND_FLAG_*` sets, a `reserved` other than 0, or NULL `units` with `unit_count` above 0 in a kind that names units (a unit kind or `BWR_COMMAND_ADD_FOG_SPRITES`).

Safety: `session` is from `bwr_open` or `bwr_open_self`; `commands` holds `count` commands of `command_size` bytes each, whose `units` arrays are valid; `out_ids` is valid for `count` writes.

### `bwr_result_poll`

```c
BwrStatus bwr_result_poll(BwrSession* session, uint64_t id, BwrResult* out);
```

Current result of `id`, an id of `bwr_submit` or of a request (`bwr_lobby_*`, `bwr_match_start`, `bwr_menu_press`, `bwr_menu_select`, `bwr_file_copy`, `bwr_game_save`, `bwr_config_apply`), into `*out`, without waiting. `out->size` is set before the call (see `bwr_abi_version`).

A queued command reads `BWR_RESULT_PENDING` until the frame boundary executes it; a request reads it until its effect shows in the game or it fails. The game keeps the results of the newest 1024 command ids, and of every request that has not ended, however many. A request's outcome stays while the session that posted it is open and no session read it; once a session read it (a poll or wait that returned its ended state) or its session closed, it stays until more than 64 such outcomes are kept, the one that ended first giving way first. An id no longer kept reads `BWR_RESULT_EXPIRED`. The ids are the game's, so any session on the game may poll them. When the result is not `BWR_RESULT_OK`, `bwr_result_message` says why.

Fails with `BWR_INVALID` for a NULL `out`, a `size` below the `BwrResult` of ABI 1.0 or an id the game never issued (0 among them), with `BWR_GONE` when the game process exited, with `BWR_NO_DLL` when the game runs no in-game DLL, with `BWR_INSTALL_FAILED` when that DLL could not install its frame hook and, for a request id, with `BWR_FAILED` when this process has no room to map the game's request results.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.

### `bwr_result_wait`

```c
BwrStatus bwr_result_wait(BwrSession* session, uint64_t id, uint32_t timeout_ms, BwrResult* out);
```

Waits up to `timeout_ms` for `id` (as in `bwr_result_poll`) to end and writes its result to `*out`: `BWR_OK` once it ended (any state but `BWR_RESULT_PENDING`), `BWR_TIMEOUT` with the result still `BWR_RESULT_PENDING` when it did not. Waiting longer is the program's choice and a timeout does not stop the command or request: `bwr_lobby_cancel` ends a request. Fails as `bwr_result_poll` does, and with `BWR_INVALID` on the game thread of the process (a frame callback), which would wait for itself.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.

### `bwr_result_message`

```c
BwrStatus bwr_result_message(BwrSession* session, uint64_t id, char* buffer, uint32_t capacity, uint32_t* out_length);
```

Writes why `id` (as in `bwr_result_poll`) did not end `BWR_RESULT_OK` to `buffer` and its length to `*out_length` (see Text in the overview): for a command a sentence of this ABI, for a request the text the game put up, in its language, or this ABI's own. Empty while the id is pending, once it ended `BWR_RESULT_OK`, and once it expired. Fails as `bwr_result_poll` does, and with `BWR_INVALID` for a NULL `out_length` or a NULL `buffer` with a `capacity` above 0.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `buffer` is valid for `capacity` bytes of writes and `out_length` for one write.

### `bwr_inject`

```c
BwrStatus bwr_inject(uint32_t pid, const char* module, const char* export_name);
```

Loads a DLL into running game `pid` through a window hook (UTF-8 paths).

With `export_name` NULL it loads the in-game DLL alone: `module` is the `bwrapi.dll` to load, NULL for the DLL that holds this function. It returns once the DLL installed its frame hook, at once when the game runs it already. A program that only reads and commands needs nothing more.

With `export_name` set it loads the module DLL at `module`: `export_name` names the module's `WH_CALLWNDPROC` hook procedure, which runs on the game thread and installs the module there. The hook is removed after its first message, so a module that stays must pin itself in memory. The `bwrapi.dll` beside the module is loaded first when the game does not run one yet. Loading the same file again does not load a second copy.

The DLL must have the game's pointer width; a game of the other width is loaded by the `bwrapi-inject.exe` beside it. Sessions opened with `bwr_open` before the injection take commands and requests once the DLL runs.

Returns `BWR_INVALID` for a NULL `module` with an `export_name` and for a non-UTF-8 argument, `BWR_GONE` when no process has the id `pid` or it ended, `BWR_FAILED` when the load fails (no game window yet, a DLL that does not load or install) and `BWR_UNSUPPORTED` on a system other than Windows; the message is read with `bwr_last_error(NULL)`.

Safety: `module` and `export_name` are NUL-terminated strings or NULL.

### `bwr_key`

```c
BwrStatus bwr_key(BwrSession* session, uint32_t key, uint32_t action);
```

Sends a keyboard message to the window of the game of `session`, as the player's keyboard would: `key` is a Windows virtual-key code (the UTF-16 code unit for `BWR_KEY_CHAR`) and `action` a `BWR_KEY_*` value. The game takes its menu and match keys this way, for example `S`, `E`, `O` and `U` in its main menu. The key does not go through the IME. Without a modifier it works from any process on any game, with or without the in-game DLL, and returns once the message is posted; what the game does with it shows later. The call only posts a message, so any thread may make it, the game thread among them. The mouse is `bwr_mouse`.

Without the in-game DLL the call posts the key messages as Windows makes them with no modifier down (F10 as a system key, `WM_SYSKEYDOWN` and `WM_SYSKEYUP`), the game's message loop makes a key down's characters, and the modifiers the player holds count for the key.

With the in-game DLL the key runs on the game's thread, through the input callbacks and the captures of `bwr_input_capture` as the player's keyboard would send it, and the game sees exactly the modifiers `action` names. The key's first message and the messages that set and restore the modifiers go to the game's own window procedure, past the procedures other programs put on the game's window. Its messages are those Windows makes with those modifiers: F10 and a key with alt down and control up are system keys (`WM_SYSKEYDOWN`, `WM_SYSKEYUP`, and `WM_SYSCHAR` for `BWR_KEY_CHAR`), and alt pressed alone comes up as one too. A key down makes its characters as the game makes the player's, from the named modifiers (`WM_SYSCHAR` for a system key); the buttons of the game's menus take their keys from them. The key down goes to the game first, and its characters, its key up and the modifiers' restore follow it in the game's message queue in that order, so a menu the key opens takes them in its own message loop as it takes the player's. A dead key makes its dead character but does not join the next key, and a dead key the player pressed still joins the player's next key. The keys that change a key (control with a digit assigns a control group, shift, alt) are or-ed into `action` as `BWR_KEY_SHIFT`, `BWR_KEY_CONTROL` and `BWR_KEY_ALT`: the game gets a named modifier down before that key and up after it, and a modifier the player holds that the call does not name (shift, control, alt or a Windows key, of either side) up before it and down again after. The player's own keyboard is not touched. A modifier needs the in-game DLL. The game reads a modifier for its keys from the key state of its thread, which only real input and this call change, so a modifier sent as a `BWR_KEY_DOWN` and a `BWR_KEY_UP` of its own around a key is not held for that key. A modifier key sent itself is the key, not a modifier: it goes down or up as its own messages say and stays so.

Fails with `BWR_INVALID` for an unknown action, with `BWR_NO_DLL` when a modifier is or-ed in and the game runs no in-game DLL, with `BWR_FAILED` when the game has no window (yet) and with `BWR_GONE` when it exited.

A game that runs a BWAPI server may drop the orders this call makes: see Keys, mouse and files in the overview.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_mouse`

```c
BwrStatus bwr_mouse(BwrSession* session, int32_t x, int32_t y, uint32_t action);
```

Puts a mouse event of the player at game screen pixel (`x`, `y`) into the game of `session`: `action` is a `BWR_MOUSE_*` value. The point is in the pixels `BwrViewport.mouse_x` and `mouse_y` count: the game screen is 480 pixels tall and as wide as the window makes it (640 at 4:3; `BwrViewport.screen_width` and `screen_height` give both), and a point outside it is taken at its nearest edge. A click is a `BWR_MOUSE_LEFT_DOWN` and a `BWR_MOUSE_LEFT_UP` at one point, a selection box a down, moves and an up, and each call is one event in the order of the calls.

The game takes the point from the call and not from the real pointer, so the player's mouse stays where it is and keeps working, the window needs no focus, and no capture is left behind. The game keeps the point (its pointer, the highlight under it, the shape of a building to place) until a move or click of the player's mouse reaches it; a `bwr_input_capture` that keeps the player's moves leaves it there. The game itself still moves the real pointer when a match starts.

Each event goes the way of the player's mouse: the input callbacks and the captures of `bwr_input_capture` see it first, as the window message the mouse sends for it, and one that keeps it keeps it from the game.

The keys that change a click (shift to add to a selection or queue an order, control or alt for the units of one type on the screen) are or-ed into `action` as `BWR_MOUSE_SHIFT`, `BWR_MOUSE_CONTROL` and `BWR_MOUSE_ALT`, and the game sees exactly the modifiers `action` names: a named key goes down before that event and up after it, and a modifier the player holds that the call does not name (shift, control, alt or a Windows key, of either side) up before it and down again after. The player's own keyboard is not touched.

Needs the in-game DLL and runs on the game thread at its next message, so a call returns once the message is posted; what the game does with it shows later. Any thread may make the call, the game thread among them. Without the DLL nothing reaches the game: it reads the pointer from the mouse device, not from window messages, so only a call of its own mouse-event code inside its process places a point.

Fails with `BWR_INVALID` for an unknown action, with `BWR_NO_DLL` when the game runs no in-game DLL, with `BWR_FAILED` when the game has no window (yet) and with `BWR_GONE` when it exited.

A game that runs a BWAPI server may drop the orders this call makes: see Keys, mouse and files in the overview.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_chat_capture`

```c
BwrStatus bwr_chat_capture(BwrSession* session, uint32_t enable);
```

Turns the in-game chat capture on (`enable` 1) or off (0) for `session`, from `bwr_open_self` or, through the in-game DLL, `bwr_open`. While some session has it on, a line the local player types into the chat box is not sent but kept, and the lines the game records as received are kept with their sending player; each session that has it on takes every line with `bwr_chat_next`. With no session capturing, typed lines are sent as usual. Turning it off, or closing the session, drops the session's lines that were not taken. Every line the player types is kept, a window command such as `/wmode` among them. The game keeps the lines of a `bwr_open` session until it takes them, however many. Fails with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook, with `BWR_NO_DLL` for a `bwr_open` session of a game without the in-game DLL of this build, and with `BWR_INVALID` for an `enable` above 1.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_chat_next`

```c
BwrStatus bwr_chat_next(BwrSession* session, BwrChat* out, char* buffer, uint32_t capacity, uint32_t* out_length);
```

Takes the oldest chat line `session` kept: its kind and player into `*out`, its text (UTF-8) into `buffer` and the text's length into `*out_length` (see Text in the overview). `out->size` is set before the call (see `bwr_abi_version`). A line is taken whole or not at all: one whose text does not fit (`*out_length` is `capacity` or more) writes no text and stays the next line, so a call with a bigger buffer gets it. `out->kind` is 0, `*out_length` 0 and `buffer` empty when no line waits, and for a session that captures nothing. Fails with `BWR_INVALID` for a NULL `out` or `out_length`, a `size` below the `BwrChat` of ABI 1.0 or a NULL `buffer` with a `capacity` above 0.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write, `buffer` for `capacity` bytes of writes and `out_length` for one write.

### `bwr_replay_commands`

```c
BwrStatus bwr_replay_commands(BwrSession* session, uint64_t from_offset, uint8_t* buffer, uint32_t capacity, uint32_t* out_written, uint64_t* out_next_offset);
```

Copies the commands of the match's replay stream, from the stream offset `from_offset` on, into `buffer`: the commands the game recorded, every player's, or in a replay the commands it has played. Needs no subscription and does not touch the game thread.

The stream starts at offset 0 with the match, and each reader keeps the offset it is at: the `*out_next_offset` of its last call, 0 before the first. Only commands of game frames the game has finished are copied, as many as `capacity` holds, so no command is handed out twice or missed, whatever other readers do. `capacity` is at least 1024, which holds every record the game writes to the stream. A frame's commands are handed out together when they fit; a frame with more than `capacity` holds, which the game writes as several records, comes in parts over the next calls, in order.

An entry is, little endian and packed: `u32` game frame, `u8` slot of the player that gave the command in the game's network layer, `u8` length, then `length` bytes of the command as the replay file holds it, the id first. `*out_written` is the bytes copied and `*out_next_offset` the offset to ask from next; with no new frame the call writes nothing and returns the same offset.

A `from_offset` past the end of the stream means a new match began: the call writes nothing and sets `*out_next_offset` to 0, so the reader reads the new match from its start. A replay's stream ends at the commands of the frames it has played, so a replay sought back shows as a new match to a reader that read ahead of it.

Fails with `BWR_INVALID` for a NULL pointer or a smaller `capacity`, with `BWR_NOT_IN_GAME` outside a match, `BWR_TIMEOUT` when the game's buffer could not be read just now (call again), `BWR_GONE` when the process exited and `BWR_FAILED` when its memory cannot be read.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `buffer` is valid for `capacity` bytes of writes; `out_written` and `out_next_offset` are valid for one write each.

### `bwr_config_apply`

```c
BwrStatus bwr_config_apply(BwrSession* session, uint64_t* out_id);
```

Has the in-game DLL of the game of `session` read its configuration and apply it to the game: the BWAPI configuration file `bwapi-data/bwapi.ini` beside the game's executable (or the file `BWAPI_CONFIG_INI` names), each key of which the variable `BWAPI_CONFIG_<SECTION>__<KEY>` of the game's environment overrides (see `BwrStartOptions.environment`). It applies the `[auto_menu]` menu automation and its replay save, the `[starcraft]` seed override and lag drop, and the `[window]` placement. A missing file is BWAPI's defaults. The DLL applies nothing on its own: a game nobody calls this for keeps the game's own behavior whatever the file says. Once applied, the settings are read again at every match start and end; calling this again reads the file again, and while a lobby request has the menus, the auto menu settings it reads wait for the lobby to end.

It is a request as `bwr_lobby_create` is, from a `bwr_open` session as from a `bwr_open_self` session: the id written to `*out_id` names it in `bwr_result_poll`, and it ends `BWR_RESULT_OK` once the game thread applied the configuration, at the thread's next pass. It runs beside the requests that drive the menus. When a code detour the replay save name or the seed override needs does not stand, the rest still applies and the request ends `BWR_RESULT_FAILED` naming it; calling again tries it again. Id and failures are those of `bwr_lobby_create`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_id` is valid for one write.

### `bwr_config_string`

```c
BwrStatus bwr_config_string(const char* section, const char* key, char* buffer, uint32_t capacity, uint32_t* out_length);
```

Reads one value of the BWAPI configuration as `bwr_config_apply` reads it, in the calling process: the variable `BWAPI_CONFIG_<SECTION>__<KEY>` when it is set, else the key in the file `BWAPI_CONFIG_INI` names or in `bwapi-data/bwapi.ini` beside the executable of this process. Writes the value to `buffer` and its length to `*out_length` as every call that writes text does (see Text in the overview); a key that is not set is the empty string. Fails with `BWR_INVALID` for a NULL or non-UTF-8 `section` or `key`, a NULL `out_length`, or a NULL `buffer` with a `capacity` above 0.

Safety: `section` and `key` are NUL-terminated strings; `buffer` is valid for `capacity` bytes of writes and `out_length` for one write.

### `bwr_config_int`

```c
BwrStatus bwr_config_int(const char* section, const char* key, int32_t default_value, int32_t* value);
```

Reads one integer of the BWAPI configuration: the variable `BWAPI_CONFIG_<SECTION>__<KEY>` when it is set, else the key in the file `BWAPI_CONFIG_INI` names or in `bwapi-data/bwapi.ini` beside the executable of this process. The file value reads as the Windows profile API reads an integer. Writes the value to `*value`, or `default_value` when the key is not set. Fails with `BWR_INVALID` for a NULL or non-UTF-8 `section` or `key`, or a NULL `value`.

Safety: `section` and `key` are NUL-terminated strings; `value` is valid for one write.

### `bwr_instance_number`

```c
BwrStatus bwr_instance_number(uint32_t* value);
```

Writes to `*value` the instance number of this process, BWAPI's `instanceID`: the number of running processes of this executable, this one included, so the first game is 1. Fails with `BWR_INVALID` for a NULL `value`.

Safety: `value` is valid for one write.

### `bwr_draw`

```c
BwrStatus bwr_draw(BwrSession* session, const BwrDrawList* list);
```

Draws `list` into the game screen on `session`: every screen update the game draws until the session's next call shows the list, above the game screen and its console and below the cursor. The list is copied before the call returns; `NULL` or an empty list draws nothing and takes the session's shapes off at once, keyed ones without their exit.

A `bwr_open` session of another process hands its list whole to the game's in-game DLL in shared memory: a thread of the DLL takes it as it comes, reads it as this call reads it, and draws it with the lists of the game's own sessions by the same rules, so a screen update shows the earlier list or the new one, never a part. That session's list, images, fonts, hidden parts, filter and input capture end when it closes or its process ends.

A session's list replaces only its own earlier list: the lists of the other sessions (the BWAPI server's among them) are drawn too, and closing the session ends its list. All lists are drawn in three layers, each holding the lists in the order the sessions first drew: at the bottom the shapes of `BWR_RESOLUTION_GAME` lists drawn pixel for pixel, with their text in the bitmap fonts; above them the sprites and the text in fonts of `bwr_font_set` of every list and the shapes of `BWR_RESOLUTION_RENDER` lists; at the top the text in the game's TrueType font of every list. The shapes stay until the session's next call, over the menus and after the match too. A game whose screen updates are off (`BWR_COMMAND_SET_GUI` with `x` 0) draws nothing until they are on again.

Fails with `BWR_INVALID`, naming the shape and its column, when `shapes` is NULL with a `count` above 0, a shape's `kind` is not a `BWR_SHAPE_*` value, its `coordinates` not a `BWR_COORDINATES_*` value (but for an `OPACITY` shape, which has no place), its `solid` above 1, its `text_size` above 3, its `align`, `valign`, `ease` or `wave` not a `BWR_ALIGN_*`, `BWR_VALIGN_*`, `BWR_EASE_*` or `BWR_WAVE_*` value, its `enter_scale` or `pulse_scale` below -100, an angle of it or its `spin` not a finite number, or a column it does not read not 0 (see `BwrShape`), a text shape names bytes outside the text, an image shape names bytes outside the pixels or has an `extra1` or `extra2` of 0 or less or a `data_len` other than `extra1 * extra2 * 4`, `colors` is not a `BWR_COLORS_*` value, `resolution` is not a `BWR_RESOLUTION_*` value, `reserved` is not 0 or `shape_size` is below the `BwrShape` of ABI 1.0; with `BWR_FAILED`, keeping the session's earlier list, when the memory cannot hold a copy of the list's pixels; with `BWR_NO_DLL` for a `bwr_open` session on a game that runs no in-game DLL; and with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook. Any number of sessions draw on a game.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `list` is NULL or holds `count` shapes, `text_bytes` bytes of text and `pixel_bytes` bytes of pixels.

### `bwr_image_set`

```c
BwrStatus bwr_image_set(BwrSession* session, uint32_t image, uint32_t width, uint32_t height, const uint8_t* pixels, uint32_t flags);
```

Sets image `image` of `session` to the `width` by `height` pixels at `pixels`: 4 bytes R, G, B, A in memory order for each pixel, top row first, the alpha not multiplied into the colors unless `flags` has `BWR_IMAGE_FLAG_PREMULTIPLIED`. `flags` are the `BWR_IMAGE_FLAG_*` bits. The sprites of the session's lists (`BWR_SHAPE_SPRITE`) draw it once it is ready, a few milliseconds after the call as a rule, and draw it clean however far they shrink it. The pixels are copied before the call returns. Setting a number again replaces the image, in the sprites already drawn too, which draw the image it replaces until the new one is ready; a NULL `pixels` removes it, and closing the session removes all of its images. Every session has its own numbers, which `bwr_image_share` shares. An image the memory or the game's device cannot make ready draws nothing; `bwr_image_state` tells when it is ready or failed. A `bwr_open` session of another process copies the pixels once into shared memory, which the in-game DLL draws from as they lie, and keeps no copy of its own.

Image numbers start at 1: 0 names no image, as a sprite's `image` 0 draws nothing.

Fails with `BWR_INVALID` when `image` is 0, `flags` has a bit no `BWR_IMAGE_FLAG_*` sets or `BWR_IMAGE_FLAG_TINT` or `SD`, or `pixels` is not NULL and `width` or `height` is 0 or above 16384; with `BWR_FAILED`, keeping the image the number had, when the memory cannot hold a copy of the pixels; and as `bwr_draw` does when the game cannot be reached. A session holds any number of images.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `pixels` is NULL or holds `width * height * 4` bytes.

### `bwr_image_share`

```c
BwrStatus bwr_image_share(BwrSession* session, uint32_t image, void* handle, uint32_t flags);
```

Makes image `image` of `session` the Direct3D 11 texture a process shares by `handle`, in place of what `bwr_image_set` gave that number. The sprites of the session's lists (`BWR_SHAPE_SPRITE`) then draw what the texture holds at each screen update, with no copy: what the other process draws into it shows from the next screen update on. The texture's colors are taken as R, G, B, A, the alpha not multiplied into them unless `flags` has `BWR_IMAGE_FLAG_PREMULTIPLIED`; `flags` are the `BWR_IMAGE_FLAG_*` bits. Nothing waits for the other process: a screen update may show a scene it is still drawing. `handle` is an NT handle of `IDXGIResource1::CreateSharedHandle` (a texture made with `D3D11_RESOURCE_MISC_SHARED_NTHANDLE`) valid in the calling process; the handles of `IDXGIResource::GetSharedHandle` are not taken. The session keeps the texture until it sets the number again, removes it with `bwr_image_set` and a NULL `pixels`, or closes, or until the game makes its renderer anew.

The game's Direct3D 11 device is taken at the game's next screen update after the first call that needs it: this call, `bwr_image_set` with pixels, or `bwr_draw` with a sprite or a `BWR_RESOLUTION_RENDER` list. On a `bwr_open_self` session a call made before that update fails with `BWR_FAILED`, and a call after it finds the device.

A `bwr_open` session of another process hands the handle to the in-game DLL and returns: the DLL opens the texture as soon as it knows the game's device, and `bwr_image_state` tells whether it could. The handle goes over as the DLL's own copy, which the DLL takes from this process (the game needs the right to duplicate this process's handles); the caller may close its handle once the call returned.

Fails with `BWR_INVALID` when `image` is 0, `handle` is NULL or not a handle of this process, or `flags` has a bit no `BWR_IMAGE_FLAG_*` sets or `BWR_IMAGE_FLAG_TINT` or `SD`; on a `bwr_open_self` session with `BWR_FAILED` while the game's device is not known yet, as above, and when the device cannot open a texture by `handle` (the message tells these apart), and with `BWR_UNSUPPORTED` when this process runs no frame hook and when the game renders without Direct3D 11 or its device cannot draw the texture; and on a `bwr_open` session as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_image_state`

```c
BwrStatus bwr_image_state(BwrSession* session, uint32_t image, uint32_t* out_state);
```

Writes to `*out_state` how image `image` of `session` stands (`BWR_IMAGE_STATE_*`): set or not, its texture being made, ready, or failed. An image of `bwr_image_set` is made into a texture on a worker thread a few milliseconds after the call; a texture of `bwr_image_share` that a `bwr_open` session handed over waits for the in-game DLL to open it. While the game's Direct3D 11 device is not used the images are drawn as they are, so an image is ready at once.

Fails with `BWR_INVALID` for an `image` of 0 or a NULL `out_state`, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_state` is valid for one write.

### `bwr_font_set`

```c
BwrStatus bwr_font_set(BwrSession* session, uint32_t font, const BwrFont* spec);
```

Sets font `font` of `session` to `*spec` (`spec->size` set before the call, see `bwr_abi_version`). The text shapes of the session's lists whose `font` is the number draw in it from the next screen update on, with every size, outline, shadow and alignment a text shape takes. A character the font's faces lack is drawn in the installed font Windows takes for it in the user's language, scaled to the font; a character no installed font has is left out.

A font of the game (`BWR_FONT_SOURCE_GAME`) is read from the game's memory at the call: the game may load other faces for its menus than for a match, so a program that wants the faces the game draws with now sets the font again when the stage changes. A font of the game's data is read from the game's install where it runs, never copied elsewhere.

Setting a number again replaces its font in the shapes already drawn too; a NULL `spec` removes it, and closing the session removes all of its fonts. Every session has its own numbers. Font 0 is the game's own font and is not set. The call can be made on any thread. A `bwr_open` session of another process sets the font in its own process too, reading the game's memory and data the same way, where `bwr_text_size` measures it, and the in-game DLL sets the same font for the game.

Fails with `BWR_INVALID` when `font` is 0, `spec->size` is below the `BwrFont` of ABI 1.0, `source` is not a `BWR_FONT_SOURCE_*` value, `game_font` is above 3 or not 0 for another source, `name` is NULL or not UTF-8 for `SYSTEM` and `GAME_DATA` or not NULL for `GAME`, `pixel_size` is not above 0 and at most 2048, `weight` is above 999 or `italic` above 1; with `BWR_FAILED`, keeping the font the number had, when no family installed in Windows has the name (no other family is taken in its place: the program chooses another), the game's data holds no font file of the path or cannot be read, the game has not loaded `game_font` or its face 0 is empty or no font, or this Windows cannot load a font from memory (before Windows 10 1703); with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook and when DirectWrite 2 (Windows 8.1 and later) cannot be loaded; and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `spec` is NULL or valid for the reads its `size` names, and its `name` NULL or a NUL-terminated string.

### `bwr_game_font_read`

```c
BwrStatus bwr_game_font_read(BwrSession* session, uint32_t game_font, BwrGameFace* rows, uint32_t capacity, uint32_t row_size, uint32_t* out_count);
```

Reads the faces of the game's TrueType font `game_font` (0 to 3, as `BwrShape.text_size` numbers the game's fonts) into `rows`, one `BwrGameFace` each: the faces in the order the game tries them for a character, then the faces the order leaves out by their place. Only faces that hold a font file are listed. `BWR_FONT_SOURCE_GAME` of `bwr_font_set` draws in these faces. The rows are `row_size` bytes apart, the program's `sizeof(BwrGameFace)` (see `bwr_abi_version`). At most `capacity` rows are written, and `*out_count` is the number of rows there are, so a call with `capacity` 0 sizes the buffer; `rows` may be NULL when `capacity` is 0. The game loads its fonts as it starts and may load other faces between its menus and a match, so the rows may change between two calls. It reads the game's memory, so it works from any process and for a game that runs no in-game DLL; `*out_count` is 0 while the game has not loaded the font.

Fails with `BWR_INVALID` for a NULL `out_count`, a `game_font` above 3, a NULL `rows` with a `capacity` above 0 or a `row_size` below the `BwrGameFace` of ABI 1.0, and with `BWR_GONE` when the process exited.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `rows` is valid for `capacity` rows of `row_size` bytes; `out_count` is valid for one write.

### `bwr_text_size`

```c
BwrStatus bwr_text_size(BwrSession* session, const BwrShape* shape, uint32_t shape_size, const char* text, uint32_t text_bytes, uint32_t resolution, int32_t* out_width, int32_t* out_height);
```

Measures `text`, `text_bytes` bytes of UTF-8 that need no NUL (as `BwrDrawList.text` is), as the text shape `shape` draws it in a list of `resolution` (`BWR_RESOLUTION_*`), and writes its width to `*out_width` and its height to `*out_height`, in that resolution's pixels. `shape_size` is the caller's `sizeof(BwrShape)` (see `bwr_abi_version`); the shape's place, kind, color and `data_*` are not read, its other columns are checked as `bwr_draw` checks them. A box of the size so stands behind the text with no gap.

In a font of `bwr_font_set` (`font` above 0) the text is measured as the shape lays it out: its lines wrapped at `wrap_width` and cut to `max_lines`, the room of `letter_gap` and `line_gap` added. The width is that of the widest line without its spaces at the end, the height the lines' count times the font's line height plus the gaps between them, both rounded up and no less than 0; the outline and the shadow reach beyond them. An empty text is one line high. The call can be made on any thread.

In the game's fonts (`font` 0, `text_size` 0 to 3) the width is that of the widest line and the height the lines' count times a line's height: the codes that color or align the text take no width, a newline starts a line, and an empty text is one line high. Each list measures in the fonts it draws in (see `BwrShape`): a `GAME` list measures characters up to U+00FF in the game's bitmap font and the others in its TrueType font, all of them in the TrueType font while the bitmap fonts cannot be read, and a `RENDER` list every character in the TrueType font; a tab is twice the widest character of the bitmap font, or four spaces of the TrueType font. The game's font functions run, so this call is made on the game's thread only: from a frame, loop or input callback.

A `bwr_open` session of another process measures in its fonts of `bwr_font_set` in its own process, without asking the game. It cannot measure in the game's fonts, which only the game's own functions on its thread measure.

Fails with `BWR_INVALID` when `shape` is NULL, `shape_size` is below the `BwrShape` of ABI 1.0, a column of the shape holds a value `bwr_draw` refuses, the session has no font of the shape's `font`, `text` is NULL with a `text_bytes` above 0, `resolution` is not a `BWR_RESOLUTION_*` value, an out pointer is NULL or a call in the game's fonts is made on another thread; with `BWR_FAILED` for the game's fonts in `BWR_RESOLUTION_RENDER` before the game's first screen update has told the size it renders at (`Viewport.render_width`); with `BWR_UNSUPPORTED` for a `bwr_open` session in the game's fonts and for a `bwr_open_self` session in a process that runs no frame hook; and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `shape` is NULL or holds `shape_size` bytes; `text` is NULL or holds `text_bytes` bytes; `out_width` and `out_height` are valid for one write each.

### `bwr_ui_hide`

```c
BwrStatus bwr_ui_hide(BwrSession* session, uint32_t parts);
```

Hides the game's own `parts` (`BWR_PART_*`, OR them or 0 to show all) on the screen of the session's game, from the game thread's next frame on, by dropping the game's own draw commands for them before the game draws them. The overlay of `bwr_draw` stays; a hidden world shows black. Several sessions can hide parts; a part shows again once no session hides it, which closing the session, or the end of its process, also does. The console dialogs `MINIMAP` to `RESOURCES` are hidden by their screen's visible flag, as `bwr_menu_hide` hides a screen, and the two count together. Fails with `BWR_INVALID` when `parts` has a bit no `BWR_PART_*` sets, with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook and for a bit past `HUD` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_tint_set`

```c
BwrStatus bwr_tint_set(BwrSession* session, const BwrTint* tints, uint32_t count, uint32_t tint_size, const uint8_t* text, uint32_t text_bytes);
```

Replaces all of the session's tints of the game's own screen with the `count` tints at `tints` (`BwrTint`), from the next screen update on; `count` 0 takes them all off, which closing the session also does. `text` holds the UTF-8 bytes the tints of a control name its screen in. The tints of several sessions multiply where they meet, and a unit tinted by several takes the product of their `multiply` and the `player_color` named last. The session's tints are its own wishes: no call reads them back.

Fails with `BWR_INVALID`, naming the tint and its column, when `tints` is NULL with a `count` above 0, `tint_size` is below the `BwrTint` of ABI 1.0, or a tint holds a value it does not take (see `BwrTint`): a `target` that is not a `BWR_TARGET_*` value or is `NONE`, a `reserved` other than 0, a bit of `parts` no `BWR_PART_*` sets or of a console dialog or `HEALTH_BARS`, a `target_id` of a `PART` that is not one console dialog's bit or of a `CONTROL` not -32768 to 32767, a place that is not a finite number, a factor or channel that is negative or not a finite number, a column its target does not read that is not 0, or a control's screen name outside `text` or not UTF-8; with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0; and as `bwr_draw` does when the game cannot be reached. A refused call keeps the session's earlier tints.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `tints` is NULL or holds `count` tints of `tint_size` bytes each; `text` is NULL or holds `text_bytes` bytes.

### `bwr_cursor_scale`

```c
BwrStatus bwr_cursor_scale(BwrSession* session, float scale, float anchor_x, float anchor_y);
```

Draws the game's cursor `scale` times its size on the screen of the session's game, from the next screen update on, keeping the point `anchor_x`, `anchor_y` of the cursor's quad (0 to 1 from its left and top) where it is. The game's arrow clicks at its quad's top left (0, 0); its other cursors (a unit under the pointer, a target to pick) click at their middle (0.5, 0.5); `bwr_cursor_read` gives the quad. A `scale` of 1 gives the cursor back its size. Of several sessions the one that set last counts; closing the session takes its scale off. Fails with `BWR_INVALID` when `scale` is not above 0 or it or an anchor is not a finite number, with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_world_height`

```c
BwrStatus bwr_world_height(BwrSession* session, float share);
```

Draws the game's world on the top `share` (0.5 to 1) of the game screen's height of the session's game: 1 draws it to the screen's bottom, behind the console, as the game does under its observer interface. The game lays out the world's height, the map view, the scroll limits and the mouse's world area again, at its next pass through a match (in a match the session joins later too), and again after it sets its own share (a match's start, a change of interface); `BwrViewport.height` and `screen_max_y` follow. The console stays drawn over the world; `bwr_ui_hide` hides it (`CONSOLE_FRAME` with the dialog parts), but the game keeps taking the clicks in the console's place as its own, also while hidden: there the world takes no click. 0 takes the session's share off. Of several sessions the one that set last counts; once none sets one, closing the session or the end of its process too, the game gets back the share it had before, unless it set another since. Fails with `BWR_INVALID` when `share` is neither 0 nor 0.5 to 1, the shares the game's own layout of the world keeps (it moves any other share into that range), with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_unexplored_shade`

```c
BwrStatus bwr_unexplored_shade(BwrSession* session, float shade);
```

Sets how dark the game draws the parts of the map its player has not explored yet, on the game screen and the minimap of the session's game, from the next screen update on. `shade` runs from 0 to 1: 1 is the game's own black, 0 is as dark as explored parts out of sight, and a value between lies between the two. Below 1 the ground the game draws under that black shows through. Only the darkness changes: what the game knows (which parts are explored) stays, and what the game does not draw there stays unseen. A `shade` below 1 asks for the game's Direct3D 11 device at the next screen update, as a sprite does, and shows once the device is taken, which sets `BWR_CAP_COMPOSER`; a game that draws with another renderer takes the call and keeps its screen as it is. A `shade` of 1 gives the game back its black. Of several sessions the one that set last counts; closing the session takes its shade off. Fails with `BWR_INVALID` when `shade` is not a finite number from 0 to 1, with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_cursor_read`

```c
BwrStatus bwr_cursor_read(BwrSession* session, BwrCursor* out_cursor);
```

Writes the game cursor of the last screen update to `*out_cursor` (`BwrCursor`), also while a session hides it. The session's first call starts its watch, which closing the session ends, and fails with `BWR_FAILED` until the game draws its next screen; from then on each call gives the last update's cursor. A program that hides the game cursor and draws its own keeps the point the game clicks at by drawing `BWR_COORDINATES_MOUSE` shapes, which the same screen update places at the mouse. Any thread may call. For a `bwr_open` session of another process the in-game DLL copies the cursor into shared memory at each screen update while such a session watches it. Fails with `BWR_INVALID` when `out_cursor` is NULL or `out_cursor->size` is below the `BwrCursor` of ABI 1.0, with `BWR_FAILED` as above, with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_cursor` is valid for `out_cursor->size` bytes, `size` set.

### `bwr_target_read`

```c
BwrStatus bwr_target_read(BwrSession* session, uint32_t target, uint32_t target_box, uint64_t id, const char* screen, BwrTargetRect* out_rect);
```

Writes to `*out_rect` (`BwrTargetRect`) the rectangle at the last screen update of the target `target` (`BWR_TARGET_*` but `NONE`) as a shape placed on it finds it: of a unit as `target_box` (`BWR_TARGET_BOX_*`) says, `id` its `target_id`, and `screen` the name of a control's menu screen (UTF-8, NUL-terminated; NULL for the other targets). A program that lays out its own interface around a target reads it here. The session's first call for a target starts its watch, and fails with `BWR_FAILED` until the game draws its next screen; from then on each call gives the last update's rectangle. A session watches every target it asked for, each until `bwr_target_unwatch` ends its watch or the session closes. Any thread may call. For a `bwr_open` session of another process the in-game DLL copies the rectangles into shared memory at each screen update. Fails with `BWR_INVALID` when `out_rect` is NULL, `out_rect->size` is below the `BwrTargetRect` of ABI 1.0, `target` or `target_box` is not one of their values or `NONE`, `id` of a `PART` is not one bit of a part shapes are placed on or of a `CONTROL` not -32768 to 32767, or `screen` is NULL for a `CONTROL` or not UTF-8; with `BWR_FAILED` as above; with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0; and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `screen` is NULL or a NUL-terminated string; `out_rect` is valid for `out_rect->size` bytes, `size` set.

### `bwr_target_unwatch`

```c
BwrStatus bwr_target_unwatch(BwrSession* session, uint32_t target, uint32_t target_box, uint64_t id, const char* screen);
```

Ends the session's watch of the target `bwr_target_read` started for the same `target`, `target_box`, `id` and `screen`: the in-game DLL stops working out its rectangle at each screen update, and the next `bwr_target_read` of it starts a new watch. Does nothing when the session does not watch it. Any thread may call. Fails with `BWR_INVALID` for the arguments `bwr_target_read` refuses, with `BWR_UNSUPPORTED` while `BWR_CAP_SCREEN_PARTS` is 0, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `screen` is NULL or a NUL-terminated string.

### `bwr_image_game`

```c
BwrStatus bwr_image_game(BwrSession* session, uint32_t image, uint32_t kind, uint32_t id, uint32_t flags);
```

Sets image `image` of `session` to the game's own picture `id` of the kind `kind` (`BWR_GAME_IMAGE_*`), read from the game's data in the art the game draws in, as `bwr_image_set` sets pixels: the sprites of the session's lists (`BWR_SHAPE_SPRITE`) draw it, `bwr_image_state` tells when it is ready, and `flags` are the `BWR_IMAGE_FLAG_*` bits. A game that draws SD gives the SD pictures (a command icon of 32 pixels at most), as `BWR_IMAGE_FLAG_SD` does in any game. One that draws HD gives the command icons and the group and transport wireframes at full size (an icon of 128 pixels at most), and the wireframes of `WIREFRAME` and the `UNIT` pictures at half size (a wireframe frame of 128 pixels), as their full-size files are a hundred megabytes and tens of megabytes per picture. A sprite of another size scales the picture smoothly, and with `BWR_CAP_COMPOSER` one drawn smaller than the picture does not shimmer (see `BWR_IMAGE_FLAG_NEAREST`); `bwr_picture_read` hands out the same pictures' pixels at a size of the caller's. A thread of the in-game DLL reads the game's files and decodes the picture after the call returns, and reads it again when the game changes between SD and HD; the image the number had shows until then. `bwr_image_state` is `BWR_IMAGE_STATE_PENDING` until the picture shows, and `BWR_IMAGE_STATE_FAILED` when the game's data cannot be opened, has no picture of `id` (past the frames of its file) or holds it in a format this build does not read. A `bwr_open` session of another process hands the kind and the id to the in-game DLL.

Fails with `BWR_INVALID` when `image` is 0, `kind` is not a `BWR_GAME_IMAGE_*` value or `flags` has a bit no `BWR_IMAGE_FLAG_*` sets; with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook; and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_picture_read`

```c
BwrStatus bwr_picture_read(const char* game, uint32_t kind, const uint32_t* ids, uint32_t count, uint32_t max_side, uint32_t flags, const BwrPictures** out_pictures);
```

Reads the game's own pictures `ids` (`count` of them) of the kind `kind` (`BWR_GAME_IMAGE_*`, `id` as `bwr_image_game` takes it) from the data of the game install `game`, and hands out their pixels in `*out_pictures` (NULL on failure), held until `bwr_picture_release`. `game` is the game's executable, as `BwrStartOptions.executable` or the image path of a running game's process names it, or the install folder (the one that holds `.build.info`), UTF-8; NULL is the executable of the calling process, for a module inside the game.

These are the pictures `bwr_image_game` draws, from the same files: the HD art, read in the size that holds at least `max_side` pixels on the picture's longer side where the data has one (the command icons are 128 pixels at most, their half-size files 64), or with `BWR_IMAGE_FLAG_SD` the SD art; each picture larger than `max_side` is scaled down so its longer side is `max_side`, each pixel the average of the area it covers, and a smaller one stays as it is. `max_side` 0 gives the pictures as the data holds them. `flags` takes `BWR_IMAGE_FLAG_TINT` and `BWR_IMAGE_FLAG_SD`, which turn the pictures as they turn those of `bwr_image_game`. A picture the data cannot give has its own status in its `BwrPicture`; the others are read.

It needs no session, no running game and no in-game DLL: it reads the install's data files in the calling thread and returns once they are read and decoded, which a command icon file takes some milliseconds for and a unit picture file tens of milliseconds (a full-size one is tens of megabytes). Keep it off a frame callback; a program reads many pictures of one kind in one call, which reads each of their files once. Any thread may call; `bwr_last_error(NULL)` on that thread gives the reason of a failure.

Fails with `BWR_INVALID` when `out_pictures` is NULL, `game` is not UTF-8, `kind` is not a `BWR_GAME_IMAGE_*` value, `flags` has a bit other than `BWR_IMAGE_FLAG_TINT` and `SD`, or `ids` is NULL with a `count` above 0; with `BWR_FAILED` when no install holds `game` or its data cannot be opened; and with `BWR_UNSUPPORTED` on a system other than Windows.

Safety: `game` is NULL or NUL-terminated; `ids` is NULL or holds `count` ids; `out_pictures` is NULL or valid for a write.

### `bwr_picture_release`

```c
void bwr_picture_release(const BwrPictures* pictures);
```

Releases the pictures of `bwr_picture_read`; NULL does nothing. Any thread may call.

Safety: `pictures` is NULL or from `bwr_picture_read` and not released before.

### `bwr_filter_set`

```c
BwrStatus bwr_filter_set(BwrSession* session, uint32_t kind, float strength, const float* values, uint32_t param_count);
```

Shows a filter (`BWR_FILTER_*`) over the whole screen of the session's game: a translucent layer above everything the game and `bwr_draw` drew, with `strength` 0 to 1 of its darkness or opacity and the `param_count` floats at `values` the kind reads (`TINT` reads up to 4, the other kinds none). It shows from the next screen update on, until the session sets `BWR_FILTER_NONE` or strength 0, or closes. A session's filter replaces its own earlier one; of several sessions the one that set last shows. It adds light or shade over the finished screen and cannot blur or bend it. Fails with `BWR_INVALID` when `kind` is not a `BWR_FILTER_*` value, `strength` is not a number from 0 to 1, `param_count` is above the values the kind reads, a value is not a number from 0 to 1, or `values` is NULL with a `param_count` above 0; with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook; and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `values` is NULL or holds `param_count` floats.

### `bwr_start`

```c
BwrStatus bwr_start(const BwrStartOptions* options, uint32_t* out_pid);
```

Starts the game `options` names with `bwrapi.dll` loaded in it, and writes its process id to `*out_pid`.

The paths are UTF-8. `options->arguments` is the command line after the executable: NULL gives the game `-launch`, which a game that Battle.net did not start needs (it ends within seconds without), and a string, the empty one among them, is used as it is. Relative paths (a bare file name among them) are taken from the caller's current directory, and the game loads the DLL by its absolute path, so both are the same file. `options->size` is set before the call (see `bwr_abi_version`).

The game runs while the DLL loads, from the first moments of its start. The DLL installs the frame hook at the game window's first message as it does in a game injected with `bwr_inject`, and from there on both are the same: wait for `BWR_CAP_COMMANDS` in `bwr_capabilities`, then use the game as any other. A game that already runs takes `bwr_inject`.

The DLL has the executable's pointer width, so a 64-bit caller starts an x86 game with the x86 `bwrapi.dll`. A 32-bit process cannot start an x64 game: it cannot list that game's modules to see the DLL load, so the start fails at once.

Starts run one at a time on the machine, across processes, and the call returns once the new game holds its own single-instance event. Until then it closes that event in any other game that makes one, so a game that another program or a person starts at the same moment does not end the new one.

A game that ends before it holds that event fails the call with `BWR_FAILED`. A game that is still running but holds it only after a long wait (a slow start) does not fail the call: it returns `BWR_OK` with the process id and the game goes on, so a program waits for `BWR_CAP_COMMANDS` as after any start.

Returns `BWR_INVALID` for a NULL `options` or `out_pid`, a `size` below the `BwrStartOptions` of ABI 1.0, a bit of `flags` no `BWR_START_FLAG_*` sets, a NULL `executable`, a text that is not UTF-8, and an `environment` entry without `=` or a name. Returns `BWR_OTHER_GAME` before it starts anything when another StarCraft holds the single-instance event and `BWR_START_FLAG_OTHER_INSTANCES` is not set, since a game started beside it would end at once. Returns `BWR_FAILED` when the game cannot be started or loaded, or when another start keeps its turn for 120 seconds, with the reason (the Windows error among them) as the message, read with `bwr_last_error(NULL)`; no game is left running then. Returns `BWR_UNSUPPORTED` on a system other than Windows.

Safety: `options` is valid for the reads its `size` names and its strings are NUL-terminated or NULL where allowed, its `environment` ending in an empty entry; `out_pid` is valid for one write.

### `bwr_games`

```c
BwrStatus bwr_games(BwrRunningGame* rows, uint32_t capacity, uint32_t row_size, uint32_t* out_count);
```

Lists the StarCraft processes that run on this machine, one `BwrRunningGame` row each: every process whose executable is named `StarCraft.exe`, in any case, of either pointer width and in any state. It lists the games `bwr_open` refuses too, a game of a build this ABI does not support and an x64 game seen from an x86 caller among them. It needs no session and no in-game DLL and works from any process, so a program finds the game it opens or injects by its `pid` without a process list of its own.

The rows are `row_size` bytes apart, the program's `sizeof(BwrRunningGame)` (see `bwr_abi_version`). At most `capacity` rows are written, and `*out_count` is the number of games there are, so a call with `capacity` 0 sizes the buffer; games start and end between two calls, so a program that sizes the buffer allows for more rows or calls again when `*out_count` exceeds `capacity`. `rows` may be NULL when `capacity` is 0. The order of the rows is the system's.

`bits` is 0 and `window` is 0 where the game cannot be queried or has no window yet, and `in_game_dll` is 0 for a game that runs no in-game DLL of this build (see `BwrRunningGame`). The call ends no game: a program that is done with one ends the process with the system's own call on its `pid`.

Fails with `BWR_INVALID` for a NULL `out_count`, a NULL `rows` with a `capacity` above 0 or a `row_size` below the `BwrRunningGame` of ABI 1.0, and with `BWR_UNSUPPORTED` on a system other than Windows.

Safety: `rows` is valid for `capacity` rows of `row_size` bytes; `out_count` is valid for one write.

### `bwr_stage`

```c
BwrStatus bwr_stage(BwrSession* session, BwrStage* out);
```

Reads the stage of the game of `session` into `*out`. It reads the game's memory, so it works from any process and for a game that runs no in-game DLL; the stage tells when the menus take a request (`BWR_STAGE_MENU` with `BWR_STAGE_FLAG_IMAGES_READY`) and when a match runs. `out->size` is set before the call (see `bwr_abi_version`). Fails with `BWR_INVALID` for a NULL `out` or a `size` below the `BwrStage` of ABI 1.0, with `BWR_GONE` when the process exited, and with `BWR_FAILED` when its memory could not be read, as for `bwr_acquire`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.

### `bwr_capabilities`

```c
BwrStatus bwr_capabilities(BwrSession* session, uint64_t* out);
```

Writes the `BWR_CAP_*` bits of what the game of `session` can do now to `*out`; the game may gain them later (an in-game DLL that is loading), so a program that waits for one calls this again. Fails with `BWR_INSTALL_FAILED` when the in-game DLL is in the game and could not install its frame hook (the message says why: it will not install later), with `BWR_NO_DLL` when the in-game DLL runs but is of another build than this program (its shared memory has another shape; the message says so, and the session reads frames from the game's memory instead of the DLL's), and with `BWR_GONE` when the game exited. `*out` is 0 whenever the call fails: every bit needs the in-game DLL of this build, which a game of another build's DLL does not run, and reading the game's memory needs no bit.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.

### `bwr_lobby_create`

```c
BwrStatus bwr_lobby_create(BwrSession* session, const BwrLobbyConfig* config, uint64_t* out_id);
```

Opens a lobby: takes the game from wherever its menus are to the lobby `config` names and leaves it waiting there, set up as asked.

The id written to `*out_id` names the request in `bwr_result_poll`, `bwr_result_wait` and `bwr_result_message`. The game must be in its menus with the images loaded (see `bwr_stage`); a request made earlier waits for that. The requests that drive the menus (`bwr_lobby_*`, `bwr_match_start`, `bwr_menu_press`, `bwr_menu_select`) run one after another in the order the game takes them, since the menus do one thing at a time; a later one waits until the one before has ended. The others (`bwr_file_copy`, `bwr_game_save`, `bwr_config_apply`) run beside them. Any number of sessions and processes post at once, and a program that stops or exits holds up no other.

The request ends `BWR_RESULT_OK` once the lobby's own screen shows the map, the game type and the local player's race: a single player game's create screen, or the game's network lobby (where a race the map fixes, which the lobby lets nobody change, stands for the race asked). Then `bwr_lobby_set_slot` changes slots and `bwr_lobby_start` starts.

It waits for what the game's screens do not show yet, such as a list that is still filling or a game to join that no host has listed (one may yet appear), also when the host leaves before the request ends, and while the game signs in to Battle.net; `bwr_lobby_cancel` ends the wait. A Battle.net sign-in that ends back on the connection screen ends the request `BWR_RESULT_FAILED`, and so do menus that stand on a screen the request has no way out of, such as the hotkey or option screens, which the message names. After a sign-in the player closed, the game shows that it logged out and ends itself once that message is confirmed, which the next request does as with any error message.

Slots and races are set where the create screen shows their boxes: a single player map that fixes them, as a `USE_MAP_SETTINGS` map usually does, hides them. The request does not check a slot nobody asked for, `bwr_lobby_set_slot` for such a slot ends `BWR_RESULT_FAILED`, and `bwr_lobby_read` shows no race for it.

Messages the game puts up are copied into the failure and closed. The request starts from the screens that are open: it leaves the screens of another kind of lobby (a single player screen for a network request, a network screen for a single player request, a local network screen for a Battle.net request, the other way round) for the main menu, and leaves a network lobby that is open when it begins for the screen before that lobby, then goes on to its own lobby. A request that then fails leaves the menus where it stopped. A request for the lobby that an earlier request opened and that still stands, with the same mode, map, game type, game name, password, visibility and turn rate, keeps that lobby and sets its local player's race again. A lobby waits for the next request without touching the screens, and stands until the player leaves its screen.

Returns `BWR_INVALID` for a NULL argument, a `size` below the `BwrLobbyConfig` of ABI 1.0, an unknown mode or race, an unknown game type when not joining, an empty map where one is needed or a map for a game to join, a text that is not UTF-8, or an unknown visibility. Returns `BWR_NO_DLL` when the game runs no in-game DLL, `BWR_INSTALL_FAILED` when that DLL could not install, `BWR_GONE` when the game exited, and `BWR_FAILED` when the in-game DLL no longer takes requests. The same holds for the other request calls. A name, password, private visibility or turn rate in a mode other than `BWR_LOBBY_BATTLE_NET_HOST` (a password also for `BWR_LOBBY_BATTLE_NET_JOIN`) ends the request `BWR_RESULT_FAILED`: only the create screen of a Battle.net game has them. So do a name or password longer than that screen's boxes take, a password for a public game and no password for a private one, as the screen makes a game private exactly when it has a password.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `config` is valid for one read; `out_id` for one write.

### `bwr_lobby_set_slot`

```c
BwrStatus bwr_lobby_set_slot(BwrSession* session, uint32_t slot, const BwrLobbySlot* slot_config, uint64_t* out_id);
```

Changes slot `slot` (0 to 11, as in `BwrLobby`) of the lobby the game shows: who sits in it and with which race. Id and the messages are those of `bwr_lobby_create`. The lobby is the one the game shows, whoever opened it: a network lobby (its host when the screen shows the start button) or a single player game's create screen. One that no request opened is taken as the screen shows it, and its other slots stay so.

Every lobby takes the local player in its own slot (its race changes): slot 0 of a single player game, and in a network lobby the player slot the game names as the local player's (`BwrLobby.local_slot`), wherever a move took it. A player who watches from an observer slot has no race. A network lobby joined takes only the local player's own slot.

A single player game takes a computer or nobody (`BWR_SLOT_CLOSED`) in slots 1 to 7. The host of a network lobby takes a computer, an open slot or nobody, and in an observer slot (8 to 11, which a lobby with observers has) an open slot (`BWR_SLOT_OPEN` or `BWR_SLOT_OBSERVER_OPEN`, which mean the same there and read back as `BWR_SLOT_OBSERVER_OPEN`) or nobody.

The host does what its slot menus do, without their question: a player who sits in the slot, or watches from it, leaves the lobby (in a team game a computer takes its team's slots and every player of the team leaves), then the game's lobby command for the slot is sent, which the game takes only from the host. The host's own slot is left as it is.

The request ends `BWR_RESULT_OK` only once the lobby's screen shows the slot as asked. It ends `BWR_RESULT_FAILED` when no lobby is open, for an open slot or an observer slot in a single player game, for a computer or a race in an observer slot, for `BWR_SLOT_HUMAN` in a slot that is not the local player's (or while the lobby's screen names none), for a slot the screen does not show as asked (a slot the map lacks or hides the boxes of, a race it does not offer, an observer slot the lobby does not have), and when a match begins meanwhile. It also ends `BWR_RESULT_FAILED` for a kind the slot menus do not set: `BWR_SLOT_NONE`, `BWR_SLOT_OBSERVER` and `BWR_SLOT_OBSERVER_OPEN` in a player slot (0 to 7).

Fails with `BWR_INVALID` for a NULL argument, a `size` below the `BwrLobbySlot` of ABI 1.0, a slot above 11, an unknown race and a `kind` that is no `BWR_SLOT_*` value.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `slot_config` is valid for one read; `out_id` for one write.

### `bwr_lobby_move`

```c
BwrStatus bwr_lobby_move(BwrSession* session, uint32_t from, uint32_t to, uint64_t* out_id);
```

Moves the player in slot `from` to slot `to` (slots 0 to 11, as in `BwrLobby`) of the network lobby the game shows, as the lobby's screen does. Id, the messages and the lobby are those of `bwr_lobby_set_slot`.

The host moves any player, itself included: the game's swap command for the two slots, which the game takes only from the host, swaps what they hold, so a player moved onto another trades places with it, and a player moved to an observer slot watches the match. A joined player moves only itself (`from` is its `BwrLobby.local_slot`), from a player slot to an observer slot or back, and the host gives it the slot: an open observer slot, or an open player slot of the team of `to`.

The request ends `BWR_RESULT_OK` once the lobby's table shows the player in `to` (a joined player: in an observer slot, or in a player slot of that team). The command is sent once; a move that does not show within 10 seconds, as onto a closed slot or with no open slot for a joined player, ends `BWR_RESULT_FAILED`. So does a request with no lobby open, in a single player game, for a slot no player sits in, or for a joined player's move of another player or within the player or the observer slots, and a match that begins meanwhile.

Fails with `BWR_INVALID` for a NULL `out_id`, a slot above 11, or `from` equal to `to`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_id` is valid for one write.

### `bwr_lobby_start`

```c
BwrStatus bwr_lobby_start(BwrSession* session, uint64_t* out_id);
```

Starts the game of the lobby the game shows: presses the start of its screen (in a network lobby only the host's, once every player is ready; a joined game starts when the host starts it). The request ends `BWR_RESULT_OK` once the stage is `BWR_STAGE_MATCH` and the match plays the map `bwr_lobby_create` named (any map in a lobby no request opened). Id, the messages and the lobby are those of `bwr_lobby_set_slot`. A request with no lobby open ends `BWR_RESULT_FAILED`, and so does a host's start with no player in a player slot (every player watches from an observer slot), which the game refuses; the start is not pressed then. A start the game answers with a message ends `BWR_RESULT_FAILED` too and leaves the lobby open for the next start.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_id` is valid for one write.

### `bwr_lobby_cancel`

```c
BwrStatus bwr_lobby_cancel(BwrSession* session, uint64_t* out_id);
```

Backs out of the lobby screens the game shows, whether `bwr_lobby_create` opened them or the player did: closes the game's lobby screens (the lobby, the game and connection lists, the Battle.net channel and game search screens, the character list, the single player chooser) until the main menu's. It does not wait for the requests that drive the menus: it ends the one that runs and those that wait `BWR_RESULT_FAILED` with the message `cancelled`, except a `bwr_match_start` whose match is already loading, which goes on while the cancel ends `BWR_RESULT_FAILED`. The request ends `BWR_RESULT_OK` once none of those screens is open, at once when none is, and `BWR_RESULT_FAILED` while a match runs or is loading. Id and the messages are those of `bwr_lobby_create`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_id` is valid for one write.

### `bwr_match_start`

```c
BwrStatus bwr_match_start(BwrSession* session, const BwrMatchConfig* config, uint64_t* out_id);
```

Starts a network match from the menus without the lobby: the game sets up the session, the map, the players and the seed `config` names as its lobby would have, and goes on to the match.

Every game of the match starts it with the same `config` but its own `local_network_id`, and the games play the same match from its first frame: the same map file, players, slots, races, game type, seed, turn rate and latency give the same start. The program decides all of them (a matchmaking server, say); the DLL checks only that the game can play them. No game talks to another before the match: a match of more than one person takes its turns from the relay the `[relay]` section of `bwapi.ini` names (described in docs/BWAPI-INI.md), whose slot of each game is its `local_network_id`, and its first turn waits for every game. A match of one person and computers needs no relay.

The players sit as the lobby of the game type lays its slots out. A team game type (`BWR_GAME_TYPE_TEAM_MELEE`, `BWR_GAME_TYPE_TEAM_FREE_FOR_ALL`, `BWR_GAME_TYPE_TEAM_CAPTURE_THE_FLAG`) opens all eight player slots on any map and deals them to its teams in order: slots 0 to 3 and 4 to 7 for two teams, 0 to 2, 3 to 5 and 6 to 7 for three, two slots each for four. A team with a computer is all computers of that computer's race, as in the lobby. `BWR_GAME_TYPE_TOP_VS_BOTTOM` gives the first `game_subtype` of the map's player slots to the first team and the rest to the second.

The id written to `*out_id` names the request as in `bwr_lobby_create`, and the game must be in its menus with the images loaded. The request backs out of the open menu screens to the main menu as `bwr_lobby_cancel` does, then makes its steps on the game thread one pass at a time, and ends `BWR_RESULT_OK` once the match runs (`BWR_STAGE_MATCH`) with the seed. It ends `BWR_RESULT_FAILED` with the step and the reason when the map file is not found or not loaded, when a player's slot is one the map gives no player (or, with the map's settings, the map's computer slot for a person), when a team of a team game type holds a computer with a person or with a computer of another race, with no person in a player slot, for more than one person when the game has no `BWR_CAP_RELAY` to take the turns from, for a game type and setting the game does not have, when a match runs or the menus stand on a screen they cannot be backed out of, and when the game shows a message, whose text the reason holds. A request that fails, or that another request cancels, leaves the game as it was: what the steps wrote goes back and the session they made is left. Once the menus are left for the match, the game loads it and nothing goes back: a `bwr_lobby_cancel` then ends `BWR_RESULT_FAILED` and this request goes on to its end. When the match is over the game shows its score screen as always; once that is left the menus back out to the main menu, where the next request starts, and the player name the match gave the game is the one it held before.

Returns `BWR_INVALID` for a NULL argument, a `size` or `player_size` below that of ABI 1.0, text that is not UTF-8 or too long, an unknown game type, a latency above 2, a turn rate above 24, and players the game cannot seat: none or more than 12, a kind that is none of `BWR_SLOT_HUMAN`, `BWR_SLOT_COMPUTER` and `BWR_SLOT_OBSERVER`, a player slot above 7 or an observer slot above 3, or one taken by another, an unknown race, a player's network id above 7 or an observer's other than 8 plus its slot, a network id taken by another, a person without a name, or a `local_network_id` that is no person's. The other failures are those of `bwr_lobby_create`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `config` is valid for one read, its strings are NUL-terminated or NULL and `players` holds `player_count` elements of `player_size` bytes; `out_id` is valid for one write.

### `bwr_file_copy`

```c
BwrStatus bwr_file_copy(BwrSession* session, const char* name, const char* path, uint64_t* out_id);
```

Copies the file `name` of the game to the file `path` (both UTF-8; a relative `path` is taken from the game's working directory): the running map's own archive first, then the archives the game opened before it, read through the game's own archive functions on the game thread, then the game's data storage beside its executable, where a name is its full path such as `arr/units.dat`, `SD/font/font8.fnt` or `locales/koKR/Assets/rez/stat_txt.json` (case and slash direction do not matter).

The id written to `*out_id` names the request as in `bwr_lobby_create`; it ends `BWR_RESULT_OK` once `path` is written and `BWR_RESULT_FAILED` when neither holds the file or `path` cannot be written. The game must run the in-game DLL; the request needs no lobby and no menu.

Id and failures are those of `bwr_lobby_create`; it also fails with `BWR_INVALID` for a NULL or empty `name` or `path` and a string that is not UTF-8; either is of any length.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `name` and `path` are NUL-terminated; `out_id` is valid for one write.

### `bwr_game_save`

```c
BwrStatus bwr_game_save(BwrSession* session, const char* name, uint64_t* out_id);
```

Saves the running match under `name` by the game's own save command, which replaces a saved game of that name. `name` is 1 to 27 bytes of UTF-8 (nine Hangul syllables, for one) with no control character and none of `\ / : * ? " < > |`; the game writes the file under exactly that name. The game must run the in-game DLL.

The id written to `*out_id` names the request as in `bwr_lobby_create`; it ends `BWR_RESULT_OK` once the saved game file of that name is written: `Save\<character>\<name>.snx` of a single player match, `Maps\Save\<name>.mlx` of a network game, which only the host saves. It ends `BWR_RESULT_FAILED` at once when no match runs, in a replay and for a joined player of a network game, and when the game does not save; the match goes on.

No menu opens. The save goes as the save dialog sends a name: the dialog's name becomes `name` and its tick the time of the save, which the game table shows as `save_name` and `save_tick` (and a BWAPI client as `onSaveGame`). A paused game is saved all the same, and the game's save command resumes it.

Id and failures are those of `bwr_lobby_create`; it also fails with `BWR_INVALID` for a NULL or malformed `name`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `name` is NUL-terminated; `out_id` is valid for one write.

### `bwr_lobby_read`

```c
BwrStatus bwr_lobby_read(BwrSession* session, BwrLobby* out);
```

Reads the lobby of the game of `session` into `*out`: the state of the lobby requests act on, the kind and race of each slot as its screen shows them, and the local player's slot. A network lobby's slots are read from the game's table at the call, whether a request opened the lobby or the player did; a single player game's are those of the create screen once a request acted on it. With no lobby screen open every slot is `BWR_SLOT_NONE`. It reads the game's memory and the request memory of the in-game DLL; without the DLL the state is `BWR_LOBBY_STATE_NONE`. `out->size` is set before the call (see `bwr_abi_version`); a NULL `out` or a `size` below the `BwrLobby` of ABI 1.0 fails with `BWR_INVALID`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write.

### `bwr_menu_read`

```c
BwrStatus bwr_menu_read(BwrSession* session, BwrMenuControl* out, uint32_t capacity, uint32_t row_size, uint32_t* out_count);
```

Reads the menu screens the game has open (the main menu, the lists, the lobby, the score screen and the popups over them) into `out`, in the game's screen order, each screen's row (`BWR_MENU_FLAG_SCREEN`) followed by the rows of its controls; the rows are `row_size` bytes apart, the program's `sizeof(BwrMenuControl)` (see `bwr_abi_version`). At most `capacity` rows are written, and `*out_count` is the number of rows there are, so a call with `capacity` 0 sizes the buffer; the screens may change between two calls. `out` may be NULL when `capacity` is 0. It reads the game's memory, so it works from any process and for a game that runs no in-game DLL, in the menus and over a running match alike. Fails with `BWR_INVALID` for a NULL `out_count`, a NULL `out` with a `capacity` above 0 or a `row_size` below the `BwrMenuControl` of ABI 1.0, and with `BWR_GONE` when the process exited.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for `capacity` rows of `row_size` bytes; `out_count` is valid for one write.

### `bwr_menu_entry`

```c
BwrStatus bwr_menu_entry(BwrSession* session, const char* screen, int32_t control_id, uint32_t index, char* buffer, uint32_t capacity, uint32_t* out_length);
```

Writes the text of entry `index` of the list box or combo box `control_id` of the open screen `screen` to `buffer` and its length to `*out_length` as every call that writes text does (see Text in the overview); the number of entries is `BwrMenuControl.entries` of the control's row. `screen` is a name from `bwr_menu_read`, compared without regard to case. It reads the game's memory like `bwr_menu_read`. Fails with `BWR_INVALID` for a NULL `screen` or `out_length`, a NULL `buffer` with a `capacity` above 0 and a `screen` that is not UTF-8; with `BWR_FAILED` when the screen is not open (it may have closed since `bwr_menu_read`), has no control `control_id`, the control is no list box or combo box, or it has no entry `index`, the message saying which; and with `BWR_GONE` when the process exited.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `screen` is NUL-terminated; `buffer` is valid for `capacity` writes and `out_length` for one.

### `bwr_menu_press`

```c
BwrStatus bwr_menu_press(BwrSession* session, const char* screen, int32_t control_id, uint64_t* out_id);
```

Presses the control `control_id` of the open screen `screen` (a name from `bwr_menu_read`, compared without regard to case), as the game's own menu code does when the player clicks it, on the game thread. The id written to `*out_id` names the request as in `bwr_lobby_create`; it ends `BWR_RESULT_OK` once the press was sent, and `BWR_RESULT_FAILED` when the screen is not open, has no control `control_id`, the control is disabled or takes no press. What the press does shows in the screens, not in the outcome. Id and failures are those of `bwr_lobby_create`; it also fails with `BWR_INVALID` for a NULL, empty or non-UTF-8 `screen` and a `control_id` that is not -32768 to 32767, as `bwr_menu_hide` does.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `screen` is NUL-terminated; `out_id` is valid for one write.

### `bwr_menu_select`

```c
BwrStatus bwr_menu_select(BwrSession* session, const char* screen, int32_t control_id, uint32_t index, uint64_t* out_id);
```

Picks entry `index` of the list box or combo box `control_id` of the open screen `screen` (a name from `bwr_menu_read`, compared without regard to case), as the game's own menu code does when the player clicks the entry, on the game thread. The id written to `*out_id` names the request as in `bwr_lobby_create`; it ends `BWR_RESULT_OK` once the choice was sent, and `BWR_RESULT_FAILED` when the screen is not open, has no control `control_id`, the control is no list box or combo box, or it has no entry `index`. What the choice does shows in the screens, not in the outcome. Id and failures are those of `bwr_menu_press`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `screen` is NUL-terminated; `out_id` is valid for one write.

### `bwr_menu_hide`

```c
BwrStatus bwr_menu_hide(BwrSession* session, const char* screen, int32_t control_id, uint32_t hidden);
```

Hides the control `control_id` of the menu screen `screen` (a name from `bwr_menu_read`, compared without regard to case) on the screen of the session's game, or with `hidden` 0 shows it again; `control_id` 0 is the screen itself, as for `BWR_TARGET_CONTROL`. From the game's next screen update on, the in-game DLL clears the control's visible flag (`BWR_MENU_FLAG_VISIBLE`), the flag the game itself shows and hides its controls by, on every open screen of that name, also on one that opens later, so the control is as one the game hid itself, for the player's input too. It clears the flag as the game starts to draw its menus, so a screen that opens does not show the control, but for the screen updates between the game setting its screen layers up anew and the DLL's next pass. It keeps the flag clear while the game sets it again, until the session shows the control again, and then gives the flag back where it took it. A control the game hid before a session hid it stays hidden after; one the game hides while a session hides it shows again once no session hides it, as the game's own write cannot be told apart then. A control or screen that is not open is no failure: the call names what to hide whenever it is open. `bwr_menu_read` lists a hidden control without `BWR_MENU_FLAG_VISIBLE`; a shape placed on it (`BWR_TARGET_CONTROL`) still finds its rectangle, and so does `bwr_target_read`. Several sessions can hide one control; it shows again once no session hides it, which closing the session, or the end of its process, also does. The console dialogs of `bwr_ui_hide` (`BWR_PART_MINIMAP` to `BWR_PART_RESOURCES`) are hidden the same way, so the two calls hide a screen together, and it shows once neither does. Fails with `BWR_INVALID` for a NULL, empty or non-UTF-8 `screen`, a `control_id` that is not -32768 to 32767 or a `hidden` above 1, with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process that runs no frame hook, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `screen` is NUL-terminated.

### `bwr_panel_open`

```c
BwrStatus bwr_panel_open(BwrSession* session, const char* panel);
```

Connects `session` to the web panel `panel` of its game, such as `GameCreatePanel`, `MapBrowserPanel` or `GameSearchPanel`. The Battle.net screens keep some of their settings in web panels. It works from any process and for a game that runs no in-game DLL. An earlier connection of the session to the panel is closed first. `panel` is ASCII letters, digits and `_`.

Right after connecting, the game sends the panel's whole current state, read with `bwr_panel_next` (the game list of `GameSearchPanel` comes as its table of messages tells). A change sent through a connection holds only while that connection is open: once it closes, the game's own panel puts its earlier choice back, so a program keeps the connection until the game has left the screen (for the create screen, until the lobby is open).

The game answers only the newest connection to a panel: connecting takes the panel from its own page and from any earlier connection, and the page stays unanswered, showing no further changes and with buttons that do nothing, even after this connection closes, until the game loads the panel again (its screen or popup opens anew). A connection is likewise cut off when the page connects after it; a program that gets no answer to its `GetStrings` message opens the panel again.

Fails with `BWR_INVALID` for a NULL or malformed `panel`, with `BWR_GONE` when the game exited, with `BWR_FAILED` when the game shows no such panel or it cannot be reached, the message saying which, and with `BWR_UNSUPPORTED` on a system other than Windows.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `panel` is NUL-terminated.

### `bwr_panel_send`

```c
BwrStatus bwr_panel_send(BwrSession* session, const char* panel, const char* endpoint, const char* data_json);
```

Sends the message `endpoint` with `data_json` (a JSON value; NULL sends `{}`) to the game over the session's connection to `panel`, as the panel's own page does, for example `OnGameNameChanged` with `{"name":"bwrapi"}` to `GameCreatePanel`. What the message does shows in the game's answers and screens.

Fails with `BWR_INVALID` for a NULL, malformed or non-UTF-8 argument and a `data_json` that is not JSON. It fails with `BWR_FAILED` when the session has no connection to the panel (it never opened one, or the connection closed, which leaves the session none) and when the connection closes during the call.

Safety: `session` is from `bwr_open` or `bwr_open_self`; the strings are NUL-terminated or NULL where allowed.

### `bwr_panel_next`

```c
BwrStatus bwr_panel_next(BwrSession* session, const char* panel, char* buffer, uint32_t capacity, uint32_t* out_length, uint32_t timeout_ms);
```

Takes the next message the game sent over the session's connection to `panel`, the JSON `{"endpoint":...,"data":...}`, waiting up to `timeout_ms` for one (0 does not wait), and writes it to `buffer` and its length to `*out_length` (see Text in the overview). A message is taken whole or not at all: one that does not fit (`*out_length` is `capacity` or more) writes nothing and stays the next message, so a call with a bigger buffer gets it. `BWR_TIMEOUT`, with `*out_length` 0, when no message came. The call blocks the calling thread for its wait. Failures are those of `bwr_panel_send`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `panel` is NUL-terminated; `buffer` is valid for `capacity` writes; `out_length` for one write.

### `bwr_panel_close`

```c
BwrStatus bwr_panel_close(BwrSession* session, const char* panel);
```

Closes the session's connection to `panel`; closing the session closes all of its connections. A panel the session has no connection to is no failure. Fails with `BWR_INVALID` for a NULL or malformed `panel`.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `panel` is NUL-terminated.

#### Panel messages

Every message is `{"endpoint":...,"data":...}`; `bwr_panel_send` takes the two parts, `bwr_panel_next` returns them. Each panel answers `GetStrings` with `GetStrings.response` (`{"strings":...}`); the lists below leave it out. A row marked Sent is a message the game's page sends to the game, which a program sends with `bwr_panel_send` the same way; a row marked Received is a message the game sends to the page, which `bwr_panel_next` returns. The second column is the message's data.

| `GameCreatePanel` | Data |
| --- | --- |
| Sent: `OnGameNameChanged` | `{"name":text}` |
| Sent: `OnPasswordChanged` | `{"password":text}` |
| Sent: `OnGameVisibilityChanged` | `{"visibility":text}`, the lowercase name of the choice |
| Sent: `OnGameSpeedChanged`, `OnTurnRateChanged` | `{"speed":n}`, `{"turnRate":id}` |
| Sent: `OnFileSelectionChanged` | `{"id":map entry id}` |
| Sent: `OnSetGameLimits`, `OnSetObserversAreReferees`, `OnDisableHotkeysChanged` | `{"useOriginalLimits":bool}`, `{"observersAreReferees":bool}`, `{"hotkeysDisabled":bool}` |
| Sent: `ShowFileBrowser`, `StartGame` | none |
| Received: `OnGameNameChanged`, `OnPasswordChanged`, `OnGameSpeedChanged` | `{"gameName":text}`, `{"password":text}`, `{"speed":n}` |
| Received: `OnPrivacyChanged` | `{"public":bool}` |
| Received: `PopulateGameTypes`, `PopulateSubTypes`, `PopulateTurnRates` | `{"gameTypes":[...]}`, `{"subTypes":[...],"selectedId":id}`, `{"turnRates":[...]}` |
| Received: `OnGameTypeChanged` | `{"id":game type id}` |
| Received: `OnFileBrowserSelectionChanged` | `{"entry":{"id":...,"fileBrowserEntryTitle":...,"isEUDMap":bool,"isSavedGame":bool}}` |
| Received: `OnRecentFilesContentAdded`, `OnFileBrowserContentChanging`, `OnMapSelected` | `{"entry":...}`, the recent list restarts, `{"entryID":...}` |
| Received: `OnOriginalGameLimitsChanged`, `OnCustomHotkeysChanged` | `{"originalGameLimits":...}`, `{"customHotkeysDisabled":...}` |

| `MapBrowserPanel` | Data |
| --- | --- |
| Sent: `OnFileSelectionChanged`, `OnFileActivated` | `{"id":entry id}` |
| Received: `OnFileBrowserContentChanging` | `{"locationTitle":text}`, the item list restarts |
| Received: `OnFileBrowserContentAdded` | `{"entry":{...}}`, one item |
| Received: `OnFileBrowserContentChanged` | `{"selectedId":id}`, the list is complete |

| `GameSearchPanel` | Data |
| --- | --- |
| Sent: `RefreshGameList`, `ClearSelectedGame`, `CreateGame`, `JoinGameLobby` | none |
| Sent: `OnSelectedGameChanged` | `{"selectedId":gameID}` |
| Received: `GameListInsert`, `GameListDelete` | `{"GameInfo":{"gameID":...,"gameName":...,"mapName":...,"maxPlayers":...,"numPlayers":...,"gameType":...,"creatorName":...,"private":bool,"createdTime":...,"visibility":n}}` |
| Received: `GameListUpdate` | `{"PrevGameInfo":{...},"CurrGameInfo":{...}}` |
| The list | The game sends the games while the screen opens and their changes about every 5 seconds after. A connection made later gets the changes and only the games still to come, so it sends `RefreshGameList` once for the whole list. A Battle.net join request of `bwr_lobby_create` holds the connection to this panel while it runs, so a program reads the list before it sends that request. |
| `GameInfo` keys `private`, `createdTime`, `visibility` | `private` is the bool that tells a private game; `visibility` is an integer sort key the server sets, and the panel lists games by `visibility` descending, then `createdTime` descending (it is no filter and decides no icon or whether the game can be joined). It is not the `"public"`/`"private"` text of `OnGameVisibilityChanged` in `GameCreatePanel`. |

| `PasswordPanel` | Data |
| --- | --- |
| Sent: `ConfirmPassword` | `{"password":text}` |
| Sent: `Exit` | none, closes the popup as its Cancel button |

| `GameLobbyPanel` | Data |
| --- | --- |
| Sent: `HostRequest` | `{"id":slot id,"request":text}`, the lowercase name of the slot menu choice, `ban` for Ban Player |
| Sent: `RequestRaceChange`, `RequestColorChange` | `{"id":slot id,"race":name}`, `{"id":slot id,"color":name}` |
| Sent: `SwapPlayers` | `{"fromSlot":id,"toSlot":id}` |
| Sent: `RequestPlayer` | `{"team":n}` |
| Sent: `RequestObserver`, `MakePublic` | none |
| Received: `SlotSetup` | the team layout |
| Received: `SetPlayerData`, `SetObserverData` | one slot, with its `id` and `state` (`open`, `human`, `computer` or closed) |
| Received: `SetLocalPlayer` | the local player's slot |
| Received: `SetMapStatus` | `{"mapstatus":[{"id":slot id,"percent":n},...]}`, the map download of each human slot |
| Received: `UpdateSelection` | `{"GameInfo":{...,"gameTypeId":...,"observersAreReferees":...}}` |

| `ChatPanel` | Data |
| --- | --- |
| Sent: `SubscribeToChatEndpoints` | none, sent on connecting |
| Sent: `SendChatMessage` | `{"message":text,"target":"Lan" or "CurrentBattlenetChannel"}` |
| Sent: `AcceptSquadInvite`, `DeclineSquadInvite` | `{"inviterName":text}` |
| Sent: `OnRaceSelectionConfirmed`, `OnRaceSelectionCanceled` | `{"selectedRaceId":id}`, none |
| Received: `OnMessage` | one chat line: `type` (such as `message`, `emote`, `whisperInbound`, `whisperOutbound`), `channel`, `channelName`, `sender`, `message` |
| Received: `ShowSquadInvite`, `HideSquadInvite` | `{"inviterName":text}`, none |
| Received: `ShowRaceSelect` | `{"currentRaceId":id}` |
| Received: `OnCopyUserNameToChat`, `OnWhisperUserNameToChat` | `{"userObject":{"name":...}}` |

### `bwr_panel_html_set`

```c
BwrStatus bwr_panel_html_set(BwrSession* session, const char* panel, const char* html);
```

Sets the session's HTML for the page of the game's web panel `panel`: each time the game serves that page while the session is open, `html` goes in just before the page's `</head>`, as it is. `panel` names the panel as `bwr_panel_open` does and as the page names itself (`<route path="panel/<panel>">`), such as `OptionsPanel` (the settings screen of the main menu and of the in-match menu), `GameCreatePanel` or `MapBrowserPanel`; it is ASCII letters, digits and `_`. A page the game's browser already shows keeps what it had; the panel takes the HTML the next time the game loads it (the screen or popup opens anew). Another call for the same panel replaces the session's HTML, and NULL or an empty `html` takes it off; closing the session, or the end of its process, takes off all of it. The HTML of several sessions for one panel goes in the order each first set it. A page the game serves as other than a complete `200` response of at most 64 KiB with a `</head>` goes out as the game wrote it.

The HTML runs in the panel's page, which the game serves from `http://127.0.0.1:<port>` and lays out itself, so a script in it finds its place in the page's own structure. It works for `bwr_open` and `bwr_open_self` sessions when the game runs the in-game DLL (`BWR_CAP_PANEL_HTML`). Fails with `BWR_INVALID` for a NULL or malformed `panel`, with `BWR_UNSUPPORTED` while `BWR_CAP_PANEL_HTML` is 0 or for a `bwr_open_self` session in a process that is no game running the frame hook, and as `bwr_draw` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `panel` is NUL-terminated, and `html` NUL-terminated or NULL.

### `bwr_events_subscribe`

```c
BwrStatus bwr_events_subscribe(BwrSession* session, uint64_t kinds);
```

Follows the game events of the kinds whose bit `1 << BWR_EVENT_*` is set in `kinds`; 0 stops. The events come in the order the game frames show them, from the next frame the game steps, and `bwr_events_poll` takes them; `GAME_SOUND` alone comes when the game plays the sound, in the middle of a frame or in the menus, so it stands before the other events of the frame boundary that follows it. A change of kinds keeps the events already queued.

The in-game DLL tells them at each frame boundary that steps a frame, before the frame callbacks: a frame callback of a `bwr_open_self` session polls the events of its own frame. It reads what they need with the read the boundary shares with the frames it publishes: the units for the unit, training and research kinds, their sprites and `Game` for `UNIT_SHOW` and `UNIT_HIDE`, `Players` for the player kinds and the pings, `Techs` and `Upgrades` for the research and upgrade kinds; while no session follows a kind it reads nothing for it.

Works on a `bwr_open_self` session in a game running the frame hook and on a `bwr_open` session of a game running the in-game DLL (`BWR_CAP_EVENTS`). Fails with `BWR_INVALID` for a bit no kind sets, with `BWR_UNSUPPORTED` for `GAME_SOUND` without `BWR_CAP_GAME_SOUNDS`, with `BWR_NO_DLL` when the game runs no in-game DLL, with `BWR_FAILED` when there is no memory for the session's event line, and with `BWR_FAILED` or `BWR_GONE` when the game no longer takes the session's signals.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_events_poll`

```c
BwrStatus bwr_events_poll(BwrSession* session, BwrEvent* events, uint32_t event_size, uint32_t capacity, uint32_t* out_count, uint64_t* out_lost);
```

Takes the events queued for `session` since its last poll, oldest first: writes up to `capacity` of them to `events`, each `event_size` bytes (the caller's `sizeof(BwrEvent)`, see `bwr_abi_version`), their count to `*out_count` and to `*out_lost` the count of events lost before them. The queue holds the last 1024 events; the older ones are lost when the session does not poll in time. A session that lost events (`*out_lost` above 0) reads the tables of a frame again for what they told, as at its subscription. A session that follows no kind reads none.

Fails with `BWR_INVALID` when `events` is NULL or `event_size` is below the `BwrEvent` of ABI 1.0 with a `capacity` above 0, or an out pointer is NULL, and as `bwr_events_subscribe` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `events` is NULL or valid for `capacity * event_size` bytes of writes; `out_count` and `out_lost` for one write each.

### `bwr_sound_set`

```c
BwrStatus bwr_sound_set(BwrSession* session, uint32_t sound, const uint8_t* data, uint32_t bytes);
```

Sets the session's sound `sound` (above 0) to the WAV file of `bytes` bytes at `data`, which the call copies; NULL with 0 bytes drops it, and voices that play it play on. A WAV file holds integer PCM of 8, 16, 24 or 32 bits or 32-bit float samples, one or more channels at any rate; the first two channels play left and right, one channel plays on both. The in-game DLL keeps the file's own samples, so a sound takes no more memory than its file, and a voice reads them at the file's rate. A session of another process hands the file over in shared memory once; plays name it by its number.

Fails with `BWR_INVALID` for a `sound` of 0, a NULL `data` with `bytes` above 0 or a file that is no such WAV file (the message says why), with `BWR_FAILED` when there is no memory for its copy, and as `bwr_events_subscribe` does when the game cannot be reached (`BWR_CAP_SOUND`). A session holds any number of sounds.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `data` is NULL or valid for `bytes` bytes of reads.

### `bwr_sound_play`

```c
BwrStatus bwr_sound_play(BwrSession* session, uint32_t sound, float volume, float pan, uint32_t flags, uint32_t* out_voice);
```

Plays the session's sound `sound` as a new voice, at `volume` (1 the file's own level) panned by `pan` from -1 (left) to 1 (right), with the `BWR_SOUND_FLAG_*` `flags`, and writes the voice's number (1 to `UINT32_MAX - 1`) to `*out_voice` unless it is NULL. The voices of every session mix into one output of the in-game DLL beside the game's own sounds, at the game's effect volume: silent while the game's sound or its effects are off in its settings, and while the game's window is in the background unless the game plays sound there. 64 voices play at once; a new one stops the oldest. Voices overlap; each plays to its end, or until `bwr_sound_stop`.

The call returns at once; a `bwr_open` session queues the play to the in-game DLL, and its voices are numbered by the session. The DLL's sound thread opens the system's output device itself and asks again every two seconds while the system gives none; until then the voices that end on their own are dropped. Fails with `BWR_INVALID` for a sound the session did not set, a `volume` below 0 or not finite, a `pan` outside -1 to 1 or a flag no `BWR_SOUND_FLAG_*` sets, with `BWR_FAILED` when the DLL could not start its sound thread, and as `bwr_events_subscribe` does when the game cannot be reached.

Safety: `session` is from `bwr_open` or `bwr_open_self`; `out_voice` is NULL or valid for one write.

### `bwr_sound_stop`

```c
BwrStatus bwr_sound_stop(BwrSession* session, uint32_t voice);
```

Stops the session's voice `voice` (a number `bwr_sound_play` gave, from 1 on), or every voice of the session for `UINT32_MAX`. A voice that ended already is no error. Closing the session stops its voices. Fails with `BWR_INVALID` for a `voice` of 0, which names no voice.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

### `bwr_sound_rule`

```c
BwrStatus bwr_sound_rule(BwrSession* session, uint32_t game_sound, uint32_t action, float value, uint32_t sound);
```

Sets the session's rule on the game's own sound effect `game_sound` (a row of `BWR_SOURCE_SOUND_EFFECTS`, such as an alert or a unit voice): `BWR_SOUND_RULE_*` `action`, with `value` the volume factor of `VOLUME` and `REPLACE` and `sound` the session's sound of `REPLACE`. The game's every call to play the sound follows the rule, the sounds of `BWR_COMMAND_PLAY_SOUND` too; the rule set last on a sound, of any session, wins, and closing the session takes its rules out. `GAME_SOUND` events tell which sounds the game plays.

Needs a game whose play function the in-game DLL detoured at its install, where the game's code takes its patches (`BWR_CAP_GAME_SOUNDS`). Fails with `BWR_UNSUPPORTED` without it, with `BWR_INVALID` for an action no `BWR_SOUND_RULE_*` names, a `value` below 0 or not finite, or a `REPLACE` sound the session did not set, and as `bwr_events_subscribe` does when the game cannot be reached. A session sets a rule on any number of game sounds.

Safety: `session` is from `bwr_open` or `bwr_open_self`.

## Status codes

What a call returns; every status other than `BWR_OK` comes with a message of that call in `bwr_last_error`. Each status names what the caller does next: wait for a match (`NOT_IN_GAME`), call again (`TIMEOUT`, `BUSY`), stop (`GONE`), fix the call (`INVALID`), close the other game or start beside it (`OTHER_GAME`), take another way (`UNSUPPORTED`, `UNSUPPORTED_BUILD`, `INSTALL_FAILED`), wait for or load the in-game DLL (`NO_DLL`), or read the message (`FAILED`).

| Name | Value | Meaning |
|---|---|---|
| `BWR_OK` | 0 | Success. |
| `BWR_NOT_IN_GAME` | 1 | No match is running. |
| `BWR_TIMEOUT` | 2 | Nothing came in the time given; call again, the match did not change. `bwr_step` saw no newer game frame before its timeout. `bwr_acquire` could not read a running match just now, or waited and the game published nothing since the subscription, or the frame it is publishing did not finish. `bwr_result_wait` and `bwr_panel_next` saw nothing end or arrive in their time. A subscribed source the published frame does not carry is no timeout: the call returns `BWR_OK` with that table NULL. |
| `BWR_GONE` | 3 | The game process exited, or no process has the id `bwr_open` or `bwr_inject` was given. Calling again does not help, and no call on this session reaches the game again. Only a call that reaches the game returns it: `bwr_subscribe`, `bwr_close` and `bwr_release` touch no game memory and still succeed, and `bwr_acquire_last` still hands out the last frame of a match that ended before the exit, which the session kept. |
| `BWR_INVALID` | 4 | A bad argument, wrong from the call alone: a NULL pointer, a `size` below the struct of ABI 1.0, a value outside its range, a value no constant of the field names, a bit no constant sets, a `reserved` field other than 0, an id that was never issued, a wait on the game thread, or a call that runs on the game thread only made on another. |
| `BWR_UNSUPPORTED_BUILD` | 5 | The game build has no layout in this `bwrapi.dll`. |
| `BWR_NO_DLL` | 6 | The game runs no in-game DLL yet, so nothing executes commands or requests; or its in-game DLL is of another build than this program (the shared memory has another shape), which the message says. A program waits for `BWR_CAP_COMMANDS` in `bwr_capabilities`, or loads the DLL with `bwr_inject`. |
| `BWR_BUSY` | 7 | Another thread is inside a call on the same session. Call again later. |
| `BWR_UNSUPPORTED` | 8 | This session, game or system cannot do it, and calling again does not change that: a call that needs a `bwr_open_self` session in a process that runs the frame hook, a field value that only some modes take, a known value that this call never sets, an option the game offers no way to set, a 64-bit game opened from a 32-bit process, or a system other than Windows. |
| `BWR_INSTALL_FAILED` | 9 | The in-game DLL is in the game and could not install its frame hook; the message says why. Nothing in that game takes commands or requests. The calls that need no hook keep their results: `bwr_stage` and `bwr_key` return `BWR_OK`, and a game that publishes no frames gives `bwr_step` a timeout and `bwr_acquire` no frame. |
| `BWR_FAILED` | 10 | The call was tried and failed for a reason outside the caller, which the message names: an error of the system, game memory that cannot be read, a window or web panel the game does not show (yet) or a connection to one the session does not have, a menu screen that closed or has no such control, or an internal error of `bwrapi.dll`. Calling again may work once that changes. |
| `BWR_OTHER_GAME` | 11 | `bwr_start` found another StarCraft running, and a game started beside it ends at once because the games hold one single-instance event: close that game, or start with `BWR_START_FLAG_OTHER_INSTANCES`. No game was started. |

## Frames

### `BwrFrame`

Frame header followed by one table pointer per source, in source bit order; a pointer is NULL when the frame does not carry that source. A table is `{ size_t rows; const T* column...; }`: one array of `rows` cells per column, in the column order of its source. A minor version adds sources at the end of `tables` and columns at the end of a table, so `size` grows; a program reads the pointers and columns it knows.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The bytes of this header `bwrapi.dll` wrote, up to the end of its last table pointer and without the padding a `sizeof(BwrFrame)` may hold after it: pointer `n` is there when `offsetof(BwrFrame, tables) + (n + 1) * sizeof(void*)` is at most `size`. |
| `flags` | `uint32_t` | `BWR_FRAME_FLAG_*` bits. |
| `sequence` | `uint64_t` | Increases by one with every frame this session acquires. |
| `sources` | `uint64_t` | `BWR_SOURCE_*` bits of the tables this frame carries: the subscribed sources that could be read. |
| `match_id` | `uint32_t` | Increases when a new match starts. A game running the in-game DLL counts its matches once for every session; a session on a game without it counts the matches it saw itself, so two such sessions may differ. |
| `game_frame` | `uint32_t` | Game frame number. |
| `map_width` | `uint16_t` | Map width in build tiles. A frame carries it at least when it was read with `BWR_SOURCE_VISION`, `BWR_SOURCE_TERRAIN`, `BWR_SOURCE_WALKABILITY` or `BWR_SOURCE_REGIONS`; a session that reads a published frame, or a `bwr_open_self` session on the game thread, may see it regardless of its own sources. 0 when the frame does not carry it. |
| `map_height` | `uint16_t` | Map height in build tiles; carried and 0 as `map_width`. |
| `local_player` | `uint8_t` | Local player id; 255 in a replay, for a player in an observer slot (`BWR_FRAME_FLAG_OBSERVER`) and when the game names none. |
| `reserved` | `uint8_t[3]` | Always 0. |
| `players` .. `net` | `const Bwr*Table*` | One table pointer per source, in source bit order; NULL when the frame does not carry the source. |

### Frame flags

| Name | Value | Meaning |
|---|---|---|
| `BWR_FRAME_FLAG_TORN` | 1 | The game frame advanced while the frame was read, twice in a row; rows may mix two game frames. Only a read from another process without the in-game DLL can be torn. |
| `BWR_FRAME_FLAG_REPLAY` | 2 | The frame is from a replay. |
| `BWR_FRAME_FLAG_OBSERVER` | 4 | The local player watches the match from an observer slot of the lobby: the frame has no local player, and the BWAPI server shows such a game everything, as it shows a replay. |

### Value encodings

How frame table cells encode their values.

| Name | Value | Meaning |
|---|---|---|
| `BWR_ID_SLOT_MASK` | 65535 | The bits of a `units` id that hold its pool slot plus one, as a `bullets` id, a finder entry and the other pool ids hold theirs whole: slot = (id & `BWR_ID_SLOT_MASK`) - 1, and a value 0 there names no slot. |
| `BWR_VICTORY_WON` | 3 | A Players `victory` value: the player won. |
| `BWR_VICTORY_DEFEATS` | 86 | A Players `victory` value `v` below 32 is a defeat when bit `v` of this mask is set: 1, 2, 4 and 6, as BWAPI's `isDefeated` takes them. |

### Text

A text cell of a frame table: the text is `length` bytes of UTF-8 at `offset` in its table's `text`, followed by a NUL, so `text + offset` is a NUL-terminated string. An empty text, and the text of a cell that could not be read, is offset 0 and length 0.

A table with a text column has `const char* text` after `rows`: The text the table's text cells point into; never NULL. Valid while the frame lease is held. .NET: a text column is a `BwrTextColumn`, whose indexer gives a row's text. Python: `bwrapi.native.text(table, cell)`.

## In-game modules

`bwr_open_self`, `bwr_frame_callback_set`, `bwr_loop_callback_set`, `bwr_input_callback_set`, `bwr_render_callback_set` work only in a DLL running inside the game (`BWR_CAP_CALLBACKS`), and `bwr_text_size` measures the game's own font (font 0) only there. The drawing and input calls (`bwr_draw`, `bwr_image_*`, `bwr_font_set`, `bwr_text_size`, `bwr_filter_set`, `bwr_ui_hide`, `bwr_tint_set`, `bwr_cursor_*`, `bwr_target_read`, `bwr_target_unwatch`, `bwr_input_capture`, `bwr_input_poll`, `bwr_render_wait`) and chat capture (`bwr_chat_capture`, `bwr_chat_next`, `BWR_CAP_CHAT`) work in a `bwr_open` session of another process too, which hands them to the in-game DLL (`BWR_CAP_SCREEN`; `BWR_CAP_SCREEN_PARTS` for the parts past the HUD, the tints, the cursor and the targets). Load one with `bwrapi-inject <pid> <module>.dll <export>` or `bwr_inject`; the `bwrapi.dll` beside it is injected first when the game does not run one yet (a game started with `bwr_start` has it already).

`bwrapi-inject.exe` ships beside `bwrapi.dll` in the `x64` and `x86` folders of `bwrapi-windows.zip`; use the one of the game's bit width, with the module beside it.

`<export>` is a `WH_CALLWNDPROC` hook procedure, called on the game thread. It pins its own DLL so the module stays loaded, opens a session with `bwr_open_self`, subscribes, sets the frame callback once, and passes the message on with `CallNextHookEx`. A complete module: `in_game_module.c`, in C, which draws text and a box and sends a chat line, with its build and injection lines (`examples/c/` in the repository, `examples/` in `bwrapi-windows.zip`).

`bwrapi.dll` also exports `bwr_callwndproc`, `bwr_early_hook`, `bwr_boot`: the entry points the window hook, `bwr_start` and the start-up code of a game call. They are not in the header, and a program does not call them.

## Sources

`bwr_subscribe` takes the `BWR_SOURCE_*` bits; source bit `i` is table `i` of `BwrFrame`. The numbers in columns such as `unit_type`, `order` and `tech_type` are named in [Type numbers](#type-numbers).

| Bit | Source | Table | Rows |
|---|---|---|---|
| 0 | [`BWR_SOURCE_PLAYERS`](#bwr_source_players) | `BwrPlayers` at `frame->players` | One row per active player, player ids 0..7; empty and closed slots are left out, a player or computer that left keeps its row, and the neutral player (11) has no row. |
| 1 | [`BWR_SOURCE_UNITS`](#bwr_source_units) | `BwrUnits` at `frame->units` | One row per unit of the game's active, hidden and revealer lists that has a sprite and an order other than Die, except a hidden Scarab, and per sub unit (a turret, in no list) such a unit's link names, in pool slot order. It holds every player's units, those the local player does not see (under the fog of war, cloaked or burrowed) among them: it is the game's own state, not the player's view of it. Unit id columns other than `id` are 0 for no unit and unknown when the game's link names a slot neither the unit lists nor a row's sub unit link reached; a column that names only live units is 0 for any other. `*_timer` columns are the game's raw timer values, as BWAPI reports them. |
| 2 | [`BWR_SOURCE_UPGRADES`](#bwr_source_upgrades) | `BwrUpgrades` at `frame->upgrades` | Upgrade state per active player and upgrade type, with the game's level bytes as they are; upgrades at level 0 with maximum 0 and no research in progress are left out. |
| 3 | [`BWR_SOURCE_TECHS`](#bwr_source_techs) | `BwrTechs` at `frame->techs` | Tech state per active player and tech type; a tech whose researched or available byte is not 0 or 1 is left out. |
| 4 | [`BWR_SOURCE_UNIT_COUNTS`](#bwr_source_unit_counts) | `BwrUnitCounts` at `frame->unit_counts` | Unit counts per player and type; rows with every count zero are left out. |
| 5 | [`BWR_SOURCE_BULLETS`](#bwr_source_bullets) | `BwrBullets` at `frame->bullets` | One row per active bullet: projectiles and weapon effects. |
| 6 | [`BWR_SOURCE_VISION`](#bwr_source_vision) | `BwrVision` at `frame->vision` | One row per build tile, row-major (`y * map_width + x`). |
| 7 | [`BWR_SOURCE_VIEWPORT`](#bwr_source_viewport) | `BwrViewport` at `frame->viewport` | One row: the local screen and the cursor. |
| 8 | [`BWR_SOURCE_SELECTION`](#bwr_source_selection) | `BwrSelection` at `frame->selection` | The screen selection, in selection order: the local player's, and in a replay or for a player watching from an observer slot the viewer's. |
| 9 | [`BWR_SOURCE_ORDERS`](#bwr_source_orders) | `BwrOrders` at `frame->orders` | Queued orders after each unit's current order, in queue order. |
| 10 | [`BWR_SOURCE_RENDER`](#bwr_source_render) | `BwrRender` at `frame->render` | Each live unit's sprite: where it is drawn, in map pixels (it differs from the unit position while the sprite is offset, for example lifting), and who sees it. |
| 11 | [`BWR_SOURCE_GAME`](#bwr_source_game) | `BwrGame` at `frame->game` | One row: the running game. |
| 12 | [`BWR_SOURCE_FORCES`](#bwr_source_forces) | `BwrForces` at `frame->forces` | The map's forces (teams). |
| 13 | [`BWR_SOURCE_START_LOCATIONS`](#bwr_source_start_locations) | `BwrStartLocations` at `frame->start_locations` | Start locations of the map in slot order; unused ones are left out. |
| 14 | [`BWR_SOURCE_UNIT_AVAILABILITY`](#bwr_source_unit_availability) | `BwrUnitAvailability` at `frame->unit_availability` | Whether each active player may build each unit type. |
| 15 | [`BWR_SOURCE_PLAYER_SELECTIONS`](#bwr_source_player_selections) | `BwrPlayerSelections` at `frame->player_selections` | Every player's current selection, one row per selected unit, in selection order. |
| 16 | [`BWR_SOURCE_REPLAY_HEADER`](#bwr_source_replay_header) | `BwrReplayHeader` at `frame->replay_header` | The header of the replay the game records or plays: one row. The game fills it when a match starts; the frame count of a recording stays 0 until the match ends. |
| 17 | [`BWR_SOURCE_SPRITES`](#bwr_source_sprites) | `BwrSprites` at `frame->sprites` | Every sprite the game draws: one row per active sprite, in the order of the map rows they stand on. |
| 18 | [`BWR_SOURCE_IMAGES`](#bwr_source_images) | `BwrImages` at `frame->images` | Every image of the active sprites, sprite by sprite, in the order the sprite draws them. |
| 19 | [`BWR_SOURCE_UNIT_FINDER`](#bwr_source_unit_finder) | `BwrUnitFinder` at `frame->unit_finder` | The game's unit finder as it keeps it: two lists of unit edges in ascending order of the edge, read as the game holds them, one row per position. A unit inside a transport or still being trained is in neither list, and a unit stands in each twice, by its two edges. |
| 20 | [`BWR_SOURCE_GROUPS`](#bwr_source_groups) | `BwrGroups` at `frame->groups` | Every player's groups as the game keeps them, one row per unit, in the order of each group. Group N of 0..9 is number key N; the game keeps groups 10..17 itself, of earlier selections. A group changes the frame after the command that changed it, when the game runs its packet. A place that does not name a live unit (the unit died, or its slot holds a new unit) is left out, as the game leaves it out of a recall. |
| 21 | [`BWR_SOURCE_SWITCHES`](#bwr_source_switches) | `BwrSwitches` at `frame->switches` | The map's 256 switches, one row each, as the triggers set and clear them. |
| 22 | [`BWR_SOURCE_LOCATIONS`](#bwr_source_locations) | `BwrLocations` at `frame->locations` | The map's 255 locations, one row each. A trigger's Move Location action changes a location during the match. `TriggerConditions.location` and `TriggerActions.source_location` hold the location number plus one. |
| 23 | [`BWR_SOURCE_PATHS`](#bwr_source_paths) | `BwrPaths` at `frame->paths` | The path the game found for each unit that has one: one row per live unit with a path. A unit ordered to a place it cannot reach gets an end point that is a reachable place the game chose, not the place ordered. |
| 24 | [`BWR_SOURCE_PATH_POINTS`](#bwr_source_path_points) | `BwrPathPoints` at `frame->path_points` | The waypoints of every row of `Paths`, in the order of `Paths` and of each path. |
| 25 | [`BWR_SOURCE_FOG_SPRITES`](#bwr_source_fog_sprites) | `BwrFogSprites` at `frame->fog_sprites` | The buildings and resources the player saw that left sight, which the game draws under the fog of this player's screen, one row each in the game's list order. The game adds a row some frames after the unit leaves sight and removes it when the place is seen again. |
| 26 | [`BWR_SOURCE_TERRAIN`](#bwr_source_terrain) | `BwrTerrain` at `frame->terrain` | Map tiles that do not change during a match, one row per build tile, row-major (`y * map_width + x`). Read once per match and shared by every frame. |
| 27 | [`BWR_SOURCE_WALKABILITY`](#bwr_source_walkability) | `BwrWalkability` at `frame->walkability` | One row per walk tile (8 pixels), row-major over `map_width*4` columns and `map_height*4` rows. Read once per match. |
| 28 | [`BWR_SOURCE_REGIONS`](#bwr_source_regions) | `BwrRegions` at `frame->regions` | Pathing regions; read once per match. |
| 29 | [`BWR_SOURCE_REGION_NEIGHBORS`](#bwr_source_region_neighbors) | `BwrRegionNeighbors` at `frame->region_neighbors` | Neighbor lists of all regions, one neighbor per row; `Regions.neighbor_start` and `neighbor_count` select a region's rows. Read once per match. |
| 30 | [`BWR_SOURCE_SOUND_EFFECTS`](#bwr_source_sound_effects) | `BwrSoundEffects` at `frame->sound_effects` | The game's sound effect table, read once per match: one row per sound effect, in the order of the ids `BWR_COMMAND_PLAY_SOUND` takes. |
| 31 | [`BWR_SOURCE_DAT_UNITS`](#bwr_source_dat_units) | `BwrDatUnits` at `frame->dat_units` | The units.dat rules, read once per match: one row per unit type (BWAPI UnitTypes numbering). A column the game keeps for fewer unit types than 228 is unknown beyond them. Hit points are in 1/256 units, sound and string ids index the game's tables, weapon, unit, order and flingy columns hold the ids of their `Dat` rows; each column says which id means none. A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table. |
| 32 | [`BWR_SOURCE_DAT_WEAPONS`](#bwr_source_dat_weapons) | `BwrDatWeapons` at `frame->dat_weapons` | The weapons.dat rules, read once per match: one row per weapon type (BWAPI WeaponTypes numbering). |
| 33 | [`BWR_SOURCE_DAT_UPGRADES`](#bwr_source_dat_upgrades) | `BwrDatUpgrades` at `frame->dat_upgrades` | The upgrades.dat rules, read once per match: one row per upgrade type (BWAPI UpgradeTypes numbering). A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table. |
| 34 | [`BWR_SOURCE_DAT_TECH`](#bwr_source_dat_tech) | `BwrDatTech` at `frame->dat_tech` | The techdata.dat rules, read once per match: one row per tech type (BWAPI TechTypes numbering). A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table. |
| 35 | [`BWR_SOURCE_DAT_FLINGY`](#bwr_source_dat_flingy) | `BwrDatFlingy` at `frame->dat_flingy` | The flingy.dat rules, read once per match: one row per flingy, the object that moves units and projectiles. |
| 36 | [`BWR_SOURCE_DAT_SPRITES`](#bwr_source_dat_sprites) | `BwrDatSprites` at `frame->dat_sprites` | The sprites.dat rules, read once per match: one row per sprite type. The health bar and select circle columns cover sprite types 130 and above only. A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table. |
| 37 | [`BWR_SOURCE_DAT_IMAGES`](#bwr_source_dat_images) | `BwrDatImages` at `frame->dat_images` | The images.dat rules, read once per match: one row per image type. |
| 38 | [`BWR_SOURCE_DAT_ORDERS`](#bwr_source_dat_orders) | `BwrDatOrders` at `frame->dat_orders` | The orders.dat rules, read once per match: one row per order (BWAPI Orders numbering). A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table. |
| 39 | [`BWR_SOURCE_TRIGGERS`](#bwr_source_triggers) | `BwrTriggers` at `frame->triggers` | The map's triggers, read once per match: one row per trigger of each player's trigger list, in list order. An extension; BWAPI has no trigger access. The rows are what the map defines, not what has run. Frames do not carry the trigger tables while the game's lists do not hold the map's triggers (the case in which `Players.participating` is unknown) or when a list fails its checks; a map without triggers gives empty tables. `TriggerConditions` and `TriggerActions` hold the conditions and actions of each trigger. |
| 40 | [`BWR_SOURCE_TRIGGER_CONDITIONS`](#bwr_source_trigger_conditions) | `BwrTriggerConditions` at `frame->trigger_conditions` | The conditions of the map's triggers, read once per match, in the order of `Triggers`. An extension; BWAPI has no trigger access. Carried as `Triggers` is. |
| 41 | [`BWR_SOURCE_TRIGGER_ACTIONS`](#bwr_source_trigger_actions) | `BwrTriggerActions` at `frame->trigger_actions` | The actions of the map's triggers, read once per match, in the order of `Triggers`. An extension; BWAPI has no trigger access. Carried as `Triggers` is. |
| 42 | [`BWR_SOURCE_SLOT_PLAYERS`](#bwr_source_slot_players) | `BwrPlayers` at `frame->slot_players` | One row for each of the game's 12 player slots, in slot order, `id` the slot (11 the neutral player's): the `PLAYERS` row of the player a slot holds, and for a slot no player holds the type, race, name and team the game's player table keeps there and the slot's own entries of the game's player tables. The masks name slots, every slot included. A slot the game's player table maps to no place has only its `id`. |
| 43 | [`BWR_SOURCE_SLOT_UPGRADES`](#bwr_source_slot_upgrades) | `BwrUpgrades` at `frame->slot_upgrades` | The `UPGRADES` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. |
| 44 | [`BWR_SOURCE_SLOT_TECHS`](#bwr_source_slot_techs) | `BwrTechs` at `frame->slot_techs` | The `TECHS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. |
| 45 | [`BWR_SOURCE_SLOT_UNIT_AVAILABILITY`](#bwr_source_slot_unit_availability) | `BwrUnitAvailability` at `frame->slot_unit_availability` | The `UNIT_AVAILABILITY` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. |
| 46 | [`BWR_SOURCE_SLOT_UNIT_COUNTS`](#bwr_source_slot_unit_counts) | `BwrUnitCounts` at `frame->slot_unit_counts` | The `UNIT_COUNTS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. |
| 47 | [`BWR_SOURCE_INITIAL_UNITS`](#bwr_source_initial_units) | `BwrInitialUnits` at `frame->initial_units` | The units alive at the first frame of the match that the in-game DLL ran in, frame 0 unless the DLL was loaded into a running match, in the order of `Units` then; the same rows for every frame of the match. A frame of a game without the in-game DLL does not carry the source. |
| 48 | [`BWR_SOURCE_NET`](#bwr_source_net) | `BwrNet` at `frame->net` | How the match's turns travel and how long they take. The first row is the game itself, `local` 1; a relay that measures its slots adds a row for each other slot it names, in slot order. `turn_rate`, `latency`, `depth` and `depth_source` are known in every match; `link` is known with the in-game DLL, and the other columns come from the relay that carries the match's turns (a `[relay]` server in a game with code patches) and are unknown without one. Times are microseconds. |

### BWR_SOURCE_PLAYERS

One row per active player, player ids 0..7; empty and closed slots are left out, a player or computer that left keeps its row, and the neutral player (11) has no row.

`BwrPlayers` table at `frame->players`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint8_t` | Game player id 0..7. |
| `race` | `uint8_t` | 0 Zerg, 1 Terran, 2 Protoss; other values are the game's race byte (BWAPI Races numbering). |
| `lobby_race` | `uint8_t` | What the player chose in the lobby, before the game drew a race for Random: 0, 1, 2 as `race`, any other value not one of them; unknown when no source has it or the match start leaves more than one choice possible. |
| `minerals` | `int32_t` | Current minerals. |
| `gas` | `int32_t` | Current gas. |
| `name` | `BwrText` | Player name. Empty when unknown. |
| `player_type` | `uint8_t` | The player's type as the game's live player table holds it now (BWAPI PlayerTypes numbering): a player who left reads PlayerLeft or ComputerLeft. |
| `force` | `uint8_t` | Force 1..4; 0 none. |
| `color` | `uint8_t` | The player's color as the game's player-color table numbers it; `unit_colors` holds the palette indexes that color shades with. |
| `unit_colors` | `uint64_t` | The eight palette indexes the game shades the player's units and buildings with, the first shade in the lowest byte. |
| `supply_used_zerg` | `uint32_t` | Zerg supply used, in half units (twice the supply the game shows). |
| `supply_used_terran` | `uint32_t` | Terran supply used, in half units. |
| `supply_used_protoss` | `uint32_t` | Protoss supply used, in half units. |
| `supply_provided_zerg` | `uint32_t` | Zerg supply the player's units provide, in half units; it may pass `supply_max_zerg`. |
| `supply_provided_terran` | `uint32_t` | Terran supply the player's units provide, in half units. |
| `supply_provided_protoss` | `uint32_t` | Protoss supply the player's units provide, in half units. |
| `supply_max_zerg` | `uint32_t` | The game's Zerg supply cap, in half units. |
| `supply_max_terran` | `uint32_t` | The game's Terran supply cap, in half units. |
| `supply_max_protoss` | `uint32_t` | The game's Protoss supply cap, in half units. |
| `start_x` | `int16_t` | Start location x in build tiles: the top-left tile of the start resource depot, which may lie off the map; unknown when the player has none. |
| `start_y` | `int16_t` | Start location y in build tiles. |
| `victory` | `uint8_t` | Raw victory status byte: 3 victory; 1, 2, 4 and 6 defeat (as BWAPI reads it, for players 0..7). |
| `left_game` | `uint8_t` | 1 when `player_type` is PlayerLeft, ComputerLeft or Neutral, as BWAPI's `leftGame` reads it. |
| `waiting` | `uint8_t` | 1 while the network game waits for this player's turn, which is late: the game does not step and shows its waiting dialog (`TimeOut`) a few seconds on. 0 outside a network match. It is a value of this game alone, not of the match: the games of one match differ in it for the frames in which one of them waits for a turn the other has. |
| `gathered_minerals` | `int32_t` | Minerals gathered this match. |
| `gathered_gas` | `int32_t` | Gas gathered this match. |
| `unit_score` | `int32_t` | The game's unit score. |
| `kill_score` | `int32_t` | The game's kill score. |
| `building_score` | `int32_t` | The game's building score. |
| `razing_score` | `int32_t` | The game's razing score. |
| `custom_score` | `int32_t` | Score the map's triggers set. |
| `units_lost` | `int32_t` | The game's count of units (buildings excluded) the player lost. |
| `buildings_lost` | `int32_t` | The game's count of buildings the player lost. |
| `factories_lost` | `int32_t` | The game's count of production buildings the player lost. |
| `units_killed` | `int32_t` | The game's count of units (buildings excluded) the player killed. |
| `buildings_razed` | `int32_t` | The game's count of buildings the player razed. |
| `factories_razed` | `int32_t` | The game's count of production buildings the player razed. |
| `allies` | `uint16_t` | Bit `p` set: allied with player `p`. |
| `participating` | `uint8_t` | BWAPI match-start participation: the player owns a unit, or a trigger whose conditions can be met gives or creates units for it. Decided on game frame 0, while the start units and trigger lists are still the match's own, and kept for the match; unknown when the reader did not read frame 0 of the match and for trigger modes it cannot read. |
| `repaired_minerals` | `int32_t` | Minerals paid for repairs this match; unknown without the in-game DLL. |
| `repaired_gas` | `int32_t` | Gas paid for repairs this match; unknown without the in-game DLL. |
| `refunded_minerals` | `int32_t` | Minerals got back from cancels this match; unknown without the in-game DLL. |
| `refunded_gas` | `int32_t` | Gas got back from cancels this match; unknown without the in-game DLL. |
| `actions` | `int32_t` | Actions the game counted for the player this match: every command it ran from the player, selections and group keys included, as it counts them for its APM display; in a replay too. A computer player gives no commands, so its count stays 0. Unknown while the game keeps no count (outside a match). |
| `effective_actions` | `int32_t` | The part of `actions` that changed something: a selection that took in a new unit, a group key or an order the game carried out. |
| `apm` | `int32_t` | The APM the game shows for the player: actions per minute of game time, weighted toward recent play (an action's weight halves about every 31 seconds of game time); unknown as `actions` or when the frame duration cannot be read. |
| `effective_apm` | `int32_t` | The same rate for `effective_actions`. |
| `units_total` | `int32_t` | The game's count of units (buildings excluded) the player has now, units in training and the start units included; a unit that dies leaves it. |
| `units_completed` | `int32_t` | The game's count of completed units (buildings excluded) the player has alive now; a unit that dies leaves it. |
| `units_produced` | `int32_t` | The game's count of units (buildings excluded) the player has completed so far, dead ones included, as the score screen's produced. |
| `buildings_total` | `int32_t` | The game's count of buildings the player has now, buildings under construction and the start buildings included; a building that is destroyed leaves it. |
| `buildings_completed` | `int32_t` | The game's count of completed buildings the player has standing now; a building that is destroyed leaves it. |
| `buildings_constructed` | `int32_t` | The game's count of buildings the player has completed so far, destroyed ones included, as the score screen's constructed. |
| `factories_total` | `int32_t` | The game's count of production buildings the player has now, production buildings under construction included; a building that is destroyed or cancelled leaves it. |
| `factories_completed` | `int32_t` | The game's count of completed production buildings the player has standing now, the town hall included; a building that is destroyed leaves it. |
| `pauses_left` | `uint8_t` | Pauses the player has left. |
| `allied_victory` | `uint16_t` | Bit `p` set: allied with player `p` with allied victory, the game's alliance value 2; `allies` holds these bits too. |
| `shared_vision` | `uint16_t` | Bit `p` set: the player shares its vision with player `p`. |
| `storm_id` | `uint8_t` | Storm id of the player's network slot, as the game's player table holds it; a player that is not a network player has the value the game put there, usually 255. |

### BWR_SOURCE_UNITS

One row per unit of the game's active, hidden and revealer lists that has a sprite and an order other than Die, except a hidden Scarab, and per sub unit (a turret, in no list) such a unit's link names, in pool slot order. It holds every player's units, those the local player does not see (under the fog of war, cloaked or burrowed) among them: it is the game's own state, not the player's view of it. Unit id columns other than `id` are 0 for no unit and unknown when the game's link names a slot neither the unit lists nor a row's sub unit link reached; a column that names only live units is 0 for any other. `*_timer` columns are the game's raw timer values, as BWAPI reports them.

`BwrUnits` table at `frame->units`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint64_t` | Unit id, `(slot + 1) \| uniqueness << 16`; stable for the unit's life. |
| `unit_type` | `uint16_t` | Unit type (BWAPI UnitTypes numbering). |
| `owner` | `uint8_t` | Owning player id. |
| `x` | `int16_t` | Center x in map pixels. |
| `y` | `int16_t` | Center y in map pixels. |
| `hit_points` | `int32_t` | Hit points in 1/256 units; the shown value is this / 256, rounded up. |
| `shields` | `int32_t` | Shields in 1/256 units, rounded up for the shown value; 0 for types without shields. |
| `energy` | `uint16_t` | Energy in 1/256 units, rounded up for the shown value; 0 for types without energy. |
| `resources` | `uint16_t` | Remaining minerals or gas; 0 for non-resource types. |
| `order` | `uint8_t` | Current order (BWAPI Orders numbering). |
| `order_target` | `uint64_t` | Unit the current order targets; 0 none. |
| `order_target_x` | `int16_t` | Target position x of the current order, map pixels. |
| `order_target_y` | `int16_t` | Target position y of the current order, map pixels. |
| `secondary_order` | `uint8_t` | Secondary order, the raw game byte. |
| `raw_completed` | `uint8_t` | 1 when the game's own completed flag is set; a morphing unit keeps it. |
| `requires_detection` | `uint8_t` | 1 when the unit is seen only by a player who detects it. |
| `detected_by` | `uint32_t` | Bit `p` set: detected by player `p`. |
| `completed` | `uint8_t` | 1 when the unit is completed; a morphing unit reads 0. |
| `burrowed` | `uint8_t` | 1 when burrowed. |
| `cloaked` | `uint8_t` | 1 when cloaked and not burrowed. |
| `in_air` | `uint8_t` | 1 for an air unit or a lifted building. |
| `hallucination` | `uint8_t` | 1 for a hallucination. |
| `interruptible` | `uint8_t` | 1 when the unit accepts new orders. |
| `powered` | `uint8_t` | 0 when the unit has the unpowered status bit; 1 otherwise. |
| `invincible` | `uint8_t` | Status bit: the unit cannot be damaged. |
| `loaded` | `uint8_t` | 1 inside a transport or a Bunker, or docked in the hangar of a Carrier or Reaver or on its Vulture (an Interceptor, Scarab or Spider Mine not launched); unknown when that unit cannot be resolved. |
| `transport` | `uint64_t` | Transport, Bunker, Carrier, Reaver or Vulture carrying the unit; 0 none. |
| `addon` | `uint64_t` | Live addon of a building; 0 none. |
| `hatchery` | `uint64_t` | The unit a larva's link names (its Hatchery, Lair or Hive); 0 none. |
| `build_type` | `uint16_t` | Unit type the current order builds or morphs into; 228 (None) when none. |
| `remaining_build_frames` | `uint32_t` | Frames left to construct or morph this unit. |
| `researching` | `uint8_t` | 1 while the unit researches a tech. |
| `upgrading` | `uint8_t` | 1 while the unit researches an upgrade. |
| `spider_mines` | `uint8_t` | Spider mines of a Vulture; 0 for other types. |
| `lockdown_timer` | `uint8_t` | Lockdown counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not locked down. |
| `maelstrom_timer` | `uint8_t` | Maelstrom counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not under Maelstrom. |
| `stasis_timer` | `uint8_t` | Stasis Field counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not in stasis. |
| `irradiate_timer` | `uint8_t` | Irradiate counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not irradiated. |
| `plague_timer` | `uint8_t` | Plague counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not plagued. |
| `ensnare_timer` | `uint8_t` | Ensnare counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not ensnared. |
| `defense_matrix_timer` | `uint8_t` | Defensive Matrix counter left (the game's raw counter, as BWAPI reads it); 0 when the unit has no matrix. |
| `remove_timer` | `uint16_t` | Counter of the time left before a temporary unit (a hallucination, a Broodling) is removed (the game's raw counter, as BWAPI reads it); 0 for a lasting unit. |
| `rally_x` | `int16_t` | Rally point x in map pixels as the game stores it, for unit types that produce units; `INT16_MIN` for other types, which have none. |
| `rally_y` | `int16_t` | Rally point y in map pixels; `INT16_MIN` as `rally_x`. |
| `rally_unit` | `uint64_t` | Unit the rally point follows; 0 none. |
| `gas_building` | `uint64_t` | Refinery/Extractor/Assimilator a gas worker gathers from; 0 none. |
| `larva_frames` | `uint32_t` | Frames until a Hatchery, Lair or Hive spawns its next larva, from its larva timer in any state and with any number of larvae; 0 for other types. |
| `remaining_train_frames` | `uint32_t` | Frames left on the build unit of this unit (the unit it builds or trains); 0 without one. |
| `train_queue_0` | `uint16_t` | Build queue entry 0 (front, the active slot), a unit type; 228 (None) from the first empty entry on. A Nuclear Silo building a nuke holds the Nuclear Missile. Every entry is unknown when the queue holds a number that is no unit type. |
| `train_queue_1` | `uint16_t` | Build queue entry 1, a unit type; 228 (None) from the first empty entry on. |
| `train_queue_2` | `uint16_t` | Build queue entry 2, a unit type; 228 (None) from the first empty entry on. |
| `train_queue_3` | `uint16_t` | Build queue entry 3, a unit type; 228 (None) from the first empty entry on. |
| `train_queue_4` | `uint16_t` | Build queue entry 4, a unit type; 228 (None) from the first empty entry on. |
| `tech` | `uint8_t` | Tech being researched (BWAPI TechTypes numbering); 44 (None) when none. |
| `remaining_research_frames` | `uint32_t` | Frames left on the research; 0 when none. |
| `upgrade` | `uint8_t` | Upgrade in progress (BWAPI UpgradeTypes numbering); 61 (None) when none. |
| `remaining_upgrade_frames` | `uint32_t` | Frames left on the upgrade; 0 when none. |
| `build_unit` | `uint64_t` | Unit this unit is constructing (a building, an addon, a nydus exit); 0 none. |
| `move_target` | `uint64_t` | Unit the movement heads for; 0 none. |
| `move_target_x` | `int16_t` | Movement target x in map pixels. |
| `move_target_y` | `int16_t` | Movement target y in map pixels. |
| `sub_unit` | `uint64_t` | The unit the sub-unit link names: a Siege Tank's or Goliath's turret, and a turret's Siege Tank or Goliath; 0 none. |
| `carrier` | `uint64_t` | Carrier of an Interceptor; 0 none. |
| `nydus_exit` | `uint64_t` | Live Nydus Canal exit of a Nydus Canal; 0 none. |
| `power_up` | `uint64_t` | Live unit the power-up slot of the record names (the flag or mineral chunk a worker carries); 0 none. |
| `order_timer` | `uint16_t` | Counter of the unit's current order (the game's raw counter, as BWAPI reads it). |
| `stim_timer` | `uint8_t` | Stim Packs counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not stimmed. |
| `storm_timer` | `uint8_t` | Psionic Storm counter (the game's raw counter, as BWAPI reads it); 0 when the unit is not under a storm. |
| `defense_matrix_damage` | `uint16_t` | Damage the Defensive Matrix still absorbs, in 1/256 units. |
| `ground_cooldown` | `uint8_t` | Frames until the ground weapon can fire again. |
| `air_cooldown` | `uint8_t` | Frames until the air weapon can fire again. |
| `spell_cooldown` | `uint8_t` | Counter until the unit can cast a spell again (the game's raw counter, as BWAPI reads it). |
| `kill_count` | `uint16_t` | Units this unit killed. |
| `acid_spores` | `uint8_t` | Acid spores on the unit. |
| `scarabs` | `uint8_t` | Scarabs a Reaver holds; 0 for other types. |
| `interceptors` | `uint8_t` | Interceptors a Carrier has, docked or out; 0 for other types. |
| `resource_group` | `uint8_t` | Resource group of a resource container; 0 for other types. |
| `carry` | `uint8_t` | Resource a worker carries: 0 none, 1 gas, 2 minerals. |
| `last_attacker` | `uint8_t` | Player that last attacked the unit, the number the game keeps: 8 while nobody has. |
| `recently_attacked` | `uint8_t` | 1 while the unit was recently attacked (the game flashes it on the minimap). |
| `button_set` | `uint16_t` | Id of the command-button set the unit's command card shows now: the unit type id whose buttons it shows. |
| `being_healed` | `uint8_t` | 1 while being healed. |
| `gathering` | `uint8_t` | 1 while a worker gathers. |
| `being_gathered` | `uint8_t` | 1 while a worker gathers from or waits in line at this resource container. |
| `blind` | `uint8_t` | 1 when blinded by Optical Flare. |
| `parasited` | `uint8_t` | 1 when parasited. |
| `has_nuke` | `uint8_t` | 1 when a Nuclear Silo holds a ready nuke. |
| `stuck` | `uint8_t` | 1 when the unit is stuck and the game moves it to a legal spot. |
| `moving` | `uint8_t` | 1 while moving. |
| `accelerating` | `uint8_t` | 1 while accelerating. |
| `braking` | `uint8_t` | 1 while braking. |
| `facing` | `uint16_t` | Facing direction 0..255, 1/256 turn per step; BWAPI's angle is `((facing + 192) % 256) * pi / 128`. |
| `velocity_x` | `int32_t` | Velocity x in 1/256 pixel per frame. |
| `velocity_y` | `int32_t` | Velocity y in 1/256 pixel per frame. |
| `movement_waypoint_x` | `int16_t` | Map pixel x of the next waypoint of the unit's path. |
| `movement_waypoint_y` | `int16_t` | Map pixel y of the next waypoint of the unit's path. |
| `target_waypoint_x` | `int16_t` | Map pixel x of the next waypoint toward the unit's target. |
| `target_waypoint_y` | `int16_t` | Map pixel y of the next waypoint toward the unit's target. |
| `flingy` | `uint16_t` | Row of `DatFlingy` that moves the unit. |
| `flingy_movement` | `uint8_t` | How the unit moves: 0 by its flingy, 1 partly by its weapon, 2 by its animation script. |
| `turn_radius` | `uint8_t` | Turn radius of the unit's flingy. |
| `halt_x` | `int32_t` | Halt position x in 1/256 pixel: where the unit stops when it brakes now. |
| `halt_y` | `int32_t` | Halt position y in 1/256 pixel. |
| `top_speed` | `uint32_t` | Top speed of the unit now in 1/256 pixel per frame, upgrades included. |
| `acceleration` | `uint16_t` | Acceleration of the unit now. |
| `ai_flags` | `uint8_t` | The computer player's action flags of the unit, the raw game byte. |
| `user_flags` | `uint8_t` | The human player's action flags of the unit, the raw game byte. |
| `carry_count` | `uint8_t` | Resource a worker carries, in units: 8 minerals, 8 gas; 0 with none. |

### BWR_SOURCE_UPGRADES

Upgrade state per active player and upgrade type, with the game's level bytes as they are; upgrades at level 0 with maximum 0 and no research in progress are left out.

`BwrUpgrades` table at `frame->upgrades`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `upgrade_type` | `uint16_t` | Upgrade type (BWAPI UpgradeTypes numbering). |
| `level` | `uint8_t` | Current level. |
| `max_level` | `uint8_t` | Highest level the player can reach. |
| `in_progress` | `uint8_t` | 1 while the next level is being researched. |
| `remaining_frames` | `uint32_t` | Frames left while in progress, 0 when not; unknown when no building is seen working on it. |

### BWR_SOURCE_TECHS

Tech state per active player and tech type; a tech whose researched or available byte is not 0 or 1 is left out.

`BwrTechs` table at `frame->techs`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `tech_type` | `uint16_t` | Tech type (BWAPI TechTypes numbering). |
| `researched` | `uint8_t` | 1 when researched. |
| `available` | `uint8_t` | 1 when the player may research it. |
| `in_progress` | `uint8_t` | 1 while being researched. |
| `remaining_frames` | `uint32_t` | Frames left while in progress, 0 when not; unknown when no building is seen working on it. |

### BWR_SOURCE_UNIT_COUNTS

Unit counts per player and type; rows with every count zero are left out.

`BwrUnitCounts` table at `frame->unit_counts`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `unit_type` | `uint16_t` | Unit type (BWAPI UnitTypes numbering). |
| `all` | `uint32_t` | Units of the type the player has, incomplete ones included. |
| `completed` | `uint32_t` | Completed units of the type the player has. |
| `killed` | `uint32_t` | Units of the type the player killed. |
| `dead` | `uint32_t` | Units of the type the player lost. |

### BWR_SOURCE_BULLETS

One row per active bullet: projectiles and weapon effects.

`BwrBullets` table at `frame->bullets`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint64_t` | Bullet id: its pool slot + 1. |
| `bullet_type` | `uint16_t` | Bullet type (BWAPI BulletTypes numbering). |
| `owner` | `uint8_t` | Player of the source unit; unknown without one. |
| `x` | `int16_t` | Position x in map pixels. |
| `y` | `int16_t` | Position y in map pixels. |
| `source` | `uint64_t` | Unit that fired it; 0 none. |
| `target` | `uint64_t` | Unit it flies at; 0 none. |
| `remove_timer` | `uint8_t` | Counter of the time left before the bullet is removed (the game's raw counter, as BWAPI reads it). |
| `visible_to` | `uint32_t` | Bit `p` set: visible to player `p`. |
| `target_x` | `int16_t` | Target position x in map pixels. |
| `target_y` | `int16_t` | Target position y in map pixels. |
| `velocity_x` | `int32_t` | Raw velocity x (1/256 pixel per frame). |
| `velocity_y` | `int32_t` | Raw velocity y (1/256 pixel per frame). |
| `direction` | `uint8_t` | Raw direction (0..255, 0 = up). |
| `weapon` | `uint8_t` | Weapon the bullet belongs to (the game's weapons.dat row, BWAPI WeaponTypes numbering). |

### BWR_SOURCE_VISION

One row per build tile, row-major (`y * map_width + x`).

`BwrVision` table at `frame->vision`.

| Column | Type | Meaning |
|---|---|---|
| `visible` | `uint16_t` | Bit `p` set: tile visible to player `p` (players 0..7). |
| `explored` | `uint16_t` | Bit `p` set: tile explored by player `p` (players 0..7). |
| `creep` | `uint8_t` | Creep on the tile now: the map's own creep and the creep that spread during the match. |
| `temporary_creep` | `uint8_t` | Creep on the tile that spread during the match; creep the map placed itself is not included. |
| `occupied` | `uint8_t` | A building stands on the tile. |

### BWR_SOURCE_VIEWPORT

One row: the local screen and the cursor.

`BwrViewport` table at `frame->viewport`.

| Column | Type | Meaning |
|---|---|---|
| `x` | `int32_t` | Left edge of the local screen in map pixels. |
| `y` | `int32_t` | Top edge of the local screen in map pixels. |
| `mouse_x` | `int32_t` | Cursor x in game screen pixels; unknown when the cursor cannot be read. |
| `mouse_y` | `int32_t` | Cursor y in game screen pixels; unknown as `mouse_x`. |
| `screen_max_x` | `int32_t` | Largest `x` the game moves the screen to: the map width less `width`. |
| `screen_max_y` | `int32_t` | Largest `y` the game moves the screen to: the map height less `height`. |
| `width` | `int32_t` | Width of the map the screen shows, in map pixels: `screen_width` divided by `zoom` (640 on a 4:3 window and 853 on a 16:9 one at zoom 1). |
| `height` | `int32_t` | Height of the map the screen shows above the console, in map pixels (383 at zoom 1, fewer as the zoom grows). |
| `chat_mode` | `uint8_t` | Chat box mode: 0 closed; 1 open in a single player match; 2 open to everyone in a network match; other values are the game's own. |
| `zoom` | `float` | Zoom factor of the game screen, 1.0 at the game's normal scale; NaN when it cannot be read. |
| `screen_width` | `int32_t` | Width of the game screen in game screen pixels, the unit of BWAPI's Screen coordinates and of `mouse_x`: `width` times `zoom` rounded, 640 on a 4:3 window and 853 on a 16:9 one, and a pixel off at some zooms because `width` is whole map pixels. Unknown when `width` or `zoom` cannot be read. |
| `screen_height` | `int32_t` | Height of the game screen in game screen pixels: 480. The window's client area stretches it to the window's height. |
| `render_width` | `int32_t` | Width in pixels of the screen the game draws, the pixels `BWR_RESOLUTION_RENDER` lists count in: the size the game renders at, which can differ from the window's client area. Unknown until the in-game DLL has seen the game draw a screen, and without the DLL. |
| `render_height` | `int32_t` | Height in pixels of the screen the game draws; unknown as `render_width`. |
| `hd` | `uint8_t` | 1 while the game draws its HD graphics, 0 while it draws SD; unknown as `render_width`. |
| `menu_open` | `uint8_t` | 1 while a game menu (the F10 game menu and the screens it opens, such as its options) is open over the match, in a network match too, where it does not pause the game; 0 when only the console shows. |

### BWR_SOURCE_SELECTION

The screen selection, in selection order: the local player's, and in a replay or for a player watching from an observer slot the viewer's.

`BwrSelection` table at `frame->selection`.

| Column | Type | Meaning |
|---|---|---|
| `unit` | `uint64_t` | Selected unit id. |

### BWR_SOURCE_ORDERS

Queued orders after each unit's current order, in queue order.

`BwrOrders` table at `frame->orders`.

| Column | Type | Meaning |
|---|---|---|
| `unit` | `uint64_t` | Unit whose queue holds the order. |
| `index` | `uint8_t` | Position in the queue, from 0. |
| `order` | `uint8_t` | Queued order (BWAPI Orders numbering). |
| `unit_type` | `uint16_t` | Unit type to build, for build orders. |
| `x` | `int16_t` | Target position x in map pixels. |
| `y` | `int16_t` | Target position y in map pixels. |
| `target` | `uint64_t` | Target unit; 0 none. |

### BWR_SOURCE_RENDER

Each live unit's sprite: where it is drawn, in map pixels (it differs from the unit position while the sprite is offset, for example lifting), and who sees it.

`BwrRender` table at `frame->render`.

| Column | Type | Meaning |
|---|---|---|
| `unit` | `uint64_t` | Unit whose sprite this is. |
| `x` | `int16_t` | Map pixel x of the top left corner of the main image's drawn frame, not the unit's center. |
| `y` | `int16_t` | Map pixel y of the top left corner of the main image's drawn frame, not the unit's center. |
| `visible_to` | `uint16_t` | Bit `p` set: the sprite is visible to player `p`. |
| `animation` | `uint8_t` | Iscript animation the sprite's main image plays (0 init, 2/3 ground/air attack init, 5/6 ground/air attack repeat, ...). |
| `frame_set` | `uint16_t` | Frame set the main image shows. |
| `sprite` | `uint32_t` | Id of the sprite that is the unit's sprite (`Sprites.id`). |

### BWR_SOURCE_GAME

One row: the running game.

`BwrGame` table at `frame->game`.

| Column | Type | Meaning |
|---|---|---|
| `game_type` | `uint8_t` | BWAPI GameTypes numbering; unknown while the game's replay header holds none. |
| `unit_slots` | `uint16_t` | Records the CUnit pool of this game holds. |
| `multiplayer` | `uint8_t` | 1 in a network match. |
| `battle_net` | `uint8_t` | 1 in a Battle.net game. |
| `paused` | `uint8_t` | 1 while the game is paused, a replay that stands still on its pause button included. |
| `latency` | `uint8_t` | Raw latency setting (0 low, 1 high, 2 extra high). |
| `game_speed` | `uint8_t` | Game speed index, 0 slowest to 6 fastest. |
| `turn_frames_milli` | `uint32_t` | The frames a turn lasts at the game speed, times 1000, from the game's per-speed table; 1000 outside network games. A command goes out with the next turn and runs `Net.depth` turns after it: at most ceil((depth + 1) × turn_frames_milli / 1000) frames later. |
| `turns_sent` | `uint32_t` | Turns the game has sent; it sends one right before each frame it steps and keeps sending while paused. |
| `last_turn_qpc` | `uint64_t` | QPC of the last turn send. Unknown when the in-game DLL is not loaded. The game sends no turn while it waits for a player (`Players.waiting`), so the time since it is how long the wait has lasted. |
| `frame_ms` | `uint32_t` | Milliseconds per game frame at the current speed. |
| `elapsed_seconds` | `int32_t` | Game time in seconds, as the game counts it. |
| `random_seed` | `uint32_t` | Random seed the match started with. |
| `replay_frames` | `uint32_t` | Frame count of the loaded replay. |
| `countdown_seconds` | `uint32_t` | Seconds left on the map's countdown timer. |
| `countdown_paused` | `uint8_t` | 1 while the countdown timer is paused by a Pause Timer action, 0 after Unpause Timer. |
| `save_tick` | `uint32_t` | Tick count (ms) of the local player's last save, 0 before the first. |
| `save_name` | `BwrText` | Name of the local player's last save. |
| `turn_rate` | `uint32_t` | Turn rate the game was created with; 0 when the game picks it. |
| `local_result` | `uint32_t` | The local player's result in this match, from the victory status the game keeps for its slot (the Players `victory` column): 1 victory, 2 defeat, 0 until it is decided, for a player who watches and in a replay. The last frame of an ended match holds that match's result. |
| `cheat_flags` | `uint32_t` | Bit set of the cheats a single player match holds, `BWR_CHEAT_*` bits. A restart or a new match drops them, but `OPHELIA` and `NOGLUES`, which the game keeps until its process ends. |
| `neutral_race` | `uint8_t` | Race byte of the neutral player (player 11, BWAPI Races numbering); unknown when the identity table cannot be read. |
| `neutral_color` | `uint8_t` | Color index of the neutral player; unknown when the game's table cannot be read. |
| `map_file` | `BwrText` | Map file name without its directory. |
| `map_path` | `BwrText` | Map file path as the game holds it. |
| `map_title` | `BwrText` | Map title. |
| `scenario_sha1` | `BwrText` | SHA-1 of the map's `scenario.chk` in lowercase hex; empty when the in-game DLL could not read it. |
| `tileset` | `uint16_t` | Tileset of the map: 0 Badlands, 1 Space Platform, 2 Installation, 3 Ashworld, 4 Jungle, 5 Desert, 6 Arctic, 7 Twilight. |
| `campaign_mission` | `uint16_t` | The campaign mission's number as the game numbers them (original Terran 1 is 2, Zerg 1 is 12, Protoss 1 is 22, Brood War Terran 1 is 40); 0 outside a campaign. |
| `objectives_string` | `uint32_t` | Map string number (from 1) of the mission objectives text; 0 for none. Numbers as `TriggerActions.text_string`. |
| `leaderboard_computers` | `uint8_t` | 1 when the leaderboard also lists computer players. |
| `leaderboard_action` | `uint16_t` | The game's action number of the Leader Board trigger action run last (17 control, 19 resources, 20 kills, 21 points, 36 goal kills and so on); 0 for none. |
| `leaderboard_subject` | `uint16_t` | What that action ranks: a unit type, a resource kind or a score kind, as the action names it. |
| `leaderboard_goal` | `uint32_t` | The goal the leaderboard counts towards, for the actions that have one. |
| `leaderboard_label_string` | `uint32_t` | Map string number (from 1) of the leaderboard's label; 0 for none. |
| `map_sha1` | `BwrText` | SHA-1 of the whole file `map_path` names, in lowercase hex, read once at the match start: the path as the game holds it, else, for a relative path, under the executable's folder, the folder above it and `Documents\StarCraft`, where the game keeps maps. Empty when the in-game DLL found no such file or could not read it. |
| `viewed_players` | `uint16_t` | In a replay and for a player watching from an observer slot: bit `p` set when the screen shows player `p`'s vision, as the game's vision toggles and `SET_VISION` set it. Unknown in any other match. |
| `reveal_all` | `uint8_t` | In a replay and for a player watching from an observer slot: 1 while the whole map is revealed (`SET_REVEAL_ALL`, or the game's own toggle). Unknown in any other match. |

### BWR_SOURCE_FORCES

The map's forces (teams).

`BwrForces` table at `frame->forces`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint8_t` | 1..4. |
| `name` | `BwrText` | Force name. |

### BWR_SOURCE_START_LOCATIONS

Start locations of the map in slot order; unused ones are left out.

`BwrStartLocations` table at `frame->start_locations`.

| Column | Type | Meaning |
|---|---|---|
| `x` | `int16_t` | Top-left build tile x of the start resource depot. |
| `y` | `int16_t` | Top-left build tile y of the start resource depot. |
| `slot` | `uint8_t` | Slot of the location in the game's player table. |
| `player` | `uint8_t` | Id of the player in that slot, as `Players.id`; unknown when no active player has the slot. |
| `map_race` | `uint8_t` | The slot's race in the map's SIDE chunk; unknown when the in-game DLL could not read the map. |
| `map_owner` | `uint8_t` | The slot's owner type in the map's OWNR chunk; unknown as `map_race`. |

### BWR_SOURCE_UNIT_AVAILABILITY

Whether each active player may build each unit type.

`BwrUnitAvailability` table at `frame->unit_availability`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `unit_type` | `uint16_t` | Unit type (BWAPI UnitTypes numbering). |
| `available` | `uint8_t` | 1 when the player may build the type. |

### BWR_SOURCE_PLAYER_SELECTIONS

Every player's current selection, one row per selected unit, in selection order.

`BwrPlayerSelections` table at `frame->player_selections`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Command player id 0..7; the local player's row is `Selection`. |
| `unit` | `uint64_t` | Selected unit id. |

### BWR_SOURCE_REPLAY_HEADER

The header of the replay the game records or plays: one row. The game fills it when a match starts; the frame count of a recording stays 0 until the match ends.

`BwrReplayHeader` table at `frame->replay_header`.

| Column | Type | Meaning |
|---|---|---|
| `engine` | `uint8_t` | 0 for a Starcraft replay, 1 for a Brood War replay. |
| `frames` | `uint32_t` | Frames of the replay; 0 while a match records it. |
| `title` | `BwrText` | Name of the game. |
| `map_width` | `uint16_t` | Map width in build tiles. |
| `map_height` | `uint16_t` | Map height in build tiles. |
| `slots` | `uint8_t` | Player slots the game offers. |
| `speed` | `uint8_t` | Game speed, 0 slowest to 6 fastest. |
| `game_type` | `uint16_t` | BWAPI GameTypes numbering. |
| `game_sub_type` | `uint16_t` | The game type's variation, such as the players per team. |
| `host` | `BwrText` | Name of the player that hosted the game. |
| `map_name` | `BwrText` | Name of the map. |

### BWR_SOURCE_SPRITES

Every sprite the game draws: one row per active sprite, in the order of the map rows they stand on.

`BwrSprites` table at `frame->sprites`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint32_t` | Sprite id: its pool slot + 1. |
| `sprite_type` | `uint16_t` | Sprite type (the game's sprites.dat row). |
| `player` | `uint8_t` | Player the sprite belongs to. |
| `visible_to` | `uint16_t` | Bit `p` set: the sprite is visible to player `p`. |
| `elevation` | `uint8_t` | Elevation level the sprite is drawn at. |
| `flags` | `uint8_t` | The sprite's flag byte, as the game keeps it. |
| `x` | `int16_t` | Map pixel x of the sprite's main image. |
| `y` | `int16_t` | Map pixel y of the sprite's main image. |
| `main_image` | `uint32_t` | Image id of the sprite's main image (`Images.id`); 0 with none. |

### BWR_SOURCE_IMAGES

Every image of the active sprites, sprite by sprite, in the order the sprite draws them.

`BwrImages` table at `frame->images`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint32_t` | Image id: its pool slot + 1. |
| `sprite` | `uint32_t` | Sprite the image belongs to (`Sprites.id`). |
| `image_type` | `uint16_t` | Image type (the game's images.dat row). |
| `draw_function` | `uint8_t` | Draw function, the raw game byte. |
| `direction` | `uint8_t` | Direction the image faces, 0..255. |
| `flags` | `uint16_t` | The image's flag word, as the game keeps it. |
| `offset_x` | `int16_t` | Offset x from the sprite in pixels. |
| `offset_y` | `int16_t` | Offset y from the sprite in pixels. |
| `animation` | `uint8_t` | Iscript animation the image plays. |
| `wait` | `uint8_t` | Frames the animation script waits. |
| `frame_set` | `uint16_t` | Frame set the image shows. |
| `frame` | `uint16_t` | Frame of the frame set the image shows. |
| `x` | `int16_t` | Map pixel x of the image. |
| `y` | `int16_t` | Map pixel y of the image. |

### BWR_SOURCE_UNIT_FINDER

The game's unit finder as it keeps it: two lists of unit edges in ascending order of the edge, read as the game holds them, one row per position. A unit inside a transport or still being trained is in neither list, and a unit stands in each twice, by its two edges.

`BwrUnitFinder` table at `frame->unit_finder`.

| Column | Type | Meaning |
|---|---|---|
| `x_unit` | `uint32_t` | Unit of the entry of the x list: its pool slot + 1, which is the low 16 bits of Units.id. |
| `x_edge` | `int32_t` | Left or right edge of that unit, in map pixels. |
| `y_unit` | `uint32_t` | Unit of the entry of the y list: its pool slot + 1. |
| `y_edge` | `int32_t` | Top or bottom edge of that unit, in map pixels. |

### BWR_SOURCE_GROUPS

Every player's groups as the game keeps them, one row per unit, in the order of each group. Group N of 0..9 is number key N; the game keeps groups 10..17 itself, of earlier selections. A group changes the frame after the command that changed it, when the game runs its packet. A place that does not name a live unit (the unit died, or its slot holds a new unit) is left out, as the game leaves it out of a recall.

`BwrGroups` table at `frame->groups`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id 0..7 whose group it is, as `PlayerSelections.player`. |
| `group` | `uint8_t` | Group number 0..17. |
| `unit` | `uint64_t` | Unit id. |

### BWR_SOURCE_SWITCHES

The map's 256 switches, one row each, as the triggers set and clear them.

`BwrSwitches` table at `frame->switches`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint8_t` | Switch number 0..255. |
| `set` | `uint8_t` | 1 when the switch is set. |

### BWR_SOURCE_LOCATIONS

The map's 255 locations, one row each. A trigger's Move Location action changes a location during the match. `TriggerConditions.location` and `TriggerActions.source_location` hold the location number plus one.

`BwrLocations` table at `frame->locations`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint8_t` | Location number 0..254. |
| `left` | `int32_t` | Left edge in map pixels. |
| `top` | `int32_t` | Top edge in map pixels. |
| `right` | `int32_t` | Right edge in map pixels. |
| `bottom` | `int32_t` | Bottom edge in map pixels. |
| `name_string` | `uint16_t` | Map string number (from 1) of the location's name; 0 for none. |
| `flags` | `uint16_t` | The location's flag word, as the game keeps it. |

### BWR_SOURCE_PATHS

The path the game found for each unit that has one: one row per live unit with a path. A unit ordered to a place it cannot reach gets an end point that is a reachable place the game chose, not the place ordered.

`BwrPaths` table at `frame->paths`.

| Column | Type | Meaning |
|---|---|---|
| `unit` | `uint64_t` | Unit the path belongs to. |
| `start_x` | `int16_t` | Map pixel x the path starts at. |
| `start_y` | `int16_t` | Map pixel y the path starts at. |
| `next_x` | `int16_t` | Map pixel x of the next waypoint. |
| `next_y` | `int16_t` | Map pixel y of the next waypoint. |
| `end_x` | `int16_t` | Map pixel x of the path's end point. |
| `end_y` | `int16_t` | Map pixel y of the path's end point. |
| `created_frame` | `uint32_t` | Game frame the path was made. |
| `points` | `uint8_t` | Waypoints of the path in `PathPoints`, at most 24. |
| `current` | `uint8_t` | Number of the waypoint the unit moves to now. |

### BWR_SOURCE_PATH_POINTS

The waypoints of every row of `Paths`, in the order of `Paths` and of each path.

`BwrPathPoints` table at `frame->path_points`.

| Column | Type | Meaning |
|---|---|---|
| `unit` | `uint64_t` | Unit the path belongs to (`Paths.unit`). |
| `index` | `uint8_t` | Waypoint number in its path, from 0. |
| `x` | `int16_t` | Map pixel x of the waypoint. |
| `y` | `int16_t` | Map pixel y of the waypoint. |

### BWR_SOURCE_FOG_SPRITES

The buildings and resources the player saw that left sight, which the game draws under the fog of this player's screen, one row each in the game's list order. The game adds a row some frames after the unit leaves sight and removes it when the place is seen again.

`BwrFogSprites` table at `frame->fog_sprites`.

| Column | Type | Meaning |
|---|---|---|
| `unit_type` | `uint16_t` | Unit type of the building or resource. |
| `sprite` | `uint32_t` | Sprite id of its picture (`Sprites.id`); 0 when the record's sprite is not in the sprite pool. |
| `player` | `uint8_t` | Player the picture's sprite belongs to. |
| `x` | `int16_t` | Map pixel x of the picture. |
| `y` | `int16_t` | Map pixel y of the picture. |

### BWR_SOURCE_TERRAIN

Map tiles that do not change during a match, one row per build tile, row-major (`y * map_width + x`). Read once per match and shared by every frame.

`BwrTerrain` table at `frame->terrain`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `buildable` | `uint8_t` | 1 when buildings may be placed on the tile. |
| `ground_height` | `uint8_t` | 0 low, 1 low doodad, 2 high, 3 high doodad, 4 very high, 5 very high doodad. |
| `region` | `uint16_t` | Region of the tile (`Regions.id`), or of its first part when the tile is split. |
| `region2` | `uint16_t` | Region of the second part of a split tile; equals `region` otherwise. |
| `split_mask` | `uint16_t` | Mini-tiles (4x4, bit `y*4+x`) that belong to `region2`. |
| `region_entry` | `uint16_t` | The tile's entry in the game's region grid as the game holds it: a region id, or, with any of the bits 0xe000 set, a split tile, whose entry in the game's split table is the low 13 bits plus the top two bits shifted right by one (`region`, `region2` and `split_mask` are that entry). |

### BWR_SOURCE_WALKABILITY

One row per walk tile (8 pixels), row-major over `map_width*4` columns and `map_height*4` rows. Read once per match.

`BwrWalkability` table at `frame->walkability`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `walkable` | `uint8_t` | 1 when ground units can walk on the walk tile. |

### BWR_SOURCE_REGIONS

Pathing regions; read once per match.

`BwrRegions` table at `frame->regions`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint16_t` | Region id, as `Terrain.region` names it. |
| `group` | `uint16_t` | Regions in one group connect by ground. |
| `center_x` | `int16_t` | Center x in map pixels. |
| `center_y` | `int16_t` | Center y in map pixels. |
| `left` | `int16_t` | Left edge of the bounding box, map pixels. |
| `top` | `int16_t` | Top edge of the bounding box, map pixels. |
| `right` | `int16_t` | Right edge of the bounding box, map pixels. |
| `bottom` | `int16_t` | Bottom edge of the bounding box, map pixels. |
| `accessible` | `uint8_t` | 1 when ground units can stand in the region. |
| `higher_ground` | `uint8_t` | 1 for higher ground (BWAPI Region isHigherGround). |
| `priority` | `uint8_t` | Defense priority (BWAPI Region defensePriority). |
| `neighbor_start` | `uint32_t` | First row of this region's neighbors in `RegionNeighbors`. |
| `neighbor_count` | `uint16_t` | Number of this region's rows in `RegionNeighbors`. |

### BWR_SOURCE_REGION_NEIGHBORS

Neighbor lists of all regions, one neighbor per row; `Regions.neighbor_start` and `neighbor_count` select a region's rows. Read once per match.

`BwrRegionNeighbors` table at `frame->region_neighbors`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `region` | `uint16_t` | Neighboring region id. |

### BWR_SOURCE_SOUND_EFFECTS

The game's sound effect table, read once per match: one row per sound effect, in the order of the ids `BWR_COMMAND_PLAY_SOUND` takes.

`BwrSoundEffects` table at `frame->sound_effects`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint32_t` | Sound id: its row in the game's table. |
| `name` | `BwrText` | Name of the effect, such as `SND_NONE`. |

### BWR_SOURCE_DAT_UNITS

The units.dat rules, read once per match: one row per unit type (BWAPI UnitTypes numbering). A column the game keeps for fewer unit types than 228 is unknown beyond them. Hit points are in 1/256 units, sound and string ids index the game's tables, weapon, unit, order and flingy columns hold the ids of their `Dat` rows; each column says which id means none. A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.

`BwrDatUnits` table at `frame->dat_units`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `flingy` | `uint8_t` | Row of `DatFlingy` that moves the unit. |
| `subunit1` | `uint16_t` | First subunit of the unit type, such as a tank's turret; 228 none. |
| `subunit2` | `uint16_t` | Second subunit of the unit type. |
| `infestation` | `uint16_t` | Unit type a building turns into when infested; unknown for other types. |
| `construction_animation` | `uint32_t` | Id of the animation a building shows while under construction. |
| `unit_direction` | `uint8_t` | Direction a new unit faces, 0..255. |
| `shield_enable` | `uint8_t` | 1 when the unit has shields. |
| `shield_amount` | `uint16_t` | Shield points of the unit type; the game keeps 100 for a type without shields (`shield_enable` 0). |
| `hit_points` | `uint32_t` | Hit points in 1/256 units. |
| `elevation_level` | `uint8_t` | Elevation level the unit is drawn at. |
| `unknown_10` | `uint8_t` | Unknown byte of the game's table. |
| `sublabel` | `uint8_t` | Id of the unit's sublabel string. |
| `comp_ai_idle` | `uint8_t` | Order a computer player's idle unit takes. |
| `human_ai_idle` | `uint8_t` | Order a human player's idle unit takes. |
| `return_to_idle` | `uint8_t` | Order the unit returns to after another. |
| `attack_unit` | `uint8_t` | Order the unit takes when told to attack a unit. |
| `attack_move` | `uint8_t` | Order the unit takes when told to attack-move. |
| `ground_weapon` | `uint8_t` | Weapon the unit attacks ground targets with; 130 none. |
| `max_ground_hits` | `uint8_t` | Times the ground weapon hits per attack. |
| `air_weapon` | `uint8_t` | Weapon the unit attacks air targets with; 130 none. |
| `max_air_hits` | `uint8_t` | Times the air weapon hits per attack. |
| `ai_internal` | `uint8_t` | Flags of how the computer player's script uses the unit. |
| `special_ability_flags` | `uint32_t` | Bit flags of the unit type's abilities and kind. |
| `target_acquisition_range` | `uint8_t` | Range in build tiles the unit looks for targets in. |
| `sight_range` | `uint8_t` | Sight range in build tiles. |
| `armor_upgrade` | `uint8_t` | Upgrade that raises the unit's armor. |
| `unit_size` | `uint8_t` | 0 independent, 1 small, 2 medium, 3 large. |
| `armor` | `uint8_t` | Armor points of the unit type. |
| `right_click_action` | `uint8_t` | What a right click on the unit does for others. |
| `ready_sound` | `uint16_t` | First sound id of the unit's ready sounds; unknown past unit type 105. |
| `what_sound_start` | `uint16_t` | First sound id of the unit's selection sounds; the last is `what_sound_end`. |
| `what_sound_end` | `uint16_t` | Last sound id of the unit's selection sounds. |
| `piss_sound_start` | `uint16_t` | First sound id of the unit's annoyed sounds; unknown past unit type 105. |
| `piss_sound_end` | `uint16_t` | Last sound id of the unit's annoyed sounds; unknown past unit type 105. |
| `yes_sound_start` | `uint16_t` | First sound id of the unit's order acknowledgement sounds; unknown past unit type 105. |
| `yes_sound_end` | `uint16_t` | Last sound id of the unit's order acknowledgement sounds; unknown past unit type 105. |
| `placement_width` | `uint16_t` | Width of the unit's placement box in pixels. |
| `placement_height` | `uint16_t` | Height of the unit's placement box in pixels. |
| `addon_horizontal` | `uint16_t` | Horizontal pixel offset of the addon a building takes; unknown for other types. |
| `addon_vertical` | `uint16_t` | Vertical pixel offset of the addon a building takes; unknown for other types. |
| `dimension_left` | `uint16_t` | Pixels the unit's box reaches left of its center. |
| `dimension_up` | `uint16_t` | Pixels the unit's box reaches above its center. |
| `dimension_right` | `uint16_t` | Pixels the unit's box reaches right of its center. |
| `dimension_down` | `uint16_t` | Pixels the unit's box reaches below its center. |
| `portrait` | `uint16_t` | Row of the game's portraits the unit shows. |
| `mineral_cost` | `uint16_t` | Mineral cost. |
| `vespene_cost` | `uint16_t` | Gas cost. |
| `build_time` | `uint16_t` | Build time in game frames. |
| `requirements` | `uint16_t` | Offset of the unit's requirements in the game's table. |
| `staredit_group_flags` | `uint8_t` | Flags of how the map editor groups the unit. |
| `supply_provided` | `uint8_t` | Supply the unit provides, in half units. |
| `supply_required` | `uint8_t` | Supply the unit requires, in half units. |
| `space_required` | `uint8_t` | Transport space the unit takes. |
| `space_provided` | `uint8_t` | Transport space the unit provides. |
| `build_score` | `uint16_t` | Score for building the unit. |
| `destroy_score` | `uint16_t` | Score for destroying the unit. |
| `unit_map_string` | `uint16_t` | Id of the unit's name string. |
| `broodwar_flag` | `uint8_t` | 1 for the units Brood War added. |
| `staredit_availability_flags` | `uint16_t` | Flags of where the map editor offers the unit. |

### BWR_SOURCE_DAT_WEAPONS

The weapons.dat rules, read once per match: one row per weapon type (BWAPI WeaponTypes numbering).

`BwrDatWeapons` table at `frame->dat_weapons`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `label` | `uint16_t` | Id of the weapon's name string. |
| `flingy` | `uint32_t` | Row of `DatFlingy` that moves the weapon's projectile. |
| `unused` | `uint8_t` | Unknown byte of the game's table. |
| `target_flags` | `uint16_t` | Bit flags of what the weapon can target. |
| `min_range` | `uint32_t` | Minimum range in pixels. |
| `max_range` | `uint32_t` | Maximum range in pixels. |
| `damage_upgrade` | `uint8_t` | Upgrade that raises the weapon's damage. |
| `damage_type` | `uint8_t` | Damage type: 0 independent, 1 explosive, 2 concussive, 3 normal, 4 ignore armor. |
| `weapon_behavior` | `uint8_t` | How the projectile flies. |
| `remove_after` | `uint8_t` | Frames after which the projectile is removed. |
| `explosion_type` | `uint8_t` | How the weapon explodes, BWAPI's ExplosionTypes: 0 none, 1 normal, 2 radial splash, 3 enemy splash, 4 lockdown, 5 nuclear missile, 6 parasite, 7 broodlings, 8 EMP shockwave, 9 irradiate, 10 ensnare, 11 plague, 12 stasis field, 13 dark swarm, 14 consume, 15 Yamato Gun, 16 restoration, 17 disruption web, 18 corrosive acid, 19 mind control, 20 feedback, 21 optical flare, 22 maelstrom, 23 unused, 24 air splash. |
| `inner_splash` | `uint16_t` | Inner splash radius in pixels. |
| `medium_splash` | `uint16_t` | Medium splash radius in pixels. |
| `outer_splash` | `uint16_t` | Outer splash radius in pixels. |
| `damage_amount` | `uint16_t` | Damage of one hit. |
| `damage_bonus` | `uint16_t` | Damage added by each damage upgrade level. |
| `cooldown` | `uint8_t` | Frames between two attacks. |
| `damage_factor` | `uint8_t` | Times the damage applies per hit. |
| `attack_angle` | `uint8_t` | Angle in 1/256 turns the shooter may be off its target. |
| `launch_spin` | `uint8_t` | Spin of the projectile's launch. |
| `x_offset` | `uint8_t` | Pixels the projectile starts away from the shooter, along x. |
| `y_offset` | `uint8_t` | Pixels the projectile starts away from the shooter, along y. |
| `error_message` | `uint16_t` | Id of the string shown when the weapon cannot fire. |
| `icon` | `uint16_t` | Row of the game's icons the weapon shows. |

### BWR_SOURCE_DAT_UPGRADES

The upgrades.dat rules, read once per match: one row per upgrade type (BWAPI UpgradeTypes numbering). A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.

`BwrDatUpgrades` table at `frame->dat_upgrades`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `mineral_cost_base` | `uint16_t` | Mineral cost of the first level. |
| `mineral_cost_factor` | `uint16_t` | Mineral cost added by each further level. |
| `vespene_cost_base` | `uint16_t` | Gas cost of the first level. |
| `vespene_cost_factor` | `uint16_t` | Gas cost added by each further level. |
| `research_time_base` | `uint16_t` | Research time of the first level in game frames. |
| `research_time_factor` | `uint16_t` | Research time added by each further level. |
| `unknown_6` | `uint16_t` | Unknown word of the game's table. |
| `icon` | `uint16_t` | Row of the game's icons the upgrade shows. |
| `label` | `uint16_t` | Id of the upgrade's name string. |
| `race` | `uint8_t` | Race of the upgrade: 0 Zerg, 1 Terran, 2 Protoss. |
| `max_repeats` | `uint8_t` | Levels the upgrade has. |
| `broodwar_flag` | `uint8_t` | 1 for the upgrades Brood War added. |

### BWR_SOURCE_DAT_TECH

The techdata.dat rules, read once per match: one row per tech type (BWAPI TechTypes numbering). A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.

`BwrDatTech` table at `frame->dat_tech`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `mineral_cost` | `uint16_t` | Mineral cost. |
| `vespene_cost` | `uint16_t` | Gas cost. |
| `research_time` | `uint16_t` | Research time in game frames. |
| `energy_cost` | `uint16_t` | Energy cost of using the tech. |
| `unknown_4` | `uint32_t` | Unknown double word of the game's table. |
| `unknown_5` | `uint32_t` | Unknown double word of the game's table. |
| `icon` | `uint16_t` | Row of the game's icons the tech shows. |
| `label` | `uint16_t` | Id of the tech's name string. |
| `race` | `uint8_t` | Race of the tech: 0 Zerg, 1 Terran, 2 Protoss. |
| `unknown_9` | `uint8_t` | Unknown byte of the game's table. |
| `broodwar_flag` | `uint8_t` | 1 for the techs Brood War added. |

### BWR_SOURCE_DAT_FLINGY

The flingy.dat rules, read once per match: one row per flingy, the object that moves units and projectiles.

`BwrDatFlingy` table at `frame->dat_flingy`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `sprite` | `uint16_t` | Row of `DatSprites` the flingy shows. |
| `top_speed` | `uint32_t` | Top speed in 1/256 pixel per frame. |
| `acceleration` | `uint16_t` | Acceleration. |
| `halt_distance` | `uint32_t` | Distance in 1/256 pixel the flingy needs to halt. |
| `turn_radius` | `uint8_t` | Turn radius. |
| `unused` | `uint8_t` | Unknown byte of the game's table. |
| `movement_control` | `uint8_t` | How the flingy moves: 0 by its own rules, 1 partly by its weapon, 2 by its animation script. |

### BWR_SOURCE_DAT_SPRITES

The sprites.dat rules, read once per match: one row per sprite type. The health bar and select circle columns cover sprite types 130 and above only. A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.

`BwrDatSprites` table at `frame->dat_sprites`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `image` | `uint16_t` | Row of `DatImages` that is the sprite's main image. |
| `health_bar` | `uint8_t` | Length of the health bar; unknown below sprite type 130. |
| `unknown_2` | `uint8_t` | Unknown byte of the game's table. |
| `is_visible` | `uint8_t` | 1 when the sprite is drawn. |
| `select_circle_image` | `uint8_t` | Row of `DatImages` that is the select circle; unknown below sprite type 130. |
| `select_circle_offset` | `uint8_t` | Vertical offset of the select circle in pixels; unknown below sprite type 130. |

### BWR_SOURCE_DAT_IMAGES

The images.dat rules, read once per match: one row per image type.

`BwrDatImages` table at `frame->dat_images`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `gfx_turns` | `uint8_t` | Directions the image has frames for. |
| `clickable` | `uint8_t` | 1 when the image can be clicked. |
| `use_full_iscript` | `uint8_t` | 1 when the image runs its whole animation script. |
| `draw_if_cloaked` | `uint8_t` | 1 when the image is drawn while its unit is cloaked. |
| `draw_function` | `uint8_t` | Draw function, the game's id. |
| `remapping` | `uint8_t` | Remapping palette used by the draw function. |
| `iscript_id` | `uint32_t` | Id of the image's animation script. |

### BWR_SOURCE_DAT_ORDERS

The orders.dat rules, read once per match: one row per order (BWAPI Orders numbering). A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.

`BwrDatOrders` table at `frame->dat_orders`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `label` | `uint16_t` | Id of the order's name string. |
| `use_weapon_targeting` | `uint8_t` | 1 when the order targets by its weapon. |
| `unknown_2` | `uint8_t` | Unknown byte of the game's table. |
| `unknown_3` | `uint8_t` | Unknown byte of the game's table. |
| `unknown_4` | `uint8_t` | Unknown byte of the game's table. |
| `unknown_5` | `uint8_t` | Unknown byte of the game's table. |
| `interruptible` | `uint8_t` | 1 when another order may interrupt the order. |
| `unknown_7` | `uint8_t` | Unknown byte of the game's table. |
| `queueable` | `uint8_t` | 1 when the order can be queued. |
| `unknown_9` | `uint8_t` | Unknown byte of the game's table. |
| `unknown_10` | `uint8_t` | Unknown byte of the game's table. |
| `unknown_11` | `uint8_t` | Unknown byte of the game's table. |
| `unknown_12` | `uint8_t` | Unknown byte of the game's table. |
| `targeting` | `uint8_t` | Weapon the order aims; 130 none. |
| `energy` | `uint8_t` | Tech whose energy the order spends; 44 none. |
| `animation` | `uint8_t` | Animation the order plays. |
| `highlight` | `uint16_t` | Row of the game's icons the order shows. |
| `unknown_17` | `uint16_t` | Unknown word of the game's table. |
| `obscured_order` | `uint8_t` | Order a unit takes in place of this one while it is hidden. |

### BWR_SOURCE_TRIGGERS

The map's triggers, read once per match: one row per trigger of each player's trigger list, in list order. An extension; BWAPI has no trigger access. The rows are what the map defines, not what has run. Frames do not carry the trigger tables while the game's lists do not hold the map's triggers (the case in which `Players.participating` is unknown) or when a list fails its checks; a map without triggers gives empty tables. `TriggerConditions` and `TriggerActions` hold the conditions and actions of each trigger.

`BwrTriggers` table at `frame->triggers`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id 0..7 whose list holds the trigger, the player that runs it. |
| `index` | `uint16_t` | Position of the trigger in that player's list, from 0. |
| `execution_flags` | `uint32_t` | The trigger's execution flags, as the game keeps them. |
| `execute_for` | `uint32_t` | Bit `i` set: the game's execute-for byte `i` is not 0 (the players and groups the trigger runs for). |
| `current_action` | `uint8_t` | Index of the action the trigger runs next. |
| `conditions` | `uint8_t` | Conditions of the trigger, up to its first empty slot. |
| `actions` | `uint8_t` | Actions of the trigger, up to its first empty slot. |

### BWR_SOURCE_TRIGGER_CONDITIONS

The conditions of the map's triggers, read once per match, in the order of `Triggers`. An extension; BWAPI has no trigger access. Carried as `Triggers` is.

`BwrTriggerConditions` table at `frame->trigger_conditions`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id 0..7 whose list holds the trigger. |
| `trigger` | `uint16_t` | Position of the trigger in that player's list (`Triggers.index`). |
| `slot` | `uint8_t` | Position of the condition in the trigger, from 0. |
| `location` | `uint32_t` | Location the condition checks, the map's location number plus 1; 0 none. |
| `group` | `uint32_t` | Player or group the condition counts for, the game's group id. |
| `count` | `uint32_t` | Quantity the condition compares to. |
| `unit_type` | `uint16_t` | Unit type the condition counts (BWAPI UnitTypes numbering). |
| `comparison` | `uint8_t` | How the condition compares: 0 at least, 1 at most, 10 exactly. |
| `condition` | `uint8_t` | The condition's type, the game's id. |
| `extra` | `uint8_t` | The condition's extra byte; what it means depends on the condition type. |
| `flags` | `uint8_t` | The condition's flag byte as the game keeps it; bit 1 (value 2) disables it. |

### BWR_SOURCE_TRIGGER_ACTIONS

The actions of the map's triggers, read once per match, in the order of `Triggers`. An extension; BWAPI has no trigger access. Carried as `Triggers` is.

`BwrTriggerActions` table at `frame->trigger_actions`. Read once per match and shared by its frames.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id 0..7 whose list holds the trigger. |
| `trigger` | `uint16_t` | Position of the trigger in that player's list (`Triggers.index`). |
| `slot` | `uint8_t` | Position of the action in the trigger, from 0. |
| `source_location` | `uint32_t` | Location the action works on, the map's location number plus 1; 0 none. |
| `text_string` | `uint32_t` | Id of the map string the action shows; 0 none. |
| `wav_string` | `uint32_t` | Id of the map string naming the sound the action plays; 0 none. |
| `time` | `uint32_t` | Duration in milliseconds, or the action's other time value. |
| `source_group` | `uint32_t` | Player or group the action works on, the game's group id. |
| `extra` | `uint32_t` | The action's number: a quantity, a second location or group, a switch number, depending on the action. |
| `unit_type` | `uint16_t` | Unit type, or the action's other 16-bit value (BWAPI UnitTypes numbering for unit actions). |
| `action` | `uint8_t` | The action's type, the game's id. |
| `modifier` | `uint8_t` | The action's modifier byte; what it means depends on the action type. |
| `flags` | `uint8_t` | The action's flag byte as the game keeps it; bit 1 (value 2) disables it. |

### BWR_SOURCE_SLOT_PLAYERS

One row for each of the game's 12 player slots, in slot order, `id` the slot (11 the neutral player's): the `PLAYERS` row of the player a slot holds, and for a slot no player holds the type, race, name and team the game's player table keeps there and the slot's own entries of the game's player tables. The masks name slots, every slot included. A slot the game's player table maps to no place has only its `id`.

One row for each of the game's 12 player slots, in slot order, `id` the slot (11 the neutral player's): the `PLAYERS` row of the player a slot holds, and for a slot no player holds the type, race, name and team the game's player table keeps there and the slot's own entries of the game's player tables. The masks name slots, every slot included. A slot the game's player table maps to no place has only its `id`. `BwrPlayers` table at `frame->slot_players`.

| Column | Type | Meaning |
|---|---|---|
| `id` | `uint8_t` | Game player id 0..7. |
| `race` | `uint8_t` | 0 Zerg, 1 Terran, 2 Protoss; other values are the game's race byte (BWAPI Races numbering). |
| `lobby_race` | `uint8_t` | What the player chose in the lobby, before the game drew a race for Random: 0, 1, 2 as `race`, any other value not one of them; unknown when no source has it or the match start leaves more than one choice possible. |
| `minerals` | `int32_t` | Current minerals. |
| `gas` | `int32_t` | Current gas. |
| `name` | `BwrText` | Player name. Empty when unknown. |
| `player_type` | `uint8_t` | The player's type as the game's live player table holds it now (BWAPI PlayerTypes numbering): a player who left reads PlayerLeft or ComputerLeft. |
| `force` | `uint8_t` | Force 1..4; 0 none. |
| `color` | `uint8_t` | The player's color as the game's player-color table numbers it; `unit_colors` holds the palette indexes that color shades with. |
| `unit_colors` | `uint64_t` | The eight palette indexes the game shades the player's units and buildings with, the first shade in the lowest byte. |
| `supply_used_zerg` | `uint32_t` | Zerg supply used, in half units (twice the supply the game shows). |
| `supply_used_terran` | `uint32_t` | Terran supply used, in half units. |
| `supply_used_protoss` | `uint32_t` | Protoss supply used, in half units. |
| `supply_provided_zerg` | `uint32_t` | Zerg supply the player's units provide, in half units; it may pass `supply_max_zerg`. |
| `supply_provided_terran` | `uint32_t` | Terran supply the player's units provide, in half units. |
| `supply_provided_protoss` | `uint32_t` | Protoss supply the player's units provide, in half units. |
| `supply_max_zerg` | `uint32_t` | The game's Zerg supply cap, in half units. |
| `supply_max_terran` | `uint32_t` | The game's Terran supply cap, in half units. |
| `supply_max_protoss` | `uint32_t` | The game's Protoss supply cap, in half units. |
| `start_x` | `int16_t` | Start location x in build tiles: the top-left tile of the start resource depot, which may lie off the map; unknown when the player has none. |
| `start_y` | `int16_t` | Start location y in build tiles. |
| `victory` | `uint8_t` | Raw victory status byte: 3 victory; 1, 2, 4 and 6 defeat (as BWAPI reads it, for players 0..7). |
| `left_game` | `uint8_t` | 1 when `player_type` is PlayerLeft, ComputerLeft or Neutral, as BWAPI's `leftGame` reads it. |
| `waiting` | `uint8_t` | 1 while the network game waits for this player's turn, which is late: the game does not step and shows its waiting dialog (`TimeOut`) a few seconds on. 0 outside a network match. It is a value of this game alone, not of the match: the games of one match differ in it for the frames in which one of them waits for a turn the other has. |
| `gathered_minerals` | `int32_t` | Minerals gathered this match. |
| `gathered_gas` | `int32_t` | Gas gathered this match. |
| `unit_score` | `int32_t` | The game's unit score. |
| `kill_score` | `int32_t` | The game's kill score. |
| `building_score` | `int32_t` | The game's building score. |
| `razing_score` | `int32_t` | The game's razing score. |
| `custom_score` | `int32_t` | Score the map's triggers set. |
| `units_lost` | `int32_t` | The game's count of units (buildings excluded) the player lost. |
| `buildings_lost` | `int32_t` | The game's count of buildings the player lost. |
| `factories_lost` | `int32_t` | The game's count of production buildings the player lost. |
| `units_killed` | `int32_t` | The game's count of units (buildings excluded) the player killed. |
| `buildings_razed` | `int32_t` | The game's count of buildings the player razed. |
| `factories_razed` | `int32_t` | The game's count of production buildings the player razed. |
| `allies` | `uint16_t` | Bit `p` set: allied with player `p`. |
| `participating` | `uint8_t` | BWAPI match-start participation: the player owns a unit, or a trigger whose conditions can be met gives or creates units for it. Decided on game frame 0, while the start units and trigger lists are still the match's own, and kept for the match; unknown when the reader did not read frame 0 of the match and for trigger modes it cannot read. |
| `repaired_minerals` | `int32_t` | Minerals paid for repairs this match; unknown without the in-game DLL. |
| `repaired_gas` | `int32_t` | Gas paid for repairs this match; unknown without the in-game DLL. |
| `refunded_minerals` | `int32_t` | Minerals got back from cancels this match; unknown without the in-game DLL. |
| `refunded_gas` | `int32_t` | Gas got back from cancels this match; unknown without the in-game DLL. |
| `actions` | `int32_t` | Actions the game counted for the player this match: every command it ran from the player, selections and group keys included, as it counts them for its APM display; in a replay too. A computer player gives no commands, so its count stays 0. Unknown while the game keeps no count (outside a match). |
| `effective_actions` | `int32_t` | The part of `actions` that changed something: a selection that took in a new unit, a group key or an order the game carried out. |
| `apm` | `int32_t` | The APM the game shows for the player: actions per minute of game time, weighted toward recent play (an action's weight halves about every 31 seconds of game time); unknown as `actions` or when the frame duration cannot be read. |
| `effective_apm` | `int32_t` | The same rate for `effective_actions`. |
| `units_total` | `int32_t` | The game's count of units (buildings excluded) the player has now, units in training and the start units included; a unit that dies leaves it. |
| `units_completed` | `int32_t` | The game's count of completed units (buildings excluded) the player has alive now; a unit that dies leaves it. |
| `units_produced` | `int32_t` | The game's count of units (buildings excluded) the player has completed so far, dead ones included, as the score screen's produced. |
| `buildings_total` | `int32_t` | The game's count of buildings the player has now, buildings under construction and the start buildings included; a building that is destroyed leaves it. |
| `buildings_completed` | `int32_t` | The game's count of completed buildings the player has standing now; a building that is destroyed leaves it. |
| `buildings_constructed` | `int32_t` | The game's count of buildings the player has completed so far, destroyed ones included, as the score screen's constructed. |
| `factories_total` | `int32_t` | The game's count of production buildings the player has now, production buildings under construction included; a building that is destroyed or cancelled leaves it. |
| `factories_completed` | `int32_t` | The game's count of completed production buildings the player has standing now, the town hall included; a building that is destroyed leaves it. |
| `pauses_left` | `uint8_t` | Pauses the player has left. |
| `allied_victory` | `uint16_t` | Bit `p` set: allied with player `p` with allied victory, the game's alliance value 2; `allies` holds these bits too. |
| `shared_vision` | `uint16_t` | Bit `p` set: the player shares its vision with player `p`. |
| `storm_id` | `uint8_t` | Storm id of the player's network slot, as the game's player table holds it; a player that is not a network player has the value the game put there, usually 255. |

### BWR_SOURCE_SLOT_UPGRADES

The `UPGRADES` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.

The `UPGRADES` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. `BwrUpgrades` table at `frame->slot_upgrades`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `upgrade_type` | `uint16_t` | Upgrade type (BWAPI UpgradeTypes numbering). |
| `level` | `uint8_t` | Current level. |
| `max_level` | `uint8_t` | Highest level the player can reach. |
| `in_progress` | `uint8_t` | 1 while the next level is being researched. |
| `remaining_frames` | `uint32_t` | Frames left while in progress, 0 when not; unknown when no building is seen working on it. |

### BWR_SOURCE_SLOT_TECHS

The `TECHS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.

The `TECHS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. `BwrTechs` table at `frame->slot_techs`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `tech_type` | `uint16_t` | Tech type (BWAPI TechTypes numbering). |
| `researched` | `uint8_t` | 1 when researched. |
| `available` | `uint8_t` | 1 when the player may research it. |
| `in_progress` | `uint8_t` | 1 while being researched. |
| `remaining_frames` | `uint32_t` | Frames left while in progress, 0 when not; unknown when no building is seen working on it. |

### BWR_SOURCE_SLOT_UNIT_AVAILABILITY

The `UNIT_AVAILABILITY` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.

The `UNIT_AVAILABILITY` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. `BwrUnitAvailability` table at `frame->slot_unit_availability`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `unit_type` | `uint16_t` | Unit type (BWAPI UnitTypes numbering). |
| `available` | `uint8_t` | 1 when the player may build the type. |

### BWR_SOURCE_SLOT_UNIT_COUNTS

The `UNIT_COUNTS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.

The `UNIT_COUNTS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot. `BwrUnitCounts` table at `frame->slot_unit_counts`.

| Column | Type | Meaning |
|---|---|---|
| `player` | `uint8_t` | Player id. |
| `unit_type` | `uint16_t` | Unit type (BWAPI UnitTypes numbering). |
| `all` | `uint32_t` | Units of the type the player has, incomplete ones included. |
| `completed` | `uint32_t` | Completed units of the type the player has. |
| `killed` | `uint32_t` | Units of the type the player killed. |
| `dead` | `uint32_t` | Units of the type the player lost. |

### BWR_SOURCE_INITIAL_UNITS

The units alive at the first frame of the match that the in-game DLL ran in, frame 0 unless the DLL was loaded into a running match, in the order of `Units` then; the same rows for every frame of the match. A frame of a game without the in-game DLL does not carry the source.

`BwrInitialUnits` table at `frame->initial_units`.

| Column | Type | Meaning |
|---|---|---|
| `unit` | `uint64_t` | Unit id (`Units.id`); the unit may be dead since. |
| `unit_type` | `uint16_t` | Unit type then (BWAPI UnitTypes numbering). |
| `owner` | `uint8_t` | Owning player id then. |
| `x` | `int16_t` | Center x in map pixels then. |
| `y` | `int16_t` | Center y in map pixels then. |
| `hit_points` | `int32_t` | Hit points then, in 1/256 units. |
| `resources` | `uint16_t` | Remaining minerals or gas then; 0 for non-resource types. |

### BWR_SOURCE_NET

How the match's turns travel and how long they take. The first row is the game itself, `local` 1; a relay that measures its slots adds a row for each other slot it names, in slot order. `turn_rate`, `latency`, `depth` and `depth_source` are known in every match; `link` is known with the in-game DLL, and the other columns come from the relay that carries the match's turns (a `[relay]` server in a game with code patches) and are unknown without one. Times are microseconds.

`BwrNet` table at `frame->net`.

| Column | Type | Meaning |
|---|---|---|
| `slot` | `uint8_t` | The relay slot of the row: the game's network id of the player, or of the observer slot. Unknown in the game's own row when no relay carries the match. |
| `local` | `uint8_t` | 1 in the game's own row, 0 in the row of another slot. |
| `turn_rate` | `uint32_t` | Turn rate the game was created with, as `Game.turn_rate`; 0 when the game picks it. The game's own row. |
| `latency` | `uint8_t` | Raw latency setting of the game (0 low, 1 high, 2 extra high); the game's own row. |
| `depth` | `uint32_t` | The game's own row: how many turns ahead the game sends its own turns, and so how many turns a command waits before it runs. |
| `depth_source` | `uint8_t` | Where `depth` comes from: 0 the game's own rule (its latency setting), 1 a depth the relay directed, 2 the depth this game set (`SET_NET_DEPTH` or `[relay] depth`). The game's own row. |
| `link` | `uint8_t` | The game's own row: 0 no relay carries the game's turns (none is configured, or this game cannot use it), 1 connected to the relay, 2 not connected (not reached yet, or the connection ended): the game keeps trying and a network match waits, 3 the relay refused the running match, which waits and can only be left. Unknown in the rows of other slots, and in every row when the in-game DLL is not loaded. |
| `reconnects` | `uint32_t` | The game's own row: how many times the connection to the relay was made again. |
| `in_flight` | `uint32_t` | The game's own row: turns sent to the relay that no step run holds yet. |
| `steps_run` | `uint32_t` | The game's own row: steps the match took from the relay. |
| `stalls` | `uint32_t` | The game's own row: how many times the game stood still because the relay had not given the next step. The wait for the match's first step, which waits for every player to join, is not counted; a wait in the first seconds after it, while a slower game finishes loading, is. |
| `stall_us` | `uint64_t` | The game's own row: the time of the finished waits added up. |
| `last_stall_us` | `uint32_t` | The game's own row: the length of the last finished wait; 0 if the game never waited. |
| `slack_us` | `int32_t` | The game's own row: how long before the game asked for a step it was whole at the game, for the last step. Negative when the game had to wait for it: the wait began that long before the step came. |
| `slack_min_us` | `int32_t` | The game's own row: the least `slack_us` of the match. |
| `rtt_us` | `uint32_t` | The round trip between the slot and the relay: this game's own measurement in its own row, the slot's report to the relay in the others. |
| `late_us` | `uint32_t` | How late the slot's turn was at the relay: the time from the first turn of the slot's last whole step to the slot's own, so the latest slot has the largest value and the first has 0. |
| `state` | `uint8_t` | The relay's state of the slot: 0 absent (not yet in the match), 1 in, 2 left, 3 dropped (its connection did not come back in time). |

## Commands

### `BwrCommand`

One command for `bwr_submit`, an element of its array. `kind` is a `BWR_COMMAND_*` value; each field is read only by the kinds that name it, as listed per field and per kind, and is ignored otherwise.

| Field | Type | Meaning |
|---|---|---|
| `kind` | `uint32_t` | `BWR_COMMAND_*`. |
| `flags` | `uint32_t` | `BWR_COMMAND_FLAG_*` bits. |
| `type_id` | `uint32_t` | A type, id or number of the kinds that read it. Read by `BUILD` (unit_type), `BUILD_ADDON` (unit_type), `TRAIN` (unit_type), `RESEARCH` (tech), `UPGRADE` (upgrade), `MORPH` (unit_type), `USE_TECH` (tech), `USE_TECH_POSITION` (tech), `USE_TECH_UNIT` (tech), `SEND_TEXT` (allies), `PLAY_SOUND` (sound), `SET_EXPLORED` (explored), `SET_DAT` (table_bit). |
| `slot` | `uint32_t` | A slot, group, player or column of the kinds that read it. Read by `CANCEL_TRAIN_SLOT` (slot), `GROUP_SET` (group), `GROUP_ADD` (group), `GROUP_SELECT` (group), `SET_EXPLORED` (player), `SET_DAT` (column). |
| `x` | `int32_t` | Map pixels, build tiles or a number of the kinds that read it. Read by `MOVE` (x), `ATTACK_POSITION` (x), `SET_RALLY_POSITION` (x), `BUILD` (tile_x), `LAND` (tile_x), `PATROL` (x), `UNLOAD_ALL_POSITION` (x), `RIGHT_CLICK_POSITION` (x), `USE_TECH_POSITION` (x), `PLACE_COP` (tile_x), `SET_SPEED` (delay_ms), `SET_FRAME_SKIP` (frames), `SET_SCREEN_POSITION` (x), `SET_ALLIES` (player), `SET_VISION` (player), `PING_MINIMAP` (x), `SET_REVEAL_ALL` (reveal), `SET_GUI` (enabled), `USE_CHEAT` (cheat), `SET_LOCAL_ORDERS` (enabled), `PLAY_SOUND` (volume), `SEEK_REPLAY` (frame), `SET_EXPLORED` (left), `SET_DAT` (row), `SET_PLAYER_COLOR` (player), `SET_LATENCY` (latency), `SET_TURN_RATE` (rate), `SET_NET_DEPTH` (depth), `SET_HUD_APM` (apm). |
| `y` | `int32_t` | Map pixels, build tiles or a number of the kinds that read it. Read by `MOVE` (y), `ATTACK_POSITION` (y), `SET_RALLY_POSITION` (y), `BUILD` (tile_y), `LAND` (tile_y), `PATROL` (y), `UNLOAD_ALL_POSITION` (y), `RIGHT_CLICK_POSITION` (y), `USE_TECH_POSITION` (y), `PLACE_COP` (tile_y), `SET_SCREEN_POSITION` (y), `SET_ALLIES` (alliance), `SET_VISION` (shared), `PING_MINIMAP` (y), `SET_EXPLORED` (top), `SET_DAT` (value), `SET_PLAYER_COLOR` (color), `SET_LATENCY` (silent). |
| `target` | `uint64_t` | The target unit id of the kinds that take a target, 0 for none. Read by `SMART_TARGET_UNIT` (target), `ATTACK_UNIT` (target), `SET_RALLY_UNIT` (target), `FOLLOW` (target), `GATHER` (target), `REPAIR` (target), `LOAD` (target), `UNLOAD` (target), `USE_TECH_UNIT` (target). |
| `units` | `const uint64_t*` | Acting unit ids of the frame the command is submitted against: 1..24 for an order, or none to give it to the selection; 1..12 for SELECT, SELECT_ADD and SELECT_REMOVE; none for the group kinds; 1 or more for ADD_FOG_SPRITES; ignored by the other game kinds. May be NULL when `unit_count` is 0. |
| `text` | `const char*` | NUL-terminated UTF-8 text of PRINT_TEXT, SEND_TEXT and SET_MAP; ignored by the other kinds. Read by `PRINT_TEXT` (text), `SEND_TEXT` (text), `SET_MAP` (path). |
| `unit_count` | `uint32_t` | Ids at `units`; ignored by the game kinds that read none. |
| `width` | `int32_t` | A width in build tiles of the kinds that read it. Read by `SET_EXPLORED` (width). |
| `height` | `int32_t` | A height in build tiles of the kinds that read it. Read by `SET_EXPLORED` (height). |
| `reserved` | `uint32_t` | 0. |
| `shades` | `uint64_t` | The eight shades of a player's unit color of `SET_PLAYER_COLOR`, one palette index per byte, shade 0 in the lowest byte, as `Players.unit_colors` reads them. Read by `SET_PLAYER_COLOR` (shades). |

Constructors: `bwr_command_<kind>` makes the `BwrCommand` of that kind from the fields it reads, under the names the reference gives them, and leaves every other field 0. An order takes its acting units and its `BWR_COMMAND_FLAG_*` bits, a selection kind its units. Pass the commands to `bwr_submit` with `sizeof(BwrCommand)`.

### Command flags

`BwrCommand.flags` bits.

| Name | Value | Meaning |
|---|---|---|
| `BWR_COMMAND_FLAG_QUEUED` | 1 | Adds the order after the unit's queued orders; only the kinds marked "Queues" read it, the others ignore it. |
| `BWR_COMMAND_FLAG_KEEP_SELECTION` | 2 | Does not select the named acting units first; only `UNLOAD` reads it, whose packet names the passenger it needs, the others ignore it. A command that names no units selects nothing anyway. |
| `BWR_COMMAND_FLAG_AS_GROUP` | 4 | Gives the order as to a group of units the way BWAPI's command optimizer does. An order is picked from the first named unit's type or position (`STOP` of a Reaver or Carrier, `ATTACK_POSITION` of an Infested Terran, `LIFT`); with this flag it is the order for no particular unit. `ATTACK_UNIT`, `LOAD`, `TRAIN`, `UNLOAD_ALL`, `CANCEL_MORPH` and `USE_TECH` still pick theirs from the first unit, and the "one unit" kinds, which the optimizer gives one unit at a time, ignore the flag. |

### Unit commands

`BwrCommand.kind` values of the unit commands: the orders (`MOVE` to `PLACE_COP`, numbered as this ABI lists them from 1, not in BWAPI's UnitCommandTypes order), then the selection and group kinds; 0 is no kind, so a command left all 0 is refused. Each names the fields it reads besides `units`; x/y are map pixels (0..65535) unless they say build tiles, and a field a kind does not name is ignored. "Queues" marks the kinds that read `BWR_COMMAND_FLAG_QUEUED`, "one unit" the kinds that take exactly one acting unit: the game takes a build, research or upgrade from a selection of one unit, and an addon, landing or beacon placement is made from that unit's own type and position.

An order takes 1..24 acting unit ids, which it selects before it gives the order, 12 at a time; the game sends only the change of the selection, so orders in a row to the same units send one selection. The screen selection stays as it is, and an order the player then gives through the game's interface still goes to it: the game is sent the screen selection again before that order.

With no units (`unit_count` 0) an order goes to the units the local player has selected, as an order the player gives with the keyboard or a click, and sends the order packet alone: the units are the selection the game's interface last sent, a `SELECT` or `GROUP_SELECT` before it in the same frame included, and the kind's other rules apply to them as to named ones.

The selection and group kinds are the local player's own clicks and group keys, run through the functions of the game's interface that the input runs, and send the packets that input sends, which the replay records: the selection packet, or the packet that adds or removes units when only that changed, nothing for the selection that was sent already, and one hotkey packet for a group kind. The screen selection changes in the frame the command runs; the player's selection (`PlayerSelections`) and the groups (`Groups`) change the frame after, when the game runs the packet, so a `GROUP_SELECT` in the frame of a `GROUP_SET` shows the group as it was.

Like the player's input, they make a selection of two or more units only of the local player's units the game lets share a selection (not buildings, for example); a selection of one unit may hold any unit that is not hidden. A command that would make another selection ends `FAILED` and changes nothing.

In a replay and for a player watching from an observer slot (`BWR_FRAME_FLAG_OBSERVER`), `SELECT`, `SELECT_ADD` and `SELECT_REMOVE` are the viewer's clicks: they take any player's units, two or more of them when the game lets each share a selection, and run the interface function the game's own clicks run there, which changes the screen selection (`BWR_SOURCE_SELECTION`). The group kinds end `FAILED` there, and every kind when no local player is named otherwise.

Group N is number key N, for groups 0..9; the game keeps groups 10..17 itself, of earlier selections. `BWR_SOURCE_GROUPS` reads them all.

| Name | Value | Constructor | Meaning |
|---|---|---|---|
| `BWR_COMMAND_MOVE` | 1 | `bwr_command_move(units, unit_count, x, y, flags)` | x, y. Queues. |
| `BWR_COMMAND_SMART_TARGET_UNIT` | 2 | `bwr_command_smart_target_unit(units, unit_count, target, flags)` | target; a right click on it. Queues. |
| `BWR_COMMAND_ATTACK_UNIT` | 3 | `bwr_command_attack_unit(units, unit_count, target, flags)` | target. Queues. |
| `BWR_COMMAND_ATTACK_POSITION` | 4 | `bwr_command_attack_position(units, unit_count, x, y, flags)` | x, y. Queues. |
| `BWR_COMMAND_SET_RALLY_POSITION` | 5 | `bwr_command_set_rally_position(units, unit_count, x, y, flags)` | x, y. |
| `BWR_COMMAND_BUILD` | 6 | `bwr_command_build(units, unit_count, unit_type, tile_x, tile_y, flags)` | type_id (building unit type); x, y the top-left build tile. One unit. |
| `BWR_COMMAND_BUILD_ADDON` | 7 | `bwr_command_build_addon(units, unit_count, unit_type, flags)` | type_id (addon unit type). One unit. |
| `BWR_COMMAND_TRAIN` | 8 | `bwr_command_train(units, unit_count, unit_type, flags)` | type_id (unit type). |
| `BWR_COMMAND_RESEARCH` | 9 | `bwr_command_research(units, unit_count, tech, flags)` | type_id (tech type). One unit. |
| `BWR_COMMAND_UPGRADE` | 10 | `bwr_command_upgrade(units, unit_count, upgrade, flags)` | type_id (upgrade type). One unit. |
| `BWR_COMMAND_LIFT` | 11 | `bwr_command_lift(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_LAND` | 12 | `bwr_command_land(units, unit_count, tile_x, tile_y, flags)` | x, y the top-left build tile. One unit. |
| `BWR_COMMAND_STOP` | 13 | `bwr_command_stop(units, unit_count, flags)` | No fields. Queues. |
| `BWR_COMMAND_HOLD_POSITION` | 14 | `bwr_command_hold_position(units, unit_count, flags)` | No fields. Queues. |
| `BWR_COMMAND_MORPH` | 15 | `bwr_command_morph(units, unit_count, unit_type, flags)` | type_id (unit type). |
| `BWR_COMMAND_SET_RALLY_UNIT` | 16 | `bwr_command_set_rally_unit(units, unit_count, target, flags)` | target. |
| `BWR_COMMAND_PATROL` | 17 | `bwr_command_patrol(units, unit_count, x, y, flags)` | x, y. Queues. |
| `BWR_COMMAND_FOLLOW` | 18 | `bwr_command_follow(units, unit_count, target, flags)` | target. Queues. |
| `BWR_COMMAND_GATHER` | 19 | `bwr_command_gather(units, unit_count, target, flags)` | target, a mineral field or gas building. Queues. |
| `BWR_COMMAND_RETURN_CARGO` | 20 | `bwr_command_return_cargo(units, unit_count, flags)` | No fields. Queues. |
| `BWR_COMMAND_REPAIR` | 21 | `bwr_command_repair(units, unit_count, target, flags)` | target. Queues. |
| `BWR_COMMAND_BURROW` | 22 | `bwr_command_burrow(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_UNBURROW` | 23 | `bwr_command_unburrow(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_CLOAK` | 24 | `bwr_command_cloak(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_DECLOAK` | 25 | `bwr_command_decloak(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_SIEGE` | 26 | `bwr_command_siege(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_UNSIEGE` | 27 | `bwr_command_unsiege(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_LOAD` | 28 | `bwr_command_load(units, unit_count, target, flags)` | target, the transport or Bunker to enter or the unit to take in. Queues. |
| `BWR_COMMAND_UNLOAD` | 29 | `bwr_command_unload(units, unit_count, target, flags)` | target, the passenger. |
| `BWR_COMMAND_UNLOAD_ALL` | 30 | `bwr_command_unload_all(units, unit_count, flags)` | No fields. Queues. |
| `BWR_COMMAND_UNLOAD_ALL_POSITION` | 31 | `bwr_command_unload_all_position(units, unit_count, x, y, flags)` | x, y. Queues. |
| `BWR_COMMAND_RIGHT_CLICK_POSITION` | 32 | `bwr_command_right_click_position(units, unit_count, x, y, flags)` | x, y. Queues. |
| `BWR_COMMAND_HALT_CONSTRUCTION` | 33 | `bwr_command_halt_construction(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_CANCEL_CONSTRUCTION` | 34 | `bwr_command_cancel_construction(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_CANCEL_ADDON` | 35 | `bwr_command_cancel_addon(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_CANCEL_TRAIN` | 36 | `bwr_command_cancel_train(units, unit_count, flags)` | Cancels the last unit of the training queue. |
| `BWR_COMMAND_CANCEL_TRAIN_SLOT` | 37 | `bwr_command_cancel_train_slot(units, unit_count, slot, flags)` | slot, the byte of the game's cancel-train order, 0 to 255: the training queue slot from 0, and 254 the last unit of the queue. |
| `BWR_COMMAND_CANCEL_MORPH` | 38 | `bwr_command_cancel_morph(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_CANCEL_RESEARCH` | 39 | `bwr_command_cancel_research(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_CANCEL_UPGRADE` | 40 | `bwr_command_cancel_upgrade(units, unit_count, flags)` | No fields. |
| `BWR_COMMAND_USE_TECH` | 41 | `bwr_command_use_tech(units, unit_count, tech, flags)` | type_id, a tech without a target: 0 Stim Packs, 5 Tank Siege Mode, 9 Personnel Cloaking, 10 Cloaking Field, 11 Burrowing. |
| `BWR_COMMAND_USE_TECH_POSITION` | 42 | `bwr_command_use_tech_position(units, unit_count, tech, x, y, flags)` | type_id (tech type), x, y. |
| `BWR_COMMAND_USE_TECH_UNIT` | 43 | `bwr_command_use_tech_unit(units, unit_count, tech, target, flags)` | type_id (tech type), target. Archon Warp (23) and Dark Archon Meld (28) may leave target 0 to merge the acting units. |
| `BWR_COMMAND_PLACE_COP` | 44 | `bwr_command_place_cop(units, unit_count, tile_x, tile_y, flags)` | x, y the top-left build tile. One unit. |
| `BWR_COMMAND_SELECT` | 45 | `bwr_command_select(units, unit_count)` | `units` (1..12) become the local player's selection, as a click or a selection box makes it. |
| `BWR_COMMAND_SELECT_ADD` | 46 | `bwr_command_select_add(units, unit_count)` | Adds `units` (1..12) to the selection, as a shift click does. Ends `FAILED` without a change when the selection would hold more than 12 units. |
| `BWR_COMMAND_SELECT_REMOVE` | 47 | `bwr_command_select_remove(units, unit_count)` | Takes `units` (1..12) out of the selection, as a shift click on a selected unit does; a unit that is not selected is passed over, and a command that removes nothing sends nothing. |
| `BWR_COMMAND_GROUP_SET` | 48 | `bwr_command_group_set(group)` | slot, the group 0..17; the selection becomes the group, as control and a number key make it. Names no units. |
| `BWR_COMMAND_GROUP_ADD` | 49 | `bwr_command_group_add(group)` | slot, the group 0..17; adds the selection to the group, as shift and a number key do. Names no units. |
| `BWR_COMMAND_GROUP_SELECT` | 50 | `bwr_command_group_select(group)` | slot, the group 0..17; selects the group's units the local player still owns, as its number key does. Names no units. A recall of the same group less than 500 ms after the last also centers the screen on it, as a double press does. |

### Game commands

Kinds of the commands to the game itself, after the unit kinds. Only `ADD_FOG_SPRITES` reads `units` and `unit_count`; the others ignore them. `target` is ignored, and so is `text` except in `PRINT_TEXT`, `SEND_TEXT` and `SET_MAP`, where it is UTF-8 without a NUL: a line of any length, which the game's print and chat functions take (a line may be empty), or a map file name that fits the game's 260-byte path field.

| Name | Value | Constructor | Meaning |
|---|---|---|---|
| `BWR_COMMAND_PAUSE` | 100 | `bwr_command_pause()` | Pauses the game. `Game.paused` is 1 from then on. Ends `FAILED` in a replay that plays ahead to the frame a `SEEK_REPLAY` named, as the game takes no pause there until it gets to that frame. |
| `BWR_COMMAND_RESUME` | 101 | `bwr_command_resume()` | Resumes a paused game: `Game.paused` is 0 from then on, whether a replay was stopped by its pause button, by `PAUSE` or by reaching its end. A replay that had reached its end starts again from its first frame, running, as its pause button does there. |
| `BWR_COMMAND_RESTART` | 102 | `bwr_command_restart()` | Restarts the match. Not in a network match. In a replay it plays the replay again from its first frame, as `SEEK_REPLAY` to frame 0 does, and ends `FAILED` where that does. |
| `BWR_COMMAND_LEAVE` | 103 | `bwr_command_leave()` | Leaves the match as the game's own quit does: a single player match returns to the menus, and a network match ends at its results screen, so that the game leaves the network. It runs after the other commands of its frame boundary. |
| `BWR_COMMAND_SET_SPEED` | 104 | `bwr_command_set_speed(delay_ms)` | x, the frame delay in ms for every game speed; negative restores the game's own delays. y is not used. The delays stay for the next matches until set again. |
| `BWR_COMMAND_SET_FRAME_SKIP` | 105 | `bwr_command_set_frame_skip(frames)` | x, logical frames per screen update, at least 1. |
| `BWR_COMMAND_PRINT_TEXT` | 106 | `bwr_command_print_text(text)` | text, a line shown in the game's message area. |
| `BWR_COMMAND_SEND_TEXT` | 107 | `bwr_command_send_text(text, allies)` | text, a chat line from the local player; type_id 1 sends it to allies only, 0 to everyone. A line starting with `/` is a chat command, which the game's chat runs as it does a typed one, in any match; it is not sent as chat. |
| `BWR_COMMAND_SET_SCREEN_POSITION` | 108 | `bwr_command_set_screen_position(x, y)` | x, y, the map pixels of the screen's top-left corner. Each is taken into 0 to `BwrViewport.screen_max_x` or `screen_max_y`, then down to a multiple of 8. |
| `BWR_COMMAND_SET_ALLIES` | 109 | `bwr_command_set_allies(player, alliance)` | x, a player id 0..11; y, the alliance value the local player gets toward it: 0 not allied, 1 allied, 2 allied victory, 3 sent as is (the game does not take it); the values toward other players stay. Matches only, never the local player. |
| `BWR_COMMAND_SET_VISION` | 110 | `bwr_command_set_vision(player, shared)` | x, a player id 0..11; y, 1 shares the local player's vision with it, 0 stops. In a replay and for a player watching from an observer slot it shows or hides that player's vision on the screen instead, as the game's toggle of one player does (it also ends `SET_REVEAL_ALL`); `Game.viewed_players` reads the result. A player in slot 8 or more has no vision to show there. |
| `BWR_COMMAND_PING_MINIMAP` | 111 | `bwr_command_ping_minimap(x, y)` | x, y, the map pixels of the ping. |
| `BWR_COMMAND_SET_REVEAL_ALL` | 112 | `bwr_command_set_reveal_all(reveal)` | x, 1 reveals the whole map of a replay or of a player watching from an observer slot, 0 restores its vision. Other matches refuse it. |
| `BWR_COMMAND_SET_MAP` | 113 | `bwr_command_set_map(path)` | text, the map file the next restart loads. Also runs outside a match. |
| `BWR_COMMAND_SET_GUI` | 114 | `bwr_command_set_gui(enabled)` | x, 0 stops the game's screen updates, 1 lets them run again. |
| `BWR_COMMAND_USE_CHEAT` | 115 | `bwr_command_use_cheat(cheat)` | x, one `BWR_CHEAT_*` value, toggled as typing its line in the game's chat toggles it: a held cheat is dropped, another is held, and a cheat that acts once (`SHOW_ME_THE_MONEY`, `SOMETHING_FOR_NOTHING`, `WHATS_MINE_IS_MINE`, `BREATHE_DEEP`) acts and is not held. The game holds the set, which `Game.cheat_flags` reads; the cheats of one frame boundary toggle one after another. A restart or a new match drops the held cheats but `OPHELIA` and `NOGLUES`, which the game keeps until its process ends. Single player matches only. |
| `BWR_COMMAND_SET_LOCAL_ORDERS` | 116 | `bwr_command_set_local_orders(enabled)` | x, 0 keeps the orders the local player gives through the game's interface from being sent until the match ends, 1 lets them through. Either way, until the match ends, the interface's selections change the screen selection but send no packet, and each order that passes goes after the whole screen selection, as BWAPI's command hook sends them. Chat, pause and the game's own packets always pass. |
| `BWR_COMMAND_PLAY_SOUND` | 117 | `bwr_command_play_sound(sound, volume)` | type_id, the sound id (a row of `SoundEffects`); x, the volume in percent, 0 to 100. Plays the effect as the game plays its own interface sounds. Ends `FAILED` when the game starts nothing: sound is off, or the same effect started a moment ago. |
| `BWR_COMMAND_SEEK_REPLAY` | 118 | `bwr_command_seek_replay(frame)` | x, the frame a playing replay jumps to, as a click on the game's replay timeline does; a frame past the replay's end stops at the end. A frame behind the current one makes the game build the match anew and play it up to that frame: the match counts as a new one (`match_id` increases, a BWAPI bot sees `onEnd`, then `onStart`) and the replay keeps playing from there (a replay that had reached its end plays on, one stopped with its pause button stays stopped). Ends `FAILED` outside a replay and while a `PAUSE` command holds the game, where the game's timeline does nothing; a replay stopped with its pause button seeks. |
| `BWR_COMMAND_SET_EXPLORED` | 119 | `bwr_command_set_explored(player, explored, left, top, width, height)` | slot, a player id 0..11; type_id, 1 marks tiles explored for that player, 0 marks them unexplored; x, y, the region's top-left build tile, and width, height, its size in build tiles, each 0 or more. A `width` and `height` of 0 cover the whole map, a region with one side 0 covers nothing, and a region is cut to the map. Only the player's explored bit changes, not what it sees now; the game marks the tiles in its sight explored again on its own every 100 frames. In a network game every player's game must write the same, or the games drift apart. The replay does not record the write, so the match replays without it. Ends `NOT_EXECUTED` when no player has that id and `FAILED` for a player whose slot is 8 or more, which has no tile bit. |
| `BWR_COMMAND_SET_DAT` | 120 | `bwr_command_set_dat(table_bit, column, row, value)` | type_id, the DAT table to write, as the bit number of its `BWR_SOURCE_DAT_*` source (the Sources table lists the numbers); slot, the column's order in that table, counted from 0; x, the row; y, the value. A column of 1 or 2 bytes takes `0..=255` or `0..=65535`; one of 4 bytes takes the 32 bits of y as they are. The cell is written in the game's own DAT data, the one the table is read from, and the table is read again from the next frame. A value the game takes when it makes a unit or copies into the unit then reaches only the units made afterwards, and units that exist keep theirs: cost, build time, maximum hit points and a flingy's `top_speed`. A value the game reads from the table each time it is used applies at once, to units that exist too: a weapon's damage and cooldown. The game restores every value from its own data when the next match starts, a `RESTART` included, so the change lasts one match. A network game whose players do not all write the same drifts apart without the game noticing. The replay does not record the write, so the match replays with the game's own values. Ends `FAILED` for a row the game's data does not hold or a column the game stores at another width, and `UNAVAILABLE` when the game's DAT data cannot be read. |
| `BWR_COMMAND_SET_PLAYER_COLOR` | 121 | `bwr_command_set_player_color(player, color, shades)` | x, a player id 0..11; y, the player's color byte, 0..=255, as `Players.color` reads it; shades, the eight shades of the units' color. The game draws the player's units and buildings with the new shades from the next screen update. Only this process's screen changes: the write reaches no other player's game and the replay does not record it. The game fills both values from its own data again when the next match starts. Writing the `unit_colors` and `color` another player reads gives this player that player's color. Ends `NOT_EXECUTED` when no player has that id. |
| `BWR_COMMAND_SET_LATENCY` | 122 | `bwr_command_set_latency(latency, silent)` | x, the latency setting of the game's options: 0 low, 1 high, 2 extra high; y, 1 keeps the game from saying the change in chat, 0 lets it. Network matches only: ends `FAILED` in any other game. The command goes to every game of the match in the game's command stream, and each game takes the setting at the same frame; `Game.latency` and `Net.depth` show it from then on. The replay does not record it. |
| `BWR_COMMAND_SET_TURN_RATE` | 123 | `bwr_command_set_turn_rate(rate)` | x, the turns a second the match runs, 1..24; at 24 a turn lasts one frame at the fastest game speed. Network matches only: ends `FAILED` in any other game. Goes to every game of the match as `SET_LATENCY` does; `Game.turn_rate` and `Game.turn_frames_milli` show it from the frame every game takes it. The replay does not record it. |
| `BWR_COMMAND_SET_NET_DEPTH` | 124 | `bwr_command_set_net_depth(depth)` | x, how many turns ahead this game keeps its own turns in flight in a match whose turns go through the relay, 1..15, where 1 runs a command on the next turn; 0 gives the depth back to the relay's directive or, without one, to the game's own latency. Only this game's depth changes, and only for the match it is given in. A match that does not go through the relay ends it `FAILED`. |
| `BWR_COMMAND_ADD_FOG_SPRITES` | 125 | `bwr_command_add_fog_sprites(units, unit_count)` | units, the units to leave a fog sprite of each (a row of `FogSprites`): the picture the game keeps of a building or resource that left the player's sight and draws under the fog. Here it is a copy of the unit's pictures as they are now, whether the player ever saw the unit or not, and the game removes it when the place comes into sight, as it does its own. A unit the screen shows now, one without a picture, and one the game keeps a fog sprite of at its place already are passed over. Only this game's screen changes: nothing is sent, the tiles stay unexplored, and what the players' games share stays as it is. Ends `NOT_EXECUTED`, before any is left, when a named unit is gone, and `FAILED` at the first unit the game has no free record for; the ones before it stay. |
| `BWR_COMMAND_SET_HUD_APM` | 126 | `bwr_command_set_hud_apm(apm)` | x, the APM the local player's game HUD should show, 0 to 1000000. It rewrites the game's decaying action counter for the local player to the same rate the BWAPI server computes for `getAPM(false)`, so the HUD stays stable when `/speed` changes the frame delay. The match's action totals, the replay and the other players' counters are not changed. This is used by the BWAPI server while a client or module owns the local player; clients normally do not submit it themselves. |

### `BwrResult`

What became of a command or a request, from `bwr_result_poll` and `bwr_result_wait`.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrResult)`, set before the call; the call sets it to the bytes it wrote (see `bwr_abi_version`). |
| `state` | `uint32_t` | `BWR_RESULT_*`. |
| `id` | `uint64_t` | The command or request id. |
| `frame_hint` | `uint32_t` | A command: the game frame of the frame it was submitted against, normally the submitter's last acquired one; 0 when the result was set before the command reached the game thread, and for a request. |
| `reserved` | `uint32_t` | 0. |

### Result states

`BwrResult.state` values, of commands and requests alike; `bwr_result_message` says why one did not end `OK`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_RESULT_PENDING` | 0 | Not ended yet: a command queued for the next frame boundary, a request the game thread still runs. |
| `BWR_RESULT_OK` | 1 | A command: the game's command functions ran, and whether the order changes the game shows in later frames. A request: its effect shows in the game. |
| `BWR_RESULT_FAILED` | 2 | A command: a field the kind reads does not fit it (missing or out of range, a type the kind cannot use, an order without units while nothing fits it is selected), or the game refuses it here (cheats in a network match or replay, restart in a network match, alliances in a replay or with oneself, reveal-all outside a replay, a unit command in a replay, a map file that cannot be opened). A request: it ended without its effect. |
| `BWR_RESULT_UNAVAILABLE` | 3 | A command that nothing could execute: no match ran at the frame boundary, or not the match of the frame it was submitted against (a `LEAVE` ended the match at an earlier boundary), the queue stayed full for 250 ms (at once on the game thread outside a frame callback), or the game did not give a value the command needs. `SET_MAP` needs no match. |
| `BWR_RESULT_NOT_EXECUTED` | 4 | A command whose named unit is no longer the unit the caller saw (it died, or its slot holds a new unit), or whose named player is not in the game; no part of the command ran. |
| `BWR_RESULT_EXPIRED` | 5 | The id was issued, but its result is older than the newest 1024 command results the game keeps, or it is a request whose outcome was read or whose session closed, and more than 64 such outcomes that ended after it are kept. |

### Cheats

The game's cheats, `USE_CHEAT` values and the bits of `Game.cheat_flags`, each the cheat of the chat line its name spells in lower case with spaces (`WAR_AINT_WHAT_IT_USED_TO_BE` is `war aint what it used to be`). `SOMETHING_FOR_NOTHING`, `SHOW_ME_THE_MONEY`, `WHATS_MINE_IS_MINE` and `BREATHE_DEEP` act once and are not held.

| Name | Value | Meaning |
|---|---|---|
| `BWR_CHEAT_BLACK_SHEEP_WALL` | 1 | The whole map shows. |
| `BWR_CHEAT_OPERATION_CWAL` | 2 | Buildings, units, researches and upgrades finish fast. |
| `BWR_CHEAT_POWER_OVERWHELMING` | 4 | The player's units take no damage. |
| `BWR_CHEAT_SOMETHING_FOR_NOTHING` | 8 | Every upgrade goes up a level. |
| `BWR_CHEAT_SHOW_ME_THE_MONEY` | 16 | 10000 minerals and 10000 gas. |
| `BWR_CHEAT_GAME_OVER_MAN` | 64 | The player loses the match. |
| `BWR_CHEAT_THERE_IS_NO_COW_LEVEL` | 128 | The player wins the match. |
| `BWR_CHEAT_STAYING_ALIVE` | 256 | The match does not end in a win. |
| `BWR_CHEAT_OPHELIA` | 512 | The chat takes a mission name and goes to that mission. |
| `BWR_CHEAT_THE_GATHERING` | 2048 | Abilities cost no energy. |
| `BWR_CHEAT_MEDIEVAL_MAN` | 4096 | Every tech the player could research is had. |
| `BWR_CHEAT_MODIFY_THE_PHASE_VARIANCE` | 8192 | Every building can be built without the ones it needs. |
| `BWR_CHEAT_WAR_AINT_WHAT_IT_USED_TO_BE` | 16384 | No fog of war. |
| `BWR_CHEAT_FOOD_FOR_THOUGHT` | 131072 | Units are made past the supply the player has. |
| `BWR_CHEAT_WHATS_MINE_IS_MINE` | 262144 | 500 minerals. |
| `BWR_CHEAT_BREATHE_DEEP` | 524288 | 500 gas. |
| `BWR_CHEAT_NOGLUES` | 536870912 | The computer players cast no spells. |

## Chat

### `BwrChat`

Who a chat line from `bwr_chat_next` is of; the call writes its text to the caller's buffer.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrChat)`, set before the call; the call sets it to the bytes it wrote (see `bwr_abi_version`). |
| `kind` | `uint32_t` | `BWR_CHAT_*`; 0 when no line waits. |
| `player` | `uint32_t` | The game player number a received line came from; `UINT32_MAX` for a sent line. |

### Chat kinds

`BwrChat.kind` values; 0 is no line.

| Name | Value | Meaning |
|---|---|---|
| `BWR_CHAT_SENT` | 1 | A line the local player typed, kept instead of sent. |
| `BWR_CHAT_RECEIVED` | 2 | A line the game recorded as received. |

## Keys and mouse

### Key actions

`bwr_key` actions.

| Name | Value | Meaning |
|---|---|---|
| `BWR_KEY_PRESS` | 1 | A key press: the key goes down and comes up again. |
| `BWR_KEY_DOWN` | 2 | The key goes down. |
| `BWR_KEY_UP` | 3 | The key comes up. |
| `BWR_KEY_CHAR` | 4 | A typed character, the UTF-16 code unit `key`. |
| `BWR_KEY_SHIFT` | 256 | Or-ed into an action: shift is down for that event; with the in-game DLL, shift is up without it. |
| `BWR_KEY_CONTROL` | 512 | Or-ed into an action: control is down for that event, as for a control group (`BWR_KEY_PRESS \| BWR_KEY_CONTROL` and a digit); with the in-game DLL, control is up without it. |
| `BWR_KEY_ALT` | 1024 | Or-ed into an action: alt is down for that event; with the in-game DLL, alt is up without it. |

### Mouse actions

`bwr_mouse` actions.

| Name | Value | Meaning |
|---|---|---|
| `BWR_MOUSE_MOVE` | 1 | The pointer moves to the point. |
| `BWR_MOUSE_LEFT_DOWN` | 2 | The left button goes down at the point. |
| `BWR_MOUSE_LEFT_UP` | 3 | The left button comes up at the point. |
| `BWR_MOUSE_RIGHT_DOWN` | 4 | The right button goes down at the point. |
| `BWR_MOUSE_RIGHT_UP` | 5 | The right button comes up at the point. |
| `BWR_MOUSE_WHEEL_UP` | 6 | The wheel turns one notch away from the player at the point. |
| `BWR_MOUSE_WHEEL_DOWN` | 7 | The wheel turns one notch toward the player at the point. |
| `BWR_MOUSE_SHIFT` | 256 | Or-ed into an action: shift is down for that event, and up without it. A click adds the unit to the selection, or takes it out when it is selected; a right click queues the order. |
| `BWR_MOUSE_CONTROL` | 512 | Or-ed into an action: control is down for that event, and up without it. A click selects the units of the clicked unit's type that are on the screen. |
| `BWR_MOUSE_ALT` | 1024 | Or-ed into an action: alt is down for that event, and up without it. A click does what control does. |

### `BwrInput`

One input event of the player, as `bwr_input_callback_set` passes it. Its `kind` may be one the program's header does not list, from a newer DLL: a callback returns 0 for a kind it does not know.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The bytes of the event `bwrapi.dll` wrote: its own `sizeof(BwrInput)` (see `bwr_abi_version`). |
| `kind` | `uint8_t` | `BWR_INPUT_*`, or a kind a later DLL adds: ignore a kind you do not know and return 0 for it. |
| `button` | `uint8_t` | `BWR_BUTTON_*`; 0 for an event without a button. |
| `repeat` | `uint8_t` | 1 for a key down the keyboard repeats while the key is held. |
| `reserved` | `uint8_t` | Always 0. |
| `modifiers` | `uint32_t` | The `BWR_KEY_SHIFT`, `BWR_KEY_CONTROL` and `BWR_KEY_ALT` bits held when the message came, as `bwr_key` takes them. |
| `key` | `uint32_t` | Key events: the virtual-key code. `BWR_INPUT_CHAR`: the UTF-16 code unit. |
| `x` | `int32_t` | Mouse events: the point's x in game screen pixels, as `bwr_mouse` takes them. |
| `y` | `int32_t` | Mouse events: the point's y in game screen pixels. |
| `wheel` | `int32_t` | `BWR_INPUT_MOUSE_WHEEL`: the wheel movement, 120 for a notch, positive away from the player. `BWR_INPUT_MOUSE_HWHEEL`: the sideways movement, positive to the right. |
| `render_x` | `float` | Mouse events: the point's x in the pixels the game renders at (`Viewport.render_width`), as a `BWR_RESOLUTION_RENDER` draw list takes them, with a fraction where the window's client size and the render size differ. NaN for an event without a point and before the game's first screen update. |
| `render_y` | `float` | Mouse events: the point's y in render pixels (`Viewport.render_height`); NaN as `render_x` is. |

Called with the player's input event and the `user` value of `bwr_input_callback_set`; returns nonzero to keep the event from the game.

```c
typedef int32_t (*BwrInputCallback)(const BwrInput* event, void* user);
```

### Input kinds

`BwrInput.kind` values. A later DLL may pass a kind not in this table: a callback gives the game the events of a kind it does not know by returning 0.

| Name | Value | Meaning |
|---|---|---|
| `BWR_INPUT_KEY_DOWN` | 1 | A key went down; `key` is its virtual-key code. |
| `BWR_INPUT_KEY_UP` | 2 | A key came up; `key` is its virtual-key code. |
| `BWR_INPUT_CHAR` | 3 | A typed character; `key` is its UTF-16 code unit. |
| `BWR_INPUT_MOUSE_MOVE` | 4 | The pointer moved to (`x`, `y`). |
| `BWR_INPUT_MOUSE_DOWN` | 5 | The mouse button `button` went down at (`x`, `y`). |
| `BWR_INPUT_MOUSE_UP` | 6 | The mouse button `button` came up at (`x`, `y`). |
| `BWR_INPUT_MOUSE_DOUBLE` | 7 | The mouse button `button` went down a second time in a double click, at (`x`, `y`). |
| `BWR_INPUT_MOUSE_WHEEL` | 8 | The wheel moved by `wheel` with the pointer at (`x`, `y`). |
| `BWR_INPUT_MOUSE_HWHEEL` | 9 | The sideways wheel moved by `wheel`, positive to the right, with the pointer at (`x`, `y`). |
| `BWR_INPUT_MOUSE_LEAVE` | 10 | The pointer left the game window. It cannot be kept from the game. |
| `BWR_INPUT_FOCUS_GAINED` | 11 | The game window got the keyboard focus. It cannot be kept from the game. |
| `BWR_INPUT_FOCUS_LOST` | 12 | The game window lost the keyboard focus; the keys held then come up without a `KEY_UP`. It cannot be kept from the game. |
| `BWR_INPUT_IME_START` | 13 | The IME began composing a string. |
| `BWR_INPUT_IME_UPDATE` | 14 | The string being composed changed; `bwr_input_text` reads it. |
| `BWR_INPUT_IME_RESULT` | 15 | The player committed a string; `bwr_input_text` reads it. |
| `BWR_INPUT_IME_END` | 16 | The IME ended composing. |

### Mouse buttons

`BwrInput.button` values.

| Name | Value | Meaning |
|---|---|---|
| `BWR_BUTTON_LEFT` | 1 | The left button. |
| `BWR_BUTTON_RIGHT` | 2 | The right button. |
| `BWR_BUTTON_MIDDLE` | 3 | The middle button. |
| `BWR_BUTTON_X1` | 4 | The first extra button. |
| `BWR_BUTTON_X2` | 5 | The second extra button. |

### Capture flags

`bwr_input_capture` flags, a bit each, OR them to give several.

| Name | Value | Meaning |
|---|---|---|
| `BWR_CAPTURE_FLAG_KEYBOARD` | 1 | Every key, character and IME event goes to the session's queue and not to the game, but the release of a key that went down to the game. |
| `BWR_CAPTURE_FLAG_MOUSE` | 2 | Every mouse event goes to the queue and not to the game, but the release of a button that went down to the game. |
| `BWR_CAPTURE_FLAG_WATCH` | 4 | The events the capture does not take go to the queue too, and on to the game. |

## Drawing

### `BwrShape`

One shape of `BwrDrawList`: BWAPI's shape, with its corners, radii and third triangle corner in `x1`..`extra2` as BWAPI keeps them, its color, and for text the size and the UTF-8 bytes `data_offset .. data_offset + data_len` of the list's text. Shapes are drawn as BWAPI draws them, pixel for pixel on the game screen; text characters up to U+00FF use the game's bitmap fonts and the others the game's TrueType font, which draws all of them while the bitmap fonts cannot be read. An image shape copies the bytes `data_offset .. data_offset + data_len` of the list's `pixels`, `extra1` by `extra2` pixels of 4 bytes R, G, B, A in memory order, top row first (`data_len` is `extra1 * extra2 * 4`), into the rectangle from (`x1`, `y1`) up to but not including (`x2`, `y2`): a rectangle of another size takes the nearest source pixel of each of its pixels, a pixel with alpha 0 is skipped and every other pixel replaces the screen pixel as it is, and a rectangle of no width or height draws nothing; a pixel with an alpha between lies over the pixels the list drew before it. A sprite draws an image of `bwr_image_set` or `bwr_image_share` with the game's renderer, smoothed when its rectangle is of another size, above the shapes drawn pixel for pixel and below the characters in the TrueType font.

In a list of `BWR_RESOLUTION_RENDER` the game's renderer draws every shape at the resolution the game renders in, in the list's order, each blended over what lies below it by the alpha of its color or pixels: boxes with corners rounded by `radius`, triangles, circles, ellipses, dots and lines with smoothed edges, edges faded over `feather` pixels, outlines and lines `stroke` pixels wide, and images and sprites smoothed, a shrunk one without shimmer. The columns from `slice` on shape them further: a fill or outline that fades from `color` to `color2`, a dashed line or outline, a circle or ellipse cut to an arc or a pie slice, a box, image or sprite turned by `rotation`, and an image or sprite stretched by its middle only. Text in the game's fonts (`font` 0) is drawn in the game's TrueType font for every character, above every other shape of every list, whatever its place in its list; `BWR_SHAPE_CLIP` and `BWR_SHAPE_OPACITY` before it in its list still cut and fade it. A game whose Direct3D 11 device cannot be used draws the same shapes from rectangles of the game's renderer: without rounded corners, faded or smoothed edges, dashes or round arc ends, and with each color fade blended between the corners of its rectangles.

A text shape whose `font` is a font of `bwr_font_set` is drawn in that font by the game's renderer, in a list of either resolution, in its list's order like the other shapes the renderer draws: a later shape covers it, `CLIP` and `OPACITY` act on it, and `rotation` turns it around (`x1`, `y1`). Its glyphs are rasterized at the size they take on the screen, sharp at any resolution (a glyph above 256 pixels from a smaller bitmap whose edge stays sharp); a character the font lacks is drawn in an installed font that has it, and the color codes switch its color as in the game's text (its first color is that of a text in the game's fonts). Newlines start a line, a tab is four spaces wide, and the codes that align the game's text are left out: the columns from `font` on give it an outline, a shadow, its alignment around (`x1`, `y1`), the width its lines wrap at, the room between its lines and characters and the most lines it shows. A game whose Direct3D 11 device cannot be used draws the same glyphs from textures of the game's renderer. A font the session has not set draws nothing. Glyphs seen for the first time are rasterized beside the game's thread: a text shows, whole, from the screen update after they are ready, a few milliseconds as a rule. Characters are laid out one by one, each with its own glyph, kerned by the font's kerning pairs: there are no ligatures, joined or combined characters, right-to-left lines or reordered scripts.

A list of `BWR_RESOLUTION_GAME` draws its shapes as BWAPI does and ignores the columns after `data_len` but for its sprites and its text in fonts, which take them as in a `RENDER` list; `CLIP` and `OPACITY` act on those only. Its other shapes take the motion columns (`key` to `spin`) in whole pixels of the game screen, without turning.

The columns from `anchor_x` on that a shape does not read are 0: the columns of other kinds (`image` and `source_*` but in a sprite, `font` but in a text), the columns of a text in a font while `font` is 0, `anchor_*` but in `BWR_COORDINATES_MAP_ANCHOR`, the columns of a target the shape is not placed on, and `duration` to `enter_y` without a `key`. `bwr_draw` refuses a shape with another value there, as a later minor version may give such a column a meaning. A column a `BWR_RESOLUTION_GAME` list passes over (see above) is not held to 0, as the same shape reads it once it is placed or drawn on another layer.

Lengths count the list's pixels. `radius`, the radii and `slice` grow with the map's zoom for `BWR_COORDINATES_MAP` as the coordinates do; `stroke`, `feather`, `dash`, `gap`, a font's size and the lengths of text in a font keep their size on the screen. Angles are degrees, clockwise on the screen.

A shape with a `target` is placed on it instead of in its `coordinates`, which are not read: a unit or building, a part of the game's console, a control of a menu screen, the minimap's map or the whole screen. The in-game DLL works out the target's rectangle at every screen update, so the shape follows it without a new list. The shape's first point (`x1`, `y1`, a circle's center, a text's place) is measured in the list's pixels from the point `target_x`, `target_y` of the rectangle (shares of its width and height from its top left: 0.5, 0.5 its middle, 0.5, 1 its bottom middle, and below 0 or above 1 outside it). Its other points (`x2`, `y2`, a triangle's third corner) are measured from that point moved `span_x`, `span_y` of the rectangle further, and a circle's or ellipse's radii grow by that much: a bar from (0, 1) with a span of (1, 0) is as wide as the unit, a sprite from (0, 0) with a span of (1, 1) covers the minimap. Lengths keep their size on the screen. A shape on a target that does not show is not drawn: a unit that died, is carried, is inside a building or is out of the player's sight (a replay or an observer sees every unit), a console part or control whose screen is not open. A unit wholly off the screen is not drawn either, unless `target_edge` keeps it at the screen's edge. A placed shape, and a shape of another `layer`, of a `BWR_RESOLUTION_GAME` list is drawn by the game's renderer as the shapes of a `RENDER` list are, in the list's pixels.

`layer` puts a shape among the game's own drawing: over the console (the default), over the terrain and under every unit, over every unit, over the world and under the console, over the cursor, or just under or just over the unit it is placed on. Shapes on the world (`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`) are drawn on the game's world before its fog of war and its console go over it, so the fog darkens them and the console covers them. The game draws its ground and air units in one layer in one order, so no layer lies between the two; and it draws the console's contents and the game menu in one layer, so none lies between those.

A shape with a `key` moves: the in-game DLL draws every screen update between the lists a session sends, so a program sends where its shapes go and need not send a list at every update. When a list holds a key the session's last list held, the shape goes from where it shows at that update to where the new list puts it over `duration` milliseconds, after `delay`, as `ease` says: its points and lengths, `anchor_x`, `anchor_y`, `slice`, `dash`, `gap`, the outline and shadow of text, `source_*`, the angles, `target_x`, `target_y`, `span_x`, `span_y`, the `backdrop_*` columns and its colors (as alpha-weighted RGBA; the indices of a `PALETTE` list change at once). `rotation`, `angle` and `arc_start` turn the short way round; `arc_sweep` goes from its number to the new one. Its other columns take their new values at once, and a list that puts a key where it goes already leaves its motion as it is, so a list sent again at every update costs no motion. A key whose shape has another kind, `coordinates`, target, image, font or text comes in anew while the shape it had goes away: a text that changes fades over the old one. A key the last list did not hold comes in from the `enter_*` columns (moved, sized around its middle and with its alpha multiplied by `enter_alpha`), and a key the new list leaves out goes away to them, drawn where it stood among the shapes until it is gone; a key that comes back while it goes away comes back from where it shows, and a key goes away as one shape however often it came and went. An `OPACITY` shape's motion acts on the shapes after it: they fade and move with it, and when its key goes away the shapes after it that the new list leaves out (every shape without a key among them) go with it, so a panel comes and goes whole with a key on its `OPACITY` shape only. A new list that comes while shapes move takes them on from where they show. Text in a font, its color and its place move; its size does not. The `pulse_*` columns, `wave` and `spin` repeat over whatever the shape is doing, counted from when its key came in or, without a key, from the session's first list. The motion runs on the screen's clock, while the game is paused too. Keys are the session's own; a key that a list holds twice moves its first shape only. A shape at rest costs nothing more than one without a key.

A box, circle or ellipse with a `backdrop_blur` is glass: the game's screen under it, blurred, is drawn under its color, which tints it (a `color` of low alpha leaves the blur clear). The screen under glass is the game's world as this screen update shows it, its units and fog of war included, taken when the game has drawn it and before it draws its console, its menus and the lists' shapes: glass over the console or a menu blurs the world behind them, not them, and no shape of any list is in it. Glass on the world (`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`) draws its color alone: the game is drawing the world there still. Glass needs `BWR_CAP_COMPOSER` and draws its color alone without it, and while the game does not draw it (a minimized window) the composer draws its color alone after a few screen updates and waits for it again a while later.

An element of `BwrDrawList.shapes`, whose `shape_size` is its size.

| Field | Type | Meaning |
|---|---|---|
| `kind` | `uint8_t` | `BWR_SHAPE_*`. |
| `coordinates` | `uint8_t` | `BWR_COORDINATES_*`. |
| `solid` | `uint8_t` | 1 fills a box, triangle, circle or ellipse; 0 draws its outline. 0 or 1. |
| `text_size` | `uint8_t` | Text size, 0 small .. 3 huge. |
| `x1` | `int32_t` | First corner, center or position x. |
| `y1` | `int32_t` | First corner, center or position y. |
| `x2` | `int32_t` | Second corner x of a box, triangle or line. |
| `y2` | `int32_t` | Second corner y of a box, triangle or line. |
| `extra1` | `int32_t` | Third triangle corner x, or the x radius of a circle or ellipse. |
| `extra2` | `int32_t` | Third triangle corner y, or the y radius of an ellipse. |
| `color` | `uint32_t` | Color, as the list's `colors` says. |
| `data_offset` | `uint32_t` | First byte of a text shape's UTF-8 in the list's `text`, or of an image shape's pixels in the list's `pixels`. |
| `data_len` | `uint32_t` | Bytes of a text shape's UTF-8, or of an image shape's pixels. |
| `anchor_x` | `int32_t` | `BWR_COORDINATES_MAP_ANCHOR`: the map pixel x the shape's coordinates are measured from. |
| `anchor_y` | `int32_t` | `BWR_COORDINATES_MAP_ANCHOR`: the map pixel y. |
| `image` | `uint32_t` | The image a sprite draws, a number of `bwr_image_set` (1 on); a sprite of 0, or of an image the session has not set, draws nothing. |
| `source_x` | `int32_t` | Left edge of the part of the image a sprite draws, in the image's pixels. |
| `source_y` | `int32_t` | Top edge of that part. |
| `source_width` | `int32_t` | Width of that part; with a `source_height` of 0 too, the sprite draws the whole image. |
| `source_height` | `int32_t` | Height of that part. |
| `slice` | `int32_t` | Image or sprite: the band along each edge of the image (or its `source_*` part), in the image's pixels, that keeps its size while the middle stretches to fill the rectangle: a frame or a speech bubble. The band is drawn one list pixel to an image pixel, and shrinks with a rectangle less than twice its width. 0 stretches the whole image. |
| `rotation` | `float` | Box, image or sprite: the angle the rectangle is turned by around its middle, in degrees clockwise; 0 is upright. |
| `stroke` | `int32_t` | The width of a line and of the outline of a box, triangle, circle or ellipse, in pixels inside the edge; 0 is 1. |
| `radius` | `int32_t` | The radius of a box's rounded corners, in pixels as a circle's radius is; 0 keeps them square. |
| `feather` | `int32_t` | The width in pixels over which the edge of a box, circle or ellipse fades out, as for a shadow; 0 smooths the edge over one pixel. |
| `color2` | `uint32_t` | Box, triangle, circle, ellipse or line: the color the fill or outline fades to, as the list's `colors` says, from `color` on the side `angle` points away from; 0 draws in `color` alone (for a fade to transparent take `color` with alpha 0, which is not 0). |
| `angle` | `float` | The direction `color` fades to `color2` along, over the whole shape: 0 from left to right, 90 from top to bottom; it turns with the shape's `rotation`. |
| `dash` | `int32_t` | Line or outline: the length of each dash, in pixels along it; 0 draws it whole. The dashes are spread evenly: around a closed outline the pattern fits a whole number of times, and a line or arc starts and ends on a dash. |
| `gap` | `int32_t` | The length between two dashes, in pixels; 0 with a `dash` above 0 is as long as `dash`. |
| `arc_start` | `float` | Circle or ellipse with an `arc_sweep`: where the arc starts, in degrees clockwise from the top; an ellipse measures it on the circle it is stretched from. |
| `arc_sweep` | `float` | Circle or ellipse: how far the arc reaches from `arc_start`, in degrees clockwise (counterclockwise below 0). A filled one is a pie slice, an outline an arc with round ends. 0, 360 and beyond draw the whole shape. |
| `font` | `uint32_t` | Text: the font of `bwr_font_set` the text is drawn in; 0 draws it in the game's fonts of `text_size`, which take none of the columns after this one. |
| `outline` | `int32_t` | Text in a font: the width of the outline around each glyph, in pixels outside its edge; 0 draws none. An outline or shadow that reaches beyond 30 pixels of a glyph's bitmap (rasterized at its size, at most 256 pixels high) is drawn around a smaller bitmap of the glyph, magnified, so its shape follows the glyph less closely; one that would need a bitmap of the glyph below 4 pixels high is cut to what that bitmap holds. |
| `outline_color` | `uint32_t` | Text in a font: the outline's color, as the list's `colors` says. |
| `shadow_x` | `int32_t` | Text in a font: how far right of the text its shadow lies, in pixels. |
| `shadow_y` | `int32_t` | Text in a font: how far below the text its shadow lies, in pixels. |
| `shadow_blur` | `int32_t` | Text in a font: the width in pixels over which the shadow's edge fades out, as `feather` fades a box; 0 keeps it sharp. |
| `shadow_color` | `uint32_t` | Text in a font: the shadow's color, as the list's `colors` says; 0 draws no shadow. The shadow has the shape of the text with its outline, below both. |
| `wrap_width` | `int32_t` | Text in a font: the width its lines wrap at, in pixels. A line breaks after a space or a hyphen, before or after an ideograph or kana, and between the characters of a word wider than it; 0 breaks lines at newlines only. |
| `line_gap` | `int32_t` | Text in a font: the pixels added between two lines; below 0 takes some away. |
| `letter_gap` | `int32_t` | Text in a font: the pixels added after each character; below 0 takes some away. |
| `align` | `uint8_t` | Text in a font: `BWR_ALIGN_*`, which point of each line lies at `x1`. |
| `valign` | `uint8_t` | Text in a font: `BWR_VALIGN_*`, which point of the lines lies at `y1`. |
| `max_lines` | `uint16_t` | Text in a font: the most lines drawn; a text with more ends its last line in an ellipsis (U+2026), cut to fit `wrap_width`. 0 draws all of them. |
| `target` | `uint8_t` | `BWR_TARGET_*`: what the shape is placed on; `NONE` places it in its `coordinates`. |
| `target_box` | `uint8_t` | `BWR_TARGET_BOX_*`: the rectangle of a unit the shape is placed on. |
| `layer` | `uint8_t` | `BWR_LAYER_*`: where among the game's own drawing the shape is drawn. |
| `target_edge` | `uint8_t` | `BWR_TARGET_EDGE_*` bits: a shape on a target off the screen kept at its edge. |
| `target_id` | `uint64_t` | The target: a unit's id (`BwrUnits.id`), one `BWR_PART_*` bit of a part, or a control's id (0 for its screen itself). |
| `target_x` | `float` | The point of the target's rectangle the shape starts at, a share of its width from its left; on `MINIMAP` a map pixel x. |
| `target_y` | `float` | The share of the rectangle's height from its top; on `MINIMAP` a map pixel y. |
| `span_x` | `float` | How much further than (`target_x`, `target_y`) the shape's other points start, a share of the rectangle's width; on `MINIMAP` in map pixels. |
| `span_y` | `float` | How much further down, a share of the rectangle's height; on `MINIMAP` in map pixels. |
| `target_name_offset` | `uint32_t` | `CONTROL`: the first byte of the name of the control's screen (as `bwr_menu_read` names it, any case) in the list's `text`. |
| `target_name_len` | `uint32_t` | `CONTROL`: the bytes of that name. |
| `key` | `uint32_t` | The shape's number among the shapes of its session's lists, which carries its motion from one list to the next; 0 has none: the shape shows as its list puts it. |
| `duration` | `uint16_t` | Milliseconds a keyed shape takes to move from where it shows to where a new list puts it, to come in and to go away; 0 moves at once. |
| `delay` | `uint16_t` | Milliseconds before that motion starts. |
| `ease` | `uint8_t` | `BWR_EASE_*`: how the motion speeds up and slows down. |
| `enter_alpha` | `uint8_t` | The alpha a keyed shape comes in from and goes away to, multiplying its own: 0 fades it in and out, 255 shows it at once. |
| `enter_scale` | `int8_t` | The size a keyed shape comes in from and goes away to, in percent more than its own around its middle: -100 grows it from a point. -100 or more. |
| `wave` | `uint8_t` | `BWR_WAVE_*`: how a repeating shape goes to its far state and back in each `pulse_period`. |
| `enter_x` | `int16_t` | How far right of its place a keyed shape comes in from and goes away to, in pixels. |
| `enter_y` | `int16_t` | How far below its place it comes in from and goes away to. |
| `pulse_period` | `uint16_t` | Milliseconds of one repeat of the shape's far state; 0 does not repeat. |
| `pulse_phase` | `uint16_t` | Milliseconds into the first repeat the shape starts at: shapes of one period and other phases take turns. |
| `pulse_count` | `uint16_t` | Repeats before the shape rests; 0 repeats while it shows. |
| `pulse_x` | `int16_t` | How far right the far state lies, in pixels. |
| `pulse_y` | `int16_t` | How far below the far state lies. |
| `pulse_scale` | `int8_t` | The far state's size, in percent more than the shape's around its middle. -100 or more. |
| `pulse_fade` | `uint8_t` | How much of its alpha the shape loses in the far state: 255 blinks it out. |
| `pulse_color` | `uint32_t` | The color the shape takes in the far state, as the list's `colors` says; 0 keeps its colors. |
| `spin` | `float` | Degrees a second the shape turns clockwise while it shows: a box, image, sprite or text around its middle or its point, a circle's or ellipse's arc around its center. |
| `backdrop_blur` | `uint16_t` | Box, circle or ellipse: the game's screen under the shape, blurred over about this many pixels, is drawn under its color, which tints it; 0 draws none. |
| `backdrop_darken` | `uint8_t` | How much the blurred screen is darkened: 255 to black. |
| `backdrop_desaturate` | `uint8_t` | How much the blurred screen loses its colors: 255 to gray. |

### Shape kinds

`BwrShape.kind` values, BWAPI's shape types.

| Name | Value | Meaning |
|---|---|---|
| `BWR_SHAPE_TEXT` | 1 | Text at (`x1`, `y1`). |
| `BWR_SHAPE_BOX` | 2 | Rectangle from (`x1`, `y1`) to (`x2`, `y2`). |
| `BWR_SHAPE_TRIANGLE` | 3 | Corners (`x1`, `y1`), (`x2`, `y2`), (`extra1`, `extra2`). |
| `BWR_SHAPE_CIRCLE` | 4 | Center (`x1`, `y1`), radius `extra1`. |
| `BWR_SHAPE_ELLIPSE` | 5 | Center (`x1`, `y1`), radii `extra1` (x) and `extra2` (y). |
| `BWR_SHAPE_DOT` | 6 | One pixel at (`x1`, `y1`). |
| `BWR_SHAPE_LINE` | 7 | From (`x1`, `y1`) to (`x2`, `y2`). |
| `BWR_SHAPE_IMAGE` | 8 | The `extra1` by `extra2` RGBA pixels at `data_offset` of the list's `pixels`, drawn into the rectangle from (`x1`, `y1`) to (`x2`, `y2`). |
| `BWR_SHAPE_SPRITE` | 9 | The image `image` of `bwr_image_set`, or its `source_*` rectangle, drawn into the rectangle from (`x1`, `y1`) to (`x2`, `y2`) and multiplied by `color`. |
| `BWR_SHAPE_CLIP` | 10 | Draws nothing; the shapes after it in its list are cut to the rectangle from (`x1`, `y1`) to (`x2`, `y2`) in its `coordinates`, until the next `CLIP` takes its place or the list ends. A rectangle of no width or height cuts nothing. |
| `BWR_SHAPE_OPACITY` | 11 | Draws nothing; the alpha of the shapes after it in its list is multiplied by the alpha byte of `color` (its fourth byte, whatever the list's `colors`), until the next `OPACITY` takes its place or the list ends. 255 multiplies by 1. |

### Coordinates

`BwrShape.coordinates` values: BWAPI's coordinate types and the map anchor. The pixels of `SCREEN`, `MOUSE` and `MAP_ANCHOR` are those of the list's `resolution`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_COORDINATES_SCREEN` | 1 | Pixels from the top-left of the game screen. |
| `BWR_COORDINATES_MAP` | 2 | Map pixels, placed and scaled as the game screen shows the map. |
| `BWR_COORDINATES_MOUSE` | 3 | Pixels from the cursor. |
| `BWR_COORDINATES_MAP_ANCHOR` | 4 | Pixels from where the game screen shows the map pixel (`anchor_x`, `anchor_y`): a shape that stays on its place of the map and keeps its size on the screen. |

### `BwrDrawList`

The shapes `bwr_draw` draws, in drawing order, their text, what their colors hold, and for RGBA colors the color of each text color code (BWAPI's Text codes).

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrDrawList)` (see `bwr_abi_version`). |
| `count` | `uint32_t` | Shapes at `shapes`. |
| `shapes` | `const BwrShape*` | The shapes, in drawing order, `shape_size` bytes apart. |
| `text` | `const char*` | UTF-8 bytes the text shapes point into; need not be NUL-terminated. |
| `pixels` | `const uint8_t*` | RGBA pixel bytes the image shapes point into, whatever `colors` is. |
| `shape_size` | `uint32_t` | The caller's `sizeof(BwrShape)` (see `bwr_abi_version`). |
| `text_bytes` | `uint32_t` | Bytes at `text`. |
| `pixel_bytes` | `uint32_t` | Bytes at `pixels`. |
| `colors` | `uint32_t` | `BWR_COLORS_*`. |
| `text_colors` | `uint32_t[32]` | RGBA colors: the RGBA of each text color code, 0 for the color the game gives the code; the glyph pixels of a bitmap font are shaded from it as the game shades its white text. |
| `resolution` | `uint32_t` | `BWR_RESOLUTION_*`. |
| `reserved` | `uint32_t` | 0. |

### Colors

`BwrDrawList.colors` values, what `BwrShape.color` holds.

| Name | Value | Meaning |
|---|---|---|
| `BWR_COLORS_RGBA` | 0 | Color bytes R, G, B, A in memory order, the alpha not multiplied into the colors (straight alpha). A text starts in its shape's `color`, or in the game's default text color when `color` is 0; a color code in the text switches to that code's entry of `text_colors`, or to the color the game gives the code when the entry is 0. |
| `BWR_COLORS_PALETTE` | 1 | The low byte is an index of the game's current palette, as BWAPI's colors are; text takes the game's own text colors and `text_colors` is ignored. |

### Resolutions

`BwrDrawList.resolution` values: the pixels the list's Screen, Mouse and map anchor coordinates and its lengths count.

| Name | Value | Meaning |
|---|---|---|
| `BWR_RESOLUTION_GAME` | 0 | The 480 rows of the game screen (`Viewport.screen_width` by `screen_height`), which the window stretches: BWAPI's shapes, drawn pixel for pixel as BWAPI draws them. |
| `BWR_RESOLUTION_RENDER` | 1 | The pixels the game renders the screen in (`Viewport.render_width` by `render_height`): every shape is drawn by the game's renderer at that resolution, in the list's order, each blended over what lies below it by its alpha; text in the game's fonts goes above the other shapes of every list (see `BwrShape`). |

### Screen parts

Parts of the game's screen, a bit each, OR them to give several. `bwr_ui_hide` takes them, a `BwrTint` picks what it reaches by them, and a `BWR_TARGET_PART` shape or tint names one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_PART_WORLD` | 1 | The game's own world (terrain, units, sprites, fog); what is hidden shows black. |
| `BWR_PART_HUD` | 2 | The game's own on-screen interface (console, minimap, command card, portrait, resource bar and its text). The world, the overlay and the cursor stay. The console's place stays dark unless `bwr_world_height` draws the world behind it. |
| `BWR_PART_MINIMAP` | 4 | The minimap, its black ground and its buttons; its place shows what is under it, the console frame or, with `bwr_world_height`, the world. The game still takes the clicks there as the minimap's. |
| `BWR_PART_PORTRAIT` | 8 | The selected unit's portrait. |
| `BWR_PART_UNIT_INFO` | 16 | The selected units' name, wireframe, hit points and counts in the console's middle. |
| `BWR_PART_COMMAND_CARD` | 32 | The command buttons; the console art of their slots stays. |
| `BWR_PART_MENU_BUTTON` | 64 | The console's menu button. |
| `BWR_PART_RESOURCES` | 128 | The minerals, gas and supply at the top right. |
| `BWR_PART_SCOREBOARD` | 256 | The list at the top left the game shows in some modes. |
| `BWR_PART_CHAT_INPUT` | 512 | The line a player types a message into. |
| `BWR_PART_CONSOLE_FRAME` | 1024 | The console's own art, the frame around the minimap, the unit information, the portrait and the command card, the background of the unit information and the boxes above it (the game time). |
| `BWR_PART_CURSOR` | 2048 | The game's cursor. A program that draws its own cursor in `BWR_COORDINATES_MOUSE` shapes keeps the point the game clicks at: the mouse point of the same screen update. |
| `BWR_PART_SHADOWS` | 4096 | The shadows of units and buildings. |
| `BWR_PART_SELECTION_CIRCLES` | 8192 | The circles under selected units. |
| `BWR_PART_HEALTH_BARS` | 16384 | The bars under selected units. |
| `BWR_PART_TEXT` | 32768 | The game's own text on the screen (console, resources, menus). |
| `BWR_PART_MINIMAP_TERRAIN` | 65536 | The minimap's black ground, terrain, creep, the fog and the unexplored black the game draws into the map's picture, and the lines along the map's edges. |
| `BWR_PART_MINIMAP_UNITS` | 131072 | The dots of units and buildings on the minimap, all in one picture the game redraws about once a second: their color and size are the game's. A program that draws its own dots in `BWR_TARGET_MINIMAP` shapes picks both. |
| `BWR_PART_MINIMAP_ALERTS` | 262144 | The pings and the flashes of units under attack on the minimap. |
| `BWR_PART_MINIMAP_VIEW` | 524288 | The outline of the part of the map the screen shows. |

### `BwrCursor`

The game cursor of the last screen update, from `bwr_cursor_read`: the quad the game drew, after `bwr_cursor_scale`, in render pixels (the pixels `BWR_RESOLUTION_RENDER` lists count) and in game screen pixels (the pixels `BWR_RESOLUTION_GAME` lists and `BwrViewport.mouse_x` count), each from the top left. The right and bottom edges are past the quad.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrCursor)`, set before the call; the call sets it to the bytes it wrote (see `bwr_abi_version`). |
| `drawn` | `uint32_t` | 1 when the game queued its cursor in that update; 0 when it queued none (a loading screen), and then every edge is 0. |
| `hidden` | `uint32_t` | 1 when a session's `BWR_PART_CURSOR` kept that cursor off the screen; its edges are still where the game would have drawn it. |
| `render_left` | `float` | The left edge in render pixels. |
| `render_top` | `float` | The top edge in render pixels. |
| `render_right` | `float` | The right edge in render pixels. |
| `render_bottom` | `float` | The bottom edge in render pixels. |
| `game_left` | `float` | The left edge in game screen pixels. |
| `game_top` | `float` | The top edge in game screen pixels. |
| `game_right` | `float` | The right edge in game screen pixels. |
| `game_bottom` | `float` | The bottom edge in game screen pixels. |

### `BwrTint`

One tint of `bwr_tint_set`: what the game draws on a target, multiplied by `multiply`. The target is named as a shape names the one it is placed on (`BwrShape`), and it shows or not as `bwr_target_read` finds it.

A unit (`BWR_TARGET_UNIT`) is tinted in its own pictures, every image of its sprite and its turret's, wherever it stands, and `player_color` can replace the color the game draws its owner's parts in; its shadow, selection circle and health bar stay as the game draws them. A unit the game does not draw for the player (dead, carried, inside a building, out of the player's sight) is passed over and its tint stays for its id.

Any other target is tinted in a rectangle of its own: from the point `target_x`, `target_y` of the target's rectangle over `span_x` and `span_y` (shares of the target's width and height, on `MINIMAP` map pixels), so 0, 0, 1, 1 is the whole target. Each game draw command is a run of quads; a tint reaches a quad whose centre lies in its rectangle (the right and bottom edges not inside, so rectangles that meet share no quad), a centre off the screen counting as the nearest point of the screen, when the command draws a part the tint's `parts` picks. The game draws the world as one quad over the whole screen, so a rectangle tints all of the world or none of it. A command whose quads all take the same tints is multiplied whole, in the color the game draws it with (a shadow or selection circle in its own color, the minimap's lines in their color too). A command whose quads take different tints, as one text runs over several rectangles or one wireframe over its health and shields, is multiplied quad by quad when its vertices carry their color (text and plain colored quads), and not at all otherwise. The game draws each slot of the selected units' panel, its background and its wireframe, in commands of its own, so a rectangle per slot tints one slot. A tint follows its target in the same screen update.

| Field | Type | Meaning |
|---|---|---|
| `target` | `uint8_t` | `BWR_TARGET_*` but `NONE`: what the tint is on. A `PART` is one console dialog (`MINIMAP` to `CHAT_INPUT`); the cursor is tinted by `parts`. |
| `reserved` | `uint8_t[3]` | 0. |
| `parts` | `uint32_t` | Of a rectangle: the `BWR_PART_*` bits of what the game draws that the tint reaches, OR them; 0 reaches every command. A console dialog is a place, which `target` names, and `HEALTH_BARS` take their color from their picture alone, so neither is a bit here. 0 for a unit. |
| `target_id` | `uint64_t` | The target: a unit's id (`BwrUnits.id`), one `BWR_PART_*` bit of a console dialog, or a control's id (0 for its screen itself); 0 for `MINIMAP` and `SCREEN`. |
| `target_x` | `float` | The left of the rectangle, a share of the target's width from its left; on `MINIMAP` a map pixel x. 0 for a unit. |
| `target_y` | `float` | The top of the rectangle, a share of the target's height from its top; on `MINIMAP` a map pixel y. |
| `span_x` | `float` | The width of the rectangle, a share of the target's width; on `MINIMAP` in map pixels. |
| `span_y` | `float` | The height of the rectangle, a share of the target's height; on `MINIMAP` in map pixels. |
| `target_name_offset` | `uint32_t` | `CONTROL`: the first byte of the name of the control's screen (as `bwr_menu_read` names it, any case) in the call's `text`. |
| `target_name_len` | `uint32_t` | `CONTROL`: the bytes of that name. |
| `multiply` | `float[4]` | Red, green, blue and alpha factors, each 0 or more: below 1 darkens or makes translucent, above 1 brightens; 1, 1, 1, 1 leaves the color. |
| `player_color` | `float[4]` | A unit: red, green, blue and alpha, each 0 or more, 1 the full channel, that replace the color the game draws the owner's parts in; all 0 leaves the game's. 0 for any other target. |

### Image flags

`bwr_image_set`, `bwr_image_share`, `bwr_image_game` and `bwr_picture_read` flags, a bit each, OR them to give several.

| Name | Value | Meaning |
|---|---|---|
| `BWR_IMAGE_FLAG_PREMULTIPLIED` | 1 | The color of each pixel is already multiplied by its alpha. |
| `BWR_IMAGE_FLAG_NEAREST` | 2 | Drawn into a rectangle of another size, each pixel takes the nearest pixel of the image, for pixel art; without it the image is smoothed and shrinks without shimmer. |
| `BWR_IMAGE_FLAG_TINT` | 4 | Only for the game's own pictures (`bwr_image_game`, `bwr_picture_read`), whose pixels the caller does not hold: the picture's brightness becomes how much of each pixel it covers, the brightest pixel of the picture fully, and its pixels white, so a sprite draws it wholly in its `color`, as bright as that color, where without the flag the color is multiplied into the picture's own gray. |
| `BWR_IMAGE_FLAG_SD` | 8 | Only for the game's own pictures: the picture comes from the game's SD art (a command icon of 32 pixels at most) whether the game draws SD or HD; without it `bwr_image_game` takes the art the game draws in and `bwr_picture_read` the HD art. |

### Image states

`bwr_image_state` values.

| Name | Value | Meaning |
|---|---|---|
| `BWR_IMAGE_STATE_NONE` | 0 | The session has set no image of the number. |
| `BWR_IMAGE_STATE_PENDING` | 1 | Set and not drawn yet: its texture is being made, the in-game DLL has not taken it from the session's process yet, or the game's device that opens a shared texture is not known yet. Sprites of it draw the image it replaces, or nothing. |
| `BWR_IMAGE_STATE_READY` | 2 | Sprites draw it. |
| `BWR_IMAGE_STATE_FAILED` | 3 | It cannot be drawn: the memory or the game's device could not make its texture, the device could not open the shared texture, the game's data could not give the picture of `bwr_image_game`, or the in-game DLL could not reach the pixels or the handle the session handed over. Sprites of it draw nothing. |

### Targets

`BwrShape.target` values: what a shape is placed on (see `BwrShape`).

| Name | Value | Meaning |
|---|---|---|
| `BWR_TARGET_NONE` | 0 | Nothing: the shape lies in its `coordinates`. |
| `BWR_TARGET_UNIT` | 1 | The unit or building of id `target_id`, its rectangle as `target_box` says. |
| `BWR_TARGET_PART` | 2 | The part `target_id` (one `BWR_PART_*` bit) of the game's console: `MINIMAP`, `PORTRAIT`, `UNIT_INFO`, `COMMAND_CARD`, `MENU_BUTTON`, `RESOURCES`, `SCOREBOARD` or `CHAT_INPUT` (while it shows, or while a session hides it), or `CURSOR`, the game cursor's quad. |
| `BWR_TARGET_CONTROL` | 3 | The control of id `target_id` of the menu screen named by `target_name_offset` and `target_name_len`, as `bwr_menu_read` lists them, the id read as a signed 64-bit value (-32768 to 32767); id 0 is the screen itself. |
| `BWR_TARGET_MINIMAP` | 4 | The minimap's map, the part of the minimap that shows the map, which the game shapes to the map's sides; `target_x`, `target_y`, `span_x` and `span_y` are map pixels. |
| `BWR_TARGET_SCREEN` | 5 | The whole screen the game draws. |

### Target boxes

`BwrShape.target_box` values: the rectangle of a unit.

| Name | Value | Meaning |
|---|---|---|
| `BWR_TARGET_BOX_COLLISION` | 0 | The box the unit takes on the map (its type's dimensions around its place). |
| `BWR_TARGET_BOX_PICTURE` | 1 | The pictures the game draws the unit with this screen update, turret included, with the empty margin of their frames; the collision box until they are found. |

### Target edges

`BwrShape.target_edge` bits, OR them to give several.

| Name | Value | Meaning |
|---|---|---|
| `BWR_TARGET_EDGE_KEEP` | 1 | A shape whose point lies off the screen is drawn with that point moved to the nearest place on the screen's edge and the shape moved inward until it lies on the screen (a text only by its point), and a unit wholly off the screen is drawn too: an arrow toward it. |
| `BWR_TARGET_EDGE_TURN` | 2 | A shape `KEEP` moved is turned by the direction from its point to where the point would be, 0 to the right: a box, image, sprite or text turned toward the unit. |

### Layers

`BwrShape.layer` values: where among the game's own drawing a shape is drawn, bottom to top `TERRAIN`, `UNDER_UNIT`, `OVER_UNIT`, `SPRITES`, `WORLD`, `CONSOLE`, `CURSOR`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_LAYER_CONSOLE` | 0 | Over the game screen and its console, under the cursor. |
| `BWR_LAYER_TERRAIN` | 1 | Over the terrain and the creep, under every unit, building and sprite; under the fog of war and the console. |
| `BWR_LAYER_SPRITES` | 2 | Over every unit, building and sprite; under the fog of war and the console. |
| `BWR_LAYER_WORLD` | 3 | Over the world and its fog of war, under the console and the game menu. |
| `BWR_LAYER_CURSOR` | 4 | Over the cursor and everything else. |
| `BWR_LAYER_UNDER_UNIT` | 5 | Just under the pictures of the unit the shape is placed on (`target` `UNIT`), over the shadows and the units drawn before it; not drawn until its pictures are found. |
| `BWR_LAYER_OVER_UNIT` | 6 | Just over the unit's pictures, under the units drawn after it. |

### Game images

`bwr_image_game` and `bwr_picture_read` kinds: the game's own pictures, read from its data, straight RGBA. The icons and wireframes are white and gray masks the game colors as it draws them: the sprite's `color` is multiplied into them, and with `BWR_IMAGE_FLAG_TINT` they are drawn wholly in it.

| Name | Value | Meaning |
|---|---|---|
| `BWR_GAME_IMAGE_COMMAND_ICON` | 1 | A command card icon; a unit type's icon is the one of its unit type id. |
| `BWR_GAME_IMAGE_WIREFRAME` | 2 | The wireframe of one selected unit, of its unit type id: a strip of square frames side by side, the parts to color by hit points first. |
| `BWR_GAME_IMAGE_GROUP_WIREFRAME` | 3 | The small wireframe of a unit in a selected group. |
| `BWR_GAME_IMAGE_TRANSPORT_WIREFRAME` | 4 | The wireframe of a unit inside a transport. |
| `BWR_GAME_IMAGE_UNIT` | 5 | A frame of a sprite picture without its team color: `id` is the images.dat number shifted 16 bits up, plus the frame. |

### Eases

`BwrShape.ease` values: how a keyed shape's motion goes over its `duration`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_EASE_LINEAR` | 0 | At one speed. |
| `BWR_EASE_IN` | 1 | Starts slowly and speeds up. |
| `BWR_EASE_OUT` | 2 | Starts fast and slows down to its end. |
| `BWR_EASE_IN_OUT` | 3 | Starts and ends slowly. |
| `BWR_EASE_SPRING` | 4 | Goes past its end by about a tenth and swings back to it. |

### Waves

`BwrShape.wave` values: how a repeating shape goes from its rest to its far state in each `pulse_period`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_WAVE_SINE` | 0 | Smoothly there and back. |
| `BWR_WAVE_TRIANGLE` | 1 | There and back at one speed. |
| `BWR_WAVE_SQUARE` | 2 | At rest for the first half, in the far state for the second: a blink. |
| `BWR_WAVE_SAW` | 3 | From its rest to the far state over the period, then back at once: a ripple. |

### `BwrTargetRect`

The rectangle of a target shapes are placed on at the last screen update, from `bwr_target_read`: in render pixels (the pixels `BWR_RESOLUTION_RENDER` lists count) and in game screen pixels (the pixels `BWR_RESOLUTION_GAME` lists count), each from the top left. The right and bottom edges are past the rectangle.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrTargetRect)`, set before the call; the call sets it to the bytes it wrote (see `bwr_abi_version`). |
| `shown` | `uint32_t` | 1 when the target showed in that update; 0 when it did not (a unit dead, carried, out of sight; a part or a screen not shown), and then every edge is 0. A unit off the screen shows, with edges past the screen. |
| `render_left` | `float` | The left edge in render pixels. |
| `render_top` | `float` | The top edge in render pixels. |
| `render_right` | `float` | The right edge in render pixels. |
| `render_bottom` | `float` | The bottom edge in render pixels. |
| `game_left` | `float` | The left edge in game screen pixels. |
| `game_top` | `float` | The top edge in game screen pixels. |
| `game_right` | `float` | The right edge in game screen pixels. |
| `game_bottom` | `float` | The bottom edge in game screen pixels. |

### `BwrPicture`

One picture of `bwr_picture_read`, in the order of the ids asked for.

| Field | Type | Meaning |
|---|---|---|
| `id` | `uint32_t` | The id asked for. |
| `status` | `uint32_t` | `BWR_OK`, `BWR_INVALID` when the game's data has no picture of the id (past the frames of its file), or `BWR_FAILED` when the data could not give it (a file missing or damaged, a format this build does not read, not enough memory). |
| `width` | `uint32_t` | Width in pixels; 0 when `status` is not `BWR_OK`. |
| `height` | `uint32_t` | Height in pixels; 0 when `status` is not `BWR_OK`. |
| `rgba` | `const uint8_t*` | `width * height` pixels of 4 bytes R, G, B, A, the top row first, straight alpha; NULL when `status` is not `BWR_OK`. |

### `BwrPictures`

The pictures of one `bwr_picture_read`, held until `bwr_picture_release`.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The bytes of this header `bwrapi.dll` wrote. |
| `count` | `uint32_t` | The pictures at `pictures`, one per id asked for. |
| `picture_size` | `uint32_t` | The bytes of each `BwrPicture` at `pictures`: step by it, as a later minor version may add fields at the end. |
| `reserved` | `uint32_t` | Always 0. |
| `pictures` | `const BwrPicture*` | `count` pictures of `picture_size` bytes each. |

### `BwrFont`

The font `bwr_font_set` sets.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrFont)` (see `bwr_abi_version`). |
| `source` | `uint32_t` | `BWR_FONT_SOURCE_*`: where the font's faces come from. |
| `game_font` | `uint32_t` | `BWR_FONT_SOURCE_GAME`: the game's font, 0 to 3; 0 for the other sources. |
| `pixel_size` | `float` | The font's em in pixels of the list that draws it, above 0 and at most 2048. |
| `weight` | `uint32_t` | 1 to 999: 400 regular, 700 bold; 0 is 400. The faces of the game and of its data are drawn bold from 600 on, simulated. |
| `italic` | `uint32_t` | 1 draws the font italic (simulated for the faces of the game and of its data), 0 upright. |
| `name` | `const char*` | NUL-terminated UTF-8: the family for `BWR_FONT_SOURCE_SYSTEM`, the path for `BWR_FONT_SOURCE_GAME_DATA`; NULL for `BWR_FONT_SOURCE_GAME`. |

### Font sources

`BwrFont.source` values: where a font's faces come from.

| Name | Value | Meaning |
|---|---|---|
| `BWR_FONT_SOURCE_SYSTEM` | 1 | The family installed in Windows that `name` names, in any of the languages it is named in, such as `Segoe UI`; a weight or slant the family has no face of is simulated. |
| `BWR_FONT_SOURCE_GAME` | 2 | The faces of the game's TrueType font `game_font` (0 to 3, as `BwrShape.text_size` numbers the game's fonts), read from the game's memory as it holds them now (see `bwr_game_font_read`). Each character is drawn in the face the game draws it in: a Hangul character in face 1 when face 1 has it, else in the first face of the game's order that has it, else in face 0, the face whose em `pixel_size` is; every other face is as big beside face 0 as the game draws it, which sizes its faces by the height from their ascender to their descender. |
| `BWR_FONT_SOURCE_GAME_DATA` | 3 | The first face of the font file of the game's data at the path `name` (TrueType or OpenType; case and slash direction do not matter), such as `font/<file>.ttf`. |

### `BwrGameFace`

One face of a game font, from `bwr_game_font_read`. An element of the array `bwr_game_font_read` fills, whose `row_size` is its size.

| Field | Type | Meaning |
|---|---|---|
| `face` | `uint32_t` | The face's place in the game font: 0 Latin, 1 Korean, 2 Chinese, 3 Japanese, 4 Traditional Chinese. |
| `rank` | `uint32_t` | The face's place in the order the game tries the faces in for a character, 0 first; `UINT32_MAX` for a face the order leaves out (the game still takes face 1 first for Hangul and face 0 when no face of the order has a character). |
| `bytes` | `uint32_t` | The bytes of the face's font file in the game's memory, to the end of its last table. |
| `family_bytes` | `uint32_t` | The bytes of `family`, without its NUL. |
| `family` | `const char*` | NUL-terminated UTF-8 family name of the face, from its font file's names (the US English Windows name first); empty when the file names none. The session holds it until its next `bwr_game_font_read` or `bwr_close`. |

### Text alignment

`BwrShape.align` values: which point of each line of a text in a font lies at the shape's `x1`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_ALIGN_LEFT` | 0 | The line's left end. |
| `BWR_ALIGN_CENTER` | 1 | The line's middle. |
| `BWR_ALIGN_RIGHT` | 2 | The line's right end. |

### Text vertical alignment

`BwrShape.valign` values: which point of the lines of a text in a font lies at the shape's `y1`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_VALIGN_TOP` | 0 | The top of the first line. |
| `BWR_VALIGN_MIDDLE` | 1 | The middle of all lines. |
| `BWR_VALIGN_BOTTOM` | 2 | The bottom of the last line. |
| `BWR_VALIGN_BASELINE` | 3 | The baseline of the first line. |

### Filter kinds

`bwr_filter_set` kinds.

| Name | Value | Meaning |
|---|---|---|
| `BWR_FILTER_NONE` | 0 | No filter; clears the session's filter. |
| `BWR_FILTER_TINT` | 1 | A translucent color over the whole screen: `values` are red, green, blue and alpha, each 0 to 1, and the alpha is scaled by `strength` (all four 0 or missing is opaque black). |
| `BWR_FILTER_SCANLINE` | 2 | Every second row of the window darkened, black at `strength` alpha. |
| `BWR_FILTER_VIGNETTE` | 3 | The screen darkened toward its corners, black at up to `strength` alpha. |

## Events and sounds

### `BwrEvent`

One game event, as `bwr_events_poll` writes it. What its fields hold depends on its `kind`; see the event kinds.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The bytes of the event `bwrapi.dll` wrote: its own `sizeof(BwrEvent)` (see `bwr_abi_version`). |
| `kind` | `uint32_t` | `BWR_EVENT_*`. |
| `match_id` | `uint32_t` | The match the event belongs to, as `BwrFrame.match_id` names it. |
| `game_frame` | `uint32_t` | The game frame the event was seen at. |
| `unit` | `uint64_t` | The unit the event is of; 0 for none. |
| `other_unit` | `uint64_t` | A second unit: the transport of a load or unload; 0 for none. |
| `player` | `uint32_t` | The player the event is of; `UINT32_MAX` for none. |
| `other_player` | `uint32_t` | A second player: the attacker, the former owner; `UINT32_MAX` for none. |
| `type_id` | `uint32_t` | A unit type, tech, upgrade or sound id, or a frame, as the kind says; `UINT32_MAX` for none. |
| `value` | `int32_t` | A number the kind names; 0 for none. |
| `x` | `int32_t` | Map pixel x; `INT32_MIN` for none. |
| `y` | `int32_t` | Map pixel y; `INT32_MIN` for none. |

### Event kinds

`BwrEvent.kind` values; a session follows kind `k` with bit `1 << k` of `bwr_events_subscribe`. Fields an event does not name hold their none: 0 for `unit` and `other_unit`, `UINT32_MAX` for `player`, `other_player` and `type_id`, 0 for `value` and `INT32_MIN` for `x` and `y`. A unit's event carries its `unit`, its owner in `player`, its type in `type_id` and its position in `x` and `y`. Units and players already there when a session starts to follow them, at a match's start or at its subscription, raise no event: it reads them from the tables once.

| Name | Value | Meaning |
|---|---|---|
| `BWR_EVENT_MATCH_START` | 1 | The first frame of a match; `player` the local player. |
| `BWR_EVENT_MATCH_END` | 2 | The game left the match; `type_id` the local player's last result as `Game.local_result` holds it (1 victory, 2 defeat, 0 undecided), `game_frame` the match's last frame. |
| `BWR_EVENT_PAUSE` | 3 | The game paused the match, or a replay stopped. |
| `BWR_EVENT_RESUME` | 4 | The match runs again. |
| `BWR_EVENT_PLAYER_LEFT` | 5 | `player` left the match (`Players.left_game`). |
| `BWR_EVENT_PLAYER_RESULT` | 6 | The game set `player`'s victory byte to `value` (`Players.victory`: `BWR_VICTORY_WON`, or a defeat of `BWR_VICTORY_DEFEATS`). |
| `BWR_EVENT_REPLAY_SEEK` | 7 | A replay went back from frame `value` and plays again from frame `type_id`; units and players start over as at a match's start. |
| `BWR_EVENT_UNIT_CREATE` | 10 | A unit appeared: a unit trained or hatched, a building placed, an egg, a cocoon or a unit a trigger made; `value` 1 when it came completed. |
| `BWR_EVENT_UNIT_COMPLETE` | 11 | The unit's completed flag came on (`Units.completed`). |
| `BWR_EVENT_UNIT_MORPH` | 12 | The unit changed its type to `type_id` from `value`: a larva to an egg, an egg to its unit, a building to its next form, a siege tank sieging. |
| `BWR_EVENT_UNIT_DESTROY` | 13 | The unit left the game's unit lists: it died, was cancelled or the game removed it (a drone that becomes a building takes `UNIT_MORPH` instead); `other_player` the player that attacked it last as `Units.last_attacker` held it (`UINT32_MAX` when nobody had). |
| `BWR_EVENT_UNIT_OWNER` | 14 | The unit changed its owner to `player` from `other_player` (mind control, a trigger). |
| `BWR_EVENT_UNIT_LOAD` | 15 | The unit went into `other_unit` (`Units.loaded`, `Units.transport`). |
| `BWR_EVENT_UNIT_UNLOAD` | 16 | The unit left `other_unit`. |
| `BWR_EVENT_UNIT_SHOW` | 17 | The game's screen came to draw the unit: its sprite is visible to the players whose sight the screen shows (the local player and the players that share their vision with it (`Players.shared_vision`), or in a replay and for an observer the players it shows, `Game.viewed_players`), and a cloaked or burrowed unit is one of theirs or detected by one of them; a new unit drawn raises it right after its `UNIT_CREATE`. |
| `BWR_EVENT_UNIT_HIDE` | 18 | The screen stopped drawing the unit; a unit that leaves raises `UNIT_DESTROY` alone. |
| `BWR_EVENT_NUKE_DETECT` | 19 | A Ghost began to guide a nuke; `x` and `y` the target its order named, `INT32_MIN` when the session saw no frame of that order. |
| `BWR_EVENT_TRAIN_START` | 20 | `unit` put the unit type `type_id` at the end of its build queue (`Units.train_queue_*`): a unit it trains, or the one it turns into (a larva's, a Hydralisk's or a Mutalisk's morph, carried on by its egg or cocoon). A building in the queue is no training: the building a worker goes to build, an addon and a building's next form come as `UNIT_CREATE`, `UNIT_MORPH` and `UNIT_COMPLETE` of the units they make. |
| `BWR_EVENT_TRAIN_CANCEL` | 21 | The type `type_id` left `unit`'s build queue unfinished: cancelled, a cancelled egg or cocoon, or its unit destroyed. |
| `BWR_EVENT_TRAIN_COMPLETE` | 22 | The type `type_id` left the front of `unit`'s queue finished: `unit` became the type (an egg or a cocoon hatched), a unit of the type and owner completed in the same frame, or the frames left had run out. |
| `BWR_EVENT_RESEARCH_START` | 23 | `unit` began to research the tech `type_id`. |
| `BWR_EVENT_RESEARCH_CANCEL` | 24 | `unit` stopped its research of `type_id` without the player having it. |
| `BWR_EVENT_RESEARCH_COMPLETE` | 25 | `player` has the tech `type_id` now; `unit` the unit that researched it, 0 when no unit was seen at it (a trigger gave it). |
| `BWR_EVENT_UPGRADE_START` | 26 | `unit` began to upgrade `type_id`. |
| `BWR_EVENT_UPGRADE_CANCEL` | 27 | `unit` stopped its upgrade of `type_id` without a new level. |
| `BWR_EVENT_UPGRADE_COMPLETE` | 28 | `player` reached level `value` of the upgrade `type_id`; `unit` as `RESEARCH_COMPLETE`. |
| `BWR_EVENT_UNDER_ATTACK` | 30 | The game marked the unit as attacked, as it does when it flashes the unit on the minimap and sounds the attack alert of its owner (`Units.recently_attacked` came on); `other_player` the attacker. In a match the game marks only the local player's units, when another player attacks them. |
| `BWR_EVENT_MINIMAP_PING` | 31 | A player pinged the minimap at `x`, `y`; `player` the pinging player (`UINT32_MAX` when the frame's players name no such storm id), `value` its storm id. Read from the match's recorded commands, so every player's pings come, allies' or not. |
| `BWR_EVENT_GAME_SOUND` | 32 | The game played its sound effect `type_id` (a row of `BWR_SOURCE_SOUND_EFFECTS`): its alerts, unit voices and effects; `value` the volume it asked for in percent, `unit` the unit it played at, `x` and `y` the position it named. It comes when the game calls its play function, before the rules of `bwr_sound_rule`; one the game plays outside a match, in its menus, has `match_id` 0 and `game_frame` `UINT32_MAX`. Needs `BWR_CAP_GAME_SOUNDS`. |

### Sound flags

`bwr_sound_play` flags.

| Name | Value | Meaning |
|---|---|---|
| `BWR_SOUND_FLAG_LOOP` | 1 | The voice plays from its start again when it reaches its end, until `bwr_sound_stop`. |

### Sound rules

`bwr_sound_rule` actions.

| Name | Value | Meaning |
|---|---|---|
| `BWR_SOUND_RULE_NONE` | 0 | Clears the session's rule on the sound. |
| `BWR_SOUND_RULE_MUTE` | 1 | The game plays nothing for the sound. |
| `BWR_SOUND_RULE_VOLUME` | 2 | The game plays the sound at its volume times `value`. |
| `BWR_SOUND_RULE_REPLACE` | 3 | The session's sound `sound` plays instead, at the game's volume for it times `value`. |

## Stage and lobby

### `BwrStage`

The stage the game is in, from `bwr_stage`.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrStage)`, set before the call; the call sets it to the bytes it wrote (see `bwr_abi_version`). |
| `stage` | `uint32_t` | `BWR_STAGE_*`, or `UINT32_MAX` for a stage this ABI does not name. |
| `flags` | `uint32_t` | `BWR_STAGE_FLAG_*` bits. |
| `match_id` | `uint32_t` | The match count of the in-game DLL, as `BwrFrame.match_id`; `UINT32_MAX` when the game runs none. |
| `game_mode` | `uint32_t` | The game's own main-loop state the stage is told from. |

### Stages

`BwrStage.stage` values; `UINT32_MAX` is a stage this ABI does not name, readable in `game_mode`.

| Name | Value | Meaning |
|---|---|---|
| `BWR_STAGE_STARTUP` | 0 | The game has not reached its main menu. |
| `BWR_STAGE_MENU` | 1 | The menus run: the main menu, the lobby screens and the score screen after a match. |
| `BWR_STAGE_LOADING` | 2 | A match is being loaded, or its loop has not begun. |
| `BWR_STAGE_MATCH` | 3 | A match runs, a replay included. The result dialog of a won or lost match stands over the running match, so it is `MATCH` too. |
| `BWR_STAGE_ENDING` | 4 | A match ended in victory or defeat and the game leaves it for the score screen, for a moment. Leaving a match goes from `LOADING` to `MENU` without it. |

### Stage flags

`BwrStage.flags` bits.

| Name | Value | Meaning |
|---|---|---|
| `BWR_STAGE_FLAG_IMAGES_READY` | 1 | The game loaded its animations. This comes some seconds after the main menu is up, and the menus take no request before it. |
| `BWR_STAGE_FLAG_SESSION` | 2 | A game has been created or started since the game launched: set from the moment a single player game is started or a network game is created, through the match and the menus after it. |
| `BWR_STAGE_FLAG_NETWORK` | 4 | The game is on a network: a network lobby or match. |
| `BWR_STAGE_FLAG_REPLAY` | 8 | A replay file is chosen in the create screen or being played; the game clears it when it returns to the menus. |

### Capabilities

`bwr_capabilities` bits: what this session and its game can do now. A call that needs a bit fails while the bit is 0, with the status its entry names, so a program asks for the bit instead of for how the DLL got into the game. A later DLL may set bits not in this table: a program ignores the bits it does not know.

| Name | Value | Meaning |
|---|---|---|
| `BWR_CAP_COMMANDS` | 1 | The game runs the in-game DLL of this build. Without it `bwr_submit`, the requests (`bwr_lobby_*`, `bwr_menu_press`, `bwr_menu_select`, `bwr_file_copy`, `bwr_game_save`, `bwr_config_apply`), the result calls, `bwr_mouse` and `bwr_key` with a modifier fail with `BWR_NO_DLL`. |
| `BWR_CAP_CALLBACKS` | 2 | The session is a `bwr_open_self` session in a process that runs the frame hook. Without it `bwr_frame_callback_set`, `bwr_loop_callback_set`, `bwr_input_callback_set` and `bwr_render_callback_set` fail with `BWR_UNSUPPORTED`. |
| `BWR_CAP_SCREEN` | 4 | The session can draw on the game screen and capture the player's input: the game runs the in-game DLL of this build, for a `bwr_open` session of another process too. Without it `bwr_draw`, `bwr_image_set`, `bwr_image_share`, `bwr_image_game`, `bwr_image_state`, `bwr_font_set`, `bwr_text_size`, `bwr_ui_hide`, `bwr_menu_hide`, `bwr_filter_set`, `bwr_input_capture`, `bwr_render_wait` and the calls of `SCREEN_PARTS` (`bwr_tint_set`, `bwr_cursor_*`, `bwr_target_read`, `bwr_target_unwatch`) fail with `BWR_NO_DLL`, or `BWR_UNSUPPORTED` in a process that runs no frame hook. |
| `BWR_CAP_CHAT` | 8 | The session can capture chat: a `bwr_open_self` session in a process that runs the frame hook, or a `bwr_open` session of a game that runs the in-game DLL of this build. Without it `bwr_chat_capture` fails with `BWR_UNSUPPORTED` or `BWR_NO_DLL`. |
| `BWR_CAP_EVERY_FRAME` | 16 | The in-game DLL patched the game's code (it loaded before the game's own code ran): a frame callback runs on every step of the match loop, a loop callback on the steps that advance no frame (a paused match, a paused or finished replay), once per frame time, and a match left early ends inside the game's leave call. Without it a frame callback runs on the game's write of each frame number, and once per pass of the game's loop, which may cover more than one game frame, while that write is not watched (the first frame of a match, or a page the DLL could not protect); the watch thread posts the loop callback's passes. |
| `BWR_CAP_RELAY` | 32 | The game hooked its turn functions for the relay server the `[relay]` section of `bwapi.ini` names (https://github.com/moccohello/bwrapi/blob/main/docs/BWAPI-INI.md#relay): its network matches take their turns from the relay, not from the game's own network, and wait for it while it is not reached. Needs `EVERY_FRAME`. |
| `BWR_CAP_LAN_TUNNEL` | 64 | The in-game DLL is in the relay's room (`[relay] room`, https://github.com/moccohello/bwrapi/blob/main/docs/BWAPI-INI.md#lan-tunnel): the game's LAN rooms and the datagrams of its LAN sessions go through the relay. It stays 0 while the tunnel is out of the room. |
| `BWR_CAP_SCREEN_PARTS` | 128 | Besides `SCREEN`, the game's build is one whose own screen parts the in-game DLL tells apart in the game's draw queue, for a `bwr_open` session of another process too. Without it `bwr_tint_set`, `bwr_cursor_scale`, `bwr_cursor_read`, `bwr_target_read`, `bwr_target_unwatch`, `bwr_world_height`, `bwr_unexplored_shade` and the `bwr_ui_hide` parts past `HUD` fail with `BWR_UNSUPPORTED`, and a shape placed on a `target` draws nothing. |
| `BWR_CAP_COMPOSER` | 256 | The game's Direct3D 11 device composes the shapes the game's renderer draws, with smoothed, rounded and faded edges, and opens the textures of `bwr_image_share`. It is set once the device was taken, which the first sprite, `BWR_RESOLUTION_RENDER` list or image of any session asks for at the next screen update. Without it those shapes are drawn as rectangles of the game's renderer (see `BwrShape`). |
| `BWR_CAP_EVENTS` | 512 | The in-game DLL tells game events (`bwr_events_subscribe`), for a `bwr_open` session of another process too. |
| `BWR_CAP_SOUND` | 1024 | The in-game DLL plays the sessions' sounds (`bwr_sound_set`, `bwr_sound_play`), for a `bwr_open` session too. |
| `BWR_CAP_GAME_SOUNDS` | 2048 | The in-game DLL detoured the game's sound play function at its install, which it does where the game's code takes its patches (as for `EVERY_FRAME`), so sessions follow, mute and replace the game's own sounds (`bwr_sound_rule`, the `GAME_SOUND` event). Without it those fail with `BWR_UNSUPPORTED`. |
| `BWR_CAP_PANEL_HTML` | 4096 | The in-game DLL detoured the game's Winsock sends at its install, early or late, so the HTML of `bwr_panel_html_set` goes into the pages of the game's web panels, for a `bwr_open` session of another process too. Without it `bwr_panel_html_set` fails with `BWR_UNSUPPORTED`, or `BWR_NO_DLL` while the game runs no in-game DLL. |

### `BwrStartOptions`

How `bwr_start` starts a game.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrStartOptions)` (see `bwr_abi_version`). |
| `flags` | `uint32_t` | `BWR_START_FLAG_*` bits. |
| `executable` | `const char*` | UTF-8 path of the game's executable. |
| `arguments` | `const char*` | The command line that follows the executable; NULL for `-launch`, the one a game started by a program needs, and the empty string for none. |
| `directory` | `const char*` | The working directory; NULL for the executable's folder. |
| `bwrapi` | `const char*` | The `bwrapi.dll` to load; NULL for the DLL that holds `bwr_start`. |
| `environment` | `const char*` | Variables the game gets on top of the caller's environment, a variable of the caller's of the same name (in any case) replaced: UTF-8 `NAME=value` entries, each NUL-terminated, and one more NUL after the last. NULL gives the game the caller's environment. The configuration the in-game DLL reads takes a `BWAPI_CONFIG_<SECTION>__<KEY>` variable before its file, so each game started gets its own settings this way. |

### Start flags

`BwrStartOptions.flags` bits.

| Name | Value | Meaning |
|---|---|---|
| `BWR_START_FLAG_OTHER_INSTANCES` | 1 | Before it starts the game, closes the game's single-instance event in every running process of the same executable file name, so the new game runs beside them instead of ending at once. Each started game holds the event again, so a program that starts several games sets this on every start after the first. |

### `BwrRunningGame`

One running StarCraft process: an element of the array `bwr_games` fills, whose `row_size` is its size.

| Field | Type | Meaning |
|---|---|---|
| `pid` | `uint32_t` | The process id; `bwr_open` and `bwr_inject` take it. |
| `bits` | `uint32_t` | The game's pointer width, 64 or 32; 0 when the system does not let the calling process query the game, as when the game runs at a higher privilege level. |
| `in_game_dll` | `uint32_t` | 1 when the in-game DLL of this build runs in the game with its frame hook installed, the state in which `bwr_capabilities` of a session on the game reports `BWR_CAP_COMMANDS`; otherwise 0. |
| `reserved` | `uint32_t` | Always 0. |
| `window` | `uint64_t` | The game window's `HWND`, widened to 64 bits; 0 while the game has no window yet. |

### `BwrLobbyConfig`

What `bwr_lobby_create` opens: the game, its map and the local player.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrLobbyConfig)` (see `bwr_abi_version`). |
| `mode` | `uint32_t` | `BWR_LOBBY_*`. |
| `game_type` | `uint32_t` | `BWR_GAME_TYPE_*`. Ignored when joining. |
| `game_subtype` | `uint32_t` | The game type's setting, the game's number of an entry of the list the create screen shows below the game type, as `BwrMatchConfig.game_subtype`: 1, 2 and 3 are 2, 3 and 4 teams of a team type, and in Top vs Bottom it is the number of players of the first team. 0 keeps the screen's. A setting the list does not have ends the request `BWR_RESULT_FAILED`. Ignored when joining and for a type the screen shows no list for. |
| `race` | `uint32_t` | The local player's race, BWAPI's number: 0 Zerg, 1 Terran, 2 Protoss, 6 Random. |
| `map` | `const char*` | NUL-terminated UTF-8 map path of any length, as `bwapi.ini` writes `map`: relative to the game's folder, the folder above it or the user's StarCraft folder, or absolute; a pattern with `*` picks the first match by name. A file outside the game's Maps folders is copied to the BWRAPI folder in the user's Maps folder (`Documents\StarCraft\Maps\BWRAPI`), which the game lists, and picked there, under a name whose extension its content gives (`.rep` for a replay, `.scm` or `.scx` for a map), so the extension it has does not matter. A file inside the game's Maps folders is picked as the game lists it, by its extension: `.scm` and `.scx` for maps, `.rep` for replays. A replay opens in `BWR_LOBBY_SINGLE_PLAYER`: the game type and race are not set, and `bwr_lobby_start` plays it. NULL or empty when joining. |
| `game` | `const char*` | NUL-terminated UTF-8 name of the game, at most 31 UTF-16 units, as many as the create screen's box takes: the game to join (NULL or empty joins the first the game lists), or the name a Battle.net host gives its game (NULL or empty keeps the name the create screen offers). NULL or empty for the other modes. |
| `password` | `const char*` | NUL-terminated UTF-8 password, at most 32 UTF-16 units, as many as the create screen's box takes, a Battle.net host gives its game (a game is private when it has one, so a private game needs it and a public one takes none), or the password a Battle.net joiner answers a private game with; a join of a private game without one ends `BWR_RESULT_FAILED` with "the game needs a password". NULL or empty for the other modes. |
| `visibility` | `uint32_t` | `BWR_VISIBILITY_*` of a Battle.net host's game. `BWR_VISIBILITY_PUBLIC` for the other modes. |
| `turn_rate` | `uint32_t` | The turn rate a Battle.net host's game is created with, as the create screen shows it (a number of turns per second), or `UINT32_MAX` for the dynamic rate; 0 keeps the screen's. A rate the screen does not offer ends the request `BWR_RESULT_FAILED` with the offered rates. 0 for the other modes. |

### Lobby modes

`BwrLobbyConfig.mode` values.

| Name | Value | Meaning |
|---|---|---|
| `BWR_LOBBY_SINGLE_PLAYER` | 1 | A single player game against computers. |
| `BWR_LOBBY_LAN_HOST` | 2 | Host a game on the local network. |
| `BWR_LOBBY_LAN_JOIN` | 3 | Join a game on the local network. A join the game drops with an error once in the lobby is tried again, up to three times. |
| `BWR_LOBBY_BATTLE_NET_HOST` | 4 | Host a game through the Battle.net entry of the game's connection list. |
| `BWR_LOBBY_BATTLE_NET_JOIN` | 5 | Join a game through the Battle.net entry of the game's connection list. A join the game refuses is tried again, up to three times. |

### Visibilities

`BwrLobbyConfig.visibility` values.

| Name | Value | Meaning |
|---|---|---|
| `BWR_VISIBILITY_PUBLIC` | 0 | The game is listed for every player. |
| `BWR_VISIBILITY_PRIVATE` | 1 | The game is not listed; players join it by its name. |

### Game types

`BwrLobbyConfig.game_type` values, BWAPI's game types. A type the create screen does not offer (a single-player game offers `MELEE`, `FREE_FOR_ALL` and `USE_MAP_SETTINGS`, a network game every type but `LADDER`) ends the request `BWR_RESULT_FAILED`. The types with an extra setting keep the game's default for it.

| Name | Value | Meaning |
|---|---|---|
| `BWR_GAME_TYPE_MELEE` | 2 | Every player for themselves, with the standard start. |
| `BWR_GAME_TYPE_FREE_FOR_ALL` | 3 | Every player for themselves, on the map's start. |
| `BWR_GAME_TYPE_ONE_ON_ONE` | 4 | Two players against each other. |
| `BWR_GAME_TYPE_CAPTURE_THE_FLAG` | 5 | Teams capture each other's flag. |
| `BWR_GAME_TYPE_GREED` | 6 | Teams win by gathering a set amount of resources. |
| `BWR_GAME_TYPE_SLAUGHTER` | 7 | Teams win by surviving a set time. |
| `BWR_GAME_TYPE_SUDDEN_DEATH` | 8 | A player loses with the first building lost. |
| `BWR_GAME_TYPE_LADDER` | 9 | The ladder rules. |
| `BWR_GAME_TYPE_USE_MAP_SETTINGS` | 10 | The map decides. |
| `BWR_GAME_TYPE_TEAM_MELEE` | 11 | Teams, with the standard start. |
| `BWR_GAME_TYPE_TEAM_FREE_FOR_ALL` | 12 | Teams, on the map's start. |
| `BWR_GAME_TYPE_TEAM_CAPTURE_THE_FLAG` | 13 | Teams capture each other's flag, with allies. |
| `BWR_GAME_TYPE_TOP_VS_BOTTOM` | 15 | The top half of the map plays the bottom half. |

### Races

`BwrLobbyConfig.race` and `BwrLobbySlot.race` values, BWAPI's race numbers.

| Name | Value | Meaning |
|---|---|---|
| `BWR_RACE_ZERG` | 0 | Zerg. |
| `BWR_RACE_TERRAN` | 1 | Terran. |
| `BWR_RACE_PROTOSS` | 2 | Protoss. |
| `BWR_RACE_RANDOM` | 6 | The game draws one of the three when the match starts. |

### `BwrLobbySlot`

One slot of a lobby, for `bwr_lobby_set_slot`.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrLobbySlot)` (see `bwr_abi_version`). |
| `kind` | `uint32_t` | `BWR_SLOT_HUMAN` for the local player's slot (`BwrLobby.local_slot`; slot 0 in a single player game), `BWR_SLOT_COMPUTER`, `BWR_SLOT_OPEN` (a network lobby's host only) or `BWR_SLOT_CLOSED` for the other player slots; `BWR_SLOT_OPEN` (or `BWR_SLOT_OBSERVER_OPEN`, the same there) or `BWR_SLOT_CLOSED` for an observer slot (a network lobby's host only). |
| `race` | `uint32_t` | BWAPI's race number: 0 Zerg, 1 Terran, 2 Protoss, 6 Random. An observer slot has no race and takes any of them. |

### `BwrLobby`

The slots of the game's lobby, from `bwr_lobby_read`.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrLobby)`, set before the call; the call sets it to the bytes it wrote (see `bwr_abi_version`). |
| `state` | `uint32_t` | `BWR_LOBBY_STATE_*`. |
| `kind` | `uint8_t[12]` | `BWR_SLOT_*` of each of the 12 slots: the player slots 0 to 7, then the observer slots 8 to 11 (top left, top right, bottom left, bottom right as the lobby shows them); `BWR_SLOT_NONE` while the game has no player table. |
| `race` | `uint8_t[8]` | Each player slot's race as the lobby shows it, BWAPI's number; `UINT8_MAX` for a `BWR_SLOT_NONE` slot and while the game has no player table. |
| `local_slot` | `uint8_t` | The slot the local player sits in, a player or an observer slot; `UINT8_MAX` while the game's player table names none, as in any lobby but a network lobby's; slot 0 is the local player's in a single player lobby. |
| `reserved` | `uint8_t[3]` | Always 0. |

### Slot kinds

`BwrLobbySlot.kind` and `BwrLobby.kind` values, the game's slot types.

| Name | Value | Meaning |
|---|---|---|
| `BWR_SLOT_NONE` | 0 | The slot does not exist, as the observer slots of a lobby that has none. |
| `BWR_SLOT_HUMAN` | 2 | A player in a player slot. |
| `BWR_SLOT_COMPUTER` | 5 | A computer player. |
| `BWR_SLOT_OPEN` | 6 | A player slot open for a player to join; `bwr_lobby_set_slot` opens an observer slot with it too. |
| `BWR_SLOT_CLOSED` | 8 | Closed. |
| `BWR_SLOT_OBSERVER` | 9 | A player who watches from an observer slot. |
| `BWR_SLOT_OBSERVER_OPEN` | 12 | An observer slot open for a player to join; `bwr_lobby_set_slot` takes it as `OPEN` there. |

### Lobby states

`BwrLobby.state` values.

| Name | Value | Meaning |
|---|---|---|
| `BWR_LOBBY_STATE_NONE` | 0 | No request acts on a lobby: none is open, or no request has named or changed the open one yet. |
| `BWR_LOBBY_STATE_SETTING_UP` | 1 | A request is bringing the game's screens to the lobby it named. |
| `BWR_LOBBY_STATE_READY` | 2 | The lobby stands as asked and waits for `bwr_lobby_start`. |
| `BWR_LOBBY_STATE_STARTING` | 3 | The start was asked for. |

### `BwrMatchConfig`

The match `bwr_match_start` starts: the same in every game of the match but `local_network_id`.

| Field | Type | Meaning |
|---|---|---|
| `size` | `uint32_t` | The caller's `sizeof(BwrMatchConfig)` (see `bwr_abi_version`). |
| `game_type` | `uint32_t` | `BWR_GAME_TYPE_*`. |
| `game_subtype` | `uint32_t` | The game type's setting as the game keeps it with the type: 1 for `BWR_GAME_TYPE_MELEE`; 1, 2 and 3 for 2, 3 and 4 teams of a team type; the number of players of the first team for `BWR_GAME_TYPE_TOP_VS_BOTTOM`. A type and setting the game has no rules for end the request `BWR_RESULT_FAILED`. |
| `seed` | `uint32_t` | The match's random seed: the start locations, the Random races and everything random in the match follow it. |
| `turn_rate` | `uint32_t` | Turns a second, 1 to 24; 0 takes 24. |
| `latency` | `uint32_t` | The latency setting: 0 low, 1 high, 2 extra high. |
| `local_network_id` | `uint32_t` | The network id of this game's own person (`BwrMatchPlayer.network_id`). |
| `player_count` | `uint32_t` | Elements at `players`, 1 to 12: at most 8 players and computers and 4 observers. |
| `map` | `const char*` | NUL-terminated UTF-8 map path of any length: absolute, or relative to the game's folder, the folder above it or the user's StarCraft folder, as `bwapi.ini` writes `map`. |
| `game` | `const char*` | NUL-terminated UTF-8 name of the game, less than 24 bytes, which the replay keeps; NULL or empty names it after the person with the lowest network id. |
| `players` | `const BwrMatchPlayer*` | The players, computers and observers, `player_size` bytes apart. |
| `player_size` | `uint32_t` | The caller's `sizeof(BwrMatchPlayer)` (see `bwr_abi_version`). |
| `reserved` | `uint32_t` | 0. |

### `BwrMatchPlayer`

One player of the match `bwr_match_start` starts. An element of `BwrMatchConfig.players`, whose `player_size` is its size.

| Field | Type | Meaning |
|---|---|---|
| `kind` | `uint32_t` | `BWR_SLOT_HUMAN` for a player, `BWR_SLOT_COMPUTER` for a computer player, `BWR_SLOT_OBSERVER` for an observer. |
| `slot` | `uint32_t` | The player slot, 0 to 7 in the map's slot order; for an observer its observer slot, 0 to 3. |
| `network_id` | `uint32_t` | The game's network id of a person, which is the relay slot its turns take: 0 to 7 for a player, different for every player of the match and free of gaps or not; 8 plus the observer slot for an observer. Not read for a computer. |
| `race` | `uint32_t` | The race, BWAPI's number: 0 Zerg, 1 Terran, 2 Protoss, 6 Random. |
| `name` | `const char*` | NUL-terminated UTF-8 name, 1 to 24 bytes for a person; NULL or empty lets the game name a computer. |

### `BwrMenuControl`

One row of the game's open menu screens, from `bwr_menu_read`: a screen, or a control of the screen named in `screen`. An element of the array `bwr_menu_read` fills, whose `row_size` is its size.

| Field | Type | Meaning |
|---|---|---|
| `flags` | `uint32_t` | `BWR_MENU_FLAG_*` bits. |
| `id` | `int32_t` | The control's id within its screen; the screen's own id for a screen row. `bwr_menu_press`, `bwr_menu_select` and `bwr_menu_entry` take it. |
| `entries` | `uint32_t` | The number of entries of a list box or combo box; 0 for any other control. |
| `selected` | `uint32_t` | The chosen entry of a list box or combo box, an index below `entries`; `UINT32_MAX` when none is chosen and for any other control. |
| `screen_row` | `uint32_t` | The index, among the rows the call lists, of the row of the screen the row belongs to, whose `text` is the screen's name such as `MainMenu`; a screen row's own index for a screen row. It may be at or past `capacity`. |
| `text_bytes` | `uint32_t` | The bytes of `text`, without its NUL. |
| `text` | `const char*` | NUL-terminated UTF-8 text of the control as the game holds it (the screen's own name for a screen row). It is the game's text as it is, so a shortcut letter may stand before the label. The session holds it until its next `bwr_menu_read` or `bwr_close`. |
| `left` | `int32_t` | The left edge of the row's rectangle, in game screen pixels from the screen's top left (the menus are a 640 by 480 screen): the rectangle of a screen row is the screen's, that of a control row the control's, both on the game screen. The right and bottom edges are past the rectangle, as in `BwrTargetRect`. Whole pixels, as the game holds them. `INT32_MIN` for every edge when the game's memory could not be read. |
| `top` | `int32_t` | The top edge of the rectangle, as `left`. |
| `right` | `int32_t` | The right edge of the rectangle, as `left`. |
| `bottom` | `int32_t` | The bottom edge of the rectangle, as `left`. |
| `kind` | `uint32_t` | The game's own number for the control's type, `BWR_MENU_KIND_*` where this ABI names it; `UINT32_MAX` when the game's memory could not be read. |
| `reserved` | `uint32_t` | Always 0. |

### Menu flags

`BwrMenuControl.flags` bits.

| Name | Value | Meaning |
|---|---|---|
| `BWR_MENU_FLAG_SCREEN` | 1 | The row is the screen itself, not one of its controls. |
| `BWR_MENU_FLAG_VISIBLE` | 2 | The game shows the control (or the screen). |
| `BWR_MENU_FLAG_DISABLED` | 4 | The control is greyed out and takes no press. |

### Menu kinds

`BwrMenuControl.kind` values, the control type numbers the game holds; a number not listed here is the game's own.

| Name | Value | Meaning |
|---|---|---|
| `BWR_MENU_KIND_DIALOG` | 0 | A dialog. |
| `BWR_MENU_KIND_DEFAULT_BUTTON` | 1 | The default button of a dialog. |
| `BWR_MENU_KIND_BUTTON` | 2 | A button. |
| `BWR_MENU_KIND_OPTION` | 3 | An option button. |
| `BWR_MENU_KIND_CHECK_BOX` | 4 | A check box. |
| `BWR_MENU_KIND_IMAGE` | 5 | An image. |
| `BWR_MENU_KIND_HORIZONTAL_SCROLL_BAR` | 6 | A horizontal scroll bar. |
| `BWR_MENU_KIND_VERTICAL_SCROLL_BAR` | 7 | A vertical scroll bar. |
| `BWR_MENU_KIND_EDIT_BOX` | 8 | A box for typed text. |
| `BWR_MENU_KIND_LABEL_LEFT` | 9 | A text label aligned left. |
| `BWR_MENU_KIND_LABEL_CENTER` | 10 | A text label aligned in the center. |
| `BWR_MENU_KIND_LABEL_RIGHT` | 11 | A text label aligned right. |
| `BWR_MENU_KIND_LIST_BOX` | 12 | A list of entries. |
| `BWR_MENU_KIND_COMBO_BOX` | 13 | A drop-down list of entries. |
| `BWR_MENU_KIND_LIGHT_UP_BUTTON` | 14 | A button that lights up. |
| `BWR_MENU_KIND_WEB_UI` | 15 | A web UI control. |

## Type numbers

Columns such as `unit_type`, `order`, `weapon`, `upgrade_type`, `tech_type` and `player_type` hold the numbers BWAPI 4.4 gives its unit types, orders, weapon types, upgrade types, tech types and player types. Each constant below is the BWAPI name in capitals, words separated by `_`.

### Unit types

Unit types as BWAPI 4.4 numbers them: the values of `unit_type` and the other columns that name one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_UNIT_TYPE_TERRAN_MARINE` | 0 | Terran Marine. |
| `BWR_UNIT_TYPE_TERRAN_GHOST` | 1 | Terran Ghost. |
| `BWR_UNIT_TYPE_TERRAN_VULTURE` | 2 | Terran Vulture. |
| `BWR_UNIT_TYPE_TERRAN_GOLIATH` | 3 | Terran Goliath. |
| `BWR_UNIT_TYPE_TERRAN_GOLIATH_TURRET` | 4 | Terran Goliath Turret. |
| `BWR_UNIT_TYPE_TERRAN_SIEGE_TANK_TANK_MODE` | 5 | Terran Siege Tank Tank Mode. |
| `BWR_UNIT_TYPE_TERRAN_SIEGE_TANK_TANK_MODE_TURRET` | 6 | Terran Siege Tank Tank Mode Turret. |
| `BWR_UNIT_TYPE_TERRAN_SCV` | 7 | Terran SCV. |
| `BWR_UNIT_TYPE_TERRAN_WRAITH` | 8 | Terran Wraith. |
| `BWR_UNIT_TYPE_TERRAN_SCIENCE_VESSEL` | 9 | Terran Science Vessel. |
| `BWR_UNIT_TYPE_HERO_GUI_MONTAG` | 10 | Hero Gui Montag. |
| `BWR_UNIT_TYPE_TERRAN_DROPSHIP` | 11 | Terran Dropship. |
| `BWR_UNIT_TYPE_TERRAN_BATTLECRUISER` | 12 | Terran Battlecruiser. |
| `BWR_UNIT_TYPE_TERRAN_VULTURE_SPIDER_MINE` | 13 | Terran Vulture Spider Mine. |
| `BWR_UNIT_TYPE_TERRAN_NUCLEAR_MISSILE` | 14 | Terran Nuclear Missile. |
| `BWR_UNIT_TYPE_TERRAN_CIVILIAN` | 15 | Terran Civilian. |
| `BWR_UNIT_TYPE_HERO_SARAH_KERRIGAN` | 16 | Hero Sarah Kerrigan. |
| `BWR_UNIT_TYPE_HERO_ALAN_SCHEZAR` | 17 | Hero Alan Schezar. |
| `BWR_UNIT_TYPE_HERO_ALAN_SCHEZAR_TURRET` | 18 | Hero Alan Schezar Turret. |
| `BWR_UNIT_TYPE_HERO_JIM_RAYNOR_VULTURE` | 19 | Hero Jim Raynor Vulture. |
| `BWR_UNIT_TYPE_HERO_JIM_RAYNOR_MARINE` | 20 | Hero Jim Raynor Marine. |
| `BWR_UNIT_TYPE_HERO_TOM_KAZANSKY` | 21 | Hero Tom Kazansky. |
| `BWR_UNIT_TYPE_HERO_MAGELLAN` | 22 | Hero Magellan. |
| `BWR_UNIT_TYPE_HERO_EDMUND_DUKE_TANK_MODE` | 23 | Hero Edmund Duke Tank Mode. |
| `BWR_UNIT_TYPE_HERO_EDMUND_DUKE_TANK_MODE_TURRET` | 24 | Hero Edmund Duke Tank Mode Turret. |
| `BWR_UNIT_TYPE_HERO_EDMUND_DUKE_SIEGE_MODE` | 25 | Hero Edmund Duke Siege Mode. |
| `BWR_UNIT_TYPE_HERO_EDMUND_DUKE_SIEGE_MODE_TURRET` | 26 | Hero Edmund Duke Siege Mode Turret. |
| `BWR_UNIT_TYPE_HERO_ARCTURUS_MENGSK` | 27 | Hero Arcturus Mengsk. |
| `BWR_UNIT_TYPE_HERO_HYPERION` | 28 | Hero Hyperion. |
| `BWR_UNIT_TYPE_HERO_NORAD_II` | 29 | Hero Norad II. |
| `BWR_UNIT_TYPE_TERRAN_SIEGE_TANK_SIEGE_MODE` | 30 | Terran Siege Tank Siege Mode. |
| `BWR_UNIT_TYPE_TERRAN_SIEGE_TANK_SIEGE_MODE_TURRET` | 31 | Terran Siege Tank Siege Mode Turret. |
| `BWR_UNIT_TYPE_TERRAN_FIREBAT` | 32 | Terran Firebat. |
| `BWR_UNIT_TYPE_SPELL_SCANNER_SWEEP` | 33 | Spell Scanner Sweep. |
| `BWR_UNIT_TYPE_TERRAN_MEDIC` | 34 | Terran Medic. |
| `BWR_UNIT_TYPE_ZERG_LARVA` | 35 | Zerg Larva. |
| `BWR_UNIT_TYPE_ZERG_EGG` | 36 | Zerg Egg. |
| `BWR_UNIT_TYPE_ZERG_ZERGLING` | 37 | Zerg Zergling. |
| `BWR_UNIT_TYPE_ZERG_HYDRALISK` | 38 | Zerg Hydralisk. |
| `BWR_UNIT_TYPE_ZERG_ULTRALISK` | 39 | Zerg Ultralisk. |
| `BWR_UNIT_TYPE_ZERG_BROODLING` | 40 | Zerg Broodling. |
| `BWR_UNIT_TYPE_ZERG_DRONE` | 41 | Zerg Drone. |
| `BWR_UNIT_TYPE_ZERG_OVERLORD` | 42 | Zerg Overlord. |
| `BWR_UNIT_TYPE_ZERG_MUTALISK` | 43 | Zerg Mutalisk. |
| `BWR_UNIT_TYPE_ZERG_GUARDIAN` | 44 | Zerg Guardian. |
| `BWR_UNIT_TYPE_ZERG_QUEEN` | 45 | Zerg Queen. |
| `BWR_UNIT_TYPE_ZERG_DEFILER` | 46 | Zerg Defiler. |
| `BWR_UNIT_TYPE_ZERG_SCOURGE` | 47 | Zerg Scourge. |
| `BWR_UNIT_TYPE_HERO_TORRASQUE` | 48 | Hero Torrasque. |
| `BWR_UNIT_TYPE_HERO_MATRIARCH` | 49 | Hero Matriarch. |
| `BWR_UNIT_TYPE_ZERG_INFESTED_TERRAN` | 50 | Zerg Infested Terran. |
| `BWR_UNIT_TYPE_HERO_INFESTED_KERRIGAN` | 51 | Hero Infested Kerrigan. |
| `BWR_UNIT_TYPE_HERO_UNCLEAN_ONE` | 52 | Hero Unclean One. |
| `BWR_UNIT_TYPE_HERO_HUNTER_KILLER` | 53 | Hero Hunter Killer. |
| `BWR_UNIT_TYPE_HERO_DEVOURING_ONE` | 54 | Hero Devouring One. |
| `BWR_UNIT_TYPE_HERO_KUKULZA_MUTALISK` | 55 | Hero Kukulza Mutalisk. |
| `BWR_UNIT_TYPE_HERO_KUKULZA_GUARDIAN` | 56 | Hero Kukulza Guardian. |
| `BWR_UNIT_TYPE_HERO_YGGDRASILL` | 57 | Hero Yggdrasill. |
| `BWR_UNIT_TYPE_TERRAN_VALKYRIE` | 58 | Terran Valkyrie. |
| `BWR_UNIT_TYPE_ZERG_COCOON` | 59 | Zerg Cocoon. |
| `BWR_UNIT_TYPE_PROTOSS_CORSAIR` | 60 | Protoss Corsair. |
| `BWR_UNIT_TYPE_PROTOSS_DARK_TEMPLAR` | 61 | Protoss Dark Templar. |
| `BWR_UNIT_TYPE_ZERG_DEVOURER` | 62 | Zerg Devourer. |
| `BWR_UNIT_TYPE_PROTOSS_DARK_ARCHON` | 63 | Protoss Dark Archon. |
| `BWR_UNIT_TYPE_PROTOSS_PROBE` | 64 | Protoss Probe. |
| `BWR_UNIT_TYPE_PROTOSS_ZEALOT` | 65 | Protoss Zealot. |
| `BWR_UNIT_TYPE_PROTOSS_DRAGOON` | 66 | Protoss Dragoon. |
| `BWR_UNIT_TYPE_PROTOSS_HIGH_TEMPLAR` | 67 | Protoss High Templar. |
| `BWR_UNIT_TYPE_PROTOSS_ARCHON` | 68 | Protoss Archon. |
| `BWR_UNIT_TYPE_PROTOSS_SHUTTLE` | 69 | Protoss Shuttle. |
| `BWR_UNIT_TYPE_PROTOSS_SCOUT` | 70 | Protoss Scout. |
| `BWR_UNIT_TYPE_PROTOSS_ARBITER` | 71 | Protoss Arbiter. |
| `BWR_UNIT_TYPE_PROTOSS_CARRIER` | 72 | Protoss Carrier. |
| `BWR_UNIT_TYPE_PROTOSS_INTERCEPTOR` | 73 | Protoss Interceptor. |
| `BWR_UNIT_TYPE_HERO_DARK_TEMPLAR` | 74 | Hero Dark Templar. |
| `BWR_UNIT_TYPE_HERO_ZERATUL` | 75 | Hero Zeratul. |
| `BWR_UNIT_TYPE_HERO_TASSADAR_ZERATUL_ARCHON` | 76 | Hero Tassadar Zeratul Archon. |
| `BWR_UNIT_TYPE_HERO_FENIX_ZEALOT` | 77 | Hero Fenix Zealot. |
| `BWR_UNIT_TYPE_HERO_FENIX_DRAGOON` | 78 | Hero Fenix Dragoon. |
| `BWR_UNIT_TYPE_HERO_TASSADAR` | 79 | Hero Tassadar. |
| `BWR_UNIT_TYPE_HERO_MOJO` | 80 | Hero Mojo. |
| `BWR_UNIT_TYPE_HERO_WARBRINGER` | 81 | Hero Warbringer. |
| `BWR_UNIT_TYPE_HERO_GANTRITHOR` | 82 | Hero Gantrithor. |
| `BWR_UNIT_TYPE_PROTOSS_REAVER` | 83 | Protoss Reaver. |
| `BWR_UNIT_TYPE_PROTOSS_OBSERVER` | 84 | Protoss Observer. |
| `BWR_UNIT_TYPE_PROTOSS_SCARAB` | 85 | Protoss Scarab. |
| `BWR_UNIT_TYPE_HERO_DANIMOTH` | 86 | Hero Danimoth. |
| `BWR_UNIT_TYPE_HERO_ALDARIS` | 87 | Hero Aldaris. |
| `BWR_UNIT_TYPE_HERO_ARTANIS` | 88 | Hero Artanis. |
| `BWR_UNIT_TYPE_CRITTER_RHYNADON` | 89 | Critter Rhynadon. |
| `BWR_UNIT_TYPE_CRITTER_BENGALAAS` | 90 | Critter Bengalaas. |
| `BWR_UNIT_TYPE_SPECIAL_CARGO_SHIP` | 91 | Special Cargo Ship. |
| `BWR_UNIT_TYPE_SPECIAL_MERCENARY_GUNSHIP` | 92 | Special Mercenary Gunship. |
| `BWR_UNIT_TYPE_CRITTER_SCANTID` | 93 | Critter Scantid. |
| `BWR_UNIT_TYPE_CRITTER_KAKARU` | 94 | Critter Kakaru. |
| `BWR_UNIT_TYPE_CRITTER_RAGNASAUR` | 95 | Critter Ragnasaur. |
| `BWR_UNIT_TYPE_CRITTER_URSADON` | 96 | Critter Ursadon. |
| `BWR_UNIT_TYPE_ZERG_LURKER_EGG` | 97 | Zerg Lurker Egg. |
| `BWR_UNIT_TYPE_HERO_RASZAGAL` | 98 | Hero Raszagal. |
| `BWR_UNIT_TYPE_HERO_SAMIR_DURAN` | 99 | Hero Samir Duran. |
| `BWR_UNIT_TYPE_HERO_ALEXEI_STUKOV` | 100 | Hero Alexei Stukov. |
| `BWR_UNIT_TYPE_SPECIAL_MAP_REVEALER` | 101 | Special Map Revealer. |
| `BWR_UNIT_TYPE_HERO_GERARD_DU_GALLE` | 102 | Hero Gerard Du Galle. |
| `BWR_UNIT_TYPE_ZERG_LURKER` | 103 | Zerg Lurker. |
| `BWR_UNIT_TYPE_HERO_INFESTED_DURAN` | 104 | Hero Infested Duran. |
| `BWR_UNIT_TYPE_SPELL_DISRUPTION_WEB` | 105 | Spell Disruption Web. |
| `BWR_UNIT_TYPE_TERRAN_COMMAND_CENTER` | 106 | Terran Command Center. |
| `BWR_UNIT_TYPE_TERRAN_COMSAT_STATION` | 107 | Terran Comsat Station. |
| `BWR_UNIT_TYPE_TERRAN_NUCLEAR_SILO` | 108 | Terran Nuclear Silo. |
| `BWR_UNIT_TYPE_TERRAN_SUPPLY_DEPOT` | 109 | Terran Supply Depot. |
| `BWR_UNIT_TYPE_TERRAN_REFINERY` | 110 | Terran Refinery. |
| `BWR_UNIT_TYPE_TERRAN_BARRACKS` | 111 | Terran Barracks. |
| `BWR_UNIT_TYPE_TERRAN_ACADEMY` | 112 | Terran Academy. |
| `BWR_UNIT_TYPE_TERRAN_FACTORY` | 113 | Terran Factory. |
| `BWR_UNIT_TYPE_TERRAN_STARPORT` | 114 | Terran Starport. |
| `BWR_UNIT_TYPE_TERRAN_CONTROL_TOWER` | 115 | Terran Control Tower. |
| `BWR_UNIT_TYPE_TERRAN_SCIENCE_FACILITY` | 116 | Terran Science Facility. |
| `BWR_UNIT_TYPE_TERRAN_COVERT_OPS` | 117 | Terran Covert Ops. |
| `BWR_UNIT_TYPE_TERRAN_PHYSICS_LAB` | 118 | Terran Physics Lab. |
| `BWR_UNIT_TYPE_UNUSED_TERRAN1` | 119 | Unused Terran1. |
| `BWR_UNIT_TYPE_TERRAN_MACHINE_SHOP` | 120 | Terran Machine Shop. |
| `BWR_UNIT_TYPE_UNUSED_TERRAN2` | 121 | Unused Terran2. |
| `BWR_UNIT_TYPE_TERRAN_ENGINEERING_BAY` | 122 | Terran Engineering Bay. |
| `BWR_UNIT_TYPE_TERRAN_ARMORY` | 123 | Terran Armory. |
| `BWR_UNIT_TYPE_TERRAN_MISSILE_TURRET` | 124 | Terran Missile Turret. |
| `BWR_UNIT_TYPE_TERRAN_BUNKER` | 125 | Terran Bunker. |
| `BWR_UNIT_TYPE_SPECIAL_CRASHED_NORAD_II` | 126 | Special Crashed Norad II. |
| `BWR_UNIT_TYPE_SPECIAL_ION_CANNON` | 127 | Special Ion Cannon. |
| `BWR_UNIT_TYPE_POWERUP_URAJ_CRYSTAL` | 128 | Powerup Uraj Crystal. |
| `BWR_UNIT_TYPE_POWERUP_KHALIS_CRYSTAL` | 129 | Powerup Khalis Crystal. |
| `BWR_UNIT_TYPE_ZERG_INFESTED_COMMAND_CENTER` | 130 | Zerg Infested Command Center. |
| `BWR_UNIT_TYPE_ZERG_HATCHERY` | 131 | Zerg Hatchery. |
| `BWR_UNIT_TYPE_ZERG_LAIR` | 132 | Zerg Lair. |
| `BWR_UNIT_TYPE_ZERG_HIVE` | 133 | Zerg Hive. |
| `BWR_UNIT_TYPE_ZERG_NYDUS_CANAL` | 134 | Zerg Nydus Canal. |
| `BWR_UNIT_TYPE_ZERG_HYDRALISK_DEN` | 135 | Zerg Hydralisk Den. |
| `BWR_UNIT_TYPE_ZERG_DEFILER_MOUND` | 136 | Zerg Defiler Mound. |
| `BWR_UNIT_TYPE_ZERG_GREATER_SPIRE` | 137 | Zerg Greater Spire. |
| `BWR_UNIT_TYPE_ZERG_QUEENS_NEST` | 138 | Zerg Queens Nest. |
| `BWR_UNIT_TYPE_ZERG_EVOLUTION_CHAMBER` | 139 | Zerg Evolution Chamber. |
| `BWR_UNIT_TYPE_ZERG_ULTRALISK_CAVERN` | 140 | Zerg Ultralisk Cavern. |
| `BWR_UNIT_TYPE_ZERG_SPIRE` | 141 | Zerg Spire. |
| `BWR_UNIT_TYPE_ZERG_SPAWNING_POOL` | 142 | Zerg Spawning Pool. |
| `BWR_UNIT_TYPE_ZERG_CREEP_COLONY` | 143 | Zerg Creep Colony. |
| `BWR_UNIT_TYPE_ZERG_SPORE_COLONY` | 144 | Zerg Spore Colony. |
| `BWR_UNIT_TYPE_UNUSED_ZERG1` | 145 | Unused Zerg1. |
| `BWR_UNIT_TYPE_ZERG_SUNKEN_COLONY` | 146 | Zerg Sunken Colony. |
| `BWR_UNIT_TYPE_SPECIAL_OVERMIND_WITH_SHELL` | 147 | Special Overmind With Shell. |
| `BWR_UNIT_TYPE_SPECIAL_OVERMIND` | 148 | Special Overmind. |
| `BWR_UNIT_TYPE_ZERG_EXTRACTOR` | 149 | Zerg Extractor. |
| `BWR_UNIT_TYPE_SPECIAL_MATURE_CHRYSALIS` | 150 | Special Mature Chrysalis. |
| `BWR_UNIT_TYPE_SPECIAL_CEREBRATE` | 151 | Special Cerebrate. |
| `BWR_UNIT_TYPE_SPECIAL_CEREBRATE_DAGGOTH` | 152 | Special Cerebrate Daggoth. |
| `BWR_UNIT_TYPE_UNUSED_ZERG2` | 153 | Unused Zerg2. |
| `BWR_UNIT_TYPE_PROTOSS_NEXUS` | 154 | Protoss Nexus. |
| `BWR_UNIT_TYPE_PROTOSS_ROBOTICS_FACILITY` | 155 | Protoss Robotics Facility. |
| `BWR_UNIT_TYPE_PROTOSS_PYLON` | 156 | Protoss Pylon. |
| `BWR_UNIT_TYPE_PROTOSS_ASSIMILATOR` | 157 | Protoss Assimilator. |
| `BWR_UNIT_TYPE_UNUSED_PROTOSS1` | 158 | Unused Protoss1. |
| `BWR_UNIT_TYPE_PROTOSS_OBSERVATORY` | 159 | Protoss Observatory. |
| `BWR_UNIT_TYPE_PROTOSS_GATEWAY` | 160 | Protoss Gateway. |
| `BWR_UNIT_TYPE_UNUSED_PROTOSS2` | 161 | Unused Protoss2. |
| `BWR_UNIT_TYPE_PROTOSS_PHOTON_CANNON` | 162 | Protoss Photon Cannon. |
| `BWR_UNIT_TYPE_PROTOSS_CITADEL_OF_ADUN` | 163 | Protoss Citadel of Adun. |
| `BWR_UNIT_TYPE_PROTOSS_CYBERNETICS_CORE` | 164 | Protoss Cybernetics Core. |
| `BWR_UNIT_TYPE_PROTOSS_TEMPLAR_ARCHIVES` | 165 | Protoss Templar Archives. |
| `BWR_UNIT_TYPE_PROTOSS_FORGE` | 166 | Protoss Forge. |
| `BWR_UNIT_TYPE_PROTOSS_STARGATE` | 167 | Protoss Stargate. |
| `BWR_UNIT_TYPE_SPECIAL_STASIS_CELL_PRISON` | 168 | Special Stasis Cell Prison. |
| `BWR_UNIT_TYPE_PROTOSS_FLEET_BEACON` | 169 | Protoss Fleet Beacon. |
| `BWR_UNIT_TYPE_PROTOSS_ARBITER_TRIBUNAL` | 170 | Protoss Arbiter Tribunal. |
| `BWR_UNIT_TYPE_PROTOSS_ROBOTICS_SUPPORT_BAY` | 171 | Protoss Robotics Support Bay. |
| `BWR_UNIT_TYPE_PROTOSS_SHIELD_BATTERY` | 172 | Protoss Shield Battery. |
| `BWR_UNIT_TYPE_SPECIAL_KHAYDARIN_CRYSTAL_FORM` | 173 | Special Khaydarin Crystal Form. |
| `BWR_UNIT_TYPE_SPECIAL_PROTOSS_TEMPLE` | 174 | Special Protoss Temple. |
| `BWR_UNIT_TYPE_SPECIAL_XEL_NAGA_TEMPLE` | 175 | Special Xel Naga Temple. |
| `BWR_UNIT_TYPE_RESOURCE_MINERAL_FIELD` | 176 | Resource Mineral Field. |
| `BWR_UNIT_TYPE_RESOURCE_MINERAL_FIELD_TYPE_2` | 177 | Resource Mineral Field Type 2. |
| `BWR_UNIT_TYPE_RESOURCE_MINERAL_FIELD_TYPE_3` | 178 | Resource Mineral Field Type 3. |
| `BWR_UNIT_TYPE_UNUSED_CAVE` | 179 | Unused Cave. |
| `BWR_UNIT_TYPE_UNUSED_CAVE_IN` | 180 | Unused Cave In. |
| `BWR_UNIT_TYPE_UNUSED_CANTINA` | 181 | Unused Cantina. |
| `BWR_UNIT_TYPE_UNUSED_MINING_PLATFORM` | 182 | Unused Mining Platform. |
| `BWR_UNIT_TYPE_UNUSED_INDEPENDANT_COMMAND_CENTER` | 183 | Unused Independant Command Center. |
| `BWR_UNIT_TYPE_SPECIAL_INDEPENDANT_STARPORT` | 184 | Special Independant Starport. |
| `BWR_UNIT_TYPE_UNUSED_INDEPENDANT_JUMP_GATE` | 185 | Unused Independant Jump Gate. |
| `BWR_UNIT_TYPE_UNUSED_RUINS` | 186 | Unused Ruins. |
| `BWR_UNIT_TYPE_UNUSED_KHAYDARIN_CRYSTAL_FORMATION` | 187 | Unused Khaydarin Crystal Formation. |
| `BWR_UNIT_TYPE_RESOURCE_VESPENE_GEYSER` | 188 | Resource Vespene Geyser. |
| `BWR_UNIT_TYPE_SPECIAL_WARP_GATE` | 189 | Special Warp Gate. |
| `BWR_UNIT_TYPE_SPECIAL_PSI_DISRUPTER` | 190 | Special Psi Disrupter. |
| `BWR_UNIT_TYPE_UNUSED_ZERG_MARKER` | 191 | Unused Zerg Marker. |
| `BWR_UNIT_TYPE_UNUSED_TERRAN_MARKER` | 192 | Unused Terran Marker. |
| `BWR_UNIT_TYPE_UNUSED_PROTOSS_MARKER` | 193 | Unused Protoss Marker. |
| `BWR_UNIT_TYPE_SPECIAL_ZERG_BEACON` | 194 | Special Zerg Beacon. |
| `BWR_UNIT_TYPE_SPECIAL_TERRAN_BEACON` | 195 | Special Terran Beacon. |
| `BWR_UNIT_TYPE_SPECIAL_PROTOSS_BEACON` | 196 | Special Protoss Beacon. |
| `BWR_UNIT_TYPE_SPECIAL_ZERG_FLAG_BEACON` | 197 | Special Zerg Flag Beacon. |
| `BWR_UNIT_TYPE_SPECIAL_TERRAN_FLAG_BEACON` | 198 | Special Terran Flag Beacon. |
| `BWR_UNIT_TYPE_SPECIAL_PROTOSS_FLAG_BEACON` | 199 | Special Protoss Flag Beacon. |
| `BWR_UNIT_TYPE_SPECIAL_POWER_GENERATOR` | 200 | Special Power Generator. |
| `BWR_UNIT_TYPE_SPECIAL_OVERMIND_COCOON` | 201 | Special Overmind Cocoon. |
| `BWR_UNIT_TYPE_SPELL_DARK_SWARM` | 202 | Spell Dark Swarm. |
| `BWR_UNIT_TYPE_SPECIAL_FLOOR_MISSILE_TRAP` | 203 | Special Floor Missile Trap. |
| `BWR_UNIT_TYPE_SPECIAL_FLOOR_HATCH` | 204 | Special Floor Hatch. |
| `BWR_UNIT_TYPE_SPECIAL_UPPER_LEVEL_DOOR` | 205 | Special Upper Level Door. |
| `BWR_UNIT_TYPE_SPECIAL_RIGHT_UPPER_LEVEL_DOOR` | 206 | Special Right Upper Level Door. |
| `BWR_UNIT_TYPE_SPECIAL_PIT_DOOR` | 207 | Special Pit Door. |
| `BWR_UNIT_TYPE_SPECIAL_RIGHT_PIT_DOOR` | 208 | Special Right Pit Door. |
| `BWR_UNIT_TYPE_SPECIAL_FLOOR_GUN_TRAP` | 209 | Special Floor Gun Trap. |
| `BWR_UNIT_TYPE_SPECIAL_WALL_MISSILE_TRAP` | 210 | Special Wall Missile Trap. |
| `BWR_UNIT_TYPE_SPECIAL_WALL_FLAME_TRAP` | 211 | Special Wall Flame Trap. |
| `BWR_UNIT_TYPE_SPECIAL_RIGHT_WALL_MISSILE_TRAP` | 212 | Special Right Wall Missile Trap. |
| `BWR_UNIT_TYPE_SPECIAL_RIGHT_WALL_FLAME_TRAP` | 213 | Special Right Wall Flame Trap. |
| `BWR_UNIT_TYPE_SPECIAL_START_LOCATION` | 214 | Special Start Location. |
| `BWR_UNIT_TYPE_POWERUP_FLAG` | 215 | Powerup Flag. |
| `BWR_UNIT_TYPE_POWERUP_YOUNG_CHRYSALIS` | 216 | Powerup Young Chrysalis. |
| `BWR_UNIT_TYPE_POWERUP_PSI_EMITTER` | 217 | Powerup Psi Emitter. |
| `BWR_UNIT_TYPE_POWERUP_DATA_DISK` | 218 | Powerup Data Disk. |
| `BWR_UNIT_TYPE_POWERUP_KHAYDARIN_CRYSTAL` | 219 | Powerup Khaydarin Crystal. |
| `BWR_UNIT_TYPE_POWERUP_MINERAL_CLUSTER_TYPE_1` | 220 | Powerup Mineral Cluster Type 1. |
| `BWR_UNIT_TYPE_POWERUP_MINERAL_CLUSTER_TYPE_2` | 221 | Powerup Mineral Cluster Type 2. |
| `BWR_UNIT_TYPE_POWERUP_PROTOSS_GAS_ORB_TYPE_1` | 222 | Powerup Protoss Gas Orb Type 1. |
| `BWR_UNIT_TYPE_POWERUP_PROTOSS_GAS_ORB_TYPE_2` | 223 | Powerup Protoss Gas Orb Type 2. |
| `BWR_UNIT_TYPE_POWERUP_ZERG_GAS_SAC_TYPE_1` | 224 | Powerup Zerg Gas Sac Type 1. |
| `BWR_UNIT_TYPE_POWERUP_ZERG_GAS_SAC_TYPE_2` | 225 | Powerup Zerg Gas Sac Type 2. |
| `BWR_UNIT_TYPE_POWERUP_TERRAN_GAS_TANK_TYPE_1` | 226 | Powerup Terran Gas Tank Type 1. |
| `BWR_UNIT_TYPE_POWERUP_TERRAN_GAS_TANK_TYPE_2` | 227 | Powerup Terran Gas Tank Type 2. |
| `BWR_UNIT_TYPE_NONE` | 228 | None. |
| `BWR_UNIT_TYPE_ALL_UNITS` | 229 | All Units. |
| `BWR_UNIT_TYPE_MEN` | 230 | Men. |
| `BWR_UNIT_TYPE_BUILDINGS` | 231 | Buildings. |
| `BWR_UNIT_TYPE_FACTORIES` | 232 | Factories. |
| `BWR_UNIT_TYPE_UNKNOWN` | 233 | Unknown. |

### Orders

Orders as BWAPI 4.4 numbers them: the values of `order` and the other columns that name one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_ORDER_DIE` | 0 | Die. |
| `BWR_ORDER_STOP` | 1 | Stop. |
| `BWR_ORDER_GUARD` | 2 | Guard. |
| `BWR_ORDER_PLAYER_GUARD` | 3 | Player Guard. |
| `BWR_ORDER_TURRET_GUARD` | 4 | Turret Guard. |
| `BWR_ORDER_BUNKER_GUARD` | 5 | Bunker Guard. |
| `BWR_ORDER_MOVE` | 6 | Move. |
| `BWR_ORDER_REAVER_STOP` | 7 | Reaver Stop. |
| `BWR_ORDER_ATTACK1` | 8 | Attack1. |
| `BWR_ORDER_ATTACK2` | 9 | Attack2. |
| `BWR_ORDER_ATTACK_UNIT` | 10 | Attack Unit. |
| `BWR_ORDER_ATTACK_FIXED_RANGE` | 11 | Attack Fixed Range. |
| `BWR_ORDER_ATTACK_TILE` | 12 | Attack Tile. |
| `BWR_ORDER_HOVER` | 13 | Hover. |
| `BWR_ORDER_ATTACK_MOVE` | 14 | Attack Move. |
| `BWR_ORDER_INFESTED_COMMAND_CENTER` | 15 | Infested Command Center. |
| `BWR_ORDER_UNUSED_NOTHING` | 16 | Unused Nothing. |
| `BWR_ORDER_UNUSED_POWERUP` | 17 | Unused Powerup. |
| `BWR_ORDER_TOWER_GUARD` | 18 | Tower Guard. |
| `BWR_ORDER_TOWER_ATTACK` | 19 | Tower Attack. |
| `BWR_ORDER_VULTURE_MINE` | 20 | Vulture Mine. |
| `BWR_ORDER_STAY_IN_RANGE` | 21 | Stay In Range. |
| `BWR_ORDER_TURRET_ATTACK` | 22 | Turret Attack. |
| `BWR_ORDER_NOTHING` | 23 | Nothing. |
| `BWR_ORDER_UNUSED_24` | 24 | Unused 24. |
| `BWR_ORDER_DRONE_START_BUILD` | 25 | Drone Start Build. |
| `BWR_ORDER_DRONE_BUILD` | 26 | Drone Build. |
| `BWR_ORDER_CAST_INFESTATION` | 27 | Cast Infestation. |
| `BWR_ORDER_MOVE_TO_INFEST` | 28 | Move To Infest. |
| `BWR_ORDER_INFESTING_COMMAND_CENTER` | 29 | Infesting Command Center. |
| `BWR_ORDER_PLACE_BUILDING` | 30 | Place Building. |
| `BWR_ORDER_PLACE_PROTOSS_BUILDING` | 31 | Place Protoss Building. |
| `BWR_ORDER_CREATE_PROTOSS_BUILDING` | 32 | Create Protoss Building. |
| `BWR_ORDER_CONSTRUCTING_BUILDING` | 33 | Constructing Building. |
| `BWR_ORDER_REPAIR` | 34 | Repair. |
| `BWR_ORDER_MOVE_TO_REPAIR` | 35 | Move To Repair. |
| `BWR_ORDER_PLACE_ADDON` | 36 | Place Addon. |
| `BWR_ORDER_BUILD_ADDON` | 37 | Build Addon. |
| `BWR_ORDER_TRAIN` | 38 | Train. |
| `BWR_ORDER_RALLY_POINT_UNIT` | 39 | Rally Point Unit. |
| `BWR_ORDER_RALLY_POINT_TILE` | 40 | Rally Point Tile. |
| `BWR_ORDER_ZERG_BIRTH` | 41 | Zerg Birth. |
| `BWR_ORDER_ZERG_UNIT_MORPH` | 42 | Zerg Unit Morph. |
| `BWR_ORDER_ZERG_BUILDING_MORPH` | 43 | Zerg Building Morph. |
| `BWR_ORDER_INCOMPLETE_BUILDING` | 44 | Incomplete Building. |
| `BWR_ORDER_INCOMPLETE_MORPHING` | 45 | Incomplete Morphing. |
| `BWR_ORDER_BUILD_NYDUS_EXIT` | 46 | Build Nydus Exit. |
| `BWR_ORDER_ENTER_NYDUS_CANAL` | 47 | Enter Nydus Canal. |
| `BWR_ORDER_INCOMPLETE_WARPING` | 48 | Incomplete Warping. |
| `BWR_ORDER_FOLLOW` | 49 | Follow. |
| `BWR_ORDER_CARRIER` | 50 | Carrier. |
| `BWR_ORDER_REAVER_CARRIER_MOVE` | 51 | Reaver Carrier Move. |
| `BWR_ORDER_CARRIER_STOP` | 52 | Carrier Stop. |
| `BWR_ORDER_CARRIER_ATTACK` | 53 | Carrier Attack. |
| `BWR_ORDER_CARRIER_MOVE_TO_ATTACK` | 54 | Carrier Move To Attack. |
| `BWR_ORDER_CARRIER_IGNORE2` | 55 | Carrier Ignore2. |
| `BWR_ORDER_CARRIER_FIGHT` | 56 | Carrier Fight. |
| `BWR_ORDER_CARRIER_HOLD_POSITION` | 57 | Carrier Hold Position. |
| `BWR_ORDER_REAVER` | 58 | Reaver. |
| `BWR_ORDER_REAVER_ATTACK` | 59 | Reaver Attack. |
| `BWR_ORDER_REAVER_MOVE_TO_ATTACK` | 60 | Reaver Move To Attack. |
| `BWR_ORDER_REAVER_FIGHT` | 61 | Reaver Fight. |
| `BWR_ORDER_REAVER_HOLD_POSITION` | 62 | Reaver Hold Position. |
| `BWR_ORDER_TRAIN_FIGHTER` | 63 | Train Fighter. |
| `BWR_ORDER_INTERCEPTOR_ATTACK` | 64 | Interceptor Attack. |
| `BWR_ORDER_SCARAB_ATTACK` | 65 | Scarab Attack. |
| `BWR_ORDER_RECHARGE_SHIELDS_UNIT` | 66 | Recharge Shields Unit. |
| `BWR_ORDER_RECHARGE_SHIELDS_BATTERY` | 67 | Recharge Shields Battery. |
| `BWR_ORDER_SHIELD_BATTERY` | 68 | Shield Battery. |
| `BWR_ORDER_INTERCEPTOR_RETURN` | 69 | Interceptor Return. |
| `BWR_ORDER_DRONE_LAND` | 70 | Drone Land. |
| `BWR_ORDER_BUILDING_LAND` | 71 | Building Land. |
| `BWR_ORDER_BUILDING_LIFT_OFF` | 72 | Building Lift Off. |
| `BWR_ORDER_DRONE_LIFT_OFF` | 73 | Drone Lift Off. |
| `BWR_ORDER_LIFTING_OFF` | 74 | Lifting Off. |
| `BWR_ORDER_RESEARCH_TECH` | 75 | Research Tech. |
| `BWR_ORDER_UPGRADE` | 76 | Upgrade. |
| `BWR_ORDER_LARVA` | 77 | Larva. |
| `BWR_ORDER_SPAWNING_LARVA` | 78 | Spawning Larva. |
| `BWR_ORDER_HARVEST1` | 79 | Harvest1. |
| `BWR_ORDER_HARVEST2` | 80 | Harvest2. |
| `BWR_ORDER_MOVE_TO_GAS` | 81 | Move To Gas. |
| `BWR_ORDER_WAIT_FOR_GAS` | 82 | Wait For Gas. |
| `BWR_ORDER_HARVEST_GAS` | 83 | Harvest Gas. |
| `BWR_ORDER_RETURN_GAS` | 84 | Return Gas. |
| `BWR_ORDER_MOVE_TO_MINERALS` | 85 | Move To Minerals. |
| `BWR_ORDER_WAIT_FOR_MINERALS` | 86 | Wait For Minerals. |
| `BWR_ORDER_MINING_MINERALS` | 87 | Mining Minerals. |
| `BWR_ORDER_HARVEST3` | 88 | Harvest3. |
| `BWR_ORDER_HARVEST4` | 89 | Harvest4. |
| `BWR_ORDER_RETURN_MINERALS` | 90 | Return Minerals. |
| `BWR_ORDER_INTERRUPTED` | 91 | Interrupted. |
| `BWR_ORDER_ENTER_TRANSPORT` | 92 | Enter Transport. |
| `BWR_ORDER_PICKUP_IDLE` | 93 | Pickup Idle. |
| `BWR_ORDER_PICKUP_TRANSPORT` | 94 | Pickup Transport. |
| `BWR_ORDER_PICKUP_BUNKER` | 95 | Pickup Bunker. |
| `BWR_ORDER_PICKUP4` | 96 | Pickup4. |
| `BWR_ORDER_POWERUP_IDLE` | 97 | Powerup Idle. |
| `BWR_ORDER_SIEGING` | 98 | Sieging. |
| `BWR_ORDER_UNSIEGING` | 99 | Unsieging. |
| `BWR_ORDER_WATCH_TARGET` | 100 | Watch Target. |
| `BWR_ORDER_INIT_CREEP_GROWTH` | 101 | Init Creep Growth. |
| `BWR_ORDER_SPREAD_CREEP` | 102 | Spread Creep. |
| `BWR_ORDER_STOPPING_CREEP_GROWTH` | 103 | Stopping Creep Growth. |
| `BWR_ORDER_GUARDIAN_ASPECT` | 104 | Guardian Aspect. |
| `BWR_ORDER_ARCHON_WARP` | 105 | Archon Warp. |
| `BWR_ORDER_COMPLETING_ARCHON_SUMMON` | 106 | Completing Archon Summon. |
| `BWR_ORDER_HOLD_POSITION` | 107 | Hold Position. |
| `BWR_ORDER_QUEEN_HOLD_POSITION` | 108 | Queen Hold Position. |
| `BWR_ORDER_CLOAK` | 109 | Cloak. |
| `BWR_ORDER_DECLOAK` | 110 | Decloak. |
| `BWR_ORDER_UNLOAD` | 111 | Unload. |
| `BWR_ORDER_MOVE_UNLOAD` | 112 | Move Unload. |
| `BWR_ORDER_FIRE_YAMATO_GUN` | 113 | Fire Yamato Gun. |
| `BWR_ORDER_MOVE_TO_FIRE_YAMATO_GUN` | 114 | Move To Fire Yamato Gun. |
| `BWR_ORDER_CAST_LOCKDOWN` | 115 | Cast Lockdown. |
| `BWR_ORDER_BURROWING` | 116 | Burrowing. |
| `BWR_ORDER_BURROWED` | 117 | Burrowed. |
| `BWR_ORDER_UNBURROWING` | 118 | Unburrowing. |
| `BWR_ORDER_CAST_DARK_SWARM` | 119 | Cast Dark Swarm. |
| `BWR_ORDER_CAST_PARASITE` | 120 | Cast Parasite. |
| `BWR_ORDER_CAST_SPAWN_BROODLINGS` | 121 | Cast Spawn Broodlings. |
| `BWR_ORDER_CAST_EMP_SHOCKWAVE` | 122 | Cast EMP Shockwave. |
| `BWR_ORDER_NUKE_WAIT` | 123 | Nuke Wait. |
| `BWR_ORDER_NUKE_TRAIN` | 124 | Nuke Train. |
| `BWR_ORDER_NUKE_LAUNCH` | 125 | Nuke Launch. |
| `BWR_ORDER_NUKE_PAINT` | 126 | Nuke Paint. |
| `BWR_ORDER_NUKE_UNIT` | 127 | Nuke Unit. |
| `BWR_ORDER_CAST_NUCLEAR_STRIKE` | 128 | Cast Nuclear Strike. |
| `BWR_ORDER_NUKE_TRACK` | 129 | Nuke Track. |
| `BWR_ORDER_INITIALIZE_ARBITER` | 130 | Initialize Arbiter. |
| `BWR_ORDER_CLOAK_NEARBY_UNITS` | 131 | Cloak Nearby Units. |
| `BWR_ORDER_PLACE_MINE` | 132 | Place Mine. |
| `BWR_ORDER_RIGHT_CLICK_ACTION` | 133 | Right Click Action. |
| `BWR_ORDER_SUICIDE_UNIT` | 134 | Suicide Unit. |
| `BWR_ORDER_SUICIDE_LOCATION` | 135 | Suicide Location. |
| `BWR_ORDER_SUICIDE_HOLD_POSITION` | 136 | Suicide Hold Position. |
| `BWR_ORDER_CAST_RECALL` | 137 | Cast Recall. |
| `BWR_ORDER_TELEPORT` | 138 | Teleport. |
| `BWR_ORDER_CAST_SCANNER_SWEEP` | 139 | Cast Scanner Sweep. |
| `BWR_ORDER_SCANNER` | 140 | Scanner. |
| `BWR_ORDER_CAST_DEFENSIVE_MATRIX` | 141 | Cast Defensive Matrix. |
| `BWR_ORDER_CAST_PSIONIC_STORM` | 142 | Cast Psionic Storm. |
| `BWR_ORDER_CAST_IRRADIATE` | 143 | Cast Irradiate. |
| `BWR_ORDER_CAST_PLAGUE` | 144 | Cast Plague. |
| `BWR_ORDER_CAST_CONSUME` | 145 | Cast Consume. |
| `BWR_ORDER_CAST_ENSNARE` | 146 | Cast Ensnare. |
| `BWR_ORDER_CAST_STASIS_FIELD` | 147 | Cast Stasis Field. |
| `BWR_ORDER_CAST_HALLUCINATION` | 148 | Cast Hallucination. |
| `BWR_ORDER_HALLUCINATION2` | 149 | Hallucination2. |
| `BWR_ORDER_RESET_COLLISION` | 150 | Reset Collision. |
| `BWR_ORDER_RESET_HARVEST_COLLISION` | 151 | Reset Harvest Collision. |
| `BWR_ORDER_PATROL` | 152 | Patrol. |
| `BWR_ORDER_CTFCOP_INIT` | 153 | CTFCOP Init. |
| `BWR_ORDER_CTFCOP_STARTED` | 154 | CTFCOP Started. |
| `BWR_ORDER_CTFCOP2` | 155 | CTFCOP2. |
| `BWR_ORDER_COMPUTER_AI` | 156 | Computer AI. |
| `BWR_ORDER_ATK_MOVE_EP` | 157 | Atk Move EP. |
| `BWR_ORDER_HARASS_MOVE` | 158 | Harass Move. |
| `BWR_ORDER_AI_PATROL` | 159 | AI Patrol. |
| `BWR_ORDER_GUARD_POST` | 160 | Guard Post. |
| `BWR_ORDER_RESCUE_PASSIVE` | 161 | Rescue Passive. |
| `BWR_ORDER_NEUTRAL` | 162 | Neutral. |
| `BWR_ORDER_COMPUTER_RETURN` | 163 | Computer Return. |
| `BWR_ORDER_INITIALIZE_PSI_PROVIDER` | 164 | Initialize Psi Provider. |
| `BWR_ORDER_SELF_DESTRUCTING` | 165 | Self Destructing. |
| `BWR_ORDER_CRITTER` | 166 | Critter. |
| `BWR_ORDER_HIDDEN_GUN` | 167 | Hidden Gun. |
| `BWR_ORDER_OPEN_DOOR` | 168 | Open Door. |
| `BWR_ORDER_CLOSE_DOOR` | 169 | Close Door. |
| `BWR_ORDER_HIDE_TRAP` | 170 | Hide Trap. |
| `BWR_ORDER_REVEAL_TRAP` | 171 | Reveal Trap. |
| `BWR_ORDER_ENABLE_DOODAD` | 172 | Enable Doodad. |
| `BWR_ORDER_DISABLE_DOODAD` | 173 | Disable Doodad. |
| `BWR_ORDER_WARP_IN` | 174 | Warp In. |
| `BWR_ORDER_MEDIC` | 175 | Medic. |
| `BWR_ORDER_MEDIC_HEAL` | 176 | Medic Heal. |
| `BWR_ORDER_HEAL_MOVE` | 177 | Heal Move. |
| `BWR_ORDER_MEDIC_HOLD_POSITION` | 178 | Medic Hold Position. |
| `BWR_ORDER_MEDIC_HEAL_TO_IDLE` | 179 | Medic Heal To Idle. |
| `BWR_ORDER_CAST_RESTORATION` | 180 | Cast Restoration. |
| `BWR_ORDER_CAST_DISRUPTION_WEB` | 181 | Cast Disruption Web. |
| `BWR_ORDER_CAST_MIND_CONTROL` | 182 | Cast Mind Control. |
| `BWR_ORDER_DARK_ARCHON_MELD` | 183 | Dark Archon Meld. |
| `BWR_ORDER_CAST_FEEDBACK` | 184 | Cast Feedback. |
| `BWR_ORDER_CAST_OPTICAL_FLARE` | 185 | Cast Optical Flare. |
| `BWR_ORDER_CAST_MAELSTROM` | 186 | Cast Maelstrom. |
| `BWR_ORDER_JUNK_YARD_DOG` | 187 | Junk Yard Dog. |
| `BWR_ORDER_FATAL` | 188 | Fatal. |
| `BWR_ORDER_NONE` | 189 | None. |
| `BWR_ORDER_UNKNOWN` | 190 | Unknown. |

### Weapon types

Weapon types as BWAPI 4.4 numbers them: the values of `weapon` and the other columns that name one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_WEAPON_TYPE_GAUSS_RIFLE` | 0 | Gauss Rifle. |
| `BWR_WEAPON_TYPE_GAUSS_RIFLE_JIM_RAYNOR` | 1 | Gauss Rifle Jim Raynor. |
| `BWR_WEAPON_TYPE_C_10_CANISTER_RIFLE` | 2 | C 10 Canister Rifle. |
| `BWR_WEAPON_TYPE_C_10_CANISTER_RIFLE_SARAH_KERRIGAN` | 3 | C 10 Canister Rifle Sarah Kerrigan. |
| `BWR_WEAPON_TYPE_FRAGMENTATION_GRENADE` | 4 | Fragmentation Grenade. |
| `BWR_WEAPON_TYPE_FRAGMENTATION_GRENADE_JIM_RAYNOR` | 5 | Fragmentation Grenade Jim Raynor. |
| `BWR_WEAPON_TYPE_SPIDER_MINES` | 6 | Spider Mines. |
| `BWR_WEAPON_TYPE_TWIN_AUTOCANNONS` | 7 | Twin Autocannons. |
| `BWR_WEAPON_TYPE_HELLFIRE_MISSILE_PACK` | 8 | Hellfire Missile Pack. |
| `BWR_WEAPON_TYPE_TWIN_AUTOCANNONS_ALAN_SCHEZAR` | 9 | Twin Autocannons Alan Schezar. |
| `BWR_WEAPON_TYPE_HELLFIRE_MISSILE_PACK_ALAN_SCHEZAR` | 10 | Hellfire Missile Pack Alan Schezar. |
| `BWR_WEAPON_TYPE_ARCLITE_CANNON` | 11 | Arclite Cannon. |
| `BWR_WEAPON_TYPE_ARCLITE_CANNON_EDMUND_DUKE` | 12 | Arclite Cannon Edmund Duke. |
| `BWR_WEAPON_TYPE_FUSION_CUTTER` | 13 | Fusion Cutter. |
| `BWR_WEAPON_TYPE_GEMINI_MISSILES` | 15 | Gemini Missiles. |
| `BWR_WEAPON_TYPE_BURST_LASERS` | 16 | Burst Lasers. |
| `BWR_WEAPON_TYPE_GEMINI_MISSILES_TOM_KAZANSKY` | 17 | Gemini Missiles Tom Kazansky. |
| `BWR_WEAPON_TYPE_BURST_LASERS_TOM_KAZANSKY` | 18 | Burst Lasers Tom Kazansky. |
| `BWR_WEAPON_TYPE_ATS_LASER_BATTERY` | 19 | ATS Laser Battery. |
| `BWR_WEAPON_TYPE_ATA_LASER_BATTERY` | 20 | ATA Laser Battery. |
| `BWR_WEAPON_TYPE_ATS_LASER_BATTERY_HERO` | 21 | ATS Laser Battery Hero. |
| `BWR_WEAPON_TYPE_ATA_LASER_BATTERY_HERO` | 22 | ATA Laser Battery Hero. |
| `BWR_WEAPON_TYPE_ATS_LASER_BATTERY_HYPERION` | 23 | ATS Laser Battery Hyperion. |
| `BWR_WEAPON_TYPE_ATA_LASER_BATTERY_HYPERION` | 24 | ATA Laser Battery Hyperion. |
| `BWR_WEAPON_TYPE_FLAME_THROWER` | 25 | Flame Thrower. |
| `BWR_WEAPON_TYPE_FLAME_THROWER_GUI_MONTAG` | 26 | Flame Thrower Gui Montag. |
| `BWR_WEAPON_TYPE_ARCLITE_SHOCK_CANNON` | 27 | Arclite Shock Cannon. |
| `BWR_WEAPON_TYPE_ARCLITE_SHOCK_CANNON_EDMUND_DUKE` | 28 | Arclite Shock Cannon Edmund Duke. |
| `BWR_WEAPON_TYPE_LONGBOLT_MISSILE` | 29 | Longbolt Missile. |
| `BWR_WEAPON_TYPE_YAMATO_GUN` | 30 | Yamato Gun. |
| `BWR_WEAPON_TYPE_NUCLEAR_STRIKE` | 31 | Nuclear Strike. |
| `BWR_WEAPON_TYPE_LOCKDOWN` | 32 | Lockdown. |
| `BWR_WEAPON_TYPE_EMP_SHOCKWAVE` | 33 | EMP Shockwave. |
| `BWR_WEAPON_TYPE_IRRADIATE` | 34 | Irradiate. |
| `BWR_WEAPON_TYPE_CLAWS` | 35 | Claws. |
| `BWR_WEAPON_TYPE_CLAWS_DEVOURING_ONE` | 36 | Claws Devouring One. |
| `BWR_WEAPON_TYPE_CLAWS_INFESTED_KERRIGAN` | 37 | Claws Infested Kerrigan. |
| `BWR_WEAPON_TYPE_NEEDLE_SPINES` | 38 | Needle Spines. |
| `BWR_WEAPON_TYPE_NEEDLE_SPINES_HUNTER_KILLER` | 39 | Needle Spines Hunter Killer. |
| `BWR_WEAPON_TYPE_KAISER_BLADES` | 40 | Kaiser Blades. |
| `BWR_WEAPON_TYPE_KAISER_BLADES_TORRASQUE` | 41 | Kaiser Blades Torrasque. |
| `BWR_WEAPON_TYPE_TOXIC_SPORES` | 42 | Toxic Spores. |
| `BWR_WEAPON_TYPE_SPINES` | 43 | Spines. |
| `BWR_WEAPON_TYPE_ACID_SPORE` | 46 | Acid Spore. |
| `BWR_WEAPON_TYPE_ACID_SPORE_KUKULZA` | 47 | Acid Spore Kukulza. |
| `BWR_WEAPON_TYPE_GLAVE_WURM` | 48 | Glave Wurm. |
| `BWR_WEAPON_TYPE_GLAVE_WURM_KUKULZA` | 49 | Glave Wurm Kukulza. |
| `BWR_WEAPON_TYPE_SEEKER_SPORES` | 52 | Seeker Spores. |
| `BWR_WEAPON_TYPE_SUBTERRANEAN_TENTACLE` | 53 | Subterranean Tentacle. |
| `BWR_WEAPON_TYPE_SUICIDE_INFESTED_TERRAN` | 54 | Suicide Infested Terran. |
| `BWR_WEAPON_TYPE_SUICIDE_SCOURGE` | 55 | Suicide Scourge. |
| `BWR_WEAPON_TYPE_PARASITE` | 56 | Parasite. |
| `BWR_WEAPON_TYPE_SPAWN_BROODLINGS` | 57 | Spawn Broodlings. |
| `BWR_WEAPON_TYPE_ENSNARE` | 58 | Ensnare. |
| `BWR_WEAPON_TYPE_DARK_SWARM` | 59 | Dark Swarm. |
| `BWR_WEAPON_TYPE_PLAGUE` | 60 | Plague. |
| `BWR_WEAPON_TYPE_CONSUME` | 61 | Consume. |
| `BWR_WEAPON_TYPE_PARTICLE_BEAM` | 62 | Particle Beam. |
| `BWR_WEAPON_TYPE_PSI_BLADES` | 64 | Psi Blades. |
| `BWR_WEAPON_TYPE_PSI_BLADES_FENIX` | 65 | Psi Blades Fenix. |
| `BWR_WEAPON_TYPE_PHASE_DISRUPTOR` | 66 | Phase Disruptor. |
| `BWR_WEAPON_TYPE_PHASE_DISRUPTOR_FENIX` | 67 | Phase Disruptor Fenix. |
| `BWR_WEAPON_TYPE_PSI_ASSAULT` | 69 | Psi Assault. |
| `BWR_WEAPON_TYPE_PSIONIC_SHOCKWAVE` | 70 | Psionic Shockwave. |
| `BWR_WEAPON_TYPE_PSIONIC_SHOCKWAVE_TZ_ARCHON` | 71 | Psionic Shockwave TZ Archon. |
| `BWR_WEAPON_TYPE_DUAL_PHOTON_BLASTERS` | 73 | Dual Photon Blasters. |
| `BWR_WEAPON_TYPE_ANTI_MATTER_MISSILES` | 74 | Anti Matter Missiles. |
| `BWR_WEAPON_TYPE_DUAL_PHOTON_BLASTERS_MOJO` | 75 | Dual Photon Blasters Mojo. |
| `BWR_WEAPON_TYPE_ANTI_MATTER_MISSILES_MOJO` | 76 | Anti Matter Missiles Mojo. |
| `BWR_WEAPON_TYPE_PHASE_DISRUPTOR_CANNON` | 77 | Phase Disruptor Cannon. |
| `BWR_WEAPON_TYPE_PHASE_DISRUPTOR_CANNON_DANIMOTH` | 78 | Phase Disruptor Cannon Danimoth. |
| `BWR_WEAPON_TYPE_PULSE_CANNON` | 79 | Pulse Cannon. |
| `BWR_WEAPON_TYPE_STS_PHOTON_CANNON` | 80 | STS Photon Cannon. |
| `BWR_WEAPON_TYPE_STA_PHOTON_CANNON` | 81 | STA Photon Cannon. |
| `BWR_WEAPON_TYPE_SCARAB` | 82 | Scarab. |
| `BWR_WEAPON_TYPE_STASIS_FIELD` | 83 | Stasis Field. |
| `BWR_WEAPON_TYPE_PSIONIC_STORM` | 84 | Psionic Storm. |
| `BWR_WEAPON_TYPE_WARP_BLADES_ZERATUL` | 85 | Warp Blades Zeratul. |
| `BWR_WEAPON_TYPE_WARP_BLADES_HERO` | 86 | Warp Blades Hero. |
| `BWR_WEAPON_TYPE_PLATFORM_LASER_BATTERY` | 92 | Platform Laser Battery. |
| `BWR_WEAPON_TYPE_INDEPENDANT_LASER_BATTERY` | 93 | Independant Laser Battery. |
| `BWR_WEAPON_TYPE_TWIN_AUTOCANNONS_FLOOR_TRAP` | 96 | Twin Autocannons Floor Trap. |
| `BWR_WEAPON_TYPE_HELLFIRE_MISSILE_PACK_WALL_TRAP` | 97 | Hellfire Missile Pack Wall Trap. |
| `BWR_WEAPON_TYPE_FLAME_THROWER_WALL_TRAP` | 98 | Flame Thrower Wall Trap. |
| `BWR_WEAPON_TYPE_HELLFIRE_MISSILE_PACK_FLOOR_TRAP` | 99 | Hellfire Missile Pack Floor Trap. |
| `BWR_WEAPON_TYPE_NEUTRON_FLARE` | 100 | Neutron Flare. |
| `BWR_WEAPON_TYPE_DISRUPTION_WEB` | 101 | Disruption Web. |
| `BWR_WEAPON_TYPE_RESTORATION` | 102 | Restoration. |
| `BWR_WEAPON_TYPE_HALO_ROCKETS` | 103 | Halo Rockets. |
| `BWR_WEAPON_TYPE_CORROSIVE_ACID` | 104 | Corrosive Acid. |
| `BWR_WEAPON_TYPE_MIND_CONTROL` | 105 | Mind Control. |
| `BWR_WEAPON_TYPE_FEEDBACK` | 106 | Feedback. |
| `BWR_WEAPON_TYPE_OPTICAL_FLARE` | 107 | Optical Flare. |
| `BWR_WEAPON_TYPE_MAELSTROM` | 108 | Maelstrom. |
| `BWR_WEAPON_TYPE_SUBTERRANEAN_SPINES` | 109 | Subterranean Spines. |
| `BWR_WEAPON_TYPE_WARP_BLADES` | 111 | Warp Blades. |
| `BWR_WEAPON_TYPE_C_10_CANISTER_RIFLE_SAMIR_DURAN` | 112 | C 10 Canister Rifle Samir Duran. |
| `BWR_WEAPON_TYPE_C_10_CANISTER_RIFLE_INFESTED_DURAN` | 113 | C 10 Canister Rifle Infested Duran. |
| `BWR_WEAPON_TYPE_DUAL_PHOTON_BLASTERS_ARTANIS` | 114 | Dual Photon Blasters Artanis. |
| `BWR_WEAPON_TYPE_ANTI_MATTER_MISSILES_ARTANIS` | 115 | Anti Matter Missiles Artanis. |
| `BWR_WEAPON_TYPE_C_10_CANISTER_RIFLE_ALEXEI_STUKOV` | 116 | C 10 Canister Rifle Alexei Stukov. |
| `BWR_WEAPON_TYPE_NONE` | 130 | None. |
| `BWR_WEAPON_TYPE_UNKNOWN` | 131 | Unknown. |

### Upgrade types

Upgrade types as BWAPI 4.4 numbers them: the values of `upgrade_type` and the other columns that name one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_UPGRADE_TYPE_TERRAN_INFANTRY_ARMOR` | 0 | Terran Infantry Armor. |
| `BWR_UPGRADE_TYPE_TERRAN_VEHICLE_PLATING` | 1 | Terran Vehicle Plating. |
| `BWR_UPGRADE_TYPE_TERRAN_SHIP_PLATING` | 2 | Terran Ship Plating. |
| `BWR_UPGRADE_TYPE_ZERG_CARAPACE` | 3 | Zerg Carapace. |
| `BWR_UPGRADE_TYPE_ZERG_FLYER_CARAPACE` | 4 | Zerg Flyer Carapace. |
| `BWR_UPGRADE_TYPE_PROTOSS_GROUND_ARMOR` | 5 | Protoss Ground Armor. |
| `BWR_UPGRADE_TYPE_PROTOSS_AIR_ARMOR` | 6 | Protoss Air Armor. |
| `BWR_UPGRADE_TYPE_TERRAN_INFANTRY_WEAPONS` | 7 | Terran Infantry Weapons. |
| `BWR_UPGRADE_TYPE_TERRAN_VEHICLE_WEAPONS` | 8 | Terran Vehicle Weapons. |
| `BWR_UPGRADE_TYPE_TERRAN_SHIP_WEAPONS` | 9 | Terran Ship Weapons. |
| `BWR_UPGRADE_TYPE_ZERG_MELEE_ATTACKS` | 10 | Zerg Melee Attacks. |
| `BWR_UPGRADE_TYPE_ZERG_MISSILE_ATTACKS` | 11 | Zerg Missile Attacks. |
| `BWR_UPGRADE_TYPE_ZERG_FLYER_ATTACKS` | 12 | Zerg Flyer Attacks. |
| `BWR_UPGRADE_TYPE_PROTOSS_GROUND_WEAPONS` | 13 | Protoss Ground Weapons. |
| `BWR_UPGRADE_TYPE_PROTOSS_AIR_WEAPONS` | 14 | Protoss Air Weapons. |
| `BWR_UPGRADE_TYPE_PROTOSS_PLASMA_SHIELDS` | 15 | Protoss Plasma Shields. |
| `BWR_UPGRADE_TYPE_U_238_SHELLS` | 16 | U 238 Shells. |
| `BWR_UPGRADE_TYPE_ION_THRUSTERS` | 17 | Ion Thrusters. |
| `BWR_UPGRADE_TYPE_TITAN_REACTOR` | 19 | Titan Reactor. |
| `BWR_UPGRADE_TYPE_OCULAR_IMPLANTS` | 20 | Ocular Implants. |
| `BWR_UPGRADE_TYPE_MOEBIUS_REACTOR` | 21 | Moebius Reactor. |
| `BWR_UPGRADE_TYPE_APOLLO_REACTOR` | 22 | Apollo Reactor. |
| `BWR_UPGRADE_TYPE_COLOSSUS_REACTOR` | 23 | Colossus Reactor. |
| `BWR_UPGRADE_TYPE_VENTRAL_SACS` | 24 | Ventral Sacs. |
| `BWR_UPGRADE_TYPE_ANTENNAE` | 25 | Antennae. |
| `BWR_UPGRADE_TYPE_PNEUMATIZED_CARAPACE` | 26 | Pneumatized Carapace. |
| `BWR_UPGRADE_TYPE_METABOLIC_BOOST` | 27 | Metabolic Boost. |
| `BWR_UPGRADE_TYPE_ADRENAL_GLANDS` | 28 | Adrenal Glands. |
| `BWR_UPGRADE_TYPE_MUSCULAR_AUGMENTS` | 29 | Muscular Augments. |
| `BWR_UPGRADE_TYPE_GROOVED_SPINES` | 30 | Grooved Spines. |
| `BWR_UPGRADE_TYPE_GAMETE_MEIOSIS` | 31 | Gamete Meiosis. |
| `BWR_UPGRADE_TYPE_METASYNAPTIC_NODE` | 32 | Metasynaptic Node. |
| `BWR_UPGRADE_TYPE_SINGULARITY_CHARGE` | 33 | Singularity Charge. |
| `BWR_UPGRADE_TYPE_LEG_ENHANCEMENTS` | 34 | Leg Enhancements. |
| `BWR_UPGRADE_TYPE_SCARAB_DAMAGE` | 35 | Scarab Damage. |
| `BWR_UPGRADE_TYPE_REAVER_CAPACITY` | 36 | Reaver Capacity. |
| `BWR_UPGRADE_TYPE_GRAVITIC_DRIVE` | 37 | Gravitic Drive. |
| `BWR_UPGRADE_TYPE_SENSOR_ARRAY` | 38 | Sensor Array. |
| `BWR_UPGRADE_TYPE_GRAVITIC_BOOSTERS` | 39 | Gravitic Boosters. |
| `BWR_UPGRADE_TYPE_KHAYDARIN_AMULET` | 40 | Khaydarin Amulet. |
| `BWR_UPGRADE_TYPE_APIAL_SENSORS` | 41 | Apial Sensors. |
| `BWR_UPGRADE_TYPE_GRAVITIC_THRUSTERS` | 42 | Gravitic Thrusters. |
| `BWR_UPGRADE_TYPE_CARRIER_CAPACITY` | 43 | Carrier Capacity. |
| `BWR_UPGRADE_TYPE_KHAYDARIN_CORE` | 44 | Khaydarin Core. |
| `BWR_UPGRADE_TYPE_ARGUS_JEWEL` | 47 | Argus Jewel. |
| `BWR_UPGRADE_TYPE_ARGUS_TALISMAN` | 49 | Argus Talisman. |
| `BWR_UPGRADE_TYPE_CADUCEUS_REACTOR` | 51 | Caduceus Reactor. |
| `BWR_UPGRADE_TYPE_CHITINOUS_PLATING` | 52 | Chitinous Plating. |
| `BWR_UPGRADE_TYPE_ANABOLIC_SYNTHESIS` | 53 | Anabolic Synthesis. |
| `BWR_UPGRADE_TYPE_CHARON_BOOSTERS` | 54 | Charon Boosters. |
| `BWR_UPGRADE_TYPE_UPGRADE_60` | 60 | Upgrade 60. |
| `BWR_UPGRADE_TYPE_NONE` | 61 | None. |
| `BWR_UPGRADE_TYPE_UNKNOWN` | 62 | Unknown. |

### Tech types

Tech types as BWAPI 4.4 numbers them: the values of `tech_type` and the other columns that name one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_TECH_TYPE_STIM_PACKS` | 0 | Stim Packs. |
| `BWR_TECH_TYPE_LOCKDOWN` | 1 | Lockdown. |
| `BWR_TECH_TYPE_EMP_SHOCKWAVE` | 2 | EMP Shockwave. |
| `BWR_TECH_TYPE_SPIDER_MINES` | 3 | Spider Mines. |
| `BWR_TECH_TYPE_SCANNER_SWEEP` | 4 | Scanner Sweep. |
| `BWR_TECH_TYPE_TANK_SIEGE_MODE` | 5 | Tank Siege Mode. |
| `BWR_TECH_TYPE_DEFENSIVE_MATRIX` | 6 | Defensive Matrix. |
| `BWR_TECH_TYPE_IRRADIATE` | 7 | Irradiate. |
| `BWR_TECH_TYPE_YAMATO_GUN` | 8 | Yamato Gun. |
| `BWR_TECH_TYPE_CLOAKING_FIELD` | 9 | Cloaking Field. |
| `BWR_TECH_TYPE_PERSONNEL_CLOAKING` | 10 | Personnel Cloaking. |
| `BWR_TECH_TYPE_BURROWING` | 11 | Burrowing. |
| `BWR_TECH_TYPE_INFESTATION` | 12 | Infestation. |
| `BWR_TECH_TYPE_SPAWN_BROODLINGS` | 13 | Spawn Broodlings. |
| `BWR_TECH_TYPE_DARK_SWARM` | 14 | Dark Swarm. |
| `BWR_TECH_TYPE_PLAGUE` | 15 | Plague. |
| `BWR_TECH_TYPE_CONSUME` | 16 | Consume. |
| `BWR_TECH_TYPE_ENSNARE` | 17 | Ensnare. |
| `BWR_TECH_TYPE_PARASITE` | 18 | Parasite. |
| `BWR_TECH_TYPE_PSIONIC_STORM` | 19 | Psionic Storm. |
| `BWR_TECH_TYPE_HALLUCINATION` | 20 | Hallucination. |
| `BWR_TECH_TYPE_RECALL` | 21 | Recall. |
| `BWR_TECH_TYPE_STASIS_FIELD` | 22 | Stasis Field. |
| `BWR_TECH_TYPE_ARCHON_WARP` | 23 | Archon Warp. |
| `BWR_TECH_TYPE_RESTORATION` | 24 | Restoration. |
| `BWR_TECH_TYPE_DISRUPTION_WEB` | 25 | Disruption Web. |
| `BWR_TECH_TYPE_UNUSED_26` | 26 | Unused 26. |
| `BWR_TECH_TYPE_MIND_CONTROL` | 27 | Mind Control. |
| `BWR_TECH_TYPE_DARK_ARCHON_MELD` | 28 | Dark Archon Meld. |
| `BWR_TECH_TYPE_FEEDBACK` | 29 | Feedback. |
| `BWR_TECH_TYPE_OPTICAL_FLARE` | 30 | Optical Flare. |
| `BWR_TECH_TYPE_MAELSTROM` | 31 | Maelstrom. |
| `BWR_TECH_TYPE_LURKER_ASPECT` | 32 | Lurker Aspect. |
| `BWR_TECH_TYPE_UNUSED_33` | 33 | Unused 33. |
| `BWR_TECH_TYPE_HEALING` | 34 | Healing. |
| `BWR_TECH_TYPE_NONE` | 44 | None. |
| `BWR_TECH_TYPE_NUCLEAR_STRIKE` | 45 | Nuclear Strike. |
| `BWR_TECH_TYPE_UNKNOWN` | 46 | Unknown. |

### Player types

Player types as BWAPI 4.4 numbers them: the values of `player_type` and the other columns that name one.

| Name | Value | Meaning |
|---|---|---|
| `BWR_PLAYER_TYPE_NONE` | 0 | None. |
| `BWR_PLAYER_TYPE_COMPUTER` | 1 | Computer. |
| `BWR_PLAYER_TYPE_PLAYER` | 2 | Player. |
| `BWR_PLAYER_TYPE_RESCUE_PASSIVE` | 3 | Rescue Passive. |
| `BWR_PLAYER_TYPE_RESCUE_ACTIVE` | 4 | Rescue Active. |
| `BWR_PLAYER_TYPE_EITHER_PREFER_COMPUTER` | 5 | Either Prefer Computer. |
| `BWR_PLAYER_TYPE_EITHER_PREFER_HUMAN` | 6 | Either Prefer Human. |
| `BWR_PLAYER_TYPE_NEUTRAL` | 7 | Neutral. |
| `BWR_PLAYER_TYPE_CLOSED` | 8 | Closed. |
| `BWR_PLAYER_TYPE_OBSERVER` | 9 | Observer. |
| `BWR_PLAYER_TYPE_PLAYER_LEFT` | 10 | Player Left. |
| `BWR_PLAYER_TYPE_COMPUTER_LEFT` | 11 | Computer Left. |
| `BWR_PLAYER_TYPE_UNKNOWN` | 12 | Unknown. |
