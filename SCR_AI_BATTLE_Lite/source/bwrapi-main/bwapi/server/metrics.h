#pragma once

#include <chrono>

namespace BWRAPI::Bwapi44 {

// Host-side counterpart of the pinned BWAPI 4.4 FPSCounter, sampled from accepted MatchFrame publications on a monotonic clock.
class Bwapi44FrameMetrics {
 public:
  using Clock = std::chrono::steady_clock;

  // GameImpl's counter as it is made: its last update at the clock's epoch, frame 0.
  void reset() noexcept;
  // GameImpl::updateStatistics, on every match frame.
  void on_frame(int frame, Clock::time_point observed_at) noexcept;
  // GameImpl::onGameEnd's init(): the next match's first update counts from here.
  void leave_match(Clock::time_point observed_at) noexcept;

  int fps() const noexcept;
  double average_fps() const noexcept;

 private:
  void initialize(int frame, Clock::time_point observed_at) noexcept;
  void update(int frame, Clock::time_point observed_at) noexcept;

  int last_update_frame_ = 0;
  long double fps_ = 0.0L;
  long double average_fps_ = 0.0L;
  Clock::time_point last_update_time_{};
};

}  // namespace BWRAPI::Bwapi44
