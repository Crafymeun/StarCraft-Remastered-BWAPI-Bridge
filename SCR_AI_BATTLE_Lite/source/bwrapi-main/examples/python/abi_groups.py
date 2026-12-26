"""Puts the local player's workers in group 1, recalls the group and moves the selection, as a player does with a
selection box, control+1, 1 and a right click: python abi_groups.py <game pid> <x> <y>"""

import sys

from bwrapi import native

abi = native.abi
GROUP = 1
WORKERS = (abi.UNIT_TYPE_TERRAN_SCV, abi.UNIT_TYPE_ZERG_DRONE, abi.UNIT_TYPE_PROTOSS_PROBE)


def results(session: native.Session, ids: list[int]) -> list[int]:
    return [session.result_wait(command_id).state for command_id in ids]


def group_members(session: native.Session, local_player: int) -> list[int]:
    lease = session.acquire()
    if lease is None:
        sys.exit("the match ended")
    with lease as frame:
        groups = frame.groups
        players, numbers, members = (native.column(groups, name) for name in ("player", "group", "unit"))
        return [members[row] for row in range(groups.rows) if players[row] == local_player and numbers[row] == GROUP]


if len(sys.argv) != 4:
    sys.exit("usage: python abi_groups.py <PID> <x> <y>")
with native.Session.open(int(sys.argv[1])) as session:
    session.subscribe(abi.SOURCE_UNITS | abi.SOURCE_GROUPS)
    session.step(1000)  # waits for the frame that carries the subscribed table
    lease = session.acquire()
    if lease is None:
        sys.exit("no match is running")
    with lease as frame:
        units = frame.units
        if units is None:
            sys.exit(f"frame {frame.game_frame} carries no units")
        ids, types, owners = (native.column(units, name) for name in ("id", "unit_type", "owner"))
        local_player = frame.local_player
        workers = [ids[row] for row in range(units.rows) if owners[row] == local_player and types[row] in WORKERS][:12]
    if not workers:
        sys.exit("the local player has no workers")

    print(results(session, session.submit([
        abi.command_select(workers),
        abi.command_group_set(GROUP),
    ])))
    # The group changes when the game runs the packet, the frame after; a recall before that shows the old group.
    for _ in range(48):
        if sorted(group_members(session, local_player)) == sorted(workers):
            break
        session.step(1000)
    else:
        sys.exit("the group did not change")

    # The order names no units, so it goes to the selection the recall made.
    print(results(session, session.submit([
        abi.command_group_select(GROUP),
        abi.command_move([], int(sys.argv[2]), int(sys.argv[3])),
    ])))
