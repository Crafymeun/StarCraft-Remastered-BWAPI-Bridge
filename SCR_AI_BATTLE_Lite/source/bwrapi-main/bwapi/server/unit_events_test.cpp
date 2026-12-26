#include "bwapi44_test_support.h"
#include "events.h"

#include <BWAPI/Flag.h>
#include <BWAPI/Order.h>
#include <BWAPI/Position.h>

#include <cstring>
#include <vector>

using namespace BWRAPI::Bwapi44;
using namespace BWRAPI::Bwapi44::Test;
namespace UT = BWAPI::UnitTypes::Enum;
namespace ET = BWAPI::EventType;

namespace {

struct Run {
  Env env;
  EventFrameAdapter events;

  bool step() {
    if (!env.project()) return false;
    env.data->eventCount = 0;
    return events.append(env.sample, env.fx.build(), *env.data, env.error);
  }
  std::vector<std::pair<int, int>> list() const {
    std::vector<std::pair<int, int>> result;
    for (int i = 0; i < env.data->eventCount; ++i)
      result.push_back({static_cast<int>(env.data->events[i].type), env.data->events[i].v1});
    return result;
  }
  bool has(int type, int v1) const {
    for (const auto& event : list())
      if (event.first == type && event.second == v1) return true;
    return false;
  }
  int count(int type) const {
    int found = 0;
    for (const auto& event : list()) found += event.first == type;
    return found;
  }
  int index_of(int type, int v1) const {
    const auto events_list = list();
    for (std::size_t i = 0; i < events_list.size(); ++i)
      if (events_list[i].first == type && events_list[i].second == v1) return static_cast<int>(i);
    return -1;
  }
};

void first_frame_of_a_match() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10),
                           unit_row(2, UT::Terran_Marine, 1, 20, 20)};
  run.env.fx.render.rows.resize(2);
  run.env.fx.render.rows[0] = {unit_id(1), 10, 10, 0b01};
  run.env.fx.render.rows[1] = {unit_id(2), 20, 20, 0b00};
  CHECK(run.step());
  const int a = run.env.sample.units[0].id;
  const auto first = run.list();
  CHECK(!first.empty() && first.front().first == ET::MatchStart && first.back().first == ET::MatchFrame);
  CHECK(run.has(ET::UnitCreate, a) && run.has(ET::UnitDiscover, a));
  CHECK(run.has(ET::UnitComplete, a) && run.has(ET::UnitShow, a));
  CHECK(run.count(ET::UnitCreate) == 1 && run.count(ET::UnitDiscover) == 1);
  CHECK(run.env.data->initialUnitCount == 2);
  CHECK(run.events.match_active());
  CHECK(run.step());
  CHECK(run.count(ET::MatchStart) == 0 && run.list().size() == 1 && run.count(ET::MatchFrame) == 1);
}

void created_and_discovered_units() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10),
                           unit_row(3, UT::Terran_Marine, 1, 30, 30)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(3), 30, 30, 0b00}};
  CHECK(run.step());
  CHECK(run.count(ET::UnitDiscover) == 1 && run.count(ET::UnitCreate) == 1);
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10),
                           unit_row(2, UT::Terran_Marine, 0, 20, 20),
                           unit_row(3, UT::Terran_Marine, 1, 30, 30)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 20, 20, 0b01},
                            {unit_id(3), 30, 30, 0b00}};
  CHECK(run.step());
  const int own = run.env.sample.units[1].id;
  CHECK(run.has(ET::UnitCreate, own) && run.has(ET::UnitDiscover, own));
  CHECK(run.index_of(ET::UnitCreate, own) < run.index_of(ET::UnitDiscover, own));
  CHECK(run.list().back().first == ET::MatchFrame);
  run.env.fx.render.rows[2] = {unit_id(3), 30, 30, 0b01};
  CHECK(run.step());
  const int other = run.env.sample.units[2].id;
  CHECK(!run.has(ET::UnitCreate, other) && run.has(ET::UnitDiscover, other));
  CHECK(run.has(ET::UnitShow, other) && run.count(ET::UnitDiscover) == 1);
}

