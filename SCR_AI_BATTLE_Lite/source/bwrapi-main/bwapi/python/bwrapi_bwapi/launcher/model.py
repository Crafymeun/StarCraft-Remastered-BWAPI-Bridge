from __future__ import annotations

import json
import sys
import tempfile
from dataclasses import dataclass, field, replace
from pathlib import Path

from bwrapi import _win32, native
from bwrapi.errors import LaunchError

from ..errors import LauncherConfigError
from . import ini

REPO_ROOT = Path(__file__).resolve().parents[4]


def checkout_server_directory(arch: str) -> Path | None:
    """In a source checkout, the folder `cargo xtask build` leaves the server of `arch` in; None in an installed package."""
    if not (REPO_ROOT / "Cargo.toml").is_file():
        return None
    return REPO_ROOT / "build" / ("bwapi" if arch == "x64" else "bwapi-x86") / "Release"


@dataclass(frozen=True)
class _Entrypoint:
    has_module: bool
    tournament_module: str


_ENTRYPOINTS = {
    "aimodule": _Entrypoint(has_module=True, tournament_module="forbidden"),
    "tournament": _Entrypoint(has_module=True, tournament_module="required"),
    "client": _Entrypoint(has_module=False, tournament_module="optional"),
}
_MODES = {"sync", "async"}
ARCHES = ("x64", "x86")


def local_app_data() -> Path:
    """The user's local application data folder."""
    # The folder the in-game server resolves the same way.
    folder = _win32.special_folder(_win32.CSIDL_LOCAL_APPDATA)
    if folder is None:
        raise LaunchError("the local application data folder is unknown")
    return folder


def state_directory() -> Path:
    """The folder the launcher and the in-game server keep their per-game files in."""
    return local_app_data() / "BWRAPI"


def game_directory(pid: int) -> Path:
    """Where the launcher and the in-game server of game `pid` share `bwrapi_bwapi.mode`, and where the logs of game `pid` are."""
    return state_directory() / str(pid)


def log_files(pid: int) -> list[Path]:
    """The logs of game `pid`: the in-game DLL's `bwrapi.log` (code patches, `auto_menu`, relay, LAN tunnel) and the BWAPI server's `bwrapi_bwapi.log`."""
    directory = game_directory(pid)
    return [directory / "bwrapi.log", directory / "bwrapi_bwapi.log"]


