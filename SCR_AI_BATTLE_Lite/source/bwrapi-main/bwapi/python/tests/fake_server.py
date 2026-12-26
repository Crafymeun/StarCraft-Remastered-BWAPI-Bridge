from __future__ import annotations

import queue
import threading

from bwrapi_bwapi import gamedata
from bwrapi_bwapi.client import Client
from bwrapi_bwapi.type_ids import EventTypeId

READY, UPDATE = 2, 1
SCV, MARINE, BARRACKS, MINERAL, GEYSER = 7, 0, 111, 176, 188


class QueuePipe:

    def __init__(self) -> None:
        self.to_server: queue.Queue[int] = queue.Queue()
        self.to_client: queue.Queue[int | None] = queue.Queue()
        self.closed = False

    def write_code(self, code: int) -> None:
        if self.closed:
            raise BrokenPipeError("closed")
        self.to_server.put(code)

    def read_code(self) -> int:
        code = self.to_client.get(timeout=5)
        if code is None:
            raise BrokenPipeError("server closed the pipe")
        return code

    def cancel(self) -> None:
        self.to_client.put(None)

    def close(self) -> None:
        self.closed = True


class FakeTransport:
    def __init__(self, servers: dict[int, gamedata.GameData], table: gamedata.GameTable | None = None) -> None:
        self.servers = servers
        self.table = table
        self.pipes: dict[int, QueuePipe] = {}
        self.closed = 0

    def process_running(self, pid):
        return True

    def open_table(self):
        return self.table

    def open_server(self, server_pid: int):
        if server_pid not in self.servers:
            raise FileNotFoundError(server_pid)
        pipe = self.pipes[server_pid] = QueuePipe()
        return self.servers[server_pid], pipe

    def close(self) -> None:
        self.closed += 1


def new_data() -> gamedata.GameData:
    data = gamedata.GameData()
    data.client_version = 10003
    data.revision = 5030
    data.hasLatCom = True
    data.hasGUI = True
    data.self = data.enemy = data.neutral = -1
    return data


class FakeServer:

    def __init__(self, data: gamedata.GameData | None = None, pid: int = 4242) -> None:
        self.data = data or new_data()
        self.pid = pid
        self.transport = FakeTransport({pid: self.data})
        self.client = Client(self.transport)
        self.taken: list[dict[str, list]] = []

    @property
    def pipe(self) -> QueuePipe:
        return self.transport.pipes[self.pid]

    def connect(self) -> Client:
        connected = threading.Event()

        def server_ready():
            while self.pid not in self.transport.pipes:
                pass
            self.pipe.to_client.put(READY)
            connected.set()

        thread = threading.Thread(target=server_ready)
        thread.start()
        assert self.client.connect(self.pid)
        thread.join()
        return self.client

    def frame(self, *events: tuple[int, int, int]) -> None:
        data = self.data
        data.eventCount = len(events)
        for i, (kind, v1, v2) in enumerate(events):
            data.events[i].type, data.events[i].v1, data.events[i].v2 = int(kind), v1, v2

        def serve():
            assert self.pipe.to_server.get(timeout=5) == UPDATE
            self.taken.append(take_commands(data))
            self.pipe.to_client.put(READY)

        thread = threading.Thread(target=serve)
        thread.start()
        self.client.update()
        thread.join()

    def start_match(self, *extra: tuple[int, int, int]) -> None:
        self.data.isInGame = True
        self.frame((EventTypeId.MATCH_START, 0, 0), *extra, (EventTypeId.MATCH_FRAME, 0, 0))


