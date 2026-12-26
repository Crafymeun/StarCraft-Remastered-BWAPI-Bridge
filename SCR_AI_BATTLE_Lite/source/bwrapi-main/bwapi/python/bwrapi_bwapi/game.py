# SPDX-License-Identifier: LGPL-3.0-only
"""BWAPI Game over the GameData the in-game server fills."""

from __future__ import annotations

import re
from bisect import bisect_left, bisect_right
from ctypes import c_int32, c_uint8, sizeof
from collections.abc import Iterable
from operator import attrgetter, itemgetter
from operator import index as _index

from typing import TYPE_CHECKING, Callable

from . import gamedata as _gd
from .bullet import Bullet
from .containers import Bulletset, Forceset, Playerset, Regionset, Unitset
from .filters import Filter, matches as _matches_predicate
from .force import Force
from .interface import Interface
from .player import Player
from .position import Position, TilePosition
from .region import Region
from .type_ids import EventTypeId
from .types import (DamageTypes, Error, Errors, GameType, Races, TechType, TechTypes, UnitType, UnitTypes,
                    UpgradeType, UpgradeTypes, WeaponTypes)
from .unit import Unit

if TYPE_CHECKING:
    from .unit_command import UnitCommand

_text = _gd.decode_text
_COORD_SCREEN, _COORD_MAP, _COORD_MOUSE = 1, 2, 3
_SPLIT_TILE_FLAG, _SPLIT_TILE_REGION_MASK = 0x2000, 0x1FFF
_NONE_POSITION = (32000, 32032)
_NO_EVENT_POSITION = Position(*_NONE_POSITION)
_EVENT_KINDS = {int(kind): kind for kind in EventTypeId}
_new_event = object.__new__
_UNIT_EVENTS = frozenset((
    EventTypeId.UNIT_DISCOVER, EventTypeId.UNIT_EVADE, EventTypeId.UNIT_SHOW, EventTypeId.UNIT_HIDE,
    EventTypeId.UNIT_CREATE, EventTypeId.UNIT_DESTROY, EventTypeId.UNIT_RENEGADE, EventTypeId.UNIT_MORPH,
    EventTypeId.UNIT_COMPLETE,
))
# Game.cpp damageRatio[DamageType][UnitSizeType], in 1/256.
_DAMAGE_RATIO = (
    (0, 0, 0, 0, 0, 0),
    (0, 128, 192, 256, 0, 0),
    (0, 256, 128, 64, 0, 0),
    (0, 256, 256, 256, 0, 0),
    (0, 256, 256, 256, 0, 0),
    (0, 0, 0, 0, 0, 0),
    (0, 0, 0, 0, 0, 0),
)
_NO_UNIT_TYPE = UnitType()
_MAX_UNIT_WIDTH = None
_MAX_UNIT_HEIGHT = None


# vsnprintf(buffer[256], 255, ...) keeps 254 bytes; the 2048 byte draw buffer is longer than a GameData string.
_PRINTF_LIMIT = 254


_C_SPEC = re.compile(r"%([-+ #0]*)(\*|\d+)?(?:\.(\*|\d+))?(hh|h|ll|l|I64|I32|I|j|z|t|L)?([diouxXcsfFeEgGp%])")
_C_BITS = {"hh": 8, "h": 16, "ll": 64, "I64": 64, "j": 64}
_POINTER_DIGITS = 8


def _c_arguments(format: str, args: tuple) -> tuple[str, tuple]:
    """The Python format and arguments that print what the 32-bit C vsnprintf prints: each integer argument is cut to the width its length modifier and conversion give it, and `%p` is the uppercase hex of a pointer."""
    folded = list(args)
    taken = 0
    pieces: list[str] = []
    end = 0
    for spec in _C_SPEC.finditer(format):
        flags, width, precision, length, conversion = spec.groups()
        pieces.append(format[end:spec.start()])
        end = spec.end()
        if conversion == "%":
            pieces.append("%%")
            continue
        taken += (width == "*") + (precision == "*")
        value = folded[taken] if taken < len(folded) else None
        taken += 1
        if isinstance(value, int):
            bits = _C_BITS.get(length, 32)
            if conversion in "di":
                value = (value + (1 << bits - 1)) % (1 << bits) - (1 << bits - 1)
            elif conversion in "uxXo":
                value %= 1 << bits
            elif conversion == "c":
                value %= 256
            elif conversion == "p":
                value = f"{value % (1 << 32):0{_POINTER_DIGITS}X}"
                conversion, precision = "s", None
            folded[taken - 1] = value
        elif conversion == "p":
            conversion, precision = "s", None
        pieces.append(f"%{flags}{width or ''}{'.' + precision if precision is not None else ''}{'d' if conversion == 'u' else conversion}")
    pieces.append(format[end:])
    return "".join(pieces), tuple(folded)


def _vsnprintf(format: str, args: tuple) -> str:
    """The text printf(format, args...) makes: extra arguments are ignored; a format Python cannot fill is kept as written."""
    python_format, args = _c_arguments(format, args)
    while True:
        try:
            return python_format % args
        except (TypeError, ValueError):
            if not args:
                return format
            args = args[:-1]


def _terrain_rows(game: Game) -> tuple[int, int, list[bytes]]:
    """The map size and, for each tile column, one byte per tile that is non-zero where the terrain is buildable."""
    data = game._data
    width, height = data.mapWidth, data.mapHeight
    return width, height, [bytes(data.isBuildable[x]) for x in range(width)]


def _footprint_buildable(terrain: tuple[int, int, list[bytes]], x: int, y: int, width: int, height: int) -> bool:
    """Whether the tile rectangle lies inside the map on buildable terrain, which `canBuildHere` demands first."""
    map_width, map_height, columns = terrain
    if x < 0 or y < 0 or x + width > map_width or y + height > map_height:
        return False
    return all(0 not in columns[tile][y:y + height] for tile in range(x, x + width))


def _xy(value, y=None, point=None) -> tuple[int, int]:
    if point is not None:
        value = point
    elif y is not None:
        return _index(value), _index(y)
    if isinstance(value, tuple):
        return _index(value[0]), _index(value[1])
    if value is None:
        raise TypeError("a position or both of its coordinates are required")
    return value.x, value.y


def _is_point(value) -> bool:
    return isinstance(value, tuple) or (hasattr(value, "x") and hasattr(value, "y"))


def _points(args, count) -> list[int]:
    values: list[int] = []
    rest = list(args)
    while len(values) < count * 2:
        item = rest.pop(0)
        if _is_point(item):
            values.extend(_xy(item))
        else:
            values.append(_index(item))
    return [*values, *rest]


def _named(args, keywords, plain, point) -> tuple:
    """`args` followed by the arguments passed by name, in the order of the overload they belong to: the names
    `point` when its first name is given or the first argument is a point, otherwise the names `plain`."""
    if not keywords:
        return args
    names = point if point[0] in keywords or (args and _is_point(args[0])) else plain
    rest = names[len(args):]
    given = [name for name in rest if name in keywords]
    if len(given) != len(keywords) or given != list(rest[:len(given)]):
        raise TypeError(f"the arguments {', '.join(keywords)} do not fit ({', '.join(names)})")
    return (*args, *(keywords[name] for name in given))


def _shape_values(args, points, scalars, takes_solid):
    values = _points(args, points)
    head, rest = values[:points * 2], values[points * 2:]
    scalar_values, rest = [_index(value) for value in rest[:scalars]], rest[scalars:]
    if len(scalar_values) < scalars:
        raise TypeError("a draw call is missing its radius")
    if not rest:
        raise TypeError("a draw call needs a colour")
    solid = rest[1] if takes_solid and len(rest) > 1 else False
    return head, scalar_values, rest[0], bool(solid)


