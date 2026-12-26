"""BWAPI Bullet over a BulletData row of the shared memory."""

from __future__ import annotations

from typing import TYPE_CHECKING

from .interface import Interface
from .position import Position
from .types import BulletType

if TYPE_CHECKING:
    from .game import Game
    from .player import Player
    from .unit import Unit


class Bullet(Interface):
    """A bullet, missile or other projectile in flight."""

    __slots__ = ("game", "_id", "_d")

    def __init__(self, game: Game, bullet_id: int) -> None:
        self.game = game
        self._id = bullet_id
        self._d = game._data.bullets[bullet_id]
        self._client_info = None
        self._interface_events = None

    def __repr__(self) -> str:
        return f"Bullet({self._id}, {self.getType()})"

    def getID(self) -> int:
        """ID of the bullet."""
        return self._d.id

    def getPlayer(self) -> Player | None:
        """Player that fired the bullet, or None."""
        return self.game.getPlayer(self._d.player)

    def getType(self) -> BulletType:
        """Type of the bullet."""
        return BulletType(self._d.type)

    def getSource(self) -> Unit | None:
        """Unit that fired the bullet, or None."""
        return self.game.getUnit(self._d.source)

    def getPosition(self) -> Position:
        """Position of the bullet in pixels."""
        return Position(self._d.positionX, self._d.positionY)

    def getAngle(self) -> float:
        """Direction the bullet moves in, in radians."""
        return self._d.angle

    def getVelocityX(self) -> float:
        """Horizontal velocity in pixels per frame."""
        return self._d.velocityX

    def getVelocityY(self) -> float:
        """Vertical velocity in pixels per frame."""
        return self._d.velocityY

    def getTarget(self) -> Unit | None:
        """Unit the bullet is aimed at, or None."""
        return self.game.getUnit(self._d.target)

    def getTargetPosition(self) -> Position:
        """Position the bullet is aimed at, in pixels."""
        return Position(self._d.targetPositionX, self._d.targetPositionY)

    def getRemoveTimer(self) -> int:
        """Frames until the bullet is removed."""
        return self._d.removeTimer

    def exists(self) -> bool:
        """True while the bullet exists."""
        return self._d.exists

    def isVisible(self, player: Player | None = None) -> bool:
        """True when the bullet is visible to player; by default the local player, or any player when there is
        none."""
        visible = self._d.isVisible
        if player is None:
            player = self.game.self()
        if player is None:
            return any(visible)
        player_id = player.getID()
        return 0 <= player_id < len(visible) and visible[player_id]
