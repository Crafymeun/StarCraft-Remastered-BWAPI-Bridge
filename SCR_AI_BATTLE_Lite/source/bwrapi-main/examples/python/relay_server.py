"""A relay for `[relay] server`: carries the turns of one network match at a time, and the rooms of the LAN tunnel.

    python relay_server.py 6500 [--host 0.0.0.0] [--grace 10] [--depth 2] [--room <key>]...

It speaks version 1 of the relay protocol of docs/BWAPI-INI.md ([relay], Frames) with the standard library alone. A match
is the set of slots its first game joins with; the relay waits for every slot of the set, then sends a step each time it
holds the turn of every slot still in the match. A slot whose connection ends is waited for --grace seconds and dropped
after them. --depth gives every game that depth at the start of each match. --room opens only the rooms named; without
it any key a game joins with becomes a room.

The relay checks nothing about who connects and keeps one match: a service that carries several puts one of these in
front of each match (a port for each) and adds its own way of telling its players from strangers.
"""

import argparse
import asyncio
import struct
import time
from datetime import datetime

VERSION = 1
SLOTS = 12
FRAME_LIMIT = 1 << 20
STEPS_KEPT = 4096
MEMBER_LIMIT = 255
NO_STEP = UNKNOWN = 0xFFFFFFFF
EVERY_SLOT = 0xFF
EVERY_MEMBER = 0xFFFF
ABSENT, IN, LEFT, DROPPED = range(4)
REFUSED_LEFT, REFUSED_NO_SESSION, REFUSED_NOT_KEPT, REFUSED_ROOM = 1, 2, 3, 4


def log(line):
    print(f"{datetime.now().isoformat(timespec='milliseconds')} {line}", flush=True)


def slots_of(mask):
    return [slot for slot in range(SLOTS) if mask >> slot & 1]


def names_slot(slot, mask):
    return 0 < mask < 1 << SLOTS and slot < SLOTS and mask >> slot & 1 == 1


class Connection:
    def __init__(self, writer):
        self.writer = writer
        self.slot = None
        self.room = None
        self.member = None
        self.tunnel = False
        self.measures = False

    def send(self, payload):
        if not self.writer.is_closing():
            self.writer.write(struct.pack("<I", len(payload)) + payload)

    def close(self):
        self.writer.close()


class Slot:
    def __init__(self):
        self.connection = None
        self.forget()

    def forget(self):
        """Back to a slot no match has seen; its connection stays, as a game keeps one from match to match."""
        self.state = ABSENT
        self.last_turn = None
        self.cut_at = None
        self.out_from = None
        self.measures = False
        self.late_us = UNKNOWN
        self.rtt_us = UNKNOWN


class Room:
    def __init__(self):
        self.members = {}
        self.next_member = 0


