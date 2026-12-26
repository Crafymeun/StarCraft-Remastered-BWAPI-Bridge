"""Runs Python AIModules as a BWAPI client, as the official AIModule loader does: each match gets a new module, dropped when the match ends."""

from __future__ import annotations

import asyncio
import time
from typing import Callable

from .aimodule import AIModule
from .client import Client
from .type_ids import EventTypeId

_UNIT_CALLBACKS = {
    EventTypeId.UNIT_DISCOVER: "onUnitDiscover",
    EventTypeId.UNIT_EVADE: "onUnitEvade",
    EventTypeId.UNIT_SHOW: "onUnitShow",
    EventTypeId.UNIT_HIDE: "onUnitHide",
    EventTypeId.UNIT_CREATE: "onUnitCreate",
    EventTypeId.UNIT_DESTROY: "onUnitDestroy",
    EventTypeId.UNIT_MORPH: "onUnitMorph",
    EventTypeId.UNIT_RENEGADE: "onUnitRenegade",
    EventTypeId.UNIT_COMPLETE: "onUnitComplete",
}


def dispatch(module: AIModule, event) -> None:
    """Calls the AIModule callback that matches the game event."""
    kind = event.getType()
    if kind == EventTypeId.MATCH_FRAME:
        module.onFrame()
    elif kind in _UNIT_CALLBACKS:
        getattr(module, _UNIT_CALLBACKS[kind])(event.getUnit())
    elif kind == EventTypeId.MATCH_START:
        module.onStart()
    elif kind == EventTypeId.MATCH_END:
        module.onEnd(event.isWinner())
    elif kind == EventTypeId.SEND_TEXT:
        module.onSendText(event.getText())
    elif kind == EventTypeId.RECEIVE_TEXT:
        module.onReceiveText(event.getPlayer(), event.getText())
    elif kind == EventTypeId.PLAYER_LEFT:
        module.onPlayerLeft(event.getPlayer())
    elif kind == EventTypeId.NUKE_DETECT:
        module.onNukeDetect(event.getPosition())
    elif kind == EventTypeId.SAVE_GAME:
        module.onSaveGame(event.getText())


class BwapiModuleRunner:
    """Drives AIModules from one `Client`, frame by frame; `new_module` is the AIModule class (or any callable returning a module), called when a match starts."""

    def __init__(self, client: Client, new_module: Callable[[], AIModule], *, server_pid: int | None = None) -> None:
        self.client = client
        self.new_module = new_module
        self.server_pid = server_pid
        self.module: AIModule | None = None

    def step(self) -> bool:
        """Hands back this frame and runs the callbacks of the next. False once the server is gone."""
        self.client.update()
        return self.dispatch()

    async def step_async(self) -> bool:
        """Async form of step(): waits for the next frame, then runs its callbacks; False once the server is gone."""
        await self.client.update_async()
        return self.dispatch()

    def dispatch(self) -> bool:
        """Runs the callbacks of the frame the client holds: starts the module when a match is running, drops it when none is. False once the server is gone."""
        game = self.client.game
        if game is None:
            self.module = None
            return False
        if not game.isInGame():
            self.module = None
            return True
        if self.module is None:
            self.module = self.new_module()
        for event in game.getEvents():
            dispatch(self.module, event)
        return True

    def _process_gone(self) -> bool:
        return self.server_pid is not None and not self.client.process_running(self.server_pid)

    def run(self) -> None:
        """Runs until interrupted. When the game closes it waits for the next free server, or for the process it was
        given, and returns once that process has exited."""
        while True:
            while self.step():
                pass
            while not self.client.connect(self.server_pid):
                if self._process_gone():
                    return
                time.sleep(1.0)

    async def run_async(self) -> None:
        """Async form of run()."""
        while True:
            while await self.step_async():
                pass
            while not await asyncio.to_thread(self.client.connect, self.server_pid):
                if self._process_gone():
                    return
                await asyncio.sleep(1.0)

    def close(self) -> None:
        """Disconnects the client."""
        self.client.disconnect()
