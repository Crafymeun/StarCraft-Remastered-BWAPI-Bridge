#pragma once

#include "module_channel.h"
#include "tournament_policy.h"

#include <windows.h>
#include <BWAPI/AIModule.h>
#include <BWAPI/Client/GameImpl.h>
#include <svnrev.h>
#include <BWAPI/Client/UnitImpl.h>

#include <cstdint>
#include <deque>
#include <initializer_list>
#include <memory>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace BWRAPI::Bwapi44Module {

// The library's one client object and Broodwar pointer are what the code of a client-side unit, player or force reads while a callback runs.
class ClientGlobals {
 public:
  ClientGlobals(BWAPI::GameData* data, BWAPI::Game* game);
  ~ClientGlobals();
  ClientGlobals(const ClientGlobals&) = delete;
  ClientGlobals& operator=(const ClientGlobals&) = delete;

 private:
  BWAPI::GameData* data_;
  BWAPI::Game* game_;
};

void client_update(BWAPI::GameImpl& game, const BWAPI::GameData& data);

// No ID (-1).
class ModuleForce final : public BWAPI::ForceInterface {
 public:
  ModuleForce(std::string name, BWAPI::Playerset players) : name_(std::move(name)), players_(std::move(players)) {}
  int getID() const override { return -1; }
  std::string getName() const override { return name_; }
  BWAPI::Playerset getPlayers() const override { return players_; }
  void run_events() { updateEvents(); }

 private:
  std::string name_;
  BWAPI::Playerset players_;
};

// BWAPI.dll keeps a player for each of the game's 12 slots; one outside getPlayers has no ID, and the server writes what
// the game keeps in its slot to the module channel.
class ModuleSlotPlayer final : public BWAPI::PlayerImpl {
 public:
  ModuleSlotPlayer(BWAPI::PlayerData* data, int slot);
  int getID() const override { return -1; }
  int slot() const { return slot_; }

 private:
  int slot_;
};

// The TournamentModule's onAction decides the actions of the regular callbacks.
class ModuleGame final : public BWAPI::GameImpl {
 public:
  explicit ModuleGame(BWAPI::GameData* data) : BWAPI::GameImpl(data), data_(data) {}
  ~ModuleGame() override;
  BWAPI::GameData& data() const { return *data_; }
  int getLastEventTime() const override { return last_event_time_; }
  void set_last_event_time(DWORD elapsed) { last_event_time_ = static_cast<std::int32_t>(elapsed); }
  void attach_controller(BWAPI::TournamentModule* controller) { controller_ = controller; }
  void begin_regular_callback() { immediate_actions_.clear(); }
  const BWRAPI::Bwapi44Tournament::ImmediateActionTrace& immediate_actions() const { return immediate_actions_; }
  bool tournament_call() const { return tournament_call_; }
  void set_tournament_call(bool value) { tournament_call_ = value; }

  // swap_journal trades GameData's rows with those before the latency compensation of the calls since keep_journal.
  void keep_journal(bool on);
  void journal(const BWAPI::UnitCommand& command);
  void swap_journal();

  // The last force ID is the neutral player's force, which is not one of getForces. The match's split tiles are the channel's.
  void open_match();
  void read_split_tiles(const SplitTile* table) { split_tiles_ = table; }
  // Must run while the module's DLL is loaded: its interface events hold the module's code.
  void close_match();
  BWAPI::Force force_of_player(int force) const;

  void process_interface_events();
  // A unit destroyed in this frame's events reads as UnitImpl::die leaves it from the next frame on; its GameData row stays.
  void retire_destroyed_units();

