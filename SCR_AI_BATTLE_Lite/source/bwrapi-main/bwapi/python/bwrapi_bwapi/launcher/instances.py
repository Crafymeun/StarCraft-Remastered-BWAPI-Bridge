"""What the launcher reads of a running StarCraft process: its executable and its start time."""

from __future__ import annotations

import ctypes
import os
from ctypes import wintypes
from pathlib import Path

from bwrapi._win32 import PROCESS_QUERY_LIMITED_INFORMATION, kernel32


def image_path(pid: int) -> Path | None:
    """The executable file of process `pid`, or None when the process cannot be opened."""
    api = kernel32()
    handle = api.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        return None
    try:
        size = wintypes.DWORD(1024)
        buffer = ctypes.create_unicode_buffer(size.value)
        if not api.QueryFullProcessImageNameW(handle, 0, buffer, ctypes.byref(size)):
            return None
        return Path(buffer.value)
    finally:
        api.CloseHandle(handle)


def start_time(pid: int) -> int:
    """When process `pid` started, as a Windows FILETIME; 0 when not running or not openable."""
    if os.name != "nt":
        return 0
    api = kernel32()
    handle = api.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        return 0
    try:
        created, exited, kernel, user = (wintypes.FILETIME() for _ in range(4))
        if not api.GetProcessTimes(handle, created, exited, kernel, user):
            return 0
        return (created.dwHighDateTime << 32) | created.dwLowDateTime
    finally:
        api.CloseHandle(handle)
