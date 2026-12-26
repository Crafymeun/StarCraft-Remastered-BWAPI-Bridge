#include "bwapi44_test_support.h"

#include <BWAPI/Flag.h>
#include <BWAPI/GameType.h>
#include <BWAPI/Latency.h>
#include <BWAPI/PlayerType.h>
#include <BWAPI/Position.h>
#include <BWAPI/TechType.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/UpgradeType.h>

#include <filesystem>
#include <fstream>
#include <string>

using namespace BWRAPI::Bwapi44;
using namespace BWRAPI::Bwapi44::Test;
namespace UT = BWAPI::UnitTypes::Enum;

namespace {

constexpr std::uint8_t kNoPlayer = 255;

Fixture::PlayersRows::Row participant(int id, int race, int type, int allies) {
  auto row = player_row(id, race);
  row.player_type = static_cast<std::uint8_t>(type);
  row.participating = 1;
  row.allies = static_cast<std::uint16_t>(allies);
  return row;
}

void player_values() {
  Env env;
  env.fx.local_player = 1;
  env.fx.game_frame = 0;
  auto self = player_row(1, 2);
  self.participating = 1;
  set_text(self.name, "Artanis");
  self.minerals = 150;
  self.gas = 25;
  self.player_type = BWAPI::PlayerTypes::Enum::Player;
  self.force = 2;
  self.color = 4;
  self.supply_used_protoss = 12;
  self.supply_provided_protoss = 18;
  self.supply_max_protoss = 400;
  self.supply_provided_zerg = 420;
  self.supply_max_zerg = 400;
  self.start_x = 10;
  self.start_y = 99;
  self.victory = 3;
  self.left_game = 0;
  self.gathered_minerals = 900;
  self.unit_score = 77;
  self.allies = 0b0110;
  auto enemy = player_row(0, 0);
  enemy.player_type = BWAPI::PlayerTypes::Enum::Computer;
  enemy.victory = 2;
  enemy.left_game = 1;
  enemy.participating = 1;
  env.fx.players.rows = {enemy, self};
  CHECK(env.project());
  CHECK(env.data->playerCount == 3);
  CHECK(env.sample.players.id(0) == 0 && env.sample.players.id(1) == 1 &&
        env.sample.players.id(11) == 2);
  const auto& p = env.data->players[1];
  CHECK(std::string(p.name) == "Artanis");
  CHECK(p.race == 2 && p.minerals == 150 && p.gas == 25);
  CHECK(p.type == BWAPI::PlayerTypes::Enum::Player && p.force == 2 && p.color == 4);
  CHECK(p.supplyUsed[2] == 12 && p.supplyTotal[2] == 18 && p.supplyTotal[0] == 400);
  CHECK(p.startLocationX == 10 && p.startLocationY == 99);
  CHECK(p.isVictorious && !p.isDefeated && !p.leftGame);
  CHECK(p.gatheredMinerals == 900);
  CHECK(p.totalUnitScore == 77);
  CHECK(!p.isAlly[0] && p.isAlly[1] && !p.isAlly[2]);
  CHECK(p.isEnemy[0] && !p.isEnemy[1] && !p.isEnemy[2] && !p.isEnemy[11]);
  const auto& e = env.data->players[0];
  CHECK(e.isDefeated && !e.isVictorious && e.leftGame);
  CHECK(e.type == BWAPI::PlayerTypes::Enum::Computer);
  CHECK(!e.isAlly[1] && !e.isEnemy[1]);
  CHECK(env.data->self == 1);
  CHECK(env.data->enemy == 0);
  CHECK(p.isParticipating && e.isParticipating);
  const auto& neutral = env.data->players[2];
  CHECK(neutral.isNeutral && std::string(neutral.name) == "Neutral" &&
        neutral.type == BWAPI::PlayerTypes::Enum::Neutral && env.data->neutral == 2);
  CHECK(neutral.force == 4);
}

void a_long_name_is_cut_between_characters() {
  Env env;
  env.fx.local_player = 1;
  auto self = player_row(1, 2);
  self.participating = 1;
  constexpr char kSyllable[] = "\xea\xb0\x80";
  std::string long_name = "a";
  for (int count = 0; count < 14; ++count) long_name += kSyllable;
  set_text(self.name, long_name.c_str());
  env.fx.players.rows = {player_row(0, 0), self};
  CHECK(env.project());
  // The name is in the system code page and holds 24 bytes: 11 two-byte syllables after the "a", not half of the 12th.
  const std::string name = env.data->players[1].name;
  const std::string ansi = ansi_from_utf8(long_name);
  CHECK(name.size() <= 24 && ansi.compare(0, name.size(), name) == 0);
  if (GetACP() == 949) CHECK(name.size() == 23);

  std::string title(10, 'a');
  for (int count = 0; count < 7; ++count) title += kSyllable;
  Fixture::GameRows::Row game;
  set_text(game.map_title, title.c_str());
  env.fx.game.rows = {game};
  CHECK(env.project());
  CHECK(std::string(env.data->mapName) == ansi_from_utf8(title).substr(0, std::strlen(env.data->mapName)));
  CHECK(GetACP() != 949 || std::strlen(env.data->mapName) == 24);
}

void only_the_playable_slots_have_a_victory_state() {
  Env env;
  auto high = player_row(9, 0);
  high.victory = 3;
  high.left_game = 1;
  high.player_type = BWAPI::PlayerTypes::Enum::Player;
  env.fx.players.rows = {high};
  CHECK(env.project());
  CHECK(env.sample.players.id(9) == -1);
  CHECK(env.data->playerCount == 1 && env.data->neutral == 0 && env.data->players[0].isNeutral);
  CHECK(!env.data->players[0].isVictorious && !env.data->players[0].leftGame);
}

void player_ids_follow_the_start_set() {
  Env env;
  namespace PT = BWAPI::PlayerTypes::Enum;
  auto row = [](int slot, int type) {
    auto player = player_row(slot, 0);
    player.player_type = static_cast<std::uint8_t>(type);
    return player;
  };
  env.fx.players.rows = {row(0, PT::None),       row(1, PT::Computer), row(2, PT::Closed),
                         row(3, PT::Observer),   row(4, PT::PlayerLeft), player_row(5, 0),
                         row(6, PT::RescuePassive), row(7, PT::None),  row(11, PT::Neutral)};
  CHECK(env.project());
  const auto& ids = env.sample.players;
  CHECK(ids.id(0) == -1 && ids.id(1) == 0 && ids.id(2) == -1 && ids.id(3) == -1);
  CHECK(ids.id(4) == 1 && ids.id(5) == 2 && ids.id(6) == 3 && ids.id(7) == -1);
  CHECK(ids.id(11) == 4 && env.data->neutral == 4 && env.data->playerCount == 5);
  CHECK(ids.slot(3) == 6 && ids.slot(5) == -1);
  env.fx.players.rows[0].player_type = PT::Player;
  env.fx.players.rows[1].player_type = PT::ComputerLeft;
  CHECK(env.project());
  CHECK(env.sample.players.id(0) == -1 && env.sample.players.id(1) == 0 && env.data->playerCount == 5);
  CHECK(env.data->players[0].type == PT::ComputerLeft);
  env.fx.match_id = 2;
  CHECK(env.project());
  CHECK(env.sample.players.id(0) == 0 && env.sample.players.id(1) == 1 && env.data->playerCount == 6);
}

void check_dense_ids(const std::array<int, 3>& row_order) {
  Env env;
  namespace PT = BWAPI::PlayerTypes::Enum;
  env.fx.local_player = 2;
  env.fx.game_frame = 0;
  auto computer = participant(0, 1, PT::Computer, 0b1);
  set_text(computer.name, "Computer");
  auto host = participant(2, 1, PT::Player, 0b1100);
  set_text(host.name, "Host");
  auto guest = participant(3, 1, PT::Player, 0b1000);
  set_text(guest.name, "Guest");
  const Fixture::PlayersRows::Row by_id[3] = {computer, host, guest};
  env.fx.players.rows = {by_id[row_order[0]], by_id[row_order[1]], by_id[row_order[2]]};
  env.fx.units.rows = {unit_row(1, UT::Terran_SCV, 3, 10, 10)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1100}};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.playerCount == 4 && d.self == 1 && d.enemy == 0 && d.neutral == 3);
  CHECK(std::string(d.players[0].name) == "Computer" && std::string(d.players[1].name) == "Host" &&
        std::string(d.players[2].name) == "Guest");
  CHECK(d.players[1].isAlly[2] && !d.players[1].isEnemy[2] && d.players[1].isEnemy[0]);
  CHECK(env.unit(env.sample.units[0].id).player == 2);
  CHECK(env.projection.player_slot(0) == 0 && env.projection.player_slot(1) == 2 &&
        env.projection.player_slot(2) == 3 && env.projection.player_slot(3) == 11);
  CHECK(env.projection.enemy_of_self(0) && !env.projection.enemy_of_self(2));
  CHECK(env.projection.alliance_of_self(2) == 1 && env.projection.alliance_of_self(0) == 0);
}

