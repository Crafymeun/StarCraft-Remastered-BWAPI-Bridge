from __future__ import annotations

import ctypes
import json
import os
import subprocess
import threading
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import BinaryIO, Callable

from ctypes import wintypes

from bwrapi._arch import executable_arch, process_arch
from bwrapi._win32 import (PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, SYNCHRONIZE, TH32CS_SNAPPROCESS,
                           WAIT_TIMEOUT, ProcessEntry32W, kernel32)
from bwrapi.errors import BwrapiError, CallFailedError, LaunchError, NativeCallError, NativeLibraryError, OtherGameError, windows_error_text

from . import csettings, ini, instances, preflight
from .model import ProductConfig, game_directory, log_files

SERVER_EXPORT = "bwrapi_bwapi_callwndproc"
OVERRIDE_FILE = "bwrapi_bwapi.ai"
LOADER_EXIT_GRACE_SECONDS = 6.0
GAME_WINDOW_TIMEOUT_SECONDS = 60.0
INVALID_HANDLE_VALUE = wintypes.HANDLE(-1).value
WAIT_SLICE_MS = 200
TERMINATE_WAIT_MS = 5000


class RunLog:
    """Appends the launcher's progress events, one JSON object per line, to the run log file (no file when the path is None)."""
    def __init__(self, path: Path | None):
        self._stream = None
        if path is not None:
            try:
                path.parent.mkdir(parents=True, exist_ok=True)
                self._stream = path.open("a", encoding="utf-8", newline="\n")
            except OSError as exc:
                raise LaunchError(f"cannot open the run log {path}: {exc}") from exc

    def emit(self, phase: str, *, pid: int | None = None, reason: str = "", **extra: object) -> dict[str, object]:
        """Writes one event (`phase`, `pid`, `reason` and the extra fields, with a UTC time) and returns it."""
        event: dict[str, object] = {
            "timestamp_utc": datetime.now(timezone.utc).isoformat(),
            "phase": phase,
            "pid": pid,
            "reason": reason,
        }
        event.update(extra)
        if self._stream is not None:
            self._stream.write(json.dumps(event, ensure_ascii=False, separators=(",", ":")) + "\n")
            self._stream.flush()
        return event

    def close(self) -> None:
        """Closes the log file."""
        if self._stream is not None:
            self._stream.close()
            self._stream = None

    def __enter__(self) -> "RunLog":
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()


def run_product(
    product: ProductConfig,
    *,
    log_path: Path | None = None,
    game: Path | None = None,
    multi_instance: bool = False,
    on_status: Callable[[dict[str, object]], None] | None = None,
    echo_output: bool = False,
) -> int:
    """Puts the in-game BWAPI server into a game and runs the product's loader. Without `game` it attaches to a running
    StarCraft; with it, it starts that executable with `bwrapi.dll` loaded. `multi_instance` lets the new game start beside
    the games already running. `echo_output` shows the loader's output on this console unless the `console_*` keys of `bwapi.ini` are all FALSE.
    Returns the loader's exit code (the game's, for a product without a loader); raises `BwrapiError` when a step fails.
    Ctrl+C stops the loader and raises `KeyboardInterrupt` on."""

    result = preflight.inspect_product(product, modules=True)
    if result.failed("bundle"):
        raise preflight.PreflightError(result)
    if os.name != "nt":
        raise LaunchError("the launcher runs bots only on Windows")
    if log_path is None:
        log_path = (product.log_directory or product.directory) / f"{product.product_id}.run.jsonl"
    with RunLog(log_path) as log:
        return _ProductRun(product, log, log_path, game, multi_instance, on_status, echo_output, result.failed("module")).run()


