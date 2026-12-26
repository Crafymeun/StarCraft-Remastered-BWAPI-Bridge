from __future__ import annotations

import ctypes

import pytest

from bwrapi import native
from bwrapi.errors import (BwrapiError, CallFailedError, GameExitedError, LaunchError, NativeCallError, NoInGameDllError,
                           OtherGameError, UnsupportedError)

abi = native.abi


class FakeLibrary:
    def __init__(self):
        self.calls = []
        self.statuses = {}
        self.errors = {}
        self.frame = None
        self.submitted = []
        self.results = {}
        self.capabilities = abi.CAP_COMMANDS
        self.games = []
        self.input_events = []

    def _status(self, name):
        self.calls.append(name)
        return self.statuses.get(name, abi.STATUS_OK)

    def bwr_open(self, pid, out):
        status = self._status("bwr_open")
        out._obj.value = 0x1000
        return status

    def bwr_close(self, handle):
        self.calls.append("bwr_close")

    def bwr_step(self, handle, timeout_ms):
        return self._status("bwr_step")

    def bwr_acquire(self, handle, out):
        status = self._status("bwr_acquire")
        if status == abi.STATUS_OK:
            out._obj.contents = self.frame
        return status

    def bwr_release(self, frame):
        self.calls.append("bwr_release")

    def bwr_capabilities(self, handle, out):
        out._obj.value = self.capabilities
        return self._status("bwr_capabilities")

    def bwr_inject(self, pid, module, export_name):
        self.injected = (pid, module, export_name)
        return self._status("bwr_inject")

    def bwr_games(self, rows, capacity, row_size, out_count):
        self.calls.append("bwr_games")
        for index, (pid, bits, in_game_dll, window) in enumerate(self.games[:capacity]):
            rows[index].pid, rows[index].bits, rows[index].in_game_dll, rows[index].window = pid, bits, in_game_dll, window
        out_count._obj.value = len(self.games)
        return self.statuses.get("bwr_games", abi.STATUS_OK)

    def bwr_last_error(self, handle):
        return self.errors.get(handle.value if handle is not None else None)

    def bwr_stage(self, handle, out):
        self.stage_size = out._obj.size
        return self._status("bwr_stage")

    def bwr_lobby_create(self, handle, config, out):
        self.config = config._obj
        out._obj.value = 7
        return self._status("bwr_lobby_create")

    def bwr_match_start(self, handle, config, out):
        config = config._obj
        players = ctypes.cast(config.players, ctypes.POINTER(abi.MatchPlayer))
        self.match = (config, [(players[i].kind, players[i].slot, players[i].network_id, players[i].race, players[i].name)
                               for i in range(config.player_count)])
        out._obj.value = 11
        return self._status("bwr_match_start")

    def bwr_lobby_move(self, handle, from_slot, to_slot, out):
        self.moved = (from_slot, to_slot)
        out._obj.value = 8
        return self._status("bwr_lobby_move")

    def bwr_submit(self, handle, commands, count, command_size, ids):
        self.command_size = command_size
        self.submitted = [abi.Command.from_buffer_copy(commands[i]) for i in range(count)]
        for i in range(count):
            ids[i] = 100 + i
        return self._status("bwr_submit")

    def _result(self, request_id, out, name):
        self.polled = request_id
        out._obj.id = request_id
        out._obj.state = self.results.get(request_id, (abi.RESULT_PENDING, ""))[0]
        return self._status(name)

    def bwr_result_poll(self, handle, request_id, out):
        return self._result(request_id, out, "bwr_result_poll")

    def bwr_result_wait(self, handle, request_id, timeout_ms, out):
        return self._result(request_id, out, "bwr_result_wait")

    def bwr_result_message(self, handle, request_id, text, capacity, length):
        message = self.results[request_id][1].encode()
        length._obj.value = len(message)
        if text is not None:
            ctypes.memmove(text, message[: capacity - 1] + b"\x00", min(len(message) + 1, capacity))
        return self._status("bwr_result_message")


class InputLibrary(FakeLibrary):
    def bwr_key(self, handle, key, action):
        self.key = (key, action)
        return self._status("bwr_key")

    def bwr_replay_commands(self, handle, from_offset, buffer, capacity, written, next_offset):
        data = b"\x05\x00\x00\x00\x01\x02\x0a\x0b"
        ctypes.memmove(buffer, data, len(data))
        written._obj.value = len(data)
        next_offset._obj.value = from_offset + 100
        return self._status("bwr_replay_commands")

    def bwr_game_save(self, handle, name, out):
        self.saved = name
        out._obj.value = 11
        return self._status("bwr_game_save")

    def bwr_file_copy(self, handle, name, path, out):
        self.copied = (name, path)
        out._obj.value = 12
        return self._status("bwr_file_copy")

    def bwr_config_string(self, section, key, buffer, capacity, length):
        value = b"Python.exe"
        length._obj.value = len(value)
        if buffer is not None:
            ctypes.memmove(buffer, value[: capacity - 1] + b"\x00", min(len(value) + 1, capacity))
        return self._status("bwr_config_string")

    def bwr_config_int(self, section, key, default, out):
        out._obj.value = default + 1
        return self._status("bwr_config_int")


def open_session(library):
    return native.Session.open(1234, lib=library)


def test_with_block_closes_the_session_once_also_on_an_exception():
    library = FakeLibrary()
    with open_session(library):
        pass
    with pytest.raises(RuntimeError):
        with open_session(library) as session:
            raise RuntimeError("boom")
    session.close()
    assert library.calls.count("bwr_close") == 2


def test_open_with_commands_waits_for_the_in_game_dll_and_closes_the_sessions_it_does_not_return():
    library = FakeLibrary()
    library.capabilities = 0
    tries = []

    def between():
        tries.append(1)
        library.capabilities = abi.CAP_COMMANDS

    with native.Session.open_with_commands(1234, 5000, lib=library, interval_ms=0, between=between):
        pass
    assert len(tries) == 1 and library.calls.count("bwr_close") == 2


def test_open_with_commands_stops_when_the_dll_cannot_install_and_times_out_with_the_last_open_failure():
    library = FakeLibrary()
    library.statuses["bwr_capabilities"] = abi.STATUS_INSTALL_FAILED
    library.errors[0x1000] = b"install failed"
    with pytest.raises(NativeCallError, match="install failed") as error:
        native.Session.open_with_commands(1234, 5000, lib=library)
    assert error.value.status == abi.STATUS_INSTALL_FAILED and library.calls.count("bwr_close") == 1
    library = FakeLibrary()
    library.statuses["bwr_capabilities"] = abi.STATUS_NO_DLL
    library.errors[0x1000] = b"different builds"
    with pytest.raises(NoInGameDllError, match="different builds") as error:
        native.Session.open_with_commands(1234, 5000, lib=library)
    assert error.value.status == abi.STATUS_NO_DLL and library.calls.count("bwr_close") == 1
    library = FakeLibrary()
    library.statuses["bwr_open"] = abi.STATUS_FAILED
    library.errors[None] = b"cannot open process"
    with pytest.raises(TimeoutError, match="within 0 ms: cannot open process"):
        native.Session.open_with_commands(1234, 0, lib=library)
    library = FakeLibrary()
    library.statuses["bwr_open"] = abi.STATUS_GONE
    with pytest.raises(GameExitedError):
        native.Session.open_with_commands(1234, 5000, lib=library)