class Event:
    """One game event: its type plus the unit, player, position, text or winner flag that type uses."""

    __slots__ = ("_type", "_unit", "_player", "_position", "_text", "_winner")

    def __init__(self, type=EventTypeId.NONE, unit=None, player=None, position=None, text=None, winner=False):
        if isinstance(type, Event):
            source = type
            type, unit, player = source._type, source._unit, source._player
            position, text, winner = source._position, source._text, source._winner
        self._type = EventTypeId(type)
        self._unit = unit
        self._player = player
        self._position = Position(*_NONE_POSITION) if position is None else Position(position)
        self._text = None
        self._winner = bool(winner)
        self.setText(text)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Event):
            return NotImplemented
        return (self._type == other._type and self._position == other._position and self._unit is other._unit
                and self._player is other._player and self._winner == other._winner and self._text == other._text)

    __hash__ = None

    def __copy__(self) -> Event:
        return Event(self)

    def __deepcopy__(self, memo) -> Event:
        # Unit and Player are handles the Game owns; a copy keeps pointing at them.
        copied = memo[id(self)] = Event(self)
        return copied

    def __repr__(self) -> str:
        return f"Event({self._type.name})"

    @staticmethod
    def MatchStart() -> Event:
        """Event for the start of a match."""
        return Event(EventTypeId.MATCH_START)

    @staticmethod
    def MatchEnd(isWinner: bool) -> Event:
        """Event for the end of a match; isWinner tells whether the local player won."""
        return Event(EventTypeId.MATCH_END, winner=isWinner)

    @staticmethod
    def MatchFrame() -> Event:
        """Event for a game frame during a match."""
        return Event(EventTypeId.MATCH_FRAME)

    @staticmethod
    def MenuFrame() -> Event:
        """Event for a frame while the game is in a menu."""
        return Event(EventTypeId.MENU_FRAME)

    @staticmethod
    def SendText(text: str | None = None) -> Event:
        """Event for a chat message the local player sent."""
        return Event(EventTypeId.SEND_TEXT, text=text)

    @staticmethod
    def ReceiveText(player: Player, text: str | None = None) -> Event:
        """Event for a chat message that player sent."""
        return Event(EventTypeId.RECEIVE_TEXT, player=player, text=text)

    @staticmethod
    def PlayerLeft(player: Player) -> Event:
        """Event for a player leaving the game."""
        return Event(EventTypeId.PLAYER_LEFT, player=player)

    @staticmethod
    def NukeDetect(target: Position) -> Event:
        """Event for a detected nuclear launch; target is the strike position in pixels."""
        return Event(EventTypeId.NUKE_DETECT, position=target)

    @staticmethod
    def UnitDiscover(unit: Unit) -> Event:
        """Event for a unit becoming accessible to the bot."""
        return Event(EventTypeId.UNIT_DISCOVER, unit)

    @staticmethod
    def UnitEvade(unit: Unit) -> Event:
        """Event for a unit no longer being accessible to the bot."""
        return Event(EventTypeId.UNIT_EVADE, unit)

    @staticmethod
    def UnitShow(unit: Unit) -> Event:
        """Event for a unit becoming visible."""
        return Event(EventTypeId.UNIT_SHOW, unit)

    @staticmethod
    def UnitHide(unit: Unit) -> Event:
        """Event for a unit no longer being visible."""
        return Event(EventTypeId.UNIT_HIDE, unit)

    @staticmethod
    def UnitCreate(unit: Unit) -> Event:
        """Event for a unit being created."""
        return Event(EventTypeId.UNIT_CREATE, unit)

    @staticmethod
    def UnitDestroy(unit: Unit) -> Event:
        """Event for a unit being destroyed."""
        return Event(EventTypeId.UNIT_DESTROY, unit)

    @staticmethod
    def UnitMorph(unit: Unit) -> Event:
        """Event for a unit changing its type."""
        return Event(EventTypeId.UNIT_MORPH, unit)

    @staticmethod
    def UnitRenegade(unit: Unit) -> Event:
        """Event for a unit changing its owner."""
        return Event(EventTypeId.UNIT_RENEGADE, unit)

    @staticmethod
    def SaveGame(gameName: str | None = None) -> Event:
        """Event for the game being saved under gameName."""
        return Event(EventTypeId.SAVE_GAME, text=gameName)

    @staticmethod
    def UnitComplete(unit: Unit) -> Event:
        """Event for a unit finishing construction or training."""
        return Event(EventTypeId.UNIT_COMPLETE, unit)

    def getType(self) -> EventTypeId:
        """Type of the event."""
        return self._type

    def getPosition(self) -> Position:
        """Copy of the event position in pixels; the invalid position (32000, 32032) when the event has none."""
        return Position(self._position)

    def getText(self) -> str:
        """Text of the event; an empty string when the event has none."""
        return "" if self._text is None else self._text

    def getUnit(self) -> Unit | None:
        """Unit of the event, or None when the event has none."""
        return self._unit

    def getPlayer(self) -> Player | None:
        """Player of the event, or None when the event has none."""
        return self._player

    def isWinner(self) -> bool:
        """True when this is a match-end event of a won match."""
        return self._winner

    def setType(self, type: EventTypeId | int) -> Event:
        """Sets the event type and returns the event."""
        self._type = EventTypeId(type)
        return self

    def setPosition(self, position: Position) -> Event:
        """Sets the event position (pixels) and returns the event."""
        self._position = Position(position)
        return self

    def setText(self, text: str | None) -> Event:
        """Sets the event text, cut at its first NUL character, and returns the event."""
        self._text = None if text is None else str(text).split("\0", 1)[0]
        return self

    def setUnit(self, unit: Unit | None) -> Event:
        """Sets the event unit and returns the event."""
        self._unit = unit
        return self

    def setPlayer(self, player: Player | None) -> Event:
        """Sets the event player and returns the event."""
        self._player = player
        return self

    def setWinner(self, isWinner: bool) -> Event:
        """Sets the winner flag and returns the event."""
        self._winner = bool(isWinner)
        return self


