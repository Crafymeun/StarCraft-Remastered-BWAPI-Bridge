"""Starts a single player melee game through the C ABI lobby calls (a computer opponent in slot 1), prints the unit
count for a few frames and leaves the match.

Start a game and play it (the game keeps running afterwards):
    python abi_lobby.py --game "<path to StarCraft.exe>" --map "maps/(2)Boxer.scm"
Use a running game that sits in its menus instead:
    python abi_lobby.py --pid <game pid> --map "maps/(2)Boxer.scm"
"""

import argparse
import time

from bwrapi import native

abi = native.abi


def wait_until(condition, what, seconds):
    deadline = time.monotonic() + seconds
    while not condition():
        if time.monotonic() > deadline:
            raise TimeoutError(f"timed out waiting for {what}")
        time.sleep(0.25)


def finish(request, what, seconds=60):
    outcome = request.wait(seconds * 1000)
    if outcome.state != abi.RESULT_OK:
        raise RuntimeError(f"{what} failed: {outcome.message}")


def main():
    parser = argparse.ArgumentParser()
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--game", help="StarCraft.exe to start")
    source.add_argument("--pid", type=int, help="process id of a running game in its menus")
    parser.add_argument("--map", default="maps/(2)Boxer.scm")
    parser.add_argument("--opponent-race", type=int, default=abi.RACE_PROTOSS, help="BWAPI race number: 0 Zerg, 1 Terran, 2 Protoss, 6 Random")
    parser.add_argument("--frames", type=int, default=5)
    args = parser.parse_args()

    pid = native.Session.start_game(args.game) if args.game else args.pid
    with native.Session.open_with_commands(pid, 120_000, interval_ms=500) as session:
        wait_until(
            lambda: (stage := session.stage()).stage == abi.STAGE_MENU and stage.flags & abi.STAGE_FLAG_IMAGES_READY,
            "the main menu",
            120,
        )
        finish(session.lobby_create(abi.LOBBY_SINGLE_PLAYER, args.map, race=abi.RACE_TERRAN), "the lobby")
        finish(session.lobby_set_slot(1, abi.SLOT_COMPUTER, args.opponent_race), "the opponent slot")
        lobby = session.lobby_read()
        print("slot kinds:", list(lobby.kind), "races:", list(lobby.race))
        finish(session.lobby_start(), "the match start")

        session.subscribe(abi.SOURCE_UNITS)
        shown = 0
        while shown < args.frames:
            if not session.step(1000) or (lease := session.acquire()) is None:
                continue
            with lease as frame:
                print(f"game frame {frame.game_frame}: {frame.units.rows if frame.units else 0} units")
            shown += 1

        (command_id,) = session.submit(abi.command_leave())
        wait_until(lambda: session.result_poll(command_id).state != abi.RESULT_PENDING, "the leave command", 10)
        print("leave command ended with state", session.result_poll(command_id).state)


if __name__ == "__main__":
    main()
