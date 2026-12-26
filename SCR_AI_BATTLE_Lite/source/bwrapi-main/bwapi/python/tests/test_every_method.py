from __future__ import annotations

import inspect
import itertools
import re

import pytest

from bwrapi_bwapi import (
    AIModule, Bullet, Errors, Event, Filter, Force, Game, Highest, K_A, Lowest, M_LEFT, Orders, Player, Position, Races,
    Region, TechTypes, TilePosition, TilePositions, Unit, UnitCommand, UnitCommandTypes, Unitset, UnitTypes, UpgradeTypes,
    WalkPosition, WeaponTypes, dispatch, types,
)
from bwrapi_bwapi.type_ids import EventTypeId as E
from fake_server import FakeServer, set_player, set_unit
from upstream_root import SOURCE, requires_upstream

TYPE_CLASSES = [value for value in vars(types).values()
                if isinstance(value, type) and issubclass(value, types.Type) and value is not types.Type]
NAMESPACES = [getattr(types, cls.__name__ + "s") for cls in TYPE_CLASSES]
LEVELS = (1, 2, 3)
POSITION_OVERLOADS = {"getUnitsInRadius", "getUnitsInRectangle", "getUnitsOnTile", "isWalkable", "getGroundHeight",
                      "isBuildable", "isVisible", "isExplored", "hasCreep", "getRegionAt", "setScreenPosition",
                      "pingMinimap"}


def _public_members(cls: type, *inherited_noise: type) -> list[str]:
    noise = set().union(*(dir(kind) for kind in inherited_noise)) if inherited_noise else set()
    return [name for name in dir(cls) if not name.startswith("_") and name not in noise]


def _type_calls(value: types.Type, name: str):
    member = getattr(value, name)
    parameters = inspect.signature(member).parameters
    yield ()
    if "level" in parameters:
        yield from ((level,) for level in LEVELS)


REQUIRED_TYPE_ARGUMENTS = {"getType": lambda value: (value.getName(),), "isSuccessorOf": lambda value: (value,)}


def _upstream_array(source: str, name: str) -> list[int]:
    body = re.search(rf"\b{name}\[[^\]]*\]\s*=[^{{]*\{{(.*?)\}};", source, re.S).group(1)
    return [int(item) for item in re.findall(r"-?\d+", body)]


def test_upgrade_prices_and_times_at_each_level():
    carapace, armor, shells = UpgradeTypes.Zerg_Carapace, UpgradeTypes.Terran_Infantry_Armor, UpgradeTypes.U_238_Shells
    assert [carapace.gasPrice(level) for level in LEVELS] == [150, 225, 300]
    assert [carapace.mineralPrice(level) for level in LEVELS] == [150, 225, 300]
    assert [carapace.upgradeTime(level) for level in LEVELS] == [4000, 4480, 4960]
    assert [armor.gasPrice(level) for level in LEVELS] == [100, 175, 250]
    assert (shells.gasPrice(), shells.gasPriceFactor(), shells.upgradeTime()) == (150, 0, 1500)


@requires_upstream
def test_upgrade_values_match_the_upstream_tables():
    source = (SOURCE / "BWAPILIB" / "Source" / "UpgradeType.cpp").read_text(encoding="utf-8", errors="replace")
    ore, ore_factor = _upstream_array(source, "defaultOreCostBase"), _upstream_array(source, "defaultOreCostFactor")
    time, time_factor = _upstream_array(source, "defaultTimeCostBase"), _upstream_array(source, "defaultTimeCostFactor")
    repeats = _upstream_array(source, "defaultMaxRepeats")
    assert len(ore) == len(time) == len(repeats) == 63
    for upgrade_id in range(63):
        upgrade = types.UpgradeType(upgrade_id)
        assert upgrade.maxRepeats() == repeats[upgrade_id]
        for level in LEVELS:
            price = ore[upgrade_id] + (level - 1) * ore_factor[upgrade_id]
            assert (upgrade.mineralPrice(level), upgrade.gasPrice(level)) == (price, price)
            assert upgrade.upgradeTime(level) == time[upgrade_id] + (level - 1) * time_factor[upgrade_id]


ME, FOE, NEUTRAL = 0, 1, 11
SOME_UNIT_TYPES = (UnitTypes.Terran_Marine, UnitTypes.Terran_Barracks, UnitTypes.Terran_Machine_Shop,
                   UnitTypes.Zerg_Hatchery, UnitTypes.Zerg_Lurker, UnitTypes.Protoss_Pylon, UnitTypes.None_)
SOME_TECHS = (TechTypes.Stim_Packs, TechTypes.Burrowing, TechTypes.Spider_Mines, TechTypes.Tank_Siege_Mode,
              TechTypes.Lockdown, TechTypes.Archon_Warp, TechTypes.Healing, TechTypes.Cloaking_Field,
              TechTypes.Nuclear_Strike, TechTypes.None_)
SOME_UPGRADES = (UpgradeTypes.Zerg_Carapace, UpgradeTypes.Terran_Infantry_Armor, UpgradeTypes.U_238_Shells,
                 UpgradeTypes.None_)


