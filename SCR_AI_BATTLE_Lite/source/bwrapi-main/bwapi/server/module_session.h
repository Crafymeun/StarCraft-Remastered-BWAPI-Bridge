#pragma once

#include "common.h"
#include "session.h"
#include "referee.h"
#include "../loader/common/module_host.h"

#include <filesystem>
#include <optional>
#include <string>

namespace BWRAPI::Bwapi44 {

// The entry of a comma list of modules that game number `instance` (1 for the first) loads; a number past the list takes its last entry.
std::string ai_module_entry(const std::string& list, int instance);

// The modules of one match: the AI module and TournamentModule this process loads, or the referee that holds the TournamentModule
// elsewhere. The AI module runs here only where no client is attached, and a referee's match goes with it.
class ModuleSession {
 public:
  // What holds the match; a referee is the local TournamentModule beside the dummy module or a client, a remote one, or the
  // remote one the match waits for, which judges nothing until it connects.
  enum class Role { None, AiModule, LocalReferee, AwaitingReferee, RemoteReferee };

  ModuleSession(StatusWriter& status, DWORD game_pid) : status_(status), game_pid_(game_pid) {}
  ~ModuleSession();
  ModuleSession(const ModuleSession&) = delete;
  ModuleSession& operator=(const ModuleSession&) = delete;

  // Without shared memory no referee or module host reaches the game, so neither the referee pipe nor the event is made.
  bool open(bool shared, std::string& error);
  // A launcher's file of `ai=` and `tournament=` lines (UTF-8) names the modules of this game before bwapi.ini does.
  void set_override(std::filesystem::path path) { override_ = std::move(path); }

  // Loads the modules of the match that starts; `with_ai` where no client takes it.
  void load(BWAPI::GameData& data, bool with_ai, bool client_hosts_tournament);
  void release();

  Role role() const { return role_; }
  bool ai_running() const { return role_ == Role::AiModule; }
  Referee* referee();
  bool has_referee() const { return role_ != Role::None && role_ != Role::AiModule; }
  bool holds_match() const { return role_ != Role::None; }
  void process_events() { match_.process_events(); }

  // A referee that connects takes the TournamentModule the match waits for with take_referee, or serves from the next match start.
  bool accept_referee() { return advertisement_ != nullptr && remote_referee_.accept(); }
  // A referee connected while the match waits for one.
  bool referee_arrived() const { return role_ == Role::AwaitingReferee && remote_referee_.connected(); }
  // On a frame of the match, while GameData shows what a module reads and holds the events of the referee's first frame.
  void take_referee(BWAPI::GameData& data);
  void lose_referee(bool client_connected, std::uint32_t frame);

  // Sets what the match's tournament flag, advertisement and announcement start from; `attended` when a client took the match.
  void begin_match(bool client_hosts_tournament, bool attended, bool module_host);
  bool tournament() const { return tournament_; }
  // The first frame past 8 frames per player slot sends the advertisement unless one was seen.
  bool advertisement_due(const BwrFrame& frame);
  void advertised(const std::string& text);
  void tell_advertised();
  // GameImpl::initializeTournamentModule's and initializeAIModule's lines, once the match has begun.
  void announce(BWAPI::GameData& data);

 private:
  struct Report {
    enum class Ai { NotTried, Loaded, LoadFailed, ExportsMissing };
    bool tournament_exports_missing = false;
    std::string tournament_missing;
    Ai ai = Ai::NotTried;
    std::string dll;
    std::string missing;
    std::string reason;
    bool tournament_loaded = false;
    bool tried = false;
  };

  struct Announcement {
    bool attended = false;
    bool module_host = false;
  };
  // Does nothing: the match waits for its referee.
  class AwaitedReferee final : public Referee {
   public:
    bool events() override { return true; }
    bool judge() override { return true; }
    bool first_advertisement() override { return true; }
    void close() override {}
  };

  void announce_start(const Announcement& announcement, BWAPI::GameData& data);
  void fail(const std::string& text);
  std::string explain(const char* what, const std::string& path, const Bwapi44Module::LoadResult& result);

  StatusWriter& status_;
  DWORD game_pid_;
  std::filesystem::path override_;
  Report report_;
  Bwapi44Module::ModuleMatch match_;
  LocalReferee local_referee_{match_};
  RemoteReferee remote_referee_;
  AwaitedReferee awaited_referee_;
  // The TournamentModule the awaited referee takes, as LoadLibrary finds it in this process.
  std::string awaited_tournament_;
  Role role_ = Role::None;
  // A TournamentModule runs in the match; advertised_ is set once its advertisement was sent or seen.
  bool tournament_ = false;
  bool advertised_ = false;
  std::optional<Announcement> announcement_;
  // Signalled with the advertisement; the tournament loader waits on it.
  HANDLE advertisement_ = nullptr;
};

}