class _ProductRun:
    def __init__(self, product: ProductConfig, log: RunLog, log_path: Path, game: Path | None, multi_instance: bool,
                 on_status: Callable[[dict[str, object]], None] | None, echo_output: bool,
                 module_problems: tuple[dict[str, object], ...]) -> None:
        self.product, self.log, self.log_path, self.game = product, log, log_path, game
        self.multi_instance, self.on_status, self.echo_output = multi_instance, on_status, echo_output
        self.module_problems = module_problems
        self.pid: int | None = None
        self.game_process: _GameProcess | None = None
        self.loader: subprocess.Popen[bytes] | None = None
        self.loader_output: Path | None = None
        self.output_stream: BinaryIO | None = None
        self.in_game = False
        self.restore_settings: Callable[[], None] | None = None

    def emit(self, phase: str, **fields: object) -> None:
        event = self.log.emit(phase, **fields)
        if self.on_status is not None:
            self.on_status(event)

    def run(self) -> int:
        try:
            self.emit("Preflight", reason="files checked", product_id=self.product.product_id)
            for problem in self.module_problems:
                self.emit("Warning", **{key: value for key, value in problem.items() if key in ("reason", "exit_code")})
            self._start_or_attach_game()
            command = self._install_server()
            if command is None:
                return self._wait_without_loader()
            self._start_loader(command)
            return self._wait_for_loader()
        except KeyboardInterrupt:
            if self.loader is not None:
                self.emit("Stopping", pid=self.loader.pid, reason="interrupted by the user")
                _terminate_tree(self.loader)
                self.emit("Exited", pid=self.loader.pid, reason="stopped", exit_code=130)
            raise
        except (OSError, ValueError, BwrapiError) as exc:
            if self.loader is not None:
                _terminate_tree(self.loader)
            self.emit("Failed", pid=self.pid, reason=str(exc))
            self._close_started_game()
            if isinstance(exc, BwrapiError):
                raise
            raise LaunchError(f"cannot run: {exc}") from exc
        except BaseException:
            if self.loader is not None:
                _terminate_tree(self.loader)
            self._close_started_game()
            raise
        finally:
            if self.output_stream is not None:
                self.output_stream.close()
            self._restore_game_settings()

    def _start_or_attach_game(self) -> None:
        if self.game is None:
            self.pid = self.product.process_id or _running_game()
            self.emit("Starting", pid=self.pid, reason="attaching to the running StarCraft")
            return
        game_settings = dict(self.product.game_settings)
        if ini.read(ini.config_path(self.game), "window", "windowed", "OFF").upper() == "ON":
            game_settings["WindowMode"] = 0
        self.restore_settings = csettings.override(game_settings)
        options = ["-launch"]
        if ini.read(ini.config_path(self.game), "starcraft", "sound", "ON").upper() == "OFF":
            options.append("nosound")
        self.pid = _start_game(self.game, " ".join(options), self.multi_instance)
        self.game_process = _GameProcess(self.pid)
        self.emit("Starting", pid=self.pid, game=str(self.game), reason="started StarCraft with bwrapi.dll loaded in it")

    def _install_server(self) -> tuple[str, ...] | None:
        """Writes the per-game files the in-game server reads, puts the server in and returns the loader command (None: no loader runs)."""
        product, pid = self.product, self.pid
        arch = process_arch(pid)
        state = game_directory(pid)
        state.mkdir(parents=True, exist_ok=True)
        self.in_game = product.runs_in_game(arch)
        command = None if self.in_game else product.loader_command(pid)
        (state / "bwrapi_bwapi.mode").write_text(product.mode, encoding="ascii")
        server_modules = product.server_modules(arch)
        if server_modules is not None:
            (state / OVERRIDE_FILE).write_bytes(server_modules.encode("utf-8"))
        if self.game is not None:
            _wait_for_hook(pid, GAME_WINDOW_TIMEOUT_SECONDS, self.game_process, self.multi_instance)
        _inject(product, pid, arch, GAME_WINDOW_TIMEOUT_SECONDS if self.game is not None else 0.0, self.game_process,
                self.multi_instance)
        self.emit("Injected", pid=pid, reason="in-game BWAPI server injected", mode=product.mode,
                  arch=arch, server=str(product.server(arch)), logs=[str(path) for path in log_files(pid)])
        return command

    def _wait_without_loader(self) -> int:
        code = self.game_process.wait() if self.game_process is not None else 0
        product = self.product
        reason = (f"the in-game server loads {product.module or product.tournament_module} at match start" if self.in_game
                  else "server ready; a BWAPI client connects to it directly")
        self.emit("Exited", pid=self.pid, reason=reason, exit_code=code)
        return code

    def _start_loader(self, command: tuple[str, ...]) -> None:
        output_path = self.log_path.with_name(f"{self.log_path.name}.{self.pid}.loader")
        self.loader_output = output_path
        self.output_stream = output_path.open("wb")
        self.loader = subprocess.Popen(
            list(command),
            cwd=self.product.directory,
            shell=False,
            creationflags=getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0),
            stdout=self.output_stream,
            stderr=subprocess.STDOUT,
        )
        self.emit("Running", pid=self.loader.pid, reason="loader started", game_pid=self.pid,
                  loader_output=str(output_path), directory=str(self.product.directory))

    def _wait_for_loader(self) -> int:
        echo = _Echo(self.loader_output) if self.echo_output and _console_wanted(self.game, self.pid) else None
        try:
            code = _wait_loader(self.loader, self.game_process)
        finally:
            if echo is not None:
                echo.stop()
        if code != 0:
            self.emit("Failed", pid=self.loader.pid, exit_code=code, loader_output=str(self.loader_output),
                      reason=preflight.loader_failure_text(code, _read_output(self.loader_output)))
        self.emit("Exited", pid=self.loader.pid, reason=f"exit_code={code}", exit_code=code)
        return code

    def _close_started_game(self) -> None:
        if self.game_process is not None and self.game_process.poll() is None:
            self.emit("Stopping", pid=self.pid, reason="closing the game the launcher started")
            self.game_process.terminate()

    def _restore_game_settings(self) -> None:
        if self.restore_settings is None:
            return
        try:
            if self.game_process is not None and self.game_process.poll() is None:
                self.emit("Stopping", pid=self.pid, reason="waiting for the game to exit to restore the StarCraft settings; "
                          "press Ctrl+C again to restore it now")
                self.game_process.wait()
        finally:
            self.restore_settings()


