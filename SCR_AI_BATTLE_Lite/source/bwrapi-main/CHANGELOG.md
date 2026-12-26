# Changelog

User-visible changes by version. The version rule (package version and C ABI `major.minor`) is in [README.md](README.md#versions).

## Unreleased

Fixes:

- While a BWAPI client or module controls the local player, Remastered's in-game APM display is synchronized with `getAPM(false)`. This removes the speed-dependent mismatch and the unbounded APM spike at `/speed` values with a short or zero frame delay.
- `setLocalSpeed` and `/speed` now change only the local frame-delay tables, as official BWAPI does, without recomputing the game's cached network turn lengths. A bot changing its local speed in a LAN match no longer makes the other game expect a different turn cadence and drop.

## 1.0.1

Fixes, with C ABI 1.0 unchanged:

- A live match that the game puts back a few frames, as rollback netcode does, goes on as the same match: its events, chat, repair and refund totals do not start over. A match put back more than 24 frames, any replay put back, a restart and a loaded save are still new matches ([Architecture](docs/ARCHITECTURE.md)).

## 1.0.0

First public release, with C ABI 1.0. Supports StarCraft: Remastered 1.23.10.13515, the x64 and x86 games, on 64-bit Windows 10 and 11.

Packages:

- Core: the Python wheel `bwrapi` (`bwrapi.native`), the C/C++ zip `bwrapi-windows.zip` and the NuGet package `BwrApi.Client` ([Install](README.md#install)).
- BWAPI 4.4 bots: the Python wheel `bwrapi-bwapi` (with `bwrapi-run` and `bwrapi-launcher`) and `bwrapi-bwapi-windows.zip` ([bwapi/README.md](bwapi/README.md#install)).

What it does:

- Reads the game state as column tables, from any process and with nothing injected ([Quick start](README.md#quick-start)).
- Sends commands and returns their results, the selection and control groups included ([Building tools](docs/BUILDING-TOOLS.md#what-the-c-abi-covers)).
- Starts games (several side by side), puts the in-game DLL into a running game, and reports what a session can do ([What this session can do](docs/BUILDING-TOOLS.md#what-this-session-can-do)).
- Drives the menus and the single player, LAN and Battle.net lobbies, and reads the result of a finished match ([From start to result](docs/BUILDING-TOOLS.md#from-start-to-result)).
- Starts a network match without the lobby, from one description sent to every game ([Starting a match without the lobby](docs/BUILDING-TOOLS.md#starting-a-match-without-the-lobby)).
- Plays network matches through a relay server you write, and joins LAN games across networks through it ([Playing through your own server](docs/BUILDING-TOOLS.md#playing-through-your-own-server), [LAN tunnel](docs/BUILDING-TOOLS.md#joining-lan-games-across-networks)).
- Draws on the game screen from your own program or an in-game module: shapes, images, text in installed or game fonts, shapes that follow units, motion and glass ([Drawing and input](docs/BUILDING-TOOLS.md#drawing-and-input)).
- Hides or tints the game's own interface, takes the player's mouse and keyboard, and captures chat ([Drawing and input](docs/BUILDING-TOOLS.md#drawing-and-input)).
- Gives the match's events in order, plays your own sounds and mutes or replaces the game's ([Events and sounds](docs/BUILDING-TOOLS.md#events-and-sounds)).
- Adds a tab of your tool to the game's settings screen ([A tab on the settings screen](docs/BUILDING-TOOLS.md#a-tab-on-the-settings-screen)).
- Reads replays and observer slots, and the game's own data (DAT tables and pictures) with no running game ([Four kinds of tool](docs/BUILDING-TOOLS.md#four-kinds-of-tool)).
- Applies the official `bwapi.ini` keys for menus, speed, seed, replay saving and window ([bwapi.ini](docs/BWAPI-INI.md)).
- Runs BWAPI 4.4 bots unchanged: AIModule DLLs, client programs, TournamentModules, and Python bots ([bwapi/README.md](bwapi/README.md)).
