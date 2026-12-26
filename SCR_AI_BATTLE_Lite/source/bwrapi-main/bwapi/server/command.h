#pragma once

#include "common.h"
#include "session.h"
#include "../loader/common/module_channel.h"

#include <BWAPI/Client/Command.h>
#include <CommandOptimizer.h>
#include <BWAPI/Client/GameData.h>
#include <BWAPI/Flag.h>
#include <BWAPI/UnitCommand.h>
#include <bwrapi.h>

#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace BWAPI {
bool bwrapi_is_enemy_of_self(Unit unit);
void bwrapi_execute_group(const std::vector<Unit>& units, const UnitCommand& command);
}  // namespace BWAPI

namespace BWRAPI::Bwapi44 {

// GameImpl::enableFlag tells the chat which flag it switched on, unless a TournamentModule is configured.
inline const char* flag_announcement(int flag) {
  switch (flag) {
    case BWAPI::Flag::CompleteMapInformation: return "Enabled Flag CompleteMapInformation";
    case BWAPI::Flag::UserInput: return "Enabled Flag UserInput";
    default: return nullptr;
  }
}

// The server's own state, which each received unit command is checked against and buffered on in turn.
class CommandState {
 public:
  virtual ~CommandState() = default;
  virtual BWAPI::UnitCommand command_of(const BWAPIC::UnitCommand& command) const = 0;
  virtual bool can_issue(const BWAPI::UnitCommand& command) const = 0;
  // GameImpl::issueCommand(Unitset) checks a unit it groups with this alone.
  virtual bool can_issue_grouped(const BWAPI::UnitCommand& command) const = 0;
  // UnitImpl::prepareIssueCommand: the larva that takes a Hatchery's Train or Morph of a larva's type (canIssueCommand
  // passes it only with one), null for any other command.
  virtual BWAPI::Unit larva_for(const BWAPI::UnitCommand&) const { return nullptr; }
  virtual void record(const BWAPI::UnitCommand& command) = 0;
};

struct CommandTarget {
  CommandSink* sink = nullptr;
  std::function<std::uint64_t(int)> engine_unit;
  std::function<int(int)> player_slot;
  std::function<bool(int)> enemy_of_self;
  std::function<int(int)> alliance_of_self;
  CommandState* state = nullptr;
  // Server::processCommands runs all commands of an update BWAPI calls in game; the menu update after a match runs only the map name and the client's local settings.
  bool in_game = true;
  bool in_match = true;
  bool tournament = false;
  // bwapi.ini fixes the frame delay: setLocalSpeed from a client is ignored, the typed /speed is not.
  std::optional<int> speed_override;
  // A module host's channel: its Unitset groups, and the unit command each game command came before.
  Bwapi44Module::ModuleChannel* module = nullptr;
};

// Applies the commands a BWAPI client wrote into GameData; above optimizer level 0 the BWAPI 4.4 optimizer groups unit commands. Results are not returned to the client.
class CommandAdapter {
 public:
  void start_match();

  void drain(BWAPI::GameData& data, std::uint32_t frame, bool game_ready,
             const CommandTarget& target = {});

  // Selections and game commands the official server would issue for the last drain, for the APM counter: one selection per ungrouped command, one per twelve in a group; none when the batch is not submitted.
  struct Actions {
    int selections = 0;
    int commands = 0;
  };
  const Actions& last_actions() const { return actions_; }

 private:
  // While the optimizer runs, the server's part of it reaches the adapter and the drain it serves through here.
  struct Grouping {
    Grouping(CommandAdapter& adapter, const CommandTarget& target, Actions& actions, std::uint32_t frame)
        : target(&target), actions(&actions), frame(frame) {
      adapter_ = &adapter;
      adapter.grouping_ = this;
    }
    ~Grouping() {
      adapter_->grouping_ = nullptr;
      adapter_ = nullptr;
    }
    Grouping(const Grouping&) = delete;
    Grouping& operator=(const Grouping&) = delete;
    const CommandTarget* target;
    Actions* actions;
    std::uint32_t frame;
    static CommandAdapter* adapter_;
  };
  friend bool BWAPI::bwrapi_is_enemy_of_self(BWAPI::Unit unit);
  friend void BWAPI::bwrapi_execute_group(const std::vector<BWAPI::Unit>& units, const BWAPI::UnitCommand& command);

  bool log_due();
  void log_unit_rejected(std::string_view reason, std::uint32_t frame);
  // Each returns false when the command was not executed.
  bool queue_game_command(const BWAPIC::Command& command, BWAPI::GameData& data, bool first_match_frame,
                          const CommandTarget& target);
  bool queue_game_kind(std::uint32_t kind, const BWAPIC::Command& command, const BWAPI::GameData& data,
                       const CommandTarget& target);
  bool queue_text_command(std::uint32_t kind, const BWAPIC::Command& command, const BWAPI::GameData& data);
  // Returns how many of the first `count` unit commands were not executed. Before each it runs the game commands given before it.
  std::uint64_t queue_unit_commands(const BWAPI::GameData& data, std::uint32_t frame, int count,
                                    const CommandTarget& target, Actions& actions,
                                    const std::function<void(int)>& game_commands_before);
  // CommandOptimizer::flush; returns how many grouped commands were not executed.
  std::uint64_t queue_groups(const CommandTarget& target, Actions& actions, std::uint32_t frame);
  // One group of up to 12 units that CommandOptimizer::flush hands out.
  void queue_group(const std::vector<BWAPI::Unit>& units, const BWAPI::UnitCommand& command);
  // The groups of 12 of one Game::issueCommand(Unitset), each a select and the command of its first unit.
  void queue_unitset_groups(Actions& actions);
  // Returns how many commands of the batch were not executed.
  std::uint64_t submit_batch(CommandSink& sink, std::uint32_t frame, const Actions& actions);

  Actions actions_;
  std::uint64_t reports_ = 0;
  bool first_match_frame_ = false;
  BWAPI::CommandOptimizer optimizer_;
  Grouping* grouping_ = nullptr;
  std::size_t grouped_ = 0;
  std::uint64_t group_not_executed_ = 0;
  std::vector<std::uint64_t> actors_;
  std::vector<BwrCommand> batch_;
  std::vector<std::uint64_t> ids_;
  std::vector<std::string> texts_;
  std::vector<std::uint64_t> group_actors_;
  // The units of the Unitset call being read and where it ended; the actors of all its calls stay in place for the batch.
  std::vector<BwrCommand> unitset_commands_;
  std::vector<std::uint64_t> unitset_actors_;
  int unitset_end_ = 0;
};

}  // namespace BWRAPI::Bwapi44
