
from __future__ import annotations

import asyncio
import threading
import time
from types import SimpleNamespace

import pytest

from bwrapi_bwapi import (
    AIModule, Broodwar, BwapiModuleRunner, Errors, Filter, Highest, Lowest, Orders, Position, Text, TilePosition,
    UnitTypes, WalkPosition, gamedata,
)
from bwrapi_bwapi.client import Client, ServerConnectionError, select_server
from bwrapi_bwapi.game import _vsnprintf
from bwrapi.errors import BwrapiError
from bwrapi_bwapi.type_ids import EventTypeId as E
from fake_server import (
    BARRACKS, MARINE, READY, UPDATE, FakeServer, FakeTransport, new_data, set_player, set_unit,
    standard_match, take_commands,
)

PYLON, HATCHERY, LARVA = 156, 131, 35


def _table(*rows):
    table = gamedata.GameTable()
    for index, (pid, connected, keep_alive) in enumerate(rows):
        row = table.gameInstances[index]
        row.serverProcessID, row.isConnected, row.lastKeepAliveTime = pid, connected, keep_alive
    return table


def test_server_selection_follows_the_official_client():
    alive = lambda pid: True
    assert select_server(None, alive) is None
    assert select_server(_table(), alive) is None
    assert select_server(_table((10, True, 1), (20, False, 50), (30, False, 40)), alive) == 30
    assert select_server(_table((20, False, 50), (30, False, 40)), lambda pid: pid != 30) == 20
    assert select_server(_table((20, False, 0), (30, False, 40)), alive) == 30


def test_connect_reads_the_table_and_waits_for_ready():
    data = new_data()
    transport = FakeTransport({30: data}, _table((20, True, 1), (30, False, 5)))
    client = Client(transport)

    def server():
        while 30 not in transport.pipes:
            pass
        transport.pipes[30].to_client.put(7)
        transport.pipes[30].to_client.put(READY)

    thread = threading.Thread(target=server)
    thread.start()
    assert client.connect()
    thread.join()
    assert client.server_pid == 30 and client.isConnected()
    assert Broodwar.getClientVersion() == 10003
    client.disconnect()
    assert not client.isConnected() and transport.closed


def test_connect_without_server_returns_false():
    assert Client(FakeTransport({}, _table())).connect() is False
    assert Client(FakeTransport({}, None)).connect(55) is False


def test_a_server_of_another_version_is_reported_and_left_after_two_seconds(monkeypatch, capsys):
    from bwrapi_bwapi import client as client_module

    slept = []
    monkeypatch.setattr(client_module.time, "sleep", slept.append)
    data = new_data()
    data.client_version = 10002
    transport = FakeTransport({5: data})
    client = Client(transport)
    assert client.connect(5) is False
    assert slept == [2.0] and not client.isConnected() and client.game is None
    assert "10003" in capsys.readouterr().err and transport.pipes[5].closed


def test_connect_reports_waiting_once_across_retries(monkeypatch):
    from bwrapi_bwapi import client as client_module

    monkeypatch.setattr(client_module.time, "sleep", lambda _seconds: None)
    waits = []
    with pytest.raises(ServerConnectionError):
        client_module.connect(transport=FakeTransport({}, None), wait=0.05, on_wait=waits.append)
    assert waits == ["waiting for the BWAPI server in a running game"]
    with pytest.raises(ServerConnectionError):
        client_module.connect(transport=FakeTransport({}, None), on_wait=waits.append)
    assert len(waits) == 1
    with pytest.raises(ServerConnectionError, match="process 77"):
        client_module.connect(77, transport=FakeTransport({}, None))


class _AccessDenied(PermissionError):
    winerror = 5


class _DeniedTransport(FakeTransport):
    def open_server(self, server_pid):
        raise _AccessDenied(13, "Access is denied")


def test_a_refused_attach_reports_the_system_error_and_the_privilege_advice(monkeypatch):
    from bwrapi_bwapi import client as client_module

    monkeypatch.setattr(client_module.time, "sleep", lambda _seconds: None)
    waits = []
    with pytest.raises(ServerConnectionError, match=r"process 31: Windows error 5.*same level") as failure:
        client_module.connect(31, transport=_DeniedTransport({}), wait=0.01, on_wait=waits.append)
    assert isinstance(failure.value, BwrapiError) and isinstance(failure.value, ConnectionError)
    assert "Windows error 5" in waits[0] and "inject" not in str(failure.value)


def test_a_server_with_a_client_is_named_as_busy(monkeypatch):
    from bwrapi_bwapi import client as client_module

    monkeypatch.setattr(client_module.time, "sleep", lambda _seconds: None)
    waits = []
    with pytest.raises(ServerConnectionError, match="process 30 already has a client"):
        client_module.connect(transport=FakeTransport({}, _table((30, True, 1))), wait=0.01, on_wait=waits.append)
    assert "process 30 already has a client" in waits[0]
    with pytest.raises(ServerConnectionError, match="process 30 already has a client"):
        client_module.connect(30, transport=FakeTransport({}, _table((30, True, 1))))
    with pytest.raises(ServerConnectionError, match="no BWAPI server found in process 31"):
        client_module.connect(31, transport=FakeTransport({}, _table((30, True, 1))))


@pytest.fixture
def korean_code_page(monkeypatch):
    monkeypatch.setattr(gamedata, "TEXT_CODEC", "cp949")


def test_names_are_in_the_system_code_page(korean_code_page):
    server, game = standard_match()
    name = "사르가스 부족"
    server.data.players[0].name = name.encode("cp949")
    server.data.forces[1].name = name.encode("cp949")
    server.data.mapName = "한글 지도".encode("cp949")
    assert game.self().getName() == name
    assert game.getForce(1).getName() == name
    assert game.mapName() == "한글 지도"
    assert repr(game.self())
    server.data.players[0].name = b"bad " + b"\xff"
    assert game.self().getName().startswith("bad ")


