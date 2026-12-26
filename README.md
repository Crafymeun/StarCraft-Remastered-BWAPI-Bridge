# SCR AI Battle v1.0

Standalone launcher for StarCraft: Remastered BWAPI 4.4 bot testing. It supports 32-bit BWAPI 4.4 DLL modules and EXE/JAR external clients, and leaves the normal game menus available so the player can freely choose map, game mode, race, color, teams and speed.

## Download

- [SCR_AI_BATTLE_v1.0_Lite.zip](https://github.com/Crafymeun/StarCraft-Remastered-BWAPI-Bridge/releases/download/v1.0/SCR_AI_BATTLE_v1.0_Lite.zip)
- SHA-256: c4a2b4233a0acf21e840aff23bde9787bd86f833c01345e0fc4528e5d1be27bd

The Lite package contains the launcher EXE, runtime dependencies, launcher source, upstream BWRAPI and BWAPI 4.4 source, and licenses. It does not contain bot files; select your own bot directory in the launcher.

## Source

- Our launcher source: SCR_AI_BATTLE_Lite/source/launcher/Launcher.cs
- Build notes: SCR_AI_BATTLE_Lite/source/BUILD.md
- Package details: SCR_AI_BATTLE_Lite/README.md

The full v1.0 source package with upstream source is distributed separately in the release assets.

## Launcher behavior

- Starts StarCraft: Remastered automatically, windowed or full-screen.
- Loads BWAPI 4.4 DLLs or launches EXE/JAR clients with embedded Java 17.
- Keeps auto_menu OFF and does not set speed_override.
- Supports BWAPI native /speed commands in game.
- Multi-instance launch is controlled strictly by the Multi-instance checkbox, with an explicit warning when a game is already running.
- External clients wait for the correct game handshake, use isolated workspaces when duplicated, and are terminated when their game exits.
- Stale launcher JVM processes are cleaned on startup.

## Build

Requirements: Windows PowerShell and .NET Framework 4.x csc.exe. From the extracted Lite package root:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\source\launcheruild.ps1 -OutputPath .\SCR_AI_BATTLE.exe

Launcher version: 1.0.0.0 / ProductVersion 1.0.
