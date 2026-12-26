#include "projection.h"
#include "bwapi_rules.h"
#include "../loader/common/inaccessible_unit.h"

#include <BWAPI/Order.h>
#include <BWAPI/Position.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/UpgradeType.h>

#include <algorithm>
#include <array>
#include <limits>

namespace BWRAPI::Bwapi44 {

namespace {

using Bwapi44Module::clear_inside;
using Bwapi44Module::clear_undetected;
using Bwapi44Module::reset_inaccessible_unit;

// BWAPI 4.4 UnitTypes::maxUnitWidth/Height: 256 (Special_Floor_Hatch) and 160 (Spell_Dark_Swarm).
constexpr int kMaxUnitWidth = 256;
constexpr int kMaxUnitHeight = 160;

constexpr std::uint8_t kGroundAttackInit = 0x02;
constexpr std::uint8_t kAirAttackInit = 0x03;
constexpr std::uint8_t kGroundAttackRepeat = 0x05;
constexpr std::uint8_t kAirAttackRepeat = 0x06;

// 10000 for every type the table does not name.
BWRAPI_FORCEINLINE int attack_animation_rest_frame(int type) {
  namespace UT = BWAPI::UnitTypes::Enum;
  switch (type) {
    case UT::Terran_Marine:
    case UT::Terran_Ghost:
      return 34;
    case UT::Terran_SCV:
    case UT::Zerg_Broodling:
      return 17;
    case UT::Terran_Firebat:
    case UT::Protoss_Corsair:
    case UT::Protoss_Zealot:
    case UT::Protoss_Arbiter:
      return 0;
    case UT::Protoss_Dark_Templar:
    case UT::Zerg_Ultralisk:
      return 153;
    case UT::Protoss_Dragoon:
      return 357;
    case UT::Zerg_Zergling:
      return 85;
    case UT::Zerg_Hydralisk:
      return 51;
    case UT::Zerg_Sunken_Colony:
      return 33;
    default:
      return 10000;
  }
}

BWRAPI_FORCEINLINE int training_queue_count(const BwrUnits& units, std::size_t row, std::array<int, 5>& queue) {
  const std::uint16_t entries[5] = {units.train_queue_0[row], units.train_queue_1[row],
                                    units.train_queue_2[row], units.train_queue_3[row],
                                    units.train_queue_4[row]};
  int count = 0;
  while (count < 5 && entries[count] < BWAPI::UnitTypes::Enum::None) {
    queue[count] = entries[count];
    ++count;
  }
  return count;
}

// The box of each unit type around its position.
struct UnitBox {
  int left;
  int right;
  int up;
  int down;
};

const std::array<UnitBox, BWAPI::UnitTypes::Enum::MAX>& unit_boxes() {
  static const auto boxes = [] {
    std::array<UnitBox, BWAPI::UnitTypes::Enum::MAX> table{};
    for (int id = 0; id < BWAPI::UnitTypes::Enum::MAX; ++id) {
      const BWAPI::UnitType type(id);
      table[id] = {type.dimensionLeft(), type.dimensionRight(), type.dimensionUp(), type.dimensionDown()};
    }
    return table;
  }();
  return boxes;
}

// Templates.h iterateUnitFinder: `top - bottom` is upstream's expression, true for every rectangle.
bool unit_finder_matches_rectangle(const UnitBox& box, int unit_x, int unit_y, int left, int top,
                                   int right, int bottom) {
  const bool width_extended = right - left + 1 < kMaxUnitWidth;
  const bool height_extended = top - bottom + 1 < kMaxUnitHeight;
  const int search_right = right + (width_extended ? kMaxUnitWidth : 0) + 1;
  const int search_bottom = bottom + (height_extended ? kMaxUnitHeight : 0) + 1;
  const int unit_left = unit_x - box.left;
  const int unit_right = unit_x + box.right;
  const int unit_top = unit_y - box.up;
  const int unit_bottom = unit_y + box.down;
  const auto in_range = [](int first, int second, int low, int high) {
    return (first >= low && first <= high) || (second >= low && second <= high);
  };
  if (!in_range(unit_left, unit_right, left, search_right)) return false;
  if (width_extended && unit_left > right) return false;
  if (!in_range(unit_top, unit_bottom, top, search_bottom)) return false;
  if (height_extended && unit_top > bottom) return false;
  return true;
}

// The upgrades each unit type uses, as bits of the upgrade IDs.
const std::array<std::uint64_t, BWAPI::UnitTypes::Enum::MAX>& upgrade_use_masks() {
  static const auto masks = [] {
    std::array<std::uint64_t, BWAPI::UnitTypes::Enum::MAX> table{};
    for (int upgrade = 0; upgrade < BWAPI::UpgradeTypes::Enum::None; ++upgrade)
      for (const BWAPI::UnitType user : BWAPI::UpgradeType(upgrade).whatUses()) table[user] |= std::uint64_t{1} << upgrade;
    return table;
  }();
  return masks;
}

void set_flag(bool& cell, std::uint8_t value) {
  if (value <= 1) cell = value == 1;
}

// Inside a transport whatever the bot may see of it, as UnitUpdate.cpp works out _getTransport.
bool is_carried(const BwrUnits& t, std::size_t row) { return t.transport[row] != 0 && known(t.transport[row]); }

// The unit's values of the last frame, which a frame that cannot show them again keeps.
struct PreviousUnit {
  bool accessible;
  int hit_points;
  int order;
  int resources;
  int acid_spores;
  bool gathering;
  bool invincible;
};

}

// Reads the unit rows of one frame into GameData: every accessible unit's values, then what the rows say of each other.
class GameDataProjection::UnitReader {
 public:
  UnitReader(GameDataProjection& owner, const BwrFrame& frame, FrameSample& sample, BWAPI::GameData& data)
      : self_(owner),
        t_(*frame.units),
        sample_(sample),
        data_(data),
        traits_(unit_type_traits()),
        local_player_(sample.local_player),
        self_id_(owner.player_ids_.id(sample.local_player)),
        self_known_(local_player_ >= 0 && self_id_ >= 0 && self_id_ < 9 && !sample.is_replay),
        no_player_(sample.is_replay || local_player_ < 0),
        complete_map_(data.flags[BWAPI::Flag::CompleteMapInformation]),
        user_input_(data.flags[BWAPI::Flag::UserInput]),
        neutral_id_(owner.player_ids_.id(static_cast<int>(kNeutralPlayerId))) {}

