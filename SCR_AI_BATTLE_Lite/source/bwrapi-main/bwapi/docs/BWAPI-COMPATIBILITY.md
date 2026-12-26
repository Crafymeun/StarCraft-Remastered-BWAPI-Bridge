# BWAPI 4.4 compatibility

[한국어](BWAPI-COMPATIBILITY.ko.md)

In BWRAPI the in-game BWAPI server (`bwrapi_bwapi.dll`) fills the official BWAPI 4.4 `GameData` every frame, and bots attach with the official shared memory and pipe protocol (`Local\bwapi_shared_memory_*`, `\\.\pipe\bwapi_pipe_<pid>`, client version 10003). AIModule DLLs and client programs built with BWAPI 4.4 therefore need no rebuild; they are started by the launcher instead of Chaoslauncher ([moving over](PORTING.md)). This document lists what is the same as BWAPI 4.4 and what differs.

Target: StarCraft: Remastered 1.23.10, x64 and x86 games. Everything below is the same for both bit widths, with two exceptions:

- Where an AIModule DLL runs: an x86 game loads it itself, an x64 game runs it in the x86 loader ([Where the bot runs](LAUNCHER.md#where-the-bot-runs)).
- Whether the game has [code patches](../../docs/ARCHITECTURE.md#code-patches): a game of either width takes them only when BWRAPI started it. The [`[relay]`](../../docs/BWAPI-INI.md#relay) keys that carry a match's turns need them.

Contents: [Not the same as BWAPI 4.4](#not-the-same-as-bwapi-44) · [Works as in BWAPI 4.4](#works-as-in-bwapi-44) · [Details of the differences](#details-of-the-differences) · [bwapi.ini](#bwapiini) · [Several games](../../docs/BWAPI-INI.md#several-games)

## Not the same as BWAPI 4.4

Every difference there is, with a link to its details. The **Why** column says where it comes from; the limits a user should know before relying on BWRAPI are also collected in [Known limitations](../README.md#known-limitations):

- **Game**: the game or Windows does not allow the official behavior.
- **No patches**: the game has no code patches, because it was already running when `bwrapi.dll` entered it (it had remapped its image, so there is no place for them), or because a patch site could not be placed ([Architecture, Code patches](../../docs/ARCHITECTURE.md#code-patches)).
- **Design**: BWRAPI differs on purpose.
- **Undefined**: the official behavior is not fixed (it follows memory addresses, or writes outside an array), so there is no one behavior to copy.
- **Extension**: BWRAPI adds something BWAPI does not have.

| Area | BWRAPI | BWAPI 4.4 | Why | Details |
|---|---|---|---|---|
| AIModule DLL in an x64 game | Runs in the x86 loader, a separate process, with the loader's working folder. A DLL that fails gets the dummy module, as in BWAPI. | Loaded into the game process. A DLL that fails gets a dummy module. | Game: a 64-bit process cannot load a 32-bit DLL | [x64 game](#aimodule-dlls-in-an-x64-game) |
| `onFrame` while the frame stands still | In the menus, and in a match that waits 250 ms or more for a player's turn, every 10 ms; in a paused match, a paused replay and an ended replay of a game without code patches once per frame time of the game's speed | On every pass of the game loop | No patches: only a game with code patches passes on every step of its match loop | [Frames that do not advance](#frames-that-do-not-advance) |
| `onEnd` after leaving early (a game without code patches) | Once the game has left the match, which can be before its menu shows | Inside the leave call | No patches: only a game with code patches passes before the leave call | [Leaving a match early](#leaving-a-match-early) |
| `setScreenPosition` toward the bottom of the map | Goes as far as the game scrolls: the map height less the part of the game screen above the console | The map height less the screen height less 108 | Game: the game moves the screen only within its own limits | [Game commands](#game-commands) |
| Nuke target | The `CastNuclearStrike` target counts too | The `NukePaint` target | Game: it skips `NukePaint` | [Nuke target](#nuke-target) |
| A unit never seen that a relation names | Its `UnitData` entry has the inaccessible defaults (`exists=false`, type `Unknown`, position `Positions::Unknown`, the neutral player) | Its entry is never written: 0, or what a unit of an earlier match left there | Design: the official value is whatever the memory held | [Units](#units-unitupdatecpp) |
| Drawing on a wide screen | The buffer is as wide as the game screen | 640×480 | Game: the screen is wider | [Drawing](#wide-screens-and-characters-above-u00ff) |
| Text above U+00FF | Drawn in the game's TrueType font | Drawn byte by byte in the bitmap font | Design | [Drawing](#wide-screens-and-characters-above-u00ff) |
| `getStaticNeutralUnits()`, `getStaticMinerals()`, `getStaticGeysers()`, the `getInitial*` of their units and the unit IDs of a module, when `bwrapi.dll` was loaded into a running match | The neutral units of the first frame the DLL ran in, with their values then; the units of that frame are numbered first | Those of frame 0 | Game: frame 0 is gone when the DLL loads (a DLL that runs from frame 0 keeps it for a module that attaches later) | [First frame](#visibility-and-bullets) |
| Joining a match under way | The server can be put into a running match. When no module has the match (no AI module, no TournamentModule), a client can connect during it | `BWAPI.dll` is in the game from its start; the dummy module has such a match and a client waits for its end | Extension | [Modules inside an x86 game](#modules-inside-an-x86-game), [First frame](#visibility-and-bullets) |
| Order of unit events within a stage | Living units in the game's unit table order, units gone this frame by ID | The order of a set of pointers, which differs from run to run | Design: a fixed order | [Events](#events) |
| Allied chat (`sendTextEx(true)`) | An observer's client receives allied lines too | Only allied players receive them | Game: the game chooses who receives the allies channel | [Events](#events) |
| Latency compensation of later stages | The stages past the frame the game takes a command on leave the buffer a frame earlier | Kept one frame longer | Game: a frame shows the state after its whole game step | [Latency compensation](#latency-compensation) |
| Latency compensation on a full training queue | A stage that would write past the five slots changes nothing | `CommandTemp` writes past them | Undefined: the write past the array lands where the compiler laid the next field out | [Latency compensation](#latency-compensation) |
| A client's force IDs | Team 4 is 0, teams 1 to 3 are 1 to 3, the neutral force 4 | The order of a set of pointers, which can change from run to run | Undefined: the order follows the teams' addresses | [Player values](#player-values-a-module-and-a-client) |
| Loading a module DLL | When a DLL the module needs is not found by the plain `LoadLibrary` search, the module is loaded again from its own folder on | The plain `LoadLibrary` search only | Extension | [AIModule DLLs in an x64 game](#aimodule-dlls-in-an-x64-game), [`[ai]`](#ai) |
| Async mode | The game can run without waiting for the bot | The server always waits | Extension | [Async mode](#async-mode) |
| `[starcraft] screenshots` | Ignored | Sets the screenshot format | Game: screenshots are always PNG | [bwapi.ini](#keys-of-other-sections) |
| Other `bwapi.ini` keys | Work with the difference given | As BWAPI documents them | Mixed | Rows marked **differs** in [bwapi.ini](#bwapiini) |
| Platform | Windows only; StarCraft: Remastered 1.23.10, x64 and x86 | Brood War 1.16.1 | Game | [What works where](../README.md#what-works-where) |

## Works as in BWAPI 4.4

### Ways to run

- **Bots**: AIModule DLLs and TournamentModules, BWAPIClient programs, and the Python client (`bwrapi_bwapi`). They attach to a running game.
- **Version check**: the client version (10003) is the only version check, as in BWAPI 4.4, which checks neither the revision nor the build type of an AI module.
- **Both bit widths**: the x64 and x86 servers have the same `GameData` and `GameTable` layout, which the tests check in both builds. So the x86 loaders, BWAPIClient programs and the Python client attach unchanged.
- **Injection**: the launcher looks at the game's bit width and injects the server of that width. A game the launcher starts with `--game` gets the `bwrapi.dll` of its bit width as it starts up.

#### Modules inside an x86 game

At the first frame of a match the server does what `GameImpl::initializeTournamentModule` and, with no client attached, `initializeAIModule` do:

- It loads the `[ai] tournament` DLL, with a client attached too, and without a client the `[ai] ai` DLL into the game process, and calls `gameInit(Game*)`, `newTournamentAI()` and `newTournamentModule()`, and `newAIModule()`.
- It runs every callback on the game thread, also in the menu, in a pause and at the end of a match, with no pipe round trip per frame.
- A module's call that the TournamentModule can judge (`pauseGame`, `resumeGame`, `leaveGame`, `setLocalSpeed`, `setLatCom`, `setMap`, `setCommandOptimizationLevel`, `printf`, `sendText`, `enableFlag` and the others) asks it when the module makes the call, as in `BWAPI.dll`, and a denied call changes nothing. A client's commands are asked when the server takes its update ([below](#a-tournamentmodule-beside-a-client)). The same holds for a module a loader runs.
- As in `BWAPI.dll`, a module's text size goes back to `Default` after the events of every match frame.
- As in `BWAPI.dll`, a module's calls reach the game in the order it makes them: a `pauseGame`, `sendText`, `setAlliance` or other game call between two unit commands goes between them, and `setCommandOptimizationLevel` applies to the unit commands given after it, not to those before it in the same callback. A client's game commands all go before its unit commands, as the official server runs them.
- In a module, `allies()`, `enemies()` and `observers()` still hold a player in the frame it left, as `BWAPI.dll` sorts the players before it reads that they left.
- As in `BWAPI.dll`, a module's `observers()` is sorted from all 12 slots of the game's player table. Beside the neutral player it holds a player for each slot outside `getPlayers()`: nine in a match of one against one.
  - Such a player has `getID()` -1, so `getPlayer` never gives it. It is an observer, not neutral, no one's ally or enemy, and has no units.
  - It reads what the game keeps in its slot, as `BWAPI.dll` does, none of it hidden: name, race, type, team (a force for a team of slots 0 to 7, none above), color, start location, victory state, resources, supply, scores, upgrades, techs, producible units, dead and killed counts. `setAlliance` and `setVision` reach its slot.
  - A slot the game's player table maps to no player id keeps BWAPI's defaults.
  - A client's `observers()` holds only players of `getPlayers()`, as the official client's does.
- As in `BWAPI.dll`, a module's neutral player has `getID()` -1, as `BWAPI.dll` numbers only the playable slots. It is still in `getPlayers()`, `getPlayer` gives it for the ID the GameData has for it, its units' `getPlayer()` is it, `isAlly` and `isEnemy` toward it are false, and `setAlliance` and `setVision` reach its slot. `Unit::isVisible(neutral)` reads past the start of the unit's visibility table as `BWAPI.dll` does. A client's neutral player keeps its ID.
- In a module, `getPlayer(id)` is null for an ID outside `getPlayers()` and `getUnit(id)` for an ID the server has not given in the match, as the official server's tables are; a client's `getPlayer` and `getUnit` give an object for any ID below 12 and 10000, as the official client's do. `getRegion(id)` is null outside the match's regions in both.
- `Game::issueCommand(Unitset)` and the `Unitset` commands go as in `BWAPI.dll`: a unit that cannot take the command in a group (`canIssueCommandGrouped`) gets it alone at once; the others, past the optimizer, are selected 12 at a time after the call, each group with the command of its first unit. The call is `false` when no group is left, also when the optimizer took every unit.
- A module's unit command is the last command (`getLastCommand`, `getLastCommandFrame`) of the unit that runs it: a Hatchery's `Train` or `Morph` is its larva's, not the Hatchery's, and an Archon or Dark Archon merge is both units'.
- In a module, a `draw*` shape (not text) that lies wholly past one edge of the game screen buffer (a Map shape: of the part of the map the buffer shows, which a zoom shrinks), or on map coordinates of the map, is dropped as it is drawn, as `BWAPI.dll` does; the screen and mouse position it is judged on are the game's at that moment, so a `setScreenPosition` before it counts. `getRemainingLatencyTime()` counts from the game's last sent turn when it is asked.
- In a module, `getRegionAt` reads the game's whole split tile table, past the 5000 entries the `GameData` holds, and `getSelectedUnits` without `UserInput` is empty with `Access_Denied`.
- At the match start the game shows BWAPI's lines: `BWAPI: Connected to AI Client process` for a client, `Loaded the AI Module: <dll>` for a module, then the chat line `BWAPI 4.4.0.<revision> RELEASE is now live using "<module>".` (`<Client Connection>`, the DLL's file name or `<Nothing>`). A TournamentModule leaves them out. In an x64 game the loader prints its module's lines. The server log has `[bwapi44] working folder <folder>` at the match start.
- When a module does not start, the dummy module runs with `CompleteMapInformation` and `UserInput` enabled, and the game shows `ERROR: Failed to load the AI Module "<dll>".` or `ERROR: Failed to find the <exports> function in <dll>`, then a line with the reason Windows gave. A TournamentModule without its exports gives `ERROR: Failed to find the ... function in tournament module.`
- The module is dropped when the match is left and loaded again for the next one.
- A client attached when the match starts gets the match instead, and no AI module is loaded. While a module has a match, a client waits for its end.
- When no AI module starts, the dummy module has the match. With a TournamentModule it runs beside the dummy module and a client waits for the match end, as in BWAPI; without one the match goes on with nothing, and a client may attach to it later (an extension).

#### A TournamentModule beside a client

With a client attached, every frame runs as `Server::update` runs it in BWAPI:

- The commands the player typed and the server's own lines pass `onAction` first, as `parseText` and the module start's `Broodwar` calls do. `/speed` sets the speed without asking (`setLocalSpeedDirect`); its message is asked as `Printf`.
- The TournamentModule's AI gets every event of the frame as a tournament call, before the client. What it asks of the game is not judged; its drawing goes first in the frame's shapes.
- The client takes the frame. The TournamentModule's own latency compensation is not in the `GameData` the client gets; the client sees its commands from the next frame on, as from `BWAPI.dll`.
- What the client asked passes `onAction` as the `Broodwar` calls of `Server::processCommands` do: `SendText` cut to 78 bytes, `SetMap` only for a file that opens (a relative name from the game's working folder), `setGUI` asking `SetFrameSkip` too, and out of the game only the latency, GUI and map calls. Then the TournamentModule's interface events run.
- After the frame's events, the server asks the TournamentModule about `setTextSize` for `Default` in every match frame, as `GameImpl::update` does, and with the GUI on for `Small` and then `Default` once more for each of `/grid` and `/fps` that is drawn.
- While it runs, the TournamentModule reads the player values a module reads ([table](#player-values-a-module-and-a-client)); the client keeps its own.
- `getLastEventTime()` is the client's last round trip; beside the dummy module it is 0.
- When the client leaves, the dummy module goes on with the TournamentModule, and no client attaches until the match ends, as in BWAPI.
- `/nogui` prints the GUI state after the TournamentModule has judged `SetGUI`, as BWAPI does: `GUI: enabled` while the GUI stays on, nothing while it is off.
- The working folder is the game's: the folder of its executable for a game the launcher starts. A game started by Battle.net keeps the folder Battle.net gave it, so `bwapi-data\read` and `write` are looked up there. The server log names the folder at the match start.
- A bot is built like any BWAPI 4.4 bot and needs the Visual C++ runtime it was built with. The server itself uses the static runtime, so the game needs none.
- A C++ exception thrown by a bot ends the game, as it does with BWAPI.

### Frames, sync and async

- **Frames**: every game frame reaches `onFrame` once, on the game thread and in order, at any game speed and frame skip. The game waits while the bot runs.
- `setLocalSpeed(0)` runs the game as fast as its loop can step. `setFrameSkip(n)` lets one screen update step up to `n` frames that are behind their time, the game's own rule.
- **Sync**: the game waits for the bot every frame, as in BWAPI.
- **Async** (an extension, [below](#async-mode)): the game does not wait. After the bot responds, its commands run on the first following frame, and that frame is handed to the bot, so the bot receives frames with gaps.
- The mode is chosen per connection, when the client connects.

### Events

`onStart`, `onEnd`, `onFrame`, `onUnitCreate`, `onUnitDestroy`, `onUnitMorph`, `onUnitRenegade`, `onUnitComplete`, `onUnitDiscover`, `onUnitEvade`, `onUnitShow`, `onUnitHide`, `onPlayerLeft`, `onNukeDetect`, `onSendText`, `onReceiveText` and `onSaveGame` are raised.

**Order of unit events.** The stages of a frame are those of the official `GameUnits`:

1. Units still alive: `UnitCreate`, `UnitComplete`, `UnitDiscover`, then `UnitShow` or `UnitHide`. A unit that became inaccessible gets `UnitHide` (if it was visible) and `UnitEvade`.
2. Units gone this frame: `UnitHide` (if it was visible), `UnitEvade`, `UnitDestroy`.
3. `NukeDetect`.
4. `UnitMorph` and `UnitRenegade`.

Within a stage, the official server goes through its units in the order of a set of pointers, which differs from run to run. BWRAPI goes through living units in the order of the game's unit table and through units gone this frame by ID.

**`onSendText`**: lines the local player types in the chat box are not sent. Lines that are not one of the [chat commands](#chat-commands) go to the bot, and the chat box closes as with Escape.

**`onEnd`**:

- Raised at the frame the local player is victorious or defeated, with the victory states of that frame and the units of the frame before it, as officially. Without a local player it comes when each of the eight playable slots has won, lost or left, an empty slot included, as officially in a replay; an observer, which BWAPI 4.4 does not know, has no local player either and follows the same rule. An empty slot never has, so a replay or an observed match with fewer than eight players ends only when it is left, with `onEnd(false)`.
- The match gets no more callbacks after it. Commands written in `onEnd` run, `restartGame` and `setMap` among them.
- When the game leaves a match that no result ended, `onEnd(false)` follows it and only `setMap` runs, on the frame count one past the last `onFrame` (the same one while the game is paused).
- A replay that jumps back (the `SEEK_REPLAY` command, or the game's own timeline) is built anew by the game. So it ends this way, and the server starts a new match at frame 0, which the game plays up to the frame it was sent to.
- In the menu, `MenuFrame` is raised again on each update of the client.

**`onReceiveText`**:

- Received chat is delivered as that player's line. It is taken from the chat commands the game records in its replay recording buffer, with the sending player's number.
- As officially, it arrives only while the `UserInput` flag is on, and never in a replay, whose lines the network does not receive (the C ABI's `bwr_chat_capture` still gives them).
- `sendTextEx(true)` sends the line to the game's allies channel, as a player's allied chat does, and the game chooses who receives it: the allies and an observer slot, which is not an official `players()` entry, so an observer's client receives allied lines that the official server sends only to allied players.
- A server started during a match delivers the lines received earlier in it on its first frames, in their order (up to 500 a frame).

**`onSaveGame`**: when the local player saves through the game's save dialog (the overwrite confirmation included), or a program saves with `bwr_game_save`, which sends the name as the dialog does, it arrives with that save name on the next frame (on the next pause round while paused), before the other events of that frame. As officially, it reaches only the player who saved, not the other players of a network game.

### Commands

#### Command check

As officially, the server checks every received unit command again with the official `canIssueCommand`, on the frame it hands to the client, before the client's own writes, with the latency compensation of the commands before it in the same update applied. A command that fails is not run and is logged in the BWAPI server log ([where it is](LAUNCHER.md#checking-a-run-and-reading-the-results)) as `[command] status=not_executed reason=canIssueCommand`.

As in BWAPI, the bot gets no result back: `true` means the command was handed over, and its effect shows in later frames.

#### Unit commands

Every BWAPI `UnitCommandType` runs as a game command: attack, move, stop, build, train, research, upgrade, gather, repair, load, unload, morph, burrow, cloak, siege, lift, and so on.

As officially, a `Train` or `Morph` of a larva's type sent to a Hatchery, Lair or Hive goes to one of its larvae that can take it.

#### Game commands

`pauseGame`, `resumeGame`, `leaveGame`, `restartGame`, `setLocalSpeed`, `setFrameSkip`, `printf`, `sendText`, `setScreenPosition`, `setAlliance`, `setVision`, `pingMinimap`, `setRevealAll` and `setMap` work.

- Commands are accepted while the game is paused, so a bot can `resumeGame` from inside a pause.
- In a replay, `pauseGame` and `resumeGame` set and clear the replay's own stop as well, so `isPaused` follows them whether the replay was stopped by its pause button, by `pauseGame` or by reaching its end; `resumeGame` on an ended replay starts it again from its first frame, as its pause button does.
- `setScreenPosition` holds the position to 0 and the game's own limits, then down to a multiple of 8. The game's limit on `y` is the map height less the part of the game screen above its console, which differs from the official screen height less 108. In a module, `getScreenPosition()` gives that position at once, as in `BWAPI.dll`; a client gets it with the next frame.
- `leaveGame` ends the match the way the game's own quit does. In single player and in a replay: end code 4, then the game's leave-screen call. In a network game: end code 7 (the player has won) or 8, which goes to the score screen. The replay is saved. It runs after the other commands of the same frame, and the commands after it in that match are not run.
- Several `setAlliance` calls in one frame: only the last call's change takes effect, as officially, because each packet is built from the alliance state the game has at that moment.
- `setAlliance` runs only in a match and `setRevealAll` only in a replay. `setVision` shares vision in a match and shows that player's vision in a replay.
- `sendText` is cut to 78 bytes, as the official buffer of 80 cuts it, and a client's `printf` to 254, as the official client library's buffer of 256 cuts it (at a character boundary). An AIModule's `printf` keeps 510 bytes, as `BWAPI.dll`'s buffer of 512 does, and reaches the game whole.
- The text a TournamentModule's `onAction` gets for `sendText` is the 78 bytes; for `printf` it is up to 510 bytes when an AIModule printed it, and what the client sent when a client did.
- Outside network games, `sendText` turns the known cheat strings (`power overwhelming` and the others) into the game's cheat commands, as the official server does; one-shot cheats and toggled cheats are handled as officially. Other lines show in the message area under the local player's name.
- A `sendText` line that starts with `/` is a chat command, which the game's own chat runs as it does a typed one, in any match: `/help` lists the commands, and a command that needs Battle.net answers that no server is connected outside it. It is not sent as chat.

#### Command optimization

`setCommandOptimizationLevel` (0 to 4) groups compatible unit commands of the same frame into one game command. The server runs the official `CommandOptimizer` (`add` and `flush`) on its own units; only handing a group to the game is the server's:

- Attacks on enemy units, gathering, rally, Infestation and moves are rewritten as right clicks.
- Carrier and Reaver production is unified to a placeholder type.
- Siege, cloak and burrow `Use_Tech` become the concrete command the unit's state calls for.
- Level 1 does not group buildings, and levels 1 and 2 do not group position commands.
- Level 4 snaps positions to a 32-pixel grid to merge nearby commands, turns unit-target techs into position techs, and drops the partner of Archon and Dark Archon merges so they group.
- `Load`, `Attack_Unit`, `Unload_All` and `Cancel_Morph` are split into groups by whether the unit is a building, and the remaining `Use_Tech` by siege, cloak and burrow state.
- Grouped commands run, as on the official server, as one game command after selecting 12 units at a time, in the official order. Duplicate commands for the same unit in the same frame stay in the group, as officially. A group runs, as officially, without its unit, a group of one unit too: `Stop` of a Reaver or Carrier is the plain stop and `Attack_Move` of an Infested Terran the plain attack move; only `Load`, `Attack_Unit`, `Train`, `Unload_All`, `Cancel_Morph` and `Use_Tech` take the group's first unit.
- A command the optimizer does not take runs as the client wrote it, without the rewrites above.

#### Latency compensation

Like the official server, the server keeps the unit commands handed to the game in a frame buffer, in the form the client wrote them (before optimization). It runs the official `CommandTemp.h`: the buffer is filled by `insertIntoCommandBuffer` and re-applied to the `GameData` every frame by the official `applyLatencyCompensation` loop until the game executes the command (the remaining latency frames).

- Example: after `gather`, the worker's target and `MoveToMinerals` are visible on the following frames too.
- The stages of each command (the order and finish of cancels, `Halt_Construction`, `Morph` and `Build_Addon`, and the resources and supply that `Train`, `Morph` and `Build_Addon` hold) are those of the official `CommandTemp.h`, placed in the buffer by the same remaining latency.
- The game state a frame shows is that after its whole game step, so what the official buffer keeps for a frame past the one the game takes a command on (the training queue and supply of `Train`, the rest of `Morph` and `Build_Addon`, each later stage) is already in the game's state on that frame. Those stages leave the buffer a frame earlier, and no frame shows a command twice.
- While the frame stands still (the game is paused) the game steps nothing, so the buffer keeps the official layout and every update runs one step of it, as the official `applyLatencyCompensation` does: a command shows through the updates its stages reach, the stage that leaves the buffer runs once more as the current-frame stage (a `Train` then shows its queue slot and supply, but its minerals are back, as officially), and nothing is left after that while the game has still done nothing.
- With `setLatCom(false)`, or for queued (shift) commands, nothing is applied.
- A command an AI module issues shows all its stages in the module's `GameData` at once, as `BWAPI.dll` runs them when it buffers the command. A client process shows only the first stage, as the official client library does.
- The training queue keeps to its five slots: where `CommandTemp` would write past them (a `Train` or `Morph` on a full queue, a `Cancel_Train` on an empty one, a `Cancel_Train_Slot` outside slots 1 to 4), that stage changes nothing.
- The buffer is cleared at match boundaries and when a client reconnects.

#### Local settings

`setLatCom`, `setGUI`, and `enableFlag` on frame 0 work. A client that joins a match under way gets its `onStart` on the frame it joins, and `enableFlag` works on that frame.

- In an AI module, as in `BWAPI.dll`, a flag is on as soon as `enableFlag` returns, and after frame 0 the call fails with `Access_Denied`. A client sees the flag from the next frame, as the official client does.

- `setGUI(false)`, as officially, ignores `printf` and `setScreenPosition` and sets the frame skip to 9999999. `setGUI(true)` leaves the frame skip as it is, because the official `setFrameSkip(-1)` is refused; in a module `getLastError()` is then `Invalid_Parameter`, as in `BWAPI.dll`.
- The game's screen updates stop while the GUI is off, also the rare ones the official large frame skip leaves. Together with `setLocalSpeed(0)` the game runs without waiting or drawing and uses one CPU core; at another speed the game keeps that speed.
- As officially, at the start of every match the GUI is turned back on, the game speed returns to the game's own delays and the frame skip to 1, whether or not a client is connected. A client that joins a match under way sees the GUI state the match has.

#### `getAPM()`

Counted from the commands the server hands to the game, with the official `APMCounter` formula (exponential decay over 0.95 minutes, 42 ms per frame). The selection and command counts are those of the official optimizer:

- One selection and one command per ungrouped command (a merge selects two units once).
- One selection and one command per 12 units of the same key and split, for grouped commands, and per 12 units of a module's `Unitset` command.

While a client or module owns the local player, the server also synchronizes the game's own HUD APM counter to `getAPM(false)` every frame (with an internal `SET_HUD_APM` command). Remastered otherwise decays its work counter by the current frame delay: it differs from BWAPI's fixed-42-ms figure at ordinary speeds and stops decaying at an accelerated `/speed` delay, making the HUD value climb without bound. The synchronization changes only the local player's decaying HUD weights; match action totals, replays, `getAPM(true)`, and other players' counters are untouched.

### Chat commands

From the moment the server starts, with or without a client, the server runs the official BWAPI chat commands the local player types, like the official `parseText`. They go through the game command path and are not passed to `onSendText`.

- The commands: `/leave`, `/speed [n]` (-1 without an argument), `/fs [n]` (1 without an argument; a number below 1 leaves the frame skip as it is, as officially, and the line is still printed), `/cheats`, `/restart`, `/nogui`, `/grid`, `/fps` and `/wmode`.
- `/wmode` switches the window between a window and the whole screen (a borderless window over its monitor, back to its old place). The game toggles the window; the server prints "Toggled windowed mode." with the other commands' messages.
- `/latency` and `/test` exist only in Debug builds of BWAPI, and not here either.
- The confirmation messages ("Changed game speed" and the others) are the official texts, printed through the `printf` path.
- The `/grid` grid and the `/fps` display are drawn, with or without a client, in the same form as the official `updateOverlays`, the grid over the whole game screen buffer, below the console too. They use the screen and mouse position that `getScreenPosition()` and `getMousePosition()` give (`Positions::Unknown` without `UserInput`).
- Without a client, the match starts with `CompleteMapInformation` and `UserInput` on, as in the official server when no module loads, so every other typed line is sent as chat. In a match that a client has left, typed lines are not sent as chat until the next match starts.

### Input

- With the `UserInput` flag on, the key and mouse button states of the game window and the mouse position are provided.
- With a client and the flag off, from `onStart` on, the orders the local player gives through the game's interface do not reach the game, by the official command list: chat, pause and the game's own packets pass; unit orders do not.
- A client that joins a match under way sets this filter to the state of its own flag.
- With a client, from `onStart` on, as the official command hook does: the selections the local player makes (clicks, boxes, group recalls) change the screen selection but send no packet, every order of the player that passes goes right after the whole screen selection, and a command of the client sends the whole selection of its units and leaves the screen selection as it is. A double press of a group key still centers the screen on the group.
- Without a client the interface works as usual.

### Information about other players

Like the official server, information about other players is hidden when `CompleteMapInformation` is off. It is always on in replays and in the game of a player who watches from an observer slot.

#### Units (`UnitUpdate.cpp`)

- For units the bot does not own, production and internal values are the official defaults: `getTrainingQueue`, `getBuildType`, `getTech`, `getUpgrade`, the remaining train, research, upgrade and build time, `getEnergy`, rally, `getTransport`, `hasNuke` and `isHallucination`.
- For units that are visible but not detected, hit points, shields, timers, orders, targets, relations and state values are the official defaults too. Resources, acid spores, `isGathering` and `isInvincible` keep their last values, as officially.
- `getRemainingTrainTime` of a Hatchery, Lair or Hive is the larva countdown in every state.
- A living unit that disappeared into the fog has the official inaccessible defaults until it is seen again: `exists=false`, type `Unknown`, position `Positions::Unknown`, the neutral player, and `isVisible` and `isDetected` all false. A unit never seen that a relation such as `getOrderTarget` names has the same defaults here; the official server does not write its entry ([Not the same](#not-the-same-as-bwapi-44)).
- A destroyed unit keeps its last frame's values in the `GameData` a client reads, as officially; only `exists` and `isSelected` become false, so its type and owner can be read in `onUnitDestroy`.
- An AI module, loaded into the game or run by a loader, sees the same values until the end of that frame. From the next frame on it sees the inaccessible defaults above, with `clientInfo` and the interface events cleared, as `UnitImpl::die` leaves the unit.

#### Players (`PlayerImpl::updateData`)

- For enemies, minerals, gas, gathered amounts, repair and refund statistics, upgrades, techs, producible units, supply, scores, `deadUnitCount` and `killedUnitCount` are 0.
- An enemy's upgrade level is shown only if a completed unit that uses that upgrade was visible on the previous frame.
- The neutral player has 0 for resources, upgrades, techs and producible units.
- In the game of a player who sat in an observer slot of the lobby, the game's player table has no row for that player, so `self()` is null as in a replay, and `observers()` and `enemies()` are empty. Every flag is on from the match start as in a replay, so every player's units and values and the whole map are shown; `isVisible` of a tile is true where any player sees it. `isReplay()` is false.

#### Unit counts and types (`GameUnits.cpp`)

- `allUnitCount`, `completedUnitCount` and `visibleUnitCount` count the units the bot can see (revealed units), not the game's counters.
- Mineral Field Type 2 and 3 are `Resource_Mineral_Field`.
- A Zerg building in a morph order has the type it is morphing into (a Hatchery morphing into a Lair is `Zerg_Lair`).
- This applies to unit types, unit counts and events alike.

#### Visibility and bullets

- `isVisible`, `isDetected` and `visibleUnitCount` follow the official rules: sprite visibility, the detection conditions for units that need detection, and the tiles around a Scanner Sweep.
- Outside `CompleteMapInformation` and replays, a bullet `exists` only while it is visible, and its `isVisible` is the visibility of the tile under it.
- A bullet sits at the entry of its game slot, so a `Bullet` handle keeps naming the same bullet until it ends. An entry without a bullet has the official defaults (`getID()` -1, `getType()` `Unknown`).
- **First frame**: officially, on frame 0, units of a neutral type or owned by the neutral player count as accessible and detected even when not visible. A server attached before the match applies the same rule on frame 0. A server attached during a match (an extension) applies it on the first match frame it produces.

#### Player values: a module and a client

The official server copies some player values to its clients once, at the match start, while a module inside `BWAPI.dll` reads them as they are, and the official client library builds forces, interface events and flags differently from `BWAPI.dll`. BWRAPI gives each kind of bot what BWAPI gives it:

| Value | An AI module (in an x86 game, or in a loader for an x64 game) | A client program or the Python client |
|---|---|---|
| Alliances: `isAlly`, `isEnemy`, `allies()`, `enemies()` | The current value every frame | The value at the match start |
| Race: `getRace()` | Unknown for a player that chose Random, until a unit of it with a known race was discovered | The value at the match start |
| Type: `getType()` | Becomes `PlayerLeft` when the player leaves | The value at the match start |
| Enemy start locations | `TilePositions::Unknown` while `CompleteMapInformation` is off; shown once it is on | `TilePositions::Unknown` outside replays (the official server takes them while every flag is off) |
| `getForces()` | The four teams. Each has `getID()` -1 and the players of its team | Force IDs from 1 up, as the official client lists them: teams 1 to 3 and the neutral force |
| `Player::getForce()` | The player's team, or for the neutral player and a player without a team 1 to 4, a force of its own outside `getForces()` whose only player is the neutral player | The force with the player's force ID |
| `Game::getForce(id)` | Null for every ID | The force with that ID, 0 to 4 |
| Interface events (`registerEvent`) | Run after the frame's callbacks, with that frame's values; the first time right after `onStart` | Run when the next frame arrives, before its callbacks |
| `clientInfo` and interface events of the `Game`, the players and the units | Cleared at the end of every match | Kept from match to match, except a unit's |

- A module here is the one the server loads into an x86 game, or one a loader runs for an x64 game. A loader tells the server so as it connects, for that connection only: a loader started by hand gets a module's values, and a client that connects after it a client's.
- Forces, interface events, `clientInfo` and flags come from one module host, on which the server, the AIModule loader and the tournament loader all run a module.
- A client's force IDs: the official server numbers the four teams in the iteration order of a set of pointers, which can change from run to run, then the neutral force, so which team a client does not list is not fixed. BWRAPI always gives team 4 the ID 0 and teams 1 to 3 the IDs 1 to 3, so the team left out is the one a melee match and most maps leave empty, and the neutral force 4.
- For a client, a race chosen in the lobby shows from the first frame, and in a replay every race does. An enemy that chose Random is `Races::Unknown` for the whole match, unless a unit of it with a known race was discovered by the match start.
- A single-player custom game shuffles its players over the map's slots as it starts, and keeps the computers' choices only by lobby slot. So a computer that chose Random is unknown even beside one that chose the race it drew, and this holds for a server attached during the match too.
- A server attached during another match knows a computer's lobby choice only from the map's own table.

### Drawing

`draw*` shapes and text are drawn as officially, pixel for pixel: Screen, Map and Mouse coordinates, BWAPI colors, text color codes and alignment.

- They go into a buffer of game pixels, with the official shape algorithms, the game's bitmap fonts and text colors, in the game's current palette, with no limit on the number of shapes.
- The buffer is shown above the game screen and the console and below the cursor, scaled to the window without smoothing in SD and HD. Window captures (PrintWindow) capture it.
- This is the same in windowed mode and in both full-screen modes.
- `setGUI(false)` stops screen updates as officially, so shapes are not shown either.
- Zooming the game screen in or out moves and scales Map shapes with the map, and leaves Screen and Mouse shapes as they are; BWAPI 4.4 games have no zoom.

Wide screens and text above U+00FF differ: see [below](#wide-screens-and-characters-above-u00ff).

### Latency

- `getLatencyFrames()` is the official formula: the frames a turn lasts at the game speed times (latency setting + call delay + 1), the most frames a command waits before it runs. The game holds a turn's length at each speed in thousandths of a frame and sends its turns latency setting + call delay turns ahead; the product is rounded up. A network game with a turn rate below 24 has turns longer than a frame, so the value grows with them (at Fastest, turn rate 16 and Low latency: 5).
- Like official `setLocalSpeedDirect`, `setLocalSpeed` and `/speed` change only the local frame-delay tables. The game's cached turn lengths in frames are not recomputed, so `getLatencyFrames()` stays unchanged and a local speed change does not alter the network turn cadence or require the other game to change speed. `speed_override` likewise changes only the delay tables at match start. A command given partway through a turn is sent at the next turn, so at an accelerated speed its stated latency in frames can let it run sooner in wall time; `getLatencyTime()` is the frames times the frame time, 0 at `setLocalSpeed(0)`.
- `getRemainingLatencyFrames()` and `getRemainingLatencyTime()` count from the game's last sent turn, as officially: the latency in frames minus the frames since that turn, and the latency time minus the ms since then. A client gets the value of its frame; a module gets the time when it asks.
- The game sends a turn right before it advances a frame and also while paused, so during a pause the values equal the latency.
- In network games, `getLatency()` maps the game's latency setting (Low, High, Extra High) in the official order to Lan/Battlenet Low, Medium and High.
- The game changes its latency setting and turn rate during a match with its own commands, which a program sends with the C ABI commands `SET_LATENCY` and `SET_TURN_RATE` ([Commands](../../docs/C-ABI.md#game-commands)), as the game's options screen does for the latency. The command goes through the game's command stream, so every game of the match takes the new value at the same frame; the replay does not record it. The server reads the setting, the turn rate and the turn length from the game on every frame, so `getLatency()`, `getLatencyFrames()`, `getLatencyTime()` and `getRemainingLatencyFrames()` follow the change from the frame the game takes it. A BWAPI bot has no call for it.
- In a match whose turns go through the [relay](../../docs/BWAPI-INI.md#relay), a game can keep its turns at a depth other than its latency setting's ([Depth](../../docs/BWAPI-INI.md#depth)). `getLatencyFrames()`, `getLatencyTime()` and `getRemainingLatencyFrames()` count the depth in force, from the frame the game plays the step from which it holds, so the latency compensation of a bot matches the frames its commands wait.

### Battle.net

- `isBattleNet()` is true when the game's network provider is Battle.net (`BNET`, or `BNAU` for matchmaking).
- **Lobby requests** (C ABI, `auto_menu`): a Battle.net lobby request passes the channel screen by its create or join button, and then drives the create and game search screens through the game's web panels (`GameCreatePanel`, `MapBrowserPanel`, `GameSearchPanel`).
- **Host**: the host picks the map and game type there, and the game name, a private game's password, the visibility and the turn rate when asked, and starts the game. The lobby after that is the same `Chat` screen as on a local network. Its host sets computer and closed slots through the lobby's web panel, as on a local network.
- **Join**: a joiner picks the game by name (the first listed for an empty name) and waits while none matches. A join the game refuses (no free slot) is tried again, up to three times, and then fails with the game's message, as on a local network.
- **Private games**: a private game asks for its password on its own screen. A lobby request that carries one confirms it there; one without ends `BWR_RESULT_FAILED` with "the game needs a password". So a private game is joined only through a lobby request that carries its password.
- A game that starts or closes before it lets the joiner in ends the request `BWR_RESULT_FAILED` too.
- **Supported**: hosting with a map from the Maps folder or a subfolder and a game type, computer slots, the match start and a bot's commands in the match; joining a listed public game by name, and backing out to the main menu.
- **Fixed races**: in a network lobby whose map fixes the races, the lobby's panel says the local race cannot change, and the map's race stands for the race asked.

### A match started without the lobby

- A bot that is connected when `bwr_match_start` ends sees the match as one from a lobby with the same players: `isMultiplayer()` is true, `isReplay()` false, `mapFileName()` the map's file, `getFrameCount()` 0 in `onStart`, `self()` the person of `local_network_id` with the name and race the description gave and the start location the game's seed gave, the other players and the neutral player with the observer flag as in a lobby match, and the same `getStartLocations()`.
- A game that leaves or is closed shows in the other games' player tables as a player who left, and the games that stay get the win, as in a match of a lobby ([`[relay]`](../../docs/BWAPI-INI.md#relay) for the departures of a relayed match).
- The match's replay is saved as after a lobby and plays the same units.

### Statistics, map and indexes

- **Repair and refund statistics**: `Player::getRepairedMinerals()` and the others count the amounts moved by the same game commands the official version hooks: the payment of one repair step; the full refund for cancelling a unit, a training queue entry, an egg or a cocoon; the 3/4 refund for cancelling a building or a Zerg building morph; and the refund for cancelling research or an upgrade, including the 3/4 refund of one that is lost with its destroyed building. In replays they are counted when playback executes that command.
- **Map hash**: `mapHash()` is the SHA-1 of the map file, or of its `scenario.chk` when the file cannot be opened: a map in the game's archives. A replay is a file the game opens, so its hash is that of the `.rep` file.
- **Start locations**: in a Use Map Settings game, `getStartLocations()` leaves out the slot of an observer, unless the map offers that slot to players. That is read from the map's `SIDE` and `OWNR` chunks: the last chunk of each kind the game's walk of the file reads counts, and a map without one reads as zeros, which offers no slot.
- **Unit indexes**: the game runs with the SC:R extended limits (3400 units and 400 bullets). The server fills BWAPI's 1700 unit slots and 100 bullet entries correspondingly. While more than 1700 units are alive, the ones past that number have no slot: the bot still sees them (`getAllUnits`, events, `UnitData`), but `indexToUnit` does not reach them and their `getReplayID()` is 0. Neutral units that hold no resources lose their slot first, then enemy units that are not visible, then visible ones, and the bot's own units last. A bullet from a game slot beyond 100 takes the lowest free entry of that frame. A match gives at most 10000 unit IDs, the size of `GameData::units`: a unit that appears after the 10000th has no ID and the bot never sees it. The official server writes such a unit past the end of the table, which cannot be reproduced.
- **`getLastEventTime()`** is 0 for ordinary clients, as officially. In a Tournament it is the elapsed time (ms) of the previous AI callback; beside a client, its last round trip.

### Replay files

- As officially, a file path that holds `LastReplay.rep` (in that case) is renamed when the game opens, creates, deletes or looks up the file: to the `save_replay` path the last match ended with, and, with several games running, with `[N]` (the instance number) before its first `.rep`, as in `LastReplay[2].rep`. The game writes its replay straight to that path, and the copy it keeps in `Replays\AutoSave` is made from it. Picking `LastReplay` in the game's replay list opens the renamed file too.
- The `save_replay` path is decided when the match ends, at the game's first look at its replay file, and kept until the next match ends. An empty `save_replay` or a watched replay keeps the path before. Its folders are created then; one that cannot be created is logged to the in-game DLL's log `bwrapi.log`, and the game's write fails as officially.
- As officially, only the file calls of the game's executable are renamed; another module in the game process that opens `LastReplay.rep` gets that file.

## Details of the differences

### AIModule DLLs in an x64 game

A 32-bit DLL cannot be loaded into a 64-bit process. So the x86 loader, a separate process that connects to the in-game server as a BWAPI client, loads the AIModule (and a TournamentModule, in the tournament loader). It runs the module on the same module host as the server of an x86 game, so the module sees what a module inside `BWAPI.dll` sees ([table](#player-values-a-module-and-a-client)).

- The bot's working folder, and so its relative `bwapi-data` paths, is the loader's working folder: the product `directory` (`--directory`).
- A module the loader cannot load gets the dummy module, as in BWAPI: `CompleteMapInformation` and `UserInput` are enabled, the game shows `ERROR: Failed to load the AI Module "<dll>".` (or the missing exports) and the reason, and the loader's output has the full message. Only `--check` ends with an exit code: the codes are in the [table](PORTING.md#when-it-does-not-start).
- An x64 game that is given a 32-bit `[ai] ai` DLL while no client is attached fails to load it as BWAPI would, with the dummy module and `ERROR: Failed to load the AI Module`. The reason is in the server log.
- The module gets the player values a module gets, not a client's ([table](#player-values-a-module-and-a-client)).
- The loader loads the module as the server does in an x86 game: first with the search of BWAPI's plain `LoadLibrary`, and only when a DLL the module needs is not found there, once more from the module's own folder on.
- A TournamentModule beside a client or the dummy module runs in the tournament loader's referee (`bwrapi-tournament-loader.exe --pid <game>`), which connects to the server over its own pipe (`\\.\pipe\bwrapi_tournament_<pid>`) on the same `GameData`. At each match start the server names the `[ai] tournament` DLL and the referee loads it. When no referee is connected then and the DLL is not one the game can load (a 32-bit DLL), the match waits for one: a referee that connects during the match loads it on the next frame, where the TournamentModule's AI gets `onStart` before that frame's events, and the tournament advertisement follows. Until then nothing judges the match. Each frame takes two more round trips: the events, and the judgement of the client's commands. When the referee goes away the match goes on without the TournamentModule, and the server log and status say so.

### Frames that do not advance

While the game is paused (a replay stopped with its pause button included; the `paused` column of the game table is 1 for it too), in the menus, and while a frame has not advanced for 250 ms (an ended replay, a match that waits for a player's turn), no game frame passes. BWAPI runs `onFrame` (or `MenuFrame` in the menus) on every pass of the game loop.

**A game with code patches.** A game has them when `bwrapi.dll` was loaded before the game's own code ran: a game the launcher starts with `--game` or `bwr_start` starts, x64 or x86 ([Architecture, Code patches](../../docs/ARCHITECTURE.md#code-patches)).

- Every step of the match loop runs `onFrame` on its own, a paused step too: in a paused match and in a paused or ended replay, once per frame time of the game's speed (`setLocalSpeed`). The watch thread posts no pass while the match loop comes through its step.
- A match that waits for a player's turn turns its loop back before the step. Once 250 ms went by without a frame (two frame times when `setLocalSpeed` makes a frame longer), the watch thread posts a pass once per frame time, so `onFrame` runs and `leaveGame()` can end the match.

**Any other game** (one the launcher attached to, or one whose patches could not be placed):

- A running match takes its frames from the instruction that writes the next frame number. It runs `onFrame` once per frame at the same stage of the step as the official hook: after the turns came in, before the frame's units update.
- What passes no such step runs `onFrame` once per pass of the in-game DLL's loop callback. While a match or a replay is paused, and in an ended replay, a pass is posted once per frame time of the game's speed (`setLocalSpeed`), the same beat a game with code patches runs `onFrame` on.
- A match that waits for a player's turn gets its passes once 250 ms went by without a frame. In the menus a pass is posted every 10 ms.

This holds for modules inside the game and for clients alike.

### Leaving a match early

In a game without code patches, the `onEnd` of a match that is left before its result is decided runs once the game has left the match, which can be before its menu shows, not inside the leave call as in BWAPI, because nothing in that game hooks the leave call. A game with code patches passes once at the cleanup's leave call, before the game leaves the match.

### Async mode

The official server always waits for its client, so it has no async mode.

- An async client's commands are checked with `canIssueCommand` ([as above](#command-check)) and placed for latency compensation on the frame the server hands out next, the game having gone on since the frame the client answered.
- They reach the game one frame later than in sync mode.
- Beside a TournamentModule, they pass `onAction` when the server takes the update, and `getLastEventTime()` is the time from the ready to then.

### Nuke target

Officially, the target of the Ghost's `NukePaint` order is remembered as the nuke target. This game goes straight from `CastNuclearStrike` to `NukeTrack`, so the `CastNuclearStrike` target is used too. `onNukeDetect` and `getNukeDots` therefore give the actual target.

### Wide screens and characters above U+00FF

- The drawing buffer is as wide as the game screen: 640×480 on a 4:3 screen as officially, wider on a wide screen, which shows more.
- The bitmap fonts hold characters up to U+00FF. The others (Korean among them), which the official version draws as single bytes, are drawn with the game's TrueType font above the buffer, at their place in the text.
- The bitmap fonts are read from the game's data files in a background thread when the in-game DLL starts. Until then, or if they cannot be read, all text is drawn with the TrueType font.

### Text encoding

All text a bot reads or writes is in the system code page, as with the official server: player and force names, map names and paths, chat lines, the text of `SaveGame` events and what `setMap` takes (code page 949 on a Korean Windows). A bot written for that code page, a C++ module, a client program or a Python bot, sees the same bytes everywhere, including in an AIModule that the x86 loader runs for an x64 game. The game keeps the map path as UTF-8 in a field of 260 bytes, so `setMap` takes a name whose UTF-8 form is at most 259 bytes: a name of non-ASCII characters can be shorter than 260 bytes in the code page, which the official server takes, and still not fit.

- StarCraft: Remastered keeps its text in UTF-8, so the server converts it. A letter the code page lacks becomes one `?`; no similar letter takes its place. A name is cut at a character of the code page to the 24 bytes of `PlayerData.name`, and other text to the size of its `GameData` field.
- Text the game keeps in an older code page, such as the title and file of an old map, reaches the server as the game converts it for the screen: valid UTF-8 as it is, otherwise code page 949 when it fits, otherwise Windows-1252.
- What `sendText`, `printf` and `drawText` take is shown text, so it is read as the game reads the bytes of its text, whatever the system code page: valid UTF-8 as it is, otherwise code page 949 when it fits, otherwise Windows-1252. Text of code page 949 or UTF-8 shows the same on any Windows.
- The C ABI, `bwrapi.native` and the .NET binding give and take UTF-8.

## bwapi.ini

[bwapi.ini](../../docs/BWAPI-INI.md) lists the keys the core reads: where the file is, the environment variables, `[auto_menu]`, `[window]`, `[starcraft]`, `[relay]`, the LAN tunnel and several games. The keys below are read by the BWAPI server or the launcher only, or by nobody. Support values are those of that document, and **ignored** = read by nobody here, with the reason.

### [ai]

| key | default | support | BWRAPI |
|---|---|---|---|
| `ai` | none | differs | The AI module DLL; details below |
| `ai_dbg` | none | differs | `--debug` takes it in place of `ai`; BWAPI takes it when `BWAPI.dll` is a Debug build |
| `tournament` | none | differs | The TournamentModule DLL; details below |

**`ai`**:

- From a comma list, the entry that the game's instance number picks is used ([Several games](../../docs/BWAPI-INI.md#several-games)).
- An x86 game loads it at the match start, as in BWAPI; `run` hands the entry to the server. For an x64 game `run` starts it in the x86 loader.
- A relative path goes to `LoadLibrary` as it is, as in BWAPI: an x86 game looks in the folder of the game's executable, the system folders, the working folder and `PATH`, in that order. For an x64 game `run` reads it from the folder of `StarCraft.exe`, the first of these; `--directory` sets only the working folder.
- Without this key `run` puts in the server only.
- The server and the loaders load the module as BWAPI's plain `LoadLibrary` does. When a DLL it needs is not found that way, they load it once more from the module's own folder on, so the DLLs next to it are found too, which BWAPI does not do.

**`tournament`**:

- Loaded at each match start beside the AI module, a client or the dummy module.
- An x64 game runs it in the tournament loader: with the AI module, or as the referee beside a client or the dummy module. The referee loads the DLL the server names; one that connects during the match takes it on the next frame.
- The server reads the key at each match start. As in BWAPI, with it set the server leaves out its own "Enabled Flag ..." and "is now live ..." lines, and sends the tournament advertisement (and the module's `onFirstAdvertisement` runs) after frame 8 times the local slot, unless it saw another instance's.
- BWAPI ignores the key in Debug builds; the launcher has no Debug mode.

### [config]

| key | default | support | BWRAPI |
|---|---|---|---|
| `holiday` | `ON` | ignored | BWAPI 4.4 never reads it |
| `shared_memory` | `ON` | yes | Read when the server opens. `OFF` keeps the `GameData` in the game process only, as in BWAPI: no game table, shared memory or pipe, so no client, x64 loader or tournament referee connects. An AI module inside an x86 game runs as usual |
| `show_warnings` | `YES` | ignored | BWAPI reads it into a variable that nothing uses. The server has no warning dialogs and writes problems to the server log (`bwrapi_bwapi.log`) |
| `console_attach_on_startup`, `console_alloc_on_startup` | `FALSE` | yes | As in BWAPI, an x86 game attaches to the parent's console or opens its own, and what a bot built with `/MD` writes to `cout` and `cerr` goes there (the server reopens the standard streams of the game's C runtime too; a bot built with `/MT` has a runtime of its own, which BWAPI does not redirect either). For an x64 game the launcher shows the loader's output on its console while `run` is waiting (also written to `<log>.<game PID>.loader`) when any of the four console keys is `TRUE`; with `--json` it is only written to the file |
| `console_attach_auto`, `console_alloc_auto` | `TRUE` | ignored | BWAPI 4.4 has the code that would open the console at the first output commented out, so the keys do nothing. For an x64 game they are one of the four keys that show the loader's output |

### Keys of other sections

| key | default | support | BWRAPI |
|---|---|---|---|
| `[auto_menu] pause_dbg` | `OFF` | ignored | BWAPI uses it only in Debug builds, to wait for a debugger |
| `[starcraft] sound` | `ON` | differs | `OFF` starts a game the launcher starts (`--game`) with the game's own `nosound` option, which loads no audio driver. A running game's sound cannot be changed |
| `[starcraft] screenshots` | `gif` | ignored | Brood War 1.16.1 changed the extension of the screenshot file. StarCraft: Remastered saves every screenshot as a PNG (`Screenshots\SCScrnShot_*.png`, a format string in the game) and has no setting for another format |
| `[starcraft] speed_override` | unset | yes | Every match starts at that frame delay (milliseconds per frame; negative keeps the game's own); `setLocalSpeed` is ignored and `/speed` still works |

## If you find a problem

If a bot behaves differently than in the original BWAPI 4.4 environment, check that it is not in this list, then open an issue with the information listed in [Reporting a problem](../README.md#reporting-a-problem).
