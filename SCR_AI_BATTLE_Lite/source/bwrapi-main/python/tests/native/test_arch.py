from __future__ import annotations

import os

import pytest

from bwrapi._arch import NATIVE_ARCH, executable_arch, process_arch
from bwrapi.errors import LaunchError


def _pe_executable(path, machine):
    header = bytearray(0x100)
    header[0x3C:0x40] = (0x80).to_bytes(4, "little")
    header[0x80:0x84] = b"PE\0\0"
    header[0x84:0x86] = machine.to_bytes(2, "little")
    path.write_bytes(header)
    return path


def test_the_bit_width_of_an_executable_is_in_its_header(tmp_path):
    def executable(machine):
        return _pe_executable(tmp_path / f"{machine}.exe", machine)

    assert executable_arch(executable(0x8664)) == "x64"
    assert executable_arch(executable(0x14C)) == "x86"
    with pytest.raises(LaunchError, match="not x64 or x86"):
        executable_arch(executable(0xAA64))
    (tmp_path / "text.exe").write_bytes(b"not an executable")
    with pytest.raises(LaunchError, match="not a Windows executable"):
        executable_arch(tmp_path / "text.exe")


@pytest.mark.skipif(os.name != "nt", reason="process bit width is read on Windows")
def test_process_arch_reads_this_process_as_its_own_width():
    assert process_arch(os.getpid()) == NATIVE_ARCH
