#include "bwapi44_test_support.h"

#include <BWAPI/Order.h>
#include <BWAPI/Position.h>
#include <BWAPI/TechType.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/UpgradeType.h>

using namespace BWRAPI::Bwapi44;
using namespace BWRAPI::Bwapi44::Test;
namespace UT = BWAPI::UnitTypes::Enum;
namespace OR = BWAPI::Orders::Enum;

namespace {

void values_and_unknown_cells() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows.push_back(player_row(0, 1));
  auto marine = unit_row(5, UT::Terran_Marine, 0, 100, 200, 3);
  marine.hit_points = 40 * 256 + 1;
  marine.shields = 1;
  marine.kill_count = 7;
  marine.velocity_x = 512;
  marine.facing = 64;
  marine.ground_cooldown = 9;
  marine.sub_unit = 0;
  env.fx.units.rows.push_back(marine);
  CHECK(env.project());
  CHECK(env.sample.units.size() == 1);
  const int id = env.sample.units[0].id;
  const auto& unit = env.unit(id);
  CHECK(unit.id == id && unit.player == 0 && unit.type == UT::Terran_Marine);
  CHECK(unit.positionX == 100 && unit.positionY == 200 && unit.exists);
  CHECK(unit.hitPoints == 41);
  CHECK(unit.orderTargetPositionX == BWAPI::Positions::Unknown.x &&
        unit.orderTargetPositionY == BWAPI::Positions::Unknown.y);
  CHECK(unit.shields == 1);
  CHECK(unit.killCount == 7);
  CHECK(unit.velocityX == 2.0);
  CHECK(unit.angle == 0.0);
  CHECK(unit.groundWeaponCooldown == 9);
  CHECK(unit.acidSporeCount == 0);
  CHECK(unit.airWeaponCooldown == 0);
  CHECK(unit.isAttacking == false);
  CHECK(unit.energy == 0);
  CHECK(env.data->unitArray[5] == -1);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.data->unitArray[5] == id);
  CHECK(env.data->unitSearchSize == 2 && env.data->xUnitSearch[0].unitIndex == id &&
        env.data->xUnitSearch[0].searchValue == 92 && env.data->xUnitSearch[1].searchValue == 108 &&
        env.data->yUnitSearch[0].searchValue == 191 && env.data->yUnitSearch[1].searchValue == 210);
}

void attack_state() {
  Env env;
  env.fx.local_player = 0;
  auto marine = unit_row(1, UT::Terran_Marine, 0, 100, 100);
  marine.sub_unit = 0;
  marine.ground_cooldown = 0;
  marine.air_cooldown = 0;
  marine.order_target = unit_id(3);
  auto tank = unit_row(2, UT::Terran_Siege_Tank_Tank_Mode, 0, 200, 100);
  tank.sub_unit = unit_id(4);
  tank.order_target = unit_id(3);
  auto target = unit_row(3, UT::Zerg_Zergling, 0, 150, 100);
  target.sub_unit = 0;
  auto turret = unit_row(4, UT::Terran_Siege_Tank_Tank_Mode_Turret, 0, 200, 100);
  turret.ground_cooldown = 0;
  turret.air_cooldown = 0;
  env.fx.units.rows = {marine, tank, target, turret};
  env.fx.render.rows.resize(4);
  env.fx.render.rows[0] = {unit_id(1), 100, 100, 0b01, 5, 34};
  env.fx.render.rows[1] = {unit_id(2), 200, 100, 0b01, 0, 0};
  env.fx.render.rows[2] = {unit_id(3), 150, 100, 0b01, 0, 0};
  env.fx.render.rows[3] = {unit_id(4), 200, 100, 0b01, 2, 0};
  CHECK(env.project());
  const int marine_id = env.sample.units[0].id;
  const int tank_id = env.sample.units[1].id;
  const int target_id = env.sample.units[2].id;
  CHECK(env.unit(marine_id).isAttacking && !env.unit(marine_id).isStartingAttack &&
        env.unit(marine_id).isAttackFrame);
  CHECK(env.unit(tank_id).isAttacking && env.unit(tank_id).isAttackFrame);
  CHECK(!env.unit(target_id).isAttacking && !env.unit(target_id).isAttackFrame);
  CHECK(env.project());
  CHECK(env.unit(marine_id).isAttacking && !env.unit(marine_id).isAttackFrame);
  env.fx.units.rows[0].ground_cooldown = 15;
  env.fx.units.rows[3].ground_cooldown = 37;
  CHECK(env.project());
  CHECK(env.unit(marine_id).isStartingAttack && env.unit(marine_id).isAttackFrame);
  CHECK(env.unit(tank_id).isStartingAttack);
  env.fx.units.rows[0].ground_cooldown = 14;
  env.fx.render.rows[0].frame_set = 17;
  CHECK(env.project());
  CHECK(!env.unit(marine_id).isStartingAttack && env.unit(marine_id).isAttackFrame);
  env.fx.units.rows[0].order_target = 0;
  CHECK(env.project());
  CHECK(!env.unit(marine_id).isAttacking && !env.unit(marine_id).isAttackFrame);
  env.fx.units.rows[0].order_target = unit_id(3);
  env.fx.render.rows[0].animation = UINT8_MAX;
  CHECK(env.project());
  CHECK(!env.unit(marine_id).isAttacking);
}

void resource_being_gathered() {
  Env env;
  auto mineral = unit_row(1, UT::Resource_Mineral_Field, 11, 100, 100);
  mineral.being_gathered = 1;
  auto geyser = unit_row(2, UT::Resource_Vespene_Geyser, 11, 200, 100);
  geyser.being_gathered = 0;
  env.fx.units.rows = {mineral, geyser};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).isBeingGathered);
  CHECK(!env.unit(env.sample.units[1].id).isBeingGathered);
}

void last_hit_points() {
  Env env;
  env.fx.local_player = 0;
  auto marine = unit_row(1, UT::Terran_Marine, 0, 100, 100);
  marine.hit_points = 40 * 256;
  env.fx.units.rows = {marine};
  CHECK(env.project());
  const int id = env.sample.units[0].id;
  CHECK(env.unit(id).hitPoints == 40 && env.unit(id).lastHitPoints == 40);
  CHECK(env.project());
  CHECK(env.unit(id).hitPoints == 40 && env.unit(id).lastHitPoints == 40);
  env.fx.units.rows[0].hit_points = 41 * 256;
  CHECK(env.project());
  CHECK(env.unit(id).hitPoints == 41 && env.unit(id).lastHitPoints == 40);
  CHECK(env.project());
  CHECK(env.unit(id).hitPoints == 41 && env.unit(id).lastHitPoints == 41);
}

void last_hit_points_after_a_gap_in_access() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 1)};
  auto enemy = unit_row(1, UT::Terran_Marine, 1, 100, 100);
  enemy.hit_points = 30 * 256;
  auto ghost = unit_row(2, UT::Terran_Ghost, 1, 200, 200);
  ghost.hit_points = 25 * 256;
  ghost.requires_detection = 1;
  ghost.raw_completed = 0;
  ghost.detected_by = 0;
  env.fx.units.rows = {enemy, ghost};
  env.fx.render.rows = {{unit_id(1), 100, 100, 0b1}, {unit_id(2), 200, 200, 0b1}};
  CHECK(env.project());
  const int marine_id = env.sample.units[0].id;
  const int ghost_id = env.sample.units[1].id;
  CHECK(env.unit(marine_id).hitPoints == 30 && env.unit(marine_id).lastHitPoints == 30);
  CHECK(env.unit(ghost_id).hitPoints == 0 && env.unit(ghost_id).lastHitPoints == 0);
  env.fx.render.rows = {{unit_id(2), 200, 200, 0b1}};
  env.fx.units.rows[1].detected_by = 0b01;
  CHECK(env.project());
  CHECK(!env.unit(marine_id).exists);
  CHECK(env.unit(ghost_id).hitPoints == 25 && env.unit(ghost_id).lastHitPoints == 0);
  env.fx.render.rows = {{unit_id(1), 100, 100, 0b1}, {unit_id(2), 200, 200, 0b1}};
  env.fx.units.rows[0].hit_points = 20 * 256;
  CHECK(env.project());
  CHECK(env.unit(marine_id).hitPoints == 20 && env.unit(marine_id).lastHitPoints == 20);
  CHECK(env.unit(ghost_id).hitPoints == 25 && env.unit(ghost_id).lastHitPoints == 25);
}

