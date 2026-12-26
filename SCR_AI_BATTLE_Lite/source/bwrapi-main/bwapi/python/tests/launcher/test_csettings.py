from __future__ import annotations

import json

from bwrapi_bwapi.launcher import __main__ as cli, csettings
from launcher_helpers import _settings_file


def test_restore_puts_the_setting_back_after_a_launcher_that_was_killed(monkeypatch, tmp_path, capsys):
    settings, original = _settings_file(monkeypatch, tmp_path)
    monkeypatch.setattr(csettings.instances, "start_time", lambda _pid: 100)
    csettings.override({"WindowMode": 0})
    assert json.loads(settings.read_text())["WindowMode"] == 0
    assert cli.main(["restore"]) == 0
    assert "still running" in capsys.readouterr().out
    assert json.loads(settings.read_text())["WindowMode"] == 0
    monkeypatch.setattr(csettings.instances, "start_time", lambda _pid: 0)
    assert cli.main(["restore"]) == 0
    assert "put back" in capsys.readouterr().out
    assert json.loads(settings.read_text()) == original
    assert cli.main(["restore"]) == 0
    assert "Nothing to restore" in capsys.readouterr().out
