# FAQ

[한국어](FAQ.ko.md)

Short answers, with the page that has the details, for programs on the C ABI (the core packages `bwrapi`, `bwrapi-windows.zip` and `BwrApi.Client`) and for BWAPI 4.4 bots (the package `bwrapi-bwapi`). Messages and fixes for things that fail are in [Troubleshooting](TROUBLESHOOTING.md).

Contents: [Is this the official BWAPI?](#is-this-the-official-bwapi) · [Does it support Brood War 1.16.1, Linux or Wine?](#does-it-support-brood-war-1161-linux-or-wine) · [What happens when the game is patched?](#what-happens-when-the-game-is-patched) · [Does it work on Battle.net?](#does-it-work-on-battlenet) · [Does my bot need to be 32-bit or 64-bit?](#does-my-bot-need-to-be-32-bit-or-64-bit) · [My bot or the game is slow](#my-bot-or-the-game-is-slow) · [Can a bot run in a replay?](#can-a-bot-run-in-a-replay) · [Can I run several games or bots at once?](#can-i-run-several-games-or-bots-at-once) · [Why does a bot behave differently when BWRAPI started the game?](#why-does-a-bot-behave-differently-when-bwrapi-started-the-game) · [Why does a game sound rule fail with `BWR_UNSUPPORTED` in a game I attached to?](#why-does-a-game-sound-rule-fail-with-bwr_unsupported-in-a-game-i-attached-to) · [Why does the x86 game end in a very long fast match?](#why-does-the-x86-game-end-in-a-very-long-fast-match)

## Is this the official BWAPI?

No. BWRAPI is its own project, with its own repository. Its BWAPI part, the package `bwrapi-bwapi` ([bwapi/README.md](../bwapi/README.md)), reuses the official BWAPI 4.4 headers, client library and sources (at a pinned commit; see [THIRD_PARTY_NOTICES.md](../bwapi/THIRD_PARTY_NOTICES.md)): a bot built for BWAPI 4.4 connects to BWRAPI's server over the official shared memory and pipe protocol, and the server fills the official `GameData`. What a bot sees follows BWAPI 4.4, and the remaining differences are listed in [BWAPI compatibility](../bwapi/docs/BWAPI-COMPATIBILITY.md). BWRAPI is not made or endorsed by Blizzard Entertainment ([README, Notice](../README.md#notice)).

## Does it support Brood War 1.16.1, Linux or Wine?

No to all three. BWRAPI supports StarCraft: Remastered 1.23.10.13515, the x64 and the x86 game, and nothing else. Bots built with the BWAPI 4.4 headers run unchanged; a bot built with BWAPI 4.1 to 4.3 headers must be rebuilt with the 4.4 ones ([Moving from BWAPI 4.4](../bwapi/docs/PORTING.md#what-stays-and-what-you-change)).

Connecting to a game works on Windows only, and BWRAPI supports Windows 10 and 11, 64-bit. The `[config] shared_memory` key of `bwapi.ini` works as in BWAPI: `OFF` keeps the `GameData` inside the game process, with no shared memory, game table or pipe, so of the BWAPI bots only an AI module inside an x86 game runs ([key](../bwapi/docs/BWAPI-COMPATIBILITY.md#config)). The pure Python parts of `bwrapi-bwapi` import on other systems, and on Linux the repository's `cargo xtask build` and `test` run the Rust and Python parts only ([CONTRIBUTING.md](../CONTRIBUTING.md#build-and-test)).

## What happens when the game is patched?

BWRAPI recognizes a game by the image size and the build time of its main module, and refuses every other build with `BWR_UNSUPPORTED_BUILD`; the message names the build it found and the builds it supports. Nothing in BWRAPI lets it read an unknown build. A BWRAPI release that adds the new build supports it; adding one means giving it a `Layout` ([Architecture, Supported game builds](ARCHITECTURE.md#supported-game-builds)). When you open an issue about a new build, include the whole message ([Issues](../README.md#issues-and-contributing)).

## Does it work on Battle.net?

BWRAPI can host a Battle.net game and join a listed one through the lobby calls of the C ABI and `auto_menu = BATTLE_NET`, and a bot or tool can run in the match; `Game::isBattleNet()` is true in such a game ([Battle.net](../bwapi/docs/BWAPI-COMPATIBILITY.md#battlenet)). Hosting a game and joining a listed public one (a private one with its password) is all BWRAPI drives on Battle.net; no other screen is driven ([README, Known limitations](../README.md#known-limitations)).

## Does my bot need to be 32-bit or 64-bit?

- A C++ AIModule DLL or client program is a 32-bit (Win32) program built with the BWAPI 4.4 headers, as for BWAPI. An x86 game loads the DLL itself; an x64 game runs it in a 32-bit loader process. Both work ([Where the bot runs](../bwapi/docs/LAUNCHER.md#where-the-bot-runs)).
- A Python bot needs 64-bit Python 3.11 or later; a 32-bit Python is refused with an error that says so. The 64-bit Python reads and starts x86 and x64 games alike.
- A C ABI program can be x64 or x86. An x64 program reads x64 and x86 games, an x86 program only x86 games ([Building tools](BUILDING-TOOLS.md#choose-an-interface)).
- A .NET program is net10.0 in an x64 or x86 process ([`BwrApi.Client`](../dotnet/BwrApi.Client/README.md)).

## My bot or the game is slow

In sync mode, the default, the game waits for the bot every frame, as in BWAPI, so a slow `onFrame` slows the game. Make `onFrame` faster, or use `--mode async`, where the game does not wait and the bot's commands run on the first frame after it answers ([Troubleshooting](TROUBLESHOOTING.md#the-game-runs-slowly-with-a-bot), [Async mode](../bwapi/docs/BWAPI-COMPATIBILITY.md#async-mode)). A minimized game window stops the game altogether ([Troubleshooting](TROUBLESHOOTING.md#minimizing-the-game-stops-everything)).

## Can a bot run in a replay?

Yes. A BWAPI bot sees a replay as BWAPI shows it (`Broodwar.isReplay()`, and no `self()`). The C ABI flags its frames `BWR_FRAME_FLAG_REPLAY` and gives `local_player` 255, and `bwr_replay_commands` lists the commands the replay holds. With `auto_menu`, the `map` key may name a replay file ([`map`](BWAPI-INI.md#auto_menu)). The tools that read replays: [Building tools](BUILDING-TOOLS.md#four-kinds-of-tool).

## Can I run several games or bots at once?

Yes.

- **Several games**: start each with `bwrapi-launcher run ... --game <StarCraft.exe> --multi-instance`, or from a program with `bwr_start` and `BWR_START_FLAG_OTHER_INSTANCES` (Python `start_game(..., other_instances=True)`). Without that, a second game ends at once, so both refuse to start it ([Troubleshooting](TROUBLESHOOTING.md#the-game-closes-as-soon-as-it-starts)). Each game can get its own `bwapi.ini` settings through `BWAPI_CONFIG_<SECTION>__<KEY>` variables of its `environment` ([Several games](BWAPI-INI.md#several-games), [Building tools](BUILDING-TOOLS.md#four-kinds-of-tool)).
- **Bot against bot**: one game hosts a LAN lobby and the other joins, and each runs its own bot. `Game::getInstanceNumber()` tells them apart; with several games running, name the one to use with `--process-id <PID>`.
- **One bot per server**: a BWAPI server takes one bot at a time. A second bot waits until the first one disconnects, or runs on another game ([Troubleshooting](TROUBLESHOOTING.md#the-server-already-has-a-client)).
- **C ABI programs**: several sessions can read the same game, and any number of them send commands, each on a command lane of its own ([Architecture, Submitting and results](ARCHITECTURE.md#submitting-and-results)).

## Why does a bot behave differently when BWRAPI started the game?

A game that BWRAPI started (`bwrapi-launcher run --game`, `bwr_start`) has `bwrapi.dll` in it before the game's own code runs. This lets BWRAPI place *code patches*, in an x64 or an x86 game. They call the bot on every step of the match loop (also while a match or replay is paused, and in an ended replay) and before the game leaves a match. A game BWRAPI attached to has none: `onFrame` while paused follows the in-game DLL's loop passes, and `onEnd` of a match left early comes after the game has left it. The table is in [BWAPI bots, What works where](../bwapi/README.md#what-works-where); the exact rules are in [Frames that do not advance](../bwapi/docs/BWAPI-COMPATIBILITY.md#frames-that-do-not-advance).

A program can ask a game which of the two it is: `BWR_CAP_EVERY_FRAME` in `bwr_capabilities` is set when the game has the code patches. The full list of differences: [Building tools, Started or attached](BUILDING-TOOLS.md#started-or-attached).

## Why does a game sound rule fail with `BWR_UNSUPPORTED` in a game I attached to?

`bwr_sound_rule` and the `BWR_EVENT_GAME_SOUND` event need `BWR_CAP_GAME_SOUNDS`. The in-game DLL detours the game's sound play function when it installs, but only where the game's code takes patches: in a game BWRAPI started (`bwr_start`, `bwrapi-launcher run --game`), not in one it attached to later. Playing your own sounds (`bwr_sound_set`, `bwr_sound_play`) and the other events work in both. See [Building tools](BUILDING-TOOLS.md#events-and-sounds).

## Why does the x86 game end in a very long fast match?

It runs out of memory when one match grows very long. Use the x64 game for long fast runs: [Troubleshooting](TROUBLESHOOTING.md#the-x86-game-ends-in-a-very-long-fast-match) has the limit and the fix.