  const BWAPI::Forceset& getForces() const override { return teams_; }
  // GameImpl::update takes these from all 12 slots before a player's data: one that left in this frame is still in them.
  BWAPI::Playerset& allies() override;
  BWAPI::Playerset& enemies() override;
  BWAPI::Playerset& observers() override;
  // BWAPI.dll numbers forces only for a client.
  BWAPI::Force getForce(int) const override { return nullptr; }
  // Server::getPlayer and getUnit know the players of getPlayers and the unit IDs given in the match.
  BWAPI::Player getPlayer(int id) const override;
  BWAPI::Unit getUnit(int id) const override;
  // The GameData row of a player of getPlayers; -1 for any other.
  int player_row(BWAPI::Player player) const;
  // On frame 0 only, and the flag is on at once.
  void enableFlag(int flag) override;
  // The screen is where the game will put it at once, by the server's limits in the channel past this GameData.
  void setScreenPosition(int x, int y) override;
  void pauseGame() override;
  void resumeGame() override;
  // These ask the TournamentModule when they are called, as the official GameImpl does, and go on to the client's call
  // only when it allows: what a denied setLatCom would have set is never visible.
  void leaveGame() override;
  void restartGame() override;
  void pingMinimap(int x, int y) override;
  void setLocalSpeed(int speed) override;
  void setLatCom(bool enabled) override;
  bool setMap(const char* map_file_name) override;
  void setCommandOptimizationLevel(int level) override;
  // The official buffers: 510 characters to printf, 78 to sendText.
  void vPrintf(const char* format, va_list args) override;
  void vSendTextEx(bool to_allies, const char* format, va_list args) override;
  void setTextSize(BWAPI::Text::Size::Enum size) override;
  // A module that refuses SetFrameSkip keeps the server from applying it.
  void setGUI(bool enabled) override;
  void setFrameSkip(int frame_skip) override;
  // Grouped units go as BWAPI.dll sends them, in selections of 12 after the call; true when a group remains for them.
  bool issueCommand(const BWAPI::Unitset& units, BWAPI::UnitCommand command) override;
  const BWAPI::Unitset& getSelectedUnits() const override;
  // From the game's whole split tile table.
  BWAPI::Region getRegionAt(int x, int y) const override;
  // BWAPI.dll keeps a shape only where it reaches the game screen buffer (text is kept wherever it is).
  void drawBox(BWAPI::CoordinateType::Enum ctype, int left, int top, int right, int bottom, BWAPI::Color color,
               bool is_solid = false) override;
  void drawTriangle(BWAPI::CoordinateType::Enum ctype, int ax, int ay, int bx, int by, int cx, int cy, BWAPI::Color color,
                    bool is_solid = false) override;
  void drawCircle(BWAPI::CoordinateType::Enum ctype, int x, int y, int radius, BWAPI::Color color,
                  bool is_solid = false) override;
  void drawEllipse(BWAPI::CoordinateType::Enum ctype, int x, int y, int xrad, int yrad, BWAPI::Color color,
                   bool is_solid = false) override;
  void drawDot(BWAPI::CoordinateType::Enum ctype, int x, int y, BWAPI::Color color) override;
  void drawLine(BWAPI::CoordinateType::Enum ctype, int x1, int y1, int x2, int y2, BWAPI::Color color) override;
  // Counted from the game's last sent turn when the call is made, as BWAPI.dll counts it.
  int getRemainingLatencyTime() const override;

 private:
  bool in_screen(BWAPI::CoordinateType::Enum ctype, std::initializer_list<BWAPI::Position> points) const;
  bool authorize(BWAPI::Tournament::ActionID action, void* parameter = nullptr);
  void remember_appended_commands(int command_begin);
  // The client's own call, whose commands are the ones already judged.
  template <typename Call>
  void forward(Call&& call);
  void forward_text(BWAPIC::CommandType::Enum type, const char* text);
  void forward_send_text(bool to_allies, const char* format, ...);
  void restore_retired_units();
  void sort_players();

  BWAPI::GameData* data_ = nullptr;
  // A unit ID is never reused within a match, so a retired unit cannot hide a live one. A deque keeps the copies in place.
  std::deque<std::pair<BWAPI::UnitImpl*, BWAPI::UnitData>> retired_;
  std::vector<std::unique_ptr<ModuleForce>> forces_;
  BWAPI::Forceset teams_;
  BWAPI::Playerset allies_;
  BWAPI::Playerset enemies_;
  BWAPI::Playerset observers_;
  std::vector<std::unique_ptr<ModuleSlotPlayer>> slot_players_;
  int sorted_frame_ = -1;
  BWAPI::TournamentModule* controller_ = nullptr;
  BWRAPI::Bwapi44Tournament::ImmediateActionTrace immediate_actions_;
  bool tournament_call_ = false;
  int last_event_time_ = 0;
  // The server's command optimizer level, which decides whether it takes a grouped unit's command.
  int optimizer_level_ = 0;
  const SplitTile* split_tiles_ = nullptr;
  // The channel's count once a match opens; CommandCheck's copy opens none and keeps every row.
  static constexpr std::int32_t kUnitRows = static_cast<std::int32_t>(std::extent_v<decltype(BWAPI::GameData::units)>);
  const std::int32_t* unit_ids_ = &kUnitRows;
  std::vector<std::pair<int, BWAPI::UnitData>> journal_units_;
  std::vector<std::pair<int, BWAPI::PlayerData>> journal_players_;
};

extern ModuleGame* journaling;

