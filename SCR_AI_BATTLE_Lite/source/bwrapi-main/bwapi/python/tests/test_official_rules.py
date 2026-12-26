"""Results fixed by the BWAPI 4.4 source; each test names the rule its expectation comes from."""

from bwrapi_bwapi import Errors, GameType, GameTypes, UnitCommand, UnitCommandTypes
from bwrapi_bwapi.type_ids import EventTypeId as E
from fake_server import standard_match


def test_game_type_validity_is_the_base_type_range():
    # Type.h: isValid() is `0 <= id <= Unknown` and GameType.h adds no narrower rule, so Custom (1), the
    # unnamed ids and Pro_Gamer_League (32) are valid although allGameTypes() leaves them out.
    assert all(GameType(i).isValid() for i in (0, 1, 14, 17, 32, 33))
    # Type(int) maps ids outside 0..Unknown to Unknown.
    assert GameType(99) == GameTypes.Unknown and GameType(-1) == GameTypes.Unknown


def test_command_types_none_and_unknown_pass_the_can_checks_and_are_sent():
    server, game = standard_match()
    scv, barracks, marine = game.getUnit(0), game.getUnit(4), game.getUnit(1)
    for kind in (UnitCommandTypes.None_, UnitCommandTypes.Unknown):
        command = UnitCommand(scv, kind)
        # Templates.h canIssueCommand(Grouped): the type switches have no case for them and fall to `return true`.
        assert scv.canIssueCommand(command) and game.getLastError() == Errors.None_
        assert scv.canIssueCommandGrouped(command) and game.getLastError() == Errors.None_
        # canIssueCommandType(Grouped) default: true.
        assert scv.canIssueCommandType(kind) and scv.canIssueCommandTypeGrouped(kind)
    # canCommand fails first: not owned (Unit_Not_Owned), and a building is refused by canCommandGrouped.
    assert not marine.canIssueCommand(UnitCommand(marine, UnitCommandTypes.None_))
    assert game.getLastError() == Errors.Unit_Not_Owned
    assert not barracks.canIssueCommandGrouped(UnitCommand(barracks, UnitCommandTypes.None_))
    assert game.getLastError() == Errors.Incompatible_UnitType
    assert scv.issueCommand(UnitCommand(scv, UnitCommandTypes.None_))
    server.frame((E.MATCH_FRAME, 0, 0))
    assert server.taken[-1]["unit_commands"] == [(44, 0, -1, 32000, 32032, 0)]
