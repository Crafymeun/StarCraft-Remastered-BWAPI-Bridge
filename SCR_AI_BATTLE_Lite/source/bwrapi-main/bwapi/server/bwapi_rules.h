#pragma once
#include "../loader/common/force_inline.h"
#include <BWAPI/Order.h>
#include <BWAPI/Race.h>
#include <BWAPI/TechType.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/UpgradeType.h>
#include <bwrapi.h>

#include <array>
#include <cstdint>
#include <limits>
#include <type_traits>

namespace BWRAPI::Bwapi44 {

// Engine tables mark an unknown cell with the type maximum (unsigned) or minimum (signed); a flag is 0, 1 or unknown.
template <typename T>
constexpr bool known(T value) {
  static_assert(std::is_integral_v<T>, "only integer cells have a sentinel");
  if constexpr (std::is_signed_v<T>) return value != std::numeric_limits<T>::min();
  else return value != std::numeric_limits<T>::max();
}

enum UnitTypeTrait : std::uint8_t {
  kTraitSpellcaster = 1 << 0,
  kTraitResourceContainer = 1 << 1,
  kTraitBuilding = 1 << 2,
  kTraitProtossBuilding = 1 << 3,
  kTraitNeutral = 1 << 4,
  kTraitFactory = 1 << 5,
  kTraitTrainer = 1 << 6,
  kTraitMineralField = 1 << 7,
};

// BWAPI::UnitType's static answers by unit type id; the id must be below UnitTypes::MAX.
inline const std::array<std::uint8_t, BWAPI::UnitTypes::Enum::MAX>& unit_type_traits() {
  static const auto table = [] {
    std::array<std::uint8_t, BWAPI::UnitTypes::Enum::MAX> traits{};
    for (int id = 0; id < BWAPI::UnitTypes::Enum::MAX; ++id) {
      const BWAPI::UnitType type(id);
      std::uint8_t bits = 0;
      if (type.isSpellcaster()) bits |= kTraitSpellcaster;
      if (type.isResourceContainer()) bits |= kTraitResourceContainer;
      if (type.isBuilding()) bits |= kTraitBuilding;
      if (type.getRace() == BWAPI::Races::Protoss && type.isBuilding()) bits |= kTraitProtossBuilding;
      if (type.isNeutral()) bits |= kTraitNeutral;
      if (type.canProduce() || type.producesLarva()) bits |= kTraitFactory;
      if (type.canProduce() && !(type.getRace() == BWAPI::Races::Zerg && type.isResourceDepot()))
        bits |= kTraitTrainer;
      if (type.isMineralField()) bits |= kTraitMineralField;
      traits[id] = bits;
    }
    return traits;
  }();
  return table;
}

inline bool is_bwapi_subunit_type(int type) {
  switch (type) {
    case BWAPI::UnitTypes::Enum::Terran_Goliath_Turret:
    case BWAPI::UnitTypes::Enum::Terran_Siege_Tank_Tank_Mode_Turret:
    case BWAPI::UnitTypes::Enum::Hero_Alan_Schezar_Turret:
    case BWAPI::UnitTypes::Enum::Hero_Edmund_Duke_Tank_Mode_Turret:
    case BWAPI::UnitTypes::Enum::Hero_Edmund_Duke_Siege_Mode_Turret:
    case BWAPI::UnitTypes::Enum::Terran_Siege_Tank_Siege_Mode_Turret:
      return true;
    default:
      return false;
  }
}

// GameUnits.cpp isUnitAlive: a docked Scarab (`transport` is its Reaver) is dead to BWAPI; a launched one has transport 0.
inline bool is_docked_scarab(int type, std::uint64_t transport) {
  return type == BWAPI::UnitTypes::Enum::Protoss_Scarab && known(transport) && transport != 0;
}

// UnitUpdate.cpp getAngle: direction 64 is angle 0; directions below 64 wrap a full turn.
BWRAPI_FORCEINLINE inline double direction_to_angle(int raw) {
  constexpr double pi = 3.14159265358979323846;
  int turned = raw - 64;
  if (turned < 0) turned += 256;
  return static_cast<double>(turned) * pi / 128.0;
}

BWRAPI_FORCEINLINE inline int bwapi_order(int order) {
  namespace OR = BWAPI::Orders::Enum;
  switch (order) {
    case OR::ReaverStop:
    case OR::CarrierStop:
      return OR::Stop;
    case OR::Attack1:
    case OR::Attack2:
    case OR::CarrierAttack:
    case OR::CarrierMoveToAttack:
    case OR::CarrierFight:
    case OR::ReaverAttack:
    case OR::ReaverMoveToAttack:
    case OR::ReaverFight:
    case OR::StayInRange:
    case OR::SuicideUnit:
    case OR::WatchTarget:
    case OR::TowerAttack:
    case OR::TurretAttack:
    case OR::AttackFixedRange:
      return OR::AttackUnit;
    case OR::CarrierHoldPosition:
    case OR::QueenHoldPosition:
    case OR::SuicideHoldPosition:
    case OR::MedicHoldPosition:
    case OR::ReaverHoldPosition:
      return OR::HoldPosition;
    case OR::PlaceProtossBuilding:
    case OR::DroneStartBuild:
    case OR::DroneLand:
      return OR::PlaceBuilding;
    case OR::DroneBuild:
    case OR::IncompleteMorphing:
    case OR::IncompleteWarping:
      return OR::IncompleteBuilding;
    case OR::SuicideLocation:
      return OR::AttackMove;
    case OR::MoveToRepair:
      return OR::Repair;
    case OR::MoveToFireYamatoGun:
      return OR::FireYamatoGun;
    case OR::InitializeArbiter:
      return OR::PlayerGuard;
    case OR::InitializePsiProvider:
      return OR::Nothing;
    case OR::MoveToInfest:
      return OR::CastInfestation;
    case OR::ResetHarvestCollision:
      return OR::ResetCollision;
    case OR::NukePaint:
      return OR::CastNuclearStrike;
    default:
      return order;
  }
}

inline bool bwapi_tech_requires_no_research(int type) {
  return type < BWAPI::TechTypes::Enum::None &&
         BWAPI::TechType(type).whatResearches() == BWAPI::UnitTypes::None;
}

inline bool is_spell_affected_unit(int type, bool lifted) {
  const BWAPI::UnitType unit_type(type);
  return !unit_type.isSpell() && !unit_type.isFlyer() && !lifted;
}

BWRAPI_FORCEINLINE inline bool is_bwapi_idle_order(int order) {
  switch (order) {
    case BWAPI::Orders::Enum::PlayerGuard:
    case BWAPI::Orders::Enum::Guard:
    case BWAPI::Orders::Enum::Stop:
    case BWAPI::Orders::Enum::PickupIdle:
    case BWAPI::Orders::Enum::Nothing:
    case BWAPI::Orders::Enum::Medic:
    case BWAPI::Orders::Enum::Carrier:
    case BWAPI::Orders::Enum::Reaver:
    case BWAPI::Orders::Enum::Critter:
    case BWAPI::Orders::Enum::Neutral:
    case BWAPI::Orders::Enum::TowerGuard:
    case BWAPI::Orders::Enum::Burrowed:
    case BWAPI::Orders::Enum::NukeTrain:
    case BWAPI::Orders::Enum::Larva:
      return true;
    default:
      return false;
  }
}

BWRAPI_FORCEINLINE inline bool is_morphing_order(int order) {
  switch (order) {
    case BWAPI::Orders::Enum::ZergBirth:
    case BWAPI::Orders::Enum::ZergBuildingMorph:
    case BWAPI::Orders::Enum::ZergUnitMorph:
    case BWAPI::Orders::Enum::IncompleteMorphing:
      return true;
    default:
      return false;
  }
}

BWRAPI_FORCEINLINE inline bool is_constructing_order(int order) {
  switch (order) {
    case BWAPI::Orders::Enum::ConstructingBuilding:
    case BWAPI::Orders::Enum::PlaceBuilding:
    case BWAPI::Orders::Enum::DroneBuild:
    case BWAPI::Orders::Enum::DroneStartBuild:
    case BWAPI::Orders::Enum::DroneLand:
    case BWAPI::Orders::Enum::PlaceProtossBuilding:
    case BWAPI::Orders::Enum::CreateProtossBuilding:
    case BWAPI::Orders::Enum::IncompleteBuilding:
    case BWAPI::Orders::Enum::IncompleteWarping:
    case BWAPI::Orders::Enum::IncompleteMorphing:
    case BWAPI::Orders::Enum::BuildNydusExit:
    case BWAPI::Orders::Enum::BuildAddon:
      return true;
    default:
      return false;
  }
}

// UnitUpdate.cpp isTraining: a Nuclear Silo trains while its secondary order trains.
BWRAPI_FORCEINLINE inline bool is_bwapi_training(int type, std::uint8_t type_traits, int secondary_order, bool active_queue_entry) {
  if (type == BWAPI::UnitTypes::Enum::Terran_Nuclear_Silo &&
      secondary_order == BWAPI::Orders::Enum::Train)
    return true;
  return active_queue_entry && (type_traits & kTraitTrainer) != 0;
}

BWRAPI_FORCEINLINE inline bool uses_order_timer_as_ground_cooldown(int type) {
  return type == BWAPI::UnitTypes::Enum::Protoss_Reaver ||
         type == BWAPI::UnitTypes::Enum::Hero_Warbringer;
}

inline bool is_victorious_state(int victory) { return victory == BWR_VICTORY_WON; }
inline bool is_defeated_state(int victory) {
  return victory >= 0 && victory < 32 && (BWR_VICTORY_DEFEATS >> victory & 1) != 0;
}

}  // namespace BWRAPI::Bwapi44
