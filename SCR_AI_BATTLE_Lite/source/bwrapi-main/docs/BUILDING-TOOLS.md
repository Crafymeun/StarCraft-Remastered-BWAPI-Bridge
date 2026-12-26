# Building tools on BWRAPI

[한국어](BUILDING-TOOLS.ko.md)

For programs that are not BWAPI bots: a launcher that starts games and runs matches, a spectator overlay, a replay analyzer, a training environment. They use the C ABI 1.0 of `bwrapi.dll`. This page chooses the interface, says what the C ABI covers, and follows one program from starting the game to the result of the match.

Every function, status code and column is in the [C ABI reference](C-ABI.md). Look a task up first in its [Find a call by task](C-ABI.md#find-a-call-by-task) table, which names C functions. The same call in Python and .NET:

- **Python**: a `Session` method named as the function without `bwr_` (`bwr_lobby_create` is `session.lobby_create`).
- **.NET**: a `BwrSession` method with the same name in PascalCase (`BwrSession.LobbyCreate`).
- Calls that need no session are module functions in Python and static methods in .NET. A few names differ:

| C | Python (`bwrapi.native`) | .NET (`BwrSession`) |
|---|---|---|
| `bwr_start` | `Session.start_game` | `StartGame` |
| `bwr_open`, `bwr_open_self` | `Session.open` (`bwr_open_self` has no Python name) | `Open`, `OpenSelf` |
| `bwr_acquire`, `bwr_acquire_last` | `acquire`, `acquire_last` (return `None` when there is no frame) | `TryAcquire`, `TryAcquireLast` |
| `bwr_release`, `bwr_close` | the end of a `with` block, or `release()`, `close()` | `Dispose` |
| `bwr_inject` | `native.inject` | `Inject`, and `InjectDll` for the in-game DLL alone |
| `bwr_games`, `bwr_dat_read`, `bwr_picture_read` | `native.games`, `native.dat_read`, `native.picture_read` | `Games`, `DatRead`, `PictureRead` |
| `bwr_config_string`, `bwr_config_int`, `bwr_instance_number` | `native.config_string`, `native.config_int`, `native.instance_number` | `ConfigString`, `ConfigInt`, `InstanceNumber` |
| `bwr_result_message` | `result_message`, or `Outcome.message` | `BwrOutcome.Message` |
| The four `bwr_*_callback_set` calls | none (Python cannot run on the game's thread) | `FrameCallbackSet`, `LoopCallbackSet`, `InputCallbackSet`, `RenderCallbackSet` |

Contents: [Choose an interface](#choose-an-interface) · [What the C ABI covers](#what-the-c-abi-covers) · [What this session can do](#what-this-session-can-do) · [Started or attached](#started-or-attached) · [From start to result](#from-start-to-result) · [Four kinds of tool](#four-kinds-of-tool) · [Drawing and input](#drawing-and-input) · [Events and sounds](#events-and-sounds) · [A tab on the settings screen](#a-tab-on-the-settings-screen) · [Playing through your own server](#playing-through-your-own-server) · [Joining LAN games across networks](#joining-lan-games-across-networks) · [Starting a match without the lobby](#starting-a-match-without-the-lobby) · [Examples by step](#examples-by-step)

## Choose an interface

| You need | Use |
|---|---|
| Unit objects, `can*` checks, BWAPI events and latency compensation | A BWAPI 4.4 bot on `bwrapi-bwapi`, not the C ABI ([bwapi/README.md](../bwapi/README.md)) |
| The game's own values as column tables (units, players, map, orders, sprites, rule tables, replay data) | The C ABI: `bwr_open`, `bwr_subscribe`, `bwr_step`, `bwr_acquire`, `bwr_release` |
| Commands with results, the player's selection and groups, keys and mouse | The C ABI with the in-game DLL in the game (`bwr_submit`, `bwr_result_poll`, `bwr_key`, `bwr_mouse`) |
| Start the game, drive its menus and lobby, join Battle.net | `bwr_start`, `bwr_stage`, `bwr_capabilities`, `bwr_lobby_*`, `bwr_menu_*`, `bwr_panel_*` |
| Start a match your program decides, with no lobby screen | `bwr_match_start` ([details](#starting-a-match-without-the-lobby)) |
| Draw on the game screen, hide or tint its interface, take the player's mouse and keyboard | The C ABI from your own program, with the in-game DLL in the game (`bwr_open`, `bwr_draw`, `bwr_image_set`, `bwr_font_set`, `bwr_text_size`, `bwr_ui_hide`, `bwr_tint_set`, `bwr_input_capture`, `bwr_input_poll`, `bwr_render_wait`; [details](#drawing-and-input)), or from a module inside the game (`bwr_open_self`) |
| Put your tool's settings on the game's own settings screen, or other HTML into the game's web panel pages | The C ABI with the in-game DLL (`bwr_panel_html_set`; [details](#a-tab-on-the-settings-screen)) |
| Follow what happens in the match (units made, lost or attacked, research, pings) without comparing the tables of every frame, play your own sounds, mute or replace the game's | The C ABI with the in-game DLL (`bwr_events_subscribe`, `bwr_events_poll`, `bwr_sound_set`, `bwr_sound_play`, `bwr_sound_rule`; [details](#events-and-sounds)) |
| Run code on the game's thread (frame, loop, input and render callbacks) | An in-game module: your own DLL running in the game (`bwr_open_self`, `bwr_frame_callback_set`, `bwr_input_callback_set`, `bwr_render_callback_set`) |

The numbers the columns hold have names in each language: a `unit_type` of 7 is `BWR_UNIT_TYPE_TERRAN_SCV` in C, `abi.UNIT_TYPE_TERRAN_SCV` in Python and `UnitType.TerranScv` in .NET, and so for orders, weapon types, upgrade types, tech types and player types ([Type numbers](C-ABI.md#type-numbers)).

The C ABI is one interface in three languages:

| Language | Package | Notes |
|---|---|---|
| C, C++ | `bwrapi.h`, `bwrapi.lib` and `bwrapi.dll` in the [C/C++ zip](../README.md#install) | Every call. `bwrapi.h` also has a constructor `bwr_command_<kind>(...)` for each command. An in-game module is a DLL built with it |
| Python | `bwrapi.native` ([Python guide](PYTHON.md)) | `Session` wraps every call a Python program can make, the drawing and input ones (`draw`, `image_set`, `font_set`, `text_size`, `ui_hide`, `input_capture`, `input_poll`, ...) the chat ones and the four callbacks included, and `abi.command_<kind>(...)` builds the commands. 64-bit Python only; it starts and reads x86 and x64 games |
| .NET 10 | `BwrApi.Client` ([README](../dotnet/BwrApi.Client/README.md)) | `BwrSession` wraps the calls, with `BwrRequest.WaitAsync`, `BwrCommandBatch` for commands and the callbacks for a NativeAOT in-game module (x64 games only: .NET NativeAOT does not support x86 Windows). An x64 or an x86 process |

A program of either bit width can use the C ABI. An x64 program reads x64 and x86 games; an x86 program reads only x86 games (`bwr_open` of an x64 game returns `BWR_UNSUPPORTED`), and an x86 program cannot start an x64 game with `bwr_start`.

## What the C ABI covers

| Task | Needs | Notes |
|---|---|---|
| Read the game state | Nothing in the game | `bwr_open(pid)` reads the game's memory. With the in-game DLL in the game, the session copies the frames the game thread publishes at the frame boundary instead; the tables are the same. Without the DLL, a read can catch a frame the game is still updating (`BWR_FRAME_FLAG_TORN`) |
| Find the games that run | Nothing in the game | `bwr_games` (`native.games()`, `BwrSession.Games()`) lists every running StarCraft process with its process id, its bit width, whether the in-game DLL runs in it and its window handle. It needs no session. No call ends a game: a program that is done with one it started ends that process with the system's own call |
| Read unit, weapon, upgrade and tech values and icon numbers without a match | Nothing in the game, no session | `bwr_dat_read(game, sources, &frame)` reads the `BWR_SOURCE_DAT_*` tables from the data files of a game install (its executable or folder) into a frame that `bwr_release` frees. The values are the files' own, without the changes a match makes ([`bwr_dat_read`](C-ABI.md#bwr_dat_read)) |
| Read the result of a match after it ended | Nothing in the game | `bwr_acquire_last` gives the last frame the game published of the match that ended last: the tables subscribed before the match ended, `victory` and `local_result` among them ([step 6](#from-start-to-result)) |
| Start a game with the in-game DLL in it | `bwr_start` | Loaded before the game's own code runs ([Started or attached](#started-or-attached)). Options: arguments, working folder, extra environment variables per game, and a flag that lets several games of one executable run together |
| Put the in-game DLL into a running game | `bwrapi-inject`, `bwr_inject` (with NULL for the module and the export it puts in this DLL), `Session.attach`, `BwrSession.Attach`, or any launcher command | Needed for commands, requests, and in-game modules |
| Single player, LAN and Battle.net lobbies | The in-game DLL | Host or join; computer slots; the match start. Battle.net: hosting with a map of the Maps folder and a game type, joining a listed public game by name or a private one with its password ([details](../bwapi/docs/BWAPI-COMPATIBILITY.md#battlenet)) |
| Change the latency or turn rate of a network match | The in-game DLL | `BWR_COMMAND_SET_LATENCY` and `BWR_COMMAND_SET_TURN_RATE`: every game of the match takes the value at the same frame, and a game that is not a network match ends the command `FAILED` ([Commands](C-ABI.md#game-commands)). In a match through your relay, `BWR_COMMAND_SET_NET_DEPTH` sets this game's own depth, down to 1 turn ([Depth](BWAPI-INI.md#depth)) |
| Menus the lobby calls do not cover | The in-game DLL | `bwr_menu_read`, `bwr_menu_press`, `bwr_menu_select`, `bwr_menu_hide`; the Battle.net web panels through `bwr_panel_*`. Each row of `bwr_menu_read` has the control's rectangle in game screen pixels and its type (`kind`) ([`BwrMenuControl`](C-ABI.md#bwrmenucontrol)). `text` is the game's text as it is, so a shortcut letter may stand before the label |
| Orders, selection, groups, game commands | The in-game DLL | Results come from `bwr_result_poll` or `bwr_result_wait`, and `bwr_result_message` says why one did not end `OK`. `BWR_RESULT_OK` means the game's function was called; the effect shows in later frames ([Architecture, section 4](ARCHITECTURE.md#4-commands)). |
| Watch a replay or an observer slot | Nothing to read; the in-game DLL to control | Frames carry `BWR_FRAME_FLAG_REPLAY` or `BWR_FRAME_FLAG_OBSERVER` and `local_player` 255. The viewer's controls are commands: `SELECT` of any player's units, `SET_VISION` to show or hide a player's vision, `SET_REVEAL_ALL`, `SET_SCREEN_POSITION`, `SEEK_REPLAY`, `SET_SPEED`, `PAUSE`; `BWR_SOURCE_SELECTION` and `Game.viewed_players` and `reveal_all` read what the screen shows. `bwr_replay_commands` lists the commands of a match or replay; `BWR_SOURCE_REPLAY_HEADER` has the replay's header |
| Save a match, copy a file out of the game | The in-game DLL | `bwr_game_save`, `bwr_file_copy` |
| Draw, hide or tint the interface, filter the screen, take the player's input | The in-game DLL in the game | `BWR_CAP_SCREEN`, for a `bwr_open` session of another process as for a `bwr_open_self` session; a session of another process gets `BWR_NO_DLL` in a game without the DLL ([Drawing and input](#drawing-and-input)) |
| Register a callback | An in-game module | The four callbacks work only on a `bwr_open_self` session (`BWR_CAP_CALLBACKS`); a session from `bwr_open` gets `BWR_UNSUPPORTED` |
| Draw at the resolution the game renders in: rounded and soft-edged shapes, images, text in an installed font, shapes on a map point, measured text | The in-game DLL in the game | `BwrDrawList.resolution` `BWR_RESOLUTION_RENDER`, `bwr_image_set`, `bwr_image_share`, `bwr_font_set`, `BWR_COORDINATES_MAP_ANCHOR`, `bwr_text_size` ([Drawing and input](#drawing-and-input)). `Viewport.render_width`, `render_height` and `hd` give the size and the graphics |
| Read or apply `bwapi.ini` | `bwr_config_apply` needs the in-game DLL | `bwr_config_string` and `bwr_config_int` read a key for the process that calls them (so an in-game module). `bwr_config_apply` is a request that has the in-game DLL apply the menus, seed, drop, window and replay save, from inside the game or from another process; nothing applies them before a session asks. The BWAPI server asks when it starts |
| Play a network match through your own server | A game with code patches (one BWRAPI started) | [`[relay]`](#playing-through-your-own-server) |
| Join LAN games across networks | Any game with the in-game DLL | [`[relay] room`](#joining-lan-games-across-networks) |
| Start a network match without the lobby, with the players, slots, races, map and seed your program decides | The in-game DLL; `[relay]` for more than one person | [`bwr_match_start`](#starting-a-match-without-the-lobby): a person and computers in any game with the in-game DLL, more than one person in a game BWRAPI started |

What BWRAPI does not do: it runs on Windows only; a build of the game other than 1.23.10.13515 is refused; and on Battle.net only hosting a game and joining a listed one are driven.

## What this session can do

`bwr_capabilities` returns bits for what this session and its game can do now, so a program asks for the bit instead of finding out through a failed call. A call that needs a bit fails while the bit is 0, with the status named below.

| Bit | Value | Set when | Without it |
|---|---|---|---|
| `BWR_CAP_COMMANDS` | 1 | The game runs the in-game DLL of this build | `bwr_submit`, the requests, the result calls, `bwr_mouse` and `bwr_key` with a modifier fail with `BWR_NO_DLL` |
| `BWR_CAP_CALLBACKS` | 2 | A `bwr_open_self` session in a process that runs the frame hook | The four callbacks fail with `BWR_UNSUPPORTED` |
| `BWR_CAP_SCREEN` | 4 | The session can draw and take the player's input: the game runs the in-game DLL of this build, for a `bwr_open` session of another process too | `bwr_draw`, `bwr_image_set`, `bwr_image_share`, `bwr_image_game`, `bwr_image_state`, `bwr_font_set`, `bwr_text_size`, `bwr_ui_hide`, `bwr_filter_set`, `bwr_input_capture` and `bwr_render_wait` fail with `BWR_NO_DLL`, or `BWR_UNSUPPORTED` in a process that runs no frame hook |
| `BWR_CAP_CHAT` | 8 | The session can capture chat | `bwr_chat_capture` fails with `BWR_NO_DLL` or `BWR_UNSUPPORTED` |
| `BWR_CAP_EVERY_FRAME` | 16 | The game has code patches: a frame callback runs on every game frame, a loop callback once per frame time on the steps that advance none (a paused match, a paused or finished replay) | A frame callback runs once per pass of the game's loop; the watch thread posts the loop callback's passes |
| `BWR_CAP_RELAY` | 32 | The game hooked its turn functions for your relay: its network matches take their turns from it and wait for it while it is not reached (needs `EVERY_FRAME`) | The game uses its own network |
| `BWR_CAP_LAN_TUNNEL` | 64 | The game is in the room of your relay that `[relay] room` names: its LAN rooms and LAN datagrams go through the relay | The game lists the LAN rooms of its own network only |
| `BWR_CAP_SCREEN_PARTS` | 128 | Besides `SCREEN`, the game's build is one whose own screen parts the in-game DLL tells apart in the game's draw queue | `bwr_tint_set`, `bwr_cursor_scale`, `bwr_cursor_read`, `bwr_target_read`, `bwr_target_unwatch`, `bwr_world_height`, `bwr_unexplored_shade` and the `bwr_ui_hide` parts past `BWR_PART_HUD` fail with `BWR_UNSUPPORTED`, and a shape placed on a `target` draws nothing |
| `BWR_CAP_COMPOSER` | 256 | The game's Direct3D 11 device composes what the game's renderer draws: it is set once the first sprite, `BWR_RESOLUTION_RENDER` list or image of any session asked for the device at a screen update | Rounded, faded and smoothed shapes and `bwr_image_share` textures are drawn as rectangles of the game's renderer, or not at all |
| `BWR_CAP_EVENTS` | 512 | The in-game DLL tells game events, for a `bwr_open` session of another process too | `bwr_events_subscribe` and `bwr_events_poll` fail with `BWR_NO_DLL`, or `BWR_UNSUPPORTED` in a process that runs no frame hook |
| `BWR_CAP_SOUND` | 1024 | The in-game DLL plays the sessions' sounds | `bwr_sound_set` and `bwr_sound_play` fail as the event calls do |
| `BWR_CAP_GAME_SOUNDS` | 2048 | The in-game DLL detoured the game's sound play function when it installed, which it does in a game BWRAPI started (as for `BWR_CAP_EVERY_FRAME`), not in one it attached to later | `bwr_sound_rule` and the `BWR_EVENT_GAME_SOUND` event fail with `BWR_UNSUPPORTED` |
| `BWR_CAP_PANEL_HTML` | 4096 | The in-game DLL detoured the game's Winsock sends when it installed, early or late, so HTML goes into the game's web panel pages, for a `bwr_open` session of another process too | `bwr_panel_html_set` fails with `BWR_UNSUPPORTED`, or `BWR_NO_DLL` in a game without the DLL |

Python reads them with `session.capabilities() & abi.CAP_COMMANDS`; .NET returns the flags enum `BwrCapabilities` from `Capabilities()`.

Status codes have one meaning each ([Status codes](C-ABI.md#status-codes)):

- `BWR_GONE`: the game process exited, or no process has the id. A retry loop stops on `GONE` and on nothing else.
- `BWR_FAILED`: read the message.
- `BWR_UNSUPPORTED`: calling again changes nothing.
- `BWR_NO_DLL`: wait for the in-game DLL, or load it.

Python raises a subclass of `NativeCallError` for each (`GameExitedError`, `CallFailedError`, `UnsupportedError`, `NoInGameDllError`, `OtherGameError`); .NET throws `BwrException` with the status in `Status`.

## Started or attached

How the in-game DLL got into the game decides a few things, in x64 and x86 games alike. A game BWRAPI started loads `bwrapi.dll` before its own code runs (early injection). Only such a game takes *code patches*: small changes to a few of the game's instructions in memory, so that the DLL is called on every step of the match loop, before a match is left, and at every repair and refund. `BWR_CAP_EVERY_FRAME` says a game has them. Why an attached game cannot: [Architecture, Code patches](ARCHITECTURE.md#code-patches).

| | BWRAPI started the game | BWRAPI attached to a running game |
|---|---|---|
| How | `bwr_start` (Python `Session.start_game`, .NET `BwrSession.StartGame`) | A game you started yourself (Battle.net or directly): `bwr_inject`, `bwrapi-inject`, Python `Session.attach`, .NET `BwrSession.Attach` |
| When `bwrapi.dll` loads | Before the game's own code runs (early) | While the game runs (late) |
| Code patches | Yes | None |
| An in-game module's loop callback while a match or replay is paused, or a replay has ended | Called by the steps of the game's match loop | Called by the in-game DLL's watch thread, once per frame time of the game's speed |
| `[relay]` keys that carry a match's turns (`server`, `depth`) | Work | No effect |
| `bwr_match_start` with more than one person | Works | `BWR_UNSUPPORTED` |
| `bwr_match_start` with one person and computers | Works | Works |
| `bwr_sound_rule`, `BWR_EVENT_GAME_SOUND` | Work | `BWR_UNSUPPORTED` |
| `[relay] room` ([LAN tunnel](#joining-lan-games-across-networks)) | Works | Works |

Everything else works the same either way. Reading with `bwr_open` needs no injection at all.

## From start to result

One game, from the process to the result of its match. The Python column is [`examples/python/abi_lobby.py`](../examples/python/abi_lobby.py) and [`abi_match_result.py`](../examples/python/abi_match_result.py), which run this flow; the .NET names are `BwrSession` methods, and [LobbyAutomation](../examples/dotnet/LobbyAutomation/Program.cs) and [MatchResult](../examples/dotnet/MatchResult/Program.cs) run it.

| Step | C | Python (`bwrapi.native`) | .NET |
|---|---|---|---|
| 1. Start the game, or attach | `bwr_start(&options, &pid)` with a `BwrStartOptions`; or `bwr_inject(pid, NULL, NULL)` into a game that runs | `Session.start_game(exe, environment=..., other_instances=...)`; or `Session.attach(pid)` | `BwrSession.StartGame(new BwrGameStartOptions(exe) { ... })`; or `BwrSession.Attach(pid, timeout)` |
| 2. Wait for the in-game DLL | `bwr_open(pid)`, then `bwr_capabilities` until `BWR_CAP_COMMANDS` | `Session.open_with_commands(pid, timeout_ms)` (`attach` does it) | `BwrSession.OpenWithCommands(pid, timeout)` (`Attach` does it) |
| 3. Wait for the menu | `bwr_stage` until `BWR_STAGE_MENU` with `BWR_STAGE_FLAG_IMAGES_READY` | `session.stage()` | `Stage()` |
| 4. Open and start the lobby, or start the match without it | `bwr_lobby_create`, `bwr_lobby_set_slot`, `bwr_lobby_read`, `bwr_lobby_start`, or `bwr_match_start`; each returns an id for `bwr_result_wait` | `lobby_create(...)`, `lobby_set_slot(...)`, `lobby_read()`, `lobby_start()`, or `match_start(...)`; each returns a `Request`, `.wait(ms)` gives an `Outcome(state, frame_hint, message)` | `LobbyCreate`, `LobbySetSlot`, `LobbyRead`, `LobbyStart`, or `MatchStart`; each returns a `BwrRequest`, `Wait(timeout)` gives a `BwrOutcome` |
| 5. Play: read and command | `bwr_subscribe`, then `bwr_step`, `bwr_acquire`, `bwr_release`; `bwr_submit` of `bwr_command_<kind>(...)`, then `bwr_result_wait` | `subscribe`, `step`, `acquire`; `submit(abi.command_<kind>(...))`, `result_wait(id)` | `Subscribe`, `Step`, `TryAcquire`; `Submit(batch)` of a `BwrCommandBatch`, `ResultWait(id, timeout)` |
| 6. The end and the result | `bwr_acquire_last`: `BWR_SOURCE_PLAYERS` column `victory`, `BWR_SOURCE_GAME` column `local_result` | `session.acquire_last()` | `TryAcquireLast(out lease)` |
| 7. Next match or exit | Back to step 4, or close the session; `BWR_GONE` once the game exits | the same | the same |

Notes for each step:

1. `bwr_start` starts the game with `bwrapi.dll` loaded as it starts up. `BwrStartOptions` holds:
   - `executable`, `directory`, and `bwrapi` (NULL: the DLL that holds the function).
   - `arguments`: NULL gives the game `-launch` ([why](TROUBLESHOOTING.md#the-game-closes-as-soon-as-it-starts)); a string, the empty one included, is used as it is.
   - `environment`: `NAME=value` variables added to the game's environment. A game's `bwapi.ini` settings can come as `BWAPI_CONFIG_<SECTION>__<KEY>` variables, so each game gets its own.
   - `flags`: `BWR_START_FLAG_OTHER_INSTANCES` lets a game start while others from the same executable run; set it on every start after the first. Without it, `bwr_start` returns `BWR_OTHER_GAME` and starts nothing while another StarCraft runs.

   `bwr_start` returns `BWR_FAILED` with the Windows error when the game cannot be started, and then no game is left. A game that already runs gets the DLL from `bwrapi-inject <pid> <folder>\bwrapi.dll` or `bwr_inject` ([Architecture, Injection](ARCHITECTURE.md#injection)).
2. A session opened before the DLL is in sends commands and requests once it is in. Stop waiting on `BWR_INSTALL_FAILED` (the message says why; it will not install later), `BWR_NO_DLL` with a message about another build (a `bwrapi.dll` of another build than your program), `BWR_UNSUPPORTED_BUILD` and `BWR_GONE`; `BWR_FAILED` from `bwr_open` means the process cannot be opened, often [different privilege levels](TROUBLESHOOTING.md#access-is-denied).
3. The menus take no request before `BWR_STAGE_FLAG_IMAGES_READY`. The stages are `STARTUP`, `MENU`, `LOADING`, `MATCH` and `ENDING`; the score screen is `MENU`, and the result dialog of a decided match stands over the running match (`MATCH`). `bwr_stage` reads the game's memory, so it works from any process, with or without the DLL. A game BWRAPI started applies `bwapi.ini` only when a session asks: call `bwr_config_apply` (Python `session.config_apply()`, .NET `ConfigApply()`) and wait for its result before the lobby, if you want its `auto_menu`, seed, speed or replay-save keys (the BWAPI server asks on its own). The request ends `BWR_RESULT_FAILED` naming the detour when one the replay save name or the seed override needs does not stand; the rest still applies, and calling again tries that detour again.
4. A request ends `BWR_RESULT_OK` only once its effect shows in the game, and `BWR_RESULT_FAILED` otherwise, with its reason from `bwr_result_message` (a sentence, the game's own message among them). Python and .NET put the reason in the `message` of the outcome. The requests that drive the menus run one after another in the order they came; `bwr_lobby_cancel` backs out of the lobby screens and ends them. Slot, move and start requests act on the lobby the game shows, whether a request or the player opened it. Modes: `BWR_LOBBY_SINGLE_PLAYER`, `BWR_LOBBY_LAN_HOST`, `BWR_LOBBY_LAN_JOIN`, `BWR_LOBBY_BATTLE_NET_HOST`, `BWR_LOBBY_BATTLE_NET_JOIN`. The lobby has 8 player slots and 4 observer slots (`bwr_lobby_move`). The races have constants (`BWR_RACE_ZERG`, `BWR_RACE_TERRAN`, `BWR_RACE_PROTOSS`, `BWR_RACE_RANDOM`; Python `abi.RACE_*`, .NET `BwrRace`).
5. `bwr_step` returns `BWR_NOT_IN_GAME` outside a match and `BWR_TIMEOUT` when no new frame came (a paused game steps no frame); `bwr_acquire` can return `BWR_TIMEOUT` once when a match runs but cannot be read just now. Hold a frame until `bwr_release`, and use a session from one thread at a time. Commands need no acquired frame. The generated constructors fill a `BwrCommand` of a kind from the fields it reads; pass them to `bwr_submit` with `sizeof(BwrCommand)`. Each command reads `BWR_RESULT_PENDING` until the frame boundary runs it.
6. The end and the result:
   - **Decided**: a player's `victory` in `BWR_SOURCE_PLAYERS` reads `BWR_VICTORY_WON` (3, victory) or a value whose bit is set in the mask `BWR_VICTORY_DEFEATS` (1, 2, 4 or 6, defeat), from the frame the match is decided.
   - **A decided match does not end by itself**: the game puts its result dialog over the match and waits for the player. The stage stays `BWR_STAGE_MATCH`, a single player match stops stepping soon after (`bwr_step` returns `BWR_TIMEOUT`), and a lobby request ends `BWR_RESULT_FAILED` with "a match is running".
   - **Leaving**: a program that runs matches unattended sends `BWR_COMMAND_LEAVE` once it reads the decision; the dialog needs no press. In a game that runs the BWAPI server, the server presses the dialog ([`auto_restart`](BWAPI-INI.md#auto_menu)).
   - **The result after the match**: **subscribe to `BWR_SOURCE_PLAYERS | BWR_SOURCE_GAME` before the match ends**. When `bwr_step` and `bwr_acquire` say there is no match, read `bwr_acquire_last`: the last frame the game published of the match that ended last, with `game_frame` its length and `match_id` the match.
   - `local_result` in `BWR_SOURCE_GAME` is 1 (victory) or 2 (defeat) for the local player, and 0 while the match is undecided, so also for a match the player left or restarted.
   - Before any match ended `bwr_acquire_last` returns `BWR_NOT_IN_GAME`. With the in-game DLL the tables read once per match (terrain to triggers) are not in it, and a match ends for it at the menus, at a restart and at a replay seeking back. A session that reads the game's memory itself (no in-game DLL, or `bwr_open_self`) gets the last frame it acquired of the match, with the tables it subscribed; for it a match ends once an acquire finds none or another.
   - **Replays and saves**: to keep the replay, set `save_replay` in `bwapi.ini` ([key](BWAPI-INI.md#auto_menu)) and have the config applied. `bwr_game_save` saves a running match as a saved game.
7. `bwr_step` and `bwr_stage` return `BWR_GONE` once the game process has exited.

The same flow in Python, with the waits and failures left out (see `abi_lobby.py` and `abi_match_result.py` for them):

```python
from bwrapi import native

abi = native.abi
pid = native.Session.start_game(game_exe)
with native.Session.open_with_commands(pid, 120_000) as session:
    # wait until session.stage() is STAGE_MENU with STAGE_FLAG_IMAGES_READY in its flags
    session.lobby_create(abi.LOBBY_SINGLE_PLAYER, "maps/(2)Boxer.scm", race=abi.RACE_TERRAN).wait(60_000)
    session.lobby_set_slot(1, abi.SLOT_COMPUTER, abi.RACE_PROTOSS).wait(60_000)
    session.lobby_start().wait(60_000)                       # RESULT_OK once the match runs
    session.subscribe(abi.SOURCE_PLAYERS | abi.SOURCE_GAME)
    leaving = False
    while True:
        if not session.step(1000):
            if session.stage().stage != abi.STAGE_MATCH:
                break                                        # the match is left
            continue                                         # no new frame yet
        if (lease := session.acquire()) is None:
            continue
        with lease as frame:                                 # read the tables, session.submit(abi.command_move(...))
            decided = native.column(frame.game, "local_result")[0] != 0
        if decided and not leaving:
            session.submit(abi.command_leave())              # a decided match stays under its result dialog until it is left
            leaving = True
    with session.acquire_last() as last:                     # the last frame of the match that ended
        victory = native.column(last.players, "victory")
```

## Four kinds of tool

**A launcher or a tournament runner.** It starts games, runs matches one after another and collects the results.

- Start each game with `bwr_start`. Give each its own settings in `environment` as `BWAPI_CONFIG_<SECTION>__<KEY>` variables (for example `BWAPI_CONFIG_AUTO_MENU__MAP`), and set `BWR_START_FLAG_OTHER_INSTANCES` on every start after the first so the games run side by side ([abi_start_instances.py](../examples/python/abi_start_instances.py)). Or keep one `bwapi.ini` in `bwapi-data` beside `StarCraft.exe`. Then ask for the config to be applied (`bwr_config_apply`).
- Run steps 2 to 7 above per match: `bwr_lobby_create` of the mode, `bwr_lobby_start`, leave the match once it is decided (`BWR_COMMAND_LEAVE`), read the result with `bwr_acquire_last`, go back to the lobby. A lobby request leaves the screens of another kind of lobby for the main menu itself.
- Bot against bot: start two games, host in one (`BWR_LOBBY_LAN_HOST`) and join in the other (`BWR_LOBBY_LAN_JOIN`), and run one BWAPI bot against each game's process id (`bwrapi-run bot.py --inject --process-id <PID>`, or the launcher's `--process-id`, from [`bwrapi-bwapi`](../bwapi/README.md)). `bwr_instance_number` and `Game::getInstanceNumber()` tell the games apart ([Several games](BWAPI-INI.md#several-games)).

**A spectator overlay.** The tables are read from the game's memory, not from what the local player's screen shows: every player's units are in them, those under fog included. A spectator or replay tool shows them over the game or beside it.

- Over the game: draw on the game's own screen, from your own program or from a module inside the game ([Drawing and input](#drawing-and-input)). [outside_panel.c](../examples/c/outside_panel.c) and [abi_panel.py](../examples/python/abi_panel.py) are programs outside the game; the in-game modules are [in_game_module.c](../examples/c/in_game_module.c), [hide_interface.c](../examples/c/hide_interface.c), [overlay_pan.c](../examples/c/overlay_pan.c), [screen_filter.c](../examples/c/screen_filter.c), [sharp_overlay.c](../examples/c/sharp_overlay.c), and in .NET [InGameOverlay](../examples/dotnet/InGameOverlay/Module.cs). A frame callback runs on the game thread once per frame while the game waits, so keep it short.
- Beside the game: a program that reads with `bwr_open(pid)` from its own process and draws its own window. `bwr_games` gives the process id and the game window's handle to place that window by. `BWR_SOURCE_VIEWPORT` gives the size of the game screen in its own pixels (`screen_width` by `screen_height`, 640 by 480 on a 4:3 window and 853 by 480 on a 16:9 one), which the window's client area shows stretched: one game screen pixel is the client area's height divided by `screen_height` window pixels. Its `x`, `y` and `zoom` say which part of the map the screen shows, so a map position is `(position - x) * zoom` game screen pixels from the left edge, and the same from the top with `y`.
- What to watch: join as an observer (`bwr_lobby_move` into an observer slot, or `observer = ON` in `bwapi.ini`) or open a replay. In both the frame has no local player (`local_player` 255), flagged `BWR_FRAME_FLAG_OBSERVER` or `BWR_FRAME_FLAG_REPLAY`.
- What the viewer does with the game's own controls, a program does with commands ([Commands](C-ABI.md#commands)): `BWR_COMMAND_SELECT`, `SELECT_ADD` and `SELECT_REMOVE` select any player's units as a click does (`BWR_SOURCE_SELECTION` reads the screen selection); `SET_VISION` shows or hides one player's vision and `SET_REVEAL_ALL` the whole map of a replay (`Game.viewed_players` and `Game.reveal_all` read them, a change made in the game's own menu included); `SET_SCREEN_POSITION` moves the screen. The group keys do not run for a viewer. The zoom is read only (`Viewport.zoom`).

**A replay analyzer.** It reads a replay, or a match the game records.

- Open the replay in the game as a player does, or name the replay file as the `map` of `bwapi.ini` with `auto_menu` ([`map`](BWAPI-INI.md#auto_menu)); the stage flag `BWR_STAGE_FLAG_REPLAY` is set while it is chosen or plays. `bwr_lobby_create` takes a replay path as its `map` in `BWR_LOBBY_SINGLE_PLAYER`, and `bwr_lobby_start` plays it ([`BwrLobbyConfig.map`](C-ABI.md#bwrlobbyconfig)).
- The tables: subscribe to what you analyze (`BWR_SOURCE_REPLAY_HEADER`, `BWR_SOURCE_PLAYERS`, `BWR_SOURCE_UNITS`, ...). The commands: `bwr_replay_commands` from an offset you keep; [abi_replay_commands.py](../examples/python/abi_replay_commands.py). An offset past the end (a new match began) reads 0 bytes and an offset of 0.
- Game commands change what the replay does: `BWR_COMMAND_SEEK_REPLAY`, `SET_SPEED`, `SET_FRAME_SKIP`, `SET_GUI`, and what it shows: `SET_VISION`, `SET_REVEAL_ALL`, `SELECT` ([Commands](C-ABI.md#game-commands)).

**A training environment.** It runs many matches fast and reads state each frame.

- `bwapi.ini`: `[auto_menu] auto_menu`, `map`, `auto_restart` for match after match, `[starcraft] seed_override` and `speed_override`, `save_replay` ([keys](BWAPI-INI.md#bwapiini)), per game through `BWAPI_CONFIG_*` variables as above. Or run the lobby yourself with `bwr_lobby_*`.
- Game commands `SET_SPEED`, `SET_FRAME_SKIP` and `SET_GUI` change the speed and the drawing from the program; the BWAPI calls `setLocalSpeed`, `setFrameSkip` and `setGUI` do the same for a bot.
- Collect each match's result with `bwr_acquire_last` (step 6), then start the next match.
- Reading is cheap when you subscribe only to the sources you use ("Fewer sources make a faster read": `bwr_subscribe`).
- For long fast runs use the x64 game: the x86 game ends in a very long match ([Troubleshooting](TROUBLESHOOTING.md#the-x86-game-ends-in-a-very-long-fast-match)).

## Drawing and input

A program draws on the game's screen, changes how the game's own interface looks and takes the player's mouse and keyboard with the same calls from two places: a program of its own, which opens the game with `bwr_open(pid)`, and a module inside the game, which opens it with `bwr_open_self`. Both need the in-game DLL in the game (`BWR_CAP_SCREEN`); a program of its own loads nothing into the game itself. [outside_panel.c](../examples/c/outside_panel.c) and [abi_panel.py](../examples/python/abi_panel.py) draw a rounded panel with text in an installed font and count the clicks inside it, from outside.

### Where a program draws from

- **From another process.** The session hands its draw list, images, fonts, hidden and tinted parts, filter and input capture to the in-game DLL, which draws them with the lists of the game's own sessions. All of it ends when the session closes or its process ends.
- Any number of sessions of other processes draw on one game.
- A program of its own has no callback on the game's screen update: it waits with `bwr_render_wait` and draws after each update, and it reads the player's input with `bwr_input_poll`.
- **Only inside the game**: the callbacks (`bwr_frame_callback_set`, `bwr_loop_callback_set`, `bwr_input_callback_set`, `bwr_render_callback_set`) and `bwr_text_size` in the game's own fonts (`Shape.font` 0), which runs the game's font functions on the game's thread. A session from `bwr_open` gets `BWR_UNSUPPORTED` for these. `bwr_text_size` in a font of `bwr_font_set` works on any thread, from either kind of session.

### Resolutions and layers

- A draw list of `BWR_RESOLUTION_GAME` (0, the default) counts the 480 rows of the game screen (`Viewport.screen_width` by `screen_height`) and draws BWAPI's shapes pixel for pixel.
- A list of `BWR_RESOLUTION_RENDER` counts the pixels the game renders in (`Viewport.render_width` by `render_height`, unknown until the game has drawn a screen). The game's renderer draws each shape in the list's order, blended over what lies below by its alpha, with smoothed edges.
- Every session's list is drawn in three layers, each in the order the sessions first drew:
  1. at the bottom, the shapes of GAME lists, with their text in the bitmap fonts;
  2. above them, the sprites, the text in installed fonts and the shapes of RENDER lists;
  3. at the top, the text in the game's TrueType font. A shape that is not text can be anywhere in its list behind such a text.
- A list with a kind, coordinates or column value `bwr_draw` does not accept is refused whole with `BWR_INVALID`; the message names the shape and its column. `BWR_FAILED` keeps the session's earlier list when the memory cannot hold a copy of the list's pixels.

### Shape columns

[`BwrShape`](C-ABI.md#bwrshape) lists them:

- `radius` rounds a box's corners; `feather` fades an edge out (a shadow is a faded box moved aside); `stroke` sets the width of lines and outlines.
- `color2` and `angle` fade a fill or outline between two colors; `dash` and `gap` dash a line or outline; `arc_start` and `arc_sweep` cut a circle or ellipse to an arc or a pie slice.
- `rotation` turns a box, image or sprite, and `slice` stretches an image or sprite by its middle only.
- `BWR_SHAPE_CLIP` cuts the shapes after it to a rectangle and `BWR_SHAPE_OPACITY` multiplies their alpha, each until the next shape of its kind or the end of the list.
- Lengths count the list's pixels. `stroke`, `feather`, `dash`, `gap` and a font's size keep their size on the screen as the map zooms.

### Images

- `bwr_image_set` gives the session image number `n` from RGBA pixels. The pixels are copied before the call returns; a NULL `pixels` removes the image. `BWR_FAILED` keeps the number's image when the memory cannot hold the copy.
- Flags: `BWR_IMAGE_FLAG_PREMULTIPLIED` says the alpha is already in the colors; `BWR_IMAGE_FLAG_NEAREST` keeps the pixels square when the image is enlarged.
- A `BWR_SHAPE_SPRITE` shape naming `n` draws it, all or the `source_*` part, multiplied by `color`, smoothed at any size.
- An image is ready a few milliseconds after the call as a rule: `bwr_image_state` tells `BWR_IMAGE_STATE_PENDING`, `READY` or `FAILED`. A sprite of a number the session has not set, or of an image that could not be made ready, draws nothing.
- `bwr_image_share` makes the number a Direct3D 11 texture that another process shares, drawn as it is at each screen update, with no copy and no wait for the other process. The handle is an NT handle of `IDXGIResource1::CreateSharedHandle` valid in the calling process (a handle of `IDXGIResource::GetSharedHandle` is not taken). A session of another process hands the game's DLL its own copy.
- The game's Direct3D 11 device is taken at the game's next screen update after the first call that needs it (`bwr_image_share`, `bwr_image_set` with pixels, or `bwr_draw` with a sprite or a RENDER list). A `bwr_image_share` from a `bwr_open_self` session before that update fails with `BWR_FAILED`; one after it finds the device.
- `bwr_image_share` also fails with `BWR_FAILED` when the device cannot open a texture by the handle (the message tells the two cases apart), and with `BWR_UNSUPPORTED` when the game renders without Direct3D 11 or its device cannot draw the texture.
- Without a usable Direct3D 11 device (`BWR_CAP_COMPOSER` is 0), the game's renderer draws the same shapes as plain rectangles, without rounded, faded or smoothed edges.

### Text

- `bwr_font_set(font, &spec)` sets session font number `font` (1 or more; 0 is the game's own) to the `BwrFont` `spec`. Its `source` says where the faces come from, and `pixel_size` is the em in the pixels of the list that draws it:
  - `BWR_FONT_SOURCE_SYSTEM`: the family `name` installed in Windows.
  - `BWR_FONT_SOURCE_GAME`: the faces of the game's TrueType font `game_font` (0 to 3), as the game holds them in its memory. A tool writes in the game's letters at any size, with no file named or shipped. Each character is drawn in the face the game draws it in (a Hangul character in the Korean face first, then the game's own order of faces, then face 0), each face sized beside face 0 as the game sizes it. `bwr_game_font_read(game_font, ...)` lists those faces with each face's family, place and bytes. The game may load other faces for its menus than for a match, so set the font again when the stage changes.
  - `BWR_FONT_SOURCE_GAME_DATA`: the font file of the game's data at the path `name` (`font/<file>.ttf`).
- The faces of the game and of its data are read where the game runs (its memory, its install). Bold from `weight` 600 and `italic` are simulated. They need Windows 10 1703 or later. A session of another process reads the game's memory and install the same way to measure in its own process.
- A text shape whose `font` is that number is drawn in it, sharp at any resolution, in a list of either resolution, in its list's order like the other shapes of the renderer. So a later shape covers it, and `rotation`, `BWR_SHAPE_CLIP` and `BWR_SHAPE_OPACITY` act on it.
- The columns from `font` on give it an `outline`, a `shadow_*`, its `align` and `valign` around (`x1`, `y1`), the `wrap_width` its lines wrap at, the room between lines (`line_gap`) and characters (`letter_gap`), and `max_lines`.
- A family that is not installed, or a file the game's data lacks, fails with `BWR_FAILED`; no other font is taken in its place. A character the font lacks is drawn in an installed font that has it.
- Characters are laid out one by one with the font's kerning: there are no ligatures, joined or combined characters, right-to-left lines or reordered scripts.
- Glyphs seen for the first time are made beside the game's thread, and a text shows whole from the screen update after they are ready.
- **Measured text.** `bwr_text_size(shape, text, resolution)` returns the width of the widest line and the height of all lines, as the text shape `shape` draws it (its `text_size`, `font`, `wrap_width`, `max_lines` and gaps; not its place, kind or color), in the pixels of a resolution. A box of that size stands behind the text with no gap. In the game's fonts it works only on the game's thread (a frame, loop, input or render callback of a `bwr_open_self` session) and fails with `BWR_INVALID` elsewhere; for `BWR_RESOLUTION_RENDER` it fails with `BWR_FAILED` before the game's first screen update.

### Placing shapes

- **Map points.** `BWR_COORDINATES_MAP_ANCHOR` measures a shape's coordinates, in the list's pixels, from where the screen shows the map pixel (`anchor_x`, `anchor_y`): a badge keeps its size on the screen and follows its map point as the screen scrolls. `BWR_COORDINATES_MAP` places and scales a shape as the screen shows the map.
- **Targets.** A shape with a `target` is placed on:
  - a unit (`BWR_TARGET_UNIT`, `target_id` its `BwrUnits.id`; `target_box` picks its collision box or the pictures the game draws it with);
  - a part of the console (`BWR_TARGET_PART`, `target_id` one `BWR_PART_*` bit);
  - a control of a menu screen (`BWR_TARGET_CONTROL`, the screen's name in the list's text by `target_name_offset` and `target_name_len`, `target_id` the control id as `bwr_menu_read` lists it). A slot of a selection of several units is a control too: the screen `StatData` and the slot's control id, in the order of the selection;
  - the minimap's map (`BWR_TARGET_MINIMAP`, `target_x` and `target_y` in map pixels);
  - or the whole screen (`BWR_TARGET_SCREEN`).
- The in-game DLL finds the target's rectangle at every screen update, so the shape follows a unit that moves and a screen that scrolls without a new list.
- The shape's first point is `target_x`, `target_y` (shares of the rectangle's width and height) plus `x1`, `y1` in the list's pixels. Its other points start `span_x`, `span_y` of the rectangle further, so a bar from (0, 1) with a span of (`fraction`, 0) is `fraction` of the unit's width.
- A shape on a unit off the screen is drawn only with `BWR_TARGET_EDGE_KEEP` (kept at the screen's edge) or `BWR_TARGET_EDGE_TURN` (turned toward the unit). A shape on a target that does not show (a unit dead, carried, out of sight; a part or screen not open) is not drawn.
- `bwr_target_read` gives the rectangle itself (`BwrTargetRect`), in render and game screen pixels, for a program that lays out its own interface around a target. It needs `BWR_CAP_SCREEN_PARTS` and answers from the screen updates after the watch started. The first read of a target starts its watch, which lasts until `bwr_target_unwatch` ends it or the session closes; a tool that follows many units in turn ends the watches it no longer needs, as the DLL works out every watched rectangle at each screen update.
- **Layers.** `layer` puts a shape among the game's own drawing:
  - `BWR_LAYER_CONSOLE` (the default): over the console;
  - `TERRAIN`: over the ground and creep, under every unit;
  - `SPRITES`: over every unit;
  - `WORLD`: over the world, its fog of war and the black of unexplored parts, under the console and the game menus;
  - `CURSOR`;
  - for a shape on a unit, `UNDER_UNIT` and `OVER_UNIT`: just under or over that unit's pictures.

  The world layers (`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`) are drawn before the game's fog of war, so the fog darkens them.

### Motion and glass

- **Motion.** A shape with a nonzero `key` moves between the lists a session sends. When the next list holds the same key, the shape goes from where it shows to its new place, size and colors over `duration` milliseconds after `delay`, as `ease` says (`BWR_EASE_LINEAR`, `IN`, `OUT`, `IN_OUT`, `SPRING`).
- A key that appears comes in from the `enter_*` columns (an offset, a size, an alpha), and a key the list leaves out goes away to them. A key that comes back while it goes away goes on from where it shows.
- The DLL draws every screen update in between, so a program sends a list only when something changes. `pulse_*` and `wave` repeat a shape's far state (a blink, a ripple), and `spin` turns it. Angles turn the short way round. [`BwrShape`](C-ABI.md#bwrshape) has the rest.
- **Glass.** A box, circle or ellipse with a `backdrop_blur` is glass: the game's screen under it, blurred, is drawn under its color (`backdrop_darken` and `backdrop_desaturate` shade it). What is under glass is the game's world as the screen update shows it, units and fog included, before the console, the menus and the shapes of any list go over it.
- Glass draws its color alone without `BWR_CAP_COMPOSER`, on the world layers (where the game is still drawing the world), and while the game does not draw its screen (a minimized window).

### Game pictures

- `bwr_image_game(image, kind, id, flags)` sets an image number to a picture from the game's own data (`BWR_GAME_IMAGE_*`: a command icon, a wireframe, a group or transport wireframe, a unit frame), in the art the game draws in.
  - A game that draws SD gives the SD pictures (an icon of 32 pixels at most).
  - A game that draws HD gives the icons and the group and transport wireframes at full size (an icon of 128 pixels at most), and the wireframes and unit frames at half size (their full-size files are a hundred megabytes and tens of megabytes per picture).
  - `BWR_IMAGE_FLAG_SD` takes the SD art whatever the game draws in.
- A sprite of another size scales the picture smoothly; drawn smaller with `BWR_CAP_COMPOSER`, it does not shimmer.
- A thread of the in-game DLL decodes the picture, so `bwr_image_state` is `BWR_IMAGE_STATE_PENDING` until it is `READY` (or `FAILED` when the game's data has no such picture).
- Icons and wireframes are gray masks: the sprite's `color` is multiplied into their gray, so they never come out brighter than the mask. With `BWR_IMAGE_FLAG_TINT` the mask's brightness becomes its coverage over white (the brightest pixel opaque), and the sprite draws the picture wholly in its `color`.
- **The pixels themselves.** `bwr_picture_read(game, kind, ids, count, max_side, flags, &pictures)` hands out the RGBA pixels of the same pictures, for a program that shows them elsewhere (a launcher's window, a settings page) without shipping picture files.
  - It gives the HD art, at least `max_side` pixels on the longer side where the data has it, or the SD art with `BWR_IMAGE_FLAG_SD`, scaled down to `max_side` by area averaging (0: as the data holds them, an HD icon of 128 pixels). `BWR_IMAGE_FLAG_TINT` works as for `bwr_image_game`; these are the two flags it takes.
  - `game` is the game's executable (the one `bwr_start` starts, or a running game's process image) or its install folder; NULL is the calling process's own executable.
  - It needs no session, running game or in-game DLL. It reads the install's data files in the calling thread and returns once they are decoded: some milliseconds for all the command icons, tens for a unit picture. Read many pictures of one kind in one call, and keep it off a frame callback.
  - The result (`BwrPictures`, a `BwrPicture` per id in their order, each with its own `status`) is held until `bwr_picture_release`. Python `native.picture_read` and .NET `BwrSession.PictureRead` copy the pixels out and release them.
  - A unit's command icon is its unit id. An upgrade's or a tech's is the `icon` column of `BWR_SOURCE_DAT_UPGRADES` or `BWR_SOURCE_DAT_TECH`, which `bwr_dat_read` reads without a match. [abi_game_pictures.py](../examples/python/abi_game_pictures.py) writes a few icons to files.

### The game's own interface

- `bwr_ui_hide` hides the game's world and interface by [`BWR_PART_*`](C-ABI.md#screen-parts) parts: the whole HUD, or one by one the minimap, portrait, unit information, command card, menu button, resources, scoreboard, chat input, console frame, cursor, shadows, selection circles, health bars or text.
- `bwr_tint_set` replaces the session's table of tints (`BwrTint`). Each is a multiply color (an alpha below 1 makes it translucent) on a target named as a shape names it:
  - a unit is tinted in its own pictures, with the color the game draws its owner's parts in if you give one;
  - a console part, a menu control, the minimap or the screen is tinted in a rectangle of its own (shares of the target; 0, 0, 1, 1 is all of it), where the game's draw commands of the `BWR_PART_*` bits of `parts` (0: every command) are multiplied. Each slot of the selected units' panel is drawn in commands of its own, so a rectangle per slot tints one slot; a text or colored quads that run over several rectangles are tinted quad by quad. Health bars cannot be tinted.
- `bwr_cursor_scale` draws the game's cursor larger around a point that stays where it is. `bwr_cursor_read` gives the quad the game drew the cursor in (`BwrCursor`), in render and game screen pixels, also while it is hidden.
- `bwr_world_height(session, share)` asks for the game's world to take the top `share` (0.5 to 1) of the screen's height; 1 draws it to the screen's bottom, behind the console, and 0 takes the request off.
- `bwr_unexplored_shade(session, shade)` sets how dark the game draws the parts of the map its player has not explored, on the game screen and the minimap: 1 is the game's own black, 0 as dark as explored parts out of sight. Below 1 the ground under that black shows through; what the game knows and what it does not draw there stay as they are. It takes effect while the game draws with Direct3D 11 (`BWR_CAP_COMPOSER`). The buildings and resources there stay undrawn until the command `BWR_COMMAND_ADD_FOG_SPRITES` leaves a fog sprite of them: the picture the game keeps of a building or resource out of sight (a row of `BWR_SOURCE_FOG_SPRITES`), made here of units the player has not seen. The game draws it under the fog and removes it when the place comes into sight; only this game's screen changes.
- To take the console off the screen, hide it (`BWR_PART_HUD`, or `BWR_PART_CONSOLE_FRAME` with the dialog parts `BWR_PART_MINIMAP` through `CHAT_INPUT` to choose part by part) and ask for a world share of 1: the world then fills the screen. [`bwr_ui_hide`](C-ABI.md#bwr_ui_hide) and [`bwr_world_height`](C-ABI.md#bwr_world_height) say what the game lays out again.
- These calls, past hiding the HUD, need `BWR_CAP_SCREEN_PARTS`. What a program hides or asks for stays only while its session lives, and several sessions can hide and tint the same part.
- Two limits of the game: without a world share the place of a hidden minimap or console stays dark, as the game draws nothing behind it; and a hidden element's place still takes the player's clicks, as the game's own, not as clicks on the world there. Take them with an input capture over that place.
- **The minimap.** `BWR_PART_MINIMAP_TERRAIN`, `_UNITS`, `_ALERTS` and `_VIEW` hide the minimap's own parts one by one, and a `bwr_tint_set` tint whose `parts` names them colors them. The game draws every unit's dot into one picture, so a dot's color or size cannot be changed one by one: hide `BWR_PART_MINIMAP_UNITS` and draw the dots as shapes on `BWR_TARGET_MINIMAP`, as [unit_alerts.c](../examples/c/unit_alerts.c) does.

### The player's input

- `bwr_input_capture` takes into the session's queue, instead of the game: the mouse events inside rectangles (in game screen or render pixels), the keyboard (`BWR_CAPTURE_FLAG_KEYBOARD`) or the whole mouse (`BWR_CAPTURE_FLAG_MOUSE`). `BWR_CAPTURE_FLAG_WATCH` also queues the events it does not take, and they go on to the game.
- A mouse button or key that went down in what the session takes stays its own until it comes up, and one that went down to the game comes up in the game.
- The keyboard capture takes the system keys too (F10, alt, alt with F4). Only what Windows handles before the game's window (alt with tab, the Windows keys, control with alt and delete) cannot be kept, nor can the focus and leave events.
- While a capture keeps the pointer's moves, the game sees the pointer where it saw it last (its last move that reached the game, or a `bwr_mouse` point): its own pointer stays there and the screen does not scroll at its edge. A tool that wants a moving pointer meanwhile hides `BWR_PART_CURSOR` and draws its own at the events' points.
- `bwr_input_poll` takes the queued `BwrInput` events; the queue holds the last 512, a fixed number because the game's window procedure that fills it never waits on a session or makes it room, and the call says how many were lost. Points come as `x`, `y` in game screen pixels and `render_x`, `render_y` in render pixels. The kinds include the wheel, horizontal wheel, leave, focus and IME events. A string typed through an IME comes as `BWR_INPUT_IME_UPDATE` and `BWR_INPUT_IME_RESULT` events, and `bwr_input_text` reads its text.
- A module inside the game can take the same events from the input callback, which may keep an event from the game by returning nonzero.
- The events of `bwr_mouse` (`BWR_MOUSE_WHEEL_UP` and `WHEEL_DOWN` turn the wheel) go the same way as the player's mouse, so a tool can test its own capture with them.
- `Viewport.menu_open` is 1 while a game menu or dialog stands over the match (F10 and the screens it opens), in a network match too, where the menu does not pause the game. A HUD on `BWR_LAYER_WORLD` lies under such a menu by itself; one on another layer can hide while it reads 1.

## Events and sounds

A program that reacts to what happens in the match follows an event queue instead of comparing the tables of every frame, and plays its own sounds beside the game's.

- Events. `bwr_events_subscribe(session, kinds)` follows the kinds whose bit `1 << BWR_EVENT_*` is set (0 stops). `bwr_events_poll` takes the `BwrEvent` queue, oldest first, with the count of events lost when the program did not poll in time (the queue holds 1024). The kinds:
  - the match's start, end, pause and seek; players leaving and their results;
  - units created, completed, morphed, destroyed, changing owner, loaded, unloaded, shown and hidden. Shown and hidden follow what the screen draws: the local player's own units and those of players that share vision with it, a cloaked or burrowed one only when theirs or detected;
  - nukes; training (a unit a building trains, or a larva, Hydralisk or Mutalisk turns into; not a worker's building, an addon or a building's next form; a hatching egg is `BWR_EVENT_TRAIN_COMPLETE`); research and upgrades started, cancelled and completed;
  - `BWR_EVENT_UNDER_ATTACK`, minimap pings, and, in a game with `BWR_CAP_GAME_SOUNDS`, the game's own sounds (`BWR_EVENT_GAME_SOUND`).

  A unit's event carries the unit, its owner, its type and its place; the fields an event does not name hold their none value ([Events and sounds](C-ABI.md#events-and-sounds)). Units and players already there when a session starts to follow them raise no event.
- When they come. The in-game DLL decides the events at each frame boundary that steps a frame, with the same read that publishes the frames, and reads only what the followed kinds need. A frame callback of a `bwr_open_self` session polls the events of its own frame; a `bwr_open` session of another process polls what the DLL queued for it. `BWR_CAP_EVENTS` says it works.
- Sounds. `bwr_sound_set(session, number, wav, bytes)` gives the session a WAV file (integer PCM of 8 to 32 bits or 32-bit float, any rate; it is copied), `bwr_sound_play(session, number, volume, pan, flags, &voice)` plays it as a voice at once, `BWR_SOUND_FLAG_LOOP` repeats it, and `bwr_sound_stop` ends a voice or all of the session's. The voices of every session mix into one output of the in-game DLL beside the game's own sounds, at the game's effect volume: silent while the game's sound is off in its settings. 64 voices play at once; a new one stops the oldest. `BWR_CAP_SOUND` says it works.
- The game's own sounds. `bwr_sound_rule(session, game_sound, action, value, sound)` mutes (`BWR_SOUND_RULE_MUTE`), rescales (`VOLUME`) or replaces (`REPLACE` with one of the session's sounds) a sound effect of the game (a row of `BWR_SOURCE_SOUND_EFFECTS`), and `BWR_EVENT_GAME_SOUND` tells which sounds the game plays. Both need `BWR_CAP_GAME_SOUNDS`, which a game started with `bwr_start` has and a game a program attached to later does not: there they fail with `BWR_UNSUPPORTED`.

Python: `session.events_subscribe(1 << abi.EVENT_UNIT_DESTROY)`, `events_poll`, `sound_set`, `sound_play`, `sound_stop`, `sound_rule`; .NET `EventsSubscribe`, `EventsPoll`, `SoundSet`, `SoundPlay`, `SoundStop`, `SoundRule`. [unit_alerts.c](../examples/c/unit_alerts.c) puts health bars on damaged units, draws the minimap's dots, and shows a glass panel with a beep for each unit lost and each attack; [abi_events.py](../examples/python/abi_events.py) rings the attacked units.

## A tab on the settings screen

The game's settings screen (the main menu's, and the in-match menu's: F10, then Options) is a web page the game serves to its own browser, the panel `OptionsPanel`. `bwr_panel_html_set(session, "OptionsPanel", html)` puts the tool's HTML into that page, just before `</head>`, each time the game serves it while the session is open (`BWR_CAP_PANEL_HTML`, from a program of its own or a module inside the game). The flow of a tool that adds its own tab, as [abi_settings_tab.py](../examples/python/abi_settings_tab.py) does:

1. The tool starts a small HTTP server on 127.0.0.1 and registers a `<script>` that loads its tab script from there. A page already open keeps what it had: the tab shows from the next time the screen opens, as each opening loads the page anew.
2. The tab script builds the tab in the page: a label in the list of tabs and a pane for its content. The page and its markup are the game's (Preact renders it), so the script finds its places in the page as the game builds it and builds again where the game took its nodes away (a `MutationObserver`); a game update can change those names. In the supported build the tab list is `nav.Tab-nav` with `label.Tab-label` entries and a `div.Tab-nav-fill` at its end, and the open tab is one `section.Tab.active` after it. The section lays a layer over its content that takes the clicks, so give the tool's content `position: relative; z-index: 1`. The page's own style also sets the look of `input` elements.
3. The page talks to the tool's server: its origin is `http://127.0.0.1:<game port>`, and the page has no content security policy, so `fetch` and `<script src>` reach the tool's port. The server answers with `Access-Control-Allow-Origin` so the page can read its answers; a `POST` of `text/plain` needs no preflight. A request the script makes when it runs tells the tool that the screen opened; `locale=` in the page's URL (`location.search`) is the game's language.

Load the tab script `async`, or a tool that does not answer holds up the screen. The game draws some controls of its own screen over the page: on a Korean client the age rating pictures of the `IDD_OPTIONS_POPUP` screen (as `bwr_menu_read` lists it) cover the lower part of the tab list and of anything the tool shows there. `bwr_menu_hide(session, "IDD_OPTIONS_POPUP", id, 1)` hides such a control while the tool's tab or window is open, and `bwr_menu_hide(session, "IDD_OPTIONS_POPUP", id, 0)` shows it again when it closes: the call names what to hide whenever the screen is open, the game's controls take back their visible flag once no session hides them, and closing the session shows what it hid. Read the ids from `bwr_menu_read` (a picture is `BWR_MENU_KIND_IMAGE`) rather than writing them into the tool, as a game update may number them anew. Other panels (`GameCreatePanel`, `MapBrowserPanel`, ...) take HTML the same way, by the name their page's `<route path="panel/<Name>">` gives.

## Playing through your own server

BWRAPI runs no relay server: you run one that speaks the frames of [bwapi.ini, `[relay]`](BWAPI-INI.md#frames), and the games connect to it. [relay_server.py](../examples/python/relay_server.py) is one in a single Python file, to start from.

- With `[relay] server` set, a game with code patches ([started by BWRAPI](#started-or-attached)), x64 or x86, sends the turns of a network match to your TCP relay and takes each frame's turns from it. The games that share the relay play in lockstep.
- The lobbies, the menus and a match without network players still use the game's own network.
- In a game without code patches these keys do nothing, and the in-game DLL's log (`bwrapi.log`) says so. `[relay] room` works in any game.
- `BWR_CAP_RELAY` is set once the game hooked its turn functions for the relay, and stays. Every network match then takes its turns from the relay; one begun while the relay is not reached, or after the connection dropped, waits for it with the game's own waiting dialog and goes on once the game reaches it. The `link` column of `BWR_SOURCE_NET` tells where the relay stands now: 1 connected, 2 not connected (not reached yet, or the connection ended; the game keeps trying and a match waits), 3 the relay refused the running match (it waits and can only be left), 0 no relay carries the game's turns. A match that already ran when the hooks went in keeps the game's own network to its end.

| Key | Meaning |
|---|---|
| `server` | `host:port` of the relay; empty turns it off |
| `timeout` | Seconds without any frame from the relay before the game takes the connection as ended and reconnects, 1 or more (default 5); the relay sends `K` every second |
| `depth` | How many turns ahead this game keeps its own turns in a match, 1 to 15 (default 0: the relay's `B` or the game's own latency); `BWR_COMMAND_SET_NET_DEPTH` changes it during the match |

Set them before the game starts, in `bwapi-data\bwapi.ini` or as `BWAPI_CONFIG_RELAY__SERVER`, `BWAPI_CONFIG_RELAY__TIMEOUT` and `BWAPI_CONFIG_RELAY__DEPTH` (the `environment` of `BwrStartOptions` gives each game its own). The game hooks its turn functions when `bwrapi.dll` installs its frame hook, and only when a relay is set.

Each game tells the relay which slots the match has and which one is its own: the people by network id, the observers 8 to 11, from the game's own table of players ([slots of a match](BWAPI-INI.md#slots-of-a-match)). No key names them, and a relay needs no player count. The frames, the depth, leaves and drops, and reconnection are in [bwapi.ini, `[relay]`](BWAPI-INI.md#relay); how the turn functions are hooked is in [Architecture, Code patches](ARCHITECTURE.md#code-patches).

**Choosing the depth.** A launcher or a ladder that chooses the depth reads `BWR_SOURCE_NET` and decides for itself; BWRAPI measures and sets no policy.

- The first row of the table is this game: `rtt_us` is its round trip to the relay (taken once a second); `stalls` and `stall_us` count the times and the time the game stood still because the relay had not given the next step; `slack_us` and `slack_min_us` say how long before the game asked for a step it was whole at the game (negative: the game waited).
- The other rows are what the relay says of each slot: `late_us`, how late that slot's turn reaches the relay, and `rtt_us`, the round trip that slot's game measured and reported.
- A program lowers the depth while the slack stays wide and raises it when the waits grow, with `BWR_COMMAND_SET_NET_DEPTH` for this game or the relay's `B` frame for any slot.
- The table shows the depth in force and who set it (`depth`, `depth_source`). BWAPI's `getLatencyFrames()` follows it, so a bot's latency compensation matches the commands' real delay.

The relay frames that carry the measurements are in [bwapi.ini, `[relay]`](BWAPI-INI.md#measurements); [abi_net_depth.py](../examples/python/abi_net_depth.py) reads the table and sets a depth given as an argument.

## Joining LAN games across networks

With `[relay] server` and `[relay] room` set in each game, the games of one room list one another's LAN rooms and join them as on one LAN, through the relay ([bwapi.ini, LAN tunnel](BWAPI-INI.md#lan-tunnel)). To build a launcher on it:

1. Choose a room key for the match (up to 255 bytes; your relay decides what a key means) and give every game the same `BWAPI_CONFIG_RELAY__SERVER` and `BWAPI_CONFIG_RELAY__ROOM` in the `environment` of `BwrStartOptions`.
2. Wait for `BWR_CAP_LAN_TUNNEL` in `bwr_capabilities`: the game is in the room.
3. Ask the first game for `BWR_LOBBY_LAN_HOST` with a game name, and the others for `BWR_LOBBY_LAN_JOIN` with that name (or `auto_menu = LAN` in `bwapi.ini`). Players, observers and computer slots are as in a LAN game.

The game needs the Bonjour service that comes with it, as its own LAN screens do.

## Starting a match without the lobby

`bwr_match_start` (`session.match_start`, `BwrSession.MatchStart`) starts a network match from the menus with no lobby screen: the game sets up its session, the map, the players and the seed as its lobby would have, then goes to the match. A matchmaking server decides the match and sends every player's program the same description: the map file, the game type, the seed, the turn rate and latency, and the roster (`BwrMatchPlayer`: each player's slot, race and name, and each person's network id). Each program starts its own game and calls `bwr_match_start` with that description and its own person's network id (`local_network_id`). Games that take the same description play the same match from its first frame; the DLL checks only that the game can seat the roster, and decides nothing.

1. Start each game with `bwr_start` and its `[relay]` key `server`, the relay (the `environment` of `BwrStartOptions` gives each game its own). The game's own slot is its `local_network_id`, and the match's slots are the network ids of its roster.
2. Wait for `BWR_STAGE_MENU` with `BWR_STAGE_FLAG_IMAGES_READY` and, with more than one person, `BWR_CAP_RELAY`. The capability says a relay is configured and the turn hooks stand, not that the game reached the relay: a match started before it does waits for it. To start only once connected, also wait for `link` 1 of `BWR_SOURCE_NET`.
3. Call `bwr_match_start` in every game and wait for its request: it ends `BWR_RESULT_OK` once the match runs with the seed. It backs out of the menu screens that are open first (a lobby, the game list, the score screen of the last match).
4. The match's turns go through the relay; the first step waits for every game, so the games start together however long each took.

No game talks to another before the match, so a match of more than one person needs the relay: `bwr_match_start` returns `BWR_UNSUPPORTED` without `BWR_CAP_RELAY`. A person and computers alone need no relay. Each person's network id is the slot the relay knows it by: a player's is 0 to 7 and an observer's 8 plus its observer slot. The ids need not be consecutive.

What works this way, in x64 and x86 games alike and mixed: Melee with people, computers and observers (up to four, the game's own number), and Use Map Settings, where the map fixes the slots, races and forces (a person takes a slot the map leaves open; the map's computer slots take computers). The team game types (Team Melee, Team Free For All, Team Capture The Flag) work too: `game_subtype` 1, 2 and 3 is 2, 3 and 4 teams, all eight player slots are open on any map, and the slots go to the teams in order (0 to 3 and 4 to 7 for two teams; 0 to 2, 3 to 5 and 6 to 7 for three; two slots each for four). People in the slots of one team play that team together. A team with a computer is all computers of that computer's race, as in the lobby. In Top vs Bottom `game_subtype` is the number of players of the first team, which takes the map's first player slots. The same description gives the same match in an x64 and an x86 game. A game without `game` in its description names the match after the person with the lowest network id.

What the request refuses (`BWR_INVALID`, before anything starts):

- A roster the game cannot seat: two people with one network id or one slot, a player slot above 7 or an observer slot above 3, an observer whose network id is not 8 plus its slot, a person without a name, no player.

A slot the map gives no player, a team that holds a computer together with a person or a computer of another race, a map file that is not found or not loaded, a game type the game does not have, a match that already runs and a message the game puts up end the request `BWR_RESULT_FAILED` with the step and the reason; what the request wrote in the game goes back and the session it made is left, as when another request cancels it.

When the match is over the game shows its score screen as always. Once that is left, the menus back out to the main menu, and the player name the match gave the game is the one it held before: the next request, a LAN host, a LAN join, a single player game or another match, starts from the main menu and walks the screens as the game does. A request posted meanwhile waits until the main menu stands.

[examples/python/abi_direct_match.py](../examples/python/abi_direct_match.py) starts one match in two games through a relay, such as [relay_server.py](../examples/python/relay_server.py).

## Examples by step

| Step | Example |
|---|---|
| Read the state | [abi_read_units.py](../examples/python/abi_read_units.py), [read_units.c](../examples/c/read_units.c), [ObserverQuickstart](../examples/dotnet/ObserverQuickstart/Program.cs), and the program below |
| Start, several games, and the lobby | [abi_lobby.py](../examples/python/abi_lobby.py), [abi_start_instances.py](../examples/python/abi_start_instances.py), [abi_menu.py](../examples/python/abi_menu.py), [LobbyAutomation](../examples/dotnet/LobbyAutomation/Program.cs) |
| A match without the lobby | [abi_direct_match.py](../examples/python/abi_direct_match.py) |
| Commands, selection, keys and mouse | [submit_move.c](../examples/c/submit_move.c), [abi_groups.py](../examples/python/abi_groups.py), [abi_input.py](../examples/python/abi_input.py), [CommandQuickstart](../examples/dotnet/CommandQuickstart/Program.cs) |
| The result of a match | [abi_match_result.py](../examples/python/abi_match_result.py), [MatchResult](../examples/dotnet/MatchResult/Program.cs) |
| Drawing and input from a program outside the game | [outside_panel.c](../examples/c/outside_panel.c), [abi_panel.py](../examples/python/abi_panel.py) |
| Shapes on units and the minimap, an event queue, sounds | [unit_alerts.c](../examples/c/unit_alerts.c), [abi_events.py](../examples/python/abi_events.py) |
| A tab on the game's settings screen | [abi_settings_tab.py](../examples/python/abi_settings_tab.py) |
| In-game modules | [in_game_module.c](../examples/c/in_game_module.c), [overlay_pan.c](../examples/c/overlay_pan.c), [hide_interface.c](../examples/c/hide_interface.c), [screen_filter.c](../examples/c/screen_filter.c), [sharp_overlay.c](../examples/c/sharp_overlay.c), [InGameOverlay](../examples/dotnet/InGameOverlay/Module.cs) |
| Watching without a bot class | [observe.py](../bwapi/examples/observe.py) |
| Replay commands | [abi_replay_commands.py](../examples/python/abi_replay_commands.py) |
| Relay measurements and the depth | [abi_net_depth.py](../examples/python/abi_net_depth.py) |
| A relay server | [relay_server.py](../examples/python/relay_server.py) |

This C program prints the unit count of every new frame until the game exits:

```c
/* units.c: units <PID> */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

#include "bwrapi.h"

int main(int argc, char** argv) {
    BwrSession* session = NULL;
    BwrStatus status;

    if (argc < 2) {
        fprintf(stderr, "usage: units <PID>\n");
        return 2;
    }
    if (bwr_open((uint32_t)strtoul(argv[1], NULL, 10), &session) != BWR_OK) {
        fprintf(stderr, "open: %s\n", bwr_last_error(NULL));
        return 1;
    }
    bwr_subscribe(session, BWR_SOURCE_UNITS);
    for (;;) {
        const BwrFrame* frame = NULL;
        status = bwr_step(session, 1000);       /* wait for a newer game frame */
        if (status == BWR_GONE) break;           /* the game exited */
        if (status == BWR_NOT_IN_GAME) { Sleep(500); continue; }   /* in the menus */
        if (status != BWR_OK) continue;          /* BWR_TIMEOUT: no new frame yet */
        if (bwr_acquire(session, &frame) != BWR_OK) continue;
        if (frame->units != NULL)
            printf("frame %u: %zu units\n", frame->game_frame, frame->units->rows);
        bwr_release(frame);
    }
    bwr_close(session);
    return 0;
}
```

Build it like `read_units.c`: `cl /I include units.c x64\bwrapi.lib` in the unzipped C/C++ zip, with `x64\bwrapi.dll` beside `units.exe`. `bwrapi.h` is in the zip's `include\`; in a source checkout `cargo xtask build` generates it (it is not in git).

- **Structs with a `size` field**: set `size` to your own `sizeof` before the call, for input and output alike: `BwrStage stage = { sizeof stage };`.
- **A different build** of the game fails `bwr_open` with `BWR_UNSUPPORTED_BUILD`; `bwr_last_error(NULL)` names the build found and the builds supported.
- **Bit width**: link `x64\bwrapi.lib` or `x86\bwrapi.lib` for your program and ship the matching `bwrapi.dll`.