void spellcaster_energy() {
  Env env;
  env.fx.local_player = 0;
  auto ghost = unit_row(1, UT::Terran_Ghost, 0, 1, 1);
  ghost.energy = 50 * 256 + 255;
  auto other = unit_row(2, UT::Terran_Ghost, 0, 2, 2);
  env.fx.units.rows = {ghost, other};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).energy == 51);
}

void relations() {
  Env env;
  auto scv = unit_row(1, UT::Terran_SCV, 0, 10, 10);
  auto mineral = unit_row(2, UT::Resource_Mineral_Field, 11, 12, 12);
  scv.order_target = unit_id(2);
  scv.transport = 0;
  scv.addon = unit_id(30);
  mineral.order_target = 0;
  env.fx.units.rows = {scv, mineral};
  CHECK(env.project());
  const auto& a = env.unit(env.sample.units[0].id);
  const auto& b = env.unit(env.sample.units[1].id);
  CHECK(a.orderTarget == b.id);
  CHECK(a.transport == -1);
  CHECK(a.addon == -1);
  CHECK(a.carrier == -1);
  CHECK(b.orderTarget == -1);
}

void relations_name_inaccessible_units() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 2), player_row(11, 4)};
  auto marine = unit_row(1, UT::Terran_Marine, 0, 10, 10);
  marine.order_target = unit_id(2);
  marine.move_target = unit_id(2);
  auto zergling = unit_row(2, UT::Zerg_Zergling, 1, 300, 300);
  env.fx.units.rows = {marine, zergling};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}, {unit_id(2), 300, 300, 0}};
  CHECK(env.project());
  CHECK(env.sample.units[0].accessible && !env.sample.units[1].accessible);
  const int marine_id = env.sample.units[0].id;
  const int zergling_id = env.sample.units[1].id;
  const auto hidden = [&] {
    const auto& u = env.unit(zergling_id);
    CHECK(u.id == zergling_id && !u.exists && u.type == UT::Unknown && u.player == env.data->neutral);
    CHECK(u.positionX == BWAPI::Positions::Unknown.x && u.positionY == BWAPI::Positions::Unknown.y);
  };
  CHECK(env.unit(marine_id).orderTarget == zergling_id && env.unit(marine_id).target == zergling_id);
  hidden();
  env.data->units[zergling_id].angle = 1.0;
  CHECK(env.project());
  CHECK(env.unit(zergling_id).angle == 1.0);
  env.fx.render.rows[1].visible_to = 0b1;
  CHECK(env.project());
  CHECK(env.unit(zergling_id).exists && env.unit(zergling_id).type == UT::Zerg_Zergling);
  CHECK(env.unit(marine_id).orderTarget == zergling_id);
  env.fx.render.rows[1].visible_to = 0;
  CHECK(env.project());
  CHECK(env.unit(marine_id).orderTarget == zergling_id && env.unit(marine_id).target == zergling_id);
  hidden();
  env.fx.units.rows = {marine};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}};
  CHECK(env.project());
  CHECK(env.unit(marine_id).orderTarget == -1 && env.unit(marine_id).target == -1);
}

void docked_and_launched_interceptors() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows.push_back(player_row(0, 1));
  auto carrier = unit_row(1, UT::Protoss_Carrier, 0, 500, 600);
  auto docked = unit_row(2, UT::Protoss_Interceptor, 0, 20, 30);
  docked.carrier = unit_id(1);
  docked.transport = unit_id(1);
  docked.loaded = 1;
  env.leave_finder(docked);
  auto launched = unit_row(3, UT::Protoss_Interceptor, 0, 700, 800);
  launched.carrier = unit_id(1);
  launched.transport = 0;
  launched.loaded = 0;
  env.fx.units.rows = {carrier, docked, launched};
  CHECK(env.project());
  const auto& parent = env.unit(env.sample.units[0].id);
  const auto& inside = env.unit(env.sample.units[1].id);
  const auto& outside = env.unit(env.sample.units[2].id);
  CHECK(inside.carrier == parent.id && inside.transport == parent.id);
  CHECK(inside.positionX == 500 && inside.positionY == 600);
  CHECK(outside.carrier == parent.id && outside.transport == -1);
  CHECK(outside.positionX == 700 && outside.positionY == 800);
  CHECK(env.data->unitSearchSize == 4);
}

void docked_scarabs_are_not_units() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows.push_back(player_row(0, 1));
  auto reaver = unit_row(1, UT::Protoss_Reaver, 0, 500, 600);
  reaver.scarabs = 2;
  auto docked = unit_row(2, UT::Protoss_Scarab, 0, 20, 30);
  docked.transport = unit_id(1);
  docked.loaded = 1;
  env.leave_finder(docked);
  auto launched = unit_row(3, UT::Protoss_Scarab, 0, 700, 800);
  launched.transport = 0;
  launched.loaded = 0;
  auto interceptor = unit_row(4, UT::Protoss_Interceptor, 0, 40, 50);
  interceptor.carrier = unit_id(1);
  interceptor.transport = unit_id(1);
  interceptor.loaded = 1;
  env.fx.units.rows = {reaver, docked, launched, interceptor};
  CHECK(env.project());
  CHECK(env.sample.units.size() == 3);
  CHECK(env.unit(env.sample.units[0].id).scarabCount == 2);
  CHECK(env.unit(env.sample.units[1].id).type == UT::Protoss_Scarab &&
        env.unit(env.sample.units[1].id).positionX == 700);
  CHECK(env.unit(env.sample.units[2].id).type == UT::Protoss_Interceptor);
  const auto& player = env.data->players[0];
  CHECK(player.allUnitCount[UT::Protoss_Scarab] == 1 && player.completedUnitCount[UT::Protoss_Scarab] == 1);
  CHECK(player.allUnitCount[UT::Protoss_Interceptor] == 1);
  CHECK(player.allUnitCount[UT::AllUnits] == 3);
}

void turret_cooldown() {
  Env env;
  auto tank = unit_row(1, UT::Terran_Siege_Tank_Tank_Mode, 0, 10, 10);
  tank.sub_unit = unit_id(2);
  tank.ground_cooldown = 1;
  tank.air_cooldown = 2;
  auto turret = unit_row(2, UT::Terran_Siege_Tank_Tank_Mode_Turret, 0, 10, 10);
  turret.ground_cooldown = 11;
  turret.air_cooldown = 22;
  auto lone = unit_row(3, UT::Terran_Siege_Tank_Tank_Mode, 0, 50, 50);
  lone.sub_unit = unit_id(40);
  lone.ground_cooldown = 5;
  env.fx.units.rows = {tank, turret, lone};
  CHECK(env.project());
  CHECK(env.sample.units.size() == 2 && env.data->unitSearchSize == 4);
  const auto& parent = env.unit(env.sample.units[0].id);
  CHECK(parent.groundWeaponCooldown == 11 && parent.airWeaponCooldown == 22);
  const auto& orphan = env.unit(env.sample.units[1].id);
  CHECK(orphan.groundWeaponCooldown == 0);
}

void reaver_cooldown_is_order_timer() {
  Env env;
  auto reaver = unit_row(1, UT::Protoss_Reaver, 0, 10, 10);
  reaver.order_timer = 17;
  reaver.sub_unit = 0;
  reaver.ground_cooldown = 3;
  env.fx.units.rows = {reaver};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).groundWeaponCooldown == 17);
}