void ids_stay_dense_when_the_game_slots_have_gaps() {
  check_dense_ids({0, 1, 2});
  check_dense_ids({2, 1, 0});
  check_dense_ids({1, 2, 0});
}

// A module's players outside the GameData read their slot of the SlotPlayers sources: the slots no player holds, with
// nothing hidden, the force of a team below slot 8 and none above, and the local player's alliance toward each.
void slot_players_fill_the_module_channel() {
  Env env;
  namespace PT = BWAPI::PlayerTypes::Enum;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto human = participant(0, 1, PT::Player, 0b1);
  auto computer = participant(1, 2, PT::Computer, 0b10);
  env.fx.players.rows = {human, computer};
  for (int slot = 0; slot < 12; ++slot) {
    auto row = slot == 0 ? human : slot == 1 ? computer : player_row(slot, 6);
    row.id = static_cast<std::uint8_t>(slot);
    env.fx.slot_players.rows.push_back(row);
  }
  auto& three = env.fx.slot_players.rows[3];
  set_text(three.name, "Open");
  three.force = 2;
  three.minerals = 50;
  three.start_x = 7;
  three.start_y = 8;
  auto& nine = env.fx.slot_players.rows[9];
  nine.force = 1;
  nine.player_type = PT::Neutral;
  nine.left_game = 1;
  env.fx.slot_players.rows[0].allies = 0b1000000001;
  env.fx.slot_players.rows[0].allied_victory = 0b1000000000;
  Fixture::UpgradesRows::Row armor;
  armor.player = 3;
  armor.upgrade_type = BWAPI::UpgradeTypes::Enum::Terran_Infantry_Armor;
  armor.level = 1;
  armor.max_level = 3;
  armor.in_progress = 0;
  env.fx.slot_upgrades.rows = {armor};
  Fixture::UnitCountsRows::Row lost;
  lost.player = 3;
  lost.unit_type = UT::Terran_Marine;
  lost.dead = 4;
  lost.killed = 0;
  env.fx.slot_unit_counts.rows = {lost};
  CHECK(env.project());
  auto channel = std::make_unique<BWRAPI::Bwapi44Module::ModuleChannel>();
  env.projection.project_slot_players(env.fx.build(), *channel);
  CHECK(channel->slot_listed[0] == 0 && channel->slot_listed[1] == 0 && channel->slot_listed[11] == 0);
  CHECK(channel->slot_listed[3] == 1 && channel->slot_listed[9] == 1);
  const BWAPI::PlayerData& open = channel->slot_players[3];
  CHECK(std::string(open.name) == "Open" && open.race == 6 && open.force == force_of_team(2) && open.minerals == 50);
  CHECK(open.startLocationX == 7 && open.startLocationY == 8 && open.upgradeLevel[armor.upgrade_type] == 1);
  CHECK(open.maxUpgradeLevel[armor.upgrade_type] == 3 && open.deadUnitCount[UT::Terran_Marine] == 4);
  CHECK(open.hasResearched[BWAPI::TechTypes::Enum::Scanner_Sweep] && !open.isParticipating);
  const BWAPI::PlayerData& high = channel->slot_players[9];
  CHECK(high.force == -1 && high.leftGame && high.startLocationX == BWAPI::TilePositions::None.x);
  CHECK(env.projection.player_slot(BWRAPI::Bwapi44Module::kSlotPlayerIds + 9) == 9);
  CHECK(env.projection.player_slot(BWRAPI::Bwapi44Module::kSlotPlayerIds + 1) == -1);
  CHECK(env.projection.alliance_of_self(BWRAPI::Bwapi44Module::kSlotPlayerIds + 9) == 2);
  CHECK(env.projection.alliance_of_self(BWRAPI::Bwapi44Module::kSlotPlayerIds + 3) == 0);
}
void one_versus_one_skips_empty_slots() {
  Env env;
  namespace PT = BWAPI::PlayerTypes::Enum;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto human = participant(0, 1, PT::Player, 0b1);
  human.minerals = 50;
  auto computer = participant(1, 2, PT::Computer, 0b10);
  computer.minerals = 75;
  env.fx.players.rows = {human, computer};
  for (int slot = 2; slot < 8; ++slot) {
    auto empty = player_row(slot, 0);
    empty.player_type = PT::None;
    empty.participating = 0;
    env.fx.players.rows.push_back(empty);
  }
  auto neutral = player_row(11, 4);
  neutral.player_type = PT::Neutral;
  neutral.participating = 0;
  neutral.minerals = 9;
  env.fx.players.rows.push_back(neutral);
  env.fx.units.rows = {unit_row(1, UT::Terran_SCV, 0, 10, 10),
                       unit_row(2, UT::Protoss_Probe, 1, 20, 20),
                       unit_row(3, UT::Resource_Mineral_Field, 11, 30, 30)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b11}, {unit_id(2), 20, 20, 0b11}, {unit_id(3), 30, 30, 0b11}};
  env.fx.units.rows[0].last_attacker = 1;
  Fixture::UnitCountsRows::Row minerals;
  minerals.player = 11;
  minerals.unit_type = UT::Resource_Mineral_Field;
  minerals.all = 1;
  env.fx.unit_counts.rows = {minerals};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.playerCount == 3 && d.self == 0 && d.enemy == 1 && d.neutral == 2);
  CHECK(d.players[0].minerals == 50 && d.players[1].minerals == 0 && d.players[2].minerals == 0);
  CHECK(d.players[2].isNeutral && std::string(d.players[2].name) == "Neutral");
  CHECK(d.players[2].allUnitCount[UT::Resource_Mineral_Field] == 1);
  for (int id = 3; id < 12; ++id) CHECK(d.players[id].type == PT::None && !d.players[id].isParticipating);
  CHECK(d.players[0].isAlly[0] && d.players[0].isEnemy[1] && !d.players[0].isEnemy[2]);
  CHECK(d.players[1].isEnemy[0] && !d.players[1].isAlly[2] && !d.players[1].isEnemy[2]);
  CHECK(!d.players[0].isEnemy[11] && !d.players[2].isEnemy[0]);
  CHECK(env.unit(env.sample.units[0].id).player == 0);
  CHECK(env.unit(env.sample.units[1].id).player == 1);
  CHECK(env.unit(env.sample.units[2].id).player == 2);
  CHECK(env.unit(env.sample.units[0].id).lastAttackerPlayer == 1);
  CHECK(env.projection.player_slot(2) == 11 && env.projection.player_slot(1) == 1 &&
        env.projection.player_slot(3) == -1);
}