def test_sent_text_is_in_the_system_code_page(korean_code_page):
    server, game = standard_match()
    game.printf("한글 \U0001F600")
    index = game._add_string("한가")
    assert server.data.strings[index].value == b"\xc7\xd1\xb0\xa1"
    assert server.data.strings[index - 1].value == "한글 ".encode("cp949") + b"?"


def test_default_callbacks_take_what_dispatch_passes():
    from bwrapi_bwapi import dispatch

    for kind in E:
        event = SimpleNamespace(getType=lambda kind=kind: kind, getUnit=lambda: None, getPlayer=lambda: None,
                                getText=lambda: "", getPosition=lambda: None, isWinner=lambda: False)
        dispatch(AIModule(), event)


@pytest.mark.parametrize("name,class_name,message", [
    ("missing.py", None, "bot file not found"),
    ("bot.py", "Nope", "class Nope not found"),
    ("two.py", None, "pick one with --class"),
    ("empty.py", None, "no AIModule subclass found"),
])
def test_bot_file_errors_name_the_problem(tmp_path, name, class_name, message):
    from bwrapi_bwapi.run import load_module

    base = "from bwrapi_bwapi import AIModule\n"
    (tmp_path / "bot.py").write_text(base + "class Bot(AIModule): pass\n", encoding="utf-8")
    (tmp_path / "two.py").write_text(base + "class A(AIModule): pass\nclass B(AIModule): pass\n", encoding="utf-8")
    (tmp_path / "empty.py").write_text(base, encoding="utf-8")
    with pytest.raises(SystemExit, match=message):
        load_module(tmp_path / name, class_name)


def test_update_hands_over_commands_and_disconnects_when_the_pipe_breaks():
    server = FakeServer()
    client = server.connect()
    set_player(server.data, 0, name="me")
    server.data.self = 0
    server.start_match()
    game = client.game
    game.printf("hi %d", 3)
    game.sendTextEx(True, "gg")
    game.pingMinimap(Position(64, 96))
    server.frame((E.MATCH_FRAME, 0, 0))
    taken = server.taken[-1]
    assert taken["strings"] == ["hi 3", "gg"]
    assert taken["commands"] == [(gamedata.CommandType.Printf, 0, 0), (gamedata.CommandType.SendText, 1, 1),
                                 (gamedata.CommandType.PingMinimap, 64, 96)]
    server.pipe.to_client.put(None)
    client.update()
    assert not client.isConnected() and client.game is None
    client.update()
    assert not client.isConnected()


def test_update_async_waits_off_the_event_loop():
    server = FakeServer()
    client = server.connect()

    async def round_trip():
        task = asyncio.ensure_future(client.update_async())
        await asyncio.sleep(0)
        assert server.pipe.to_server.get(timeout=5) == UPDATE
        server.data.eventCount = 1
        server.data.events[0].type = E.MENU_FRAME
        server.pipe.to_client.put(READY)
        await task

    asyncio.run(round_trip())
    assert [event.getType() for event in client.game.getEvents()] == [E.MENU_FRAME]


def test_cancelling_update_async_wakes_the_wait_for_the_server():
    server = FakeServer()
    client = server.connect()

    async def cancel_the_wait():
        task = asyncio.ensure_future(client.update_async())
        await asyncio.sleep(0)
        assert server.pipe.to_server.get(timeout=5) == UPDATE
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task

    asyncio.run(asyncio.wait_for(cancel_the_wait(), 3))
    assert not client.isConnected()


# The server puts team 4 at ID 0 and teams 1 to 3 at IDs 1 to 3: a melee match's players (team 1) are in a listed force.
@pytest.mark.parametrize("teams, names", [
    ((1, 1), ("Force 4", "Force 1", "Force 2", "Force 3")),
    ((1, 2), ("", "Alpha", "Bravo", "")),
])
def test_forces_are_the_ids_one_to_four_of_the_server_force_table(teams, names):
    server = FakeServer()
    server.connect()
    data = server.data
    set_player(data, 0, name="me", force=teams[0])
    set_player(data, 1, name="foe", force=teams[1])
    set_player(data, 11, name="Neutral", type=7, force=4, neutral=True)
    data.self, data.enemy, data.neutral = 0, 1, 11
    data.forceCount = 5
    for force_id, name in enumerate(names):
        data.forces[force_id].name = name.encode()
    server.start_match()
    game = server.client.game
    assert {f.getID() for f in game.getForces()} == {1, 2, 3, 4}
    assert game.self().getForce() in game.getForces() and game.enemy().getForce() in game.getForces()
    assert [game.getForce(i).getName() for i in range(5)] == [*names, ""]
    assert game.self().getForce() is game.getForce(teams[0]) and game.enemy().getForce() is game.getForce(teams[1])
    assert game.neutral().getForce() is game.getForce(4) and game.neutral() in game.getForce(4).getPlayers()
    assert game.getForce(5) is None
    assert game.self() in game.getForce(teams[0]).getPlayers() and game.enemy() in game.getForce(teams[1]).getPlayers()
    unused = {game.getPlayer(i) for i in range(2, 11)}
    assert unused <= game.getForce(0).getPlayers()


