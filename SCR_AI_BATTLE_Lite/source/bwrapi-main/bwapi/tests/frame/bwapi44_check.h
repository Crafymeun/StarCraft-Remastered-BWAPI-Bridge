#pragma once

#include <chrono>
#include <iostream>
#include <thread>

namespace BWRAPI::Bwapi44::Test {

inline int& failures() {
  static int count = 0;
  return count;
}

#define CHECK(condition)                                                      \
  do {                                                                        \
    if (!(condition)) {                                                       \
      std::cerr << __FILE__ << ':' << __LINE__ << ": check failed: "          \
                << #condition << '\n';                                        \
      ++::BWRAPI::Bwapi44::Test::failures();                                  \
    }                                                                         \
  } while (false)

// Polls `done` until it holds; a limit that passes first fails the test and returns false, so a missing peer cannot hang it.
template <class Done>
bool wait_until(Done&& done, std::chrono::milliseconds limit = std::chrono::seconds(30)) {
  const auto deadline = std::chrono::steady_clock::now() + limit;
  while (!done()) {
    if (std::chrono::steady_clock::now() >= deadline) {
      std::cerr << "timed out waiting for a peer\n";
      ++failures();
      return false;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
  return true;
}

inline int finish() {
  if (failures() != 0) std::cerr << failures() << " check(s) failed\n";
  return failures() == 0 ? 0 : 1;
}

}  // namespace BWRAPI::Bwapi44::Test