void enemy_is_the_last_unallied_opponent() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = player_row(0, 1);
  self.player_type = BWAPI::PlayerTypes::Enum::Player;
  self.allies = 0b1001;
  auto foe_a = player_row(2, 0);
  foe_a.player_type = BWAPI::PlayerTypes::Enum::Computer;
  auto ally = player_row(3, 2);
  ally.player_type = BWAPI::PlayerTypes::Enum::Player;
  auto foe_b = player_row(5, 0);
  foe_b.player_type = BWAPI::PlayerTypes::Enum::EitherPreferComputer;
  auto observer = player_row(6, 0);
  observer.player_type = BWAPI::PlayerTypes::Enum::Player;
  for (auto* row : {&self, &foe_a, &ally, &foe_b}) row->participating = 1;
  observer.participating = 0;
  env.fx.players.rows = {self, foe_a, ally, foe_b, observer};
  CHECK(env.project());
  CHECK(env.data->enemy == 3);
  CHECK(env.data->players[0].isAlly[2] && !env.data->players[0].isEnemy[2]);
  CHECK(env.data->players[0].isEnemy[1] && env.data->players[0].isEnemy[3]);
  CHECK(!env.data->players[0].isEnemy[4] && !env.data->players[4].isParticipating);
  self.allies = 0b100001;
  CHECK(env.project());
  CHECK(env.data->enemy == 3);
}

void enemy_none_when_all_allied() {
  Env env;
  env.fx.local_player = 4;
  env.fx.game_frame = 0;
  auto self = participant(4, 1, BWAPI::PlayerTypes::Enum::Player, 0b11111111);
  auto other = player_row(0, 0);
  other.player_type = BWAPI::PlayerTypes::Enum::Computer;
  other.participating = 1;
  env.fx.players.rows = {self, other};
  CHECK(env.project());
  CHECK(env.data->enemy == -1);
}

void participation_is_decided_on_frame_zero() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b0001);
  auto observer = player_row(1, 0);
  observer.player_type = BWAPI::PlayerTypes::Enum::Player;
  observer.allies = 0b0010;
  observer.participating = 0;
  env.fx.players.rows = {self, observer};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.players[0].isParticipating && !d.players[1].isParticipating);
  CHECK(!d.players[0].isEnemy[1] && !d.players[1].isEnemy[0] && d.enemy == -1);
  env.fx.game_frame = 1;
  env.fx.players.rows[1].participating = UINT8_MAX;
  CHECK(env.project());
  CHECK(!env.data->players[1].isParticipating);
}

void participation_without_frame_zero() {
  Env env;
  env.fx.local_player = 0;
  auto self = player_row(0, 1);
  self.player_type = BWAPI::PlayerTypes::Enum::Player;
  self.allies = 0b0001;
  auto foe = player_row(1, 0);
  foe.player_type = BWAPI::PlayerTypes::Enum::Computer;
  foe.allies = 0b0010;
  auto observer = player_row(2, 2);
  observer.player_type = BWAPI::PlayerTypes::Enum::Player;
  env.fx.players.rows = {self, foe, observer};
  Fixture::UnitCountsRows::Row own;
  own.player = 0;
  own.unit_type = UT::Terran_SCV;
  own.all = 4;
  Fixture::UnitCountsRows::Row lost;
  lost.player = 1;
  lost.unit_type = UT::Zerg_Drone;
  lost.all = 0;
  lost.dead = 4;
  env.fx.unit_counts.rows = {own, lost};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.players[0].isParticipating && d.players[1].isParticipating && !d.players[2].isParticipating);
  CHECK(d.players[0].isEnemy[1] && d.players[1].isEnemy[0] && !d.players[0].isEnemy[2]);
  CHECK(d.enemy == 1);
  env.fx.unit_counts.rows.clear();
  CHECK(env.project());
  CHECK(env.data->players[1].isParticipating && env.data->players[0].isEnemy[1]);
}

void unknown_self_in_replay() {
  Env env;
  env.fx.flags = BWR_FRAME_FLAG_REPLAY;
  env.fx.players.rows = {player_row(0, 0), player_row(1, 1)};
  CHECK(env.project());
  CHECK(env.data->self == -1);
  CHECK(env.data->isReplay && env.data->enemy == -1);
}

void unit_counts() {
  Env env;
  env.fx.players.rows = {player_row(0, 0), player_row(11, 4)};
  auto incomplete = unit_row(3, UT::Zerg_Zergling, 0, 30, 30);
  incomplete.completed = 0;
  incomplete.raw_completed = 0;
  env.fx.units.rows = {unit_row(1, UT::Zerg_Zergling, 0, 10, 10), unit_row(2, UT::Zerg_Zergling, 0, 20, 20),
                       incomplete, unit_row(4, UT::Zerg_Hatchery, 0, 40, 40),
                       unit_row(5, UT::Resource_Mineral_Field_Type_2, 11, 50, 50)};
  Fixture::UnitCountsRows::Row zerglings;
  zerglings.player = 0;
  zerglings.unit_type = UT::Zerg_Zergling;
  zerglings.all = 8;
  zerglings.completed = 6;
  zerglings.killed = 3;
  zerglings.dead = UINT32_MAX;
  env.fx.unit_counts.rows = {zerglings};
  CHECK(env.project());
  const auto& p = env.data->players[0];
  CHECK(p.allUnitCount[UT::Zerg_Zergling] == 3 && p.completedUnitCount[UT::Zerg_Zergling] == 2);
  CHECK(p.allUnitCount[UT::Men] == 3 && p.allUnitCount[UT::Buildings] == 1 &&
        p.allUnitCount[UT::Factories] == 1 && p.allUnitCount[UT::AllUnits] == 4);
  CHECK(p.completedUnitCount[UT::AllUnits] == 3);
  CHECK(p.killedUnitCount[UT::Zerg_Zergling] == 3);
  CHECK(p.allUnitCount[UT::Zerg_Hydralisk] == 0);
  const auto& neutral = env.data->players[1];
  CHECK(neutral.allUnitCount[UT::Resource_Mineral_Field] == 1 &&
        neutral.allUnitCount[UT::Resource_Mineral_Field_Type_2] == 0);
}