def test_match_start_builds_the_official_sets():
    server, game = standard_match()
    me, foe, neutral = game.self(), game.enemy(), game.neutral()
    assert (me.getName(), foe.getName(), neutral.getID()) == ("me", "foe", 11)
    assert game.enemies() == {foe} and not game.allies()
    assert {u.getID() for u in game.getAllUnits()} == {0, 1, 2, 3, 4}
    assert [u.getID() for u in game.getMinerals()] == [2] and [u.getID() for u in game.getGeysers()] == [3]
    assert game.getStaticMinerals() == game.getMinerals()
    assert {u.getID() for u in me.getUnits()} == {0, 4}
    assert game.getUnit(2).getInitialResources() == 1500
    assert {f.getName() for f in game.getForces()} == {"Team 1", ""}
    assert me.supplyTotal() == 20 and me.supplyUsed() == 8
    assert game.isInGame() and Broodwar.self() is me


def test_unit_values_and_spatial_queries():
    server, game = standard_match()
    scv, marine = game.getUnit(0), game.getUnit(1)
    assert scv.getType() == UnitTypes.Terran_SCV and scv.getPosition() == Position(100, 100)
    assert scv.getTilePosition() == TilePosition(2, 2)
    assert scv.getDistance(marine) == marine.getDistance(scv) > 0
    assert scv.getDistance(Position(100, 100)) == 0
    assert game.getUnitsInRadius(Position(100, 100), 60) == {scv, marine}
    assert scv.getUnitsInRadius(60) == {marine}
    assert game.getClosestUnit(Position(130, 100)) is marine
    assert game.getUnitsInRectangle(Position(300, 300), Position(500, 500)) == {game.getUnit(2)}
    assert game.getUnitsOnTile(12, 12) == {game.getUnit(2)}


def test_unit_finder_includes_the_value_one_past_the_rectangle_edge():
    server, game = standard_match()
    mineral = game.getUnit(2)
    assert 399 + 1 >= UnitTypes.maxUnitWidth()
    assert mineral in game.getUnitsInRectangle(0, 0, 399, 999)
    assert mineral not in game.getUnitsInRectangle(0, 0, 398, 999)


def test_unit_command_goes_out_with_latency_compensation():
    server, game = standard_match()
    data = server.data
    data.remainingLatencyFrames = 2
    scv = game.getUnit(0)
    assert scv.move(Position(200, 300))
    assert scv.getOrder() == Orders.Move and scv.getTargetPosition() == Position(200, 300)
    assert scv.getLastCommand().getType() == 10
    assert not game.getUnit(1).move(Position(1, 1))
    assert game.getLastError() == Errors.Unit_Not_Owned
    barracks = game.getUnit(4)
    assert barracks.train(UnitTypes.Terran_Marine)
    assert game.self().minerals() == 450 and barracks.isTraining()
    assert barracks.getTrainingQueue() == [UnitTypes.Terran_Marine]
    server.frame((E.MATCH_FRAME, 0, 0))
    assert server.taken[-1]["unit_commands"] == [(10, 0, -1, 200, 300, 0), (4, 4, -1, 32000, 32032, 0)]


def test_train_on_a_hatchery_uses_a_larva():
    server = FakeServer()
    data = server.data
    server.connect()
    set_player(data, 0, race=0, minerals=200)
    data.self = 0
    data.players[0].supplyTotal[0] = 18
    data.players[0].isUnitAvailable[37] = True
    data.players[0].completedUnitCount[142] = 1
    data.players[0].completedUnitCount[LARVA] = 1
    set_unit(data, 0, type=HATCHERY, player=0, x=200, y=200)
    set_unit(data, 1, type=LARVA, player=0, x=180, y=230, hatchery=0)
    data.initialUnitCount = 2
    data.mapWidth = data.mapHeight = 64
    server.start_match((E.UNIT_DISCOVER, 0, 0), (E.UNIT_DISCOVER, 1, 0))
    hatchery = server.client.game.getUnit(0)
    assert hatchery.getLarva() == {server.client.game.getUnit(1)}
    assert hatchery.train(UnitTypes.Zerg_Zergling)
    server.frame((E.MATCH_FRAME, 0, 0))
    assert server.taken[-1]["unit_commands"][0][:2] == (4, 1)


def test_larva_and_loaded_units_follow_each_frame():
    server = FakeServer()
    data = server.data
    server.connect()
    data.self = 0
    set_unit(data, 0, type=HATCHERY, player=0, x=200, y=200)
    set_unit(data, 1, type=LARVA, player=0, x=180, y=230, hatchery=0)
    set_unit(data, 2, type=LARVA, player=0, x=190, y=230, hatchery=-1)
    set_unit(data, 3, type=BARRACKS, player=0, x=300, y=300)
    set_unit(data, 4, type=MARINE, player=0, x=300, y=300, transport=3)
    data.initialUnitCount = 5
    data.mapWidth = data.mapHeight = 64
    server.start_match(*[(E.UNIT_DISCOVER, i, 0) for i in range(5)])
    game = server.client.game
    hatchery, bunker = game.getUnit(0), game.getUnit(3)
    assert hatchery.getLarva() == {game.getUnit(1)}
    assert bunker.getLoadedUnits() == {game.getUnit(4)}
    data.units[2].hatchery = 0
    assert hatchery.getLarva() == {game.getUnit(1)}
    server.frame((E.MATCH_FRAME, 0, 0))
    assert hatchery.getLarva() == {game.getUnit(1), game.getUnit(2)}
    data.units[1].hatchery = -1
    data.units[4].transport = -1
    server.frame((E.MATCH_FRAME, 0, 0))
    assert hatchery.getLarva() == {game.getUnit(2)}
    assert not bunker.getLoadedUnits()


