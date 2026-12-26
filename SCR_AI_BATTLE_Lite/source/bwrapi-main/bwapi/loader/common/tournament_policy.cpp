#include "tournament_policy.h"

#include "module_channel.h"
#include "text.h"

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <utility>
#include <vector>

namespace BWRAPI::Bwapi44Tournament {

namespace {

const char* action_name(BWAPI::Tournament::ActionID action) {
  switch (action) {
    case BWAPI::Tournament::EnableFlag: return "EnableFlag";
    case BWAPI::Tournament::PauseGame: return "PauseGame";
    case BWAPI::Tournament::ResumeGame: return "ResumeGame";
    case BWAPI::Tournament::LeaveGame: return "LeaveGame";
    case BWAPI::Tournament::SetLocalSpeed: return "SetLocalSpeed";
    case BWAPI::Tournament::SetTextSize: return "SetTextSize";
    case BWAPI::Tournament::SetLatCom: return "SetLatCom";
    case BWAPI::Tournament::SetGUI: return "SetGUI";
    case BWAPI::Tournament::SetMap: return "SetMap";
    case BWAPI::Tournament::SetFrameSkip: return "SetFrameSkip";
    case BWAPI::Tournament::Printf: return "Printf";
    case BWAPI::Tournament::SendText: return "SendText";
    case BWAPI::Tournament::SetCommandOptimizationLevel:
      return "SetCommandOptimizationLevel";
    default: return "Unknown";
  }
}

// The Broodwar call Server::processCommands makes for a command, which asks onAction; out of the game it makes only the
// latency, GUI and map calls. The typed /speed sets the speed without asking (parseText's setLocalSpeedDirect).
bool mapped_action(const BWAPIC::Command& command, bool in_game, BWAPI::Tournament::ActionID& action) {
  namespace C = BWAPIC::CommandType;
  if (!in_game && command.type != C::SetLatCom && command.type != C::SetGui && command.type != C::SetMap) return false;
  if (command.type == C::SetLocalSpeed && command.value2 == 1) return false;
  switch (command.type) {
    case BWAPIC::CommandType::EnableFlag:
      action = BWAPI::Tournament::EnableFlag;
      return true;
    case BWAPIC::CommandType::Printf:
      action = BWAPI::Tournament::Printf;
      return true;
    case BWAPIC::CommandType::SendText:
      action = BWAPI::Tournament::SendText;
      return true;
    case BWAPIC::CommandType::PauseGame:
      action = BWAPI::Tournament::PauseGame;
      return true;
    case BWAPIC::CommandType::ResumeGame:
      action = BWAPI::Tournament::ResumeGame;
      return true;
    case BWAPIC::CommandType::LeaveGame:
      action = BWAPI::Tournament::LeaveGame;
      return true;
    case BWAPIC::CommandType::SetLocalSpeed:
      action = BWAPI::Tournament::SetLocalSpeed;
      return true;
    case BWAPIC::CommandType::SetLatCom:
      action = BWAPI::Tournament::SetLatCom;
      return true;
    case BWAPIC::CommandType::SetGui:
      action = BWAPI::Tournament::SetGUI;
      return true;
    case BWAPIC::CommandType::SetFrameSkip:
      action = BWAPI::Tournament::SetFrameSkip;
      return true;
    case BWAPIC::CommandType::SetMap:
      action = BWAPI::Tournament::SetMap;
      return true;
    case BWAPIC::CommandType::SetCommandOptimizerLevel:
      action = BWAPI::Tournament::SetCommandOptimizationLevel;
      return true;
    default:
      return false;
  }
}

char* checked_string(BWAPI::GameData& data, int index, int string_limit) {
  if (index < 0 || index >= string_limit) return nullptr;
  char* value = data.strings[index];
  return std::memchr(value, '\0', sizeof(data.strings[index])) == nullptr
             ? nullptr
             : value;
}


}  // namespace

// The file the game opens: the server passes the name on as client text, and a relative name is read from the game's
// working folder, which the module host's may not be.
bool map_file_opens(const BWAPI::GameData& data, const char* name) {
  const Bwapi44Module::ModuleChannel& channel = Bwapi44Module::module_channel(const_cast<BWAPI::GameData&>(data));
  const std::filesystem::path folder(
      Bwapi44Text::wide_from_utf8(std::string(channel.game_folder, strnlen(channel.game_folder, sizeof(channel.game_folder)))));
  return std::ifstream(folder / std::filesystem::path(Bwapi44Text::wide_from_ansi(name, std::strlen(name)))).is_open();
}

namespace {

// What the official server checks first: enableFlag (frame 0, a valid flag), printf (GUI on), setMap (a usable name of a file there).
bool passes_official_checks(BWAPI::GameData& data, const BWAPIC::Command& command,
                            const char* text) {
  switch (command.type) {
    case BWAPIC::CommandType::EnableFlag:
      return data.frameCount == 0 && command.value1 >= 0 && command.value1 < BWAPI::Flag::Max;
    case BWAPIC::CommandType::Printf:
      return data.hasGUI;
    case BWAPIC::CommandType::SetMap:
      return text != nullptr && text[0] != '\0' && std::strlen(text) < Bwapi44Module::kMapNameBytes && map_file_opens(data, text);
    default:
      return true;
  }
}

// BWAPI.dll's own state, which the call changes at once.
void replay_local_action(BWAPI::GameData& data, const BWAPIC::Command& command) {
  if (command.type == BWAPIC::CommandType::SetLatCom)
    data.hasLatCom = command.value1 == 1;
  else if (command.type == BWAPIC::CommandType::SetGui)
    data.hasGUI = command.value1 == 1;
  else if (command.type == BWAPIC::CommandType::EnableFlag)
    data.flags[command.value1] = true;
}

}  // namespace

void capture_boundary(const BWAPI::GameData& data, CallbackBoundary& boundary) {
  boundary.command_count = data.commandCount;
  boundary.has_lat_com = data.hasLatCom;
  boundary.has_gui = data.hasGUI;
}

void ImmediateActionTrace::clear() {
  command_indices_.clear();
}

void ImmediateActionTrace::remember_command(int index) {
  if (index >= 0) command_indices_.push_back(index);
}

bool ImmediateActionTrace::contains_command(int index) const {
  return std::find(command_indices_.begin(), command_indices_.end(), index) !=
         command_indices_.end();
}

bool authorize_immediate_action(BWAPI::GameData& data,
                                BWAPI::TournamentModule& controller,
                                BWAPI::Tournament::ActionID action,
                                void* parameter,
                                ImmediateActionTrace& trace) {
  const int controller_command_begin = data.commandCount;
  const bool allowed = controller.onAction(action, parameter);
  for (int index = controller_command_begin; index < data.commandCount; ++index)
    trace.remember_command(index);
  return allowed;
}

void gate_regular_output(BWAPI::GameData& data, const CallbackBoundary& boundary,
                         BWAPI::TournamentModule& controller,
                         const ImmediateActionTrace& immediate_actions, bool in_game) {
  if (data.commandCount == boundary.command_count) return;
  const int regular_command_end = data.commandCount;
  const int regular_string_end = data.stringCount;
  const BWAPIC::Command* const regular_commands = data.commands + boundary.command_count;
  const std::size_t regular_count = static_cast<std::size_t>(regular_command_end - boundary.command_count);
  std::int32_t* const command_units = Bwapi44Module::module_channel(data).game_command_units;

  // BWAPIClient writes these two shared flags before queuing their commands; rebuild them from the pre-callback state so a denied action is undone.
  data.hasLatCom = boundary.has_lat_com;
  data.hasGUI = boundary.has_gui;

  // Each with the unit command count it was given at, which a command the controller gives while asked takes from the asking one.
  std::vector<std::pair<BWAPIC::Command, std::int32_t>> allowed_commands;
  allowed_commands.reserve(regular_count);
  for (std::size_t offset = 0; offset < regular_count; ++offset) {
    const BWAPIC::Command& command = regular_commands[offset];
    const std::int32_t units = command_units[boundary.command_count + offset];
    const int command_index = boundary.command_count + static_cast<int>(offset);
    if (immediate_actions.contains_command(command_index)) {
      allowed_commands.emplace_back(command, units);
      replay_local_action(data, command);
      continue;
    }
    BWAPI::Tournament::ActionID action = BWAPI::Tournament::EnableFlag;
    if (!mapped_action(command, in_game, action)) {
      allowed_commands.emplace_back(command, units);
      continue;
    }

    int integer_parameter = command.value1;
    bool bool_parameter = command.value1 == 1;
    void* parameter = nullptr;
    char* text = nullptr;
    switch (command.type) {
      case BWAPIC::CommandType::EnableFlag:
      case BWAPIC::CommandType::SetLocalSpeed:
      case BWAPIC::CommandType::SetFrameSkip:
        parameter = &integer_parameter;
        break;
      case BWAPIC::CommandType::SetCommandOptimizerLevel:
        integer_parameter = std::max(0, std::min(4, integer_parameter));
        parameter = &integer_parameter;
        break;
      case BWAPIC::CommandType::SetLatCom:
      case BWAPIC::CommandType::SetGui:
        parameter = &bool_parameter;
        break;
      case BWAPIC::CommandType::Printf:
      case BWAPIC::CommandType::SendText:
      case BWAPIC::CommandType::SetMap:
        text = checked_string(data, command.value1, regular_string_end);
        // vSendTextEx formats into its buffer before it asks.
        if (text != nullptr && command.type == BWAPIC::CommandType::SendText)
          text[Bwapi44Text::ansi_prefix_length(text, std::strlen(text), Bwapi44Text::kSendTextLimit)] = '\0';
        parameter = text;
        break;
      default:
        break;
    }
    const bool takes_text = command.type == BWAPIC::CommandType::Printf ||
                            command.type == BWAPIC::CommandType::SendText ||
                            command.type == BWAPIC::CommandType::SetMap;
    if (takes_text && text == nullptr) {
      std::cerr << "tournament policy: denied malformed " << action_name(action)
                << " command parameter\n";
      continue;
    }
    if (!passes_official_checks(data, command, text)) {
      allowed_commands.emplace_back(command, units);
      continue;
    }

    // Commands the controller issued during a call run before the original allowed command.
    const auto ask = [&](BWAPI::Tournament::ActionID asked, void* value) {
      const int bypass_begin = data.commandCount;
      const bool allowed = controller.onAction(asked, value);
      for (int index = bypass_begin; index < data.commandCount; ++index) {
        allowed_commands.emplace_back(data.commands[index], units);
        replay_local_action(data, data.commands[index]);
      }
      data.commandCount = bypass_begin;
      if (!allowed) std::cerr << "tournament policy: denied " << action_name(asked) << '\n';
      return allowed;
    };
    if (ask(action, parameter)) {
      BWAPIC::Command accepted = command;
      if (parameter == &integer_parameter) accepted.value1 = integer_parameter;
      else if (parameter == &bool_parameter) accepted.value1 = bool_parameter ? 1 : 0;
      // GameImpl::setGUI sets the frame skip through setFrameSkip, which asks again; value2 1 keeps the server from applying it.
      if (command.type == BWAPIC::CommandType::SetGui) {
        int frame_skip = bool_parameter ? -1 : Bwapi44Module::kNoGuiFrameSkip;
        accepted.value2 = ask(BWAPI::Tournament::SetFrameSkip, &frame_skip) ? 0 : 1;
      }
      allowed_commands.emplace_back(accepted, units);
      replay_local_action(data, accepted);
    }
  }

  const std::size_t room = static_cast<std::size_t>(BWAPI::GameData::MAX_COMMANDS - boundary.command_count);
  if (allowed_commands.size() > room) {
    std::cerr << "tournament policy: dropped " << allowed_commands.size() - room << " commands past the " << BWAPI::GameData::MAX_COMMANDS
              << " a frame holds\n";
    allowed_commands.erase(allowed_commands.begin() + static_cast<std::ptrdiff_t>(room), allowed_commands.end());
  }
  int write_index = boundary.command_count;
  for (const auto& [command, units] : allowed_commands) {
    command_units[write_index] = units;
    data.commands[write_index++] = command;
  }
  data.commandCount = write_index;
}

}  // namespace BWRAPI::Bwapi44Tournament
