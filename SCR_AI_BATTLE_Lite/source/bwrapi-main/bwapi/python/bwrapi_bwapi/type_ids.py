"""Integer codes of the event, coordinate type, flag and latency values in the shared memory."""

from __future__ import annotations

from enum import IntEnum
from operator import index


class EventTypeId(IntEnum):
    """Codes of the event type of a game Event."""

    MATCH_START = 0
    MATCH_END = 1
    MATCH_FRAME = 2
    MENU_FRAME = 3
    SEND_TEXT = 4
    RECEIVE_TEXT = 5
    PLAYER_LEFT = 6
    NUKE_DETECT = 7
    UNIT_DISCOVER = 8
    UNIT_EVADE = 9
    UNIT_SHOW = 10
    UNIT_HIDE = 11
    UNIT_CREATE = 12
    UNIT_DESTROY = 13
    UNIT_MORPH = 14
    UNIT_RENEGADE = 15
    SAVE_GAME = 16
    UNIT_COMPLETE = 17
    NONE = 18

    @classmethod
    def _missing_(cls, value):
        """A code outside the list is kept as a nameless value, as the C++ enum holds any int."""
        member = int.__new__(cls, index(value))
        member._name_ = None
        member._value_ = int(member)
        return member


class CoordinateTypeId(IntEnum):
    """Codes of the coordinate origin of a Shape."""

    NONE = 0
    SCREEN = 1
    MAP = 2
    MOUSE = 3


class FlagId(IntEnum):
    """Indexes of the game flags."""

    COMPLETE_MAP_INFORMATION = 0
    USER_INPUT = 1
    MAX = 2


class LatencyId(IntEnum):
    """Values of GameData.latency, the command latency in frames for each game mode."""

    SINGLE_PLAYER = 2
    LAN_LOW = 5
    LAN_MEDIUM = 7
    LAN_HIGH = 9
    BATTLENET_LOW = 14
    BATTLENET_MEDIUM = 19
    BATTLENET_HIGH = 24
