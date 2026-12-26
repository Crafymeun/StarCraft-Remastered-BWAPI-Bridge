from __future__ import annotations

import json
from dataclasses import replace
from types import SimpleNamespace

import pytest

from bwrapi._arch import NATIVE_ARCH
from bwrapi.errors import CallFailedError, LaunchError, NativeCallError, NativeLibraryError, OtherGameError
from bwrapi_bwapi.launcher import __main__ as cli, csettings, ini, model, process
from launcher_helpers import _mock_runner, _pe_executable, _settings_file, _start_game_as


def test_run_injects_the_x64_server_with_mode_before_starting_the_loader(product, monkeypatch, capsys):
    _mock_runner(monkeypatch, product, "x64")
    order = []
    monkeypatch.setattr(process, "_inject", lambda item, pid, game_arch, _timeout, _started=None, _multi=False: order.append(
        ("inject", pid, game_arch, (model.game_directory(pid) / "bwrapi_bwapi.mode").read_text())))

    def spawn(command, **kwargs):
        order.append(("loader", tuple(command)))
        return SimpleNamespace(pid=234, wait=lambda timeout=None: 0)

    monkeypatch.setattr(process.subprocess, "Popen", spawn)
    assert cli.main(["run", "test", "--json", "--mode", "async"]) == 0
    assert json.loads(capsys.readouterr().out)["exit_code"] == 0
    assert order == [("inject", 123, "x64", "async"),
                     ("loader", (str(product.loader), str(product.module), "--pid", "123"))]
    assert process.run_product(product) == 0
    assert (model.game_directory(123) / "bwrapi_bwapi.mode").read_text() == "sync"
    assert not list(product.server("x64").parent.glob("*.mode"))


def test_a_module_that_cannot_run_warns_and_the_run_goes_on(product, monkeypatch, capsys):
    _mock_runner(monkeypatch, product, "x64")
    refused = {"ok": False, "code": "module", "reason": "bwrapi-loader error 14: a DLL is missing", "exit_code": 14}
    monkeypatch.setattr(process.preflight, "check_modules", lambda _product: [refused])
    monkeypatch.setattr(process, "_inject", lambda *_args: None)
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: SimpleNamespace(pid=234, wait=lambda timeout=None: 14))
    assert cli.main(["run", "test", "--json"]) == 14
    events = json.loads(capsys.readouterr().out)["events"]
    assert [event["phase"] for event in events][:2] == ["Preflight", "Warning"]
    assert (events[1]["reason"], events[1]["exit_code"]) == (refused["reason"], 14)

    _mock_runner(monkeypatch, product, "x86")
    product.module.unlink()
    seen = []
    assert process.run_product(product, on_status=seen.append) == 0
    assert [event["reason"] for event in seen if event["phase"] == "Warning"] == [f"AI module (module) not found: {product.module}"]
    assert (model.game_directory(123) / "bwrapi_bwapi.ai").read_text() == f"ai={product.module}\n"


def test_an_x86_game_loads_the_module_itself_from_the_file_the_launcher_writes(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product, "x86")
    order = []
    override = model.game_directory(123) / "bwrapi_bwapi.ai"
    monkeypatch.setattr(process, "_inject", lambda item, pid, game_arch, _timeout, _started=None, _multi=False: order.append(
        ("inject", pid, game_arch, override.read_bytes())))
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: pytest.fail("no loader runs"))
    assert process.run_product(product) == 0
    assert order == [("inject", 123, "x86", f"ai={product.module}\n".encode())]
    assert (model.game_directory(123) / "bwrapi_bwapi.mode").read_text() == "sync"

    tournament = tmp_path / "tournament.dll"
    tournament.write_bytes(b"t")
    both = replace(product, entrypoint="tournament", tournament_module=tournament)
    order.clear()
    assert process.run_product(both) == 0
    assert order == [("inject", 123, "x86", f"ai={product.module}\ntournament={tournament}\n".encode())]

    beside = replace(product, entrypoint="client", module=None, tournament_module=tournament)
    order.clear()
    assert process.run_product(beside) == 0
    assert order == [("inject", 123, "x86", f"tournament={tournament}\n".encode())]

    client = replace(product, entrypoint="client", module=None, loader=None)
    monkeypatch.setattr(process, "_inject", lambda *_args: None)
    assert process.run_product(client) == 0
    assert override.read_bytes() == f"tournament={tournament}\n".encode()


