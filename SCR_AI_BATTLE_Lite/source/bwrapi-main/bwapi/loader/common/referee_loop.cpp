#include "referee_loop.h"

#include "bwapi_object_names.h"
#include "module_channel.h"
#include "module_host.h"
#include "target_game.h"
#include "text.h"

#include <BWAPI/Client/GameTable.h>

#include <chrono>
#include <cstring>
#include <iostream>
#include <string>
#include <thread>

namespace Bwapi44Loader {

namespace {

using BWRAPI::Bwapi44Module::ModuleChannel;
using BWRAPI::Bwapi44Module::ModuleMatch;

struct Connection {
  DWORD pid = 0;
  HANDLE pipe = INVALID_HANDLE_VALUE;
  HANDLE mapping = nullptr;
  BWAPI::GameData* data = nullptr;

  ~Connection() {
    if (data != nullptr) UnmapViewOfFile(data);
    if (mapping != nullptr) CloseHandle(mapping);
    if (pipe != INVALID_HANDLE_VALUE) CloseHandle(pipe);
  }
};

bool open_pipe(DWORD pid, Connection& connection) {
  const HANDLE pipe = CreateFileA(referee_pipe_name(pid).c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0,
                                  nullptr);
  if (pipe == INVALID_HANDLE_VALUE) return false;
  DWORD mode = PIPE_READMODE_MESSAGE;
  SetNamedPipeHandleState(pipe, &mode, nullptr, nullptr);
  connection.pid = pid;
  connection.pipe = pipe;
  return true;
}

bool open_any_pipe(Connection& connection) {
  const HANDLE table_file = OpenFileMappingA(FILE_MAP_READ, FALSE, BWRAPI_GAME_TABLE_NAME);
  if (table_file == nullptr) return false;
  const auto* table =
      static_cast<const BWAPI::GameTable*>(MapViewOfFile(table_file, FILE_MAP_READ, 0, 0, sizeof(BWAPI::GameTable)));
  bool opened = false;
  for (int index = 0; table != nullptr && !opened && index < BWAPI::GameTable::MAX_GAME_INSTANCES; ++index) {
    const DWORD pid = table->gameInstances[index].serverProcessID;
    opened = pid != 0 && open_pipe(pid, connection);
  }
  if (table != nullptr) UnmapViewOfFile(table);
  CloseHandle(table_file);
  return opened;
}

[[noreturn]] void game_exited() {
  std::cout << "Game exited" << std::endl;
  ExitProcess(0);
}

// `game`, once there was a connection, is the game's process: its end ends the referee.
void connect(DWORD game_pid, HANDLE game, Connection& connection) {
  std::cout << "Connecting..." << std::endl;
  for (int attempts = 0; !(game_pid != 0 ? open_pipe(game_pid, connection) : open_any_pipe(connection)); ++attempts) {
    if (game != nullptr) {
      if (WaitForSingleObject(game, 1000) == WAIT_OBJECT_0) game_exited();
      continue;
    }
    if (game_pid != 0 && process_exited(game_pid))
      fail({kExitServerNotFound, "StarCraft process " + std::to_string(game_pid) +
                                     " is not running, so there is no BWAPI server to connect to."});
    if (attempts % 10 == 0)
      std::cerr << "bwrapi-loader: waiting for a BWAPI server"
                << (game_pid != 0 ? " in StarCraft process " + std::to_string(game_pid) : std::string())
                << " (its tournament referee pipe is not there or another referee has it)" << std::endl;
    std::this_thread::sleep_for(std::chrono::milliseconds(1000));
  }
  connection.mapping = OpenFileMappingA(FILE_MAP_READ | FILE_MAP_WRITE, FALSE,
                                        (BWRAPI_GAME_DATA_NAME_PREFIX + std::to_string(connection.pid)).c_str());
  if (connection.mapping != nullptr)
    connection.data = static_cast<BWAPI::GameData*>(MapViewOfFile(connection.mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0,
                                                                  BWRAPI::Bwapi44Module::kGameDataMappingSize));
  if (connection.data == nullptr)
    fail({kExitServerNotFound, "the shared memory of StarCraft process " + std::to_string(connection.pid) +
                                   " cannot be opened: " + windows_message(GetLastError())});
  if (connection.data->client_version != BWRAPI::Bwapi44Module::kClientVersion)
    fail({kExitServerIncompatible,
          "the BWAPI server and this loader speak different client versions. The loader is built for BWAPI 4.4 "
          "(client version " + std::to_string(BWRAPI::Bwapi44Module::kClientVersion) + "); the server reports " + std::to_string(connection.data->client_version) + "."});
  check_release(*connection.data);
  std::cout << "Connected to StarCraft process " << connection.pid << " as its tournament referee" << std::endl;
}

void answer(ModuleMatch& match, BWAPI::GameData& data, std::int32_t code) {
  ModuleChannel& channel = BWRAPI::Bwapi44Module::module_channel(data);
  switch (code) {
    case BWRAPI::Bwapi44Module::kRefereeLoad: {
      match.close();
      match.open(&data);
      const std::string path(channel.tournament_path, strnlen(channel.tournament_path, sizeof(channel.tournament_path)));
      const auto result = match.load_tournament(BWRAPI::Bwapi44Text::wide_from_utf8(path));
      channel.load_status = static_cast<std::int32_t>(result.status);
      channel.load_error = result.error;
      std::memset(channel.load_missing, 0, sizeof(channel.load_missing));
      result.missing.copy(channel.load_missing, sizeof(channel.load_missing) - 1);
      if (match.tournament_loaded()) {
        std::cout << "loaded the TournamentModule " << path << std::endl;
      } else {
        std::cout << "the TournamentModule " << path << " did not load" << std::endl;
        match.close();
      }
      break;
    }
    case BWRAPI::Bwapi44Module::kRefereeEvents:
      match.tournament_events();
      break;
    case BWRAPI::Bwapi44Module::kRefereeJudge:
      match.judge();
      break;
    case BWRAPI::Bwapi44Module::kRefereeAdvertise:
      match.first_advertisement();
      break;
    case BWRAPI::Bwapi44Module::kRefereeRelease:
      match.close();
      break;
    default:
      break;
  }
}

}  // namespace

void run_referee(DWORD game_pid) {
  HANDLE game = nullptr;
  for (;;) {
    Connection connection;
    connect(game_pid, game, connection);
    if (game == nullptr) game = OpenProcess(SYNCHRONIZE, FALSE, connection.pid);
    {
      ModuleMatch match;
      for (;;) {
        std::int32_t code = 0;
        DWORD moved = 0;
        if (!ReadFile(connection.pipe, &code, sizeof(code), &moved, nullptr) || moved != sizeof(code)) break;
        answer(match, *connection.data, code);
        const std::int32_t done = 1;
        if (!WriteFile(connection.pipe, &done, sizeof(done), &moved, nullptr)) break;
      }
    }
    std::cout << "Reconnecting..." << std::endl;
    game_pid = connection.pid;
  }
}

}  // namespace Bwapi44Loader