@dataclass(frozen=True)
class ProductConfig:
    """What the launcher runs: a product of the product list, `product_from_module`, `product_from_ini` or `client_product`.

    `entrypoint` is `aimodule` (an AI module DLL and its x86 loader), `tournament` (an AI module and a TournamentModule) or `client` (no module: a BWAPI client program connects to the server, optionally with a TournamentModule).
    """

    product_id: str
    name: str
    directory: Path
    module: Path | None
    server_x64: Path
    server_x86: Path
    loader: Path | None
    required_files: tuple[Path, ...] = ()
    process_id: int | None = None
    entrypoint: str = "aimodule"
    tournament_module: Path | None = None
    mode: str = "sync"
    # Where the run log goes instead of `directory`: the temp folder, for a product that is no bot folder of its own.
    log_directory: Path | None = None
    # CSettings.json values written for a game the launcher starts.
    game_settings: dict[str, object] = field(default_factory=dict)

    def bundle_diagnostics(self) -> list[str]:
        """What is missing of the files that put the server into a game and run the loader, one sentence each; empty when the launcher can run the product."""
        diagnostics: list[str] = []
        for arch in ARCHES:
            diagnostics += _file_problem(self.server(arch), f"{arch} in-game BWAPI server (server_{arch})", ".dll")
            for path in (native.dll_path(arch), native.injector_path(arch)):
                if not path.is_file():
                    diagnostics.append(f"{arch} {path.name} of the bwrapi package not found: {path}")
        if self.entrypoint == "aimodule":
            diagnostics += _file_problem(self.loader, "x86 loader (loader)", ".exe")
        elif self.entrypoint == "tournament" or self.tournament_module is not None:
            diagnostics += _file_problem(self.loader, "x86 tournament loader", ".exe")
        for path, label in self._modules():
            if path is None:
                diagnostics.append(f"{label} path is missing")
        return diagnostics

    def module_diagnostics(self) -> list[str]:
        """What is missing of the bot's own files, one sentence each. A match with such a bot still starts: the game
        shows the error and plays on without it, as BWAPI does."""
        diagnostics: list[str] = []
        for path, label in self._modules():
            if path is not None:
                diagnostics += _file_problem(path, label, ".dll")
        for path in self.required_files:
            if not path.is_file():
                diagnostics.append(f"required product file not found: {path}")
        return diagnostics

    def _modules(self) -> list[tuple[Path | None, str]]:
        modules = []
        if self.entrypoint != "client":
            modules.append((self.module, "AI module (module)"))
        if self.entrypoint == "tournament" or self.entrypoint == "client" and self.tournament_module is not None:
            modules.append((self.tournament_module, "TournamentModule (tournament_module)"))
        return modules

    def server(self, arch: str) -> Path:
        """The in-game BWAPI server DLL of the game's bit width."""
        return self.server_x86 if arch == "x86" else self.server_x64

    def module_arguments(self) -> tuple[str, ...]:
        """The module paths the loader checks; a client product's is its TournamentModule."""
        return tuple(str(path) for path in (self.module, self.tournament_module) if path is not None)

    def runs_in_game(self, arch: str) -> bool:
        """Whether the x86 game itself loads the product's modules, as the official BWAPI does; an x64 game cannot load a 32-bit DLL.
        A client product's TournamentModule runs beside the client."""
        return arch == "x86" and (self.module is not None or self.tournament_module is not None)

    def server_modules(self, arch: str) -> str | None:
        """The `ai=` and `tournament=` lines of this game's `bwrapi_bwapi.ai`, which the in-game server reads in place of `bwapi.ini`:
        the modules it loads into an x86 game, and a client product's TournamentModule, which in an x64 game it names to the
        tournament loader. None when a loader runs the modules."""
        lines = []
        if self.runs_in_game(arch) and self.module is not None:
            lines.append(f"ai={self.module}")
        if self.tournament_module is not None and (self.runs_in_game(arch) or self.module is None):
            lines.append(f"tournament={self.tournament_module}")
        return "".join(line + "\n" for line in lines) or None

    def loader_command(self, game_pid: int) -> tuple[str, ...] | None:
        """The x86 loader of an x64 game: the AI module (with its TournamentModule), or beside a client the tournament loader's
        referee, which loads the TournamentModule the server names at each match start."""
        if self.loader is None:
            return None
        arguments = () if self.entrypoint == "client" else self.module_arguments()
        return (str(self.loader), *arguments, "--pid", str(game_pid))


def _file_problem(path: Path | None, label: str, suffix: str) -> list[str]:
    if path is None:
        return [f"{label} path is missing"]
    if not path.is_file():
        return [f"{label} not found: {path}"]
    if path.suffix.lower() != suffix:
        return [f"{label} must be a {suffix} file: {path}"]
    return []


def load_products(config_path: Path | None) -> dict[str, ProductConfig]:
    """The products of the JSON product list at `config_path` by id; none for None. Raises `LauncherConfigError` for a list or product that is wrong."""
    if config_path is None:
        return {}
    path = config_path.resolve()
    try:
        raw = json.loads(path.read_text(encoding="utf-8-sig"))
    except OSError as exc:
        raise LauncherConfigError(f"cannot read the product list {path}: {exc.strerror or exc}") from exc
    except UnicodeDecodeError as exc:
        raise LauncherConfigError(f"the product list {path} is not UTF-8 text: save it as UTF-8 (Windows PowerShell writes UTF-16 by default)") from exc
    except json.JSONDecodeError as exc:
        raise LauncherConfigError(f"invalid product list JSON: {exc}") from exc
    if not isinstance(raw, dict) or raw.get("schema_version") != 1:
        raise LauncherConfigError("schema_version must be 1")
    _warn_unknown(raw, {"schema_version", "products"}, "the product list")
    records = raw.get("products")
    if not isinstance(records, list):
        raise LauncherConfigError("products must be an array")
    products: dict[str, ProductConfig] = {}
    for index, record in enumerate(records):
        product = _parse_product(record, path.parent, index)
        if product.product_id in products:
            raise LauncherConfigError(f"duplicate product_id: {product.product_id}")
        products[product.product_id] = product
    return products