class TournamentCallScope {
 public:
  explicit TournamentCallScope(ModuleGame& game) : game_(game), previous_(game.tournament_call()) {
    game_.set_tournament_call(true);
  }
  ~TournamentCallScope() { game_.set_tournament_call(previous_); }
  TournamentCallScope(const TournamentCallScope&) = delete;
  TournamentCallScope& operator=(const TournamentCallScope&) = delete;

 private:
  ModuleGame& game_;
  bool previous_;
};

void dispatch_event(BWAPI::AIModule& module, const BWAPI::Event& event);

enum class LoadStatus { Loaded, LoadFailed, ExportsMissing };

struct LoadResult {
  LoadStatus status = LoadStatus::Loaded;
  DWORD error = 0;
  std::string missing;
};

// GameImpl::initializeAIModule's chat line for the module that runs the match, which a TournamentModule leaves out.
inline std::string live_announcement(const std::string& module_name) {
  return "BWAPI " BWAPI_VER "." + std::to_string(SVN_REV) + " " BUILD_STR " is now live using \"" + module_name + "\".";
}

// The modules of one match. A bot's C++ exception calls std::terminate, which ends the process as an uncaught one does in the official server.
class ModuleSet {
 public:
  ModuleSet() = default;
  ~ModuleSet();
  ModuleSet(const ModuleSet&) = delete;
  ModuleSet& operator=(const ModuleSet&) = delete;

  // With an export missing the DLL is freed again.
  LoadResult load_tournament(const std::wstring& path, ModuleGame& game);
  // The DLL stays loaded when an export is missing, until unload(). The events of a module that did not start go to a dummy
  // module, as in GameImpl::initializeAIModule.
  LoadResult load_ai(const std::wstring& path, ModuleGame& game);

  bool tournament_loaded() const { return controller_ != nullptr; }
  bool ai_started() const { return ai_ != nullptr; }

  // The AI module, then the TournamentModule's AI as a tournament call.
  void process_event(ModuleGame& game, const BWAPI::Event& event);
  // The frame's events in order, the interface events of a frame in the match, then the units the events destroyed are retired.
  void process_events(ModuleGame& game);
  void fire_first_advertisement(ModuleGame& game);

  void judge_server_commands(ModuleGame& game, int count, bool in_game);
  void run_tournament_events(ModuleGame& game, bool beside_client);
  void judge_client(ModuleGame& game, DWORD last_event_time, bool in_game);
  // The text sizes GameImpl::update sets after the frame's events every frame in the match, each asked of a TournamentModule.
  void judge_text_sizes(ModuleGame& game, bool grid, bool show_fps);

  // In the official order: the AIModule, its DLL, the TournamentModule, its AI, their DLL.
  void unload();

 private:
  // A call of the module that is not a tournament call: what it asks of the game passes onAction.
  template <typename Call>
  void regular_call(ModuleGame& game, Call&& call);
  void finish_frame(ModuleGame& game);
  BWAPI::AIModule& ai() { return ai_ != nullptr ? *ai_ : dummy_ai_; }

  BWRAPI::Bwapi44Tournament::CallbackBoundary client_boundary_;

  HMODULE ai_handle_ = nullptr;
  HMODULE tournament_handle_ = nullptr;
  BWAPI::AIModule* ai_ = nullptr;
  BWAPI::AIModule* tournament_ai_ = nullptr;
  BWAPI::TournamentModule* controller_ = nullptr;
  BWAPI::AIModule dummy_ai_;
};

// Each call reads its parameters from the module channel; the first call of a round judges the round's server commands.
class ModuleMatch {
 public:
  ModuleMatch() = default;
  ~ModuleMatch() { close(); }
  ModuleMatch(const ModuleMatch&) = delete;
  ModuleMatch& operator=(const ModuleMatch&) = delete;

  void open(BWAPI::GameData* data);
  bool opened() const { return game_ != nullptr; }
  LoadResult load_tournament(const std::wstring& path);
  LoadResult load_ai(const std::wstring& path);
  bool tournament_loaded() const { return modules_.tournament_loaded(); }
  bool ai_started() const { return modules_.ai_started(); }

  void process_events();
  void tournament_events();
  void judge();
  void first_advertisement();
  // The objects go while the DLLs and the Game they refer to are still there, then the Game, then the DLLs.
  void close();

 private:
  void update();
  void judge_server_commands();

  BWAPI::GameData* data_ = nullptr;
  std::unique_ptr<ModuleGame> game_;
  ModuleSet modules_;
  bool updated_ = false;
};

}  // namespace BWRAPI::Bwapi44Module
