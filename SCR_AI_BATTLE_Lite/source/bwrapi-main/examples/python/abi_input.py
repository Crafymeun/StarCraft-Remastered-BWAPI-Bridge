"""Plays input into a running match as a player does and saves the game: python abi_input.py <game pid> <save name> <copy path>

It drags a selection box over the screen, makes the selection control group 1 with control+1, orders it with a right
click, saves the match as <save name> and copies the game's units.dat to <copy path>. The mouse calls and the
modifier need the in-game DLL in the game (`Session.attach` puts it in).
"""

import sys

from bwrapi import native

abi = native.abi


def finish(request, what):
    outcome = request.wait(30_000)
    if outcome.state != abi.RESULT_OK:
        sys.exit(f"{what} failed: {outcome.message}")


if len(sys.argv) != 4:
    sys.exit("usage: python abi_input.py <PID> <save name> <copy path>")
with native.Session.attach(int(sys.argv[1])) as session:
    # Points are game screen pixels: 480 tall, 640 wide at 4:3.
    session.mouse(160, 120, abi.MOUSE_MOVE)
    session.mouse(160, 120, abi.MOUSE_LEFT_DOWN)
    session.mouse(480, 300, abi.MOUSE_MOVE)
    session.mouse(480, 300, abi.MOUSE_LEFT_UP)

    session.key(ord("1"), abi.KEY_PRESS | abi.KEY_CONTROL)
    session.mouse(400, 200, abi.MOUSE_RIGHT_DOWN)
    session.mouse(400, 200, abi.MOUSE_RIGHT_UP)

    finish(session.game_save(sys.argv[2]), "the save")
    finish(session.file_copy("arr/units.dat", sys.argv[3]), "the copy")
