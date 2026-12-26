# BWRAPI Python guide (`bwrapi.native`)

[한국어](PYTHON.ko.md)

How to read StarCraft: Remastered (x64 and x86 games) and send it commands from Python, through the public C ABI 1.0 of `bwrapi.dll`. What each function does, its status codes and every column are in the [C ABI reference](C-ABI.md); to find the call for a task, start with its [Find a call by task](C-ABI.md#find-a-call-by-task) table. [Building tools](BUILDING-TOOLS.md) follows a program from starting the game to the result of a match. The .NET binding is in [`dotnet/BwrApi.Client`](../dotnet/BwrApi.Client/README.md), and BWAPI 4.4 bots in Python are in the [Python guide for bots](../bwapi/docs/PYTHON.md).

- `bwrapi.native` carries the ABI 1.0 declarations of `bwrapi.dll` as they are, with a thin `Session` layer over the common calls. It adds no game rules.
- Connecting to a game works on Windows only.

## 1. Install

You need 64-bit Python 3.11 or later on Windows. A 32-bit Python is refused with an error that says so; the 64-bit one works with x86 and x64 games alike. From a source checkout, `pip install ./python` does not give a working package: the wheel with the native files comes from `cargo xtask package` ([CONTRIBUTING.md](../CONTRIBUTING.md#build-and-test)).

```powershell
pip install bwrapi
python -c "from bwrapi import native; print(native.games())"
```

`native.games()` lists the running games. The package carries `bwrapi.dll` and `bwrapi-inject.exe` for x64 and x86 games; `native.dll_path(arch)` and `native.injector_path(arch)` give their paths (`arch` is `"x64"` or `"x86"`). The examples are not in the installed package; they are in [examples/python](../examples/python).

## 2. Reading the game

`bwrapi.native` binds the C ABI of `bwrapi.dll` for ctypes. `Session` and `FrameLease` wrap every call a Python program makes, and the raw functions are there for the rest. The complete runnable version of the example below is [`examples/python/abi_read_units.py`](../examples/python/abi_read_units.py).

```python
from bwrapi import native

abi = native.abi

with native.Session.open(pid) as session:      # loads the package's bwrapi.dll and opens the game
    session.subscribe(abi.SOURCE_UNITS)
    while not session.step(1000):              # False: no newer frame yet, or no match is running
        pass
    lease = session.acquire()                  # None when no match is running
    if lease is not None:
        with lease as frame:                   # released at the end of the block
            units = frame.units                # None when the frame does not carry this source
            if units is not None:
                owners = native.column(units, "owner")
                mine = sum(1 for row in range(units.rows) if owners[row] == frame.local_player)
                print(f"frame {frame.game_frame}: {units.rows} units, {mine} mine")
```

**Session.**

- `native.Session.open(pid)` opens the running game with process id `pid`; `native.games()` lists the running games. It loads `bwrapi.dll` with `native.load()` unless you pass `lib`. `native.load()` takes the package's `bwrapi.dll`; in a source checkout without the package's native files it takes the one `cargo xtask build` left in `build\cargo\release`. It works with 64-bit Python only (a 32-bit Python raises `NativeLibraryError` saying so), and that Python reads and starts x86 and x64 games alike.
- `Session.attach(pid, timeout_ms=30_000)` opens a session on a running game that takes commands: it puts the package's `bwrapi.dll` of the game's bit width into the game when it is not there, and waits for it to install. `Session.open_with_commands(pid, timeout_ms)` only waits, for a game that gets the DLL from somewhere else (`start_game`, a launcher). Both poll every `interval_ms` (100 by default).
- Use a session in a `with` block, or call `close()`. Use one session from one thread at a time.
- **Timeouts are milliseconds** everywhere in `bwrapi.native`: every waiting call takes a `timeout_ms` (`step(1000)`, `result_wait(id, 1000)`, `Request.wait(60_000)`). The .NET binding takes a `TimeSpan` instead.
- `step(timeout_ms)` waits for a game frame newer than the last acquired one. It returns `True` when there is one, and `False` on timeout and when no match runs.
- `acquire()` reads the subscribed sources into a `FrameLease`, or returns `None` when no match runs.
- `acquire_last()` returns the last frame the game published of the match that ended last (`None` before a match ended), so the result of a match stays readable after it. [`examples/python/abi_match_result.py`](../examples/python/abi_match_result.py) subscribes to `SOURCE_PLAYERS | SOURCE_GAME` before the match ends and reads `victory` and `local_result` from that frame. The tables read once per match (terrain to triggers) are not in it.
- `native.dat_read(game, sources)` reads the DAT tables (`SOURCE_DAT_UNITS` to `SOURCE_DAT_ORDERS`) from the data files of a game install into a `FrameLease`, with no session, running game or in-game DLL. Its values are the files' own, without the changes a match makes ([`bwr_dat_read`](C-ABI.md#bwr_dat_read)).
- Reading needs nothing in the game: without the in-game DLL, the session reads the game's memory from your process.

**Frame lease.**

- A table reads by its `abi.Frame` field name (`frame.units`, `frame.players`) and is `None` when the frame does not carry its source. Header fields (`game_frame`, `local_player`, `sources`, `match_id`) read as plain values; `lease.frame` is the raw `abi.Frame`.
- `native.column(table, name)` returns one column as a ctypes array of `table.rows` elements over the frame's memory, without copying (`None` for a NULL column). `memoryview(column)` and `numpy.frombuffer` read it too.
- Tables and columns point into the frame's memory: **do not read them after the lease is released** (the end of the `with` block, or `release()`); reading a field of a released lease raises `ValueError`. Copy what you keep into Python values.
- A lease that is neither released nor in a `with` block is released once it and everything read from it are collected: `lease.frame`, a table, the rows and column pointers read from a table and the arrays of `native.column` keep the lease, and so do a `memoryview` or `numpy.frombuffer` over a column: `session.acquire().units` stays readable while you hold it.

## 3. Errors

Every exception of the package derives from `bwrapi.errors.BwrapiError`:

| Exception | Raised when |
|---|---|
| `LaunchError` | The bit width of a game executable or process could not be read (`Session.start_game`, `Session.attach`): the file is no Windows executable for x64 or x86, or the process cannot be opened |
| `NativeLibraryError` | `bwrapi.dll` cannot be loaded, or its C ABI major version is not the one the package is built for |
| `NativeCallError` | A `Session` call failed; `status` is the C ABI status. Its subclasses are below |

A failed call raises `bwrapi.errors.NativeCallError` or the subclass for its status. `status` is the `STATUS_*` value and the message is `bwr_last_error` of that call:

| Exception | Status | Means |
|---|---|---|
| `GameExitedError` | `STATUS_GONE` | The game process exited; nothing on the session works again. Only this ends a retry loop |
| `CallFailedError` | `STATUS_FAILED` | The call was tried and failed for a reason outside you, which the message names (a process that cannot be opened, a window or panel not there yet, a menu screen that closed); trying again may work once that changes |
| `UnsupportedError` | `STATUS_UNSUPPORTED` | This session, game or system cannot do it, and calling again does not change that: a call that needs a native module inside the game, or a system other than Windows |
| `NoInGameDllError` | `STATUS_NO_DLL` | The game runs no in-game DLL yet, or one of another build than this package: wait for `CAP_COMMANDS`, or load it with `attach` |
| `OtherGameError` | `STATUS_OTHER_GAME` | `start_game` found another StarCraft running and started nothing, because a game started beside it would end at once: close that game, or pass `other_instances=True` |
| `NativeCallError` | any other | `STATUS_UNSUPPORTED_BUILD`, `STATUS_INSTALL_FAILED`, `STATUS_BUSY`, `STATUS_INVALID`, ... |

`step` and `acquire` return `False` and `None` for the normal "no match" and timeout cases, and raise `GameExitedError` when the game process is gone. `acquire` raises with `STATUS_TIMEOUT` when the frame could not be read just now: call it again. Messages and their fixes: [Troubleshooting](TROUBLESHOOTING.md#c-abi-and-bindings).

## 4. Commands

**What this session can do.** `session.capabilities()` returns the `CAP_*` bits; a call that needs a bit fails while it is 0, with the exception of its status. The bits and what needs them: [Building tools, What this session can do](BUILDING-TOOLS.md#what-this-session-can-do).

Commands need the in-game DLL in the game (`CAP_COMMANDS`; `NoInGameDllError` without it). `attach` and `start_game` put it in, and so does any program that loads it, `bwrapi-inject.exe` among them. A session opened before the DLL went in sends commands once it is in, and a command needs no acquired frame.

```python
(command_id,) = session.submit(abi.command_move([unit_id], 1024, 768))
outcome = session.result_wait(command_id, 1000)  # outcome.state: abi.RESULT_OK once the game's command functions ran
```

- `abi.command_<kind>(...)` builds the `abi.Command` of a kind from the fields it reads, generated with the binding (`command_move(units, x, y, flags=0)`, `command_select(units)`, `command_group_set(group)`, `command_leave()`, `command_print_text(text)`, ...). An order with `units` empty goes to the units the local player has selected; `command_select`, `command_group_set` and `command_group_select` select, assign a group and recall it as the player's clicks and keys do and send the same packets; a group changes the frame after its `command_group_set`, so recall it in a later frame. `SOURCE_GROUPS` reads the groups ([`examples/python/abi_groups.py`](../examples/python/abi_groups.py)).
- `submit` takes one command or a sequence and returns their ids in order.
- `result_poll(id)` and `result_wait(id, timeout_ms)` return an `Outcome(state, frame_hint, message)` for a command id or a request id. `state` is a `RESULT_*` value: `RESULT_PENDING` until the frame boundary runs the command, `RESULT_OK`, `RESULT_FAILED`, `RESULT_UNAVAILABLE`, `RESULT_NOT_EXECUTED`, or `RESULT_EXPIRED` once the game dropped the id (it keeps the newest 1024 command ids and every request that has not ended, however many; an ended request's outcome stays while the session that posted it is open and no session read it, and once read or once that session closed, until more than 64 such outcomes are kept). `message` is the reason when the state is neither pending nor OK (also `result_message(id)`): a sentence, and for a request the text the game put up.

## 5. Starting a game and its lobby

Wait for the capability and the stage, not for how the DLL got into the game. The complete runnable versions are [`examples/python/abi_lobby.py`](../examples/python/abi_lobby.py) (one game and a match) and [`examples/python/abi_start_instances.py`](../examples/python/abi_start_instances.py) (several games).

```python
pid = native.Session.start_game(game_exe)    # starts StarCraft with bwrapi.dll loaded
with native.Session.open_with_commands(pid, 120_000) as session:
    # poll until session.stage() is STAGE_MENU with STAGE_FLAG_IMAGES_READY in its flags
    outcome = session.lobby_create(abi.LOBBY_SINGLE_PLAYER, "maps/(2)Boxer.scm", race=abi.RACE_TERRAN).wait(60_000)
    # outcome.state == abi.RESULT_OK once the lobby shows; outcome.message says why it failed
    session.lobby_start().wait(60_000)                  # the match runs
```

`start_game` loads the package's `bwrapi.dll` of the game's bit width, so a 64-bit Python starts an x86 game too; pass `bwrapi=` to load another file. `environment={"BWAPI_CONFIG_AUTO_MENU__MAP": ...}` adds variables to that game's environment, which is how each game of several gets its own `bwapi.ini` settings, and `other_instances=True` lets a game start while others from the same executable run. `session.config_apply().wait(...)` has the in-game DLL apply `bwapi.ini` to the game (its `auto_menu`, seed, speed and replay-save keys); a program that starts a game itself asks for it, and the BWAPI server asks on its own. It ends `RESULT_FAILED` naming the detour when one the replay save name or the seed override needs does not stand; the rest still applies, and calling again tries that detour again.

- `lobby_create`, `lobby_set_slot`, `lobby_move`, `lobby_start`, `lobby_cancel`, `match_start`, `menu_press`, `menu_select`, `game_save`, `file_copy` and `config_apply` return a `Request`. `wait(timeout_ms)` and `poll()` return its `Outcome`. `RESULT_OK` means the effect shows in the game; `RESULT_EXPIRED` means the game no longer keeps that outcome. The races are `abi.RACE_ZERG`, `RACE_TERRAN`, `RACE_PROTOSS` and `RACE_RANDOM`.
- A lobby has 12 slots: the player slots 0 to 7, then the observer slots 8 to 11 (`SLOT_NONE` in a lobby without them; `SLOT_OBSERVER_OPEN` open, `SLOT_OBSERVER` a player watching). `lobby_read().local_slot` is the local player's slot. A network lobby's host opens and closes an observer slot with `lobby_set_slot(slot, SLOT_OPEN | SLOT_CLOSED, race)`, and `lobby_move(from_slot, to_slot)` moves a player: the host any player, a joined player only itself, between a player and an observer slot.
- `stage()`, `capabilities()`, `lobby_read()`, `menu_read()` (`MenuControl` rows with the `text` decoded), `menu_entry()` ([`examples/python/abi_menu.py`](../examples/python/abi_menu.py)) and the panel calls `panel_open`, `panel_send`, `panel_next` and `panel_close` are wrapped too. `menu_hide(screen, id, hidden=True)` hides a control of a menu screen (id 0: the whole screen) on every open screen of that name until `hidden=False` or the session's end (`CAP_SCREEN`).
- `key(key, action)` and `mouse(x, y, action)` post input (modifiers or-ed into `action`; with the in-game DLL the game sees exactly those modifiers, and the ones the player holds besides are up for the event; `MOUSE_WHEEL_UP` and `MOUSE_WHEEL_DOWN` turn the wheel, and a mouse event reaches the input captures as the player's mouse does); [`examples/python/abi_input.py`](../examples/python/abi_input.py) drags a selection box, sets a group, orders it, saves and copies a file. `replay_commands(from_offset)` returns `(entries, next_offset)`: pass the offset back to read on; a returned offset of 0 with no bytes after a nonzero offset means a new match began, so start from 0 ([`examples/python/abi_replay_commands.py`](../examples/python/abi_replay_commands.py)).
- `native.config_string(section, key)` and `native.config_int(section, key, default)` need no session; they read the BWAPI configuration for the executable of the calling process, and `native.instance_number()` gives BWAPI's instance number of the calling process: the running processes of its executable, itself included, so the first game is 1.

## 6. In the game or outside

A session from `open` or `attach` reaches a game from outside. Python cannot run inside the game, so the calls only a module inside the game can make (`bwr_open_self`, the frame, loop, input and render callbacks, and measuring text in the game's own font) have no Python name: a native module inside the game (`bwr_open_self` in C, C++, Rust or a .NET native library) makes them. Drawing and the player's input work from outside, when the game runs the in-game DLL (`capabilities() & abi.CAP_SCREEN`; `NoInGameDllError` without it): a program of its own draws over the game with no module in it ([`examples/python/abi_panel.py`](../examples/python/abi_panel.py): a rounded panel with text in an installed font, and the clicks inside it). The wrapped calls:

- `draw(shapes, text=, pixels=, resolution=, ...)` shows a list of `abi.Shape` until the next `draw`; no shapes clears it.
  - `resolution=abi.RESOLUTION_GAME` (the default, the 480-row game screen) draws BWAPI's shapes pixel for pixel.
  - `abi.RESOLUTION_RENDER` (the pixels the game renders in, `Viewport.render_width` by `render_height`, unknown until the game has drawn a screen) draws them with the game's renderer, where the other `Shape` columns apply: `radius`, `feather`, `stroke`, gradients, dashes, arcs, `rotation`, `slice`, `abi.SHAPE_SPRITE`, `abi.SHAPE_CLIP`, `abi.SHAPE_OPACITY`, `abi.COORDINATES_MAP_ANCHOR` and the text columns from `font` on ([`BwrShape`](C-ABI.md#bwrshape)).
  - A list with a value the DLL does not accept is refused whole (`NativeCallError`, `STATUS_INVALID`; the message names the shape and column).
- `render_wait(timeout_ms)` returns the game's screen update count once an update came, and None otherwise: a program of its own draws after each.
- `image_set(image, width, height, pixels, flags=0)` gives a sprite its RGBA bytes (copied before the call returns; no `pixels` removes the image; `abi.IMAGE_FLAG_PREMULTIPLIED`, `abi.IMAGE_FLAG_NEAREST`), `image_share(image, handle, flags=0)` takes another process's Direct3D 11 shared texture and `image_state(image)` says `abi.IMAGE_STATE_PENDING`, `READY` or `FAILED`.
- `font_set(font, source, name, pixel_size, weight=0, italic=False, game_font=0)` sets font number `font` (1 or more) to an installed Windows font family `name` (`abi.FONT_SOURCE_SYSTEM`), to the faces of the game's font `game_font` as the game holds them in its memory (`abi.FONT_SOURCE_GAME`; `game_font_read(game_font)` lists them as `GameFace` rows with the `family` decoded) or to the font file of the game's data at the path `name` (`abi.FONT_SOURCE_GAME_DATA`); no `source` removes it. A `Shape` with that `font` draws text in it. `text_size(text, shape, resolution)` returns the `(width, height)` of a text as that text shape draws it. In an installed font it works on any thread; in the game's own fonts (`font` 0) it needs a native module inside the game, so from Python it raises `UnsupportedError`.
- These change what the game's own screen looks like ([The game's own interface](BUILDING-TOOLS.md#the-games-own-interface)):
  - `ui_hide(parts)` hides `abi.PART_*` parts;
  - `tint_set(tints, text=)` sets a table of `abi.Tint` (`BwrTint` in the C ABI reference);
  - `cursor_scale(scale, anchor_x, anchor_y)` and `cursor_read()`;
  - `world_height(share)`: the world on the top `share`, 0.5 to 1, of the screen's height; 1 draws it behind the console, 0 takes the request off;
  - `unexplored_shade(shade)`: how dark unexplored parts of the map draw, 1 the game's own black, 0 as dark as explored parts out of sight (Direct3D 11 only, `CAP_COMPOSER`);
  - `filter_set(kind, strength, params)` puts a filter over the screen.
- `PART_WORLD` and `PART_HUD` need only `CAP_SCREEN`; the other parts and the calls that tint, scale or read the cursor, set the world's height or shade unexplored parts need `CAP_SCREEN_PARTS`. The place of a hidden minimap or console stays dark unless `world_height` draws the world behind it, and a hidden element's place still takes the player's clicks in the game, so cover it with an input capture.
- `input_capture(flags, rects, resolution)` takes the player's mouse inside `rects` (`(left, top, right, bottom)` tuples; the right and bottom edges are not inside), the keyboard (`abi.CAPTURE_FLAG_KEYBOARD`) or the whole mouse (`abi.CAPTURE_FLAG_MOUSE`) from the game (a key or button that went down to the game still comes up in it, and while the pointer's moves are taken the game's pointer stays where the game saw it last); `input_poll(capacity)` returns the queued `abi.Input` events with the count lost, and `input_text()` the text of the last polled event (`abi.INPUT_IME_UPDATE`, `abi.INPUT_IME_RESULT`).
- `target_read(target, target_box=, id=, screen=)` returns the `abi.TargetRect` of a `abi.TARGET_*` (a unit by `Units.id`, a console part by its `PART_*` bit, a menu control by id and `screen`, the minimap, the screen) at the last screen update (its first call starts a watch that lasts until `target_unwatch` with the same arguments or the session's end), and `image_game(image, kind, id, flags=0)` sets an image to a picture of the game's own data (`abi.GAME_IMAGE_*`; `image_state` is `IMAGE_STATE_PENDING` until it is ready; icons and wireframes are gray masks: color them with the sprite's `color`). A `Shape` with `target`, `target_id`, `layer`, `key`, `duration`, `ease`, `backdrop_blur` and the related columns is placed on a target, drawn among the game's layers, moved between lists and drawn as glass; [Drawing and input](BUILDING-TOOLS.md#drawing-and-input) says how. Both need `CAP_SCREEN_PARTS` (`image_game` needs `CAP_SCREEN`).
- The module function `native.picture_read(game, kind, ids, max_side=0, flags=0)` returns the pixels of the game's own pictures (`abi.GAME_IMAGE_*`) as `GamePicture`s (`id`, `status`, `width`, `height`, `rgba` bytes, straight alpha), the HD art (or the SD art with `IMAGE_FLAG_SD`) scaled down to `max_side` on the longer side (0: as the data holds them); `flags` takes `IMAGE_FLAG_TINT` and `IMAGE_FLAG_SD`. `game` is the game's executable or install folder (None: this process's executable). It reads the install's data in this process, with no session, running game or in-game DLL ([`examples/python/abi_game_pictures.py`](../examples/python/abi_game_pictures.py)).
- `events_subscribe(kinds)` follows the game events whose bit `1 << abi.EVENT_*` is set in `kinds` (0 stops) and `events_poll(capacity=64)` returns the queued `abi.Event` list with the count lost (`CAP_EVENTS`). `sound_set(sound, wav_bytes)`, `sound_play(sound, volume=1.0, pan=0.0, flags=0)` (returns the voice number), `sound_stop(voice=None)` (None stops every voice) and `sound_rule(game_sound, action, value=1.0, sound=0)` play the session's own WAV sounds (`CAP_SOUND`) and mute, rescale or replace the game's (`CAP_GAME_SOUNDS`, which a game started with `start_game` has; `UnsupportedError` in a game attached to later, and for `events_subscribe` of `abi.EVENT_GAME_SOUND`) ([Events and sounds](BUILDING-TOOLS.md#events-and-sounds), [`examples/python/abi_events.py`](../examples/python/abi_events.py)).
- `panel_html_set(panel, html)` puts `html` before `</head>` of the page of a game's web panel each time the game serves it while the session is open, such as a tab of the program's own on the settings screen (`OptionsPanel`); None takes it off (`CAP_PANEL_HTML`) ([A tab on the settings screen](BUILDING-TOOLS.md#a-tab-on-the-settings-screen), [`examples/python/abi_settings_tab.py`](../examples/python/abi_settings_tab.py)).
- `chat_capture(enable)` keeps the lines the player types (then not sent) and the lines the game receives, and `chat_next()` takes them one by one (`CAP_CHAT`). They work from outside the game; the game keeps a session's lines until it takes them.

The Python equivalents from outside the game: `step(timeout_ms)` and `acquire()` wait for and read each game frame, `render_wait(timeout_ms)` waits for each screen update, and `input_capture` and `input_poll` take the player's input. A BWAPI bot written in Python is waited for by the game each frame through the BWAPI layer (`bwrapi_bwapi`, see [bwapi/docs/PYTHON.md](../bwapi/docs/PYTHON.md)); the frame, loop, input and render callbacks themselves belong to a native module inside the game.

## 7. Raw calls and names

**`size` fields.** The wrapped calls fill the `size` of a struct with one (`Stage`, `Result`, `StartOptions` and the others). In a raw call, set it yourself: `abi.Stage(size=ctypes.sizeof(abi.Stage))`.

**Raw calls.** `session.lib` is the loaded library and `session.handle` the native session pointer; use them for the calls `Session` does not wrap. `native.inject(pid, module=None, export_name=None)` is `bwr_inject`: with no export it loads the in-game DLL alone (the package's, or `module`). `native.games()` is `bwr_games`: it lists the running StarCraft processes as `RunningGame(pid, bits, in_game_dll, window)` without a session. A raw call returns a status; `lib.bwr_last_error(session.handle)` gives its message. The low-level way without `Session` still works: `lib = native.load()`, then the C functions with ctypes, as in C.

- Names: a C constant loses its `BWR_` prefix (`BWR_OK` is `native.abi.STATUS_OK`, `BWR_SOURCE_UNITS` is `SOURCE_UNITS`, `BWR_CAP_COMMANDS` is `CAP_COMMANDS`, `BWR_STAGE_MENU` is `STAGE_MENU`, `BWR_RACE_ZERG` is `RACE_ZERG`) and a struct loses `Bwr` (`BwrFrame` is `native.abi.Frame`, `BwrLobbyConfig` is `native.abi.LobbyConfig`). `native.abi` (`bwrapi/_native.py`) is generated from the Rust definitions together with the C header.
- A text column holds `abi.Text` cells that point into the table's `text`; `native.text(frame.players, native.column(frame.players, "name")[row])` returns the whole text as a `str`, valid while the frame lease is held. The text of the C ABI is UTF-8.
- The web panels and the DAT, trigger, sprite and replay sources are described in the C ABI reference. `abi.command_set_dat(...)` (a game command) writes one cell of a DAT table, addressed by table number, column order and row. The .NET equivalents are in [`dotnet/BwrApi.Client`](../dotnet/BwrApi.Client/README.md).

## 8. Package and tests

Building the wheel and running the tests are in [CONTRIBUTING.md](../CONTRIBUTING.md).
