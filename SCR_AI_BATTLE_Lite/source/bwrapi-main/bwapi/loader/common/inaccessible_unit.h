#pragma once

#include "force_inline.h"

#include <BWAPI/Client/GameData.h>
#include <BWAPI/Order.h>
#include <BWAPI/Position.h>
#include <BWAPI/TechType.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/UpgradeType.h>

#include <algorithm>
#include <iterator>

namespace BWRAPI::Bwapi44Module {

// Resources, acid spores, isGathering and isInvincible are not reset; the caller keeps their last values.
BWRAPI_FORCEINLINE inline void clear_undetected(BWAPI::UnitData& unit) {
  unit.lastHitPoints = unit.hitPoints = unit.shields = 0;
  unit.resourceGroup = unit.killCount = 0;
  unit.defenseMatrixPoints = unit.defenseMatrixTimer = 0;
  unit.ensnareTimer = unit.irradiateTimer = unit.lockdownTimer = unit.maelstromTimer = 0;
  unit.orderTimer = unit.plagueTimer = unit.removeTimer = unit.stasisTimer = unit.stimTimer = 0;
  unit.order = unit.secondaryOrder = BWAPI::Orders::Enum::Unknown;
  unit.buildUnit = -1;
  unit.isTraining = unit.isMorphing = unit.isConstructing = unit.isIdle = false;
  unit.target = unit.orderTarget = -1;
  unit.targetPositionX = unit.orderTargetPositionX = BWAPI::Positions::Unknown.x;
  unit.targetPositionY = unit.orderTargetPositionY = BWAPI::Positions::Unknown.y;
  unit.addon = unit.nydusExit = unit.powerUp = -1;
  unit.isAccelerating = unit.isBeingGathered = unit.isBlind = unit.isBraking = false;
  unit.carryResourceType = 0;
  unit.isLifted = unit.isParasited = unit.isSelected = unit.isUnderStorm = false;
  unit.isPowered = true;
  unit.isStuck = unit.isInterruptible = false;
  unit.buttonset = BWAPI::UnitTypes::Enum::None;
  unit.lastAttackerPlayer = -1;
  unit.recentlyAttacked = false;
  unit.scarabCount = unit.interceptorCount = unit.spiderMineCount = 0;
  unit.carrier = unit.hatchery = -1;
}

BWRAPI_FORCEINLINE inline void clear_inside(BWAPI::UnitData& unit) {
  unit.energy = 0;
  unit.buildType = BWAPI::UnitTypes::Enum::None;
  unit.trainingQueueCount = 0;
  std::fill(std::begin(unit.trainingQueue), std::end(unit.trainingQueue), 0);
  unit.tech = BWAPI::TechTypes::Enum::None;
  unit.upgrade = BWAPI::UpgradeTypes::Enum::None;
  unit.remainingBuildTime = unit.remainingTrainTime = 0;
  unit.remainingResearchTime = unit.remainingUpgradeTime = 0;
  unit.rallyPositionX = BWAPI::Positions::None.x;
  unit.rallyPositionY = BWAPI::Positions::None.y;
  unit.rallyUnit = unit.transport = -1;
  unit.hasNuke = unit.isHallucination = false;
}

// id, clearanceLevel and isAttackFrame keep their last values besides the fields clear_undetected keeps.
inline void reset_inaccessible_unit(BWAPI::UnitData& unit, int neutral) {
  std::fill(std::begin(unit.isVisible), std::end(unit.isVisible), false);
  unit.isDetected = false;
  unit.replayID = 0;
  unit.isUnderDarkSwarm = unit.isUnderDWeb = false;
  unit.positionX = BWAPI::Positions::Unknown.x;
  unit.positionY = BWAPI::Positions::Unknown.y;
  unit.angle = unit.velocityX = unit.velocityY = 0;
  unit.groundWeaponCooldown = unit.airWeaponCooldown = unit.spellCooldown = 0;
  unit.isAttacking = unit.isBurrowed = unit.isCloaked = unit.isCompleted = false;
  unit.isMoving = unit.isStartingAttack = false;
  clear_undetected(unit);
  unit.exists = false;
  unit.player = neutral;
  unit.type = BWAPI::UnitTypes::Enum::Unknown;
  clear_inside(unit);
}

}  // namespace BWRAPI::Bwapi44Module