def test_owner_that_left_vision_keeps_its_last_larva_and_loaded_units():
    server = FakeServer()
    data = server.data
    server.connect()
    data.self = 0
    set_unit(data, 0, type=HATCHERY, player=0, x=200, y=200)
    set_unit(data, 1, type=LARVA, player=0, x=180, y=230, hatchery=0)
    set_unit(data, 2, type=BARRACKS, player=0, x=300, y=300)
    set_unit(data, 3, type=MARINE, player=0, x=300, y=300, transport=2)
    data.initialUnitCount = 4
    data.mapWidth = data.mapHeight = 64
    server.start_match(*[(E.UNIT_DISCOVER, i, 0) for i in range(4)])
    game = server.client.game
    hatchery, bunker = game.getUnit(0), game.getUnit(2)
    server.frame((E.UNIT_EVADE, 0, 0), (E.UNIT_EVADE, 2, 0), (E.MATCH_FRAME, 0, 0))
    data.units[1].hatchery = -1
    data.units[3].transport = -1
    server.frame((E.MATCH_FRAME, 0, 0))
    assert hatchery.getLarva() == {game.getUnit(1)}
    assert bunker.getLoadedUnits() == {game.getUnit(3)}


def test_a_single_accessible_unit_links_to_an_owner_out_of_vision():
    server = FakeServer()
    data = server.data
    server.connect()
    data.self = 0
    set_unit(data, 0, type=HATCHERY, player=0, x=200, y=200)
    set_unit(data, 1, type=LARVA, player=0, x=180, y=230, hatchery=0)
    data.units[0].exists = False
    data.initialUnitCount = 2
    data.mapWidth = data.mapHeight = 64
    server.start_match((E.UNIT_DISCOVER, 1, 0))
    game = server.client.game
    assert game.getUnit(0).getLarva() == {game.getUnit(1)}
    server.frame((E.UNIT_DISCOVER, 0, 0), (E.UNIT_EVADE, 1, 0), (E.MATCH_FRAME, 0, 0))
    assert not game.getUnit(0).getLarva()


def test_events_update_sets_and_reach_the_module_in_order():
    server, game = standard_match()
    data = server.data
    calls = []

    class Bot(AIModule):
        def onFrame(self): calls.append("frame")
        def onUnitCreate(self, unit): calls.append(("create", unit.getID()))
        def onUnitDestroy(self, unit): calls.append(("destroy", unit.getID()))
        def onReceiveText(self, player, text): calls.append(("text", player.getName(), text))
        def onEnd(self, isWinner): calls.append(("end", isWinner))

    runner = BwapiModuleRunner(server.client, Bot)
    set_unit(data, 5, type=PYLON, player=0, x=500, y=100)
    data.eventStrings[0].value = b"hello"

    def serve(*events):
        data.eventCount = len(events)
        for i, (kind, v1, v2) in enumerate(events):
            data.events[i].type, data.events[i].v1, data.events[i].v2 = int(kind), v1, v2

        def answer():
            assert server.pipe.to_server.get(timeout=5) == UPDATE
            server.pipe.to_client.put(READY)

        thread = threading.Thread(target=answer)
        thread.start()
        assert runner.step()
        thread.join()

    serve((E.UNIT_DISCOVER, 5, 0), (E.UNIT_CREATE, 5, 0), (E.RECEIVE_TEXT, 1, 0), (E.MATCH_FRAME, 0, 0))
    assert calls == [("create", 5), ("text", "foe", "hello"), "frame"]
    assert game.getUnit(5) in game.self().getUnits() and game.getUnit(5) in game._pylons
    data.units[1].exists = False
    serve((E.UNIT_DESTROY, 1, 0), (E.UNIT_EVADE, 1, 0), (E.MATCH_FRAME, 0, 0))
    assert calls[-2:] == [("destroy", 1), "frame"]
    serve((99, 0, 0), (E.MATCH_FRAME, 0, 0))
    assert calls[-1:] == ["frame"] and [int(event.getType()) for event in game.getEvents()] == [99, E.MATCH_FRAME]
    serve((E.MATCH_FRAME, 0, 0), (E.MATCH_END, 1, 0))
    assert calls[-2:] == ["frame", ("end", True)]
    assert game.getUnit(1) not in game.getAllUnits()
    data.isInGame = False
    serve((E.MENU_FRAME, 0, 0))
    assert not game.getAllUnits() and game.self() is None


def test_registered_interface_events_run_for_their_holders():
    server, game = standard_match()
    seen = []
    unit = game.getUnit(0)
    game.registerEvent(lambda _: seen.append("game"))
    unit.registerEvent(lambda u: seen.append(("unit", u.getID())))
    game.self().registerEvent(lambda _: seen.append("player"), timesToRun=1)
    server.frame((E.MATCH_FRAME, 0, 0))
    assert seen == ["game", ("unit", 0), "player"]
    server.frame((E.MATCH_FRAME, 0, 0))
    assert seen[3:] == ["game", ("unit", 0)]
    server.data.units[0].exists = False
    server.frame((E.MATCH_FRAME, 0, 0))
    server.data.units[0].exists = True
    server.frame((E.MATCH_FRAME, 0, 0))
    assert seen[5:] == ["game", "game"]


