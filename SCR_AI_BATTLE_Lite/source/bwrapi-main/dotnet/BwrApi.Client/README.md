# BwrApi.Client

[한국어](README.ko.md)

.NET binding of the BWRAPI C ABI 1.0. BWRAPI lets a program read and drive StarCraft: Remastered 1.23.10 (x64 and x86 games). This package reads a running game as column tables, one per source (units, players, bullets, terrain and more); reading injects nothing into the game.

- Windows only, .NET 10 or later.
- The package carries `bwrapi.dll` and `bwrapi-inject.exe` for x64 and x86 .NET processes (`runtimes/win-x64`, `runtimes/win-x86`).
- An x64 program reads x64 and x86 games. An x86 program reads only x86 games: `BwrSession.Open` of an x64 game throws `BwrException` with `BwrStatus.Unsupported`.

BWRAPI is an unofficial project, not made or endorsed by Blizzard Entertainment.

## Install

From NuGet:

```
dotnet add package BwrApi.Client
```

## Quickstart

Start StarCraft: Remastered, read its units, print yours. In an empty folder:

```
dotnet new console -n Quickstart
cd Quickstart
dotnet add package BwrApi.Client
```

Replace `Program.cs` with this ([examples/StartAndRead](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/StartAndRead/Program.cs)), then run it with the path of `StarCraft.exe` (the default in the first line is the x64 game of a Battle.net install):

```csharp
using BwrApi.Client;
using BwrApi.Native;

string executable = args.Length > 0 ? args[0] : @"C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe";
try
{
    uint processId = BwrSession.StartGame(new BwrGameStartOptions(executable));
    using BwrSession session = BwrSession.OpenWithCommands(processId, TimeSpan.FromSeconds(60));
    session.Subscribe(BwrSource.Units | BwrSource.Players);
    Console.WriteLine("Start a match in the game (a single player game is enough); your units are printed here.");
    while (true)
    {
        if (!session.Step(TimeSpan.FromSeconds(1)) || !session.TryAcquire(out BwrFrameLease? lease))
        {
            Thread.Sleep(100); // no match is running yet, or no new frame
            continue;
        }
        using (lease)
        {
            ref readonly BwrFrame frame = ref lease.Frame;
            if (frame.Units is not { } units)
            {
                Console.Error.WriteLine($"frame {frame.GameFrame} carries no units");
                return 1;
            }
            for (int row = 0; row < (int)units.Rows; row++)
            {
                if (units.Owner[row] == frame.LocalPlayer)
                    Console.WriteLine($"{frame.GameFrame}: unit {units.Id[row]} type {units.UnitType[row]} at {units.X[row]},{units.Y[row]}");
            }
        }
    }
}
catch (Exception error) when (error is BwrException or BwrLibraryException or TimeoutException)
{
    Console.Error.WriteLine($"stopped: {error.Message}"); // the game cannot be started, or it ended
    return 1;
}
```

```
dotnet run -- "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
```

The game starts with the in-game DLL in it. Open a single player game against the computer, and the program prints your units on every new frame. `StartGame` gives the game the `-launch` argument a program that starts it needs; `BwrGameStartOptions.Arguments` replaces it.

If another StarCraft is already running, `StartGame` starts nothing and throws `BwrException` with `BwrStatus.OtherGame`: close that game, or start beside it with `new BwrGameStartOptions(executable) { Flags = BwrStartFlags.OtherInstances }` (set it on every start after the first).

## Examples

