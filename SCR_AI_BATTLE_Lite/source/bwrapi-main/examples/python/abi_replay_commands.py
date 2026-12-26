"""Prints the commands of the running match or replay as the game records them: python abi_replay_commands.py <game pid>

Each line is the game frame, the player's storm slot and the command as the replay file holds it (the id first).
"""

import struct
import sys
import time

from bwrapi import native
from bwrapi.errors import NativeCallError

abi = native.abi
ENTRY = struct.Struct("<IBB")  # game frame, storm slot, command length


def entries(data: bytes):
    position = 0
    while position < len(data):
        frame, slot, length = ENTRY.unpack_from(data, position)
        position += ENTRY.size
        yield frame, slot, data[position : position + length]
        position += length


if len(sys.argv) != 2:
    sys.exit("usage: python abi_replay_commands.py <PID>")
with native.Session.open(int(sys.argv[1])) as session:
    offset = 0
    try:
        while True:
            try:
                data, offset = session.replay_commands(offset)  # a new match gives no bytes and offset 0: its stream is read from its start
            except NativeCallError as error:
                if error.status not in (abi.STATUS_NOT_IN_GAME, abi.STATUS_TIMEOUT):
                    raise
                data = b""
            for frame, slot, command in entries(data):
                print(f"frame {frame} slot {slot} id {command[0]:#04x} {command.hex()}")
            if not data:
                time.sleep(0.1)
    except KeyboardInterrupt:
        pass