void enemy_data_is_hidden() {
  Env env;
  namespace UP = BWAPI::UpgradeTypes::Enum;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b1);
  auto foe = participant(1, 1, BWAPI::PlayerTypes::Enum::Computer, 0b10);
  foe.minerals = 75;
  foe.gas = 20;
  foe.gathered_minerals = 300;
  foe.supply_used_terran = 10;
  foe.supply_provided_terran = 20;
  foe.supply_max_terran = 400;
  foe.unit_score = 50;
  foe.start_x = 7;
  foe.start_y = 8;
  env.fx.players.rows = {self, foe};
  env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 1, 10, 10)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}};
  Fixture::UpgradesRows::Row weapons;
  weapons.player = 1;
  weapons.upgrade_type = UP::Terran_Infantry_Weapons;
  weapons.level = 2;
  weapons.max_level = 3;
  weapons.in_progress = 1;
  Fixture::UpgradesRows::Row plating;
  plating.player = 1;
  plating.upgrade_type = UP::Terran_Vehicle_Plating;
  plating.level = 1;
  env.fx.upgrades.rows = {weapons, plating};
  Fixture::TechsRows::Row stim;
  stim.player = 1;
  stim.tech_type = BWAPI::TechTypes::Enum::Stim_Packs;
  stim.researched = 1;
  stim.available = 1;
  env.fx.techs.rows = {stim};
  Fixture::UnitAvailabilityRows::Row marine;
  marine.player = 1;
  marine.unit_type = UT::Terran_Marine;
  marine.available = 1;
  env.fx.unit_availability.rows = {marine};
  Fixture::UnitCountsRows::Row lost;
  lost.player = 1;
  lost.unit_type = UT::Terran_Marine;
  lost.dead = 2;
  env.fx.unit_counts.rows = {lost};
  CHECK(env.project());
  const auto& e = env.data->players[1];
  CHECK(e.minerals == 0 && e.gas == 0 && e.gatheredMinerals == 0);
  CHECK(e.supplyUsed[1] == 0 && e.supplyTotal[1] == 0 && e.totalUnitScore == 0);
  CHECK(e.deadUnitCount[UT::Terran_Marine] == 0);
  CHECK(!e.hasResearched[BWAPI::TechTypes::Enum::Stim_Packs] &&
        !e.hasResearched[BWAPI::TechTypes::Enum::Scanner_Sweep] &&
        !e.isResearchAvailable[BWAPI::TechTypes::Enum::Stim_Packs]);
  CHECK(!e.isUnitAvailable[UT::Terran_Marine] && e.maxUpgradeLevel[UP::Terran_Infantry_Weapons] == 0 &&
        !e.isUpgrading[UP::Terran_Infantry_Weapons]);
  CHECK(e.startLocationX == BWAPI::TilePositions::Unknown.x &&
        e.startLocationY == BWAPI::TilePositions::Unknown.y);
  CHECK(e.upgradeLevel[UP::Terran_Infantry_Weapons] == 0);
  CHECK(e.allUnitCount[UT::Terran_Marine] == 1 && e.completedUnitCount[UT::Terran_Marine] == 1);
  env.fx.game_frame = 1;
  CHECK(env.project());
  CHECK(env.data->players[1].upgradeLevel[UP::Terran_Infantry_Weapons] == 2);
  CHECK(env.data->players[1].upgradeLevel[UP::Terran_Vehicle_Plating] == 0);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  env.fx.game_frame = 2;
  CHECK(env.project());
  const auto& full = env.data->players[1];
  CHECK(full.minerals == 75 && full.gas == 20 && full.supplyUsed[1] == 10 && full.totalUnitScore == 50);
  CHECK(full.hasResearched[BWAPI::TechTypes::Enum::Stim_Packs] && full.isUnitAvailable[UT::Terran_Marine]);
  CHECK(full.upgradeLevel[UP::Terran_Vehicle_Plating] == 1 && full.deadUnitCount[UT::Terran_Marine] == 2);
  CHECK(full.startLocationX == BWAPI::TilePositions::Unknown.x);
}

void upgrades_techs_availability() {
  Env env;
  env.fx.players.rows = {player_row(0, 1)};
  Fixture::UpgradesRows::Row upgrade;
  upgrade.player = 0;
  upgrade.upgrade_type = BWAPI::UpgradeTypes::Enum::Terran_Infantry_Armor;
  upgrade.level = 2;
  upgrade.max_level = 3;
  upgrade.in_progress = 1;
  env.fx.upgrades.rows = {upgrade};
  Fixture::TechsRows::Row stim;
  stim.player = 0;
  stim.tech_type = BWAPI::TechTypes::Enum::Stim_Packs;
  stim.researched = 0;
  stim.available = 1;
  stim.in_progress = 1;
  Fixture::TechsRows::Row sweep;
  sweep.player = 0;
  sweep.tech_type = BWAPI::TechTypes::Enum::Scanner_Sweep;
  sweep.researched = 0;
  env.fx.techs.rows = {stim, sweep};
  Fixture::UnitAvailabilityRows::Row missile;
  missile.player = 0;
  missile.unit_type = UT::Terran_Nuclear_Missile;
  missile.available = 1;
  env.fx.unit_availability.rows = {missile};
  CHECK(env.project());
  const auto& p = env.data->players[0];
  CHECK(p.upgradeLevel[BWAPI::UpgradeTypes::Enum::Terran_Infantry_Armor] == 2);
  CHECK(p.maxUpgradeLevel[BWAPI::UpgradeTypes::Enum::Terran_Infantry_Armor] == 3);
  CHECK(p.isUpgrading[BWAPI::UpgradeTypes::Enum::Terran_Infantry_Armor]);
  CHECK(!p.hasResearched[BWAPI::TechTypes::Enum::Stim_Packs] && p.isResearching[BWAPI::TechTypes::Enum::Stim_Packs]);
  CHECK(p.isResearchAvailable[BWAPI::TechTypes::Enum::Stim_Packs]);
  CHECK(p.hasResearched[BWAPI::TechTypes::Enum::Scanner_Sweep]);
  CHECK(p.isUnitAvailable[UT::Terran_Nuclear_Missile]);
  CHECK(p.hasResearched[BWAPI::TechTypes::Enum::Nuclear_Strike]);
}

void game_scalars() {
  Env env;
  env.fx.game_frame = 4242;
  env.fx.flags = BWR_FRAME_FLAG_REPLAY;
  Fixture::GameRows::Row game;
  game.game_type = 15;
  game.multiplayer = 0;
  game.paused = 1;
  game.turn_frames_milli = 1000;
  game.frame_ms = 42;
  game.elapsed_seconds = 180;
  game.random_seed = 99;
  game.replay_frames = 5000;
  game.countdown_seconds = 7;
  set_text(game.map_file, "Python.scx");
  set_text(game.map_path, "maps\\Python.scx");
  env.fx.game.rows = {game};
  env.fx.net.rows = {own_depth(2)};
  Fixture::ViewportRows::Row viewport;
  viewport.x = 320;
  viewport.y = 640;
  env.fx.viewport.rows = {viewport};
  Fixture::StartLocationsRows::Row start;
  start.x = 10;
  start.y = 20;
  env.fx.start_locations.rows = {start, start};
  Fixture::ForcesRows::Row force;
  force.id = 2;
  set_text(force.name, "Team Two");
  env.fx.forces.rows = {force};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.isInGame && d.frameCount == 4242 && d.isReplay && d.isPaused);
  CHECK(d.gameType == BWAPI::GameTypes::Enum::None && !d.isMultiplayer);
  CHECK(!d.isBattleNet);
  CHECK(d.latency == BWAPI::Latency::SinglePlayer && d.latencyFrames == 3 && d.latencyTime == 126);
  CHECK(d.elapsedTime == 180 && d.randomSeed == 99 && d.replayFrameCount == 5000);
  CHECK(d.countdownTimer == 7);
  CHECK(std::string(d.mapFileName) == "Python.scx" && std::string(d.mapPathName) == "maps\\Python.scx");
  CHECK(std::string(d.mapHash) == "Error_map_cannot_be_opened");
  CHECK(d.screenX == 320 && d.screenY == 640);
  CHECK(d.startLocationCount == 2 && d.startLocations[1].y == 20);
  CHECK(d.forceCount == 5 && std::string(d.forces[2].name) == "Team Two" && d.forces[0].name[0] == 0 &&
        d.forces[1].name[0] == 0 && d.forces[4].name[0] == 0);
  CHECK(d.initialUnitCount == 0);
  CHECK(d.botAPM_selects == 0);
  CHECK(d.remainingLatencyFrames == 0);
  CHECK(d.nukeDotCount == 0);
  CHECK(d.mouseX == BWAPI::Positions::Unknown.x && d.mouseY == BWAPI::Positions::Unknown.y);
}

// getLatency follows isMultiplayer and isBattleNet as the bot reads them, also when the game's own mode is unknown.
void latency_follows_the_projected_mode() {
  Env env;
  env.fx.game.rows = {Fixture::GameRows::Row{}};
  CHECK(env.project());
  CHECK(!env.data->isMultiplayer && env.data->latency == BWAPI::Latency::SinglePlayer);
  env.fx.game.rows[0].multiplayer = 1;
  CHECK(env.project());
  CHECK(env.data->isMultiplayer && !env.data->isBattleNet && env.data->latency == BWAPI::Latency::LanLow);
}

