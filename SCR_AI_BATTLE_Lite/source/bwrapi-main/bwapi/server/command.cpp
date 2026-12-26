#include "command.h"

#include "cheats.h"

#include "../loader/common/module_channel.h"

#include <BWAPI/Client/Command.h>
#include <BWAPI/Client/UnitImpl.h>
#include <BWAPI/Client/UnitCommand.h>
#include <BWAPI/TechType.h>
#include <BWAPI/UnitType.h>

#include <algorithm>
#include <cctype>
#include <cstring>
#include <iostream>
#include <limits>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace BWRAPI::Bwapi44 {

namespace {

struct Shape {
  std::uint32_t kind;
  bool pos = false;
  bool target = false;
  bool type = false;
  bool slot = false;
};

// Build_Addon is a Build of the addon at the tile the server derives from the producer.
std::optional<Shape> shape_of(int type) {
  namespace E = BWAPI::UnitCommandTypes::Enum;
  switch (type) {
    case E::Move: return Shape{BWR_COMMAND_MOVE, true};
    case E::Attack_Move: return Shape{BWR_COMMAND_ATTACK_POSITION, true};
    case E::Attack_Unit: return Shape{BWR_COMMAND_ATTACK_UNIT, false, true};
    case E::Patrol: return Shape{BWR_COMMAND_PATROL, true};
    case E::Hold_Position: return Shape{BWR_COMMAND_HOLD_POSITION};
    case E::Stop: return Shape{BWR_COMMAND_STOP};
    case E::Right_Click_Position: return Shape{BWR_COMMAND_RIGHT_CLICK_POSITION, true};
    case E::Right_Click_Unit: return Shape{BWR_COMMAND_SMART_TARGET_UNIT, false, true};
    case E::Follow: return Shape{BWR_COMMAND_FOLLOW, false, true};
    case E::Gather: return Shape{BWR_COMMAND_GATHER, false, true};
    case E::Repair: return Shape{BWR_COMMAND_REPAIR, false, true};
    case E::Return_Cargo: return Shape{BWR_COMMAND_RETURN_CARGO};
    case E::Build: return Shape{BWR_COMMAND_BUILD, true, false, true};
    case E::Build_Addon: return Shape{BWR_COMMAND_BUILD, false, false, true};
    case E::Train: return Shape{BWR_COMMAND_TRAIN, false, false, true};
    case E::Morph: return Shape{BWR_COMMAND_MORPH, false, false, true};
    case E::Research: return Shape{BWR_COMMAND_RESEARCH, false, false, true};
    case E::Upgrade: return Shape{BWR_COMMAND_UPGRADE, false, false, true};
    case E::Set_Rally_Position: return Shape{BWR_COMMAND_SET_RALLY_POSITION, true};
    case E::Set_Rally_Unit: return Shape{BWR_COMMAND_SET_RALLY_UNIT, false, true};
    case E::Burrow: return Shape{BWR_COMMAND_BURROW};
    case E::Unburrow: return Shape{BWR_COMMAND_UNBURROW};
    case E::Cloak: return Shape{BWR_COMMAND_CLOAK};
    case E::Decloak: return Shape{BWR_COMMAND_DECLOAK};
    case E::Siege: return Shape{BWR_COMMAND_SIEGE};
    case E::Unsiege: return Shape{BWR_COMMAND_UNSIEGE};
    case E::Lift: return Shape{BWR_COMMAND_LIFT};
    case E::Land: return Shape{BWR_COMMAND_LAND, true};
    case E::Load: return Shape{BWR_COMMAND_LOAD, false, true};
    case E::Unload: return Shape{BWR_COMMAND_UNLOAD, false, true};
    case E::Unload_All: return Shape{BWR_COMMAND_UNLOAD_ALL};
    case E::Unload_All_Position: return Shape{BWR_COMMAND_UNLOAD_ALL_POSITION, true};
    case E::Halt_Construction: return Shape{BWR_COMMAND_HALT_CONSTRUCTION};
    case E::Cancel_Construction: return Shape{BWR_COMMAND_CANCEL_CONSTRUCTION};
    case E::Cancel_Addon: return Shape{BWR_COMMAND_CANCEL_ADDON};
    case E::Cancel_Train: return Shape{BWR_COMMAND_CANCEL_TRAIN_SLOT, false, false, false, true};
    case E::Cancel_Train_Slot: return Shape{BWR_COMMAND_CANCEL_TRAIN_SLOT, false, false, false, true};
    case E::Cancel_Morph: return Shape{BWR_COMMAND_CANCEL_MORPH};
    case E::Cancel_Research: return Shape{BWR_COMMAND_CANCEL_RESEARCH};
    case E::Cancel_Upgrade: return Shape{BWR_COMMAND_CANCEL_UPGRADE};
    case E::Use_Tech: return Shape{BWR_COMMAND_USE_TECH, false, false, true};
    case E::Use_Tech_Position: return Shape{BWR_COMMAND_USE_TECH_POSITION, true, false, true};
    case E::Use_Tech_Unit: return Shape{BWR_COMMAND_USE_TECH_UNIT, false, true, true};
    case E::Place_COP: return Shape{BWR_COMMAND_PLACE_COP, true};
    default: return std::nullopt;
  }
}

BwrCommand make_command(std::uint32_t kind, std::int32_t x = 0, std::int32_t y = 0) {
  BwrCommand command{};
  command.kind = kind;
  command.x = x;
  command.y = y;
  return command;
}

std::string convert(const BWAPIC::UnitCommand& command, const CommandTarget& target,
                    std::uint64_t& actor, BwrCommand& out) {
  const auto shape = shape_of(command.type.getID());
  if (!shape) return "unit command type " + std::to_string(command.type.getID()) + " has no game command";
  actor = target.engine_unit ? target.engine_unit(command.unitIndex) : 0;
  if (actor == 0) return "unit " + std::to_string(command.unitIndex) + " is not a live unit";
  out = make_command(shape->kind);
  out.units = &actor;
  out.unit_count = 1;
  if (shape->target && command.targetIndex >= 0) {
    out.target = target.engine_unit ? target.engine_unit(command.targetIndex) : 0;
    if (out.target == 0) return "target unit " + std::to_string(command.targetIndex) + " is not a live unit";
  }
  if (is_queued(command)) out.flags |= BWR_COMMAND_FLAG_QUEUED;
  if (shape->pos) {
    out.x = command.x;
    out.y = command.y;
  }
  if (shape->type) out.type_id = static_cast<std::uint32_t>(command.extra);
  if (shape->slot) out.slot = static_cast<std::uint8_t>(command.extra);
  return {};
}

std::uint32_t game_kind_of(int type) {
  namespace C = BWAPIC::CommandType;
  switch (type) {
    case C::PauseGame: return BWR_COMMAND_PAUSE;
    case C::ResumeGame: return BWR_COMMAND_RESUME;
    case C::RestartGame: return BWR_COMMAND_RESTART;
    case C::LeaveGame: return BWR_COMMAND_LEAVE;
    case C::SetLocalSpeed: return BWR_COMMAND_SET_SPEED;
    case C::SetFrameSkip: return BWR_COMMAND_SET_FRAME_SKIP;
    case C::Printf: return BWR_COMMAND_PRINT_TEXT;
    case C::SendText: return BWR_COMMAND_SEND_TEXT;
    case C::SetScreenPosition: return BWR_COMMAND_SET_SCREEN_POSITION;
    case C::SetAllies: return BWR_COMMAND_SET_ALLIES;
    case C::SetVision: return BWR_COMMAND_SET_VISION;
    case C::PingMinimap: return BWR_COMMAND_PING_MINIMAP;
    case C::SetRevealAll: return BWR_COMMAND_SET_REVEAL_ALL;
    case C::SetMap: return BWR_COMMAND_SET_MAP;
    default: return 0;
  }
}

using Bwapi44Text::kPrintTextLimit;
using Bwapi44Text::kSendTextLimit;

const Cheat* cheat_of(const std::string& text) {
  std::string lower;
  lower.reserve(text.size());
  for (const char c : text) lower.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(c))));
  for (const Cheat& cheat : kCheats)
    if (lower == cheat.name) return &cheat;
  return nullptr;
}

