# Troubleshooting

[한국어](TROUBLESHOOTING.ko.md)

Find the message or symptom you see, then follow the fix. Quoted messages are the exact text BWRAPI prints; `<...>` parts vary.

This page covers both products:

- **BWAPI 4.4 bots and the launcher** (`bwrapi-bwapi`): [The Python bot waits forever](#the-python-bot-waits-forever), [The server already has a client](#the-server-already-has-a-client), [Client version mismatch](#client-version-mismatch), [The bot does not start](#the-bot-does-not-start), [The game runs slowly with a bot](#the-game-runs-slowly-with-a-bot), [`--mode` is ignored](#--mode-is-ignored), [The game window setting stays changed](#the-game-window-setting-stays-changed), and the `--game` messages.
- **Programs on the C ABI** (`bwrapi.native`, the C/C++ zip, `BwrApi.Client`): [C ABI and bindings](#c-abi-and-bindings).
- The rest is about both.

First, the commands that answer most questions. With `bwrapi-bwapi`:

```powershell
bwrapi-launcher doctor C:\Bots\MyBot.dll    # checks the bot's files; lists games with PID, x64/x86, server, log
bwrapi-launcher doctor                      # the same without a bot
```

With the package `bwrapi` alone, `python -c "from bwrapi import native; print(native.games())"` lists the games with PID, bit width and whether the in-game DLL runs in them (`bwr_games` in C, `BwrSession.Games()` in .NET).

Contents: [Where the logs are](#where-the-logs-are) · [Connecting to the game](#connecting-to-the-game) · [The bot does not start](#the-bot-does-not-start) · [Starting the game with `--game`](#starting-the-game-with---game) · [The game or bot stops](#the-game-or-bot-stops) · [Files and settings](#files-and-settings) · [C ABI and bindings](#c-abi-and-bindings)

## Where the logs are

| Log | Path | Has |
|---|---|---|
| DLL log | `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log` | What the in-game DLL reports: code patches it could not place, `auto_menu` (and its failed map copies), `save_replay`, the relay, the LAN tunnel. The file starts with each game process |
| Server log | `bwrapi_bwapi.log` in the same folder | What the BWAPI server reports: `[bwapi44] client connected mode=sync` when a bot connects, commands the server did not run, modules it could not load |
| Run log | `<bot folder>\<bot name>.run.jsonl` (for the bot `bwapi.ini` names and for a client: `%TEMP%`) | One JSON line per launcher step |
| Loader output | The run log path plus `.<game PID>.loader` | What an AIModule DLL writes to `cout` and `cerr` in an x64 game |

`doctor` prints the paths of both logs of each running game; `run` prints them after `[Injected]`. More: [launcher guide, Checking a run](../bwapi/docs/LAUNCHER.md#checking-a-run-and-reading-the-results).

## Connecting to the game

### Access is denied

```
cannot open process <PID> (Windows error 5: Access is denied.): StarCraft and this program run at different privilege levels: run both at the same level (both as administrator, or both not)
cannot connect to a BWAPI server: Windows error 5: Access is denied.; StarCraft and this program run at different privilege levels: ...
process attach failed: failed to open process for read/query access: access denied (Windows error 5): the game runs with higher privileges than this program; run this program as administrator too
```

The last line is what the C ABI (`bwr_open`, `bwr_inject`) and everything built on it report, including an injection that finds the game closed to it.

**Cause**: one of the two runs as administrator and the other does not. Windows does not let a normal process open an elevated one.

**Fix**: run StarCraft (or Battle.net, which starts it) and your terminal at the same level. Usually that means neither as administrator.

### Antivirus software removes or blocks the DLL or the injector

`bwrapi.dll` or `bwrapi-inject.exe` disappears after you unpack or install the package, or a start or an injection fails and your antivirus software reports a detection.

**Cause**: neither file is code-signed, and putting a DLL into another process is what malware does too, so some antivirus programs flag them.

**Fix**: build the files from the source of this repository ([Build and test](../CONTRIBUTING.md#build-and-test)) if you want to check what they are, then add an exclusion for the folder that holds them, or restore them from quarantine.

### No StarCraft is running, or several are

```
no StarCraft process is running: start the game first
<N> StarCraft processes are running (<PID>, <PID>): choose one with --process-id
```

**Fix**: start the game, or add `--process-id <PID>`. `doctor` lists the PIDs.

### The game build is not supported

```
unsupported game build (image size <hex>, build time <hex>): this bwrapi reads StarCraft: Remastered 1.23.10.13515 x64, 1.23.10.13515 x86
```

The C ABI returns `BWR_UNSUPPORTED_BUILD` with this message.

**Cause**: BWRAPI supports exactly StarCraft: Remastered 1.23.10.13515, and your game is another build (usually after a game patch).

**Fix**: use a BWRAPI release that lists your build. There is no setting that lets BWRAPI read an unknown build. When you open an issue, include this whole message ([FAQ](FAQ.md#what-happens-when-the-game-is-patched)).

### The Python bot waits forever

```
waiting for the BWAPI server in a running game (start StarCraft; pass --inject to put the server into it)
```

**Cause**: no BWAPI server is in a running game.

**Fix**: run with `--inject` (`bwrapi-run bot.py --inject`), or put the server in with the launcher first. To give up after some time instead of waiting forever, add `--wait <seconds>`; the bot then exits with:

```
no BWAPI server found: start StarCraft, and inject the server if it is not in the game yet (python -m bwrapi_bwapi.run <bot.py> --inject)
```

A line `connecting to the BWAPI server in process <PID>: it does not answer yet, trying every second` means the server was put into that game a moment ago and has not opened its connection yet; the bot connects within seconds and prints `connected to the BWAPI server in StarCraft process <PID>`. When a match starts it prints `match on <map> in StarCraft process <PID>: the bot runs`.

### The server already has a client

```
waiting for a free BWAPI server: process <PID> already has a client (stop that bot)
the BWAPI server in process <PID> already has a client: stop that bot
```

**Cause**: a server takes one bot at a time.

**Fix**: stop the other bot, or run this one on another game.

### Client version mismatch

A Python bot prints both client versions and gives up that server. A loader ends with code 17.

**Cause**: the bot was built with BWAPI 4.1 to 4.3 headers. The server speaks BWAPI 4.4 (client version 10003).

**Fix**: rebuild the bot with the BWAPI 4.4 headers (they are in `bwrapi-bwapi-windows.zip`).

## The bot does not start

### Nothing happens in an x86 game

`run` prints:

```
[Exited] pid=<PID> the in-game server loads <bot.dll> at match start
```

**Cause**: an x86 game loads the AIModule DLL itself, at the start of the **next** match. If you ran the launcher during a match, the bot waits for the next one.

**Fix**: leave the match and start a new one, or run the launcher while the game is in its menus. In an x64 game the bot joins a running match. Details: [Where the bot runs](../bwapi/docs/LAUNCHER.md#where-the-bot-runs).

### The launcher says `[Injected]` and `[Running]`, but the bot does nothing

`Injected` only means the server is in the game, and `Running` only means the loader process started.

**Fix**: look for `[bwapi44] client connected` in the server log. If it is not there, the bot did not connect: read the loader output (`<run log>.<game PID>.loader`). If it is there, the bot is connected and its own logic decides what it does.

### The game shows `ERROR: Failed to load the AI Module` and the log `Could not find ai under ai`

```
ERROR: Failed to load the AI Module ""
[bwapi44] Could not find ai under ai in the bwapi.ini
```

**Cause**: when a match starts and no client is connected, the server does what BWAPI does: it looks for an AIModule in the `ai` key of `bwapi.ini`. A Python bot or a client program uses no `ai` key, so with none connected yet both lines are the normal result, and the server turns on complete map information and user input, as BWAPI's dummy module does, and the match goes on. Both lines are gone when the bot is connected before the match starts.

**Fix**: nothing is wrong when the bot connects afterwards (the log shows `client connected`). To avoid the lines, start `bwrapi-run bot.py` or your client program first: it waits for the server and connects at once.

### `[Warning]` or `[FAIL]` before the game starts, or `[Failed]` later

```
[Warning] bwrapi-loader error <code>: <message>
```

**Cause**: the loader checks every AIModule DLL before a game is started. `doctor` prints what it finds as `[FAIL]` and returns 2. `run` prints it as `[Warning]` and goes on: the game shows `ERROR: Failed to load the AI Module` and the match is played without the bot. In an x64 game the loader gives the match the dummy module the same way and plays it.

**Fix**: the codes (2 and 11 to 17; a loader ends with one only for `--check`, for 16 and 17, and for a TournamentModule the tournament loader cannot load), their causes and fixes are in [Moving from BWAPI 4.4, When it does not start](../bwapi/docs/PORTING.md#when-it-does-not-start).

If the loader itself cannot start, the message is `the loader could not start: a DLL it needs is missing from this PC (status 0xC0000135)`.

### The bot cannot find `bwapi-data\read` or `write`

**Cause**: the bot looks for them in its working folder, which depends on the game's bit width and on how you named the bot.

**Fix**: for an x64 game, add `--directory <the folder that holds bwapi-data>`. For an x86 game the working folder is the game's; the server log names it at the match start. See [Working folder](../bwapi/docs/LAUNCHER.md#working-folder).

### `bwapi.ini` is not used

Nothing is reported. A missing `bwapi.ini` is BWAPI's defaults: `[auto_menu]` is OFF, so the game stays in its menus, and `run` without a target finds no `ai` key and puts in the server only.

**Cause**: the file is not at `bwapi-data\bwapi.ini` beside `StarCraft.exe`, or `BWAPI_CONFIG_INI` names a file that does not exist. The launcher and the server read the same place.

**Fix**: put the file there, or point `BWAPI_CONFIG_INI` at it. A key can also be set by `BWAPI_CONFIG_<SECTION>__<KEY>`, which wins over the file.

### The `auto_menu` stops before the match

**Cause**: no file matches `map`, or the game's create screen does not take the one it drew. `map` is looked for beside `StarCraft.exe`, in the folder above it and in `Documents\StarCraft`. A file outside the folders the game lists is copied into `Documents\StarCraft\Maps\BWRAPI`; a copy that fails is written to the DLL log as `auto_menu: <file> could not be copied into the BWRAPI map folder: <reason>`.

**Fix**: check the `map` path (`*` and `?` work in the file name) and the DLL log. A map the create screen refuses draws the next one; after more than 50 refused maps the menu stops driving and leaves the game where it is. A lobby request of the C ABI (`bwr_lobby_create`) instead ends `BWR_RESULT_FAILED` with the message `no map file matches <map>` or `the game's map list does not hold <map>`.

When the menu stands on the login screen or its new-ID popup, the DLL log reads `auto_menu: the game did not create the character <name>: ...`: the game did not take the new name of `character_name` (for one, another game created the same character a moment before, and this login screen still lists the characters as they were). The name is typed once. **Fix**: name a character that exists, or give each game its own `character_name`.

### A LAN match starts without its observer, or stays at frame 0

**Cause**: the host started before the observer joined, or an observer of another bit width than a joined player joined while a player slot was still open: the game moves such an observer out of the players' network ids as the match starts, and games of different bit widths take that move at different times.

**Fix**: count the observers in the host's `wait_for_min_players` (3 for two players and one observer), and use a map with as many player slots as players. An observer with `observer = ON` then joins after the players by itself, whenever it starts. With the C ABI's lobby requests, have the observer join after the players ([`observer`](BWAPI-INI.md#observers)).

## Starting the game with `--game`

When the launcher started the game and a later step fails, it closes that game and prints the reason.

### The game closes as soon as it starts

A game that ends within seconds of starting has one of two causes.

**Cause 1: `-launch` is missing.** `StarCraft.exe` started without arguments, from a shortcut, Explorer or a script, ends by itself within seconds: a game that Battle.net did not start needs `-launch`. **Fix**: start it with `StarCraft.exe -launch`. `bwrapi-launcher run --game` and `bwr_start` add `-launch` themselves.

**Cause 2: another StarCraft is running.** The games share one single-instance event, so a second game started beside the first ends at once, whoever started it. The launcher, `bwr_start` and the two SDKs refuse to start a game beside a running one, before they start it:

```
launcher error: cannot start <StarCraft.exe>: another StarCraft is already running, and a game started beside it ends at once: close that game, or start this one beside it (--multi-instance, or --process-id to attach to that game instead of --game)
```

**Fix**: do one of the three things the message says. `bwr_start` returns `BWR_OTHER_GAME` with the first part of that sentence, Python `start_game` raises `OtherGameError` and names `other_instances=True`, and .NET `StartGame` throws `BwrException` with `BwrStatus.OtherGame` and names `BwrStartFlags.OtherInstances`. A game you start by hand beside a running one has no such check: close the other game first. Games started with `--multi-instance` or `BWR_START_FLAG_OTHER_INSTANCES` may start at the same moment from several programs: the starts take turns, and a game started by hand in the same moment does not end them, but it ends itself when it comes up after one of them.

With `--multi-instance` already given, the message reads:

```
StarCraft process <PID> exited (code <n>) before its window was up although --multi-instance let it start beside process <PID>: start this one again
```

**Fix**: start the game again.

### The game exits before its window is up

```
StarCraft process <PID> exited (code <n>) before its window was up: start the game by hand to see why it does not run
```

**Fix**: start the game by hand. If it does not run either, the problem is in the game installation.

### The frame hook or the server does not go in

```
the frame hook did not install in StarCraft process <PID> within 60 seconds: <reason>
cannot inject the server into StarCraft process <PID>: <reason>
```

**Fix**: read the reason after the colon. An `unsupported game build` reason means [the build is not supported](#the-game-build-is-not-supported); an access error means [the privilege levels differ](#access-is-denied).

### The DLL does not load before the game's own code

```
bwrapi.dll did not load into game <PID> before its own code ran, so the code hooks cannot go in: <reason>
```

**Cause**: `--game` loads `bwrapi.dll` ahead of the game's code. When that step fails, the start fails and the launcher closes the game; it does not load the DLL later instead.

**Fix**: read the reason after the colon. A game that is already running can still be attached to with `--process-id`, without the code patches, which are changes BWRAPI makes to the game's own code in a game it starts ([what they are](BUILDING-TOOLS.md#started-or-attached); [Frames that do not advance](../bwapi/docs/BWAPI-COMPATIBILITY.md#frames-that-do-not-advance)).

### A 32-bit process cannot start an x64 game

```
this 32-bit process cannot load bwrapi.dll into the 64-bit game <PID>: start it from a 64-bit process
```

**Cause**: starting a game loads `bwrapi.dll` into it before its own code runs, and a 32-bit process cannot do that in a 64-bit game. This is the case for 32-bit Python or a 32-bit program calling `bwr_start` or the launcher's `--game` with the x64 `StarCraft.exe`. The game is closed again.

**Fix**: run the start from a 64-bit process (64-bit Python, a 64-bit program), or start the x86 `StarCraft.exe` instead.

### `--game` and `--process-id` together

```
launcher error: --game starts a new game and --process-id attaches to a running one: use one
```

**Fix**: use one of them. `--multi-instance` also needs `--game`.

## The game or bot stops

### Minimizing the game stops everything

A minimized game window stops the game: no frame advances until you restore it. In sync mode the bot gets no frames either.

**Fix**: do not minimize the game. A hidden window (`ShowWindow(hwnd, SW_HIDE)`) keeps running ([Python guide for bots, section 1](../bwapi/docs/PYTHON.md#1-install-and-run)).

### The game runs slowly with a bot

In sync mode the game waits for the bot every frame, as in BWAPI, so a slow `onFrame` slows the game.

**Fix**: make `onFrame` faster, or run in async mode (`--mode async`), where the game does not wait.

### The x86 game ends in a very long fast match

**Cause**: the x86 game's own record of a match grows with every frame, and the game runs out of memory when one match passes about 11 million frames: at speed 0 with the screen off, in six to seven minutes.

**Fix**: use the x64 game for long fast runs, or start a new match before that. The frame count is `game_frame` of a frame, or `Broodwar.getFrameCount()`.

### A match stands still while a relay is set

**Cause**: the match takes its turns from your relay (`[relay] server`), and the game is waiting for it: the relay does not send a step until every slot of the match's set that is still in the match has sent its turn (the people and the observers the game seats, [slots of a match](BWAPI-INI.md#slots-of-a-match)), or the game cannot reach the relay. The DLL log says which: `relay: cannot reach ...` or `relay: the connection ended (...); reconnecting` while the game tries again, and `relay: ...; the match waits for the relay and can only be left` once the relay refused the match. BWRAPI includes no relay server; yours decides when a slot that stays silent is out ([bwapi.ini, Leaves and reconnection](BWAPI-INI.md#leaves-and-reconnection)).

**Fix**: bring the relay back, or leave the match: `leaveGame()` (a `BWR_COMMAND_LEAVE` command), while the relay is not reached, refused the match or has sent no step of it yet, plays the rest of the match on the local turns alone and ends it; otherwise the relay plays the leave on its next step. A game whose DLL log says `this game takes no code patches` has none: it was attached to, not started, by BWRAPI, or the line `code patches: not installed, <reason>` before it says why they could not be placed. The turn keys of `[relay]` do nothing there.

### The game lists no LAN room of the other PC

**Cause**: the LAN tunnel is not in the room. Read the DLL log for a `tunnel:` line: `[relay] room is set but [relay] server is not` (both keys are needed in each game), `the relay refused the room` (the relay knows no such room, or it is full), `cannot reach <server>` (the relay is down), or `the Bonjour service does not answer on 127.0.0.1:5354` (the game finds LAN rooms through the Bonjour service that comes with it; without it it lists none, tunnel or not). `BWR_CAP_LAN_TUNNEL` of `bwr_capabilities` is set while the game is in the room.

**Fix**: set `server` and the same `room` in every game, start the relay first, and make sure the Bonjour service runs ([LAN tunnel](BWAPI-INI.md#lan-tunnel)). A room that the PC's own network already lists is not copied by the tunnel: the games on one LAN see it without it.

### `--mode` is ignored

```
--mode async is ignored without --inject: the server in the game keeps the mode it was injected with
```

**Fix**: the mode is set when the server is put in. Use `bwrapi-run bot.py --inject --mode async`, or `bwrapi-launcher run --mode async`.

## Files and settings

### The game window setting stays changed

**Cause**: a launcher that started the game with `--game` was killed before the game exited, so it could not put back the window setting in `Documents\StarCraft\CSettings.json`.

**Fix**:

```powershell
bwrapi-launcher restore
```

It prints `The StarCraft settings are put back.`, `Nothing to restore.`, or `A launcher is still running; it puts the settings back when it ends.` The next `run --game` also does it.

### A server or `bwrapi.dll` cannot be replaced

**Cause**: the game keeps the server DLL loaded and locked until it exits.

**Fix**: close the game, then replace or rebuild the file.

## C ABI and bindings

### `bwrapi.native` refuses the DLL

```
<path> implements C ABI <major>.<minor> but this package is built for C ABI 1.x: use the bwrapi.dll that ships with this package version
```

**Fix**: load the `bwrapi.dll` that came with the package (`native.load()` without a path does that).

The .NET binding throws `BwrLibraryException` with the same text for `BwrApi.Client`. A C program compares `bwr_abi_version() >> 16` with `BWR_ABI_MAJOR` itself; use the `bwrapi.h` and `bwrapi.dll` of one zip.

### An x86 program cannot read an x64 game

`bwr_open` of an x64 game from an x86 program returns `BWR_UNSUPPORTED` (Python `UnsupportedError`, .NET `BwrStatus.Unsupported`) with the message `this 32-bit process cannot read the 64-bit game <pid>: open it from a 64-bit process (a 64-bit program, or 64-bit Python)`.

**Fix**: build your program for x64. An x64 program reads both x64 and x86 games.

### Commands return `BWR_NO_DLL`

**Cause**: the game does not run the in-game DLL yet, or runs one of another build than your program (the message says which).

**Fix**: load it with `bwrapi-inject <PID> <zip>\x64\bwrapi.dll` (`x86\` for an x86 game), with `bwr_inject(pid, NULL, NULL)` (Python `Session.attach(pid)`, .NET `BwrSession.Attach`), or with any launcher command. A session opened before can send commands once the DLL is in; `bwr_capabilities` shows `BWR_CAP_COMMANDS` when it is. For another build, use the `bwrapi.dll` that matches your program's `bwrapi.h`. In Python the exception is `NoInGameDllError`.

### A command ends `OK` and nothing happens

**Cause**: `BWR_RESULT_OK` of a command means the game's own function ran. The game refuses some orders without a word: an enemy unit as the one to command, a build with too few minerals or no room.

**Fix**: check the effect in the values of the next frame (`bwr_acquire` after the frame boundary that ran the command), not in the result.

### Something I drew does not show, or a hidden part still takes clicks

**Cause**: a draw call needs the in-game DLL in the game (`BWR_CAP_SCREEN`; without it `BWR_NO_DLL`, as above). Then one of these:

- A sprite of an image that is not ready or failed draws nothing (`bwr_image_state` says which).
- A text shape whose `font` the session has not set with `bwr_font_set` draws nothing. A family that is not installed, a file the game's data lacks, or a game font the game has not loaded fails `bwr_font_set` with `BWR_FAILED` (the message says which).
- `BWR_CAP_COMPOSER` is 0, so rounded, faded and smoothed shapes are drawn as plain rectangles.
- `Viewport.render_width` is unknown before the game has drawn a screen, so a `BWR_RESOLUTION_RENDER` measure of the game's own font fails with `BWR_FAILED` until then.
- A list with one value `bwr_draw` does not accept is refused whole with `BWR_INVALID`; the message names the shape and column.
- A hidden minimap or console leaves its place black unless `bwr_world_height` draws the world behind it, and a hidden control still takes the clicks of its place in the game, as the game's own.

**Fix**: read the status and message of each call, ask `bwr_capabilities` first, and wait for `bwr_image_state` to say ready. To take the clicks of a place, `bwr_input_capture` a rectangle over it.

### A shape on a unit does not show, or `bwr_target_read` fails

**Cause**: shapes with a `target` and `bwr_target_read` need `BWR_CAP_SCREEN_PARTS` (`BWR_UNSUPPORTED` without it). Then one of these:

- A shape on a target that does not show is not drawn: a unit that died, is carried or is out of the player's sight, a console part or menu screen that is not open.
- A shape on a unit that is off the screen is drawn only with `BWR_TARGET_EDGE_KEEP` or `BWR_TARGET_EDGE_TURN`.
- A shape on `BWR_LAYER_UNDER_UNIT` or `OVER_UNIT` waits until the unit's pictures are found. A shape in a world layer (`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`) is under the fog of war.
- `bwr_target_read` fails with `BWR_FAILED` until the game draws its next screen after the watch started.
- A glass shape (`backdrop_blur`) draws its color alone without `BWR_CAP_COMPOSER`, in a world layer, and while the game does not draw its screen (a minimized window).

**Fix**: ask `bwr_capabilities` first, give the shape the layer you mean, and call `bwr_target_read` again after the next screen update (`bwr_render_wait`).

### `bwr_sound_rule` or the `GAME_SOUND` event is `BWR_UNSUPPORTED`

**Cause**: they need `BWR_CAP_GAME_SOUNDS`, which is set only in a game BWRAPI started (`bwr_start`, `bwrapi-launcher run --game`); in a game the program attached to later it stays 0 ([FAQ](FAQ.md#why-does-a-game-sound-rule-fail-with-bwr_unsupported-in-a-game-i-attached-to)).

**Fix**: start the game with `bwr_start`. Your own sounds and the other events work in an attached game.

### A call fails and I do not know what to do next

Every status says what to do next, and `bwr_last_error` has the sentence ([Status codes](C-ABI.md#status-codes)):

| Status (Python exception, .NET `BwrStatus`) | Do |
|---|---|
| `BWR_NOT_IN_GAME` | Wait for a match |
| `BWR_TIMEOUT`, `BWR_BUSY` | Call again |
| `BWR_GONE` (`GameExitedError`, `Gone`) | Stop: the game exited, or no process has that id. Nothing else ends a retry loop |
| `BWR_FAILED` (`CallFailedError`, `Failed`) | Read the message: a system error, a window or panel not there yet, a menu screen that closed. It may work once that changes |
| `BWR_INVALID` | Fix the call |
| `BWR_UNSUPPORTED` (`UnsupportedError`, `Unsupported`) | Take another way: calling again changes nothing (for example a callback, or the chat capture, on a session from `bwr_open`) |
| `BWR_UNSUPPORTED_BUILD`, `BWR_INSTALL_FAILED` | The game build has no layout, or the frame hook did not install; the message says which and why |
| `BWR_NO_DLL` (`NoInGameDllError`, `NoDll`) | Wait for or load the in-game DLL (above) |
| `BWR_OTHER_GAME` (`OtherGameError`, `OtherGame`) | `bwr_start` found another StarCraft running and started nothing: close it, or set `BWR_START_FLAG_OTHER_INSTANCES` |

A command or a request that ended without `BWR_RESULT_OK` has its reason in `bwr_result_message` (Python `outcome.message`, .NET `BwrOutcome.Message`): for a lobby request it is the text the game put up, in the game's language, or a sentence of BWRAPI's own such as `no map file matches <map>`.

### Something else

Open an issue with the information listed in [Issues and contributing](../README.md#issues-and-contributing).