// The map file's hash is taken over the scenario's, once a match.
void map_hash_of_the_map_file() {
  Env env;
  Fixture::GameRows::Row game;
  set_text(game.map_path, "maps\\Python.scx");
  set_text(game.map_sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
  set_text(game.scenario_sha1, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
  env.fx.game.rows = {game};
  CHECK(env.project());
  CHECK(std::string(env.data->mapHash) == "a9993e364706816aba3e25717850c26c9cd0d89d");
  set_text(env.fx.game.rows[0].map_sha1, "81fe8bfe87576c3ecb22426f8e57847382917acf");
  CHECK(env.project());
  CHECK(std::string(env.data->mapHash) == "a9993e364706816aba3e25717850c26c9cd0d89d");
  env.fx.match_id = 2;
  CHECK(env.project());
  CHECK(std::string(env.data->mapHash) == "81fe8bfe87576c3ecb22426f8e57847382917acf");
}

void remaining_latency_follows_sent_turns() {
  Env env;
  LARGE_INTEGER now;
  QueryPerformanceCounter(&now);
  Fixture::GameRows::Row game;
  game.turn_frames_milli = 1000;
  game.frame_ms = 42;
  game.turns_sent = 10;
  game.last_turn_qpc = static_cast<std::uint64_t>(now.QuadPart);
  env.fx.game_frame = 100;
  env.fx.game.rows = {game};
  env.fx.net.rows = {own_depth(2)};
  CHECK(env.project());
  CHECK(env.data->remainingLatencyFrames == 3);
  CHECK(env.data->remainingLatencyTime <= 126 && env.data->remainingLatencyTime > 126 - 60000);
  env.fx.game_frame = 102;
  CHECK(env.project());
  CHECK(env.data->remainingLatencyFrames == 1);
  env.fx.game_frame = 103;
  env.fx.game.rows[0].turns_sent = 11;
  CHECK(env.project());
  CHECK(env.data->remainingLatencyFrames == 3);
  env.fx.game.rows[0].turns_sent = 12;
  env.projection.project_latency(env.fx.build(), *env.data);
  CHECK(env.data->remainingLatencyFrames == 3);
}

void match_start_data_is_frozen() {
  Env env;
  namespace PT = BWAPI::PlayerTypes::Enum;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = participant(0, 1, PT::Player, 0b01);
  self.color = 3;
  self.force = 1;
  self.minerals = 50;
  set_text(self.name, "Self");
  auto foe = participant(1, 6, PT::Computer, 0b10);
  foe.color = 5;
  foe.force = 2;
  foe.minerals = 40;
  foe.start_x = 7;
  foe.start_y = 8;
  set_text(foe.name, "Foe");
  env.fx.players.rows = {self, foe};
  CHECK(env.project());
  CHECK(env.data->players[1].isEnemy[0] && !env.data->players[1].isAlly[0] && env.data->enemy == 1);
  CHECK(env.data->players[1].minerals == 0);

  env.fx.game_frame = 1;
  auto& later_self = env.fx.players.rows[0];
  later_self.allies = 0b11;
  later_self.minerals = 60;
  auto& later_foe = env.fx.players.rows[1];
  later_foe.allies = 0b11;
  later_foe.race = 1;
  later_foe.player_type = PT::Player;
  later_foe.color = 9;
  later_foe.force = 3;
  later_foe.start_x = 20;
  later_foe.left_game = 1;
  set_text(later_foe.name, "Renamed");
  CHECK(env.project());
  const auto& foe_data = env.data->players[1];
  CHECK(foe_data.race == 6 && foe_data.type == PT::Computer && foe_data.color == 5 && foe_data.force == 2 &&
        std::string(foe_data.name) == "Foe" && foe_data.isParticipating);
  CHECK(foe_data.startLocationX == BWAPI::TilePositions::Unknown.x);
  CHECK(env.data->players[0].isEnemy[1] && !env.data->players[0].isAlly[1] && env.data->players[1].isEnemy[0]);
  CHECK(env.data->enemy == 1);
  CHECK(env.data->players[0].minerals == 60 && foe_data.minerals == 40 && foe_data.leftGame);
  env.fx.players.rows[1].left_game = 0;
  CHECK(env.project());
  CHECK(env.data->players[1].leftGame);
  env.fx.match_id = 2;
  env.fx.game_frame = 0;
  CHECK(env.project());
  CHECK(env.data->players[1].type == PT::Player && env.data->players[1].race == 1 &&
        env.data->players[1].isAlly[0] && !env.data->players[1].leftGame);
}

void start_locations_follow_the_player_rules() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b001);
  self.start_x = -3;
  self.start_y = 2000;
  auto foe = participant(1, 1, BWAPI::PlayerTypes::Enum::Computer, 0b010);
  foe.start_x = 7;
  foe.start_y = 8;
  auto foe_without_start = participant(2, 1, BWAPI::PlayerTypes::Enum::Computer, 0b100);
  env.fx.players.rows = {self, foe, foe_without_start};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.players[0].startLocationX == -3 && d.players[0].startLocationY == 2000);
  CHECK(d.players[1].startLocationX == BWAPI::TilePositions::Unknown.x &&
        d.players[1].startLocationY == BWAPI::TilePositions::Unknown.y);
  CHECK(d.players[2].startLocationX == BWAPI::TilePositions::None.x &&
        d.players[2].startLocationY == BWAPI::TilePositions::None.y);
  CHECK(d.players[d.neutral].startLocationX == BWAPI::TilePositions::None.x &&
        d.players[d.neutral].startLocationY == BWAPI::TilePositions::None.y);
}

void a_random_enemy_keeps_the_race_of_the_match_start() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b001);
  self.lobby_race = 6;
  auto random = participant(1, 2, BWAPI::PlayerTypes::Enum::Computer, 0b010);
  random.lobby_race = 7;
  auto fixed = participant(2, 0, BWAPI::PlayerTypes::Enum::Computer, 0b100);
  fixed.lobby_race = 0;
  env.fx.players.rows = {self, random, fixed};
  CHECK(env.project());
  CHECK(env.data->players[0].race == 1);
  CHECK(env.data->players[1].race == BWAPI::Races::Unknown);
  CHECK(env.data->players[2].race == 0);
  env.fx.game_frame = 1;
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.data->players[1].race == BWAPI::Races::Unknown);
}

// Self against a Random computer, projected once for a client and once for an AI module, which reads the players as BWAPI.dll's PlayerImpl does.
struct ClientAndModule {
  Env client;
  Env module;

  ClientAndModule() {
    module.projection.set_module_view(true);
    for (Env* env : {&client, &module}) {
      env->fx.local_player = 0;
      env->fx.game_frame = 0;
      auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b01);
      self.lobby_race = 1;
      auto foe = participant(1, 2, BWAPI::PlayerTypes::Enum::Computer, 0b10);
      foe.lobby_race = 6;
      foe.start_x = 7;
      foe.start_y = 8;
      env->fx.players.rows = {self, foe};
      CHECK(env->project());
    }
  }

  template <typename Change>
  void next_frame(Change change) {
    for (Env* env : {&client, &module}) {
      ++env->fx.game_frame;
      change(*env);
      CHECK(env->project());
    }
  }
};

