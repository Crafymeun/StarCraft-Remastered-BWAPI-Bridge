// The x86 loaders against a game: this program, run as `game` or `referee-game`, stands for the game with the BWAPI server.
// The AIModule loader: the server drops it during a match, then the game process ends during the next one.
// The tournament loader's referee: it runs the TournamentModule the server names beside the dummy module, and the match goes on
// when it is gone.

#include "server.h"
#include "bwapi44_test_support.h"

#include <chrono>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>
#include <thread>

using namespace BWRAPI::Bwapi44;
using namespace BWRAPI::Bwapi44::Test;
namespace UT = BWAPI::UnitTypes::Enum;
namespace fs = std::filesystem;

namespace {

struct Sink : CommandSink {
  std::uint64_t next = 1;
  BwrStatus submit(const BwrCommand*, std::uint32_t count, std::uint64_t* ids) override {
    for (std::uint32_t index = 0; index < count; ++index) ids[index] = next++;
    return BWR_OK;
  }
};

void set_scene(Env& env, std::uint32_t match, std::uint32_t frame) {
  env.fx.local_player = 0;
  env.fx.match_id = match;
  env.fx.game_frame = frame;
  env.fx.sequence = frame;
  auto self = player_row(0, 1);
  self.force = 1;
  auto enemy = player_row(1, 1);
  enemy.force = 2;
  env.fx.players.rows = {self, enemy};
  env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10), unit_row(2, UT::Terran_Marine, 1, 20, 20)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 20, 20, 0b01}};
  Fixture::ViewportRows::Row viewport;
  viewport.x = 320;
  viewport.y = 640;
  viewport.screen_max_x = 3456;
  viewport.screen_max_y = 3713;
  env.fx.viewport.rows = {viewport};
}

// Each connection adds a line to `clients`: 1 for a client that said it is a module host.
void wait_for_client(BwapiServer& server, Sink& sink, const fs::path& clients) {
  std::string error;
  wait_until([&] { return server.accept(&sink, error) == AcceptResult::Connected; });
  std::ofstream(clients, std::ios::app) << server.module_client() << '\n';
}

int run_game(const fs::path& directory) {
  StatusWriter status(directory / "status.jsonl");
  BwapiServer server(GetCurrentProcessId(), status);
  std::string error;
  if (!server.open(error)) {
    std::cerr << "server: " << error << '\n';
    return 1;
  }
  Sink sink;
  Env env;
  const fs::path clients = directory / "clients.txt";
  wait_for_client(server, sink, clients);
  for (std::uint32_t frame = 0; frame < 20; ++frame) {
    set_scene(env, 1, frame);
    if (!server.frame(env.fx.build(), &sink, error)) return 1;
  }
  server.drop_client();
  wait_for_client(server, sink, clients);
  for (std::uint32_t frame = 0;; ++frame) {
    set_scene(env, 2, frame);
    if (!server.frame(env.fx.build(), &sink, error)) return 1;
    std::this_thread::sleep_for(std::chrono::milliseconds(5));
  }
}

// One match for one client until `ended` is in the folder, and then the game process ends. `ready` once others can connect.
int run_single_game(const fs::path& directory) {
  StatusWriter status(directory / "status.jsonl");
  BwapiServer server(GetCurrentProcessId(), status);
  std::string error;
  if (!server.open(error)) {
    std::cerr << "server: " << error << '\n';
    return 1;
  }
  std::ofstream(directory / "ready");
  Sink sink;
  Env env;
  wait_for_client(server, sink, directory / "clients.txt");
  for (std::uint32_t frame = 0; !fs::exists(directory / "ended"); ++frame) {
    set_scene(env, 1, frame);
    if (!server.frame(env.fx.build(), &sink, error)) return 1;
    std::this_thread::sleep_for(std::chrono::milliseconds(5));
  }
  return 0;
}

