import pytest

import bwrapi
from bwrapi import native
from bwrapi.errors import NativeLibraryError


def test_star_import_binds_every_name_in___all__():
    namespace: dict[str, object] = {}
    exec("from bwrapi import *", namespace)
    assert set(bwrapi.__all__) <= namespace.keys()


def _library(version: int):
    def abi_version():
        return version

    return type("Library", (), {"bwr_abi_version": staticmethod(abi_version)})()


def test_load_names_an_abi_major_that_differs_from_the_binding(monkeypatch):
    monkeypatch.setattr(native.sys, "platform", "win32")
    monkeypatch.setattr(native.ctypes, "CDLL", lambda _path: _library((native.abi.ABI_MAJOR + 1) << 16 | 3))
    with pytest.raises(NativeLibraryError, match=rf"C ABI {native.abi.ABI_MAJOR + 1}\.3 .* built for C ABI {native.abi.ABI_MAJOR}\.x"):
        native.load("bwrapi.dll")


def test_load_asks_for_64_bit_python(monkeypatch):
    monkeypatch.setattr(native.sys, "platform", "win32")
    monkeypatch.setattr(native, "PYTHON_IS_64BIT", False)
    with pytest.raises(NativeLibraryError, match="needs 64-bit Python: this Python is 32-bit"):
        native.load("bwrapi.dll")


def test_load_says_it_works_only_on_windows(monkeypatch):
    monkeypatch.setattr(native.sys, "platform", "linux")
    with pytest.raises(NativeLibraryError, match="works only on Windows"):
        native.load()


def test_a_source_checkout_without_a_package_loads_the_dll_the_build_left_beside_the_server(monkeypatch, tmp_path):
    (tmp_path / "bwrapi.dll").write_bytes(b"")
    monkeypatch.setattr(native, "checkout_abi_directory", lambda arch: tmp_path)
    assert native.dll_path("x86") == tmp_path / "bwrapi.dll"
    monkeypatch.setattr(native, "checkout_abi_directory", lambda arch: tmp_path / "other")
    assert native.dll_path("x86").parts[-3:] == ("bin", "x86", "bwrapi.dll")


def test_a_dll_of_the_other_bit_width_is_named_as_such(monkeypatch):
    class BadImage(OSError):
        winerror = 193

    def refuse(_path):
        raise BadImage("%1 is not a valid Win32 application")

    monkeypatch.setattr(native.sys, "platform", "win32")
    monkeypatch.setattr(native.ctypes, "CDLL", refuse)
    with pytest.raises(NativeLibraryError, match="cannot load bwrapi.dll: .*: it must be an x64 DLL like this 64-bit Python"):
        native.load("bwrapi.dll")
