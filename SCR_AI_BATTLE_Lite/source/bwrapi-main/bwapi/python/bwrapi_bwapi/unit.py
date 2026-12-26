# SPDX-License-Identifier: LGPL-3.0-only
"""BWAPI Unit over the GameData UnitData row the server fills each frame; `can*` follow Templates.h, which the official client evaluates locally."""

from __future__ import annotations

from typing import TYPE_CHECKING, Callable

from . import _latcom
from .containers import Unitset
from .filters import matches as _matches_predicate
from .interface import Interface
from .api_namespaces import Positions, TilePositions
from .position import Position, TilePosition, _I32_MAX, _approx_distance
from .type_ids import FlagId
from .types import (Errors, Order, Orders, Races, TechType, TechTypes, UnitCommandType, UnitCommandTypes, UnitType,
                    UnitTypes, UpgradeType, UpgradeTypes, WeaponType, WeaponTypes)
from .unit_command import UnitCommand, _UNSET, _to_position, _to_tile_position

if TYPE_CHECKING:
    from .game import Game
    from .player import Player
    from .region import Region

_INTERCEPTOR_CARRIERS = (UnitTypes.Protoss_Carrier, UnitTypes.Hero_Gantrithor)
_NO_TYPE = UnitType()
_NO_POSITION = Positions.None_
_NO_COMMAND = UnitCommand()
_COMMAND_TYPE_QUERIES = (
    "canAttackMove", "canAttackUnit", "canBuild", "canBuildAddon", "canTrain", "canMorph",
    "canResearch", "canUpgrade", "canSetRallyPosition", "canSetRallyUnit", "canMove", "canPatrol",
    "canHoldPosition", "canStop", "canFollow", "canGather", "canReturnCargo", "canRepair",
    "canBurrow", "canUnburrow", "canCloak", "canDecloak", "canSiege", "canUnsiege", "canLift",
    "canLand", "canLoad", "canUnload", "canUnloadAll", "canUnloadAllPosition",
    "canRightClickPosition", "canRightClickUnit", "canHaltConstruction", "canCancelConstruction",
    "canCancelAddon", "canCancelTrain", "canCancelTrainSlot", "canCancelMorph", "canCancelResearch",
    "canCancelUpgrade", "canUseTechWithOrWithoutTarget", "canUseTechWithOrWithoutTarget",
    "canUseTechWithOrWithoutTarget", "canPlaceCOP",
)
_COMMAND_TYPE_COUNT = len(_COMMAND_TYPE_QUERIES)
_UNGROUPED_COMMAND_TYPES = frozenset((
    UnitCommandTypes.Build, UnitCommandTypes.Build_Addon, UnitCommandTypes.Research, UnitCommandTypes.Upgrade,
    UnitCommandTypes.Set_Rally_Position, UnitCommandTypes.Set_Rally_Unit, UnitCommandTypes.Lift,
    UnitCommandTypes.Land, UnitCommandTypes.Unload, UnitCommandTypes.Unload_All,
    UnitCommandTypes.Cancel_Construction, UnitCommandTypes.Cancel_Addon, UnitCommandTypes.Cancel_Train,
    UnitCommandTypes.Cancel_Train_Slot, UnitCommandTypes.Cancel_Research, UnitCommandTypes.Cancel_Upgrade,
    UnitCommandTypes.Place_COP,
))
_GROUPED_QUERY_TYPES = frozenset((
    UnitCommandTypes.Attack_Move, UnitCommandTypes.Attack_Unit, UnitCommandTypes.Move, UnitCommandTypes.Patrol,
    UnitCommandTypes.Right_Click_Position, UnitCommandTypes.Right_Click_Unit,
))
_UNIT_TARGET_COMMAND_TYPES = frozenset((
    UnitCommandTypes.Attack_Unit, UnitCommandTypes.Set_Rally_Unit, UnitCommandTypes.Follow, UnitCommandTypes.Gather,
    UnitCommandTypes.Repair, UnitCommandTypes.Load, UnitCommandTypes.Unload, UnitCommandTypes.Right_Click_Unit,
    UnitCommandTypes.Use_Tech_Unit,
))
_MORPHERS = (
    UnitTypes.Zerg_Hydralisk, UnitTypes.Zerg_Mutalisk, UnitTypes.Zerg_Creep_Colony, UnitTypes.Zerg_Spire,
    UnitTypes.Zerg_Hatchery, UnitTypes.Zerg_Lair, UnitTypes.Zerg_Hive, UnitTypes.Zerg_Larva,
)
_EXTRA_TRAINERS = (
    UnitTypes.Terran_Nuclear_Silo, UnitTypes.Zerg_Hydralisk, UnitTypes.Zerg_Mutalisk, UnitTypes.Zerg_Creep_Colony,
    UnitTypes.Zerg_Spire, UnitTypes.Zerg_Larva,
)
_UNCOMMANDABLE_COMPLETED = (
    UnitTypes.Protoss_Pylon, UnitTypes.Terran_Supply_Depot, UnitTypes.Protoss_Shield_Battery,
    UnitTypes.Terran_Nuclear_Missile,
)
_CARRYING_GAS, _CARRYING_MINERALS = 1, 2
_GAS_ORDERS = frozenset((Orders.Harvest1, Orders.Harvest2, Orders.MoveToGas, Orders.WaitForGas,
                         Orders.HarvestGas, Orders.ReturnGas, Orders.ResetCollision))
_MINERAL_ORDERS = frozenset((Orders.Harvest1, Orders.Harvest2, Orders.MoveToMinerals, Orders.WaitForMinerals,
                             Orders.MiningMinerals, Orders.ReturnMinerals, Orders.ResetCollision))


def _require_position(value) -> None:
    _to_position(value)


def _require_player(player):
    if player is None:
        raise TypeError("a BWAPI target is required")
    return player


