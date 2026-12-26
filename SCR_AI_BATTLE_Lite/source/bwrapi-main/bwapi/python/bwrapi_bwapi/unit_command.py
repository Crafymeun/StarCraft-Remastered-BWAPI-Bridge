"""UnitCommand, the value that describes a command for a unit, with one factory per command type."""

from __future__ import annotations

from operator import index

from .api_namespaces import Positions
from .position import Position, TilePosition, _divide
from .types import TechType, TechTypes, UnitCommandType, UnitCommandTypes, UnitType, UpgradeType


_NONE = Positions.None_
_QUEUED_TYPES = frozenset((
    UnitCommandTypes.Attack_Move, UnitCommandTypes.Attack_Unit, UnitCommandTypes.Move, UnitCommandTypes.Patrol,
    UnitCommandTypes.Hold_Position, UnitCommandTypes.Stop, UnitCommandTypes.Follow, UnitCommandTypes.Gather,
    UnitCommandTypes.Return_Cargo, UnitCommandTypes.Repair, UnitCommandTypes.Load, UnitCommandTypes.Unload_All,
    UnitCommandTypes.Unload_All_Position, UnitCommandTypes.Right_Click_Position, UnitCommandTypes.Right_Click_Unit,
))
_TILE_TYPES = frozenset((UnitCommandTypes.Build, UnitCommandTypes.Land, UnitCommandTypes.Place_COP))
_UNIT_TYPE_TYPES = frozenset((
    UnitCommandTypes.Build, UnitCommandTypes.Build_Addon, UnitCommandTypes.Train, UnitCommandTypes.Morph,
))
_TECH_TYPE_TYPES = frozenset((
    UnitCommandTypes.Research, UnitCommandTypes.Use_Tech, UnitCommandTypes.Use_Tech_Position,
    UnitCommandTypes.Use_Tech_Unit,
))
_UNSET = object()


def _to_position(value) -> Position:
    if isinstance(value, Position):
        return value
    if isinstance(value, tuple):
        return Position(*value)
    return Position(value)


def _to_tile_position(value) -> TilePosition:
    if isinstance(value, TilePosition):
        return value
    if isinstance(value, tuple):
        return TilePosition(*value)
    return TilePosition(value)


def _is_unit_target(target):
    from .unit import Unit

    return target is None or isinstance(target, Unit)


