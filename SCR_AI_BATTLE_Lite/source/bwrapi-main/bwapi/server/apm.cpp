#include "apm.h"

#include <cmath>

namespace BWRAPI::Bwapi44 {

namespace {

constexpr int kFrameMs = 42;
constexpr long double kWindowMinutes = 0.95L;

}  // namespace

void ApmCounter::reset() noexcept {
  no_selects_ = selects_ = 0.0L;
  apm_no_selects_ = apm_selects_ = 0;
}

void ApmCounter::update(int frame) noexcept {
  const long double interval = kWindowMinutes;
  const int time_difference = (frame - last_update_frame_) * kFrameMs;
  const int total_time = frame * kFrameMs;
  const long double decay = std::exp(-time_difference / (interval * 60000));
  selects_ *= decay;
  no_selects_ *= decay;
  long double duration_factor = 1.0L - std::exp(-total_time / (interval * 60000));
  if (duration_factor < 1e-100L) duration_factor = 1e-100L;
  apm_selects_ = static_cast<int>(selects_ / (interval * duration_factor));
  apm_no_selects_ = static_cast<int>(no_selects_ / (interval * duration_factor));
  last_update_frame_ = frame;
}

}  // namespace BWRAPI::Bwapi44