class Unit(Interface):
    """A unit, building or resource of the match, backed by its row of the shared unit table.

    Unit objects are created once per unit ID and stay valid for the whole match; check exists() before relying
    on the other values. Positions are in pixels unless a method says tiles.
    """

    __slots__ = ("game", "_id", "_d", "_initial_type", "_initial_position", "_initial_resources",
                 "_initial_hit_points", "_last_command_frame", "_last_command")

    def __init__(self, game: Game, unit_id: int) -> None:
        self.game = game
        self._id = unit_id
        self._d = game._data.units[unit_id]
        self._clear()

    def _clear(self) -> None:
        # Defaults are shared read-only values.
        self._initial_type = _NO_TYPE
        self._initial_resources = 0
        self._initial_hit_points = 0
        self._initial_position = _NO_POSITION
        self._last_command_frame = 0
        self._last_command = _NO_COMMAND
        self._client_info = None
        self._interface_events = None

    def _save_initial_state(self) -> None:
        self._initial_type = self.getType()
        self._initial_position = self.getPosition()
        self._initial_resources = self.getResources()
        self._initial_hit_points = self.getHitPoints()

    def __repr__(self) -> str:
        return f"Unit({self._id}, {self.getType()})"

    def getID(self) -> int:
        """ID of the unit: its index in the unit table, as used by Game.getUnit."""
        return self._id

    def getReplayID(self) -> int:
        """ID the unit has in the replay, as reported by the server."""
        return self._d.replayID

    def getPlayer(self) -> Player | None:
        """Player that owns the unit, or None when the owner is unknown."""
        return self.game.getPlayer(self._d.player)

    def getType(self) -> UnitType:
        """Current type of the unit; it changes when the unit morphs."""
        return UnitType(self._d.type)

    def getPosition(self) -> Position:
        """Center of the unit in pixels."""
        return Position(self._d.positionX, self._d.positionY)

    def getAngle(self) -> float:
        """Direction the unit faces, in radians."""
        return self._d.angle

    def getVelocityX(self) -> float:
        """Horizontal velocity in pixels per frame."""
        return self._d.velocityX

    def getVelocityY(self) -> float:
        """Vertical velocity in pixels per frame."""
        return self._d.velocityY

    def getHitPoints(self) -> int:
        """Current hit points."""
        return self._d.hitPoints

    def getShields(self) -> int:
        """Current shield points."""
        return self._d.shields

    def getEnergy(self) -> int:
        """Current energy."""
        return self._d.energy

    def getResources(self) -> int:
        """Resources left in a mineral field, geyser or refinery; 0 for other units."""
        return self._d.resources

    def getResourceGroup(self) -> int:
        """Index that groups resource fields of the same base together; only meaningful for resources."""
        return self._d.resourceGroup

    def getLastCommandFrame(self) -> int:
        """Frame in which the bot last issued a command to this unit; 0 when it never did."""
        return self._last_command_frame

    def getLastCommand(self) -> UnitCommand:
        """Copy of the last command the bot issued to this unit."""
        return UnitCommand(self._last_command)

    def getLastAttackingPlayer(self) -> Player | None:
        """Player that most recently attacked this unit, or None."""
        return self.game.getPlayer(self._d.lastAttackerPlayer)

    def getInitialType(self) -> UnitType:
        """Type the unit had when the match started; UnitTypes.None_ for units created later."""
        return self._initial_type

    def getInitialPosition(self) -> Position:
        """Position (pixels) at match start; Positions.None_ for units created later."""
        return Position(self._initial_position)

    def getInitialTilePosition(self) -> TilePosition:
        """Top-left tile at match start; TilePositions.None_ for units created later."""
        if self._initial_position == _NO_POSITION:
            return TilePositions.None_
        size = self._initial_type.tileSize()
        return TilePosition(self._initial_position - Position(size.x * 32, size.y * 32) / 2)

    def getInitialHitPoints(self) -> int:
        """Hit points at match start; 0 for units created later."""
        return self._initial_hit_points

    def getInitialResources(self) -> int:
        """Resources at match start; 0 for units created later."""
        return self._initial_resources

    def getKillCount(self) -> int:
        """Number of units this unit has killed."""
        return self._d.killCount

    def getAcidSporeCount(self) -> int:
        """Number of acid spores on the unit."""
        return self._d.acidSporeCount

    def getInterceptorCount(self) -> int:
        """Number of interceptors a Carrier owns, in its hangar or launched."""
        return self._d.interceptorCount

    def getScarabCount(self) -> int:
        """Number of scarabs a Reaver holds."""
        return self._d.scarabCount

    def getSpiderMineCount(self) -> int:
        """Number of spider mines a Vulture holds."""
        return self._d.spiderMineCount

    def getGroundWeaponCooldown(self) -> int:
        """Frames until the ground weapon can attack again; 0 when ready."""
        return self._d.groundWeaponCooldown

    def getAirWeaponCooldown(self) -> int:
        """Frames until the air weapon can attack again; 0 when ready."""
        return self._d.airWeaponCooldown

    def getSpellCooldown(self) -> int:
        """Frames until the unit's special abilities can be used again."""
        return self._d.spellCooldown

    def getDefenseMatrixPoints(self) -> int:
        """Hit points left in the Defensive Matrix on the unit."""
        return self._d.defenseMatrixPoints

    def getDefenseMatrixTimer(self) -> int:
        """Frames left of the Defensive Matrix on the unit."""
        return self._d.defenseMatrixTimer

    def getEnsnareTimer(self) -> int:
        """Frames left of Ensnare on the unit."""
        return self._d.ensnareTimer

    def getIrradiateTimer(self) -> int:
        """Frames left of Irradiate on the unit."""
        return self._d.irradiateTimer

    def getLockdownTimer(self) -> int:
        """Frames left of Lockdown on the unit."""
        return self._d.lockdownTimer

    def getMaelstromTimer(self) -> int:
        """Frames left of Maelstrom on the unit."""
        return self._d.maelstromTimer

    def getOrderTimer(self) -> int:
        """Frames on the internal timer of the unit's current order; its meaning depends on the order."""
        return self._d.orderTimer

    def getPlagueTimer(self) -> int:
        """Frames left of Plague on the unit."""
        return self._d.plagueTimer

    def getRemoveTimer(self) -> int:
        """Frames until a timed unit (such as a Broodling, Dark Swarm, Disruption Web or Scanner Sweep) or a
        hallucination is removed."""
        return self._d.removeTimer

    def getStasisTimer(self) -> int:
        """Frames left of Stasis Field on the unit."""
        return self._d.stasisTimer

    def getStimTimer(self) -> int:
        """Frames left of Stim Packs on the unit."""
        return self._d.stimTimer

    def getBuildType(self) -> UnitType:
        """Unit type this unit is currently building or morphing into; UnitTypes.None_ when none."""
        return UnitType(self._d.buildType)

    def getTrainingQueue(self) -> list[UnitType]:
        """Unit types in the training queue; the first entry is in production."""
        data = self._d
        return [UnitType(data.trainingQueue[i]) for i in range(data.trainingQueueCount)]

    def getTech(self) -> TechType:
        """Tech type the unit is currently researching."""
        return TechType(self._d.tech)

    def getUpgrade(self) -> UpgradeType:
        """Upgrade type the unit is currently researching."""
        return UpgradeType(self._d.upgrade)

    def getRemainingBuildTime(self) -> int:
        """Frames until the unit under construction or morphing is finished."""
        return self._d.remainingBuildTime

    def getRemainingTrainTime(self) -> int:
        """Frames until the current training is finished."""
        return self._d.remainingTrainTime

    def getRemainingResearchTime(self) -> int:
        """Frames until the current research is finished."""
        return self._d.remainingResearchTime

    def getRemainingUpgradeTime(self) -> int:
        """Frames until the current upgrade is finished."""
        return self._d.remainingUpgradeTime

    def getBuildUnit(self) -> Unit | None:
        """Worker that is constructing this unit, or the unit this worker is constructing; None when there is none."""
        return self.game.getUnit(self._d.buildUnit)

    def getTarget(self) -> Unit | None:
        """Unit this unit is currently targeting, or None."""
        return self.game.getUnit(self._d.target)

    def getTargetPosition(self) -> Position:
        """Position (pixels) this unit is currently moving or attacking towards."""
        return Position(self._d.targetPositionX, self._d.targetPositionY)

    def getOrder(self) -> Order:
        """Current primary order of the unit."""
        return Order(self._d.order)

    def getOrderTarget(self) -> Unit | None:
        """Target unit of the current order, or None."""
        return self.game.getUnit(self._d.orderTarget)

    def getOrderTargetPosition(self) -> Position:
        """Target position (pixels) of the current order."""
        return Position(self._d.orderTargetPositionX, self._d.orderTargetPositionY)

    def getSecondaryOrder(self) -> Order:
        """Current secondary order of the unit, such as cloaking."""
        return Order(self._d.secondaryOrder)

    def getRallyPosition(self) -> Position:
        """Rally point position (pixels) of a production building."""
        return Position(self._d.rallyPositionX, self._d.rallyPositionY)

    def getRallyUnit(self) -> Unit | None:
        """Unit this building rallies to, or None."""
        return self.game.getUnit(self._d.rallyUnit)

    def getAddon(self) -> Unit | None:
        """Addon attached to this building, or None."""
        return self.game.getUnit(self._d.addon)

    def getNydusExit(self) -> Unit | None:
        """Nydus Canal this canal is connected to, or None."""
        return self.game.getUnit(self._d.nydusExit)

    def getPowerUp(self) -> Unit | None:
        """Powerup (such as a flag) this worker carries, or None."""
        return self.game.getUnit(self._d.powerUp)

    def getTransport(self) -> Unit | None:
        """Transport (Dropship, Shuttle, Overlord, Bunker, ...) this unit is loaded in, or None."""
        return self.game.getUnit(self._d.transport)

    def getLoadedUnits(self) -> Unitset:
        """Units loaded into this transport, as a new set."""
        return Unitset(self.game._loaded.get(self, ()))

    def getCarrier(self) -> Unit | None:
        """Carrier that owns this interceptor, or None."""
        return self.game.getUnit(self._d.carrier)

    def getInterceptors(self) -> Unitset:
        """Interceptors that belong to this Carrier, as a new set; empty for other unit types."""
        if self.getType() not in _INTERCEPTOR_CARRIERS:
            return Unitset()
        return Unitset(self.game._connected.get(self, ()))

    def getHatchery(self) -> Unit | None:
        """Hatchery, Lair or Hive this larva belongs to, or None."""
        return self.game.getUnit(self._d.hatchery)

    def getLarva(self) -> Unitset:
        """Larva that belong to this Hatchery, Lair or Hive, as a new set; empty for other unit types."""
        if not self.getType().producesLarva():
            return Unitset()
        return Unitset(self.game._connected.get(self, ()))

    def exists(self) -> bool:
        """True when the unit exists in the bot's view of the game; False for destroyed units and units the bot
        cannot access."""
        return self._d.exists

    def hasNuke(self) -> bool:
        """True when this Nuclear Silo holds a nuclear missile."""
        return self._d.hasNuke

    def isAccelerating(self) -> bool:
        """True while the unit is speeding up."""
        return self._d.isAccelerating

    def isAttacking(self) -> bool:
        """True while the unit is attacking."""
        return self._d.isAttacking

    def isAttackFrame(self) -> bool:
        """True while the unit is in the attack frame of its attack animation."""
        return self._d.isAttackFrame

    def isBeingGathered(self) -> bool:
        """True while a worker is gathering from this resource."""
        return self._d.isBeingGathered

    def isBeingHealed(self) -> bool:
        """True when this completed Terran unit gained hit points since the previous frame."""
        data = self._d
        return self.getType().getRace() == Races.Terran and data.isCompleted and data.hitPoints > data.lastHitPoints

    def isBlind(self) -> bool:
        """True while the unit is blinded by Optical Flare."""
        return self._d.isBlind

    def isBraking(self) -> bool:
        """True while the unit is slowing down."""
        return self._d.isBraking

    def isBurrowed(self) -> bool:
        """True while the unit is burrowed."""
        return self._d.isBurrowed

    def isCarryingGas(self) -> bool:
        """True while the unit carries vespene gas."""
        return self._d.carryResourceType == _CARRYING_GAS

    def isCarryingMinerals(self) -> bool:
        """True while the unit carries minerals."""
        return self._d.carryResourceType == _CARRYING_MINERALS

    def isCloaked(self) -> bool:
        """True while the unit is cloaked."""
        return self._d.isCloaked

    def isCompleted(self) -> bool:
        """True when construction, training or morphing of the unit is finished."""
        return self._d.isCompleted

    def isConstructing(self) -> bool:
        """True while the unit is constructing or being constructed."""
        return self._d.isConstructing

    def isDetected(self) -> bool:
        """False when the unit is hidden from the bot because it is cloaked or burrowed and no detector sees it."""
        return self._d.isDetected

    def isGatheringGas(self) -> bool:
        """True while the unit is on its way to, harvesting or returning vespene gas."""
        data = self._d
        if not data.isGathering or data.order not in _GAS_ORDERS:
            return False
        if data.order == Orders.ResetCollision:
            return data.carryResourceType == _CARRYING_GAS
        if data.order in (Orders.WaitForGas, Orders.HarvestGas, Orders.ReturnGas):
            return True
        player = self.getPlayer()
        for target in (self.getTarget(), self.getOrderTarget()):
            if (target is not None and target.exists() and target.isCompleted() and target.getPlayer() is player
                    and target.getType() != UnitTypes.Resource_Vespene_Geyser
                    and (target.getType().isRefinery() or target.getType().isResourceDepot())):
                return True
        return False

    def isGatheringMinerals(self) -> bool:
        """True while the unit is on its way to, mining or returning minerals."""
        data = self._d
        if not data.isGathering or data.order not in _MINERAL_ORDERS:
            return False
        if data.order == Orders.ResetCollision:
            return data.carryResourceType == _CARRYING_MINERALS
        if data.order in (Orders.WaitForMinerals, Orders.MiningMinerals, Orders.ReturnMinerals):
            return True
        player = self.getPlayer()
        for target in (self.getTarget(), self.getOrderTarget()):
            if target is not None and target.exists() and (
                    target.getType().isMineralField()
                    or (target.isCompleted() and target.getPlayer() is player and target.getType().isResourceDepot())):
                return True
        return False

    def isHallucination(self) -> bool:
        """True when the unit is a hallucination."""
        return self._d.isHallucination

    def isIdle(self) -> bool:
        """True when the unit has nothing to do."""
        return self._d.isIdle

    def isInterruptible(self) -> bool:
        """True when the unit's current order can be interrupted."""
        return self._d.isInterruptible

    def isInvincible(self) -> bool:
        """True when the unit cannot be damaged."""
        return self._d.isInvincible

    def isLifted(self) -> bool:
        """True while a Terran building is lifted off."""
        return self._d.isLifted

    def isMorphing(self) -> bool:
        """True while the unit is morphing."""
        return self._d.isMorphing

    def isMoving(self) -> bool:
        """True while the unit is moving."""
        return self._d.isMoving

    def isParasited(self) -> bool:
        """True while the unit is infested with a Parasite."""
        return self._d.isParasited

    def isSelected(self) -> bool:
        """True while the local player has the unit selected."""
        return self._d.isSelected

    def isStartingAttack(self) -> bool:
        """True in the frame in which the unit begins an attack."""
        return self._d.isStartingAttack

    def isStuck(self) -> bool:
        """True while the unit is stuck and cannot move."""
        return self._d.isStuck

    def isTraining(self) -> bool:
        """True while the unit is training units."""
        return self._d.isTraining

    def isUnderAttack(self) -> bool:
        """True when the unit was attacked recently."""
        return self._d.recentlyAttacked

    def isUnderDarkSwarm(self) -> bool:
        """True while the unit is under a Dark Swarm."""
        return self._d.isUnderDarkSwarm

    def isUnderDisruptionWeb(self) -> bool:
        """True while the unit is under a Disruption Web."""
        return self._d.isUnderDWeb

    def isUnderStorm(self) -> bool:
        """True while the unit is in a Psionic Storm."""
        return self._d.isUnderStorm

    def isPowered(self) -> bool:
        """True when the unit is powered (always True for units that need no power)."""
        return self._d.isPowered

    def isVisible(self, player: Player | None = None) -> bool:
        """True when the unit is visible to player; by default the local player, or any player when there is none."""
        visible = self._d.isVisible
        if player is None:
            player = self.game.self()
            if player is None:
                return any(visible)
        player_id = player.getID()
        return 0 <= player_id < len(visible) and visible[player_id]

    def getTilePosition(self) -> TilePosition:
        """Top-left build tile of the unit's footprint."""
        kind = self.getType()
        data = self._d
        return TilePosition(abs(data.positionX - kind.tileWidth() * 32 // 2) // 32,
                            abs(data.positionY - kind.tileHeight() * 32 // 2) // 32)

    def getLeft(self) -> int:
        """Left edge of the unit's bounding box, in pixels."""
        return self._d.positionX - self.getType().dimensionLeft()

    def getTop(self) -> int:
        """Top edge of the unit's bounding box, in pixels."""
        return self._d.positionY - self.getType().dimensionUp()

    def getRight(self) -> int:
        """Right edge of the unit's bounding box, in pixels."""
        return self._d.positionX + self.getType().dimensionRight()

    def getBottom(self) -> int:
        """Bottom edge of the unit's bounding box, in pixels."""
        return self._d.positionY + self.getType().dimensionDown()

    def getDistance(self, target: Position | Unit) -> int:
        """Approximate pixel distance between the edges of this unit and target (a Unit or a Position); 0 when they
        overlap or touch, 2147483647 when either does not exist or the position is outside the map."""
        if isinstance(target, Unit):
            return self._distance_to_unit(target)
        position = _to_position(target)
        if not self.exists() or not self.game._valid_position(position.x, position.y):
            return _I32_MAX
        x = self.getLeft() - position.x
        if x < 0:
            x = max(position.x - (self.getRight() + 1), 0)
        y = self.getTop() - position.y
        if y < 0:
            y = max(position.y - (self.getBottom() + 1), 0)
        return _approx_distance(x, y)

    def _distance_to_unit(self, target: Unit) -> int:
        if not self.exists() or target is None or not target.exists():
            return _I32_MAX
        if self is target:
            return 0
        x = self.getLeft() - (target.getRight() + 1)
        if x < 0:
            x = max(target.getLeft() - 1 - self.getRight(), 0)
        y = self.getTop() - (target.getBottom() + 1)
        if y < 0:
            y = max(target.getTop() - 1 - self.getBottom(), 0)
        return _approx_distance(x, y)

    def hasPath(self, target: Position | Unit) -> bool:
        """True when this unit can reach target (a Unit or a Position): flying units always can, ground units need
        a walkable connection. Failures are set as last error."""
        game = self.game
        game.setLastError()
        if target is None:
            return game.setLastError(Errors.Invalid_Parameter)
        if isinstance(target, Unit):
            if not target.exists():
                return game.setLastError(Errors.Unit_Not_Visible)
            target = target.getPosition()
        target = _to_position(target)
        if not game._valid_position(target.x, target.y):
            return game.setLastError(Errors.Invalid_Parameter)
        if self.isFlying():
            return True
        if not self.exists():
            return game.setLastError(Errors.Unit_Not_Visible)
        left, top, right, bottom = self.getLeft(), self.getTop(), self.getRight(), self.getBottom()
        return any(game.hasPath(source, target) for source in (
            self.getPosition(), Position(left, top), Position(right, top), Position(left, bottom),
            Position(right, bottom)))

    def getRegion(self) -> Region | None:
        """Region containing the unit's position, or None."""
        return self.game.getRegionAt(self.getPosition())

    def getUnitsInRadius(self, radius: int, pred: Callable[[Unit], object] | None = None) -> Unitset:
        """Other units whose distance to this unit is at most radius pixels and that match pred, as a new set."""
        if not self.exists():
            return Unitset()
        return self.game.getUnitsInRectangle(
            self.getLeft() - radius, self.getTop() - radius, self.getRight() + radius, self.getBottom() + radius,
            lambda unit: unit is not self and self.getDistance(unit) <= radius and _matches_predicate(unit, pred))

    def getClosestUnit(self, pred: Callable[[Unit], object] | None = None, radius: int = 999999) -> Unit | None:
        """Closest other unit within radius pixels that matches pred, or None."""
        if not self.exists():
            return None
        return self.game.getClosestUnitInRectangle(
            self.getPosition(),
            lambda unit: unit is not self and self.getDistance(unit) <= radius and _matches_predicate(unit, pred),
            self.getLeft() - radius, self.getTop() - radius, self.getRight() + radius, self.getBottom() + radius)

    def isBeingConstructed(self) -> bool:
        """True while the unit is being built or is morphing."""
        if self.isMorphing():
            return True
        if self.isCompleted():
            return False
        if self.getType().getRace() != Races.Terran:
            return True
        return self.getBuildUnit() is not None

    def isDefenseMatrixed(self) -> bool:
        """True while the unit has a Defensive Matrix."""
        return self._d.defenseMatrixTimer != 0

    def isEnsnared(self) -> bool:
        """True while the unit is ensnared."""
        return self._d.ensnareTimer != 0

    def isFollowing(self) -> bool:
        """True when the unit's current order is Follow."""
        return self._d.order == Orders.Follow

    def isFlying(self) -> bool:
        """True for flying units and lifted buildings."""
        return self.getType().isFlyer() or self._d.isLifted

    def isHoldingPosition(self) -> bool:
        """True when the unit's current order is Hold Position."""
        return self._d.order == Orders.HoldPosition

    def isIrradiated(self) -> bool:
        """True while the unit is irradiated."""
        return self._d.irradiateTimer != 0

    def isLoaded(self) -> bool:
        """True when the unit is inside a transport."""
        return self.getTransport() is not None

    def isLockedDown(self) -> bool:
        """True while the unit is locked down."""
        return self._d.lockdownTimer != 0

    def isMaelstrommed(self) -> bool:
        """True while the unit is under the effect of Maelstrom."""
        return self._d.maelstromTimer != 0

    def isPatrolling(self) -> bool:
        """True when the unit's current order is Patrol."""
        return self._d.order == Orders.Patrol

    def isPlagued(self) -> bool:
        """True while the unit is plagued."""
        return self._d.plagueTimer != 0

    def isRepairing(self) -> bool:
        """True when the unit's current order is Repair."""
        return self._d.order == Orders.Repair

    def isResearching(self) -> bool:
        """True when the unit's current order is Research."""
        return self._d.order == Orders.ResearchTech

    def isSieged(self) -> bool:
        """True when the unit is a Siege Tank (or the hero tank) in siege mode."""
        return self._d.type in (UnitTypes.Terran_Siege_Tank_Siege_Mode, UnitTypes.Hero_Edmund_Duke_Siege_Mode)

    def isStasised(self) -> bool:
        """True while the unit is inside a Stasis Field."""
        return self._d.stasisTimer != 0

    def isStimmed(self) -> bool:
        """True while the unit is under Stim Packs."""
        return self._d.stimTimer != 0

    def isUpgrading(self) -> bool:
        """True when the unit's current order is Upgrade."""
        return self._d.order == Orders.Upgrade

    def getSpaceRemaining(self) -> int:
        """Free transport space of this unit: the space it provides minus the space needed by its loaded units."""
        space = self.getType().spaceProvided()
        for unit in self.game._loaded.get(self, ()):
            space -= unit.getType().spaceRequired()
        return max(space, 0)

    def issueCommand(self, command: UnitCommand) -> bool:
        """Issues a UnitCommand to this unit; False when canIssueCommand rejects it. Train and morph commands given
        to a larva producer go to one of its free larva."""
        if not self.canIssueCommand(command):
            return False
        command = UnitCommand(command)
        command.unit = self
        if (int(command.type) in (UnitCommandTypes.Train, UnitCommandTypes.Morph) and self.getType().producesLarva()
                and command.getUnitType().whatBuilds()[0] == UnitTypes.Zerg_Larva):
            for larva in self.getLarva():
                if not larva.isConstructing() and larva.isCompleted() and larva.canCommand():
                    command.unit = larva
                    break
            else:
                return False
        game = self.game
        target = command.target
        game._add_unit_command(int(command.type), command.unit.getID(),
                               -1 if target is None else target.getID(), command.x, command.y, command.extra)
        _latcom.execute(game, command)
        self._last_command_frame = game.getFrameCount()
        self._last_command = command
        return True

    def _issue(self, factory: str, *args) -> bool:
        return self.issueCommand(getattr(UnitCommand, factory)(self, *args))

    def attack(self, target: Position | Unit, shiftQueueCommand: bool = False) -> bool:
        """Attack-moves to a Position or attacks a Unit; shiftQueueCommand queues the order behind the current
        ones."""
        return self._issue("attack", target, shiftQueueCommand)

    def build(self, type: UnitType, target: TilePosition | None = None) -> bool:
        """Builds type with its top-left tile at the tile position target; without a valid target it trains type
        instead."""
        if target is None or _to_tile_position(target) == TilePositions.None_:
            return self.train(type)
        return self._issue("build", target, type)

    def buildAddon(self, type: UnitType) -> bool:
        """Builds the addon type on this building."""
        return self._issue("buildAddon", type)

    def train(self, type: UnitType | None = None) -> bool:
        """Trains a unit of type; without a type a Carrier trains an Interceptor and a Reaver a Scarab."""
        type = UnitType(type)
        if type == UnitTypes.None_:
            if self.getType() in _INTERCEPTOR_CARRIERS:
                type = UnitTypes.Protoss_Interceptor
            elif self.getType() in (UnitTypes.Protoss_Reaver, UnitTypes.Hero_Warbringer):
                type = UnitTypes.Protoss_Scarab
        return self._issue("train", type)

    def morph(self, type: UnitType) -> bool:
        """Morphs the unit into type."""
        return self._issue("morph", type)

    def research(self, tech: TechType) -> bool:
        """Starts researching tech."""
        return self._issue("research", tech)

    def upgrade(self, upgrade: UpgradeType) -> bool:
        """Starts the next level of upgrade."""
        return self._issue("upgrade", upgrade)

    def setRallyPoint(self, target: Position | Unit) -> bool:
        """Sets the rally point to a Position or a Unit."""
        return self._issue("setRallyPoint", target)

    def move(self, target: Position, shiftQueueCommand: bool = False) -> bool:
        """Moves to a Position; shiftQueueCommand queues the order behind the current ones."""
        return self._issue("move", target, shiftQueueCommand)

    def patrol(self, target: Position, shiftQueueCommand: bool = False) -> bool:
        """Patrols between the current position and a Position; shiftQueueCommand queues the order."""
        return self._issue("patrol", target, shiftQueueCommand)

    def holdPosition(self, shiftQueueCommand: bool = False) -> bool:
        """Holds the current position; shiftQueueCommand queues the order."""
        return self._issue("holdPosition", shiftQueueCommand)

    def stop(self, shiftQueueCommand: bool = False) -> bool:
        """Stops the unit; shiftQueueCommand queues the order."""
        return self._issue("stop", shiftQueueCommand)

    def follow(self, target: Unit, shiftQueueCommand: bool = False) -> bool:
        """Follows a Unit; shiftQueueCommand queues the order."""
        return self._issue("follow", target, shiftQueueCommand)

    def gather(self, target: Unit, shiftQueueCommand: bool = False) -> bool:
        """Gathers from a resource Unit; shiftQueueCommand queues the order."""
        return self._issue("gather", target, shiftQueueCommand)

    def returnCargo(self, shiftQueueCommand: bool = False) -> bool:
        """Returns carried minerals or gas to a resource depot; shiftQueueCommand queues the order."""
        return self._issue("returnCargo", shiftQueueCommand)

    def repair(self, target: Unit, shiftQueueCommand: bool = False) -> bool:
        """Repairs a Unit; shiftQueueCommand queues the order."""
        return self._issue("repair", target, shiftQueueCommand)

    def burrow(self) -> bool:
        """Burrows the unit."""
        return self._issue("burrow")

    def unburrow(self) -> bool:
        """Unburrows the unit."""
        return self._issue("unburrow")

    def cloak(self) -> bool:
        """Cloaks the unit."""
        return self._issue("cloak")

    def decloak(self) -> bool:
        """Removes the unit's cloak."""
        return self._issue("decloak")

    def siege(self) -> bool:
        """Puts a Siege Tank into siege mode."""
        return self._issue("siege")

    def unsiege(self) -> bool:
        """Takes a Siege Tank out of siege mode."""
        return self._issue("unsiege")

    def lift(self) -> bool:
        """Lifts a Terran building off the ground."""
        return self._issue("lift")

    def land(self, target: TilePosition) -> bool:
        """Lands a lifted Terran building with its top-left at the tile position target."""
        return self._issue("land", target)

    def load(self, target: Unit, shiftQueueCommand: bool = False) -> bool:
        """Loads the Unit target into this transport, or makes this unit enter the transport target;
        shiftQueueCommand queues the order."""
        return self._issue("load", target, shiftQueueCommand)

    def unload(self, target: Unit) -> bool:
        """Unloads the loaded Unit target."""
        return self._issue("unload", target)

    def unloadAll(self, target: Position | bool | None = None, shiftQueueCommand: bool = False) -> bool:
        """Unloads all loaded units, at the Position target when one is given; shiftQueueCommand queues the order."""
        if type(target) is bool:
            target, shiftQueueCommand = None, target
        return self._issue("unloadAll", target, shiftQueueCommand)

    def rightClick(self, target: Position | Unit, shiftQueueCommand: bool = False) -> bool:
        """Right-clicks a Position or Unit, which the game turns into the matching order; shiftQueueCommand queues
        it."""
        return self._issue("rightClick", target, shiftQueueCommand)

    def haltConstruction(self) -> bool:
        """Stops this Terran worker constructing its building."""
        return self._issue("haltConstruction")

    def cancelConstruction(self) -> bool:
        """Cancels the construction of this building."""
        return self._issue("cancelConstruction")

    def cancelAddon(self) -> bool:
        """Cancels the addon under construction."""
        return self._issue("cancelAddon")

    def cancelTrain(self, slot: int = -2) -> bool:
        """Removes the unit in training queue slot from the queue; -2 (the default) removes the last one."""
        return self._issue("cancelTrain", slot)

    def cancelMorph(self) -> bool:
        """Cancels the current morph."""
        return self._issue("cancelMorph")

    def cancelResearch(self) -> bool:
        """Cancels the current research."""
        return self._issue("cancelResearch")

    def cancelUpgrade(self) -> bool:
        """Cancels the current upgrade."""
        return self._issue("cancelUpgrade")

    def useTech(self, tech: TechType, target: Position | Unit | None = None) -> bool:
        """Uses the tech ability, on target (a Unit or a Position) when one is given."""
        if target is None:
            return self._issue("useTech", tech)
        return self._issue("useTech", tech, target)

    def placeCOP(self, target: TilePosition) -> bool:
        """Places a flag beacon's Center of Power at the tile position target."""
        return self._issue("placeCOP", target)

    def _can_order_state(self, expected_order: int, check_commandibility: bool) -> bool:
        if not self._can_query_start(check_commandibility):
            return False
        if self._d.order != expected_order:
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canIssueCommand(self, command: UnitCommand, checkCanUseTechPositionOnPositions=True,
                        checkCanUseTechUnitOnUnits=True, checkCanBuildUnitType=True, checkCanTargetUnit=True,
                        checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can carry out the UnitCommand: the command type is allowed and its target is valid.
        The check* flags switch off single sub-checks; failures are set as last error."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCanIssueCommandType and not self.canIssueCommandType(command.type, False):
            return False
        return self._can_command_target(command, checkCanUseTechPositionOnPositions, checkCanUseTechUnitOnUnits,
                                        checkCanBuildUnitType, checkCanTargetUnit, False)

    def canIssueCommandGrouped(self, command: UnitCommand, checkCanUseTechPositionOnPositions=True,
                               checkCanUseTechUnitOnUnits=True, checkCanTargetUnit=True, checkCanIssueCommandType=True,
                               checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant of canIssueCommand: whether the command works when issued to a group of units."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCommandibilityGrouped and not self.canCommandGrouped(False):
            return False
        if checkCanIssueCommandType and not self.canIssueCommandTypeGrouped(command.type, False, False):
            return False
        return self._can_command_target(command, checkCanUseTechPositionOnPositions, checkCanUseTechUnitOnUnits,
                                        False, checkCanTargetUnit, True)

    def _can_command_target(self, command, tech_position, tech_unit, build_type, target_check, grouped):
        ct = int(command.type)
        if grouped and ct in _UNGROUPED_COMMAND_TYPES:
            return False
        if ct in _UNIT_TARGET_COMMAND_TYPES:
            target = command.target
            if ct == UnitCommandTypes.Unload:
                return self.canUnload(target, target_check, False, False, False)
            if ct == UnitCommandTypes.Use_Tech_Unit:
                return self.canUseTechUnit(command.getTechType(), target, target_check, tech_unit, False, False)
            method = _COMMAND_TYPE_QUERIES[ct]
            if grouped and ct in (UnitCommandTypes.Attack_Unit, UnitCommandTypes.Right_Click_Unit):
                return getattr(self, method + "Grouped")(target, target_check, False, False, False)
            return getattr(self, method)(target, target_check, False, False)
        if ct == UnitCommandTypes.Build:
            return self.canBuild(command.getUnitType(), command.getTargetTilePosition(), build_type, False, False)
        if ct in (UnitCommandTypes.Build_Addon, UnitCommandTypes.Train, UnitCommandTypes.Morph):
            return getattr(self, _COMMAND_TYPE_QUERIES[ct])(command.getUnitType(), False, False)
        if ct == UnitCommandTypes.Research:
            return self.game.canResearch(command.getTechType(), self, False)
        if ct == UnitCommandTypes.Upgrade:
            return self.game.canUpgrade(command.getUpgradeType(), self, False)
        if ct in (UnitCommandTypes.Land, UnitCommandTypes.Place_COP):
            return getattr(self, _COMMAND_TYPE_QUERIES[ct])(command.getTargetTilePosition(), False, False)
        if ct == UnitCommandTypes.Unload_All_Position:
            return self.canUnloadAllPosition(command.getTargetPosition(), False, False)
        if ct == UnitCommandTypes.Cancel_Train_Slot:
            return self.canCancelTrainSlot(command.extra, False, False)
        if ct == UnitCommandTypes.Use_Tech:
            return self.canUseTechWithoutTarget(command.getTechType(), False, False)
        if ct == UnitCommandTypes.Use_Tech_Position:
            return self.canUseTechPosition(command.getTechType(), command.getTargetPosition(), tech_position,
                                           False, False)
        return True

    def canCommand(self) -> bool:
        """True when the bot can give this unit orders: it is the local player's, exists, is not disabled
        (lockdown, stasis, maelstrom, no power), not loaded, and of a type that takes orders. Otherwise sets the
        reason as the last error and returns False."""
        self.game.setLastError()
        if self.getPlayer() is not self.game.self():
            return self.game.setLastError(Errors.Unit_Not_Owned)
        if not self.exists():
            return self.game.setLastError(Errors.Unit_Does_Not_Exist)
        if (self.isLockedDown() or self.isMaelstrommed() or self.isStasised()
                or not self.isPowered() or self.getOrder() == Orders.ZergBirth or self.isLoaded()):
            if not self.getType().producesLarva():
                return self.game.setLastError(Errors.Unit_Busy)
            for larva in self.getLarva():
                if larva.canCommand():
                    return self.game.setLastError()
            return self.game.setLastError(Errors.Unit_Busy)
        unit_type = self.getType()
        if unit_type in (UnitTypes.Protoss_Interceptor, UnitTypes.Terran_Vulture_Spider_Mine, UnitTypes.Spell_Scanner_Sweep, UnitTypes.Special_Map_Revealer):
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if self.isCompleted() and (unit_type in _UNCOMMANDABLE_COMPLETED or unit_type.isResourceContainer()
                or unit_type.isPowerup() or (unit_type.isSpecialBuilding() and not unit_type.isFlagBeacon())):
            return self.game.setLastError(Errors.Incompatible_State)
        if not self.isCompleted() and not unit_type.isBuilding() and not self.isMorphing():
            return self.game.setLastError(Errors.Incompatible_State)
        return self.game.setLastError()

    def canTargetUnit(self, targetUnit: Unit, checkCommandibility=True) -> bool:
        """True when targetUnit can be targeted by commands: it exists, is visible (or complete map information is
        enabled) and is of a targetable type. Failures are set as last error. With checkCommandibility the unit
        must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if targetUnit is None or targetUnit.game is not self.game or not targetUnit.exists():
            return self.game.setLastError(Errors.Unit_Does_Not_Exist)
        return targetUnit.isTargetable()

    def isTargetable(self) -> bool:
        """True when this unit can be targeted by other units' commands; failures are set as last error."""
        if not self.exists():
            return self.game.setLastError(Errors.Unit_Does_Not_Exist)
        if not self.isVisible() and not self.game.isFlagEnabled(FlagId.COMPLETE_MAP_INFORMATION):
            return False
        if (not self.isCompleted() and not self.getType().isBuilding()
                and not self.isMorphing() and self.getType() not in (UnitTypes.Protoss_Archon, UnitTypes.Protoss_Dark_Archon)):
            return self.game.setLastError(Errors.Incompatible_State)
        if self.getType() in (UnitTypes.Spell_Scanner_Sweep, UnitTypes.Spell_Dark_Swarm, UnitTypes.Spell_Disruption_Web, UnitTypes.Special_Map_Revealer):
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return True

    def canAttackMove(self, checkCommandibility=True) -> bool:
        """True when this unit can attack-move; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        return (self.getType() == UnitTypes.Terran_Medic or self.canAttackUnit(False)) and self.canMove(False)

    def canAttackMoveGrouped(self, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can attack-move as part of a group order; otherwise sets the reason
        as the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCommandibilityGrouped and not self.canCommandGrouped(False):
            return False
        if not self.getType().canMove() and self.getType() not in (UnitTypes.Terran_Siege_Tank_Siege_Mode, UnitTypes.Zerg_Cocoon, UnitTypes.Zerg_Lurker_Egg):
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return True

    def canAttackUnit(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                      checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can attack a unit; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target unit it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            kind = self.getType()
            if not kind.isBuilding() and not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if kind.groundWeapon() == WeaponTypes.None_ and kind.airWeapon() == WeaponTypes.None_:
                if kind in _INTERCEPTOR_CARRIERS:
                    if self.getInterceptorCount() <= 0:
                        return self.game.setLastError(Errors.Unable_To_Hit)
                elif kind in (UnitTypes.Protoss_Reaver, UnitTypes.Hero_Warbringer):
                    if self.getScarabCount() <= 0:
                        return self.game.setLastError(Errors.Unable_To_Hit)
                else:
                    return self.game.setLastError(Errors.Unable_To_Hit)
            if (kind == UnitTypes.Zerg_Lurker and not self.isBurrowed()) or (kind != UnitTypes.Zerg_Lurker and self.isBurrowed()):
                return self.game.setLastError(Errors.Unable_To_Hit)
            if not self.isCompleted():
                return self.game.setLastError(Errors.Incompatible_State)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            return True
        if ci and not self.canAttackUnit(False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        if targetUnit.isInvincible():
            return self.game.setLastError(Errors.Unable_To_Hit)
        kind = self.getType()
        airborne = targetUnit.isFlying()
        weapon = kind.airWeapon() if airborne else kind.groundWeapon()
        if weapon == WeaponTypes.None_:
            if kind in (UnitTypes.Protoss_Reaver, UnitTypes.Hero_Warbringer):
                if airborne:
                    # BWAPI 4.4 only sets the Error here and continues.
                    self.game.setLastError(Errors.Unable_To_Hit)
            elif kind not in _INTERCEPTOR_CARRIERS:
                return self.game.setLastError(Errors.Unable_To_Hit)
        if not kind.canMove() and not self.isInWeaponRange(targetUnit):
            return self.game.setLastError(Errors.Out_Of_Range)
        if kind == UnitTypes.Zerg_Lurker and not self.isInWeaponRange(targetUnit):
            return self.game.setLastError(Errors.Out_Of_Range)
        return self.game.setLastError(Errors.Invalid_Parameter) if targetUnit is self else True

    def canAttackUnitGrouped(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                             checkCanIssueCommandType=True, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can attack a unit as part of a group order; otherwise sets the
        reason as the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped(). Without a target it asks whether the unit can attack units at all."""
        targeted, (ct, ci, cg, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType,
                                                               checkCommandibilityGrouped, checkCommandibility), 2)
        if not self._can_query_start(cc):
            return False
        if cg and not self.canCommandGrouped(False):
            return False
        if not targeted:
            if not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            kind = self.getType()
            if not kind.canMove() and kind != UnitTypes.Terran_Siege_Tank_Siege_Mode:
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if not self.isCompleted():
                return self.game.setLastError(Errors.Incompatible_State)
            if (kind == UnitTypes.Zerg_Lurker and not self.isBurrowed()) or (kind != UnitTypes.Zerg_Lurker and self.isBurrowed()):
                return self.game.setLastError(Errors.Unable_To_Hit)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            return True
        if ci and not self.canAttackUnitGrouped(False, False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        if targetUnit.isInvincible():
            return self.game.setLastError(Errors.Unable_To_Hit)
        kind = self.getType()
        if kind == UnitTypes.Zerg_Lurker and not self.isInWeaponRange(targetUnit):
            return self.game.setLastError(Errors.Out_Of_Range)
        if kind == UnitTypes.Zerg_Queen and (targetUnit.getType() != UnitTypes.Terran_Command_Center or targetUnit.getHitPoints() >= 750 or targetUnit.getHitPoints() <= 0):
            return self.game.setLastError(Errors.Invalid_Parameter)
        return self.game.setLastError(Errors.Invalid_Parameter) if targetUnit is self else True

    def canAttack(self, target: Position | Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                  checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can attack, by attack-move for a Position or by attacking a Unit; otherwise sets the
        reason as the last error and returns False. Without arguments it asks whether the unit can do so at all;
        with a target it checks that as well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(target, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            return self.canAttackMove(False) or self.canAttackUnit(False)
        if target is None:
            return self.game.setLastError(Errors.Invalid_Parameter)
        if isinstance(target, Unit):
            return self.canAttackUnit(target, ct, ci, False)
        _require_position(target)
        return self.canAttackMove(False)

    def canAttackGrouped(self, target: Position | Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                         checkCanIssueCommandType=True, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can attack as part of a group order; otherwise sets the reason as
        the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        targeted, (ct, ci, cg, cc) = _query_flags(target, flags, (checkCanTargetUnit, checkCanIssueCommandType,
                                                               checkCommandibilityGrouped, checkCommandibility), 2)
        if not self._can_query_start(cc):
            return False
        if cg and not self.canCommandGrouped(False):
            return False
        if not targeted:
            return self.canAttackMoveGrouped(False, False) or self.canAttackUnitGrouped(False, False)
        if target is None:
            return self.game.setLastError(Errors.Invalid_Parameter)
        if isinstance(target, Unit):
            return self.canAttackUnitGrouped(target, ct, ci, False, False)
        _require_position(target)
        return self.canAttackMoveGrouped(False, False)

    def canBuild(self, uType: UnitType | bool = _UNSET, *args: TilePosition | bool, checkTargetUnitType=True,
                 checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can construct buildings; with a unit type and tile position it checks that exact
        placement; otherwise sets the reason as the last error and returns False. Without arguments it asks
        whether the unit can do so at all; with a unit type it checks that as well. With checkCommandibility the
        unit must also pass canCommand()."""
        positioned = bool(args) and type(args[0]) is not bool
        position = args[0] if positioned else _UNSET
        defaults = ((checkTargetUnitType, checkCanIssueCommandType, checkCommandibility) if positioned
                    else (checkCanIssueCommandType, checkCommandibility))
        typed, values = _query_flags(uType, args[1:] if positioned else args, defaults)
        ci, cc = values[-2:]
        if not self._can_query_start(cc):
            return False
        if not typed:
            if not self.getType().isBuilding() and not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if self.isConstructing() or not self.isCompleted() or (self.getType().isBuilding() and not self.isIdle()):
                return self.game.setLastError(Errors.Unit_Busy)
            return self.game.setLastError(Errors.Incompatible_UnitType) if self.isHallucination() else True
        if ci and not self.canBuild(False):
            return False
        kind = UnitType(uType)
        if positioned:
            if values[0] and not self.canBuild(kind, False, False):
                return False
            tile = _to_tile_position(position)
            if not (0 <= tile.x < self.game.mapWidth() and 0 <= tile.y < self.game.mapHeight()):
                return self.game.setLastError(Errors.Invalid_Tile_Position)
            return self.game.canBuildHere(tile, kind, self, True)
        if not self.game.canMake(kind, self):
            return False
        if not kind.isBuilding():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return self.game.setLastError(Errors.Incompatible_State) if self.getAddon() is not None else True

    def canBuildAddon(self, uType: UnitType | bool = _UNSET, *flags: bool, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can build an addon; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with an addon type it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        typed, (ci, cc) = _query_flags(uType, flags, (checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not typed:
            if (self.isConstructing() or not self.isCompleted() or self.isLifted()
                    or (self.getType().isBuilding() and not self.isIdle())):
                return self.game.setLastError(Errors.Unit_Busy)
            if self.getAddon() is not None:
                return self.game.setLastError(Errors.Incompatible_State)
            return True if self.getType().canBuildAddon() else self.game.setLastError(Errors.Incompatible_UnitType)
        if ci and not self.canBuildAddon(False):
            return False
        kind = UnitType(uType)
        if not self.game.canMake(kind, self):
            return False
        if not kind.isAddon():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return self.game.canBuildHere(self.getTilePosition(), kind, self)

    def canTrain(self, uType: UnitType | bool = _UNSET, *flags: bool, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can train units; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a unit type it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        typed, (ci, cc) = _query_flags(uType, flags, (checkCanIssueCommandType, checkCommandibility))
        return self._can_produce(uType, typed, ci, cc, False)

    def canMorph(self, uType: UnitType | bool = _UNSET, *flags: bool, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can morph; otherwise sets the reason as the last error and returns False. Without
        arguments it asks whether the unit can do so at all; with a unit type it checks that as well. With
        checkCommandibility the unit must also pass canCommand()."""
        typed, (ci, cc) = _query_flags(uType, flags, (checkCanIssueCommandType, checkCommandibility))
        return self._can_produce(uType, typed, ci, cc, True)

    def _can_produce(self, unit_type, typed, ci, cc, morph):
        if not self._can_query_start(cc):
            return False
        kind = self.getType()
        if not typed:
            if kind.producesLarva():
                if not self.isConstructing() and self.isCompleted() and (not morph or not kind.isBuilding() or self.isIdle()):
                    return self.game.setLastError()
                for larva in self.getLarva():
                    if not larva.isConstructing() and larva.isCompleted() and larva.canCommand():
                        return self.game.setLastError()
                return self.game.setLastError(Errors.Unit_Busy)
            if (self.isConstructing() or not self.isCompleted()
                    or (morph and kind.isBuilding() and not self.isIdle()) or (not morph and self.isLifted())):
                return self.game.setLastError(Errors.Unit_Busy)
            if morph:
                valid = kind in _MORPHERS
            else:
                valid = kind.canProduce() or kind in _EXTRA_TRAINERS
            if not valid or self.isHallucination():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            return True
        query = self.canMorph if morph else self.canTrain
        if ci and not query(False):
            return False
        build_type = UnitType(unit_type)
        builder = self
        if kind.producesLarva():
            if build_type.whatBuilds()[0] == UnitTypes.Zerg_Larva:
                builder = None
                for larva in self.getLarva():
                    if (larva.canMorph if morph else larva.canTrain)(True):
                        builder = larva
                        break
                if builder is None:
                    return self.game.setLastError(Errors.Unit_Does_Not_Exist)
            elif self.isConstructing() or not self.isCompleted() or (morph and kind.isBuilding() and not self.isIdle()):
                return self.game.setLastError(Errors.Unit_Busy)
        if not self.game.canMake(build_type, builder):
            return False
        if not morph and (build_type.isAddon() or (build_type.isBuilding() and not builder.getType().isBuilding())):
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return self.game.setLastError(Errors.Incompatible_UnitType) if build_type in (UnitTypes.Zerg_Larva, UnitTypes.Zerg_Egg, UnitTypes.Zerg_Cocoon) else True

    def _query_target(self, target):
        if not isinstance(target, Unit) or target.game is not self.game:
            raise TypeError("a BWAPI target is required")
        return target

    def canSetRallyPoint(self, target: Position | Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                         checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can set a rally point; otherwise sets the reason as the last error and returns
        False. Without arguments it asks whether the unit can do so at all; with a target it checks that as
        well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(target, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            return self.canSetRallyPosition(False) or self.canSetRallyUnit(False)
        if target is None:
            return self.game.setLastError(Errors.Invalid_Parameter)
        if isinstance(target, Unit):
            return self.canSetRallyUnit(target, ct, ci, False)
        _require_position(target)
        return self.canSetRallyPosition(False)

    def canSetRallyUnit(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                        checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can rally to a unit; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target unit it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            return self.canSetRallyPosition(False)
        if ci and not self.canSetRallyUnit(False):
            return False
        return self.canTargetUnit(targetUnit, False) if ct else True

    def canFollow(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                  checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can follow a unit; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target unit it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            return self.canMove(False)
        if ci and not self.canFollow(False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        return self.game.setLastError(Errors.Invalid_Parameter) if targetUnit is self else True

    def canGather(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                  checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can gather resources; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target resource it checks that as
        well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            if not self.getType().isBuilding() and not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if not self.getType().isWorker():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self.getPowerUp() is not None:
                return self.game.setLastError(Errors.Unit_Busy)
            if self.isHallucination():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self.isBurrowed() or not self.isCompleted():
                return self.game.setLastError(Errors.Incompatible_State)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            return True
        if ci and not self.canGather(False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        kind = targetUnit.getType()
        if not kind.isResourceContainer() or kind == UnitTypes.Resource_Vespene_Geyser:
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if not targetUnit.isCompleted():
            return self.game.setLastError(Errors.Unit_Busy)
        if not self.hasPath(targetUnit.getPosition()):
            return self.game.setLastError(Errors.Unreachable_Location)
        if kind.isRefinery() and targetUnit.getPlayer() is not self.game.self():
            return self.game.setLastError(Errors.Unit_Not_Owned)
        return True

    def canReturnCargo(self, checkCommandibility=True) -> bool:
        """True when this unit can return carried resources; otherwise sets the reason as the last error and
        returns False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().isBuilding() and not self.isInterruptible():
            return self.game.setLastError(Errors.Unit_Busy)
        if not self.getType().isWorker():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if not self.isCarryingGas() and not self.isCarryingMinerals():
            return self.game.setLastError(Errors.Insufficient_Ammo)
        if self.isBurrowed():
            return self.game.setLastError(Errors.Incompatible_State)
        if self.getOrder() == Orders.ConstructingBuilding:
            return self.game.setLastError(Errors.Unit_Busy)
        return True

    def canRepair(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                  checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can repair; otherwise sets the reason as the last error and returns False. Without
        arguments it asks whether the unit can do so at all; with a target unit it checks that as well. With
        checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            if not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if self.getType() != UnitTypes.Terran_SCV:
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if not self.isCompleted():
                return self.game.setLastError(Errors.Incompatible_State)
            if self.isHallucination():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            return True
        if ci and not self.canRepair(False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        kind = targetUnit.getType()
        if kind.getRace() != Races.Terran or not kind.isMechanical():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if targetUnit.getHitPoints() == kind.maxHitPoints() or not targetUnit.isCompleted():
            return self.game.setLastError(Errors.Incompatible_State)
        return self.game.setLastError(Errors.Invalid_Parameter) if targetUnit is self else True

    def canBurrow(self, checkCommandibility=True) -> bool:
        """True when this unit can burrow; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        return self.canUseTechWithoutTarget(TechTypes.Burrowing, True, False)

    def canCloak(self, checkCommandibility=True) -> bool:
        """True when this unit can cloak; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        return self.canUseTechWithoutTarget(self.getType().cloakingTech(), True, False)

    def canSiege(self, checkCommandibility=True) -> bool:
        """True when this unit can siege; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        return self.canUseTechWithoutTarget(TechTypes.Tank_Siege_Mode, True, False)

    def canLoad(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can load units; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target unit it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            if not self.getType().isBuilding() and not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if not self.isCompleted():
                return self.game.setLastError(Errors.Unit_Busy)
            if self.getType() == UnitTypes.Zerg_Overlord and self._query_self().getUpgradeLevel(UpgradeTypes.Ventral_Sacs) == 0:
                return self.game.setLastError(Errors.Insufficient_Tech)
            if self.isBurrowed():
                return self.game.setLastError(Errors.Incompatible_State)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            return self.game.setLastError(Errors.Incompatible_UnitType) if self.getType() == UnitTypes.Zerg_Larva else True
        if ci and not self.canLoad(False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        if targetUnit.getPlayer() is not self.game.self():
            return self.game.setLastError(Errors.Unit_Not_Owned)
        if targetUnit.isLoaded() or not targetUnit.isCompleted():
            return self.game.setLastError(Errors.Unit_Busy)
        if targetUnit.getType() == UnitTypes.Zerg_Overlord and self._query_self().getUpgradeLevel(UpgradeTypes.Ventral_Sacs) == 0:
            return self.game.setLastError(Errors.Insufficient_Tech)
        own_space, target_space = self.getType().spaceProvided(), targetUnit.getType().spaceProvided()
        if own_space <= 0 and target_space <= 0:
            return self.game.setLastError(Errors.Incompatible_UnitType)
        passenger, transport = (targetUnit, self) if own_space > 0 else (self, targetUnit)
        kind = passenger.getType()
        if not kind.canMove() or kind.isFlyer() or kind.spaceRequired() > 8:
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if not passenger.isCompleted() or passenger.isBurrowed():
            return self.game.setLastError(Errors.Incompatible_State)
        if transport.isHallucination():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if transport.getType() == UnitTypes.Terran_Bunker:
            if not kind.isOrganic() or kind.getRace() != Races.Terran:
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if not passenger.hasPath(transport.getPosition()):
                return self.game.setLastError(Errors.Unreachable_Location)
        free = own_space if own_space > 0 else target_space
        for unit in transport.getLoadedUnits():
            required = unit.getType().spaceRequired()
            if 0 < required < 8:
                free -= required
        return self.game.setLastError(Errors.Insufficient_Space) if kind.spaceRequired() > free else True

    def canUnloadWithOrWithoutTarget(self, checkCommandibility=True) -> bool:
        """True when this unit can unload units, with or without naming one; otherwise sets the reason as the last
        error and returns False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().isBuilding() and not self.isInterruptible():
            return self.game.setLastError(Errors.Unit_Busy)
        if not self.getLoadedUnits():
            return self.game.setLastError(Errors.Unit_Does_Not_Exist)
        if self.getType() == UnitTypes.Zerg_Overlord and self._query_self().getUpgradeLevel(UpgradeTypes.Ventral_Sacs) == 0:
            return self.game.setLastError(Errors.Insufficient_Tech)
        return self.game.setLastError(Errors.Incompatible_UnitType) if self.getType().spaceProvided() <= 0 else True

    def canUnloadAtPosition(self, targDropPos: Position | None, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can unload units at the pixel position target (it must be walkable unless this is a
        Bunker); otherwise sets the reason as the last error and returns False. With checkCommandibility the
        unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCanIssueCommandType and not self.canUnloadWithOrWithoutTarget(False):
            return False
        if self.getType() != UnitTypes.Terran_Bunker:
            if targDropPos is None:
                raise TypeError("a BWAPI target is required")
            position = _to_position(targDropPos)
            # C++ integer division truncates toward zero, negatives included.
            x, y = int(position.x / 8), int(position.y / 8)
            if not (0 <= x < self.game.mapWidth() * 4 and 0 <= y < self.game.mapHeight() * 4):
                return self.game.setLastError(Errors.Invalid_Tile_Position)
            if not self.game.isWalkable(x, y):
                return self.game.setLastError(Errors.Unreachable_Location)
        return True

    def canUnload(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True, checkPosition=True,
                  checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can unload a unit; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target unit it checks that as well.
        With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, cp, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkPosition,
                                                               checkCanIssueCommandType, checkCommandibility))
        if not targeted:
            return self.canUnloadAtPosition(self.getPosition(), True, cc)
        if not self._can_query_start(cc):
            return False
        if ci and not self.canUnloadWithOrWithoutTarget(False):
            return False
        if cp and not self.canUnloadAtPosition(self.getPosition(), False, False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        if not targetUnit.isLoaded():
            return self.game.setLastError(Errors.Incompatible_State)
        return self.game.setLastError(Errors.Invalid_Parameter) if targetUnit.getTransport() is not self else True

    def canUnloadAll(self, checkCommandibility=True) -> bool:
        """True when this unit can unload all loaded units at its current position; otherwise sets the reason as
        the last error and returns False. With checkCommandibility the unit must also pass canCommand()."""
        return self.canUnloadAtPosition(self.getPosition(), True, checkCommandibility)

    def canUnloadAllPosition(self, targDropPos: Position | bool = _UNSET, *flags: bool, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can unload all units at a position; otherwise sets the reason as the last error and
        returns False. Without arguments it asks whether the unit can do so at all; with a target position it
        checks that as well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ci, cc) = _query_flags(targDropPos, flags, (checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            if not self.canUnloadWithOrWithoutTarget(False):
                return False
            return self.game.setLastError(Errors.Incompatible_UnitType) if self.getType() == UnitTypes.Terran_Bunker else True
        if ci and not self.canUnloadAllPosition(False):
            return False
        return self.canUnloadAtPosition(targDropPos, False, False)

    def _query_self(self):
        return _require_player(self.game.self())

    def canRightClickPosition(self, checkCommandibility=True) -> bool:
        """True when this unit can right-click a position; otherwise sets the reason as the last error and returns
        False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().isBuilding() and not self.isInterruptible():
            return self.game.setLastError(Errors.Unit_Busy)
        if not self.canMove(False) and not self.canSetRallyPosition(False):
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canRightClickPositionGrouped(self, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can right-click a position as part of a group order; otherwise sets
        the reason as the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCommandibilityGrouped and not self.canCommandGrouped(False):
            return False
        if not self.isInterruptible():
            return self.game.setLastError(Errors.Unit_Busy)
        return True if self.canMoveGrouped(False, False) else self.game.setLastError(Errors.Incompatible_State)

    def canRightClickUnit(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                          checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can right-click a unit; otherwise sets the reason as the last error and returns
        False. Without arguments it asks whether the unit can do so at all; with a target unit it checks that as
        well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            if not self.getType().isBuilding() and not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if (not self.canFollow(False) and not self.canAttackUnit(False)
                    and not self.canLoad(False) and not self.canSetRallyUnit(False)):
                return self.game.setLastError(Errors.Incompatible_State)
            return True
        if ci and not self.canRightClickUnit(False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        if self._query_enemy(targetUnit) and not self.canAttackUnit(targetUnit, False, True, False):
            return False
        if (not self.canFollow(targetUnit, False, True, False) and not self.canLoad(targetUnit, False, True, False)
                and not self.canSetRallyUnit(targetUnit, False, True, False)):
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canRightClickUnitGrouped(self, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                                 checkCanIssueCommandType=True, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can right-click a unit as part of a group order; otherwise sets the
        reason as the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        targeted, (ct, ci, cg, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkCanIssueCommandType,
                                                               checkCommandibilityGrouped, checkCommandibility), 2)
        if not self._can_query_start(cc):
            return False
        if cg and not self.canCommandGrouped(False):
            return False
        if not targeted:
            if not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if not self.canFollow(False) and not self.canAttackUnitGrouped(False, False) and not self.canLoad(False):
                return self.game.setLastError(Errors.Incompatible_State)
            return True
        if ci and not self.canRightClickUnitGrouped(False, False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        if self._query_enemy(targetUnit) and not self.canAttackUnitGrouped(targetUnit, False, True, False, False):
            return False
        if not self.canFollow(targetUnit, False, True, False) and not self.canLoad(targetUnit, False, True, False):
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canRightClick(self, target: Position | Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                      checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can right-click; otherwise sets the reason as the last error and returns False.
        Without arguments it asks whether the unit can do so at all; with a target it checks that as well. With
        checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, ci, cc) = _query_flags(target, flags, (checkCanTargetUnit, checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            return self.canRightClickPosition(False) or self.canRightClickUnit(False)
        if target is None:
            return self.game.setLastError(Errors.Invalid_Parameter)
        if isinstance(target, Unit):
            return self.canRightClickUnit(target, ct, ci, False)
        _require_position(target)
        return self.canRightClickPosition(False)

    def canRightClickGrouped(self, target: Position | Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                             checkCanIssueCommandType=True, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can right-click as part of a group order; otherwise sets the reason
        as the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        targeted, (ct, ci, cg, cc) = _query_flags(target, flags, (checkCanTargetUnit, checkCanIssueCommandType,
                                                               checkCommandibilityGrouped, checkCommandibility), 2)
        if not self._can_query_start(cc):
            return False
        if cg and not self.canCommandGrouped(False):
            return False
        if not targeted:
            return self.canRightClickPositionGrouped(False, False) or self.canRightClickUnitGrouped(False, False)
        if target is None:
            return self.game.setLastError(Errors.Invalid_Parameter)
        if isinstance(target, Unit):
            return self.canRightClickUnitGrouped(target, ct, ci, False, False)
        _require_position(target)
        return self.canRightClickPositionGrouped(False, False)

    def _query_enemy(self, target):
        owner = _require_player(target.getPlayer())
        if owner.isNeutral():
            return False
        return _require_player(self.getPlayer()).isEnemy(owner)

    def canUseTechWithOrWithoutTarget(self, tech: TechType | bool = _UNSET, *flags: bool,
                                      checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can use tech abilities, or one given tech; otherwise sets the reason as the last
        error and returns False. Without arguments it asks whether the unit can do so at all; with a tech type
        it checks that as well. With checkCommandibility the unit must also pass canCommand()."""
        typed, (ci, cc) = _query_flags(tech, flags, (checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        kind = self.getType()
        if not typed:
            if not kind.isBuilding() and not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if not self.isCompleted():
                return self.game.setLastError(Errors.Incompatible_State)
            return self.game.setLastError(Errors.Incompatible_UnitType) if self.isHallucination() else True
        if ci and not self.canUseTechWithOrWithoutTarget(False):
            return False
        tech = TechType(tech)
        if not kind.isHero() and not self._query_self().hasResearched(tech) and kind != UnitTypes.Zerg_Lurker:
            return self.game.setLastError(Errors.Insufficient_Tech)
        if self.getEnergy() < tech.energyCost():
            return self.game.setLastError(Errors.Insufficient_Energy)
        if tech != TechTypes.Burrowing and kind not in tech.whatUses():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if tech == TechTypes.Spider_Mines:
            return self.game.setLastError(Errors.Insufficient_Ammo) if self.getSpiderMineCount() <= 0 else True
        if tech == TechTypes.Tank_Siege_Mode:
            if self.isSieged():
                return self.game.setLastError(Errors.Incompatible_State)
            if self.getOrder() in (Orders.Sieging, Orders.Unsieging):
                return self.game.setLastError(Errors.Unit_Busy)
        elif tech in (TechTypes.Cloaking_Field, TechTypes.Personnel_Cloaking):
            if self.getSecondaryOrder() == Orders.Cloak:
                return self.game.setLastError(Errors.Incompatible_State)
        elif tech == TechTypes.Burrowing:
            if not kind.isBurrowable():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self.isBurrowed() or self.getOrder() in (Orders.Burrowing, Orders.Unburrowing):
                return self.game.setLastError(Errors.Incompatible_State)
        elif tech in (TechTypes.None_, TechTypes.Unknown):
            return self.game.setLastError(Errors.Incompatible_TechType)
        elif tech == TechTypes.Nuclear_Strike:
            if _require_player(self.getPlayer()).completedUnitCount(UnitTypes.Terran_Nuclear_Missile) == 0:
                return self.game.setLastError(Errors.Insufficient_Ammo)
        return True

    def canUseTech(self, tech: TechType, target: Position | Unit | None = None, checkCanTargetUnit=True, checkTargetsType=True,
                   checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can use the tech ability, on a unit, on a position or without a target as given;
        otherwise sets the reason as the last error and returns False. With a target it checks that as well. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if target is None:
            return self.canUseTechWithoutTarget(tech, checkCanIssueCommandType, False)
        if isinstance(target, Unit):
            return self.canUseTechUnit(tech, target, checkCanTargetUnit, checkTargetsType, checkCanIssueCommandType, False)
        return self.canUseTechPosition(tech, target, checkTargetsType, checkCanIssueCommandType, False)

    def canUseTechWithoutTarget(self, tech: TechType, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can use the tech ability without a target; otherwise sets the reason as the last
        error and returns False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCanIssueCommandType and not self.canUseTechWithOrWithoutTarget(False):
            return False
        tech = TechType(tech)
        if not self.canUseTechWithOrWithoutTarget(tech, False, False):
            return False
        if tech.targetsUnit() or tech.targetsPosition() or tech in (TechTypes.None_, TechTypes.Unknown, TechTypes.Lurker_Aspect):
            return self.game.setLastError(Errors.Incompatible_TechType)
        return True

    def canUseTechUnit(self, tech: TechType, targetUnit: Unit | bool = _UNSET, *flags: bool, checkCanTargetUnit=True,
                       checkTargetsUnits=True, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can use the tech ability on a unit; otherwise sets the reason as the last error and
        returns False. Without arguments it asks whether the unit can do so at all; with a target unit it checks
        that as well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ct, tt, ci, cc) = _query_flags(targetUnit, flags, (checkCanTargetUnit, checkTargetsUnits,
                                                               checkCanIssueCommandType, checkCommandibility), 2)
        if not self._can_query_start(cc):
            return False
        if ci and not self.canUseTechWithOrWithoutTarget(False):
            return False
        tech = TechType(tech)
        if not targeted:
            if not self.canUseTechWithOrWithoutTarget(tech, False, False):
                return False
            return True if tech.targetsUnit() else self.game.setLastError(Errors.Incompatible_TechType)
        if tt and not self.canUseTechUnit(tech, False, False):
            return False
        if ct and not self.canTargetUnit(targetUnit, False):
            return False
        targetUnit = self._query_target(targetUnit)
        kind = targetUnit.getType()
        if tech in (TechTypes.Archon_Warp, TechTypes.Dark_Archon_Meld):
            if kind != (UnitTypes.Protoss_High_Templar if tech == TechTypes.Archon_Warp else UnitTypes.Protoss_Dark_Templar):
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if targetUnit.getPlayer() is not self.getPlayer():
                return self.game.setLastError(Errors.Unit_Not_Owned)
        elif tech == TechTypes.Consume:
            if targetUnit.getPlayer() is not self.getPlayer():
                return self.game.setLastError(Errors.Unit_Not_Owned)
            if kind.getRace() != Races.Zerg or kind == UnitTypes.Zerg_Larva:
                return self.game.setLastError(Errors.Incompatible_UnitType)
        elif tech == TechTypes.Spawn_Broodlings:
            if (not kind.isOrganic() and not kind.isMechanical()) or kind.isRobotic() or kind.isFlyer():
                return self.game.setLastError(Errors.Incompatible_UnitType)
        elif tech == TechTypes.Lockdown:
            if not kind.isMechanical():
                return self.game.setLastError(Errors.Incompatible_UnitType)
        elif tech == TechTypes.Healing:
            if targetUnit.getHitPoints() == kind.maxHitPoints():
                return self.game.setLastError(Errors.Incompatible_State)
            if not kind.isOrganic() or kind.isFlyer():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self._query_enemy(targetUnit):
                return self.game.setLastError(Errors.Invalid_Parameter)
        elif tech == TechTypes.Mind_Control:
            if targetUnit.getPlayer() is self.getPlayer():
                return self.game.setLastError(Errors.Invalid_Parameter)
            if kind in (UnitTypes.Protoss_Interceptor, UnitTypes.Terran_Vulture_Spider_Mine, UnitTypes.Zerg_Lurker_Egg,
                        UnitTypes.Zerg_Cocoon, UnitTypes.Zerg_Larva, UnitTypes.Zerg_Egg):
                return self.game.setLastError(Errors.Incompatible_UnitType)
        elif tech == TechTypes.Feedback:
            if not kind.isSpellcaster():
                return self.game.setLastError(Errors.Incompatible_UnitType)
        elif tech == TechTypes.Infestation:
            if kind != UnitTypes.Terran_Command_Center or targetUnit.getHitPoints() >= 750 or targetUnit.getHitPoints() <= 0:
                return self.game.setLastError(Errors.Invalid_Parameter)
        merging = tech in (TechTypes.Archon_Warp, TechTypes.Dark_Archon_Meld)
        if merging:
            if not self.hasPath(targetUnit.getPosition()):
                return self.game.setLastError(Errors.Unreachable_Location)
            if targetUnit.isHallucination():
                return self.game.setLastError(Errors.Invalid_Parameter)
            if targetUnit.isMaelstrommed():
                return self.game.setLastError(Errors.Incompatible_State)
        affected = (TechTypes.Parasite, TechTypes.Irradiate, TechTypes.Optical_Flare,
                    TechTypes.Spawn_Broodlings, TechTypes.Lockdown, TechTypes.Defensive_Matrix,
                    TechTypes.Hallucination, TechTypes.Healing, TechTypes.Restoration, TechTypes.Mind_Control)
        if (merging or tech in (*affected, TechTypes.Consume, TechTypes.Feedback, TechTypes.Yamato_Gun)) and targetUnit.isStasised():
            return self.game.setLastError(Errors.Incompatible_State)
        if tech in (*affected, TechTypes.Yamato_Gun) and targetUnit.isInvincible():
            return self.game.setLastError(Errors.Invalid_Parameter)
        if tech in (*affected, TechTypes.Consume, TechTypes.Feedback) and kind.isBuilding():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return self.game.setLastError(Errors.Invalid_Parameter) if targetUnit is self else True

    def canUseTechPosition(self, tech: TechType, target: Position | bool = _UNSET, *flags: bool, checkTargetsPositions=True,
                           checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can use the tech ability on a position; otherwise sets the reason as the last error
        and returns False. Without arguments it asks whether the unit can do so at all; with a target position
        it checks that as well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (tp, ci, cc) = _query_flags(target, flags, (checkTargetsPositions, checkCanIssueCommandType, checkCommandibility), 2)
        if not self._can_query_start(cc):
            return False
        if ci and not self.canUseTechWithOrWithoutTarget(False):
            return False
        tech = TechType(tech)
        if not targeted:
            if not self.canUseTechWithOrWithoutTarget(tech, False, False):
                return False
            return True if tech.targetsPosition() else self.game.setLastError(Errors.Incompatible_TechType)
        if tp and not self.canUseTechPosition(tech, False, False):
            return False
        if tech == TechTypes.Spider_Mines and not self.hasPath(target):
            return self.game.setLastError(Errors.Unreachable_Location)
        return True

    def canPlaceCOP(self, target: TilePosition | bool = _UNSET, *flags: bool, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can place a Center of Power; otherwise sets the reason as the last error and returns
        False. Without arguments it asks whether the unit can do so at all; with a target tile position it
        checks that as well. With checkCommandibility the unit must also pass canCommand()."""
        targeted, (ci, cc) = _query_flags(target, flags, (checkCanIssueCommandType, checkCommandibility))
        if not self._can_query_start(cc):
            return False
        if not targeted:
            if not self.getType().isFlagBeacon():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            # Templates.h: a buttonset of UnitTypes::None is a flag that was already placed.
            button_set = self._d.buttonset
            if button_set == UnitTypes.None_ or self.getOrder() != Orders.CTFCOPInit:
                return self.game.setLastError(Errors.Incompatible_State)
            return True
        if ci and not self.canPlaceCOP(False):
            return False
        return self.game.canBuildHere(target, self.getType(), self, True)

    def canIssueCommandType(self, ct: UnitCommandType, checkCommandibility=True) -> bool:
        """True when this unit can issue commands of the given UnitCommandType; otherwise sets the reason as the
        last error and returns False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        ct = int(UnitCommandType(ct))
        return getattr(self, _COMMAND_TYPE_QUERIES[ct])(False) if 0 <= ct < _COMMAND_TYPE_COUNT else True

    def canIssueCommandTypeGrouped(self, ct: UnitCommandType, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can issue commands of the given UnitCommandType as part of a group
        order; otherwise sets the reason as the last error and returns False. With checkCommandibilityGrouped
        the unit must also pass canCommandGrouped()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCommandibilityGrouped and not self.canCommandGrouped(False):
            return False
        ct = int(UnitCommandType(ct))
        if ct in _UNGROUPED_COMMAND_TYPES:
            return False
        if ct in _GROUPED_QUERY_TYPES:
            return getattr(self, _COMMAND_TYPE_QUERIES[ct] + "Grouped")(False, False)
        return getattr(self, _COMMAND_TYPE_QUERIES[ct])(False) if 0 <= ct < _COMMAND_TYPE_COUNT else True

    def _can_query_start(self, check_commandibility):
        if type(check_commandibility) is not bool:
            raise TypeError("checkCommandibility must be bool")
        return self.canCommand() if check_commandibility else self.game.setLastError()

    def canCommandGrouped(self, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can receive commands as part of a group order; otherwise sets the
        reason as the last error and returns False. With checkCommandibility the unit must also pass
        canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if self.getType().isBuilding() or self.getType().isCritter():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return True

    def canMove(self, checkCommandibility=True) -> bool:
        """True when this unit can move; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        unit_type = self.getType()
        if not unit_type.isBuilding():
            if not self.isInterruptible():
                return self.game.setLastError(Errors.Unit_Busy)
            if not unit_type.canMove():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self.isBurrowed():
                return self.game.setLastError(Errors.Incompatible_State)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            if unit_type == UnitTypes.Zerg_Larva:
                return self.game.setLastError(Errors.Incompatible_UnitType)
        else:
            if not unit_type.isFlyingBuilding():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if not self.isLifted():
                return self.game.setLastError(Errors.Incompatible_State)
        return True if self.isCompleted() else self.game.setLastError(Errors.Incompatible_State)

    def canMoveGrouped(self, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can move as part of a group order; otherwise sets the reason as the
        last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCommandibilityGrouped and not self.canCommandGrouped(False):
            return False
        if not self.getType().canMove():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if not self.isCompleted() and not self.isMorphing():
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canPatrol(self, checkCommandibility=True) -> bool:
        """True when this unit can patrol; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        return self.canMove(checkCommandibility)

    def canPatrolGrouped(self, checkCommandibilityGrouped=True, checkCommandibility=True) -> bool:
        """Grouped variant: True when this unit can patrol as part of a group order; otherwise sets the reason as
        the last error and returns False. With checkCommandibilityGrouped the unit must also pass
        canCommandGrouped()."""
        return self.canMoveGrouped(checkCommandibilityGrouped, checkCommandibility)

    def canHoldPosition(self, checkCommandibility=True) -> bool:
        """True when this unit can hold position; otherwise sets the reason as the last error and returns False.
        With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        unit_type = self.getType()
        if not unit_type.isBuilding():
            if not unit_type.canMove():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if self.isBurrowed() and unit_type != UnitTypes.Zerg_Lurker:
                return self.game.setLastError(Errors.Incompatible_State)
            if self.getOrder() == Orders.ConstructingBuilding:
                return self.game.setLastError(Errors.Unit_Busy)
            if unit_type == UnitTypes.Zerg_Larva:
                return self.game.setLastError(Errors.Incompatible_UnitType)
        else:
            if not unit_type.isFlyingBuilding():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            if not self.isLifted():
                return self.game.setLastError(Errors.Incompatible_State)
        return True if self.isCompleted() else self.game.setLastError(Errors.Incompatible_State)

    def canStop(self, checkCommandibility=True) -> bool:
        """True when this unit can stop; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.isCompleted() or (self.isBurrowed() and self.getType() != UnitTypes.Zerg_Lurker):
            return self.game.setLastError(Errors.Incompatible_State)
        if (self.getType().isBuilding() and not self.isLifted()
                and self.getType() not in (UnitTypes.Protoss_Photon_Cannon, UnitTypes.Zerg_Sunken_Colony,
                                           UnitTypes.Zerg_Spore_Colony, UnitTypes.Terran_Missile_Turret)):
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canUnburrow(self, checkCommandibility=True) -> bool:
        """True when this unit can unburrow; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().isBurrowable():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if not self.isBurrowed() or self.getOrder() == Orders.Unburrowing:
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canSetRallyPosition(self, checkCommandibility=True) -> bool:
        """True when this unit can set a rally point on the ground; otherwise sets the reason as the last error and
        returns False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().canProduce() or not self.getType().isBuilding():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return self.game.setLastError(Errors.Incompatible_State) if self.isLifted() else True

    def canDecloak(self, checkCommandibility=True) -> bool:
        """True when this unit can decloak; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if self.getType().cloakingTech() == TechTypes.None_:
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if self.getSecondaryOrder() != Orders.Cloak:
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canUnsiege(self, checkCommandibility=True) -> bool:
        """True when this unit can unsiege; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.isSieged():
            return self.game.setLastError(Errors.Incompatible_State)
        if self.getOrder() in (Orders.Sieging, Orders.Unsieging):
            return self.game.setLastError(Errors.Unit_Busy)
        if self.isHallucination():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return True

    def canLift(self, checkCommandibility=True) -> bool:
        """True when this unit can lift off; otherwise sets the reason as the last error and returns False. With
        checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().isFlyingBuilding():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if self.isLifted() or not self.isCompleted():
            return self.game.setLastError(Errors.Incompatible_State)
        if not self.isIdle():
            return self.game.setLastError(Errors.Unit_Busy)
        return True

    def canLand(self, target: TilePosition | bool | None = None, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can land, at the given tile position when one is passed; otherwise sets the reason
        as the last error and returns False. With checkCommandibility the unit must also pass canCommand()."""
        check = target if type(target) is bool else checkCommandibility
        if not self._can_query_start(check):
            return False
        if target is None or type(target) is bool:
            if not self.getType().isFlyingBuilding():
                return self.game.setLastError(Errors.Incompatible_UnitType)
            return True if self.isLifted() else self.game.setLastError(Errors.Incompatible_State)
        if checkCanIssueCommandType and not self.canLand(checkCommandibility):
            return False
        return self.game.canBuildHere(target, self.getType(), None, True)

    def isInWeaponRange(self, target: Unit) -> bool:
        """True when target is alive, different from this unit and inside the range of the weapon this unit would
        use against it."""
        if not self.exists() or target is None or not target.exists() or target is self:
            return False
        if target.game is not self.game:
            return False
        weapon = self.getType().airWeapon() if target.isFlying() else self.getType().groundWeapon()
        if weapon in (WeaponTypes.None_, WeaponTypes.Unknown):
            return False
        player = _require_player(self.getPlayer())
        distance = self.getDistance(target)
        return (weapon.minRange() == 0 or weapon.minRange() < distance) and distance <= player.weaponMaxRange(weapon)

    def getUnitsInWeaponRange(self, weapon: WeaponType, pred: Callable[[Unit], object] | None = None) -> Unitset:
        """Units this unit could hit with weapon right now (in range and matching the weapon's target rules) that
        also match predicate, as a new set."""
        if not self.exists():
            return Unitset()
        weapon = WeaponType(weapon)
        player = _require_player(self.getPlayer())
        maximum = player.weaponMaxRange(weapon)

        def matches(unit):
            if unit is self or unit.isInvincible():
                return False
            distance = self.getDistance(unit)
            if (weapon.minRange() and distance < weapon.minRange()) or distance > maximum:
                return False
            unit_type = unit.getType()
            if ((weapon.targetsOwn() and unit.getPlayer() is not player)
                    or (not weapon.targetsAir() and not unit.isFlying())
                    or (not weapon.targetsGround() and unit.isFlying())
                    or (weapon.targetsMechanical() and unit_type.isMechanical())
                    or (weapon.targetsOrganic() and unit_type.isOrganic())
                    or (weapon.targetsNonBuilding() and not unit_type.isBuilding())
                    or (weapon.targetsNonRobotic() and not unit_type.isRobotic())
                    or (weapon.targetsOrgOrMech() and (unit_type.isOrganic() or unit_type.isMechanical()))):
                return False
            return _matches_predicate(unit, pred)

        return self.game.getUnitsInRectangle(self.getLeft() - maximum, self.getTop() - maximum,
                                             self.getRight() + maximum, self.getBottom() + maximum, matches)

    def canResearch(self, type: TechType | bool | None = None, checkCanIssueCommandType=True, *, checkCommandibility=True) -> bool:
        """True when this unit can research tech; passing a tech type also checks that tech; otherwise sets the
        reason as the last error and returns False. Without a tech it asks whether the unit can research at all.
        With checkCommandibility the unit must also pass canCommand()."""
        if type is not None and not isinstance(type, bool):
            return self.game.canResearch(type, self, checkCanIssueCommandType)
        check = type if isinstance(type, bool) else checkCommandibility
        if not self._can_query_start(check):
            return False
        if self.isLifted() or not self.isIdle() or not self.isCompleted():
            return self.game.setLastError(Errors.Unit_Busy)
        return True

    def canUpgrade(self, type: UpgradeType | bool | None = None, checkCanIssueCommandType=True, *, checkCommandibility=True) -> bool:
        """True when this unit can start an upgrade; passing an upgrade type also checks that upgrade; otherwise
        sets the reason as the last error and returns False. Without an upgrade it asks whether the unit can
        upgrade at all. With checkCommandibility the unit must also pass canCommand()."""
        if type is not None and not isinstance(type, bool):
            return self.game.canUpgrade(type, self, checkCanIssueCommandType)
        check = type if isinstance(type, bool) else checkCommandibility
        if not self._can_query_start(check):
            return False
        if self.isLifted() or not self.isIdle() or not self.isCompleted():
            return self.game.setLastError(Errors.Unit_Busy)
        return True

    def canCancelConstruction(self, checkCommandibility=True) -> bool:
        """True when this unit can cancel its construction; otherwise sets the reason as the last error and returns
        False. With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.getType().isBuilding():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        if self.isCompleted() or (self.getType() == UnitTypes.Zerg_Nydus_Canal and self.getNydusExit() is not None):
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canCancelAddon(self, checkCommandibility=True) -> bool:
        """True when this unit can cancel its addon; otherwise sets the reason as the last error and returns False.
        With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        addon = self.getAddon()
        if addon is None or addon.isCompleted():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return True

    def canCancelTrain(self, checkCommandibility=True) -> bool:
        """True when this unit can cancel training; otherwise sets the reason as the last error and returns False.
        With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        return True if self.isTraining() else self.game.setLastError(Errors.Incompatible_State)

    def canCancelTrainSlot(self, slot: int | bool | None = None, checkCanIssueCommandType=True, checkCommandibility=True) -> bool:
        """True when this unit can cancel the training in the given queue slot; otherwise sets the reason as the
        last error and returns False. With checkCommandibility the unit must also pass canCommand()."""
        if slot is None or type(slot) is bool:
            return self.canCancelTrain(checkCommandibility if slot is None else slot)
        if not self._can_query_start(checkCommandibility):
            return False
        if checkCanIssueCommandType and not self.canCancelTrain(False):
            return False
        if not self.isTraining() or (slot >= 0 and len(self.getTrainingQueue()) <= slot):
            return self.game.setLastError(Errors.Incompatible_State)
        return True

    def canCancelMorph(self, checkCommandibility=True) -> bool:
        """True when this unit can cancel its morph; otherwise sets the reason as the last error and returns False.
        With checkCommandibility the unit must also pass canCommand()."""
        if not self._can_query_start(checkCommandibility):
            return False
        if not self.isMorphing() or (not self.isCompleted() and self.getType() == UnitTypes.Zerg_Nydus_Canal and self.getNydusExit() is not None):
            return self.game.setLastError(Errors.Incompatible_State)
        if self.isHallucination():
            return self.game.setLastError(Errors.Incompatible_UnitType)
        return True

    def canHaltConstruction(self, checkCommandibility: bool = True) -> bool:
        """True when this unit can halt construction; otherwise sets the reason as the last error and returns
        False. With checkCommandibility the unit must also pass canCommand()."""
        return self._can_order_state(int(Orders.ConstructingBuilding), checkCommandibility)

    def canCancelResearch(self, checkCommandibility: bool = True) -> bool:
        """True when this unit can cancel research; otherwise sets the reason as the last error and returns False.
        With checkCommandibility the unit must also pass canCommand()."""
        return self._can_order_state(int(Orders.ResearchTech), checkCommandibility)

    def canCancelUpgrade(self, checkCommandibility: bool = True) -> bool:
        """True when this unit can cancel its upgrade; otherwise sets the reason as the last error and returns
        False. With checkCommandibility the unit must also pass canCommand()."""
        return self._can_order_state(int(Orders.Upgrade), checkCommandibility)


def _query_flags(target, flags, defaults, base_count=1):
    """A leading bool is the first check flag of the overload without a target."""
    targeted = target is not _UNSET and type(target) is not bool
    values = flags if targeted or target is _UNSET else (target, *flags)
    count = len(defaults) if targeted else base_count
    if len(values) > count or any(type(value) is not bool for value in values):
        raise TypeError("the check flag of this overload must be a bool")
    start = len(defaults) - count
    return targeted, (*defaults[:start], *values, *defaults[start + len(values):])