std::string command_text(std::uint32_t kind, const char* text) {
  const std::size_t length = strnlen(text, sizeof(BWAPI::GameData::strings[0]));
  // GameImpl::setMap opens the file by its bytes in the system code page; a map file name is also not cut.
  if (kind == BWR_COMMAND_SET_MAP) return Bwapi44Text::utf8_from_ansi(text, length);
  return utf8_from_game_text(text, length, kind == BWR_COMMAND_SEND_TEXT ? kSendTextLimit : kPrintTextLimit);
}

}  // namespace

bool CommandAdapter::log_due() {
  const bool due = reports_ < 32 || reports_ % 256 == 0;
  ++reports_;
  return due;
}

void CommandAdapter::log_unit_rejected(std::string_view reason, std::uint32_t frame) {
  if (log_due())
    std::cerr << "[command] status=not_executed reason=" << reason << " frame=" << frame << '\n';
}

void CommandAdapter::start_match() {
  first_match_frame_ = true;
  optimizer_.init();
}

bool CommandAdapter::queue_text_command(std::uint32_t kind, const BWAPIC::Command& command,
                                        const BWAPI::GameData& data) {
  if (command.value1 < 0 || command.value1 >= std::min(data.stringCount, BWAPI::GameData::MAX_STRINGS))
    return false;
  texts_.push_back(command_text(kind, data.strings[command.value1]));
  if (kind == BWR_COMMAND_SEND_TEXT) {
    // Outside a network match a known cheat string is the game's cheat command.
    if (!data.isMultiplayer && !data.isReplay) {
      if (const Cheat* cheat = cheat_of(texts_.back())) {
        texts_.pop_back();
        batch_.push_back(make_command(BWR_COMMAND_USE_CHEAT, static_cast<std::int32_t>(cheat->cheat)));
        return true;
      }
    }
    // Outside a network match the line is only printed, which does nothing with the GUI off; a '/' line is a chat command in any match.
    if (!data.isMultiplayer && !data.hasGUI && texts_.back().rfind('/', 0) != 0) {
      texts_.pop_back();
      return true;
    }
  }
  BwrCommand converted = make_command(kind);
  converted.text = texts_.back().c_str();
  if (kind == BWR_COMMAND_SEND_TEXT) converted.type_id = command.value2 != 0 ? 1 : 0;
  batch_.push_back(converted);
  return true;
}