def test_open_with_commands_tries_again_only_when_the_open_failed_for_a_reason_that_may_pass():
    library = FakeLibrary()
    library.statuses["bwr_open"] = abi.STATUS_UNSUPPORTED_BUILD
    library.errors[None] = b"no layout"
    with pytest.raises(NativeCallError, match="no layout") as error:
        native.Session.open_with_commands(1234, 5000, lib=library)
    assert error.value.status == abi.STATUS_UNSUPPORTED_BUILD and library.calls.count("bwr_open") == 1
    library = FakeLibrary()
    library.statuses["bwr_open"] = abi.STATUS_UNSUPPORTED
    with pytest.raises(UnsupportedError):
        native.Session.open_with_commands(1234, 5000, lib=library)
    assert library.calls.count("bwr_open") == 1


def test_inject_passes_the_utf8_arguments_and_raises_the_message_of_a_failure():
    library = FakeLibrary()
    native.inject(7, "C:/server.dll", "hook", lib=library)
    assert library.injected == (7, b"C:/server.dll", b"hook")
    library.statuses["bwr_inject"] = abi.STATUS_FAILED
    library.errors[None] = b"no window"
    with pytest.raises(CallFailedError, match="no window"):
        native.inject(7, "C:/server.dll", "hook", lib=library)
    library.statuses.clear()
    native.inject(7, lib=library)
    assert library.injected == (7, None, None)


def test_games_turns_the_rows_into_values_and_calls_again_for_more_rows_than_it_had_room_for():
    library = FakeLibrary()
    assert native.games(lib=library) == []
    library.games = [(100 + index, 64, index % 2, 0x10000 + index) for index in range(11)]
    found = native.games(lib=library)
    assert found[0] == native.RunningGame(100, 64, False, 0x10000) and found[1].in_game_dll is True
    assert [game.pid for game in found] == list(range(100, 111))
    assert library.calls.count("bwr_games") == 3


def test_closed_session_refuses_further_calls():
    library = FakeLibrary()
    session = open_session(library)
    session.close()
    with pytest.raises(ValueError):
        session.step(10)


def test_failed_open_carries_the_status_and_the_message_of_the_call():
    library = FakeLibrary()
    library.statuses["bwr_open"] = abi.STATUS_UNSUPPORTED_BUILD
    library.errors[None] = b"not a supported build"
    with pytest.raises(NativeCallError, match="not a supported build") as error:
        open_session(library)
    assert error.value.status == abi.STATUS_UNSUPPORTED_BUILD
    assert isinstance(error.value, BwrapiError)


def test_step_timeout_and_no_match_are_false_and_a_gone_game_raises():
    library = FakeLibrary()
    library.errors[0x1000] = b"the game exited"
    with open_session(library) as session:
        assert session.step(10) is True
        for status in (abi.STATUS_TIMEOUT, abi.STATUS_NOT_IN_GAME):
            library.statuses["bwr_step"] = status
            assert session.step(10) is False
        library.statuses["bwr_step"] = abi.STATUS_GONE
        with pytest.raises(NativeCallError, match="the game exited") as error:
            session.step(10)
        assert error.value.status == abi.STATUS_GONE


def test_a_negative_timeout_is_refused_before_any_wait():
    library = FakeLibrary()
    with open_session(library) as session:
        with pytest.raises(ValueError):
            session.step(-1)
        with pytest.raises(ValueError):
            session.result_wait(9, -1)
    assert "bwr_step" not in library.calls and "bwr_result_wait" not in library.calls


def test_acquire_without_a_match_is_none_and_a_timeout_raises():
    library = FakeLibrary()
    with open_session(library) as session:
        library.statuses["bwr_acquire"] = abi.STATUS_NOT_IN_GAME
        assert session.acquire() is None
        library.statuses["bwr_acquire"] = abi.STATUS_TIMEOUT
        with pytest.raises(NativeCallError):
            session.acquire()
    assert "bwr_release" not in library.calls


def test_lease_releases_once_also_on_an_exception_and_after_an_explicit_release():
    library = FakeLibrary()
    library.frame = abi.Frame()
    with open_session(library) as session:
        with pytest.raises(RuntimeError):
            with session.acquire():
                raise RuntimeError("boom")
        with session.acquire() as lease:
            lease.release()
        lease = session.acquire()
        lease.release()
        lease.release()
    assert library.calls.count("bwr_release") == 3


def test_unsubscribed_tables_are_none_and_columns_read_the_frame_memory_without_copying():
    ids = (ctypes.c_uint64 * 3)(5, 6, 7)
    units = abi.Units(rows=3, id=ctypes.cast(ids, ctypes.POINTER(ctypes.c_uint64)))
    library = FakeLibrary()
    library.frame = abi.Frame(game_frame=42, units=ctypes.pointer(units))
    with open_session(library) as session, session.acquire() as frame:
        assert frame.game_frame == 42
        assert frame.players is None
        column = native.column(frame.units, "id")
        assert list(column) == [5, 6, 7]
        ids[1] = 99
        assert column[1] == 99
        assert native.column(frame.units, "owner") is None


def test_a_table_or_column_read_from_a_lease_no_name_holds_keeps_the_frame_until_it_is_dropped():
    ids = (ctypes.c_uint64 * 2)(5, 6)
    units = abi.Units(rows=2, id=ctypes.cast(ids, ctypes.POINTER(ctypes.c_uint64)))
    library = FakeLibrary()
    library.frame = abi.Frame(game_frame=42, units=ctypes.pointer(units))
    with open_session(library) as session:
        table = session.acquire().units
        column = native.column(session.acquire().units, "id")
        pointer = session.acquire().units.id
        frame = session.acquire().frame
        assert "bwr_release" not in library.calls
        assert (table.rows, list(column), pointer[1], frame.game_frame) == (2, [5, 6], 6, 42)
        del table, column, pointer, frame
        assert library.calls.count("bwr_release") == 4


