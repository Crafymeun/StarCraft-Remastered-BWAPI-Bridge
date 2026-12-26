BWRAPI BWAPI for Windows - BWAPI 4.4 zip

BWRAPI runs BWAPI 4.4 bots on StarCraft: Remastered 1.23.10.13515, x64 and
x86 games. Other builds of the game are refused. The BWAPI server
(bwrapi_bwapi.dll) runs inside the game, so existing BWAPI 4.4 bots (AIModule
DLLs and client programs) need no rebuild. PORTING.md has the steps for
moving a bot, a client program or a tournament setup over from BWAPI 4.4.
The server reads the game through the C ABI of bwrapi.dll, which this zip
carries too; the C ABI itself (header, import library, examples) is in
bwrapi-windows.zip.

BWRAPI is an unofficial project, not made or endorsed by Blizzard
Entertainment. Project home: https://github.com/moccohello/bwrapi

Contents
  x64\, x86\           One folder per bit width. Use the folder that matches
                       the game.
    bwrapi_bwapi.dll   The BWAPI server. Keep it beside bwrapi.dll.
    bwrapi.dll         The in-game DLL the server reads the game through.
    bwrapi-inject.exe  Loads a DLL of its folder into a game of the same width.
  x86\bwrapi-aimodule-loader.exe    Runs an AIModule DLL as a client of the
                                    server (needed for an x64 game).
  x86\bwrapi-tournament-loader.exe  The same for an AIModule plus a
                                    TournamentModule, or a TournamentModule
                                    beside a client program.
  bwapi\               What builds a BWAPI 4.4 bot or client program: the BWAPI
                       headers, BWAPILIB.lib and BWAPIClient.lib (Win32 Release,
                       built with the Visual Studio of the release build; link
                       them with the same or a newer toolset, or rebuild them),
                       bwapi.props, the official
                       ExampleAIModule, ExampleAIClient and
                       ExampleTournamentModule with a project file each, and
                       the library sources. bwapi\README.txt tells how to
                       build them.
  PORTING.md           Moving from BWAPI 4.4: old names, steps, exit codes.
  LICENSE              MIT.
  THIRD_PARTY_NOTICES-BWAPI.md  BWAPI 4.4 (LGPL-3.0-only) source location and what
                       the LGPL asks of a bot you distribute.
  THIRD_PARTY_NOTICES.md  The Rust components in bwrapi.dll and
                       bwrapi-inject.exe.
  LICENSE-LGPL-3.0.txt, LICENSE-GPL-3.0.txt
                       The LGPL-3.0 of BWAPI and the GPL-3.0 it builds on.

Running BWAPI 4.4 bots without Python
  With Python, "pip install bwrapi-bwapi" and "bwrapi-launcher run C:\Bots\bot.dll"
  do all of this in one step.
1. Start StarCraft: Remastered from Battle.net, or run StarCraft.exe -launch
   yourself (Troubleshooting, "The game closes as soon as it starts", says
   why). Run your commands at the same privilege level as the game (both
   as administrator, or both not).
2. Inject the server into the game, from the folder that matches the game
   (x64\ for an x64 game, x86\ for an x86 game):
     bwrapi-inject <game PID> <that folder>\bwrapi_bwapi.dll bwrapi_bwapi_callwndproc
   or, from a program, with the bwrapi.dll of your program's width:
     bwr_inject(<game PID>, "<that folder>\bwrapi_bwapi.dll", "bwrapi_bwapi_callwndproc")
   The path is UTF-8. bwrapi.dll from the same folder is injected first when
   the game does not run it yet. If the game and the program have different
   widths, the bwrapi-inject.exe in that folder does the injection. The
   failure reason is bwr_last_error(NULL). Injecting the same file again
   does not load a second copy.
3. Connect the bot.
   - AIModule DLL, x64 game: x86\bwrapi-aimodule-loader.exe C:\Bots\bot.dll
     If the bot uses bwapi-data\read and bwapi-data\write, run the loader
     from the folder that holds that bwapi-data.
   - AIModule DLL, x86 game: set "ai = C:\Bots\bot.dll" under [ai] in
     bwapi-data\bwapi.ini beside StarCraft.exe, as with BWAPI. The game loads
     the bot at the start of the next match, in the game's working folder.
     The loader above works for an x86 game too.
   - TournamentModule: x86\bwrapi-tournament-loader.exe <bot.dll> <tournament.dll>
   - TournamentModule beside a client program: set "tournament = <dll>" under
     [ai] in bwapi.ini. An x86 game loads it itself; for an x64 game start
     x86\bwrapi-tournament-loader.exe --pid <game process id> (no module).
     It loads the DLL the server names at each match start; started during
     a match, it loads it on the next frame.
   - With several games running, a loader without --pid connects to the first
     game in the shared game list that has no client yet, which may not be
     the one you meant: give --pid <game process id>.
   - Both loaders take --pid <game process id> (connect to the server of that
     game only) and --check (look at the DLLs without connecting: that they
     are 32-bit DLLs with the exports a module needs, and that the DLLs they
     need are installed; then exit).
   - An AI module a loader cannot load gets the dummy module, as in BWAPI:
     the game shows the error and the loader writes "bwrapi-loader error
     <code>: <message>" (a missing DLL is named, often the Visual C++
     Redistributable (x86) to install). --check ends with that code. The
     codes are in the table in PORTING.md, "When it does not start", and in
     the output of --help. The loaders themselves need no runtime.
   - BWAPI 4.4 client program: just run it. It finds the server through the
     standard shared memory (Local\bwapi_shared_memory_game_list) and takes
     the first game that has no client yet; with several games running, start
     the clients one at a time.
4. The mode file %LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.mode holds
   "sync" or "async". The server reads it when a client connects. By
   default the game waits for the bot, as in BWAPI. With async, clients
   that connect after that are served without the game waiting for them.
   A loader tells the server itself that it runs an AI module, which then
   gets the player values (alliances, races, player types, start
   locations) as they are each frame, as BWAPI gives a module; a BWAPI
   client program gets the values of the match start.

The server log is bwrapi_bwapi.log in the same folder,
%LOCALAPPDATA%\BWRAPI\<game PID>\. A connected bot shows as
"[bwapi44] client connected". bwrapi.log there is the log of bwrapi.dll:
code patches, auto_menu, the relay. Nothing is written beside the DLLs.
The server DLL stays loaded and locked until the game exits; close the game
to replace it.

More
  README:          https://github.com/moccohello/bwrapi/blob/main/bwapi/README.md
  Troubleshooting: https://github.com/moccohello/bwrapi/blob/main/docs/TROUBLESHOOTING.md
  Differences from BWAPI 4.4:
                   https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.md
