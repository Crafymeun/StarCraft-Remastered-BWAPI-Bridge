#pragma once

#include "common.h"

namespace BWAPI {
struct GameTable;
}

namespace BWRAPI::Bwapi44 {

enum class ClientReceiveResult { Update, Disconnected, Failed };
enum class ClientSendResult { Ready, Disconnected, Failed };
enum class AcceptResult { Connected, NoClient, Failed };

class GameTableLease {
 public:
  GameTableLease() = default;
  ~GameTableLease();
  GameTableLease(const GameTableLease&) = delete;
  GameTableLease& operator=(const GameTableLease&) = delete;

  bool open(std::string& error);
  void release();
  void free_dead_rows();
  bool valid() const;
  void set_connected(bool connected);
  void keep_alive();

 private:
  HANDLE table_file_ = nullptr;
  BWAPI::GameTable* table_ = nullptr;
  int table_index_ = -1;
  DWORD owner_pid_ = 0;
  bool owns_row_ = false;
};

// One message-mode pipe end with BWAPI's server settings, read and written as BWAPI's protocol does: an int per message.
class MessagePipe {
 public:
  MessagePipe() = default;
  ~MessagePipe();
  MessagePipe(const MessagePipe&) = delete;
  MessagePipe& operator=(const MessagePipe&) = delete;

  bool open(const std::string& name, std::string& error);
  AcceptResult accept(std::string& error);
  ClientReceiveResult receive(DWORD timeout_ms, int& code, std::string& error);
  ClientSendResult send(int code, DWORD timeout_ms, std::string& error);
  bool waiting() const;
  bool gone() const;
  void disconnect();
  void close();
  bool connected() const { return connected_; }

 private:
  bool create(std::string& error);

  std::string name_;
  HANDLE pipe_ = nullptr;
  HANDLE io_event_ = nullptr;
  bool connected_ = false;
};

class GameDataTransport {
 public:
  GameDataTransport() = default;
  ~GameDataTransport();
  GameDataTransport(const GameDataTransport&) = delete;
  GameDataTransport& operator=(const GameDataTransport&) = delete;

  bool open(GameTableLease& table_lease, std::string& error);
  // [config] shared_memory = OFF: GameData in this process only, which no client reaches.
  void open_local();
  AcceptResult accept(std::string& error);
  ClientReceiveResult receive_update(DWORD timeout_ms, int& code, std::string& error);
  bool update_waiting() const;
  bool client_gone() const;
  // Waits as long as the client takes, as the official server's blocking write does: a client that ends breaks the pipe.
  ClientSendResult send_ready(std::string& error);
  void keep_alive();
  void disconnect_client();
  void close();

  BWAPI::GameData* data() const { return data_; }
  bool connected() const { return pipe_.connected(); }

 private:
  GameTableLease* table_lease_ = nullptr;
  HANDLE data_file_ = nullptr;
  MessagePipe pipe_;
  BWAPI::GameData* data_ = nullptr;
  Bwapi44Module::GameDataBlock local_;
};

}
