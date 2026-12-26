import ctypes
import subprocess
from array import array
from pathlib import Path

import pytest

from bwrapi_bwapi import _latcom, gamedata
from bwrapi_bwapi.game import Game
from bwrapi_bwapi.type_ids import EventTypeId
from bwrapi_bwapi.unit_command import UnitCommand

_PROGRAM = "BWRAPIBwapi44LatcomTest.exe"


def _vector_program(config) -> Path:
    build = Path(config.getoption("--host-build"))
    found = sorted(build.glob(_PROGRAM)) + sorted(build.glob("*/" + _PROGRAM))
    if not found:
        pytest.skip(f"needs {_PROGRAM}, which the host build makes (cargo xtask test, or --host-build=<host build folder>)")
    return found[0]


def _vectors(program: Path) -> list[str]:
    try:
        run = subprocess.run([str(program), "--vectors"], capture_output=True, text=True, check=True)
    except OSError as error:
        pytest.skip(f"cannot run {program}: {error}")
    return run.stdout.splitlines()


def _words(raw: bytes) -> array:
    words = array("i")
    words.frombytes(raw)
    return words


def _changes(kind: str, row_size: int, scene: bytes, now: bytes) -> list[str]:
    if scene == now:
        return []
    changes = []
    per_row = row_size // 4
    was, after = _words(scene), _words(now)
    for word in range(len(was)):
        if was[word] != after[word]:
            changes.append(f"{kind}{word // per_row}:{word % per_row}={after[word]}")
    return changes


class _Scene:
    """The official program's scene of units and players in a GameData the Python client reads."""

    def __init__(self, lines: list[str]):
        self.data = gamedata.GameData()
        self.game = Game(self.data)
        self.unit_size, self.player_size = ctypes.sizeof(gamedata.UnitData), ctypes.sizeof(gamedata.PlayerData)
        self.units = ctypes.addressof(self.data.units)
        self.players = ctypes.addressof(self.data.players)
        unit_rows = sum(1 for line in lines if line.startswith("u "))
        player_rows = sum(1 for line in lines if line.startswith("p "))
        for line in lines:
            kind, _, rest = line.partition(" ")
            if kind in ("u", "p"):
                row, raw = rest.split(" ")
                address = self.units + int(row) * self.unit_size if kind == "u" else self.players + int(row) * self.player_size
                ctypes.memmove(address, bytes.fromhex(raw), len(raw) // 2)
        self.scene_units = ctypes.string_at(self.units, self.unit_size * unit_rows)
        self.scene_players = ctypes.string_at(self.players, self.player_size * player_rows)

    def reset(self, latcom: bool, rlf: int) -> None:
        ctypes.memmove(self.units, self.scene_units, len(self.scene_units))
        ctypes.memmove(self.players, self.scene_players, len(self.scene_players))
        self.data.hasLatCom = latcom
        self.data.remainingLatencyFrames = rlf
        self.data.unitCommandCount = 0

    def command(self, ctype: int, unit: int, target: int, x: int, y: int, extra: int) -> UnitCommand:
        game = self.game
        return UnitCommand(game.getUnit(unit), ctype, game.getUnit(target) if target >= 0 else None, x, y, extra)

    def changes(self) -> list[str]:
        return (_changes("u", self.unit_size, self.scene_units, ctypes.string_at(self.units, len(self.scene_units))) +
                _changes("p", self.player_size, self.scene_players, ctypes.string_at(self.players, len(self.scene_players))))


def test_latency_compensation_matches_the_official_command_temp(request):
    """Every command type over the official CommandTemp::execute's scene, as the host test program runs it."""
    lines = _vectors(_vector_program(request.config))
    scene = _Scene(lines)
    cases = 0
    mismatches = []
    for line in lines:
        if not line.startswith("c "):
            continue
        cases += 1
        head, _, expected = line[2:].partition(":")
        latcom, rlf, ctype, unit, target, x, y, extra = (int(value) for value in head.split())
        scene.reset(bool(latcom), rlf)
        _latcom.execute(scene.game, scene.command(ctype, unit, target, x, y, extra))
        changes = scene.changes()
        if changes != expected.split():
            mismatches.append(f"{head}: official {expected.strip() or '-'} / python {' '.join(changes) or '-'}")
    assert cases > 0
    assert not mismatches, f"{len(mismatches)} of {cases} cases differ:\n" + "\n".join(mismatches[:40])


def test_commands_in_turn_see_those_before_them_as_the_official_client(request):
    """Commands issued one after another in a match: each one's result and the state they leave, as the official client gives them."""
    lines = _vectors(_vector_program(request.config))
    scene = _Scene(lines)
    data = scene.data
    data.self, data.enemy, data.neutral = (int(value) for value in next(line for line in lines if line.startswith("m ")).split()[1:])
    data.isInGame = True
    data.eventCount = 1
    data.events[0].type = EventTypeId.MATCH_START
    scene.game._on_update()
    cases = 0
    mismatches = []
    for line in lines:
        if not line.startswith("s "):
            continue
        cases += 1
        head, _, expected = line[2:].partition(":")
        rlf, *issued = head.split(";")
        scene.reset(True, int(rlf))
        results = ""
        for values in issued:
            command = scene.command(*(int(value) for value in values.split()))
            results += "1" if command.unit.issueCommand(command) else "0"
        got = [results, *scene.changes()]
        if got != expected.split():
            mismatches.append(f"{head}: official {expected.strip()} / python {' '.join(got)}")
    assert cases > 0
    assert not mismatches, f"{len(mismatches)} of {cases} sequences differ:\n" + "\n".join(mismatches)
