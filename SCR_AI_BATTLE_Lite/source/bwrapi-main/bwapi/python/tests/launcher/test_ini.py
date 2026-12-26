from __future__ import annotations

import json
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from bwrapi_bwapi.launcher import csettings, ini, instances, model, process

read_the_real_ini = ini.read


@pytest.mark.parametrize("value, instance, expected", [
    ("a.dll,b.dll", 1, "a.dll"),
    ("a.dll,b.dll", 2, "b.dll"),
    (' "a b.dll" , c.dll', 1, "a b.dll"),
    ("a,b", 5, "b"),
    ("a,b,", 3, ""),
    ("", 1, ""),
])
def test_an_instance_takes_its_entry_of_the_list(value, instance, expected):
    assert ini.pick_for_instance(value, instance) == expected


def test_the_config_path_is_beside_the_executable_unless_the_environment_names_one(monkeypatch):
    monkeypatch.delenv("BWAPI_CONFIG_INI", raising=False)
    executable = Path("C:/StarCraft/x86/StarCraft.exe")
    assert ini.config_path(executable) == Path("C:/StarCraft/x86/bwapi-data/bwapi.ini")
    monkeypatch.setenv("BWAPI_CONFIG_INI", "D:/other.ini")
    assert ini.config_path(executable) == Path("D:/other.ini")


def test_the_ini_names_the_bot_of_each_instance(monkeypatch, tmp_path):
    values = {("ai", "ai"): "bots/a.dll, bots/b.dll", ("ai", "tournament"): ""}
    monkeypatch.setattr(ini, "read", lambda path, section, key, default="": values.get((section, key), default))
    executable = tmp_path / "StarCraft.exe"
    first = model.product_from_ini(executable, 1)
    second = model.product_from_ini(executable, 2)
    assert (first.entrypoint, first.module) == ("aimodule", (tmp_path / "bots/a.dll").resolve())
    assert second.module == (tmp_path / "bots/b.dll").resolve()
    assert first.directory == tmp_path
    working = model.product_from_ini(executable, 1, directory=tmp_path / "bot")
    assert (working.module, working.directory) == ((tmp_path / "bots/a.dll").resolve(), (tmp_path / "bot").resolve())

    values[("ai", "tournament")] = "tournament.dll"
    tournament = model.product_from_ini(executable, 1)
    assert (tournament.entrypoint, tournament.tournament_module) == ("tournament", (tmp_path / "tournament.dll").resolve())


def test_debug_takes_the_ai_dbg_module_instead_of_ai(monkeypatch, tmp_path):
    values = {("ai", "ai"): "release.dll", ("ai", "ai_dbg"): "debug.dll"}
    monkeypatch.setattr(ini, "read", lambda path, section, key, default="": values.get((section, key), default))
    executable = tmp_path / "StarCraft.exe"
    assert model.product_from_ini(executable, 1).module == (tmp_path / "release.dll").resolve()
    assert model.product_from_ini(executable, 1, debug=True).module == (tmp_path / "debug.dll").resolve()


def test_an_ini_without_an_ai_module_is_a_client_product(monkeypatch, tmp_path):
    monkeypatch.setattr(ini, "read", lambda path, section, key, default="": default)
    product = model.product_from_ini(tmp_path / "StarCraft.exe", 1)
    assert (product.entrypoint, product.module) == ("client", None)

    monkeypatch.setattr(ini, "read", lambda path, section, key, default="": "tourney.dll" if key == "tournament" else default)
    beside = model.product_from_ini(tmp_path / "StarCraft.exe", 1)
    assert (beside.entrypoint, beside.module, beside.tournament_module) == ("client", None, (tmp_path / "tourney.dll").resolve())


def test_a_value_longer_than_the_first_buffer_is_read_whole(monkeypatch):
    stored = ",".join(f"C:/Bots/bot{number}.dll" for number in range(100))

    def get_profile_string(section, key, default, buffer, size, path):
        text = stored[:size - 1]
        buffer.value = text
        return len(text)

    monkeypatch.delenv("BWAPI_CONFIG_AI__AI", raising=False)
    monkeypatch.setattr(ini._win32, "kernel32", lambda: SimpleNamespace(GetPrivateProfileStringW=get_profile_string))
    assert len(stored) > 1024
    assert read_the_real_ini(Path("bwapi.ini"), "ai", "ai") == stored


@pytest.mark.skipif(sys.platform != "win32", reason="reads through the Windows profile functions")
def test_a_long_value_of_a_real_ini_is_read_whole(monkeypatch, tmp_path):
    stored = ",".join(f"C:/Bots/bot{number}.dll" for number in range(300))
    path = tmp_path / "bwapi.ini"
    path.write_text(f"[ai]\nai = {stored}\n", encoding="utf-16")
    monkeypatch.delenv("BWAPI_CONFIG_AI__AI", raising=False)
    assert read_the_real_ini(path, "ai", "ai") == stored