def test_text_reads_each_cell_of_a_text_column_whole_from_its_tables_text():
    long = "저그" * 100
    pool = ctypes.create_string_buffer(b"\0Team A\0" + long.encode() + b"\0")
    cells = (abi.Text * 3)(abi.Text(1, 6), abi.Text(8, len(long.encode())), abi.Text(0, 0))
    forces = abi.Forces(rows=3, text=ctypes.addressof(pool), name=ctypes.cast(cells, ctypes.POINTER(abi.Text)))
    assert [native.text(forces, cell) for cell in native.column(forces, "name")] == ["Team A", long, ""]


def test_size_fields_are_filled_in_by_the_session():
    library = FakeLibrary()
    with open_session(library) as session:
        session.stage()
        assert library.stage_size == ctypes.sizeof(abi.Stage)
        request = session.lobby_create(abi.LOBBY_SINGLE_PLAYER, "maps/a.scm", race=abi.RACE_TERRAN)
        assert (request.id, library.config.size, library.config.map, library.config.race) == (7, ctypes.sizeof(abi.LobbyConfig), b"maps/a.scm", abi.RACE_TERRAN)
        ids = session.submit([abi.command_stop([5]), abi.command_move([3, 4], 10, 20)])
    assert ids == [100, 101]
    assert library.command_size == ctypes.sizeof(abi.Command)
    move = library.submitted[1]
    assert (move.kind, move.x, move.y, move.unit_count, move.units[0], move.units[1]) == (abi.COMMAND_MOVE, 10, 20, 2, 3, 4)


def test_a_move_names_both_slots_and_the_lobby_has_twelve_slot_kinds():
    library = FakeLibrary()
    with open_session(library) as session:
        assert session.lobby_move(2, 9).id == 8
    assert library.moved == (2, 9)
    assert (len(abi.Lobby().kind), len(abi.Lobby().race), ctypes.sizeof(abi.Lobby)) == (12, 8, 32)


def test_a_match_passes_every_player_and_the_local_network_id():
    library = FakeLibrary()
    players = [native.MatchPlayer(abi.SLOT_HUMAN, 0, 3, abi.RACE_ZERG, name="one"), native.MatchPlayer(abi.SLOT_COMPUTER, 1),
               native.MatchPlayer(abi.SLOT_HUMAN, 2, 4, abi.RACE_PROTOSS, name="two"),
               native.MatchPlayer(abi.SLOT_OBSERVER, 1, 9, name="eye")]
    with open_session(library) as session:
        request = session.match_start("maps/a.scm", players, 3, seed=-1, turn_rate=12, game="cup")
    config, rows = library.match
    assert request.id == 11
    assert (config.size, config.player_size, config.player_count) == (ctypes.sizeof(abi.MatchConfig), ctypes.sizeof(abi.MatchPlayer), 4)
    assert (config.map, config.game, config.seed, config.turn_rate, config.local_network_id) == (b"maps/a.scm", b"cup", 0xFFFFFFFF, 12, 3)
    assert rows == [(abi.SLOT_HUMAN, 0, 3, abi.RACE_ZERG, b"one"), (abi.SLOT_COMPUTER, 1, 0, abi.RACE_RANDOM, b""),
                    (abi.SLOT_HUMAN, 2, 4, abi.RACE_PROTOSS, b"two"), (abi.SLOT_OBSERVER, 1, 9, abi.RACE_RANDOM, b"eye")]


def test_a_long_map_path_is_passed_on_whole_for_the_native_call_to_judge():
    library = FakeLibrary()
    with open_session(library) as session:
        session.lobby_create(abi.LOBBY_SINGLE_PLAYER, "맵" * 600)
    assert library.config.map == ("맵" * 600).encode()


def test_request_wait_timeout_returns_the_pending_outcome_and_a_gone_game_raises():
    library = FakeLibrary()
    with open_session(library) as session:
        request = native.Request(session, 9)
        library.statuses["bwr_result_wait"] = abi.STATUS_TIMEOUT
        outcome = request.wait(5)
        assert (outcome.state, outcome.message) == (abi.RESULT_PENDING, "")
        library.statuses["bwr_result_wait"] = abi.STATUS_GONE
        with pytest.raises(GameExitedError):
            request.wait(5)


def test_a_failed_request_carries_the_reason_the_game_gave():
    library = FakeLibrary()
    library.results = {9: (abi.RESULT_FAILED, "the map is not in the folder"), 10: (abi.RESULT_OK, "")}
    with open_session(library) as session:
        outcome = native.Request(session, 9).poll()
        assert (outcome.state, outcome.message) == (abi.RESULT_FAILED, "the map is not in the folder")
        assert session.result_wait(9, 5).message == "the map is not in the folder"
        assert session.result_poll(10) == native.Outcome(abi.RESULT_OK, 0, "")


def _executable(path, machine):
    header = bytearray(0x100)
    header[0x3C:0x40] = (0x80).to_bytes(4, "little")
    header[0x80:0x84] = b"PE\0\0"
    header[0x84:0x86] = machine.to_bytes(2, "little")
    path.write_bytes(header)
    return path


class StartLibrary:
    def bwr_start(self, options, pid):
        self.options = options._obj
        return abi.STATUS_OK


def test_start_game_loads_the_bwrapi_dll_of_an_x86_game(tmp_path):
    library = StartLibrary()
    native.Session.start_game(str(_executable(tmp_path / "StarCraft.exe", 0x14C)), lib=library)
    assert library.options.bwrapi == str(native.dll_path("x86")).encode()


def test_start_game_leaves_the_dll_to_the_library_for_an_x64_game(tmp_path):
    library = StartLibrary()
    native.Session.start_game(str(_executable(tmp_path / "StarCraft.exe", 0x8664)), lib=library)
    assert library.options.bwrapi is None


def test_start_game_passes_the_environment_block_and_the_other_instances_flag(tmp_path):
    library = StartLibrary()
    executable = str(_executable(tmp_path / "StarCraft.exe", 0x8664))
    native.Session.start_game(executable, "-launch", environment={"BWAPI_CONFIG_AI__AI": "bot.dll", "A": "b"},
                              other_instances=True, lib=library)
    options = library.options
    assert options.size == ctypes.sizeof(abi.StartOptions) and options.flags == abi.START_FLAG_OTHER_INSTANCES
    assert options.arguments == b"-launch"
    block = b"BWAPI_CONFIG_AI__AI=bot.dll\0A=b\0\0"
    assert ctypes.string_at(ctypes.c_void_p.from_buffer(options, abi.StartOptions.environment.offset).value, len(block)) == block
    native.Session.start_game(executable, lib=library)
    assert library.options.environment is None and library.options.flags == 0


class RefusingStartLibrary(StartLibrary):
    def bwr_start(self, options, pid):
        return abi.STATUS_OTHER_GAME

    def bwr_last_error(self, handle):
        return b"another StarCraft is already running"


