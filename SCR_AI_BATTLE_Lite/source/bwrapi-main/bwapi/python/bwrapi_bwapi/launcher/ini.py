from __future__ import annotations

import ctypes
import os
from pathlib import Path

from bwrapi import _win32

_PROFILE_BUFFER_CHARS = 1024
_PROFILE_BUFFER_LIMIT_CHARS = 1 << 20


def config_path(game_executable: Path) -> Path:
    """The `bwapi.ini` of the game at `game_executable`, or the file `BWAPI_CONFIG_INI` names."""
    override = os.environ.get("BWAPI_CONFIG_INI")
    return Path(override) if override else game_executable.parent / "bwapi-data" / "bwapi.ini"


def read(path: Path, section: str, key: str, default: str = "") -> str:
    """The value of `key` in `section` of the ini at `path`; a `BWAPI_CONFIG_<SECTION>__<KEY>` environment variable wins, and `default` is returned when the key is not set."""
    variable = f"BWAPI_CONFIG_{section.upper()}__{key.upper()}"
    if variable in os.environ:
        return os.environ[variable]
    size = _PROFILE_BUFFER_CHARS
    while True:
        buffer = ctypes.create_unicode_buffer(size)
        length = _win32.kernel32().GetPrivateProfileStringW(section, key, default, buffer, size, str(path))
        if length + 1 < size or size >= _PROFILE_BUFFER_LIMIT_CHARS:
            return buffer.value
        size *= 4


def console_wanted(game_executable: Path) -> bool:
    """Whether any of BWAPI's `console_*` keys is TRUE; the launcher's console takes the place of the one BWAPI attaches or opens."""
    path = config_path(game_executable)
    keys = (("console_attach_on_startup", "FALSE"), ("console_alloc_on_startup", "FALSE"),
            ("console_attach_auto", "TRUE"), ("console_alloc_auto", "TRUE"))
    return any(read(path, "config", key, default).strip().upper() == "TRUE" for key, default in keys)


def pick_for_instance(value: str, instance: int) -> str:
    """The entry of a comma-separated list the `instance`th game takes, with the rules of BWAPI's `std::getline` loop: the `n`th entry,
    past the end the last one, nothing past a trailing comma."""
    entries = value.split(",")
    return entries[min(max(instance - 1, 0), len(entries) - 1)].strip().strip('"')
