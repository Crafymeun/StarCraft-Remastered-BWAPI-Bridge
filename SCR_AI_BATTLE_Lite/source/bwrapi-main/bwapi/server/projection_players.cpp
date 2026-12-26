#include "projection.h"
#include "bwapi_rules.h"

#include <BWAPI/Flag.h>
#include <BWAPI/PlayerType.h>
#include <BWAPI/Race.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/Position.h>

#include <algorithm>
#include <array>
#include <cstring>
#include <limits>

namespace BWRAPI::Bwapi44 {

namespace {

void keep_match_start(MatchStartPlayer& to, const BWAPI::PlayerData& from) {
  std::copy(std::begin(from.name), std::end(from.name), std::begin(to.name));
  std::copy(std::begin(from.isAlly), std::end(from.isAlly), std::begin(to.is_ally));
  std::copy(std::begin(from.isEnemy), std::end(from.isEnemy), std::begin(to.is_enemy));
  to.race = from.race;
  to.type = from.type;
  to.force = from.force;
  to.color = from.color;
  to.is_neutral = from.isNeutral;
  to.is_participating = from.isParticipating;
  to.start_x = from.startLocationX;
  to.start_y = from.startLocationY;
}

void show_match_start(BWAPI::PlayerData& to, const MatchStartPlayer& from) {
  std::copy(std::begin(from.name), std::end(from.name), std::begin(to.name));
  std::copy(std::begin(from.is_ally), std::end(from.is_ally), std::begin(to.isAlly));
  std::copy(std::begin(from.is_enemy), std::end(from.is_enemy), std::begin(to.isEnemy));
  to.race = from.race;
  to.type = from.type;
  to.force = from.force;
  to.color = from.color;
  to.isNeutral = from.is_neutral;
  to.isParticipating = from.is_participating;
  to.startLocationX = from.start_x;
  to.startLocationY = from.start_y;
}

// The player a table row belongs to, null for a slot the table is not written for, and what of it a client is kept from.
struct PlayerTarget {
  BWAPI::PlayerData* player = nullptr;
  bool enemy = false;
  bool hidden = false;
  std::uint64_t upgrade_users = 0;
};

template <typename Value>
void take(int& cell, Value value) {
  if (known(value)) cell = clamp_i64<int>(value);
}

void take_supply_total(int& cell, std::uint32_t provided, std::uint32_t max) {
  if (known(provided) && known(max)) take(cell, std::min(provided, max));
}

void write_row_values(BWAPI::PlayerData& player, const BwrPlayers& players, std::size_t row) {
  if (known(players.race[row])) player.race = players.race[row];
  if (known(players.player_type[row])) player.type = players.player_type[row];
  if (known(players.color[row])) player.color = players.color[row];
  take(player.minerals, players.minerals[row]);
  take(player.gas, players.gas[row]);
  take(player.supplyUsed[0], players.supply_used_zerg[row]);
  take(player.supplyUsed[1], players.supply_used_terran[row]);
  take(player.supplyUsed[2], players.supply_used_protoss[row]);
  take_supply_total(player.supplyTotal[0], players.supply_provided_zerg[row], players.supply_max_zerg[row]);
  take_supply_total(player.supplyTotal[1], players.supply_provided_terran[row], players.supply_max_terran[row]);
  take_supply_total(player.supplyTotal[2], players.supply_provided_protoss[row], players.supply_max_protoss[row]);
  take(player.gatheredMinerals, players.gathered_minerals[row]);
  take(player.gatheredGas, players.gathered_gas[row]);
  take(player.totalUnitScore, players.unit_score[row]);
  take(player.totalKillScore, players.kill_score[row]);
  take(player.totalBuildingScore, players.building_score[row]);
  take(player.totalRazingScore, players.razing_score[row]);
  take(player.customScore, players.custom_score[row]);
  take(player.repairedMinerals, players.repaired_minerals[row]);
  take(player.repairedGas, players.repaired_gas[row]);
  take(player.refundedMinerals, players.refunded_minerals[row]);
  take(player.refundedGas, players.refunded_gas[row]);
  const BwrText& name = players.name[row];
  if (name.length != 0) {
    std::fill(std::begin(player.name), std::end(player.name), '\0');
    copy_ansi(player.name, sizeof(player.name), std::string_view(players.text + name.offset, name.length));
  }
}

int force_of_team_value(int team) { return team >= 1 && team <= kTeamCount ? force_of_team(team) : kNeutralForce; }

// What each player lost and killed: per unit type from the counts table, and the totals of the players table.
template <typename Target>
void write_unit_counts(const BwrUnitCounts* counts, const BwrPlayers* players, const Target& target) {
  namespace UT = BWAPI::UnitTypes::Enum;
  if (counts != nullptr) {
    for (std::size_t row = 0; row < counts->rows; ++row) {
      const PlayerTarget owner = target(counts->player[row]);
      const std::uint16_t type = counts->unit_type[row];
      if (owner.player == nullptr || owner.enemy || type >= UT::MAX) continue;
      const auto count = [](int& cell, std::uint32_t value) {
        if (known(value)) cell = static_cast<int>(std::min<std::uint32_t>(value, INT32_MAX));
      };
      count(owner.player->killedUnitCount[type], counts->killed[row]);
      count(owner.player->deadUnitCount[type], counts->dead[row]);
    }
  }
  if (players == nullptr) return;
  const auto totals = [](int* cells, std::int32_t units, std::int32_t buildings, std::int32_t factories) {
    take(cells[UT::Men], units);
    take(cells[UT::Buildings], buildings);
    take(cells[UT::Factories], factories);
    if (known(units) && known(buildings)) cells[UT::AllUnits] = units + buildings;
  };
  for (std::size_t row = 0; row < players->rows; ++row) {
    const PlayerTarget owner = target(players->id[row]);
    if (owner.player == nullptr || owner.enemy) continue;
    totals(owner.player->deadUnitCount, players->units_lost[row], players->buildings_lost[row], players->factories_lost[row]);
    totals(owner.player->killedUnitCount, players->units_killed[row], players->buildings_razed[row], players->factories_razed[row]);
  }
}

// Nuclear Strike follows the production permission of the missile (PlayerImpl::update).
template <typename Target>
void write_unit_availability(const BwrUnitAvailability* availability, const Target& target) {
  if (availability == nullptr) return;
  for (std::size_t row = 0; row < availability->rows; ++row) {
    const PlayerTarget owner = target(availability->player[row]);
    const std::uint16_t type = availability->unit_type[row];
    if (owner.player == nullptr || owner.hidden || type >= BWAPI::UnitTypes::Enum::MAX || availability->available[row] > 1) continue;
    owner.player->isUnitAvailable[type] = availability->available[row] == 1;
    if (type == BWAPI::UnitTypes::Enum::Terran_Nuclear_Missile)
      owner.player->hasResearched[BWAPI::TechTypes::Enum::Nuclear_Strike] = availability->available[row] == 1;
  }
}

template <typename Target>
void write_upgrades(const BwrUpgrades* upgrades, const Target& target) {
  if (upgrades == nullptr) return;
  for (std::size_t row = 0; row < upgrades->rows; ++row) {
    const PlayerTarget owner = target(upgrades->player[row]);
    const std::uint16_t type = upgrades->upgrade_type[row];
    if (owner.player == nullptr || type >= BWAPI::UpgradeTypes::Enum::MAX) continue;
    BWAPI::PlayerData& player = *owner.player;
    if (owner.hidden) {
      if (owner.enemy && type < BWAPI::UpgradeTypes::Enum::None && (owner.upgrade_users >> type & 1) != 0 && known(upgrades->level[row]))
        player.upgradeLevel[type] = upgrades->level[row];
      continue;
    }
    if (known(upgrades->level[row])) player.upgradeLevel[type] = upgrades->level[row];
    if (known(upgrades->max_level[row])) player.maxUpgradeLevel[type] = upgrades->max_level[row];
    if (upgrades->in_progress[row] <= 1) player.isUpgrading[type] = upgrades->in_progress[row] == 1;
  }
}

template <typename Target>
void write_techs(const BwrTechs* techs, const Target& target) {
  if (techs == nullptr) return;
  for (std::size_t row = 0; row < techs->rows; ++row) {
    const PlayerTarget owner = target(techs->player[row]);
    const std::uint16_t type = techs->tech_type[row];
    if (owner.player == nullptr || owner.hidden || type >= BWAPI::TechTypes::Enum::MAX) continue;
    BWAPI::PlayerData& player = *owner.player;
    if (techs->researched[row] <= 1)
      player.hasResearched[type] = bwapi_tech_requires_no_research(type) || techs->researched[row] == 1;
    if (techs->in_progress[row] <= 1) player.isResearching[type] = techs->in_progress[row] == 1;
    if (techs->available[row] <= 1) player.isResearchAvailable[type] = techs->available[row] == 1;
  }
}

}

// What one frame says of each slot, before the slots have player IDs.
struct GameDataProjection::PlayerSlots {
  std::array<bool, kMaxPlayers> present{};
  std::array<int, kPlayablePlayerCount> type;
  std::array<std::uint16_t, kPlayablePlayerCount> alliance{};
  std::array<bool, kPlayablePlayerCount> alliance_known{};
  std::array<std::uint16_t, kPlayablePlayerCount> victory{};
  std::array<std::uint8_t, kPlayablePlayerCount> start_participation;
  std::array<bool, kMaxPlayers> has_start{};
  std::array<bool, kPlayablePlayerCount> participating{};
  // The local player's slot, -1 in a replay and while the slot is not one of the players.
  int self = -1;