def product_from_module(module: Path) -> ProductConfig:
    """The product that runs the AI module DLL `module` with its folder as the product folder."""
    path = module.resolve()
    return _parse_product({"product_id": path.stem or "bwapi-ai", "module": str(path)}, path.parent, 0)


def product_from_ini(game_executable: Path, instance: int, *, debug: bool = False,
                     directory: Path | None = None) -> ProductConfig:
    """The product `bwapi.ini` of the game started from `game_executable` names: the `ai` module (`ai_dbg` with `debug`) picked by instance number from the
    `ai` list, and the `tournament` module; without an AI module, a client product. Relative module paths are the game folder's, the first
    place the game's LoadLibrary looks; `directory` is only the working folder."""
    path = ini.config_path(game_executable)
    folder = directory or game_executable.parent
    module = ini.pick_for_instance(ini.read(path, "ai", "ai_dbg" if debug else "ai", ""), instance)
    tournament = ini.read(path, "ai", "tournament", "")
    record: dict[str, object] = {"product_id": module and Path(module).stem or "bwapi-ini", "directory": str(folder)}
    if not module:
        record.update(entrypoint="client", product_id="bwapi-ini")
        if tournament:
            record["tournament_module"] = tournament
    else:
        record["module"] = module
        if tournament:
            record.update(entrypoint="tournament", tournament_module=tournament)
    return replace(_parse_product(record, game_executable.parent, 0), log_directory=Path(tempfile.gettempdir()))


def client_product(*, process_id: int | None = None, mode: str = "sync") -> ProductConfig:
    """The product with no module: it only puts the server into the game, for a BWAPI client program to connect to."""
    record: dict[str, object] = {"product_id": "client", "entrypoint": "client", "mode": mode}
    if process_id is not None:
        record["process_id"] = process_id
    return _parse_product(record, Path.cwd(), 0)


def _warn_unknown(record: dict, allowed: set[str], label: str) -> None:
    unknown = set(record) - allowed
    if unknown:
        print(f"launcher: ignoring unknown fields in {label}: {', '.join(sorted(unknown))}", file=sys.stderr)


