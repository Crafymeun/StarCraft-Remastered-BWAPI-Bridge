# Python guide for BWAPI bots (`bwrapi_bwapi`)

[한국어](PYTHON.ko.md)

How to run BWAPI 4.4 bots in Python on StarCraft: Remastered (x64 and x86 games) with the package `bwrapi-bwapi`. Reading the game through the C ABI from Python, without BWAPI, is in the [Python guide to `bwrapi.native`](../../docs/PYTHON.md).

- The BWAPI rules that decide a value live in the BWAPI server (`bwrapi_bwapi.dll`), which runs inside the game. Every frame the server fills the official BWAPI 4.4 GameData, and `bwrapi_bwapi` reads that GameData and writes commands with the same protocol as the official client. What the official client computes itself from GameData (`can*` checks, `getBuildLocation`, damage, `hasPath`, `getRegionAt`, latency compensation) is computed in Python the same way (section 3).
- Connecting to a server works on Windows only. The pure Python parts of the package (type tables, positions, command values) import on other operating systems too.

## 1. Install and run

You need 64-bit Python 3.11 or later on Windows. A 32-bit Python is refused with an error that says so; the 64-bit one works with x86 and x64 games alike. `pip install bwrapi-bwapi` installs the package `bwrapi` of the same version with it. From a source checkout, `pip install ./python` and `pip install ./bwapi/python` do not give working packages: the wheels with the native files come from `cargo xtask package` ([CONTRIBUTING.md](../../CONTRIBUTING.md#build-and-test)).

```powershell
pip install bwrapi-bwapi
# Start StarCraft: Remastered and open a custom game against the computer.
bwrapi-run mybot.py --inject
```

`bwrapi-run` is the same as `python -m bwrapi_bwapi.run`. `bwrapi-run --help` lists the options and `--version` prints the version of `bwrapi-bwapi`. The examples are not in the installed package; a first bot, from the file to what you see in the game, follows.

### A first bot, step by step

[`examples/bot.py`](../examples/bot.py) is a complete bot: its workers mine the closest minerals and its depot trains more workers. Its code is in the [README](../README.md#write-a-bot-in-python); save that file as `mybot.py`.

1. Start StarCraft: Remastered and open a custom game against the computer. Battle.net starts the game as usual; to start `StarCraft.exe` yourself, run `StarCraft.exe -launch` ([why](../../docs/TROUBLESHOOTING.md#the-game-closes-as-soon-as-it-starts)). [`auto_menu`](../README.md#open-a-match) can open the match for you.
2. In a terminal, run `bwrapi-run mybot.py --inject`. It prints that the server is in the game, that the bot connected, and when a match runs, which one:
   ```
   BWAPI server is in StarCraft pid=<PID> (x64); logs: <path of bwrapi.log>, <path of bwrapi_bwapi.log>
   connected to the BWAPI server in StarCraft process <PID>
   match on <map> in StarCraft process <PID>: the bot runs
   ```
   When no match runs yet, the connected line ends with `: the bot starts when a match does`, and the last line follows when one starts.
3. In the game you see the chat line `hello from Python`, the frame and minerals text at the top left, the workers mining, and the depot training workers one at a time.
4. Stop the bot with Ctrl+C. The game goes on.

How it works:

- `bwrapi-run` creates a `Bot` when a match starts and calls `onStart` once, then `onFrame` for every game frame until the match ends. `Broodwar` is the game; `Broodwar.self()` is your player and is `None` in a replay.
- A command reaches the game after the latency, so `onFrame` acts once per `Broodwar.getLatencyFrames()` frames and does not repeat an order in between.
- `unit.gather(mineral)` and `unit.train(type)` return `False` when the game refuses the order; `Broodwar.getLastError()` says why.

**The bot file** defines a class derived from `AIModule`: `Bot`, or the only such subclass in the file (`--class` names another). A new instance is created for each match and dropped when it ends, as the official AIModule loader does.

**Options**:

| Option | Meaning |
|---|---|
| `--inject` | Put `bwrapi.dll` and the BWAPI server into the running game first, the files of the game's bit width. A game that already has them keeps its server. |
| `--process-id <PID>` | The game to use. Without it, `--inject` uses the only running game, and the bot takes a free server. |
| `--mode sync\|async` | With `--inject` only. `sync` (default) makes the game wait for the bot every frame, as in BWAPI. With `async` the game does not wait: the bot's commands run on the first frame after it answers, and that frame is handed to it. Without `--inject` the option is ignored, with a note on stderr, because the server keeps the mode it was injected with. |
| `--wait <seconds>` | How long to look for a free server (default: forever). |
| `--class <name>` | The bot class. |
| `--asyncio` | Run the bot in an asyncio event loop (section 4). |

**Waiting for a server.** Without `--inject`, the bot waits for a server someone else put into the game, for example `bwrapi-launcher run` with a client product or without a bot.

- If no server is free, it prints one waiting line and looks again every second.
- A server takes one bot at a time. A second bot waits until the first one disconnects, or runs on another game.
- When the game closes, the command keeps running and waits for the next free server, as the official client does. With `--process-id` it waits only for that process. Stop it with Ctrl+C.
- `--inject` puts the server in once, at the start.

**The game window.** A hidden window (`ShowWindow(hwnd, SW_HIDE)`) keeps the match going at its speed, and with `setGUI(false)` and speed 0 as fast as when visible. A **minimized** window stops the game: no frame advances until it is restored, and in sync mode the bot waits with it.

**Privilege level.** Run StarCraft and Python at the same privilege level (both as administrator, or both not). Otherwise the connection fails with Windows error 5 and a message that says so.

### Logs and checking that it works

- `bwrapi-launcher doctor` checks the package's files and lists the running games: PID, bit width, whether a server is in them, and the paths of the in-game DLL's log `bwrapi.log` and the server log `bwrapi_bwapi.log`.
- The server log shows `[bwapi44] client connected` when the bot connects, and the commands the server did not run. `--inject` also writes a run log, `client.run.jsonl` in the temp folder. Both are explained in the [launcher guide](LAUNCHER.md#checking-a-run-and-reading-the-results).
- Whether the bot's commands work shows in the game.
- Error messages and their fixes: [Troubleshooting](../../docs/TROUBLESHOOTING.md).

### Errors

Every exception of the packages derives from `bwrapi.errors.BwrapiError`. `ServerConnectionError` and `LauncherConfigError` are in `bwrapi_bwapi.errors`, the others in `bwrapi.errors`:

| Exception | Raised when |
|---|---|
| `ServerConnectionError` (also a `ConnectionError`) | `connect()` finds no free server within `wait`, or cannot reach one. The message names the reason, with the Windows error when there is one. |
| `LauncherConfigError` (also a `ValueError`) | A products file, a product's files or the launcher's arguments are wrong |
| `LaunchError` | Starting the game, putting the server into it, running the loader or restoring the StarCraft settings failed |
| `NativeLibraryError`, `NativeCallError` and its subclasses | A call of `bwrapi.dll` failed ([Python guide to `bwrapi.native`, Errors](../../docs/PYTHON.md#3-errors)) |

`bwrapi-run` (`python -m bwrapi_bwapi.run`) exits with 0 when the bot ends or you press Ctrl+C, 1 when it finds no server (after `--wait`) or `--inject` fails, with the message on stderr, and 2 for a wrong command line. The exit codes of `bwrapi-launcher` are in the [launcher guide](LAUNCHER.md#exit-codes).

## 2. BWAPI client

```python
from bwrapi_bwapi import AIModule, Broodwar, BwapiModuleRunner, connect

class Bot(AIModule):
    def onFrame(self):
        Broodwar.drawTextScreen(10, 10, "frame %d", Broodwar.getFrameCount())

client = connect(wait=60)            # attaches to one server
BwapiModuleRunner(client, Bot).run()   # a new Bot for each match; waits for the next game when this one closes
```

The same order as the C++ client also works:

```python
import time
from bwrapi_bwapi import BWAPIClient, Broodwar

while not BWAPIClient.connect():
    time.sleep(1)
while BWAPIClient.isConnected():
    BWAPIClient.update()
    for event in Broodwar.getEvents():
        ...
```

- `connect(server_pid=None, *, wait=0.0, inject=False, mode="sync", transport=None, on_wait=None)` returns a connected `Client`.
  - With `inject=True` it first puts the BWAPI server into the running game (`server_pid`, else the only running StarCraft), as `bwrapi-run --inject` does. `inject_server(process_id, mode=)` does only that step and returns the game's process id ([`examples/observe.py`](../examples/observe.py) connects this way, without a bot class).
  - Like the official client, it picks from the GameTable (`Local\bwapi_shared_memory_game_list`) the server with the oldest keep-alive among rows without a client, then opens its pipe (`\\.\pipe\bwapi_pipe_<pid>`) and GameData (`Local\bwapi_shared_memory_<pid>`). With `server_pid`, it attaches to that server directly.
  - If the client version (10003) differs, it prints both versions to stderr, waits 2 seconds and gives up that server (`Client.connect()` returns `False`).
- `wait` is how many seconds `connect` keeps looking when no server answers, trying once a second; then it raises `ServerConnectionError`. The default `0.0` tries once and `math.inf` waits forever. `on_wait` is called once with a message saying what it is waiting for, before the first retry. A server takes one client at a time: a row that has a client is not picked (nor is the row of a process that has exited), and the error and the message name that process. `transport` replaces the Win32 transport (the tests use it). `Client.connect(server_pid=None)`, also on `BWAPIClient`, makes one attempt and returns `True` or `False`.
- `update()` hands this frame's commands, text and shapes to the server (code 1), waits until the next frame is ready (code 2), then updates the match state from the GameData events. If the pipe breaks, it cleans up the connection without an error: `isConnected()` turns `False`, and `connect()` attaches to the next game.
- GameData points straight at the shared memory. Values are read without copying and change to what the server writes at the next `update()`. Copy values you need in another frame into Python values.
- Right after connecting, `Game` is in the menu state. Outside a match every `update()` gets a `MenuFrame`.
- The match collections (units, players, regions, start locations) exist from the `update()` in which the server sends the `MatchStart` event. A client that connects during a match also gets `MatchStart` on its first frame, unless the match is already decided.
- A match ends for the client when its result is decided, as in BWAPI: the `update()` that brings `MatchFrame` and `MatchEnd` (with `isInGame()` still true) is followed by one that brings `MenuFrame`, and the match sends nothing more. In a replay, which has no `self()`, that is when every player has won, lost or left.
- Game commands written in the `MatchEnd` update (`restartGame()`, `setMap()` and the others) run as in BWAPI.

## 3. Values and events

- Every value comes from the GameData the server filled. As with the official client, Python does not correct or estimate values; a value that is not available is the BWAPI default the server put there.
- `Game.getAllUnits()`, `Player.getUnits()`, `getMinerals()`, `getGeysers()` and `getNeutralUnits()` are updated from events (`UnitDiscover`, `UnitEvade`, `UnitRenegade`, `UnitMorph`). `getStatic*` return the values at match start. Unit, player, bullet and force handles stay the same object for the whole connection, so compare them with `is`. `Player.getUnits()`, `Game.allies()`, `Game.enemies()` and `Game.observers()` return copies: changing one changes nothing in the client.
- `getUnitsInRectangle`, `getUnitsInRadius`, `getClosestUnit` and `getBestUnit` search the unit finder tables the server fills from the game's own unit finder, the same way as the official client.
- `can*` checks (`canIssueCommand`, `canBuildHere`, `canMake`, ...), `getBuildLocation`, `getDamageFrom/To`, `hasPath` and `getRegionAt` are computed in Python from GameData, as in the official client.
- `Player.supplyTotal()` and `supplyUsed()` are in half units, as in BWAPI: twice the supply the game shows, because a Zergling uses 0.5. `UnitType.supplyRequired()` and `supplyProvided()` are in the same units.
- `Unit.getHitPoints()`, `getShields()` and `getEnergy()` are the values the game shows; the server converts them. Only the C ABI columns of `bwrapi.native` are raw (1/256 units).
- Text is in the Windows ANSI code page (the system code page, 949 on a Korean Windows), as the official server and client write it: `getName()`, `mapName()` and event text decode from it, and `sendText`, `printf`, `drawText` and `setMap` encode into it, a character it lacks replaced as Python's `"replace"` does (`?`, or the letter Windows holds closest). A `str` in Python is the same on every system; only the bytes in the shared memory differ. `bwrapi_bwapi.gamedata.TEXT_CODEC` names the codec (`"mbcs"` on Windows), and `bwrapi_bwapi.gamedata.decode_text` decodes it. The text of the C ABI is UTF-8.
- `Game.getEvents()` returns the events of the frame in the order the server sent them.
- `BwapiModuleRunner(client, new_module, *, server_pid=None)` takes the AIModule class (or a function that returns a module). It creates a module when a match starts and drops it when the match ends. Once the game closes, `run()` waits for the next one: in the process `server_pid` names, or without it any free server. `run()` returns when the process `server_pid` names has exited.
- `dispatch(module, event)` calls the AIModule callback of the event. `MenuFrame` has no callback. Every callback does nothing unless overridden:

```python
class AIModule:
    def onStart(self): ...
    def onEnd(self, isWinner): ...             # bool
    def onFrame(self): ...
    def onSendText(self, text): ...            # str
    def onReceiveText(self, player, text): ... # Player, str
    def onPlayerLeft(self, player): ...        # Player
    def onNukeDetect(self, target): ...        # Position
    def onSaveGame(self, gameName): ...        # str
    # Each takes one Unit:
    def onUnitDiscover(self, unit): ...
    def onUnitEvade(self, unit): ...
    def onUnitShow(self, unit): ...
    def onUnitHide(self, unit): ...
    def onUnitCreate(self, unit): ...
    def onUnitDestroy(self, unit): ...
    def onUnitMorph(self, unit): ...
    def onUnitRenegade(self, unit): ...
    def onUnitComplete(self, unit): ...
```

- `getLastEventTime()` is 0, as in the official client.

## 4. Sync and async

- Sync or async is a server mode (`--mode` in section 1). The client protocol is the same; a sync server holds the game until the bot calls `update()`.
- `Client.update_async()`, `BwapiModuleRunner.step_async()` and `run_async()` do not block the asyncio event loop while waiting for the server. Only the pipe wait runs on another thread; `Game` updates and callbacks run on the loop thread. While `update_async` waits, the server rewrites GameData, so no other coroutine may touch `Game` values until it returns. Cancelling `update_async` (Ctrl+C under `--asyncio`) cancels that wait at once and disconnects the client.
- Use one `Client` from one thread at a time.

## 5. Commands and drawing

- `Unit.attack`, `move`, `train` and the others, as in the official client, write a unit command into GameData and return `True` when `canIssueCommand` passes. The reason for a failure is `Broodwar.getLastError()`. What `True` means is in [Command check](BWAPI-COMPATIBILITY.md#command-check).
- Latency compensation: for a command issued while latency frames remain, the expected result (order, resources, training queue, ...) is applied to this frame's GameData right away, as in the official client. The server overwrites it with the real values on the next frame. `setLatCom(False)` turns it off.
- `train` or `morph` on a hatchery is taken by one larva that can accept the command.
- The server groups and deduplicates commands (the command optimizer). `setCommandOptimizationLevel` sends the level to the server.
- `printf`, `sendText`, `sendTextEx`, `pauseGame`, `leaveGame`, `setLocalSpeed`, `setFrameSkip`, `setMap`, `setAlliance`, `setVision`, `enableFlag`, `setScreenPosition`, `pingMinimap`, `setRevealAll`, `setGUI` and `setLatCom` go to the server as GameData commands. Format strings use Python `%` formatting, applied as C `printf` does (`"100%%"` is `100%`).
- `setLocalSpeed(speed)` sets the time per frame in milliseconds, for every game speed: `0` runs frames with no delay and a negative value restores the game's own delays (Fastest is 42). For the highest speed, combine it with `setFrameSkip`.
- `draw*` shapes and text are written as GameData shapes while `isGUIEnabled()`, and the server draws them into the game screen with `bwr_draw`.
- Text colors: the `Text.*` values are BWAPI's control codes, and a string carries one as a character. Pass it to `%c`, as in `Broodwar.drawTextScreen(8, 8, "%chello", Text.Yellow)` or `Broodwar.printf("%cready", Text.Green)`, or build the string first with `"%c" % Text.Yellow` or `chr(Text.Yellow)`. `Broodwar << Text.Green` and `bwout << Text.Green` write the same character, and `Player.getTextColor()` returns a `Text` value. `setTextSize` takes `Text.Size.*`.

## 6. Differences from C++ BWAPI

The names and meaning of classes, functions and constants follow the official BWAPI 4.4 API, and so do the argument names (`type`, `uType`, `targetUnit`, `tileX` and the like), so a call by keyword reads as in the official documentation; that documentation at [bwapi.github.io](https://bwapi.github.io/) applies. Where Python differs:

- **Format strings** (`printf`, `sendText`, `sendTextEx`, `drawText*`) use Python `%` formatting: `Broodwar.printf("%d minerals", n)`. Extra arguments are ignored, as in C. An integer is cut to the width of its conversion and length modifier as 32-bit C prints it (`%u` of -1 is `4294967295`, `%hd` of 65537 is `1`), and `%p` prints 8 uppercase hex digits (`printf("%p", 0x1234)` prints `00001234`). A string Python cannot fill (a missing argument) is sent as written, where C `printf` would read garbage.
- **`TournamentModule`** has the default `onAction` (returns `True`) and `onFirstAdvertisement` of BWAPI, but nothing calls it: the tournament callbacks run inside the game, and the server has no Python tournament entry point.
- **Sets**: `Unitset`, `Playerset`, `Forceset`, `Regionset` and `Bulletset` are Python `set` subclasses with the BWAPI methods (`size`, `contains`, `getUnitsInRadius`, ...).
- **Filters**: unit filters are in `Filter` (`Filter.IsWorker`, `Filter.HP`, ...). Combine them with `&`, `|` and `~`; compare value filters with `<`, `==` and the other comparison operators (`Filter.HP < 20`). Python's `and`, `or` and `not` raise `TypeError` on a filter. Wherever a predicate is accepted, a plain function or lambda that takes a unit also works. `Lowest(...)` and `Highest(...)` build `getBestUnit` filters.
- **"None" values** are named `None_`, because `None` is reserved in Python: `UnitTypes.None_`, `Positions.None_`, `TilePositions.None_`, and so on for every type namespace.
- **`Broodwar`** forwards to the `Game` of the connected client. Calling a game method while no client is connected raises `RuntimeError` (`dir()` and `help()` still work), and the match collections exist only from the `MatchStart` frame (section 2). `bwrapi_bwapi.BroodwarPtr` is the connected `Game`, or `None`, read anew each time it is accessed on the module; `from bwrapi_bwapi import BroodwarPtr` keeps the value of that moment, so use `Broodwar` for the game of now.
- **Type checking and help**: the package ships type information. `Broodwar` is typed as a `Game`, iterating a `Unitset` gives `Unit` values (and so on for the other sets), and `UnitTypes`, `Races`, `Orders`, `Colors`, `Text`, `Filter` and the other namespaces declare each constant. `Position`, `TilePosition` and `WalkPosition` are separate types, so a type checker reports a tile position passed where a pixel position belongs. Every public function has a docstring (`help(Unit.gather)`), and editors show the arguments of the drawing and position calls.
- **Commands** return `True` when `canIssueCommand` passes and the command is handed to the server (section 5).

## 7. Package and tests

Building the wheel, regenerating the type stubs and running the tests are in [CONTRIBUTING.md](../../CONTRIBUTING.md).
