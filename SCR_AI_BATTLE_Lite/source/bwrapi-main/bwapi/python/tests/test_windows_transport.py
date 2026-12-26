
from __future__ import annotations

import ctypes
import os
import subprocess
import sys
import threading
import time

import pytest

from bwrapi_bwapi import gamedata
from bwrapi_bwapi.client import Client, WindowsTransport
from bwrapi_bwapi.type_ids import EventTypeId

PAGE_READWRITE = 0x04
FILE_MAP_WRITE_AND_READ = 0x0002 | 0x0004
PIPE_ACCESS_DUPLEX = 0x00000003
PIPE_TYPE_MESSAGE = 0x00000004
PIPE_READMODE_MESSAGE = 0x00000002

pytestmark = pytest.mark.skipif(sys.platform != "win32", reason="needs Win32 file mappings and named pipes")


def _kernel32():
    from ctypes import wintypes

    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileMappingW.restype = wintypes.HANDLE
    k.CreateFileMappingW.argtypes = (wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD,
                                     wintypes.DWORD, wintypes.LPCWSTR)
    k.MapViewOfFile.restype = ctypes.c_void_p
    k.MapViewOfFile.argtypes = (wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, ctypes.c_size_t)
    k.UnmapViewOfFile.argtypes = (ctypes.c_void_p,)
    k.CreateNamedPipeW.restype = wintypes.HANDLE
    k.CreateNamedPipeW.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD,
                                   wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p)
    k.ConnectNamedPipe.argtypes = (wintypes.HANDLE, ctypes.c_void_p)
    k.ReadFile.argtypes = (wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD),
                           ctypes.c_void_p)
    k.WriteFile.argtypes = (wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD),
                            ctypes.c_void_p)
    k.CloseHandle.argtypes = (wintypes.HANDLE,)
    k.DisconnectNamedPipe.argtypes = (wintypes.HANDLE,)
    return k, wintypes


def _open_server_side(k, wintypes, pid):
    size = ctypes.sizeof(gamedata.GameData)
    mapping = k.CreateFileMappingW(wintypes.HANDLE(-1), None, PAGE_READWRITE, 0, size, gamedata.game_data_name(pid))
    assert mapping, ctypes.get_last_error()
    view = k.MapViewOfFile(mapping, FILE_MAP_WRITE_AND_READ, 0, 0, size)
    data = gamedata.GameData.from_address(view)
    data.client_version = 10003
    pipe = k.CreateNamedPipeW(gamedata.pipe_name(pid), PIPE_ACCESS_DUPLEX,
                              PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096, 4096, 0, None)
    assert pipe != wintypes.HANDLE(-1).value, ctypes.get_last_error()
    return mapping, view, data, pipe


def _close_server_side(k, mapping, view, pipe):
    k.CloseHandle(pipe)
    k.UnmapViewOfFile(view)
    k.CloseHandle(mapping)


def test_client_connects_and_updates_over_the_win32_pipe():
    k, wintypes = _kernel32()
    pid = os.getpid()
    mapping, view, data, pipe = _open_server_side(k, wintypes, pid)
    data.frameCount = 17
    received: list[int] = []

    def server():
        code = ctypes.c_int32()
        done = wintypes.DWORD()
        k.ConnectNamedPipe(pipe, None)
        code.value = 2
        k.WriteFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        k.ReadFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        received.append(code.value)
        data.eventCount = 1
        data.events[0].type = EventTypeId.MENU_FRAME
        data.frameCount = 18
        code.value = 2
        k.WriteFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        k.ReadFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)  # returns when the client closes
        k.DisconnectNamedPipe(pipe)

    thread = threading.Thread(target=server)
    thread.start()
    client = Client()
    try:
        assert client.connect(pid)
        assert client.game.getFrameCount() == 17
        client.update()
        assert received == [1]
        assert client.game.getFrameCount() == 18
        assert [event.getType() for event in client.game.getEvents()] == [EventTypeId.MENU_FRAME]
    finally:
        client.disconnect()
        thread.join(5)
        _close_server_side(k, mapping, view, pipe)


def test_process_running_tells_live_from_exited_processes():
    transport = WindowsTransport()
    assert transport.process_running(os.getpid())
    child = subprocess.Popen([sys.executable, "-c", "pass"])
    child.wait()
    assert not transport.process_running(child.pid)


def test_cancelling_update_async_ends_a_frame_wait_the_server_never_answers():
    import asyncio

    k, wintypes = _kernel32()
    pid = os.getpid()
    mapping, view, _data, pipe = _open_server_side(k, wintypes, pid)
    release = threading.Event()

    def server():
        code = ctypes.c_int32(2)
        done = wintypes.DWORD()
        k.ConnectNamedPipe(pipe, None)
        k.WriteFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        k.ReadFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        release.wait(5)
        k.DisconnectNamedPipe(pipe)

    async def cancel_the_wait():
        task = asyncio.ensure_future(client.update_async())
        await asyncio.sleep(0.3)
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task

    thread = threading.Thread(target=server)
    thread.start()
    client = Client()
    try:
        assert client.connect(pid)
        started = time.monotonic()
        asyncio.run(cancel_the_wait())
        assert time.monotonic() - started < 2
        assert not client.isConnected()
    finally:
        release.set()
        client.disconnect()
        thread.join(5)
        _close_server_side(k, mapping, view, pipe)


def test_ctrl_c_ends_a_frame_wait_the_server_never_answers():
    import _thread

    k, wintypes = _kernel32()
    pid = os.getpid()
    mapping, view, _data, pipe = _open_server_side(k, wintypes, pid)
    release = threading.Event()

    def server():
        code = ctypes.c_int32(2)
        done = wintypes.DWORD()
        k.ConnectNamedPipe(pipe, None)
        k.WriteFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        k.ReadFile(pipe, ctypes.byref(code), 4, ctypes.byref(done), None)
        release.wait(5)
        k.DisconnectNamedPipe(pipe)

    thread = threading.Thread(target=server)
    thread.start()
    client = Client()
    try:
        assert client.connect(pid)
        threading.Timer(0.3, _thread.interrupt_main).start()
        with pytest.raises(KeyboardInterrupt):
            client.update()
    finally:
        release.set()
        client.disconnect()
        thread.join(5)
        _close_server_side(k, mapping, view, pipe)