void show_and_hide() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(run.step());
  const int id = run.env.sample.units[0].id;
  CHECK(run.count(ET::UnitDiscover) == 0 && run.count(ET::UnitShow) == 0);
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  CHECK(run.has(ET::UnitDiscover, id) && run.has(ET::UnitShow, id));
  CHECK(run.count(ET::UnitHide) == 0);
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  CHECK(run.count(ET::UnitShow) == 0 && run.count(ET::UnitHide) == 0);
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(run.step());
  CHECK(run.has(ET::UnitHide, id) && run.has(ET::UnitEvade, id));
}

void show_and_hide_without_a_local_player() {
  Run run;
  run.env.fx.players.rows = {player_row(0, 1), player_row(1, 1)};
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(run.step());
  const int id = run.env.sample.units[0].id;
  CHECK(run.count(ET::UnitShow) == 0);
  run.env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(run.step());
  CHECK(run.has(ET::UnitShow, id));
  run.env.data->flags[BWAPI::Flag::CompleteMapInformation] = false;
  CHECK(run.step());
  CHECK(run.has(ET::UnitHide, id) && !run.has(ET::UnitEvade, id));
}

// A frame that cannot read the local player is not a game without one: the match's own player still decides what shows.
void a_frame_without_a_readable_local_player_changes_no_visibility() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.players.rows = {player_row(0, 1), player_row(1, 1)};
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  const int id = run.env.sample.units[0].id;
  CHECK(run.has(ET::UnitShow, id) && run.env.data->self == 0);
  run.env.fx.local_player = 255;
  CHECK(run.step());
  CHECK(run.env.data->self == 0);
  CHECK(run.count(ET::UnitShow) + run.count(ET::UnitHide) + run.count(ET::UnitEvade) + run.count(ET::UnitDiscover) == 0);

  Run observer;
  observer.env.fx.flags = BWR_FRAME_FLAG_OBSERVER;
  observer.env.fx.players.rows = {player_row(0, 1), player_row(1, 1)};
  observer.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10)};
  observer.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(observer.step());
  observer.env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(observer.step());
  CHECK(observer.env.data->self == -1 && observer.has(ET::UnitShow, observer.env.sample.units[0].id));
}

void evade_and_rediscover() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  const int id = run.env.sample.units[0].id;
  CHECK(run.env.unit(id).exists);
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(run.step());
  CHECK(run.has(ET::UnitHide, id) && run.has(ET::UnitEvade, id));
  CHECK(!run.has(ET::UnitDestroy, id) && !run.env.unit(id).exists);
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  CHECK(run.has(ET::UnitDiscover, id) && run.has(ET::UnitShow, id));
  CHECK(!run.has(ET::UnitCreate, id) && !run.has(ET::UnitEvade, id));
  CHECK(run.env.unit(id).exists);
}

void complete_map_information_publishes_hidden_units() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(run.step());
  const int id = run.env.sample.units[0].id;
  CHECK(!run.env.unit(id).exists);
  run.env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(run.step());
  CHECK(run.env.sample.units.size() == 1 && run.env.unit(id).exists);
  CHECK(run.has(ET::UnitDiscover, id) && !run.has(ET::UnitCreate, id));
}

void destroyed_units() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10),
                           unit_row(2, UT::Zerg_Zergling, 0, 20, 20)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 20, 20, 0b01}};
  CHECK(run.step());
  const int enemy = run.env.sample.units[0].id;
  const int own = run.env.sample.units[1].id;
  run.env.fx.units.rows = {unit_row(2, UT::Zerg_Zergling, 0, 20, 20)};
  run.env.fx.render.rows = {{unit_id(2), 20, 20, 0b01}};
  CHECK(run.step());
  CHECK(run.has(ET::UnitHide, enemy) && run.has(ET::UnitEvade, enemy) && run.has(ET::UnitDestroy, enemy));
  CHECK(run.index_of(ET::UnitHide, enemy) < run.index_of(ET::UnitEvade, enemy));
  CHECK(run.index_of(ET::UnitEvade, enemy) < run.index_of(ET::UnitDestroy, enemy));
  CHECK(!run.env.unit(enemy).exists && run.env.unit(own).exists);
  CHECK(run.step());
  CHECK(run.count(ET::UnitDestroy) == 0);
}