def _console_wanted(game: Path | None, pid: int | None) -> bool:
    executable = game or (instances.image_path(pid) if pid else None)
    return True if executable is None else ini.console_wanted(executable)


def _read_output(path: Path) -> str:
    try:
        return path.read_bytes().decode("utf-8", "replace")
    except OSError:
        return ""


class _Echo:
    def __init__(self, path: Path):
        self._path = path
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._follow, daemon=True)
        self._thread.start()

    def _follow(self) -> None:
        try:
            with self._path.open("r", encoding="utf-8", errors="replace") as stream:
                while True:
                    text = stream.readline()
                    if text:
                        print(text, end="", flush=True)
                    elif self._stop.is_set():
                        return
                    else:
                        time.sleep(0.1)
        except OSError:
            return

    def stop(self) -> None:
        self._stop.set()
        self._thread.join(timeout=2)


def _wait_loader(loader: subprocess.Popen[bytes], game: _GameProcess | None) -> int:
    """The loader's exit code. A loader that never connected is ended with a game the launcher started, which is not a failure (code 0)."""
    if game is None:
        while True:
            try:
                return loader.wait(WAIT_SLICE_MS / 1000)
            except subprocess.TimeoutExpired:
                pass
    grace = None
    while (code := loader.poll()) is None:
        if game.poll() is not None:
            grace = grace or time.monotonic() + LOADER_EXIT_GRACE_SECONDS
            if time.monotonic() >= grace:
                _terminate_tree(loader)
                loader.wait()
                return 0
        time.sleep(0.2)
    return code


def ini_game(game: Path | None, process_id: int | None) -> tuple[Path, int]:
    """The game executable `bwapi.ini` is read for, and its BWAPI instance number: the StarCraft processes running when the game's server opens, itself counted."""
    pids = _running_starcraft_pids()
    if game is not None:
        return game, len(pids) + 1
    pid = process_id or _running_game()
    executable = instances.image_path(pid)
    if executable is None:
        raise LaunchError(f"cannot read the executable of process {pid}: check the PID")
    return executable, len(pids)