def test_start_game_beside_a_running_game_raises_an_error_that_names_the_python_argument(tmp_path):
    executable = str(_executable(tmp_path / "StarCraft.exe", 0x8664))
    with pytest.raises(OtherGameError, match=r"already running \(other_instances=True\)") as error:
        native.Session.start_game(executable, lib=RefusingStartLibrary())
    assert error.value.core == "another StarCraft is already running"


def test_input_calls_pass_their_arguments_and_a_failure_raises():
    library = InputLibrary()
    with open_session(library) as session:
        session.key(0x53, abi.KEY_PRESS | abi.KEY_CONTROL)
        assert library.key == (0x53, abi.KEY_PRESS | abi.KEY_CONTROL)
        library.statuses["bwr_key"] = abi.STATUS_NO_DLL
        library.errors[0x1000] = b"no in-game DLL"
        with pytest.raises(NoInGameDllError, match="no in-game DLL"):
            session.key(0x53)


def test_replay_commands_return_the_entries_and_the_offset_to_continue_from():
    with open_session(InputLibrary()) as session:
        data, offset = session.replay_commands(40)
    assert (data, offset) == (b"\x05\x00\x00\x00\x01\x02\x0a\x0b", 140)


def test_file_requests_pass_utf8_names_and_return_their_request():
    library = InputLibrary()
    with open_session(library) as session:
        assert session.game_save("저장").id == 11 and library.saved == "저장".encode()
        assert session.file_copy("arr/units.dat", "out.dat").id == 12 and library.copied == (b"arr/units.dat", b"out.dat")


def test_config_calls_read_without_a_session():
    library = InputLibrary()
    assert native.config_string("ai", "ai", lib=library) == "Python.exe"
    assert native.config_int("starcraft", "seed", 4, lib=library) == 5
    library.statuses["bwr_config_int"] = abi.STATUS_INVALID
    library.errors[None] = b"bad key"
    with pytest.raises(NativeCallError, match="bad key"):
        native.config_int("starcraft", "seed", lib=library)


class FilterLibrary(FakeLibrary):
    def bwr_filter_set(self, handle, kind, strength, params, count):
        self.filter = (kind, strength, list(params) if params is not None else None, count)
        return self._status("bwr_filter_set")


def test_filter_set_passes_the_parameters_as_floats_and_none_when_there_are_none():
    library = FilterLibrary()
    with open_session(library) as session:
        session.filter_set(abi.FILTER_TINT, 0.5, [1, 0, 0.25, 1])
        assert library.filter == (abi.FILTER_TINT, 0.5, [1.0, 0.0, 0.25, 1.0], 4)
        session.filter_set(abi.FILTER_NONE, 0.0)
        assert library.filter == (abi.FILTER_NONE, 0.0, None, 0)
        library.statuses["bwr_filter_set"] = abi.STATUS_NOT_IN_GAME
        library.errors[0x1000] = b"no frame hook"
        with pytest.raises(NativeCallError, match="no frame hook"):
            session.filter_set(abi.FILTER_VIGNETTE, 1.0)


class MenuLibrary(FakeLibrary):
    def __init__(self):
        super().__init__()
        self.totals = []
        self.entry = "Zerg 한".encode()
        self.panel_messages = []
        self.panel_waits = []

    def bwr_menu_read(self, handle, rows, capacity, row_size, total):
        assert row_size == ctypes.sizeof(abi.MenuControl)
        size = self.totals.pop(0)
        for i in range(min(capacity, size)):
            rows[i].id = i
            rows[i].text = f"control {i}".encode()
        total._obj.value = size
        return self._status("bwr_menu_read")

    def bwr_menu_entry(self, handle, screen, id, index, text, capacity, length):
        length._obj.value = len(self.entry)
        if text is not None:
            ctypes.memmove(text, self.entry[: capacity - 1] + b"\x00", min(len(self.entry) + 1, capacity))
        return self._status("bwr_menu_entry")

    def bwr_panel_next(self, handle, panel, text, capacity, length, wait):
        self.panel_waits.append(wait)
        message = self.panel_messages.pop(0)
        if message is None:
            return abi.STATUS_TIMEOUT
        length._obj.value = len(message)
        ctypes.memmove(text, message[:capacity], min(len(message), capacity))
        return abi.STATUS_OK

    def bwr_panel_html_set(self, handle, panel, html):
        self.injected.append((panel, html))
        return self._status("bwr_panel_html_set")


def test_panel_html_set_sends_utf8_html_and_none_to_take_it_off():
    library = MenuLibrary()
    library.injected = []
    with open_session(library) as session:
        session.panel_html_set("OptionsPanel", "<p>설정</p>")
        session.panel_html_set("OptionsPanel", "")
        session.panel_html_set("OptionsPanel", None)
        library.statuses["bwr_panel_html_set"] = abi.STATUS_UNSUPPORTED
        with pytest.raises(UnsupportedError):
            session.panel_html_set("OptionsPanel", b"<p></p>")
    assert library.injected[:3] == [(b"OptionsPanel", "<p>설정</p>".encode()), (b"OptionsPanel", None), (b"OptionsPanel", None)]


def test_menu_read_reads_again_when_the_screens_grew_between_the_size_and_the_copy():
    library = MenuLibrary()
    library.totals = [1, 3, 3, 3]
    with open_session(library) as session:
        rows = session.menu_read()
    assert [(row.id, row.text) for row in rows] == [(0, "control 0"), (1, "control 1"), (2, "control 2")] and library.totals == []


def test_menu_entry_sizes_the_buffer_from_the_first_call_and_decodes_utf8():
    with open_session(MenuLibrary()) as session:
        assert session.menu_entry("GameCreate", 4, 0) == "Zerg 한"


def test_panel_next_is_none_on_timeout_and_reads_a_long_message_again_without_waiting():
    library = MenuLibrary()
    long_message = b'{"endpoint":"x","data":"' + b"a" * 5000 + b'"}'
    library.panel_messages = [None, long_message, long_message]
    with open_session(library) as session:
        assert session.panel_next("GameCreatePanel", 30) is None
        assert session.panel_next("GameCreatePanel", 30) == long_message.decode()
    assert library.panel_waits == [30, 30, 0]


def test_a_single_command_is_queued_like_a_batch_and_its_text_is_sent_as_utf8():
    library = FakeLibrary()
    command = abi.command_print_text("저그")
    with open_session(library) as session:
        ids = session.submit(command)
    assert ids == [100]
    sent = library.submitted[0]
    assert sent.kind == abi.COMMAND_PRINT_TEXT
    assert ctypes.string_at(sent.text) == "저그".encode()