void a_frame_without_units_changes_nothing() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 0, 10, 10)};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  const int own = run.env.sample.units[0].id;
  run.env.fx.units.rows.clear();
  CHECK(run.step());
  CHECK(run.env.sample.units_unread && run.env.sample.units.empty());
  CHECK(run.count(ET::UnitHide) + run.count(ET::UnitEvade) + run.count(ET::UnitDestroy) == 0);
  CHECK(run.env.unit(own).exists);
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 0, 10, 10)};
  CHECK(run.step());
  CHECK(run.count(ET::UnitCreate) == 0 && run.count(ET::UnitShow) == 0);
}

void morph_complete_and_renegade() {
  Run run;
  run.env.fx.local_player = 0;
  auto egg = unit_row(1, UT::Zerg_Egg, 0, 10, 10);
  egg.completed = 1;
  egg.raw_completed = 1;
  egg.requires_detection = 0;
  auto building = unit_row(2, UT::Protoss_Pylon, 1, 30, 30);
  building.completed = 0;
  building.raw_completed = 0;
  building.requires_detection = 0;
  run.env.fx.units.rows = {egg, building};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 30, 30, 0b01}};
  CHECK(run.step());
  const int egg_id = run.env.sample.units[0].id;
  const int pylon = run.env.sample.units[1].id;
  auto hatched = unit_row(1, UT::Zerg_Zergling, 0, 10, 10);
  hatched.completed = 0;
  hatched.raw_completed = 0;
  hatched.requires_detection = 0;
  building.completed = 1;
  building.raw_completed = 1;
  building.requires_detection = 0;
  building.owner = 0;
  run.env.fx.units.rows = {hatched, building};
  CHECK(run.step());
  CHECK(run.has(ET::UnitMorph, egg_id) && run.has(ET::UnitRenegade, pylon));
  CHECK(run.has(ET::UnitComplete, pylon) && !run.has(ET::UnitComplete, egg_id));
  CHECK(run.index_of(ET::UnitMorph, egg_id) > run.index_of(ET::UnitComplete, pylon));
  hatched.completed = 1;
  hatched.raw_completed = 1;
  hatched.requires_detection = 0;
  run.env.fx.units.rows = {hatched, building};
  CHECK(run.step());
  CHECK(run.has(ET::UnitComplete, egg_id));
}

void morphing_building_completes_the_frame_after_its_morph_starts() {
  Run run;
  run.env.fx.local_player = 0;
  auto hatchery = unit_row(1, UT::Zerg_Hatchery, 0, 10, 10);
  hatchery.raw_completed = 1;
  hatchery.requires_detection = 0;
  run.env.fx.units.rows = {hatchery};
  run.env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(run.step());
  const int id = run.env.sample.units[0].id;
  CHECK(run.has(ET::UnitComplete, id));
  hatchery.order = BWAPI::Orders::Enum::ZergBuildingMorph;
  hatchery.train_queue_0 = UT::Zerg_Lair;
  hatchery.completed = 0;
  run.env.fx.units.rows = {hatchery};
  CHECK(run.step());
  CHECK(run.has(ET::UnitMorph, id) && !run.has(ET::UnitComplete, id));
  CHECK(run.step());
  CHECK(run.has(ET::UnitComplete, id));
}

void player_left() {
  Run run;
  run.env.fx.local_player = 0;
  auto a = player_row(0, 0);
  auto b = player_row(3, 1);
  auto empty = player_row(1, 0);
  empty.player_type = BWAPI::PlayerTypes::Enum::None;
  auto closed = player_row(2, 0);
  closed.player_type = BWAPI::PlayerTypes::Enum::Closed;
  a.left_game = 0;
  b.left_game = 0;
  run.env.fx.players.rows = {a, empty, closed, b};
  CHECK(run.step());
  CHECK(run.count(ET::PlayerLeft) == 0);
  run.env.fx.players.rows[3].left_game = 1;
  CHECK(run.step());
  CHECK(run.has(ET::PlayerLeft, 1) && run.count(ET::PlayerLeft) == 1);
  CHECK(run.step());
  CHECK(run.count(ET::PlayerLeft) == 0);
  run.env.fx.players.rows[3].left_game = 0;
  CHECK(run.step());
  run.env.fx.players.rows[3].left_game = 1;
  CHECK(run.step());
  CHECK(run.count(ET::PlayerLeft) == 0);
}