  PlayerSlots() {
    type.fill(-1);
    start_participation.fill(std::numeric_limits<std::uint8_t>::max());
  }
  // Neither side neutral or observer.
  bool enemies(std::size_t slot, std::size_t other) const {
    return participating[slot] && participating[other] && alliance_known[slot] &&
           (alliance[slot] >> other & 1) == 0;
  }
};

// The players an enemy's information is kept from.
struct GameDataProjection::PlayerHiding {
  std::array<bool, kMaxPlayers> enemy{};
  std::array<bool, kMaxPlayers> hidden{};
};

// A Random player's race is unknown until seen: players without an enemy view count as seen, and an enemy once a discovered unit has a known race. A client keeps the race known at match start; an AI module sees it once seen.
void GameDataProjection::project_player_races(const BwrFrame& frame, BWAPI::GameData& data) {
  const BwrPlayers* players = frame.players;
  if (players == nullptr) return;
  const bool complete_map = data.flags[BWAPI::Flag::CompleteMapInformation];
  for (std::size_t row = 0; row < players->rows; ++row) {
    const int slot = players->id[row];
    const int id = player_ids_.listed(slot);
    if (id < 0 || slot >= static_cast<int>(kPlayablePlayerCount)) continue;
    if (complete_map || !enemy_of_self_[id]) race_seen_[id] = true;
    if (race_seen_[id] || !known(players->lobby_race[row])) continue;
    const std::uint8_t chosen = players->lobby_race[row];
    if (chosen == BWAPI::Races::Zerg || chosen == BWAPI::Races::Terran || chosen == BWAPI::Races::Protoss) continue;
    for (std::size_t held = 0; held < accessible_ids_.size() && !race_seen_[id]; ++held) {
      const BWAPI::UnitData& seen = data.units[accessible_ids_[held]];
      race_seen_[id] = seen.exists && seen.player == id &&
                       BWAPI::UnitType(seen.type).getRace() != BWAPI::Races::Unknown;
    }
    if (!race_seen_[id]) data.players[id].race = BWAPI::Races::Unknown;
  }
  if (!players_frozen_ || races_frozen_) return;
  for (std::size_t slot = 0; slot < kMaxPlayers; ++slot) {
    const int id = player_ids_.listed(static_cast<int>(slot));
    if (id >= 0) match_start_players_[id].race = data.players[id].race;
  }
  races_frozen_ = true;
}

void GameDataProjection::project_players(const BwrFrame& frame, const FrameSample& sample,
                                         BWAPI::GameData& data) {
  const BwrPlayers* players = frame.players;
  PlayerSlots slots = read_player_slots(players);
  self_slot_ = -1;
  number_players(slots, players, data);
  write_player_rows(players, data, slots);
  write_neutral_player(frame, data);
  decide_participation(frame, slots, data);
  write_alliances(slots, data);
  identify_self(sample, slots, data);
  pick_enemy(sample, slots, data);
  const PlayerHiding hiding = hide_enemy_information(slots, data);
  freeze_match_start(players, sample, slots, data);
  const auto target = [&](std::uint8_t slot) {
    const int id = player_ids_.listed(slot);
    if (id < 0) return PlayerTarget{};
    return PlayerTarget{&data.players[id], hiding.enemy[id], hiding.hidden[id], upgrade_users_[id]};
  };
  write_unit_counts(frame.unit_counts, players, target);
  write_unit_availability(frame.unit_availability, target);
  write_upgrades(frame.upgrades, target);
  write_techs(frame.techs, target);
}

GameDataProjection::PlayerSlots GameDataProjection::read_player_slots(const BwrPlayers* players) {
  PlayerSlots slots;
  if (players == nullptr) return slots;
  for (std::size_t row = 0; row < players->rows; ++row) {
    const int slot = players->id[row];
    if (slot >= static_cast<int>(kMaxPlayers)) continue;
    slots.present[slot] = true;
    if (slot >= static_cast<int>(kPlayablePlayerCount)) continue;
    if (known(players->player_type[row])) slots.type[slot] = players->player_type[row];
    slots.alliance_known[slot] = known(players->allies[row]);
    slots.alliance[slot] = slots.alliance_known[slot] ? players->allies[row] : 0;
    slots.victory[slot] = known(players->allied_victory[row]) ? players->allied_victory[row] : 0;
    slots.start_participation[slot] = players->participating[row];
  }
  return slots;
}

// onGameStart numbers the playable slots set and below Closed, then neutral; a slot that left since, or of unknown type, keeps its place.
void GameDataProjection::number_players(const PlayerSlots& slots, const BwrPlayers* players,
                                        BWAPI::GameData& data) {
  if (!player_ids_.known() && players != nullptr && players->rows != 0) {
    std::array<bool, kPlayablePlayerCount> listed{};
    for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot) {
      const int type = slots.type[slot];
      listed[slot] = slots.present[slot] &&
                     (type < 0 ||
                      (type > BWAPI::PlayerTypes::Enum::None && type < BWAPI::PlayerTypes::Enum::Closed) ||
                      type == BWAPI::PlayerTypes::Enum::PlayerLeft ||
                      type == BWAPI::PlayerTypes::Enum::ComputerLeft);
    }
    player_ids_.assign(listed);
  }
  data.playerCount = player_ids_.count();
}