class _GameProcess:
    def __init__(self, pid: int):
        self._kernel32 = kernel32()
        self._handle = self._kernel32.OpenProcess(
            SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, False, pid)
        if not self._handle:
            raise LaunchError(f"cannot open the game it started, process {pid} ({windows_error_text(ctypes.get_last_error())})")

    def _exit_code(self) -> int:
        code = wintypes.DWORD()
        self._kernel32.GetExitCodeProcess(self._handle, ctypes.byref(code))
        return int(code.value)

    def poll(self) -> int | None:
        if self._kernel32.WaitForSingleObject(self._handle, 0) == WAIT_TIMEOUT:
            return None
        return self._exit_code()

    # Python handles Ctrl+C only between waits, so the wait is cut into short ones.
    def wait(self) -> int:
        while self._kernel32.WaitForSingleObject(self._handle, WAIT_SLICE_MS) == WAIT_TIMEOUT:
            pass
        return self._exit_code()

    def terminate(self) -> None:
        self._kernel32.TerminateProcess(self._handle, 1)
        self._kernel32.WaitForSingleObject(self._handle, TERMINATE_WAIT_MS)

    def __del__(self) -> None:
        handle = getattr(self, "_handle", None)
        if handle:
            self._kernel32.CloseHandle(handle)


def _library() -> ctypes.CDLL:
    from bwrapi import native

    try:
        return native.load()
    except NativeLibraryError as exc:
        raise LaunchError(str(exc)) from exc


def _start_game(game: Path, arguments: str, other_instances: bool = False) -> int:
    from bwrapi import native

    library = _library()
    game = game.resolve()
    try:
        return native.Session.start_game(str(game), arguments, str(game.parent),
                                         str(native.dll_path(executable_arch(game)).resolve()),
                                         other_instances=other_instances, lib=library)
    except OtherGameError as exc:
        raise LaunchError(f"cannot start {game}: {exc.core} (--multi-instance, or --process-id to attach to that game instead of --game)") from exc
    except NativeCallError as exc:
        raise LaunchError(f"cannot start {game}: {exc}") from exc


def _wait_for_hook(pid: int, timeout: float, started: _GameProcess, multi_instance: bool) -> None:
    """Waits until the frame hook is installed, at the game window's first message."""
    from bwrapi import native

    def game_still_runs() -> None:
        if (code := started.poll()) is not None:
            raise LaunchError(_exited_early_message(pid, code, multi_instance))

    deadline = time.monotonic() + timeout
    mismatch_retry_until: float | None = None
    while True:
        remaining = max(deadline - time.monotonic(), 0.0)
        try:
            native.Session.open_with_commands(pid, round(remaining * 1000), _library(), between=game_still_runs).close()
            return
        except NativeCallError as exc:
            game_still_runs()
            # bwrapi 1.0.1's GameCommands/GamePublication other_build checks treat a just-created
            # zero-version block as another build. Retry briefly while the game finishes stamping it.
            if "different builds" in str(exc):
                now = time.monotonic()
                if mismatch_retry_until is None:
                    mismatch_retry_until = min(deadline, now + 1.0)
                if now < mismatch_retry_until:
                    time.sleep(0.05)
                    continue
            raise LaunchError(f"StarCraft process {pid}: {exc}") from exc
        except TimeoutError as exc:
            raise LaunchError(str(exc)) from exc