void player_left_at_match_start() {
  const auto start = [](Run& run, std::uint32_t game_frame) {
    run.env.fx.local_player = 0;
    run.env.fx.game_frame = game_frame;
    auto gone = player_row(1, 1);
    gone.player_type = BWAPI::PlayerTypes::Enum::Neutral;
    gone.left_game = 1;
    run.env.fx.players.rows = {player_row(0, 0), gone};
    return run.step();
  };
  Run fresh;
  CHECK(start(fresh, 0));
  CHECK(fresh.has(ET::PlayerLeft, 1));
  CHECK(fresh.index_of(ET::MatchStart, 0) < fresh.index_of(ET::PlayerLeft, 1));
  CHECK(fresh.step() && fresh.count(ET::PlayerLeft) == 0);

  Run joined;
  CHECK(start(joined, 5000));
  CHECK(joined.count(ET::PlayerLeft) == 0);
}

void match_end() {
  Run run;
  run.env.fx.local_player = 0;
  auto me = player_row(0, 0);
  me.victory = 3;
  run.env.fx.players.rows = {me};
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Drone, 0, 10, 10)};
  CHECK(run.step());
  run.events.stage_match_end(*run.env.data, true);
  CHECK(run.env.data->isInGame && run.env.data->eventCount == 2);
  CHECK(run.env.data->events[0].type == ET::MatchFrame);
  CHECK(run.env.data->events[1].type == ET::MatchEnd && run.env.data->events[1].v1 == 1);
  run.env.projection.leave_match(*run.env.data);
  CHECK(run.events.stage_pending_menu_frame(*run.env.data));
  CHECK(!run.env.data->isInGame && run.env.data->eventCount == 1 &&
        run.env.data->events[0].type == ET::MenuFrame);
  CHECK(!run.events.match_active());
  run.env.fx.match_id = 2;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Drone, 0, 10, 10, 2)};
  CHECK(run.step());
  CHECK(run.count(ET::MatchStart) == 1 && run.count(ET::UnitCreate) == 1);
  CHECK(run.env.data->initialUnitCount == 1 && run.env.sample.units[0].id == 0);
}

void match_end_without_a_win() {
  Run run;
  run.env.fx.local_player = 0;
  run.env.fx.players.rows = {player_row(0, 0)};
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Drone, 0, 10, 10)};
  CHECK(run.step());
  run.events.stage_match_end(*run.env.data, false);
  CHECK(run.env.data->events[1].v1 == 0);
}

void a_new_match_needs_the_boundary_first() {
  Run run;
  run.env.fx.units.rows = {unit_row(1, UT::Zerg_Drone, 0, 10, 10)};
  CHECK(run.step());
  run.env.fx.match_id = 2;
  CHECK(!run.step());
}

void menu_frame() {
  Run run;
  run.events.stage_menu_frame(*run.env.data);
  CHECK(run.env.data->eventCount == 1 && run.env.data->events[0].type == ET::MenuFrame);
}

void nuke_detect() {
  Run run;
  run.env.fx.local_player = 0;
  auto ghost = unit_row(1, UT::Terran_Ghost, 0, 10, 10);
  ghost.order = BWAPI::Orders::Enum::CastNuclearStrike;
  ghost.order_target_x = 640;
  ghost.order_target_y = 960;
  run.env.fx.units.rows = {ghost};
  CHECK(run.step());
  CHECK(run.count(ET::NukeDetect) == 0 && run.env.data->nukeDotCount == 0);
  run.env.fx.units.rows[0].order = BWAPI::Orders::Enum::NukeTrack;
  run.env.fx.units.rows[0].order_target_x = 0;
  CHECK(run.step());
  CHECK(run.has(ET::NukeDetect, BWAPI::Positions::Unknown.x) && run.env.data->nukeDotCount == 0);
  run.env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(run.step());
  CHECK(run.count(ET::NukeDetect) == 0);
  CHECK(run.env.data->nukeDotCount == 1 && run.env.data->nukeDots[0].x == 640 &&
        run.env.data->nukeDots[0].y == 960);
  run.env.fx.units.rows[0].order = BWAPI::Orders::Enum::Stop;
  CHECK(run.step());
  CHECK(run.env.data->nukeDotCount == 0);
  run.env.fx.units.rows[0].order = BWAPI::Orders::Enum::NukeTrack;
  CHECK(run.step());
  const int index = run.index_of(ET::NukeDetect, 640);
  CHECK(index >= 0 && run.env.data->events[index].v2 == 960);
}

