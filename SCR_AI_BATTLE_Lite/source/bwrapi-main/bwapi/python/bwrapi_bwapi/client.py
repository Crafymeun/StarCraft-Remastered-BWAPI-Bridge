"""BWAPI 4.4 client: attaches to the shared memory and pipe of the in-game BWAPI server, following the official `BWAPIClient`.
When the server is gone `update()` disconnects without an error (`isConnected()` is False) and `connect()` can attach to the next game."""

from __future__ import annotations

import asyncio
import ctypes
import sys
import time
from ctypes import sizeof
from typing import TYPE_CHECKING, Callable, Protocol

from bwrapi.errors import ACCESS_DENIED_HINT, windows_error_text

from .errors import ServerConnectionError
from . import gamedata
from .gamedata import GameData, GameTable
from .profile import BWAPI_CLIENT_VERSION

if TYPE_CHECKING:
    from .game import Game

_UPDATE = 1
_READY = 2
_ERROR_FILE_NOT_FOUND = 2
_ERROR_OPERATION_ABORTED = 995
_ERROR_IO_INCOMPLETE = 996
_ERROR_IO_PENDING = 997
_WAIT_SLICE_MS = 100
_FILE_MAP_WRITE = 0x0002
_FILE_MAP_READ = 0x0004
_PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
_FILE_FLAG_OVERLAPPED = 0x40000000


class Pipe(Protocol):
    """The server's update pipe: the client writes `_UPDATE` and reads `_READY` once per frame."""

    def write_code(self, code: int) -> None:
        """Sends one 32-bit code to the server."""

    def read_code(self) -> int:
        """Waits for one 32-bit code from the server."""

    def cancel(self) -> None:
        """Ends a read or write another thread waits in, with an error."""

    def close(self) -> None:
        """Closes the pipe."""


class Transport(Protocol):
    """How a client reaches a server: the game table, a server's GameData and pipe, and whether a process runs."""

    def open_table(self) -> GameTable | None:
        """Maps the table of running servers, or returns None when no game created it."""

    def open_server(self, server_pid: int) -> tuple[GameData, Pipe]:
        """Maps the GameData of the server in process `server_pid` and opens its pipe; raises `OSError` when it cannot."""

    def process_running(self, pid: int) -> bool:
        """Whether process `pid` still runs."""

    def close(self) -> None:
        """Releases the game table mapping."""


class Client:
    """A BWAPI client with the official connect/update protocol; one server at a time."""

    def __init__(self, transport: Transport | None = None) -> None:
        self._transport = transport
        self._pipe: Pipe | None = None
        self.game: Game | None = None
        self.server_pid: int | None = None
        self.last_error: OSError | None = None
        """Why the last failed `connect()` could not reach a server, when the system said (None: no server was found)."""

    def isConnected(self) -> bool:
        """Whether this client holds a server's pipe."""
        return self._pipe is not None

    def connect(self, server_pid: int | None = None) -> bool:
        """Attaches to one server; True on success. A server of another client version is reported on stderr and left after 2 seconds (returns False)."""
        if self._pipe is not None:
            return True
        self.last_error = None
        transport = self._transport or _default_transport()
        self._transport = transport
        try:
            if server_pid is None:
                server_pid = select_server(transport.open_table(), transport.process_running)
                if server_pid is None:
                    transport.close()
                    return False
            data, pipe = transport.open_server(server_pid)
        except OSError as error:
            self.last_error = error
            transport.close()
            return False
        if data.client_version != BWAPI_CLIENT_VERSION:
            pipe.close()
            transport.close()
            print(f"Error: Client and Server are not compatible! Client version: {BWAPI_CLIENT_VERSION}, "
                  f"server version: {data.client_version}", file=sys.stderr)
            time.sleep(2.0)
            return False
        from .game import Game
        from .global_game import _set_current_game

        self._pipe, self.server_pid = pipe, server_pid
        self.game = Game(data)
        _set_current_game(self.game, owner=self)
        try:
            self._wait_ready()
        except OSError as error:
            self.disconnect()
            self.last_error = error
            return False
        return True

    def process_running(self, server_pid: int) -> bool:
        """Whether the process of a server still runs."""
        transport = self._transport or _default_transport()
        self._transport = transport
        return transport.process_running(server_pid)

    def disconnect(self) -> None:
        """Drops the server's pipe and mappings and retires the `Game`; safe to call when not connected."""
        from .global_game import _reset_current_game

        if self._pipe is not None:
            self._pipe.close()
        if self._transport is not None:
            self._transport.close()
        if self.game is not None:
            self.game._retire()
        _reset_current_game(self)
        self._pipe = None
        self.game = None
        self.server_pid = None

    def update(self) -> None:
        """Hands this frame's commands and drawing to the server and receives the next frame; a gone server disconnects without raising."""
        if self._exchange():
            self.game._on_update()

    async def update_async(self) -> None:
        """Like `update()`, but leaves the event loop free while the server runs the frame.

        No other coroutine may touch `Game` values until it returns: the server rewrites GameData meanwhile.
        When it is cancelled, the wait for the server is cancelled with it and the client disconnects."""
        pipe = self._pipe
        worker = asyncio.get_running_loop().run_in_executor(None, self._exchange)
        try:
            exchanged = await asyncio.shield(worker)
        except asyncio.CancelledError:
            if pipe is not None:
                pipe.cancel()
            await asyncio.wait([worker])
            raise
        if exchanged:
            self.game._on_update()

    def _exchange(self) -> bool:
        pipe = self._pipe
        if pipe is None:
            return False
        try:
            pipe.write_code(_UPDATE)
            self._wait_ready()
        except OSError:
            self.disconnect()
            return False
        return True

    def _wait_ready(self) -> None:
        pipe = self._pipe
        while pipe.read_code() != _READY:
            pass