def _inject(product: ProductConfig, pid: int, arch: str, timeout: float,
            started: _GameProcess | None = None, multi_instance: bool = False) -> None:
    """Loads the `bwrapi.dll` of the bwrapi package into game `pid` unless it runs one, then the `arch` server through the
    package's `bwrapi-inject.exe` of that width, which finds the game's `bwrapi.dll` running; a game keeps its first server."""
    from bwrapi import native

    library = _library()
    deadline = time.monotonic() + timeout
    while True:
        try:
            native.inject(pid, native.dll_path(arch), None, library)
            break
        except NativeCallError as exc:
            if started is not None and (code := started.poll()) is not None:
                raise LaunchError(_exited_early_message(pid, code, multi_instance)) from exc
            if not isinstance(exc, CallFailedError) or time.monotonic() >= deadline:
                raise LaunchError(f"cannot inject the server into StarCraft process {pid}: {exc}") from exc
        time.sleep(0.5)
    while True:
        injected = subprocess.run([str(native.injector_path(arch)), str(pid), str(product.server(arch)), SERVER_EXPORT],
                                  capture_output=True, text=True, errors="replace",
                                  creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if injected.returncode == 0:
            return
        reason = injected.stderr.strip() or f"{native.injector_path(arch).name} exited with code {injected.returncode}"
        if started is not None and (code := started.poll()) is not None:
            raise LaunchError(_exited_early_message(pid, code, multi_instance)) from None
        # The injector's window message has a fixed 5 s timeout. A freshly started
        # StarCraft window may still be initializing longer than that; retry until
        # the launcher's overall game-window deadline instead of closing the game.
        if "game window did not answer" not in reason or time.monotonic() >= deadline:
            raise LaunchError(f"cannot inject the server into StarCraft process {pid}: {reason}")
        time.sleep(0.5)


def _exited_early_message(pid: int, code: int, multi_instance: bool) -> str:
    others = [other for other in _running_starcraft_pids() if other != pid]
    if others and multi_instance:
        return (f"StarCraft process {pid} exited (code {code}) before its window was up although --multi-instance let it start "
                f"beside process {', '.join(map(str, others))}: start this one again")
    if others:
        return (f"StarCraft process {pid} exited (code {code}) before its window was up: another StarCraft is "
                f"already running (process {', '.join(map(str, others))}) and the game starts only once; "
                "close it, attach to it with --process-id instead of --game, or pass --multi-instance")
    return (f"StarCraft process {pid} exited (code {code}) before its window was up: start the game by hand "
            "to see why it does not run")


def _running_game() -> int:
    pids = _running_starcraft_pids()
    if not pids:
        raise LaunchError("no StarCraft process is running: start the game first")
    if len(pids) != 1:
        raise LaunchError(
            f"{len(pids)} StarCraft processes are running ({', '.join(map(str, pids))}): "
            "choose one with --process-id"
        )
    return pids[0]


def running_games() -> list[dict[str, object]]:
    """The running StarCraft processes with their bit width, whether a BWAPI server is in them and whether a client is connected to it."""
    pids = _running_starcraft_pids()
    servers = _listed_servers() if pids else {}
    games: list[dict[str, object]] = []
    for pid in pids:
        try:
            arch: str | None = process_arch(pid)
        except LaunchError:
            arch = None
        games.append({"pid": pid, "arch": arch, "server_injected": pid in servers,
                      "client_connected": servers.get(pid, False), "logs": [str(path) for path in log_files(pid)]})
    return games


def _listed_servers() -> dict[int, bool]:
    from ..client import WindowsTransport

    transport = WindowsTransport()
    try:
        table = transport.open_table()
        if table is None:
            return {}
        return {int(row.serverProcessID): bool(row.isConnected)
                for row in table.gameInstances if row.serverProcessID}
    except OSError:
        return {}
    finally:
        transport.close()


def _running_starcraft_pids() -> list[int]:
    if os.name != "nt":
        return []
    api = kernel32()
    snapshot = api.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if snapshot is None or snapshot == INVALID_HANDLE_VALUE:
        raise LaunchError("cannot list the running processes")
    try:
        entry = ProcessEntry32W()
        entry.dwSize = ctypes.sizeof(ProcessEntry32W)
        pids: list[int] = []
        has_entry = api.Process32FirstW(snapshot, ctypes.byref(entry))
        while has_entry:
            if entry.szExeFile.casefold() == "starcraft.exe":
                pids.append(int(entry.th32ProcessID))
            has_entry = api.Process32NextW(snapshot, ctypes.byref(entry))
        return pids
    finally:
        api.CloseHandle(snapshot)


def _terminate_tree(process: subprocess.Popen[object]) -> None:
    if process.poll() is not None:
        return
    subprocess.run(
        ["taskkill", "/PID", str(process.pid), "/T", "/F"],
        check=False,
        shell=False,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