bool CommandAdapter::queue_game_kind(std::uint32_t kind, const BWAPIC::Command& command,
                                     const BWAPI::GameData& data, const CommandTarget& target) {
  // Server::processCommands runs game commands only while BWAPI is in game; a map name is also set in the menu.
  const bool runs = target.sink != nullptr &&
                    (kind == BWR_COMMAND_SET_MAP || (target.in_game && target.in_match));
  if (!runs) return false;
  // GameImpl::printf and setScreenPosition do nothing while the GUI is off.
  if ((kind == BWR_COMMAND_PRINT_TEXT || kind == BWR_COMMAND_SET_SCREEN_POSITION) && !data.hasGUI) return true;
  BwrCommand converted = make_command(kind);
  switch (kind) {
    case BWR_COMMAND_SET_SPEED:
      if (command.value2 != 1 && target.speed_override) return true;
      converted.x = command.value1;
      break;
    case BWR_COMMAND_SET_SCREEN_POSITION:
    case BWR_COMMAND_PING_MINIMAP:
      converted.x = command.value1;
      converted.y = command.value2;
      break;
    case BWR_COMMAND_SET_FRAME_SKIP:
      // GameImpl::setFrameSkip keeps the frame skip for a number below 1, a typed /fs included.
      if (command.value1 < 1) return true;
      converted.x = command.value1;
      break;
    case BWR_COMMAND_SET_ALLIES:
    case BWR_COMMAND_SET_VISION: {
      // v1 is a player ID; the game takes its slot, and the official server ignores an ID without a player quietly.
      const int slot = target.player_slot ? target.player_slot(command.value1) : -1;
      if (slot < 0) return true;
      converted.x = slot;
      if (kind == BWR_COMMAND_SET_ALLIES) {
        // GameImpl::setAlliance ORs the new value into the current one, so allied to allied victory is 3.
        const int current = target.alliance_of_self ? target.alliance_of_self(command.value1) : 0;
        converted.y = command.value2 == 0 ? 0 : current | (command.value2 == 2 ? 2 : 1);
      } else
        converted.y = command.value2 != 0 ? 1 : 0;
      break;
    }
    case BWR_COMMAND_SET_REVEAL_ALL:
      converted.x = command.value1 != 0 ? 1 : 0;
      break;
    case BWR_COMMAND_PRINT_TEXT:
    case BWR_COMMAND_SEND_TEXT:
    case BWR_COMMAND_SET_MAP:
      return queue_text_command(kind, command, data);
    default:
      break;
  }
  batch_.push_back(converted);
  return true;
}