def _rich_match():
    server = FakeServer()
    data = server.data
    server.connect()
    set_player(data, ME, name="me", race=1, minerals=100000, gas=100000)
    set_player(data, FOE, name="foe", race=0)
    set_player(data, NEUTRAL, name="Neutral", race=7, type=7, force=0, neutral=True)
    data.self, data.enemy, data.neutral = ME, FOE, NEUTRAL
    data.players[ME].isEnemy[FOE] = data.players[FOE].isEnemy[ME] = True
    me = data.players[ME]
    me.supplyTotal[0] = me.supplyTotal[1] = me.supplyTotal[2] = 400
    for field in ("allUnitCount", "visibleUnitCount", "completedUnitCount", "isUnitAvailable"):
        array = getattr(me, field)
        for index in range(len(array)):
            array[index] = 3
    for index in range(len(me.isResearchAvailable)):
        me.isResearchAvailable[index] = me.hasResearched[index] = True
    me.hasResearched[int(TechTypes.Restoration)] = False
    for index in range(len(me.maxUpgradeLevel)):
        me.maxUpgradeLevel[index] = 3
    data.forceCount = 3
    data.latencyFrames, data.remainingLatencyFrames = 2, 2
    data.mapWidth, data.mapHeight = 64, 64
    for x in range(64):
        for y in range(64):
            data.isBuildable[x][y] = True
            data.isVisible[x][y] = data.isExplored[x][y] = True
            data.hasCreep[x][y] = x >= 32
    for x in range(64 * 4):
        for y in range(64 * 4):
            data.isWalkable[x][y] = True
    data.regionCount = 1
    data.regions[0].islandID = 1
    data.regions[0].isAccessible = True
    data.bullets[0].exists = True
    data.bullets[0].type, data.bullets[0].player, data.bullets[0].source, data.bullets[0].target = 0, ME, 0, 1
    full_energy = {"hitPoints": 40, "shields": 20, "energy": 250}
    rows = [
        dict(type=UnitTypes.Terran_SCV, player=ME, x=100, y=100, **full_energy),
        dict(type=UnitTypes.Terran_Marine, player=FOE, x=140, y=100, **full_energy),
        dict(type=UnitTypes.Resource_Mineral_Field, player=NEUTRAL, x=400, y=400, resources=1500),
        dict(type=UnitTypes.Resource_Vespene_Geyser, player=NEUTRAL, x=600, y=400, resources=5000),
        dict(type=UnitTypes.Terran_Barracks, player=ME, x=304, y=176, **full_energy),
        dict(type=UnitTypes.Terran_Command_Center, player=ME, x=800, y=800, isTraining=True, isIdle=False,
             trainingQueueCount=2, **full_energy),
        dict(type=UnitTypes.Terran_Engineering_Bay, player=ME, x=900, y=800, order=int(Orders.Upgrade), isIdle=False,
             upgrade=int(UpgradeTypes.Terran_Infantry_Armor), **full_energy),
        dict(type=UnitTypes.Terran_Academy, player=ME, x=1000, y=800, order=int(Orders.ResearchTech), isIdle=False,
             tech=int(TechTypes.Stim_Packs), **full_energy),
        dict(type=UnitTypes.Terran_Ghost, player=ME, x=200, y=200, **full_energy),
        dict(type=UnitTypes.Terran_Siege_Tank_Tank_Mode, player=ME, x=240, y=200, **full_energy),
        dict(type=UnitTypes.Terran_Siege_Tank_Siege_Mode, player=ME, x=280, y=200, **full_energy),
        dict(type=UnitTypes.Terran_Dropship, player=ME, x=300, y=300, isFlying=True, **full_energy),
        dict(type=UnitTypes.Terran_Science_Vessel, player=ME, x=330, y=300, isFlying=True, **full_energy),
        dict(type=UnitTypes.Terran_Barracks, player=ME, x=500, y=100, isLifted=True, isFlying=True, **full_energy),
        dict(type=UnitTypes.Terran_Factory, player=ME, x=560, y=100, addon=4, completed=False, isIdle=False,
             isConstructing=True, **full_energy),
        dict(type=UnitTypes.Zerg_Hatchery, player=ME, x=1200, y=1200, **full_energy),
        dict(type=UnitTypes.Zerg_Larva, player=ME, x=1200, y=1240, hatchery=15, **full_energy),
        dict(type=UnitTypes.Zerg_Drone, player=ME, x=1300, y=1200, isBurrowed=True, isCarryingMinerals=True,
             **full_energy),
        dict(type=UnitTypes.Zerg_Egg, player=ME, x=1320, y=1200, isMorphing=True, isIdle=False, **full_energy),
        dict(type=UnitTypes.Protoss_Probe, player=ME, x=1500, y=1500, **full_energy),
        dict(type=UnitTypes.Protoss_Carrier, player=ME, x=1540, y=1500, isFlying=True, interceptorCount=4,
             **full_energy),
        dict(type=UnitTypes.Protoss_Interceptor, player=ME, x=1560, y=1500, isFlying=True, carrier=20, **full_energy),
        dict(type=UnitTypes.Protoss_High_Templar, player=ME, x=1600, y=1500, **full_energy),
        dict(type=UnitTypes.Protoss_Stargate, player=ME, x=1650, y=1500, **full_energy),
        dict(type=UnitTypes.Special_Power_Generator, player=ME, x=1700, y=1500, **full_energy),
        dict(type=UnitTypes.Resource_Mineral_Field, player=NEUTRAL, x=450, y=400, resources=0, exists=False),
        dict(type=UnitTypes.Terran_Academy, player=ME, x=1100, y=800, **full_energy),
        dict(type=UnitTypes.Terran_Engineering_Bay, player=ME, x=1100, y=900, **full_energy),
    ]
    for index, row in enumerate(rows):
        unit = set_unit(data, index, **{key: int(value) if isinstance(value, types.Type) else value
                                        for key, value in row.items()})
        for player in range(9):
            unit.isVisible[player] = True
    data.initialUnitCount = len(rows)
    server.start_match(*((E.UNIT_DISCOVER, index, 0) for index in range(len(rows))))
    return server, server.client.game


