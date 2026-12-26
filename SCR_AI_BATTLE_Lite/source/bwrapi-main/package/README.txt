BWRAPI for Windows - C/C++ zip

BWRAPI reads StarCraft: Remastered 1.23.10.13515, x64 and x86 games, through
a C ABI. Other builds of the game are refused with BWR_UNSUPPORTED_BUILD.
The C ABI 1.0 (bwrapi.dll, bwrapi.h) reads the game state as column tables,
sends commands and gets their results, draws on the game screen (also from a
program outside the game when the game runs the in-game DLL), takes the player's
mouse and keyboard input and captures chat. Reading also works from another
process without injecting anything.
BWAPI 4.4 bots run with the separate zip bwrapi-bwapi-windows.zip.

BWRAPI is an unofficial project, not made or endorsed by Blizzard
Entertainment. Project home: https://github.com/moccohello/bwrapi

Contents
  x64\, x86\           One folder per bit width. Use the folder that matches
                       your program (or, to inject, the game).
    bwrapi.dll         The C ABI 1.0 library. Loaded into the game, it is the
                       in-game DLL that runs commands.
    bwrapi.lib         Import library for linking bwrapi.dll with MSVC.
    bwrapi-inject.exe  Loads a DLL into a game of the same width.
  include\bwrapi.h     C ABI 1.0 header.
  C-ABI.md             C ABI 1.0 reference: functions, status codes, sources,
                       columns and commands.
  examples\            C examples: read_units.c, submit_move.c, in_game_module.c,
                       overlay_pan.c, hide_interface.c, screen_filter.c,
                       sharp_overlay.c, outside_panel.c, unit_alerts.c. The top
                       of each file says how to build and run it.
  LICENSE              MIT.
  THIRD_PARTY_NOTICES.md  The Rust components in bwrapi.dll and
                       bwrapi-inject.exe.

Using the C ABI from C/C++
  Add include\ to the include path, link x64\bwrapi.lib or x86\bwrapi.lib
  (the width of your program) and ship the matching bwrapi.dll beside your
  program. An x64 program reads x64 and x86 games; an x86 program reads only
  x86 games. From a Developer Command Prompt for VS in this folder (x64 Native
  Tools for x64, x86 Native Tools for x86):
    cl /I include examples\read_units.c x64\bwrapi.lib
    copy x64\bwrapi.dll .
    read_units <game PID>
  The game's PID is in the Details tab of Task Manager.
  - bwr_open(pid, &session) reads a running game. Without the in-game DLL
    it reads the game's memory from your process; with it, it copies the
    frames the game publishes. The tables are the same either way.
  - Commands (bwr_submit, bwr_result_poll) need the in-game DLL. Inject
    bwrapi.dll alone:
      x64\bwrapi-inject <game PID> <this folder>\x64\bwrapi.dll
    (x86\ for an x86 game). A session you opened before that sends commands
    once the DLL is in, and a command needs no acquired frame first.
  - bwr_start starts a game with bwrapi.dll loaded from its first moments
    (BwrStartOptions: arguments, working folder, extra environment variables
    for that game, and a flag that lets several games of one executable run
    side by side). bwr_capabilities tells what the session can do now (commands,
    drawing, chat, the game's code patches, the relay, the LAN tunnel), bwr_stage
    where the game is, and bwr_acquire_last reads the last frame of the match
    that ended last, so its result stays readable after the match.
  - A command or a request ends in a result: bwr_result_poll or bwr_result_wait,
    and bwr_result_message for the reason when it did not end OK.
  - A struct with a size field takes your own sizeof in it before the call,
    for input and output alike: BwrStage stage = { sizeof stage };
  - Drawing (bwr_draw) works on a bwr_open session of your own program once
    the game runs the in-game DLL (inject bwrapi.dll as above). Chat capture
    (bwr_chat_capture, bwr_chat_next) and the callbacks need a session from
    bwr_open_self in a module DLL running inside the game, loaded with
    bwr_inject or bwrapi-inject <pid> <module.dll> <export>.
    examples\in_game_module.c is such a module: it draws the frame number and
    a box and sends a chat line. From a Developer Command Prompt for VS in
    this folder (x86\ for an x86 game):
      cl /LD /I include examples\in_game_module.c /Fex64\in_game_module.dll /link x64\bwrapi.lib user32.lib
      x64\bwrapi-inject <game PID> <this folder>\x64\in_game_module.dll in_game_module_callwndproc
    Keep the module beside bwrapi.dll; bwrapi-inject loads bwrapi.dll first
    when the game does not run it yet.
  - The message of a failed call is bwr_last_error. On another build of the
    game, bwr_open returns BWR_UNSUPPORTED_BUILD and the message names the
    build found and the builds supported.
  - Reference (functions, status codes, sources, columns, commands): C-ABI.md
    in this folder, also at
    https://github.com/moccohello/bwrapi/blob/main/docs/C-ABI.md

More
  README:          https://github.com/moccohello/bwrapi
  Troubleshooting: https://github.com/moccohello/bwrapi/blob/main/docs/TROUBLESHOOTING.md
