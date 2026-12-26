#pragma once

#include "chat.h"
#include "common.h"
#include "session.h"

#include <string>
#include <vector>

namespace BWRAPI::Bwapi44 {

// What the official server does at its own console: the chat commands it runs itself and the /grid and /fps overlays.
class ServerConsole {
 public:
  // A line the official server would run itself runs with the client's next update; the rest wait for user input.
  void queue_command(const std::string& line) { command_lines_.push_back(line); }
  void queue_typed(const std::string& line) { typed_lines_.push_back(line); }
  bool has_lines() const { return !command_lines_.empty() || !typed_lines_.empty(); }
  void drop_typed() { typed_lines_.clear(); }
  void drop_lines() {
    command_lines_.clear();
    typed_lines_.clear();
  }
  // Writes the queued lines as game commands; typed lines are chat only while user input is enabled.
  void write_lines(BWAPI::GameData& data);

  bool grid() const { return chat_.grid; }
  bool show_fps() const { return chat_.showfps; }
  bool overlays_active() const { return chat_.grid || chat_.showfps; }
  // An overlay that was drawn is cleared by one more update after it is turned off.
  bool overlay_due() const { return overlays_active() || overlay_drawn_; }
  void overlay_updated() { overlay_drawn_ = overlays_active(); }
  // The grid covers the game screen buffer; until a frame reads it the overlay keeps a size that fits the widest window.
  // The buffer is in game screen pixels, the part of the map it shows (the buffer divided by the zoom) in map pixels.
  void note_screen_size(const BwrFrame& frame);
  int screen_width() const { return screen_width_; }
  int screen_height() const { return screen_height_; }
  int view_width() const { return view_width_; }
  int view_height() const { return view_height_; }
  void append_overlay_shapes(BWAPI::GameData& data) { chat_.append_overlay_shapes(data, view_width_, view_height_, zoom_); }

 private:
  ChatCommands chat_;
  std::vector<std::string> command_lines_;
  std::vector<std::string> typed_lines_;
  bool overlay_drawn_ = false;
  int screen_width_ = 1280;
  int screen_height_ = 480;
  int view_width_ = 1280;
  int view_height_ = 480;
  float zoom_ = 1.0f;
};

}