def test_result_poll_reads_the_id_and_a_failure_status_raises_its_kind():
    library = FakeLibrary()
    library.results = {12: (abi.RESULT_OK, ""), 3: (abi.RESULT_EXPIRED, "left the history")}
    with open_session(library) as session:
        assert session.result_poll(12).state == abi.RESULT_OK and library.polled == 12
        assert session.result_poll(3).state == abi.RESULT_EXPIRED
        library.statuses["bwr_result_poll"] = abi.STATUS_NO_DLL
        library.errors[0x1000] = b"no in-game DLL"
        with pytest.raises(NoInGameDllError, match="no in-game DLL"):
            session.result_poll(99)


def test_a_released_lease_refuses_every_field_read():
    library = FakeLibrary()
    library.frame = abi.Frame(game_frame=42)
    with open_session(library) as session:
        lease = session.acquire()
        assert lease.game_frame == 42
        lease.release()
        for name in ("game_frame", "units"):
            with pytest.raises(ValueError, match="released"):
                getattr(lease, name)


class GameLibrary(FakeLibrary):
    def bwr_draw(self, handle, drawing):
        drawing = drawing._obj
        self.drawn = (drawing.count, drawing.text, drawing.text_bytes, drawing.colors, drawing.pixel_bytes, list(drawing.text_colors)[:2])
        self.resolution = drawing.resolution
        return self._status("bwr_draw")

    def bwr_render_wait(self, handle, timeout_ms, out_count):
        self.waited = timeout_ms
        out_count._obj.value = 9
        return self._status("bwr_render_wait")

    def bwr_image_set(self, handle, image, width, height, pixels, flags):
        self.image = (image, width, height, pixels, flags)
        return self._status("bwr_image_set")

    def bwr_image_share(self, handle, image, shared, flags):
        self.shared = (image, shared.value, flags)
        return self._status("bwr_image_share")

    def bwr_image_state(self, handle, image, out_state):
        self.state_of = image
        out_state._obj.value = abi.IMAGE_STATE_READY
        return self._status("bwr_image_state")

    def bwr_font_set(self, handle, font, spec):
        if spec is None:
            self.font = (font, None)
        else:
            spec = spec._obj
            self.font = (font, spec.size, spec.source, spec.game_font, spec.name, spec.pixel_size, spec.weight, spec.italic)
        return self._status("bwr_font_set")

    def bwr_game_font_read(self, handle, game_font, rows, capacity, row_size, total):
        assert row_size == ctypes.sizeof(abi.GameFace)
        faces = self.game_faces.pop(0)
        for index, (face, family) in enumerate(faces[:capacity]):
            rows[index].face = face
            rows[index].family = family
        total._obj.value = len(faces)
        return self._status("bwr_game_font_read")

    def bwr_text_size(self, handle, shape, shape_size, text, text_bytes, resolution, out_width, out_height):
        shape = shape._obj
        self.measured = (shape.font, shape.text_size, shape.wrap_width, shape_size, text, text_bytes, resolution)
        out_width._obj.value, out_height._obj.value = 40, 12
        return self._status("bwr_text_size")

    def bwr_input_capture(self, handle, flags, resolution, rects, rect_count):
        self.capture = (flags, resolution, list(rects) if rects is not None else None, rect_count)
        return self._status("bwr_input_capture")

    def bwr_input_poll(self, handle, events, input_size, capacity, out_count, out_lost):
        self.poll = (input_size, capacity)
        for index, (kind, x) in enumerate(self.input_events[:capacity]):
            events[index].kind, events[index].render_x = kind, x
        out_count._obj.value, out_lost._obj.value = min(len(self.input_events), capacity), 3
        return self._status("bwr_input_poll")

    def bwr_input_text(self, handle, buffer, capacity, out_length):
        text = "한글".encode()
        out_length._obj.value = len(text)
        if capacity > len(text):
            ctypes.memmove(buffer, text + b"\x00", len(text) + 1)
        return self._status("bwr_input_text")

    def bwr_ui_hide(self, handle, parts):
        self.hidden = parts
        return self._status("bwr_ui_hide")

    def bwr_menu_hide(self, handle, screen, id, hidden):
        self.menu_hidden = (screen, id, hidden)
        return self._status("bwr_menu_hide")

    def bwr_tint_set(self, handle, tints, count, size, text, text_bytes):
        self.tints = ([(tint.target, tint.target_id, tint.parts, tint.span_x, list(tint.multiply)) for tint in list(tints or [])[:count]],
                      size, bytes(text)[:text_bytes])
        return self._status("bwr_tint_set")

    def bwr_cursor_scale(self, handle, scale, anchor_x, anchor_y):
        self.cursor = (scale, anchor_x, anchor_y)
        return self._status("bwr_cursor_scale")

    def bwr_cursor_read(self, handle, out):
        self.cursor_size = out._obj.size
        out._obj.drawn, out._obj.game_right = 1, 24.0
        return self._status("bwr_cursor_read")

    def bwr_world_height(self, handle, share):
        self.share = share
        return self._status("bwr_world_height")

    def bwr_unexplored_shade(self, handle, shade):
        self.shade = shade
        return self._status("bwr_unexplored_shade")

    def bwr_target_read(self, handle, target, target_box, unit_id, screen, out):
        self.target = (target, target_box, unit_id, screen, out._obj.size)
        out._obj.shown, out._obj.game_left = 1, 12.5
        return self._status("bwr_target_read")

    def bwr_target_unwatch(self, handle, target, target_box, unit_id, screen):
        self.unwatched = (target, target_box, unit_id, screen)
        return self._status("bwr_target_unwatch")

    def bwr_image_game(self, handle, image, kind, game_id, flags):
        self.game_image = (image, kind, game_id, flags)
        return self._status("bwr_image_game")

    def bwr_picture_read(self, game, kind, ids, count, max_side, flags, out):
        self.picture_ask = (game, kind, list(ids)[:count], max_side, flags)
        status = self._status("bwr_picture_read")
        if status == abi.STATUS_OK:
            self.pixels = (ctypes.c_uint8 * 8)(*bytes([1, 2, 3, 4]) * 2)
            rows = (abi.Picture * 2)()
            rows[0].id, rows[0].status, rows[0].width, rows[0].height = 4, abi.STATUS_OK, 2, 1
            rows[0].rgba = ctypes.cast(self.pixels, ctypes.POINTER(ctypes.c_uint8))
            rows[1].id, rows[1].status = 999, abi.STATUS_INVALID
            self.rows = rows
            self.pictures = abi.Pictures(size=ctypes.sizeof(abi.Pictures), count=2, picture_size=ctypes.sizeof(abi.Picture))
            self.pictures.pictures = ctypes.cast(rows, ctypes.POINTER(abi.Picture))
            out._obj.contents = self.pictures
        return status

    def bwr_picture_release(self, pictures):
        self.released_pictures = ctypes.addressof(pictures.contents)

    def bwr_events_subscribe(self, handle, kinds):
        self.followed = kinds
        return self._status("bwr_events_subscribe")

    def bwr_events_poll(self, handle, events, event_size, capacity, out_count, out_lost):
        self.event_poll = (event_size, capacity)
        for index, (kind, unit) in enumerate(self.queued_events[:capacity]):
            events[index].kind, events[index].unit = kind, unit
        out_count._obj.value, out_lost._obj.value = min(len(self.queued_events), capacity), 5
        return self._status("bwr_events_poll")

    def bwr_sound_set(self, handle, sound, data, size):
        self.sound = (sound, data, size)
        return self._status("bwr_sound_set")

    def bwr_sound_play(self, handle, sound, volume, pan, flags, out_voice):
        self.played = (sound, volume, pan, flags)
        out_voice._obj.value = 17
        return self._status("bwr_sound_play")

    def bwr_sound_stop(self, handle, voice):
        self.stopped = voice
        return self._status("bwr_sound_stop")

    def bwr_sound_rule(self, handle, game_sound, action, value, sound):
        self.rule = (game_sound, action, value, sound)
        return self._status("bwr_sound_rule")

    def bwr_chat_capture(self, handle, enable):
        self.capturing = enable
        return self._status("bwr_chat_capture")

    def bwr_chat_next(self, handle, out, text, capacity, length):
        out._obj.kind, out._obj.player, line = self.lines[0]
        length._obj.value = len(line)
        if out._obj.kind and len(line) < capacity:
            ctypes.memmove(text, line + b"\x00", len(line) + 1)
            self.lines.pop(0)
        elif not out._obj.kind:
            self.lines.pop(0)
        return self._status("bwr_chat_next")

    def bwr_config_apply(self, handle, out):
        out._obj.value = 21
        return self._status("bwr_config_apply")

    def bwr_dat_read(self, game, sources, out):
        self.dat_ask = (game, sources)
        status = self._status("bwr_dat_read")
        if status == abi.STATUS_OK:
            out._obj.contents = self.frame
        return status

    def bwr_acquire_last(self, handle, out):
        status = self._status("bwr_acquire_last")
        if status == abi.STATUS_OK:
            out._obj.contents = self.frame
        return status