def select_server(table: GameTable | None, process_running: Callable[[int], bool]) -> int | None:
    """Picks the row without a client whose keep-alive is oldest, skipping rows of gone processes."""
    if table is None:
        return None
    best, latest = None, 0
    for row in table.gameInstances:
        if row.serverProcessID == 0 or row.isConnected or not process_running(row.serverProcessID):
            continue
        # A kept keep-alive of 0 is replaced by the next row.
        if best is None or latest == 0 or row.lastKeepAliveTime < latest:
            best, latest = row, row.lastKeepAliveTime
    return None if best is None else int(best.serverProcessID)


def inject_server(process_id: int | None = None, *, mode: str = "sync",
                  on_status: Callable[[dict[str, object]], None] | None = None) -> int:
    """Puts the in-game BWAPI server shipped with this package into the running StarCraft `process_id` (None: the only running one) and returns its process id.
    `mode` is "sync" (the game waits for the client every frame, as in BWAPI) or "async". A game that already has a server keeps it.
    `on_status` receives the launcher's progress events. Raises `LaunchError` or `LauncherConfigError` when the server cannot be put in."""
    from .launcher.model import client_product
    from .launcher.process import run_product

    injected: list[int] = []

    def record(event: dict[str, object]) -> None:
        if event.get("phase") == "Injected":
            injected.append(int(event["pid"]))
        if on_status is not None:
            on_status(event)

    run_product(client_product(process_id=process_id, mode=mode), on_status=record)
    return injected[0]


def connect(server_pid: int | None = None, *, wait: float = 0.0, inject: bool = False, mode: str = "sync",
            transport: Transport | None = None,
            on_wait: Callable[[str], None] | None = None) -> Client:
    """Returns a `Client` connected to the in-game BWAPI server; without `server_pid` a free server is picked.
    With `inject` the server is first put into the running game (`server_pid`, else the only running StarCraft) as `inject_server` does, in `mode`.
    When none answers it retries every second for `wait` seconds (`math.inf` forever), then raises `ServerConnectionError`.
    `on_wait` is called once, before the first retry."""
    if inject:
        server_pid = inject_server(server_pid, mode=mode)
    client = Client(transport)
    deadline = time.monotonic() + wait
    waiting = False
    while not client.connect(server_pid):
        if time.monotonic() >= deadline:
            raise ServerConnectionError(_no_server_message(client._transport, server_pid, client.last_error))
        if not waiting and on_wait is not None:
            on_wait(_waiting_message(client._transport, server_pid, client.last_error))
        waiting = True
        time.sleep(1.0)
    return client


def _servers_with_client(transport: Transport, server_pid: int | None) -> str:
    try:
        table = transport.open_table()
        if table is None:
            return ""
        return ", ".join(str(row.serverProcessID) for row in table.gameInstances
                         if row.serverProcessID and row.isConnected and server_pid in (None, row.serverProcessID)
                         and transport.process_running(row.serverProcessID))
    except OSError:
        return ""
    finally:
        transport.close()