void GameDataProjection::write_player_rows(const BwrPlayers* players, BWAPI::GameData& data, PlayerSlots& slots) {
  if (players == nullptr) return;
  for (std::size_t row = 0; row < players->rows; ++row) {
    const int slot = players->id[row];
    const int id = player_ids_.listed(slot);
    if (id < 0) continue;
    auto& player = data.players[id];
    player.force = -1;
    write_row_values(player, *players, row);
    // GameImpl::onGameStart gives a player of no team 1 to 4 the neutral force.
    if (known(players->force[row])) player.force = force_of_team_value(players->force[row]);
    if (known(players->start_x[row]) && known(players->start_y[row])) {
      player.startLocationX = players->start_x[row];
      player.startLocationY = players->start_y[row];
      slots.has_start[id] = true;
    }
    const bool playable = slot < static_cast<int>(kPlayablePlayerCount);
    if (known(players->victory[row])) {
      const int state = players->victory[row];
      player.isVictorious = playable && is_victorious_state(state);
      player.isDefeated = playable && is_defeated_state(state);
    }
    if (playable) {
      left_game_[slot] = left_game_[slot] || players->left_game[row] == 1;
      player.leftGame = left_game_[slot];
    }
  }
}

// Neutral is named "Neutral"; its race and color are the game's entries for player 11, with no start location.
void GameDataProjection::write_neutral_player(const BwrFrame& frame, BWAPI::GameData& data) {
  data.neutral = player_ids_.listed(static_cast<int>(kNeutralPlayerId));
  if (data.neutral < 0) return;
  auto& neutral = data.players[data.neutral];
  static constexpr char kNeutralName[] = "Neutral";
  std::fill(std::begin(neutral.name), std::end(neutral.name), '\0');
  std::copy(std::begin(kNeutralName), std::end(kNeutralName), neutral.name);
  neutral.type = BWAPI::PlayerTypes::Enum::Neutral;
  neutral.isNeutral = true;
  neutral.force = kNeutralForce;
  if (frame.game != nullptr && frame.game->rows > 0) {
    if (known(frame.game->neutral_race[0])) neutral.race = frame.game->neutral_race[0];
    if (known(frame.game->neutral_color[0])) neutral.color = frame.game->neutral_color[0];
  }
}

