#pragma once

#include "apm.h"
#include "client_session.h"
#include "command.h"
#include "command_check.h"
#include "common.h"
#include "console.h"
#include "events.h"
#include "module_session.h"
#include "projection.h"
#include "transport.h"

#include <cstdint>
#include <filesystem>
#include <functional>
#include <optional>
#include <string>

namespace BWRAPI::Bwapi44 {

// A synchronous round waits for the client's update; an asynchronous one only sends the ready, and the first frame after the update executes its commands.
// The driver serializes calls: the game thread's frame callback drives match frames, its own thread everything else.
// The server follows one match from its first frame to its end and hands each frame to what holds it: the client, the module of this process or the referee.
class BwapiServer {
 public:
  BwapiServer(DWORD game_pid, StatusWriter& status);
  BwapiServer(const BwapiServer&) = delete;
  BwapiServer& operator=(const BwapiServer&) = delete;

  bool open(std::string& error);

  // Runs the first round (which waits in both modes) of a waiting client; returns at once without one.
  AcceptResult accept(CommandSink* sink, std::string& error);
  void set_mode_source(std::function<ClientMode()> source) { client_.set_mode_source(std::move(source)); }
  bool async() const { return client_.async(); }
  bool module_client() const { return client_.module_host(); }
  // A module's players outside the GameData read the slot sources; so does the first frame of a match, where modules load.
  bool reads_slot_players() const { return !attached() || modules_.holds_match() || client_.module_host(); }
  // The server's first frame of a match numbers the units of the match's first frame first.
  bool starts_match() const { return !events_.match_active(); }
  bool client_busy() const { return client_.busy(); }
  bool connected() const { return client_.connected(); }
  // A client, a module in this process or a TournamentModule has the match; nothing else is accepted while it does.
  bool attached() const { return client_.connected() || modules_.holds_match(); }
  // A referee that connects takes the TournamentModule the match waits for on its next frame, or serves from the next match start.
  bool accept_referee();
  void set_module_override(std::filesystem::path path) { modules_.set_override(std::move(path)); }
  bool match_begun(std::uint32_t match_id) const { return match_id == begun_match_; }
  void keep_alive() { client_.transport().keep_alive(); }
  void free_dead_rows() { client_.free_dead_rows(); }
  bool client_gone() const { return client_.transport().client_gone(); }
  void set_input(std::function<void(BWAPI::GameData&)> input) { input_ = std::move(input); }
  // Receives each client update's GameData before its shapes are cleared, null when the client leaves.
  void set_draw(std::function<void(const BWAPI::GameData*)> draw) { draw_ = std::move(draw); }
  void drop_client();

  // A frame that stands still (paused, replay at its end) is called again on every loop; a client that connects meanwhile gets the standing frame.
  bool frame(const BwrFrame& frame, CommandSink* sink, std::string& error);
  bool menu(CommandSink* sink, bool& idle, std::string& error);

  // A line the official server would run itself runs with the client's next update and never reaches it; the rest become events of the next round.
  void queue_chat(bool sent, std::uint32_t player, const std::string& text);

  bool match_ended(std::uint32_t match_id) const { return ended_match_ == match_id; }

  // With no client the driver runs recognized chat commands; other typed lines are chat only while user input is enabled.
  bool has_chat_commands() const { return console_.has_lines(); }
  void run_chat_commands(CommandSink* sink);
  void forget_held_chat() { events_.drop_held_chat(); }

  // Sets GUI, flags and speeds and says what the official server says when its module starts. A match whose module did not start turns on every flag.
  void begin_match(const BwrFrame& frame, CommandSink* sink, bool attended);
  // The tournament advertisement and the /grid and /fps overlays.
  void unattended_frame(const BwrFrame& frame, CommandSink* sink);
  bool overlays_active() const { return console_.overlays_active(); }

 private:
  // Server::processCommands: BWAPI is in game for the match's last update and out of it for the menu update that follows.
  struct RoundScope {
    bool in_game = true;
    bool in_match = true;
  };

  void reset_state();
  void reset_client();
  bool deliver_ready(bool& alive, std::string& error);
  bool receive_completion(CommandSink* sink, bool& alive, std::string& error, bool defer = false);
  void complete_update(CommandSink* sink, bool defer);
  void drain_commands(CommandSink* sink, const RoundScope& scope);
  void write_server_commands();
  void flush_server_commands(CommandSink* sink);
  bool call_referee(bool (Referee::*call)());
  void lose_referee();
  void take_referee(const BwrFrame& frame);
  bool round(CommandSink* sink, std::string& error, const RoundScope& scope = {}, const BwrFrame* frame = nullptr);
  bool collect(CommandSink* sink, bool wait, bool& busy, std::string& error, bool defer = false);
  bool end_match(CommandSink* sink, std::string& error);
  void reset_frame_state();
  bool settle_earlier_match(const BwrFrame& frame, CommandSink* sink, bool& busy, std::string& error);
  bool check_match_end(const BwrFrame& frame, bool match_start, CommandSink* sink, std::string& error, bool& done);
  bool deliver_frame(const BwrFrame& frame, bool match_start, CommandSink* sink, std::string& error);
  bool project_frame(const BwrFrame& frame, BWAPI::GameData& data, std::string& error, bool live);
  void publish_apm(BWAPI::GameData& data, CommandSink* sink);
  void write_heartbeat();
  bool finish_match(const BwrFrame& frame, bool win, CommandSink* sink, std::string& error);
  void reset_game_speed(CommandSink* sink);
  void observe_save(const BwrFrame& frame);
  void advertise(const BwrFrame& frame, CommandSink* sink);
  void draw_overlays(const BwrFrame& frame);
  CommandTarget command_target(CommandSink* sink, const RoundScope& scope);

  DWORD game_pid_;
  StatusWriter& status_;
  // The client holds the shared GameData that the rest refer to, so it is declared first and goes last.
  ClientSession client_;
  GameDataProjection projection_;
  EventFrameAdapter events_;
  CommandAdapter commands_;
  CommandCheck check_;
  ServerConsole console_;
  ApmCounter apm_;
  std::function<void(BWAPI::GameData&)> input_;
  std::function<void(const BWAPI::GameData*)> draw_;
  FrameSample current_;
  // The last frame delivered in this match; game_ready tells whether one was.
  FrameSample last_frame_;
  // The scope of the last round, which the commands it left are drained with.
  RoundScope round_scope_;
  // The match whose result is decided: its frames are not projected again.
  std::optional<std::uint32_t> ended_match_;
  // The GameData has left its match for the menu.
  bool menu_data_ = false;
  // The match begin_match last ran for.
  std::uint32_t begun_match_ = 0;
  struct Heartbeat {
    bool started = false;
    std::uint32_t frame = 0;
  } heartbeat_;
  std::optional<std::uint32_t> save_tick_;
  // GameImpl::externalModuleConnected: a client's leaving does not clear it.
  bool external_module_ = false;
  std::optional<int> speed_override_;
  // The modules refer to the client's GameData and are released before anything else goes.
  ModuleSession modules_;
};

}