POSITION_TARGET = re.compile(r"Position|[Ll]and|COP|^build$|^unloadAll$|^move$|^patrol$")
UNIT_TARGET = re.compile(r"Unit|Gather|Follow|Repair|Load|Unload|^gather$|^follow$|^repair$|^load$|^unload$|^isInWeaponRange$")


def _target_values(game):
    unit = game.getUnit(1)
    return (unit, game.getUnit(0), game.getUnit(2), Position(200, 200), TilePosition(10, 10), WalkPosition(40, 40))


def _candidates(game, method_name, name):
    if name == "target":
        values = _target_values(game)
        if POSITION_TARGET.search(method_name):
            return values[3:]
        return values[:3] if UNIT_TARGET.search(method_name) else values
    if name == "targetUnit":
        return (game.getUnit(1), game.getUnit(0))
    if name == "targDropPos":
        return _target_values(game)[3:4]
    if name == "type" and method_name in ("canResearch", "research"):
        return SOME_TECHS
    if name == "type" and method_name in ("canUpgrade", "upgrade"):
        return SOME_UPGRADES
    if name in ("type", "uType", "unit", "fromType", "toType"):
        return SOME_UNIT_TYPES
    if name == "tech":
        return SOME_TECHS
    if name == "upgrade":
        return SOME_UPGRADES
    if name in ("weapon", "wpn"):
        return (WeaponTypes.Gauss_Rifle, WeaponTypes.None_)
    if name in ("player", "other"):
        return (game.self(), game.enemy())
    if name == "race":
        return (Races.Terran, Races.None_)
    if name == "command":
        return tuple(UnitCommand(game.getUnit(0), kind, game.getUnit(1), 200, 200, 0)
                     for kind in (UnitCommandTypes.Move, UnitCommandTypes.Attack_Unit, UnitCommandTypes.Build,
                                  UnitCommandTypes.Use_Tech, UnitCommandTypes.Upgrade, UnitCommandTypes.Research))
    if name == "ct":
        return tuple(value for value in vars(UnitCommandTypes).values() if isinstance(value, types.UnitCommandType))
    if name == "slot":
        return (0, -2)
    if name in ("radius", "amount", "key"):
        return (1,)
    if name == "value":
        return ("info",)
    if name == "pred":
        return (None, Filter.IsWorker)
    if name == "action":
        return (lambda _interface: None,)
    return None


def _call_forms(game, method_name, method):
    signature = inspect.signature(method)
    names, flags = [], []
    choices = []
    for parameter in signature.parameters.values():
        if parameter.kind in (parameter.VAR_POSITIONAL, parameter.VAR_KEYWORD):
            continue
        if parameter.name.startswith("check"):
            flags.append(parameter.name)
            continue
        values = _candidates(game, method_name, parameter.name)
        required = parameter.default is parameter.empty
        if values is None:
            if required:
                raise AssertionError(f"no candidates for {method.__qualname__}({parameter.name})")
            continue
        names.append(parameter.name)
        choices.append(tuple(values) if required else (*values, _OMIT))
    for values in itertools.product(*choices):
        keywords = {name: value for name, value in zip(names, values, strict=True) if value is not _OMIT}
        yield keywords
        if flags:
            yield {**keywords, **{flag: False for flag in flags}}


_OMIT = object()


def _call_all(game, target, cls, *skip):
    for name in _public_members(cls):
        if name in skip or not callable(getattr(cls, name)):
            continue
        method = getattr(target, name)
        for keywords in _call_forms(game, name, method):
            try:
                method(**keywords)
            except Exception as error:
                error.add_note(f"{cls.__name__}.{name}({keywords}) on {target!r}")
                raise
            game._data.unitCommandCount = game._data.commandCount = 0


def _run_calls(calls) -> None:
    for call in calls:
        try:
            call()
        except Exception as error:
            error.add_note(inspect.getsource(call).strip())
            raise


def _call_every_type_method(cls):
    namespace = getattr(types, cls.__name__ + "s")
    constants = [value for value in vars(namespace).values() if isinstance(value, cls)]
    assert constants
    unknown = types.TYPE_DATA[cls.__name__]["enum"]["Unknown"]
    members = [name for name in _public_members(cls, int) if not isinstance(getattr(cls, name), type)]
    assert members
    for value in [*constants, *map(cls, range(unknown + 1))]:
        assert repr(value)
        for name in members:
            if isinstance(inspect.getattr_static(cls, name), property):
                getattr(value, name)
            elif name in REQUIRED_TYPE_ARGUMENTS:
                getattr(value, name)(*REQUIRED_TYPE_ARGUMENTS[name](value))
            else:
                for arguments in _type_calls(value, name):
                    getattr(value, name)(*arguments)
    for value in vars(namespace).values():
        if callable(value) and not isinstance(value, types.Type):
            value()


