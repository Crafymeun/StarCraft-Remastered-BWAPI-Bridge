"""Watches a match without a bot class: puts the BWAPI server into the running StarCraft, connects, and every 5 seconds of game time
prints each player's unit count. Stop with Ctrl+C: python observe.py [game pid]"""

import sys

from bwrapi_bwapi import connect

FRAMES_PER_REPORT = 120

pid = int(sys.argv[1]) if len(sys.argv) > 1 else None
client = connect(pid, inject=True, wait=30)
try:
    while client.isConnected():
        client.update()
        game = client.game
        if game is not None and game.isInGame() and game.getFrameCount() % FRAMES_PER_REPORT == 0:
            counts = ", ".join(f"{player.getName()}: {player.allUnitCount()}" for player in game.getPlayers() if not player.isNeutral())
            print(f"frame {game.getFrameCount()}: {counts}", flush=True)
except KeyboardInterrupt:
    pass
finally:
    client.disconnect()
