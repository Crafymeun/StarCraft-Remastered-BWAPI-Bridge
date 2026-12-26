from __future__ import annotations

import sys
from types import SimpleNamespace

import pytest

from bwrapi.errors import LaunchError
from bwrapi_bwapi import run
from bwrapi_bwapi.launcher import model, process


def test_mode_without_inject_is_reported_as_ignored(monkeypatch, tmp_path, capsys):
    (tmp_path / "bot.py").write_text("from bwrapi_bwapi import AIModule\nclass Bot(AIModule): pass\n", encoding="utf-8")
    monkeypatch.setattr(run, "connect", lambda *_args, **_kwargs: (_ for _ in ()).throw(KeyboardInterrupt))
    monkeypatch.setattr(run.sys, "path", list(run.sys.path))
    assert run.main([str(tmp_path / "bot.py"), "--mode", "async"]) == 0
    assert "--mode async is ignored without --inject" in capsys.readouterr().err
    assert run.main([str(tmp_path / "bot.py")]) == 0
    assert "ignored" not in capsys.readouterr().err


@pytest.fixture
def bot_file(monkeypatch, tmp_path):
    (tmp_path / "bot.py").write_text("from bwrapi_bwapi import AIModule\nclass Bot(AIModule): pass\n", encoding="utf-8")
    monkeypatch.setattr(run.sys, "path", list(run.sys.path))
    return str(tmp_path / "bot.py")


@pytest.mark.parametrize("option", [["--process-id", "0"], ["--process-id", "-3"], ["--wait", "-1"], ["--wait", "nan"]])
def test_a_process_id_or_wait_that_cannot_be_right_is_refused_by_the_parser(bot_file, option, capsys):
    with pytest.raises(SystemExit) as stop:
        run.main([bot_file, *option])
    assert stop.value.code == 2 and option[0] in capsys.readouterr().err


def test_asyncio_runs_the_bot_on_an_event_loop_and_inject_passes_the_game_and_a_sync_default(monkeypatch, bot_file, capsys):
    calls = []

    class Runner:
        def __init__(self, client, new_module, server_pid=None):
            calls.append(("runner", server_pid))

        def run(self):
            calls.append("run")

        def dispatch(self):
            return True

        async def run_async(self):
            calls.append("run_async")

        def close(self):
            calls.append("close")

    client = SimpleNamespace(server_pid=7, game=SimpleNamespace(isInGame=lambda: False), update=lambda: None)
    monkeypatch.setattr(run, "connect", lambda *_args, **_kwargs: client)
    monkeypatch.setattr(run, "BwapiModuleRunner", Runner)
    monkeypatch.setattr(run, "_inject", lambda process_id, mode: calls.append(("inject", process_id, mode)) or 7)
    assert run.main([bot_file]) == 0
    assert calls == [("runner", None), "run", "close"]
    assert "connected to the BWAPI server in StarCraft process 7: the bot starts when a match does" in capsys.readouterr().err
    calls.clear()
    assert run.main([bot_file, "--asyncio", "--inject", "--process-id", "7"]) == 0
    assert calls == [("inject", 7, "sync"), ("runner", 7), "run_async", "close"]


def test_a_match_that_starts_is_announced_with_its_map_and_game(monkeypatch, bot_file, capsys):
    client = SimpleNamespace(server_pid=7, game=SimpleNamespace(isInGame=lambda: True, mapName=lambda: "Boxer"), update=lambda: None)

    class Runner:
        def __init__(self, _client, new_module, server_pid=None):
            self.new_module = new_module

        def dispatch(self):
            return True

        def run(self):
            self.new_module()

        def close(self):
            pass

    monkeypatch.setattr(run, "connect", lambda *_args, **_kwargs: client)
    monkeypatch.setattr(run, "BwapiModuleRunner", Runner)
    assert run.main([bot_file]) == 0
    printed = capsys.readouterr().err
    assert "connected to the BWAPI server in StarCraft process 7" + chr(10) in printed
    assert "match on Boxer in StarCraft process 7: the bot runs" in printed


def test_ctrl_c_while_injecting_ends_quietly_without_connecting(monkeypatch, bot_file):
    def interrupted(*_args):
        raise KeyboardInterrupt

    monkeypatch.setattr(run, "_inject", interrupted)
    monkeypatch.setattr(run, "connect", lambda *_args, **_kwargs: pytest.fail("must not connect"))
    assert run.main([bot_file, "--inject"]) == 0


def test_inject_server_returns_the_process_the_server_went_into(monkeypatch):
    from bwrapi_bwapi import inject_server
    from bwrapi_bwapi.launcher import process

    seen = []

    def run_product(product, *, on_status):
        seen.append((product.process_id, product.mode))
        on_status({"phase": "Injected", "pid": 99})
        return 0

    monkeypatch.setattr(process, "run_product", run_product)
    assert inject_server(7, mode="async") == 99
    assert seen == [(7, "async")]


def test_inject_failures_end_in_one_line_without_touching_a_game(monkeypatch, tmp_path):
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(model.tempfile, "gettempdir", lambda: str(tmp_path))
    monkeypatch.setattr(process, "os", SimpleNamespace(name="nt"))
    monkeypatch.setattr(process.preflight, "inspect_product", lambda _product, **_kwargs: SimpleNamespace(failed=lambda _code: ()))
    monkeypatch.setattr(process, "_inject", lambda *_args: pytest.fail("must not inject"))
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [])
    (tmp_path / "bot.py").write_text("from bwrapi_bwapi import AIModule\nclass Bot(AIModule): pass\n", encoding="utf-8")
    with pytest.raises(SystemExit, match="no StarCraft process is running: start the game first"):
        run.main(["bot.py", "--inject"])

    def no_process(pid):
        raise LaunchError(f"cannot open process {pid}")

    monkeypatch.setattr(process, "process_arch", no_process)
    with pytest.raises(SystemExit, match="cannot open process 1"):
        run.main(["bot.py", "--inject", "--process-id", "1"])


def test_the_bots_folder_is_on_the_path_and_ctrl_c_while_waiting_for_a_server_ends_quietly(monkeypatch, tmp_path):
    (tmp_path / "strategy_beside_bot.py").write_text("VALUE = 7\n", encoding="utf-8")
    (tmp_path / "bot.py").write_text(
        "from bwrapi_bwapi import AIModule\nimport strategy_beside_bot\nclass Bot(AIModule): pass\n", encoding="utf-8")

    def interrupted(*_args, **_kwargs):
        raise KeyboardInterrupt

    monkeypatch.setattr(run, "connect", interrupted)
    monkeypatch.setattr(sys, "path", list(sys.path))
    assert run.main([str(tmp_path / "bot.py")]) == 0
    assert sys.modules["strategy_beside_bot"].VALUE == 7
