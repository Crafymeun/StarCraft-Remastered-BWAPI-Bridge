#include "server.h"

#include "bwapi_rules.h"

#include "../loader/common/module_channel.h"

#include <algorithm>
#include <cctype>
#include <cstring>
#include <iostream>
#include <iterator>
#include <limits>
#include <utility>

namespace BWRAPI::Bwapi44 {

namespace {

constexpr std::size_t kHeldChatPerFrame = 500;

void submit_text(CommandSink* sink, std::uint32_t kind, const std::string& text) {
  if (sink == nullptr) return;
  BwrCommand command{};
  command.kind = kind;
  command.text = text.c_str();
  std::uint64_t id = 0;
  sink->submit(&command, 1, &id);
}

}

BwapiServer::BwapiServer(DWORD game_pid, StatusWriter& status)
    : game_pid_(game_pid), status_(status), modules_(status, game_pid) {
  reset_state();
}

bool BwapiServer::open(std::string& error) {
  std::string shared_memory = config_string("config", "shared_memory");
  std::transform(shared_memory.begin(), shared_memory.end(), shared_memory.begin(),
                 [](unsigned char c) { return static_cast<char>(std::toupper(c)); });
  const bool shared = shared_memory.empty() || shared_memory == "ON";
  if (!client_.open(shared, error)) return false;
  BWAPI::GameData& data = client_.data();
  data.instanceID = instance_number();
  data.hasGUI = true;
  Bwapi44Module::SplitTile* split_tiles = Bwapi44Module::module_channel(data).split_tiles;
  projection_.set_split_tiles(split_tiles);
  check_.read_split_tiles(split_tiles);
  if (!modules_.open(shared, error)) {
    client_.close();
    return false;
  }
  return true;
}

void BwapiServer::reset_state() {
  events_.reset();
  projection_.reset();
  check_.reset_latency();
  last_frame_ = {};
  current_ = {};
  menu_data_ = false;
  heartbeat_.started = false;
  client_.detach();
  client_.drain_done();
  save_tick_.reset();
  console_.drop_lines();
}

void BwapiServer::reset_client() {
  const bool kept = modules_.has_referee();
  if (kept) {
    client_.detach();
  } else {
    reset_state();
    events_.drop_held_chat();
  }
  if (draw_) draw_(nullptr);
  status_.write("AwaitingClient", false,
                kept ? "BWAPI::Client disconnected; the TournamentModule keeps the match and a client is taken after it"
                     : "BWAPI::Client disconnected; waiting for reconnect",
                0, game_pid_);
}

void BwapiServer::drop_client() {
  client_.transport().disconnect_client();
  reset_client();
}

AcceptResult BwapiServer::accept(CommandSink* sink, std::string& error) {
  BWAPI::GameData& data = client_.data();
  // Client::connect constructs a fresh GameImpl without processing events: stay in the menu until its first update gets a MatchStart.
  data.isInGame = false;
  data.eventCount = 0;
  Bwapi44Module::ModuleChannel& marks = Bwapi44Module::module_channel(data);
  std::fill_n(marks.game_command_units, std::clamp(data.commandCount, 0, BWAPI::GameData::MAX_COMMANDS), 0);
  std::fill_n(marks.unit_group_end, std::clamp(data.unitCommandCount, 0, BWAPI::GameData::MAX_UNIT_COMMANDS), 0);
  data.commandCount = 0;
  data.unitCommandCount = 0;
  data.shapeCount = 0;
  data.stringCount = 0;
  const AcceptResult accepted = client_.transport().accept(error);
  if (accepted != AcceptResult::Connected) return accepted;
  console_.drop_typed();
  const ClientMode mode = client_.mode();
  // A module host marks the channel after the ready of this first round and before its update.
  Bwapi44Module::ModuleChannel& channel = Bwapi44Module::module_channel(data);
  channel.module_host = Bwapi44Module::ModuleHostKind::Bot;
  if (!round(sink, error)) return AcceptResult::Failed;
  if (!client_.connected()) return AcceptResult::NoClient;
  client_.attach(mode, channel.module_host);
  external_module_ = true;
  status_.write("Connected", true,
                client_.note_connection() ? "BWAPI::Client reconnect handshake complete"
                                          : "official GameTable/GameData/pipe handshake complete",
                0, game_pid_);
  return AcceptResult::Connected;
}

bool BwapiServer::deliver_ready(bool& alive, std::string& error) {
  alive = true;
  client_.ready_sent();
  const ClientSendResult result = client_.transport().send_ready(error);
  if (result == ClientSendResult::Disconnected) {
    alive = false;
    reset_client();
    return true;
  }
  return result == ClientSendResult::Ready;
}

CommandTarget BwapiServer::command_target(CommandSink* sink, const RoundScope& scope) {
  return {sink,
          [this](int id) { return projection_.engine_unit_id(id); },
          [this](int id) { return projection_.player_slot(id); },
          [this](int id) { return projection_.enemy_of_self(id); },
          [this](int id) { return projection_.alliance_of_self(id); },
          &check_,
          scope.in_game,
          scope.in_match,
          modules_.tournament(),
          speed_override_,
          modules_.ai_running() || client_.module_host() ? &Bwapi44Module::module_channel(client_.data()) : nullptr};
}

void BwapiServer::queue_chat(bool sent, std::uint32_t player, const std::string& text) {
  if (!sent) modules_.advertised(text);
  // The client may be writing GameData now, so the command runs with the next round.
  if (sent && ChatCommands::recognizes(text)) {
    console_.queue_command(text);
    return;
  }
  // Lines received before a client attaches wait for it, in order.
  if (!sent && (!attached() || events_.holds_chat())) {
    events_.hold_chat(player, text);
    return;
  }
  if (sent && !external_module_) {
    // With no client or AI module: chat only if user input is enabled.
    console_.queue_typed(text);
    return;
  }
  // A client that left stays the match's external module until the next match starts; its dummy module drops the event.
  if (sent && !attached()) return;
  events_.queue_chat(sent, player, text);
}

void BwapiServer::run_chat_commands(CommandSink* sink) {
  BWAPI::GameData& data = client_.data();
  data.commandCount = data.unitCommandCount = data.shapeCount = data.stringCount = 0;
  write_server_commands();
  commands_.drain(data, 0, false, command_target(sink, RoundScope{}));
}

void BwapiServer::write_server_commands() {
  BWAPI::GameData& data = client_.data();
  console_.write_lines(data);
  modules_.announce(data);
  Bwapi44Module::ModuleChannel& channel = Bwapi44Module::module_channel(data);
  channel.server_commands = data.commandCount;
  channel.in_game = round_scope_.in_game ? 1 : 0;
  channel.client_attached = client_.connected() ? 1 : 0;
  channel.grid = console_.grid() ? 1 : 0;
  channel.show_fps = console_.show_fps() ? 1 : 0;
}

void BwapiServer::flush_server_commands(CommandSink* sink) {
  write_server_commands();
  commands_.drain(client_.data(), current_.frame, true, command_target(sink, RoundScope{}));
}

bool BwapiServer::accept_referee() {
  if (!modules_.accept_referee()) return false;
  // A new connection is another referee: the one that loaded this match left.
  if (modules_.role() == ModuleSession::Role::RemoteReferee) {
    lose_referee();
    if (!attached()) reset_state();
  }
  return true;
}

bool BwapiServer::call_referee(bool (Referee::*call)()) {
  BWAPI::GameData& data = client_.data();
  const bool client_view = client_.connected() && !client_.module_host();
  if (client_view) projection_.show_player_view(data, true);
  const bool alive = (modules_.referee()->*call)();
  if (client_view) projection_.show_player_view(data, false);
  if (!alive) lose_referee();
  return alive;
}

void BwapiServer::lose_referee() { modules_.lose_referee(client_.connected(), current_.frame); }

// A referee that arrives during the match starts it on this frame, from the events a match start makes of it, as a
// client that connects late does; the client keeps the frame's own events.
void BwapiServer::take_referee(const BwrFrame& frame) {
  if (!modules_.referee_arrived()) return;
  BWAPI::GameData& data = client_.data();
  const int count = std::clamp(data.eventCount, 0, BWAPI::GameData::MAX_EVENTS);
  const std::vector<BWAPIC::Event> events(data.events, data.events + count);
  data.eventCount = 0;
  EventFrameAdapter start;
  std::string error;
  start.append(last_frame_, frame, data, error);
  modules_.take_referee(data);
  std::copy(events.begin(), events.end(), data.events);
  data.eventCount = count;
}

bool BwapiServer::receive_completion(CommandSink* sink, bool& alive, std::string& error, bool defer) {
  alive = true;
  int code = 0;
  ClientReceiveResult result;
  do {
    result = client_.transport().receive_update(INFINITE, code, error);
  } while (result == ClientReceiveResult::Update && code != 1);
  if (result == ClientReceiveResult::Disconnected) {
    alive = false;
    reset_client();
    return true;
  }
  if (result == ClientReceiveResult::Failed) return false;
  if (modules_.has_referee()) {
    Bwapi44Module::module_channel(client_.data()).last_event_time = static_cast<std::int32_t>(client_.since_ready());
    call_referee(&Referee::judge);
  }
  complete_update(sink, defer);
  return true;
}

// After the client's update: its shapes and commands.
void BwapiServer::complete_update(CommandSink* sink, bool defer) {
  if (draw_) {
    if (client_.data().isInGame) console_.append_overlay_shapes(client_.data());
    draw_(&client_.data());
  }
  if (defer) {
    client_.defer_drain();
    return;
  }
  drain_commands(sink, round_scope_);
}

void BwapiServer::drain_commands(CommandSink* sink, const RoundScope& scope) {
  client_.drain_done();
  commands_.drain(client_.data(), last_frame_.frame, last_frame_.game_ready, command_target(sink, scope));
  const auto& actions = commands_.last_actions();
  apm_.add(actions.selections, actions.commands);
}

bool BwapiServer::round(CommandSink* sink, std::string& error, const RoundScope& scope, const BwrFrame* frame) {
  const RoundScope answered = round_scope_;
  round_scope_ = scope;
  check_.capture(client_.data(), projection_.unit_ids());
  if (client_.drain_due()) drain_commands(sink, answered);
  write_server_commands();
  if (frame != nullptr) {
    const bool client_view = client_.connected() && !client_.module_host();
    if (client_view) projection_.show_player_view(client_.data(), true);
    take_referee(*frame);
    if (client_view) projection_.show_player_view(client_.data(), false);
    advertise(*frame, sink);
  }
  if (modules_.ai_running()) {
    modules_.process_events();
    complete_update(sink, false);
    return true;
  }
  if (modules_.has_referee()) call_referee(&Referee::events);
  if (!client_.connected()) {
    if (modules_.has_referee()) {
      Bwapi44Module::module_channel(client_.data()).last_event_time = 0;
      call_referee(&Referee::judge);
    }
    complete_update(sink, false);
    if (!attached()) reset_state();
    return true;
  }
  bool alive = true;
  if (!deliver_ready(alive, error)) return false;
  if (!alive) return true;
  check_.update();
  if (client_.async()) {
    client_.await_update();
    return true;
  }
  // The first round of a connection runs on the server thread, which cannot submit; its commands wait for the next round.
  return receive_completion(sink, alive, error, sink == nullptr);
}

bool BwapiServer::collect(CommandSink* sink, bool wait, bool& busy, std::string& error, bool defer) {
  busy = false;
  if (!client_.awaiting()) return true;
  if (!wait && !client_.transport().update_waiting()) {
    busy = true;
    return true;
  }
  client_.update_taken();
  bool alive = true;
  return receive_completion(sink, alive, error, defer);
}

void BwapiServer::reset_frame_state() {
  check_.reset_latency();
  last_frame_ = {};
  heartbeat_.started = false;
}

bool BwapiServer::end_match(CommandSink* sink, std::string& error) {
  if (!events_.match_active()) return true;
  bool busy = false;
  round_scope_.in_match = false;
  if (!collect(sink, true, busy, error)) return false;
  if (!attached()) return true;
  BWAPI::GameData& data = client_.data();
  projection_.reveal_all_units(data);
  projection_.advance_frame_count(data);
  events_.stage_match_end(data, false);
  if (!round(sink, error, {true, false})) return false;
  if (!collect(sink, true, busy, error)) return false;
  if (!attached()) return true;
  projection_.leave_match(data);
  events_.stage_pending_menu_frame(data);
  if (!round(sink, error, {false, false})) return false;
  GameDataProjection::start_menu(data);
  menu_data_ = true;
  reset_frame_state();
  modules_.release();
  return true;
}

// The match ends at the frame its result is decided: MatchFrame and MatchEnd in game, then MenuFrame out of it; the game keeps running, so a restart or map change from onEnd works.
bool BwapiServer::finish_match(const BwrFrame& frame, bool win, CommandSink* sink,
                               std::string& error) {
  ended_match_ = frame.match_id;
  BWAPI::GameData& data = client_.data();
  projection_.project_match_end(frame, data);
  if (input_) input_(data);
  publish_apm(data, sink);
  events_.stage_match_end(data, win);
  if (!round(sink, error)) return false;
  bool busy = false;
  if (!collect(sink, true, busy, error)) return false;
  if (!attached()) return true;
  events_.stage_pending_menu_frame(data);
  if (!round(sink, error, {false, true})) return false;
  menu_data_ = false;
  reset_frame_state();
  return true;
}

// Runs for every match, with a client or without: GUI on, every flag off (on in a replay and for a player in an observer slot), the game's own speeds and frame skip 1.
void BwapiServer::begin_match(const BwrFrame& frame, CommandSink* sink, bool attended) {
  if (frame.match_id == begun_match_) return;
  begun_match_ = frame.match_id;
  events_.bind_held_chat(frame.match_id);
  speed_override_ = config_int("starcraft", "speed_override", (std::numeric_limits<int>::min)());
  BWAPI::GameData& data = client_.data();
  const bool replay = (frame.flags & BWR_FRAME_FLAG_REPLAY) != 0;
  data.hasGUI = true;
  data.isReplay = replay;
  std::fill(std::begin(data.flags), std::end(data.flags), replay || (frame.flags & BWR_FRAME_FLAG_OBSERVER) != 0);
  commands_.start_match();
  modules_.begin_match(client_.tournament_host(), attended, client_.module_host());
  reset_game_speed(sink);
}

// The first frame past 8 frames per player slot sends the advertisement unless one was seen, and tells the TournamentModule
// (a module host that runs its own waits on the event).
void BwapiServer::advertise(const BwrFrame& frame, CommandSink* sink) {
  if (!modules_.advertisement_due(frame)) return;
  submit_text(sink, BWR_COMMAND_SEND_TEXT, tournament_advertisement());
  modules_.tell_advertised();
  if (modules_.has_referee()) call_referee(&Referee::first_advertisement);
}

void BwapiServer::unattended_frame(const BwrFrame& frame, CommandSink* sink) {
  begin_match(frame, sink, false);
  advertise(frame, sink);
  draw_overlays(frame);
}

// Runs every update; with a client the client's update draws them.
void BwapiServer::draw_overlays(const BwrFrame& frame) {
  const bool active = console_.overlays_active();
  if (!console_.overlay_due()) return;
  BWAPI::GameData& data = client_.data();
  data.shapeCount = data.stringCount = 0;
  if (active) {
    projection_.project_view(frame, data);
    projection_.record_match_frame(data, static_cast<int>(frame.game_frame));
    console_.note_screen_size(frame);
    console_.append_overlay_shapes(data);
  }
  console_.overlay_updated();
  if (draw_) draw_(&data);
}

void BwapiServer::reset_game_speed(CommandSink* sink) {
  if (sink == nullptr) return;
  BwrCommand commands[2]{};
  commands[0].kind = BWR_COMMAND_SET_SPEED;
  commands[0].x = speed_override_.value_or(-1);
  commands[1].kind = BWR_COMMAND_SET_FRAME_SKIP;
  commands[1].x = 1;
  std::uint64_t ids[2];
  sink->submit(commands, 2, ids);
}

// A decided result ends the match; one decided before the match began only marks it ended.
bool BwapiServer::check_match_end(const BwrFrame& frame, bool match_start, CommandSink* sink,
                                  std::string& error, bool& done) {
  done = false;
  if (ended_match_ == frame.match_id) {
    done = true;
    return true;
  }
  if (frame.game_frame <= 1) return true;
  const GameDataProjection::MatchOutcome outcome = projection_.match_outcome(frame);
  if (!outcome.decided) return true;
  done = true;
  if (match_start) {
    ended_match_ = frame.match_id;
    return true;
  }
  return finish_match(frame, outcome.win, sink, error);
}

bool BwapiServer::project_frame(const BwrFrame& frame, BWAPI::GameData& data, std::string& error, bool live) {
  const auto compensate = [this](BWAPI::GameData& frame_data) {
    check_.apply(frame_data, frame_data.frameCount);
  };
  // The projection clears what the client wrote; commands waiting for this frame stay.
  client_.hold_commands(data);
  projection_.set_module_view(live || modules_.holds_match() || client_.module_host());
  if (!projection_.project(frame, data, current_, error, compensate)) {
    error = "the game frame could not be written into the BWAPI GameData: " + error;
    return false;
  }
  if (!live && modules_.has_referee() && client_.connected() && !client_.module_host())
    projection_.show_player_view(data, false);
  Bwapi44Module::ModuleChannel& channel = Bwapi44Module::module_channel(data);
  if (frame.viewport != nullptr && frame.viewport->rows > 0) {
    channel.screen_max_x = frame.viewport->screen_max_x[0];
    channel.screen_max_y = frame.viewport->screen_max_y[0];
  }
  console_.note_screen_size(frame);
  const GameDataProjection::InputView& view = projection_.input_view();
  channel.screen_x = view.screen_x;
  channel.screen_y = view.screen_y;
  channel.mouse_x = view.mouse_x;
  channel.mouse_y = view.mouse_y;
  channel.screen_width = console_.screen_width();
  channel.screen_height = console_.screen_height();
  channel.view_width = console_.view_width();
  channel.view_height = console_.view_height();
  channel.last_turn_known = projection_.last_turn_tick(channel.last_turn_tick) ? 1 : 0;
  channel.unit_ids = projection_.unit_id_count();
  projection_.project_slot_players(frame, channel);
  projection_.write_static_units(channel, modules_.holds_match() || client_.module_host());
  client_.restore_commands(data);
  return true;
}

void BwapiServer::publish_apm(BWAPI::GameData& data, CommandSink* sink) {
  apm_.update(data.frameCount);
  data.botAPM_noselects = apm_.apm(false);
  data.botAPM_selects = apm_.apm(true);
  // Remastered's HUD decays its own action counter by the current frame delay. At a speed override (especially
  // 0 ms/frame) that counter stops decaying and explodes, and at any other speed its counts still differ from
  // BWAPI's optimizer-based counter. While a BWAPI client or module owns the local player, give the HUD the same
  // stable `getAPM(false)` value the bot sees.
  if (sink != nullptr && attached() && !data.isReplay) {
    BwrCommand command{};
    command.kind = BWR_COMMAND_SET_HUD_APM;
    command.x = data.botAPM_noselects;
    std::uint64_t id = 0;
    sink->submit(&command, 1, &id);
  }
}

void BwapiServer::write_heartbeat() {
  if (heartbeat_.started && (current_.frame < heartbeat_.frame || current_.frame - heartbeat_.frame < 240)) return;
  status_.write("Running", true, heartbeat_.started ? "frame delivered" : "first frame delivered", current_.frame, game_pid_);
  heartbeat_.started = true;
  heartbeat_.frame = current_.frame;
}

// A client's update of the earlier match is taken before this frame goes on, and that match ends before another one starts.
bool BwapiServer::settle_earlier_match(const BwrFrame& frame, CommandSink* sink, bool& busy, std::string& error) {
  const bool other_match = events_.match_active() && frame.match_id != events_.match_id();
  if (other_match) round_scope_.in_match = false;
  // An asynchronous client's commands are checked and placed on the frame about to be handed out, the game having gone on since the one it answered.
  const bool same_match = events_.match_active() && !other_match && last_frame_.game_ready;
  if (!collect(sink, other_match, busy, error, same_match)) return false;
  if (busy) return true;
  // An asynchronous client's menu round is still out and is taken before this match's first ready.
  if (other_match && (!end_match(sink, error) || !collect(sink, true, busy, error))) {
    error = "the BWAPI client could not be told that the match ended: " + error;
    return false;
  }
  return true;
}

// Projects the frame, builds its events, loads the match's modules at its start and hands the round to what holds the match.
bool BwapiServer::deliver_frame(const BwrFrame& frame, bool match_start, CommandSink* sink, std::string& error) {
  BWAPI::GameData& data = client_.data();
  if (match_start) check_.reset_latency();
  if (!project_frame(frame, data, error, match_start)) return false;
  if (input_) input_(data);
  data.eventCount = 0;
  observe_save(frame);
  // After the frame that started the match, so the client has set its flags.
  if (!match_start) events_.release_held_chat(frame.match_id, kHeldChatPerFrame);
  if (!events_.append(current_, frame, data, error)) {
    error = "the BWAPI events of this frame could not be built: " + error;
    return false;
  }
  if (match_start) {
    commands_.start_match();
    apm_.reset();
    modules_.load(data, !client_.connected(), client_.tournament_host());
    external_module_ = client_.connected() || modules_.ai_running();
    begin_match(frame, sink, client_.connected());
    if (client_.connected() && !client_.module_host()) projection_.show_player_view(data, false);
    if (!attached()) {
      flush_server_commands(sink);
      reset_state();
      return true;
    }
  }
  publish_apm(data, sink);
  write_heartbeat();
  std::swap(last_frame_, current_);
  menu_data_ = false;
  return round(sink, error, {}, &frame);
}

bool BwapiServer::frame(const BwrFrame& frame, CommandSink* sink, std::string& error) {
  if (!attached() && match_begun(frame.match_id)) return true;
  bool busy = false;
  if (!settle_earlier_match(frame, sink, busy, error)) return false;
  if (busy) return true;
  // Whatever had the match may have left it on the way here.
  if (!attached() && match_begun(frame.match_id)) return true;
  const bool match_start = !events_.match_active();
  if (match_start && modules_.holds_match()) modules_.release();
  bool done = false;
  if (!check_match_end(frame, match_start, sink, error, done)) return false;
  if (done) {
    if (!attached()) {
      begin_match(frame, sink, false);
      flush_server_commands(sink);
    }
    return true;
  }
  return deliver_frame(frame, match_start, sink, error);
}

void BwapiServer::observe_save(const BwrFrame& frame) {
  if (frame.game == nullptr || frame.game->rows == 0 || !known(frame.game->save_tick[0])) return;
  const std::uint32_t tick = frame.game->save_tick[0];
  if (save_tick_ && tick != *save_tick_) {
    const BwrText& name = frame.game->save_name[0];
    events_.queue_save(std::string(frame.game->text + name.offset, name.length));
  }
  save_tick_ = tick;
}

bool BwapiServer::menu(CommandSink* sink, bool& idle, std::string& error) {
  idle = false;
  if (events_.match_active()) {
    if (end_match(sink, error)) return true;
    error = "the BWAPI client could not be told that the match ended: " + error;
    return false;
  }
  bool busy = false;
  round_scope_.in_match = false;
  if (!collect(sink, false, busy, error)) return false;
  if (busy || !attached()) {
    idle = true;
    return true;
  }
  BWAPI::GameData& data = client_.data();
  if (!menu_data_) {
    client_.hold_commands(data);
    projection_.leave_match(data);
    client_.restore_commands(data);
    GameDataProjection::start_menu(data);
    menu_data_ = true;
  }
  events_.stage_menu_frame(data);
  if (!round(sink, error, {false, false})) return false;
  modules_.release();
  return true;
}

}
