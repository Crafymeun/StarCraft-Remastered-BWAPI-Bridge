#pragma once

#include <BWAPI.h>
#include <BWAPI/Client.h>

#include <vector>

namespace BWRAPI::Bwapi44Tournament {

struct CallbackBoundary {
  int command_count = 0;
  bool has_lat_com = true;
  bool has_gui = true;
};

// Commands from TournamentModule::onAction, and the command authorized with them, must not go through the policy again after the regular AIModule callback.
struct ImmediateActionTrace {
  void clear();
  void remember_command(int index);
  bool contains_command(int index) const;

 private:
  std::vector<int> command_indices_;
};

// Whether the game, whose folder the channel past the GameData holds, can open the map file.
bool map_file_opens(const BWAPI::GameData& data, const char* name);

void capture_boundary(const BWAPI::GameData& data, CallbackBoundary& boundary);

bool authorize_immediate_action(BWAPI::GameData& data,
                                BWAPI::TournamentModule& controller,
                                BWAPI::Tournament::ActionID action,
                                void* parameter,
                                ImmediateActionTrace& trace);

// Asks the TournamentModule about the general commands appended since `boundary` (unit commands have no ActionID); commands from onAction stay.
// A command the official server refuses before it asks the module goes on without a question; out of the game only what
// Server::processCommands still calls is asked.
void gate_regular_output(BWAPI::GameData& data, const CallbackBoundary& boundary,
                         BWAPI::TournamentModule& controller,
                         const ImmediateActionTrace& immediate_actions, bool in_game = true);

}  // namespace BWRAPI::Bwapi44Tournament