def test_drawing_writes_shapes_and_text_strings():
    server, game = standard_match()
    game.drawBoxMap(Position(1, 2), Position(3, 4), 111, True)
    game.drawCircleScreen(10, 20, 5, 117)
    game.drawLineMouse(0, 0, 7, 8, 255)
    game.drawBoxScreen(1, 2, 3, 4, color=9, isSolid=True)
    game.drawEllipseMap(Position(5, 6), 7, 8, 10, isSolid=True)
    game.drawDotMap(Position(1, 1), color=4)
    game.setTextSize(3)
    game.drawTextMap(Position(5, 6), "x=%d", 9)
    server.frame((E.MATCH_FRAME, 0, 0))
    taken = server.taken[-1]
    assert taken["shapes"] == [
        (gamedata.ShapeType.Box, 2, 1, 2, 3, 4, 0, 0, 111, True),
        (gamedata.ShapeType.Circle, 1, 10, 20, 0, 0, 5, 0, 117, False),
        (gamedata.ShapeType.Line, 3, 0, 0, 7, 8, 0, 0, 255, False),
        (gamedata.ShapeType.Box, 1, 1, 2, 3, 4, 0, 0, 9, True),
        (gamedata.ShapeType.Ellipse, 2, 5, 6, 0, 0, 7, 8, 10, True),
        (gamedata.ShapeType.Dot, 2, 1, 1, 0, 0, 0, 0, 4, False),
        (gamedata.ShapeType.Text, 2, 5, 6, 0, 0, 0, 3, 0, False),
    ]
    assert taken["strings"] == ["x=9"]
    server.data.hasGUI = False
    game.drawDotMap(1, 1, 111)
    server.frame((E.MATCH_FRAME, 0, 0))
    assert server.taken[-1]["shapes"] == []


def test_full_arrays_drop_appends_like_the_release_client():
    server, game = standard_match()
    data = server.data
    data.stringCount = gamedata.MAX_STRINGS
    commands = data.commandCount
    game.printf("dropped")  # GameImpl.cpp checks these capacities with assert only
    assert data.stringCount == gamedata.MAX_STRINGS
    assert data.commandCount == commands
    data.commandCount = gamedata.MAX_COMMANDS
    game.pingMinimap(Position(64, 96))
    assert data.commandCount == gamedata.MAX_COMMANDS
    data.unitCommandCount = gamedata.MAX_UNIT_COMMANDS
    assert game.getUnit(0).move(Position(200, 300))
    assert data.unitCommandCount == gamedata.MAX_UNIT_COMMANDS
    data.shapeCount = gamedata.MAX_SHAPES
    game.drawDotScreen(Position(3, 4), 111)
    assert data.shapeCount == gamedata.MAX_SHAPES


def test_long_strings_cut_at_a_character_boundary(korean_code_page):
    server, game = standard_match()
    index = game._add_string("한" * 600)
    stored = server.data.strings[index].value
    assert len(stored) == 1022  # 1023 bytes would split the trailing character
    assert stored.decode("cp949") == "한" * 511
    assert game._add_string("a" * 1024) == index + 1
    assert server.data.strings[index + 1].value == b"a" * 1023


def test_map_queries_and_regions():
    server = FakeServer()
    data = server.data
    server.connect()
    data.mapWidth, data.mapHeight = 4, 4
    data.isWalkable[3][5] = True
    data.isBuildable[1][2] = True
    data.isOccupied[1][2] = True
    data.regionCount = 3
    for index, (group, cx) in enumerate(((1, 16), (1, 48), (2, 80))):
        region = data.regions[index]
        region.id, region.islandID, region.center_x, region.center_y = index, group, cx, 16
    data.regions[0].neighborCount = 2
    data.regions[0].neighbors[0], data.regions[0].neighbors[1] = 1, 2
    data.mapTileRegionId[1][0] = 1
    data.mapTileRegionId[2][0] = 0x2000
    data.mapSplitTilesMiniTileMask[0] = 1 << 1  # minitile (1, 0) belongs to region 2
    data.mapSplitTilesRegion1[0], data.mapSplitTilesRegion2[0] = 1, 2
    server.start_match()
    game = server.client.game
    assert game.isWalkable(3, 5) and not game.isWalkable(16, 0)
    assert game.isBuildable(1, 2) and not game.isBuildable(1, 2, True)
    assert game.getRegionAt(40, 4).getID() == 1
    assert game.getRegionAt(64 + 1, 1).getID() == 1 and game.getRegionAt(64 + 9, 1).getID() == 2
    assert game.hasPath(Position(4, 4), Position(40, 4)) and not game.hasPath(Position(4, 4), Position(73, 1))
    first = game.getRegion(0)
    assert first.getClosestAccessibleRegion() is game.getRegion(1)
    assert first.getClosestInaccessibleRegion() is game.getRegion(2)


def test_every_command_check_runs_on_game_data():
    from bwrapi_bwapi import UnitCommand

    server, game = standard_match()
    scv, marine, mineral, barracks = (game.getUnit(i) for i in (0, 1, 2, 4))
    commands = [
        UnitCommand.attack(None, marine), UnitCommand.attack(None, Position(10, 10)),
        UnitCommand.build(None, TilePosition(20, 20), UnitTypes.Terran_Supply_Depot),
        UnitCommand.buildAddon(None, UnitTypes.Terran_Comsat_Station), UnitCommand.train(None, UnitTypes.Terran_Marine),
        UnitCommand.morph(None, UnitTypes.Zerg_Lair), UnitCommand.research(None, 0), UnitCommand.upgrade(None, 0),
        UnitCommand.setRallyPoint(None, Position(5, 5)), UnitCommand.setRallyPoint(None, scv),
        UnitCommand.move(None, Position(50, 50)), UnitCommand.patrol(None, Position(50, 50)),
        UnitCommand.holdPosition(None), UnitCommand.stop(None), UnitCommand.follow(None, marine),
        UnitCommand.gather(None, mineral), UnitCommand.returnCargo(None), UnitCommand.repair(None, barracks),
        UnitCommand.burrow(None), UnitCommand.unburrow(None), UnitCommand.cloak(None), UnitCommand.decloak(None),
        UnitCommand.siege(None), UnitCommand.unsiege(None), UnitCommand.lift(None),
        UnitCommand.land(None, TilePosition(9, 9)), UnitCommand.load(None, marine), UnitCommand.unload(None, marine),
        UnitCommand.unloadAll(None), UnitCommand.unloadAll(None, Position(70, 70)),
        UnitCommand.rightClick(None, Position(1, 1)), UnitCommand.rightClick(None, mineral),
        UnitCommand.haltConstruction(None), UnitCommand.cancelConstruction(None), UnitCommand.cancelAddon(None),
        UnitCommand.cancelTrain(None), UnitCommand.cancelTrain(None, 0), UnitCommand.cancelMorph(None),
        UnitCommand.cancelResearch(None), UnitCommand.cancelUpgrade(None), UnitCommand(None, 40, extra=0),
        UnitCommand.useTech(None, 1, Position(3, 3)), UnitCommand.useTech(None, 2, marine),
        UnitCommand.placeCOP(None, TilePosition(4, 4)),
    ]
    assert sorted({int(c.type) for c in commands}) == list(range(44))
    for unit in (scv, marine, mineral, barracks):
        for command in commands:
            assert type(unit.canIssueCommand(command)) is bool
            assert type(unit.canIssueCommandGrouped(command)) is bool
    assert scv.canIssueCommand(UnitCommand.gather(None, mineral))
    server.data.remainingLatencyFrames = 2
    assert scv.gather(mineral) and scv.isGatheringMinerals()
    assert scv.getOrder() == Orders.MoveToMinerals


