#pragma once

#include <bwrapi.h>

#include <cstdint>
#include <string_view>

namespace BWRAPI::Bwapi44 {

// `sent` is how many times /cheats sends the line, in table order.
struct Cheat {
  std::string_view name;
  std::uint32_t cheat;
  int sent = 0;
};

inline constexpr Cheat kCheats[] = {
    {"power overwhelming", BWR_CHEAT_POWER_OVERWHELMING, 1},
    {"operation cwal", BWR_CHEAT_OPERATION_CWAL, 1},
    {"the gathering", BWR_CHEAT_THE_GATHERING, 1},
    {"medieval man", BWR_CHEAT_MEDIEVAL_MAN, 1},
    {"black sheep wall", BWR_CHEAT_BLACK_SHEEP_WALL, 1},
    {"food for thought", BWR_CHEAT_FOOD_FOR_THOUGHT, 1},
    {"modify the phase variance", BWR_CHEAT_MODIFY_THE_PHASE_VARIANCE, 1},
    {"something for nothing", BWR_CHEAT_SOMETHING_FOR_NOTHING, 3},
    {"show me the money", BWR_CHEAT_SHOW_ME_THE_MONEY, 5},
    {"game over man", BWR_CHEAT_GAME_OVER_MAN},
    {"there is no cow level", BWR_CHEAT_THERE_IS_NO_COW_LEVEL},
    {"staying alive", BWR_CHEAT_STAYING_ALIVE},
    {"ophelia", BWR_CHEAT_OPHELIA},
    {"war aint what it used to be", BWR_CHEAT_WAR_AINT_WHAT_IT_USED_TO_BE},
    {"whats mine is mine", BWR_CHEAT_WHATS_MINE_IS_MINE},
    {"breathe deep", BWR_CHEAT_BREATHE_DEEP},
    {"noglues", BWR_CHEAT_NOGLUES},
};

}  // namespace BWRAPI::Bwapi44
