#include "metrics.h"
#include "bwapi44_check.h"

#include <chrono>
#include <cmath>

namespace {

bool near(double value, double expected) {
  return std::abs(value - expected) < 1e-9;
}

}  // namespace

int main() {
  using BWRAPI::Bwapi44::Bwapi44FrameMetrics;
  using BWRAPI::Bwapi44::Test::finish;
  using namespace std::chrono_literals;

  // As FPSCounter: a sample once a second, and at every frame while the count reads 0.
  Bwapi44FrameMetrics metrics;
  const auto start = Bwapi44FrameMetrics::Clock::time_point{} + 100s;
  metrics.on_frame(100, start);
  CHECK(metrics.fps() == 1 && near(metrics.average_fps(), 0.3));

  metrics.on_frame(102, start + 500ms);
  metrics.on_frame(106, start + 1000ms);
  CHECK(metrics.fps() == 6 && near(metrics.average_fps(), 0.3 * 0.7 + 6 * 0.3));

  metrics.leave_match(start + 2000ms);
  CHECK(metrics.fps() == 0 && near(metrics.average_fps(), 0.0));
  metrics.on_frame(8, start + 4000ms);
  CHECK(metrics.fps() == 4 && near(metrics.average_fps(), 1.2));
  return finish();
}