void visibility_and_selection() {
  Env env;
  env.fx.local_player = 1;
  env.fx.players.rows = {player_row(0, 0), player_row(1, 0)};
  env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 1, 10, 10),
                       unit_row(2, UT::Zerg_Zergling, 0, 20, 20),
                       unit_row(3, UT::Zerg_Zergling, 0, 30, 30)};
  env.fx.render.rows.resize(3);
  env.fx.render.rows[0] = {unit_id(1), 10, 10, 0b10};
  env.fx.render.rows[1] = {unit_id(2), 20, 20, 0b01};
  env.fx.render.rows[2] = {unit_id(3), 30, 30, 0b11};
  env.fx.selection.rows.resize(2);
  env.fx.selection.rows[0].unit = unit_id(1);
  env.fx.selection.rows[1].unit = std::numeric_limits<std::uint64_t>::max();
  CHECK(env.project());
  CHECK(!env.unit(env.sample.units[0].id).isSelected);
  env.data->flags[BWAPI::Flag::UserInput] = true;
  CHECK(env.project());
  CHECK(env.sample.units.size() == 3 && env.data->unitSearchSize == 4);
  const auto& own = env.unit(env.sample.units[0].id);
  const auto& hidden = env.unit(env.sample.units[1].id);
  const auto& enemy = env.unit(env.sample.units[2].id);
  CHECK(own.isVisible[1]);
  CHECK(enemy.isVisible[1]);
  CHECK(!hidden.exists);
  CHECK(!own.isVisible[0]);
  CHECK(own.isSelected && !enemy.isSelected);
  CHECK(env.data->selectedUnitCount == 1 && env.data->selectedUnits[0] == own.id);
  CHECK(env.data->players[1].visibleUnitCount[UT::Zerg_Zergling] == 1);
  CHECK(env.data->players[1].visibleUnitCount[UT::AllUnits] == 1);
  CHECK(env.data->players[0].visibleUnitCount[UT::Zerg_Zergling] == 1);
}

void unknown_sprite_visibility() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 0)};
  env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 0, 10, 10)};
  CHECK(env.project());
  const auto& unit = env.unit(env.sample.units[0].id);
  CHECK(unit.isVisible[0]);
  CHECK(unit.isDetected);
  CHECK(env.data->players[0].visibleUnitCount[UT::AllUnits] == 1);
}

void accessibility_of_hidden_units() {
  Env env;
  env.fx.local_player = 0;
  auto enemy = unit_row(2, UT::Zerg_Zergling, 1, 20, 20);
  env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 0, 10, 10), enemy};
  CHECK(env.project());
  CHECK(env.sample.units.size() == 2 && env.unit(env.sample.units[0].id).exists);
  CHECK(!env.unit(env.sample.units[1].id).exists);
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 20, 20, 0b00}};
  CHECK(env.project());
  CHECK(env.sample.units.size() == 2);
  CHECK(env.unit(env.sample.units[0].id).exists && !env.unit(env.sample.units[1].id).exists);
  CHECK(env.data->unitSearchSize == 2);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[1].id).exists && env.data->unitSearchSize == 4);
  CHECK(env.unit(env.sample.units[1].id).replayID != 0);
}

void neutral_units_on_the_first_frame() {
  Env env;
  env.fx.local_player = 0;
  env.fx.units.rows = {unit_row(1, UT::Resource_Mineral_Field, 11, 10, 10)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(env.project());
  CHECK(env.sample.units[0].accessible && env.unit(env.sample.units[0].id).exists);
  env.fx.units.rows = {unit_row(1, UT::Resource_Mineral_Field, 11, 10, 10),
                       unit_row(2, UT::Resource_Mineral_Field, 11, 12, 12)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b00}};
  CHECK(env.project());
  CHECK(!env.unit(env.sample.units[0].id).exists);
  CHECK(!env.unit(env.sample.units[1].id).exists);
}

// A server that starts in a running match numbers the units of the match's first frame first, the dead among them, and
// keeps the neutral ones for a module with their values then.
void the_first_frames_units_are_numbered_first() {
  Env env;
  env.fx.local_player = 0;
  const auto initial = [](unsigned slot, int type, int owner, int x, int y, int resources) {
    Fixture::InitialUnitsRows::Row row;
    row.unit = unit_id(slot);
    row.unit_type = static_cast<std::uint16_t>(type);
    row.owner = static_cast<std::uint8_t>(owner);
    row.x = static_cast<std::int16_t>(x);
    row.y = static_cast<std::int16_t>(y);
    row.hit_points = 100 * 256;
    row.resources = static_cast<std::uint16_t>(resources);
    return row;
  };
  env.fx.initial_units.rows = {initial(4, UT::Resource_Mineral_Field_Type_2, 11, 64, 64, 1500),
                               initial(1, UT::Terran_SCV, 0, 10, 10, 0),
                               initial(7, UT::Resource_Vespene_Geyser, 11, 96, 96, 5000)};
  env.fx.units.rows = {unit_row(1, UT::Terran_SCV, 0, 30, 30), unit_row(9, UT::Terran_Marine, 0, 40, 40)};
  CHECK(env.project());
  CHECK(env.data->initialUnitCount == 3 && env.sample.units[0].id == 1 && env.sample.units[1].id == 3);
  for (const int gone : {0, 2}) {
    const BWAPI::UnitData& unit = env.unit(gone);
    CHECK(!unit.exists && unit.id == gone && unit.type == UT::Unknown);
    CHECK(unit.positionX == BWAPI::Positions::Unknown.x && unit.positionY == BWAPI::Positions::Unknown.y);
  }
  auto channel = std::make_unique<BWRAPI::Bwapi44Module::ModuleChannel>();
  env.projection.write_static_units(*channel, false);
  CHECK(channel->static_units_known == 0 && channel->static_unit_count == 0);
  env.projection.write_static_units(*channel, true);
  CHECK(channel->static_units_known == 1 && channel->static_unit_count == 2);
  const BWRAPI::Bwapi44Module::StaticUnit& field = channel->static_units[0];
  CHECK(field.id == 0 && field.type == UT::Resource_Mineral_Field && field.x == 64 && field.resources == 1500 && field.hit_points == 100);
  CHECK(channel->static_units[1].id == 2 && channel->static_units[1].type == UT::Resource_Vespene_Geyser);
  env.fx.initial_units.rows.clear();
  env.fx.match_id = 2;
  CHECK(env.project());
  env.projection.write_static_units(*channel, true);
  CHECK(env.data->initialUnitCount == 2 && channel->static_units_known == 0);
}
void initial_units_and_match_restart() {
  Env env;
  env.fx.local_player = 0;
  env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10),
                       unit_row(2, UT::Zerg_Zergling, 1, 20, 20)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 20, 20, 0b00}};
  CHECK(env.project());
  CHECK(env.data->initialUnitCount == 2);
  CHECK(env.sample.units[0].id == 0 && env.sample.units[1].id == 1);
  CHECK(env.unit(0).exists && !env.unit(1).exists);
  env.fx.match_id = 2;
  env.fx.units.rows = {unit_row(3, UT::Terran_SCV, 0, 5, 5)};
  env.fx.render.rows = {{unit_id(3), 5, 5, 0b01}};
  CHECK(env.project());
  CHECK(env.data->initialUnitCount == 1 && env.sample.units[0].id == 0);
  CHECK(env.unit(0).type == UT::Terran_SCV);
}

void pool_size_bounds_records() {
  Env env;
  env.fx.local_player = 0;
  Fixture::GameRows::Row game;
  game.unit_slots = 4;
  env.fx.game.rows = {game};
  env.fx.units.rows = {unit_row(2, UT::Terran_Marine, 0, 10, 10),
                       unit_row(6, UT::Terran_Marine, 0, 20, 20)};
  CHECK(env.project());
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.sample.units.size() == 1);
  CHECK(env.data->unitArray[2] == env.sample.units[0].id);
  CHECK(env.data->initialUnitCount == 1);
}

