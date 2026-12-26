"""The exceptions of the bwrapi package; every one derives from `BwrapiError`."""

from __future__ import annotations

import ctypes

ERROR_ACCESS_DENIED = 5

ACCESS_DENIED_HINT = ("StarCraft and this program run at different privilege levels: "
                      "run both at the same level (both as administrator, or both not)")


class BwrapiError(Exception):
    """Base of the errors raised by the bwrapi package."""


class LaunchError(BwrapiError):
    """The bit width of a game executable or process could not be read: the file is no Windows executable for x64 or x86, or the process cannot be opened."""


class NativeLibraryError(BwrapiError):
    """`bwrapi.dll` cannot be loaded, or is not the ABI this package is built for."""


class NativeCallError(BwrapiError):
    """A `bwrapi.dll` call returned a failure status: `status` is the `STATUS_*` value and the message is `bwr_last_error` of that call."""

    def __init__(self, status: int, message: str) -> None:
        super().__init__(message)
        self.status = status


def windows_error_text(code: int) -> str:
    """The text `Windows error <code>: <system text>` for a Windows error code."""
    format_error = getattr(ctypes, "FormatError", None)
    text = format_error(code).strip() if format_error is not None else ""
    return f"Windows error {code}: {text}" if text else f"Windows error {code}"


class GameExitedError(NativeCallError):
    """The game process exited (`STATUS_GONE`): nothing on the session works again."""


class CallFailedError(NativeCallError):
    """The call was tried and failed for a reason outside the caller (`STATUS_FAILED`): a system error, a window or panel the game does not show yet, a menu screen that closed. The message names it; trying again may work once that changes."""


class OtherGameError(NativeCallError):
    """`Session.start_game` found another StarCraft running (`STATUS_OTHER_GAME`) and started nothing: a game started beside it would end at once. `core` is the library's sentence; the message adds the name of the way out of this caller, here `other_instances=True`."""

    def __init__(self, status: int, message: str) -> None:
        super().__init__(status, f"{message} (other_instances=True)")
        self.core = message


class UnsupportedError(NativeCallError):
    """This session, game or system cannot do it (`STATUS_UNSUPPORTED`), and calling again does not change that: a call that needs a native module inside the game, or a system other than Windows."""


class NoInGameDllError(NativeCallError):
    """The game runs no in-game DLL yet, or one of another build than this program (`STATUS_NO_DLL`): wait for `CAP_COMMANDS` in `Session.capabilities()`, or load it with `Session.attach`."""
