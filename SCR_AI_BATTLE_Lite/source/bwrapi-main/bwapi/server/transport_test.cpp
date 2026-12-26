#include "transport.h"
#include "bwapi44_check.h"
#include "../loader/common/bwapi_object_names.h"

#include <BWAPI/Client/GameTable.h>

#include <iostream>
#include <string>

namespace {

PROCESS_INFORMATION spawn_sleeper() {
  char command[] = "cmd.exe /c ping -n 30 127.0.0.1 > nul";
  STARTUPINFOA startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  if (!CreateProcessA(nullptr, command, nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &startup, &process))
    std::cerr << "cannot start a process to stand for a running game\n";
  return process;
}

}

int main() {
  using BWRAPI::Bwapi44::GameTableLease;
  constexpr int rows = BWAPI::GameTable::MAX_GAME_INSTANCES;

  HANDLE mapping = CreateFileMappingA(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0, sizeof(BWAPI::GameTable),
                                      BWRAPI_GAME_TABLE_NAME);
  auto* table = static_cast<BWAPI::GameTable*>(MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(BWAPI::GameTable)));
  CHECK(table != nullptr);
  if (table == nullptr) return 1;
  *table = BWAPI::GameTable();

  const PROCESS_INFORMATION running = spawn_sleeper();
  const PROCESS_INFORMATION other = spawn_sleeper();
  for (int index = 0; index < rows; ++index) {
    table->gameInstances[index].serverProcessID = index % 2 == 0 ? running.dwProcessId : other.dwProcessId;
    table->gameInstances[index].isConnected = true;
    table->gameInstances[index].lastKeepAliveTime = 1000 + 10 * (index == 5 ? 0 : index + 1);
  }

  {
    GameTableLease ninth;
    std::string error;
    CHECK(ninth.open(error));
    CHECK(ninth.valid() && table->gameInstances[5].serverProcessID == GetCurrentProcessId() &&
              !table->gameInstances[5].isConnected);
    int others = 0;
    for (int index = 0; index < rows; ++index)
      if (index != 5 && table->gameInstances[index].serverProcessID != GetCurrentProcessId()) ++others;
    CHECK(others == rows - 1);
  }
  CHECK(table->gameInstances[5].serverProcessID == 0);

  TerminateProcess(other.hProcess, 0);
  WaitForSingleObject(other.hProcess, 5000);
  {
    GameTableLease next;
    std::string error;
    CHECK(next.open(error));
    CHECK(next.valid() && table->gameInstances[1].serverProcessID == GetCurrentProcessId());
  }

  {
    using BWRAPI::Bwapi44::AcceptResult;
    GameTableLease lease;
    BWRAPI::Bwapi44::GameDataTransport transport;
    std::string error;
    CHECK(lease.open(error) && transport.open(lease, error));
    CHECK(BWRAPI::Bwapi44Module::module_channel(*transport.data()).layout == BWRAPI::Bwapi44Module::kChannelLayout);
    CHECK(transport.accept(error) == AcceptResult::NoClient);
    const std::string name = BWRAPI_PIPE_NAME_PREFIX + std::to_string(GetCurrentProcessId());
    HANDLE first = CreateFileA(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr);
    CHECK(first != INVALID_HANDLE_VALUE);
    CHECK(transport.accept(error) == AcceptResult::Connected);
    const unsigned char one_byte_update = 1;
    DWORD written = 0;
    CHECK(WriteFile(first, &one_byte_update, 1, &written, nullptr) && written == 1);
    CHECK(transport.update_waiting());
    int code = 0;
    CHECK(transport.receive_update(1000, code, error) == BWRAPI::Bwapi44::ClientReceiveResult::Update && code == 1);
    HANDLE second = CreateFileA(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr);
    const DWORD second_error = GetLastError();
    CHECK(second == INVALID_HANDLE_VALUE && second_error == ERROR_PIPE_BUSY);
    if (first != INVALID_HANDLE_VALUE) CloseHandle(first);
    if (second != INVALID_HANDLE_VALUE) CloseHandle(second);
  }

  TerminateProcess(running.hProcess, 0);
  CloseHandle(running.hProcess);
  CloseHandle(running.hThread);
  CloseHandle(other.hProcess);
  CloseHandle(other.hThread);
  UnmapViewOfFile(table);
  CloseHandle(mapping);
  return BWRAPI::Bwapi44::Test::finish();
}