class Relay:
    def __init__(self, grace=10.0, depth=0, rooms=None):
        self.grace = grace
        self.depth = depth
        self.any_room = rooms is None
        self.rooms = {bytes(key): Room() for key in rooms or ()}
        self.connections = set()
        self.set = 0
        self.slots = [Slot() for _ in range(SLOTS)]
        self.turns = {}
        self.arrived = {}
        self.sent = []
        self.top = -1

    async def serve(self, host, port):
        server = await asyncio.start_server(self.connected, host, port)
        log(f"listening on {host}:{server.sockets[0].getsockname()[1]}")
        async with server:
            await self.keep_time()

    async def keep_time(self):
        """`K` twice a second on every connection, `N` once a second to the games that measure, and the grace."""
        half = 0
        while True:
            await asyncio.sleep(0.25)
            now = time.monotonic()
            for number, slot in enumerate(self.slots):
                if slot.state == IN and slot.cut_at is not None and now - slot.cut_at >= self.grace:
                    self.leaves(number, DROPPED)
            half += 1
            if half % 2 == 0:
                for connection in self.connections:
                    connection.send(b"K" + bytes([VERSION]))
            if half % 4 == 0:
                self.send_measurements()

    async def connected(self, reader, writer):
        connection = Connection(writer)
        self.connections.add(connection)
        try:
            while True:
                (size,) = struct.unpack("<I", await reader.readexactly(4))
                if size == 0 or size > FRAME_LIMIT or not self.frame(connection, await reader.readexactly(size)):
                    break
        except (asyncio.IncompleteReadError, OSError):
            pass
        finally:
            self.ended(connection)
            connection.close()

    def frame(self, connection, payload):
        """Takes one frame; False closes the connection."""
        kind, body = payload[:1], payload[1:]
        if kind == b"P" and len(body) == 12:
            connection.measures = True
            if connection.slot is not None:
                self.slots[connection.slot].measures = True
            connection.send(b"Q" + body)
            return True
        if kind == b"M" and len(body) == 4:
            slot = self.slots[connection.slot] if connection.slot is not None else None
            if slot is not None and slot.connection is connection:
                (slot.rtt_us,) = struct.unpack("<I", body)
            return True
        if kind == b"J" and len(body) >= 1 and len(body) == 1 + body[0]:
            return self.joins_room(connection, body[1:])
        if kind == b"U" and len(body) >= 8:
            to, from_port, to_port, length = struct.unpack_from("<HHHH", body)
            return len(body) == 8 + length and self.datagram(connection, to, from_port, to_port, body[8:])
        if connection.tunnel:
            return False
        if kind == b"H" and len(body) == 3:
            slot, mask = struct.unpack("<BH", body)
            return names_slot(slot, mask) and self.joins(connection, slot, mask)
        if kind == b"R" and len(body) == 7:
            slot, mask, last = struct.unpack("<BHI", body)
            return names_slot(slot, mask) and self.rejoins(connection, slot, mask, last)
        if kind == b"T" and len(body) >= 7:
            turn, slot, length = struct.unpack_from("<IBH", body)
            if len(body) != 7 + length or not names_slot(slot, self.set):
                return False
            self.takes_turn(connection, turn, body[7:])
            return True
        if kind == b"L" and len(body) == 5:
            if not names_slot(body[0], self.set):
                return False
            if self.holds(connection):
                self.leaves(connection.slot, LEFT)
            return True
        return False

    def holds(self, connection):
        """Whether the connection is the one of a slot that is in the match."""
        slot = self.slots[connection.slot] if connection.slot is not None else None
        return slot is not None and slot.connection is connection and slot.state == IN

    def begins_match(self, number, mask):
        slot = self.slots[number]
        if slot.state in (LEFT, DROPPED) or (slot.state == IN and (slot.last_turn is not None or mask != self.set)):
            return True
        return not any(self.slots[other].state == IN for other in slots_of(self.set))

    def joins(self, connection, number, mask):
        if self.begins_match(number, mask):
            self.set = mask
            for slot in self.slots:
                slot.forget()
            self.turns, self.arrived, self.sent, self.top = {}, {}, [], -1
            if self.depth:
                self.sent.append(("B", 0, b"B" + struct.pack("<BIB", EVERY_SLOT, 0, self.depth)))
            log(f"match of slots {slots_of(mask)}")
        elif mask != self.set:
            return self.refuses(connection, REFUSED_NO_SESSION, number)
        self.binds(connection, number)
        slot = self.slots[number]
        slot.state, slot.cut_at, slot.measures = IN, None, connection.measures
        for kind, _, payload in self.sent:
            if kind == "B":
                connection.send(payload)
        log(f"slot {number} joined")
        return True

    def rejoins(self, connection, number, mask, last):
        slot = self.slots[number]
        last = -1 if last == NO_STEP else last
        if mask != self.set or slot.state == ABSENT:
            return self.refuses(connection, REFUSED_NO_SESSION, number)
        if slot.state in (LEFT, DROPPED):
            return self.refuses(connection, REFUSED_LEFT, number)
        if self.top >= 0 and last < self.top - STEPS_KEPT:
            return self.refuses(connection, REFUSED_NOT_KEPT, number)
        self.binds(connection, number)
        slot.cut_at = None
        slot.measures = connection.measures = connection.measures or slot.measures
        connection.send(b"A")
        again = [payload for kind, at, payload in self.sent if (at >= last and payload[1] in (EVERY_SLOT, number) if kind == "B" else at > last)]
        for payload in again:
            connection.send(payload)
        log(f"slot {number} is back after step {last}: {len(again)} frames again")
        return True

    def refuses(self, connection, code, number):
        log(f"slot {number} refused with E {code}")
        connection.send(b"E" + bytes([code]))
        return False

    def binds(self, connection, number):
        if connection.slot not in (None, number) and self.slots[connection.slot].connection is connection:
            self.slots[connection.slot].connection = None
        slot = self.slots[number]
        if slot.connection not in (None, connection):
            slot.connection.close()
        connection.slot, slot.connection = number, connection

    def takes_turn(self, connection, turn, data):
        if not self.holds(connection) or turn <= self.top:
            return
        number = connection.slot
        slot = self.slots[number]
        self.turns.setdefault(turn, {})[number] = data
        self.arrived.setdefault(turn, {}).setdefault(number, time.monotonic())
        slot.last_turn = turn if slot.last_turn is None else max(slot.last_turn, turn)
        self.steps()

    def leaves(self, number, state):
        """The slot is out from the step after its last turn: `D` goes out before any step that lacks it."""
        slot = self.slots[number]
        slot.state, slot.cut_at = state, None
        slot.out_from = 0 if slot.last_turn is None else slot.last_turn + 1
        payload = b"D" + struct.pack("<BBI", number, 1 if state == LEFT else 2, slot.out_from)
        self.keeps("D", slot.out_from, payload)
        for other in self.slots:
            if other is not slot and other.connection is not None:
                other.connection.send(payload)
        log(f"slot {number} {'left' if state == LEFT else 'was dropped'}, out from step {slot.out_from}")
        self.steps()

    def keeps(self, kind, at, payload):
        self.sent.append((kind, at, payload))
        if self.sent[0][1] < self.top - STEPS_KEPT:
            self.sent = [entry for entry in self.sent if entry[1] >= self.top - STEPS_KEPT]

    def steps(self):
        """Sends every step that is whole: the turn of each slot still in the match, once every slot of the set joined."""
        match = [(number, self.slots[number]) for number in slots_of(self.set)]
        while any(slot.state == IN for _, slot in match) and not any(slot.state == ABSENT for _, slot in match):
            step = self.top + 1
            turns = self.turns.get(step)
            if turns is None or any(slot.state == IN and number not in turns for number, slot in match):
                return
            payload = b""
            count = 0
            for number, slot in match:
                if number in turns and (slot.state == IN or (slot.out_from is not None and slot.out_from > step)):
                    payload += struct.pack("<BH", number, len(turns[number])) + turns[number]
                    count += 1
            payload = b"S" + struct.pack("<IB", step, count) + payload
            arrived = self.arrived.pop(step, {})
            for number, at in arrived.items():
                self.slots[number].late_us = int((at - min(arrived.values())) * 1e6)
            self.keeps("S", step, payload)
            self.top = step
            del self.turns[step]
            for slot in self.slots:
                if slot.connection is not None:
                    slot.connection.send(payload)

    def send_measurements(self):
        match = slots_of(self.set)
        payload = b"N" + bytes([len(match)])
        for number in match:
            slot = self.slots[number]
            payload += struct.pack("<BIIB", number, slot.late_us, slot.rtt_us, slot.state)
        for connection in self.connections:
            if connection.slot is not None and connection.measures:
                connection.send(payload)

    def joins_room(self, connection, key):
        if connection.tunnel or connection.slot is not None:
            return False
        room = self.rooms.setdefault(key, Room()) if self.any_room and key else self.rooms.get(key)
        if room is None or len(room.members) >= MEMBER_LIMIT:
            log(f"room {key!r} refused")
            connection.send(b"E" + bytes([REFUSED_ROOM]))
            return False
        others = sorted(room.members)
        connection.tunnel, connection.room, connection.member = True, room, room.next_member
        room.members[connection.member] = connection
        room.next_member += 1
        connection.send(b"W" + struct.pack(f"<HB{len(others)}H", connection.member, len(others), *others))
        log(f"room {key!r}: member {connection.member} joined {len(others)} others")
        return True

    def datagram(self, connection, to, from_port, to_port, data):
        if not connection.tunnel:
            return False
        members = connection.room.members
        targets = [member for member in members if member != connection.member] if to == EVERY_MEMBER else [to] if to in members and to != connection.member else []
        payload = b"U" + struct.pack("<HHHH", connection.member, from_port, to_port, len(data)) + data
        for member in targets:
            members[member].send(payload)
        return True

    def ended(self, connection):
        self.connections.discard(connection)
        if connection.room is not None:
            connection.room.members.pop(connection.member, None)
            log(f"member {connection.member} left its room")
        slot = self.slots[connection.slot] if connection.slot is not None else None
        if slot is not None and slot.connection is connection:
            slot.connection = None
            if slot.state == IN:
                slot.cut_at = time.monotonic()
                log(f"slot {connection.slot} lost its connection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("port", type=int, help="the TCP port to listen on, 0 for a free one")
    parser.add_argument("--host", default="127.0.0.1", help="the address to listen on; 0.0.0.0 for every interface")
    parser.add_argument("--grace", type=float, default=10.0, help="seconds a slot without a connection is waited for")
    parser.add_argument("--depth", type=int, default=0, choices=range(16), help="the depth every game gets, 0 for none")
    parser.add_argument("--room", action="append", help="a room key to open; without any, every key is a room")
    args = parser.parse_args()
    rooms = None if args.room is None else [key.encode() for key in args.room]
    try:
        asyncio.run(Relay(args.grace, args.depth, rooms).serve(args.host, args.port))
    except KeyboardInterrupt:
        pass
