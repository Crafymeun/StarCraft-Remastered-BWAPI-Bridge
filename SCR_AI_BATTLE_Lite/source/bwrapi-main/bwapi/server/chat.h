#pragma once

#include "common.h"

#include <string>

namespace BWRAPI::Bwapi44 {

// Game commands the server writes into GameData as the official server does with its own: chat sent as the player, a line printed on the screen, a flag enabled.
void send_text(BWAPI::GameData& data, const std::string& text);
void print_text(BWAPI::GameData& data, const std::string& text);
void enable_flag(BWAPI::GameData& data, int flag);

// GameImpl::parseText: chat commands the server runs itself; a recognized line becomes game commands and never reaches the client as SendText. _DEBUG-only commands are not in the set.
class ChatCommands {
 public:
  bool parse(const std::string& text, BWAPI::GameData& data);
  static bool recognizes(const std::string& text);
  bool grid = false;
  bool showfps = false;
  void append_overlay_shapes(BWAPI::GameData& data, int view_width, int view_height, float zoom);
};

}  // namespace BWRAPI::Bwapi44
