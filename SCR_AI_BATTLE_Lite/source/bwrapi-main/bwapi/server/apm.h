#pragma once

namespace BWRAPI::Bwapi44 {

// BWAPI 4.4's APMCounter: selections count only in the with-selects figure.
class ApmCounter {
 public:
  void reset() noexcept;
  void update(int frame) noexcept;
  int apm(bool selects) const noexcept { return selects ? apm_selects_ : apm_no_selects_; }
  void add(int selections, int commands) noexcept {
    selects_ += selections;
    no_selects_ += commands;
    selects_ += commands;
  }

 private:
  long double no_selects_ = 0.0L;
  long double selects_ = 0.0L;
  int apm_no_selects_ = 0;
  int apm_selects_ = 0;
  int last_update_frame_ = 0;
};

}  // namespace BWRAPI::Bwapi44