// UnitImpl::updateInternalData keeps the NukePaint target; the dot of the tracking frames is the last painted point, not the order target of the frame.
void a_painted_nuke_target_outlives_the_paint_order() {
  Run run;
  run.env.fx.local_player = 0;
  auto ghost = unit_row(1, UT::Terran_Ghost, 0, 10, 10);
  ghost.order = BWAPI::Orders::Enum::NukePaint;
  ghost.order_target_x = 640;
  ghost.order_target_y = 960;
  run.env.fx.units.rows = {ghost};
  CHECK(run.step());
  CHECK(run.env.data->nukeDotCount == 0 && run.count(ET::NukeDetect) == 0);
  run.env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  run.env.fx.units.rows[0].order_target_x = 320;
  run.env.fx.units.rows[0].order_target_y = 480;
  CHECK(run.step());
  run.env.fx.units.rows[0].order = BWAPI::Orders::Enum::NukeTrack;
  run.env.fx.units.rows[0].order_target_x = static_cast<std::int16_t>(BWAPI::Positions::Unknown.x);
  run.env.fx.units.rows[0].order_target_y = static_cast<std::int16_t>(BWAPI::Positions::Unknown.y);
  CHECK(run.step());
  CHECK(run.env.data->nukeDotCount == 1 && run.env.data->nukeDots[0].x == 320 && run.env.data->nukeDots[0].y == 480);
  const int index = run.index_of(ET::NukeDetect, 320);
  CHECK(index >= 0 && run.env.data->events[index].v2 == 480);
}

void chat_lines() {
  Run run;
  run.env.fx.local_player = 0;
  for (int slot : {0, 1}) run.env.fx.players.rows.push_back(player_row(slot, 1));
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10)};
  run.env.fx.render.rows.resize(1);
  run.env.fx.render.rows[0] = {unit_id(1), 10, 10, 0b01};
  CHECK(run.step());
  const auto chat_step = [&run] {
    if (!run.env.project()) return false;
    run.env.data->eventCount = 0;
    run.env.data->eventStringCount = 0;
    run.env.data->self = 0;
    return run.events.append(run.env.sample, run.env.fx.build(), *run.env.data, run.env.error);
  };
  run.events.queue_chat(false, 1, "hello");
  CHECK(chat_step());
  CHECK(run.count(ET::ReceiveText) == 0);

  run.env.data->flags[BWAPI::Flag::UserInput] = true;
  run.env.fx.units.rows.push_back(unit_row(2, UT::Terran_Marine, 0, 30, 30));
  run.env.fx.render.rows.push_back({unit_id(2), 30, 30, 0b01});
  run.events.queue_chat(true, 0xffffffffu, "gg");
  run.events.queue_chat(false, 1, "hello");
  run.events.queue_chat(false, 0, "own line");
  run.events.queue_chat(false, 7, "outside the match");
  CHECK(chat_step());
  const auto events = run.list();
  int received = -1, sent = -1;
  for (int i = 0; i < static_cast<int>(events.size()); ++i) {
    if (events[i].first == ET::ReceiveText) received = i;
    if (events[i].first == ET::SendText) sent = i;
  }
  const int created = run.index_of(ET::UnitCreate, run.env.sample.units[1].id);
  CHECK(run.count(ET::ReceiveText) == 1 && run.count(ET::SendText) == 1);
  CHECK(received >= 0 && created > received && sent > created);
  CHECK(run.env.data->events[received].v1 == 1);
  CHECK(std::strcmp(run.env.data->eventStrings[run.env.data->events[received].v2], "hello") == 0);
  CHECK(std::strcmp(run.env.data->eventStrings[run.env.data->events[sent].v1], "gg") == 0);

  run.events.queue_chat(true, 0xffffffffu, "again");
  CHECK(chat_step());
  CHECK(run.count(ET::SendText) == 1 && run.list().back().first == ET::MatchFrame);
  CHECK(chat_step());
  CHECK(run.count(ET::SendText) == 0 && run.count(ET::ReceiveText) == 0);
}

