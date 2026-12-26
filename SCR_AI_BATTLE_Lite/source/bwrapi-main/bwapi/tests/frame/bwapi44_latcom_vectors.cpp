#include "bwapi44_latcom_vectors.h"

#include "../../loader/common/latency_command.h"
#include "../../loader/common/module_host.h"

#include <BWAPI/Client/GameData.h>
#include <BWAPI/EventType.h>
#include <BWAPI/Order.h>
#include <BWAPI/TechType.h>
#include <BWAPI/UnitCommandType.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/UpgradeType.h>

#include <array>
#include <cstdint>
#include <cstring>
#include <iomanip>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

namespace BWRAPI::Bwapi44 {

namespace {

namespace C = BWAPI::UnitCommandTypes::Enum;
namespace O = BWAPI::Orders::Enum;
namespace T = BWAPI::TechTypes::Enum;
namespace U = BWAPI::UnitTypes::Enum;
namespace G = BWAPI::UpgradeTypes::Enum;

constexpr int kMineral = 30;
constexpr int kRefinery = 29;
constexpr int kEnemy = 31;
constexpr int kDepot = 10;
constexpr int kDropship = 20;
constexpr int kBunker = 19;
constexpr int kMarine = 2;
constexpr int kDead = 33;
constexpr int kOverlord = 34;
constexpr int kUnits = 35;

BWAPI::UnitData& add(BWAPI::GameData& data, int id, int type, int player = 0) {
  BWAPI::UnitData& unit = data.units[id];
  unit.id = id;
  unit.exists = true;
  unit.player = player;
  unit.type = type;
  unit.order = O::PlayerGuard;
  unit.secondaryOrder = O::Nothing;
  unit.target = unit.orderTarget = unit.buildUnit = unit.rallyUnit = -1;
  unit.buildType = U::None;
  unit.tech = T::None;
  unit.upgrade = G::None;
  unit.isIdle = true;
  unit.isCompleted = true;
  unit.isPowered = true;
  unit.isInterruptible = true;
  unit.transport = -1;
  unit.hitPoints = 40;
  unit.energy = 100;
  unit.positionX = 100 + id * 32;
  unit.positionY = 200 + id * 16;
  return unit;
}

void queue(BWAPI::UnitData& unit, std::initializer_list<int> types) {
  unit.trainingQueueCount = 0;
  for (const int type : types) unit.trainingQueue[unit.trainingQueueCount++] = type;
  unit.buildType = unit.trainingQueueCount > 0 ? unit.trainingQueue[0] : static_cast<int>(U::None);
  unit.isTraining = unit.trainingQueueCount > 0;
  unit.isIdle = unit.trainingQueueCount == 0;
}

void build_scene(BWAPI::GameData& data) {
  data.playerCount = static_cast<int>(std::size(data.players));
  for (int id = 0; id < 12; ++id) {
    BWAPI::PlayerData& player = data.players[id];
    player.minerals = 1000 + id;
    player.gas = 500 + id;
    for (int& supply : player.supplyUsed) supply = 20;
    for (int& supply : player.supplyTotal) supply = 400;
    player.upgradeLevel[G::Terran_Infantry_Weapons] = 1;
    for (int type = 0; type < U::MAX; ++type) {
      player.allUnitCount[type] = player.completedUnitCount[type] = 1;
      player.isUnitAvailable[type] = true;
    }
  }
  add(data, 0, U::Terran_SCV).carryResourceType = 2;
  auto& builder = add(data, 1, U::Terran_SCV);
  builder.buildUnit = kDepot;
  builder.buildType = U::Terran_Supply_Depot;
  builder.isConstructing = true;
  builder.order = O::ConstructingBuilding;
  add(data, 2, U::Terran_Marine);
  add(data, 3, U::Terran_Marine).hitPoints = 5;
  add(data, 4, U::Terran_Barracks);
  queue(add(data, 5, U::Terran_Barracks), {U::Terran_Marine});
  queue(add(data, 6, U::Terran_Barracks),
        {U::Terran_Marine, U::Terran_Firebat, U::Terran_Medic, U::Terran_Marine, U::Terran_Ghost});
  auto& center = add(data, 7, U::Terran_Command_Center);
  center.buildType = U::Terran_Comsat_Station;
  center.isConstructing = true;
  center.secondaryOrder = O::BuildAddon;
  auto& academy = add(data, 8, U::Terran_Academy);
  academy.tech = T::Stim_Packs;
  academy.remainingResearchTime = 300;
  academy.order = O::ResearchTech;
  auto& bay = add(data, 9, U::Terran_Engineering_Bay);
  bay.upgrade = G::Terran_Infantry_Weapons;
  bay.remainingUpgradeTime = 900;
  bay.order = O::Upgrade;
  auto& depot = add(data, kDepot, U::Terran_Supply_Depot);
  depot.isCompleted = false;
  depot.isConstructing = true;
  depot.buildUnit = 1;
  depot.remainingBuildTime = 200;
  add(data, 11, U::Zerg_Drone).carryResourceType = 1;
  add(data, 12, U::Zerg_Larva);
  add(data, 13, U::Zerg_Hatchery);
  auto& lair = add(data, 14, U::Zerg_Lair);
  lair.buildType = U::Zerg_Lair;
  lair.isMorphing = lair.isConstructing = true;
  lair.isCompleted = false;
  auto& egg = add(data, 15, U::Zerg_Egg);
  queue(egg, {U::Zerg_Zergling});
  egg.isMorphing = egg.isConstructing = true;
  auto& cocoon = add(data, 16, U::Zerg_Cocoon);
  cocoon.buildType = U::Zerg_Guardian;
  cocoon.isMorphing = cocoon.isConstructing = true;
  auto& pool = add(data, 17, U::Zerg_Spawning_Pool);
  pool.isCompleted = false;
  pool.isMorphing = pool.isConstructing = true;
  pool.buildType = U::Zerg_Spawning_Pool;
  add(data, 18, U::Zerg_Hydralisk);
  add(data, kBunker, U::Terran_Bunker);
  add(data, kDropship, U::Terran_Dropship);
  add(data, 21, U::Protoss_Carrier);
  add(data, 22, U::Terran_Siege_Tank_Tank_Mode);
  add(data, 23, U::Terran_Ghost);
  add(data, 24, U::Terran_Wraith);
  add(data, 25, U::Protoss_High_Templar);
  add(data, 26, U::Terran_Factory);
  add(data, 27, U::Zerg_Creep_Colony);
  add(data, 28, U::Protoss_Probe);
  add(data, kRefinery, U::Terran_Refinery);
  add(data, kMineral, U::Resource_Mineral_Field, 11);
  add(data, kEnemy, U::Terran_Marine, 1);
  add(data, 32, U::Zerg_Ultralisk);
  add(data, kDead, U::Terran_Marine).exists = false;
  add(data, kOverlord, U::Zerg_Overlord);
}

std::vector<int> extras_of(int type) {
  switch (type) {
    case C::Train:
      return {U::Terran_Marine, U::Terran_Medic, U::Zerg_Zergling, U::Terran_Nuclear_Missile, U::Protoss_Interceptor};
    case C::Morph:
      return {U::Zerg_Lair, U::Zerg_Lurker, U::Zerg_Lurker_Egg, U::Zerg_Guardian, U::Zerg_Devourer, U::Zerg_Zergling,
              U::Zerg_Greater_Spire};
    case C::Build:
      return {U::Terran_Supply_Depot};
    case C::Build_Addon:
      return {U::Terran_Comsat_Station, U::Terran_Machine_Shop};
    case C::Research:
      return {T::Stim_Packs, T::Lurker_Aspect};
    case C::Upgrade:
      return {G::Terran_Infantry_Weapons, G::Zerg_Carapace};
    case C::Use_Tech:
      return {T::Stim_Packs, T::Tank_Siege_Mode};
    case C::Use_Tech_Position:
      return {T::Psionic_Storm, T::Stim_Packs, T::Scanner_Sweep};
    case C::Use_Tech_Unit:
      return {T::Irradiate, T::Archon_Warp, T::Psionic_Storm};
    case C::Cancel_Train_Slot:
      return {0, 1, 2, 4, 7, -1};
    default:
      return {0, 1};
  }
}

// CommandTemp reads the target of these without a check: a command without one cannot pass canIssueCommand.
bool needs_target(int type) {
  return type == C::Gather || type == C::Load || type == C::Right_Click_Unit || type == C::Use_Tech_Unit;
}

bool takes_target(int type) {
  switch (type) {
    case C::Attack_Unit:
    case C::Follow:
    case C::Gather:
    case C::Load:
    case C::Unload:
    case C::Repair:
    case C::Right_Click_Unit:
    case C::Set_Rally_Unit:
    case C::Use_Tech_Unit:
      return true;
    default:
      return false;
  }
}

template <typename Row>
void write_row(std::ostream& out, char kind, int id, const Row& row) {
  out << kind << ' ' << id << ' ' << std::hex << std::setfill('0');
  const auto* bytes = reinterpret_cast<const unsigned char*>(&row);
  for (std::size_t i = 0; i < sizeof(Row); ++i) out << std::setw(2) << static_cast<int>(bytes[i]);
  out << std::dec << '\n';
}

template <typename Row>
void write_changes(std::ostream& out, char kind, int id, const Row& before, const Row& after) {
  std::int32_t was[sizeof(Row) / 4];
  std::int32_t now[sizeof(Row) / 4];
  std::memcpy(was, &before, sizeof(was));
  std::memcpy(now, &after, sizeof(now));
  for (std::size_t word = 0; word < std::size(was); ++word)
    if (was[word] != now[word]) out << ' ' << kind << id << ':' << word << '=' << now[word];
}

using Issued = std::array<int, 6>;

struct Sequence {
  int rlf;
  std::vector<Issued> commands;
};

std::vector<Issued> repeat(int count, Issued command) { return std::vector<Issued>(static_cast<std::size_t>(count), command); }

// Commands one after another on one unit, each checked against what the ones before it left.
std::vector<Sequence> sequences() {
  const Issued cancel_full{C::Cancel_Train, 6, -1, 0, 0, -2};
  const Issued cancel_one{C::Cancel_Train, 5, -1, 0, 0, -2};
  std::vector<Issued> cancel_then_train = repeat(2, cancel_one);
  cancel_then_train.push_back({C::Train, 5, -1, 0, 0, U::Terran_Marine});
  return {
      {2, repeat(6, cancel_full)},
      {0, repeat(6, cancel_full)},
      {2, repeat(6, {C::Train, 4, -1, 0, 0, U::Terran_Marine})},
      {2, repeat(5, {C::Cancel_Train_Slot, 6, -1, 0, 0, 3})},
      {2, repeat(3, {C::Cancel_Train_Slot, 6, -1, 0, 0, 0})},
      {2, cancel_then_train},
      {2, repeat(2, {C::Morph, 12, -1, 0, 0, U::Zerg_Zergling})},
      {2, repeat(2, {C::Morph, 13, -1, 0, 0, U::Zerg_Lair})},
      {2, repeat(2, {C::Cancel_Research, 8, -1, 0, 0, 0})},
      {2, repeat(2, {C::Cancel_Upgrade, 9, -1, 0, 0, 0})},
  };
}

}  // namespace

// The client's latency compensation (CommandTemp::execute) of every command type over a scene of units, in the official code.
// Lines: "u <id> <hex>" and "p <id> <hex>" give the scene's rows; "c <latcom> <rlf> <type> <unit> <target> <x> <y> <extra>:" and
// then each 32-bit word of a unit (u<id>) or player (p<id>) row that the command changed, as "<kind><id>:<word>=<value>".
// "m <self> <enemy> <neutral>" starts a match over the scene, and "s <rlf>;<type> <unit> <target> <x> <y> <extra>;...: <results>"
// issues the commands in turn as the official client does (canIssueCommand, then CommandTemp::execute), with 1 or 0 for each
// command's result and then the changes of all of them.
void write_latency_vectors(std::ostream& out) {
  auto scene = std::make_unique<BWAPI::GameData>();
  build_scene(*scene);
  auto data = Bwapi44Module::new_game_data();
  std::memcpy(data.get(), scene.get(), sizeof(BWAPI::GameData));
  const Bwapi44Module::ClientGlobals constructing(data.get(), nullptr);
  Bwapi44Module::ModuleGame game(data.get());
  const Bwapi44Module::ClientGlobals globals(data.get(), &game);
  for (int id = 0; id < kUnits; ++id) write_row(out, 'u', id, scene->units[id]);
  for (int id = 0; id < static_cast<int>(std::size(scene->players)); ++id) write_row(out, 'p', id, scene->players[id]);
  const std::vector<int> all_targets{-1, kMineral, kRefinery, kEnemy, kDepot, kDropship, kBunker, kMarine, kDead, kOverlord};
  const std::vector<int> no_target{-1};
  struct Setting {
    bool latcom;
    int rlf;
  };
  for (const Setting setting : {Setting{true, 2}, Setting{true, 0}, Setting{false, 2}}) {
    for (int type = 0; type < C::None; ++type) {
      for (int unit = 0; unit < kUnits; ++unit) {
        if (!setting.latcom && unit != 2) continue;
        for (const int target : takes_target(type) ? all_targets : no_target) {
          if (target < 0 && needs_target(type)) continue;
          for (const int extra : extras_of(type)) {
            std::memcpy(data->units, scene->units, sizeof(BWAPI::UnitData) * kUnits);
            std::memcpy(data->players, scene->players, sizeof(scene->players));
            data->hasLatCom = setting.latcom;
            data->remainingLatencyFrames = setting.rlf;
            const BWAPI::UnitCommand command(game.getUnit(unit), type, target >= 0 ? game.getUnit(target) : nullptr, 320, 640,
                                             extra);
            BWAPI::Command(command).execute();
            out << "c " << setting.latcom << ' ' << setting.rlf << ' ' << type << ' ' << unit << ' ' << target
                << " 320 640 " << extra << ':';
            for (int id = 0; id < kUnits; ++id) write_changes(out, 'u', id, scene->units[id], data->units[id]);
            for (int id = 0; id < static_cast<int>(std::size(scene->players)); ++id)
              write_changes(out, 'p', id, scene->players[id], data->players[id]);
            out << '\n';
          }
        }
      }
    }
  }
  data->self = 0;
  data->enemy = 1;
  data->neutral = 11;
  data->isInGame = true;
  data->eventCount = 1;
  data->events[0].type = BWAPI::EventType::MatchStart;
  Bwapi44Module::client_update(game, *data);
  out << "m " << data->self << ' ' << data->enemy << ' ' << data->neutral << '\n';
  for (const Sequence& sequence : sequences()) {
    std::memcpy(data->units, scene->units, sizeof(BWAPI::UnitData) * kUnits);
    std::memcpy(data->players, scene->players, sizeof(scene->players));
    data->hasLatCom = true;
    data->remainingLatencyFrames = sequence.rlf;
    out << "s " << sequence.rlf;
    std::string results;
    for (const Issued& issued : sequence.commands) {
      out << ';' << issued[0] << ' ' << issued[1] << ' ' << issued[2] << ' ' << issued[3] << ' ' << issued[4] << ' ' << issued[5];
      const BWAPI::UnitCommand command(game.getUnit(issued[1]), issued[0], issued[2] >= 0 ? game.getUnit(issued[2]) : nullptr,
                                       issued[3], issued[4], issued[5]);
      const bool issues = command.unit->canIssueCommand(command);
      if (issues) BWAPI::Command(command).execute();
      results.push_back(issues ? '1' : '0');
    }
    out << ": " << results;
    for (int id = 0; id < kUnits; ++id) write_changes(out, 'u', id, scene->units[id], data->units[id]);
    for (int id = 0; id < static_cast<int>(std::size(scene->players)); ++id)
      write_changes(out, 'p', id, scene->players[id], data->players[id]);
    out << '\n';
  }
}

}  // namespace BWRAPI::Bwapi44