def test_an_x64_game_runs_a_clients_tournament_module_in_the_tournament_loaders_referee(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product, "x64")
    tournament = tmp_path / "tournament.dll"
    tournament.write_bytes(b"t")
    beside = replace(product, entrypoint="client", module=None, tournament_module=tournament)
    override = model.game_directory(123) / "bwrapi_bwapi.ai"
    order = []
    monkeypatch.setattr(process, "_inject", lambda item, pid, game_arch, _timeout, _started=None, _multi=False: order.append(
        ("inject", override.read_bytes() if override.exists() else None)))

    def spawn(command, **kwargs):
        order.append(("loader", tuple(command)))
        return SimpleNamespace(pid=234, wait=lambda timeout=None: 0)

    monkeypatch.setattr(process.subprocess, "Popen", spawn)
    assert process.run_product(beside) == 0
    assert order == [("inject", f"tournament={tournament}\n".encode()), ("loader", (str(product.loader), "--pid", "123"))]
    assert beside.module_arguments() == (str(tournament),)

    both = replace(product, entrypoint="tournament", tournament_module=tournament)
    order.clear()
    assert process.run_product(both) == 0
    assert order[0] == ("inject", f"tournament={tournament}\n".encode())
    assert order[1] == ("loader", (str(product.loader), str(product.module), str(tournament), "--pid", "123"))


def test_the_same_product_in_two_games_keeps_the_loader_output_of_each(product, monkeypatch):
    _mock_runner(monkeypatch, product, "x64")
    monkeypatch.setattr(process, "_inject", lambda *_args: None)

    def spawn(command, **kwargs):
        kwargs["stdout"].write(f"loader of game {command[-1]}\n".encode())
        return SimpleNamespace(pid=234, wait=lambda timeout=None: 0)

    monkeypatch.setattr(process.subprocess, "Popen", spawn)
    outputs = []

    def record(event):
        if event["phase"] == "Running":
            outputs.append(event["loader_output"])

    for game in (123, 456):
        assert process.run_product(replace(product, process_id=game), on_status=record) == 0
    assert [open(path, encoding="utf-8").read() for path in outputs] == ["loader of game 123\n", "loader of game 456\n"]


def test_started_game_runs_windowed_and_user_setting_returns(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    settings, original = _settings_file(monkeypatch, tmp_path)
    seen = []

    def window_mode() -> int:
        return json.loads(settings.read_text())["WindowMode"]

    monkeypatch.setattr(process, "_inject", lambda _item, pid, _arch, _timeout, _started=None, _multi=False: seen.append(("inject", pid, window_mode())))
    loader = SimpleNamespace(pid=78, poll=lambda: seen.append(("loader", 78, window_mode())) or 0)
    game = SimpleNamespace(pid=77, poll=lambda: None, wait=lambda: seen.append(("game exit", 77, window_mode())) or 0)
    _start_game_as(monkeypatch, game)
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: loader)
    assert process.run_product(product, game=tmp_path / "StarCraft.exe") == 0
    assert seen == [("inject", 77, 0), ("loader", 78, 0), ("game exit", 77, 0)]
    assert json.loads(settings.read_text()) == original


def test_a_started_game_gets_bwrapi_dll_before_its_code_and_the_server_after_the_hook(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    settings, original = _settings_file(monkeypatch, tmp_path)
    order = []
    game = SimpleNamespace(pid=77, poll=lambda: None, wait=lambda: order.append("game exit") or 0)
    monkeypatch.setattr(process, "_start_game", lambda path, arguments, _other=False: order.append(("start", path.name, arguments)) or 77)
    monkeypatch.setattr(process, "_GameProcess", lambda pid: game)
    monkeypatch.setattr(process, "_wait_for_hook", lambda pid, _timeout, _started, _multi: order.append(("hook", pid)))
    monkeypatch.setattr(process, "_inject", lambda _item, pid, _arch, _timeout, _started=None, _multi=False: order.append(("server", pid)))
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: SimpleNamespace(pid=78, poll=lambda: 0))
    assert process.run_product(product, game=tmp_path / "StarCraft.exe") == 0
    assert order == [("start", "StarCraft.exe", "-launch"), ("hook", 77), ("server", 77), "game exit"]
    assert json.loads(settings.read_text()) == original


