# SCR AI Battle v1.0 Source Package

This package contains the complete v1.0 runtime release plus source for our launcher and upstream BWAPI/BWRAPI components.

## Layout

- launcher/Launcher.cs - WinForms launcher source, version 1.0.0.0, with Chinese/English UI.
- launcher/build.ps1 - single-file EXE build script.
- launcher/app.manifest - Windows application manifest.
- bwrapi-main/ - BWRAPI upstream source tree with project patches, without build/ or target/ outputs.
- bwapi44-full/bwapi/ - BWAPI 4.4 compatibility source overlay.
- bwapi44-official/bwapi/ - extracted upstream official BWAPI 4.4 source tree (source directories, CMake and top-level files).

The release root contains SCR_AI_BATTLE.exe, all bundled bots, runtime/, README.md, licenses/ and manifests.

## Rebuild the launcher

Requirement: Windows PowerShell and .NET Framework 4.x csc.exe. From the release root:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\source\launcher\build.ps1 -OutputPath .\SCR_AI_BATTLE.exe

## Rebuild BWRAPI

BWRAPI source is in bwrapi-main/. Building requires the MSVC Rust toolchain and dependencies documented there. Project changes are in the game/engine/ffi crates, BWAPI server, and bwapi/python/bwrapi_bwapi/launcher/process.py.
