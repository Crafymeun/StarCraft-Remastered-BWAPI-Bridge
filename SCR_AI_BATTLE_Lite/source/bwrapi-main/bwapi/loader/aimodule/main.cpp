#include "../common/loader_loop.h"
#include "../common/loader_options.h"
#include "../common/module_check.h"
#include "../common/target_game.h"

#include <windows.h>

#include <iostream>
#include <string>

int main() {
  static_assert(sizeof(void*) == 4, "bwrapi-aimodule-loader must be built as x86");
  const Bwapi44Loader::Arguments arguments;
  const Bwapi44Loader::Options options = Bwapi44Loader::parse_options(arguments.count(), arguments.values(), {0, 1}, "<aimodule.dll>");
  BWAPI::bwrapi_target_server_pid = options.pid;
  std::string path;
  if (!options.modules.empty()) {
    path = options.modules[0];
  } else {
    std::cout << "Enter path name to AI DLL: " << std::endl;
    std::getline(std::cin, path);
    path = BWRAPI::Bwapi44Text::utf8_from_ansi(path.data(), path.size());
  }
  const Bwapi44Loader::Problem problem =
      Bwapi44Loader::check_module("AI module", path, {"gameInit", "newAIModule"});
  if (options.check_only) {
    if (problem) Bwapi44Loader::fail(problem);
    std::cout << "OK: the AI module " << Bwapi44Loader::located_module(path)
              << " is a 32-bit DLL with gameInit and newAIModule, and the DLLs it needs are there." << std::endl;
    return 0;
  }
  if (problem) std::cerr << "bwrapi-loader warning " << problem.code << ": " << problem.message << std::endl;
  Bwapi44Loader::run_matches([&](auto& modules, auto& game) { Bwapi44Loader::open_ai_module(modules, game, path, false); });
}