def _stage(data, *events):
    data.eventCount = len(events)
    for i, (kind, v1, v2) in enumerate(events):
        data.events[i].type, data.events[i].v1, data.events[i].v2 = int(kind), v1, v2


def _step(server, runner, *events):
    data = server.data
    _stage(data, *events)

    def answer():
        assert server.pipe.to_server.get(timeout=5) == UPDATE
        server.taken.append(take_commands(data))
        server.pipe.to_client.put(READY)

    thread = threading.Thread(target=answer)
    thread.start()
    result = runner.step()
    thread.join()
    return result


def test_example_bot_runs_through_the_run_entry_point():
    from pathlib import Path

    from bwrapi_bwapi.run import load_module

    bot_class = load_module(Path(__file__).resolve().parents[3] / "bwapi" / "examples" / "bot.py")
    server, game = standard_match()
    data = server.data
    data.latencyFrames, data.frameCount = 2, 4
    runner = BwapiModuleRunner(server.client, bot_class)
    assert _step(server, runner, (E.MATCH_START, 0, 0), *((E.UNIT_DISCOVER, i, 0) for i in range(5)),
                 (E.MATCH_FRAME, 0, 0))
    assert isinstance(runner.module, bot_class)
    _step(server, runner, (E.MATCH_FRAME, 0, 0))
    handed = server.taken[-1]
    assert handed["commands"] == [(gamedata.CommandType.SendText, 0, 0)]
    assert (15, 0, 2, 32000, 32032, 0) in handed["unit_commands"]
    assert handed["strings"] == ["hello from Python", "frame 4  minerals 500"]


def test_each_match_gets_a_new_module_that_is_dropped_when_it_ends():
    server = FakeServer()
    server.connect()
    created = []

    class Bot(AIModule):
        def __init__(self):
            self.frames = 0
            created.append(self)

        def onFrame(self):
            self.frames += 1

    runner = BwapiModuleRunner(server.client, Bot)
    assert _step(server, runner, (E.MENU_FRAME, 0, 0))
    assert created == [] and runner.module is None
    server.data.isInGame = True
    _step(server, runner, (E.MATCH_START, 0, 0), (E.MATCH_FRAME, 0, 0))
    _step(server, runner, (E.MATCH_FRAME, 0, 0))
    first = runner.module
    assert created == [first] and first.frames == 2
    server.data.isInGame = False
    _step(server, runner, (E.MENU_FRAME, 0, 0))
    assert runner.module is None
    server.data.isInGame = True
    _step(server, runner, (E.MATCH_START, 0, 0), (E.MATCH_FRAME, 0, 0))
    assert created == [first, runner.module] and runner.module.frames == 1 and first.frames == 2


def test_step_reports_that_the_server_is_gone():
    server = FakeServer()
    runner = BwapiModuleRunner(server.connect(), AIModule)
    server.pipe.to_client.put(None)
    assert runner.step() is False and runner.module is None and not server.client.isConnected()


def test_run_waits_for_the_next_game_and_starts_a_new_module():
    server = FakeServer()
    server.data.isInGame = True
    server.transport.table = _table((server.pid, False, 1))
    server.connect()
    first_pipe = server.pipe
    created = []

    class Stop(BaseException):
        pass

    class Bot(AIModule):
        def __init__(self):
            created.append(self)

        def onFrame(self):
            if len(created) == 2:
                raise Stop

    def play():
        assert first_pipe.to_server.get(timeout=5) == UPDATE
        _stage(server.data, (E.MATCH_START, 0, 0), (E.MATCH_FRAME, 0, 0))
        first_pipe.to_client.put(READY)
        assert first_pipe.to_server.get(timeout=5) == UPDATE
        first_pipe.to_client.put(None)
        while server.pipe is first_pipe:
            time.sleep(0.01)
        second_pipe = server.pipe
        second_pipe.to_client.put(READY)
        assert second_pipe.to_server.get(timeout=5) == UPDATE
        _stage(server.data, (E.MATCH_START, 0, 0), (E.MATCH_FRAME, 0, 0))
        second_pipe.to_client.put(READY)

    runner = BwapiModuleRunner(server.client, Bot)
    thread = threading.Thread(target=play, daemon=True)
    thread.start()
    with pytest.raises(Stop):
        runner.run()
    thread.join()
    assert len(created) == 2 and created[0] is not created[1]


