#include "transport.h"

#include "../loader/common/bwapi_object_names.h"
#include "../loader/common/module_channel.h"
#include "../loader/common/process_exited.h"

#include <BWAPI/Client/GameTable.h>

#include <sddl.h>

#include <algorithm>
#include <cstring>
#include <sstream>

#pragma comment(lib, "advapi32.lib")

namespace BWRAPI::Bwapi44 {

namespace {

constexpr DWORD kPipeBufferBytes = 4096;
constexpr DWORD kPipeTimeoutMs = 3000;

void cancel_and_drain(HANDLE pipe, OVERLAPPED& operation) {
  CancelIoEx(pipe, &operation);
  DWORD ignored = 0;
  GetOverlappedResult(pipe, &operation, &ignored, TRUE);
}

enum class IoWait { Completed, WaitFailed, TimedOut };

// Polls a pending overlapped operation in 10 ms steps and cancels it unless it completed. `error` is set on WaitFailed or when the operation failed.
IoWait wait_pending(HANDLE pipe, HANDLE event, OVERLAPPED& operation, DWORD timeout_ms,
                    DWORD& transferred, bool& ok, DWORD& error) {
  const bool finite_timeout = timeout_ms != INFINITE;
  const ULONGLONG deadline = finite_timeout ? GetTickCount64() + timeout_ms : 0;
  for (;;) {
    DWORD wait_ms = 10;
    if (finite_timeout) {
      const ULONGLONG now = GetTickCount64();
      wait_ms = now >= deadline ? 0 : static_cast<DWORD>(std::min<ULONGLONG>(10, deadline - now));
    }
    const DWORD wait_result = WaitForSingleObject(event, wait_ms);
    if (wait_result == WAIT_OBJECT_0) {
      ok = GetOverlappedResult(pipe, &operation, &transferred, FALSE) != FALSE;
      if (!ok) error = GetLastError();
      return IoWait::Completed;
    }
    if (wait_result == WAIT_FAILED) {
      error = GetLastError();
      cancel_and_drain(pipe, operation);
      return IoWait::WaitFailed;
    }
    if (finite_timeout && GetTickCount64() >= deadline) {
      cancel_and_drain(pipe, operation);
      return IoWait::TimedOut;
    }
  }
}

}

GameTableLease::~GameTableLease() { release(); }

bool GameTableLease::valid() const {
  return table_ != nullptr && table_index_ >= 0 && owns_row_ &&
         table_->gameInstances[table_index_].serverProcessID == owner_pid_;
}

void GameTableLease::set_connected(bool connected) {
  if (valid()) table_->gameInstances[table_index_].isConnected = connected;
}

void GameTableLease::keep_alive() {
  if (valid()) table_->gameInstances[table_index_].lastKeepAliveTime = GetTickCount();
}

bool GameTableLease::open(std::string& error) {
  release();
  owner_pid_ = GetCurrentProcessId();
  table_file_ = CreateFileMappingA(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0,
                                   static_cast<DWORD>(sizeof(BWAPI::GameTable)),
                                   BWRAPI_GAME_TABLE_NAME);
  if (table_file_ == nullptr) {
    error = win_error("CreateFileMapping GameTable");
    return false;
  }
  const DWORD table_error = GetLastError();
  table_ = static_cast<BWAPI::GameTable*>(MapViewOfFile(
      table_file_, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, sizeof(BWAPI::GameTable)));
  if (table_ == nullptr) {
    error = win_error("MapViewOfFile GameTable");
    release();
    return false;
  }
  if (table_error != ERROR_ALREADY_EXISTS) std::memset(table_, 0, sizeof(BWAPI::GameTable));

  free_dead_rows();

  for (int index = 0; index < BWAPI::GameTable::MAX_GAME_INSTANCES; ++index) {
    if (table_->gameInstances[index].serverProcessID == owner_pid_) {
      table_index_ = index;
      break;
    }
  }
  if (table_index_ < 0) {
    for (int index = 0; index < BWAPI::GameTable::MAX_GAME_INSTANCES; ++index) {
      if (table_->gameInstances[index].serverProcessID == 0) {
        table_index_ = index;
        break;
      }
    }
  }
  if (table_index_ < 0) {
    DWORD oldest = table_->gameInstances[0].lastKeepAliveTime;
    table_index_ = 0;
    for (int index = 1; index < BWAPI::GameTable::MAX_GAME_INSTANCES; ++index) {
      if (table_->gameInstances[index].lastKeepAliveTime < oldest) {
        oldest = table_->gameInstances[index].lastKeepAliveTime;
        table_index_ = index;
      }
    }
  }
  table_->gameInstances[table_index_].serverProcessID = owner_pid_;
  table_->gameInstances[table_index_].isConnected = false;
  table_->gameInstances[table_index_].lastKeepAliveTime = GetTickCount();
  owns_row_ = true;
  return true;
}

void GameTableLease::free_dead_rows() {
  if (table_ == nullptr) return;
  for (int index = 0; index < BWAPI::GameTable::MAX_GAME_INSTANCES; ++index) {
    const DWORD server_pid = table_->gameInstances[index].serverProcessID;
    if (server_pid != 0 && server_pid != owner_pid_ && process_exited(server_pid))
      table_->gameInstances[index] = BWAPI::GameInstance();
  }
}

void GameTableLease::release() {
  if (valid()) table_->gameInstances[table_index_] = BWAPI::GameInstance();
  owns_row_ = false;
  table_index_ = -1;
  if (table_ != nullptr) UnmapViewOfFile(table_);
  if (table_file_ != nullptr && table_file_ != INVALID_HANDLE_VALUE)
    CloseHandle(table_file_);
  table_ = nullptr;
  table_file_ = nullptr;
  owner_pid_ = 0;
}

MessagePipe::~MessagePipe() { close(); }

bool MessagePipe::open(const std::string& name, std::string& error) {
  close();
  name_ = name;
  io_event_ = CreateEventA(nullptr, TRUE, FALSE, nullptr);
  if (io_event_ == nullptr) {
    error = win_error("CreateEvent protocol I/O");
    return false;
  }
  return create(error);
}

bool MessagePipe::create(std::string& error) {
  if (pipe_ != nullptr) return true;
  // BWAPI's server makes its pipe with these instances, buffer sizes, default timeout and a DACL that grants everyone all
  // access; it goes on without the DACL when that cannot be made.
  PSECURITY_DESCRIPTOR descriptor = nullptr;
  ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;GA;;;WD)", SDDL_REVISION_1, &descriptor, nullptr);
  SECURITY_ATTRIBUTES attributes{sizeof(attributes), descriptor, FALSE};
  pipe_ = CreateNamedPipeA(name_.c_str(),
                           PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                           PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT,
                           PIPE_UNLIMITED_INSTANCES, kPipeBufferBytes, kPipeBufferBytes, kPipeTimeoutMs, &attributes);
  if (descriptor != nullptr) LocalFree(descriptor);
  if (pipe_ == INVALID_HANDLE_VALUE) {
    error = win_error("CreateNamedPipe");
    pipe_ = nullptr;
    return false;
  }
  return true;
}

