"""Set containers of BWAPI objects (Unitset, Playerset, Forceset, Regionset, Bulletset) with the C++ set helpers."""

from __future__ import annotations

from itertools import dropwhile
from operator import index as _index
from typing import TYPE_CHECKING, ClassVar, TypeVar

from .api_namespaces import TilePositions
from .position import Position

if TYPE_CHECKING:
    from typing import Self

    from .bullet import Bullet
    from .force import Force
    from .player import Player
    from .region import Region
    from .types import Race
    from .unit import Unit

_T = TypeVar("_T")


def _average(positions) -> Position:
    valid = [position for position in positions if position.isValid()]
    if not valid:
        return Position(0, 0)
    return Position(sum(p.x for p in valid) // len(valid), sum(p.y for p in valid) // len(valid))


class SetContainer(set[_T]):
    """BWAPI SetContainer set semantics, including conditional erase."""

    def contains(self, value: _T) -> bool:
        """True when value is in the set."""
        return value in self
    def size(self) -> int:
        """Number of elements."""
        return len(self)
    def empty(self) -> bool:
        """True when the set has no elements."""
        return not self
    def insert(self, value: _T):
        """Adds value; returns an iterator starting at value and whether it was newly inserted."""
        inserted = value not in self
        self.add(value)
        return dropwhile(lambda item: item != value, iter(self)), inserted

    def erase(self, value: _T) -> int:
        """Removes value; returns 1 if it was present, otherwise 0."""
        count = int(value in self)
        self.discard(value)
        return count
    def erase_if(self, predicate) -> None:
        """Removes every element for which predicate returns true."""
        self.difference_update(value for value in tuple(self) if predicate(value))
    def copy(self) -> Self:
        """Returns a new container of the same type with the same elements."""
        return type(self)(self)
    def __or__(self, other) -> Self: return type(self)(super().__or__(other))
    def __and__(self, other) -> Self: return type(self)(super().__and__(other))
    def __sub__(self, other) -> Self: return type(self)(super().__sub__(other))
    def __xor__(self, other) -> Self: return type(self)(super().__xor__(other))


class Unitset(SetContainer["Unit"]):
    """Set of Unit; the command methods send one command to every unit in it (see Game.issueCommand)."""
    none: ClassVar[Unitset]

    def setClientInfo(self, clientInfo=None, index=0) -> None:
        """Stores clientInfo under index (0-255) on every unit; indexes outside that range are ignored."""
        index = _index(index)
        if not 0 <= index <= 255:
            return
        for unit in self:
            unit.setClientInfo(clientInfo, index)

    def getPosition(self) -> Position:
        """Average position of the units that have a valid position; Position(0, 0) when none do."""
        return _average(unit.getPosition() for unit in self)

    def getLoadedUnits(self) -> Unitset:
        """Union of the units loaded into each unit of the set."""
        return Unitset(v for u in self for v in u.getLoadedUnits())
    def getInterceptors(self) -> Unitset:
        """Union of the interceptors of each unit of the set."""
        return Unitset(v for u in self for v in u.getInterceptors())
    def getLarva(self) -> Unitset:
        """Union of the larva of each unit of the set."""
        return Unitset(v for u in self for v in u.getLarva())

    def _game(self):
        return next(iter(self)).game

    def getUnitsInRadius(self, radius, pred=None) -> Unitset:
        """Units within radius pixels of getPosition() that satisfy pred; empty for an empty set."""
        return Unitset() if not self else self._game().getUnitsInRadius(self.getPosition(), radius, pred)

    def getClosestUnit(self, pred=None, radius=999999) -> Unit | None:
        """Closest unit to getPosition() that satisfies pred within radius pixels, or None (also for an empty set)."""
        return None if not self else self._game().getClosestUnit(self.getPosition(), pred, radius)

    def issueCommand(self, command) -> bool:
        """Issues command to every unit through Game.issueCommand; True when at least one unit accepted it, False for an empty set."""
        return self._game().issueCommand(self, command) if self else False

    def _issue(self, factory, *args) -> bool:
        from .unit_command import UnitCommand

        return self.issueCommand(getattr(UnitCommand, factory)(None, *args))

    def attack(self, target, shiftQueueCommand=False) -> bool:
        """Sends an attack-move to a Position target or an attack on a Unit target to every unit; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("attack", target, shiftQueueCommand)

    def build(self, type, target=None) -> bool:
        """Sends a build of type at the TilePosition target to every unit; without a target it is a train. True when at least one unit accepted it."""
        from .unit_command import _to_tile_position

        if target is None or _to_tile_position(target) == TilePositions.None_:
            return self.train(type)
        return self._issue("build", target, type)

    def buildAddon(self, type) -> bool:
        """Asks each unit separately to build the addon type; True when at least one unit accepted it."""
        result = False
        for unit in self:
            result = unit.buildAddon(type) or result
        return result

    def train(self, type) -> bool:
        """Sends a train of type to every unit; True when at least one unit accepted it."""
        return self._issue("train", type)
    def morph(self, type) -> bool:
        """Sends a morph into type to every unit; True when at least one unit accepted it."""
        return self._issue("morph", type)
    def setRallyPoint(self, target) -> bool:
        """Sets the rally point of every unit to a Position or Unit target; True when at least one unit accepted it."""
        return self._issue("setRallyPoint", target)
    def move(self, target, shiftQueueCommand=False) -> bool:
        """Sends a move to the Position target to every unit; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("move", target, shiftQueueCommand)
    def patrol(self, target, shiftQueueCommand=False) -> bool:
        """Sends a patrol to the Position target to every unit; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("patrol", target, shiftQueueCommand)
    def holdPosition(self, shiftQueueCommand=False) -> bool:
        """Sends hold position to every unit; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("holdPosition", shiftQueueCommand)
    def stop(self, shiftQueueCommand=False) -> bool:
        """Sends stop to every unit; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("stop", shiftQueueCommand)
    def follow(self, target, shiftQueueCommand=False) -> bool:
        """Makes every unit follow the Unit target; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("follow", target, shiftQueueCommand)
    def gather(self, target, shiftQueueCommand=False) -> bool:
        """Makes every unit gather from the resource Unit target; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("gather", target, shiftQueueCommand)
    def returnCargo(self, shiftQueueCommand=False) -> bool:
        """Makes every unit return its carried resources; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("returnCargo", shiftQueueCommand)
    def repair(self, target, shiftQueueCommand=False) -> bool:
        """Makes every unit repair the Unit target; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("repair", target, shiftQueueCommand)
    def burrow(self) -> bool:
        """Sends burrow to every unit; True when at least one unit accepted it."""
        return self._issue("burrow")
    def unburrow(self) -> bool:
        """Sends unburrow to every unit; True when at least one unit accepted it."""
        return self._issue("unburrow")
    def cloak(self) -> bool:
        """Sends cloak to every unit; True when at least one unit accepted it."""
        return self._issue("cloak")
    def decloak(self) -> bool:
        """Sends decloak to every unit; True when at least one unit accepted it."""
        return self._issue("decloak")
    def siege(self) -> bool:
        """Sends siege mode to every unit; True when at least one unit accepted it."""
        return self._issue("siege")
    def unsiege(self) -> bool:
        """Sends tank mode to every unit; True when at least one unit accepted it."""
        return self._issue("unsiege")
    def lift(self) -> bool:
        """Lifts off every unit; True when at least one unit accepted it."""
        return self._issue("lift")
    def load(self, target, shiftQueueCommand=False) -> bool:
        """Sends every unit to load into the Unit target (or the target into it, if the units are transports); shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("load", target, shiftQueueCommand)

    def unloadAll(self, target=None, shiftQueueCommand=False) -> bool:
        """Unloads all cargo of every unit, at a Position target if one is given; a bool in place of target is taken as shiftQueueCommand. True when at least one unit accepted it."""
        if type(target) is bool:
            shiftQueueCommand, target = target, None
        return self._issue("unloadAll", target, shiftQueueCommand)

    def rightClick(self, target, shiftQueueCommand=False) -> bool:
        """Sends a right click on a Position or Unit target to every unit; shiftQueueCommand appends it to the order queue. True when at least one unit accepted it."""
        return self._issue("rightClick", target, shiftQueueCommand)
    def haltConstruction(self) -> bool:
        """Halts the construction of every unit; True when at least one unit accepted it."""
        return self._issue("haltConstruction")
    def cancelConstruction(self) -> bool:
        """Cancels the construction of every unit; True when at least one unit accepted it."""
        return self._issue("cancelConstruction")
    def cancelAddon(self) -> bool:
        """Cancels the addon in production of every unit; True when at least one unit accepted it."""
        return self._issue("cancelAddon")
    def cancelTrain(self, slot=-2) -> bool:
        """Cancels training on every unit: the training queue slot given, or the last queued unit for the default -2. True when at least one unit accepted it."""
        return self._issue("cancelTrain", slot)
    def cancelMorph(self) -> bool:
        """Cancels the morph of every unit; True when at least one unit accepted it."""
        return self._issue("cancelMorph")
    def cancelResearch(self) -> bool:
        """Cancels the research of every unit; True when at least one unit accepted it."""
        return self._issue("cancelResearch")
    def cancelUpgrade(self) -> bool:
        """Cancels the upgrade of every unit; True when at least one unit accepted it."""
        return self._issue("cancelUpgrade")

    def useTech(self, tech, target=None) -> bool:
        """With a target, sends the tech use to every unit; without one, asks each unit separately, so burrow, cloak and siege toggle on each unit's own state. True when at least one unit accepted it."""
        if target is not None:
            return self._issue("useTech", tech, target)
        # Burrow, cloak and siege toggle on each unit's own state.
        result = False
        for unit in self:
            result = unit.useTech(tech) or result
        return result


class _ConstUnitset(Unitset):
    def _immutable(self, *args, **kwargs):
        raise TypeError("Unitset.none is a constant")

    add = update = clear = discard = remove = pop = _immutable
    difference_update = intersection_update = symmetric_difference_update = _immutable
    __ior__ = __iand__ = __isub__ = __ixor__ = _immutable
    insert = erase = erase_if = _immutable

    def copy(self) -> Unitset: return Unitset(self)
    def __or__(self, other) -> Unitset: return Unitset(set.__or__(self, other))
    def __and__(self, other) -> Unitset: return Unitset(set.__and__(self, other))
    def __sub__(self, other) -> Unitset: return Unitset(set.__sub__(self, other))
    def __xor__(self, other) -> Unitset: return Unitset(set.__xor__(self, other))


Unitset.none = _ConstUnitset()


class Playerset(SetContainer["Player"]):
    """Set of Player."""

    def getUnits(self) -> Unitset:
        """All units owned by the players of the set."""
        return Unitset(unit for player in self for unit in player._units)
    def getRaces(self) -> SetContainer[Race]:
        """Set of the races of the players."""
        return SetContainer(player.getRace() for player in self)
    def setAlliance(self, allies=True, alliedVictory=True) -> None:
        """Calls Game.setAlliance for each player: allies sets the alliance, alliedVictory whether victory is shared."""
        for player in self:
            player.game.setAlliance(player, allies, alliedVictory)


class Forceset(SetContainer["Force"]):
    """Set of Force."""

    def getPlayers(self) -> Playerset:
        """All players of the forces."""
        return Playerset(player for force in self for player in force.getPlayers())


class Regionset(SetContainer["Region"]):
    """Set of Region."""
    def getCenter(self) -> Position:
        """Average of the region centers; Position(0, 0) when none is valid."""
        return _average(region.getCenter() for region in self)

    def getUnits(self, pred=None) -> Unitset:
        """Units inside the regions that satisfy pred."""
        return Unitset(unit for region in self for unit in region.getUnits(pred))


class Bulletset(SetContainer["Bullet"]):
    """Set of Bullet."""