def test_a_game_is_started_with_the_bwrapi_dll_of_its_own_bit_width(product, monkeypatch, tmp_path):
    from bwrapi import native

    other = "x86" if NATIVE_ARCH == "x64" else "x64"
    machine = {"x64": 0x8664, "x86": 0x14C}[other]
    game = _pe_executable(tmp_path / "StarCraft.exe", machine)
    calls = []

    def start(executable, arguments, directory, bwrapi, *, other_instances=False, lib=None):
        calls.append((executable, arguments, directory, bwrapi))
        return 77

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native.Session, "start_game", start)
    assert process._start_game(game, "-launch nosound") == 77
    assert calls == [(str(game.resolve()), "-launch nosound", str(game.resolve().parent),
                      str(native.dll_path(other).resolve()))]


def test_a_game_the_library_cannot_start_is_a_launcher_error(product, monkeypatch, tmp_path):
    from bwrapi import native

    def refuse(*_args, **_kwargs):
        raise NativeCallError(5, "no such file")

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native.Session, "start_game", refuse)
    with pytest.raises(LaunchError, match="cannot start .*: no such file"):
        process._start_game(_pe_executable(tmp_path / "StarCraft.exe", 0x8664), "-launch")


def test_a_game_refused_beside_a_running_one_names_the_launcher_options(product, monkeypatch, tmp_path):
    from bwrapi import native

    def refuse(*_args, **_kwargs):
        raise OtherGameError(native.abi.STATUS_OTHER_GAME, "another StarCraft is already running")

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native.Session, "start_game", refuse)
    with pytest.raises(LaunchError, match=r"already running \(--multi-instance, or --process-id") as error:
        process._start_game(_pe_executable(tmp_path / "StarCraft.exe", 0x8664), "-launch")
    assert "other_instances" not in str(error.value)


def test_a_hook_timeout_reports_the_last_open_failure(product, monkeypatch):
    from bwrapi import native

    def refuse(_pid, _lib=None):
        raise CallFailedError(10, "cannot open process 77")

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native.Session, "open", refuse)
    game = SimpleNamespace(poll=lambda: None)
    with pytest.raises(LaunchError, match="within 0 ms: cannot open process 77"):
        process._wait_for_hook(77, 0.0, game, False)


def test_hook_open_retries_a_transient_zero_version_build_mismatch(product, monkeypatch):
    from bwrapi import native

    attempts = []

    def flaky(_pid, _timeout_ms, _lib=None, between=None):
        attempts.append(1)
        if len(attempts) == 1:
            raise NativeCallError(6, "this game's bwrapi.dll and this program are of different builds")
        return SimpleNamespace(close=lambda: None)

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native.Session, "open_with_commands", flaky)
    process._wait_for_hook(77, 1.0, SimpleNamespace(poll=lambda: None), False)
    assert len(attempts) == 2


def test_a_game_gone_when_the_hook_is_opened_is_reported_with_its_likely_cause(product, monkeypatch):
    from bwrapi import native

    def gone(_pid, _timeout_ms, _lib=None, between=None):
        raise NativeCallError(5, "no process 77 is running")

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native.Session, "open_with_commands", gone)
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [4001])
    game = SimpleNamespace(poll=lambda: 0)
    with pytest.raises(LaunchError, match="another StarCraft is already running .*4001"):
        process._wait_for_hook(77, 1.0, game, False)


def test_the_launcher_stopped_by_a_second_interrupt_says_so_in_one_line(product, monkeypatch, tmp_path, capsys):
    _mock_runner(monkeypatch, product)
    settings, original = _settings_file(monkeypatch, tmp_path)
    monkeypatch.setattr(process, "_inject", lambda *_args: None)

    def interrupted():
        raise KeyboardInterrupt

    loader = SimpleNamespace(pid=78, poll=lambda: 0)
    game = SimpleNamespace(pid=77, poll=lambda: None, wait=interrupted)
    _start_game_as(monkeypatch, game)
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: loader)
    assert cli.main(["run", "test", "--game", str(tmp_path / "StarCraft.exe")]) == 130
    assert capsys.readouterr().err == "launcher: stopped (Ctrl+C)\n"
    assert json.loads(settings.read_text()) == original