def test_draw_passes_the_shapes_text_and_pixels_and_no_shapes_clears():
    library = GameLibrary()
    shape = abi.Shape(kind=abi.SHAPE_TEXT, x1=1, y1=2, data_offset=0, data_len=2)
    with open_session(library) as session:
        session.draw([shape], text="hi", pixels=b"\x00" * 4, text_colors=[7, 8])
        assert library.drawn == (1, b"hi", 2, abi.COLORS_RGBA, 4, [7, 8])
        session.draw()
        assert library.drawn[:2] == (0, b"")


def test_draw_passes_the_resolution_and_defaults_to_the_game_screen():
    library = GameLibrary()
    with open_session(library) as session:
        session.draw()
        assert library.resolution == abi.RESOLUTION_GAME
        session.draw(resolution=abi.RESOLUTION_RENDER)
        assert library.resolution == abi.RESOLUTION_RENDER


def test_image_set_passes_the_pixels_and_none_removes_the_image():
    library = GameLibrary()
    with open_session(library) as session:
        session.image_set(3, 2, 1, b"\x01" * 8)
        assert library.image == (3, 2, 1, b"\x01" * 8, 0)
        session.image_set(3, 2, 1, b"\x01" * 8, abi.IMAGE_FLAG_PREMULTIPLIED | abi.IMAGE_FLAG_NEAREST)
        assert library.image[4] == abi.IMAGE_FLAG_PREMULTIPLIED | abi.IMAGE_FLAG_NEAREST
        session.image_set(3)
        assert library.image == (3, 0, 0, None, 0)
        session.image_set(3, 2, 1, b"")
        assert library.image == (3, 2, 1, None, 0)
        with pytest.raises(ValueError, match="4 bytes"):
            session.image_set(3, 2, 2, b"\x00" * 15)


def test_image_share_passes_the_handle_and_a_refused_texture_is_a_failed_call():
    library = GameLibrary()
    with open_session(library) as session:
        session.image_share(7, 0x1234, abi.IMAGE_FLAG_PREMULTIPLIED)
        assert library.shared == (7, 0x1234, abi.IMAGE_FLAG_PREMULTIPLIED)
        library.statuses["bwr_image_share"] = abi.STATUS_FAILED
        library.errors[0x1000] = b"the device cannot open the texture"
        with pytest.raises(CallFailedError, match="texture"):
            session.image_share(7, 0x1234)


def test_image_state_reads_the_state_of_the_image_number():
    library = GameLibrary()
    with open_session(library) as session:
        assert session.image_state(4) == abi.IMAGE_STATE_READY
        assert library.state_of == 4


def test_font_set_passes_the_source_and_its_name_as_utf8_and_no_source_removes_the_font():
    library = GameLibrary()
    size = ctypes.sizeof(abi.Font)
    with open_session(library) as session:
        session.font_set(2, abi.FONT_SOURCE_SYSTEM, "맑은 고딕", 18.5, 700, True)
        assert library.font == (2, size, abi.FONT_SOURCE_SYSTEM, 0, "맑은 고딕".encode(), 18.5, 700, 1)
        session.font_set(3, abi.FONT_SOURCE_GAME, pixel_size=20.0, game_font=1)
        assert library.font == (3, size, abi.FONT_SOURCE_GAME, 1, None, 20.0, 0, 0)
        session.font_set(2)
        assert library.font == (2, None)
        library.statuses["bwr_font_set"] = abi.STATUS_FAILED
        library.errors[0x1000] = b"no family has the name"
        with pytest.raises(CallFailedError, match="family"):
            session.font_set(2, abi.FONT_SOURCE_SYSTEM, "Nope", 12)


def test_game_font_read_reads_again_when_the_faces_grew_between_the_size_and_the_copy():
    library = GameLibrary()
    library.game_faces = [[(0, b"Blizzard")]] + [[(1, b"Kostar"), (0, b"Blizzard")]] * 3
    with open_session(library) as session:
        faces = session.game_font_read(1)
    assert [(face.face, face.family) for face in faces] == [(1, "Kostar"), (0, "Blizzard")] and library.game_faces == []


def test_text_size_passes_the_shape_and_returns_the_width_and_height_in_the_resolutions_pixels():
    library = GameLibrary()
    with open_session(library) as session:
        shape = abi.Shape(font=2, text_size=1, wrap_width=100)
        assert session.text_size("badge", shape, abi.RESOLUTION_RENDER) == (40, 12)
        assert library.measured == (2, 1, 100, ctypes.sizeof(abi.Shape), b"badge", 5, abi.RESOLUTION_RENDER)
        session.text_size("badge")
        assert library.measured[:3] == (0, 0, 0)
        library.statuses["bwr_text_size"] = abi.STATUS_UNSUPPORTED
        with pytest.raises(UnsupportedError):
            session.text_size("badge")