// Decided once per match: a playable slot that owns a unit or that a trigger can give units to (read on frame 0), else one that has owned or lost a unit.
void GameDataProjection::decide_participation(const BwrFrame& frame, PlayerSlots& slots, BWAPI::GameData& data) {
  const BwrPlayers* players = frame.players;
  if (!players_frozen_ && !participation_known_ && players != nullptr && players->rows != 0 &&
      frame.game_frame == 0) {
    bool all_known = true;
    for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot)
      if (slots.present[slot] && !known(slots.start_participation[slot])) all_known = false;
    if (all_known) {
      for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot)
        participation_[slot] = slots.present[slot] && slots.start_participation[slot] == 1;
      participation_known_ = true;
    }
  }
  if (!players_frozen_ && !participation_known_ && frame.unit_counts != nullptr) {
    const BwrUnitCounts& counts = *frame.unit_counts;
    for (std::size_t row = 0; row < counts.rows; ++row) {
      const std::uint8_t slot = counts.player[row];
      if (slot >= kPlayablePlayerCount || counts.unit_type[row] >= BWAPI::UnitTypes::Enum::None) continue;
      if ((known(counts.all[row]) && counts.all[row] != 0) ||
          (known(counts.dead[row]) && counts.dead[row] != 0))
        owned_units_[slot] = true;
    }
  }
  for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot) {
    const int id = player_ids_.listed(static_cast<int>(slot));
    if (id < 0) continue;
    slots.participating[slot] = players_frozen_ ? match_start_players_[id].is_participating
                                                : slots.present[slot] && (participation_known_ ? participation_[slot]
                                                                                               : owned_units_[slot]);
    data.players[id].isParticipating = slots.participating[slot];
  }
}