def _cause(error: OSError | None) -> str:
    """The system's reason a server could not be reached; empty when the server was simply not there."""
    if error is None or isinstance(error, FileNotFoundError):
        return ""
    code = getattr(error, "winerror", None)
    text = windows_error_text(code) if code else str(error)
    return f"{text}; {ACCESS_DENIED_HINT}" if isinstance(error, PermissionError) else text


def _no_server_message(transport: Transport, server_pid: int | None, error: OSError | None = None) -> str:
    if busy := _servers_with_client(transport, server_pid):
        return (f"the BWAPI server in process {busy} already has a client: stop that bot")
    if cause := _cause(error):
        where = "a BWAPI server" if server_pid is None else f"the BWAPI server in process {server_pid}"
        return f"cannot connect to {where}: {cause}"
    if server_pid is not None:
        return (f"no BWAPI server found in process {server_pid}: check the PID "
                "(python -m bwrapi_bwapi.launcher doctor lists running games) and inject the server "
                "(python -m bwrapi_bwapi.run <bot.py> --inject)")
    return ("no BWAPI server found: start StarCraft, and inject the server if it is not in the game yet "
            "(python -m bwrapi_bwapi.run <bot.py> --inject)")


def _waiting_message(transport: Transport, server_pid: int | None, error: OSError | None = None) -> str:
    if busy := _servers_with_client(transport, server_pid):
        return (f"waiting for a free BWAPI server: process {busy} already has a client "
                "(stop that bot)")
    message = ("waiting for the BWAPI server in a running game" if server_pid is None
               else f"connecting to the BWAPI server in process {server_pid}: it does not answer yet, trying every second")
    return f"{message} (cannot connect yet: {cause})" if (cause := _cause(error)) else message


def _default_transport() -> Transport:
    if sys.platform != "win32":
        raise ServerConnectionError("connecting to a BWAPI server works only on Windows")
    return WindowsTransport()