bool CommandAdapter::queue_game_command(const BWAPIC::Command& command, BWAPI::GameData& data,
                                        bool first_match_frame, const CommandTarget& target) {
  namespace C = BWAPIC::CommandType;
  if (const std::uint32_t kind = game_kind_of(command.type); kind != 0)
    return queue_game_kind(kind, command, data, target);
  switch (command.type) {
    case C::SetLatCom:
      data.hasLatCom = command.value1 == 1;
      return true;
    case C::SetGui:
      // hasGUI gates shape writes, printf, setScreenPosition and the game's screen updates.
      data.hasGUI = command.value1 == 1;
      if (target.sink != nullptr && target.in_match) {
        batch_.push_back(make_command(BWR_COMMAND_SET_GUI, data.hasGUI ? 1 : 0));
        // GUI on would set frame skip -1, which is refused, so only GUI off sets it; the loader marks value2 when its module refused the frame skip.
        if (!data.hasGUI && command.value2 == 0)
          batch_.push_back(make_command(BWR_COMMAND_SET_FRAME_SKIP, Bwapi44Module::kNoGuiFrameSkip));
      }
      return true;
    case C::EnableFlag: {
      // Flags the client queues in onStart apply on its first match frame, within Flag::Enum only.
      if (!first_match_frame || command.value1 < 0 || command.value1 >= BWAPI::Flag::Max) return true;
      data.flags[command.value1] = true;
      const char* announcement = flag_announcement(command.value1);
      if (announcement != nullptr && !target.tournament && target.sink != nullptr &&
          (data.isMultiplayer || data.hasGUI)) {
        texts_.push_back(announcement);
        BwrCommand say = make_command(BWR_COMMAND_SEND_TEXT);
        say.text = texts_.back().c_str();
        batch_.push_back(say);
      }
      return true;
    }
    case C::SetCommandOptimizerLevel:
      if (!target.in_game || !target.in_match) return false;
      optimizer_.level = std::clamp(command.value1, 0, 4);
      return true;
    default:
      return false;
  }
}

