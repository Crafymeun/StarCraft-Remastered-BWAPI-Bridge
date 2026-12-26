#include "metrics.h"

#include <chrono>
#include <cmath>

namespace BWRAPI::Bwapi44 {

void Bwapi44FrameMetrics::reset() noexcept {
  last_update_frame_ = 0;
  fps_ = 0.0L;
  average_fps_ = 0.0L;
  last_update_time_ = {};
}

void Bwapi44FrameMetrics::on_frame(int frame, Clock::time_point observed_at) noexcept {
  update(frame, observed_at);
}

void Bwapi44FrameMetrics::leave_match(Clock::time_point observed_at) noexcept {
  initialize(0, observed_at);
}

int Bwapi44FrameMetrics::fps() const noexcept {
  return static_cast<int>(std::round(fps_));
}

double Bwapi44FrameMetrics::average_fps() const noexcept {
  return static_cast<double>(average_fps_);
}

void Bwapi44FrameMetrics::initialize(int frame,
                                      Clock::time_point observed_at) noexcept {
  last_update_time_ = observed_at;
  last_update_frame_ = frame;
  fps_ = 0.0L;
  average_fps_ = 0.0L;
}

void Bwapi44FrameMetrics::update(int frame,
                                  Clock::time_point observed_at) noexcept {
  const auto elapsed = observed_at - last_update_time_;
  if (elapsed < std::chrono::seconds(1) && fps_ != 0.0L) return;

  const auto one_second =
      std::chrono::duration_cast<Clock::duration>(std::chrono::seconds(1)).count();
  const auto elapsed_count = elapsed.count();
  // A coarse steady_clock tick must not publish an infinite first sample; the next frame retries from the same timestamp, as the pinned FPSCounter does.
  if (one_second <= 0 || elapsed_count <= 0) return;

  const int frame_difference = frame - last_update_frame_;
  const long double elapsed_seconds =
      static_cast<long double>(elapsed_count) / one_second;
  fps_ = frame_difference / elapsed_seconds;
  average_fps_ = average_fps_ * 0.7 + fps_ * 0.3;
  last_update_frame_ = frame;
  last_update_time_ = observed_at;
}

}  // namespace BWRAPI::Bwapi44
