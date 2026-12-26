"""The exceptions of the bwrapi_bwapi package; both derive from `bwrapi.errors.BwrapiError`."""

from __future__ import annotations

from bwrapi.errors import BwrapiError


class ServerConnectionError(BwrapiError, ConnectionError):
    """`connect()` found no BWAPI server within its `wait`, or cannot reach one."""


class LauncherConfigError(BwrapiError, ValueError):
    """The product list, a product's files or the launcher's arguments are wrong."""