def _call_every_unit_and_player_method():
    _server, game = _rich_match()
    for unit in sorted(game.getAllUnits(), key=lambda value: value.getID()):
        _call_all(game, unit, Unit)
    for player in (game.self(), game.enemy(), game.neutral()):
        _call_all(game, player, Player)
        for upgrade in vars(UpgradeTypes).values():
            if isinstance(upgrade, types.UpgradeType):
                assert player.getMaxUpgradeLevel(upgrade) >= 0


def _call_every_unit_check_against_every_type_constant():
    _server, game = _rich_match()
    constants = {
        "canTrain": types.UnitType, "canBuild": types.UnitType, "canMorph": types.UnitType,
        "canBuildAddon": types.UnitType, "canResearch": types.TechType, "canUpgrade": types.UpgradeType,
        "canUseTechWithOrWithoutTarget": types.TechType,
    }
    namespaces = {types.UnitType: UnitTypes, types.TechType: TechTypes, types.UpgradeType: UpgradeTypes}
    for unit in game.getAllUnits():
        for name, kind in constants.items():
            for value in vars(namespaces[kind]).values():
                if isinstance(value, kind):
                    for flag in (True, False):
                        getattr(unit, name)(value, checkCommandibility=flag)


def _call_every_force_region_and_bullet_method():
    _server, game = _rich_match()
    for force in game.getForces():
        _call_all(game, force, Force)
    _call_all(game, game.getRegion(0), Region, "getDistance")
    assert game.getRegion(0).getDistance(game.getRegion(0)) == 0
    for bullet in game.getBullets():
        _call_all(game, bullet, Bullet)