void GameDataProjection::write_alliances(const PlayerSlots& slots, BWAPI::GameData& data) {
  for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot) {
    if (!slots.participating[slot] || !slots.alliance_known[slot]) continue;
    auto& player = data.players[player_ids_.listed(static_cast<int>(slot))];
    for (std::size_t other = 0; other < kPlayablePlayerCount; ++other) {
      if (!slots.participating[other]) continue;
      const int other_id = player_ids_.listed(static_cast<int>(other));
      player.isAlly[other_id] = !slots.enemies(slot, other);
      player.isEnemy[other_id] = slots.enemies(slot, other);
    }
  }
}

// GameEvents.cpp sets no BWAPIPlayer in a replay, so self stays unset there.
void GameDataProjection::identify_self(const FrameSample& sample, PlayerSlots& slots, BWAPI::GameData& data) {
  const int slot = sample.local_player;
  const bool known_self = !sample.is_replay && slot >= 0 && slot < static_cast<int>(kPlayablePlayerCount) &&
                          slots.present[slot] && player_ids_.listed(slot) >= 0;
  if (!known_self) return;
  slots.self = slot;
  self_slot_ = slot;
  data.self = player_ids_.listed(slot);
}

// GameEvents.cpp "find the opponent": the last playable slot of a playing type that is not an observer and that self is an enemy of; none in a replay; picked once per match.
void GameDataProjection::pick_enemy(const FrameSample& sample, const PlayerSlots& slots, BWAPI::GameData& data) {
  if (!enemy_known_) {
    if (sample.is_replay) {
      enemy_ = -1;
      enemy_known_ = true;
    } else if (slots.self >= 0 && slots.alliance_known[slots.self]) {
      int enemy = -1;
      for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot) {
        const int type = slots.type[slot];
        const bool playing = type == BWAPI::PlayerTypes::Enum::Computer ||
                             type == BWAPI::PlayerTypes::Enum::Player ||
                             type == BWAPI::PlayerTypes::Enum::EitherPreferComputer;
        if (slots.present[slot] && playing && slots.enemies(static_cast<std::size_t>(slots.self), slot))
          enemy = static_cast<int>(slot);
      }
      enemy_ = enemy;
      enemy_known_ = true;
    }
  }
  data.enemy = enemy_known_ ? player_ids_.listed(enemy_) : -1;
}