def test_ctrl_c_while_the_server_goes_in_reaches_the_caller_of_inject_server(product, monkeypatch):
    from bwrapi_bwapi import inject_server

    _mock_runner(monkeypatch, product)
    client = replace(product, entrypoint="client", module=None, loader=None)
    monkeypatch.setattr(model, "client_product", lambda **_kwargs: client)

    def interrupted(*_args):
        raise KeyboardInterrupt

    monkeypatch.setattr(process, "_inject", interrupted)
    with pytest.raises(KeyboardInterrupt):
        inject_server(123)


def test_a_game_that_exits_before_it_is_ready_is_reported_with_its_likely_cause(product, monkeypatch, tmp_path):
    from bwrapi import native

    _mock_runner(monkeypatch, product)
    settings, original = _settings_file(monkeypatch, tmp_path)
    def refuse(*_args):
        raise NativeCallError(4, "no window")

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native, "inject", refuse)
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [4001])
    game = SimpleNamespace(pid=77, poll=lambda: 0, wait=lambda: 0)
    _start_game_as(monkeypatch, game)
    with pytest.raises(LaunchError, match="another StarCraft is already running .*4001"):
        process.run_product(product, game=tmp_path / "StarCraft.exe")
    assert json.loads(settings.read_text()) == original


def test_a_game_that_exits_beside_others_although_multi_instance_was_given_is_not_told_to_pass_it(product, monkeypatch, tmp_path):
    from bwrapi import native

    _mock_runner(monkeypatch, product)
    _settings_file(monkeypatch, tmp_path)

    def refuse(*_args):
        raise NativeCallError(4, "no window")

    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native, "inject", refuse)
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [4001])
    _start_game_as(monkeypatch, SimpleNamespace(pid=77, poll=lambda: 0, wait=lambda: 0))
    with pytest.raises(LaunchError, match="although --multi-instance .*4001.*start this one again") as error:
        process.run_product(product, game=tmp_path / "StarCraft.exe", multi_instance=True)
    assert "pass --multi-instance" not in str(error.value)


@pytest.mark.parametrize("arch", ["x64", "x86"])
def test_the_server_goes_in_through_the_injector_of_the_games_width_after_the_bwrapi_dll_of_the_package(product, monkeypatch, arch):
    from bwrapi import native

    calls = []
    exit_code = 0
    monkeypatch.setattr(native, "load", lambda *_args: "library")
    monkeypatch.setattr(native, "inject", lambda pid, module, export, lib: calls.append(("inject", pid, module, export)))
    monkeypatch.setattr(process.subprocess, "run", lambda command, **_kwargs: calls.append(("run", *command))
                        or SimpleNamespace(returncode=exit_code, stderr="inject: the game window did not answer\n"))
    process._inject(product, 123, arch, 0.0)
    assert calls == [("inject", 123, native.dll_path(arch), None),
                     ("run", str(native.injector_path(arch)), "123", str(product.server(arch)), process.SERVER_EXPORT)]
    exit_code = 1
    with pytest.raises(LaunchError, match="^cannot inject the server into StarCraft process 123: inject: the game window did not answer$"):
        process._inject(product, 123, arch, 0.0)


def test_a_bwrapi_dll_without_the_abi_is_a_launcher_error(product, monkeypatch):
    from bwrapi import native

    def missing_export(*_args):
        raise NativeLibraryError("lacks the C ABI 1.x function bwr_open")

    monkeypatch.setattr(native, "load", missing_export)
    with pytest.raises(LaunchError, match="^lacks the C ABI 1.x function bwr_open$"):
        process._inject(product, 123, "x64", 0.0)


def test_a_failed_settings_restore_is_a_launcher_error(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    _settings_file(monkeypatch, tmp_path)
    monkeypatch.setattr(process, "_inject", lambda *_args: None)

    def denied(self, data):
        raise PermissionError("denied")

    monkeypatch.setattr(csettings.Path, "write_bytes", denied)
    loader = SimpleNamespace(pid=78, poll=lambda: 0)
    _start_game_as(monkeypatch, SimpleNamespace(pid=77, poll=lambda: 0, wait=lambda: 0))
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: loader)
    with pytest.raises(LaunchError, match="cannot restore the StarCraft settings"):
        process.run_product(product, game=tmp_path / "StarCraft.exe")