def game_calls(game) -> list:
    unit, foe = game.getUnit(0), game.getUnit(1)
    me = game.self()
    position, tile, walk = Position(200, 200), TilePosition(10, 10), WalkPosition(40, 40)
    calls = [
        lambda: game.canMake(UnitTypes.Terran_Marine), lambda: game.canMake(UnitTypes.Terran_Marine, game.getUnit(4)),
        lambda: game.canResearch(TechTypes.Stim_Packs), lambda: game.canResearch(TechTypes.Stim_Packs, game.getUnit(7)),
        lambda: game.canUpgrade(UpgradeTypes.U_238_Shells), lambda: game.canUpgrade(UpgradeTypes.U_238_Shells, game.getUnit(6)),
        lambda: game.canBuildHere(tile, UnitTypes.Terran_Barracks),
        lambda: game.canBuildHere(tile, UnitTypes.Terran_Refinery, unit, True),
        lambda: game.canBuildHere(tile, UnitTypes.Protoss_Gateway, unit),
        lambda: game.canBuildHere(tile, UnitTypes.Zerg_Spawning_Pool, unit),
        lambda: game.getBuildLocation(UnitTypes.Terran_Barracks, tile),
        lambda: game.getBuildLocation(UnitTypes.Terran_Refinery, tile),
        lambda: game.getBuildLocation(UnitTypes.Terran_Barracks, tile, 8, True),
        lambda: game.getBestUnit(Lowest(Filter.HP), Filter.IsWorker, position),
        lambda: game.getBestUnit(Highest(Filter.HP), Filter.IsWorker, position, 500),
        lambda: game.getClosestUnit(position),
        lambda: game.getClosestUnit(position, Filter.IsWorker, 500),
        lambda: game.getClosestUnitInRectangle(position),
        lambda: game.getClosestUnitInRectangle(position, Filter.IsWorker, 0, 0, 500, 500),
        lambda: game.getDamageFrom(UnitTypes.Terran_Marine, UnitTypes.Zerg_Zergling),
        lambda: game.getDamageFrom(UnitTypes.Terran_Marine, UnitTypes.Zerg_Zergling, me, game.enemy()),
        lambda: game.getDamageTo(UnitTypes.Zerg_Zergling, UnitTypes.Terran_Marine),
        lambda: game.getDamageTo(UnitTypes.Zerg_Zergling, UnitTypes.Terran_Marine, game.enemy(), me),
        lambda: game.getForce(1), lambda: game.getPlayer(0), lambda: game.getRegion(0), lambda: game.getUnit(0),
        lambda: game.indexToUnit(0), lambda: game.getKeyState(K_A), lambda: game.getMouseState(M_LEFT),
        lambda: game.getGroundHeight(10, 10), lambda: game.getGroundHeight(tile),
        lambda: game.getRegionAt(100, 100), lambda: game.getRegionAt(position),
        lambda: game.getUnitsInRadius(position, 100), lambda: game.getUnitsInRadius(position, 100, Filter.IsWorker),
        lambda: game.getUnitsInRadius(position, radius=100), lambda: game.getUnitsInRadius(position, 100, pred=Filter.IsWorker),
        lambda: game.getUnitsInRadius(200, 200, 100), lambda: game.getUnitsInRadius(200, 200, 100, Filter.IsWorker),
        lambda: game.getUnitsInRectangle(0, 0, 500, 500), lambda: game.getUnitsInRectangle(Position(0, 0), position),
        lambda: game.getUnitsOnTile(3, 3), lambda: game.getUnitsOnTile(tile), lambda: game.getUnitsOnTile(tile, pred=Filter.IsWorker),
        lambda: game.hasCreep(10, 10), lambda: game.hasCreep(tile), lambda: game.hasPath(position, Position(300, 300)),
        lambda: game.hasPower(10, 10), lambda: game.hasPower(tile),
        lambda: game.hasPower(10, 10, 3, 2), lambda: game.hasPower(tile, 3, 2),
        lambda: game.hasPower(tile, unitType=UnitTypes.Protoss_Gateway),
        lambda: game.hasPowerPrecise(100, 100), lambda: game.hasPowerPrecise(position, unitType=UnitTypes.Protoss_Gateway),
        lambda: game.isBuildable(10, 10), lambda: game.isBuildable(tile, includeBuildings=True),
        lambda: game.isExplored(10, 10), lambda: game.isExplored(tile),
        lambda: game.isVisible(10, 10), lambda: game.isVisible(tile),
        lambda: game.isWalkable(40, 40), lambda: game.isWalkable(walk),
        lambda: game.isFlagEnabled(0), lambda: game.enableFlag(1),
        lambda: game.issueCommand(Unitset({unit}), UnitCommand.move(None, position)),
        lambda: game.issueCommand(Unitset({unit, game.getUnit(8)}), UnitCommand.attack(None, foe)),
        lambda: game.pingMinimap(10, 10), lambda: game.pingMinimap(position),
        lambda: game.printf("%d %s", 1, "text"), lambda: game.vPrintf("text"), lambda: game.sendText("%chi", 3),
        lambda: game.vSendText("text"), lambda: game.sendTextEx(True, "%d", 1), lambda: game.vSendTextEx(False, "text"),
        lambda: game.setAlliance(game.enemy()), lambda: game.setVision(game.enemy(), False),
        lambda: game.setCommandOptimizationLevel(2), lambda: game.setFrameSkip(2), lambda: game.setGUI(True),
        lambda: game.setLastError(), lambda: game.setLatCom(True), lambda: game.setLocalSpeed(0),
        lambda: game.setMap("map.scm"), lambda: game.setRevealAll(), lambda: game.setScreenPosition(10, 10),
        lambda: game.setScreenPosition(position), lambda: game.setTextSize(2),
        lambda: game.setClientInfo("info", 3), lambda: game.getClientInfo(3),
        lambda: game.registerEvent(lambda _interface: None),
        lambda: game.drawTextScreen(1, 1, "%d", 2), lambda: game.drawTextMap(position, "text"),
        lambda: game.drawTextMouse(1, 1, "text"), lambda: game.drawText(1, 1, 1, "text"), lambda: game.vDrawText(1, 1, 1, "t"),
    ]
    for suffix, ctype in (("Screen", 1), ("Map", 2), ("Mouse", 3)):
        calls += [
            lambda s=suffix: getattr(game, "drawBox" + s)(1, 1, 2, 2, 111),
            lambda s=suffix: getattr(game, "drawBox" + s)(position, position, 111, True),
            lambda s=suffix: getattr(game, "drawTriangle" + s)(1, 1, 2, 2, 3, 3, 111),
            lambda s=suffix: getattr(game, "drawTriangle" + s)(position, position, position, 111, True),
            lambda s=suffix: getattr(game, "drawCircle" + s)(1, 1, 2, 111),
            lambda s=suffix: getattr(game, "drawCircle" + s)(position, 2, 111, True),
            lambda s=suffix: getattr(game, "drawEllipse" + s)(1, 1, 2, 3, 111),
            lambda s=suffix: getattr(game, "drawEllipse" + s)(position, 2, 3, 111, True),
            lambda s=suffix: getattr(game, "drawDot" + s)(1, 1, 111),
            lambda s=suffix: getattr(game, "drawDot" + s)(position, 111),
            lambda s=suffix: getattr(game, "drawLine" + s)(1, 1, 2, 2, 111),
            lambda s=suffix: getattr(game, "drawLine" + s)(position, position, 111),
            lambda c=ctype: game.drawBox(c, 1, 1, 2, 2, 111),
            lambda c=ctype: game.drawTriangle(c, 1, 1, 2, 2, 3, 3, 111),
            lambda c=ctype: game.drawCircle(c, 1, 1, 2, 111),
            lambda c=ctype: game.drawEllipse(c, 1, 1, 2, 3, 111),
            lambda c=ctype: game.drawDot(c, 1, 1, 111),
            lambda c=ctype: game.drawLine(c, 1, 1, 2, 2, 111),
        ]
    return calls


def _call_every_game_method():
    server, game = _rich_match()
    needs_arguments = []
    for name in _public_members(Game):
        member = getattr(Game, name)
        if not callable(member):
            continue
        parameters = list(inspect.signature(member).parameters.values())[1:]
        if name in POSITION_OVERLOADS or any(
                item.default is item.empty and item.kind is not item.VAR_POSITIONAL for item in parameters) or (
                parameters and parameters[0].kind is parameters[0].VAR_POSITIONAL):
            needs_arguments.append(name)
        elif name != "self":
            _run_calls([getattr(game, name)])
    server.data.commandCount = server.data.stringCount = server.data.shapeCount = 0

    calls = game_calls(game)
    called = {name for call in calls for name in call.__code__.co_names}
    called |= {"draw" + shape + suffix for shape in ("Box", "Triangle", "Circle", "Ellipse", "Dot", "Line")
               for suffix in ("Screen", "Map", "Mouse")}
    assert set(needs_arguments) <= called, sorted(set(needs_arguments) - called)
    _run_calls(calls)


