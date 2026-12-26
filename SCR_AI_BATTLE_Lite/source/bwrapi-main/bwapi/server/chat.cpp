#include "chat.h"

#include "cheats.h"

#include <BWAPI/Client/Command.h>
#include <BWAPI/Client/Shape.h>
#include <BWAPI/Color.h>
#include <BWAPI/CoordinateType.h>
#include <BWAPI/Position.h>

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <optional>
#include <sstream>
#include <utility>

namespace BWRAPI::Bwapi44 {

namespace {

// A command or string dropped for a full buffer still counts as recognized.
void add_command(BWAPI::GameData& data, BWAPIC::CommandType::Enum type, int value1 = 0,
                 int value2 = 0) {
  if (data.commandCount >= BWAPI::GameData::MAX_COMMANDS) return;
  data.commands[data.commandCount++] = BWAPIC::Command(type, value1, value2);
}

int add_string(BWAPI::GameData& data, const std::string& text) {
  if (data.stringCount >= BWAPI::GameData::MAX_STRINGS) return -1;
  const int index = data.stringCount++;
  char* destination = data.strings[index];
  const std::size_t length = ansi_prefix_length(text.data(), text.size(), sizeof(data.strings[0]) - 1);
  std::memcpy(destination, text.data(), length);
  destination[length] = '\0';
  return index;
}

void add_shape(BWAPI::GameData& data, const BWAPIC::Shape& shape) {
  if (data.shapeCount >= BWAPI::GameData::MAX_SHAPES) return;
  data.shapes[data.shapeCount++] = shape;
}

void add_text_shape(BWAPI::GameData& data, const char* text, int x, int y) {
  const int index = add_string(data, text);
  if (index < 0) return;
  add_shape(data, BWAPIC::Shape(BWAPIC::ShapeType::Text, BWAPI::CoordinateType::Screen, x, y, 0,
                                0, index, BWAPI::Text::Size::Small, 0, false));
}

enum class Line { Leave, Speed, FrameSkip, Cheats, Restart, NoGui, Wmode, Grid, Fps };

std::optional<Line> read_command(std::istringstream& line) {
  static const std::pair<const char*, Line> kLines[] = {
      {"/leave", Line::Leave},     {"/speed", Line::Speed}, {"/fs", Line::FrameSkip}, {"/cheats", Line::Cheats},
      {"/restart", Line::Restart}, {"/nogui", Line::NoGui}, {"/wmode", Line::Wmode}, {"/grid", Line::Grid}, {"/fps", Line::Fps},
  };
  std::string cmd;
  line >> cmd;
  for (const auto& [name, command] : kLines)
    if (cmd == name) return command;
  return std::nullopt;
}

}  // namespace

void send_text(BWAPI::GameData& data, const std::string& text) {
  const int index = add_string(data, text);
  if (index >= 0) add_command(data, BWAPIC::CommandType::SendText, index);
}

void print_text(BWAPI::GameData& data, const std::string& text) {
  const int index = add_string(data, text);
  if (index >= 0) add_command(data, BWAPIC::CommandType::Printf, index);
}

void enable_flag(BWAPI::GameData& data, int flag) { add_command(data, BWAPIC::CommandType::EnableFlag, flag); }

bool ChatCommands::recognizes(const std::string& text) {
  std::istringstream line(text);
  return read_command(line).has_value();
}

bool ChatCommands::parse(const std::string& text, BWAPI::GameData& data) {
  namespace C = BWAPIC::CommandType;
  std::istringstream line(text);
  const std::optional<Line> command = read_command(line);
  if (!command) return false;
  switch (*command) {
    case Line::Leave:
      add_command(data, C::LeaveGame);
      break;
    case Line::Speed: {
      // As in parseText, a number that fails to parse reads as 0 and a missing one keeps the default.
      int speed = -1;
      line >> speed;
      // value2 of 1 in GameData marks the typed command, which runs even when bwapi.ini fixes the speed.
      add_command(data, C::SetLocalSpeed, speed, 1);
      print_text(data, "Changed game speed");
      break;
    }
    case Line::FrameSkip: {
      int skip = 1;
      line >> skip;
      add_command(data, C::SetFrameSkip, skip);
      print_text(data, "Altered frame skip");
      break;
    }
    case Line::Cheats:
      for (const Cheat& cheat : kCheats)
        for (int i = 0; i < cheat.sent; ++i) send_text(data, std::string(cheat.name));
      break;
    case Line::Restart:
      add_command(data, C::RestartGame);
      break;
    case Line::NoGui: {
      // The official setGUI takes effect at once, so a second /nogui of the same round flips the first one back.
      bool gui = data.hasGUI;
      for (int index = 0; index < std::min(data.commandCount, BWAPI::GameData::MAX_COMMANDS); ++index)
        if (data.commands[index].type == C::SetGui) gui = data.commands[index].value1 == 1;
      add_command(data, C::SetGui, gui ? 0 : 1);
      // printf shows nothing while the GUI is off, so the state it can show after SetGui is judged is only this one.
      print_text(data, "GUI: enabled");
      break;
    }
    case Line::Wmode:
      // The game DLL toggles the window; the server only says so, as the official parseText does.
      print_text(data, "Toggled windowed mode.");
      break;
    case Line::Grid:
      grid = !grid;
      print_text(data, grid ? "Matrix grid enabled" : "Matrix grid disabled");
      break;
    case Line::Fps:
      showfps = !showfps;
      print_text(data, showfps ? "FPS display enabled" : "FPS display disabled");
      break;
  }
  return true;
}

void ChatCommands::append_overlay_shapes(BWAPI::GameData& data, int view_width, int view_height, float zoom) {
  if (!data.hasGUI) return;
  const int screen_x = data.screenX;
  const int screen_y = data.screenY;
  if (grid) {
    const int grey = BWAPI::Colors::Grey.getID();
    const int first_x = screen_x / 32;
    const int end_x = (screen_x + view_width) / 32 + 1;
    const int first_y = screen_y / 32;
    const int end_y = (screen_y + view_height) / 32 + 1;
    for (int ty = first_y; ty < end_y; ++ty) {
      for (int tx = first_x; tx < end_x; ++tx) {
        for (int i = 0; i < 32; i += 4) {
          add_shape(data, BWAPIC::Shape(BWAPIC::ShapeType::Line, BWAPI::CoordinateType::Map,
                                        tx * 32 + 32, ty * 32 + i, tx * 32 + 32, ty * 32 + i + 2,
                                        0, 0, grey, false));
          add_shape(data, BWAPIC::Shape(BWAPIC::ShapeType::Line, BWAPI::CoordinateType::Map,
                                        tx * 32 + i, ty * 32 + 32, tx * 32 + i + 2, ty * 32 + 32,
                                        0, 0, grey, false));
        }
      }
    }
    // The mouse is in game screen pixels; without user input it is the unknown position, which the official text adds as it is.
    const auto tile_of = [zoom](int screen, int mouse, int unknown) {
      return static_cast<unsigned>((screen + (mouse == unknown ? mouse : static_cast<int>(mouse / zoom))) / 32);
    };
    char tile[64];
    std::snprintf(tile, sizeof tile, "%c(%u, %u)", static_cast<int>(BWAPI::Text::White),
                  tile_of(screen_x, data.mouseX, BWAPI::Positions::Unknown.x),
                  tile_of(screen_y, data.mouseY, BWAPI::Positions::Unknown.y));
    add_text_shape(data, tile, 64, 288);
  }
  if (showfps) {
    char text[96];
    std::snprintf(text, sizeof text, "%cFrame Rate (Logical Frames)\nLFPS: %d\nAvg LFPS:%.3f",
                  static_cast<int>(BWAPI::Text::Yellow), data.fps, data.averageFPS);
    add_text_shape(data, text, 1, 1);
  }
}

}  // namespace BWRAPI::Bwapi44
