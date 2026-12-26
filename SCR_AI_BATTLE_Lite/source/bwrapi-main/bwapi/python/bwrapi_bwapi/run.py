"""`python -m bwrapi_bwapi.run mybot.py`: run a Python AIModule against the in-game BWAPI server.
The bot file defines an `AIModule` subclass (`Bot`, or the only one in the file), created anew for each match.
`--inject` first puts the server shipped with this package into the running game."""

from __future__ import annotations

import argparse
import asyncio
import importlib.util
import math
import sys
from pathlib import Path

from bwrapi import __version__
from bwrapi.errors import BwrapiError

from ._console import make_output_safe
from .errors import ServerConnectionError
from .aimodule import AIModule
from .client import connect, inject_server
from .runner import BwapiModuleRunner


def load_module(path: Path, class_name: str | None = None) -> type[AIModule]:
    """Imports the bot file at `path` and returns its AIModule class (`class_name`, else `Bot`, else the file's only subclass).
    Its folder is on `sys.path`, as for `python bot.py`."""
    if not path.is_file():
        raise SystemExit(f"bot file not found: {path}")
    sys.path.insert(0, str(path.parent))
    spec = importlib.util.spec_from_file_location(f"_bwrapi_bot_{path.stem}", path)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot read the bot file: {path}")
    source = importlib.util.module_from_spec(spec)
    sys.modules[source.__name__] = source
    spec.loader.exec_module(source)
    if class_name is not None:
        bot = getattr(source, class_name, None)
        if not (isinstance(bot, type) and issubclass(bot, AIModule)):
            raise SystemExit(f"class {class_name} not found in {path}, or it is not an AIModule subclass")
        return bot
    candidates = [value for value in vars(source).values()
                  if isinstance(value, type) and issubclass(value, AIModule) and value is not AIModule
                  and value.__module__ == source.__name__]
    bot = getattr(source, "Bot", None) or (candidates[0] if len(candidates) == 1 else None)
    if isinstance(bot, type) and issubclass(bot, AIModule):
        return bot
    if candidates:
        names = ", ".join(value.__name__ for value in candidates)
        raise SystemExit(f"several AIModule subclasses in {path} ({names}): pick one with --class")
    raise SystemExit(f"no AIModule subclass found in {path}: define one (for example class Bot(AIModule))")


def _say(text: str) -> None:
    print(text, file=sys.stderr, flush=True)


def _positive_int(text: str) -> int:
    value = int(text)
    if value <= 0:
        raise argparse.ArgumentTypeError("must be a positive integer")
    return value


def _seconds(text: str) -> float:
    value = float(text)
    if not value >= 0:
        raise argparse.ArgumentTypeError("must not be negative")
    return value


def _inject(process_id: int | None, mode: str) -> int:
    def report(event: dict[str, object]) -> None:
        if event.get("phase") == "Injected":
            print(f"BWAPI server is in StarCraft pid={event.get('pid')} ({event.get('arch')}); "
                  f"logs: {', '.join(event.get('logs', ()))}", file=sys.stderr, flush=True)

    try:
        return inject_server(process_id, mode=mode, on_status=report)
    except BwrapiError as error:
        raise SystemExit(str(error)) from error


_EPILOG = """examples:
  %(prog)s mybot.py --inject      put the server into the running StarCraft, then run the bot
  %(prog)s mybot.py               the server is already in the game (waits for it)
  %(prog)s mybot.py --inject --mode async --process-id 1234
  %(prog)s mybot.py --asyncio --class MyBot
"""


def main(argv: list[str] | None = None) -> int:
    """Runs the `bwrapi-run` command line with `argv` and returns its exit code."""
    make_output_safe()
    parser = argparse.ArgumentParser(prog="python -m bwrapi_bwapi.run" if __name__ == "__main__" else "bwrapi-run",
                                     description="Run a Python AIModule against the in-game BWAPI server.",
                                     epilog=_EPILOG, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", action="version", version=f"bwrapi-bwapi {__version__}")
    parser.add_argument("bot", type=Path, help="Python file that defines an AIModule subclass")
    parser.add_argument("--class", dest="class_name",
                        help="bot class name (default: Bot, or the file's only AIModule subclass)")
    parser.add_argument("--process-id", type=_positive_int,
                        help="PID of the game (server) to connect to; default: picked from the BWAPI game table")
    parser.add_argument("--wait", type=_seconds, default=math.inf,
                        help="seconds to wait for a server (default: forever)")
    parser.add_argument("--inject", action="store_true",
                        help="inject the BWAPI server into the running game first (through the launcher)")
    parser.add_argument("--mode", choices=("sync", "async"),
                        help="server mode with --inject (default sync): sync makes the game wait for the bot, async does not")
    parser.add_argument("--asyncio", action="store_true", help="run the bot on an asyncio event loop")
    args = parser.parse_args(argv)

    new_module = load_module(args.bot.resolve(), args.class_name)
    server_pid = args.process_id
    if not args.inject and args.mode is not None:
        print(f"--mode {args.mode} is ignored without --inject: the server in the game keeps the mode it was injected with",
              file=sys.stderr, flush=True)
    hint = "" if args.inject else " (start StarCraft; pass --inject to put the server into it)"
    runner = None
    try:
        if args.inject:
            server_pid = _inject(args.process_id, args.mode or "sync")
        client = connect(server_pid, wait=args.wait,
                         on_wait=lambda message: print(message + hint, file=sys.stderr, flush=True))

        def start_bot() -> AIModule:
            _say(f"match on {client.game.mapName()} in StarCraft process {client.server_pid}: the bot runs")
            return new_module()

        runner = BwapiModuleRunner(client, start_bot, server_pid=server_pid)
        client.update()  # a server tells whether a match runs with its first frame, not when the client connects
        in_game = client.game is not None and client.game.isInGame()
        _say(f"connected to the BWAPI server in StarCraft process {client.server_pid}" + ("" if in_game else ": the bot starts when a match does"))
        runner.dispatch()
        if args.asyncio:
            asyncio.run(runner.run_async())
        else:
            runner.run()
    except ServerConnectionError as error:
        print(error, file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        pass
    finally:
        if runner is not None:
            runner.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