  void read_rows();
  void default_initial_units_without_rows();
  void place_carried_units();
  void link_constructions();
  void count_units();
  void apply_spell_areas();

 private:
  // 0 is none, a live unit's id resolves even when it is unpublished, anything else stays unknown.
  void relate(int& cell, std::uint64_t id) const {
    cell = -1;
    if (id == 0 || !known(id)) return;
    const auto slot = engine_slot(id);
    if (slot < self_.slot_life_.size() && self_.slot_life_[slot] == id) cell = self_.slot_unit_id_[slot];
  }

  BWRAPI_FORCEINLINE void project(const UnitSample& source, bool was_accessible) {
    BWAPI::GameData& data = data_;
    auto& unit = data.units[source.id];
    const PreviousUnit previous{was_accessible, unit.hitPoints, unit.order, unit.resources,
                                unit.acidSporeCount, unit.isGathering, unit.isInvincible};
    self_.zero_game_data(data, reinterpret_cast<const unsigned char*>(&unit) -
                             reinterpret_cast<const unsigned char*>(&data),
                   sizeof(unit));
    unit.id = source.id;
    unit.player = self_.player_ids_.lookup(source.owner);
    unit.type = source.type;
    unit.positionX = source.x;
    unit.positionY = source.y;
    unit.exists = true;

    read_values(source, unit, previous);
    read_attack(source, unit);
    read_timers(source.row, unit);
    read_targets(source, unit);
    read_production(source, unit);
    read_flags(source, unit, previous);
    read_activity(source, unit);
    read_visibility(source, unit);
    hide_unseen(source, unit, previous);
  }

