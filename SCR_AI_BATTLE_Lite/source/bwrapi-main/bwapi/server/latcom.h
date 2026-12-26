#pragma once

#include "../loader/common/latency_command.h"

#include <cstddef>
#include <vector>

namespace BWRAPI::Bwapi44 {

// BWAPI 4.4 latency compensation, server half: GameImpl::addToCommandBuffer and applyLatencyCompensation over CommandTemp.h.
// Both run with Broodwar as the client-side Game whose units the commands name.
class LatencyCompensation {
 public:
  void record(const BWAPI::UnitCommand& command);
  // The frames since the last call, at least one: every update runs one step of the buffer, one that stands still too. An asynchronous client lets frames pass without a projection.
  std::size_t advance(int frame);
  bool pending() const;
  // The frames that passed leave the buffer.
  void apply(std::size_t frames);
  void reset();

 private:
  std::vector<std::vector<BWAPI::Command>> buffer_;
  std::vector<std::vector<BWAPI::Command>> stages_;
  bool have_frame_ = false;
  bool stood_ = false;
  int frame_ = 0;
};

}  // namespace BWRAPI::Bwapi44
