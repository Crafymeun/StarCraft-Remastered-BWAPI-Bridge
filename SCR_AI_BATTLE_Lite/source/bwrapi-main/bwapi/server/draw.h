#pragma once

#include <BWAPI/Client/GameData.h>

#include <bwrapi.h>

#include <cstdint>
#include <string>
#include <vector>

namespace BWRAPI::Bwapi44 {

// The client's draw shapes as the bwr_draw list: BWAPI colors as game palette indices, text as UTF-8 (a bot writes it in the system code page).
class DrawList {
 public:
  const BwrDrawList* build(const BWAPI::GameData* data);

 private:
  std::vector<BwrShape> shapes_;
  std::string text_;
  BwrDrawList list_{};
};

}  // namespace BWRAPI::Bwapi44
