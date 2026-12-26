#include "latcom.h"

#include <algorithm>
#include <iterator>
#include <utility>

namespace BWRAPI::Bwapi44 {

// The game is read after its whole frame step, so the stages BWAPI.dll keeps past the frame the game takes a command on are already
// in the game's state on that frame: they leave the buffer a frame earlier, and that frame runs no current-frame stage. While the
// frame stands still (paused) the game steps nothing, so the buffer keeps the official layout.
void LatencyCompensation::record(const BWAPI::UnitCommand& command) {
  stages_.clear();
  std::move(BWAPI::Command{command}).insertIntoCommandBuffer(stages_);
  const auto taken = static_cast<std::size_t>(std::max(BWAPI::Broodwar->getRemainingLatencyFrames(), 0));
  for (std::size_t at = 0; at < stages_.size(); ++at) {
    if (stages_[at].empty() || (at == 0 && taken == 0 && !stood_)) continue;
    const std::size_t to = at < taken || stood_ ? at : at - 1;
    if (buffer_.size() <= to) buffer_.resize(to + 1);
    std::move(stages_[at].begin(), stages_[at].end(), std::back_inserter(buffer_[to]));
  }
}

std::size_t LatencyCompensation::advance(int frame) {
  const int frames = have_frame_ ? frame - frame_ : 1;
  stood_ = frames == 0;
  have_frame_ = true;
  frame_ = frame;
  return static_cast<std::size_t>(std::max(frames, 1));
}

bool LatencyCompensation::pending() const {
  return std::any_of(buffer_.begin(), buffer_.end(), [](const auto& frame) { return !frame.empty(); });
}

void LatencyCompensation::apply(std::size_t frames) {
  if (stood_ && !buffer_.empty())
    for (auto& command : buffer_.front()) command.execute(true);
  buffer_.erase(buffer_.begin(), buffer_.begin() + static_cast<std::ptrdiff_t>(std::min(frames, buffer_.size())));
  const int latency = BWAPI::Broodwar->getRemainingLatencyFrames();
  for (int buf = 0; buf < latency && buf < static_cast<int>(buffer_.size()); ++buf)
    for (auto& command : buffer_[static_cast<std::size_t>(buf)]) command.execute();
  if (buffer_.size() < static_cast<std::size_t>(latency + 15)) buffer_.resize(static_cast<std::size_t>(latency + 15));
}

void LatencyCompensation::reset() {
  buffer_.clear();
  have_frame_ = false;
  stood_ = false;
  frame_ = 0;
}

}  // namespace BWRAPI::Bwapi44