  BWRAPI_FORCEINLINE void read_values(const UnitSample& source, BWAPI::UnitData& unit, const PreviousUnit& previous) {
    const BwrUnits& t = t_;
      const std::size_t row = source.row;
    if (known(t.facing[row])) unit.angle = direction_to_angle(t.facing[row]);
    if (known(t.velocity_x[row])) unit.velocityX = t.velocity_x[row] / 256.0;
    if (known(t.velocity_y[row])) unit.velocityY = t.velocity_y[row] / 256.0;

    // Raw hit points, shields and energy are 1/256 points; lastHitPoints is the previous frame's when the unit was accessible then.
    if (known(t.hit_points[row])) {
      const int hit_points = points_from_raw(t.hit_points[row]);
      unit.hitPoints = hit_points;
      unit.lastHitPoints = previous.accessible ? previous.hit_points : hit_points;
    }
    if (known(t.shields[row])) unit.shields = points_from_raw(t.shields[row]);
    const std::uint8_t type_traits = traits_[source.type];
    if ((type_traits & kTraitSpellcaster) != 0 && known(t.energy[row]))
      unit.energy = points_from_raw(t.energy[row]);
    if ((type_traits & kTraitResourceContainer) != 0) unit.resources = t.resources[row];
    if (known(t.resource_group[row])) unit.resourceGroup = t.resource_group[row];
    if (known(t.kill_count[row])) unit.killCount = t.kill_count[row];
    if (known(t.acid_spores[row])) unit.acidSporeCount = t.acid_spores[row];
    if (known(t.scarabs[row])) unit.scarabCount = t.scarabs[row];
    if (known(t.interceptors[row])) unit.interceptorCount = t.interceptors[row];
    if (known(t.spider_mines[row])) unit.spiderMineCount = t.spider_mines[row];
  }

  // A Reaver/Warbringer reads its order timer, every other unit its damage dealer (the turret if any); an unknown turret is unknown, never the parent's value.
  BWRAPI_FORCEINLINE void read_attack(const UnitSample& source, BWAPI::UnitData& unit) {
    const BwrUnits& t = t_;
      const std::size_t row = source.row;
    std::uint8_t ground = t.ground_cooldown[row];
    std::uint8_t air = t.air_cooldown[row];
    const std::uint64_t sub_unit = t.sub_unit[row];
    if (!known(sub_unit)) {
      ground = air = std::numeric_limits<std::uint8_t>::max();
    } else if (sub_unit != 0) {
      std::size_t turret_row = 0;
      const bool has_row = self_.unit_row_of(engine_slot(sub_unit), turret_row);
      ground = !has_row ? std::numeric_limits<std::uint8_t>::max()
                        : t.ground_cooldown[turret_row];
      air = !has_row ? std::numeric_limits<std::uint8_t>::max() : t.air_cooldown[turret_row];
    }
    if (uses_order_timer_as_ground_cooldown(source.type)) ground = static_cast<std::uint8_t>(t.order_timer[row]);
    if (known(ground)) unit.groundWeaponCooldown = ground;
    if (known(air)) unit.airWeaponCooldown = air;
    if (known(t.spell_cooldown[row])) unit.spellCooldown = t.spell_cooldown[row];

    // From the damage dealer's main image; without a known image the official no-image case.
    auto& track = self_.unit_track(source.id);
    std::uint8_t animation = 0;
    std::uint16_t frame_set = 0;
    const std::size_t dealer = sub_unit != 0 ? engine_slot(sub_unit) : engine_slot(source.engine_id);
    const bool image = known(sub_unit) && self_.sprite_image(dealer, animation, frame_set) &&
                       known(animation) && known(frame_set);
    const bool attacking =
        image && t.order_target[row] != 0 &&
        (animation == kGroundAttackInit || animation == kAirAttackInit ||
         animation == kGroundAttackRepeat || animation == kAirAttackRepeat);
    bool starting = false;
    if (known(ground) && known(air)) {
      starting = (air > track.last_air_cooldown || ground > track.last_ground_cooldown) && attacking;
      track.last_air_cooldown = air;
      track.last_ground_cooldown = ground;
    }
    unit.isAttacking = attacking;
    unit.isStartingAttack = starting;
    if (image) {
      const int rest = attack_animation_rest_frame(source.type);
      unit.isAttackFrame = starting || (attacking && (frame_set != rest || track.last_frame_set != rest));
      track.last_frame_set = frame_set;
    }
  }