// augmentUnitData pairs a building with an addon it cannot access, an incomplete one; it pairs a builder only with a unit that exists this frame.
void links_to_inaccessible_units() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 1), player_row(11, 4)};
  auto center = unit_row(1, UT::Terran_Command_Center, 1, 10, 10);
  center.addon = unit_id(2);
  auto comsat = unit_row(2, UT::Terran_Comsat_Station, 1, 80, 10);
  auto scv = unit_row(3, UT::Terran_SCV, 1, 300, 300);
  scv.order = OR::ConstructingBuilding;
  scv.order_target = unit_id(4);
  auto barracks = unit_row(4, UT::Terran_Barracks, 1, 300, 340);
  barracks.raw_completed = 0;
  barracks.order = OR::IncompleteBuilding;
  env.fx.units.rows = {center, comsat, scv, barracks};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}, {unit_id(2), 80, 10, 0}, {unit_id(3), 300, 300, 0b1},
                        {unit_id(4), 300, 340, 0b1}};
  CHECK(env.project());
  const auto unit = [&](std::size_t index) -> const BWAPI::UnitData& {
    return env.unit(env.sample.units[index].id);
  };
  CHECK(unit(0).buildUnit == unit(1).id && unit(0).isConstructing && !unit(0).isIdle &&
        unit(0).buildType == UT::Unknown);
  CHECK(!unit(1).exists && unit(1).buildUnit == unit(0).id && unit(1).isConstructing);
  CHECK(unit(2).buildUnit == unit(3).id && unit(2).buildType == UT::Terran_Barracks);
  env.fx.render.rows[0].visible_to = 0;
  env.fx.render.rows[3].visible_to = 0;
  CHECK(env.project());
  CHECK(!unit(1).isConstructing && unit(1).buildUnit == -1);
  CHECK(unit(2).buildType == UT::None);
}

void evaded_unit_gets_the_inaccessible_defaults() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(11, 4)};
  auto mineral = unit_row(1, UT::Resource_Mineral_Field_Type_2, 11, 100, 120);
  mineral.resources = 1500;
  mineral.resource_group = 3;
  mineral.being_gathered = 1;
  mineral.acid_spores = 2;
  mineral.invincible = 1;
  mineral.order = BWAPI::Orders::Enum::Nothing;
  mineral.order_timer = 5;
  mineral.button_set = 228;
  mineral.last_attacker = 1;
  env.fx.units.rows = {mineral};
  env.fx.render.rows = {{unit_id(1), 100, 120, 0b1}};
  CHECK(env.project());
  const int id = env.sample.units[0].id;
  {
    const auto& u = env.unit(id);
    CHECK(u.exists && u.isVisible[0] && u.isDetected && u.type == UT::Resource_Mineral_Field);
    CHECK(u.positionX == 100 && u.hitPoints == 40 && u.resources == 1500 && u.resourceGroup == 3);
    CHECK(u.isInvincible && u.acidSporeCount == 2 && u.isBeingGathered);
  }
  const auto check_defaults = [&](const BWAPI::UnitData& u) {
    CHECK(u.id == id && u.clearanceLevel == 0);
    CHECK(!u.exists && u.player == env.data->neutral && u.type == UT::Unknown);
    CHECK(u.positionX == BWAPI::Positions::Unknown.x && u.positionY == BWAPI::Positions::Unknown.y);
    CHECK(u.angle == 0 && u.velocityX == 0 && u.velocityY == 0);
    CHECK(u.hitPoints == 0 && u.lastHitPoints == 0 && u.shields == 0 && u.energy == 0);
    CHECK(u.resources == 1500 && u.acidSporeCount == 2 && u.isInvincible && !u.isGathering);
    CHECK(u.resourceGroup == 0 && u.killCount == 0);
    CHECK(u.scarabCount == 0 && u.interceptorCount == 0 && u.spiderMineCount == 0);
    CHECK(u.groundWeaponCooldown == 0 && u.airWeaponCooldown == 0 && u.spellCooldown == 0);
    CHECK(u.defenseMatrixPoints == 0 && u.defenseMatrixTimer == 0 && u.ensnareTimer == 0 &&
          u.irradiateTimer == 0 && u.lockdownTimer == 0 && u.maelstromTimer == 0 && u.orderTimer == 0 &&
          u.plagueTimer == 0 && u.removeTimer == 0 && u.stasisTimer == 0 && u.stimTimer == 0);
    CHECK(u.buildType == UT::None && u.trainingQueueCount == 0 && u.tech == BWAPI::TechTypes::Enum::None &&
          u.upgrade == BWAPI::UpgradeTypes::Enum::None);
    CHECK(u.remainingBuildTime == 0 && u.remainingTrainTime == 0 && u.remainingResearchTime == 0 &&
          u.remainingUpgradeTime == 0);
    CHECK(u.buildUnit == -1 && u.target == -1 && u.orderTarget == -1 && u.rallyUnit == -1 &&
          u.addon == -1 && u.nydusExit == -1 && u.powerUp == -1 && u.transport == -1 &&
          u.carrier == -1 && u.hatchery == -1);
    CHECK(u.targetPositionX == BWAPI::Positions::Unknown.x && u.targetPositionY == BWAPI::Positions::Unknown.y);
    CHECK(u.orderTargetPositionX == BWAPI::Positions::Unknown.x &&
          u.orderTargetPositionY == BWAPI::Positions::Unknown.y);
    CHECK(u.rallyPositionX == BWAPI::Positions::None.x && u.rallyPositionY == BWAPI::Positions::None.y);
    CHECK(u.order == BWAPI::Orders::Enum::Unknown && u.secondaryOrder == BWAPI::Orders::Enum::Unknown);
    CHECK(!u.hasNuke && !u.isAccelerating && !u.isAttacking && !u.isAttackFrame && !u.isBeingGathered &&
          !u.isBlind && !u.isBraking && !u.isBurrowed && u.carryResourceType == 0 && !u.isCloaked &&
          !u.isCompleted && !u.isConstructing && !u.isDetected && !u.isHallucination && !u.isIdle &&
          !u.isInterruptible && !u.isLifted && !u.isMorphing && !u.isMoving && !u.isParasited &&
          !u.isSelected && !u.isStartingAttack && !u.isStuck && !u.isTraining && !u.isUnderStorm &&
          !u.isUnderDarkSwarm && !u.isUnderDWeb && u.isPowered);
    for (const bool cell : u.isVisible) CHECK(!cell);
    CHECK(u.buttonset == UT::None && u.lastAttackerPlayer == -1 && !u.recentlyAttacked && u.replayID == 0);
  };
  env.fx.render.rows[0].visible_to = 0;
  CHECK(env.project());
  CHECK(env.sample.units.size() == 1 && !env.sample.units[0].accessible);
  check_defaults(env.unit(id));
  env.fx.units.rows[0].resources = 900;
  CHECK(env.project());
  check_defaults(env.unit(id));
  env.fx.render.rows[0].visible_to = 0b1;
  CHECK(env.project());
  CHECK(env.unit(id).exists && env.unit(id).resources == 900 && env.unit(id).positionX == 100);
}

void unit_ids() {
  Env env;
  env.fx.units.rows = {unit_row(4, UT::Terran_Marine, 0, 10, 10, 1)};
  CHECK(env.project());
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  const int first = env.sample.units[0].id;
  CHECK(env.project());
  CHECK(env.sample.units[0].id == first);
  env.fx.units.rows = {unit_row(4, UT::Terran_Marine, 0, 12, 10, 2)};
  CHECK(env.project());
  const int second = env.sample.units[0].id;
  CHECK(second != first);
  CHECK(!env.unit(first).exists);
  CHECK(env.unit(first).positionX == 10);
  CHECK(env.unit(second).exists);
  CHECK(env.data->unitArray[4] == second);
  CHECK(env.sample.units[0].replay_id == ((4 + 1) | (1 << 11)));
}