// No client and no AI module: the dummy module, beside the TournamentModule of bwrapi_bwapi.ai in the referee.
int run_referee_game(const fs::path& directory) {
  StatusWriter status(directory / "status.jsonl");
  BwapiServer server(GetCurrentProcessId(), status);
  server.set_module_override(directory / "bwrapi_bwapi.ai");
  std::string error;
  if (!server.open(error)) {
    std::cerr << "server: " << error << '\n';
    return 1;
  }
  wait_until([&] { return server.accept_referee(); });
  Sink sink;
  Env env;
  for (std::uint32_t frame = 0;; ++frame) {
    set_scene(env, 1, frame);
    if (!server.frame(env.fx.build(), &sink, error)) return 1;
    std::this_thread::sleep_for(std::chrono::milliseconds(5));
  }
}

PROCESS_INFORMATION spawn(std::string command, HANDLE output) {
  STARTUPINFOA startup{};
  startup.cb = sizeof(startup);
  startup.dwFlags = output != nullptr ? STARTF_USESTDHANDLES : 0;
  startup.hStdOutput = output;
  startup.hStdError = output;
  PROCESS_INFORMATION process{};
  if (!CreateProcessA(nullptr, command.data(), nullptr, nullptr, output != nullptr, CREATE_NO_WINDOW, nullptr, nullptr,
                      &startup, &process))
    std::cerr << "cannot start " << command << '\n';
  return process;
}

std::string read(const fs::path& path) {
  std::ifstream in(path);
  std::stringstream text;
  text << in.rdbuf();
  return text.str();
}

int count(const std::string& text, const std::string& line) {
  int found = 0;
  for (std::size_t at = text.find(line); at != std::string::npos; at = text.find(line, at + 1)) ++found;
  return found;
}

bool wait_for_line(const fs::path& log, const std::string& line, int times) {
  for (int round = 0; round < 6000; ++round) {
    if (count(read(log), line) >= times) return true;
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  return false;
}

const std::string kSingleGameRole = "single-game:";

struct SingleGame {
  fs::path directory;
  PROCESS_INFORMATION process{};
};

SingleGame start_single_game(const char* self, const std::string& name) {
  SingleGame game{fs::temp_directory_path() / ("bwrapi_loader_test_" + name)};
  fs::create_directories(game.directory);
  game.process = spawn("\"" + std::string(self) + "\" " + kSingleGameRole + name, nullptr);
  CHECK(wait_until([&] { return fs::exists(game.directory / "ready"); }));
  return game;
}

DWORD exit_code_within_a_minute(const PROCESS_INFORMATION& process) {
  DWORD code = STILL_ACTIVE;
  if (WaitForSingleObject(process.hProcess, 60000) == WAIT_OBJECT_0) GetExitCodeProcess(process.hProcess, &code);
  TerminateProcess(process.hProcess, 1);
  return code;
}

}  // namespace

