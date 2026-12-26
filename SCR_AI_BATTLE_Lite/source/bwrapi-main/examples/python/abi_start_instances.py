"""Starts several StarCraft games from one executable, each with its own bwapi.ini settings, and waits until each takes commands:
python abi_start_instances.py "<path to StarCraft.exe>" "<map>" [count]

Each game gets its settings through `BWAPI_CONFIG_<SECTION>__<KEY>` variables of its own environment, and `other_instances` lets the
next game start beside the ones that run.
"""

import sys

from bwrapi import native

abi = native.abi

if len(sys.argv) not in (3, 4):
    sys.exit('usage: python abi_start_instances.py "<path to StarCraft.exe>" "<map>" [count]')
executable, map_path = sys.argv[1], sys.argv[2]
count = int(sys.argv[3]) if len(sys.argv) > 3 else 2

for number in range(1, count + 1):
    pid = native.Session.start_game(
        executable,
        environment={"BWAPI_CONFIG_AUTO_MENU__AUTO_MENU": "SINGLE_PLAYER", "BWAPI_CONFIG_AUTO_MENU__MAP": map_path},
        other_instances=True)
    with native.Session.open_with_commands(pid, 120_000) as session:
        session.config_apply().wait(30_000)
        print(f"game {number}: process {pid}, takes commands, stage {session.stage().stage}")
