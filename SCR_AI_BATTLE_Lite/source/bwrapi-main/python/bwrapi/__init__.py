"""BWRAPI Python package: the binding of the C ABI 1.0 of `bwrapi.dll` (`bwrapi.native`)."""

__version__ = "1.0.1"

__all__ = ["__version__", "BwrapiError", "native"]

from .errors import BwrapiError


def __getattr__(name: str):
    if name == "native":
        from importlib import import_module

        return import_module(f".{name}", __name__)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
