#pragma once

#include <windows.h>
#include <BWAPI.h>
#include <BWAPI/Client.h>

#include <iostream>
#include <string>

#include "module_channel.h"
#include "module_check.h"
#include "process_exited.h"

namespace BWAPI {
// Defined in the patched BWAPIClient (bwapi/cmake/stage_bwapi44_client.cmake); 0 takes any free server.
extern DWORD bwrapi_target_server_pid;
extern DWORD bwrapi_connected_server_pid;
extern int bwrapi_connect_failure;
}  // namespace BWAPI

namespace Bwapi44Loader {

enum ConnectFailure : int {
  kConnectNoGameTable = 1,
  kConnectNoFreeServer = 2,
  kConnectVersionMismatch = 4,
};

inline void check_release(BWAPI::GameData& data) {
  if (BWRAPI::Bwapi44Module::module_channel(data).layout != BWRAPI::Bwapi44Module::kChannelLayout) {
    fail({kExitServerIncompatible,
          "the BWAPI server and this loader are of different releases: use the server and the loader of one release"});
  }
}

inline void connect_retry(DWORD connected_server) {
  if (BWAPI::bwrapi_connect_failure == kConnectVersionMismatch) {
    fail({kExitServerIncompatible,
          "the BWAPI server and this loader speak different client versions. The loader is built for BWAPI 4.4 "
          "(client version " + std::to_string(BWRAPI::Bwapi44Module::kClientVersion) + "); the server above reports another one."});
  }
  if (connected_server != 0) {
    if (process_exited(connected_server)) {
      std::cout << "Game exited" << std::endl;
      ExitProcess(0);
    }
    return;
  }
  const DWORD target = BWAPI::bwrapi_target_server_pid;
  if (target != 0 && process_exited(target)) {
    fail({kExitServerNotFound, "StarCraft process " + std::to_string(target) +
                                   " is not running, so there is no BWAPI server to connect to."});
  }
  static int attempts = 0;
  if (attempts++ % 10 == 0) {
    std::cerr << "bwrapi-loader: waiting for a BWAPI server"
              << (target != 0 ? " in StarCraft process " + std::to_string(target) : std::string())
              << (BWAPI::bwrapi_connect_failure == kConnectNoGameTable
                      ? " (no game has one yet: put the server into the game with the launcher)"
                      : BWAPI::bwrapi_connect_failure == kConnectNoFreeServer
                            ? " (none is free: another client may be connected to it)"
                            : "")
              << std::endl;
  }
}

}  // namespace Bwapi44Loader
