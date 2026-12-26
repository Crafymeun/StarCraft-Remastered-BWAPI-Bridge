from __future__ import annotations

import argparse
import json
import sys
from dataclasses import replace
from pathlib import Path

from bwrapi import __version__
from bwrapi.errors import BwrapiError

from .._console import make_output_safe
from ..errors import LauncherConfigError
from . import csettings
from .model import ARCHES, client_product, load_products, product_from_ini, product_from_module
from .preflight import PreflightError, inspect_product
from .process import ini_game, run_product, running_games

SAMPLE_CONFIG = Path(__file__).resolve().parent / "products.sample.json"

_EPILOG = """commands:
  doctor [target]  check the files a bot needs, list running StarCraft processes
                   with the logs of each (no target: the server only; a
                   client program's .exe needs no check: the server files are checked)
  list             list the products of --config
  run [target]     put the in-game BWAPI server into StarCraft and start the bot; without a
                   target the bot is the one bwapi.ini names (its ai and tournament keys)
  restore          put back the StarCraft window setting after a launcher was killed
                   (the next run does it too)

examples:
  %(prog)s doctor
  %(prog)s doctor C:\\Bots\\bot.dll
  %(prog)s run C:\\Bots\\bot.dll --process-id 1234
  %(prog)s run --game "C:\\Program Files (x86)\\Battle.net\\StarCraft\\x86\\StarCraft.exe"
  %(prog)s run --game "C:\\...\\StarCraft.exe" --directory C:\\Bots\\MyBot
  %(prog)s --config products.json run my-bot
"""


