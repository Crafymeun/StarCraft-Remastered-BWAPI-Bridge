from __future__ import annotations

import contextlib
import ctypes
import functools
import os
from ctypes import wintypes
from pathlib import Path
from typing import Iterator

PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
SEM_FAILCRITICALERRORS = 0x0001
SYNCHRONIZE = 0x00100000
PROCESS_TERMINATE = 0x0001
TH32CS_SNAPPROCESS = 0x2
INFINITE = 0xFFFFFFFF
WAIT_ABANDONED = 0x80
WAIT_TIMEOUT = 0x102
CSIDL_PERSONAL = 0x5
CSIDL_LOCAL_APPDATA = 0x1C


class ProcessEntry32W(ctypes.Structure):
    """The `PROCESSENTRY32W` of a process snapshot entry."""
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("cntUsage", wintypes.DWORD),
        ("th32ProcessID", wintypes.DWORD),
        ("th32DefaultHeapID", ctypes.POINTER(ctypes.c_ulong)),
        ("th32ModuleID", wintypes.DWORD),
        ("cntThreads", wintypes.DWORD),
        ("th32ParentProcessID", wintypes.DWORD),
        ("pcPriClassBase", ctypes.c_long),
        ("dwFlags", wintypes.DWORD),
        ("szExeFile", wintypes.WCHAR * 260),
    ]


@functools.cache
def kernel32() -> ctypes.WinDLL:
    """`kernel32` with the prototypes of the functions this package calls."""
    library = ctypes.WinDLL("kernel32", use_last_error=True)
    handle, dword, boolean, pointer = wintypes.HANDLE, wintypes.DWORD, wintypes.BOOL, ctypes.POINTER
    for name, restype, argtypes in (
        ("OpenProcess", handle, [dword, boolean, dword]),
        ("CloseHandle", boolean, [handle]),
        ("IsWow64Process", boolean, [handle, pointer(boolean)]),
        ("WaitForSingleObject", dword, [handle, dword]),
        ("GetExitCodeProcess", boolean, [handle, pointer(dword)]),
        ("TerminateProcess", boolean, [handle, wintypes.UINT]),
        ("QueryFullProcessImageNameW", boolean, [handle, dword, wintypes.LPWSTR, pointer(dword)]),
        ("GetProcessTimes", boolean, [handle] + [pointer(wintypes.FILETIME)] * 4),
        ("SetThreadErrorMode", boolean, [dword, pointer(dword)]),
        ("CreateToolhelp32Snapshot", handle, [dword, dword]),
        ("Process32FirstW", boolean, [handle, pointer(ProcessEntry32W)]),
        ("Process32NextW", boolean, [handle, pointer(ProcessEntry32W)]),
        ("CreateMutexW", handle, [ctypes.c_void_p, boolean, wintypes.LPCWSTR]),
        ("ReleaseMutex", boolean, [handle]),
        ("GetPrivateProfileStringW", dword, [wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPWSTR,
                                             dword, wintypes.LPCWSTR]),
    ):
        function = getattr(library, name)
        function.restype = restype
        function.argtypes = argtypes
    return library


def special_folder(csidl: int) -> Path | None:
    """A shell folder by CSIDL, following a folder the user moved; None when unknown."""
    buffer = ctypes.create_unicode_buffer(260)
    if ctypes.windll.shell32.SHGetFolderPathW(None, csidl, None, 0, buffer) != 0:
        return None
    return Path(buffer.value)


@contextlib.contextmanager
def no_error_dialogs() -> Iterator[None]:
    """Makes the system report a failure to this thread instead of showing a dialog and waiting for someone to close it (a DLL that is not a valid image, for one)."""
    if os.name != "nt":
        yield
        return
    library = kernel32()
    previous = wintypes.DWORD()
    library.SetThreadErrorMode(SEM_FAILCRITICALERRORS, ctypes.byref(previous))
    try:
        yield
    finally:
        library.SetThreadErrorMode(previous.value, None)


@contextlib.contextmanager
def named_mutex(name: str) -> Iterator[None]:
    """Holds the system-wide mutex `name`; the system hands it on when its owner dies without releasing it."""
    library = kernel32()
    handle = library.CreateMutexW(None, False, name)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if library.WaitForSingleObject(handle, INFINITE) not in (0, WAIT_ABANDONED):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            yield
        finally:
            library.ReleaseMutex(handle)
    finally:
        library.CloseHandle(handle)