// Outside a replay and CompleteMapInformation, enemies show no resources, upgrades (except the level of those a completed unit uses), techs, availability, supply, scores or dead/killed counts, and neutral shows no resources. An enemy's start location is TilePositions::Unknown; the match start's copy is taken while every flag is off.
GameDataProjection::PlayerHiding GameDataProjection::hide_enemy_information(const PlayerSlots& slots,
                                                                            BWAPI::GameData& data) {
  const bool complete_map = data.flags[BWAPI::Flag::CompleteMapInformation];
  PlayerHiding hiding;
  enemy_of_self_.fill(false);
  alliance_of_self_.fill(0);
  for (std::size_t slot = 0; slot < kMaxPlayers; ++slot) {
    const int id = player_ids_.listed(static_cast<int>(slot));
    if (id < 0) continue;
    const bool self_enemy = slots.self >= 0 && slot < kPlayablePlayerCount &&
                            slots.enemies(static_cast<std::size_t>(slots.self), slot);
    enemy_of_self_[id] = self_enemy;
    if (slots.self >= 0 && slot < kPlayablePlayerCount && slots.alliance_known[slots.self])
      alliance_of_self_[id] = slots.victory[slots.self] >> slot & 1 ? 2 : slots.alliance[slots.self] >> slot & 1;
    hiding.enemy[id] = self_enemy && !complete_map;
    hiding.hidden[id] = hiding.enemy[id] || slot == kNeutralPlayerId;
    auto& player = data.players[id];
    if (self_enemy && slots.has_start[id] && (!complete_map || !players_frozen_)) {
      player.startLocationX = BWAPI::TilePositions::Unknown.x;
      player.startLocationY = BWAPI::TilePositions::Unknown.y;
    }
    if (hiding.hidden[id]) {
      player.minerals = player.gas = player.gatheredMinerals = player.gatheredGas = 0;
      player.repairedMinerals = player.repairedGas = player.refundedMinerals = player.refundedGas = 0;
    }
    if (hiding.enemy[id]) {
      std::fill(std::begin(player.supplyUsed), std::end(player.supplyUsed), 0);
      std::fill(std::begin(player.supplyTotal), std::end(player.supplyTotal), 0);
      player.totalUnitScore = player.totalKillScore = player.totalBuildingScore = 0;
      player.totalRazingScore = player.customScore = 0;
    }
  }
  return hiding;
}

// A client keeps the copy of the first frame with players, alliances and local player known; an AI module reads them live.
void GameDataProjection::freeze_match_start(const BwrPlayers* players, const FrameSample& sample,
                                            const PlayerSlots& slots, BWAPI::GameData& data) {
  if (!players_frozen_ && players != nullptr && players->rows != 0 && player_ids_.known() &&
      (sample.is_replay || slots.self >= 0)) {
    players_frozen_ = true;
    for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot)
      if (slots.participating[slot] && !slots.alliance_known[slot]) players_frozen_ = false;
    if (players_frozen_) {
      for (std::size_t slot = 0; slot < kMaxPlayers; ++slot) {
        const int id = player_ids_.listed(static_cast<int>(slot));
        if (id >= 0) keep_match_start(match_start_players_[id], data.players[id]);
      }
    }
  } else if (players_frozen_ && !module_view_) {
    for (std::size_t slot = 0; slot < kMaxPlayers; ++slot) {
      const int id = player_ids_.listed(static_cast<int>(slot));
      if (id >= 0) show_match_start(data.players[id], match_start_players_[id]);
    }
  }
}

void GameDataProjection::show_player_view(BWAPI::GameData& data, bool module) {
  if (!players_frozen_) return;
  for (std::size_t slot = 0; slot < kMaxPlayers; ++slot) {
    const int id = player_ids_.listed(static_cast<int>(slot));
    if (id < 0) continue;
    if (module) {
      show_match_start(data.players[id], module_players_[id]);
    } else {
      keep_match_start(module_players_[id], data.players[id]);
      show_match_start(data.players[id], match_start_players_[id]);
    }
  }
}