AcceptResult MessagePipe::accept(std::string& error) {
  if (connected_) return AcceptResult::Connected;
  if (!create(error)) return AcceptResult::Failed;
  // The listening pipe does not block: ERROR_PIPE_LISTENING while no client is there.
  OVERLAPPED connect_operation{};
  const BOOL connected_now = ConnectNamedPipe(pipe_, &connect_operation);
  const DWORD connect_error = connected_now ? ERROR_SUCCESS : GetLastError();
  if (connected_now || connect_error == ERROR_PIPE_CONNECTED) {
    DWORD mode = PIPE_READMODE_MESSAGE | PIPE_WAIT;
    if (!SetNamedPipeHandleState(pipe_, &mode, nullptr, nullptr)) {
      error = win_error("SetNamedPipeHandleState");
      disconnect();
      return AcceptResult::Failed;
    }
    connected_ = true;
    return AcceptResult::Connected;
  }
  if (connect_error == ERROR_PIPE_LISTENING) return AcceptResult::NoClient;
  if (connect_error == ERROR_IO_PENDING) {
    cancel_and_drain(pipe_, connect_operation);
    return AcceptResult::NoClient;
  }
  if (connect_error == ERROR_NO_DATA) {
    // A client that connected and closed before the accept leaves the pipe unusable until disconnected.
    disconnect();
    return create(error) ? AcceptResult::NoClient : AcceptResult::Failed;
  }
  error = "ConnectNamedPipe failed (" + std::to_string(connect_error) + ")";
  return AcceptResult::Failed;
}