class UnitCommand:
    """A mutable BWAPI UnitCommand value; creating one does not issue a command."""

    __slots__ = ("unit", "type", "target", "x", "y", "extra")
    __hash__ = None

    def __init__(self, unit=None, type=None, target=None, x=_NONE.x, y=_NONE.y, extra=0):
        if isinstance(unit, UnitCommand):
            if type is not None or target is not None or (x, y, extra) != (_NONE.x, _NONE.y, 0):
                raise TypeError("UnitCommand copy construction accepts only the source value")
            self.unit, self.type, self.target = unit.unit, unit.type, unit.target
            self.x, self.y, self.extra = unit.x, unit.y, unit.extra
            return
        self.unit = unit
        self.type = UnitCommandType(type)
        self.target = target
        self.x = index(x)
        self.y = index(y)
        self.extra = index(extra)

    def __copy__(self):
        return type(self)(self.unit, self.type, self.target, self.x, self.y, self.extra)

    def __deepcopy__(self, memo):
        copied = self.__copy__()
        memo[id(self)] = copied
        return copied

    def __eq__(self, other):
        if not isinstance(other, UnitCommand):
            return NotImplemented
        return (self.type == other.type and self.target is other.target
                and (self.x, self.y, self.extra) == (other.x, other.y, other.extra))

    def assignTarget(self, target):
        """Sets x and y to the position, first made valid (clamped into the position range)."""
        target = target.__copy__().makeValid()
        self.x, self.y = target.x, target.y

    @classmethod
    def _position(cls, unit, type_id, target, extra=0):
        command = cls(unit, type_id, extra=extra)
        to_point = _to_tile_position if type_id in _TILE_TYPES else _to_position
        command.assignTarget(to_point(target))
        return command

    @classmethod
    def _unit_target(cls, unit, type_id, target, extra=0):
        return cls(unit, type_id, target=target, extra=extra)

    @classmethod
    def attack(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to attack a Unit target, or attack-move to a Position target; shiftQueueCommand queues it. Creating it issues nothing."""
        if _is_unit_target(target):
            return cls._unit_target(unit, UnitCommandTypes.Attack_Unit, target, int(bool(shiftQueueCommand)))
        return cls._position(unit, UnitCommandTypes.Attack_Move, target, int(bool(shiftQueueCommand)))

    @classmethod
    def build(cls, unit, target, type):
        """Command for unit to build a structure of type at the TilePosition target. Creating it issues nothing."""
        return cls._position(unit, UnitCommandTypes.Build, target, index(type))

    @classmethod
    def buildAddon(cls, unit, type):
        """Command for unit to build the addon type. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Build_Addon, extra=index(type))
    @classmethod
    def train(cls, unit, type):
        """Command for unit to train a unit of type. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Train, extra=index(type))
    @classmethod
    def morph(cls, unit, type):
        """Command for unit to morph into type. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Morph, extra=index(type))
    @classmethod
    def research(cls, unit, tech):
        """Command for unit to research the tech type. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Research, extra=index(tech))
    @classmethod
    def upgrade(cls, unit, upgrade):
        """Command for unit to start the upgrade type. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Upgrade, extra=index(upgrade))

    @classmethod
    def setRallyPoint(cls, unit, target):
        """Command to set the rally point of unit to a Unit or Position target. Creating it issues nothing."""
        return (cls._unit_target(unit, UnitCommandTypes.Set_Rally_Unit, target) if _is_unit_target(target)
                else cls._position(unit, UnitCommandTypes.Set_Rally_Position, target))

    @classmethod
    def move(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to move to the Position target; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls._position(unit, UnitCommandTypes.Move, target, int(bool(shiftQueueCommand)))
    @classmethod
    def patrol(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to patrol to the Position target; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls._position(unit, UnitCommandTypes.Patrol, target, int(bool(shiftQueueCommand)))
    @classmethod
    def holdPosition(cls, unit, shiftQueueCommand=False):
        """Command for unit to hold position; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Hold_Position, extra=int(bool(shiftQueueCommand)))
    @classmethod
    def stop(cls, unit, shiftQueueCommand=False):
        """Command for unit to stop; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Stop, extra=int(bool(shiftQueueCommand)))
    @classmethod
    def follow(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to follow the Unit target; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls._unit_target(unit, UnitCommandTypes.Follow, target, int(bool(shiftQueueCommand)))
    @classmethod
    def gather(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to gather from the resource Unit target; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls._unit_target(unit, UnitCommandTypes.Gather, target, int(bool(shiftQueueCommand)))
    @classmethod
    def returnCargo(cls, unit, shiftQueueCommand=False):
        """Command for unit to return its carried resources; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Return_Cargo, extra=int(bool(shiftQueueCommand)))
    @classmethod
    def repair(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to repair the Unit target; shiftQueueCommand queues it. Creating it issues nothing."""
        return cls._unit_target(unit, UnitCommandTypes.Repair, target, int(bool(shiftQueueCommand)))
    @classmethod
    def burrow(cls, unit):
        """Command for unit to burrow. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Burrow)
    @classmethod
    def unburrow(cls, unit):
        """Command for unit to unburrow. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Unburrow)
    @classmethod
    def cloak(cls, unit):
        """Command for unit to cloak. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cloak)
    @classmethod
    def decloak(cls, unit):
        """Command for unit to decloak. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Decloak)
    @classmethod
    def siege(cls, unit):
        """Command for unit to enter siege mode. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Siege)
    @classmethod
    def unsiege(cls, unit):
        """Command for unit to leave siege mode. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Unsiege)
    @classmethod
    def lift(cls, unit):
        """Command for unit to lift off. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Lift)
    @classmethod
    def land(cls, unit, target):
        """Command for unit to land at the TilePosition target. Creating it issues nothing."""
        return cls._position(unit, UnitCommandTypes.Land, target)
    @classmethod
    def load(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to load the Unit target (or enter it, if the target is a transport); shiftQueueCommand queues it. Creating it issues nothing."""
        return cls._unit_target(unit, UnitCommandTypes.Load, target, int(bool(shiftQueueCommand)))
    @classmethod
    def unload(cls, unit, target):
        """Command for the transport unit to unload the Unit target. Creating it issues nothing."""
        return cls._unit_target(unit, UnitCommandTypes.Unload, target)

    @classmethod
    def unloadAll(cls, unit, target=None, shiftQueueCommand=False):
        """Command for unit to unload all cargo, at a Position target if one is given; a bool in place of target is taken as shiftQueueCommand. Creating it issues nothing."""
        if isinstance(target, bool):
            return cls(unit, UnitCommandTypes.Unload_All, extra=int(target))
        if target is None:
            return cls(unit, UnitCommandTypes.Unload_All, extra=int(bool(shiftQueueCommand)))
        return cls._position(unit, UnitCommandTypes.Unload_All_Position, target, int(bool(shiftQueueCommand)))

    @classmethod
    def rightClick(cls, unit, target, shiftQueueCommand=False):
        """Command for unit to right click a Unit or Position target; shiftQueueCommand queues it. Creating it issues nothing."""
        if _is_unit_target(target):
            return cls._unit_target(unit, UnitCommandTypes.Right_Click_Unit, target, int(bool(shiftQueueCommand)))
        return cls._position(unit, UnitCommandTypes.Right_Click_Position, target, int(bool(shiftQueueCommand)))

    @classmethod
    def haltConstruction(cls, unit):
        """Command for unit to halt its construction. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Halt_Construction)
    @classmethod
    def cancelConstruction(cls, unit):
        """Command for unit to cancel its construction. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cancel_Construction)
    @classmethod
    def cancelAddon(cls, unit):
        """Command for unit to cancel the addon in production. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cancel_Addon)
    @classmethod
    def cancelTrain(cls, unit, slot=-2):
        """Command for unit to cancel training: the given queue slot, or the last queued unit when slot is negative. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cancel_Train_Slot if index(slot) >= 0 else UnitCommandTypes.Cancel_Train, extra=index(slot))
    @classmethod
    def cancelMorph(cls, unit):
        """Command for unit to cancel its morph. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cancel_Morph)
    @classmethod
    def cancelResearch(cls, unit):
        """Command for unit to cancel its research. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cancel_Research)
    @classmethod
    def cancelUpgrade(cls, unit):
        """Command for unit to cancel its upgrade. Creating it issues nothing."""
        return cls(unit, UnitCommandTypes.Cancel_Upgrade)

    @classmethod
    def useTech(cls, unit, tech, target=_UNSET):
        """Command for unit to use the tech, on a Unit or Position target if given; burrowing, cloaking and siege mode without a target become the toggle that matches the unit's current state. Creating it issues nothing."""
        tech = index(tech)
        if target is not _UNSET:
            return (cls._unit_target(unit, UnitCommandTypes.Use_Tech_Unit, target, tech) if _is_unit_target(target)
                    else cls._position(unit, UnitCommandTypes.Use_Tech_Position, target, tech))
        type_id = UnitCommandTypes.Use_Tech
        if tech == TechTypes.Burrowing:
            type_id = UnitCommandTypes.Unburrow if unit.isBurrowed() else UnitCommandTypes.Burrow
        elif tech in (TechTypes.Cloaking_Field, TechTypes.Personnel_Cloaking):
            type_id = UnitCommandTypes.Decloak if unit.isCloaked() else UnitCommandTypes.Cloak
        elif tech == TechTypes.Tank_Siege_Mode:
            type_id = UnitCommandTypes.Unsiege if unit.isSieged() else UnitCommandTypes.Siege
        return cls(unit, type_id, extra=tech)

    @classmethod
    def placeCOP(cls, unit, target):
        """Command for unit to place a Command Operations Program at the TilePosition target. Creating it issues nothing."""
        return cls._position(unit, UnitCommandTypes.Place_COP, target)

    def getType(self):
        """UnitCommandType of the command."""
        return UnitCommandType(self.type)
    def getUnit(self):
        """Unit the command is for; None when not set."""
        return self.unit
    def getTarget(self):
        """Target Unit of the command, or None."""
        return self.target
    def getTargetPosition(self):
        """Target as a Position in pixels (a tile target is multiplied by 32)."""
        return Position(self.x * 32, self.y * 32) if self.type in _TILE_TYPES else Position(self.x, self.y)
    def getTargetTilePosition(self):
        """Target as a TilePosition (a pixel target is divided by 32)."""
        return (TilePosition(self.x, self.y) if self.type in _TILE_TYPES
                else TilePosition(_divide(self.x, 32), _divide(self.y, 32)))
    def getUnitType(self):
        """UnitType of a build, build addon, train or morph command, otherwise UnitTypes.None."""
        return UnitType(self.extra) if self.type in _UNIT_TYPE_TYPES else UnitType()
    def getTechType(self):
        """TechType of a research or tech use command, otherwise TechTypes.None."""
        return TechType(self.extra) if self.type in _TECH_TYPE_TYPES else TechType()
    def getUpgradeType(self):
        """UpgradeType of an upgrade command, otherwise UpgradeTypes.None."""
        return UpgradeType(self.extra) if self.type == UnitCommandTypes.Upgrade else UpgradeType()
    def getSlot(self):
        """Training queue slot of a cancel train slot command, otherwise -1."""
        return self.extra if self.type == UnitCommandTypes.Cancel_Train_Slot else -1
    def isQueued(self):
        """True when the command was queued behind the current orders; False for command types that cannot be queued."""
        return bool(self.extra) if self.type in _QUEUED_TYPES else False