def test_run_attaches_again_to_the_process_it_was_given():
    class Stop(BaseException):
        pass

    class GoneClient:
        game = None

        def __init__(self):
            self.connects = []

        def update(self):
            pass

        async def update_async(self):
            pass

        def connect(self, server_pid=None):
            self.connects.append(server_pid)
            raise Stop

    for pid in (77, None):
        client = GoneClient()
        with pytest.raises(Stop):
            BwapiModuleRunner(client, AIModule, server_pid=pid).run()
        assert client.connects == [pid]
        client = GoneClient()
        with pytest.raises(Stop):
            asyncio.run(BwapiModuleRunner(client, AIModule, server_pid=pid).run_async())
        assert client.connects == [pid]


def test_run_returns_once_the_process_it_was_given_has_exited():
    class ExitedClient:
        game = None

        def __init__(self):
            self.asked = []

        def update(self):
            pass

        async def update_async(self):
            pass

        def connect(self, server_pid=None):
            return False

        def process_running(self, server_pid):
            self.asked.append(server_pid)
            return False

    client = ExitedClient()
    BwapiModuleRunner(client, AIModule, server_pid=77).run()
    assert client.asked == [77]
    client = ExitedClient()
    asyncio.run(BwapiModuleRunner(client, AIModule, server_pid=77).run_async())
    assert client.asked == [77]


def test_text_calls_format_like_vsnprintf(korean_code_page):
    server, game = standard_match()
    game.printf("100%%")
    game.printf("%d%%", 50)
    game.sendText("%d items", 3, 4)
    game.sendTextEx(True, "50%")
    game.printf("%c%s", Text.Green, "go")
    game.printf("a" * 300)
    game.printf("a" + "\uac00" * 200)
    game.drawTextScreen(0, 0, "%d%%", 7)
    game.drawTextScreen(0, 0, "b" * 1500)
    server.frame((E.MATCH_FRAME, 0, 0))
    strings = server.taken[-1]["strings"]
    assert strings[:5] == ["100%", "50%", "3 items", "50%", "\x07go"]
    assert strings[5] == "a" * 254  # vsnprintf(buffer[256], 255, ...) keeps 254 bytes
    assert strings[6] == "a" + "\uac00" * 126  # 254 bytes would split the 127th character
    assert strings[7] == "7%"
    assert strings[8] == "b" * 1023


@pytest.mark.parametrize("format, args, printed", [
    ("%u", (-1,), "4294967295"),
    ("%x|%X|%o", (-1, -255, -1), "ffffffff|FFFFFF01|37777777777"),
    ("%d", (2**31,), "-2147483648"),
    ("%hd|%hu|%hhd", (70000, -1, 200), "4464|65535|-56"),
    ("%ld|%lu", (2**32 + 1, -1), "1|4294967295"),
    ("%lld|%llu|%I64d", (-1, -1, 2**63), "-1|18446744073709551615|-9223372036854775808"),
    ("%c%c", (321, -1), "A\xff"),
    ("%p|%-10p|", (255, 4096), "000000FF|00001000  |"),
    ("%*d|%-5u|", (4, -1, -1), "  -1|4294967295|"),
    ("%d %%", (7,), "7 %"),
])
def test_integer_arguments_fold_to_the_width_c_gives_them(format, args, printed):
    assert _vsnprintf(format, args) == printed


def test_player_text_color_is_a_text_value_that_inserts_as_its_character():
    server, game = standard_match()
    me = game.self()
    for color, expected in ((111, Text.BrightRed), (165, Text.Blue), (134, Text.Tan), (0, Text.Default)):
        server.data.players[0].color = color
        assert me.getTextColor() is expected
    server.data.players[0].color = 111
    Broodwar << me.getTextColor() << "x"
    Broodwar.flush()
    server.frame((E.MATCH_FRAME, 0, 0))
    assert server.taken[-1]["strings"] == ["\x08x"]


def test_unit_queries_take_every_cpp_overload_by_position_and_keyword():
    server, game = standard_match()
    scv, marine, mineral, geyser = (game.getUnit(i) for i in (0, 1, 2, 3))
    center, marines = Position(100, 100), Filter.GetType == UnitTypes.Terran_Marine
    assert game.getUnitsInRadius(100, 100, 60) == game.getUnitsInRadius(center, 60) == {scv, marine}
    assert game.getUnitsInRadius(center=center, radius=60) == game.getUnitsInRadius(x=100, y=100, radius=60) == {scv, marine}
    assert game.getUnitsInRadius(center, 60, marines) == {marine}
    assert game.getUnitsInRadius(center, 60, pred=marines) == {marine}
    assert game.getUnitsInRadius(center=center, radius=60, pred=marines) == {marine}
    assert game.getUnitsInRadius(100, 100, 60, pred=marines) == {marine}

    top_left, bottom_right = Position(300, 300), Position(500, 500)
    assert game.getUnitsInRectangle(300, 300, 500, 500) == {mineral}
    assert game.getUnitsInRectangle(top_left, bottom_right) == {mineral}
    assert game.getUnitsInRectangle(topLeft=top_left, bottomRight=bottom_right) == {mineral}
    assert game.getUnitsInRectangle(top_left, bottom_right, Filter.IsMineralField) == {mineral}
    assert game.getUnitsInRectangle(300, 300, 500, 500, pred=Filter.IsWorker) == set()
    assert game.getUnitsInRectangle(top_left, bottom_right, pred=Filter.IsWorker) == set()
    assert game.getUnitsInRectangle(topLeft=top_left, bottomRight=bottom_right, pred=Filter.IsWorker) == set()

    tile = TilePosition(12, 12)
    assert game.getUnitsOnTile(12, 12) == game.getUnitsOnTile(tile) == game.getUnitsOnTile(tile=tile) == {mineral}
    assert game.getUnitsOnTile(tile, Filter.IsMineralField) == {mineral}
    assert game.getUnitsOnTile(12, 12, Filter.IsWorker) == set()
    assert game.getUnitsOnTile(tile, pred=Filter.IsWorker) == set()
    assert game.getUnitsOnTile(tile=tile, pred=Filter.IsWorker) == set()

    assert game.getClosestUnit(Position(130, 100)) is marine
    assert game.getClosestUnit(center=Position(130, 100), pred=Filter.IsWorker, radius=100) is scv

    farthest_right = Highest(lambda unit: unit.getPosition().x)
    anyone = lambda unit: True
    assert game.getBestUnit(farthest_right, anyone) is geyser
    assert game.getBestUnit(farthest_right, anyone, radius=150) is marine
    assert game.getBestUnit(Lowest(lambda unit: unit.getPosition().x), anyone, Position(600, 400), 100) is geyser
    assert game.getBestUnit(farthest_right, pred=anyone, center=Position(100, 100), radius=60) is marine


