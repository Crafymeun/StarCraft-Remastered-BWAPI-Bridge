#pragma once

#include <ostream>

namespace BWRAPI::Bwapi44 {

// What bwapi/python/tests/test_latcom.py compares the Python client's latency compensation with.
void write_latency_vectors(std::ostream& out);

}  // namespace BWRAPI::Bwapi44