def _call_every_game_check_on_every_type_constant():
    _server, game = _rich_match()
    me_units = [game.getUnit(0), game.getUnit(4), game.getUnit(6), game.getUnit(7), game.getUnit(15), None]
    tile = TilePosition(10, 10)
    calls = []
    for value in vars(UnitTypes).values():
        if isinstance(value, types.UnitType):
            calls.append(lambda value=value: [game.canMake(value, unit) for unit in me_units])
            calls.append(lambda value=value: game.canBuildHere(tile, value, game.getUnit(0)))
            calls.append(lambda value=value: game.getBuildLocation(value, tile, 2))
    for value in vars(TechTypes).values():
        if isinstance(value, types.TechType):
            calls.append(lambda value=value: [game.canResearch(value, unit) for unit in me_units])
    for value in vars(UpgradeTypes).values():
        if isinstance(value, types.UpgradeType):
            calls.append(lambda value=value: [game.canUpgrade(value, unit) for unit in me_units])
    _run_calls(calls)


def _call_every_set_method():
    _server, game = _rich_match()
    unit, foe = game.getUnit(0), game.getUnit(1)
    position, tile = Position(200, 200), TilePosition(10, 10)
    units = Unitset({unit, game.getUnit(8), game.getUnit(9)})
    calls = [
        lambda: units.contains(unit), units.size, units.empty, lambda: units.copy().insert(foe),
        lambda: units.copy().erase(unit), lambda: units.copy().erase_if(lambda _unit: True),
        lambda: units | Unitset(), lambda: units & Unitset(), lambda: units - Unitset(), lambda: units ^ Unitset(),
        lambda: units.setClientInfo("info", 2), units.getPosition, units.getLoadedUnits, units.getInterceptors,
        units.getLarva, lambda: units.getUnitsInRadius(100), lambda: units.getUnitsInRadius(100, Filter.IsWorker),
        units.getClosestUnit, lambda: units.getClosestUnit(Filter.IsWorker, 100),
        lambda: units.issueCommand(UnitCommand.stop(None)), lambda: Unitset().issueCommand(UnitCommand.stop(None)),
        lambda: units.attack(foe), lambda: units.attack(position, True), lambda: units.build(UnitTypes.Terran_Marine),
        lambda: units.build(UnitTypes.Terran_Barracks, tile), lambda: units.build(UnitTypes.Terran_Barracks, (10, 20)),
        lambda: units.build(type=UnitTypes.Terran_Barracks, target=tile), lambda: units.buildAddon(UnitTypes.Terran_Machine_Shop),
        lambda: units.move(target=position, shiftQueueCommand=True), lambda: units.setClientInfo(clientInfo=1, index=3),
        lambda: units.train(UnitTypes.Terran_Marine), lambda: units.morph(UnitTypes.Zerg_Lurker),
        lambda: units.setRallyPoint(position), lambda: units.setRallyPoint(foe), lambda: units.move(position),
        lambda: units.patrol(position), units.holdPosition, units.stop, lambda: units.follow(foe),
        lambda: units.gather(game.getUnit(2)), units.returnCargo, lambda: units.repair(foe), units.burrow, units.unburrow,
        units.cloak, units.decloak, units.siege, units.unsiege, units.lift, lambda: units.load(foe), units.unloadAll,
        lambda: units.unloadAll(True), lambda: units.unloadAll(position), lambda: units.rightClick(foe),
        lambda: units.rightClick(position), units.haltConstruction, units.cancelConstruction, units.cancelAddon,
        units.cancelTrain, units.cancelMorph, units.cancelResearch, units.cancelUpgrade,
        lambda: units.useTech(TechTypes.Stim_Packs), lambda: units.useTech(TechTypes.Lockdown, foe),
        lambda: units.useTech(TechTypes.Spider_Mines, position), lambda: Unitset.none.copy(),
        game.getPlayers().getUnits, game.getPlayers().getRaces, lambda: game.getPlayers().setAlliance(),
        game.getForces().getPlayers, game.getAllRegions().getCenter, game.getAllRegions().getUnits,
        lambda: game.getAllRegions().getUnits(Filter.IsWorker), lambda: game.getBullets().size(),
    ]
    _run_calls(calls)
    for name in _public_members(Unitset, set):
        assert name in {item for call in calls for item in getattr(getattr(call, "__code__", None), "co_names", ())} | {
            getattr(call, "__name__", "") for call in calls} | {"none"}, name