def main(argv: list[str] | None = None) -> int:
    """Runs the `bwrapi-launcher` command line (`doctor`, `list`, `run`, `restore`) with `argv` and returns its exit code."""
    make_output_safe()
    parser = argparse.ArgumentParser(
        prog="python -m bwrapi_bwapi.launcher" if __name__ == "__main__" else "bwrapi-launcher",
        description="BWAPI 4.4 bot launcher for StarCraft: Remastered.",
        epilog=_EPILOG,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--version", action="version", version=f"bwrapi-bwapi {__version__}")
    parser.add_argument("command", choices=("doctor", "list", "run", "restore"), help="what to do (see commands below)")
    parser.add_argument("target", nargs="?", help="path of a BWAPI AI module DLL, or a product_id from --config")
    parser.add_argument("--config", type=Path,
                        help=f"product list JSON (sample: {SAMPLE_CONFIG.name} in the launcher package)")
    parser.add_argument("--json", dest="machine", action="store_true", help="print the result as JSON")
    parser.add_argument("--log", type=Path,
                        help="JSONL file for run status events (default: <product directory>/<product_id>.run.jsonl; the temp folder for a client product and for the product bwapi.ini names)")
    parser.add_argument("--process-id", type=int,
                        help="PID of the StarCraft process to use (default: the only one running)")
    parser.add_argument("--directory", type=Path,
                        help="the bot's working folder: the folder holding its bwapi-data (default: the game's folder for the "
                             "bot bwapi.ini names, else the product's directory, else the folder of the module DLL); "
                             "relative bwapi-data\\read and write paths are looked up there")
    parser.add_argument("--game", type=Path,
                        help="StarCraft.exe for run to start itself, with bwrapi.dll loaded as it starts")
    parser.add_argument("--multi-instance", action="store_true",
                        help="with --game: let this game start beside the StarCraft games already running")
    parser.add_argument("--debug", action="store_true",
                        help="without a target, take the module of the ai_dbg key of bwapi.ini instead of ai")
    parser.add_argument("--mode", choices=("sync", "async"),
                        help="server mode instead of the product's: sync makes the game wait for the bot, async does not")
    args = parser.parse_args(argv)
    if args.game is not None:
        args.game = args.game.resolve()

    command = args.command
    target = args.target
    client_program: Path | None = None

    try:
        if command != "run":
            for flag, value in (("--process-id", args.process_id), ("--game", args.game), ("--multi-instance", args.multi_instance or None),
                                ("--debug", args.debug or None), ("--log", args.log)):
                if value is not None:
                    raise LauncherConfigError(f"{flag} goes with run only: {command} does not use it")
        if command == "restore":
            return _restore(machine=args.machine)
        products = load_products(args.config)
        if command == "list":
            if args.config is None and not args.machine:
                print("No products: pass --config <products.json>.")
                print(f"A sample product list is at {SAMPLE_CONFIG}")
                return 0
            rows = []
            for item in products.values():
                rows.append({"product_id": item.product_id, "name": item.name, "entrypoint": item.entrypoint})
            _print(rows, machine=args.machine)
            return 0

        if args.process_id is not None and args.process_id <= 0:
            raise LauncherConfigError("--process-id must be a positive integer")
        if args.game is not None and args.process_id is not None:
            raise LauncherConfigError("--game starts a new game and --process-id attaches to a running one: use one")
        if args.multi_instance and args.game is None:
            raise LauncherConfigError("--multi-instance goes with --game")
        directory = None
        if args.directory is not None:
            directory = args.directory.resolve()
            if not directory.is_dir():
                raise LauncherConfigError(f"--directory {args.directory} is not a folder")
        if not target:
            if command == "run":
                executable, instance = ini_game(args.game, args.process_id)
                product = product_from_ini(executable, instance, debug=args.debug, directory=directory)
            elif command != "doctor":
                raise LauncherConfigError(f"{command} needs a target: a module DLL path or a product_id")
            else:
                product = client_product()
        else:
            product = products.get(target)
            if product is None:
                if Path(target).suffix.lower() != ".dll" and not Path(target).is_file():
                    raise LauncherConfigError(
                        f"no product named {target} and no such file (products come from --config <products.json>)")
                if command == "doctor" and Path(target).suffix.lower() == ".exe":
                    client_program = Path(target)
                    product = client_product()
                else:
                    product = product_from_module(Path(target))
        if args.process_id is not None:
            product = replace(product, process_id=args.process_id)
        if args.mode is not None:
            product = replace(product, mode=args.mode)
        if directory is not None:
            product = replace(product, directory=directory)
        if command == "doctor":
            result = inspect_product(product, modules=True)
            payload = result.to_dict()
            if client_program is not None:
                payload["checks"].append({"ok": True, "code": "client", "reason": f"{client_program} is a client program: it connects to the server on its own, so nothing in it is checked"})
            payload["servers"] = {arch: str(product.server(arch)) for arch in ARCHES}
            payload["games"] = running_games()
            _print(payload, machine=args.machine)
            return 0 if result.ok else 2
        events: list[dict[str, object]] = []

        def on_status(event: dict[str, object]) -> None:
            events.append(event)
            if not args.machine:
                _print_event(event)

        code = run_product(product, log_path=args.log, game=args.game, multi_instance=args.multi_instance,
                           on_status=on_status, echo_output=not args.machine)
        payload = {"product_id": product.product_id, "exit_code": code, "events": events}
        if args.machine:
            _print(payload, machine=True)
        else:
            print(f"{product.name} exit code: {code}")
        return code
    except KeyboardInterrupt:
        print("launcher: stopped (Ctrl+C)", file=sys.stderr)
        return 130
    except PreflightError as exc:
        _print(exc.result.to_dict(), machine=args.machine)
        return 2
    except BwrapiError as exc:
        if args.machine:
            print(json.dumps({"ok": False, "error": str(exc)}))
        else:
            print(f"launcher error: {exc}", file=sys.stderr)
        return 2


def _restore(*, machine: bool) -> int:
    status = csettings.restore_after_crash()
    if machine:
        print(json.dumps({"ok": True, "status": status}))
    else:
        print({"restored": "The StarCraft settings are put back.",
               "nothing": "Nothing to restore.",
               "running": "A launcher is still running; it puts the settings back when it ends."}[status])
    return 0


def _product_line(row: dict[str, object]) -> str:
    title = row["product_id"] if row["name"] == row["product_id"] else f"{row['product_id']} ({row['name']})"
    return f"{title}: entrypoint={row['entrypoint']}"


def _print_event(event: dict[str, object]) -> None:
    pid = f" pid={event['pid']}" if event.get("pid") is not None else ""
    print(f"[{event.get('phase')}]{pid} {event.get('reason')}", flush=True)
    if event.get("phase") == "Injected" and event.get("logs"):
        print(f"  logs: {', '.join(event['logs'])}", flush=True)


def _print(payload: list[dict[str, object]] | dict[str, object], *, machine: bool) -> None:
    if machine:
        print(json.dumps(payload, indent=2))
        return
    if isinstance(payload, list):
        if not payload:
            print("No products in the product list.")
        for row in payload:
            print(_product_line(row))
        return
    print(f"product={payload.get('product_id')} ok={payload.get('ok')}")
    for check in payload["checks"]:
        print(f"[{'OK' if check.get('ok') else 'FAIL'}] {check.get('reason')}")
    _print_environment(payload)


def _print_environment(payload: dict[str, object]) -> None:
    servers = payload.get("servers")
    if isinstance(servers, dict):
        for arch, server in servers.items():
            print(f"server {arch}: {server}")
    games = payload.get("games")
    if not isinstance(games, list):
        return
    if not games:
        print("StarCraft: no running process found")
    for game in games:
        arch = game["arch"] or "unknown width (cannot open the process)"
        if not game["server_injected"]:
            state = "no BWAPI server"
        elif game["client_connected"]:
            state = "BWAPI server injected, client connected"
        else:
            state = "BWAPI server injected, no client connected"
        print(f"StarCraft pid={game['pid']} {arch}: {state}")
        print(f"  logs: {', '.join(game['logs'])}")


if __name__ == "__main__":
    raise SystemExit(main())