void completed_morph_and_idle() {
  Env env;
  auto egg = unit_row(1, UT::Zerg_Egg, 0, 10, 10);
  egg.order = OR::ZergBirth;
  egg.completed = 1;
  auto drone = unit_row(2, UT::Zerg_Drone, 0, 20, 20);
  drone.order = OR::DroneBuild;
  drone.secondary_order = OR::Nothing;
  drone.build_unit = 0;
  auto idle = unit_row(3, UT::Zerg_Zergling, 0, 30, 30);
  idle.order = OR::Stop;
  idle.secondary_order = OR::Nothing;
  idle.build_unit = 0;
  env.fx.units.rows = {egg, drone, idle};
  CHECK(env.project());
  const auto& e = env.unit(env.sample.units[0].id);
  CHECK(!e.isCompleted && e.isMorphing && e.isConstructing);
  const auto& d = env.unit(env.sample.units[1].id);
  CHECK(d.isConstructing && !d.isIdle);
  const auto& z = env.unit(env.sample.units[2].id);
  CHECK(z.isIdle && !z.isConstructing && !z.isMorphing);
}

void production_fields() {
  Env env;
  auto academy = unit_row(1, UT::Terran_Academy, 0, 10, 10);
  academy.researching = 1;
  academy.tech = BWAPI::TechTypes::Enum::Stim_Packs;
  academy.remaining_research_frames = 120;
  academy.upgrading = 0;
  auto barracks = unit_row(2, UT::Terran_Barracks, 0, 20, 20);
  barracks.researching = 0;
  barracks.upgrading = 0;
  barracks.train_queue_0 = UT::Terran_Marine;
  barracks.train_queue_1 = UT::Terran_Medic;
  barracks.remaining_train_frames = 33;
  auto unread = unit_row(3, UT::Terran_Engineering_Bay, 0, 30, 30);
  env.fx.units.rows = {academy, barracks, unread};
  CHECK(env.project());
  const auto& e = env.unit(env.sample.units[2].id);
  CHECK(e.buildType == UT::None && e.tech == BWAPI::TechTypes::Enum::None &&
        e.upgrade == BWAPI::UpgradeTypes::Enum::None);
  const auto& a = env.unit(env.sample.units[0].id);
  CHECK(a.tech == BWAPI::TechTypes::Enum::Stim_Packs && a.remainingResearchTime == 120);
  CHECK(a.upgrade == BWAPI::UpgradeTypes::Enum::None);
  const auto& b = env.unit(env.sample.units[1].id);
  CHECK(b.tech == BWAPI::TechTypes::Enum::None);
  CHECK(b.trainingQueueCount == 2 && b.trainingQueue[0] == UT::Terran_Marine &&
        b.trainingQueue[1] == UT::Terran_Medic);
  CHECK(b.isTraining && !b.isIdle);
  CHECK(b.remainingTrainTime == 33);
}

void enemy_unit_data_is_hidden() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 1)};
  auto barracks = unit_row(1, UT::Terran_Barracks, 1, 100, 100);
  barracks.train_queue_0 = UT::Terran_Marine;
  barracks.remaining_train_frames = 30;
  barracks.rally_x = 5;
  barracks.rally_y = 6;
  barracks.order_timer = 4;
  auto ghost = unit_row(2, UT::Terran_Ghost, 1, 200, 200);
  ghost.energy = 50 * 256;
  ghost.order_timer = 7;
  ghost.kill_count = 3;
  ghost.requires_detection = 1;
  ghost.raw_completed = 0;
  ghost.detected_by = 0;
  ghost.moving = 1;
  ghost.invincible = 0;
  env.fx.units.rows = {barracks, ghost};
  env.fx.render.rows = {{unit_id(1), 100, 100, 0b1}, {unit_id(2), 200, 200, 0b1}};
  CHECK(env.project());
  const auto& b = env.unit(env.sample.units[0].id);
  CHECK(b.exists && b.isTraining && b.orderTimer == 4 && b.hitPoints == 40);
  CHECK(b.trainingQueueCount == 0 && b.remainingTrainTime == 0 && b.energy == 0);
  CHECK(b.rallyPositionX == BWAPI::Positions::None.x && b.rallyPositionY == BWAPI::Positions::None.y);
  const auto& g = env.unit(env.sample.units[1].id);
  CHECK(g.exists && g.isVisible[0] && !g.isDetected && g.isMoving);
  CHECK(g.hitPoints == 0 && g.killCount == 0 && g.orderTimer == 0 && g.energy == 0);
  CHECK(g.order == BWAPI::Orders::Enum::Unknown && g.orderTarget == -1 &&
        g.targetPositionX == BWAPI::Positions::Unknown.x && g.buttonset == UT::None &&
        g.lastAttackerPlayer == -1 && g.isPowered);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).trainingQueueCount == 1 &&
        env.unit(env.sample.units[0].id).remainingTrainTime == 30 &&
        env.unit(env.sample.units[0].id).rallyPositionX == 5);
  CHECK(env.unit(env.sample.units[1].id).energy == 50 && env.unit(env.sample.units[1].id).hitPoints == 40 &&
        env.unit(env.sample.units[1].id).killCount == 3);
}

void completed_morph_filter_needs_detected_access() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 1)};
  auto lurker = unit_row(1, UT::Zerg_Lurker, 1, 200, 200);
  lurker.order = OR::ZergUnitMorph;
  lurker.requires_detection = 1;
  lurker.raw_completed = 1;
  lurker.detected_by = 0;
  env.fx.units.rows = {lurker};
  env.fx.render.rows = {{unit_id(1), 200, 200, 0b1}};
  CHECK(env.project());
  const auto& undetected = env.unit(env.sample.units[0].id);
  CHECK(!undetected.isDetected && !undetected.isMorphing && undetected.isCompleted);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  const auto& full = env.unit(env.sample.units[0].id);
  CHECK(full.isMorphing && !full.isCompleted);
}

void public_unit_types() {
  Env env;
  auto mineral = unit_row(1, UT::Resource_Mineral_Field_Type_3, 11, 10, 10);
  auto hatchery = unit_row(2, UT::Zerg_Hatchery, 0, 50, 50);
  hatchery.order = BWAPI::Orders::Enum::ZergBuildingMorph;
  hatchery.train_queue_0 = UT::Zerg_Lair;
  auto barracks = unit_row(3, UT::Terran_Barracks, 0, 90, 90);
  barracks.train_queue_0 = UT::Terran_Marine;
  env.fx.units.rows = {mineral, hatchery, barracks};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).type == UT::Resource_Mineral_Field);
  const auto& lair = env.unit(env.sample.units[1].id);
  CHECK(lair.type == UT::Zerg_Lair && lair.isMorphing && !lair.isCompleted);
  CHECK(env.unit(env.sample.units[2].id).type == UT::Terran_Barracks);
}

void hatchery_train_time() {
  Env env;
  auto hatchery = unit_row(1, UT::Zerg_Hatchery, 0, 10, 10);
  hatchery.larva_frames = 336;
  auto lair = unit_row(2, UT::Zerg_Lair, 0, 20, 20);
  lair.remaining_train_frames = 50;
  env.fx.units.rows = {hatchery, lair};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).remainingTrainTime == 336);
  CHECK(env.unit(env.sample.units[1].id).remainingTrainTime == 0);
}

