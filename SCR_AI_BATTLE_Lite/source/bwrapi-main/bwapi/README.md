# BWRAPI BWAPI

[한국어](README.ko.md)

BWAPI 4.4 for StarCraft: Remastered. It runs BWAPI 4.4 bots, written in C++ or Python, on the x64 and x86 games of StarCraft: Remastered 1.23.10, and existing C++ bots need no rebuild: AIModule DLLs, client programs and TournamentModules built with the BWAPI 4.4 headers.

A BWAPI server inside the game, `bwrapi_bwapi.dll`, fills the official BWAPI 4.4 `GameData` every frame, and bots connect to it with the official shared memory and pipe protocol (client version 10003), as they did to `BWAPI.dll`. The server reads the game only through the public C ABI of [BWRAPI](../README.md) (`bwrapi.h`, and the `bwrapi.dll` in the game), and the launcher `bwrapi-launcher` puts both into the game and starts the bot, in the place of Chaoslauncher.

**Notice.** BWRAPI is an independent, unofficial project, not made, endorsed or supported by Blizzard Entertainment. StarCraft is a trademark of Blizzard Entertainment.

Contents: [What works where](#what-works-where) · [Install](#install) · [Quick start](#quick-start) · [Running a bot](#running-a-bot) · [Coming from BWAPI 4.4](#coming-from-bwapi-44) · [When something goes wrong](#when-something-goes-wrong) · [Known limitations](#known-limitations) · [Documentation](#documentation) · [Folders](#folders) · [Build](#build) · [License](#license)

## What works where

The game build, the system and the kinds of match are those of BWRAPI ([What works where](../README.md#what-works-where)). For a bot:

| | x64 game | x86 game |
|---|---|---|
| C++ AIModule DLL (a 32-bit DLL) | Runs in the x86 loader, a separate process; can join a running match | Loaded by the game at the start of the next match |
| Client program, Python bot | Connects to the server in the game | Same |

How the game was started matters too, for both widths:

| | BWRAPI started the game | BWRAPI attached to a running game |
|---|---|---|
| How | `bwrapi-launcher run --game <StarCraft.exe>` | A game you started yourself (Battle.net or directly): `bwrapi-launcher run`, `bwrapi-run --inject` |
| `onFrame` while a match or replay is paused, or a replay has ended | On every step of the match loop | Once per frame time of the game's speed, from the in-game DLL's watch thread |
| `onEnd` of a match left early | Before the game leaves the match | After the game has left it, possibly before its menu shows |
| Working folder of the game (where an AIModule in an x86 game finds `bwapi-data\read` and `write`) | The folder of `StarCraft.exe` | The folder the game was started in; Battle.net gives its own |

The rest of BWAPI's behavior is the same either way. The reason is the code patches that only a game BWRAPI started takes ([README, What works where](../README.md#what-works-where)); the exact rules are in [Frames that do not advance](docs/BWAPI-COMPATIBILITY.md#frames-that-do-not-advance).

## Install

| Package | For | How |
|---|---|---|
| Python `bwrapi-bwapi` | Python bots, the launcher, and most C++ bot users | `pip install bwrapi-bwapi` |
| `bwrapi-bwapi-windows.zip` | Building BWAPI 4.4 bots in C++, and running them without Python | [GitHub Releases](https://github.com/moccohello/bwrapi/releases); `README.txt` in the zip |

- **Python package `bwrapi-bwapi`**: the launcher (`bwrapi-launcher`), the Python BWAPI API (`bwrapi_bwapi`, run with `bwrapi-run`), and the BWAPI server of each game bit width and the x86 loaders, in `bwrapi_bwapi\bin\x64` and `bwrapi_bwapi\bin\x86` inside the installed package. It installs the package `bwrapi` of the same version, whose `bwrapi.dll` and injector it puts into the game. `bwrapi-launcher` and `bwrapi-run` are the same as `python -m bwrapi_bwapi.launcher` and `python -m bwrapi_bwapi.run`. The examples are not in the package; they are in [examples](examples).
- **`bwrapi-bwapi-windows.zip`**: `x64\` and `x86\` (`bwrapi_bwapi.dll`, `bwrapi.dll`, `bwrapi-inject.exe`), the x86 loaders, `bwapi\` (BWAPI 4.4 headers, `BWAPILIB.lib`, `BWAPIClient.lib`, their sources, `bwapi.props` and the official example projects), `README.txt`, `PORTING.md` and the license and notice files. It holds all a bot needs to run.

Requirements, besides those of [BWRAPI](../README.md#requirements):

- 64-bit Python 3.11 or later, for the launcher and Python bots. The 64-bit Python reads and starts x86 and x64 games alike.
- C++ bots: x86 (Win32) DLLs or programs built with the BWAPI 4.4 headers, as for BWAPI. A bot built with the usual `/MD` runtime needs the *Microsoft Visual C++ Redistributable (x86)* of the Visual Studio that built it; `doctor` names it when it is missing. The server and the loaders need no runtime.

## Terms

The terms of the core (session, in-game DLL, code patches) are in [README, Terms](../README.md#terms). For bots:

- **BWAPI server**: `bwrapi_bwapi.dll`. It runs inside the game and fills BWAPI's `GameData`, so BWAPI 4.4 bots can connect to it. It plays the part of BWAPI's `BWAPI.dll`.
- **in-game DLL**: `bwrapi.dll` once it is loaded into the game. The launcher loads it into the game before the BWAPI server, which reads the game through it.
- **AIModule DLL**: a BWAPI bot built as a DLL (`gameInit`, `newAIModule`).
- **loader**: `bwrapi-aimodule-loader.exe`, the x86 process that runs an AIModule DLL for an x64 game.
- **product**: one bot entry the launcher runs (a DLL path, or an entry of a products file).
- **BWAPI zip**: `bwrapi-bwapi-windows.zip`.

## Quick start

### Write a bot in Python

1. Install 64-bit Python 3.11 or later, then the package:
   ```powershell
   pip install bwrapi-bwapi
   ```
2. Save this bot as `bot.py`; it is the file [examples/bot.py](examples/bot.py). It sends its workers to mine and trains more of them.
   ```python
   from bwrapi_bwapi import AIModule, Broodwar, Filter

   class Bot(AIModule):
       def onStart(self):
           Broodwar.sendText("hello from Python")

       def onFrame(self):
           me = Broodwar.self()
           if me is None or Broodwar.isReplay():
               return
           Broodwar.drawTextScreen(10, 10, "frame %d  minerals %d", Broodwar.getFrameCount(), me.minerals())
           # Commands reach the game only after the latency, so do not repeat them in between.
           if Broodwar.getFrameCount() % max(Broodwar.getLatencyFrames(), 1):
               return
           for unit in me.getUnits():
               if not unit.exists() or not unit.isCompleted():
                   continue
               kind = unit.getType()
               if kind.isWorker() and unit.isIdle():
                   mineral = unit.getClosestUnit(Filter.IsMineralField)
                   if mineral is not None:
                       unit.gather(mineral)
               elif kind.isResourceDepot() and unit.isIdle():
                   unit.train(kind.getRace().getWorker())

       def onUnitDestroy(self, unit):
           if unit.getPlayer() is Broodwar.self():
               Broodwar.printf("lost %s", unit.getType())
   ```
3. Start StarCraft: Remastered and open a custom game against the computer ([or let BWRAPI open it](#open-a-match)). Battle.net starts the game as usual; to start `StarCraft.exe` yourself, run `StarCraft.exe -launch` ([why](../docs/TROUBLESHOOTING.md#the-game-closes-as-soon-as-it-starts)).
4. Run the bot:
   ```powershell
   bwrapi-run bot.py --inject
   ```
   `--inject` puts `bwrapi.dll` and the BWAPI server into the running game first.

You see the frame counter on the game screen and your workers mining. Stop the bot with Ctrl+C. Next: the [Python guide](docs/PYTHON.md). If something fails, see [Troubleshooting](../docs/TROUBLESHOOTING.md).

### Run an existing BWAPI 4.4 bot

This is for an AIModule DLL, a client program or a TournamentModule built with the BWAPI 4.4 headers. A program in another language that talks to the BWAPI server through the official client protocol (shared memory and pipe, client version 10003) connects like a `BWAPIClient` program, such as a Java bot on JBWAPI: start the game with `bwrapi-launcher run --game <StarCraft.exe>` and then the bot.

1. `pip install bwrapi-bwapi` (64-bit Python 3.11 or later). Without Python, use `bwrapi-bwapi-windows.zip` and its [README.txt](package/README.txt).
2. Check the bot:
   ```powershell
   bwrapi-launcher doctor C:\Bots\MyBot.dll
   ```
   It tells you whether the DLL is a 32-bit BWAPI module and whether the DLLs it needs are installed. If a game is running, it also shows whether it is x64 or x86. A client program (`.exe`) needs no check: it finds the server on its own, so `doctor` checks only the server files and lists the games.
3. Put your `bwapi-data` folder, with `bwapi.ini`, `read` and `write`, beside `StarCraft.exe` as with BWAPI, and name the DLL in the `ai` key of `bwapi-data\bwapi.ini` ([steps](docs/PORTING.md#3-put-your-bwapi-data-folder-in-place)):
   ```ini
   [ai]
   ai = C:\Bots\MyBot.dll
   ```
4. Start StarCraft: Remastered (as in [Write a bot in Python](#write-a-bot-in-python), step 3), stay in the menus, and run the bot the key names:
   ```powershell
   bwrapi-launcher run
   ```
   With the DLL on the command line instead (`run C:\Bots\MyBot.dll`), an x64 game looks for the bot's `bwapi-data\read` and `write` in the DLL's folder, not beside `StarCraft.exe`: add `--directory <the folder that holds bwapi-data>` ([Working folder](docs/LAUNCHER.md#working-folder)).
5. Open a custom game against the computer, or let `auto_menu` of `bwapi.ini` do it ([Open a match](#open-a-match)).

What you should see (the server log is `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.log`):

| Game | When the bot starts | The bot started | The bot did not start |
|---|---|---|---|
| x86 | At the start of the next match | Server log: `[bwapi44] working folder <folder>` | The game shows `ERROR: Failed to load the AI Module` |
| x64 | At once, in the x86 loader; it can join a match that is on | Server log: `client connected` | The launcher prints `[Warning]` or `[Failed]` with the reason |

Why the two differ: [Where the bot runs](docs/LAUNCHER.md#where-the-bot-runs).

Next: [Moving from BWAPI 4.4](docs/PORTING.md) for your `bwapi.ini`, your `bwapi-data` folder, client programs and tournament modules, and [BWAPI compatibility](docs/BWAPI-COMPATIBILITY.md) for what differs from BWAPI 4.4.

### Write a bot in C++

A new C++ bot is a BWAPI 4.4 AIModule DLL, built as for BWAPI: **Win32 (x86), Release**.

1. Unzip `bwrapi-bwapi-windows.zip`. Its `bwapi\` folder has the BWAPI 4.4 headers, `BWAPILIB.lib`, `BWAPIClient.lib`, `bwapi.props` and the official `ExampleAIModule`, `ExampleAIClient` and `ExampleTournamentModule` projects.
2. In a *Developer Command Prompt for VS*, in the unzipped folder:
   ```bat
   msbuild bwapi\examples\ExampleAIModule\ExampleAIModule.vcxproj /p:Configuration=Release /p:Platform=Win32
   ```
3. Run `bwapi\examples\ExampleAIModule\Release\ExampleAIModule.dll` as in [Run an AIModule DLL](#run-an-aimodule-dll).

The libraries are built with the Visual Studio of the release build; link them with the same or a newer toolset, or rebuild them from the included sources. Your own project, CMake and the rebuild steps: [Build a bot with the headers and libraries of the zip](docs/PORTING.md#build-a-bot-with-the-headers-and-libraries-of-the-zip).

### Examples

| Example | Language | Shows |
|---|---|---|
| [examples/bot.py](examples/bot.py) | Python | A BWAPI bot: workers mine, depots train workers |
| [examples/observe.py](examples/observe.py) | Python | Watch a match without a bot class: put the BWAPI server into the running game, connect, and print every player's unit count |
| `bwapi\examples\` in `bwrapi-bwapi-windows.zip` | C++ | The official BWAPI 4.4 `ExampleAIModule`, `ExampleAIClient` and `ExampleTournamentModule` |

## Running a bot

### Open a match

You can open the match by hand or let the BWAPI server do it.

**By hand**: start StarCraft: Remastered as usual (from Battle.net or directly) and open a custom game against the computer.

**Automatically**: put a `bwapi.ini` in a `bwapi-data` folder beside `StarCraft.exe` (for example `C:\Program Files (x86)\Battle.net\StarCraft\x86_64\bwapi-data\bwapi.ini`), as with BWAPI. What it holds depends on who plays the match.

For a **Python bot or a client program**, leave out the `ai` key:

```ini
[auto_menu]
auto_menu = SINGLE_PLAYER
map = Maps\(2)Boxer.scm
race = Terran
enemy_count = 1
```

For an **AIModule DLL**, name it in the `ai` key:

```ini
[ai]
ai = C:\Bots\MyBot.dll

[auto_menu]
auto_menu = SINGLE_PLAYER
map = Maps\(2)Boxer.scm
race = Terran
enemy_count = 1
```

Then let the launcher start the game:

```powershell
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
```

The game starts and goes through the menus to a match against one computer. The command does not return until the game ends, so use a second terminal for anything else.

- **With the `ai` key**, the launcher runs the bot the key names.
- **Without it**, the launcher puts the server in and the match waits for a client. In the second terminal run `bwrapi-run bot.py` (no `--inject`) or your client program; both wait for the server and connect. Start them before the match begins. If no client is connected when the match starts, the game shows `ERROR: Failed to load the AI Module` and plays on without a bot; this message is normal then, and a client can join later in the match ([Troubleshooting](../docs/TROUBLESHOOTING.md#the-game-shows-error-failed-to-load-the-ai-module-and-the-log-could-not-find-ai-under-ai)).

`map` is looked up beside `StarCraft.exe`, in the folder above it and in `Documents\StarCraft`. Every key, including `auto_restart` for match after match, is in [bwapi.ini](../docs/BWAPI-INI.md), except `ai`, `tournament` and the `console_*` keys, which are in [BWAPI compatibility](docs/BWAPI-COMPATIBILITY.md#bwapiini).

The examples use the default Battle.net install folder: use the path of your own install. The x64 game is `StarCraft\x86_64\StarCraft.exe`, the x86 game `StarCraft\x86\StarCraft.exe`, and each reads its own `bwapi-data` folder. With another StarCraft already running, `--game` refuses to start: close that game, or add `--multi-instance`.

**Bot against bot on one PC**: one game hosts a LAN game and the other joins it. Use the `bwapi.ini` above with `auto_menu = LAN` instead of `SINGLE_PLAYER`, and a two-player map such as `(2)Boxer.scm` (the host starts as soon as no player slot is open). Start the host in one terminal, and the joining game in a second one, where a `BWAPI_CONFIG_<SECTION>__<KEY>` variable sets the game to join for that game only:

```powershell
# terminal 1: the host
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe" --multi-instance

# terminal 2: the joining game
$env:BWAPI_CONFIG_AUTO_MENU__GAME = "JOIN_FIRST"
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe" --multi-instance
```

- Each launcher prints `[Starting] pid=<PID>` for its game.
- With an `ai` key, each game runs the bot of its instance from the key's comma list. Without it, run a Python bot or client program for each game, for example `bwrapi-run bot.py --process-id <PID>` in a third and fourth terminal.
- `JOIN_FIRST` joins the first game the LAN list shows. With other LAN games around, set `game` to the host's game name, which is the host's character name (`character_name`).
- Either game can be the x86 one.
- An observer game (`observer = ON`) may start before or after the players. It joins once the players have taken the player slots, and the host waits for it when `wait_for_min_players` counts it (3 for two players and one observer); the games may then be of any bit width ([`observer`](../docs/BWAPI-INI.md#bwapiini)). With the C ABI's lobby requests the program orders the joins: an observer of another bit width joins after the players.

### Run an AIModule DLL

```powershell
bwrapi-launcher run C:\Bots\MyBot.dll
```

- With more than one StarCraft running, add `--process-id <PID>`. `bwrapi-launcher doctor` lists the games with their PIDs.
- `--mode async`: the game does not wait for the bot.
- `--game <StarCraft.exe>`: the launcher starts the game itself. It may change the game's window setting, and always puts it back ([what the launcher changes on your PC](docs/LAUNCHER.md#what-the-launcher-changes-on-your-pc)).
- An x86 game loads the bot at the next match start; an x64 game runs it in the loader at once ([Where the bot runs](docs/LAUNCHER.md#where-the-bot-runs)).
- The bot's `bwapi-data\read` and `write` folders are looked up in its working folder. Keep a DLL that lives in `bwapi-data\AI` with `--directory <the folder holding bwapi-data>` ([Working folder](docs/LAUNCHER.md#working-folder)).
- A DLL the loader cannot use gets a `[Warning]` line with the reason before any game is started, and the run goes on as with BWAPI: the game shows `ERROR: Failed to load the AI Module` and plays the match without the bot ([loader codes](docs/PORTING.md#when-it-does-not-start)).

All commands and options: [launcher guide](docs/LAUNCHER.md).

### Run a BWAPI 4.4 client program

A program that connects through `BWAPIClient` (like `ExampleAIClient`) only needs the server in the game. Run the launcher without a bot, then your program:

```powershell
bwrapi-launcher run                  # with no ai key in bwapi.ini: puts the server in and ends
C:\Bots\MyClientBot.exe              # finds the server as with BWAPI
```

With several games running, a client program connects to a server that has no client yet, as `BWAPIClient` does, and any of them may be picked; to use a particular game, run one game at a time. With an `ai` key in `bwapi.ini`, use a `client` product instead ([products file](docs/LAUNCHER.md#products-file)). For async, add `--mode async` to `run`; the program gets the mode when it connects.

### Run a Python bot

The Python API has the names and rules of BWAPI 4.4 C++, so the [BWAPI documentation](https://bwapi.github.io/) applies. Every public function has a docstring, and editors show the arguments of each call.

```powershell
bwrapi-run bot.py --inject                     # put the server in, then connect
bwrapi-run bot.py --inject --mode async        # the game does not wait for the bot
bwrapi-run bot.py                              # the server is already in the game: wait for it
```

`--mode` applies only with `--inject`; without it the server keeps the mode it was injected with. Python specifics: [Python guide](docs/PYTHON.md).

## Coming from BWAPI 4.4

- The launcher replaces Chaoslauncher; the BWAPI server replaces `BWAPI.dll`. Your bot connects to the server with the official BWAPI 4.4 protocol, so it needs no rebuild.
- The official `bwapi-data\bwapi.ini` works: the server reads it for the menus, game speed and seed, replay saving and the window, and the launcher starts the bot its `ai` key names.
- Steps for an AIModule DLL, a client program, a TournamentModule, your old launcher settings and your `bwapi-data` folder: [Moving from BWAPI 4.4](docs/PORTING.md).
- Behavior a bot sees follows BWAPI 4.4. The differences are in [BWAPI compatibility](docs/BWAPI-COMPATIBILITY.md).

## When something goes wrong

- `bwrapi-launcher doctor <bot>` checks the bot's files and lists the running games with PID, bit width, server and log.
- The server log is `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.log`; `auto_menu`, the relay and code patches write to `bwrapi.log` in the same folder.
- Symptoms, causes and fixes: [Troubleshooting](../docs/TROUBLESHOOTING.md). Common questions: [FAQ](../docs/FAQ.md).

### Reporting a problem

Open an issue on the [project repository](https://github.com/moccohello/bwrapi/issues) with what [README, Issues and contributing](../README.md#issues-and-contributing) lists, and:

- Sync or async, and how the game was started (Battle.net, directly, `--game`).
- The kind of bot (AIModule DLL, client program, TournamentModule, Python) and, if you can, a bot and map that show the problem.
- The launcher output (`--json`), its run log and `.loader` file, `bwrapi.log` and `bwrapi_bwapi.log` ([where they are](docs/LAUNCHER.md#checking-a-run-and-reading-the-results)).
- If it differs from BWAPI 4.4, check [BWAPI compatibility](docs/BWAPI-COMPATIBILITY.md) first.

## Known limitations

What a bot sees differently from BWAPI 4.4 on Remastered. The limits of the game, the system, Battle.net, the relay and the LAN tunnel are in [README, Known limitations](../README.md#known-limitations).

- **A game BWRAPI attached to**: it has no code patches, so `onFrame` while the match is paused follows the in-game DLL's loop passes and `onEnd` of a match left early comes after the game has left it ([details](docs/BWAPI-COMPATIBILITY.md#frames-that-do-not-advance)). A game BWRAPI started has the patches ([What works where](#what-works-where)).
- **AIModule DLL in an x64 game**: it runs in the x86 loader, a separate process with its own working folder, and a DLL the loader cannot load gets the dummy module, as in BWAPI ([details](docs/BWAPI-COMPATIBILITY.md#aimodule-dlls-in-an-x64-game)).
- **Command results**: as in BWAPI, a BWAPI command returns only whether it was handed over ([Command check](docs/BWAPI-COMPATIBILITY.md#command-check)). The C ABI returns command results.
- **Async mode**: the game does not wait for the bot, which official BWAPI does not offer ([details](docs/BWAPI-COMPATIBILITY.md#async-mode)).
- **Drawing**: BWAPI's `draw*` calls draw as BWAPI does, pixel for pixel. Two things differ: a wide screen shows more than 640 pixels, and characters above U+00FF (Korean, for example) are drawn in the game's TrueType font ([details](docs/BWAPI-COMPATIBILITY.md#wide-screens-and-characters-above-u00ff)).

The full list of differences from BWAPI 4.4, with the reason of each, is the table in [BWAPI compatibility](docs/BWAPI-COMPATIBILITY.md#not-the-same-as-bwapi-44).

## Documentation

- [docs/PYTHON.md](docs/PYTHON.md): Python guide to the BWAPI API (`bwrapi_bwapi`) and `bwrapi-run`
- [docs/PORTING.md](docs/PORTING.md): moving a BWAPI 4.4 bot, client program or tournament setup over
- [docs/LAUNCHER.md](docs/LAUNCHER.md): launcher commands, where the bot runs, products files
- [docs/BWAPI-COMPATIBILITY.md](docs/BWAPI-COMPATIBILITY.md): what matches BWAPI 4.4 and what differs, and the `bwapi.ini` keys that only the server and the launcher read
- [bwapi.ini](../docs/BWAPI-INI.md): the other `bwapi.ini` keys, shared with BWRAPI
- [Troubleshooting](../docs/TROUBLESHOOTING.md) and [FAQ](../docs/FAQ.md), shared with BWRAPI
- [BWAPI documentation](https://bwapi.github.io/): names and meaning of the BWAPI 4.4 API
- How the server and the loaders work inside: [Architecture, BWAPI 4.4 path](../docs/ARCHITECTURE.md#6-bwapi-44-path)

## Folders

For contributors. How the parts work: [Architecture, BWAPI 4.4 path](../docs/ARCHITECTURE.md#6-bwapi-44-path).

- `server/`: the in-game BWAPI server `bwrapi_bwapi.dll` and its unit tests. `loader/`: the x86 loaders (`aimodule/`, `tournament/`) and the code they share with the server (`common/`: module hosting, module checks and exit codes, the connect loop).
- `python/`: the package `bwrapi-bwapi` (`bwrapi_bwapi/`, the launcher in `bwrapi_bwapi/launcher/`, `tests/`, and the stub and table generators in `tools/`). `examples/`: the Python examples.
- `sdk/`: the `bwapi\` folder of the BWAPI zip. `package/`: the zip's `README.txt`. `tests/`: test fixtures and the test modules the loader tests load.
- `cmake/`: the changes to the BWAPI sources (below).

## Build

`cargo xtask build bwapi`, `test bwapi` and `package bwapi` at the repository root ([CONTRIBUTING.md](../CONTRIBUTING.md#build-and-test)).

- The build fetches BWAPI 4.4 at a pinned commit (a local copy: `FETCHCONTENT_SOURCE_DIR_BWAPI`, or xtask `--bwapi-source`). The loaders and the server stage BWAPIClient and BWAPILIB from it; `BWRAPI_PATCHED_UPSTREAM_FILES` in `cmake/stage_bwapi44_client.cmake` lists every upstream file changed for the module host.
- The x86 loaders and the zip's libraries are built in the Win32 configure only, with the toolset of its Visual Studio (`-T` names another).
- `cargo xtask test bwapi` runs ctest in the x64 and x86 builds and the Python tests. The C++ tests use test copies of the loaders and object names that begin with `bwrapi_test_`, so a running game or an installed BWAPI is not touched.

## License

The code of this folder is under the [MIT](../LICENSE) license, as the rest of the repository, except the Python files marked `SPDX-License-Identifier: LGPL-3.0-only`, which follow BWAPI 4.4's own code. BWAPI 4.4 (LGPL-3.0-only) is not in the repository: the build fetches it at a pinned commit.

- `bwrapi_bwapi.dll` and the x86 loaders are built from BWAPI sources and link them, so the LGPL-3.0-only applies to those binaries.
- The `bwapi\` folder of the BWAPI zip holds BWAPI 4.4 headers, libraries, sources and examples under the LGPL-3.0-only.
- The Python package `bwrapi-bwapi` is therefore `MIT AND LGPL-3.0-only`.

Source locations, the component list and what the LGPL asks of a bot that links `BWAPILIB.lib` are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Every BWAPI package carries it with the texts of the LGPL-3.0 and the GPL-3.0; in the zip it is `THIRD_PARTY_NOTICES-BWAPI.md`. The components of `bwrapi.dll` are in the root [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).