  BWRAPI_FORCEINLINE void read_timers(std::size_t row, BWAPI::UnitData& unit) {
    const BwrUnits& t = t_;
    // Defensive Matrix points are the raw damage in whole points, rounded down.
    if (known(t.defense_matrix_damage[row]))
      unit.defenseMatrixPoints = t.defense_matrix_damage[row] / 256;
    if (known(t.defense_matrix_timer[row])) unit.defenseMatrixTimer = t.defense_matrix_timer[row];
    if (known(t.ensnare_timer[row])) unit.ensnareTimer = t.ensnare_timer[row];
    if (known(t.irradiate_timer[row])) unit.irradiateTimer = t.irradiate_timer[row];
    if (known(t.lockdown_timer[row])) unit.lockdownTimer = t.lockdown_timer[row];
    if (known(t.maelstrom_timer[row])) unit.maelstromTimer = t.maelstrom_timer[row];
    if (known(t.plague_timer[row])) unit.plagueTimer = t.plague_timer[row];
    if (known(t.remove_timer[row])) unit.removeTimer = t.remove_timer[row];
    if (known(t.stasis_timer[row])) unit.stasisTimer = t.stasis_timer[row];
    if (known(t.stim_timer[row])) unit.stimTimer = t.stim_timer[row];
    if (known(t.order_timer[row])) unit.orderTimer = t.order_timer[row];
    if (known(t.storm_timer[row])) unit.isUnderStorm = t.storm_timer[row] > 0;
  }

  // The rules after this read the game's order; the mapped order is set at the end.
  BWRAPI_FORCEINLINE void read_targets(const UnitSample& source, BWAPI::UnitData& unit) {
    const BwrUnits& t = t_;
    const std::size_t row = source.row;
    unit.order = source.order;
    if (known(t.secondary_order[row])) unit.secondaryOrder = t.secondary_order[row];
    relate(unit.orderTarget, t.order_target[row]);
    unit.orderTargetPositionX = BWAPI::Positions::Unknown.x;
    unit.orderTargetPositionY = BWAPI::Positions::Unknown.y;
    if (known(t.order_target_x[row]) && known(t.order_target_y[row])) {
      unit.orderTargetPositionX = t.order_target_x[row];
      unit.orderTargetPositionY = t.order_target_y[row];
    }
    relate(unit.target, t.move_target[row]);
    unit.targetPositionX = BWAPI::Positions::Unknown.x;
    unit.targetPositionY = BWAPI::Positions::Unknown.y;
    if (known(t.move_target_x[row]) && known(t.move_target_y[row])) {
      unit.targetPositionX = t.move_target_x[row];
      unit.targetPositionY = t.move_target_y[row];
    }
    unit.rallyPositionX = BWAPI::Positions::None.x;
    unit.rallyPositionY = BWAPI::Positions::None.y;
    if (known(t.rally_x[row]) && known(t.rally_y[row])) {
      unit.rallyPositionX = t.rally_x[row];
      unit.rallyPositionY = t.rally_y[row];
    }
    relate(unit.rallyUnit, t.rally_unit[row]);
  }

  BWRAPI_FORCEINLINE void read_production(const UnitSample& source, BWAPI::UnitData& unit) {
    const BwrUnits& t = t_;
    const std::size_t row = source.row;
    unit.buildType = known(t.build_type[row]) ? t.build_type[row] : BWAPI::UnitTypes::Enum::None;
    const bool researching = t.researching[row] == 1;
    unit.tech = researching && known(t.tech[row]) ? t.tech[row] : BWAPI::TechTypes::Enum::None;
    if (researching && known(t.remaining_research_frames[row]))
      unit.remainingResearchTime = clamp_i64<int>(t.remaining_research_frames[row]);
    const bool upgrading = t.upgrading[row] == 1;
    unit.upgrade = upgrading && known(t.upgrade[row]) ? t.upgrade[row] : BWAPI::UpgradeTypes::Enum::None;
    if (upgrading && known(t.remaining_upgrade_frames[row]))
      unit.remainingUpgradeTime = clamp_i64<int>(t.remaining_upgrade_frames[row]);
    if (known(t.remaining_build_frames[row]))
      unit.remainingBuildTime = clamp_i64<int>(t.remaining_build_frames[row]);
    // A Hatchery, Lair or Hive publishes its larva countdown in every state; others the build unit's remaining time.
    if (source.type == BWAPI::UnitTypes::Enum::Zerg_Hatchery || source.type == BWAPI::UnitTypes::Enum::Zerg_Lair ||
        source.type == BWAPI::UnitTypes::Enum::Zerg_Hive) {
      if (known(t.larva_frames[row])) unit.remainingTrainTime = clamp_i64<int>(t.larva_frames[row]);
    } else if (known(t.remaining_train_frames[row])) {
      unit.remainingTrainTime = clamp_i64<int>(t.remaining_train_frames[row]);
    }
    std::array<int, 5> queue{};
    const int queue_count = training_queue_count(t, row, queue);
    unit.trainingQueueCount = queue_count;
    std::copy(queue.begin(), queue.begin() + queue_count, std::begin(unit.trainingQueue));
    relate(unit.buildUnit, t.build_unit[row]);

    relate(unit.addon, t.addon[row]);
    relate(unit.nydusExit, t.nydus_exit[row]);
    relate(unit.powerUp, t.power_up[row]);
    relate(unit.transport, t.transport[row]);
    relate(unit.carrier, t.carrier[row]);
    relate(unit.hatchery, t.hatchery[row]);
  }

