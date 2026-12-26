from __future__ import annotations

import io
import json
import sys
from pathlib import Path

import pytest

from bwrapi._arch import process_arch
from bwrapi.errors import LaunchError
from bwrapi_bwapi.launcher import __main__ as cli, model, preflight, process
from launcher_helpers import _mock_runner


def test_output_survives_a_path_the_console_encoding_lacks(monkeypatch):
    stdout = io.TextIOWrapper(io.BytesIO(), encoding="cp1252")
    monkeypatch.setattr(sys, "stdout", stdout)
    assert cli.main(["doctor", "C:\\\ud55c\uae00\\bot.dll"]) == 2
    stdout.flush()
    assert b"\\ud55c\\uae00" in stdout.buffer.getvalue()


def test_game_and_process_id_cannot_be_combined(product, monkeypatch, capsys):
    _mock_runner(monkeypatch, product)
    monkeypatch.setattr(cli, "run_product", lambda *_args, **_kwargs: pytest.fail("must not run"))
    assert cli.main(["run", "test", "--game", "StarCraft.exe", "--process-id", "5"]) == 2
    assert "--game" in capsys.readouterr().err


@pytest.mark.parametrize("command", ["doctor", "list", "restore"])
def test_an_option_of_run_is_refused_by_the_other_commands(command, capsys):
    assert cli.main([command, "--process-id", "5"]) == 2
    assert "--process-id goes with run only" in capsys.readouterr().err


def test_failed_cli_preflight_keeps_result_json_and_direct_api_rejects(product, monkeypatch, tmp_path, capsys):
    _mock_runner(monkeypatch, product)
    (tmp_path / "core" / "x86" / "bwrapi.dll").unlink()

    def forbidden_spawn(*args, **kwargs):
        pytest.fail("failed preflight must not spawn")

    monkeypatch.setattr(process.subprocess, "Popen", forbidden_spawn)
    assert cli.main(["run", "test", "--json"]) == 2
    payload = json.loads(capsys.readouterr().out)
    assert set(payload) == {"product_id", "ok", "checks"}
    assert payload["ok"] is False and payload["product_id"] == "test"
    assert any(item["code"] == "bundle" and not item["ok"] for item in payload["checks"])
    with pytest.raises(preflight.PreflightError) as failure:
        process.run_product(product)
    assert failure.value.result.to_dict() == payload


def test_a_target_that_is_no_product_and_no_file_says_so(capsys):
    assert cli.main(["run", "nosuchbot"]) == 2
    assert ("no product named nosuchbot and no such file (products come from --config <products.json>)"
            in capsys.readouterr().err)


def test_list_reports_aimodule_client_tournament_sample(capsys):
    config = Path(__file__).resolve().parents[2] / "bwrapi_bwapi" / "launcher" / "products.sample.json"
    assert cli.main(["--config", str(config), "list", "--json"]) == 0
    rows = json.loads(capsys.readouterr().out)
    assert {item["entrypoint"] for item in rows} == {"aimodule", "client", "tournament"}


def test_doctor_reports_the_selected_servers_and_the_games_with_their_logs(product, monkeypatch, capsys):
    monkeypatch.setattr(cli, "load_products", lambda _: {product.product_id: product})
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [11, 22, 33])
    monkeypatch.setattr(process, "_listed_servers", lambda: {11: True, 22: False})

    def arch(pid):
        if pid == 33:
            raise LaunchError("access denied")
        return "x86" if pid == 22 else "x64"

    monkeypatch.setattr(process, "process_arch", arch)
    assert cli.main(["doctor", "test", "--json"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["games"] == [
        {"pid": 11, "arch": "x64", "server_injected": True, "client_connected": True, "logs": [str(path) for path in model.log_files(11)]},
        {"pid": 22, "arch": "x86", "server_injected": True, "client_connected": False, "logs": [str(path) for path in model.log_files(22)]},
        {"pid": 33, "arch": None, "server_injected": False, "client_connected": False, "logs": [str(path) for path in model.log_files(33)]},
    ]
    assert payload["servers"] == {"x64": str(product.server_x64), "x86": str(product.server_x86)}
    assert [path.name for path in model.log_files(11)] == ["bwrapi.log", "bwrapi_bwapi.log"]
    assert model.log_files(11)[0].parent.name == "11" and model.log_files(11)[0].parent.parent.name == "BWRAPI"
    assert cli.main(["doctor", "test"]) == 0
    printed = capsys.readouterr().out
    assert "[OK] required files found" in printed


def test_doctor_does_not_check_a_client_program_and_says_so(product, monkeypatch, tmp_path, capsys):
    client_program = tmp_path / "MyClientBot.exe"
    client_program.write_bytes(b"MZ")
    monkeypatch.setattr(cli, "load_products", lambda _: {})
    monkeypatch.setattr(cli, "client_product", lambda **_: product)
    monkeypatch.setattr(process, "_running_starcraft_pids", lambda: [])
    assert cli.main(["doctor", str(client_program)]) == 0
    printed = capsys.readouterr().out
    assert "[OK] required files found" in printed
    assert f"{client_program} is a client program: it connects to the server on its own, so nothing in it is checked" in printed


def test_a_product_list_that_cannot_be_read_says_why(tmp_path, capsys):
    config = tmp_path / "products.json"
    assert cli.main(["--config", str(config), "list"]) == 2
    assert f"cannot read the product list {config}: " in capsys.readouterr().err
    config.write_bytes('{"schema_version": 1, "products": []}'.encode("utf-16"))
    assert cli.main(["--config", str(config), "list"]) == 2
    assert f"the product list {config} is not UTF-8 text" in capsys.readouterr().err
    config.write_text("[", encoding="utf-8")
    assert cli.main(["--config", str(config), "list"]) == 2
    assert "invalid product list JSON" in capsys.readouterr().err


def test_a_relative_game_path_is_the_one_of_the_current_folder(monkeypatch, tmp_path):
    monkeypatch.chdir(tmp_path)
    ini_paths = []
    monkeypatch.setattr(model.ini, "read", lambda path, section, key, default="": ini_paths.append(path) or (
        "bot.dll" if key == "ai" else default))
    seen = []
    monkeypatch.setattr(cli, "run_product", lambda item, **kwargs: seen.append((item.directory, kwargs["game"])) or 0)
    assert cli.main(["run", "--game", str(Path("x86_64") / "StarCraft.exe")]) == 0
    game_folder = (tmp_path / "x86_64").resolve()
    assert seen == [(game_folder, game_folder / "StarCraft.exe")]
    assert ini_paths and all(path.is_absolute() for path in ini_paths)


def test_multi_instance_goes_with_a_game_the_launcher_starts(product, monkeypatch, capsys):
    _mock_runner(monkeypatch, product)
    monkeypatch.setattr(cli, "run_product", lambda *_args, **_kwargs: pytest.fail("must not run"))
    assert cli.main(["run", "test", "--multi-instance"]) == 2
    assert "--multi-instance goes with --game" in capsys.readouterr().err
