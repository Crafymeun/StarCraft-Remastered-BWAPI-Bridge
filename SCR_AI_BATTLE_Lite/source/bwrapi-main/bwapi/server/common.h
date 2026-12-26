#pragma once

#include <BWAPI/Client/GameData.h>
#include <BWAPI/Client/UnitCommand.h>
#include <BWAPI/UnitCommandType.h>
#include <svnrev.h>

#include "../loader/common/force_inline.h"
#include "../loader/common/module_channel.h"
#include "../loader/common/text.h"

#include <windows.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <limits>
#include <optional>
#include <string>

namespace BWRAPI::Bwapi44 {

constexpr std::uint32_t kClientVersion = Bwapi44Module::kClientVersion;
constexpr int kBwapiRevision = SVN_REV;
constexpr std::size_t kMaxUnits = 10000;
constexpr std::size_t kMaxUnitArray = 1700;
constexpr std::size_t kMaxUnitSearch = 1700 * 2;
constexpr std::size_t kMaxPlayers = 12;
constexpr std::size_t kPlayablePlayerCount = 8;
constexpr std::size_t kNeutralPlayerId = 11;
constexpr std::size_t kMaxBullets = 100;
constexpr std::size_t kMaxMapTiles = 256;
constexpr std::size_t kMaxWalkTiles = 1024;
constexpr std::size_t kMaxRegions = 5000;
constexpr std::size_t kMaxStartLocations = 8;

std::string win_error(const char* operation);

// The folder of the game's executable, empty when Windows does not give it.
std::filesystem::path game_folder();

std::string tournament_advertisement();

template <typename T>
T clamp_i64(std::int64_t value) {
  const auto minimum = static_cast<std::int64_t>(std::numeric_limits<T>::min());
  const auto maximum = static_cast<std::int64_t>(std::numeric_limits<T>::max());
  return static_cast<T>(std::clamp(value, minimum, maximum));
}

BWRAPI_FORCEINLINE inline int points_from_raw(std::int64_t value) {
  if (value < 0) return 0;
  return clamp_i64<int>((value + 255) / 256);
}

inline BWAPI::UnitData* unit_at(BWAPI::GameData& data, int index) {
  return index >= 0 && index < static_cast<int>(std::size(data.units)) ? &data.units[index] : nullptr;
}

// The unit commands a non-zero extra queues behind the unit's current orders.
inline bool is_queued(const BWAPIC::UnitCommand& command) {
  namespace C = BWAPI::UnitCommandTypes::Enum;
  switch (command.type.getID()) {
    case C::Attack_Move:
    case C::Attack_Unit:
    case C::Move:
    case C::Patrol:
    case C::Hold_Position:
    case C::Stop:
    case C::Follow:
    case C::Gather:
    case C::Return_Cargo:
    case C::Repair:
    case C::Load:
    case C::Unload_All:
    case C::Unload_All_Position:
    case C::Right_Click_Position:
    case C::Right_Click_Unit:
      return command.extra != 0;
    default:
      return false;
  }
}

using Bwapi44Text::ansi_from_utf8;
using Bwapi44Text::ansi_prefix_length;
using Bwapi44Text::copy_ansi;
using Bwapi44Text::utf8_from_game_text;

// A bwapi.ini value as the configuration reads it: the variable BWAPI_CONFIG_<SECTION>__<KEY> first, then the file BWAPI_CONFIG_INI names or bwapi-data/bwapi.ini beside the game's executable; empty when unset.
std::string config_string(const char* section, const char* key);

// An integer bwapi.ini value, read where config_string reads; `unset`, which is also what a missing key reads as, gives no value.
std::optional<int> config_int(const char* section, const char* key, int unset);
int instance_number();

class StatusWriter {
 public:
  explicit StatusWriter(const std::filesystem::path& path);
  ~StatusWriter();
  StatusWriter(const StatusWriter&) = delete;
  StatusWriter& operator=(const StatusWriter&) = delete;

  void write(const char* phase, bool connected, const std::string& reason,
             std::uint32_t frame = 0, DWORD target_pid = 0);

 private:
  std::ofstream stream_;
  DWORD pid_ = 0;
  std::optional<std::uint64_t> start_;
};

}  // namespace BWRAPI::Bwapi44
