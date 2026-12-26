#pragma once

#include "transport.h"

#include "../loader/common/module_channel.h"

#include <algorithm>
#include <functional>
#include <vector>

namespace BWRAPI::Bwapi44 {

// Whether a connecting client runs asynchronous rounds.
struct ClientMode {
  bool async = false;
};

// The BWAPI client on the official GameData and pipe: what it declared itself to be, which rounds it runs, and the commands of an
// asynchronous round that wait to be drained.
class ClientSession {
 public:
  bool open(bool shared, std::string& error) {
    if (!shared) {
      transport_.open_local();
      return true;
    }
    if (!table_.open(error)) {
      error = "official GameTable setup failed: " + error;
      return false;
    }
    if (!transport_.open(table_, error)) {
      error = "official GameData setup failed: " + error;
      table_.release();
      return false;
    }
    return true;
  }
  void close() {
    transport_.close();
    table_.release();
  }
  GameDataTransport& transport() { return transport_; }
  const GameDataTransport& transport() const { return transport_; }
  void free_dead_rows() { table_.free_dead_rows(); }
  BWAPI::GameData& data() const { return *transport_.data(); }
  bool connected() const { return transport_.connected(); }

  void set_mode_source(std::function<ClientMode()> source) { mode_source_ = std::move(source); }
  ClientMode mode() const { return mode_source_ ? mode_source_() : ClientMode{}; }

  void attach(ClientMode mode, Bwapi44Module::ModuleHostKind host) {
    rounds_ = mode.async ? Rounds::Async : Rounds::Sync;
    host_ = host;
  }
  void detach() {
    rounds_ = Rounds::Sync;
    host_ = Bwapi44Module::ModuleHostKind::Bot;
  }
  bool async() const { return rounds_ != Rounds::Sync; }
  bool module_host() const { return host_ != Bwapi44Module::ModuleHostKind::Bot; }
  bool tournament_host() const { return host_ == Bwapi44Module::ModuleHostKind::TournamentModule; }

  // An asynchronous client's update is out from the ready until it is taken.
  void await_update() { rounds_ = Rounds::AsyncAwaiting; }
  void update_taken() { rounds_ = Rounds::Async; }
  bool awaiting() const { return rounds_ == Rounds::AsyncAwaiting; }
  bool busy() const { return awaiting() && !transport_.update_waiting(); }

  void ready_sent() { ready_tick_ = GetTickCount(); }
  DWORD since_ready() const { return GetTickCount() - ready_tick_; }
  // Whether this connection follows an earlier one.
  bool note_connection() {
    const bool again = connected_once_;
    connected_once_ = true;
    return again;
  }

  // The commands of an update taken ahead of its frame wait for the projection, which clears what the client wrote.
  bool drain_due() const { return drain_due_; }
  void defer_drain() { drain_due_ = true; }
  void drain_done() { drain_due_ = false; }
  void hold_commands(const BWAPI::GameData& data) {
    if (!drain_due_) return;
    held_commands_ = std::clamp(data.commandCount, 0, BWAPI::GameData::MAX_COMMANDS);
    held_unit_commands_ = std::clamp(data.unitCommandCount, 0, BWAPI::GameData::MAX_UNIT_COMMANDS);
    held_strings_ = data.stringCount;
    commands_.assign(data.commands, data.commands + held_commands_);
    unit_commands_.assign(data.unitCommands, data.unitCommands + held_unit_commands_);
  }
  void restore_commands(BWAPI::GameData& data) const {
    if (!drain_due_) return;
    std::copy(commands_.begin(), commands_.end(), data.commands);
    std::copy(unit_commands_.begin(), unit_commands_.end(), data.unitCommands);
    data.commandCount = held_commands_;
    data.unitCommandCount = held_unit_commands_;
    data.stringCount = held_strings_;
  }

 private:
  enum class Rounds { Sync, Async, AsyncAwaiting };

  // The transport refers to the row, so it is declared after it and goes first.
  GameTableLease table_;
  GameDataTransport transport_;
  Rounds rounds_ = Rounds::Sync;
  Bwapi44Module::ModuleHostKind host_ = Bwapi44Module::ModuleHostKind::Bot;
  DWORD ready_tick_ = 0;
  bool connected_once_ = false;
  bool drain_due_ = false;
  int held_commands_ = 0;
  int held_unit_commands_ = 0;
  int held_strings_ = 0;
  std::vector<BWAPIC::Command> commands_;
  std::vector<BWAPIC::UnitCommand> unit_commands_;
  std::function<ClientMode()> mode_source_;
};

}