void a_module_sees_an_alliance_change_on_the_next_frame() {
  ClientAndModule match;
  CHECK(match.module.data->players[0].isEnemy[1] && match.client.data->players[0].isEnemy[1]);
  match.next_frame([](Env& env) {
    env.fx.players.rows[0].allies = 0b11;
    env.fx.players.rows[1].allies = 0b11;
  });
  const auto& module = *match.module.data;
  CHECK(module.players[0].isAlly[1] && !module.players[0].isEnemy[1] && module.players[1].isAlly[0]);
  const auto& client = *match.client.data;
  CHECK(client.players[0].isEnemy[1] && !client.players[0].isAlly[1] && client.players[1].isEnemy[0]);
}

// A match projected for a module, with a client too: the client's values go in, and the module's come back.
void the_player_view_trades_the_module_and_client_values() {
  ClientAndModule match;
  match.next_frame([](Env& env) {
    env.fx.players.rows[0].allies = 0b11;
    env.fx.players.rows[1].allies = 0b11;
  });
  auto& data = *match.module.data;
  match.module.projection.show_player_view(data, false);
  CHECK(data.players[0].isEnemy[1] && !data.players[0].isAlly[1]);
  CHECK(data.players[1].race == match.client.data->players[1].race);
  match.module.projection.show_player_view(data, true);
  CHECK(data.players[0].isAlly[1] && !data.players[0].isEnemy[1]);
}

void a_module_learns_a_random_enemy_race_from_its_unit() {
  ClientAndModule match;
  match.next_frame([](Env&) {});
  CHECK(match.module.data->players[1].race == BWAPI::Races::Unknown);
  match.next_frame([](Env& env) {
    env.fx.units.rows = {unit_row(1, UT::Protoss_Zealot, 1, 10, 10)};
    env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}};
  });
  CHECK(match.module.data->players[1].race == BWAPI::Races::Protoss);
  CHECK(match.client.data->players[1].race == BWAPI::Races::Unknown);
}

void a_module_sees_the_enemy_start_with_complete_map_information() {
  ClientAndModule match;
  CHECK(match.module.data->players[1].startLocationX == BWAPI::TilePositions::Unknown.x);
  match.next_frame([](Env& env) { env.data->flags[BWAPI::Flag::CompleteMapInformation] = true; });
  const auto& module = match.module.data->players[1];
  CHECK(module.startLocationX == 7 && module.startLocationY == 8 && module.race == BWAPI::Races::Protoss);
  const auto& client = match.client.data->players[1];
  CHECK(client.startLocationX == BWAPI::TilePositions::Unknown.x && client.race == BWAPI::Races::Unknown);
}

void a_module_sees_the_type_of_a_player_who_left() {
  ClientAndModule match;
  match.next_frame([](Env& env) {
    env.fx.players.rows[1].player_type = BWAPI::PlayerTypes::Enum::ComputerLeft;
    env.fx.players.rows[1].left_game = 1;
  });
  CHECK(match.module.data->players[1].type == BWAPI::PlayerTypes::Enum::ComputerLeft);
  CHECK(match.client.data->players[1].type == BWAPI::PlayerTypes::Enum::Computer);
  CHECK(match.module.data->players[1].leftGame && match.client.data->players[1].leftGame);
}

void map_settings_leave_out_the_observers_start_locations() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  Fixture::GameRows::Row game;
  game.game_type = BWAPI::GameTypes::Enum::Use_Map_Settings;
  env.fx.game.rows = {game};
  auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b001);
  auto observer = player_row(1, 1);
  observer.player_type = BWAPI::PlayerTypes::Enum::Computer;
  observer.participating = 0;
  auto offered = player_row(2, 1);
  offered.player_type = BWAPI::PlayerTypes::Enum::Computer;
  offered.participating = 0;
  env.fx.players.rows = {self, observer, offered};
  const auto start = [](std::uint8_t slot, std::uint8_t race, std::uint8_t owner) {
    Fixture::StartLocationsRows::Row row;
    row.x = slot;
    row.y = 1;
    row.slot = slot;
    row.player = slot < 3 ? slot : kNoPlayer;
    row.map_race = race;
    row.map_owner = owner;
    return row;
  };
  env.fx.start_locations.rows = {start(0, BWAPI::Races::Enum::Select, BWAPI::PlayerTypes::Enum::Player),
                                 start(1, 0, BWAPI::PlayerTypes::Enum::Computer),
                                 start(2, BWAPI::Races::Enum::Select, BWAPI::PlayerTypes::Enum::EitherPreferHuman),
                                 start(3, 2, BWAPI::PlayerTypes::Enum::Computer)};
  CHECK(env.project());
  CHECK(env.data->startLocationCount == 2);
  CHECK(env.data->startLocations[0].x == 0 && env.data->startLocations[1].x == 2);
}

void observer_start_locations_follow_the_player_of_the_slot() {
  Env env;
  env.fx.local_player = 4;
  env.fx.game_frame = 0;
  Fixture::GameRows::Row game;
  game.game_type = BWAPI::GameTypes::Enum::Use_Map_Settings;
  env.fx.game.rows = {game};
  auto observer = player_row(1, 1);
  observer.player_type = BWAPI::PlayerTypes::Enum::Computer;
  observer.participating = 0;
  auto self = participant(4, 1, BWAPI::PlayerTypes::Enum::Player, 0b10000);
  env.fx.players.rows = {observer, self};
  const auto start = [](std::uint8_t slot, std::uint8_t player, std::uint8_t race, std::uint8_t owner) {
    Fixture::StartLocationsRows::Row row;
    row.x = slot;
    row.y = 1;
    row.slot = slot;
    row.player = player;
    row.map_race = race;
    row.map_owner = owner;
    return row;
  };
  env.fx.start_locations.rows = {
      start(0, 4, 0, BWAPI::PlayerTypes::Enum::Computer),
      start(1, 1, 0, BWAPI::PlayerTypes::Enum::Computer),
      start(2, kNoPlayer, 0, BWAPI::PlayerTypes::Enum::Computer),
      start(3, 1, BWAPI::Races::Enum::Select, BWAPI::PlayerTypes::Enum::Player)};
  CHECK(env.project());
  CHECK(env.data->startLocationCount == 2);
  CHECK(env.data->startLocations[0].x == 0 && env.data->startLocations[1].x == 3);
}

// Without a map file, the hash is that of the scenario.chk the game read from its archive.
void map_hash_of_the_scenario_inside_the_game() {
  Env env;
  Fixture::GameRows::Row game;
  set_text(game.map_path, "maps\\Python.scx");
  set_text(game.scenario_sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
  env.fx.game.rows = {game};
  CHECK(env.project());
  CHECK(std::string(env.data->mapHash) == "a9993e364706816aba3e25717850c26c9cd0d89d");
}

void the_neutral_player_has_its_race_and_color() {
  Env env;
  env.fx.players.rows = {player_row(0, 1)};
  Fixture::GameRows::Row game;
  game.neutral_race = 4;
  game.neutral_color = 51;
  env.fx.game.rows = {game};
  CHECK(env.project());
  const auto& neutral = env.data->players[env.data->neutral];
  CHECK(neutral.race == 4 && neutral.color == 51);
}

void dead_and_killed_totals() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  auto self = participant(0, 1, BWAPI::PlayerTypes::Enum::Player, 0b01);
  self.units_lost = 5;
  self.buildings_lost = 2;
  self.factories_lost = 1;
  self.units_killed = 7;
  self.buildings_razed = 3;
  self.factories_razed = 4;
  auto foe = participant(1, 1, BWAPI::PlayerTypes::Enum::Computer, 0b10);
  foe.units_lost = 9;
  foe.buildings_lost = 1;
  env.fx.players.rows = {self, foe};
  CHECK(env.project());
  const auto& p = env.data->players[0];
  CHECK(p.deadUnitCount[UT::AllUnits] == 7 && p.deadUnitCount[UT::Men] == 5 &&
        p.deadUnitCount[UT::Buildings] == 2 && p.deadUnitCount[UT::Factories] == 1);
  CHECK(p.killedUnitCount[UT::AllUnits] == 10 && p.killedUnitCount[UT::Men] == 7 &&
        p.killedUnitCount[UT::Buildings] == 3 && p.killedUnitCount[UT::Factories] == 4);
  const auto& e = env.data->players[1];
  CHECK(e.deadUnitCount[UT::AllUnits] == 0 && e.deadUnitCount[UT::Men] == 0);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  env.fx.game_frame = 1;
  CHECK(env.project());
  CHECK(env.data->players[1].deadUnitCount[UT::AllUnits] == 10 && env.data->players[1].deadUnitCount[UT::Men] == 9 &&
        env.data->players[1].killedUnitCount[UT::AllUnits] == 0);
}

