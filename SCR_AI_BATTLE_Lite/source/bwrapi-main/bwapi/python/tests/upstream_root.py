"""Location of the BWAPI 4.4 upstream source (`<repo root>/build/_deps/bwapi-src`, or the root `--bwapi-source` names) and the helpers that read it."""
import re
import shutil
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parents[3] / "build" / "_deps" / "bwapi-src"
SOURCE = REPO / "bwapi"
INCLUDE = SOURCE / "include"

_SKIP_REASON = ("needs the BWAPI 4.4 upstream source: build with `cargo xtask build` (it fetches the source) "
                "or pass --bwapi-source=<root containing bwapi/include>")


def _skip_mark(root: Path):
    return pytest.mark.skipif(not (root / "bwapi" / "include").is_dir(), reason=_SKIP_REASON)


requires_upstream = _skip_mark(REPO)


def set_source_root(root: Path) -> None:
    global REPO, SOURCE, INCLUDE, requires_upstream
    REPO = Path(root)
    SOURCE = REPO / "bwapi"
    INCLUDE = SOURCE / "include"
    requires_upstream = _skip_mark(REPO)


def cpp_compiler() -> str:
    compiler = shutil.which("g++") or shutil.which("clang++")
    if compiler is None:
        pytest.skip("needs a C++ compiler (g++ or clang++) on PATH")
    return compiler


def strip_comments(source: str) -> str:
    return re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)


def enum_items(source: str, enum_name: str, occurrence: int = 0) -> list[tuple[str, int]]:
    source = strip_comments(source)
    declaration = list(re.finditer(r"\benum\s+" + re.escape(enum_name) + r"\s*\{", source))[occurrence]
    body = source[declaration.end():source.index("}", declaration.end())]
    items = []
    next_value = 0
    for raw_item in body.split(","):
        item = raw_item.strip()
        if not item:
            continue
        parsed = re.fullmatch(r"([A-Za-z_]\w*)\s*(?:=\s*(0[xX][0-9A-Fa-f]+|[0-9]+))?", item)
        assert parsed is not None, f"unparsed enum item: {item!r}"
        name, explicit = parsed.groups()
        value = int(explicit, 0) if explicit is not None else next_value
        items.append((name, value))
        next_value = value + 1
    return items
