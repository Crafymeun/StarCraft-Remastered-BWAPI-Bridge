from __future__ import annotations

import contextlib
import os
import threading

import pytest

from bwrapi import _win32, native
from bwrapi_bwapi.launcher import ini, model, preflight, process


@pytest.fixture(autouse=True)
def stand_in_for_the_named_mutex(monkeypatch):
    if os.name == "nt":
        return
    lock = threading.RLock()

    @contextlib.contextmanager
    def named_mutex(name):
        with lock:
            yield

    monkeypatch.setattr(_win32, "named_mutex", named_mutex)


@pytest.fixture(autouse=True)
def no_live_games(monkeypatch, tmp_path):
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [])
    monkeypatch.setattr(ini, "read", lambda path, section, key, default="": default)
    monkeypatch.setattr(preflight, "check_modules", lambda _product: [])
    monkeypatch.setattr(model, "local_app_data", lambda: tmp_path / "profile")


@pytest.fixture
def product(tmp_path, monkeypatch):
    for name in ("bot.dll", "loader.exe"):
        (tmp_path / name).write_bytes(name.encode())
    for arch in model.ARCHES:
        for folder, name in (("bwapi", "bwrapi_bwapi.dll"), ("core", "bwrapi.dll"), ("core", "bwrapi-inject.exe")):
            (tmp_path / folder / arch).mkdir(parents=True, exist_ok=True)
            (tmp_path / folder / arch / name).write_bytes(name.encode())
    monkeypatch.setattr(native, "dll_path", lambda arch: tmp_path / "core" / arch / "bwrapi.dll")
    monkeypatch.setattr(native, "injector_path", lambda arch: tmp_path / "core" / arch / "bwrapi-inject.exe")
    return model.ProductConfig(
        product_id="test", name="test",
        directory=tmp_path, module=tmp_path / "bot.dll",
        server_x64=tmp_path / "bwapi" / "x64" / "bwrapi_bwapi.dll", server_x86=tmp_path / "bwapi" / "x86" / "bwrapi_bwapi.dll",
        loader=tmp_path / "loader.exe", process_id=123,
    )
