"""Starts one match in two or three games without the lobby, as a matchmaking server would have each program do: the games get
the same players, map and seed, and their turns go through a relay that is already listening (`python relay_server.py 6500` is one). With --observer a third
game watches the match from observer slot 0.

    python abi_direct_match.py --game "<path to StarCraft.exe>" --relay 127.0.0.1:6500 --map "maps/(2)Boxer.scm" --seed 12345

The games run on this machine here; on several machines each program starts its own game and passes its own network id, and
the roster, map file and seed are the ones the server sent. The games keep running afterwards.
"""

import argparse
import threading
import time

from bwrapi import native

abi = native.abi
MatchPlayer = native.MatchPlayer

parser = argparse.ArgumentParser()
parser.add_argument("--game", required=True, help="StarCraft.exe of the x64 or the x86 game")
parser.add_argument("--relay", required=True, help="host:port of the relay")
parser.add_argument("--observer", action="store_true", help="add a third game that watches")
parser.add_argument("--map", required=True)
parser.add_argument("--seed", type=int, required=True)
args = parser.parse_args()

players = [
    MatchPlayer(abi.SLOT_HUMAN, slot=0, race=abi.RACE_TERRAN, network_id=0, name="first"),
    MatchPlayer(abi.SLOT_HUMAN, slot=1, race=abi.RACE_PROTOSS, network_id=1, name="second"),
]
if args.observer:
    players.append(MatchPlayer(abi.SLOT_OBSERVER, slot=0, network_id=8, name="watcher"))


def play(local, outcomes):
    relay = {"BWAPI_CONFIG_RELAY__SERVER": args.relay}
    pid = native.Session.start_game(args.game, environment=relay, other_instances=True)
    with native.Session.open_with_commands(pid, 120_000) as session:
        # CAP_RELAY: a relay is configured and the turn hooks stand; a match started before the game reaches it waits for it
        ready_by = time.monotonic() + 120
        while not (session.stage().flags & abi.STAGE_FLAG_IMAGES_READY and session.capabilities() & abi.CAP_RELAY):
            if time.monotonic() > ready_by:
                raise TimeoutError(f"game {pid} did not reach its menus with the relay")
            time.sleep(0.25)
        outcomes[local] = (pid, session.match_start(args.map, players, local, seed=args.seed, game="direct").wait(120_000))


outcomes = {}
games = [threading.Thread(target=play, args=(player.network_id, outcomes)) for player in players]
for game in games:
    game.start()
for game in games:
    game.join()
for local, (pid, outcome) in sorted(outcomes.items()):
    print(f"game {pid} (network id {local}): {'in the match' if outcome.state == abi.RESULT_OK else outcome.message}")