void forces_are_the_four_teams_then_the_neutral_force() {
  Env env;
  auto team_one = player_row(0, 1);
  team_one.force = 1;
  auto no_team = player_row(1, 1);
  no_team.force = 0;
  auto team_four = player_row(2, 1);
  team_four.force = 4;
  auto team_five = player_row(3, 1);
  team_five.force = 5;
  env.fx.players.rows = {team_one, no_team, team_four, team_five};
  for (int team = 1; team <= 4; ++team) {
    Fixture::ForcesRows::Row force;
    force.id = static_cast<std::uint8_t>(team);
    set_text(force.name, ("Force " + std::to_string(team)).c_str());
    env.fx.forces.rows.push_back(force);
  }
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.forceCount == 5);
  CHECK(d.players[0].force == 1 && d.players[1].force == 4 && d.players[2].force == 0 && d.players[3].force == 4 &&
        d.players[d.neutral].force == 4);
  CHECK(std::string(d.forces[1].name) == "Force 1" && std::string(d.forces[3].name) == "Force 3" &&
        std::string(d.forces[0].name) == "Force 4" && d.forces[4].name[0] == 0);
}

void game_type_and_replay_frame_count() {
  Fixture::GameRows::Row game;
  game.game_type = 15;
  game.replay_frames = 5000;
  Env live;
  live.fx.game.rows = {game};
  live.fx.game_frame = 0;
  CHECK(live.project());
  CHECK(live.data->gameType == 15 && live.data->replayFrameCount == 5000);
  live.fx.game_frame = 100;
  CHECK(live.project());
  CHECK(live.data->replayFrameCount == 120);
  Env replay;
  replay.fx.flags = BWR_FRAME_FLAG_REPLAY;
  replay.fx.game.rows = {game};
  replay.fx.game_frame = 100;
  CHECK(replay.project());
  CHECK(replay.data->gameType == BWAPI::GameTypes::Enum::None && replay.data->replayFrameCount == 5000);
}

void a_match_left_from_the_client_ends_on_the_next_frame_count() {
  Fixture::GameRows::Row game;
  game.turn_frames_milli = 1000;
  game.turns_sent = 10;
  game.replay_frames = 5000;
  Env live;
  live.fx.game.rows = {game};
  live.fx.net.rows = {own_depth(2)};
  live.fx.game_frame = 100;
  CHECK(live.project());
  live.projection.advance_frame_count(*live.data);
  CHECK(live.data->frameCount == 101 && live.data->replayFrameCount == 121);
  CHECK(live.data->remainingLatencyFrames == 2);

  Env paused;
  game.paused = 1;
  paused.fx.game.rows = {game};
  paused.fx.game_frame = 100;
  CHECK(paused.project());
  paused.projection.advance_frame_count(*paused.data);
  CHECK(paused.data->frameCount == 100 && paused.data->replayFrameCount == 120);

  Env replay;
  game.paused = 0;
  replay.fx.flags = BWR_FRAME_FLAG_REPLAY;
  replay.fx.game.rows = {game};
  replay.fx.game_frame = 100;
  CHECK(replay.project());
  replay.projection.advance_frame_count(*replay.data);
  CHECK(replay.data->frameCount == 101 && replay.data->replayFrameCount == 5000);
}

void map_path_is_relative_to_the_game_folder() {
  wchar_t module[MAX_PATH];
  CHECK(GetModuleFileNameW(nullptr, module, MAX_PATH) != 0);
  const std::string folder = std::filesystem::path(module).parent_path().u8string() + "\\";
  Env below;
  Fixture::GameRows::Row game;
  set_text(game.map_path, (folder + "maps\\Python.scx").c_str());
  below.fx.game.rows = {game};
  CHECK(below.project());
  CHECK(std::string(below.data->mapPathName) == "maps\\Python.scx");
  Env elsewhere;
  set_text(game.map_path, "C:\\Elsewhere\\maps\\Python.scx");
  elsewhere.fx.game.rows = {game};
  CHECK(elsewhere.project());
  CHECK(std::string(elsewhere.data->mapPathName) == "C:\\Elsewhere\\maps\\Python.scx");
}

void screen_and_selection_need_user_input() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1)};
  env.fx.units.rows = {unit_row(1, UT::Terran_SCV, 0, 10, 10)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}};
  env.fx.selection.rows.resize(1);
  env.fx.selection.rows[0].unit = unit_id(1);
  Fixture::ViewportRows::Row viewport;
  viewport.x = 320;
  viewport.y = 640;
  env.fx.viewport.rows = {viewport};
  CHECK(env.project());
  CHECK(env.data->screenX == BWAPI::Positions::Unknown.x && env.data->screenY == BWAPI::Positions::Unknown.y);
  CHECK(env.sample.screen_x == 320 && env.sample.screen_y == 640);
  CHECK(env.data->selectedUnitCount == 0);
  env.data->flags[BWAPI::Flag::UserInput] = true;
  CHECK(env.project());
  CHECK(env.data->screenX == 320 && env.data->screenY == 640);
  CHECK(env.data->selectedUnitCount == 1);
}

void neutral_type_units_are_accessible_on_the_first_frame() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 1), player_row(1, 0)};
  env.fx.units.rows = {unit_row(1, UT::Critter_Rhynadon, 1, 10, 10), unit_row(2, UT::Terran_SCV, 1, 20, 20)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b10}, {unit_id(2), 20, 20, 0b10}};
  CHECK(env.project());
  CHECK(env.sample.units[0].accessible && !env.sample.units[1].accessible);
  CHECK(env.project());
  CHECK(!env.sample.units[0].accessible);
}

void the_match_ends_when_its_result_is_decided() {
  Env env;
  env.fx.local_player = 0;
  auto self = player_row(0, 0);
  auto foe = player_row(1, 1);
  self.victory = foe.victory = 0;
  env.fx.players.rows = {self, foe};
  CHECK(env.project());
  CHECK(!env.projection.match_outcome(env.fx.build()).decided);
  env.fx.players.rows[1].victory = 3;
  CHECK(!env.projection.match_outcome(env.fx.build()).decided);
  env.fx.players.rows[0].victory = 2;
  auto outcome = env.projection.match_outcome(env.fx.build());
  CHECK(outcome.decided && !outcome.win);
  env.fx.players.rows[0].victory = 3;
  outcome = env.projection.match_outcome(env.fx.build());
  CHECK(outcome.decided && outcome.win);

  // Without a local player every one of the eight playable slots must be decided or left: an empty one never is.
  Env replay;
  replay.fx.flags = BWR_FRAME_FLAG_REPLAY;
  for (int slot = 0; slot < 12; ++slot) {
    auto row = player_row(slot, slot < 2 ? slot : 6);
    row.victory = 0;
    row.left_game = 0;
    replay.fx.slot_players.rows.push_back(row);
  }
  replay.fx.players.rows = {replay.fx.slot_players.rows[0], replay.fx.slot_players.rows[1]};
  CHECK(replay.project());
  replay.fx.slot_players.rows[0].victory = 3;
  replay.fx.slot_players.rows[1].left_game = 1;
  CHECK(!replay.projection.match_outcome(replay.fx.build()).decided);
  for (int slot = 2; slot < 7; ++slot) replay.fx.slot_players.rows[slot].victory = 2;
  CHECK(!replay.projection.match_outcome(replay.fx.build()).decided);
  replay.fx.slot_players.rows[7].left_game = 1;
  outcome = replay.projection.match_outcome(replay.fx.build());
  CHECK(outcome.decided && !outcome.win);

  Env observer;
  observer.fx.local_player = 9;
  observer.fx.slot_players.rows = replay.fx.slot_players.rows;
  observer.fx.players.rows = replay.fx.players.rows;
  CHECK(observer.project());
  CHECK(observer.projection.match_outcome(observer.fx.build()).decided);
  observer.fx.slot_players.rows[4].victory = 0;
  CHECK(!observer.projection.match_outcome(observer.fx.build()).decided);
}