// The official ReceiveText comes from the network's receive, which a replay does not run.
void a_replay_receives_no_chat() {
  Run run;
  run.env.fx.flags = BWR_FRAME_FLAG_REPLAY;
  for (int slot : {0, 1}) run.env.fx.players.rows.push_back(player_row(slot, 1));
  CHECK(run.step());
  CHECK(run.env.data->flags[BWAPI::Flag::UserInput]);
  run.events.queue_chat(false, 1, "hello");
  CHECK(run.step());
  CHECK(run.count(ET::ReceiveText) == 0);
}

void held_chat() {
  Run run;
  run.env.fx.local_player = 0;
  for (int slot : {0, 1}) run.env.fx.players.rows.push_back(player_row(slot, 1));
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10)};
  run.env.fx.render.rows.resize(1);
  run.env.fx.render.rows[0] = {unit_id(1), 10, 10, 0b01};
  CHECK(run.step());
  const std::uint32_t match = run.env.fx.build().match_id;
  const auto step = [&run] {
    if (!run.env.project()) return false;
    run.env.data->eventCount = 0;
    run.env.data->eventStringCount = 0;
    run.env.data->self = 0;
    run.env.data->flags[BWAPI::Flag::UserInput] = true;
    return run.events.append(run.env.sample, run.env.fx.build(), *run.env.data, run.env.error);
  };
  const auto text_of = [&run](int ordinal) {
    int seen = 0;
    for (int i = 0; i < run.env.data->eventCount; ++i)
      if (run.env.data->events[i].type == ET::ReceiveText && seen++ == ordinal)
        return std::string(run.env.data->eventStrings[run.env.data->events[i].v2]);
    return std::string();
  };
  for (int i = 0; i < 700; ++i) run.events.hold_chat(1, "early " + std::to_string(i));
  run.events.bind_held_chat(match);
  run.events.release_held_chat(match, 500);
  CHECK(step() && run.count(ET::ReceiveText) == 500);
  CHECK(text_of(0) == "early 0" && text_of(499) == "early 499");
  run.events.release_held_chat(match, 500);
  CHECK(step() && run.count(ET::ReceiveText) == 200);
  CHECK(text_of(0) == "early 500" && text_of(199) == "early 699");
  CHECK(!run.events.holds_chat());
  CHECK(step() && run.count(ET::ReceiveText) == 0);

  run.events.hold_chat(1, "old match");
  run.events.bind_held_chat(match);
  run.events.release_held_chat(match + 1, 500);
  CHECK(step() && run.count(ET::ReceiveText) == 0 && !run.events.holds_chat());
}

// A line takes an event string; what GameData cannot take this frame comes first in the next.
void chat_beyond_the_event_strings() {
  Run run;
  run.env.fx.local_player = 0;
  for (int slot : {0, 1}) run.env.fx.players.rows.push_back(player_row(slot, 1));
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10)};
  CHECK(run.step());
  const auto step = [&run] {
    if (!run.env.project()) return false;
    run.env.data->eventCount = 0;
    run.env.data->eventStringCount = 0;
    run.env.data->self = 0;
    run.env.data->flags[BWAPI::Flag::UserInput] = true;
    return run.events.append(run.env.sample, run.env.fx.build(), *run.env.data, run.env.error);
  };
  constexpr int kLines = BWAPI::GameData::MAX_EVENT_STRINGS + 300;
  for (int i = 0; i < kLines; ++i) run.events.queue_chat(i % 2 == 0, 1, "line " + std::to_string(i));
  const auto text_at = [&run](int index) {
    const BWAPIC::Event& event = run.env.data->events[index];
    return std::string(run.env.data->eventStrings[event.type == ET::ReceiveText ? event.v2 : event.v1]);
  };
  CHECK(step());
  CHECK(run.env.data->eventStringCount == BWAPI::GameData::MAX_EVENT_STRINGS);
  CHECK(run.count(ET::ReceiveText) + run.count(ET::SendText) == BWAPI::GameData::MAX_EVENT_STRINGS);
  CHECK(run.list().back().first == ET::MatchFrame);
  const int last = run.env.data->eventCount - 2;
  CHECK(text_at(0) == "line 1" && text_at(last) == "line 698");
  CHECK(text_at(last - 350) == "line " + std::to_string(kLines - 1));
  CHECK(step());
  CHECK(run.count(ET::ReceiveText) + run.count(ET::SendText) == 300);
  CHECK(run.list().back().first == ET::MatchFrame);
  CHECK(step() && run.count(ET::ReceiveText) + run.count(ET::SendText) == 0);
}