void detection_rules() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 2)};
  env.fx.map_width = 4;
  env.fx.map_height = 4;
  for (int tile = 0; tile < 16; ++tile) {
    Fixture::VisionRows::Row view;
    view.visible = tile == 15 ? 0b01 : 0;
    view.explored = 0;
    view.creep = 0;
    view.occupied = 0;
    env.fx.vision.rows.push_back(view);
  }
  
  auto lurker = unit_row(1, UT::Zerg_Lurker, 1, 20, 20);
  lurker.requires_detection = 1;
  lurker.raw_completed = 0;
  lurker.burrowed = 1;
  lurker.detected_by = 0;
  lurker.moving = 0;
  lurker.ground_cooldown = 0;
  lurker.air_cooldown = 0;
  auto wraith = unit_row(2, UT::Terran_Wraith, 1, 30, 30);
  wraith.requires_detection = 1;
  wraith.raw_completed = 0;
  wraith.detected_by = 0;
  wraith.moving = 0;
  wraith.ground_cooldown = 0;
  wraith.air_cooldown = 0;
  auto near_sweep = unit_row(3, UT::Spell_Scanner_Sweep, 1, 70, 70);
  auto far_sweep = unit_row(4, UT::Spell_Scanner_Sweep, 1, 10, 10);
  auto spriteless = unit_row(5, UT::Terran_Marine, 0, 40, 40);
  env.fx.units.rows = {lurker, wraith, near_sweep, far_sweep, spriteless};
  env.fx.render.rows = {{unit_id(1), 20, 20, 0b11}, {unit_id(2), 30, 30, 0b11},
                        {unit_id(3), 70, 70, 0}, {unit_id(4), 10, 10, 0b11},
                        {unit_id(5), 40, 40, 0xffff}};
  CHECK(env.project());
  CHECK(!env.sample.units[0].accessible);
  CHECK(env.sample.units[1].accessible);
  const auto& cloaked = env.unit(env.sample.units[1].id);
  CHECK(cloaked.isVisible[0] && !cloaked.isDetected);
  CHECK(env.sample.units[2].accessible && env.unit(env.sample.units[2].id).isDetected);
  CHECK(!env.sample.units[3].accessible);
  CHECK(!env.sample.units[4].accessible);
  env.fx.units.rows[0].detected_by = 0b01;
  CHECK(env.project());
  CHECK(env.sample.units[0].accessible && env.unit(env.sample.units[0].id).isDetected);
  env.fx.units.rows[0].detected_by = 0;
  env.fx.units.rows[0].ground_cooldown = 5;
  CHECK(env.project());
  CHECK(env.sample.units[0].accessible && !env.unit(env.sample.units[0].id).isDetected);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.sample.units[3].accessible);
  const auto& counts = env.data->players[1].visibleUnitCount;
  CHECK(counts[UT::Spell_Scanner_Sweep] == 1 && counts[UT::Zerg_Lurker] == 1 &&
        counts[UT::Terran_Wraith] == 1 && counts[UT::AllUnits] == 3);
  CHECK(env.data->players[0].visibleUnitCount[UT::AllUnits] == 0);
}

void builder_pairing() {
  Env env;
  auto scv = unit_row(1, UT::Terran_SCV, 0, 10, 10);
  scv.order = OR::ConstructingBuilding;
  scv.order_target = unit_id(2);
  auto building = unit_row(2, UT::Terran_Barracks, 0, 10, 20);
  building.raw_completed = 0;
  building.order = OR::IncompleteBuilding;
  env.fx.units.rows = {scv, building};
  CHECK(env.project());
  const auto& builder = env.unit(env.sample.units[0].id);
  const auto& built = env.unit(env.sample.units[1].id);
  CHECK(builder.buildUnit == built.id && builder.isConstructing);
  CHECK(built.buildUnit == builder.id && built.isConstructing);
  CHECK(builder.buildType == UT::Terran_Barracks);
}

void addon_and_trained_unit_links() {
  Env env;
  auto comsat = unit_row(1, UT::Terran_Comsat_Station, 0, 40, 10);
  comsat.raw_completed = 0;
  comsat.order = OR::IncompleteBuilding;
  auto center = unit_row(2, UT::Terran_Command_Center, 0, 10, 10);
  center.addon = unit_id(1);
  auto vulture = unit_row(3, UT::Terran_Vulture, 0, 10, 50);
  vulture.raw_completed = 0;
  auto factory = unit_row(4, UT::Terran_Factory, 0, 10, 60);
  factory.train_queue_0 = UT::Terran_Vulture;
  factory.build_unit = unit_id(3);
  auto finished = unit_row(5, UT::Terran_Comsat_Station, 0, 40, 70);
  auto bystander = unit_row(6, UT::Terran_Command_Center, 0, 10, 70);
  bystander.addon = unit_id(5);
  env.fx.units.rows = {comsat, center, vulture, factory, finished, bystander};
  CHECK(env.project());
  const auto unit = [&](std::size_t index) -> const BWAPI::UnitData& {
    return env.unit(env.sample.units[index].id);
  };
  CHECK(unit(1).buildUnit == unit(0).id && unit(1).isConstructing && !unit(1).isIdle &&
        unit(1).buildType == UT::Terran_Comsat_Station);
  CHECK(unit(0).buildUnit == unit(1).id && unit(0).isConstructing &&
        unit(0).buildType == UT::Terran_Comsat_Station);
  CHECK(unit(3).isTraining && unit(3).buildUnit == unit(2).id);
  CHECK(unit(2).buildUnit == unit(3).id && unit(2).isConstructing && !unit(2).isIdle &&
        unit(2).buildType == UT::Terran_Vulture);
  CHECK(unit(5).buildUnit == -1 && !unit(5).isConstructing);
  CHECK(unit(4).buildUnit == -1 && !unit(4).isConstructing);
}

void loaded_units_take_the_transports_position() {
  Env env;
  auto marine = unit_row(1, UT::Terran_Marine, 0, 10, 10);
  auto dropship = unit_row(2, UT::Terran_Dropship, 0, 300, 400);
  auto loaded = unit_row(3, UT::Terran_Marine, 0, 20, 20);
  auto gone = unit_row(4, UT::Terran_Marine, 0, 30, 30);
  marine.transport = unit_id(2);
  loaded.transport = unit_id(2);
  gone.transport = unit_id(9);
  env.fx.units.rows = {marine, dropship, loaded, gone};
  CHECK(env.project());
  const auto unit = [&](std::size_t index) -> const BWAPI::UnitData& {
    return env.unit(env.sample.units[index].id);
  };
  CHECK(unit(0).transport == unit(1).id && unit(0).positionX == 300 && unit(0).positionY == 400);
  CHECK(unit(2).transport == unit(1).id && unit(2).positionX == 300 && unit(2).positionY == 400);
  CHECK(unit(1).positionX == 300 && unit(3).positionX == 30 && unit(3).positionY == 30);
}

// UnitUpdate.cpp works out the transport of every unit it reads, so an enemy passenger sits at its transport's position, and
// it is in no transport-free rectangle, though the bot is not given its transport.
void an_enemy_passenger_takes_its_hidden_transports_position() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 2), player_row(11, 4)};
  auto passenger = unit_row(1, UT::Terran_Marine, 1, 20, 20);
  auto dropship = unit_row(2, UT::Terran_Dropship, 1, 300, 400);
  auto swarm = unit_row(3, UT::Spell_Dark_Swarm, 11, 20, 20);
  passenger.transport = unit_id(2);
  passenger.loaded = 1;
  env.fx.units.rows = {passenger, dropship, swarm};
  env.fx.render.rows = {{unit_id(1), 20, 20, 0b1}, {unit_id(2), 300, 400, 0}, {unit_id(3), 20, 20, 0b1}};
  CHECK(env.project());
  CHECK(env.sample.units[0].accessible && !env.sample.units[1].accessible);
  const auto& inside = env.unit(env.sample.units[0].id);
  CHECK(inside.transport == -1 && inside.positionX == 300 && inside.positionY == 400);
  CHECK(!inside.isUnderDarkSwarm);
}