  BWRAPI_FORCEINLINE void read_flags(const UnitSample& source, BWAPI::UnitData& unit, const PreviousUnit& previous) {
    const BwrUnits& t = t_;
      const std::size_t row = source.row;
    set_flag(unit.hasNuke, t.has_nuke[row]);
    set_flag(unit.isAccelerating, t.accelerating[row]);
    set_flag(unit.isBlind, t.blind[row]);
    set_flag(unit.isBraking, t.braking[row]);
    set_flag(unit.isBurrowed, t.burrowed[row]);
    set_flag(unit.isCloaked, t.cloaked[row]);
    set_flag(unit.isGathering, t.gathering[row]);
    set_flag(unit.isBeingGathered, t.being_gathered[row]);
    set_flag(unit.isHallucination, t.hallucination[row]);
    set_flag(unit.isInterruptible, t.interruptible[row]);
    set_flag(unit.isMoving, t.moving[row]);
    unit.isMoving = unit.isMoving || previous.order == BWAPI::Orders::Enum::Move;
    set_flag(unit.isParasited, t.parasited[row]);
    set_flag(unit.isStuck, t.stuck[row]);
    set_flag(unit.recentlyAttacked, t.recently_attacked[row]);
    set_flag(unit.isInvincible, t.invincible[row]);
    if (known(t.carry[row])) unit.carryResourceType = t.carry[row];
    // lastAttackingPlayer is copied as it is: a slot, not a player ID.
    unit.lastAttackerPlayer = t.last_attacker[row];
    if (known(t.button_set[row])) unit.buttonset = t.button_set[row];
    unit.isCompleted = source.raw_completed;
    const std::uint8_t type_traits = traits_[source.type];
    if (t.in_air[row] <= 1) {
      unit.isLifted = t.in_air[row] == 1 && (type_traits & kTraitBuilding) != 0;
    }
    unit.isSelected = user_input_ && source.selected;
    unit.isPowered = !((type_traits & kTraitProtossBuilding) != 0 && t.powered[row] == 0);
  }

  // What the unit is doing, from the orders and the production queue.
  BWRAPI_FORCEINLINE void read_activity(const UnitSample& source, BWAPI::UnitData& unit) {
    const BwrUnits& t = t_;
      const std::size_t row = source.row;
    const bool active_queue_entry = t.train_queue_0[row] < BWAPI::UnitTypes::Enum::None;
    unit.isMorphing = is_morphing_order(source.order);
    unit.isTraining = is_bwapi_training(source.type, traits_[source.type], t.secondary_order[row], active_queue_entry);
    unit.isConstructing = is_constructing_order(source.order) ||
                          is_morphing_order(source.order) ||
                          (known(t.secondary_order[row]) &&
                           t.secondary_order[row] == BWAPI::Orders::Enum::BuildAddon) ||
                          (!unit.isCompleted && unit.buildUnit >= 0);
    unit.isIdle = !unit.isTraining && !unit.isConstructing && !unit.isMorphing &&
                  is_bwapi_idle_order(source.order);
    // UnitUpdate.cpp also asks for !isIdle, which a BuildAddon secondary order always gives.
    if (active_queue_entry && t.secondary_order[row] == BWAPI::Orders::Enum::BuildAddon)
      unit.buildType = t.train_queue_0[row];
  }

