import re
from pathlib import Path

from bwrapi_bwapi import BWAPI_getRevision, Tournament
from bwrapi_bwapi import api_info
from bwrapi_bwapi.profile import BWAPI_REVISION
from upstream_root import SOURCE, enum_items, requires_upstream


def _pinned_text(relative_path: str) -> str:
    raw = (SOURCE / relative_path).read_bytes()
    return raw.decode("utf-8")


@requires_upstream
def test_revision_matches_pinned_header_cpp_host_and_python_game_consumer():
    revision_header = _pinned_text("include/svnrev.h")
    revision_match = re.search(r"\bSVN_REV\s*=\s*(\d+)\s*;", revision_header)
    assert revision_match is not None
    source_revision = int(revision_match.group(1))
    assert source_revision == 5030

    api_header = _pinned_text("include/BWAPI.h")
    assert re.search(r"\bint\s+BWAPI_getRevision\s*\(\s*\)\s*;", api_header)
    assert re.search(r"\bbool\s+BWAPI_isDebug\s*\(\s*\)\s*;", api_header)
    api_source = _pinned_text("BWAPILIB/Source/BWAPI.cpp")
    assert re.search(
        r"int\s+BWAPI::BWAPI_getRevision\s*\(\s*\)\s*\{\s*return\s+SVN_REV\s*;\s*\}",
        api_source,
    )
    assert re.search(
        r"bool\s+BWAPI::BWAPI_isDebug\s*\(\s*\)\s*\{\s*return\s+BUILD_DEBUG\s*==\s*1\s*;\s*\}",
        api_source,
    )

    game_source = _pinned_text("BWAPI/Source/BWAPI/GameImpl.cpp")
    assert re.search(
        r"int\s+GameImpl::getRevision\s*\(\s*\)\s+const\s*\{\s*return\s+SVN_REV\s*;\s*\}",
        game_source,
    )
    host_header = (Path(__file__).resolve().parents[3] / "bwapi" / "server" / "common.h").read_text()
    assert re.search(r"kBwapiRevision\s*=\s*SVN_REV\s*;", host_header)

    assert BWAPI_REVISION == source_revision
    assert BWAPI_getRevision() == source_revision


@requires_upstream
def test_tournament_action_ids_match_pinned_header_names_and_values():
    source_items = enum_items(
        _pinned_text("include/BWAPI/TournamentAction.h"), "ActionID"
    )
    assert len(source_items) == 13
    assert list(Tournament.ActionID.__members__) == [name for name, _ in source_items]
    assert [int(Tournament.ActionID.__members__[name]) for name, _ in source_items] == [
        value for _, value in source_items
    ]
    assert [int(getattr(Tournament, name)) for name, _ in source_items] == [
        value for _, value in source_items
    ]
    assert all(
        getattr(Tournament, name) is Tournament.ActionID[name]
        for name, _ in source_items
    )


def test_api_info_names_are_public():
    import bwrapi_bwapi as public_api

    assert public_api.BWAPI_getRevision is api_info.BWAPI_getRevision
    assert public_api.BWAPI_isDebug is api_info.BWAPI_isDebug
    assert public_api.Tournament is api_info.Tournament
    assert {"BWAPI_getRevision", "BWAPI_isDebug", "Tournament"} <= set(public_api.__all__)
    assert api_info.__all__ == ["BWAPI_getRevision", "BWAPI_isDebug", "Tournament"]
