"""BWAPI Region over a RegionData row of the shared memory."""

from __future__ import annotations

from typing import TYPE_CHECKING, Callable

from .containers import Regionset, Unitset
from .filters import matches as _matches_predicate
from .interface import Interface
from .position import Position, _I32_MAX

if TYPE_CHECKING:
    from .game import Game
    from .unit import Unit


class Region(Interface):
    """A region of the map as the game divides it for pathfinding, backed by its row of the shared region table."""

    __slots__ = ("game", "_d", "_neighbors", "_closest_accessible", "_closest_inaccessible")

    def __init__(self, game: Game, index: int) -> None:
        self.game = game
        self._d = game._data.regions[index]
        self._neighbors = Regionset()
        self._closest_accessible = None
        self._closest_inaccessible = None
        self._client_info = None
        self._interface_events = None

    def _set_neighbors(self) -> None:
        accessible_best = inaccessible_best = 99999
        for i in range(self._d.neighborCount):
            neighbor = self.game.getRegion(self._d.neighbors[i])
            if neighbor is None:
                continue
            self._neighbors.add(neighbor)
            distance = self.getCenter().getApproxDistance(neighbor.getCenter())
            if self.getRegionGroupID() == neighbor.getRegionGroupID():
                if distance < accessible_best:
                    accessible_best = distance
                    self._closest_accessible = neighbor
            elif distance < inaccessible_best:
                inaccessible_best = distance
                self._closest_inaccessible = neighbor

    def __repr__(self) -> str:
        return f"Region({self.getID()})"

    def getID(self) -> int:
        """ID of the region."""
        return self._d.id

    def getRegionGroupID(self) -> int:
        """ID of the group of connected regions; regions with the same group ID can reach each other on the ground."""
        return self._d.islandID

    def getCenter(self) -> Position:
        """Center of the region in pixels."""
        return Position(self._d.center_x, self._d.center_y)

    def isHigherGround(self) -> bool:
        """True when the region is on higher ground."""
        return self._d.isHigherGround

    def getDefensePriority(self) -> int:
        """Defense priority value the game computed for the region."""
        return self._d.priority

    def isAccessible(self) -> bool:
        """True when the game marks the region as accessible."""
        return self._d.isAccessible

    def getBoundsLeft(self) -> int:
        """Left edge of the region's bounding box, in pixels."""
        return self._d.leftMost

    def getBoundsTop(self) -> int:
        """Top edge of the region's bounding box, in pixels."""
        return self._d.topMost

    def getBoundsRight(self) -> int:
        """Right edge of the region's bounding box, in pixels."""
        return self._d.rightMost

    def getBoundsBottom(self) -> int:
        """Bottom edge of the region's bounding box, in pixels."""
        return self._d.bottomMost

    def getNeighbors(self) -> Regionset:
        """Regions next to this one, as a new set."""
        return Regionset(self._neighbors)

    def getClosestAccessibleRegion(self) -> Region | None:
        """Neighbor in the same region group whose center is closest, or None."""
        return self._closest_accessible

    def getClosestInaccessibleRegion(self) -> Region | None:
        """Neighbor in a different region group whose center is closest, or None."""
        return self._closest_inaccessible

    def getDistance(self, other: Region | None) -> int:
        """Approximate pixel distance between the centers of this region and other; 2147483647 for None."""
        if other is None:
            return _I32_MAX
        return self.getCenter().getApproxDistance(other.getCenter())

    def getUnits(self, pred: Callable[[Unit], object] | None = None) -> Unitset:
        """Units inside the region that match pred, as a new set."""
        return self.game.getUnitsInRectangle(
            self.getBoundsLeft(), self.getBoundsTop(), self.getBoundsRight(), self.getBoundsBottom(),
            lambda unit: unit.getRegion() is self and _matches_predicate(unit, pred))
