#include "command_check.h"
#include "bwapi44_check.h"
#include "bwapi44_test_support.h"
#include "../loader/common/module_host.h"

#include <BWAPI/Client/GameData.h>
#include <BWAPI/Client/UnitCommand.h>
#include <BWAPI/EventType.h>
#include <BWAPI/UnitCommandType.h>
#include <BWAPI/UnitType.h>

#include <iostream>
#include <set>
#include <string>
#include <memory>
#include <vector>

using namespace BWRAPI::Bwapi44;

namespace {

constexpr int kHighId = 2500;

BWRAPI::Bwapi44Module::GameDataBlock new_match() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->isInGame = true;
  data->playerCount = 1;
  data->self = 0;
  data->enemy = 1;
  data->neutral = 2;
  for (auto& unit : data->units) unit.transport = -1;
  return data;
}

void put_event(BWAPI::GameData& data, BWAPI::EventType::Enum type) {
  data.eventCount = 1;
  data.events[0].type = type;
}

void put_marine(BWAPI::GameData& data, int id) {
  BWAPI::UnitData& unit = data.units[id];
  unit.id = id;
  unit.exists = true;
  unit.player = 0;
  unit.type = BWAPI::UnitTypes::Terran_Marine;
  unit.isCompleted = true;
  unit.isPowered = true;
  unit.isInterruptible = true;
}

bool stop_is_accepted(const CommandCheck& check, int id) {
  return check.can_issue(check.command_of(BWAPIC::UnitCommand{BWAPI::UnitCommandTypes::Stop, id, -1, 0, 0, 0}));
}

bool move_is_accepted(const CommandCheck& check, int id) {
  return check.can_issue(check.command_of(BWAPIC::UnitCommand{BWAPI::UnitCommandTypes::Move, id, -1, 64, 64, 0}));
}

void unit_with_a_high_id_is_accepted() {
  auto data = new_match();
  put_marine(*data, kHighId);
  CommandCheck check;
  put_event(*data, BWAPI::EventType::MatchStart);
  check.capture(*data, {});
  CHECK(stop_is_accepted(check, kHighId));
  put_event(*data, BWAPI::EventType::MatchFrame);
  check.capture(*data, {kHighId});
  CHECK(stop_is_accepted(check, kHighId));
  CHECK(move_is_accepted(check, kHighId));
}

void unit_that_appears_after_match_start_is_accepted() {
  auto data = new_match();
  CommandCheck check;
  put_event(*data, BWAPI::EventType::MatchStart);
  check.capture(*data, {});
  CHECK(!stop_is_accepted(check, kHighId));
  put_marine(*data, kHighId);
  put_event(*data, BWAPI::EventType::MatchFrame);
  check.capture(*data, {kHighId});
  CHECK(stop_is_accepted(check, kHighId));
}

void source_writes_after_capture_do_not_change_the_result() {
  auto data = new_match();
  put_marine(*data, kHighId);
  CommandCheck check;
  put_event(*data, BWAPI::EventType::MatchStart);
  check.capture(*data, {});
  put_event(*data, BWAPI::EventType::MatchFrame);
  check.capture(*data, {kHighId});
  data->units[kHighId].exists = false;
  CHECK(stop_is_accepted(check, kHighId));
  check.capture(*data, {kHighId});
  CHECK(!stop_is_accepted(check, kHighId));
}

void unit_dropped_from_the_list_is_copied_once_more() {
  auto data = new_match();
  put_marine(*data, kHighId);
  CommandCheck check;
  put_event(*data, BWAPI::EventType::MatchStart);
  check.capture(*data, {});
  put_event(*data, BWAPI::EventType::MatchFrame);
  check.capture(*data, {kHighId});
  CHECK(stop_is_accepted(check, kHighId));
  data->units[kHighId].exists = false;
  check.capture(*data, {});
  CHECK(!stop_is_accepted(check, kHighId));
  data->units[kHighId].exists = true;
  check.capture(*data, {});
  CHECK(!stop_is_accepted(check, kHighId));
}

// The official client lists forces 1 to 4 of the server's table: team 1, the melee players' team, is listed and only team 4 is left out.
void the_client_leaves_out_only_team_four() {
  using namespace BWRAPI::Bwapi44::Test;
  Env env;
  env.fx.local_player = 0;
  auto me = player_row(0, 1);
  me.force = 1;
  auto foe = player_row(1, 1);
  foe.force = 1;
  env.fx.players.rows = {me, foe};
  for (int team = 1; team <= 4; ++team) {
    Fixture::ForcesRows::Row force;
    force.id = static_cast<std::uint8_t>(team);
    set_text(force.name, ("Force " + std::to_string(team)).c_str());
    env.fx.forces.rows.push_back(force);
  }
  CHECK(env.project());
  BWAPI::GameData& data = *env.data;
  std::unique_ptr<BWAPI::GameImpl> game;
  {
    const BWRAPI::Bwapi44Module::ClientGlobals constructing(&data, nullptr);
    game = std::make_unique<BWAPI::GameImpl>(&data);
  }
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&data, game.get());
  game->onMatchStart();
  std::set<std::string> listed;
  for (const BWAPI::Force force : game->getForces()) listed.insert(force->getName());
  CHECK((listed == std::set<std::string>{"Force 1", "Force 2", "Force 3", ""}));
  const BWAPI::Force team = game->getForce(data.players[data.self].force);
  CHECK(team != nullptr && team->getName() == "Force 1" && game->getForces().count(team) == 1);
  CHECK(team->getPlayers().size() == 2);
}

}  // namespace

int main() {
  unit_with_a_high_id_is_accepted();
  unit_that_appears_after_match_start_is_accepted();
  source_writes_after_capture_do_not_change_the_result();
  unit_dropped_from_the_list_is_copied_once_more();
  the_client_leaves_out_only_team_four();
  return Test::finish();
}
