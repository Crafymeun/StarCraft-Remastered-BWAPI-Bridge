# BWRAPI BWAPI

[한국어](README.ko.md)

Runs BWAPI 4.4 bots, written in Python or C++, on the x64 and x86 builds of StarCraft: Remastered 1.23.10; existing C++ bots need no rebuild. It builds on the package `bwrapi` of the same version, which it installs.

Documentation: [bwapi/README.md](https://github.com/moccohello/bwrapi/blob/main/bwapi/README.md). Project home: [github.com/moccohello/bwrapi](https://github.com/moccohello/bwrapi).

BWRAPI is an unofficial project, not made or endorsed by Blizzard Entertainment.

## What is in the package

- `bwrapi_bwapi`: the BWAPI 4.4 API in Python, with the names and rules of BWAPI 4.4 C++. Run a bot with `bwrapi-run`.
- `bwrapi_bwapi.launcher`: puts the BWAPI server into StarCraft (a running game, or one it starts) and starts BWAPI 4.4 bots: AIModule DLLs and client programs. Run it with `bwrapi-launcher`.
- Native files: the BWAPI server `bwrapi_bwapi.dll` for x64 and x86 games and the x86 loaders. `bwrapi.dll` and the injector come from the package `bwrapi`.

Requirements: Windows 10/11 64-bit, StarCraft: Remastered 1.23.10.13515 (other builds are refused), 64-bit Python 3.11 or later. What a bot sees differently from BWAPI 4.4: [Known limitations](https://github.com/moccohello/bwrapi/blob/main/bwapi/README.md#known-limitations).

## A first bot

Save [bwapi/examples/bot.py](https://github.com/moccohello/bwrapi/blob/main/bwapi/examples/bot.py) as `bot.py`. It sends its workers to mine and trains more of them.

Start StarCraft: Remastered, open a custom game against the computer, and run:

```powershell
bwrapi-run bot.py --inject        # puts the server into the running game, then connects
```

The frame counter shows on the game screen and the workers mine. Stop the bot with Ctrl+C.

## An existing C++ bot

```powershell
bwrapi-launcher doctor C:\Bots\MyBot.dll    # checks the DLL and lists the running games
bwrapi-launcher run C:\Bots\MyBot.dll       # puts the server in and starts the bot
```

An x86 game loads the bot at the start of the next match; an x64 game runs it at once in a separate x86 process, with the DLL's folder as its working folder (`--directory <folder that holds bwapi-data>` changes it, [Working folder](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md#working-folder)). See [Where the bot runs](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md#where-the-bot-runs) and [Moving from BWAPI 4.4](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/PORTING.md).

`bwrapi-run` and `bwrapi-launcher` are the same as `python -m bwrapi_bwapi.run` and `python -m bwrapi_bwapi.launcher`.

## Watching a match without a bot

`connect(inject=True)` puts the BWAPI server into the running game and returns the connected client. [bwapi/examples/observe.py](https://github.com/moccohello/bwrapi/blob/main/bwapi/examples/observe.py) prints each player's unit count while you play.

## Documentation

- [BWAPI README](https://github.com/moccohello/bwrapi/blob/main/bwapi/README.md): install, a first bot, running a bot, license
- [Python guide](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/PYTHON.md): the Python BWAPI API and how it differs from C++
- [Launcher guide](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md): commands, where the bot runs, what the launcher changes on your PC
- [Moving from BWAPI 4.4](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/PORTING.md)
- [Compatibility with BWAPI 4.4](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.md)
- [BWAPI documentation](https://bwapi.github.io/): names and meaning of the BWAPI 4.4 API