def test_render_wait_returns_the_screen_update_count_and_none_on_timeout():
    library = GameLibrary()
    with open_session(library) as session:
        assert session.render_wait(50) == 9
        assert library.waited == 50
        library.statuses["bwr_render_wait"] = abi.STATUS_TIMEOUT
        assert session.render_wait(50) is None
        with pytest.raises(ValueError):
            session.render_wait(-1)


def test_input_capture_flattens_the_rectangles_and_no_rectangles_pass_none():
    library = GameLibrary()
    with open_session(library) as session:
        session.input_capture(abi.CAPTURE_FLAG_WATCH, [(1, 2, 3, 4), (5, 6, 7, 8)], abi.RESOLUTION_RENDER)
        assert library.capture == (abi.CAPTURE_FLAG_WATCH, abi.RESOLUTION_RENDER, [1, 2, 3, 4, 5, 6, 7, 8], 2)
        session.input_capture()
        assert library.capture == (0, abi.RESOLUTION_GAME, None, 0)
        library.statuses["bwr_input_capture"] = abi.STATUS_NO_DLL
        with pytest.raises(NoInGameDllError):
            session.input_capture(abi.CAPTURE_FLAG_MOUSE)


def test_input_poll_returns_the_events_and_the_lost_count_and_input_text_decodes_utf8():
    library = GameLibrary()
    library.input_events = [(abi.INPUT_MOUSE_DOWN, 10.5), (abi.INPUT_IME_RESULT, 0.0)]
    with open_session(library) as session:
        events, lost = session.input_poll(8)
        assert library.poll == (ctypes.sizeof(abi.Input), 8)
        assert [(event.kind, event.render_x) for event in events] == [(abi.INPUT_MOUSE_DOWN, 10.5), (abi.INPUT_IME_RESULT, 0.0)]
        assert lost == 3
        assert session.input_text() == "한글"


def test_the_screen_part_calls_pass_their_arguments():
    library = GameLibrary()
    with open_session(library) as session:
        session.ui_hide(abi.PART_HUD | abi.PART_CURSOR)
        assert library.hidden == abi.PART_HUD | abi.PART_CURSOR
        session.menu_hide("IDD_OPTIONS_POPUP", 1)
        assert library.menu_hidden == (b"IDD_OPTIONS_POPUP", 1, 1)
        session.menu_hide("IDD_OPTIONS_POPUP", 1, hidden=False)
        assert library.menu_hidden == (b"IDD_OPTIONS_POPUP", 1, 0)
        unit = abi.Tint(target=abi.TARGET_UNIT, target_id=5, multiply=(1, 0.5, 0.5, 1))
        slot = abi.Tint(target=abi.TARGET_CONTROL, target_id=2, target_name_len=8, span_x=0.25, span_y=1, parts=abi.PART_TEXT, multiply=(2, 2, 2, 1))
        session.tint_set([unit, slot], text="StatData")
        assert library.tints == ([(abi.TARGET_UNIT, 5, 0, 0.0, [1.0, 0.5, 0.5, 1.0]), (abi.TARGET_CONTROL, 2, abi.PART_TEXT, 0.25, [2.0, 2.0, 2.0, 1.0])],
                                 ctypes.sizeof(abi.Tint), b"StatData")
        session.tint_set()
        assert library.tints == ([], ctypes.sizeof(abi.Tint), b"")
        session.cursor_scale(2.0, 0.5, 0.5)
        assert library.cursor == (2.0, 0.5, 0.5)
        cursor = session.cursor_read()
        assert library.cursor_size == ctypes.sizeof(abi.Cursor)
        assert (cursor.drawn, cursor.game_right) == (1, 24.0)
        session.world_height(1.0)
        assert library.share == 1.0
        session.unexplored_shade(0.5)
        assert library.shade == 0.5
        library.statuses["bwr_cursor_scale"] = abi.STATUS_UNSUPPORTED
        with pytest.raises(UnsupportedError):
            session.cursor_scale(2.0)


def test_target_read_passes_the_target_and_the_menu_screen_as_utf8_and_returns_the_rectangle():
    library = GameLibrary()
    with open_session(library) as session:
        rect = session.target_read(abi.TARGET_CONTROL, id=-3, screen="StatData")
        assert library.target == (abi.TARGET_CONTROL, abi.TARGET_BOX_COLLISION, -3, b"StatData", ctypes.sizeof(abi.TargetRect))
        assert (rect.shown, rect.game_left) == (1, 12.5)
        session.target_read(abi.TARGET_UNIT, abi.TARGET_BOX_PICTURE, 77)
        assert library.target[:4] == (abi.TARGET_UNIT, abi.TARGET_BOX_PICTURE, 77, None)
        library.statuses["bwr_target_read"] = abi.STATUS_FAILED
        with pytest.raises(CallFailedError):
            session.target_read(abi.TARGET_MINIMAP)
        session.target_unwatch(abi.TARGET_CONTROL, id=-3, screen="StatData")
        assert library.unwatched == (abi.TARGET_CONTROL, abi.TARGET_BOX_COLLISION, -3, b"StatData")


def test_image_game_passes_the_kind_and_the_picture_id():
    library = GameLibrary()
    with open_session(library) as session:
        session.image_game(5, abi.GAME_IMAGE_WIREFRAME, 37, abi.IMAGE_FLAG_NEAREST)
        assert library.game_image == (5, abi.GAME_IMAGE_WIREFRAME, 37, abi.IMAGE_FLAG_NEAREST)
        library.statuses["bwr_image_game"] = abi.STATUS_INVALID
        with pytest.raises(NativeCallError) as failure:
            session.image_game(5, 99, 0)
        assert failure.value.status == abi.STATUS_INVALID


def test_picture_read_needs_no_session_copies_each_picture_out_and_releases_them():
    library = GameLibrary()
    pictures = native.picture_read("C:/Games/StarCraft/x86_64/StarCraft.exe", abi.GAME_IMAGE_COMMAND_ICON, [4, 999], max_side=48, flags=abi.IMAGE_FLAG_TINT, lib=library)
    assert library.picture_ask == (b"C:/Games/StarCraft/x86_64/StarCraft.exe", abi.GAME_IMAGE_COMMAND_ICON, [4, 999], 48, abi.IMAGE_FLAG_TINT)
    assert pictures == [native.GamePicture(4, abi.STATUS_OK, 2, 1, bytes([1, 2, 3, 4]) * 2), native.GamePicture(999, abi.STATUS_INVALID, 0, 0, b"")]
    assert library.released_pictures == ctypes.addressof(library.pictures)
    library.statuses["bwr_picture_read"] = abi.STATUS_FAILED
    with pytest.raises(CallFailedError):
        native.picture_read(None, abi.GAME_IMAGE_UNIT, range(3), lib=library)
    assert library.picture_ask[0] is None