  // Outside a replay or CompleteMapInformation only the BWAPI player's cell is set; there a cell is true for the owner, for neutral on any sprite bit, else on the player's own bit.
  BWRAPI_FORCEINLINE void read_visibility(const UnitSample& source, BWAPI::UnitData& unit) {
    std::uint16_t sprite_bits = 0;
    const bool sprite_known = self_.sprite_visibility(engine_slot(source.engine_id), sprite_bits) &&
                              known(sprite_bits);
    if (self_known_) {
      unit.isVisible[self_id_] = source.visible;
      unit.isDetected = source.detected;
    }
    if ((sample_.is_replay || complete_map_) && sprite_known) {
      for (int player = 0; player < 9; ++player) {
        if (player == self_id_ && self_known_) continue;
        const int slot = self_.player_ids_.slot(player);
        if (slot < 0) continue;
        if (source.owner == slot) {
          unit.isVisible[player] = true;
        } else {
          unit.isVisible[player] = slot == static_cast<int>(kNeutralPlayerId)
                                       ? sprite_bits != 0
                                       : slot < 8 && (sprite_bits & (1 << slot)) != 0;
        }
      }
    }
    if (!self_known_)
      unit.isDetected = std::any_of(std::begin(unit.isVisible), std::end(unit.isVisible),
                                    [](bool cell) { return cell; });
  }

  // Another player's unit shows private and production values only under CompleteMapInformation, detected values only while detected; without a BWAPI player outside a replay nothing is hidden.
  BWRAPI_FORCEINLINE void hide_unseen(const UnitSample& source, BWAPI::UnitData& unit, const PreviousUnit& previous) {
    const bool owned = !sample_.is_replay && local_player_ >= 0 && source.owner == local_player_;
    const bool full_access = complete_map_ || (!sample_.is_replay && local_player_ < 0);
    const bool detected_access = full_access || owned || unit.isDetected ||
                                 (sample_.match_started && (traits_[source.type] & kTraitNeutral) != 0);
    if (!detected_access) {
      clear_undetected(unit);
      unit.resources = previous.resources;
      unit.acidSporeCount = previous.acid_spores;
      unit.isGathering = previous.gathering;
      unit.isInvincible = previous.invincible;
    }
    // UnitUpdate.cpp drops Completed during a morph only for a unit it reads in full.
    if (unit.isMorphing) unit.isCompleted = false;
    if (!detected_access || !(full_access || owned)) clear_inside(unit);
    unit.order = bwapi_order(unit.order);
    unit.secondaryOrder = bwapi_order(unit.secondaryOrder);
    // Under CompleteMapInformation indexToUnit((replayID & 0x7ff) - 1) is this unit.
    unit.replayID = complete_map_ && source.unit_index >= 0 ? source.replay_id : 0;
  }

