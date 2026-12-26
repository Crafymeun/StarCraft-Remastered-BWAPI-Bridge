"""Prints the local player's units once: python abi_read_units.py <game pid>"""

import sys

from bwrapi import native

abi = native.abi

if len(sys.argv) != 2:
    sys.exit("usage: python abi_read_units.py <PID>")
with native.Session.open(int(sys.argv[1])) as session:
    session.subscribe(abi.SOURCE_UNITS)
    session.step(1000)  # waits for the frame that carries the subscribed table
    lease = session.acquire()
    if lease is None:
        sys.exit("no match is running")
    with lease as frame:
        units = frame.units
        if units is None:
            sys.exit(f"frame {frame.game_frame} carries no units")
        print(f"frame {frame.game_frame}: {units.rows} units")
        ids, types, owners, xs, ys = (native.column(units, name) for name in ("id", "unit_type", "owner", "x", "y"))
        for row in range(units.rows):
            if owners[row] == frame.local_player:
                print(f"  {ids[row]} type {types[row]} at {xs[row]},{ys[row]}")
