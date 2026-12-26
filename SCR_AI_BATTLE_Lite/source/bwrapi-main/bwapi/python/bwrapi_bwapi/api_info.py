"""BWAPI revision queries and the tournament module action IDs."""

from enum import IntEnum

from .profile import BWAPI_REVISION


def BWAPI_getRevision() -> int:
    """BWAPI revision number this client implements."""
    return BWAPI_REVISION


def BWAPI_isDebug() -> bool:
    """Return whether this client reports a BWAPI Debug build (it reports Release)."""
    return False


class Tournament:
    """Tournament module constants; each action ID is also reachable directly on Tournament."""

    class ActionID(IntEnum):
        """Actions a bot asks the tournament module to approve, passed to TournamentModule.onAction."""
        EnableFlag = 0
        PauseGame = 1
        ResumeGame = 2
        LeaveGame = 3
        SetLocalSpeed = 4
        SetTextSize = 5
        SetLatCom = 6
        SetGUI = 7
        SetMap = 8
        SetFrameSkip = 9
        Printf = 10
        SendText = 11
        SetCommandOptimizationLevel = 12

    # The members are also reachable directly on Tournament, as in C++.
    EnableFlag = ActionID.EnableFlag
    PauseGame = ActionID.PauseGame
    ResumeGame = ActionID.ResumeGame
    LeaveGame = ActionID.LeaveGame
    SetLocalSpeed = ActionID.SetLocalSpeed
    SetTextSize = ActionID.SetTextSize
    SetLatCom = ActionID.SetLatCom
    SetGUI = ActionID.SetGUI
    SetMap = ActionID.SetMap
    SetFrameSkip = ActionID.SetFrameSkip
    Printf = ActionID.Printf
    SendText = ActionID.SendText
    SetCommandOptimizationLevel = ActionID.SetCommandOptimizationLevel


__all__ = ["BWAPI_getRevision", "BWAPI_isDebug", "Tournament"]
