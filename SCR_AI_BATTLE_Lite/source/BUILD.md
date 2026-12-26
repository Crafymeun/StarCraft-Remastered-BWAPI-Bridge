# SCR AI Battle v1.0 Lite - Source Build Notes

This package contains the launcher, runtime dependencies, and source, but no bot binaries.

## Layout

- launcher/Launcher.cs - WinForms launcher source, version 1.0.0.0.
- launcher/build.ps1 - single-file EXE build script.
- launcher/app.manifest - Windows application manifest.
- bwrapi-main/ - BWRAPI upstream source tree with project patches, without build/ or target/ outputs.
- bwapi44-full/bwapi/ - BWAPI 4.4 compatibility source overlay.
- bwapi44-official/source.tar.gz - upstream official BWAPI 4.4 source archive.

The release root contains SCR_AI_BATTLE.exe and runtime/ with Python 3.13.4, BWRAPI 1.0.1 x64/x86 binaries and Temurin JRE 17.0.20.1.

## Rebuild the launcher

From the release root:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\source\launcher\build.ps1 -OutputPath .\SCR_AI_BATTLE.exe
