BWAPI 4.4 for building bots and client programs

This folder has what the original BWAPI 4.4 gives you to build with, so an
existing bot project builds here as it did there.

  include\            The BWAPI 4.4 headers (BWAPI.h, BWAPI\*.h, BWAPI\Client\*.h).
  lib\Release\        BWAPILIB.lib   the types and constants every bot links
                      BWAPIClient.lib  the client library of programs that
                                       connect with BWAPIClient.connect()
                      Win32 (x86), Release, the dynamic runtime (/MD), built
                      with the Visual Studio of the release build; link them
                      with the same or a newer toolset, or rebuild them (below).
  bwapi.props         Visual Studio property sheet: include and library paths.
  examples\           ExampleAIModule, ExampleAIClient and ExampleTournamentModule
                      (the official sources, with a project file each).
  BWAPILIB\, BWAPIClient\, Shared\
                      The sources and projects of the two libraries, as in the
                      BWAPI repository (BWAPIClient.vcxproj asks for the Vista
                      Windows API level instead of Windows XP).

Build an example (Developer Command Prompt for VS, in this folder):
  msbuild examples\ExampleAIModule\ExampleAIModule.vcxproj /p:Configuration=Release /p:Platform=Win32
  msbuild examples\ExampleAIClient\ExampleAIClient.vcxproj /p:Configuration=Release /p:Platform=Win32

Add it to your own project: import bwapi.props (see the comment in it), build the
Release|Win32 configuration with the "Multi-threaded DLL" runtime.

Rebuild the libraries with your own Visual Studio when its linker refuses them
(the commands name v143, the toolset of Visual Studio 2022; use the toolset of
yours):
  msbuild BWAPILIB\BWAPILIB.vcxproj /p:Configuration=Release /p:Platform=Win32 /p:PlatformToolset=v143 /p:OutDir=%CD%\lib\Release\
  msbuild BWAPIClient\BWAPIClient.vcxproj /p:Configuration=Release /p:Platform=Win32 /p:PlatformToolset=v143 /p:OutDir=%CD%\lib\Release\

Steps for moving a bot over: ..\PORTING.md

License: the BWAPI files are the BWAPI 4.4 sources and headers and the libraries
built from them (the only change to the sources and projects is the Windows API
level in BWAPIClient.vcxproj; the libraries are built without whole program
optimization), under the GNU Lesser General Public License v3 only (LGPL-3.0-only):
..\LICENSE-LGPL-3.0.txt, with the GPL v3 it builds on in ..\LICENSE-GPL-3.0.txt.
The BWAPI server that runs in the game and the x86 loaders are written for
BWRAPI; they are built with these headers and the BWAPI sources that
..\THIRD_PARTY_NOTICES-BWAPI.md lists (BWAPIClient, Shared, BWAPILIB and, in the
server, CommandOptimizer), some of them changed at build time. The source is at
https://github.com/bwapi/bwapi/tree/d727fed68558c506163048ea889131d8cbb33915 .
What the LGPL asks of a bot you distribute is in ..\THIRD_PARTY_NOTICES-BWAPI.md.
