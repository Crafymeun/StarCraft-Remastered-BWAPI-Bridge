"""Draws a panel on a running game's screen from outside it and counts the clicks inside it: python abi_panel.py <game pid> [seconds]

A translucent rounded panel with text in an installed font; the left clicks inside the panel go to this program and
not to the game. It runs for <seconds> (default 30), drawing once per screen update of the game. The game must run
the in-game DLL of this build (`Session.attach` puts it in).
"""

import sys
import time

from bwrapi import native
from bwrapi.errors import GameExitedError

abi = native.abi

FONT = 1
LEFT, TOP, RIGHT, BOTTOM = 40, 40, 400, 140  # render pixels: the pixels the game renders the screen in


def box(color, solid):
    return abi.Shape(kind=abi.SHAPE_BOX, coordinates=abi.COORDINATES_SCREEN, solid=solid, x1=LEFT, y1=TOP, x2=RIGHT, y2=BOTTOM,
                     color=color, radius=16, stroke=2)


def rgba(red, green, blue, alpha):
    return red | green << 8 | blue << 16 | alpha << 24


if len(sys.argv) not in (2, 3):
    sys.exit("usage: python abi_panel.py <PID> [seconds]")
seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 30.0
clicks = 0
with native.Session.attach(int(sys.argv[1])) as session:
    if not session.capabilities() & abi.CAP_SCREEN:
        sys.exit("the game runs no in-game DLL of this build that draws")
    session.font_set(FONT, abi.FONT_SOURCE_SYSTEM, "Segoe UI", 22.0, 600)  # font 0 is the game's own
    session.input_capture(rects=[(LEFT, TOP, RIGHT, BOTTOM)], resolution=abi.RESOLUTION_RENDER)  # these clicks do not reach the game
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            if session.render_wait(200) is None:  # a screen update of the game; None when none came
                continue
        except GameExitedError:
            break
        events, _lost = session.input_poll()
        clicks += sum(event.kind == abi.INPUT_MOUSE_DOWN and event.button == abi.BUTTON_LEFT for event in events)
        text = f"Outside panel\nClicks: {clicks}".encode()
        label = abi.Shape(kind=abi.SHAPE_TEXT, coordinates=abi.COORDINATES_SCREEN, x1=LEFT + 20, y1=TOP + 16,
                          color=rgba(255, 255, 255, 255), font=FONT, data_len=len(text), wrap_width=RIGHT - LEFT - 40)
        session.draw([box(rgba(10, 20, 40, 170), 1), box(rgba(120, 200, 255, 230), 0), label], text=text,
                     resolution=abi.RESOLUTION_RENDER)
    session.draw()  # the drawing and the capture also end when the session closes
print(f"{clicks} clicks in the panel")
