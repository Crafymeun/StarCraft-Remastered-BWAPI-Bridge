import pytest

from bwrapi_bwapi import global_game


@pytest.fixture
def unbound_global():
    previous = global_game._current_game, global_game._current_owner
    global_game._set_current_game(None)
    yield
    global_game._set_current_game(previous[0], owner=previous[1])