@pytest.fixture
def settings_file(monkeypatch, tmp_path):
    settings = tmp_path / "StarCraft" / "CSettings.json"
    settings.parent.mkdir()
    settings.write_bytes(b'{\r\n  "WindowMode" : 1,\r\n  "sfx": 75 }\r\n')
    monkeypatch.setattr(csettings, "documents", lambda: tmp_path)
    monkeypatch.setattr(model, "local_app_data", lambda: tmp_path / "profile")
    alive = set()
    monkeypatch.setattr(instances, "start_time", lambda pid: 1000 + pid if pid in alive else 0)

    def launcher(pid, **values):
        alive.add(pid)
        monkeypatch.setattr(csettings.os, "getpid", lambda: pid)
        return csettings.override(values)

    launcher.settings, launcher.alive, launcher.original = settings, alive, settings.read_bytes()
    return launcher


WINDOWED = {"WindowMode": 0}


def _stored(settings):
    return json.loads(settings.read_text(encoding="utf-8"))


def test_a_started_game_runs_with_the_ini_window_mode_and_the_users_returns(settings_file):
    restore = settings_file(1, **WINDOWED)
    assert _stored(settings_file.settings)["WindowMode"] == 0
    restore()
    assert settings_file.settings.read_bytes() == settings_file.original


def test_a_failed_record_write_leaves_the_users_settings_untouched(settings_file, monkeypatch):
    def refuse(record):
        raise OSError("disk full")

    monkeypatch.setattr(csettings, "_write_record", refuse)
    with pytest.raises(OSError):
        settings_file(1, **WINDOWED)
    assert settings_file.settings.read_bytes() == settings_file.original


def test_a_record_left_before_the_settings_changed_puts_the_original_back(settings_file, monkeypatch):
    def refuse(path, settings):
        raise OSError("locked")

    real = csettings._write_settings
    monkeypatch.setattr(csettings, "_write_settings", refuse)
    with pytest.raises(OSError):
        settings_file(1, **WINDOWED)
    monkeypatch.setattr(csettings, "_write_settings", real)
    settings_file.alive.clear()
    assert csettings.restore_after_crash() == "restored"
    assert settings_file.settings.read_bytes() == settings_file.original


def test_any_key_is_written_and_a_key_the_user_never_had_goes_away_again(settings_file):
    restore = settings_file(1, sfx=10, ShowFPS=True)
    assert _stored(settings_file.settings) == {"WindowMode": 1, "sfx": 10, "ShowFPS": True}
    restore()
    assert settings_file.settings.read_bytes() == settings_file.original


def test_settings_changed_meanwhile_are_kept_and_a_missing_file_goes_away(settings_file):
    restore = settings_file(1)
    stored = json.loads(settings_file.settings.read_text(encoding="utf-8"))
    stored["sfx"] = 10
    settings_file.settings.write_text(json.dumps(stored), encoding="utf-8")
    restore()
    assert json.loads(settings_file.settings.read_text(encoding="utf-8")) == {
        "WindowMode": 1, "sfx": 10}
    settings_file.settings.unlink()
    settings_file(2)()
    assert not settings_file.settings.exists()


def test_the_last_of_several_launchers_puts_the_users_settings_back(settings_file):
    first = settings_file(1, **WINDOWED)
    second = settings_file(2, **WINDOWED)
    assert _stored(settings_file.settings)["WindowMode"] == 0
    first()
    assert _stored(settings_file.settings)["WindowMode"] == 0
    second()
    assert settings_file.settings.read_bytes() == settings_file.original


def test_launchers_with_different_keys_each_get_their_own_and_the_originals_return(settings_file):
    first = settings_file(1, sfx=10, ShowFPS=True)
    second = settings_file(2, ShowFPS=False, music=0)
    assert _stored(settings_file.settings) == {"WindowMode": 1, "sfx": 75, "ShowFPS": False, "music": 0}
    first()
    assert _stored(settings_file.settings) == {"WindowMode": 1, "sfx": 75, "ShowFPS": False, "music": 0}
    second()
    assert settings_file.settings.read_bytes() == settings_file.original


def test_a_launcher_killed_before_it_restored_is_undone_by_the_next_one(settings_file):
    settings_file(1, **WINDOWED)
    settings_file.alive.discard(1)
    restore = settings_file(2, **WINDOWED)
    assert _stored(settings_file.settings)["WindowMode"] == 0
    restore()
    assert settings_file.settings.read_bytes() == settings_file.original
    assert not (settings_file.settings.parent.parent / "profile" / "BWRAPI" / "settings-restore.json").exists()


def test_the_game_a_launcher_attaches_to_counts_among_the_running_ones(monkeypatch):
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [11, 22, 33])
    monkeypatch.setattr(instances, "image_path", lambda pid: Path(f"C:/StarCraft{pid}.exe"))
    assert process.ini_game(None, 22) == (Path("C:/StarCraft22.exe"), 3)
    assert process.ini_game(Path("C:/game.exe"), None) == (Path("C:/game.exe"), 4)