// BWAPI.dll's player for a slot outside the GameData players reads that slot of the game as PlayerImpl does: Players[index]
// for name, race and type, the force of its team below slot 8 and none above, and its tables with nothing hidden, an
// observer being no one's enemy. The values stay BWAPI's defaults where the frame has no row for the slot.
void GameDataProjection::project_slot_players(const BwrFrame& frame, Bwapi44Module::ModuleChannel& channel) {
  slot_alliance_of_self_.fill(0);
  for (std::size_t slot = 0; slot < kMaxPlayers; ++slot) {
    const bool outside = player_ids_.known() && player_ids_.listed(static_cast<int>(slot)) < 0;
    channel.slot_listed[slot] = outside ? 1 : 0;
    BWAPI::PlayerData& player = channel.slot_players[slot];
    player = BWAPI::PlayerData{};
    player.race = BWAPI::Races::None;
    player.force = -1;
    player.startLocationX = BWAPI::TilePositions::None.x;
    player.startLocationY = BWAPI::TilePositions::None.y;
    for (int tech = 0; tech < BWAPI::TechTypes::Enum::MAX; ++tech) player.hasResearched[tech] = bwapi_tech_requires_no_research(tech);
  }
  const BwrPlayers* players = frame.slot_players;
  if (players == nullptr) return;
  for (std::size_t row = 0; row < players->rows; ++row) {
    const std::size_t slot = players->id[row];
    if (slot >= kMaxPlayers) continue;
    if (static_cast<int>(slot) == self_slot_ && known(players->allies[row]) && known(players->allied_victory[row])) {
      for (std::size_t other = 0; other < kMaxPlayers; ++other)
        slot_alliance_of_self_[other] = players->allied_victory[row] >> other & 1 ? 2 : players->allies[row] >> other & 1;
    }
    if (channel.slot_listed[slot] == 0) continue;
    BWAPI::PlayerData& player = channel.slot_players[slot];
    const bool playable = slot < kPlayablePlayerCount;
    write_row_values(player, *players, row);
    if (playable && known(players->force[row])) player.force = force_of_team_value(players->force[row]);
    if (playable && known(players->start_x[row]) && known(players->start_y[row])) {
      player.startLocationX = players->start_x[row];
      player.startLocationY = players->start_y[row];
    }
    if (known(players->victory[row])) {
      player.isVictorious = is_victorious_state(players->victory[row]);
      player.isDefeated = is_defeated_state(players->victory[row]);
    }
    player.leftGame = players->left_game[row] == 1;
    player.isParticipating = players->participating[row] == 1;
  }
  const auto target = [&channel](std::uint8_t slot) {
    return slot < kMaxPlayers && channel.slot_listed[slot] != 0 ? PlayerTarget{&channel.slot_players[slot]} : PlayerTarget{};
  };
  write_unit_counts(frame.slot_unit_counts, players, target);
  write_unit_availability(frame.slot_unit_availability, target);
  write_upgrades(frame.slot_upgrades, target);
  write_techs(frame.slot_techs, target);
}

// The match ends once the local player is victorious or defeated. Without one (a replay, an observer) it ends once each of
// the eight playable slots, an empty one too, is victorious, defeated or left, which an empty slot never is.
GameDataProjection::MatchOutcome GameDataProjection::match_outcome(const BwrFrame& frame) const {
  const bool replay = (frame.flags & BWR_FRAME_FLAG_REPLAY) != 0;
  if (!replay && frame.local_player < kPlayablePlayerCount) {
    const BwrPlayers* players = frame.players;
    for (std::size_t row = 0; players != nullptr && row < players->rows; ++row) {
      if (players->id[row] != frame.local_player) continue;
      const int victory = known(players->victory[row]) ? players->victory[row] : -1;
      return {is_victorious_state(victory) || is_defeated_state(victory), is_victorious_state(victory)};
    }
    return {};
  }
  const BwrPlayers* slots = frame.slot_players;
  if (slots == nullptr) return {};
  std::size_t done = 0;
  for (std::size_t row = 0; row < slots->rows; ++row) {
    if (slots->id[row] >= kPlayablePlayerCount) continue;
    const int victory = known(slots->victory[row]) ? slots->victory[row] : -1;
    if (!is_victorious_state(victory) && !is_defeated_state(victory) && slots->left_game[row] != 1) return {};
    ++done;
  }
  return {done == kPlayablePlayerCount, false};
}

}
