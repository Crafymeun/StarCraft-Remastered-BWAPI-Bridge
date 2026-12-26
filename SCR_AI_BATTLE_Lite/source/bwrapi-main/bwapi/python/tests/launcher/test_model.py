from __future__ import annotations

import json

import pytest

from bwrapi_bwapi.launcher import model, preflight


def test_doctor_accepts_servers_beside_none_of_the_files_of_the_bwrapi_package(product):
    result = preflight.inspect_product(product)
    assert result.ok, result.to_dict()


@pytest.mark.parametrize("arch", model.ARCHES)
@pytest.mark.parametrize("name", ["bwrapi.dll", "bwrapi-inject.exe"])
def test_a_missing_file_of_the_bwrapi_package_is_rejected(product, tmp_path, arch, name):
    (tmp_path / "core" / arch / name).unlink()
    result = preflight.inspect_product(product)
    assert not result.ok
    assert any(item["code"] == "bundle" and not item["ok"] for item in result.checks)


def test_module_and_tournament_module_resolve_against_the_products_file(tmp_path):
    folder = tmp_path / "config"
    folder.mkdir()
    config = folder / "products.json"
    record = {"product_id": "t", "entrypoint": "tournament", "module": "bot.dll",
              "tournament_module": "tourney.dll", "directory": "work"}
    config.write_text(json.dumps({"schema_version": 1, "products": [record]}), encoding="utf-8")
    loaded = model.load_products(config)["t"]
    assert loaded.module == (folder / "bot.dll").resolve()
    assert loaded.tournament_module == (folder / "tourney.dll").resolve()
    assert loaded.directory == (folder / "work").resolve()


def test_an_unknown_product_field_is_ignored_with_one_warning(tmp_path, capsys):
    config = tmp_path / "products.json"
    record = {"product_id": "t", "entrypoint": "client", "modle": "x"}
    config.write_text(json.dumps({"schema_version": 1, "products": [record]}), encoding="utf-8")
    assert model.load_products(config)["t"].entrypoint == "client"
    assert capsys.readouterr().err == "launcher: ignoring unknown fields in products[0]: modle\n"


def test_game_settings_of_a_product_are_read_and_only_scalars_are_accepted(tmp_path):
    config = tmp_path / "products.json"

    def load(settings):
        record = {"product_id": "t", "entrypoint": "client", "game_settings": settings}
        config.write_text(json.dumps({"schema_version": 1, "products": [record]}), encoding="utf-8")
        return model.load_products(config)["t"]

    assert load({"ShowFPS": True, "music": 0, "name": "x"}).game_settings == {"ShowFPS": True, "music": 0, "name": "x"}
    for invalid in ([1], {"a": [1]}, {"a": None}):
        with pytest.raises(model.LauncherConfigError, match="game_settings"):
            load(invalid)


def test_an_unknown_top_level_field_is_ignored_with_one_warning(tmp_path, capsys):
    config = tmp_path / "products.json"
    record = {"product_id": "t", "entrypoint": "client"}
    config.write_text(json.dumps({"schema_version": 1, "prodcuts": [], "products": [record]}), encoding="utf-8")
    assert model.load_products(config)["t"].entrypoint == "client"
    assert capsys.readouterr().err == "launcher: ignoring unknown fields in the product list: prodcuts\n"


def test_a_client_product_takes_a_tournament_module_with_the_tournament_loader(tmp_path):
    (tmp_path / "tourney.dll").write_bytes(b"t")
    config = tmp_path / "products.json"
    config.write_text(json.dumps({"schema_version": 1, "products": [
        {"product_id": "c", "entrypoint": "client", "tournament_module": "tourney.dll"}]}))
    loaded = model.load_products(config)["c"]
    assert (loaded.module, loaded.tournament_module) == (None, (tmp_path / "tourney.dll").resolve())
    assert loaded.loader is not None and loaded.loader.name == "bwrapi-tournament-loader.exe"
    config.write_text(json.dumps({"schema_version": 1, "products": [
        {"product_id": "a", "module": "bot.dll", "tournament_module": "tourney.dll"}]}))
    with pytest.raises(model.LauncherConfigError):
        model.load_products(config)


def test_a_checkout_takes_the_loaders_from_the_x86_build_folder(tmp_path, monkeypatch):
    folders = {"x64": tmp_path / "bwapi" / "Release", "x86": tmp_path / "bwapi-x86" / "Release"}
    monkeypatch.setattr(model, "checkout_server_directory", folders.get)
    loader = tmp_path / "bwapi-x86" / "bwapi44-aimodule-loader" / "bwrapi-aimodule-loader.exe"
    for path in (folders["x64"] / "bwrapi_bwapi.dll", folders["x86"] / "bwrapi_bwapi.dll", loader):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"x")
    server_x64, server_x86, found, _ = model._default_artifacts("aimodule", False)
    assert (server_x64.parent, server_x86.parent, found) == (folders["x64"], folders["x86"], loader)
