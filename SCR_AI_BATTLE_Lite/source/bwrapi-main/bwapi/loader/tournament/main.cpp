#include "../common/loader_loop.h"
#include "../common/loader_options.h"
#include "../common/module_check.h"
#include "../common/referee_loop.h"
#include "../common/target_game.h"

#include <windows.h>

#include <iostream>
#include <string>

namespace {

using BWRAPI::Bwapi44Module::LoadStatus;
using BWRAPI::Bwapi44Module::ModuleGame;
using BWRAPI::Bwapi44Module::ModuleSet;

constexpr const char* kModules = "<aimodule.dll> <tournament.dll> | (no module: the referee of a client's match)";

Bwapi44Loader::Problem open_modules(ModuleSet& modules, const std::string& ai_path, const std::string& tournament_path,
                                    ModuleGame& game) {
  const auto tournament = modules.load_tournament(BWRAPI::Bwapi44Text::wide_from_utf8(tournament_path), game);
  if (tournament.status == LoadStatus::LoadFailed) {
    return Bwapi44Loader::explain_load_failure("TournamentModule", tournament_path, tournament.error);
  }
  if (tournament.status == LoadStatus::ExportsMissing) {
    return {Bwapi44Loader::kExitModuleExportsMissing,
            "the TournamentModule " + Bwapi44Loader::located_module(tournament_path) +
                " must export gameInit, newTournamentAI and newTournamentModule."};
  }
  Bwapi44Loader::open_ai_module(modules, game, ai_path, true);
  return {};
}

void check_tournament(const std::string& path) {
  const Bwapi44Loader::Problem problem =
      Bwapi44Loader::check_module("TournamentModule", path, {"gameInit", "newTournamentAI", "newTournamentModule"});
  if (problem) Bwapi44Loader::fail(problem);
}

}  // namespace

int main() {
  static_assert(sizeof(void*) == 4,
                "bwrapi-tournament-loader must be built as x86");
  const Bwapi44Loader::Arguments arguments;
  const Bwapi44Loader::Options options = Bwapi44Loader::parse_options(arguments.count(), arguments.values(), {0, 1, 2}, kModules);
  if (options.modules.size() == 1 && !options.check_only)
    Bwapi44Loader::usage(arguments.values()[0], kModules, "one module path goes only with --check");
  if (options.modules.empty()) Bwapi44Loader::run_referee(options.pid);
  if (options.modules.size() == 1) {
    check_tournament(options.modules[0]);
    std::cout << "OK: the TournamentModule " << Bwapi44Loader::located_module(options.modules[0])
              << " is a 32-bit DLL with its exports, and the DLLs it needs are there." << std::endl;
    return 0;
  }
  const std::string ai_path = options.modules[0];
  const std::string tournament_path = options.modules[1];
  BWAPI::bwrapi_target_server_pid = options.pid;
  check_tournament(tournament_path);
  const Bwapi44Loader::Problem ai_problem =
      Bwapi44Loader::check_module("AI module", ai_path, {"gameInit", "newAIModule"});
  if (options.check_only) {
    if (ai_problem) Bwapi44Loader::fail(ai_problem);
    std::cout << "OK: the TournamentModule " << Bwapi44Loader::located_module(tournament_path)
              << " and the AI module " << Bwapi44Loader::located_module(ai_path)
              << " are 32-bit DLLs with their exports, and the DLLs they need are there." << std::endl;
    return 0;
  }
  if (ai_problem) std::cerr << "bwrapi-loader warning " << ai_problem.code << ": " << ai_problem.message << std::endl;
  Bwapi44Loader::run_matches(
      [&](ModuleSet& modules, ModuleGame& game) {
        const Bwapi44Loader::Problem problem = open_modules(modules, ai_path, tournament_path, game);
        if (!problem) return;
        Bwapi44Loader::tell_game(game, "Failed to load the modules: " + problem.message.substr(0, problem.message.find('\n')));
        Bwapi44Loader::fail(problem);
      },
      BWRAPI::Bwapi44Module::ModuleHostKind::TournamentModule);
}
