# BWRAPI

[한국어](README.ko.md)

BWRAPI lets your own program work with StarCraft: Remastered. It reads the game state as tables every frame, sends commands and returns their results, starts the game and drives its menus and lobby, reads replays, and draws on the game screen. It is one C ABI, `bwrapi.dll`, for C and C++, with bindings for Python (`bwrapi.native`) and .NET (`BwrApi.Client`). Launchers, ladders, overlays, stats and replay tools, and training environments build on it.

- **Game**: StarCraft: Remastered **1.23.10.13515**, the x64 and the x86 game. Other builds are refused.
- **System**: Windows 10 or 11, 64-bit.
- **Reading needs nothing injected**: your program reads the game's memory from its own process.
- **Commands, drawing and input need the in-game DLL**: `bwrapi.dll` loaded into the game, which BWRAPI does for you (`bwr_start`, `Session.attach`, `bwrapi-inject`).
- **BWAPI 4.4 bots** run on BWRAPI too: [Built with BWRAPI](#built-with-bwrapi).

## Notice

- BWRAPI is an independent, unofficial project. It is not made, endorsed or supported by Blizzard Entertainment. StarCraft is a trademark of Blizzard Entertainment.
- The tables come from the game's memory and also hold units the local player cannot see.
- The DLL and the injector are not code-signed, and antivirus software may block them ([Troubleshooting](docs/TROUBLESHOOTING.md#antivirus-software-removes-or-blocks-the-dll-or-the-injector)).

## Terms

- **game**: one running StarCraft process. **match**: one map played from its start to its end in a game (a replay too). A game plays many matches.
- **frame**: one step of the game's simulation. The game's `game_frame` counts them in a match.
- **source**, **table**, **column**: a source is one kind of game data (`BWR_SOURCE_UNITS`, `BWR_SOURCE_PLAYERS`, ...). Each frame carries a table per subscribed source, and a table is a set of columns (`id`, `owner`, `x`, ...), one value per row.
- **session**: what `bwr_open` returns, through which a program reads one game and sends it commands.
- **step**: `bwr_step` (Python `session.step`) waits until the game has a frame newer than the last one acquired.
- **lease**: a frame you acquired with `bwr_acquire`. Its tables stay valid until you release it.
- **in-game DLL**: `bwrapi.dll` once it is loaded into the game. The same file is the C ABI library your own program links.
- **in-game module**: your own DLL that runs inside the game and uses the C ABI there (`bwr_open_self`).
- **started** and **attached** (early and late injection): a game BWRAPI started has the in-game DLL before the game's own code runs. A game you started yourself gets it while it runs. A few features need a started game ([What works where](#what-works-where)).
- **relay**: a TCP server you write that carries the turns of a network match between games ([Playing through your own server](docs/BUILDING-TOOLS.md#playing-through-your-own-server)).
- **LAN tunnel**: games on different networks see and join one another's LAN games through your relay ([Joining LAN games across networks](docs/BUILDING-TOOLS.md#joining-lan-games-across-networks)).
- **C/C++ zip**: `bwrapi-windows.zip`.

## Start here

| I want to | Go to |
|---|---|
| Read the game from my program in five minutes | [Quick start](#quick-start) |
| Send commands, start games, drive the menus and lobby, run matches and collect their results | [Building tools](docs/BUILDING-TOOLS.md) |
| Draw on the game screen, hide or tint its interface, take the player's mouse and keyboard, capture chat | [Drawing and input](docs/BUILDING-TOOLS.md#drawing-and-input) and the [examples](#examples) |
| Find which call does a task, and in which language | [Building tools, Choose an interface](docs/BUILDING-TOOLS.md#choose-an-interface) and [What the C ABI covers](docs/BUILDING-TOOLS.md#what-the-c-abi-covers) |
| Run a BWAPI 4.4 bot, or write one in Python or C++ | [bwapi/README.md](bwapi/README.md) |
| Change BWRAPI | [Build from source](#build-from-source) and [CONTRIBUTING.md](CONTRIBUTING.md) |

## Quick start

You read the local player's units, in one of three languages. Nothing is injected into the game.

1. Run StarCraft: Remastered and your program at the same privilege level (usually neither as administrator).
2. Start the game from Battle.net as usual. To run `StarCraft.exe` yourself, run `StarCraft.exe -launch` ([why](docs/TROUBLESHOOTING.md#the-game-closes-as-soon-as-it-starts)).
3. Start a match: a custom game against the computer. Wait until your units are on the screen.

Folder paths in these documents (`C:\Bots\...`, game folders) are examples: use your own.

### Python

1. Install 64-bit Python 3.11 or later, then BWRAPI:
   ```powershell
   pip install bwrapi
   ```
2. Find the game's process ID (PID): `python -c "from bwrapi import native; print(native.games())"` lists the running games, each with its `pid` and bit width.
3. Save [examples/python/abi_read_units.py](examples/python/abi_read_units.py) and run `python abi_read_units.py <PID>`:
   ```python
   import sys

   from bwrapi import native

   abi = native.abi

   if len(sys.argv) != 2:
       sys.exit("usage: python abi_read_units.py <PID>")
   with native.Session.open(int(sys.argv[1])) as session:
       session.subscribe(abi.SOURCE_UNITS)
       session.step(1000)  # waits for the frame that carries the subscribed table
       lease = session.acquire()
       if lease is None:
           sys.exit("no match is running")
       with lease as frame:
           units = frame.units
           if units is None:
               sys.exit(f"frame {frame.game_frame} carries no units")
           print(f"frame {frame.game_frame}: {units.rows} units")
           ids, types, owners, xs, ys = (native.column(units, name) for name in ("id", "unit_type", "owner", "x", "y"))
           for row in range(units.rows):
               if owners[row] == frame.local_player:
                   print(f"  {ids[row]} type {types[row]} at {xs[row]},{ys[row]}")
   ```

To send a command, the in-game DLL must be in the game. `Session.attach` puts it in and waits until it takes commands. This moves the units the player has selected and reads the command's result:

```python
with native.Session.attach(pid) as session:
    (command_id,) = session.submit(abi.command_move([], 1024, 768))   # no unit ids: the selected units
    outcome = session.result_wait(command_id, 1000)
    print(outcome.state == abi.RESULT_OK, outcome.message)
```

Next: the [Python guide](docs/PYTHON.md).

### C and C++

1. Download `bwrapi-windows.zip` from [GitHub Releases](https://github.com/moccohello/bwrapi/releases) and unzip it, or from PowerShell:
   ```powershell
   curl.exe -L -O https://github.com/moccohello/bwrapi/releases/latest/download/bwrapi-windows.zip
   Expand-Archive bwrapi-windows.zip
   ```
2. Open *x64 Native Tools Command Prompt for VS* in the unzipped folder and build the example:
   ```bat
   cl /I include examples\read_units.c x64\bwrapi.lib
   copy x64\bwrapi.dll .
   ```
3. Run `read_units <PID>`, with the game's PID from the Details tab of Task Manager. It prints the local player's units.

The zip's `README.txt` goes on to commands and in-game modules; [examples/c/submit_move.c](examples/c/submit_move.c) sends a command.

### .NET

With the .NET 10 SDK:

```powershell
dotnet new console -n ReadUnits
cd ReadUnits
dotnet add package BwrApi.Client
```

Replace `Program.cs` with [examples/dotnet/ObserverQuickstart/Program.cs](examples/dotnet/ObserverQuickstart/Program.cs), then run `dotnet run -- <PID>`. It prints the local player's units on every new frame until the game exits or you press Ctrl+C.

Next: the package's [README](dotnet/BwrApi.Client/README.md), which also starts a game and reads it in one program.

For every language, go on with [Building tools](docs/BUILDING-TOOLS.md). Every function, status code and column is in the [C ABI reference](docs/C-ABI.md).

## What works where

- **Matches**: single player against computers, LAN, and Battle.net (hosting and joining a game through the lobby calls or `auto_menu`). Replays and observer slots work too.
- **Without the lobby**: a matchmaking program can start a match from one description sent to every game (`bwr_match_start`, [details](docs/BUILDING-TOOLS.md#starting-a-match-without-the-lobby)).
- **Across networks**: with your own relay, players on different networks join each other's LAN games ([LAN tunnel](docs/BUILDING-TOOLS.md#joining-lan-games-across-networks)).

| | x64 game | x86 game |
|---|---|---|
| A program that reads the game or starts it (`bwr_open`, `bwr_start`) | An x64 program | An x64 or an x86 program |
| An in-game module | An x64 DLL, from C, C++ or .NET NativeAOT | An x86 DLL, from C or C++ (.NET NativeAOT does not support x86 Windows) |

`bwrapi.native` needs 64-bit Python, which reads and starts x86 and x64 games alike. `BwrApi.Client` runs in an x64 or an x86 process.

**Started or attached.** A game BWRAPI started (`bwr_start`, Python `Session.start_game`, .NET `BwrSession.StartGame`) has the in-game DLL before its own code runs. That lets BWRAPI place *code patches*: small changes to a few of the game's instructions, so the DLL is called on every step of the match loop. A game you started yourself and attached to (`bwr_inject`, `Session.attach`, `bwrapi-inject`) has none. Without code patches, an in-game module's loop callback while a match is paused comes from a watch thread once per frame time, and the relay's turns, `bwr_match_start` with more than one person and rules on the game's own sounds do not work. Everything else works the same. The full table: [Building tools, Started or attached](docs/BUILDING-TOOLS.md#started-or-attached).

## Requirements

- Windows 10 or 11, 64-bit.
- StarCraft: Remastered **1.23.10.13515**, the x64 or the x86 game.
  - Any other build is refused with `BWR_UNSUPPORTED_BUILD`. The message names the build it found and the builds it supports.
  - When Blizzard patches the game, BWRAPI refuses it until a BWRAPI release adds the new build ([FAQ](docs/FAQ.md#what-happens-when-the-game-is-patched)).
- Python: 64-bit Python 3.11 or later. A 32-bit Python is refused with an error that says so.
- .NET: .NET 10 or later.
- Run StarCraft and your program at the same privilege level: both as administrator, or both not. Otherwise Windows refuses the connection ([Troubleshooting](docs/TROUBLESHOOTING.md#access-is-denied)).

`bwrapi.dll` and `bwrapi-inject.exe` link the C runtime statically and need no Visual C++ Redistributable.

## Install

| Package | For | How | Start with |
|---|---|---|---|
| Python `bwrapi` | Python programs | `pip install bwrapi` | [Quick start, Python](#python) |
| `bwrapi-windows.zip` | C and C++ programs, in-game modules | [GitHub Releases](https://github.com/moccohello/bwrapi/releases) | [Quick start, C and C++](#c-and-c); `README.txt` in the zip |
| NuGet `BwrApi.Client` | .NET programs | `dotnet add package BwrApi.Client` | [`BwrApi.Client`](dotnet/BwrApi.Client/README.md) |

What each package holds:

- **Python package `bwrapi`**: the binding `bwrapi.native`, and `bwrapi.dll` and `bwrapi-inject.exe` for each game bit width, in `bwrapi\bin\x64` and `bwrapi\bin\x86` of the installed package (`native.dll_path("x64")`, `native.injector_path("x64")`). The injector is not on `PATH`: run it by its path, or call `native.inject(pid)` or `Session.attach(pid)`. The examples are in [examples/python](examples/python), not in the package.
- **`bwrapi-windows.zip`**: `x64\` and `x86\` (`bwrapi.dll`, `bwrapi.lib`, `bwrapi-inject.exe`), `include\bwrapi.h`, `examples\` (the C examples), `README.txt`, `C-ABI.md`, `LICENSE` and `THIRD_PARTY_NOTICES.md`.
- **NuGet package `BwrApi.Client`**: the .NET binding with `bwrapi.dll` and `bwrapi-inject.exe` for x64 and x86 processes.

The packages for BWAPI 4.4 bots, `bwrapi-bwapi` and `bwrapi-bwapi-windows.zip`, are in [bwapi/README.md](bwapi/README.md#install).

## Examples

| Example | Language | Shows |
|---|---|---|
| [examples/python/abi_read_units.py](examples/python/abi_read_units.py) | Python | Read the local player's units (no injection) |
| [examples/python/abi_direct_match.py](examples/python/abi_direct_match.py) | Python | Start one match in two games through a relay without the lobby screens (`bwr_match_start`) |
| [examples/python/abi_lobby.py](examples/python/abi_lobby.py) | Python | Start a game and a single player match against a computer through the lobby calls, read frames, leave the match |
| [examples/python/abi_groups.py](examples/python/abi_groups.py) | Python | Select units, put them in a group, recall it and order the selection |
| [examples/python/abi_input.py](examples/python/abi_input.py) | Python | Drag a selection box, set a control group and give an order with keys and the mouse; save the game and copy a file out of it |
| [examples/python/abi_menu.py](examples/python/abi_menu.py) | Python | List the game's open menu screens and controls, or press one |
| [examples/python/abi_replay_commands.py](examples/python/abi_replay_commands.py) | Python | Print the commands of a running match or replay as the game records them |
| [examples/python/abi_match_result.py](examples/python/abi_match_result.py) | Python | Wait for the running match to end and print its result (`acquire_last`) |
| [examples/python/abi_net_depth.py](examples/python/abi_net_depth.py) | Python | Print the relay measurements of a running match (`BWR_SOURCE_NET`) and set the game's depth |
| [examples/python/relay_server.py](examples/python/relay_server.py) | Python | A relay server for `[relay] server`: the turns of a network match and the rooms of the LAN tunnel, with the standard library alone |
| [examples/python/abi_start_instances.py](examples/python/abi_start_instances.py) | Python | Start several games from one executable, each with its own `bwapi.ini` settings, and wait until each takes commands |
| [examples/c/read_units.c](examples/c/read_units.c) | C | Read the local player's units (no injection) |
| [examples/c/submit_move.c](examples/c/submit_move.c) | C | Send a move command and read its result |
| [examples/c/in_game_module.c](examples/c/in_game_module.c) | C | An in-game module: draw text, a box and an image, send a chat line, and take a click |
| [examples/c/overlay_pan.c](examples/c/overlay_pan.c) | C | An in-game module: drag the screen with the middle button and keep a key from the game (input callback) |
| [examples/c/hide_interface.c](examples/c/hide_interface.c) | C | An in-game module: hide the game's own world or interface with `bwr_ui_hide`, toggled by a key |
| [examples/c/screen_filter.c](examples/c/screen_filter.c) | C | An in-game module: chat lines such as `/tint` put a filter over the screen (`bwr_filter_set`, chat capture) |
| [examples/c/outside_panel.c](examples/c/outside_panel.c) | C | A program outside the game: a translucent rounded panel with text in an installed font, and a count of the clicks inside it, which the game does not see |
| [examples/python/abi_panel.py](examples/python/abi_panel.py) | Python | The same from Python |
| [examples/c/unit_alerts.c](examples/c/unit_alerts.c) | C | A program outside the game: health bars on damaged units, the minimap's dots drawn by the program, and a glass alert panel with a beep for each unit lost and attack |
| [examples/python/abi_events.py](examples/python/abi_events.py) | Python | The event queue from Python: a ring that follows each attacked unit for a second |
| [examples/python/abi_settings_tab.py](examples/python/abi_settings_tab.py) | Python | A tab of the program's own on the game's settings screen (`bwr_panel_html_set`) |
| [examples/python/abi_game_pictures.py](examples/python/abi_game_pictures.py) | Python | The game's own command icons written to TGA files, read from the game's data without the in-game DLL (`bwr_picture_read`) |
| [examples/c/sharp_overlay.c](examples/c/sharp_overlay.c) | C | An in-game module: a rounded panel with a shadow at the game's render resolution, an image sprite, a badge on a map point and a box that fits its text |
| [examples/dotnet/ObserverQuickstart](examples/dotnet/ObserverQuickstart/Program.cs) | C# | Read units on every new frame |
| [examples/dotnet/StartAndRead](examples/dotnet/StartAndRead/Program.cs) | C# | Start a game with the in-game DLL, wait for a match and print the local player's units |
| [examples/dotnet/CommandQuickstart](examples/dotnet/CommandQuickstart/Program.cs) | C# | Attach to a running game, send the local player's units a Move and read the command's result |
| [examples/dotnet/LobbyAutomation](examples/dotnet/LobbyAutomation/Program.cs) | C# | Start one or more games, list the menu screens and drive a single player lobby to its start |
| [examples/dotnet/MatchResult](examples/dotnet/MatchResult/Program.cs) | C# | Attach to a running game, follow a match and read who won from its last frame |
| [examples/dotnet/InGameOverlay](examples/dotnet/InGameOverlay/Module.cs) | C# | An in-game module as a NativeAOT library: a frame callback that draws text and tints the screen |

The C examples are also in the zip's `examples\`; the header of each file says how to build and run it. Which example fits which step of a tool: [Building tools](docs/BUILDING-TOOLS.md#examples-by-step). The examples for BWAPI 4.4 bots are in [bwapi/README.md](bwapi/README.md#examples).

## Built with BWRAPI

### BWAPI 4.4 bots

`bwrapi-bwapi` runs BWAPI 4.4 bots on StarCraft: Remastered: AIModule DLLs, client programs and TournamentModules built with the BWAPI 4.4 headers, with no rebuild, and bots written in Python with the BWAPI 4.4 API. Its in-game BWAPI server, `bwrapi_bwapi.dll`, reads the game only through the public C ABI and fills BWAPI's `GameData`, so bots connect to it with the official protocol. Its launcher, `bwrapi-launcher`, takes the place of Chaoslauncher.

```powershell
pip install bwrapi-bwapi                 # installs bwrapi of the same version with it
bwrapi-run bot.py --inject               # a Python bot, in the running game
bwrapi-launcher run C:\Bots\MyBot.dll    # an AIModule DLL
```

Installing it, a first bot, the launcher, moving from BWAPI 4.4 and what differs from BWAPI 4.4: [bwapi/README.md](bwapi/README.md). Its packages also carry binaries built from BWAPI 4.4, under the LGPL-3.0 ([License](bwapi/README.md#license)).

## When something goes wrong

- `bwr_games` (Python `native.games()`, .NET `BwrSession.Games()`) lists the running games with their PID, bit width and whether the in-game DLL runs in them.
- Every failed call says why: `bwr_last_error` in C, the message of the exception in Python and .NET.
- The in-game DLL writes its log to `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log`: code patches it could not place, `auto_menu`, the relay and the LAN tunnel. The file starts with each game: what a game of the same PID wrote before is gone.
- Symptoms, causes and fixes: [Troubleshooting](docs/TROUBLESHOOTING.md). Common questions: [FAQ](docs/FAQ.md).

## Known limitations

What BWRAPI does not do or does differently. What a BWAPI 4.4 bot sees differently is in [bwapi/README.md, Known limitations](bwapi/README.md#known-limitations).

- **Game and system**: only the build and systems in [Requirements](#requirements). BWRAPI reads a game only through the `Layout` of a build it knows, so a new build stays refused until a BWRAPI release adds it ([FAQ](docs/FAQ.md#what-happens-when-the-game-is-patched)).
- **Battle.net**: BWRAPI hosts a game (a map of the Maps folder, a game type, computer slots) and joins a listed public game by name, or a private one with its password. No other Battle.net screen is driven ([details](bwapi/docs/BWAPI-COMPATIBILITY.md#battlenet)).
- **A game BWRAPI attached to**: it has remapped its image before `bwrapi.dll` entered it, so BWRAPI cannot place code patches in it ([Started or attached](docs/BUILDING-TOOLS.md#started-or-attached), [Architecture, Code patches](docs/ARCHITECTURE.md#code-patches)).
- **Match without the lobby**: `bwr_match_start` seats the players, computers and observers of every game type, the team types included. More than one person needs a `[relay]` ([details](docs/BUILDING-TOOLS.md#starting-a-match-without-the-lobby)).
- **LAN tunnel**: IPv4 only; it needs the Bonjour service that comes with the game; at most two games of one PC can be in one room ([details](docs/BWAPI-INI.md#lan-tunnel)).
- **Relay**: BWRAPI runs no relay server. You run one that follows [the relay protocol](docs/BWAPI-INI.md#frames); [relay_server.py](examples/python/relay_server.py) is one to start from, for one match at a time and with no check of who connects. A relay that goes silent stops the match until it comes back or the match is left ([details](docs/BWAPI-INI.md#leaves-and-reconnection)).
- **Long matches in the x86 game**: the x86 game ends when one match passes about 11 million frames ([Troubleshooting](docs/TROUBLESHOOTING.md#the-x86-game-ends-in-a-very-long-fast-match)).
- **`auto_menu`**: `game_type` takes only the types the game's create dialog offers, and the menu stops driving after more than 50 refused maps ([`auto_menu` keys](docs/BWAPI-INI.md#auto_menu), [Troubleshooting](docs/TROUBLESHOOTING.md#the-auto_menu-stops-before-the-match)).
- **Writing the game**: commands go through the game's own command path and functions. A few write the game's memory directly (a DAT rule table cell, a tile's explored flag, a player's color, the vision of a replay or an observer slot). See [Architecture, What a command writes](docs/ARCHITECTURE.md#what-a-command-writes).

## Versions

The package version and the C ABI version are separate. The C ABI has a `major.minor` number (`bwr_abi_version`, `BWR_ABI_MAJOR`):

- A program works with any `bwrapi.dll` of the same ABI major number.
- A minor version only adds: new functions, sources and constants, columns at the end of a table, and fields at the end of a struct that has `size`.
- `bwrapi.native` refuses a `bwrapi.dll` of another major number when it loads it.

Packages 1.0.x carry C ABI 1.0. The Python packages `bwrapi` and `bwrapi-bwapi` share one version, and `bwrapi-bwapi` requires `bwrapi` of its own version. Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## Build from source

Clone the repository and run `cargo xtask build`, `test` or `package`. Without a scope the commands build both products; `cargo xtask build core` (and `test core`, `package core`) builds only the C ABI, its bindings and the core packages, without the BWAPI sources.

Windows needs Rust, Visual Studio with the C++ desktop workload, the .NET 10 SDK and Python 3.11 or later, and git for the BWAPI part. The build uses the installed Visual Studio and pins no toolset. Requirements, options and what each command makes: [CONTRIBUTING.md](CONTRIBUTING.md#build-and-test).

## Documentation

- [docs/BUILDING-TOOLS.md](docs/BUILDING-TOOLS.md): choosing the interface, what the C ABI covers, one program from starting the game to the result of the match, drawing, the relay and matches without the lobby
- [docs/C-ABI.md](docs/C-ABI.md): C ABI reference (a task-to-call table, functions, status codes, sources and columns, commands)
- [docs/PYTHON.md](docs/PYTHON.md): Python guide to `bwrapi.native`
- [dotnet/BwrApi.Client/README.md](dotnet/BwrApi.Client/README.md): .NET binding
- [docs/BWAPI-INI.md](docs/BWAPI-INI.md): the `bwapi.ini` keys the core reads, the relay protocol, the LAN tunnel and several games
- [docs/FAQ.md](docs/FAQ.md): common questions
- [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md): symptoms, causes and fixes
- [bwapi/README.md](bwapi/README.md): BWAPI 4.4 bots on BWRAPI, with their own guides in [bwapi/docs](bwapi/docs)
- [CHANGELOG.md](CHANGELOG.md): changes by version
- [CONTRIBUTING.md](CONTRIBUTING.md): building, testing, changing and releasing BWRAPI
- [llms.txt](llms.txt): a short guide for AI coding agents
- [skills/bwrapi](skills/bwrapi/SKILL.md): the same as a skill for AI coding agents. Copy the `skills/bwrapi` folder into your agent's skills folder (Claude Code: `.claude/skills/` of your project or of your home folder)
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): internal structure and how to add a game build, for contributors

## Issues and contributing

Open an issue on the [project repository](https://github.com/moccohello/bwrapi/issues). Please include:

- The game version (1.23.10), x64 or x86, and how the game was started (Battle.net, directly, `bwr_start`). For an unsupported build, the full `BWR_UNSUPPORTED_BUILD` message.
- The kind of program (C or C++, an in-game module, Python `bwrapi.native`, .NET), the call that failed with its status and message, and, if you can, a short program that shows the problem.
- The in-game DLL's log, `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log`, and with a bot the BWAPI server's `bwrapi_bwapi.log` in the same folder.
- What you expected and what happened.

For a BWAPI 4.4 bot, include what [bwapi/README.md](bwapi/README.md#reporting-a-problem) lists. See [CONTRIBUTING.md](CONTRIBUTING.md) for building and changing BWRAPI.

## License

[MIT](LICENSE). The core packages, the Python package `bwrapi`, `bwrapi-windows.zip` and the NuGet package `BwrApi.Client`, hold no BWAPI code. The components built into `bwrapi.dll` and `bwrapi-inject.exe` are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), which every package that carries them holds. The BWAPI packages also carry binaries built from BWAPI 4.4 and Python files that follow its code (LGPL-3.0-only): [bwapi/README.md, License](bwapi/README.md#license).