// Units that need more than MAX_EVENTS: the frame is full with MatchFrame last, and the rest lead the next frame in order.
void unit_events_beyond_the_event_buffer() {
  Run run;
  run.env.fx.local_player = 0;
  constexpr unsigned kUnits = 2600;
  for (unsigned slot = 0; slot < kUnits; ++slot) {
    auto row = unit_row(slot, UT::Terran_Marine, 1, 10 + static_cast<int>(slot % 64) * 16, 10 + static_cast<int>(slot / 64) * 16);
    row.raw_completed = 1;
    run.env.fx.units.rows.push_back(row);
    run.env.fx.render.rows.push_back({unit_id(slot), row.x, row.y, 0b01});
  }
  CHECK(run.step());
  CHECK(run.env.data->eventCount == BWAPI::GameData::MAX_EVENTS);
  CHECK(run.list().front().first == ET::MatchStart && run.list().back().first == ET::MatchFrame);
  const int first = run.count(ET::UnitCreate);
  const auto events = run.list();
  CHECK(run.step());
  CHECK(run.count(ET::MatchStart) == 0 && run.list().back().first == ET::MatchFrame);
  CHECK(first + run.count(ET::UnitCreate) == static_cast<int>(kUnits));
  CHECK(run.count(ET::UnitCreate) + run.count(ET::UnitComplete) + run.count(ET::UnitDiscover) +
            run.count(ET::UnitShow) + BWAPI::GameData::MAX_EVENTS - 2 ==
        static_cast<int>(4 * kUnits));
  CHECK(run.list().front().second == events[events.size() - 2].second);
  CHECK(run.step() && run.env.data->eventCount == 1);
}

void saves() {
  Run run;
  run.env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10)};
  run.env.fx.render.rows.resize(1);
  run.env.fx.render.rows[0] = {unit_id(1), 10, 10, 0b01};
  CHECK(run.step());
  run.env.fx.units.rows.push_back(unit_row(2, UT::Terran_Marine, 0, 30, 30));
  run.env.fx.render.rows.push_back({unit_id(2), 30, 30, 0b01});
  run.events.queue_save("first save");
  CHECK(run.env.project());
  run.env.data->eventCount = 0;
  run.env.data->eventStringCount = 0;
  CHECK(run.events.append(run.env.sample, run.env.fx.build(), *run.env.data, run.env.error));
  const int saved = run.index_of(ET::SaveGame, 0);
  const int created = run.index_of(ET::UnitCreate, run.env.sample.units[1].id);
  CHECK(run.count(ET::SaveGame) == 1 && saved >= 0 && created > saved);
  CHECK(std::strcmp(run.env.data->eventStrings[run.env.data->events[saved].v1], "first save") == 0);
  run.events.queue_save("second save");
  CHECK(run.step());
  CHECK(run.count(ET::SaveGame) == 1 && run.list().back().first == ET::MatchFrame);
  CHECK(std::strcmp(run.env.data->eventStrings[run.env.data->events[0].v1], "second save") == 0);
  CHECK(run.step());
  CHECK(run.count(ET::SaveGame) == 0);
}

}

int main() {
  chat_lines();
  a_replay_receives_no_chat();
  held_chat();
  chat_beyond_the_event_strings();
  saves();
  unit_events_beyond_the_event_buffer();
  first_frame_of_a_match();
  created_and_discovered_units();
  show_and_hide();
  show_and_hide_without_a_local_player();
  a_frame_without_a_readable_local_player_changes_no_visibility();
  evade_and_rediscover();
  complete_map_information_publishes_hidden_units();
  destroyed_units();
  a_frame_without_units_changes_nothing();
  morph_complete_and_renegade();
  morphing_building_completes_the_frame_after_its_morph_starts();
  player_left();
  player_left_at_match_start();
  match_end();
  match_end_without_a_win();
  a_new_match_needs_the_boundary_first();
  menu_frame();
  nuke_detect();
  a_painted_nuke_target_outlives_the_paint_order();
  return finish();
}