def test_game_overloads_take_the_official_argument_names():
    server, game = standard_match()
    data = server.data
    data.isWalkable[3][5] = data.isVisible[3][5] = data.isExplored[3][5] = data.hasCreep[3][5] = True
    data.getGroundHeight[3][5] = 2
    set_unit(data, 5, type=PYLON, player=0, x=500, y=100)
    server.frame((E.UNIT_DISCOVER, 5, 0), (E.MATCH_FRAME, 0, 0))
    tile = TilePosition(3, 5)
    assert game.isWalkable(walkX=3, walkY=5) and game.isWalkable(position=WalkPosition(3, 5))
    assert game.getGroundHeight(tileX=3, tileY=5) == game.getGroundHeight(position=tile) == 2
    assert game.isBuildable(tileX=1, tileY=2) and game.isBuildable(position=TilePosition(1, 2), includeBuildings=False)
    for query in (game.isVisible, game.isExplored, game.hasCreep):
        assert query(tileX=3, tileY=5) and query(position=tile) and not query(position=TilePosition(4, 5))
    assert game.getRegionAt(x=40, y=4) is game.getRegionAt(position=Position(40, 4)) is game.getRegionAt(40, 4)
    gateway = UnitTypes.Protoss_Gateway
    assert game.hasPowerPrecise(x=500, y=100, unitType=gateway) and game.hasPowerPrecise(position=Position(500, 100), unitType=gateway)
    assert not game.hasPowerPrecise(x=1500, y=100, unitType=gateway)
    assert game.hasPower(tileX=14, tileY=2, unitType=gateway) and game.hasPower(position=TilePosition(14, 2), unitType=gateway)
    assert game.hasPower(tileX=14, tileY=2, tileWidth=4, tileHeight=3, unitType=gateway)
    assert game.hasPower(position=TilePosition(14, 2), tileWidth=4, tileHeight=3, unitType=gateway)
    with pytest.raises(TypeError):
        game.hasPower(tileX=14, tileY=2, tileHeight=3)
    for query in (game.isWalkable, game.getGroundHeight, game.isBuildable, game.hasCreep, game.getRegionAt, game.pingMinimap):
        with pytest.raises(TypeError):
            query()
    with pytest.raises(TypeError):
        game.drawBoxMap(left=0, top=0, right=10, bottom=10, colour=1)
    server.frame((E.MATCH_FRAME, 0, 0))

    a, b, c = Position(1, 2), Position(3, 4), Position(5, 6)
    game.drawBoxMap(left=1, top=2, right=3, bottom=4, color=111, isSolid=True)
    game.drawBoxMap(leftTop=a, rightBottom=b, color=111, isSolid=True)
    game.drawTriangleScreen(ax=1, ay=2, bx=3, by=4, cx=5, cy=6, color=9)
    game.drawTriangleScreen(a=a, b=b, c=c, color=9)
    game.drawCircleMouse(x=1, y=2, radius=7, color=4, isSolid=True)
    game.drawCircleMouse(p=a, radius=7, color=4, isSolid=True)
    game.drawEllipseMap(a, xrad=7, yrad=8, color=10)
    game.drawEllipseMap(x=1, y=2, xrad=7, yrad=8, color=10)
    game.drawDotScreen(p=a, color=4)
    game.drawDotScreen(x=1, y=2, color=4)
    game.drawLineMap(x1=1, y1=2, x2=3, y2=4, color=255)
    game.drawLineMap(a=a, b=b, color=255)
    game.drawBox(1, left=1, top=2, right=3, bottom=4, color=6)
    game.drawBox(1, 1, 2, 3, 4, 6)
    game.drawTextMap(x=1, y=2, format="text")
    game.drawTextMap(p=a, format="text")
    game.setScreenPosition(p=a)
    game.pingMinimap(x=1, y=2)
    server.frame((E.MATCH_FRAME, 0, 0))
    taken = server.taken[-1]
    shapes = taken["shapes"]
    assert len(shapes) == 16 and all(shapes[i] == shapes[i + 1] for i in range(0, 14, 2))
    assert shapes[14][:6] == shapes[15][:6] == (gamedata.ShapeType.Text, 2, 1, 2, 0, 0)
    assert shapes[0] == (gamedata.ShapeType.Box, 2, 1, 2, 3, 4, 0, 0, 111, True)
    assert taken["strings"] == ["text", "text"]
    assert taken["commands"] == [(gamedata.CommandType.SetScreenPosition, 1, 2), (gamedata.CommandType.PingMinimap, 1, 2)]