def _parse_product(record: object, base: Path, index: int) -> ProductConfig:
    label = f"products[{index}]"
    if not isinstance(record, dict):
        raise LauncherConfigError(f"{label} must be an object")
    _warn_unknown(record, {"product_id", "name", "entrypoint", "directory", "module", "server_x64", "server_x86",
                           "loader", "tournament_module", "required_files", "process_id", "mode", "game_settings"}, label)
    product_id = _text(record.get("product_id"), f"{label}.product_id")
    entrypoint = _optional_text(record.get("entrypoint"), "aimodule", f"{label}.entrypoint")
    if entrypoint not in _ENTRYPOINTS:
        raise LauncherConfigError(f"{label}.entrypoint must be one of aimodule, client, tournament")
    kind = _ENTRYPOINTS[entrypoint]
    mode = _optional_text(record.get("mode"), "sync", f"{label}.mode")
    if mode not in _MODES:
        raise LauncherConfigError(f"{label}.mode must be sync or async")
    if not kind.has_module and (record.get("module") is not None or record.get("loader") is not None):
        raise LauncherConfigError(f"{label}: the {entrypoint} entrypoint takes no module or loader")
    module = _path(record.get("module"), base, f"{label}.module") if kind.has_module else None
    directory = (_path(record.get("directory"), base, f"{label}.directory")
                 if record.get("directory") else module.parent if module is not None else base.resolve())
    tournament_value = record.get("tournament_module")
    if kind.tournament_module == "forbidden" and tournament_value is not None:
        raise LauncherConfigError(f"{label}.tournament_module goes with the tournament or client entrypoint")
    tournament_module = (_path(tournament_value, base, f"{label}.tournament_module")
                         if kind.tournament_module == "required" or tournament_value is not None else None)
    if tournament_module is not None and record.get("loader") is not None:
        raise LauncherConfigError(f"{label}: a TournamentModule selects its own loader; remove loader")
    default_x64, default_x86, default_loader, default_tournament_loader = _default_artifacts(
        entrypoint, tournament_module is not None)

    def artifact(field: str, default: Path) -> Path:
        value = record.get(field)
        return _path(value, directory, f"{label}.{field}") if value is not None else default

    if tournament_module is not None:
        loader = default_tournament_loader
    else:
        loader = artifact("loader", default_loader) if kind.has_module else None
    process_id = record.get("process_id")
    if process_id is not None and (not isinstance(process_id, int) or isinstance(process_id, bool) or process_id <= 0):
        raise LauncherConfigError(f"{label}.process_id must be a positive integer")
    game_settings = record.get("game_settings", {})
    if not isinstance(game_settings, dict) or not all(
            isinstance(value, (bool, int, float, str)) for value in game_settings.values()):
        raise LauncherConfigError(f"{label}.game_settings must be an object of booleans, numbers and strings")
    return ProductConfig(
        product_id=product_id,
        name=_optional_text(record.get("name"), product_id, f"{label}.name"),
        directory=directory,
        module=module,
        server_x64=artifact("server_x64", default_x64),
        server_x86=artifact("server_x86", default_x86),
        loader=loader,
        required_files=tuple(_path(item, directory, f"{label}.required_files")
                             for item in _strings(record.get("required_files", []), f"{label}.required_files")),
        process_id=process_id,
        entrypoint=entrypoint,
        tournament_module=tournament_module,
        mode=mode,
        log_directory=Path(tempfile.gettempdir()) if entrypoint == "client" else None,
        game_settings=dict(game_settings),
    )


def _default_artifacts(entrypoint: str, uses_tournament_loader: bool) -> tuple[Path, Path, Path, Path]:
    # A source checkout uses the `cargo xtask build` output (the server in Release of each width's configure folder, the loaders in
    # the x86 folder, since they are x86 programs); an installed package's bwrapi_bwapi/bin has one folder per width.
    bin_dir = Path(__file__).resolve().parents[1] / "bin"
    candidates = [(
        bin_dir / "x64" / "bwrapi_bwapi.dll",
        bin_dir / "x86" / "bwrapi_bwapi.dll",
        bin_dir / "x86" / "bwrapi-aimodule-loader.exe",
        bin_dir / "x86" / "bwrapi-tournament-loader.exe",
    )]
    x64, x86 = checkout_server_directory("x64"), checkout_server_directory("x86")
    if x64 is not None and x86 is not None:
        candidates.insert(0, (
            x64 / "bwrapi_bwapi.dll",
            x86 / "bwrapi_bwapi.dll",
            x86.parent / "bwapi44-aimodule-loader" / "bwrapi-aimodule-loader.exe",
            x86.parent / "bwapi44-tournament-loader" / "bwrapi-tournament-loader.exe",
        ))
    for server_x64, server_x86, loader, tournament_loader in candidates:
        required_loader = tournament_loader if uses_tournament_loader else loader if entrypoint == "aimodule" else None
        if (server_x64.is_file() and server_x86.is_file()
                and (required_loader is None or required_loader.is_file())):
            return server_x64, server_x86, loader, tournament_loader
    return candidates[0]


def _strings(value: object, label: str) -> list[str]:
    if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
        raise LauncherConfigError(f"{label} must be an array of strings")
    return value


def _text(value: object, label: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise LauncherConfigError(f"{label} must be a non-empty string")
    return value


def _optional_text(value: object, default: str, label: str) -> str:
    return default if value is None else _text(value, label)


def _path(value: object, base: Path, label: str) -> Path:
    text = _text(value, label)
    path = Path(text)
    return path.resolve() if path.is_absolute() else (base / path).resolve()