def test_a_product_without_a_folder_of_its_own_logs_to_the_temp_folder_unless_told_otherwise(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    monkeypatch.setattr(process, "_inject", lambda *_args: None)
    temp = tmp_path / "temp"
    monkeypatch.setattr(model.tempfile, "gettempdir", lambda: str(temp))
    assert model.client_product().log_directory == temp
    assert model.product_from_ini(tmp_path / "StarCraft.exe", 1).log_directory == temp
    client = replace(product, entrypoint="client", module=None, loader=None, log_directory=temp)
    assert process.run_product(client) == 0
    assert (temp / "test.run.jsonl").is_file() and not (tmp_path / "test.run.jsonl").exists()
    given = tmp_path / "mine.jsonl"
    assert process.run_product(client, log_path=given) == 0
    assert given.is_file()


def test_a_started_game_gets_the_products_game_settings_and_the_ini_window_mode(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    settings, original = _settings_file(monkeypatch, tmp_path)
    seen = []
    monkeypatch.setattr(process, "_inject", lambda *_args: seen.append(json.loads(settings.read_text())))
    loader = SimpleNamespace(pid=78, poll=lambda: 0)
    game = SimpleNamespace(pid=77, poll=lambda: None, wait=lambda: 0)
    _start_game_as(monkeypatch, game)
    monkeypatch.setattr(process.subprocess, "Popen", lambda command, **kwargs: loader)
    assert process.run_product(replace(product, game_settings={"ShowFPS": True}), game=tmp_path / "StarCraft.exe") == 0
    assert seen == [{"other": 1, "WindowMode": 0, "ShowFPS": True}]
    assert json.loads(settings.read_text()) == original


def test_directory_is_the_bots_working_folder(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    work = tmp_path / "work"
    work.mkdir()
    seen = []
    monkeypatch.setattr(cli, "run_product", lambda item, **_kwargs: seen.append(item.directory) or 0)
    assert cli.main(["run", "test", "--directory", str(work)]) == 0
    assert seen == [work.resolve()]
    assert cli.main(["run", "test", "--directory", str(tmp_path / "missing")]) == 2


def test_bot_output_is_shown_unless_every_console_key_is_false(monkeypatch, tmp_path):
    values = {}
    monkeypatch.setattr(ini, "read", lambda _path, section, key, default="": values.get((section, key), default))
    game = tmp_path / "StarCraft.exe"
    assert ini.console_wanted(game)
    for key in ("console_attach_auto", "console_alloc_auto"):
        values["config", key] = "false"
    assert not ini.console_wanted(game)
    values["config", "console_alloc_on_startup"] = "TRUE"
    assert ini.console_wanted(game)


def test_a_failed_injection_closes_the_game_it_started_and_reports_at_once(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    settings, original = _settings_file(monkeypatch, tmp_path)
    alive = [True]

    def terminate():
        alive[0] = False

    game = SimpleNamespace(pid=77, poll=lambda: None if alive[0] else 1, terminate=terminate,
                           wait=lambda: pytest.fail("must not wait for the user to close the game"))
    _start_game_as(monkeypatch, game)

    def refused(*_args):
        raise LaunchError("cannot inject the server into StarCraft process 77: access denied")

    monkeypatch.setattr(process, "_inject", refused)
    with pytest.raises(LaunchError, match="cannot inject the server"):
        process.run_product(product, game=tmp_path / "StarCraft.exe")
    assert not alive[0]
    assert json.loads(settings.read_text()) == original


def test_multi_instance_starts_the_game_beside_the_running_ones(product, monkeypatch, tmp_path):
    _mock_runner(monkeypatch, product)
    _settings_file(monkeypatch, tmp_path)
    started = []
    monkeypatch.setattr(process, "_start_game", lambda _path, _arguments, other=False: started.append(other) or 77)
    monkeypatch.setattr(process, "_GameProcess", lambda _pid: SimpleNamespace(poll=lambda: None, wait=lambda: 0))
    monkeypatch.setattr(process, "_wait_for_hook", lambda *_args: None)
    monkeypatch.setattr(process, "_inject", lambda *_args: None)
    client = replace(product, entrypoint="client", module=None, loader=None)
    assert process.run_product(client, game=tmp_path / "StarCraft.exe", multi_instance=True) == 0
    assert process.run_product(client, game=tmp_path / "StarCraft.exe") == 0
    assert started == [True, False]
