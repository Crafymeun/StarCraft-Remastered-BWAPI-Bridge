#include "console.h"

#include "bwapi_rules.h"

#include <cmath>

namespace BWRAPI::Bwapi44 {

void ServerConsole::write_lines(BWAPI::GameData& data) {
  for (const std::string& line : command_lines_) chat_.parse(line, data);
  command_lines_.clear();
  if (data.flags[BWAPI::Flag::UserInput])
    for (const std::string& line : typed_lines_) send_text(data, line);
  typed_lines_.clear();
}

void ServerConsole::note_screen_size(const BwrFrame& frame) {
  if (frame.viewport == nullptr || frame.viewport->rows == 0) return;
  const BwrViewport& viewport = *frame.viewport;
  if (known(viewport.screen_width[0]) && known(viewport.screen_height[0])) {
    screen_width_ = viewport.screen_width[0];
    screen_height_ = viewport.screen_height[0];
    zoom_ = viewport.zoom[0];
    view_width_ = viewport.width[0];
    view_height_ = static_cast<int>(std::lround(screen_height_ / zoom_));
  }
}

}
