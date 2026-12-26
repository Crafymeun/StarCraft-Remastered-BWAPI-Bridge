"""Prints how a relay match's turns travel and sets this game's depth: python abi_net_depth.py <game pid> [depth]

Every second the `Net` table gives the game's own row (the round trip to the relay, how long the game stood still waiting
for steps, how early the steps came, the depth in force and where it comes from), then a row for each other slot the relay
measures. With a depth the program first sends `SET_NET_DEPTH`: this game keeps its turns that many turns ahead from then on
(1 to 15; 0 gives the depth back to the relay and the game). The value is yours to choose, and BWRAPI picks none.

The game must run the in-game DLL (`Session.attach` puts it in); the program ends when the match does.
"""

import sys
import time

from bwrapi import native

abi = native.abi
LINKS = {0: "no relay", 1: "connected", 2: "reconnecting", 3: "lost"}
DEPTH_SOURCES = {0: "the game's latency setting", 1: "the relay", 2: "this program"}
STATES = {0: "absent", 1: "in", 2: "left", 3: "dropped"}
UNSIGNED, UNSIGNED_64, SIGNED = 0xFFFFFFFF, 0xFFFFFFFFFFFFFFFF, -0x80000000


def number(value, unknown=UNSIGNED):
    return "?" if value == unknown else str(value)


def ms(micros, unknown=UNSIGNED):
    return "?" if micros == unknown else f"{micros / 1000:.1f} ms"


def show(frame):
    net = frame.net
    if net is None:
        return
    names = ("slot", "local", "link", "depth", "depth_source", "in_flight", "stalls", "stall_us", "slack_us", "slack_min_us", "rtt_us", "late_us", "state")
    slot, local, link, depth, source, in_flight, stalls, stall_us, slack, slack_min, rtt, late, state = (native.column(net, name) for name in names)
    for row in range(net.rows):
        if local[row]:
            print(
                f"frame {frame.game_frame}: link {LINKS.get(link[row], '?')}, depth {number(depth[row])} turns from {DEPTH_SOURCES.get(source[row], '?')}, "
                f"{number(in_flight[row])} turns in flight, round trip {ms(rtt[row])}, "
                f"{number(stalls[row])} waits for a step ({ms(stall_us[row], UNSIGNED_64)} in all), "
                f"slack {ms(slack[row], SIGNED)} (least {ms(slack_min[row], SIGNED)})"
            )
        else:
            print(f"  slot {slot[row]}: {STATES.get(state[row], '?')}, round trip {ms(rtt[row])}, late {ms(late[row])}")


if len(sys.argv) not in (2, 3):
    sys.exit("usage: python abi_net_depth.py <PID> [depth]")
with native.Session.attach(int(sys.argv[1])) as session:
    session.subscribe(abi.SOURCE_NET)
    if len(sys.argv) > 2:
        (command,) = session.submit(abi.command_set_net_depth(int(sys.argv[2])))
        outcome = session.result_wait(command, 5000)
        if outcome.state != abi.RESULT_OK:
            sys.exit(f"SET_NET_DEPTH failed: {outcome.message or outcome.state}")
    try:
        while session.step(1000) or session.stage().stage == abi.STAGE_MATCH:
            lease = session.acquire()
            if lease is not None:
                with lease as frame:
                    show(frame)
            time.sleep(1)
    except KeyboardInterrupt:
        pass
