#pragma once

#include <windows.h>

namespace Bwapi44Loader {

// 0 takes the first game whose referee pipe is free. Exits when the game exits.
[[noreturn]] void run_referee(DWORD game_pid);

}  // namespace Bwapi44Loader
