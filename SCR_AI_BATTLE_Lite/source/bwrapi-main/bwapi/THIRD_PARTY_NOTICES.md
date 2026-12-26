# Third-Party Notices

This file lists the external components included in the BWAPI distributions of BWRAPI (the Python wheel `bwrapi-bwapi` and the zip `bwrapi-bwapi-windows.zip`, where this file is `THIRD_PARTY_NOTICES-BWAPI.md`). The components of `bwrapi.dll` and `bwrapi-inject.exe` are in the `THIRD_PARTY_NOTICES.md` of the repository root, which the zip carries beside this one and the wheel `bwrapi` carries with those files.
The code of this repository is licensed under the root `LICENSE` (MIT), except the files marked `SPDX-License-Identifier: LGPL-3.0-only`.

## BWAPI 4.4 (LGPL-3.0-only)

BWAPI is licensed under the GNU Lesser General Public License version 3 only (the `LICENSE` file of the BWAPI repository; no linking exception). The texts are beside this file in the Python wheel `bwrapi-bwapi` (in `bwrapi_bwapi/bin/`) and the zip `bwrapi-bwapi-windows.zip` (at its top level); the core distributions (`bwrapi`, `bwrapi-windows.zip`, NuGet) have no BWAPI code and carry neither text: `LICENSE-LGPL-3.0.txt` is that `LICENSE` file, and `LICENSE-GPL-3.0.txt` is the GPL-3.0 (https://www.gnu.org/licenses/gpl-3.0.txt), which the LGPL builds on.

What the wheel and the zip contain from BWAPI:

- `bwrapi_bwapi.dll` (the in-game BWAPI server) and the x86 loaders (`bwrapi-aimodule-loader.exe`, `bwrapi-tournament-loader.exe`) are built from and linked with the BWAPI 4.4 source.
  - server: the BWAPI headers and sources of `BWAPILIB/Source`, `BWAPILIB/UnitCommand.cpp`, `BWAPIClient/Source`, `Shared` and `BWAPI/Source/BWAPI/CommandOptimizer.{h,cpp}`
  - AIModule loader and tournament loader: `BWAPIClient/Source`, `Shared` and `BWAPILIB` (`Source` and `UnitCommand.cpp`), and the `include/BWAPI/Client/CommandTemp.h` header below, with this repository's own loader sources
  - The server and the loaders build from a copy of the BWAPI source whose `BWAPIClient/Source/Client.cpp`, `GameImpl.cpp`, `PlayerImpl.cpp`, `UnitImpl.cpp`, `Shared/PlayerShared.cpp`, `include/BWAPI/Client/CommandTemp.h` and `BWAPI/Source/BWAPI/CommandOptimizer.cpp` are modified at build time (`BWRAPI_PATCHED_UPSTREAM_FILES` in `bwapi/cmake/stage_bwapi44_client.cmake` lists the files and one function there makes each file's changes); the loaders use the static C runtime.
- The zip folder `bwapi/` (not in the wheel):
  - `include/`: the BWAPI 4.4 headers as in the pinned source, and the `svnrev.h` the BWAPI build generates.
  - `lib/Release/BWAPILIB.lib` and `BWAPIClient.lib`: built from the unmodified `BWAPILIB` and `BWAPIClient` sources with the compile options of their upstream project files (Win32, Release, dynamic runtime). Only these differ: the toolset (the default of the Visual Studio that builds them), the Windows API level of `BWAPIClient` (Vista) and no whole program optimization. `bwrapi_sdk_library` in `bwapi/CMakeLists.txt` builds them.
  - `BWAPILIB/`, `BWAPIClient/`, `Shared/`: the sources and project files of the two libraries as in the BWAPI repository, the corresponding source of the libraries above. The one change is the Windows API level define in `BWAPIClient.vcxproj` (Vista in place of Windows XP).
  - `examples/ExampleAIModule`, `ExampleAIClient`, `ExampleTournamentModule`: the unmodified sources of the BWAPI repository, with project files from this repository.
- BWAPI repository: https://github.com/bwapi/bwapi
- Source used (pinned commit): https://github.com/bwapi/bwapi/tree/d727fed68558c506163048ea889131d8cbb33915
- Everything above can be rebuilt from the same source with the same modifications with `cargo xtask build` and `cargo xtask package` in this repository.

If you distribute a bot or client program that you built with `BWAPILIB.lib` or `BWAPIClient.lib` (or with BWAPI headers), section 4 of the LGPL-3.0 applies to that program as a Combined Work. In short, it asks you to say clearly that the program uses BWAPI and that BWAPI is covered by the LGPL, to include the LGPL and GPL texts, and, because these libraries are linked statically, to give recipients what they need to relink the program with a modified BWAPI (your object files or your project in linkable form), under terms that allow it. The license text is what binds you, and this paragraph is not legal advice. Using the libraries to build and run a bot you do not distribute asks nothing of you.