std::uint64_t CommandAdapter::queue_unit_commands(const BWAPI::GameData& data, std::uint32_t frame, int count,
                                                  const CommandTarget& target, Actions& actions,
                                                  const std::function<void(int)>& game_commands_before) {
  namespace E = BWAPI::UnitCommandTypes::Enum;
  namespace T = BWAPI::TechTypes::Enum;
  std::uint64_t not_executed = 0;
  actors_.resize(static_cast<std::size_t>(count));
  unitset_actors_.clear();
  unitset_actors_.reserve(static_cast<std::size_t>(count));
  unitset_commands_.clear();
  unitset_end_ = 0;
  grouped_ = 0;
  std::size_t next_actor = 0;
  const Grouping grouping(*this, target, actions, frame);
  for (int index = 0; index < count; ++index) {
    if (index == unitset_end_) queue_unitset_groups(actions);
    game_commands_before(index);
    const int unitset_end = target.module != nullptr ? target.module->unit_group_end[index] : 0;
    BWAPIC::UnitCommand command = data.unitCommands[index];
    BWAPI::UnitCommand issued = target.state->command_of(command);
    if (!(unitset_end != 0 ? target.state->can_issue_grouped(issued) : target.state->can_issue(issued))) {
      ++not_executed;
      log_unit_rejected("canIssueCommand", frame);
      continue;
    }
    if (const BWAPI::Unit larva = target.state->larva_for(issued); larva != nullptr) {
      issued.unit = larva;
      command.unitIndex = larva->getID();
    }
    std::uint64_t actor = 0;
    BwrCommand converted;
    const std::string reason = convert(command, target, actor, converted);
    if (!reason.empty()) {
      ++not_executed;
      log_unit_rejected(reason, frame);
      continue;
    }
    if (command.type.getID() == E::Build_Addon) {
      // GameImpl::executeCommand places the addon at the producer's tile plus (4, 1), made valid on the map.
      const BWAPI::TilePosition tile = issued.unit->getTilePosition() + BWAPI::TilePosition(4, 1);
      converted.x = std::min(std::max(tile.x, 0), data.mapWidth - 1);
      converted.y = std::min(std::max(tile.y, 0), data.mapHeight - 1);
    }
    // UnitImpl::prepareIssueCommand: the command goes into the latency buffer, then to the optimizer, which takes its own copy.
    target.state->record(issued);
    if (optimizer_.add(issued)) {
      ++grouped_;
      continue;
    }
    const int type = command.type.getID();
    const bool merge = type == E::Use_Tech_Unit && command.targetIndex >= 0 &&
                       (command.extra == T::Archon_Warp || command.extra == T::Dark_Archon_Meld);
    if (unitset_end != 0) {
      // A selected group merges with no partner named.
      if (merge) converted.target = 0;
      unitset_end_ = unitset_end;
      unitset_commands_.push_back(converted);
      unitset_actors_.push_back(actor);
      continue;
    }
    ++actions.selections;
    ++actions.commands;
    actors_[next_actor] = actor;
    converted.units = &actors_[next_actor];
    ++next_actor;
    batch_.push_back(converted);
  }
  queue_unitset_groups(actions);
  return not_executed;
}

void CommandAdapter::queue_unitset_groups(Actions& actions) {
  constexpr std::size_t kGroupSize = 12;
  const std::size_t first_actor = unitset_actors_.size() - unitset_commands_.size();
  for (std::size_t first = 0; first < unitset_commands_.size(); first += kGroupSize) {
    BwrCommand group = unitset_commands_[first];
    group.units = unitset_actors_.data() + first_actor + first;
    group.unit_count = static_cast<std::uint32_t>(std::min(kGroupSize, unitset_commands_.size() - first));
    batch_.push_back(group);
    ++actions.selections;
    ++actions.commands;
  }
  unitset_commands_.clear();
}

std::uint64_t CommandAdapter::queue_groups(const CommandTarget& target, Actions& actions, std::uint32_t frame) {
  group_actors_.clear();
  // The batch points into it, so it must not grow past this.
  group_actors_.reserve(grouped_);
  group_not_executed_ = 0;
  const Grouping grouping(*this, target, actions, frame);
  optimizer_.flush();
  return group_not_executed_;
}

void CommandAdapter::queue_group(const std::vector<BWAPI::Unit>& units, const BWAPI::UnitCommand& command) {
  const BWAPIC::UnitCommand group{command.type, units.front()->getID(), command.target != nullptr ? command.target->getID() : -1,
                                  command.x, command.y, command.extra};
  std::uint64_t actor = 0;
  BwrCommand out;
  const std::string reason = convert(group, *grouping_->target, actor, out);
  if (!reason.empty()) {
    group_not_executed_ += units.size();
    log_unit_rejected(reason, grouping_->frame);
    return;
  }
  // CommandOptimizer::flush gives GameImpl::executeCommand a unit only for six kinds, a group of one included.
  out.flags |= BWR_COMMAND_FLAG_AS_GROUP;
  out.units = group_actors_.data() + group_actors_.size();
  out.unit_count = static_cast<std::uint32_t>(units.size());
  for (const BWAPI::Unit unit : units) group_actors_.push_back(grouping_->target->engine_unit(unit->getID()));
  batch_.push_back(out);
  ++grouping_->actions->selections;
  ++grouping_->actions->commands;
}

std::uint64_t CommandAdapter::submit_batch(CommandSink& sink, std::uint32_t frame, const Actions& actions) {
  if (batch_.empty()) return 0;
  ids_.resize(batch_.size());
  const BwrStatus status = sink.submit(batch_.data(), static_cast<std::uint32_t>(batch_.size()), ids_.data());
  if (status == BWR_OK) {
    actions_ = actions;
    return 0;
  }
  log_unit_rejected("bwr_submit failed with status " + std::to_string(static_cast<int>(status)), frame);
  return batch_.size();
}