bool MessagePipe::waiting() const {
  if (pipe_ == nullptr || !connected_) return false;
  DWORD available = 0;
  if (!PeekNamedPipe(pipe_, nullptr, 0, nullptr, &available, nullptr)) return true;
  return available > 0;
}

bool MessagePipe::gone() const {
  DWORD available = 0;
  return pipe_ != nullptr && connected_ && !PeekNamedPipe(pipe_, nullptr, 0, nullptr, &available, nullptr);
}

ClientReceiveResult MessagePipe::receive(DWORD timeout_ms, int& code, std::string& error) {
  if (pipe_ == nullptr || !connected_) {
    error = "BWAPI client pipe is not connected";
    return ClientReceiveResult::Failed;
  }
  ResetEvent(io_event_);
  DWORD read = 0;
  int candidate = 0;
  OVERLAPPED read_operation{};
  read_operation.hEvent = io_event_;
  const BOOL read_now = ReadFile(pipe_, &candidate, sizeof(candidate), &read, &read_operation);
  DWORD last_error = read_now ? ERROR_SUCCESS : GetLastError();
  bool read_complete = false;
  if (read_now) {
    read_complete = GetOverlappedResult(pipe_, &read_operation, &read, FALSE);
    if (!read_complete) last_error = GetLastError();
  } else if (last_error == ERROR_IO_PENDING) {
    switch (wait_pending(pipe_, io_event_, read_operation, timeout_ms, read, read_complete, last_error)) {
      case IoWait::WaitFailed:
        error = "waiting for the BWAPI client's update failed (Windows error " + std::to_string(last_error) + ")";
        return ClientReceiveResult::Failed;
      case IoWait::TimedOut:
        error = "the BWAPI client did not answer in time (no update within the timeout)";
        return ClientReceiveResult::Failed;
      case IoWait::Completed:
        break;
    }
  }
  if (!read_complete) {
    error = "BWAPI::Client disconnected (Windows error " + std::to_string(last_error) + ")";
    disconnect();
    return ClientReceiveResult::Disconnected;
  }
  code = candidate;
  return ClientReceiveResult::Update;
}

ClientSendResult MessagePipe::send(int code, DWORD timeout_ms, std::string& error) {
  if (pipe_ == nullptr || !connected_) {
    error = "BWAPI client pipe is not connected";
    return ClientSendResult::Failed;
  }
  ResetEvent(io_event_);
  DWORD written = 0;
  OVERLAPPED write_operation{};
  write_operation.hEvent = io_event_;
  bool write_ok = WriteFile(pipe_, &code, sizeof(code), &written, &write_operation) != FALSE;
  DWORD write_error = write_ok ? ERROR_SUCCESS : GetLastError();
  if (!write_ok && write_error == ERROR_IO_PENDING) {
    if (wait_pending(pipe_, io_event_, write_operation, timeout_ms, written, write_ok, write_error) ==
        IoWait::TimedOut) {
      error = "the BWAPI client did not take the game's ready message in time";
      return ClientSendResult::Failed;
    }
  } else if (write_ok) {
    write_ok = GetOverlappedResult(pipe_, &write_operation, &written, FALSE) != FALSE;
    if (!write_ok) write_error = GetLastError();
  }
  if (write_ok && written != sizeof(code)) write_error = ERROR_WRITE_FAULT;
  if (!write_ok || written != sizeof(code)) {
    error = "sending the ready message to the BWAPI client failed (Windows error " + std::to_string(write_error) + ")";
    if (write_error == ERROR_BROKEN_PIPE || write_error == ERROR_PIPE_NOT_CONNECTED ||
        write_error == ERROR_NO_DATA) {
      disconnect();
      return ClientSendResult::Disconnected;
    }
    return ClientSendResult::Failed;
  }
  return ClientSendResult::Ready;
}

void MessagePipe::disconnect() {
  if (pipe_ != nullptr && pipe_ != INVALID_HANDLE_VALUE) {
    DisconnectNamedPipe(pipe_);
    CloseHandle(pipe_);
  }
  pipe_ = nullptr;
  connected_ = false;
}

