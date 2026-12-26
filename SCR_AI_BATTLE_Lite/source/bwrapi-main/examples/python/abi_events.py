"""Marks the units of the local player that were attacked, from the game's event queue: python abi_events.py <game pid> [seconds]

It follows the events "unit under attack" and "unit destroyed" and, for a second after an attack, draws a red ring
that stays on the attacked unit (the shape is placed on the unit by the game, so it follows the unit between the
lists this program sends). It runs for <seconds> (default 60), once per screen update of the game. The game must run
the in-game DLL of this build with `CAP_EVENTS` and `CAP_SCREEN_PARTS` (`Session.attach` puts it in).
"""

import sys
import time

from bwrapi import native
from bwrapi.errors import GameExitedError

abi = native.abi

RING_SECONDS = 1.0


def ring(unit):
    return abi.Shape(kind=abi.SHAPE_CIRCLE, solid=0, color=0xFF3C3CF0, stroke=2, target=abi.TARGET_UNIT, target_id=unit,
                     target_box=abi.TARGET_BOX_PICTURE, layer=abi.LAYER_UNDER_UNIT, target_x=0.5, target_y=0.5,
                     extra1=24, extra2=24, key=1 + (unit & 0x7FFFFF), duration=200,
                     ease=abi.EASE_OUT, enter_scale=-100)


if len(sys.argv) not in (2, 3):
    sys.exit("usage: python abi_events.py <PID> [seconds]")
seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 60.0
marked = {}  # unit id -> the time its ring ends
with native.Session.attach(int(sys.argv[1])) as session:
    needed = abi.CAP_SCREEN | abi.CAP_SCREEN_PARTS | abi.CAP_EVENTS
    if session.capabilities() & needed != needed:
        sys.exit("the game runs no in-game DLL of this build that draws and tells events")
    session.subscribe(abi.SOURCE_PLAYERS)  # the frame's local_player
    session.events_subscribe(1 << abi.EVENT_UNDER_ATTACK | 1 << abi.EVENT_UNIT_DESTROY)
    session.step(1000)  # the frame with the subscribed table
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            if session.render_wait(200) is None:
                continue
        except GameExitedError:
            break
        lease = session.acquire()
        local = None
        if lease is not None:
            with lease:
                local = lease.local_player
        now = time.monotonic()
        events, _lost = session.events_poll()
        for event in events:
            if event.player != local:
                continue
            if event.kind == abi.EVENT_UNDER_ATTACK:
                marked[event.unit] = now + RING_SECONDS
            else:
                marked.pop(event.unit, None)
        marked = {unit: until for unit, until in marked.items() if until > now}
        session.draw([ring(unit) for unit in marked], resolution=abi.RESOLUTION_RENDER)
    session.draw()
    session.events_subscribe(0)