void the_ending_round_keeps_the_last_players_and_units() {
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 100;
  auto self = player_row(0, 0);
  self.victory = 0;
  self.minerals = 50;
  env.fx.players.rows = {self};
  env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}};
  CHECK(env.project());
  const int marine = env.sample.units[0].id;
  CHECK(env.data->frameCount == 100 && !env.data->flags[BWAPI::Flag::CompleteMapInformation]);
  for (const int id : env.data->unitArray) CHECK(id == -1);

  env.fx.game_frame = 101;
  env.fx.players.rows[0].victory = 3;
  env.fx.players.rows[0].minerals = 999;
  env.fx.units.rows.clear();
  env.projection.project_match_end(env.fx.build(), *env.data);
  CHECK(env.data->frameCount == 101 && env.data->isInGame);
  CHECK(env.data->flags[BWAPI::Flag::CompleteMapInformation]);
  CHECK(env.data->players[0].isVictorious && !env.data->players[0].isDefeated);
  CHECK(env.data->players[0].minerals == 50);
  CHECK(env.data->units[marine].exists && env.data->units[marine].type == UT::Terran_Marine);
  int found = 0;
  for (const int id : env.data->unitArray) found += id == marine;
  CHECK(found == 1);
}

// PlayerImpl::updateData: all five scores of an enemy read 0 outside a replay and CompleteMapInformation; an own or allied player's are the game's.
void the_five_scores_are_hidden_for_an_enemy_only() {
  namespace PT = BWAPI::PlayerTypes::Enum;
  const auto scored = [](int id, int type, int allies, int base) {
    auto row = participant(id, 1, type, allies);
    row.unit_score = base + 1;
    row.kill_score = base + 2;
    row.building_score = base + 3;
    row.razing_score = base + 4;
    row.custom_score = base + 5;
    return row;
  };
  const auto shows = [](const BWAPI::PlayerData& player, int base) {
    return player.totalUnitScore == base + 1 && player.totalKillScore == base + 2 &&
           player.totalBuildingScore == base + 3 && player.totalRazingScore == base + 4 && player.customScore == base + 5;
  };
  const auto hides = [](const BWAPI::PlayerData& player) {
    return player.totalUnitScore == 0 && player.totalKillScore == 0 && player.totalBuildingScore == 0 &&
           player.totalRazingScore == 0 && player.customScore == 0;
  };
  Env env;
  env.fx.local_player = 0;
  env.fx.game_frame = 0;
  env.fx.players.rows = {scored(0, PT::Player, 0b101, 10), scored(1, PT::Computer, 0b010, 20),
                         scored(2, PT::Player, 0b101, 30)};
  CHECK(env.project());
  CHECK(shows(env.data->players[0], 10) && hides(env.data->players[1]) && shows(env.data->players[2], 30));
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  env.fx.game_frame = 1;
  CHECK(env.project());
  CHECK(shows(env.data->players[1], 20));

  Env replay;
  replay.fx.flags = BWR_FRAME_FLAG_REPLAY;
  replay.fx.game_frame = 0;
  replay.fx.players.rows = {scored(0, PT::Player, 0b001, 10), scored(1, PT::Computer, 0b010, 20)};
  CHECK(replay.project());
  CHECK(replay.data->self == -1);
  CHECK(shows(replay.data->players[0], 10) && shows(replay.data->players[1], 20));
}

// A replay has no local player, so no player is hidden as its enemy: every player shows what the game holds, and players of other alliances are enemies of each other.
void a_replay_shows_every_player_its_values() {
  namespace PT = BWAPI::PlayerTypes::Enum;
  Env env;
  env.fx.flags = BWR_FRAME_FLAG_REPLAY;
  env.fx.game_frame = 0;
  auto first = participant(0, 1, PT::Player, 0b01);
  first.minerals = 50;
  first.start_x = 4;
  first.start_y = 5;
  auto second = participant(1, 2, PT::Player, 0b10);
  second.minerals = 70;
  second.supply_used_protoss = 12;
  second.start_x = 20;
  second.start_y = 21;
  env.fx.players.rows = {first, second};
  env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10), unit_row(2, UT::Protoss_Zealot, 1, 20, 20)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1}, {unit_id(2), 20, 20, 0b1}};
  CHECK(env.project());
  const auto& data = *env.data;
  CHECK(data.self == -1 && data.enemy == -1 && data.isReplay);
  CHECK(data.players[0].minerals == 50 && data.players[1].minerals == 70 && data.players[1].supplyUsed[2] == 12);
  CHECK(data.players[0].startLocationX == 4 && data.players[1].startLocationX == 20);
  CHECK(data.players[0].isEnemy[1] && data.players[1].isEnemy[0]);
  CHECK(env.sample.units.size() == 2);
  for (const auto& source : env.sample.units) CHECK(env.unit(source.id).exists && env.unit(source.id).isCompleted);
}

}

int main() {
  player_values();
  a_long_name_is_cut_between_characters();
  only_the_playable_slots_have_a_victory_state();
  player_ids_follow_the_start_set();
  ids_stay_dense_when_the_game_slots_have_gaps();
  one_versus_one_skips_empty_slots();
  slot_players_fill_the_module_channel();
  enemy_is_the_last_unallied_opponent();
  enemy_none_when_all_allied();
  participation_is_decided_on_frame_zero();
  participation_without_frame_zero();
  unknown_self_in_replay();
  unit_counts();
  enemy_data_is_hidden();
  upgrades_techs_availability();
  game_scalars();
  remaining_latency_follows_sent_turns();
  map_hash_of_the_map_file();
  latency_follows_the_projected_mode();
  match_start_data_is_frozen();
  start_locations_follow_the_player_rules();
  a_random_enemy_keeps_the_race_of_the_match_start();
  a_module_sees_an_alliance_change_on_the_next_frame();
  the_player_view_trades_the_module_and_client_values();
  a_module_learns_a_random_enemy_race_from_its_unit();
  a_module_sees_the_enemy_start_with_complete_map_information();
  a_module_sees_the_type_of_a_player_who_left();
  map_settings_leave_out_the_observers_start_locations();
  observer_start_locations_follow_the_player_of_the_slot();
  map_hash_of_the_scenario_inside_the_game();
  the_neutral_player_has_its_race_and_color();
  dead_and_killed_totals();
  forces_are_the_four_teams_then_the_neutral_force();
  game_type_and_replay_frame_count();
  a_match_left_from_the_client_ends_on_the_next_frame_count();
  map_path_is_relative_to_the_game_folder();
  screen_and_selection_need_user_input();
  neutral_type_units_are_accessible_on_the_first_frame();
  the_match_ends_when_its_result_is_decided();
  the_ending_round_keeps_the_last_players_and_units();
  the_five_scores_are_hidden_for_an_enemy_only();
  a_replay_shows_every_player_its_values();
  return finish();
}
