# Moving from BWAPI 4.4 to BWRAPI

[한국어](PORTING.ko.md)

This guide is for people who ran BWAPI 4.4 bots on Brood War 1.16.1 and want the same bots on StarCraft: Remastered 1.23.10.

The BWAPI 4.4 API does not change, and your bot does not need a rebuild. What changes is how the bot gets into the game. There is no Chaoslauncher and no `BWAPI.dll` in `StarCraft.exe`. Instead, the [launcher](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md) puts the BWAPI server into the game, and your bot connects to it. Behavior that differs from BWAPI 4.4 is listed in [BWAPI compatibility](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.md).

The examples use the default Battle.net install folder, `C:\Program Files (x86)\Battle.net\StarCraft`. Use the path of your own install.

## Old names and what replaces them

| BWAPI 4.4 | BWRAPI |
|---|---|
| Chaoslauncher, the BWAPI Injector plugin, Injectory | `bwrapi-launcher run` (starts the game or attaches to a running one, puts the server in, starts the bot). By hand: `bwrapi-inject.exe` (in the BWAPI zip's `x64\` and `x86\`; in the Python package `bwrapi`, in `bwrapi\bin\x64` and `bwrapi\bin\x86` and on no `PATH`) |
| `BWAPI.dll` inside `StarCraft.exe` | The BWAPI server `bwrapi_bwapi.dll`, in a game that runs `bwrapi.dll`, through which the server reads the game. Use the `x64` or `x86` files for the game's bit width; the launcher picks them and puts both in itself |
| AIModule DLL in `bwapi-data\AI` | The same DLL, in any folder. An x86 game loads it at the start of a match, as BWAPI did; an x64 game runs it in the x86 loader ([Where the bot runs](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md#where-the-bot-runs)) |
| `AIModuleLoader.exe` of the BWAPI sources | `bwrapi-aimodule-loader.exe`, with the same command line plus `--pid` and `--check` |
| `ai`, `ai_dbg` keys of `bwapi.ini` | The same keys. `ai_dbg` is taken with `--debug` |
| `tournament` key, TournamentModule | The same key and DLL, beside an AIModule or a client program. An x64 game runs it in `bwrapi-tournament-loader.exe` |
| `BWAPIClient.lib`, client programs | The same library and programs. A client finds the server through `Local\bwapi_shared_memory_game_list` as before |
| `bwapi-data\bwapi.ini` | The same file, read by the server when it starts in the game: `bwapi-data\bwapi.ini` beside `StarCraft.exe`, or the file in `BWAPI_CONFIG_INI`. Every key: [the key tables](https://github.com/moccohello/bwrapi/blob/main/docs/BWAPI-INI.md), and [the keys only the server and the launcher read](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.md#bwapiini) |
| `bwapi-data\read`, `write` | The same relative paths, from the bot's working folder ([below](#3-put-your-bwapi-data-folder-in-place)) |
| Brood War 1.16.1, the `Starcraft\` folder | StarCraft: Remastered 1.23.10: `StarCraft\x86\StarCraft.exe` (x86, 32-bit) or `StarCraft\x86_64\StarCraft.exe` (x64, 64-bit) |
| The `maps` folder | `map =` in `bwapi.ini` is looked up beside `StarCraft.exe`, in the folder above it (where the game's `Maps` folder is) and in `Documents\StarCraft` |
| `Broodwar->getRevision()`, `isDebug()`, `BWAPI_getRevision()` | The server reports revision 5030 and a Release build; `BWAPI_getRevision()` is the revision of the `BWAPILIB` your bot linked (5030 for the zip's). Neither BWAPI 4.4 nor BWRAPI compares them. The only version check is the client version (10003) when a bot connects |

## What stays and what you change

| You have | Keep | Change |
|---|---|---|
| AIModule DLL built with the BWAPI 4.4 headers (Win32) | The DLL, its sources, its `bwapi-data` folder | Nothing to rebuild. Start it with the launcher instead of Chaoslauncher. A DLL built with BWAPI 4.1 to 4.3 headers must be rebuilt with the 4.4 ones |
| BWAPIClient program (`.exe`) | The program | Start the server first (`bwrapi-launcher run` without a bot, or with a `client` product), then the program |
| TournamentModule DLL | The DLL | Set `tournament` in `bwapi.ini`, or `tournament_module` with `entrypoint: "tournament"` or `"client"` in a products file |
| Chaoslauncher settings (plugins, W-MODE, game speed) | The `bwapi.ini` keys | W-MODE is `[window]`; `speed_override`, `sound` and the rest are in the key tables of [bwapi.ini](https://github.com/moccohello/bwrapi/blob/main/docs/BWAPI-INI.md) and [BWAPI compatibility](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.md#bwapiini). Other plugins have no replacement |
| A Starcraft folder with maps | The maps | Point `map =` at them, or pick them in the game's lobby |
| A 32-bit bot | The bot | Nothing: an x86 game loads it, and an x64 game runs it in the 32-bit loader. A 64-bit DLL cannot be used, as with BWAPI |

## Move an AIModule DLL

### 1. Install

Install 64-bit Python 3.11 or later, then `pip install bwrapi-bwapi`. This gives you `bwrapi-launcher` (the same as `python -m bwrapi_bwapi.launcher`).

Without Python, use `bwrapi-bwapi-windows.zip`: its [README.txt](https://github.com/moccohello/bwrapi/blob/main/bwapi/package/README.txt) runs the server and the loader by hand.

### 2. Check the files

Nothing is started:

```powershell
bwrapi-launcher doctor C:\Bots\MyBot\bwapi-data\AI\MyBot.dll
```

It says whether the DLL is a 32-bit DLL with `gameInit` and `newAIModule`, and whether the DLLs it needs are installed. If one is missing, it names it and what to install, usually the *Microsoft Visual C++ Redistributable (x86)*.

### 3. Put your `bwapi-data` folder in place

BWAPI kept everything in the Brood War folder: `bwapi-data\bwapi.ini`, `bwapi-data\AI\MyBot.dll`, `bwapi-data\read`, `bwapi-data\write`. The bot opens `read` and `write` by relative paths, so they must be in its working folder. You have two choices.

**A. Beside `StarCraft.exe`, as with BWAPI** (works for both bit widths). Copy your `bwapi-data` folder to `C:\Program Files (x86)\Battle.net\StarCraft\x86_64\` for the x64 game, or `...\StarCraft\x86\` for the x86 game. Each game reads its own folder. Then start the game with the launcher, which makes that folder the working folder:

```powershell
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
```

**B. In a folder of its own** (x64 game only), say `C:\Bots\MyBot\bwapi-data`. Give that folder to the loader with `--directory`:

```powershell
bwrapi-launcher run C:\Bots\MyBot\bwapi-data\AI\MyBot.dll --directory C:\Bots\MyBot
```

An x86 game runs the bot in the game's own working folder, so `--directory` does not apply there; use A. For `bwapi.ini` itself to come from `C:\Bots\MyBot`, set the environment variable `BWAPI_CONFIG_INI` to `C:\Bots\MyBot\bwapi-data\bwapi.ini`. The server reads the variable from the game's environment, so start the game with `--game` from the terminal where you set it.

The rules behind both choices: [Working folder](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md#working-folder).

### 4. Run

With choice A, the command above starts the game and the bot the `ai` key names. Relative `ai` paths (`ai = bwapi-data\AI\MyBot.dll`) count from the folder of `StarCraft.exe`. With `auto_menu` set in `bwapi.ini`, the game goes on to a match by itself, as with BWAPI.

To give a bot to a game that is already running, name the DLL. Add `--process-id <PID>` when several games run:

```powershell
bwrapi-launcher run C:\Bots\MyBot\bwapi-data\AI\MyBot.dll --directory C:\Bots\MyBot
```

In an x86 game, run this in the menus: the bot is loaded at the start of the next match.

`--debug` (the `ai_dbg` key), `--log`, `--multi-instance` and the other options are in the launcher guide's [options table](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md#commands-and-options), and its exit codes in [Exit codes](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.md#exit-codes).

### 5. Check the result

The launcher prints `[Phase]` lines, and in an x64 game what the bot writes to `cout`.

- x86 game: the server log (same file as below) shows `[bwapi44] working folder <folder>` when the match starts; a bot that cannot start shows `ERROR: Failed to load the AI Module` in the game.
- x64 game: the server log `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.log` shows `client connected`. The launcher prints the log paths after `[Injected]`; `auto_menu` and the relay write to `bwrapi.log` in the same folder.

A module the loader cannot use is named in a `[Warning]` line before any game is started, and the match is played without the bot ([codes below](#when-it-does-not-start)). Other problems: [Troubleshooting](https://github.com/moccohello/bwrapi/blob/main/docs/TROUBLESHOOTING.md).

## Move a client program

1. Start the game and the server with no bot. Either use a `bwapi.ini` without an `ai` key:
   ```powershell
   bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
   ```
   or a products file with `{"product_id": "client", "entrypoint": "client"}`:
   ```powershell
   bwrapi-launcher --config products.json run client --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
   ```
2. Start your program as before. It connects with `BWAPIClient.connect()`. A program built with BWAPI 4.1 to 4.3 headers must be rebuilt with the 4.4 ones.

## Move a TournamentModule

1. Put both DLLs in place and set `ai` and `tournament` in `bwapi.ini` (or `entrypoint: "tournament"`, `module` and `tournament_module` in a products file).
2. Run `bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"`. For an x64 game the launcher runs `bwrapi-tournament-loader.exe <bot.dll> <tournament.dll>`.

With a client program as the bot, set only `tournament` in `bwapi.ini` (or `entrypoint: "client"` and `tournament_module` in a products file), run the launcher, then start the program. An x86 game loads the TournamentModule itself; for an x64 game the launcher runs `bwrapi-tournament-loader.exe --pid <game>`, the referee, which loads the TournamentModule the server names at each match start. It may also start during a match, which nothing judges until it connects; it then loads the TournamentModule on the next frame.

### Build a TournamentModule

A TournamentModule is an x86 DLL built with the BWAPI 4.4 headers and `BWAPILIB`, like an AIModule. The game or the tournament loader loads it next to the AIModule or the client and calls three exports, all `extern "C"` and all required:

```cpp
extern "C" __declspec(dllexport) void gameInit(BWAPI::Game* game) { BWAPI::BroodwarPtr = game; }
extern "C" __declspec(dllexport) BWAPI::AIModule* newTournamentAI() { return new MyTournamentAI(); }
extern "C" __declspec(dllexport) BWAPI::TournamentModule* newTournamentModule() { return new MyTournamentModule(); }
```

`newTournamentAI` returns an `AIModule` that runs beside the bot and sees the same events. `newTournamentModule` returns the `TournamentModule`, which decides in `onAction` which of the bot's actions are allowed. In a products file, set `tournament_module` to this DLL, with `entrypoint` `tournament` and `module` the bot's AIModule DLL, or with `entrypoint` `client`.

## Build a bot with the headers and libraries of the zip

`bwrapi-bwapi-windows.zip` has a `bwapi\` folder with the BWAPI 4.4 headers, `BWAPILIB.lib`, `BWAPIClient.lib`, `bwapi.props` and the official examples, so a bot builds without fetching BWAPI.

You need Visual Studio with the C++ desktop workload. The libraries are built with the Visual Studio of the release build; link them with the same or a newer toolset, or rebuild them first (step 5).

1. Unzip it. Open a *Developer Command Prompt for VS* in the unzipped folder.
2. Build the official example module as a Win32 Release DLL:
   ```bat
   msbuild bwapi\examples\ExampleAIModule\ExampleAIModule.vcxproj /p:Configuration=Release /p:Platform=Win32
   ```
   The DLL is `bwapi\examples\ExampleAIModule\Release\ExampleAIModule.dll`. For a client program, build `bwapi\examples\ExampleAIClient\ExampleAIClient.vcxproj` the same way.
3. Run the module: `bwrapi-launcher run bwapi\examples\ExampleAIModule\Release\ExampleAIModule.dll` with a game running, or add `--game`.
4. To start a project of your own, make a folder with these four files; they are the whole bot, a module that sends its idle workers to mine every 24 frames. `MyBot.h`:
   ```cpp
   #pragma once
   #include <BWAPI.h>

   class MyBot : public BWAPI::AIModule {
   public:
     void onStart() override;
     void onFrame() override;
   };
   ```
   `MyBot.cpp`:
   ```cpp
   #include "MyBot.h"

   using namespace BWAPI;

   void MyBot::onStart() {
     Broodwar->printf("MyBot started on %s", Broodwar->mapName().c_str());
   }

   void MyBot::onFrame() {
     if (Broodwar->getFrameCount() % 24 != 0 || !Broodwar->self()) return;
     for (auto& unit : Broodwar->self()->getUnits()) {
       if (!unit->getType().isWorker() || !unit->isIdle() || !unit->isCompleted()) continue;
       Unit mineral = unit->getClosestUnit(Filter::IsMineralField);
       if (mineral) unit->gather(mineral);
     }
   }
   ```
   `Dll.cpp` holds the three things the game or the loader looks for in every module (the same lines as the official `ExampleAIModule`):
   ```cpp
   #include <BWAPI.h>
   #include <Windows.h>
   #include "MyBot.h"

   extern "C" __declspec(dllexport) void gameInit(BWAPI::Game* game) { BWAPI::BroodwarPtr = game; }
   BOOL APIENTRY DllMain(HANDLE, DWORD, LPVOID) { return TRUE; }
   extern "C" __declspec(dllexport) BWAPI::AIModule* newAIModule() { return new MyBot(); }
   ```
   `CMakeLists.txt` sets what the libraries need: the 32-bit build, the `/MD` runtime, `NOMINMAX` (the BWAPI headers clash with the `min` and `max` macros of `Windows.h` without it) and `BWAPILIB.lib`:
   ```cmake
   cmake_minimum_required(VERSION 3.20)
   project(MyBot CXX)
   set(BWAPI_DIR "" CACHE PATH "the bwapi folder of the unzipped bwrapi-bwapi-windows.zip")
   set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")
   add_library(MyBot SHARED Dll.cpp MyBot.cpp)
   target_include_directories(MyBot PRIVATE ${BWAPI_DIR}/include)
   target_compile_definitions(MyBot PRIVATE NOMINMAX)
   target_link_libraries(MyBot PRIVATE ${BWAPI_DIR}/lib/Release/BWAPILIB.lib)   # BWAPIClient.lib too for a client program
   ```
   In a *Developer Command Prompt for VS* (it has `cmake`), in that folder:
   ```bat
   cmake -S . -B build -A Win32 -DBWAPI_DIR=C:\path\to\bwrapi-bwapi-windows\bwapi
   cmake --build build --config Release
   bwrapi-launcher run build\Release\MyBot.dll
   ```
   For a Visual Studio project of your own instead of CMake:
   - Choose the Release | Win32 configuration.
   - Add `bwapi\bwapi.props` (View > Other Windows > Property Manager > Add Existing Property Sheet). The sheet adds `BWAPILIB.lib`; a client program also adds `BWAPIClient.lib` to its link inputs.
   - Keep *Runtime Library* at *Multi-threaded DLL* (`/MD`). The libraries are Release libraries for that runtime: Debug (`/MDd`) and the static runtime (`/MT`) stop with link error LNK2038 (`RuntimeLibrary` mismatch).
5. The libraries are built without whole program optimization. A linker must be at least as new as the compiler that made the objects, so an older Visual Studio may refuse them. The sources of both libraries are in `bwapi\` (`BWAPILIB`, `BWAPIClient`, `Shared`); `bwapi\README.txt` has the two `msbuild` lines that rebuild them with the toolset you have.

The bot DLL needs the Visual C++ runtime of the Visual Studio that built it (*Microsoft Visual C++ Redistributable (x86)*). The server and the loader need none. When the runtime is missing, `doctor` and `run` name it before the game starts.

## When it does not start

`run` and `doctor` first run the loader with `--check` on the module DLLs, before any game is started. For a module the loader cannot use, `doctor` prints the loader's message as a `[FAIL]` line and returns 2 (with `--json`, the loader's code is `checks[].exit_code`). `run` prints it as a `[Warning]` line (with `--json`, a `Warning` event with the loader's code as `exit_code`) and goes on, as BWAPI goes on with a module it cannot load: an x86 game shows `ERROR: Failed to load the AI Module` at the match start and plays without the bot, and for an x64 game the loader shows the same line in the game and goes on with the dummy module, its full message in the loader's output. A running loader ends with a code below only for 16 and 17, and the tournament loader also for a TournamentModule it cannot use; the launcher prints a failed loader's message after `[Failed]` and returns its code. The message starts with `bwrapi-loader error <code>:`.

| Code | Meaning | What to do |
|---|---|---|
| 2 | The command line is wrong | The message names the option; `--help` lists them |
| 11 | The module file was not found | Fix the path (a relative `ai =` is read from the folder of `StarCraft.exe`) |
| 12 | Not a 32-bit DLL (a 64-bit DLL, an EXE or another file), or a DLL the module needs has the other bit width | Build the bot and the DLLs it needs for Win32 (x86), as a DLL |
| 13 | `gameInit` or `newAIModule` (tournament: also `newTournamentAI`, `newTournamentModule`) not exported | Declare them `extern "C" __declspec(dllexport)` as `Dll.cpp` of the ExampleAIModule does |
| 14 | A DLL the module needs is missing | Install what the message names, or put the DLL beside the module, beside the loader, in the working folder or in a folder of `PATH` |
| 15 | The module could not be loaded for another reason | The message gives the Windows error; often a `DllMain` that returned FALSE |
| 16 | The game with the server is not running (with `--pid`) | Start the game; the launcher passes its PID itself |
| 17 | The server and the client library have different client versions, or the server and the loader come from different releases | Rebuild the bot with the BWAPI 4.4 headers; use the server and the loader of one release |

The loader can be run by hand: `bwrapi-aimodule-loader.exe <bot.dll> [--pid <PID>] [--check]`. `--check` only looks at the files and exits with the code above.