def test_events_subscribe_passes_the_mask_and_game_sounds_without_the_capability_are_unsupported():
    library = GameLibrary()
    with open_session(library) as session:
        session.events_subscribe(1 << abi.EVENT_UNIT_DESTROY | 1 << abi.EVENT_UNDER_ATTACK)
        assert library.followed == 1 << 13 | 1 << 30
        library.statuses["bwr_events_subscribe"] = abi.STATUS_UNSUPPORTED
        with pytest.raises(UnsupportedError):
            session.events_subscribe(1 << abi.EVENT_GAME_SOUND)


def test_events_poll_returns_the_events_and_the_lost_count():
    library = GameLibrary()
    library.queued_events = [(abi.EVENT_UNIT_DESTROY, 9), (abi.EVENT_UNDER_ATTACK, 4)]
    with open_session(library) as session:
        events, lost = session.events_poll(8)
        assert library.event_poll == (ctypes.sizeof(abi.Event), 8)
        assert [(event.kind, event.unit) for event in events] == [(abi.EVENT_UNIT_DESTROY, 9), (abi.EVENT_UNDER_ATTACK, 4)]
        assert lost == 5
        assert session.events_poll(1)[0][0].unit == 9


def test_sound_calls_pass_the_file_the_playing_values_and_the_rule():
    library = GameLibrary()
    with open_session(library) as session:
        session.sound_set(3, b"RIFFdata")
        assert library.sound == (3, b"RIFFdata", 8)
        session.sound_set(3)
        assert library.sound == (3, None, 0)
        assert session.sound_play(3, 0.5, -1.0, abi.SOUND_FLAG_LOOP) == 17
        assert library.played == (3, 0.5, -1.0, abi.SOUND_FLAG_LOOP)
        session.sound_stop(17)
        assert library.stopped == 17
        session.sound_stop()
        assert library.stopped == 0xFFFFFFFF
        session.sound_rule(12, abi.SOUND_RULE_REPLACE, 0.5, 3)
        assert library.rule == (12, abi.SOUND_RULE_REPLACE, 0.5, 3)
        library.statuses["bwr_sound_rule"] = abi.STATUS_UNSUPPORTED
        with pytest.raises(UnsupportedError):
            session.sound_rule(12, abi.SOUND_RULE_MUTE)


def test_chat_lines_come_one_at_a_time_and_none_when_none_waits():
    library = GameLibrary()
    library.lines = [(abi.CHAT_RECEIVED, 3, b"gg"), (0, 0, b"")]
    with open_session(library) as session:
        session.chat_capture()
        assert library.capturing == 1
        assert session.chat_next() == native.ChatLine(abi.CHAT_RECEIVED, 3, "gg")
        assert session.chat_next() is None


def test_a_chat_line_longer_than_the_buffer_is_read_again_with_a_bigger_one():
    library = GameLibrary()
    library.lines = [(abi.CHAT_SENT, 0xFFFFFFFF, b"x" * 300)]
    with open_session(library) as session:
        assert session.chat_next().text == "x" * 300 and library.lines == []


def test_config_apply_is_a_request_and_a_session_that_cannot_draw_raises_unsupported():
    library = GameLibrary()
    with open_session(library) as session:
        assert session.config_apply().id == 21
        library.statuses["bwr_draw"] = abi.STATUS_UNSUPPORTED
        library.errors[0x1000] = b"the session is not from bwr_open_self"
        with pytest.raises(UnsupportedError, match="bwr_open_self"):
            session.draw()


def test_the_last_frame_of_a_finished_match_is_a_lease_and_none_before_any_ended():
    library = GameLibrary()
    library.frame = abi.Frame(game_frame=9000)
    with open_session(library) as session:
        with session.acquire_last() as lease:
            assert lease.game_frame == 9000
        library.statuses["bwr_acquire_last"] = abi.STATUS_NOT_IN_GAME
        assert session.acquire_last() is None
    assert library.calls.count("bwr_release") == 1


def test_dat_read_needs_no_session_and_hands_the_tables_out_as_a_lease():
    library = GameLibrary()
    library.frame = abi.Frame(sources=abi.SOURCE_DAT_TECH)
    with native.dat_read("C:/Games/StarCraft/x86_64/StarCraft.exe", abi.SOURCE_DAT_TECH, lib=library) as lease:
        assert lease.sources == abi.SOURCE_DAT_TECH
    assert library.dat_ask == (b"C:/Games/StarCraft/x86_64/StarCraft.exe", abi.SOURCE_DAT_TECH)
    assert library.calls.count("bwr_release") == 1
    library.statuses["bwr_dat_read"] = abi.STATUS_FAILED
    with pytest.raises(CallFailedError):
        native.dat_read(None, abi.SOURCE_DAT_UNITS, lib=library)
    assert library.dat_ask[0] is None


def test_attach_stops_at_once_when_the_game_is_gone(monkeypatch):
    library = FakeLibrary()
    library.statuses["bwr_inject"] = abi.STATUS_GONE
    monkeypatch.setattr(native, "process_arch", lambda pid: native.NATIVE_ARCH)
    monkeypatch.setattr(native.time, "sleep", lambda seconds: pytest.fail("a gone game is not retried"))
    with pytest.raises(GameExitedError):
        native.Session.attach(1234, lib=library)
    assert library.calls.count("bwr_inject") == 1


def test_attach_to_a_process_that_cannot_be_opened_is_answered_by_the_injection(monkeypatch):
    library = FakeLibrary()
    library.statuses["bwr_inject"] = abi.STATUS_GONE

    def no_process(pid):
        raise LaunchError("cannot open process")

    monkeypatch.setattr(native, "process_arch", no_process)
    with pytest.raises(GameExitedError):
        native.Session.attach(1234, lib=library)
    assert library.calls.count("bwr_inject") == 1


def test_attach_injects_the_dll_of_the_games_width_and_waits_for_commands(monkeypatch):
    library = FakeLibrary()
    failures = [abi.STATUS_FAILED]
    original = library.bwr_inject

    def inject(pid, module, export_name):
        status = original(pid, module, export_name)
        return failures.pop() if failures else status

    library.bwr_inject = inject
    library.errors[None] = b"no window"
    monkeypatch.setattr(native, "process_arch", lambda pid: "x86")
    pauses = []
    monkeypatch.setattr(native.time, "sleep", pauses.append)
    with native.Session.attach(1234, lib=library, interval_ms=250) as session:
        assert session.capabilities() & abi.CAP_COMMANDS
    assert pauses == [0.25]
    assert library.injected == (1234, str(native.dll_path("x86")).encode(), None)
