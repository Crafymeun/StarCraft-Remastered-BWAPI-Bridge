# SCR AI Battle v1.0

SCR AI Battle is a standalone launcher and runtime for testing BWAPI 4.4 bots on StarCraft: Remastered. It supports 32-bit BWAPI 4.4 DLL modules and EXE/JAR external clients. The launcher leaves the game at its normal menus so the player can freely choose map, game mode, race, color, teams and speed.

This Lite package contains the launcher, runtime dependencies and source. It does not contain bot files.

## Download

- [SCR_AI_BATTLE_v1.0_Lite.zip](https://github.com/Crafymeun/StarCraft-Remastered-BWAPI-Bridge/releases/download/v1.0/SCR_AI_BATTLE_v1.0_Lite.zip)
- SHA-256: 6fad1c7782d6117ccaf7ecdc6fef11be15b7956673868475fd659795d0a8e2f5

## Why the project was refactored

- The previous launcher did not adapt well: it required bot-specific patches for certain robots and did not provide genuine general-purpose compatibility.
- The previous project was essentially non-public research and progressed slowly. With bwrapi now available as a more suitable compatibility foundation, the complete project was refactored around BWAPI 4.4 and bwrapi.

## Upstream code and attribution

This project references and incorporates the following upstream work:

- BWAPI 4.4: the BWAPI project, official headers and upstream source.
- bwrapi 1.0.1 (moccohello/bwrapi and bwrapi-bwapi): game-state access, command submission, injection, the in-game BWAPI 4.4 server and launcher runtime.

The relevant licenses and notices are included in the licenses directory.

## Included

- SCR_AI_BATTLE.exe - single-file launcher, version 1.0.0.0 / ProductVersion 1.0.
- runtime/ - Python 3.13.4 embeddable, BWRAPI 1.0.1 x64/x86, Java 17.0.20.1.
- source/ - our launcher source plus upstream BWRAPI and BWAPI 4.4 source.
- licenses/ - third-party licenses and notices.
- MANIFEST.sha256 and package-info.json - integrity metadata.

## Using your own bots

1. Extract this package to a writable folder.
2. Run SCR_AI_BATTLE.exe. Use the language selector in the top-right corner to switch between Chinese and English; the preference is saved.
3. Select a folder containing one or more BWAPI 4.4 bot directories (with bwapi-data/AI or bwapi-data/bin).
4. Select the StarCraft: Remastered installation directory.
5. Choose whether to open the game in a window and click Start.

The launcher keeps auto_menu OFF, does not set speed_override, and supports BWAPI native /speed commands in game.

Supported entries:

- 32-bit BWAPI 4.4 DLL modules exporting gameInit and newAIModule.
- CLIENT_EXE programs in a bot's bwapi-data/AI or bwapi-data/bin.
- CLIENT_JAR programs launched with the embedded Java 17 runtime.

## Multi-instance behavior

The Multi-instance checkbox is enforced. If another StarCraft process is running and the checkbox is not selected, the launcher shows an explicit warning and cancels launch. Select the checkbox to start another independent instance.

External clients wait for their game's [Injected] pid event and handshake confirmation before the next launch is allowed. Duplicate concurrent clients receive isolated working directories. When a game exits, its managed client is terminated, and stale launcher JVM processes are cleaned on startup.

## Source and runtime

Repository main branch includes the complete browsable source:

- [Launcher source](SCR_AI_BATTLE_Lite/source/launcher/Launcher.cs)
- [BWRAPI upstream source](SCR_AI_BATTLE_Lite/source/bwrapi-main)
- [BWAPI 4.4 compatibility source](SCR_AI_BATTLE_Lite/source/bwapi44-full/bwapi)
- [Official BWAPI 4.4 source](SCR_AI_BATTLE_Lite/source/bwapi44-official/bwapi)
- [Build notes](SCR_AI_BATTLE_Lite/source/BUILD.md)

The source directory contains the launcher project and upstream BWAPI/BWRAPI source for rebuild and audit. Build details are in source/BUILD.md. Bot data is intentionally not included; use your own bot folders or the separate full bot bundle.