_UNIT_ID = attrgetter("_id")
_TYPE_WORD = _gd.UnitData.type.offset // 4
_TRANSPORT_WORD = _gd.UnitData.transport.offset // 4
_LINK_WORDS = tuple(getattr(_gd.UnitData, field).offset // 4 for field in ("type", "transport", "hatchery", "carrier"))
_LARVA = int(UnitTypes.Zerg_Larva)
_INTERCEPTOR = int(UnitTypes.Protoss_Interceptor)
_PSI_FIELD_ROWS = ((5, 10), (2, 13), (1, 14), (0, 15), (0, 15), (0, 15), (0, 15), (1, 14), (2, 13), (5, 10))


def _gather(indexes: list[int]):
    if len(indexes) > 1:
        return itemgetter(*indexes)
    return lambda words: tuple(words[index] for index in indexes)


def _indexes(values: tuple[int, ...], value: int):
    index = -1
    try:
        while True:
            index = values.index(value, index + 1)
            yield index
    except ValueError:
        return


class Game(Interface):
    """The running match as the bot sees it: map, players, units, events and the commands the bot issues.

    Values are read from the shared GameData and change only when Client.update() delivers a new frame. Queries
    that need a match return empty sets, None or False outside one.
    """

    def __init__(self, data: _gd.GameData) -> None:
        self._data = data
        self._client_info = None
        self._interface_events = None
        self._event_holders: set[Interface] = set()
        self._retired = False
        self._last_error = Error()
        self._text_size = 1
        self._forces = tuple(Force(self, i) for i in range(_gd.MAX_FORCES))
        self._players = tuple(Player(self, i) for i in range(_gd.MAX_PLAYERS))
        self._units = tuple(Unit(self, i) for i in range(_gd.MAX_UNITS))
        self._bullets = tuple(Bullet(self, i) for i in range(_gd.MAX_BULLETS))
        self._finder = None
        bullet_size = sizeof(_gd.BulletData)
        self._bullet_exists = memoryview((c_uint8 * (bullet_size * _gd.MAX_BULLETS)).from_buffer(data.bullets))[
            _gd.BulletData.exists.offset::bullet_size]
        self._unit_stride = sizeof(_gd.UnitData) // 4
        self._unit_words = memoryview((c_int32 * (self._unit_stride * _gd.MAX_UNITS)).from_buffer(data.units)).cast("B").cast("i")
        self._clear_all()

    def _retire(self) -> None:
        self._retired = True

    def _hold_events(self) -> None:
        pass

    def _clear_all(self) -> None:
        self._in_game = False
        self._connected: dict[Unit, Unitset] = {}
        self._loaded: dict[Unit, Unitset] = {}
        self._link_reads = None
        self._link_key = None
        self._start_locations: list[TilePosition] = []
        self._force_set = Forceset()
        self._player_set = Playerset()
        self._bullet_set = Bulletset()
        self._accessible = Unitset()
        self._minerals = Unitset()
        self._geysers = Unitset()
        self._neutral_units = Unitset()
        self._static_minerals = Unitset()
        self._static_geysers = Unitset()
        self._static_neutral_units = Unitset()
        self._selected = Unitset()
        self._pylons = Unitset()
        self._events: list[Event] = []
        self._nuke_dots: list[Position] = []
        self._self = self._enemy = self._neutral = None
        self._allies = Playerset()
        self._enemies = Playerset()
        self._observers = Playerset()
        for unit in self._units:
            unit._clear()
        for player in self._players:
            player._units = Unitset()
        self._regions = Regionset()
        self._region_array: list[Region | None] = [None] * _gd.MAX_REGIONS
        # Only the units and regions lose their events with the match.
        self._event_holders.intersection_update(holder for holder in self._event_holders if isinstance(holder, (Bullet, Force, Player)))

    def _on_update(self) -> None:
        data = self._data
        for i in range(data.eventCount):
            kind = data.events[i].type
            if kind == EventTypeId.MATCH_START:
                self._on_match_start()
            if kind in (EventTypeId.MATCH_FRAME, EventTypeId.MENU_FRAME):
                self._on_match_frame()
        if self._in_game and not data.isInGame:
            self._clear_all()

    def _on_match_start(self) -> None:
        self._clear_all()
        self._in_game = True
        data = self._data
        self._force_set = Forceset(self._forces[i] for i in range(1, data.forceCount))
        self._player_set = Playerset(self._players[i] for i in range(data.playerCount))
        for i in range(data.initialUnitCount):
            unit = self._units[i]
            if unit.exists():
                self._accessible.add(unit)
            unit._save_initial_state()
        self._start_locations = [TilePosition(data.startLocations[i].x, data.startLocations[i].y)
                                 for i in range(data.startLocationCount)]
        for i in range(data.regionCount):
            region = Region(self, i)
            self._region_array[i] = region
            self._regions.add(region)
        for i in range(data.regionCount):
            self._region_array[i]._set_neighbors()
        self._self = self.getPlayer(data.self)
        self._enemy = self.getPlayer(data.enemy)
        self._neutral = self.getPlayer(data.neutral)
        self._on_match_frame()
        self._static_minerals = Unitset(self._minerals)
        self._static_geysers = Unitset(self._geysers)
        self._static_neutral_units = Unitset(self._neutral_units)
        self._text_size = 1

    def _on_match_frame(self) -> None:
        data = self._data
        self._finder = None
        exists = self._bullet_exists.tobytes()
        self._bullet_set = Bulletset() if exists.count(0) == len(exists) else Bulletset(
            bullet for bullet, present in zip(self._bullets, exists) if present)
        self._nuke_dots = [Position(data.nukeDots[i].x, data.nukeDots[i].y) for i in range(data.nukeDotCount)]
        events = []
        for i in range(data.eventCount):
            raw = data.events[i]
            events.append(self._make_event(raw))
            kind = raw.type
            if kind == EventTypeId.UNIT_DISCOVER:
                self._discover(self._units[raw.v1], True)
            elif kind == EventTypeId.UNIT_EVADE:
                self._discover(self._units[raw.v1], False)
            elif kind == EventTypeId.UNIT_RENEGADE:
                unit = self._units[raw.v1]
                for player in self._player_set:
                    player._units.discard(unit)
                owner = unit.getPlayer()
                if owner is not None:
                    owner._units.add(unit)
            elif kind == EventTypeId.UNIT_MORPH:
                unit = self._units[raw.v1]
                if unit.getType() == UnitTypes.Resource_Vespene_Geyser:
                    self._geysers.add(unit)
                    self._neutral_units.add(unit)
                elif unit.getType().isRefinery():
                    self._geysers.discard(unit)
                    self._neutral_units.discard(unit)
        self._events = events
        self._relink()
        self._selected = Unitset(unit for i in range(data.selectedUnitCount)
                                 if (unit := self.getUnit(data.selectedUnits[i])) is not None)
        self._update_player_sets()
        self._process_interface_events()

    def _discover(self, unit: Unit, discovered: bool) -> None:
        change = Unitset.add if discovered else Unitset.discard
        change(self._accessible, unit)
        self._link_reads = None
        owner = unit.getPlayer()
        if owner is None:
            return
        change(owner._units, unit)
        kind = unit.getType()
        if owner.isNeutral():
            change(self._neutral_units, unit)
            if kind.isMineralField():
                change(self._minerals, unit)
            elif kind == UnitTypes.Resource_Vespene_Geyser:
                change(self._geysers, unit)
        elif owner is self._self and kind == UnitTypes.Protoss_Pylon:
            change(self._pylons, unit)

    def _update_player_sets(self) -> None:
        me = self._self
        self._allies, self._enemies, self._observers = Playerset(), Playerset(), Playerset()
        if me is None:
            return
        for player in self._player_set:
            if player.leftGame() or player.isDefeated() or player is me:
                continue
            if me.isAlly(player):
                self._allies.add(player)
            if me.isEnemy(player):
                self._enemies.add(player)
            if player.isObserver():
                self._observers.add(player)

    def _process_interface_events(self) -> None:
        self._update_interface_events()
        holders = self._event_holders
        if not holders:
            return
        for unit in self._accessible:
            if unit in holders:
                unit._update_interface_events() if unit.exists() else unit._clear_interface_events()
        for force in self._force_set:
            if force in holders:
                force._update_interface_events()
        for bullet in self._bullet_set:
            if bullet in holders:
                bullet._update_interface_events() if bullet.exists() else bullet._clear_interface_events()
        for region in self._regions:
            if region in holders:
                region._update_interface_events()
        for player in self._player_set:
            if player in holders:
                player._update_interface_events()

    def _make_event(self, raw) -> Event:
        kind = _EVENT_KINDS.get(raw.type)
        if kind is None:
            kind = EventTypeId(raw.type)
        event = _new_event(Event)
        event._type = kind
        event._unit = event._player = event._text = None
        event._position = _NO_EVENT_POSITION
        event._winner = False
        if kind in _UNIT_EVENTS:
            event._unit = self.getUnit(raw.v1)
        elif kind == EventTypeId.MATCH_END:
            event.setWinner(raw.v1 != 0)
        elif kind == EventTypeId.NUKE_DETECT:
            event.setPosition(Position(raw.v1, raw.v2))
        elif kind == EventTypeId.PLAYER_LEFT:
            event.setPlayer(self.getPlayer(raw.v1))
        elif kind in (EventTypeId.SAVE_GAME, EventTypeId.SEND_TEXT):
            event.setText(_text(self._data.eventStrings[raw.v1].value))
        elif kind == EventTypeId.RECEIVE_TEXT:
            event.setPlayer(self.getPlayer(raw.v1))
            event.setText(_text(self._data.eventStrings[raw.v2].value))
        return event

    # A full array drops the write instead of raising.
    def _add_string(self, text: str, limit: int = 1023) -> int | None:
        data = self._data
        index = data.stringCount
        if index >= _gd.MAX_STRINGS:
            return None
        # StrCopy strncpy(dst, src, 1023), the cut backed off to a character boundary.
        raw = _gd.encode_text(text)
        raw = raw[:_gd.text_prefix_length(raw, limit)]
        data.strings[index].value = raw
        data.stringCount = index + 1
        return index

    def _add_command(self, type: int, value1: int = 0, value2: int = 0) -> None:
        data = self._data
        if data.commandCount >= _gd.MAX_COMMANDS:
            return
        command = data.commands[data.commandCount]
        command.type, command.value1, command.value2 = type, value1, value2
        data.commandCount += 1

    def _add_unit_command(self, type: int, unit: int, target: int, x: int, y: int, extra: int) -> None:
        data = self._data
        if data.unitCommandCount >= _gd.MAX_UNIT_COMMANDS:
            return
        command = data.unitCommands[data.unitCommandCount]
        command.type, command.unitIndex, command.targetIndex = type, unit, target
        command.x, command.y, command.extra = x, y, extra
        data.unitCommandCount += 1

    def _add_shape(self, type, ctype, x1, y1, x2=0, y2=0, extra1=0, extra2=0, color=0, is_solid=False) -> None:
        data = self._data
        if not data.hasGUI or data.shapeCount >= _gd.MAX_SHAPES:
            return
        shape = data.shapes[data.shapeCount]
        shape.type, shape.ctype, shape.x1, shape.y1, shape.x2, shape.y2 = type, int(ctype), x1, y1, x2, y2
        shape.extra1, shape.extra2, shape.color, shape.isSolid = extra1, extra2, int(color), bool(is_solid)
        data.shapeCount += 1

    def getForces(self) -> Forceset:
        """Forces of the match as a new set: every force ID from 1 up, as the BWAPI client gives them; force 0 is left out."""
        return Forceset(self._force_set)

    def getPlayers(self) -> Playerset:
        """All players of the match, including the neutral player and observers, as a new set."""
        return Playerset(self._player_set)

    def getAllUnits(self) -> Unitset:
        """Units currently accessible to the bot (discovered and not yet evaded), as a new set."""
        return Unitset(self._accessible)

    def getMinerals(self) -> Unitset:
        """Accessible mineral fields, as a new set."""
        return Unitset(self._minerals)

    def getGeysers(self) -> Unitset:
        """Accessible vespene geysers that have no refinery on them, as a new set."""
        return Unitset(self._geysers)

    def getNeutralUnits(self) -> Unitset:
        """Accessible units of the neutral player, as a new set."""
        return Unitset(self._neutral_units)

    def getStaticMinerals(self) -> Unitset:
        """Mineral fields that were accessible when the match started; the set does not change during the match."""
        return Unitset(self._static_minerals)

    def getStaticGeysers(self) -> Unitset:
        """Vespene geysers that were accessible when the match started; the set does not change during the match."""
        return Unitset(self._static_geysers)

    def getStaticNeutralUnits(self) -> Unitset:
        """Neutral units that were accessible when the match started; the set does not change during the match."""
        return Unitset(self._static_neutral_units)

    def getBullets(self) -> Bulletset:
        """Bullets that currently exist, as a new set."""
        return Bulletset(self._bullet_set)

    def getNukeDots(self) -> list[Position]:
        """Pixel positions of the nuclear launch dots currently shown."""
        return list(self._nuke_dots)

    def getEvents(self) -> list[Event]:
        """Events of the current frame, in the order they happened."""
        return list(self._events)

    def getStartLocations(self) -> list[TilePosition]:
        """Start locations of the map in tile coordinates."""
        return list(self._start_locations)

    def getAllRegions(self) -> Regionset:
        """All regions of the map, as a new set."""
        return Regionset(self._regions)

    def getSelectedUnits(self) -> Unitset:
        """Units the local player has selected, as a new set. Resets the last error."""
        self.setLastError()
        return Unitset(self._selected)

    def getForce(self, forceID: int) -> Force | None:
        """Force with the given ID, or None when the ID is out of range."""
        return self._forces[forceID] if 0 <= forceID < len(self._forces) else None

    def getPlayer(self, playerID: int) -> Player | None:
        """Player with the given ID, or None when the ID is out of range."""
        return self._players[playerID] if 0 <= playerID < len(self._players) else None

    def getUnit(self, unitID: int) -> Unit | None:
        """Unit with the given unit ID, or None when the ID is out of range."""
        return self._units[unitID] if 0 <= unitID < len(self._units) else None

    def indexToUnit(self, unitIndex: int) -> Unit | None:
        """Unit stored in the given slot (0 to 1699) of the shared unit array, or None when the slot is out of
        range."""
        if not 0 <= unitIndex < _gd.MAX_UNIT_INDEX:
            return None
        return self.getUnit(self._data.unitArray[unitIndex])

    def getRegion(self, regionID: int) -> Region | None:
        """Region with the given ID, or None when no such region exists."""
        return self._region_array[regionID] if 0 <= regionID < self._data.regionCount else None

    def self(self) -> Player | None:
        """The bot's own player, or None when there is none (for example outside a match)."""
        return self._self

    def enemy(self) -> Player | None:
        """The player the game reports as the enemy, or None when there is none."""
        return self._enemy

    def neutral(self) -> Player | None:
        """The neutral player, or None outside a match."""
        return self._neutral

    def allies(self) -> Playerset:
        """Players allied with the local player, excluding itself and players that left or were defeated."""
        return Playerset(self._allies)

    def enemies(self) -> Playerset:
        """Players hostile to the local player, excluding players that left or were defeated."""
        return Playerset(self._enemies)

    def observers(self) -> Playerset:
        """Observer players, excluding players that left or were defeated."""
        return Playerset(self._observers)

    def getGameType(self) -> GameType:
        """Game type of the match."""
        return GameType(self._data.gameType)

    def getLatency(self) -> int:
        """Latency setting of the match: the delay in frames between issuing a command and the game executing it."""
        return self._data.latency

    def getFrameCount(self) -> int:
        """Number of frames since the match started."""
        return self._data.frameCount

    def getReplayFrameCount(self) -> int:
        """Total number of frames of the replay being watched."""
        return self._data.replayFrameCount

    def getFPS(self) -> int:
        """Frames per second the game is currently running at."""
        return self._data.fps

    def getAverageFPS(self) -> float:
        """Average frames per second of the game."""
        return self._data.averageFPS

    def getMousePosition(self) -> Position:
        """Mouse cursor position in screen pixels."""
        return Position(self._data.mouseX, self._data.mouseY)

    def getMouseState(self, button: int) -> bool:
        """True while the given mouse button (MouseButton value) is held down."""
        button = _index(button)
        return 0 <= button < _gd.MOUSE_MAX and self._data.mouseState[button]

    def getKeyState(self, key: int) -> bool:
        """True while the given key (Key value) is held down."""
        key = _index(key)
        return 0 <= key < _gd.KEY_MAX and self._data.keyState[key]

    def getScreenPosition(self) -> Position:
        """Map position in pixels of the top-left corner of the visible screen."""
        return Position(self._data.screenX, self._data.screenY)

    def isFlagEnabled(self, flag: int) -> bool:
        """True when the given flag (FlagId value) is enabled."""
        return 0 <= flag < _gd.FLAG_MAX and self._data.flags[flag]

    def isInGame(self) -> bool:
        """True while a match is running."""
        return self._data.isInGame

    def isMultiplayer(self) -> bool:
        """True when the match is a multiplayer game."""
        return self._data.isMultiplayer

    def isBattleNet(self) -> bool:
        """True when the match is played on Battle.net."""
        return self._data.isBattleNet

    def isPaused(self) -> bool:
        """True while the game is paused."""
        return self._data.isPaused

    def isReplay(self) -> bool:
        """True when a replay is being watched."""
        return self._data.isReplay

    def getLatencyFrames(self) -> int:
        """Delay in frames between a command being issued and the game executing it."""
        return self._data.latencyFrames

    def getLatencyTime(self) -> int:
        """Delay in milliseconds between a command being issued and the game executing it."""
        return self._data.latencyTime

    def getRemainingLatencyFrames(self) -> int:
        """Frames until a command sent in the current frame would be executed."""
        return self._data.remainingLatencyFrames

    def getRemainingLatencyTime(self) -> int:
        """Milliseconds until a command sent in the current frame would be executed."""
        return self._data.remainingLatencyTime

    def getRevision(self) -> int:
        """BWAPI revision number reported by the server."""
        return self._data.revision

    def getClientVersion(self) -> int:
        """Client version number reported in the shared game data."""
        return self._data.client_version

    def isDebug(self) -> bool:
        """True when the server reports a debug build."""
        return self._data.isDebug

    def isLatComEnabled(self) -> bool:
        """True when latency compensation is enabled."""
        return self._data.hasLatCom

    def isGUIEnabled(self) -> bool:
        """True when the game draws its GUI; draw calls are ignored while it does not."""
        return self._data.hasGUI

    def getInstanceNumber(self) -> int:
        """Number of this game instance, as reported by the server."""
        return self._data.instanceID

    def getAPM(self, includeSelects: bool = False) -> int:
        """Actions per minute of the bot; select actions count only when includeSelects is True."""
        return self._data.botAPM_selects if includeSelects else self._data.botAPM_noselects

    def elapsedTime(self) -> int:
        """Game time elapsed, in seconds."""
        return self._data.elapsedTime

    def countdownTimer(self) -> int:
        """Value of the map countdown timer, in game seconds."""
        return self._data.countdownTimer

    def getLastEventTime(self) -> int:
        """Always 0."""
        return 0

    def getRandomSeed(self) -> int:
        """Random seed of the match."""
        return self._data.randomSeed

    def getLastError(self) -> Error:
        """Error set by the most recent call that reports one; Errors.None_ when that call succeeded."""
        return self._last_error

    def setLastError(self, e: Error | int = Errors.None_) -> bool:
        """Sets the last error (default Errors.None_) and returns True when it is Errors.None_."""
        self._last_error = Error(e)
        return self._last_error == Errors.None_

    def mapWidth(self) -> int:
        """Map width in build tiles (32 pixels each)."""
        return self._data.mapWidth

    def mapHeight(self) -> int:
        """Map height in build tiles (32 pixels each)."""
        return self._data.mapHeight

    def mapFileName(self) -> str:
        """File name of the map, without its directory."""
        return _text(self._data.mapFileName)

    def mapPathName(self) -> str:
        """Full path of the map file."""
        return _text(self._data.mapPathName)

    def mapName(self) -> str:
        """Name of the map as stored in the map file."""
        return _text(self._data.mapName)

    def mapHash(self) -> str:
        """Hash of the map file as reported by the server."""
        return _text(self._data.mapHash)

    def _valid_position(self, x: int, y: int) -> bool:
        return 0 <= x < self._data.mapWidth * 32 and 0 <= y < self._data.mapHeight * 32

    def _tile(self, x, y, point=None) -> tuple[int, int] | None:
        x, y = _xy(x, y, point)
        if x < 0 or y < 0 or x >= self._data.mapWidth or y >= self._data.mapHeight:
            return None
        return x, y

    def isWalkable(self, walkX=None, walkY=None, *, position=None) -> bool:
        """True when the 8x8 pixel walk tile is walkable; False outside the map."""
        walkX, walkY = _xy(walkX, walkY, position)
        if walkX < 0 or walkY < 0 or walkX >= self._data.mapWidth * 4 or walkY >= self._data.mapHeight * 4:
            return False
        return self._data.isWalkable[walkX][walkY]

    def getGroundHeight(self, tileX=None, tileY=None, *, position=None) -> int:
        """Ground height of the build tile: 0, 2 and 4 are low, high and very high ground, 1, 3 and 5 the same
        levels with a doodad; 0 outside the map."""
        tile = self._tile(tileX, tileY, position)
        return 0 if tile is None else self._data.getGroundHeight[tile[0]][tile[1]]

    def isBuildable(self, tileX=None, tileY=None, includeBuildings: bool = False, *, position=None) -> bool:
        """True when the build tile is buildable terrain; with includeBuildings also False when a building occupies
        it. False outside the map."""
        if type(tileY) is bool:
            tileY, includeBuildings = None, tileY
        tile = self._tile(tileX, tileY, position)
        if tile is None:
            return False
        tx, ty = tile
        return self._data.isBuildable[tx][ty] and (not includeBuildings or not self._data.isOccupied[tx][ty])

    def isVisible(self, tileX=None, tileY=None, *, position=None) -> bool:
        """True when the build tile is currently visible to the local player; False outside the map."""
        tile = self._tile(tileX, tileY, position)
        return tile is not None and self._data.isVisible[tile[0]][tile[1]]

    def isExplored(self, tileX=None, tileY=None, *, position=None) -> bool:
        """True when the build tile has been explored by the local player; False outside the map."""
        tile = self._tile(tileX, tileY, position)
        return tile is not None and self._data.isExplored[tile[0]][tile[1]]

    def hasCreep(self, tileX=None, tileY=None, *, position=None) -> bool:
        """True when the build tile is covered by creep; False outside the map."""
        tile = self._tile(tileX, tileY, position)
        return tile is not None and self._data.hasCreep[tile[0]][tile[1]]

    def getRegionAt(self, x=None, y=None, *, position=None) -> Region | None:
        """Region containing the pixel position, or None when there is none. A position outside the map also sets
        the error Invalid_Parameter."""
        x, y = _xy(x, y, position)
        if not self._valid_position(x, y):
            self.setLastError(Errors.Invalid_Parameter)
            return None
        data = self._data
        region_id = data.mapTileRegionId[x // 32][y // 32]
        if region_id & _SPLIT_TILE_FLAG:
            split = region_id & _SPLIT_TILE_REGION_MASK
            if split >= len(data.mapSplitTilesMiniTileMask):
                return None
            shift = (x & 0x1F) // 8 + ((y & 0x1F) // 8) * 4
            if (data.mapSplitTilesMiniTileMask[split] >> shift) & 1:
                return self.getRegion(data.mapSplitTilesRegion2[split])
            return self.getRegion(data.mapSplitTilesRegion1[split])
        return self.getRegion(region_id)

    def hasPath(self, source: Position, destination: Position) -> bool:
        """True when a ground unit can walk from source to destination (pixel positions); otherwise sets the error
        Unreachable_Location."""
        source, destination = Position(*_xy(source)), Position(*_xy(destination))
        if self._valid_position(source.x, source.y) and self._valid_position(destination.x, destination.y):
            a, b = self.getRegionAt(source), self.getRegionAt(destination)
            if a is not None and b is not None and a.getRegionGroupID() == b.getRegionGroupID():
                return self.setLastError()
        return self.setLastError(Errors.Unreachable_Location)

    def _relink(self) -> None:
        accessible = self._accessible
        if self._link_reads is None:
            ids = tuple(map(_UNIT_ID, accessible))
            self._link_reads = (ids, max(ids, default=-1) + 1, None)
            self._link_key = None
        ids, end, gathers = self._link_reads
        words, stride = self._unit_words, self._unit_stride
        # The links depend only on these four columns.
        key = tuple(words[word::stride][:end].tobytes() for word in _LINK_WORDS)
        if key == self._link_key:
            return
        self._link_key = key
        for links in (self._connected, self._loaded):
            for owner in [owner for owner in links if owner in accessible]:
                del links[owner]
        if gathers is None:
            gathers = (_gather([unit_id * stride + _TYPE_WORD for unit_id in ids]),
                       _gather([unit_id * stride + _TRANSPORT_WORD for unit_id in ids]))
            self._link_reads = (ids, end, gathers)
        read_types, read_transports = gathers
        units = self._units
        types = read_types(words)
        for kind, field in ((_LARVA, "hatchery"), (_INTERCEPTOR, "carrier")):
            for position in _indexes(types, kind):
                unit = units[ids[position]]
                if (owner := self.getUnit(getattr(unit._d, field))) is not None:
                    self._connected.setdefault(owner, Unitset()).add(unit)
        transports = read_transports(words)
        for transport_id in set(transports):
            if (owner := self.getUnit(transport_id)) is None:
                continue
            for position in _indexes(transports, transport_id):
                self._loaded.setdefault(owner, Unitset()).add(units[ids[position]])

    def _finder_columns(self):
        if self._finder is None:
            data = self._data
            count = data.unitSearchSize
            columns = []
            for array in (data.xUnitSearch, data.yUnitSearch):
                flat = (c_int32 * (2 * len(array))).from_buffer(array)[:2 * count]
                columns.append((flat[1::2], flat[0::2]))
            self._finder = columns
        return self._finder

    def _units_in_rectangle(self, left, top, right, bottom):
        global _MAX_UNIT_WIDTH, _MAX_UNIT_HEIGHT
        if _MAX_UNIT_WIDTH is None:
            _MAX_UNIT_WIDTH, _MAX_UNIT_HEIGHT = UnitTypes.maxUnitWidth(), UnitTypes.maxUnitHeight()
        (x_values, x_ids), (y_values, y_ids) = self._finder_columns()
        r, b = right, bottom
        width_extended = right - left + 1 < _MAX_UNIT_WIDTH
        # The official check compares top - bottom, which holds for every non-empty rectangle.
        height_extended = top - bottom + 1 < _MAX_UNIT_HEIGHT
        if width_extended:
            r += _MAX_UNIT_WIDTH
        if height_extended:
            b += _MAX_UNIT_HEIGHT
        x_start = bisect_left(x_values, left)
        x_end = bisect_right(x_values, r + 1, x_start)
        y_start = bisect_left(y_values, top)
        y_end = bisect_right(y_values, b + 1, y_start)
        flags: dict[int, int] = {}
        units = self._units
        for unit_id in x_ids[x_start:x_end]:
            if flags.get(unit_id, 0) == 0:
                if not width_extended or (0 <= unit_id < len(units) and units[unit_id].getLeft() <= right):
                    flags[unit_id] = 1
        for unit_id in y_ids[y_start:y_end]:
            if flags.get(unit_id, 0) == 1:
                if not height_extended or (0 <= unit_id < len(units) and units[unit_id].getTop() <= bottom):
                    flags[unit_id] = 2
        for unit_id in x_ids[x_start:x_end]:
            if flags.get(unit_id, 0) == 2 and 0 <= unit_id < len(units) and units[unit_id].exists():
                yield units[unit_id]
            flags[unit_id] = 0

    def getUnitsInRectangle(self, left=None, top=None, right=None, bottom=None, pred=None, *,
                            topLeft=None, bottomRight=None) -> Unitset:
        """Units whose area overlaps the pixel rectangle and that match pred (a filter or callable), as a new set."""
        if topLeft is not None:
            left = topLeft
        if bottomRight is not None:
            top = bottomRight
        if _is_point(left):
            if right is not None:
                pred = right
            (left, top), (right, bottom) = _xy(left), _xy(top)
        return Unitset(unit for unit in self._units_in_rectangle(left, top, right, bottom)
                       if _matches_predicate(unit, pred))

    def getClosestUnitInRectangle(self, center: Position, pred: Callable[[Unit], object] | None = None, left: int = 0,
                                top: int = 0, right: int = 999999, bottom: int = 999999) -> Unit | None:
        """Closest unit to center among the units in the pixel rectangle that match pred, or None when there is
        none."""
        center = Position(*_xy(center))
        best, best_distance = None, 99999999
        for unit in self._units_in_rectangle(left, top, right, bottom):
            if _matches_predicate(unit, pred):
                distance = unit.getDistance(center)
                if distance < best_distance:
                    best, best_distance = unit, distance
        return best

    def getBestUnit(self, best: Callable[[Unit, Unit], Unit], pred: Callable[[Unit], object] | None,
                    center: Position | None = None, radius: int = 999999) -> Unit | None:
        """Best unit within radius pixels of center that matches pred, where best(a, b) returns the better of two
        units; None when none match."""
        x, y = (0, 0) if center is None else _xy(center)
        top_left = Position(x - radius, y - radius).makeValid()
        bottom_right = Position(x + radius, y + radius).makeValid()
        result = None
        for unit in self._units_in_rectangle(top_left.x, top_left.y, bottom_right.x, bottom_right.y):
            if _matches_predicate(unit, pred):
                result = unit if result is None else best(result, unit)
        return result

    def getUnitsOnTile(self, tileX=None, tileY=None, pred=None, *, tile=None) -> Unitset:
        """Units overlapping the build tile that match pred, as a new set; empty outside the map."""
        if tile is not None:
            tileX = tile
        if _is_point(tileX):
            x, y = _xy(tileX)
            if tileY is not None:
                pred = tileY
        else:
            x, y = _xy(tileX, tileY)
        if self._tile(x, y) is None:
            return Unitset()
        return self.getUnitsInRectangle(x * 32, y * 32, x * 32 + 32, y * 32 + 32, pred)

    def getUnitsInRadius(self, x=None, y=None, radius=None, pred=None, *, center=None) -> Unitset:
        """Units within radius pixels of the center (Unit.getDistance) that match pred, as a new set."""
        if center is not None:
            x = center
        if _is_point(x):
            if y is not None:
                radius, pred = y, pred if radius is None else radius
            x, y = _xy(x)
        center = Position(x, y)
        return self.getUnitsInRectangle(
            x - radius, y - radius, x + radius, y + radius,
            lambda unit: unit.getDistance(center) <= radius and _matches_predicate(unit, pred))

    def getClosestUnit(self, center: Position, pred: Callable[[Unit], object] | None = None,
                       radius: int = 999999) -> Unit | None:
        """Closest unit to center within radius pixels that matches pred, or None when there is none."""
        center = Position(*_xy(center))
        return self.getClosestUnitInRectangle(
            center, lambda unit: unit.getDistance(center) <= radius and _matches_predicate(unit, pred),
            center.x - radius, center.y - radius, center.x + radius, center.y + radius)

    def getDamageFrom(self, fromType: UnitType, toType: UnitType, fromPlayer: Player | None = None,
                      toPlayer: Player | None = None) -> int:
        """Damage one attack of fromType deals to toType, counting the upgrades of fromPlayer (none when omitted)
        and the armor upgrades of toPlayer (the local player when omitted)."""
        return _damage(UnitType(fromType), UnitType(toType), fromPlayer, toPlayer or self._self)

    def getDamageTo(self, toType: UnitType, fromType: UnitType, toPlayer: Player | None = None,
                    fromPlayer: Player | None = None) -> int:
        """Damage one attack of fromType deals to toType, counting the upgrades of fromPlayer (the local player
        when omitted) and the armor upgrades of toPlayer (none when omitted)."""
        return _damage(UnitType(fromType), UnitType(toType), fromPlayer or self._self, toPlayer)

    def issueCommand(self, units: Iterable[Unit], command: UnitCommand) -> bool:
        """Issues the command to every unit in units; True when at least one unit accepted it."""
        success = False
        for unit in units:
            success = unit.issueCommand(command) or success
        return success

    def setScreenPosition(self, x=None, y=None, *, p=None) -> None:
        """Scrolls the screen so that its top-left corner is at the map position (pixels)."""
        self._add_command(_gd.CommandType.SetScreenPosition, *_xy(x, y, p))

    def pingMinimap(self, x=None, y=None, *, p=None) -> None:
        """Pings the minimap at the map position (pixels)."""
        self._add_command(_gd.CommandType.PingMinimap, *_xy(x, y, p))

    def enableFlag(self, flag: int) -> None:
        """Enables a game flag (FlagId value); a flag cannot be disabled again."""
        if 0 <= flag < _gd.FLAG_MAX and not self._data.flags[flag]:
            self._add_command(_gd.CommandType.EnableFlag, flag)

    def printf(self, format: str, *args) -> None:
        """Prints a message in the local game's chat area; extra arguments fill printf-style % fields of format."""
        if (index := self._add_string(_vsnprintf(format, args), _PRINTF_LIMIT)) is not None:
            self._add_command(_gd.CommandType.Printf, index)

    vPrintf = printf

    def sendText(self, format: str, *args) -> None:
        """Sends a chat message to all players; extra arguments fill printf-style % fields of format."""
        self.sendTextEx(False, format, *args)

    vSendText = sendText

    def sendTextEx(self, toAllies: bool, format: str, *args) -> None:
        """Sends a chat message to allies only when toAllies is True, otherwise to all players."""
        if (index := self._add_string(_vsnprintf(format, args), _PRINTF_LIMIT)) is not None:
            self._add_command(_gd.CommandType.SendText, index, 1 if toAllies else 0)

    vSendTextEx = sendTextEx

    def pauseGame(self) -> None:
        """Pauses the game."""
        self._add_command(_gd.CommandType.PauseGame)

    def resumeGame(self) -> None:
        """Resumes a paused game."""
        self._add_command(_gd.CommandType.ResumeGame)

    def leaveGame(self) -> None:
        """Leaves the current match."""
        self._add_command(_gd.CommandType.LeaveGame)

    def restartGame(self) -> None:
        """Restarts the current match."""
        self._add_command(_gd.CommandType.RestartGame)

    def setLocalSpeed(self, speed: int) -> None:
        """Sets the local game speed as the time per frame in milliseconds (0 runs frames without delay, negative
        restores the default)."""
        self._add_command(_gd.CommandType.SetLocalSpeed, speed)

    def setFrameSkip(self, frameSkip: int) -> None:
        """Sets how many frames are skipped between screen updates; values below 1 set the error Invalid_Parameter."""
        self.setLastError()
        if frameSkip > 0:
            self._add_command(_gd.CommandType.SetFrameSkip, frameSkip)
            return
        self.setLastError(Errors.Invalid_Parameter)

    def setLatCom(self, isEnabled: bool) -> None:
        """Enables or disables latency compensation."""
        self._data.hasLatCom = bool(isEnabled)
        self._add_command(_gd.CommandType.SetLatCom, 1 if isEnabled else 0)

    def setGUI(self, enabled: bool) -> None:
        """Turns the game GUI on or off; draw calls are ignored while it is off."""
        self._data.hasGUI = bool(enabled)
        self._add_command(_gd.CommandType.SetGui, 1 if enabled else 0)

    def setCommandOptimizationLevel(self, level: int) -> None:
        """Sets the level of the game's command optimizer, which merges or drops redundant commands (0 turns it
        off)."""
        self._add_command(_gd.CommandType.SetCommandOptimizerLevel, level)

    def setMap(self, mapFileName: str) -> bool:
        """Sets the map for the next match. Returns False and sets Invalid_Parameter for an empty or too long name,
        or File_Not_Found when the file cannot be opened."""
        if not mapFileName or len(_gd.encode_text(mapFileName)) >= 260:
            return self.setLastError(Errors.Invalid_Parameter)
        try:
            with open(mapFileName, "rb"):
                pass
        except OSError:
            return self.setLastError(Errors.File_Not_Found)
        if (index := self._add_string(mapFileName)) is not None:
            self._add_command(_gd.CommandType.SetMap, index)
        return self.setLastError()

    def setAlliance(self, player: Player | None, allied: bool = True, alliedVictory: bool = True) -> bool:
        """Allies with (allied=True) or un-allies from player; alliedVictory also shares victory. Fails with
        Invalid_Parameter for no player, the local player, or in a replay."""
        if self._self is None or self.isReplay() or player is None or player is self._self:
            return self.setLastError(Errors.Invalid_Parameter)
        self._add_command(_gd.CommandType.SetAllies, player.getID(), (2 if alliedVictory else 1) if allied else 0)
        return self.setLastError()

    def setVision(self, player: Player | None, enabled: bool = True) -> bool:
        """Shares vision with player (enabled=True) or stops sharing it. Fails with Invalid_Parameter for no player
        or, outside replays, the local player."""
        if player is None:
            return self.setLastError(Errors.Invalid_Parameter)
        if not self.isReplay() and (self._self is None or player is self._self):
            return self.setLastError(Errors.Invalid_Parameter)
        self._add_command(_gd.CommandType.SetVision, player.getID(), 1 if enabled else 0)
        return self.setLastError()

    def setRevealAll(self, reveal: bool = True) -> bool:
        """Reveals or hides the whole map; only works in replays, otherwise sets Invalid_Parameter."""
        if not self.isReplay():
            return self.setLastError(Errors.Invalid_Parameter)
        self._add_command(_gd.CommandType.SetRevealAll, 1 if reveal else 0)
        return self.setLastError()

    def setTextSize(self, size: int = 1) -> None:
        """Sets the size of the text drawn afterwards: 0 small, 1 default, 2 large, 3 huge (other values are
        clamped)."""
        self._text_size = min(max(_index(size), 0), 3)

    def drawText(self, ctype, x, y, format: str, *args) -> None:
        """Draws text at (x, y) in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse); extra
        arguments fill printf-style % fields of format."""
        if not self._data.hasGUI:
            return
        if (index := self._add_string(_vsnprintf(format, args))) is not None:
            self._add_shape(_gd.ShapeType.Text, ctype, x, y, 0, 0, index, self._text_size)

    vDrawText = drawText

    def _draw_text_at(self, ctype, args, keywords) -> None:
        args = _named(args, keywords, ("x", "y", "format"), ("p", "format"))
        if _is_point(args[0]):
            x, y = _xy(args[0])
            args = args[1:]
        else:
            x, y, args = args[0], args[1], args[2:]
        self.drawText(ctype, x, y, *args)

    def drawTextMap(self, *args, **keywords) -> None:
        """Draws text at a map position (pixels); extra arguments fill printf-style % fields of the format."""
        self._draw_text_at(_COORD_MAP, args, keywords)

    def drawTextMouse(self, *args, **keywords) -> None:
        """Draws text at an offset from the mouse cursor (pixels); extra arguments fill printf-style % fields of
        the format."""
        self._draw_text_at(_COORD_MOUSE, args, keywords)

    def drawTextScreen(self, *args, **keywords) -> None:
        """Draws text at a screen position (pixels); extra arguments fill printf-style % fields of the format."""
        self._draw_text_at(_COORD_SCREEN, args, keywords)

    def drawBox(self, ctype, *args, **keywords) -> None:
        """Draws a box in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse) from two corners,
        with a Color and optional isSolid."""
        args = _named(args, keywords, ("left", "top", "right", "bottom", "color", "isSolid"), ("leftTop", "rightBottom", "color", "isSolid"))
        (left, top, right, bottom), _, color, solid = _shape_values(args, 2, 0, True)
        self._add_shape(_gd.ShapeType.Box, ctype, left, top, right, bottom, 0, 0, color, solid)

    def drawTriangle(self, ctype, *args, **keywords) -> None:
        """Draws a triangle in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse) from three
        points, with a Color and optional isSolid."""
        args = _named(args, keywords, ("ax", "ay", "bx", "by", "cx", "cy", "color", "isSolid"), ("a", "b", "c", "color", "isSolid"))
        (ax, ay, bx, by, cx, cy), _, color, solid = _shape_values(args, 3, 0, True)
        self._add_shape(_gd.ShapeType.Triangle, ctype, ax, ay, bx, by, cx, cy, color, solid)

    def drawCircle(self, ctype, *args, **keywords) -> None:
        """Draws a circle in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse) from a center
        and radius, with a Color and optional isSolid."""
        args = _named(args, keywords, ("x", "y", "radius", "color", "isSolid"), ("p", "radius", "color", "isSolid"))
        (x, y), (radius,), color, solid = _shape_values(args, 1, 1, True)
        self._add_shape(_gd.ShapeType.Circle, ctype, x, y, 0, 0, radius, 0, color, solid)

    def drawEllipse(self, ctype, *args, **keywords) -> None:
        """Draws an ellipse in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse) from a
        center and two radii, with a Color and optional isSolid."""
        args = _named(args, keywords, ("x", "y", "xrad", "yrad", "color", "isSolid"), ("p", "xrad", "yrad", "color", "isSolid"))
        (x, y), (xrad, yrad), color, solid = _shape_values(args, 1, 2, True)
        self._add_shape(_gd.ShapeType.Ellipse, ctype, x, y, 0, 0, xrad, yrad, color, solid)

    def drawDot(self, ctype, *args, **keywords) -> None:
        """Draws a dot in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse) with a Color."""
        args = _named(args, keywords, ("x", "y", "color"), ("p", "color"))
        (x, y), _, color, _ = _shape_values(args, 1, 0, False)
        self._add_shape(_gd.ShapeType.Dot, ctype, x, y, 0, 0, 0, 0, color, False)

    def drawLine(self, ctype, *args, **keywords) -> None:
        """Draws a line in the coordinate system ctype (CoordinateTypeId 1 screen, 2 map, 3 mouse) between two
        points, with a Color."""
        args = _named(args, keywords, ("x1", "y1", "x2", "y2", "color"), ("a", "b", "color"))
        (x1, y1, x2, y2), _, color, _ = _shape_values(args, 2, 0, False)
        self._add_shape(_gd.ShapeType.Line, ctype, x1, y1, x2, y2, 0, 0, color, False)

    def drawBoxMap(self, *args, **keywords) -> None:
        """Draws a box in map coordinates (pixels from the top-left corner of the map). The color is a Color value;
        isSolid fills the box."""
        self.drawBox(_COORD_MAP, *args, **keywords)

    def drawBoxMouse(self, *args, **keywords) -> None:
        """Draws a box relative to the mouse cursor (pixel offsets). The color is a Color value; isSolid fills the
        box."""
        self.drawBox(_COORD_MOUSE, *args, **keywords)

    def drawBoxScreen(self, *args, **keywords) -> None:
        """Draws a box in screen coordinates (pixels from the top-left corner of the game view). The color is a
        Color value; isSolid fills the box."""
        self.drawBox(_COORD_SCREEN, *args, **keywords)

    def drawTriangleMap(self, *args, **keywords) -> None:
        """Draws a triangle in map coordinates (pixels from the top-left corner of the map). isSolid fills the
        shape."""
        self.drawTriangle(_COORD_MAP, *args, **keywords)

    def drawTriangleMouse(self, *args, **keywords) -> None:
        """Draws a triangle relative to the mouse cursor (pixel offsets). isSolid fills the shape."""
        self.drawTriangle(_COORD_MOUSE, *args, **keywords)

    def drawTriangleScreen(self, *args, **keywords) -> None:
        """Draws a triangle in screen coordinates (pixels from the top-left corner of the game view). isSolid fills
        the shape."""
        self.drawTriangle(_COORD_SCREEN, *args, **keywords)

    def drawCircleMap(self, *args, **keywords) -> None:
        """Draws a circle in map coordinates (pixels from the top-left corner of the map). isSolid fills the shape."""
        self.drawCircle(_COORD_MAP, *args, **keywords)

    def drawCircleMouse(self, *args, **keywords) -> None:
        """Draws a circle relative to the mouse cursor (pixel offsets). isSolid fills the shape."""
        self.drawCircle(_COORD_MOUSE, *args, **keywords)

    def drawCircleScreen(self, *args, **keywords) -> None:
        """Draws a circle in screen coordinates (pixels from the top-left corner of the game view). isSolid fills
        the shape."""
        self.drawCircle(_COORD_SCREEN, *args, **keywords)

    def drawEllipseMap(self, *args, **keywords) -> None:
        """Draws an ellipse in map coordinates (pixels from the top-left corner of the map). isSolid fills the
        shape."""
        self.drawEllipse(_COORD_MAP, *args, **keywords)

    def drawEllipseMouse(self, *args, **keywords) -> None:
        """Draws an ellipse relative to the mouse cursor (pixel offsets). isSolid fills the shape."""
        self.drawEllipse(_COORD_MOUSE, *args, **keywords)

    def drawEllipseScreen(self, *args, **keywords) -> None:
        """Draws an ellipse in screen coordinates (pixels from the top-left corner of the game view). isSolid fills
        the shape."""
        self.drawEllipse(_COORD_SCREEN, *args, **keywords)

    def drawDotMap(self, *args, **keywords) -> None:
        """Draws a dot in map coordinates (pixels from the top-left corner of the map)."""
        self.drawDot(_COORD_MAP, *args, **keywords)

    def drawDotMouse(self, *args, **keywords) -> None:
        """Draws a dot relative to the mouse cursor (pixel offsets)."""
        self.drawDot(_COORD_MOUSE, *args, **keywords)

    def drawDotScreen(self, *args, **keywords) -> None:
        """Draws a dot in screen coordinates (pixels from the top-left corner of the game view)."""
        self.drawDot(_COORD_SCREEN, *args, **keywords)

    def drawLineMap(self, *args, **keywords) -> None:
        """Draws a line in map coordinates (pixels from the top-left corner of the map)."""
        self.drawLine(_COORD_MAP, *args, **keywords)

    def drawLineMouse(self, *args, **keywords) -> None:
        """Draws a line relative to the mouse cursor (pixel offsets)."""
        self.drawLine(_COORD_MOUSE, *args, **keywords)

    def drawLineScreen(self, *args, **keywords) -> None:
        """Draws a line in screen coordinates (pixels from the top-left corner of the game view)."""
        self.drawLine(_COORD_SCREEN, *args, **keywords)


    def hasPowerPrecise(self, *args, **keywords) -> bool:
        """True when a completed pylon powers the pixel position for a building of unitType (buildings that need no
        power always count)."""
        args = _named(args, keywords, ("x", "y", "unitType"), ("position", "unitType"))
        if not args:
            raise TypeError("a position is required")
        if _is_point(args[0]):
            (x, y), rest = _xy(args[0]), args[1:]
        elif len(args) < 2:
            raise TypeError("a y coordinate is required")
        else:
            x, y, rest = _index(args[0]), _index(args[1]), args[2:]
        if len(rest) > 1:
            raise TypeError("invalid arguments for the hasPowerPrecise overloads")
        unit_type = UnitType(rest[0] if rest else _NO_UNIT_TYPE)
        if unit_type < UnitTypes.None_ and (not unit_type.requiresPsi() or not unit_type.isBuilding()):
            return True
        for unit in self._pylons:
            if not unit.exists() or not unit.isCompleted():
                continue
            point = unit.getPosition()
            dx, dy = x - point.x, y - point.y
            if abs(dx) >= 256 or abs(dy) >= 160:
                continue
            lo, hi = _PSI_FIELD_ROWS[(dy + 160) // 32]
            if lo <= (dx + 256) // 32 <= hi:
                return True
        return False

    def hasPower(self, *args, unitType=_NO_UNIT_TYPE, **keywords) -> bool:
        """True when the build tile (or a tile rectangle of the given size, or the footprint of unitType) is
        powered by a completed pylon."""
        args = _named(args, keywords, ("tileX", "tileY", "tileWidth", "tileHeight"), ("position", "tileWidth", "tileHeight"))
        if not args:
            raise TypeError("a tile coordinate is required")
        if _is_point(args[0]):
            x, y = _xy(args[0])
            tail = list(args[1:])
        else:
            if len(args) < 2:
                raise TypeError("a tile y coordinate is required")
            x, y, *tail = args
        if len(tail) in (2, 3):
            width, height = tail[:2]
            if len(tail) == 3:
                unitType = tail[2]
            return self.hasPowerPrecise(x * 32 + width * 16, y * 32 + height * 16, unitType)
        if len(tail) > 1:
            raise TypeError("invalid arguments for the hasPower overloads")
        unit_type = UnitType(tail[0] if tail else unitType)
        if unit_type < UnitTypes.None_:
            return self.hasPowerPrecise(x * 32 + unit_type.tileWidth() * 16, y * 32 + unit_type.tileHeight() * 16, unit_type)
        return self.hasPowerPrecise(x * 32, y * 32, UnitType())

    def canBuildHere(self, position: TilePosition, type: UnitType, builder: Unit | None = None,
                     checkExplored: bool = False) -> bool:
        """True when `type` can be built with its top-left tile at position. Checks terrain, creep and power,
        blocking units and, with builder, whether it can reach the spot; sets the failure as last error."""
        type = UnitType(type)
        x, y = _xy(position, None)
        if builder is not None and builder.game is not self:
            return self.setLastError(Errors.Unit_Not_Owned)
        self.setLastError(Errors.Unbuildable_Location)
        if builder is not None and type.isAddon():
            x, y = x + 4, y + 1
        right, bottom = x + type.tileWidth(), y + type.tileHeight()
        if x < 0 or y < 0 or x >= self.mapWidth() or y >= self.mapHeight() or right * 32 - 1 < 0 or bottom * 32 - 1 < 0 or right > self.mapWidth() or bottom > self.mapHeight():
            return False
        position = TilePosition(x, y)
        if type.isRefinery():
            for geyser in self.getGeysers():
                if geyser.getTilePosition() == position:
                    if geyser.isVisible() and geyser.getType() != UnitTypes.Resource_Vespene_Geyser:
                        return False
                    return self.setLastError()
            return False
        for tx in range(x, right):
            for ty in range(y, bottom):
                if not self.isBuildable(tx, ty) or (checkExplored and not self.isExplored(tx, ty)):
                    return False
        center = Position(x * 32 + type.tileWidth() * 16, y * 32 + type.tileHeight() * 16)
        if builder is not None:
            if not builder.getType().isBuilding():
                if not builder.hasPath(center):
                    return False
            elif not builder.getType().isFlyingBuilding() and type != UnitTypes.Zerg_Nydus_Canal and not type.isFlagBeacon():
                return False
        if type != UnitTypes.Special_Start_Location:
            for unit in self.getUnitsInRectangle(x * 32, y * 32, right * 32, bottom * 32):
                if unit.isFlying() or unit.isLoaded() or (unit is builder and type != UnitTypes.Zerg_Nydus_Canal):
                    continue
                if (unit.getLeft() <= center.x + type.dimensionRight()
                        and unit.getTop() <= center.y + type.dimensionDown()
                        and unit.getRight() >= center.x - type.dimensionLeft()
                        and unit.getBottom() >= center.y - type.dimensionUp()):
                    if not (type.isAddon() and unit.getType().canMove()):
                        return False
            needs_creep = type.requiresCreep()
            if type.getRace() != Races.Zerg or needs_creep:
                for tx in range(x, right):
                    for ty in range(y, bottom):
                        if needs_creep != self.hasCreep(tx, ty):
                            return False
            if type.requiresPsi() and not self.hasPower(position, type):
                return False
        if type.isResourceDepot():
            for mineral in self.getStaticMinerals():
                tile = mineral.getInitialTilePosition()
                if (self.isVisible(tile) or self.isVisible(tile.x + 1, tile.y)) and not mineral.exists():
                    continue
                if x - 5 < tile.x < x + 7 and y - 4 < tile.y < y + 6:
                    return False
            for geyser in self.getStaticGeysers():
                tile = geyser.getInitialTilePosition()
                if x - 7 < tile.x < x + 7 and y - 5 < tile.y < y + 6:
                    return False
        if builder is not None and not builder.getType().isAddon() and type.isAddon():
            if not self.canBuildHere(TilePosition(x - 4, y - 1), builder.getType(), builder, checkExplored):
                return False
        return self.setLastError()

    def getBuildLocation(self, type: UnitType, desiredPosition: TilePosition, maxRange: int = 64,
                         creep: bool = False) -> TilePosition:
        """Tile closest to desiredPosition (within maxRange tiles) where `type` can be built; an invalid tile
        position when there is none."""
        type = UnitType(type)
        dx, dy = _xy(desiredPosition, None)
        self.setLastError()
        if not type.isBuilding():
            self.setLastError(Errors.Incompatible_UnitType)
            return TilePosition(1000, 1000)
        trim = type not in (UnitTypes.Terran_Command_Center, UnitTypes.Protoss_Nexus, UnitTypes.Zerg_Hatchery, UnitTypes.Special_Start_Location)
        if type == UnitTypes.Protoss_Pylon:
            target = self.getClosestUnit(Position(dx * 32, dy * 32), Filter.IsOwned & ~Filter.IsPowered)
            if target is not None:
                point = target.getPosition()
                dx, dy = point.x // 32, point.y // 32
                trim = False
        # PlacementReserve is always 64x64; maxRange only limits the search area.
        width = min(max(maxRange, 0), 64)
        lower = 32 - width // 2
        points = [(x, y) for y in range(lower, lower + width) for x in range(lower, lower + width)]
        sx, sy = dx - 32, dy - 32
        available = set()
        addon = type.canBuildAddon()
        terrain = None if type.isRefinery() else _terrain_rows(self)
        width_tiles, height_tiles = type.tileWidth(), type.tileHeight()
        for x, y in points:
            if terrain is not None and not (_footprint_buildable(terrain, sx + x, sy + y, width_tiles, height_tiles)
                                            and (not addon or _footprint_buildable(terrain, sx + x + 4, sy + y + 1, 2, 2))):
                continue
            if ((not addon or self.canBuildHere(TilePosition(sx + x + 4, sy + y + 1), UnitTypes.Terran_Missile_Turret))
                    and self.canBuildHere(TilePosition(sx + x, sy + y), type)):
                available.add((x, y))
        for x, y in tuple(available):
            if not self.hasPath(Position(dx * 32, dy * 32), Position((sx + x) * 32, (sy + y) * 32)):
                available.discard((x, y))
        if points:
            # The original asks about every cell of the window; the last answer sets the error.
            x, y = points[-1]
            self.hasPath(Position(dx * 32, dy * 32), Position((sx + x) * 32, (sy + y) * 32))
        available = {(x, y) for x, y in available if 0 <= sx + x < self.mapWidth() and 0 <= sy + y < self.mapHeight()}

        def reserve_rectangle(left, top, right, bottom):
            for x in range(max(left, 0), min(right, 64)):
                for y in range(max(top, 0), min(bottom, 64)):
                    available.discard((x, y))

        def reserve_structure(unit, padding):
            point = unit.getPosition()
            extra = unit.getType()
            pw, ph = extra.tileWidth() + padding * 2, extra.tileHeight() + padding * 2
            left = point.x // 32 - type.tileWidth() - pw // 2 - 1 - dx + 32
            top = point.y // 32 - type.tileHeight() - ph // 2 - 1 - dy + 32
            reserve_rectangle(left, top, left + type.tileWidth() + pw + 1, top + type.tileHeight() + ph + 1)

        if available:
            backup = available.copy()
            height = self.getGroundHeight(dx, dy)
            for x, y in points:
                if self.getGroundHeight(sx + x, sy + y) != height:
                    available.discard((x, y))
            if not available:
                available = backup
            player = self.self()
            if not type.isResourceDepot():
                if not type.isAddon():
                    backup = available.copy()
                    for unit in player._units:
                        kind = unit.getType()
                        if (unit.exists() and (unit.isCompleted() or (kind.producesLarva() and unit.isMorphing()))
                                and kind.isBuilding() and (kind.isResourceDepot() or kind.isRefinery())):
                            reserve_structure(unit, 2)
                    if type != UnitTypes.Terran_Bunker:
                        for unit in self.getNeutralUnits():
                            if unit.exists() and unit.getType().isResourceContainer():
                                reserve_structure(unit, 2)
                    if not available:
                        available = backup
                backup = available.copy()
                for unit in player._units:
                    if unit.exists() and unit.getType().canBuildAddon():
                        tile = unit.getTilePosition()
                        left, top = tile.x + 4 - sx, tile.y + 1 - sy
                        reserve_rectangle(left, top, left + 2, top + 2)
                if not available:
                    available = backup
                if type not in (UnitTypes.Protoss_Pylon, UnitTypes.Terran_Bunker, UnitTypes.Terran_Missile_Turret,
                                     UnitTypes.Protoss_Photon_Cannon, UnitTypes.Zerg_Creep_Colony):
                    backup = available.copy()
                    for unit in player._units:
                        if unit.exists():
                            tight = unit.getType() in (UnitTypes.Terran_Barracks, UnitTypes.Terran_Bunker,
                                                       UnitTypes.Zerg_Creep_Colony)
                            reserve_structure(unit, 1 if tight else 2)
                    if not available:
                        available = backup
        if trim:
            backup = available.copy()
            available = {(x, y) for x, y in available if x not in (32, 31, 33, 30, 29, 28, 27) and y not in (32, 31, 33, 30, 29, 28)}
            if not available:
                available = backup
        best = fallback = TilePosition(1000, 1001)
        best_distance = fallback_distance = 999999
        for x, y in sorted(available, key=lambda p: (p[1], p[0])):
            longest, shortest = sorted((abs(32 - x), abs(32 - y)), reverse=True)
            minor = (3 * shortest) >> 3
            distance = longest if shortest <= longest >> 2 else (minor >> 5) + minor + longest - (longest >> 4) - (longest >> 6)
            if distance < best_distance:
                if distance <= maxRange:
                    best_distance, best = distance, TilePosition(sx + x, sy + y)
                elif distance < fallback_distance:
                    fallback_distance, fallback = distance, TilePosition(sx + x, sy + y)
        return fallback if best == TilePosition(1000, 1001) else best

    def canMake(self, type: UnitType, builder: Unit | None = None) -> bool:
        """True when the local player can produce `type` now (cost, supply, requirements, and builder state when
        builder is given); sets the failure as last error."""
        type = UnitType(type)
        self.setLastError()
        player = self.self()
        if player is None:
            return self.setLastError(Errors.Unit_Not_Owned)
        if not player.isUnitAvailable(type):
            return self.setLastError(Errors.Access_Denied)
        required = type.whatBuilds()[0]
        if builder is not None:
            if builder.game is not self or builder.getPlayer() is not player:
                return self.setLastError(Errors.Unit_Not_Owned)
            builder_type = builder.getType()
            if type == UnitTypes.Zerg_Nydus_Canal and builder_type == UnitTypes.Zerg_Nydus_Canal:
                if not builder.isCompleted():
                    return self.setLastError(Errors.Unit_Busy)
                if builder.getNydusExit() is not None:
                    return self.setLastError(Errors.Unknown)
                return True
            if required == UnitTypes.Zerg_Larva and builder_type.producesLarva():
                if not builder.getLarva():
                    return self.setLastError(Errors.Unit_Does_Not_Exist)
            elif builder_type != required:
                return self.setLastError(Errors.Incompatible_UnitType)
            if builder_type in (UnitTypes.Protoss_Carrier, UnitTypes.Hero_Gantrithor):
                capacity = 4 + (4 if player.getUpgradeLevel(UpgradeTypes.Carrier_Capacity) > 0 or builder_type == UnitTypes.Hero_Gantrithor else 0)
                if builder.getInterceptorCount() + len(builder.getTrainingQueue()) >= capacity:
                    return self.setLastError(Errors.Insufficient_Space)
            elif builder_type in (UnitTypes.Protoss_Reaver, UnitTypes.Hero_Warbringer):
                capacity = 5 + (5 if player.getUpgradeLevel(UpgradeTypes.Reaver_Capacity) > 0 or builder_type == UnitTypes.Hero_Warbringer else 0)
                if builder.getScarabCount() + len(builder.getTrainingQueue()) >= capacity:
                    return self.setLastError(Errors.Insufficient_Space)
        if player.minerals() < type.mineralPrice():
            return self.setLastError(Errors.Insufficient_Minerals)
        if player.gas() < type.gasPrice():
            return self.setLastError(Errors.Insufficient_Gas)
        race = type.getRace()
        supply = type.supplyRequired() * (2 if type.isTwoUnitsInOneEgg() else 1)
        if supply > 0 and player.supplyTotal(race) < player.supplyUsed(race) + supply - (required.supplyRequired() if required.getRace() == race else 0):
            return self.setLastError(Errors.Insufficient_Supply)
        addon = UnitType()
        for required_unit, count in sorted(type.requiredUnits().items()):
            if required_unit.isAddon():
                addon = required_unit
            if not player.hasUnitTypeRequirement(required_unit, count):
                return self.setLastError(Errors.Insufficient_Tech)
        if type.requiredTech() != TechTypes.None_ and not player.hasResearched(type.requiredTech()):
            return self.setLastError(Errors.Insufficient_Tech)
        if builder is not None and addon != UnitTypes.None_ and addon.whatBuilds()[0] == type.whatBuilds()[0]:
            actual_addon = builder.getAddon()
            if actual_addon is None or actual_addon.getType() != addon:
                return self.setLastError(Errors.Insufficient_Tech)
        return True

    def canResearch(self, type: TechType, unit: Unit | None = None, checkCanIssueCommandType: bool = True) -> bool:
        """True when the local player can research tech now (optionally with unit as the researcher); sets the
        failure as last error."""
        type = TechType(type)
        player = self.self()
        if player is None:
            return self.setLastError(Errors.Unit_Not_Owned)
        if unit is not None:
            if unit.game is not self or unit.getPlayer() is not player:
                return self.setLastError(Errors.Unit_Not_Owned)
            if not unit.getType().isSuccessorOf(type.whatResearches()):
                return self.setLastError(Errors.Incompatible_UnitType)
            if checkCanIssueCommandType and (unit.isLifted() or not unit.isIdle() or not unit.isCompleted()):
                return self.setLastError(Errors.Unit_Busy)
        if player.isResearching(type):
            return self.setLastError(Errors.Currently_Researching)
        if player.hasResearched(type):
            return self.setLastError(Errors.Already_Researched)
        if not player.isResearchAvailable(type):
            return self.setLastError(Errors.Access_Denied)
        if player.minerals() < type.mineralPrice():
            return self.setLastError(Errors.Insufficient_Minerals)
        if player.gas() < type.gasPrice():
            return self.setLastError(Errors.Insufficient_Gas)
        if not player.hasUnitTypeRequirement(type.requiredUnit()):
            return self.setLastError(Errors.Insufficient_Tech)
        return self.setLastError()

    def canUpgrade(self, type: UpgradeType, unit: Unit | None = None, checkCanIssueCommandType: bool = True) -> bool:
        """True when the local player can start the next level of upgrade now (optionally with unit as the
        researcher); sets the failure as last error."""
        type = UpgradeType(type)
        player = self.self()
        if player is None:
            return self.setLastError(Errors.Unit_Not_Owned)
        if unit is not None:
            if unit.game is not self or unit.getPlayer() is not player:
                return self.setLastError(Errors.Unit_Not_Owned)
            if not unit.getType().isSuccessorOf(type.whatUpgrades()):
                return self.setLastError(Errors.Incompatible_UnitType)
            if checkCanIssueCommandType and (unit.isLifted() or not unit.isIdle() or not unit.isCompleted()):
                return self.setLastError(Errors.Unit_Busy)
        level = player.getUpgradeLevel(type) + 1
        if not player.hasUnitTypeRequirement(type.whatUpgrades()):
            return self.setLastError(Errors.Unit_Does_Not_Exist)
        if not player.hasUnitTypeRequirement(type.whatsRequired(level)):
            return self.setLastError(Errors.Insufficient_Tech)
        if player.isUpgrading(type):
            return self.setLastError(Errors.Currently_Upgrading)
        if level - 1 >= player.getMaxUpgradeLevel(type):
            return self.setLastError(Errors.Fully_Upgraded)
        if player.minerals() < type.mineralPrice(level):
            return self.setLastError(Errors.Insufficient_Minerals)
        if player.gas() < type.gasPrice(level):
            return self.setLastError(Errors.Insufficient_Gas)
        return self.setLastError()


def _damage(from_type: UnitType, to_type: UnitType, from_player, to_player) -> int:
    weapon = from_type.airWeapon() if to_type.isFlyer() else from_type.groundWeapon()
    if weapon in (WeaponTypes.None_, WeaponTypes.Unknown):
        return 0
    damage = from_player.damage(weapon) if from_player is not None else weapon.damageAmount() * weapon.damageFactor()
    if weapon.damageType() != DamageTypes.Ignore_Armor and to_player is not None:
        damage -= min(damage, to_player.armor(to_type))
    return damage * _DAMAGE_RATIO[weapon.damageType()][to_type.size()] // 256
