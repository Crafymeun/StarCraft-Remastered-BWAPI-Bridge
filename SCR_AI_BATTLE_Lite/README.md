# SCR AI Battle v1.0 Lite

This is the compact launcher/source/runtime package of SCR AI Battle v1.0. It contains no bot files.

## Included

- SCR_AI_BATTLE.exe - single-file launcher, version 1.0.0.0 / ProductVersion 1.0.
- runtime/ - Python 3.13.4 embeddable, BWRAPI 1.0.1 x64/x86, Java 17.0.20.1.
- source/ - our launcher source plus upstream BWRAPI and BWAPI 4.4 source.
- licenses/ - third-party licenses and notices.
- MANIFEST.sha256 and package-info.json - integrity metadata.

## Use with your own bots

1. Extract the ZIP or locate this folder.
2. Run SCR_AI_BATTLE.exe.
3. Select a folder that contains one or more BWAPI 4.4 bot directories (with bwapi-data/AI or bwapi-data/bin).
4. Select the StarCraft: Remastered installation directory.
5. Choose windowed mode if desired and click Start.

The launcher stays at the normal game menus; it does not enable auto_menu or set speed_override. In game, BWAPI native /speed commands remain available.

Supported bot entries:

- 32-bit BWAPI 4.4 DLL modules exporting gameInit and newAIModule.
- CLIENT_EXE programs placed in a bot's bwapi-data/AI or bwapi-data/bin.
- CLIENT_JAR programs launched with the embedded Java 17 runtime.

## Multi-instance behavior

The multi-instance checkbox is enforced. If another StarCraft process is already running and the checkbox is not selected, the launcher shows an explicit warning and cancels launch. Select the checkbox to start another independent instance.

External clients wait for their game's [Injected] pid event and handshake confirmation before the next launch is allowed. Duplicate concurrent clients receive isolated working directories. When a game exits, its managed client process is terminated, and stale launcher JVM processes are cleaned on startup.

## Source and runtime

The source directory contains our launcher project and upstream BWAPI/BWRAPI source for rebuild and audit purposes. Build details are in source/BUILD.md. Bot data is intentionally not included; use your own bot folders or the separate full bot bundle.