// A loader started without --pid stays with the game it connected to: when that game ends while another one waits for a
// client, the loader exits.
void a_loader_without_a_pid_stays_with_its_game(const char* self, const std::string& loader, const std::string& module) {
  const std::string name = std::to_string(GetCurrentProcessId()) + "_stays";
  SingleGame first = start_single_game(self, name + "_first");
  const fs::path loader_log = first.directory / "loader.log";
  SetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", (first.directory / "module.log").string().c_str());
  SECURITY_ATTRIBUTES inherit{sizeof(inherit), nullptr, TRUE};
  HANDLE output = CreateFileA(loader_log.string().c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &inherit,
                              CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
  const PROCESS_INFORMATION process = spawn("\"" + loader + "\" \"" + module + "\"", output);
  CloseHandle(output);
  CHECK(wait_for_line(first.directory / "module.log", " frame 3\n", 1));
  SingleGame second = start_single_game(self, name + "_second");
  std::ofstream(first.directory / "ended");
  CHECK(exit_code_within_a_minute(process) == 0);
  CHECK(read(loader_log).find("Game exited") != std::string::npos);
  CHECK(!fs::exists(second.directory / "clients.txt"));
  TerminateProcess(second.process.hProcess, 1);
  WaitForSingleObject(second.process.hProcess, 60000);
  WaitForSingleObject(first.process.hProcess, 60000);
  std::error_code ignored;
  fs::remove_all(first.directory, ignored);
  fs::remove_all(second.directory, ignored);
}

// When the match is left the modules go in the official order: the AIModule, its DLL, the TournamentModule, its AI, their DLL.
void the_modules_go_in_the_official_order(const char* self, const std::string& loader, const std::string& module,
                                          const std::string& tournament) {
  SingleGame game = start_single_game(self, std::to_string(GetCurrentProcessId()) + "_order");
  const fs::path module_log = game.directory / "module.log";
  SetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", module_log.string().c_str());
  const PROCESS_INFORMATION process = spawn("\"" + loader + "\" \"" + module + "\" \"" + tournament + "\" --pid " +
                                                std::to_string(game.process.dwProcessId),
                                            nullptr);
  CHECK(wait_for_line(module_log, " frame 3\n", 1));
  std::ofstream(game.directory / "ended");
  CHECK(exit_code_within_a_minute(process) == 0);
  const std::string seen = read(module_log);
  std::size_t at = 0;
  for (const char* line : {" destroy\n", " module detach\n", " tournament module deleted\n", " tournament ai deleted\n",
                           " tournament detach\n"}) {
    const std::size_t found = seen.find(line, at);
    CHECK(found != std::string::npos);
    if (found == std::string::npos) std::cerr << "not after the line before: " << line;
    at = found == std::string::npos ? at : found;
  }
  WaitForSingleObject(game.process.hProcess, 60000);
  std::error_code ignored;
  fs::remove_all(game.directory, ignored);
}

// The referee leaves during the match, or the game ends under it.
void the_referee_runs_the_tournament_module_beside_the_dummy_module(const char* self, const std::string& loader,
                                                                   const std::string& tournament, bool game_ends) {
  const std::string suffix = std::to_string(GetCurrentProcessId()) + (game_ends ? "_game_ends" : "_referee_leaves");
  const fs::path directory = fs::temp_directory_path() / ("bwrapi_loader_test_" + suffix);
  fs::create_directories(directory);
  const fs::path module_log = directory / "module.log";
  const fs::path loader_log = directory / "loader.log";
  SetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", module_log.string().c_str());
  std::ofstream(directory / "bwrapi_bwapi.ai", std::ios::binary) << "tournament=" << tournament << "\n";
  const PROCESS_INFORMATION game = spawn(
      "\"" + std::string(self) + "\" referee-game:" + suffix, nullptr);
  SECURITY_ATTRIBUTES inherit{sizeof(inherit), nullptr, TRUE};
  HANDLE output = CreateFileA(loader_log.string().c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &inherit,
                              CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
  const PROCESS_INFORMATION referee = spawn("\"" + loader + "\" --pid " + std::to_string(game.dwProcessId), output);
  CloseHandle(output);

  CHECK(wait_for_line(module_log, " tournament frame 5 last 0\n", 1));
  const std::string seen = read(module_log);
  CHECK(seen.find(" tournament gameInit\n") < seen.find(" action EnableFlag 0 last 0\n"));
  CHECK(seen.find(" action EnableFlag 1 last 0\n") < seen.find(" tournament start\n"));
  CHECK(read(loader_log).find("as its tournament referee") != std::string::npos);
  if (game_ends) {
    TerminateProcess(game.hProcess, 1);
    CHECK(WaitForSingleObject(referee.hProcess, 60000) == WAIT_OBJECT_0);
    DWORD code = STILL_ACTIVE;
    GetExitCodeProcess(referee.hProcess, &code);
    CHECK(code == 0);
    CHECK(read(loader_log).find("Game exited") != std::string::npos);
    TerminateProcess(referee.hProcess, 1);
    std::error_code ignored;
    fs::remove_all(directory, ignored);
    return;
  }
  TerminateProcess(referee.hProcess, 1);
  WaitForSingleObject(referee.hProcess, 60000);
  bool lost = false;
  for (int round = 0; round < 6000 && !lost; ++round) {
    lost = read(directory / "status.jsonl").find("TournamentLost") != std::string::npos;
    if (!lost) std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  CHECK(lost);
  DWORD code = STILL_ACTIVE;
  GetExitCodeProcess(game.hProcess, &code);
  CHECK(code == STILL_ACTIVE);
  TerminateProcess(game.hProcess, 1);
  WaitForSingleObject(game.hProcess, 60000);
  std::error_code ignored;
  fs::remove_all(directory, ignored);
}

int main(int argc, char** argv) {
  const std::string game_role = "game:";
  const std::string referee_role = "referee-game:";
  if (argc == 2 && std::string(argv[1]).rfind(game_role, 0) == 0)
    return run_game(fs::temp_directory_path() / ("bwrapi_loader_test_" + std::string(argv[1]).substr(game_role.size())));
  if (argc == 2 && std::string(argv[1]).rfind(kSingleGameRole, 0) == 0)
    return run_single_game(fs::temp_directory_path() / ("bwrapi_loader_test_" + std::string(argv[1]).substr(kSingleGameRole.size())));
  if (argc == 2 && std::string(argv[1]).rfind(referee_role, 0) == 0)
    return run_referee_game(fs::temp_directory_path() /
                            ("bwrapi_loader_test_" + std::string(argv[1]).substr(referee_role.size())));
  const fs::path directory = fs::temp_directory_path() / ("bwrapi_loader_test_" + std::to_string(GetCurrentProcessId()));
  if (argc != 5) {
    std::cerr << "usage: bwapi44_loader_test <bwrapi-aimodule-loader.exe> <32-bit module.dll> <bwrapi-tournament-loader.exe> "
                 "<32-bit tournament.dll>\n";
    return 2;
  }
  fs::create_directories(directory);
  const fs::path module_log = directory / "module.log";
  const fs::path loader_log = directory / "loader.log";
  SetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", module_log.string().c_str());

  char self[MAX_PATH]{};
  GetModuleFileNameA(nullptr, self, MAX_PATH);
  const PROCESS_INFORMATION game =
      spawn("\"" + std::string(self) + "\" " + game_role + std::to_string(GetCurrentProcessId()), nullptr);
  SECURITY_ATTRIBUTES inherit{sizeof(inherit), nullptr, TRUE};
  HANDLE output = CreateFileA(loader_log.string().c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &inherit,
                              CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
  const PROCESS_INFORMATION loader = spawn("\"" + std::string(argv[1]) + "\" \"" + argv[2] + "\" --pid " +
                                               std::to_string(game.dwProcessId),
                                           output);
  CloseHandle(output);

  // The server drops the loader in match 1: the loader leaves the match without onEnd, as the official AIModuleLoader does,
  // drops the module and takes the next match on a new connection.
  CHECK(wait_for_line(module_log, " start\n", 2));
  CHECK(wait_for_line(module_log, " destroy\n", 1));
  // The game process ends during match 2: the loader says so and exits with 0.
  CHECK(wait_for_line(module_log, " frame 3\n", 2));
  TerminateProcess(game.hProcess, 1);
  CHECK(WaitForSingleObject(loader.hProcess, 60000) == WAIT_OBJECT_0);
  DWORD code = STILL_ACTIVE;
  GetExitCodeProcess(loader.hProcess, &code);
  CHECK(code == 0);
  const std::string printed = read(loader_log);
  CHECK(count(printed, "Game ended") == 2 && printed.find("Game exited") != std::string::npos);
  CHECK(count(read(module_log), " end ") == 0);
  CHECK(count(read(module_log), " screen 5000,9999 at 3456,3712\n") == 2);
  CHECK(read(directory / "clients.txt") == "1\n1\n");
  if (code != 0) std::cerr << "loader exit code " << code << ", output:\n" << printed;
  TerminateProcess(loader.hProcess, 1);

  std::error_code ignored;
  fs::remove_all(directory, ignored);

  char self_path[MAX_PATH]{};
  GetModuleFileNameA(nullptr, self_path, MAX_PATH);
  the_referee_runs_the_tournament_module_beside_the_dummy_module(self_path, argv[3], argv[4], false);
  the_referee_runs_the_tournament_module_beside_the_dummy_module(self_path, argv[3], argv[4], true);
  a_loader_without_a_pid_stays_with_its_game(self_path, argv[1], argv[2]);
  the_modules_go_in_the_official_order(self_path, argv[3], argv[2], argv[4]);
  return finish();
}
