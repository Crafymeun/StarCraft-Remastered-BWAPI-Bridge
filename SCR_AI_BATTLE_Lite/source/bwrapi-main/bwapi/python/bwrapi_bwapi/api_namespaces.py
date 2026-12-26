"""BWAPI namespace objects (CoordinateType, EventType, Flag, Latency, Positions ...) and the position scale constants."""

from enum import IntEnum

from .position import Point, Position, TilePosition, WalkPosition, _readonly_copy
from .profile import BWAPI_CLIENT_VERSION
from .type_ids import CoordinateTypeId, EventTypeId, FlagId, LatencyId


def _pascal(name: str) -> str:
    return name.title().replace("_", "")


_CoordinateEnum = IntEnum(
    "Enum",
    {_pascal(member.name): int(member) for member in CoordinateTypeId},
    module=__name__,
    qualname="CoordinateType.Enum",
)

_EventEnum = IntEnum(
    "Enum",
    {_pascal(member.name): int(member) for member in EventTypeId},
    module=__name__,
    qualname="EventType.Enum",
)

_FlagEnum = IntEnum(
    "Enum",
    {_pascal(member.name): int(member) for member in FlagId},
    module=__name__,
    qualname="Flag.Enum",
)

_LatencyEnum = IntEnum(
    "Enum",
    {_pascal(member.name): int(member) for member in LatencyId},
    module=__name__,
    qualname="Latency.Enum",
)


class CoordinateType:
    """Origin of a coordinate: None, Screen, Map or Mouse (CoordinateType.Enum has the codes)."""

    Enum = _CoordinateEnum
    Screen = Enum.Screen
    Map = Enum.Map
    Mouse = Enum.Mouse


class EventType:
    """Kinds of game event, such as MatchStart, UnitCreate and SendText (EventType.Enum has the codes)."""

    Enum = _EventEnum
    MatchStart = Enum.MatchStart
    MatchEnd = Enum.MatchEnd
    MatchFrame = Enum.MatchFrame
    MenuFrame = Enum.MenuFrame
    SendText = Enum.SendText
    ReceiveText = Enum.ReceiveText
    PlayerLeft = Enum.PlayerLeft
    NukeDetect = Enum.NukeDetect
    UnitDiscover = Enum.UnitDiscover
    UnitEvade = Enum.UnitEvade
    UnitShow = Enum.UnitShow
    UnitHide = Enum.UnitHide
    UnitCreate = Enum.UnitCreate
    UnitDestroy = Enum.UnitDestroy
    UnitMorph = Enum.UnitMorph
    UnitRenegade = Enum.UnitRenegade
    SaveGame = Enum.SaveGame
    UnitComplete = Enum.UnitComplete


class Flag:
    """Game flags a bot can switch on with Game.enableFlag: CompleteMapInformation and UserInput."""

    Enum = _FlagEnum
    CompleteMapInformation = Enum.CompleteMapInformation
    UserInput = Enum.UserInput
    Max = Enum.Max


class Latency:
    """Command latency in frames for each game mode (single player, LAN and Battle.net levels)."""

    Enum = _LatencyEnum
    SinglePlayer = Enum.SinglePlayer
    LanLow = Enum.LanLow
    LanMedium = Enum.LanMedium
    LanHigh = Enum.LanHigh
    BattlenetLow = Enum.BattlenetLow
    BattlenetMedium = Enum.BattlenetMedium
    BattlenetHigh = Enum.BattlenetHigh


def _add_none_alias(enum_type: type[IntEnum], namespace: type) -> None:
    member = enum_type.__members__["None"]
    enum_type.None_ = member
    setattr(namespace, "None", member)
    namespace.None_ = member


_add_none_alias(_CoordinateEnum, CoordinateType)
_add_none_alias(_EventEnum, EventType)


class Positions:
    """Special Position values: Invalid, None (no position), Unknown (hidden position) and Origin."""

    Invalid = _readonly_copy(Position(32000, 32000))
    None_ = _readonly_copy(Position(32000, 32032))
    Unknown = _readonly_copy(Position(32000, 32064))
    Origin = _readonly_copy(Position(0, 0))


class WalkPositions:
    """Special WalkPosition values: Invalid, None, Unknown and Origin."""

    Invalid = _readonly_copy(WalkPosition(4000, 4000))
    None_ = _readonly_copy(WalkPosition(4000, 4004))
    Unknown = _readonly_copy(WalkPosition(4000, 4008))
    Origin = _readonly_copy(WalkPosition(0, 0))


class TilePositions:
    """Special TilePosition values: Invalid, None, Unknown and Origin."""

    Invalid = _readonly_copy(TilePosition(1000, 1000))
    None_ = _readonly_copy(TilePosition(1000, 1001))
    Unknown = _readonly_copy(TilePosition(1000, 1002))
    Origin = _readonly_copy(TilePosition(0, 0))


for _position_namespace in (Positions, WalkPositions, TilePositions):
    setattr(_position_namespace, "None", _position_namespace.None_)


TILE_SIZE = 32
POSITION_SCALE = 1
WALKPOSITION_SCALE = 8
TILEPOSITION_SCALE = 32
CLIENT_VERSION = BWAPI_CLIENT_VERSION


__all__ = [
    "CLIENT_VERSION",
    "CoordinateType",
    "EventType",
    "Flag",
    "Latency",
    "Point",
    "Position",
    "POSITION_SCALE",
    "Positions",
    "TILE_SIZE",
    "TILEPOSITION_SCALE",
    "TilePosition",
    "TilePositions",
    "WalkPosition",
    "WALKPOSITION_SCALE",
    "WalkPositions",
]