void MessagePipe::close() {
  disconnect();
  if (io_event_ != nullptr) CloseHandle(io_event_);
  io_event_ = nullptr;
}

GameDataTransport::~GameDataTransport() { close(); }

namespace {

void start_data(BWAPI::GameData& data) {
  data.client_version = static_cast<int>(kClientVersion);
  Bwapi44Module::module_channel(data).layout = Bwapi44Module::kChannelLayout;
  data.revision = kBwapiRevision;
  data.hasLatCom = true;
  data.hasGUI = true;
}

}

void GameDataTransport::open_local() {
  close();
  local_ = Bwapi44Module::new_game_data();
  data_ = local_.get();
  start_data(*data_);
}

bool GameDataTransport::open(GameTableLease& table_lease, std::string& error) {
  close();
  if (!table_lease.valid()) {
    error = "GameTable lease is not active";
    return false;
  }
  table_lease_ = &table_lease;
  std::ostringstream mapping_name;
  mapping_name << BWRAPI_GAME_DATA_NAME_PREFIX << GetCurrentProcessId();
  data_file_ = CreateFileMappingA(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0,
                                  static_cast<DWORD>(Bwapi44Module::kGameDataMappingSize),
                                  mapping_name.str().c_str());
  if (data_file_ == nullptr) {
    error = win_error("CreateFileMapping GameData");
    close();
    return false;
  }
  // Always initialize the mapping, including ERROR_ALREADY_EXISTS, so a recycled PID cannot expose old data.
  data_ = static_cast<BWAPI::GameData*>(MapViewOfFile(
      data_file_, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, Bwapi44Module::kGameDataMappingSize));
  if (data_ == nullptr) {
    error = win_error("MapViewOfFile GameData");
    close();
    return false;
  }
  std::memset(data_, 0, Bwapi44Module::kGameDataMappingSize);
  start_data(*data_);

  std::ostringstream pipe_name;
  pipe_name << BWRAPI_PIPE_NAME_PREFIX << GetCurrentProcessId();
  if (!pipe_.open(pipe_name.str(), error)) {
    close();
    return false;
  }
  return true;
}

AcceptResult GameDataTransport::accept(std::string& error) {
  if (local_) return AcceptResult::NoClient;
  if (table_lease_ == nullptr || !table_lease_->valid() || data_ == nullptr) {
    error = "GameData transport is not open";
    return AcceptResult::Failed;
  }
  if (pipe_.connected()) {
    error = "BWAPI::Client is already connected";
    return AcceptResult::Failed;
  }
  table_lease_->keep_alive();
  const AcceptResult accepted = pipe_.accept(error);
  if (accepted != AcceptResult::Connected) return accepted;
  data_->stringCount = 0;
  data_->shapeCount = 0;
  data_->commandCount = 0;
  data_->unitCommandCount = 0;
  table_lease_->set_connected(true);
  return AcceptResult::Connected;
}

bool GameDataTransport::update_waiting() const { return pipe_.waiting(); }

bool GameDataTransport::client_gone() const { return pipe_.gone(); }

ClientReceiveResult GameDataTransport::receive_update(DWORD timeout_ms, int& code, std::string& error) {
  const ClientReceiveResult result = pipe_.receive(timeout_ms, code, error);
  if (result == ClientReceiveResult::Disconnected && table_lease_ != nullptr) table_lease_->set_connected(false);
  return result;
}

ClientSendResult GameDataTransport::send_ready(std::string& error) {
  const ClientSendResult result = pipe_.send(2, INFINITE, error);
  if (result == ClientSendResult::Disconnected && table_lease_ != nullptr) table_lease_->set_connected(false);
  return result;
}

void GameDataTransport::keep_alive() {
  if (table_lease_ != nullptr) table_lease_->keep_alive();
}

void GameDataTransport::disconnect_client() {
  if (table_lease_ != nullptr) table_lease_->set_connected(false);
  pipe_.disconnect();
}

void GameDataTransport::close() {
  disconnect_client();
  pipe_.close();
  if (data_ != nullptr) UnmapViewOfFile(data_);
  if (data_file_ != nullptr && data_file_ != INVALID_HANDLE_VALUE)
    CloseHandle(data_file_);
  data_ = nullptr;
  data_file_ = nullptr;
  table_lease_ = nullptr;
  local_.reset();
}

}