void dark_swarm() {
  Env env;
  auto swarm = unit_row(1, UT::Spell_Dark_Swarm, 11, 500, 500);
  auto inside = unit_row(2, UT::Zerg_Zergling, 0, 500, 500);
  auto flyer = unit_row(3, UT::Zerg_Mutalisk, 0, 500, 500);
  auto distant = unit_row(4, UT::Zerg_Zergling, 0, 1500, 1500);
  auto edge = unit_row(5, UT::Zerg_Zergling, 0, 415, 500);
  auto outside = unit_row(6, UT::Zerg_Zergling, 0, 400, 500);
  env.fx.units.rows = {swarm, inside, flyer, distant, edge, outside};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[1].id).isUnderDarkSwarm);
  CHECK(!env.unit(env.sample.units[2].id).isUnderDarkSwarm);
  CHECK(!env.unit(env.sample.units[3].id).isUnderDarkSwarm);
  CHECK(env.unit(env.sample.units[4].id).isUnderDarkSwarm);
  CHECK(!env.unit(env.sample.units[5].id).isUnderDarkSwarm);
}

void replay_id_needs_complete_map_information() {
  Env env;
  env.fx.units.rows = {unit_row(9, UT::Terran_Marine, 0, 10, 10)};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).replayID == 0);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).replayID == 10);
}

void slot_capacity() {
  Env env;
  env.fx.local_player = 0;
  for (unsigned slot = 0; slot < 1800; ++slot) {
    const bool own = slot < 10;
    env.fx.units.rows.push_back(unit_row(slot, UT::Terran_Marine, own ? 0 : 1, 10, 10));
    env.fx.render.rows.push_back({unit_id(slot), 10, 10, 0b11});
  }
  CHECK(env.project());
  CHECK(env.sample.units.size() == 1800);
  int indexed = 0, own_indexed = 0;
  for (const auto& unit : env.sample.units) {
    if (unit.unit_index >= 0) ++indexed;
    if (unit.owner == 0 && unit.unit_index >= 0) ++own_indexed;
  }
  CHECK(indexed == 1700 && own_indexed == 10);
  CHECK(env.data->unitSearchSize == 1700 * 2);
}

void gas_worker_leaves_the_finder() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows.push_back(player_row(0, 1));
  auto outside = unit_row(1, UT::Terran_SCV, 0, 100, 100);
  outside.order = BWAPI::Orders::Enum::MoveToGas;
  auto inside = unit_row(2, UT::Terran_SCV, 0, 200, 100);
  inside.order = BWAPI::Orders::Enum::HarvestGas;
  env.leave_finder(inside);
  env.fx.units.rows = {outside, inside};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[1].id).exists);
  CHECK(env.data->unitSearchSize == 2 &&
        env.data->xUnitSearch[0].unitIndex == env.sample.units[0].id);
}

void finder_keeps_the_games_order_of_equal_edges() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows.push_back(player_row(0, 1));
  auto first = unit_row(1, UT::Terran_Marine, 0, 100, 100);
  auto second = unit_row(2, UT::Terran_Marine, 0, 100, 100);
  auto produced = unit_row(3, UT::Terran_Marine, 0, 100, 100);
  env.fx.units.rows = {first, second, produced};
  env.custom_finder = true;
  // The game lists the second unit's edge before the first's at each value.
  for (const auto& [entry, edge] : std::vector<std::pair<std::uint32_t, std::int32_t>>{{3, 92}, {2, 92}, {3, 108}, {2, 108}}) {
    Fixture::UnitFinderRows::Row row;
    row.x_unit = row.y_unit = entry;
    row.x_edge = row.y_edge = edge;
    env.fx.unit_finder.rows.push_back(row);
  }
  CHECK(env.project());
  CHECK(env.data->unitSearchSize == 4);
  CHECK(env.data->xUnitSearch[0].unitIndex == env.sample.units[1].id &&
        env.data->xUnitSearch[1].unitIndex == env.sample.units[0].id);
  CHECK(env.data->yUnitSearch[2].unitIndex == env.sample.units[1].id &&
        env.data->yUnitSearch[3].unitIndex == env.sample.units[0].id);
}

void angle_and_defense_matrix() {
  Env env;
  constexpr double pi = 3.14159265358979323846;
  auto north = unit_row(1, UT::Terran_Marine, 0, 10, 10);
  north.facing = 0;
  auto west = unit_row(2, UT::Terran_Marine, 0, 20, 20);
  west.facing = 128;
  auto last = unit_row(3, UT::Terran_Marine, 0, 30, 30);
  last.facing = 255;
  last.defense_matrix_damage = 255;
  auto matrixed = unit_row(4, UT::Terran_Marine, 0, 40, 40);
  matrixed.defense_matrix_damage = 512 + 255;
  env.fx.units.rows = {north, west, last, matrixed};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).angle == 192 * pi / 128.0);
  CHECK(env.unit(env.sample.units[1].id).angle == 64 * pi / 128.0);
  CHECK(env.unit(env.sample.units[2].id).angle == 191 * pi / 128.0);
  CHECK(env.unit(env.sample.units[2].id).defenseMatrixPoints == 0);
  CHECK(env.unit(env.sample.units[3].id).defenseMatrixPoints == 2);
}

void orders_are_mapped_for_the_bot() {
  Env env;
  auto reaver = unit_row(1, UT::Protoss_Reaver, 0, 10, 10);
  reaver.order = OR::ReaverStop;
  auto carrier = unit_row(2, UT::Protoss_Carrier, 0, 20, 20);
  carrier.order = OR::CarrierAttack;
  carrier.secondary_order = OR::ReaverHoldPosition;
  auto probe = unit_row(3, UT::Protoss_Probe, 0, 30, 30);
  probe.order = OR::PlaceProtossBuilding;
  auto drone = unit_row(4, UT::Zerg_Drone, 0, 40, 40);
  drone.order = OR::DroneStartBuild;
  auto cocoon = unit_row(5, UT::Zerg_Cocoon, 0, 50, 50);
  cocoon.order = OR::IncompleteMorphing;
  auto worker = unit_row(6, UT::Terran_SCV, 0, 60, 60);
  worker.order = OR::ResetHarvestCollision;
  auto stopped = unit_row(7, UT::Terran_Marine, 0, 70, 70);
  stopped.order = OR::Stop;
  stopped.secondary_order = OR::Nothing;
  auto unnamed = unit_row(8, UT::Terran_Marine, 0, 80, 80);
  unnamed.order = OR::Die;
  env.fx.units.rows = {reaver, carrier, probe, drone, cocoon, worker, stopped, unnamed};
  CHECK(env.project());
  const auto unit = [&](std::size_t index) -> const BWAPI::UnitData& {
    return env.unit(env.sample.units[index].id);
  };
  CHECK(unit(0).order == OR::Stop && !unit(0).isIdle);
  CHECK(unit(1).order == OR::AttackUnit && unit(1).secondaryOrder == OR::HoldPosition);
  CHECK(unit(2).order == OR::PlaceBuilding && unit(2).isConstructing);
  CHECK(unit(3).order == OR::PlaceBuilding && unit(3).isConstructing);
  CHECK(unit(4).order == OR::IncompleteBuilding && unit(4).isMorphing && unit(4).isConstructing);
  CHECK(unit(5).order == OR::ResetCollision);
  CHECK(unit(6).order == OR::Stop && unit(6).secondaryOrder == OR::Nothing && unit(6).isIdle);
  CHECK(unit(7).order == OR::Die);
}

void moving_follows_the_previous_move_order() {
  Env env;
  auto marine = unit_row(1, UT::Terran_Marine, 0, 10, 10);
  marine.order = OR::Move;
  marine.moving = 0;
  env.fx.units.rows = {marine};
  CHECK(env.project());
  const int id = env.sample.units[0].id;
  CHECK(!env.unit(id).isMoving && env.unit(id).order == OR::Move);
  CHECK(env.project());
  CHECK(env.unit(id).isMoving);
  env.fx.units.rows[0].order = OR::Stop;
  CHECK(env.project());
  CHECK(env.unit(id).isMoving && env.unit(id).order == OR::Stop);
  CHECK(env.project());
  CHECK(!env.unit(id).isMoving);
  env.fx.units.rows[0].moving = 1;
  CHECK(env.project());
  CHECK(env.unit(id).isMoving);
}

