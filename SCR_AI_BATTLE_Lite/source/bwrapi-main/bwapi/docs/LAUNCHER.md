# Launcher

[한국어](LAUNCHER.ko.md)

The launcher puts the BWAPI server (`bwrapi_bwapi.dll`) into StarCraft: Remastered and starts your BWAPI 4.4 bot: an AIModule DLL, a client program or a TournamentModule. It comes with the Python package `bwrapi-bwapi` (`pip install bwrapi-bwapi`).

Run it as `bwrapi-launcher` or `python -m bwrapi_bwapi.launcher`; both are the same program. `bwrapi-launcher --help` lists the options and `--version` prints the version of `bwrapi-bwapi`.

```powershell
bwrapi-launcher doctor C:\Bots\MyBot.dll    # check the bot and list the running games
bwrapi-launcher run C:\Bots\MyBot.dll       # put the server into the running game and start the bot
```

Contents: [What the launcher changes on your PC](#what-the-launcher-changes-on-your-pc) · [Terms](#terms) · [Commands and options](#commands-and-options) · [Where the bot runs](#where-the-bot-runs) · [What `run` does](#what-run-does) · [Working folder](#working-folder) · [bwapi.ini](#bwapiini) · [Products file](#products-file) · [Checking a run and reading the results](#checking-a-run-and-reading-the-results)

## What the launcher changes on your PC

| Where | What | When |
|---|---|---|
| `Documents\StarCraft\CSettings.json` | The keys of the product's `game_settings`, and `WindowMode` set to a window when `bwapi.ini` has `[window] windowed = ON` | Only for a game the launcher starts (`--game`). The original values (or their absence) are put back when that game exits. |
| `%LOCALAPPDATA%\BWRAPI\settings-restore.json` | The original values of the keys written to `CSettings.json`, kept while a `--game` run is going | Removed when the setting is put back |
| `%LOCALAPPDATA%\BWRAPI\<game PID>\` | `bwrapi_bwapi.mode` (sync or async), `bwrapi_bwapi.ai` (the bot an x86 game loads), the server log `bwrapi_bwapi.log`, and the in-game DLL's log `bwrapi.log` | Every `run`. When a server starts, it removes the folders of games that have exited. |
| Your bot's [working folder](#working-folder) | The run log `<product_id>.run.jsonl` and the loader output `<product_id>.run.jsonl.<game PID>.loader` | Every `run` of an AIModule or TournamentModule ([where exactly](#checking-a-run-and-reading-the-results)) |

Nothing is written to the folder the package is installed in. The StarCraft folder gets files only when it is the bot's working folder, as for a DLL kept in `bwapi-data\AI` without `--directory`. A working folder that cannot be written stops `run` with `cannot open the run log`; `--log` names a file elsewhere. Attaching to a running game does not touch `CSettings.json`.

If the launcher is killed while its game runs (Task Manager, a closed terminal), the settings are not put back at once. Put them back with:

```powershell
bwrapi-launcher restore
```

It prints whether it restored the setting, found nothing to restore, or left it to a launcher that is still running. With `--json` it prints `{"ok": true, "status": "restored"}` (or `"nothing"`, `"running"`). The next `run --game` also restores what a killed launcher left.

## Terms

- **product**: one bot entry the launcher can run: an AIModule DLL, a TournamentModule with its AIModule, or a client (a program that connects by itself). A DLL path on the command line is a product with default settings; a [products file](#products-file) lists products with their settings.
- **loader**: `bwrapi-aimodule-loader.exe` (or `bwrapi-tournament-loader.exe`), the x86 process that runs an AIModule DLL, or a TournamentModule beside a client, for an x64 game. See [Where the bot runs](#where-the-bot-runs).
- **sync / async**: in sync mode (the default, as in BWAPI) the game waits for the bot every frame. In async mode it does not wait, and the bot's commands run on the first frame after it answers.

## Commands and options

| Command | What it does |
|---|---|
| `doctor [target]` | Checks the files of the bot without starting anything, and lists the running StarCraft processes with their PID, bit width (x64 or x86), whether the BWAPI server is in them, and their logs. Without a target it checks the server files only. A DLL given as the target is checked as an AIModule; a TournamentModule is checked as the `tournament_module` of a product. A client program's `.exe` is not checked, since it finds the server on its own: `doctor` then checks the server files and lists the games. Exit code 0 when the checks pass, 2 otherwise. |
| `run [target]` | Puts the server into the game and starts the bot. Without a target the bot is the one `bwapi.ini` names (its `ai` and `tournament` keys); with no `ai` key it puts in the server only, with the `tournament` TournamentModule beside the client. |
| `list` | Lists the products of `--config`. |
| `restore` | Puts back the window setting after a killed launcher (see above). |

The target is an AIModule DLL path or a `product_id` from `--config`.

| Option | Meaning |
|---|---|
| `--process-id <PID>` | The running game to use. Needed when more than one StarCraft runs. |
| `--game <StarCraft.exe>` | Start this game instead of using a running one. Cannot be combined with `--process-id`. |
| `--multi-instance` | With `--game`: let the new game start beside the games already running. Without it, `--game` refuses to start while another StarCraft runs, because the new game would end at once ([the message](../../docs/TROUBLESHOOTING.md#the-game-closes-as-soon-as-it-starts)). |
| `--mode sync\|async` | Server mode, in place of the product's `mode`. |
| `--directory <folder>` | The bot's working folder, the one that holds its `bwapi-data` ([Working folder](#working-folder)). |
| `--debug` | Without a target: take `ai_dbg` from `bwapi.ini` instead of `ai`. |
| `--config <products.json>` | The products file. |
| `--json` | Print the result as JSON. |
| `--log <file>` | The run log path (JSON lines). |

`--process-id`, `--game`, `--multi-instance`, `--debug` and `--log` belong to `run`: `doctor`, `list` and `restore` refuse them instead of ignoring them.

### Exit codes

- `run` returns the exit code of what it waited for: the loader (a failing loader's codes are in [Moving from BWAPI 4.4](PORTING.md#when-it-does-not-start)), or the game it started with `--game` when no loader runs. It returns 0 when it only put the server into a game and did not wait.
- 2: a launcher error, such as a wrong target or products file, a failed start, a file of the launcher's own that is missing, or a check of `doctor` failing.
- 130: stopped with Ctrl+C. A loader the launcher started is ended with it. With `--game`, the launcher then waits for the game to exit so that it can put the window setting back, and prints `press Ctrl+C again to restore it now`: a second Ctrl+C puts the setting back at once, with the game still running.

Examples (use the path of your own StarCraft install):

```powershell
bwrapi-launcher run C:\Bots\MyBot.dll --mode async
bwrapi-launcher run C:\Bots\MyBot.dll --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86\StarCraft.exe" --multi-instance
bwrapi-launcher --config products.json run my-bot --process-id 1234
```

## Where the bot runs

A 64-bit process cannot load a 32-bit DLL, and every BWAPI 4.4 AIModule DLL is 32-bit. So where your bot runs depends on the game's bit width. `doctor` shows the bit width of each running game; the 64-bit game is `StarCraft\x86_64\StarCraft.exe` and the 32-bit one `StarCraft\x86\StarCraft.exe`.

| | x86 game | x64 game |
|---|---|---|
| Who runs the AIModule DLL | The game itself, in its own process, as BWAPI does | The loader, a separate x86 process connected to the server |
| When the bot starts | At the start of the **next** match. Run the launcher in the menus: if a match is already on, nothing happens until the next one. | As soon as the loader connects, also in the middle of a match |
| What `run` does after injecting | Ends at once (with `--game`, when the game exits) | Waits until the loader exits |
| Working folder (for `bwapi-data\read` and `write`) | The game's: the folder of `StarCraft.exe` for a game started with `--game`; the folder Battle.net gave it for a game started from Battle.net (the server log names it at the match start) | The [working folder](#working-folder) of the product |
| How you see that the bot started | The server log has `[bwapi44] working folder <folder>` at the match start; a bot that cannot start shows `ERROR: Failed to load the AI Module` in the game | The server log has `[bwapi44] client connected` |
| Where the bot's console output goes | A console, when a `console_*_on_startup` key of `bwapi.ini` is `TRUE` | The launcher's console and `<run log>.<game PID>.loader` |

A client program and a Python bot connect to the server the same way on both bit widths. Differences from BWAPI 4.4 are in [BWAPI compatibility](BWAPI-COMPATIBILITY.md#details-of-the-differences).

## What `run` does

1. **Checks the files** (the same checks as `doctor`). The loader looks at each module DLL (`--check`): that it exists, is a 32-bit DLL with `gameInit` and `newAIModule`, and that the DLLs it needs are installed. For a DLL that fails, `run` prints a `[Warning]` line with the reason (with `--json`, a `Warning` event whose `exit_code` is the loader's own code, [the codes](PORTING.md#when-it-does-not-start)) and goes on, as BWAPI goes on with a module it cannot load: the game shows `ERROR: Failed to load the AI Module` and the match is played without the bot. A server, `bwrapi.dll` or loader file that is missing stops `run` before any game is started: it prints a `[FAIL]` line and returns 2.
2. **Picks the game.** By default it attaches to the only running StarCraft, and fails when there is none or more than one. With `--game` it starts that `StarCraft.exe` with `bwrapi.dll` loaded as the game starts up.
3. **Writes the mode** to `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.mode`: `sync` or `async`. The server reads it each time a client connects. A loader tells the server itself that it runs an AI module, which then gets the player values (alliances, races, player types, start locations) as they are each frame, as BWAPI gives a module; a client program gets the values of the match start ([details](BWAPI-COMPATIBILITY.md#player-values-a-module-and-a-client)).
4. **Puts `bwrapi.dll` and the BWAPI server into the game**, the files of the game's bit width. A game that already has them keeps its server. If the game the launcher started exits, or the server cannot be put in, the launcher closes that game and prints the reason.
5. **Starts the bot.**
   - AIModule or TournamentModule, x86 game: writes the module paths to `bwrapi_bwapi.ai` in the same folder, and the server loads them at the next match start.
   - Client product with a TournamentModule: writes its path to `bwrapi_bwapi.ai`. An x86 game loads it beside the client; for an x64 game `run` starts the tournament loader as the referee (`--pid <game PID>`, no module), which loads the TournamentModule the server names at each match start, and waits for it as for a loader.
   - AIModule or TournamentModule, x64 game: starts the loader in the working folder with `--pid <game PID>`, so it connects to this game only, and waits for it. If the loader ends with a code other than 0, `run` prints `[Failed]` with the loader's message and returns that code.
   - Client product: nothing more. Start your client program, or `bwrapi-run bot.py` for a Python bot.

   A run that gives the server no module to load (a client product without a TournamentModule, `bwrapi-run --inject`, or an x64 game whose loader runs the modules) leaves `bwrapi_bwapi.ai` as an earlier `run` wrote it, so a TournamentModule put in for that game stays for the next matches.

With `--game`, `run` waits for the game to exit so that it can put the window setting back, even after the loader has ended. When that game exits, the launcher also ends a loader that is still waiting for a server.

A game started with `--game` runs with the extended unit limits of StarCraft: Remastered (3400 units, 400 bullets).

The server DLL stays loaded until the game exits; close the game before you replace it.

## Working folder

The working folder matters only for an **x64 game**, where the loader runs the bot. It is where the bot's relative paths (`bwapi-data\read`, `bwapi-data\write`) are looked up, as the Brood War folder was for BWAPI. An x86 game runs the bot in its own working folder ([Where the bot runs](#where-the-bot-runs)).

| The bot comes from | Working folder |
|---|---|
| A DLL path on the command line | The DLL's folder, whatever folder you run the command from |
| The `ai` key of `bwapi.ini` (`run` without a target) | The folder of `StarCraft.exe` |
| A products file | The product's `directory` |
| Any of these with `--directory <folder>` | That folder |

A DLL kept inside `bwapi-data\AI` therefore needs `--directory` with the folder that holds `bwapi-data`:

```powershell
bwrapi-launcher run C:\Bots\MyBot\bwapi-data\AI\MyBot.dll --directory C:\Bots\MyBot
```

## bwapi.ini

The BWAPI server reads the official `bwapi-data\bwapi.ini` beside `StarCraft.exe` (or the file named by the environment variable `BWAPI_CONFIG_INI`; `BWAPI_CONFIG_<SECTION>__<KEY>` overrides one key). It drives the menus, the speed and seed overrides, the replay save and the window. The keys are in [bwapi.ini](../../docs/BWAPI-INI.md), except the ones that only the server and the launcher read, which are in [BWAPI compatibility](BWAPI-COMPATIBILITY.md#bwapiini). The launcher reads these keys from the same file:

- `[ai] ai` (`ai_dbg` with `--debug`) and `tournament`: the bot of `run` without a target. From a comma list it takes the entry of the game's instance number: the number of StarCraft processes running when the server opens, this game counted. Relative paths count from the folder of `StarCraft.exe`, where the game's `LoadLibrary` looks first; `--directory` sets only the working folder. A target on the command line takes the place of these keys.
- `[config] console_*`: the loader's output (what the bot writes to `cout` and `cerr`) is shown on the launcher's console when any of `console_attach_on_startup`, `console_alloc_on_startup`, `console_attach_auto` and `console_alloc_auto` is `TRUE`. The last two are `TRUE` by default. With `--json` the output only goes to `<run log>.<game PID>.loader`.
- `[starcraft] sound = OFF`: a game started with `--game` starts without sound.
- `[window] windowed = ON`: a game started with `--game` starts in a window ([what this changes](#what-the-launcher-changes-on-your-pc)).

## Products file

Use a products file to keep settings for several bots, or to run a client or TournamentModule product. The file has `"schema_version": 1` and a `products` array:

```json
{
  "schema_version": 1,
  "products": [
    {"product_id": "my-bot", "module": "C:\\Bots\\MyBot.dll"}
  ]
}
```

The smallest entry for each kind of bot:

| Kind of bot | Entry |
|---|---|
| AIModule DLL | `{"product_id": "my-bot", "module": "C:\\Bots\\MyBot.dll"}` |
| Client program (or Python bot) | `{"product_id": "my-client", "entrypoint": "client"}` |
| AIModule with a TournamentModule | `{"product_id": "my-tm", "entrypoint": "tournament", "module": "C:\\Bots\\MyBot.dll", "tournament_module": "C:\\Bots\\Tournament.dll"}` |
| Client with a TournamentModule | `{"product_id": "my-client-tm", "entrypoint": "client", "tournament_module": "C:\\Bots\\Tournament.dll"}` |

A sample file ships with the package: `bwrapi-launcher list` without `--config` prints its path. Copy it and edit the copy:

```powershell
Copy-Item <the printed path> .\products.json
bwrapi-launcher --config products.json list
bwrapi-launcher --config products.json doctor sample-bwapi-ai
```

A product has these fields:

| Field | Meaning |
|---|---|
| `product_id` | The name you pass to `run` and `doctor` (required) |
| `name` | A display name |
| `entrypoint` | `aimodule` (default), `client` or `tournament` |
| `module` | The AIModule DLL (`aimodule`, `tournament`) |
| `tournament_module` | The TournamentModule DLL (`tournament`, or `client` to run one beside the client) |
| `directory` | The [working folder](#working-folder) |
| `mode` | `sync` (default) or `async` |
| `process_id` | The game to attach to |
| `game_settings` | Keys written to `CSettings.json` for a game started with `--game`, such as `{"ShowFPS": true, "music": 0}`. Values are booleans, numbers or strings. |
| `server_x64`, `server_x86`, `loader` | Other server or loader files than the default ones |
| `required_files` | More files `doctor` checks |

A field not in this table is ignored, and the launcher prints one warning line naming it.

Per entrypoint:

- `aimodule`: set `module`. An x64 game runs it in the loader.
- `client`: no `module` and no `loader`. `run` puts the server in and ends; with `tournament_module`, the TournamentModule runs beside the client (in an x64 game in the tournament loader, which `run` starts and waits for).
- `tournament`: set `module` and `tournament_module`; the tournament loader is chosen by itself. Building the DLL: [Build a TournamentModule](PORTING.md#build-a-tournamentmodule).

Relative `module`, `tournament_module` and `directory` paths count from the folder of the products file. Relative `server_x64`, `server_x86`, `loader` and `required_files` paths count from the product's `directory`. When a file is missing, `doctor` names the field and the full path it looked at.

By default the launcher takes the server and loader files from the first place that has both the x64 and the x86 server (and the loader the product needs): in a source checkout, the `cargo xtask build` output (`build\bwapi` and `build\bwapi-x86`); otherwise the package's `bwrapi_bwapi\bin\x64` and `bwrapi_bwapi\bin\x86`. `bwrapi.dll` and `bwrapi-inject.exe` of each bit width come from the package `bwrapi` (`bwrapi.native.dll_path` and `injector_path`), whatever folder the server is in; `doctor` reports one that is missing.

## Checking a run and reading the results

`run` prints each step as `[Phase] pid=N reason`, and the paths of the two logs below after `[Injected]`.

- `Injected` means the server is in the game.
- `Running` means the loader process started.
- Neither means that the bot connected or that its commands work.

Logs:

- **In-game DLL log**: `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log`: code patches it could not place, `auto_menu`, `save_replay`, the relay and the LAN tunnel. The file starts with each game process.
- **Server log**: `bwrapi_bwapi.log` in the same folder. A connected bot shows as `[bwapi44] client connected mode=sync` (or `mode=async`), with ` module` after it when a loader runs the bot. A command the server did not run shows as `[command] status=not_executed reason=<reason> frame=<n>`: the first 32 one by one, then every 256th. Commands that ran are not logged.
- **Run log**: one JSON line per step, appended run after run. By default `<working folder>\<product_id>.run.jsonl`: for a DLL on the command line without `--directory`, `<DLL folder>\<DLL name without .dll>.run.jsonl`. For a client product and for the bot `bwapi.ini` names it is in the temp folder (`%TEMP%`). `--log` sets another path.
- **Loader output**: the run log path plus `.<game PID>.loader` (x64 game), so the same bot in two games writes two files.

Whether the bot plays well shows only in the game: watch the frames, the economy and the units. When something fails, see [Troubleshooting](../../docs/TROUBLESHOOTING.md).
