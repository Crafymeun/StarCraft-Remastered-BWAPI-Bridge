from __future__ import annotations

import ctypes
from ctypes import wintypes
from pathlib import Path

from ._win32 import PROCESS_QUERY_LIMITED_INFORMATION, kernel32
from .errors import ACCESS_DENIED_HINT, ERROR_ACCESS_DENIED, LaunchError, windows_error_text

NATIVE_ARCH = "x64"
PYTHON_IS_64BIT = ctypes.sizeof(ctypes.c_void_p) == 8
_MACHINES = {0x8664: "x64", 0x14C: "x86"}
REPO_ROOT = Path(__file__).resolve().parents[2]


def checkout_abi_directory(arch: str) -> Path | None:
    """In a source checkout, the folder the cargo build of `cargo xtask build` leaves `bwrapi.dll` and `bwrapi-inject.exe` of `arch` in; None in an installed package."""
    if not (REPO_ROOT / "Cargo.toml").is_file():
        return None
    release = REPO_ROOT / "build" / "cargo"
    return (release if arch == "x64" else release / "i686-pc-windows-msvc") / "release"


def executable_arch(path: Path) -> str:
    """The bit width ("x64" or "x86") a Windows executable is built for, from its PE header."""
    try:
        with path.open("rb") as stream:
            header = stream.read(0x1000)
    except OSError as exc:
        raise LaunchError(f"cannot read {path}: {exc}") from exc
    offset = int.from_bytes(header[0x3C:0x40], "little")
    if header[offset:offset + 4] != b"PE\0\0" or len(header) < offset + 6:
        raise LaunchError(f"{path} is not a Windows executable")
    machine = int.from_bytes(header[offset + 4:offset + 6], "little")
    if machine not in _MACHINES:
        raise LaunchError(f"{path} is built for machine type {machine:#x}, not x64 or x86")
    return _MACHINES[machine]


def process_arch(pid: int) -> str:
    """The bit width ("x64" or "x86") of the process `pid`: a WOW64 process is x86."""
    api = kernel32()
    handle = api.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        code = ctypes.get_last_error()
        advice = ACCESS_DENIED_HINT if code == ERROR_ACCESS_DENIED else "check the PID; bwrapi.native.games() lists running games"
        raise LaunchError(f"cannot open process {pid} ({windows_error_text(code)}): {advice}")
    try:
        wow64 = wintypes.BOOL()
        if not api.IsWow64Process(handle, ctypes.byref(wow64)):
            raise LaunchError(f"cannot read the bit width of process {pid}: {windows_error_text(ctypes.get_last_error())}")
        return "x86" if wow64.value else "x64"
    finally:
        api.CloseHandle(handle)
