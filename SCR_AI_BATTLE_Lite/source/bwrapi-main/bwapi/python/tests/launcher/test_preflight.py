from __future__ import annotations

from dataclasses import replace
from types import SimpleNamespace

import pytest

from bwrapi_bwapi.launcher import preflight


def test_preflight_names_the_product_field_of_a_missing_file(product, tmp_path):
    missing = replace(product, entrypoint="tournament", tournament_module=tmp_path / "gone.dll")
    reasons = [item["reason"] for item in preflight.inspect_product(missing).checks if not item["ok"]]
    assert len(reasons) == 1 and "tournament_module" in reasons[0] and "gone.dll" in reasons[0]


@pytest.mark.parametrize("entrypoint", ("client", "tournament"))
def test_preflight_accepts_client_and_tournament_entrypoints(product, entrypoint):
    direct = replace(product, entrypoint=entrypoint,
                     module=None if entrypoint == "client" else product.module,
                     loader=None if entrypoint == "client" else product.loader,
                     tournament_module=product.module if entrypoint == "tournament" else None)
    result = preflight.inspect_product(direct)
    assert result.ok, result.to_dict()


def test_a_loader_failure_is_reported_with_the_loaders_own_words():
    printed = ("Connecting...\n"
               "bwrapi-loader error 14: the AI module C:\\Bots\\bot.dll needs MSVCP140.dll, which Windows cannot find.\n"
               "  Install the Microsoft Visual C++ 2015-2022 Redistributable (x86).\n")
    text = preflight.loader_failure_text(14, printed)
    assert text.startswith("bwrapi-loader error 14: the AI module") and "Redistributable" in text
    assert "Connecting" not in text
    assert "could not start" in preflight.loader_failure_text(-1073741515, "")
    assert preflight.loader_failure_text(7, "one\ntwo") == "the loader exited with code 7:\none\ntwo"


@pytest.mark.parametrize("code", (0, 13))
def test_the_module_check_asks_the_loader_and_keeps_what_it_says(product, monkeypatch, code):
    monkeypatch.undo()
    commands = []

    def run(command, **kwargs):
        commands.append((command, kwargs["cwd"]))
        text = b"OK: the AI module is fine" if code == 0 else b"bwrapi-loader error 13: no exports"
        return SimpleNamespace(returncode=code, stdout=text if code == 0 else b"", stderr=b"" if code == 0 else text)

    monkeypatch.setattr(preflight.subprocess, "run", run)
    [check] = preflight.check_modules(product)
    assert commands == [([str(product.loader), str(product.module), "--check"], product.directory)]
    assert check["ok"] is (code == 0)
    assert check["reason"] == ("OK: the AI module is fine" if code == 0 else "bwrapi-loader error 13: no exports")


def test_a_loader_that_accepts_the_modules_without_a_word_passes_the_check(product, monkeypatch):
    monkeypatch.undo()
    monkeypatch.setattr(preflight.subprocess, "run", lambda *_args, **_kwargs: SimpleNamespace(returncode=0, stdout=b"", stderr=b""))
    [check] = preflight.check_modules(product)
    assert check["ok"] is True and check["reason"]