void training_follows_the_build_queue() {
  Env env;
  auto barracks = unit_row(1, UT::Terran_Barracks, 0, 10, 10);
  auto carrier = unit_row(2, UT::Protoss_Carrier, 0, 20, 20);
  carrier.order = OR::Carrier;
  carrier.train_queue_0 = UT::Protoss_Interceptor;
  carrier.train_queue_1 = UT::Protoss_Interceptor;
  auto silo = unit_row(3, UT::Terran_Nuclear_Silo, 0, 30, 30);
  silo.secondary_order = OR::Train;
  silo.train_queue_0 = UT::Terran_Nuclear_Missile;
  auto hatchery = unit_row(4, UT::Zerg_Hatchery, 0, 40, 40);
  hatchery.train_queue_0 = UT::Zerg_Lair;
  auto egg = unit_row(5, UT::Zerg_Egg, 0, 50, 50);
  egg.train_queue_0 = UT::Zerg_Zergling;
  auto marine = unit_row(6, UT::Terran_Marine, 0, 60, 60);
  marine.train_queue_0 = UT::Terran_Marine;
  env.fx.units.rows = {barracks, carrier, silo, hatchery, egg, marine};
  CHECK(env.project());
  const auto unit = [&](std::size_t index) -> const BWAPI::UnitData& {
    return env.unit(env.sample.units[index].id);
  };
  CHECK(!unit(0).isTraining && unit(0).trainingQueueCount == 0 && unit(0).isIdle);
  CHECK(unit(1).isTraining && !unit(1).isIdle && unit(1).trainingQueueCount == 2 &&
        unit(1).trainingQueue[1] == UT::Protoss_Interceptor);
  CHECK(unit(2).isTraining && unit(2).trainingQueueCount == 1 &&
        unit(2).trainingQueue[0] == UT::Terran_Nuclear_Missile);
  CHECK(!unit(3).isTraining && unit(3).trainingQueueCount == 1);
  CHECK(!unit(4).isTraining && unit(4).trainingQueueCount == 1);
  CHECK(!unit(5).isTraining && unit(5).trainingQueueCount == 1);
  env.fx.units.rows[2].train_queue_0 = UT::None;
  env.fx.units.rows[2].secondary_order = OR::Nothing;
  CHECK(env.project());
  CHECK(!unit(2).isTraining && unit(2).trainingQueueCount == 0);
}

void addon_builder_build_type() {
  Env env;
  auto factory = unit_row(1, UT::Terran_Factory, 0, 10, 10);
  factory.secondary_order = OR::BuildAddon;
  factory.train_queue_0 = UT::Terran_Machine_Shop;
  factory.build_type = UT::None;
  env.fx.units.rows = {factory};
  CHECK(env.project());
  const auto& built = env.unit(env.sample.units[0].id);
  CHECK(built.buildType == UT::Terran_Machine_Shop && built.isConstructing && !built.isIdle);
}

void rally_of_producers() {
  Env env;
  auto barracks = unit_row(1, UT::Terran_Barracks, 0, 10, 10);
  barracks.rally_x = 0;
  barracks.rally_y = 0;
  barracks.rally_unit = unit_id(2);
  auto carrier = unit_row(2, UT::Protoss_Carrier, 0, 20, 20);
  carrier.rally_x = -5;
  carrier.rally_y = 300;
  carrier.rally_unit = 0;
  auto marine = unit_row(3, UT::Terran_Marine, 0, 30, 30);
  env.fx.units.rows = {barracks, carrier, marine};
  CHECK(env.project());
  const auto unit = [&](std::size_t index) -> const BWAPI::UnitData& {
    return env.unit(env.sample.units[index].id);
  };
  CHECK(unit(0).rallyPositionX == 0 && unit(0).rallyPositionY == 0 && unit(0).rallyUnit == unit(1).id);
  CHECK(unit(1).rallyPositionX == -5 && unit(1).rallyPositionY == 300 && unit(1).rallyUnit == -1);
  CHECK(unit(2).rallyPositionX == BWAPI::Positions::None.x &&
        unit(2).rallyPositionY == BWAPI::Positions::None.y);
}

void warbringer_cooldown_is_order_timer() {
  Env env;
  auto warbringer = unit_row(1, UT::Hero_Warbringer, 0, 10, 10);
  warbringer.order_timer = 9;
  warbringer.sub_unit = 0;
  warbringer.ground_cooldown = 4;
  env.fx.units.rows = {warbringer};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).groundWeaponCooldown == 9);
}

void power_applies_to_protoss_buildings_only() {
  Env env;
  env.fx.local_player = 0;
  auto nexus = unit_row(1, UT::Protoss_Nexus, 0, 100, 100);
  auto pylon = unit_row(2, UT::Protoss_Pylon, 0, 200, 100);
  auto gateway = unit_row(3, UT::Protoss_Gateway, 0, 300, 100);
  auto barracks = unit_row(4, UT::Terran_Barracks, 0, 400, 100);
  auto zealot = unit_row(5, UT::Protoss_Zealot, 0, 500, 100);
  nexus.powered = 1;
  pylon.powered = 1;
  gateway.powered = 0;
  barracks.powered = 0;
  zealot.powered = 0;
  env.fx.units.rows = {nexus, pylon, gateway, barracks, zealot};
  CHECK(env.project());
  CHECK(env.unit(env.sample.units[0].id).isPowered);
  CHECK(env.unit(env.sample.units[1].id).isPowered);
  CHECK(!env.unit(env.sample.units[2].id).isPowered);
  CHECK(env.unit(env.sample.units[3].id).isPowered);
  CHECK(env.unit(env.sample.units[4].id).isPowered);
  env.fx.units.rows[0].powered = 0;
  env.fx.units.rows[1].powered = 0;
  CHECK(env.project());
  CHECK(!env.unit(env.sample.units[0].id).isPowered);
  CHECK(!env.unit(env.sample.units[1].id).isPowered);
}

}

int main() {
  angle_and_defense_matrix();
  orders_are_mapped_for_the_bot();
  moving_follows_the_previous_move_order();
  training_follows_the_build_queue();
  addon_builder_build_type();
  rally_of_producers();
  warbringer_cooldown_is_order_timer();
  power_applies_to_protoss_buildings_only();
  gas_worker_leaves_the_finder();
  finder_keeps_the_games_order_of_equal_edges();
  values_and_unknown_cells();
  attack_state();
  resource_being_gathered();
  last_hit_points();
  last_hit_points_after_a_gap_in_access();
  spellcaster_energy();
  relations();
  relations_name_inaccessible_units();
  docked_and_launched_interceptors();
  docked_scarabs_are_not_units();
  turret_cooldown();
  reaver_cooldown_is_order_timer();
  visibility_and_selection();
  unknown_sprite_visibility();
  accessibility_of_hidden_units();
  neutral_units_on_the_first_frame();
  initial_units_and_match_restart();
  the_first_frames_units_are_numbered_first();
  pool_size_bounds_records();
  unit_ids();
  links_to_inaccessible_units();
  evaded_unit_gets_the_inaccessible_defaults();
  completed_morph_and_idle();
  production_fields();
  hatchery_train_time();
  enemy_unit_data_is_hidden();
  completed_morph_filter_needs_detected_access();
  public_unit_types();
  detection_rules();
  builder_pairing();
  addon_and_trained_unit_links();
  loaded_units_take_the_transports_position();
  an_enemy_passenger_takes_its_hidden_transports_position();
  dark_swarm();
  replay_id_needs_complete_map_information();
  slot_capacity();
  return finish();
}
