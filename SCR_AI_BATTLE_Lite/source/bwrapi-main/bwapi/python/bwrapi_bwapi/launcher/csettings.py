"""The user's original settings are kept in a record file, and the launcher that ends last puts them back."""

from __future__ import annotations

import base64
import contextlib
import json
import os
from pathlib import Path
from typing import Callable, Iterator, Mapping

from bwrapi import _win32
from bwrapi.errors import LaunchError
from . import instances
from .model import state_directory

_RECORD = "settings-restore.json"
_LOCK = "Local\\BWRAPI-settings-restore"


def documents() -> Path:
    """The user's Documents folder, following a folder the user moved."""
    return _win32.special_folder(_win32.CSIDL_PERSONAL) or Path.home() / "Documents"


def override(values: Mapping[str, object]) -> Callable[[], None]:
    """Writes `values` into StarCraft's `CSettings.json` for the games this launcher starts and returns the function that puts the file back; launchers running at once share one saved original."""
    path = documents() / "StarCraft" / "CSettings.json"
    me = {"pid": os.getpid(), "started": instances.start_time(os.getpid())}
    with _locked():
        record = _read_record()
        if record is not None:
            record["launchers"] = [launcher for launcher in record["launchers"] if _running(launcher)]
            if not record["launchers"]:
                _put_back(record)
                record = None
        settings = _read_settings(path)
        if record is None:
            record = {"file": str(path), "launchers": [], "original": {}, "absent": []}
            with contextlib.suppress(OSError):
                record["file_bytes"] = base64.b64encode(path.read_bytes()).decode("ascii")
        record["launchers"].append(me)
        for key in values:
            if key not in record["original"] and key not in record["absent"]:
                if key in settings:
                    record["original"][key] = settings[key]
                else:
                    record["absent"].append(key)
        _apply_original(record, settings, skip=values)
        settings.update(values)
        _write_record(record)
        _write_settings(path, settings)

    def restore() -> None:
        with _locked():
            record = _read_record()
            if record is None:
                return
            record["launchers"] = [launcher for launcher in record["launchers"]
                                   if launcher != me and _running(launcher)]
            if record["launchers"]:
                _write_record(record)
                return
            _put_back(record)

    return restore


def restore_after_crash() -> str:
    """Returns `restored`, `nothing` (no record) or `running` (a launcher still holds the record)."""
    with _locked():
        record = _read_record()
        if record is None:
            return "nothing"
        record["launchers"] = [launcher for launcher in record["launchers"] if _running(launcher)]
        if record["launchers"]:
            _write_record(record)
            return "running"
        _put_back(record)
        return "restored"


def _put_back(record: dict[str, object]) -> None:
    path = Path(str(record["file"]))
    settings = _read_settings(path)
    _apply_original(record, settings)
    try:
        _write_back(path, settings, record)
    except OSError as exc:
        raise LaunchError(f"cannot restore the StarCraft settings {path}: {exc}") from exc
    (state_directory() / _RECORD).unlink(missing_ok=True)


def _apply_original(record: dict[str, object], settings: dict[str, object], skip: Mapping[str, object] = {}) -> None:
    settings.update({key: value for key, value in record["original"].items() if key not in skip})
    for key in record["absent"]:
        if key not in skip:
            settings.pop(key, None)


def _write_back(path: Path, settings: dict[str, object], record: dict[str, object]) -> None:
    original = record.get("file_bytes")
    if isinstance(original, str):
        data = base64.b64decode(original)
        try:
            before = json.loads(data.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            before = None
        if before == settings:
            path.write_bytes(data)
            return
    elif not settings and "file_bytes" not in record:
        path.unlink(missing_ok=True)
        return
    _write_settings(path, settings)


def _running(launcher: dict[str, object]) -> bool:
    started = launcher["started"]
    return started != 0 and instances.start_time(int(launcher["pid"])) == started


def _read_record() -> dict[str, object] | None:
    try:
        record = json.loads((state_directory() / _RECORD).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    if not isinstance(record, dict) or "file" not in record or not isinstance(record.get("launchers"), list):
        return None
    return record


def _write_record(record: dict[str, object]) -> None:
    directory = state_directory()
    directory.mkdir(parents=True, exist_ok=True)
    temporary = directory / (_RECORD + ".tmp")
    temporary.write_text(json.dumps(record), encoding="utf-8")
    temporary.replace(directory / _RECORD)


def _read_settings(path: Path) -> dict[str, object]:
    try:
        settings = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {}
    except (OSError, json.JSONDecodeError) as exc:
        raise LaunchError(f"cannot read the StarCraft settings {path}: {exc}") from exc
    return settings if isinstance(settings, dict) else {}


def _write_settings(path: Path, settings: dict[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(settings, ensure_ascii=False, indent=4), encoding="utf-8")


@contextlib.contextmanager
def _locked() -> Iterator[None]:
    with _win32.named_mutex(_LOCK):
        yield