  GameDataProjection& self_;
  const BwrUnits& t_;
  FrameSample& sample_;
  BWAPI::GameData& data_;
  const std::array<std::uint8_t, BWAPI::UnitTypes::Enum::MAX>& traits_;
  const int local_player_;
  const int self_id_;
  const bool self_known_;
  const bool no_player_;
  const bool complete_map_;
  const bool user_input_;
  const int neutral_id_;
};

void GameDataProjection::UnitReader::read_rows() {
  const BwrUnits& t = t_;
  const std::vector<UnitSample>& units = sample_.units;
  for (std::size_t index = 0; index < units.size(); ++index) {
    const UnitSample& source = units[index];
    auto& unit = data_.units[source.id];
    const bool was_accessible =
        static_cast<std::size_t>(source.id) < self_.unit_accessible_.size() && self_.unit_accessible_[source.id] != 0;
    if (!source.accessible) {
      if (was_accessible || unit.id != source.id || unit.type != BWAPI::UnitTypes::Enum::Unknown ||
          unit.isConstructing) {
        unit.id = source.id;
        reset_inaccessible_unit(unit, neutral_id_);
      }
      continue;
    }
    project(source, was_accessible);

    self_.raw_build_unit_[source.id] = unit.buildUnit;
    if (is_carried(t, source.row)) self_.carried_scratch_.push_back(index);
    if ((unit.order == BWAPI::Orders::Enum::ConstructingBuilding && unit.orderTarget >= 0) ||
        unit.addon >= 0 || unit.isTraining)
      self_.linking_scratch_.push_back(index);
    if (source.owner == static_cast<int>(kNeutralPlayerId) &&
        (source.type == BWAPI::UnitTypes::Enum::Spell_Dark_Swarm ||
         source.type == BWAPI::UnitTypes::Enum::Spell_Disruption_Web))
      self_.spell_scratch_.push_back(index);

    // The official array holds 1700 entries and is filled only under CompleteMapInformation; units beyond capacity have no index but stay in UnitData.
    if (complete_map_ && source.unit_index >= 0) data_.unitArray[source.unit_index] = source.id;
  }
}

// A unit of the match's first frame that no row shows any more, a server that starts late finding it gone, holds the
// inaccessible defaults as a unit that left unseen does.
void GameDataProjection::UnitReader::default_initial_units_without_rows() {
  for (int id = 0; id < self_.initial_unit_count_; ++id) {
    auto& unit = data_.units[id];
    if (unit.exists || unit.type == BWAPI::UnitTypes::Enum::Unknown) continue;
    unit.id = id;
    reset_inaccessible_unit(unit, neutral_id_);
  }
}

// UnitUpdate.cpp places a carried unit at its transport's game position, whoever can see the transport.
void GameDataProjection::UnitReader::place_carried_units() {
  const BwrUnits& t = t_;
    for (const std::size_t index : self_.carried_scratch_) {
    const auto& source = sample_.units[index];
    const std::uint64_t transport = t.transport[source.row];
    std::size_t transport_row = 0;
    if (!self_.unit_row_of(engine_slot(transport), transport_row) || t.id[transport_row] != transport) continue;
    auto& unit = data_.units[source.id];
    unit.positionX = t.x[transport_row];
    unit.positionY = t.y[transport_row];
  }
}

// A builder and what it builds, a building and its addon, a trainer and what it trains hold each other.
void GameDataProjection::UnitReader::link_constructions() {
  const auto live = [&](int id) -> BWAPI::UnitData* {
    return id >= 0 && id < static_cast<int>(kMaxUnits) && data_.units[id].exists
               ? &data_.units[id] : nullptr;
  };
  const auto construct = [&](BWAPI::UnitData& unit, int other, int type) {
    unit.buildUnit = other;
    unit.isConstructing = true;
    unit.isIdle = false;
    unit.buildType = type;
  };
  for (const std::size_t index : self_.linking_scratch_) {
    const auto& source = sample_.units[index];
    auto& unit = data_.units[source.id];
    auto* built = live(unit.orderTarget);
    bool both = true;
    if (!built || unit.order != BWAPI::Orders::Enum::ConstructingBuilding) {
      built = unit.addon >= 0 && !data_.units[unit.addon].isCompleted ? &data_.units[unit.addon] : nullptr;
    }
    if (!built && unit.isTraining) {
      built = live(self_.raw_build_unit_[source.id]);
      both = false;
    }
    if (!built) continue;
    if (both) construct(unit, built->id, built->type);
    construct(*built, unit.id, built->type);
  }
}

// Counts per owner and type, AllUnits, Buildings (and Factories) or Men; visible counts use Unit::isVisible(). A player's upgrades that a completed unit of theirs uses are kept for what an enemy's level shows.
void GameDataProjection::UnitReader::count_units() {
  namespace UT = BWAPI::UnitTypes::Enum;
  for (std::size_t id = 0; id < static_cast<std::size_t>(self_.player_ids_.count()); ++id) self_.upgrade_users_[id] = 0;
  const auto& use_masks = upgrade_use_masks();
  for (auto& source : sample_.units) {
    if (!source.accessible) continue;
    const auto& unit = data_.units[source.id];
    // Without a BWAPI player (a replay or an observer) Unit::isVisible() is any player's cell, and the Show and Hide events follow it.
    if (no_player_) {
      const auto& cells = unit.isVisible;
      source.visible = std::any_of(std::begin(cells), std::end(cells), [](bool cell) { return cell; });
    }
    const bool visible = source.visible;
    const int owner = self_.player_ids_.listed(source.owner);
    if (owner < 0) continue;
    auto& player = data_.players[owner];
    const auto count = [&](int counted) {
      ++player.allUnitCount[counted];
      if (visible) ++player.visibleUnitCount[counted];
      if (unit.isCompleted) ++player.completedUnitCount[counted];
    };
    count(source.type);
    if (unit.isCompleted) self_.upgrade_users_[owner] |= use_masks[source.type];
    count(UT::AllUnits);
    const std::uint8_t counted_traits = traits_[source.type];
    if ((counted_traits & kTraitBuilding) != 0) {
      count(UT::Buildings);
      if ((counted_traits & kTraitFactory) != 0) count(UT::Factories);
    } else {
      count(UT::Men);
    }
  }
}

// A Dark Swarm or Disruption Web covers the units the game's unit finder finds inside it.
void GameDataProjection::UnitReader::apply_spell_areas() {
  const std::vector<UnitSample>& units = sample_.units;
  const auto& boxes = unit_boxes();
  for (const std::size_t spell_index : self_.spell_scratch_) {
    const auto& spell = units[spell_index];
    const BWAPI::UnitType spell_type(spell.type);
    const int web = spell.type == BWAPI::UnitTypes::Enum::Spell_Disruption_Web ? 1 : 0;
    const int right = spell.x + spell_type.dimensionRight() - web;
    const int bottom = spell.y + spell_type.dimensionDown() - web;
    const int left = spell.x - spell_type.dimensionLeft();
    const int top = spell.y - spell_type.dimensionUp();
    for (const auto& candidate : units) {
      if (!candidate.accessible) continue;
      const auto& covered = data_.units[candidate.id];
      if (is_carried(t_, candidate.row) || covered.order == BWAPI::Orders::Enum::HarvestGas) continue;
      if (!unit_finder_matches_rectangle(boxes[candidate.type], candidate.x, candidate.y, left, top, right, bottom) ||
          !is_spell_affected_unit(candidate.type, covered.isLifted))
        continue;
      if (spell.type == BWAPI::UnitTypes::Enum::Spell_Dark_Swarm)
        data_.units[candidate.id].isUnderDarkSwarm = true;
      else
        data_.units[candidate.id].isUnderDWeb = true;
    }
  }
}

// The game's unit finder in the game's order, without the units BWAPI cannot access (loaded units, a worker inside a gas building, a unit still being trained, a nuke in its silo).
void GameDataProjection::project_unit_finder(const BwrFrame& frame, BWAPI::GameData& data) {
  const BwrUnitFinder* finder = frame.unit_finder;
  if (finder == nullptr) return;
  const auto accessible = [this](std::uint32_t entry) {
    const std::size_t slot = engine_slot(entry);
    return entry != 0 && slot < frame_access_.size() && frame_access_[slot] == 2 && slot_life_[slot] != 0 &&
                   row_stamp_[slot] == frame_epoch_
               ? slot_unit_id_[slot]
               : -1;
  };
  std::size_t size = 0;
  std::size_t y_size = 0;
  for (std::size_t row = 0; row < finder->rows; ++row) {
    if (const int id = accessible(finder->x_unit[row]); id >= 0 && size < kMaxUnitSearch)
      data.xUnitSearch[size++] = {id, finder->x_edge[row]};
    if (const int id = accessible(finder->y_unit[row]); id >= 0 && y_size < kMaxUnitSearch)
      data.yUnitSearch[y_size++] = {id, finder->y_edge[row]};
  }
  data.unitSearchSize = static_cast<int>(size);
}

void GameDataProjection::project_units(const BwrFrame& frame, FrameSample& sample,
                                       BWAPI::GameData& data, const Compensate& compensate) {
  // A relation may name a unit the bot has never accessed; BWAPI's updateData gives every living unit the inaccessible defaults.
  // A cell holding this id with type Unknown already has them: a match start zeroes every cell and an accessible unit is never Unknown.
  UnitReader reader(*this, frame, sample, data);
  if (raw_build_unit_.size() < kMaxUnits) raw_build_unit_.resize(kMaxUnits, -1);
  carried_scratch_.clear();
  linking_scratch_.clear();
  spell_scratch_.clear();
  reader.read_rows();
  if (sample.match_started) reader.default_initial_units_without_rows();
  reader.place_carried_units();
  reader.link_constructions();
  if (compensate) compensate(data);
  reader.count_units();
  project_unit_finder(frame, data);
  reader.apply_spell_areas();
}

}