def take_commands(data: gamedata.GameData) -> dict[str, list]:
    taken = {
        "unit_commands": [(c.type, c.unitIndex, c.targetIndex, c.x, c.y, c.extra)
                          for c in data.unitCommands[:data.unitCommandCount]],
        "commands": [(c.type, c.value1, c.value2) for c in data.commands[:data.commandCount]],
        "shapes": [(s.type, s.ctype, s.x1, s.y1, s.x2, s.y2, s.extra1, s.extra2, s.color, s.isSolid)
                   for s in data.shapes[:data.shapeCount]],
        "strings": [gamedata.decode_text(data.strings[i].value) for i in range(data.stringCount)],
    }
    data.unitCommandCount = data.commandCount = data.shapeCount = data.stringCount = 0
    return taken


def set_player(data, index, *, name="", race=1, type=1, force=1, neutral=False, minerals=0, gas=0):
    player = data.players[index]
    player.name = name.encode()
    player.race, player.type, player.force = race, type, force
    player.isNeutral = neutral
    player.isParticipating = not neutral
    player.minerals, player.gas = minerals, gas
    data.playerCount = max(data.playerCount, index + 1)
    return player


def set_unit(data, index, *, type, player, x, y, completed=True, **fields):
    unit = data.units[index]
    unit.id, unit.type, unit.player = index, type, player
    unit.positionX, unit.positionY = x, y
    unit.exists = True
    unit.isCompleted = completed
    unit.isPowered = True
    unit.isInterruptible = True
    unit.isIdle = True
    unit.isVisible[player if 0 <= player < 9 else 0] = True
    for name in ("target", "orderTarget", "buildUnit", "transport", "carrier", "hatchery", "addon",
                 "nydusExit", "powerUp", "rallyUnit", "lastAttackerPlayer"):
        setattr(unit, name, -1)
    unit.order = 3
    unit.buildType, unit.tech, unit.upgrade = 228, 44, 61
    for name, value in fields.items():
        setattr(unit, name, value)
    xs = sorted([(data.xUnitSearch[i].searchValue, data.xUnitSearch[i].unitIndex)
                 for i in range(data.unitSearchSize)] + [(x, index)])
    ys = sorted([(data.yUnitSearch[i].searchValue, data.yUnitSearch[i].unitIndex)
                 for i in range(data.unitSearchSize)] + [(y, index)])
    for i, (value, uid) in enumerate(xs):
        data.xUnitSearch[i].searchValue, data.xUnitSearch[i].unitIndex = value, uid
    for i, (value, uid) in enumerate(ys):
        data.yUnitSearch[i].searchValue, data.yUnitSearch[i].unitIndex = value, uid
    data.unitSearchSize = len(xs)
    return unit


def standard_match():
    server = FakeServer()
    data = server.data
    server.connect()
    set_player(data, 0, name="me", race=1, minerals=500, gas=100)
    set_player(data, 1, name="foe", race=0)
    set_player(data, 11, name="Neutral", race=7, type=7, force=0, neutral=True)
    data.self, data.enemy, data.neutral = 0, 1, 11
    data.players[0].isEnemy[1] = data.players[1].isEnemy[0] = True
    data.players[0].supplyTotal[1], data.players[0].supplyUsed[1] = 20, 8
    data.forceCount = 3
    data.forces[1].name = b"Team 1"
    data.mapWidth, data.mapHeight = 64, 64
    for x in range(64):
        for y in range(64):
            data.isBuildable[x][y] = True
    data.regionCount = 1
    data.regions[0].islandID = 1
    set_unit(data, 0, type=SCV, player=0, x=100, y=100)
    set_unit(data, 1, type=MARINE, player=1, x=140, y=100)
    set_unit(data, 2, type=MINERAL, player=11, x=400, y=400, resources=1500)
    set_unit(data, 3, type=GEYSER, player=11, x=600, y=400, resources=5000)
    set_unit(data, 4, type=BARRACKS, player=0, x=304, y=176)
    data.initialUnitCount = 5
    data.players[0].completedUnitCount[BARRACKS] = 1
    data.players[0].isUnitAvailable[MARINE] = True
    server.start_match(*((EventTypeId.UNIT_DISCOVER, i, 0) for i in range(5)))
    return server, server.client.game
