"""Waits for the running match to end and prints its result: python abi_match_result.py <game pid>

The result stays readable after the match ends, in the frame the game published last: the program subscribes to the
tables it wants before the end, then reads that frame with `acquire_last`.

The game must run the in-game DLL (`Session.attach` puts it in).
"""

import sys
import time

from bwrapi import native

abi = native.abi
RESULTS = {1: "victory", 2: "defeat"}
UNDECIDED = "no result: the match was left or restarted before it was decided"

if len(sys.argv) != 2:
    sys.exit("usage: python abi_match_result.py <PID>")
with native.Session.attach(int(sys.argv[1])) as session:
    session.subscribe(abi.SOURCE_PLAYERS | abi.SOURCE_GAME)
    in_match = False
    while True:
        lease = session.acquire()
        if lease is not None:
            lease.release()
            in_match = True
            session.step(1000)
        elif in_match:
            break
        else:
            time.sleep(0.5)

    last = session.acquire_last()
    if last is None:
        sys.exit("the game published no finished match")
    with last:
        seconds = last.game_frame * 42 / 1000
        print(f"match {last.match_id} lasted {last.game_frame} frames ({seconds / 60:.1f} minutes at the fastest speed)")
        result = native.column(last.game, "local_result") if last.game is not None else None
        if result is not None:
            print("local player:", RESULTS.get(result[0], UNDECIDED))
        players = last.players
        if players is None:
            sys.exit("the last frame carries no players table")
        ids, victory = (native.column(players, name) for name in ("id", "victory"))
        for row in range(players.rows):
            print(f"player {ids[row]}: victory status {victory[row]}")