def _call_every_unit_command_factory_and_getter():
    _server, game = _rich_match()
    unit, foe = game.getUnit(0), game.getUnit(1)
    position, tile = Position(200, 200), TilePosition(10, 10)
    commands = [
        UnitCommand.attack(unit, foe), UnitCommand.attack(unit, position, True),
        UnitCommand.build(unit, tile, UnitTypes.Terran_Barracks), UnitCommand.buildAddon(unit, UnitTypes.Terran_Machine_Shop),
        UnitCommand.train(unit, UnitTypes.Terran_Marine), UnitCommand.morph(unit, UnitTypes.Zerg_Lurker),
        UnitCommand.research(unit, TechTypes.Stim_Packs), UnitCommand.upgrade(unit, UpgradeTypes.U_238_Shells),
        UnitCommand.setRallyPoint(unit, position), UnitCommand.setRallyPoint(unit, foe), UnitCommand.move(unit, position),
        UnitCommand.patrol(unit, position), UnitCommand.holdPosition(unit), UnitCommand.stop(unit),
        UnitCommand.follow(unit, foe), UnitCommand.gather(unit, game.getUnit(2)), UnitCommand.returnCargo(unit),
        UnitCommand.repair(unit, foe), UnitCommand.burrow(unit), UnitCommand.unburrow(unit), UnitCommand.cloak(unit),
        UnitCommand.decloak(unit), UnitCommand.siege(unit), UnitCommand.unsiege(unit), UnitCommand.lift(unit),
        UnitCommand.land(unit, tile), UnitCommand.load(unit, foe), UnitCommand.unload(unit, foe),
        UnitCommand.unloadAll(unit), UnitCommand.unloadAll(unit, position), UnitCommand.rightClick(unit, foe),
        UnitCommand.rightClick(unit, position), UnitCommand.haltConstruction(unit), UnitCommand.cancelConstruction(unit),
        UnitCommand.cancelAddon(unit), UnitCommand.cancelTrain(unit), UnitCommand.cancelTrain(unit, 1),
        UnitCommand.cancelMorph(unit), UnitCommand.cancelResearch(unit), UnitCommand.cancelUpgrade(unit),
        UnitCommand.useTech(unit, TechTypes.Stim_Packs), UnitCommand.useTech(unit, TechTypes.Lockdown, foe),
        UnitCommand.useTech(unit, TechTypes.Spider_Mines, position), UnitCommand.placeCOP(unit, tile),
    ]
    getters = [name for name in _public_members(UnitCommand) if name.startswith(("get", "is"))]
    assert getters
    for command in commands:
        for name in getters:
            getattr(command, name)()
        assert command == UnitCommand(command)
        unit.canIssueCommand(command)
        unit.canIssueCommandGrouped(command)
        unit.issueCommand(command)
        game._data.unitCommandCount = 0


def test_every_public_method_of_the_bwapi_api_can_be_called():
    for cls in TYPE_CLASSES:
        _call_every_type_method(cls)
    _call_every_unit_and_player_method()
    _call_every_unit_check_against_every_type_constant()
    _call_every_force_region_and_bullet_method()
    _call_every_game_method()
    _call_every_game_check_on_every_type_constant()
    _call_every_set_method()
    _call_every_unit_command_factory_and_getter()


def test_every_event_kind_reaches_the_game():
    server, game = _rich_match()
    server.data.eventStringCount = 1
    server.data.eventStrings[0].value = b"text"
    server.frame(
        (E.MATCH_END, 1, 0), (E.NUKE_DETECT, 200, 200), (E.PLAYER_LEFT, FOE, 0), (E.SAVE_GAME, 0, 0), (E.SEND_TEXT, 0, 0),
        (E.RECEIVE_TEXT, FOE, 0), (E.UNIT_EVADE, 1, 0), (E.UNIT_RENEGADE, 0, 0), (E.UNIT_MORPH, 3, 0), (E.UNIT_MORPH, 0, 0),
        (E.UNIT_SHOW, 0, 0), (E.UNIT_HIDE, 0, 0), (E.UNIT_CREATE, 0, 0), (E.UNIT_DESTROY, 0, 0), (E.UNIT_COMPLETE, 0, 0),
        (E.MENU_FRAME, 0, 0), (E.MATCH_FRAME, 0, 0),
    )
    module = AIModule()
    for event in game.getEvents():
        dispatch(module, event)
        assert Event(event) == event
    assert game.getEvents()[3].getText() == "text"


READY_COMMANDS = {
    "move": lambda g: g.getUnit(0).move(Position(200, 200)),
    "attack move": lambda g: g.getUnit(0).attack(Position(200, 200)),
    "attack unit": lambda g: g.getUnit(0).attack(g.getUnit(1)),
    "gather": lambda g: g.getUnit(0).gather(g.getUnit(2)),
    "build": lambda g: g.getUnit(0).build(UnitTypes.Terran_Supply_Depot, TilePosition(20, 20)),
    "train": lambda g: g.getUnit(4).train(UnitTypes.Terran_Marine),
    "train at a full supply check": lambda g: g.getUnit(15).train(UnitTypes.Zerg_Drone),
    "research": lambda g: g.getUnit(26).research(TechTypes.Restoration),
    "upgrade": lambda g: g.getUnit(27).upgrade(UpgradeTypes.Terran_Infantry_Armor),
    "stop": lambda g: g.getUnit(0).stop(),
    "hold": lambda g: g.getUnit(0).holdPosition(),
    "patrol": lambda g: g.getUnit(0).patrol(Position(200, 200)),
    "follow": lambda g: g.getUnit(0).follow(g.getUnit(8)),
    "repair": lambda g: g.getUnit(0).repair(g.getUnit(9)),
    "rally position": lambda g: g.getUnit(4).setRallyPoint(Position(200, 200)),
    "rally unit": lambda g: g.getUnit(4).setRallyPoint(g.getUnit(8)),
    "use tech position": lambda g: g.getUnit(8).useTech(TechTypes.Nuclear_Strike, Position(200, 200)),
    "use tech self": lambda g: g.getUnit(8).useTech(TechTypes.Personnel_Cloaking),
    "siege": lambda g: g.getUnit(9).siege(),
    "unsiege": lambda g: g.getUnit(10).unsiege(),
    "lift": lambda g: g.getUnit(4).lift(),
    "unburrow": lambda g: g.getUnit(17).unburrow(),
    "load": lambda g: g.getUnit(11).load(g.getUnit(8)),
    "right click": lambda g: g.getUnit(0).rightClick(Position(200, 200)),
    "right click unit": lambda g: g.getUnit(0).rightClick(g.getUnit(2)),
    "cancel train": lambda g: g.getUnit(5).cancelTrain(),
    "cancel train slot": lambda g: g.getUnit(5).cancelTrain(0),
    "cancel upgrade": lambda g: g.getUnit(6).cancelUpgrade(),
    "cancel research": lambda g: g.getUnit(7).cancelResearch(),
    "cancel morph": lambda g: g.getUnit(18).cancelMorph(),
    "cancel construction": lambda g: g.getUnit(14).cancelConstruction(),
    "psionic storm": lambda g: g.getUnit(22).useTech(TechTypes.Psionic_Storm, Position(200, 200)),
}


