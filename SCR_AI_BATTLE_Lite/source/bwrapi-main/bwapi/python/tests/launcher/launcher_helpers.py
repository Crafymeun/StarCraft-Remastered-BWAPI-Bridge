from __future__ import annotations

import json
from types import SimpleNamespace

from bwrapi._arch import process_arch
from bwrapi_bwapi.launcher import __main__ as cli, csettings, process


def _mock_runner(monkeypatch, product, arch="x64"):
    monkeypatch.setattr(process, "os", SimpleNamespace(name="nt"))
    monkeypatch.setattr(process, "process_arch", lambda _pid: arch)
    monkeypatch.setattr(cli, "load_products", lambda _: {product.product_id: product})


def _pe_executable(path, machine):
    header = bytearray(0x100)
    header[0x3C:0x40] = (0x80).to_bytes(4, "little")
    header[0x80:0x84] = b"PE\0\0"
    header[0x84:0x86] = machine.to_bytes(2, "little")
    path.write_bytes(header)
    return path


def _start_game_as(monkeypatch, game):
    monkeypatch.setattr(process, "_start_game", lambda *_args: game.pid)
    monkeypatch.setattr(process, "_GameProcess", lambda _pid: game)
    monkeypatch.setattr(process, "_wait_for_hook", lambda *_args: None)


def _settings_file(monkeypatch, tmp_path):
    settings = tmp_path / "StarCraft" / "CSettings.json"
    settings.parent.mkdir()
    original = {"other": 1, "WindowMode": 2}
    settings.write_text(json.dumps(original), encoding="utf-8")
    monkeypatch.setattr(csettings, "documents", lambda: tmp_path)
    monkeypatch.setattr(process.ini, "read", lambda *_args: "ON")
    return settings, original