class WindowsTransport:
    """The `Transport` over the Windows shared memory and named pipe the in-game server creates."""

    def __init__(self) -> None:
        from ctypes import wintypes

        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        self._k = kernel32
        kernel32.OpenFileMappingW.restype = wintypes.HANDLE
        kernel32.OpenFileMappingW.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.LPCWSTR)
        kernel32.MapViewOfFile.restype = ctypes.c_void_p
        kernel32.MapViewOfFile.argtypes = (wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD,
                                           wintypes.DWORD, ctypes.c_size_t)
        kernel32.UnmapViewOfFile.argtypes = (ctypes.c_void_p,)
        kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
        kernel32.GetExitCodeProcess.argtypes = (wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD))
        kernel32.CreateFileW.restype = wintypes.HANDLE
        kernel32.CreateFileW.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                                         wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
        kernel32.CreateEventW.restype = wintypes.HANDLE
        kernel32.CreateEventW.argtypes = (ctypes.c_void_p, wintypes.BOOL, wintypes.BOOL, wintypes.LPCWSTR)
        kernel32.WaitForSingleObject.restype = wintypes.DWORD
        kernel32.WaitForSingleObject.argtypes = (wintypes.HANDLE, wintypes.DWORD)
        kernel32.GetOverlappedResult.argtypes = (wintypes.HANDLE, ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD),
                                                 wintypes.BOOL)
        kernel32.CancelIoEx.argtypes = (wintypes.HANDLE, ctypes.c_void_p)
        kernel32.ReadFile.argtypes = (wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD,
                                      ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p)
        kernel32.WriteFile.argtypes = (wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD,
                                       ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p)
        self._table: _MappedView | None = None
        self._dword = wintypes.DWORD

    def _map(self, name: str, size: int) -> _MappedView | None:
        file_map_all = _FILE_MAP_WRITE | _FILE_MAP_READ
        handle = self._k.OpenFileMappingW(file_map_all, False, name)
        if not handle:
            code = ctypes.get_last_error()
            if code == _ERROR_FILE_NOT_FOUND:
                return None
            raise ctypes.WinError(code)
        address = self._k.MapViewOfFile(handle, file_map_all, 0, 0, size)
        if not address:
            self._k.CloseHandle(handle)
            raise ctypes.WinError(ctypes.get_last_error())
        return _MappedView(self._k, handle, address)

    def open_table(self) -> GameTable | None:
        """Maps the table of running servers, or returns None when no game created it."""
        self._table = self._map(gamedata.GAME_TABLE_NAME, sizeof(GameTable))
        return None if self._table is None else GameTable.from_address(self._table.address)

    def process_running(self, pid: int) -> bool:
        """Whether process `pid` still runs."""
        still_active = 259
        handle = self._k.OpenProcess(_PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
        if not handle:
            return False
        try:
            code = self._dword()
            return bool(self._k.GetExitCodeProcess(handle, ctypes.byref(code))) and code.value == still_active
        finally:
            self._k.CloseHandle(handle)

    def open_server(self, server_pid: int) -> tuple[GameData, _WindowsPipe]:
        """Maps the GameData of the server in process `server_pid` and opens its pipe; raises `OSError` when it cannot."""
        generic_rw = 0x80000000 | 0x40000000
        open_existing = 3
        pipe = self._k.CreateFileW(gamedata.pipe_name(server_pid), generic_rw, 0, None, open_existing,
                                   _FILE_FLAG_OVERLAPPED, None)
        if pipe in (None, ctypes.c_void_p(-1).value):
            raise ctypes.WinError(ctypes.get_last_error())
        view = self._map(gamedata.game_data_name(server_pid), sizeof(GameData))
        if view is None:
            self._k.CloseHandle(pipe)
            raise ctypes.WinError(_ERROR_FILE_NOT_FOUND)
        data = GameData.from_address(view.address)
        # Unit, Player and Bullet handles keep views into this GameData; the mapping goes with the last of them.
        data._view = view
        return data, _WindowsPipe(self._k, pipe, self._dword)

    def close(self) -> None:
        """Releases the game table mapping."""
        self._table = None


class _MappedView:
    def __init__(self, kernel32, handle, address) -> None:
        self._k, self._handle, self.address = kernel32, handle, address

    def __del__(self) -> None:
        self._k.UnmapViewOfFile(self.address)
        self._k.CloseHandle(self._handle)


class _Overlapped(ctypes.Structure):
    _fields_ = [("Internal", ctypes.c_size_t), ("InternalHigh", ctypes.c_size_t), ("Offset", ctypes.c_uint32),
                ("OffsetHigh", ctypes.c_uint32), ("hEvent", ctypes.c_void_p)]


class _WindowsPipe:
    """The pipe handle is overlapped: a read or write that completes at once costs one call, and one that has to wait
    waits in slices of `_WAIT_SLICE_MS`, between which Python can raise KeyboardInterrupt."""

    def __init__(self, kernel32, handle, dword) -> None:
        self._k, self._handle = kernel32, handle
        self._buffer = ctypes.c_int32()
        self._done = dword()
        self._overlapped = _Overlapped()
        self._cancelled = False
        self._event = kernel32.CreateEventW(None, False, False, None)
        if not self._event:
            code = ctypes.get_last_error()
            kernel32.CloseHandle(handle)
            raise ctypes.WinError(code)
        self._overlapped.hEvent = self._event

    def write_code(self, code: int) -> None:
        self._buffer.value = code
        self._finish(self._k.WriteFile(self._handle, ctypes.byref(self._buffer), 4, None,
                                       ctypes.byref(self._overlapped)))

    def read_code(self) -> int:
        self._finish(self._k.ReadFile(self._handle, ctypes.byref(self._buffer), 4, None,
                                      ctypes.byref(self._overlapped)))
        return self._buffer.value

    def _finish(self, completed: int) -> None:
        if completed:
            return
        error = ctypes.get_last_error()
        if error != _ERROR_IO_PENDING:
            raise ctypes.WinError(error)
        try:
            while True:
                if self._cancelled:
                    raise ctypes.WinError(_ERROR_OPERATION_ABORTED)
                if self._k.WaitForSingleObject(self._event, _WAIT_SLICE_MS) == 0 and self._overlapped.Internal == 0:
                    return
                if self._k.GetOverlappedResult(self._handle, ctypes.byref(self._overlapped),
                                               ctypes.byref(self._done), False):
                    return
                error = ctypes.get_last_error()
                if error != _ERROR_IO_INCOMPLETE:
                    raise ctypes.WinError(error)
        except BaseException:
            self._k.CancelIoEx(self._handle, ctypes.byref(self._overlapped))
            self._k.GetOverlappedResult(self._handle, ctypes.byref(self._overlapped), ctypes.byref(self._done), True)
            raise

    def cancel(self) -> None:
        """Ends the read or write another thread waits in with an error; the pipe is not usable afterwards."""
        self._cancelled = True
        if self._handle:
            self._k.CancelIoEx(self._handle, None)

    def close(self) -> None:
        if self._handle:
            self._k.CloseHandle(self._handle)
            self._k.CloseHandle(self._event)
            self._handle = None


BWAPIClient = Client()
"""The client the official `BWAPIClient` global stands for; `connect()` makes its own."""
