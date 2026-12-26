"""Interface, the base of Game, Unit, Player, Force, Region and Bullet, and the events registered on it."""

from __future__ import annotations

from operator import index
from typing import Callable, Generic, TypeVar


_T = TypeVar("_T")
_DEFAULT_ACTION = object()


class InterfaceEvent(Generic[_T]):
    """A registered callback: runs action every framesToCheck updates while condition holds, timesToRun times (-1 for always)."""

    __slots__ = ("_condition", "_action", "_run_freq", "_run_count", "_step")

    def __init__(self, action=_DEFAULT_ACTION, condition=None, timesToRun=-1, framesToCheck=0):
        self._condition = condition
        self._action = None if action is _DEFAULT_ACTION else action
        self._run_freq = index(framesToCheck)
        self._run_count = 0 if action is _DEFAULT_ACTION else index(timesToRun)
        self._step = self._run_freq

    def isFinished(self) -> bool:
        """True when the event has no runs left."""
        return self._run_count == 0

    def removeEvent(self) -> None:
        """Stops the event; it is dropped on the next pass."""
        self._run_count = 0

    def _execute(self, instance: _T) -> bool:
        if self.isFinished():
            return False
        self._step -= 1
        if self._step > 0:
            return False
        self._step = self._run_freq
        if self._condition is not None and not self._condition(instance):
            return False
        if self._action is None:
            return False
        self._action(instance)
        if self._run_count > 0:
            self._run_count -= 1
        return True


class Interface:
    """Base class of the BWAPI objects: holds bot values set with setClientInfo and events added with registerEvent."""

    __slots__ = ("_client_info", "_interface_events")
    _client_info: dict[int, object] | None
    _interface_events: list[InterfaceEvent] | None

    def getClientInfo(self, key: int = 0) -> object | None:
        """Value the bot stored under key with setClientInfo, or None."""
        key = index(key)
        values = self._client_info
        return None if values is None else values.get(key)

    def setClientInfo(self, value: object, key: int = 0) -> None:
        """Stores a bot value under key on this object."""
        key = index(key)
        values = self._client_info
        if values is None:
            values = self._client_info = {}
        values[key] = value

    def registerEvent(
        self,
        action: Callable[[Interface], None] | None,
        condition: Callable[[Interface], bool] | None = None,
        timesToRun: int = -1,
        framesToCheck: int = 0,
    ) -> None:
        """Runs action(self) every framesToCheck frames while condition(self) holds, timesToRun times (-1 for always)."""
        event = InterfaceEvent(action, condition, timesToRun, framesToCheck)
        events = self._interface_events
        if events is None:
            events = self._interface_events = []
        events.append(event)
        self._hold_events()

    def _hold_events(self) -> None:
        self.game._event_holders.add(self)

    def _update_interface_events(self) -> None:
        events = self._interface_events
        if events is None:
            return
        # Match std::list iteration: appended entries can run in this pass;
        # entries finished by their action are erased on the next pass.
        position = 0
        while position < len(events):
            event = events[position]
            if event.isFinished():
                del events[position]
            else:
                event._execute(self)
                position += 1

    def _clear_interface_events(self) -> None:
        events = self._interface_events
        if events is not None:
            events.clear()
