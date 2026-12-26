#include "command_check.h"
#include "bwapi44_check.h"
#include "bwapi44_latcom_vectors.h"
#include "../loader/common/module_host.h"

#include <BWAPI/Order.h>
#include <BWAPI/Race.h>
#include <BWAPI/UnitCommandType.h>
#include <BWAPI/UnitType.h>

#include <functional>
#include <iostream>
#include <memory>
#include <string_view>

namespace BWAPI {
void bwrapi_issue_latency_compensation(const UnitCommand& command);
}

using namespace BWRAPI::Bwapi44;

namespace {

namespace O = BWAPI::Orders::Enum;
namespace U = BWAPI::UnitTypes::Enum;
namespace C = BWAPI::UnitCommandTypes;

constexpr int kUnit = 5;
constexpr int kTarget = 7;
constexpr int kTerran = BWAPI::Races::Enum::Terran;

struct Server {
  BWRAPI::Bwapi44Module::GameDataBlock data = BWRAPI::Bwapi44Module::new_game_data();
  CommandCheck check;
  int frame = 10;

  Server() { data->playerCount = static_cast<int>(std::size(data->players)); }

  // A new frame from the game, then the server's compensation and the copy the client's commands are taken on.
  void project(int unit_type, int rlf, int minerals = 500, int gas = 200, int supply = 10,
               const std::function<void(BWAPI::UnitData&)>& game = {}) {
    data->hasLatCom = true;
    data->remainingLatencyFrames = rlf;
    auto& unit = data->units[kUnit];
    unit = {};
    unit.id = kUnit;
    unit.exists = true;
    unit.player = 0;
    unit.type = unit_type;
    unit.order = O::PlayerGuard;
    unit.secondaryOrder = O::Nothing;
    unit.target = unit.orderTarget = unit.buildUnit = unit.rallyUnit = -1;
    unit.buildType = U::None;
    unit.isIdle = true;
    unit.isCompleted = true;
    unit.hitPoints = 40;
    if (game) game(unit);
    auto& mineral = data->units[kTarget];
    mineral = {};
    mineral.id = kTarget;
    mineral.exists = true;
    mineral.player = 11;
    mineral.type = U::Resource_Mineral_Field;
    mineral.isCompleted = true;
    auto& player = data->players[0];
    player.minerals = minerals;
    player.gas = gas;
    player.supplyUsed[kTerran] = supply;
    check.apply(*data, frame++);
    check.capture(*data, {kUnit, kTarget});
  }
  void record(BWAPI::UnitCommandType type, int target = -1, int extra = 0) {
    check.record(check.command_of(BWAPIC::UnitCommand{type, kUnit, target, 0, 0, extra}));
  }
  const BWAPI::UnitData& unit() const { return data->units[kUnit]; }
};

void gather_shows_until_game_acts() {
  Server server;
  server.project(U::Zerg_Drone, 2);
  server.record(C::Gather, kTarget);
  CHECK(server.unit().order == O::PlayerGuard);

  server.project(U::Zerg_Drone, 1);
  CHECK(server.unit().target == kTarget && server.unit().order == O::MoveToMinerals);
  CHECK(server.unit().isGathering && server.unit().isMoving && !server.unit().isIdle);

  server.project(U::Zerg_Drone, 0);
  CHECK(server.unit().target == -1 && server.unit().order == O::PlayerGuard && server.unit().isIdle);
}

void skipped_frames_count() {
  Server server;
  server.project(U::Zerg_Drone, 3);
  server.record(C::Move);
  ++server.frame;
  server.project(U::Zerg_Drone, 1);
  CHECK(server.unit().order == O::Move);
  server.project(U::Zerg_Drone, 0);
  CHECK(server.unit().order == O::PlayerGuard);
}

void queue_marines(BWAPI::UnitData& unit, int count) {
  for (int i = 0; i < count; ++i) unit.trainingQueue[i] = U::Terran_Marine;
  unit.trainingQueueCount = count;
  unit.buildType = count > 0 ? U::Terran_Marine : U::None;
  unit.isTraining = count > 0;
  unit.isIdle = count == 0;
}

// The frame the game takes a command on already shows all of it, the queue and supply of a Train too: no frame shows it twice.
void train_shows_until_game_takes_it() {
  Server server;
  const BWAPI::UnitType marine = BWAPI::UnitTypes::Terran_Marine;
  const int minerals = 500 - marine.mineralPrice();
  const int supply = 10 + marine.supplyRequired();
  const auto queued = [](BWAPI::UnitData& unit) { queue_marines(unit, 1); };
  const auto& player = server.data->players[0];
  server.project(U::Terran_Barracks, 2);
  server.record(C::Train, -1, U::Terran_Marine);

  server.project(U::Terran_Barracks, 2);
  CHECK(player.minerals == minerals && player.supplyUsed[kTerran] == supply);
  CHECK(server.unit().trainingQueueCount == 1 && server.unit().trainingQueue[0] == U::Terran_Marine);
  CHECK(server.unit().isTraining && server.unit().remainingTrainTime == marine.buildTime());

  for (int frame = 0; frame < 3; ++frame) {
    server.project(U::Terran_Barracks, 2, minerals, 200, supply, queued);
    CHECK(player.minerals == minerals && player.supplyUsed[kTerran] == supply);
    CHECK(server.unit().trainingQueueCount == 1);
  }
}

// A frame that stands still (paused) runs one step of the buffer in every update, as the official applyLatencyCompensation does, and
// the stage that leaves it runs once more as the current-frame stage: a Train shows its queue slot and supply through one update more
// than the remaining latency, without its minerals, which the official command takes from the game on that frame. Then nothing is left
// while the game has done nothing.
void a_standing_frame_runs_a_step_of_the_buffer() {
  Server server;
  const BWAPI::UnitType marine = BWAPI::UnitTypes::Terran_Marine;
  const int supply = 10 + marine.supplyRequired();
  const auto& player = server.data->players[0];
  const auto stand = [&](int unit_type) {
    --server.frame;
    server.project(unit_type, 2);
  };
  server.project(U::Terran_Barracks, 2);
  server.record(C::Train, -1, U::Terran_Marine);
  stand(U::Terran_Barracks);
  CHECK(player.minerals == 500 - marine.mineralPrice() && player.supplyUsed[kTerran] == supply &&
        server.unit().trainingQueueCount == 1);
  stand(U::Terran_Barracks);
  CHECK(player.minerals == 500 && player.supplyUsed[kTerran] == supply && server.unit().trainingQueueCount == 1);
  stand(U::Terran_Barracks);
  CHECK(player.minerals == 500 && player.supplyUsed[kTerran] == 10 && server.unit().trainingQueueCount == 0);

  server.project(U::Zerg_Drone, 2);
  server.record(C::Gather, kTarget);
  stand(U::Zerg_Drone);
  CHECK(server.unit().target == kTarget && server.unit().order == O::MoveToMinerals);
  stand(U::Zerg_Drone);
  CHECK(server.unit().target == -1 && server.unit().order == O::PlayerGuard);
}

void cancel_shows_until_game_takes_it() {
  Server server;
  const BWAPI::UnitType marine = BWAPI::UnitTypes::Terran_Marine;
  const auto two = [](BWAPI::UnitData& unit) { queue_marines(unit, 2); };
  const auto one = [](BWAPI::UnitData& unit) { queue_marines(unit, 1); };
  const int supply = 10 + 2 * marine.supplyRequired();
  const auto& player = server.data->players[0];
  server.project(U::Terran_Barracks, 2, 500, 200, supply, two);
  server.record(C::Cancel_Train);

  server.project(U::Terran_Barracks, 2, 500, 200, supply, two);
  CHECK(player.minerals == 500 + marine.mineralPrice());
  CHECK(player.supplyUsed[kTerran] == supply - marine.supplyRequired() && server.unit().trainingQueueCount == 1);

  for (int frame = 0; frame < 4; ++frame) {
    server.project(U::Terran_Barracks, 2, 500 + marine.mineralPrice(), 200, supply - marine.supplyRequired(), one);
    CHECK(player.minerals == 500 + marine.mineralPrice());
    CHECK(player.supplyUsed[kTerran] == supply - marine.supplyRequired() && server.unit().trainingQueueCount == 1);
  }
}

void morph_steps_follow_the_buffer() {
  Server server;
  const BWAPI::UnitType lair = BWAPI::UnitTypes::Zerg_Lair;
  server.project(U::Zerg_Hatchery, 2);
  server.record(C::Morph, -1, U::Zerg_Lair);

  server.project(U::Zerg_Hatchery, 2);
  CHECK(server.data->players[0].minerals == 500 - lair.mineralPrice());
  CHECK(server.data->players[0].gas == 200 - lair.gasPrice());
  CHECK(server.unit().type == U::Zerg_Lair && server.unit().order == O::IncompleteBuilding);

  server.project(U::Zerg_Hatchery, 2);
  CHECK(server.data->players[0].minerals == 500 && server.unit().order == O::PlayerGuard);
}

void off_queued_and_reset_do_nothing() {
  Server server;
  server.project(U::Zerg_Drone, 2);
  server.record(C::Gather, kTarget);
  server.data->hasLatCom = false;
  server.check.apply(*server.data, server.frame++);
  CHECK(server.unit().target == -1 && server.unit().order == O::PlayerGuard);

  server.project(U::Zerg_Drone, 2);
  server.record(C::Gather, kTarget, 1);
  server.project(U::Zerg_Drone, 1);
  CHECK(server.unit().target == -1);

  server.project(U::Zerg_Drone, 2);
  server.record(C::Gather, kTarget);
  server.check.reset_latency();
  server.project(U::Zerg_Drone, 1);
  CHECK(server.unit().target == -1);
}

// A command meets the server's state with the commands before it taken, as Server::processCommands has them.
void each_command_sees_those_before_it() {
  Server server;
  const BWAPI::UnitType marine = BWAPI::UnitTypes::Terran_Marine;
  server.project(U::Terran_Barracks, 2);
  server.record(C::Train, -1, U::Terran_Marine);
  server.record(C::Train, -1, U::Terran_Marine);
  server.project(U::Terran_Barracks, 1);
  CHECK(server.data->players[0].minerals == 500 - 2 * marine.mineralPrice());
  CHECK(server.unit().trainingQueueCount == 2);
}

// The training queue keeps to its five slots where CommandTemp.h would write past them.
void the_training_queue_keeps_its_five_slots() {
  Server server;
  server.project(U::Terran_Barracks, 2);
  for (int i = 0; i < 7; ++i) server.record(C::Train, -1, U::Terran_Firebat);
  server.project(U::Terran_Barracks, 1);
  CHECK(server.unit().trainingQueueCount == 5 && server.unit().tech == 0);

  server.project(U::Terran_Barracks, 2);
  server.record(C::Cancel_Train_Slot, -1, -3);
  server.record(C::Cancel_Train);
  server.project(U::Terran_Barracks, 1);
  CHECK(server.unit().trainingQueueCount == 0 && server.data->players[0].minerals == 500);
}

// A module's command takes effect in its GameData with every event at once, as in BWAPI.dll.
void a_module_command_runs_every_event_at_once() {
  Server server;
  server.project(U::Terran_Barracks, 2, 450, 200, 12);
  auto& barracks = server.data->units[kUnit];
  barracks.trainingQueueCount = 1;
  barracks.trainingQueue[0] = U::Terran_Marine;
  barracks.buildType = U::Terran_Marine;
  barracks.isTraining = true;
  const BWRAPI::Bwapi44Module::ClientGlobals constructing(server.data.get(), nullptr);
  BWRAPI::Bwapi44Module::ModuleGame game(server.data.get());
  const BWRAPI::Bwapi44Module::ClientGlobals globals(server.data.get(), &game);
  BWAPI::bwrapi_issue_latency_compensation(BWAPI::UnitCommand(game.getUnit(kUnit), C::Cancel_Train, nullptr, 0, 0, -2));
  CHECK(server.data->players[0].minerals == 500 && server.data->players[0].supplyUsed[kTerran] == 10);
  CHECK(barracks.trainingQueueCount == 0 && barracks.buildType == U::None && barracks.order == O::Nothing);
}

}  // namespace

int main(int argc, char** argv) {
  if (argc == 2 && std::string_view(argv[1]) == "--vectors") {
    write_latency_vectors(std::cout);
    return 0;
  }
  gather_shows_until_game_acts();
  skipped_frames_count();
  train_shows_until_game_takes_it();
  a_standing_frame_runs_a_step_of_the_buffer();
  cancel_shows_until_game_takes_it();
  morph_steps_follow_the_buffer();
  off_queued_and_reset_do_nothing();
  each_command_sees_those_before_it();
  the_training_queue_keeps_its_five_slots();
  a_module_command_runs_every_event_at_once();
  return BWRAPI::Bwapi44::Test::finish();
}
