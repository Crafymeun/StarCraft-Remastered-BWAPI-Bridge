---
name: Bug report
about: A C ABI call, a binding or a BWAPI bot does not work, or behaves differently from BWAPI 4.4
labels: bug
---

**Versions**
- BWRAPI (the package or zip version):
- Windows:

**Game**
- StarCraft: Remastered version (1.23.10):
- x64 or x86:
- How the game was started (Battle.net / directly / `bwr_start` / `--game`) and game type (single / LAN / replay):

**Program**
- C ABI from C or C++ / in-game module / Python `bwrapi.native` / .NET `BwrApi.Client`:
- The call that failed, its status and message:

**BWAPI bot** (package `bwrapi-bwapi`)
- AIModule DLL / BWAPIClient program / TournamentModule / Python bot:
- Bot name and the BWAPI version it was built for:
- Sync or async mode:

**What happened and what you expected**

**Steps to reproduce**

**Logs**
Attach `bwrapi.log` and, with the BWAPI server, `bwrapi_bwapi.log` (both in `%LOCALAPPDATA%\BWRAPI\<game PID>\`), and for a bot the launcher log (`--log`) and the loader output.
Known differences from BWAPI 4.4 are listed in `bwapi/docs/BWAPI-COMPATIBILITY.md`.
