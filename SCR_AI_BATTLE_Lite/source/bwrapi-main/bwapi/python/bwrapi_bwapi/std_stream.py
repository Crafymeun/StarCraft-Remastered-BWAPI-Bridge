"""`<<` streams writing to `sys.stdout` and `sys.stderr`: bool as 0/1, float `.6g`, the control character of a `Text` color, `str()` otherwise."""
from __future__ import annotations

import sys

from .global_game import _format_value, endl, ends, flush


class _ConsoleStream:

    __slots__ = ("_channel", "_unitbuf")

    def __init__(self, channel: str, *, unitbuf: bool = False) -> None:
        self._channel = channel
        self._unitbuf = unitbuf

    def _write(self, text: str) -> None:
        target = getattr(sys, self._channel)
        target.write(text)
        if self._unitbuf:
            target.flush()

    def flush(self) -> None:
        getattr(sys, self._channel).flush()

    def __lshift__(self, value: object) -> _ConsoleStream:
        if value is endl or value is ends or value is flush:
            return value(self)
        self._write(_format_value(value))
        return self


cout = out = bwout = _ConsoleStream("stdout")
cerr = err = bwerr = _ConsoleStream("stderr", unitbuf=True)

__all__ = ["bwout", "bwerr", "out", "err", "cout", "cerr", "endl", "ends", "flush"]