REFUSED_COMMANDS = {
    "morph a drone": (lambda g: g.getUnit(17).morph(UnitTypes.Zerg_Hatchery), Errors.Incompatible_UnitType),
    "lockdown on a marine": (lambda g: g.getUnit(8).useTech(TechTypes.Lockdown, g.getUnit(1)), Errors.Incompatible_UnitType),
    "land on creep": (lambda g: g.getUnit(13).land(TilePosition(30, 30)), Errors.Unbuildable_Location),
    "unload all from an empty dropship": (lambda g: g.getUnit(11).unloadAll(), Errors.Unit_Does_Not_Exist),
    "halt while not constructing": (lambda g: g.getUnit(0).haltConstruction(), Errors.Incompatible_State),
    "cancel a finished addon": (lambda g: g.getUnit(14).cancelAddon(), Errors.Incompatible_UnitType),
    "build an addon while constructing": (lambda g: g.getUnit(14).buildAddon(UnitTypes.Terran_Machine_Shop), Errors.Unit_Busy),
}


@pytest.mark.parametrize("name", READY_COMMANDS)
def test_a_ready_unit_takes_the_command(name):
    _server, game = _rich_match()
    assert READY_COMMANDS[name](game), game.getLastError()


@pytest.mark.parametrize("name", REFUSED_COMMANDS)
def test_a_refused_command_sets_the_last_error(name):
    _server, game = _rich_match()
    command, error = REFUSED_COMMANDS[name]
    assert not command(game)
    assert game.getLastError() == error
    assert game._data.unitCommandCount == 0


def test_colors_from_rgb_components():
    Color = types.Color
    assert Color(255, 0, 0) == 111 and (Color(255, 0, 0).red(), Color(255, 0, 0).green()) == (244, 4)
    assert Color(0, 0, 0) == 0 and Color(16, 252, 24) == 117
    white = Color(255, 255, 255)
    assert white == 85 and (white.red(), white.green(), white.blue()) == (240, 240, 240)
    with pytest.raises(TypeError):
        types.Color(1, 2)


def _open_map(*units):
    server = FakeServer()
    data = server.data
    server.connect()
    set_player(data, ME, name="me", race=1)
    set_player(data, NEUTRAL, name="Neutral", race=7, type=7, force=0, neutral=True)
    data.self, data.neutral = ME, NEUTRAL
    data.mapWidth, data.mapHeight = 64, 64
    for x in range(64):
        for y in range(64):
            data.isBuildable[x][y] = True
    data.regionCount = 1
    data.regions[0].islandID = 1
    for index, row in enumerate(units):
        set_unit(data, index, **row)
    data.initialUnitCount = len(units)
    server.start_match(*((E.UNIT_DISCOVER, index, 0) for index in range(len(units))))
    return server.client.game


def test_build_location_skips_the_template_rows_and_the_space_kept_around_buildings():
    # The window starts at tile (-12, -12); the template keeps window columns 27-33 and rows 28-33 free, so the
    # nearest free cell to the centre (32, 32) is (34, 34), at approximate distance 2.
    game = _open_map()
    assert game.getBuildLocation(UnitTypes.Terran_Supply_Depot, TilePosition(20, 20)) == TilePosition(22, 22)
    assert game.getLastError() == Errors.None_
    # A depot centred on tile (23, 23) reserves window cells 29-37 in both directions, which also takes (36, 34) at
    # distance 4 that the depot itself leaves buildable; (34, 27) is next, at 5.
    game = _open_map(dict(type=UnitTypes.Terran_Supply_Depot, player=ME, x=736, y=736))
    assert game.getBuildLocation(UnitTypes.Terran_Supply_Depot, TilePosition(20, 20)) == TilePosition(22, 15)


def test_build_location_of_a_unit_that_is_no_building_is_invalid():
    game = _open_map()
    assert game.getBuildLocation(UnitTypes.Terran_Marine, TilePosition(20, 20)) == TilePositions.Invalid
    assert game.getLastError() == Errors.Incompatible_UnitType
