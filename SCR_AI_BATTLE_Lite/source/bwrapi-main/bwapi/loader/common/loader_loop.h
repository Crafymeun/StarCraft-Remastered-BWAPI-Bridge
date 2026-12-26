#pragma once

#include "module_host.h"

#include <functional>
#include <string>

namespace Bwapi44Loader {

// Prints "ERROR: <line>" in the game and sends it to the server, which runs a client's commands only with its update. The loader exits after.
void tell_game(BWRAPI::Bwapi44Module::ModuleGame& game, const std::string& line);

// GameImpl::initializeAIModule in a module host: the AI module at `path` (UTF-8) as LoadLibrary finds it, or the dummy module
// with every flag on and the error. The success lines are left out beside a TournamentModule.
void open_ai_module(BWRAPI::Bwapi44Module::ModuleSet& modules, BWRAPI::Bwapi44Module::ModuleGame& game, const std::string& path,
                    bool beside_tournament);

// Exits when the game exits. `mark` is what the loader tells the server it is.
[[noreturn]] void run_matches(
    const std::function<void(BWRAPI::Bwapi44Module::ModuleSet&, BWRAPI::Bwapi44Module::ModuleGame&)>& open_modules,
    BWRAPI::Bwapi44Module::ModuleHostKind mark = BWRAPI::Bwapi44Module::ModuleHostKind::Module);

}  // namespace Bwapi44Loader