void CommandAdapter::drain(BWAPI::GameData& data, std::uint32_t frame, bool game_ready,
                           const CommandTarget& target) {
  // The client's first received match frame is its onStart; menu drains do not count.
  const bool first_match_frame = game_ready && first_match_frame_;
  if (game_ready) first_match_frame_ = false;
  const int game_count = std::clamp(data.commandCount, 0, BWAPI::GameData::MAX_COMMANDS);
  const int unit_count = std::clamp(data.unitCommandCount, 0, BWAPI::GameData::MAX_UNIT_COMMANDS);

  batch_.clear();
  texts_.clear();
  // Commands point at their text, so the strings must not move.
  texts_.reserve(static_cast<std::size_t>(game_count));
  std::uint64_t not_executed_game = 0;
  // A client's game commands all go before its unit commands, as Server::processCommands runs them; a module's each go where
  // its call was made.
  const std::int32_t* const command_units = target.module != nullptr ? target.module->game_command_units : nullptr;
  int next_game = 0;
  const std::function<void(int)> game_commands_before = [&](int unit_index) {
    for (; next_game < game_count && (command_units == nullptr || command_units[next_game] <= unit_index); ++next_game)
      if (!queue_game_command(data.commands[next_game], data, first_match_frame, target)) ++not_executed_game;
  };
  game_commands_before(0);
  // From onStart on, interface orders reach the game only with UserInput; a client joining late sets the filter to its own flags.
  if (first_match_frame && target.sink != nullptr && target.in_game && target.in_match && !data.isReplay)
    batch_.push_back(make_command(BWR_COMMAND_SET_LOCAL_ORDERS, data.flags[BWAPI::Flag::UserInput] ? 1 : 0));

  const bool run_units = target.sink != nullptr && target.in_game && target.in_match;
  std::uint64_t unit_not_executed = run_units ? 0 : static_cast<std::uint64_t>(unit_count);
  actions_ = {};
  Actions actions;
  if (target.sink != nullptr)
    unit_not_executed += queue_unit_commands(data, frame, run_units ? unit_count : 0, target, actions, game_commands_before);
  game_commands_before(std::numeric_limits<int>::max());
  if (target.sink != nullptr) {
    // CommandOptimizer::flush runs after the frame's calls.
    unit_not_executed += queue_groups(target, actions, frame);
    unit_not_executed += submit_batch(*target.sink, frame, actions);
  }
  if (target.module != nullptr) {
    std::fill_n(target.module->unit_group_end, unit_count, 0);
    std::fill_n(target.module->game_command_units, game_count, 0);
  }

  if ((not_executed_game != 0 || (!run_units && unit_not_executed != 0)) && log_due()) {
    const char* reason = target.sink == nullptr                  ? "command submission is not available"
                         : !(target.in_game && target.in_match) ? "no match is running"
                                                                : "the command cannot be run";
    std::cerr << "[command] status=not_executed reason=" << reason
              << " frame=" << frame << " unit_commands=" << unit_not_executed
              << " game_commands=" << not_executed_game << '\n';
  }
  data.commandCount = 0;
  data.shapeCount = 0;
  data.stringCount = 0;
  data.unitCommandCount = 0;
}

CommandAdapter* CommandAdapter::Grouping::adapter_ = nullptr;

}  // namespace BWRAPI::Bwapi44

namespace BWAPI {

bool bwrapi_is_enemy_of_self(Unit unit) {
  const auto& target = *BWRAPI::Bwapi44::CommandAdapter::Grouping::adapter_->grouping_->target;
  // Alliances as the game has them now, not the match-start copy in PlayerData.
  return target.enemy_of_self && target.enemy_of_self(static_cast<const UnitImpl*>(unit)->self->player);
}

void bwrapi_execute_group(const std::vector<Unit>& units, const UnitCommand& command) {
  BWRAPI::Bwapi44::CommandAdapter::Grouping::adapter_->queue_group(units, command);
}

}  // namespace BWAPI
