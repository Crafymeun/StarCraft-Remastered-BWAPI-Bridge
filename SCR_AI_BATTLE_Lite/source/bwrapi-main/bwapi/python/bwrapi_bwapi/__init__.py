"""BWAPI 4.4 for Python: a GameData client of the BWAPI server inside the game. `connect()` or `BWAPIClient` attaches to it, `Broodwar` is
the connected `Game`, and `BwapiModuleRunner` or `python -m bwrapi_bwapi.run` drives an `AIModule` from the server's events."""

from .aimodule import AIModule, TournamentModule
from .api_info import BWAPI_getRevision, BWAPI_isDebug, Tournament
from .api_namespaces import *
from .api_namespaces import __all__ as _api_namespace_exports
from .bullet import Bullet
from .client import BWAPIClient, Client, ServerConnectionError, connect, inject_server
from .containers import Bulletset, Forceset, Playerset, Regionset, SetContainer, Unitset
from .filters import BestFilter, BestUnitFilter, CompareFilter, Filter, Highest, Lowest, UnaryFilter, UnitFilter
from .force import Force
from .game import Event, Game
from .global_game import Broodwar, GameWrapper, endl, ends, flush
from .input_text import *
from .input_text import __all__ as _input_text_exports
from .interface import Interface, InterfaceEvent
from .player import Player
from .region import Region
from .runner import BwapiModuleRunner, dispatch
from .std_stream import bwerr, bwout, err, out
from .type_ids import CoordinateTypeId, EventTypeId, FlagId, LatencyId
from .types import *
from .types import __all__ as _type_exports
from .unit import Unit
from .unit_command import UnitCommand

BulletInterface = Bullet
ForceInterface = Force
PlayerInterface = Player
RegionInterface = Region
UnitInterface = Unit


def __getattr__(name: str):
    if name == "BroodwarPtr":
        from .global_game import _get_current_game

        return _get_current_game()
    raise AttributeError(name)


__all__ = [
    "AIModule", "BWAPIClient", "BWAPI_getRevision", "BWAPI_isDebug", "BestFilter",
    "BestUnitFilter", "Broodwar", "Bullet", "BulletInterface", "Bulletset", "BwapiModuleRunner",
    "Client", "CompareFilter", "CoordinateTypeId", "Event", "EventTypeId", "Filter", "FlagId", "Force",
    "ForceInterface", "Forceset", "Game", "GameWrapper", "Highest", "Interface", "InterfaceEvent", "LatencyId",
    "Lowest", "Player", "PlayerInterface", "Playerset", "Region", "RegionInterface", "Regionset",
    "ServerConnectionError", "SetContainer", "Tournament", "TournamentModule", "UnaryFilter", "Unit",
    "UnitCommand", "UnitFilter", "UnitInterface", "Unitset", "bwerr", "bwout", "connect", "dispatch", "endl", "ends", "err", "flush",
    "inject_server", "out",
]
__all__ += _type_exports + _input_text_exports + _api_namespace_exports