Each is a small program of its own in [examples/dotnet](https://github.com/moccohello/bwrapi/tree/main/examples/dotnet), built with the tests.

| Example | Shows |
|---|---|
| [ObserverQuickstart](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/ObserverQuickstart/Program.cs) | Reading only: prints the local player's units on every new game frame of the game whose process id is given. It subscribes to the sources, waits for each new frame with `Step`, reads it with `TryAcquire`, and ends when the game process is gone. |
| [CommandQuickstart](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/CommandQuickstart/Program.cs) | Puts the in-game DLL into the game with `Attach`, reads the local player's units and sends them a Move with `Submit`, then reads the command's result with `ResultPoll`. |
| [LobbyAutomation](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/LobbyAutomation/Program.cs) | Starts one or more games with `StartGame` (`BwrStartFlags.OtherInstances` lets several run), lists the open menu screens with `MenuRead`, and drives the lobby of a single player game to its start with `LobbyCreate`, `LobbySetSlot` and `LobbyStart`. |
| [MatchResult](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/MatchResult/Program.cs) | Puts the in-game DLL into a running game with `Attach`, follows a match, and reads who won from the last frame of the finished match with `TryAcquireLast`. |
| [InGameOverlay](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/InGameOverlay/Module.cs) | A module that runs inside an x64 game (published with NativeAOT and loaded with `Inject`): a frame callback that draws text with `Draw`, and a screen tint with `FilterSet`. |

- **Building InGameOverlay outside this repository.** Inside the repository its `InGameOverlay.csproj` references the library project, so it builds with the tests. To build a copy of the folder against the NuGet package only, replace `<ProjectReference Include="..\..\..\dotnet\BwrApi.Client\BwrApi.Client.csproj" />` in the copy by `<PackageReference Include="BwrApi.Client" Version="1.0.0" />` (the package version you installed).
- **Publishing the InGameOverlay module** needs the C++ build tools of Visual Studio (the NativeAOT linker), and `vswhere.exe` (in `C:\Program Files (x86)\Microsoft Visual Studio\Installer`) on `PATH`; the build stops with `MSB3073` for `vswhere.exe` without it. Publish it and load the DLL into a running x64 game; .NET NativeAOT does not support x86 Windows, so a module for an x86 game is a C DLL ([in_game_module.c](https://github.com/moccohello/bwrapi/blob/main/examples/c/in_game_module.c)):

  ```
  dotnet publish examples\dotnet\InGameOverlay -c Release -r win-x64 -p:PublishAot=true -p:NativeLib=Shared -o overlay
  ```

  ```csharp
  BwrSession.Inject(processId, @"overlay\InGameOverlay.dll", "overlay_callwndproc");
  ```

## Using the binding

`BwrSession` wraps the C ABI. Its methods are the C functions in PascalCase without `bwr_` (`bwr_lobby_create` is `LobbyCreate`); calls that need no session are static (`Games`, `StartGame`, `Attach`, `Inject`, `InjectDll`, `DatRead`, `PictureRead`, `ConfigString`, `ConfigInt`, `InstanceNumber`). Every wait takes a `TimeSpan`. The function for each task is in the C ABI reference's [Find a call by task](https://github.com/moccohello/bwrapi/blob/main/docs/C-ABI.md#find-a-call-by-task).

### Reading frames

- `Step` waits for a newer game frame. It returns false on timeout, and at once when no match is running.
- `TryAcquire` returns false when no match is running. Both throw `BwrException` when the game process is gone, so catch it to end the loop cleanly.
- Tables and column spans stay valid until the lease is disposed. Dispose every lease: the spans do not keep it reachable, so the collector never releases it, and a lease not disposed keeps its frame until the process ends. Use a session from one thread at a time.
- `frame.Flags` is the enum `BwrFrameFlags` (`Torn`, `Replay`, `Observer`).
- A text column is a `BwrTextColumn`: its indexer returns the whole text of a row as a `string`, and `Utf8(row)` its UTF-8 bytes, valid while the frame lease is held.
- A value that could not be read is the type's sentinel (the maximum for unsigned types, the minimum for signed ones). A value known to be nothing is 0 or BWAPI's None id (228 for a unit type).
- A unit id is `(slot + 1) | uniqueness << 16`; 0 is no unit.
- `TryAcquireLast` returns the last frame of the match that ended last, so `Players` (`Victory`, the scores) and `Game` (`LocalResult`) stay readable after the match. It carries the sources subscribed before the match ended, and needs a game that runs the in-game DLL.
- `ControlText()` of a `BwrMenuControl`, `ScreenName(index)` of the rows `MenuRead` returns (through `ScreenRow`) and `FamilyName()` of a `BwrGameFace` read the row's whole text, which the session holds until its next `MenuRead` or `GameFontRead`; `SlotKind(slot)` and `SlotRace(slot)` of a `BwrLobby` read its slot arrays. None needs `unsafe` code.

### Errors and the native library

- `Open` and `StartGame` load `bwrapi.dll` on first use. They throw `BwrLibraryException` when it is not found, has the other pointer width than the process (the message names the `runtimes` folder with the right one), or implements another C ABI major version. To load a particular file, call `BwrLibrary.Load(path)` first; `Load()` checks the default one.
- A call that the game refuses throws `BwrException` with the native status in `Status` and the native message:

| Status | Meaning |
|---|---|
| `BwrStatus.Gone` | The game process exited. Stop retrying |
| `BwrStatus.Failed` | The call was tried and failed for the reason in the message (a privilege difference, a window or panel not there yet, a menu screen that closed). Calling again may work once that changes |
| `BwrStatus.Unsupported` | This session, game or system cannot do it; calling again changes nothing (an in-game call on a session from `Open`) |
| `BwrStatus.NoDll` | The game runs no in-game DLL, or one of another build. Wait for `BwrCapabilities.Commands`, or put it in with `Attach` |

- `Dispose` closes a session once the calls running on other threads have returned; later calls throw `ObjectDisposedException`. For a call that may overlap `Dispose` on another thread, hold `session.SafeHandle` with `DangerousAddRef` around it.

### Starting a game and attaching

- `BwrSession.StartGame(new BwrGameStartOptions(executable) { ... })` starts a game with the in-game DLL loaded as it starts up. For a game of the other pointer width it takes that width's `bwrapi.dll` from the package's `runtimes` folder.
  - `Environment` adds variables for that game, such as per-instance BWAPI settings (`BWAPI_CONFIG_<SECTION>__<KEY>`).
  - `Flags = BwrStartFlags.OtherInstances` lets a game start while others from the same executable run.
- The DLL installs after `StartGame` returns: `BwrSession.OpenWithCommands(processId, timeout)` returns the session once it takes commands.
- For a running game, `BwrSession.Attach(processId, timeout)` (`timeout` null: 30 seconds, as in Python) puts the in-game DLL in and returns the session once it takes commands. `InjectDll` only loads it.
- `Stage()` says where the game is, and `Capabilities()` what this session can do.
- `BwrSession.Games()` lists the running StarCraft processes (process id, pointer width, whether the in-game DLL runs, window handle) without a session.
- `BwrSession.ConfigString(section, key)` and `ConfigInt(section, key, defaultValue)` read the BWAPI configuration of this process (the `BWAPI_CONFIG_<SECTION>__<KEY>` variable, else `bwapi.ini`). `InstanceNumber()` is BWAPI's instance number of this process (the first game is 1). `session.ConfigApply()` asks the in-game DLL to apply `bwapi.ini` to the game; it applies nothing on its own.

### Lobby, menus and web panels

- Requests: `LobbyCreate` (single player, LAN, or Battle.net host or join), `LobbySetSlot`, `LobbyMove`, `LobbyStart`, `LobbyCancel` and `MatchStart` (a match from a description of its players, without the lobby screens) return a `BwrRequest`. One runs at a time.
- `Poll`, `Wait` and `WaitAsync` give its `BwrOutcome`. `Wait` is one native call that cannot be cancelled; `WaitAsync` takes a `CancellationToken`.
  - `State` is `Ok` only once the effect shows in the game.
  - `Failed` (and `Unavailable`, `NotExecuted` for commands) come with the reason in `Message`.
  - `Expired` means the game has dropped the outcome (it keeps every request that has not ended, however many; an ended one stays while the session that posted it is open and no session read it, and once read or once that session closed, until more than 64 such outcomes are kept).
- `LobbyRead` shows the 8 player slots, then the 4 observer slots (`None` in a lobby without them), and the local player's slot. A network host opens and closes an observer slot with `LobbySetSlot`. `LobbyMove` moves a player between slots (the host any player, a joined player only itself).
- `MenuRead` lists the open menu screens and their controls, and `MenuEntry` reads an entry of a list or combo box. `MenuPress` and `MenuSelect` press a control and pick an entry (each returns a `BwrRequest`).
- `MenuHide(screen, id)` hides a control (id 0: the whole screen) on every open screen of that name, until `MenuHide(screen, id, hidden: false)` or the end of the session (`Capabilities()` has `Screen`).
- `PanelHtmlSet(panel, html)` puts HTML into a web panel's page each time the game serves it while the session is open, such as a tab on the settings screen (`OptionsPanel`); null takes it off (`Capabilities()` has `PanelHtml`; [A tab on the settings screen](https://github.com/moccohello/bwrapi/blob/main/docs/BUILDING-TOOLS.md#a-tab-on-the-settings-screen)).
- `PanelOpen(panel)` connects to a Battle.net web panel such as `GameCreatePanel`. `PanelSend(panel, endpoint, dataJson)` sends it a message as its own page does, `PanelNext(panel, timeout)` returns the game's next message as JSON `{"endpoint":...,"data":...}` (null when none came in time), and `PanelClose(panel)` closes the connection. A change holds only while its connection is open. The game answers only the newest connection to a panel, so opening one takes the panel from the screen's own page until the game loads it again.

### Commands

Commands need the in-game DLL; a session opened before the DLL went in sends them once it is in.

- Build a `BwrCommandBatch` with one method per command kind (`batch.Move(unitIds, x, y)`, `batch.PrintText("hello")`). It keeps copies of the unit ids and text.
- `Submit(batch)` queues them in order and returns their ids (`Submit(batch, ids)` writes them into your span). `Clear()` empties the batch for the next round.
- `ResultPoll(id)` or `ResultWait(id, timeout)` return the `BwrOutcome` of a command or request: `Pending` until the frame boundary runs the command, `Failed`, `Unavailable` or `NotExecuted` with the reason in `Message`, `Expired` for a command older than the last 1024.
- Selection and groups: `Select`, `SelectAdd` and `SelectRemove` take 1 to 12 unit ids. `GroupSet` and `GroupAdd` store or add the selection in a group, and `GroupSelect` recalls it as its number key does. An order with no unit ids then goes to the selected units. `BwrSource.Groups` reads every player's groups.

```csharp
BwrCommandBatch batch = new BwrCommandBatch()
    .Select([firstUnitId, secondUnitId])
    .GroupSet(1)
    .GroupSelect(1)
    .Move([], 640, 480)
    .PrintText("hello");
ulong[] ids = session.Submit(batch);
batch.Clear();
BwrOutcome result = session.ResultWait(ids[0], TimeSpan.FromSeconds(1));
if (result.State != BwrResultState.Ok)
    Console.WriteLine(result.Message);
```

- The session methods fill the `Size` of their structs. In a raw `BwrNative` call, set `Size` and pass the element size of `BwrCommand` yourself.
- Keys and mouse: `Key(key, BwrKeyAction.Press)` posts a keyboard message (a Windows virtual-key code) to the game's window from any process. `Mouse(x, y, action)` puts a mouse event at a game screen pixel (`WheelUp` and `WheelDown` turn the wheel) and needs the in-game DLL. Or `Shift`, `Control` and `Alt` into the action for modifier keys (`BwrKeyAction.Press | BwrKeyAction.Control`); with the in-game DLL the game sees exactly those.
- Files and saves (in-game DLL): `FileCopy(name, path)` copies a file out of the game's archives and `GameSave(name)` saves the running match; each returns a `BwrRequest`.
- `ReplayCommands(fromOffset, buffer, out nextOffset)` copies the commands of the match's replay stream into `buffer` (at least 1024 bytes) and returns the bytes written. Pass `nextOffset` as the next `fromOffset` to get each command once; 0 bytes with `nextOffset` 0 means a new match began. An entry is a little-endian packed `u32` game frame, `u8` player slot, `u8` length and the command bytes.

### Drawing, interface and input

These work on a session from `Open` (outside the game) as on one from `OpenSelf()`, once the game runs the in-game DLL (`Capabilities()` has `Screen`).

- `Draw` shows shapes and text on the game screen. With `resolution: BwrDrawResolution.Render` the game's renderer draws them at the resolution it renders in, with rounded and soft-edged shapes, installed fonts and `BwrShapeKind.Sprite` images. `RenderWait` waits for the game's next screen update.
- Images: `ImageSet(image, width, height, rgbaPixels)`, or `ImageShare(image, handle)` for another process's Direct3D 11 shared texture; `ImageState` says when one is ready. `ImageGame(image, BwrGameImage.Wireframe, id)` uses a picture of the game's own data.
- Fonts: `FontSet(font, BwrFontSource.System, family, pixelSize)` sets an installed font that a shape names in `BwrShape.Font`. `BwrFontSource.Game` takes a game font's faces (`GameFontRead(gameFont)` lists them), and `BwrFontSource.GameData` a font file of the game's data. `TextSize(text, shape, resolution)` measures a text.
- Interface: `UiHide(BwrPart.Hud | BwrPart.World)`, `TintSet` (a table of `BwrTint`, set with `SetMultiply` and `SetPlayerColor`), `CursorScale`, `CursorRead`, `WorldHeight(1)` to draw the world behind the console, and `UnexploredShade` to lighten the unexplored parts of the map. Past the HUD these need `BwrCapabilities.ScreenParts`.
- `FilterSet(BwrFilterKind.Tint, 0.5f, [1f, 0f, 0f, 1f])` shows a tint, scanlines or a vignette over the whole screen.
- Targets: a `BwrShape` with `Target`, `TargetId`, `Layer`, `Key`, `Duration` and `BackdropBlur` sits on a unit, console part, menu control or the minimap, is drawn among the game's layers, eases between lists and can be glass. `TargetRead(BwrShapeTarget.Unit, id)` reads a target's rectangle and `TargetUnwatch` with the same arguments ends that watch (`ScreenParts`).
- Input: `InputCapture`, `InputPoll` and `InputText` take the player's mouse and keyboard into a queue instead of the game.
- Events and sounds: `EventsSubscribe([BwrEventKind.UnitDestroy, BwrEventKind.UnderAttack])` and `EventsPoll(Span<BwrEvent>, out lost)` (`BwrCapabilities.Events`). `SoundSet`, `SoundPlay` and `SoundStop` play WAV files (`Sound`). `SoundRule` with `BwrEventKind.GameSound` mutes, rescales or replaces the game's own sounds in a game `StartGame` started (`GameSounds`).

### Without a session

- `BwrSession.DatRead(game, BwrSource.DatUpgrades | BwrSource.DatTech)` reads the `DatUnits` to `DatOrders` tables from a game install's data files (its executable or folder) into a lease. Icon numbers of upgrades and techs (`BwrDatUpgrades.Icon`, `BwrDatTech.Icon`) are known before any match. The values are the files' own, without the game's start-of-match change of the target acquisition range and `SetDat` changes, which `TryAcquire` in a match has.
- `BwrSession.PictureRead(gameExecutable, BwrGameImage.CommandIcon, ids, maxSide: 48)` copies the pixels of the game's own pictures out (`BwrGamePicture`).
- Neither needs a running game or the in-game DLL.

### Inside the game

- `BwrSession.OpenSelf()` opens the session of a module running inside the game. A .NET module is a NativeAOT library for an x64 game that `Inject` loads; see the InGameOverlay example.
- On such a session, `FrameCallbackSet`, `LoopCallbackSet`, `InputCallbackSet` and `RenderCallbackSet` register a function the game calls on its own thread (an `UnmanagedCallersOnly` method; the game waits until it returns).
- `TextSize` measures text in the game's own font (`BwrShape.Font` 0) there.
- On a session from `Open` these throw `BwrStatus.Unsupported`; `Capabilities()` says so beforehand (`Callbacks`).
- `ChatCapture` and `ChatNext` take the chat lines from either kind of session (`Chat`).
- `BwrSession.Inject(processId, module, exportName)` loads a module DLL into a running game.

## Documentation

- C ABI reference (functions, status codes, every source and column with its units): https://github.com/moccohello/bwrapi/blob/main/docs/C-ABI.md
- BWRAPI: https://github.com/moccohello/bwrapi
