# BWRAPI Python 안내 (`bwrapi.native`)

[English](PYTHON.md)

`bwrapi.dll`의 공개 C ABI 1.0으로 Python에서 StarCraft: Remastered(x64 게임과 x86 게임)를 읽고 명령을 보내는 법이다. 함수마다 하는 일, 상태 코드, 모든 열은 [C ABI 레퍼런스](C-ABI.md)에 있다. 하려는 일에 맞는 호출을 찾으려면 [Find a call by task](C-ABI.md#find-a-call-by-task) 표부터 보라. [도구 만들기](BUILDING-TOOLS.ko.md)는 게임을 켜는 것부터 경기 결과까지 프로그램 하나를 따라간다. .NET 바인딩은 [`dotnet/BwrApi.Client`](../dotnet/BwrApi.Client/README.ko.md)에, Python으로 만드는 BWAPI 4.4 봇은 [봇용 Python 안내](../bwapi/docs/PYTHON.ko.md)에 있다.

- `bwrapi.native`는 `bwrapi.dll`의 ABI 1.0 선언을 그대로 담고, 흔한 호출 위에 얇은 `Session` 층을 얹는다. 게임 규칙은 더하지 않는다.
- 게임에 연결하는 것은 Windows에서만 된다.

## 1. 설치

Windows의 64비트 Python 3.11 이상이 필요하다. 32비트 Python은 그렇다고 알리는 오류로 거절한다. 64비트 Python은 x86 게임과 x64 게임을 모두 다룬다. 소스 체크아웃에서 `pip install ./python`은 동작하는 패키지를 주지 않는다. 네이티브 파일이 든 휠은 `cargo xtask package`에서 나온다([CONTRIBUTING.md](../CONTRIBUTING.ko.md#빌드와-시험)).

```powershell
pip install bwrapi
python -c "from bwrapi import native; print(native.games())"
```

`native.games()`는 실행 중인 게임을 나열한다. 패키지에는 x64 게임과 x86 게임용 `bwrapi.dll`과 `bwrapi-inject.exe`가 들어 있다. `native.dll_path(arch)`와 `native.injector_path(arch)`가 그 경로를 준다(`arch`는 `"x64"` 또는 `"x86"`). 예제는 설치된 패키지에 없고 [examples/python](../examples/python)에 있다.

## 2. 게임 읽기

`bwrapi.native`는 `bwrapi.dll`의 C ABI를 ctypes용으로 바인딩한다. `Session`과 `FrameLease`가 Python 프로그램이 하는 모든 호출을 감싸고, 나머지에는 원래 함수가 있다. 아래 예제를 그대로 실행할 수 있는 전체 버전은 [`examples/python/abi_read_units.py`](../examples/python/abi_read_units.py)다.

```python
from bwrapi import native

abi = native.abi

with native.Session.open(pid) as session:      # loads the package's bwrapi.dll and opens the game
    session.subscribe(abi.SOURCE_UNITS)
    while not session.step(1000):              # False: no newer frame yet, or no match is running
        pass
    lease = session.acquire()                  # None when no match is running
    if lease is not None:
        with lease as frame:                   # released at the end of the block
            units = frame.units                # None when the frame does not carry this source
            if units is not None:
                owners = native.column(units, "owner")
                mine = sum(1 for row in range(units.rows) if owners[row] == frame.local_player)
                print(f"frame {frame.game_frame}: {units.rows} units, {mine} mine")
```

**Session.**

- `native.Session.open(pid)`는 프로세스 ID가 `pid`인 실행 중인 게임을 연다. `native.games()`가 실행 중인 게임을 나열한다. `lib`를 주지 않으면 `native.load()`로 `bwrapi.dll`을 적재한다. `native.load()`는 패키지의 `bwrapi.dll`을 쓴다. 패키지의 네이티브 파일이 없는 소스 체크아웃에서는 `cargo xtask build`가 `build\cargo\release`에 남긴 것을 쓴다. 64비트 Python에서만 되고(32비트 Python은 그렇다고 알리는 `NativeLibraryError`를 낸다), 그 Python이 x86 게임과 x64 게임을 모두 읽고 켠다.
- `Session.attach(pid, timeout_ms=30_000)`는 명령을 받는 실행 중인 게임에 세션을 연다. 게임에 패키지의 `bwrapi.dll`이 없으면 게임의 비트 수에 맞는 것을 넣고, 설치될 때까지 기다린다. `Session.open_with_commands(pid, timeout_ms)`는 기다리기만 한다. DLL을 다른 곳(`start_game`, launcher)에서 받는 게임용이다. 둘 다 `interval_ms`(기본 100)마다 확인한다.
- 세션은 `with` 블록에서 쓰거나 `close()`를 부른다. 세션 하나는 한 번에 한 스레드에서 쓴다.
- **시간 제한은 밀리초**다. `bwrapi.native` 어디서나 그렇다. 기다리는 호출은 모두 `timeout_ms`를 받는다(`step(1000)`, `result_wait(id, 1000)`, `Request.wait(60_000)`). .NET 바인딩은 대신 `TimeSpan`을 받는다.
- `step(timeout_ms)`는 마지막으로 가져온 것보다 새 게임 frame을 기다린다. 있으면 `True`를, 시간이 지났거나 경기가 돌고 있지 않으면 `False`를 돌려준다.
- `acquire()`는 구독한 source를 `FrameLease`로 읽거나, 경기가 돌고 있지 않으면 `None`을 돌려준다.
- `acquire_last()`는 마지막으로 끝난 경기에서 게임이 게시한 마지막 frame을 돌려주므로(경기가 끝난 적이 없으면 `None`), 경기 결과를 끝난 뒤에도 읽을 수 있다. [`examples/python/abi_match_result.py`](../examples/python/abi_match_result.py)는 경기가 끝나기 전에 `SOURCE_PLAYERS | SOURCE_GAME`을 구독하고 그 frame에서 `victory`와 `local_result`를 읽는다. 경기마다 한 번 읽는 표(지형에서 trigger까지)는 거기에 없다.
- `native.dat_read(game, sources)`는 DAT 표(`SOURCE_DAT_UNITS`부터 `SOURCE_DAT_ORDERS`까지)를 게임 설치의 데이터 파일에서 `FrameLease`로 읽는다. 세션, 실행 중인 게임, 게임 안 DLL이 필요 없다. 그 값은 파일 자체의 값이며 경기가 일으키는 변경은 들어 있지 않다([`bwr_dat_read`](C-ABI.md#bwr_dat_read)).
- 읽기에는 게임에 아무것도 필요 없다. 게임 안 DLL이 없으면 세션은 내 프로세스에서 게임의 메모리를 읽는다.

**Frame lease.**

- 표는 `abi.Frame`의 필드 이름으로 읽고(`frame.units`, `frame.players`), frame이 그 source를 싣지 않으면 `None`이다. 헤더 필드(`game_frame`, `local_player`, `sources`, `match_id`)는 평범한 값으로 읽는다. `lease.frame`은 원래 `abi.Frame`이다.
- `native.column(table, name)`은 열 하나를 frame 메모리 위의 `table.rows`개짜리 ctypes 배열로 복사 없이 돌려준다(NULL 열이면 `None`). `memoryview(column)`과 `numpy.frombuffer`로도 읽는다.
- 표와 열은 frame의 메모리를 가리킨다. **lease를 놓은 뒤에는 읽지 마라**(`with` 블록의 끝이나 `release()`). 놓은 lease의 필드를 읽으면 `ValueError`가 난다. 간직할 것은 Python 값으로 복사하라.
- `release()`도 `with` 블록도 거치지 않은 lease는 그것과 거기서 읽은 것이 모두 수집될 때 놓인다. `lease.frame`, 표, 표에서 읽은 행과 열 포인터, `native.column`의 배열과 그 위의 `memoryview`·`numpy.frombuffer`가 lease를 붙잡으므로 `session.acquire().units`는 들고 있는 동안 읽을 수 있다.

## 3. 오류

패키지의 모든 예외는 `bwrapi.errors.BwrapiError`에서 나온다.

| 예외 | 발생 조건 |
|---|---|
| `LaunchError` | 게임 실행 파일이나 프로세스의 비트 수를 읽지 못했다(`Session.start_game`, `Session.attach`). 파일이 x64나 x86 Windows 실행 파일이 아니거나 프로세스를 열 수 없다 |
| `NativeLibraryError` | `bwrapi.dll`을 적재할 수 없거나, 그 C ABI 메이저 버전이 패키지가 맞춰 빌드된 것과 다르다 |
| `NativeCallError` | `Session` 호출이 실패했다. `status`는 C ABI 상태다. 하위 클래스는 아래에 있다 |

호출이 실패하면 `bwrapi.errors.NativeCallError`나 그 상태에 맞는 하위 클래스가 발생한다. `status`는 `STATUS_*` 값이고, 메시지는 그 호출의 `bwr_last_error`다.

| 예외 | 상태 | 뜻 |
|---|---|---|
| `GameExitedError` | `STATUS_GONE` | 게임 프로세스가 끝났다. 세션에서 더는 아무것도 되지 않는다. 재시도 루프를 끝내는 것은 이것뿐이다 |
| `CallFailedError` | `STATUS_FAILED` | 호출을 시도했으나 내 쪽이 아닌 이유로 실패했다. 메시지가 이유를 말한다(열 수 없는 프로세스, 아직 없는 창이나 패널, 닫힌 메뉴 화면). 그 이유가 바뀌면 다시 해서 될 수 있다 |
| `UnsupportedError` | `STATUS_UNSUPPORTED` | 이 세션, 게임, 시스템은 그것을 할 수 없고, 다시 불러도 바뀌지 않는다. 게임 안 네이티브 모듈이 필요한 호출, 또는 Windows가 아닌 시스템 |
| `NoInGameDllError` | `STATUS_NO_DLL` | 게임에 아직 게임 안 DLL이 없거나, 이 패키지와 다른 판의 DLL이 있다. `CAP_COMMANDS`를 기다리거나 `attach`로 넣어라 |
| `OtherGameError` | `STATUS_OTHER_GAME` | `start_game`이 다른 StarCraft가 돌고 있는 것을 보고 아무것도 켜지 않았다. 옆에 켠 게임은 바로 끝나기 때문이다. 그 게임을 닫거나 `other_instances=True`를 줘라 |
| `NativeCallError` | 그 밖의 것 | `STATUS_UNSUPPORTED_BUILD`, `STATUS_INSTALL_FAILED`, `STATUS_BUSY`, `STATUS_INVALID`, ... |

`step`과 `acquire`는 "경기 없음"과 시간 초과라는 정상 경우에는 `False`와 `None`을 돌려주고, 게임 프로세스가 사라졌으면 `GameExitedError`를 낸다. `acquire`는 frame을 지금 읽지 못했을 때 `STATUS_TIMEOUT`으로 예외를 낸다. 다시 불러라. 메시지와 조치: [문제 해결](TROUBLESHOOTING.ko.md#c-abi와-바인딩).

## 4. 명령

**이 세션이 할 수 있는 것.** `session.capabilities()`는 `CAP_*` 비트를 돌려준다. 비트가 필요한 호출은 그 비트가 0인 동안 실패하고, 그 상태의 예외를 낸다. 비트와 그것이 필요한 것: [도구 만들기, 이 세션이 할 수 있는 것](BUILDING-TOOLS.ko.md#이-세션이-할-수-있는-일).

명령에는 게임에 게임 안 DLL이 있어야 한다(`CAP_COMMANDS`. 없으면 `NoInGameDllError`). `attach`와 `start_game`이 DLL을 넣고, `bwrapi-inject.exe`를 비롯해 DLL을 적재하는 어떤 프로그램도 넣는다. DLL이 들어오기 전에 연 세션은 DLL이 들어온 뒤 명령을 보내며, 명령에는 가져온 frame이 필요 없다.

```python
(command_id,) = session.submit(abi.command_move([unit_id], 1024, 768))
outcome = session.result_wait(command_id, 1000)  # outcome.state: abi.RESULT_OK once the game's command functions ran
```

- `abi.command_<kind>(...)`는 종류별 `abi.Command`를 그 종류가 읽는 필드로 만든다. 바인딩과 함께 생성된다(`command_move(units, x, y, flags=0)`, `command_select(units)`, `command_group_set(group)`, `command_leave()`, `command_print_text(text)`, ...). `units`가 빈 order는 로컬 플레이어가 선택한 유닛에게 간다. `command_select`, `command_group_set`, `command_group_select`는 플레이어의 클릭과 키처럼 선택하고, 부대를 지정하고, 부르며, 같은 패킷을 보낸다. 부대는 `command_group_set`의 다음 frame에 바뀌므로 그것을 부르는 것은 나중 frame에서 하라. `SOURCE_GROUPS`가 부대를 읽는다([`examples/python/abi_groups.py`](../examples/python/abi_groups.py)).
- `submit`은 명령 하나나 열을 받고 그 id를 순서대로 돌려준다.
- `result_poll(id)`와 `result_wait(id, timeout_ms)`는 명령 id나 요청 id의 `Outcome(state, frame_hint, message)`를 돌려준다. `state`는 `RESULT_*` 값이다. frame 경계가 명령을 실행할 때까지는 `RESULT_PENDING`, 그다음 `RESULT_OK`, `RESULT_FAILED`, `RESULT_UNAVAILABLE`, `RESULT_NOT_EXECUTED`, 또는 게임이 id를 버렸으면 `RESULT_EXPIRED`다(게임은 가장 새 명령 id 1024개와 끝나지 않은 요청을 몇 개든 전부 둔다. 끝난 요청의 결과는 게시한 세션이 열려 있고 아무 세션도 읽지 않은 동안 남고, 읽혔거나 그 세션이 닫힌 뒤에는 그런 결과가 64개보다 많아질 때까지 남는다). `message`는 상태가 대기도 OK도 아닐 때의 이유다(`result_message(id)`도 같다). 문장이며, 요청이면 게임이 띄운 글이다.

## 5. 게임 켜기와 그 로비

DLL이 게임에 어떻게 들어갔는지가 아니라 capability와 stage를 기다려라. 그대로 실행할 수 있는 전체 버전은 [`examples/python/abi_lobby.py`](../examples/python/abi_lobby.py)(게임 하나와 경기)와 [`examples/python/abi_start_instances.py`](../examples/python/abi_start_instances.py)(게임 여러 개)다.

```python
pid = native.Session.start_game(game_exe)    # starts StarCraft with bwrapi.dll loaded
with native.Session.open_with_commands(pid, 120_000) as session:
    # poll until session.stage() is STAGE_MENU with STAGE_FLAG_IMAGES_READY in its flags
    outcome = session.lobby_create(abi.LOBBY_SINGLE_PLAYER, "maps/(2)Boxer.scm", race=abi.RACE_TERRAN).wait(60_000)
    # outcome.state == abi.RESULT_OK once the lobby shows; outcome.message says why it failed
    session.lobby_start().wait(60_000)                  # the match runs
```

`start_game`은 게임의 비트 수에 맞는 패키지의 `bwrapi.dll`을 적재하므로 64비트 Python도 x86 게임을 켠다. 다른 파일을 적재하려면 `bwrapi=`를 줘라. `environment={"BWAPI_CONFIG_AUTO_MENU__MAP": ...}`는 그 게임의 환경에 변수를 더한다. 게임 여러 개가 각자 자기 `bwapi.ini` 설정을 받는 방법이 이것이다. `other_instances=True`는 같은 실행 파일의 다른 게임이 돌고 있어도 게임을 켜게 한다. `session.config_apply().wait(...)`는 게임 안 DLL이 `bwapi.ini`를 게임에 적용하게 한다(`auto_menu`, seed, 속도, 리플레이 저장 키). 게임을 직접 켠 프로그램은 이것을 요청하고, BWAPI server는 스스로 요청한다. 리플레이 저장 이름이나 seed 덮어쓰기에 필요한 detour가 서 있지 않으면 그 detour를 밝히며 `RESULT_FAILED`로 끝난다. 나머지는 적용되고, 다시 부르면 그 detour를 다시 시도한다.

- `lobby_create`, `lobby_set_slot`, `lobby_move`, `lobby_start`, `lobby_cancel`, `match_start`, `menu_press`, `menu_select`, `game_save`, `file_copy`, `config_apply`는 `Request`를 돌려준다. `wait(timeout_ms)`와 `poll()`이 그 `Outcome`을 돌려준다. `RESULT_OK`는 그 효과가 게임에 보인다는 뜻이고, `RESULT_EXPIRED`는 게임이 그 결과를 더는 두지 않는다는 뜻이다. 종족은 `abi.RACE_ZERG`, `RACE_TERRAN`, `RACE_PROTOSS`, `RACE_RANDOM`이다.
- 로비에는 슬롯이 12개 있다. 플레이어 슬롯 0~7, 그다음 관전자 슬롯 8~11이다(관전자 슬롯이 없는 로비에서는 `SLOT_NONE`, 열려 있으면 `SLOT_OBSERVER_OPEN`, 플레이어가 보고 있으면 `SLOT_OBSERVER`). `lobby_read().local_slot`은 로컬 플레이어의 슬롯이다. 네트워크 로비의 방장은 `lobby_set_slot(slot, SLOT_OPEN | SLOT_CLOSED, race)`로 관전자 슬롯을 열고 닫고, `lobby_move(from_slot, to_slot)`로 플레이어를 옮긴다. 방장은 아무 플레이어나, 들어온 플레이어는 자기만, 플레이어 슬롯과 관전자 슬롯 사이에서 옮긴다.
- `stage()`, `capabilities()`, `lobby_read()`, `menu_read()`(`text`를 디코드한 `MenuControl` 행), `menu_entry()`([`examples/python/abi_menu.py`](../examples/python/abi_menu.py)), 패널 호출 `panel_open`, `panel_send`, `panel_next`, `panel_close`도 감싸 놓았다. `menu_hide(screen, id, hidden=True)`는 그 이름의 열려 있는 모든 화면에서 메뉴 화면의 컨트롤을 숨긴다(id 0: 화면 전체). `hidden=False`나 세션이 끝날 때까지 그렇다(`CAP_SCREEN`).
- `key(key, action)`와 `mouse(x, y, action)`는 입력을 게시한다(modifier는 `action`에 or로 넣는다. 게임 안 DLL이 있으면 게임은 정확히 그 modifier만 보고, 플레이어가 따로 누르고 있는 것은 그 사건에서 떼어진 것으로 본다. `MOUSE_WHEEL_UP`과 `MOUSE_WHEEL_DOWN`은 휠을 돌리고, 마우스 사건은 플레이어의 마우스처럼 입력 캡처에 닿는다). [`examples/python/abi_input.py`](../examples/python/abi_input.py)는 선택 상자를 끌고, 부대를 지정하고, 명령하고, 파일을 저장해 복사한다. `replay_commands(from_offset)`는 `(entries, next_offset)`을 돌려준다. offset을 다시 넘기면 이어서 읽는다. 0이 아닌 offset 뒤에 바이트 없이 offset 0이 돌아오면 새 경기가 시작됐다는 뜻이므로 0부터 다시 시작한다([`examples/python/abi_replay_commands.py`](../examples/python/abi_replay_commands.py)).
- `native.config_string(section, key)`와 `native.config_int(section, key, default)`는 세션이 필요 없다. 호출한 프로세스의 실행 파일에 대한 BWAPI 설정을 읽는다. `native.instance_number()`는 호출한 프로세스의 BWAPI instance 번호를 준다. 자신을 포함해 그 실행 파일의 돌고 있는 프로세스들 중의 번호이며, 첫 게임이 1이다.

## 6. 게임 안과 밖

`open`이나 `attach`의 세션은 게임 밖에서 게임에 닿는다. Python은 게임 안에서 돌 수 없으므로, 게임 안 모듈만 할 수 있는 호출(`bwr_open_self`, frame·loop·input·render 콜백, 게임 자기 글꼴로 글자 재기)에는 Python 이름이 없다. 게임 안 네이티브 모듈(C, C++, Rust 또는 .NET 네이티브 라이브러리의 `bwr_open_self`)이 그것을 한다. 그리기와 플레이어의 입력은 게임이 게임 안 DLL을 돌리고 있으면(`capabilities() & abi.CAP_SCREEN`. 없으면 `NoInGameDllError`) 게임 밖에서 된다. 내 프로그램이 게임 안 모듈 없이 게임 위에 그린다([`examples/python/abi_panel.py`](../examples/python/abi_panel.py): 설치된 글꼴의 글자가 있는 둥근 패널과 그 안의 클릭). 감싸 놓은 호출:

- `draw(shapes, text=, pixels=, resolution=, ...)`는 `abi.Shape` 목록을 다음 `draw`까지 보여 준다. 도형이 없으면 지운다.
  - `resolution=abi.RESOLUTION_GAME`(기본, 480행 게임 화면)은 BWAPI의 도형을 픽셀 그대로 그린다.
  - `abi.RESOLUTION_RENDER`(게임이 렌더하는 픽셀. `Viewport.render_width` 곱하기 `render_height`이며, 게임이 화면을 그리기 전에는 모른다)는 게임의 렌더러로 그리며, 이때 다른 `Shape` 열이 적용된다: `radius`, `feather`, `stroke`, 그라데이션, 점선, 호, `rotation`, `slice`, `abi.SHAPE_SPRITE`, `abi.SHAPE_CLIP`, `abi.SHAPE_OPACITY`, `abi.COORDINATES_MAP_ANCHOR`, `font`부터의 글자 열([`BwrShape`](C-ABI.md#bwrshape)).
  - DLL이 받지 않는 값이 든 목록은 통째로 거절된다(`NativeCallError`, `STATUS_INVALID`. 메시지가 도형과 열을 말한다).
- `render_wait(timeout_ms)`는 갱신이 있었으면 게임의 화면 갱신 횟수를 돌려주고, 없으면 None이다. 내 프로그램은 갱신마다 그린다.
- `image_set(image, width, height, pixels, flags=0)`은 sprite에 RGBA 바이트를 준다(호출이 돌아오기 전에 복사된다. `pixels`가 없으면 그림을 지운다. `abi.IMAGE_FLAG_PREMULTIPLIED`, `abi.IMAGE_FLAG_NEAREST`). `image_share(image, handle, flags=0)`는 다른 프로세스의 Direct3D 11 공유 텍스처를 받고, `image_state(image)`는 `abi.IMAGE_STATE_PENDING`, `READY`, `FAILED` 중 하나를 말한다.
- `font_set(font, source, name, pixel_size, weight=0, italic=False, game_font=0)`은 글꼴 번호 `font`(1 이상)를 설치된 Windows 글꼴 계열 `name`(`abi.FONT_SOURCE_SYSTEM`)으로, 게임이 자기 메모리에 가진 대로의 게임 글꼴 `game_font`의 글꼴면으로(`abi.FONT_SOURCE_GAME`. `game_font_read(game_font)`가 그것을 `family`를 디코드한 `GameFace` 행으로 나열한다), 또는 게임 데이터의 경로 `name`에 있는 글꼴 파일로(`abi.FONT_SOURCE_GAME_DATA`) 정한다. `source`가 없으면 지운다. 그 `font`를 가진 `Shape`는 그 글꼴로 글자를 그린다. `text_size(text, shape, resolution)`는 그 글자 도형이 그리는 대로의 글자의 `(width, height)`를 돌려준다. 설치된 글꼴에서는 어느 스레드에서든 되고, 게임 자기 글꼴(`font` 0)은 게임 안 네이티브 모듈만 잴 수 있어서, Python에서는 `UnsupportedError`를 낸다.
- 이것들은 게임 자기 화면의 모양을 바꾼다([게임 자기 인터페이스](BUILDING-TOOLS.ko.md#게임-자체-인터페이스)).
  - `ui_hide(parts)`는 `abi.PART_*` 부분을 숨긴다.
  - `tint_set(tints, text=)`는 `abi.Tint` 표를 정한다(C ABI 레퍼런스의 `BwrTint`).
  - `cursor_scale(scale, anchor_x, anchor_y)`와 `cursor_read()`.
  - `world_height(share)`: 세계를 화면 높이의 위쪽 `share`(0.5~1)에 둔다. 1이면 콘솔 뒤까지 그리고, 0이면 요청을 거둔다.
  - `unexplored_shade(shade)`: 탐험하지 않은 지도 부분을 얼마나 어둡게 그릴지. 1은 게임 그대로의 검정, 0은 탐험했지만 시야 밖인 곳과 같은 어둡기다(Direct3D 11일 때만, `CAP_COMPOSER`).
  - `filter_set(kind, strength, params)`는 화면에 필터를 씌운다.
- `PART_WORLD`와 `PART_HUD`는 `CAP_SCREEN`만 필요하다. 다른 부분과, 색을 입히거나 키우거나 커서를 읽거나 세계 높이·탐험하지 않은 곳의 어둡기를 정하는 호출은 `CAP_SCREEN_PARTS`가 필요하다. 숨긴 미니맵이나 콘솔의 자리는 `world_height`가 그 뒤에 세계를 그리지 않으면 어두운 채로 남고, 숨긴 요소의 자리는 게임 안에서 여전히 플레이어의 클릭을 받으므로 입력 캡처로 덮어라.
- `input_capture(flags, rects, resolution)`은 `rects`(`(left, top, right, bottom)` 튜플. 오른쪽과 아래쪽 가장자리는 안이 아니다) 안의 플레이어 마우스, 키보드(`abi.CAPTURE_FLAG_KEYBOARD`), 또는 마우스 전체(`abi.CAPTURE_FLAG_MOUSE`)를 게임에서 가져간다(게임에 눌린 키나 버튼은 게임에서 올라오고, 포인터의 움직임을 가져가는 동안 게임의 포인터는 게임이 마지막으로 본 곳에 머문다). `input_poll(capacity)`는 쌓인 `abi.Input` 사건과 잃은 수를 돌려주고, `input_text()`는 마지막으로 poll한 사건의 글을 돌려준다(`abi.INPUT_IME_UPDATE`, `abi.INPUT_IME_RESULT`).
- `target_read(target, target_box=, id=, screen=)`는 `abi.TARGET_*`(`Units.id`로 정하는 유닛, `PART_*` 비트로 정하는 콘솔 부분, id와 `screen`으로 정하는 메뉴 컨트롤, 미니맵, 화면)의 `abi.TargetRect`를 마지막 화면 갱신 때의 값으로 돌려주고(처음 부르면 감시가 시작되어 같은 인자의 `target_unwatch`나 세션 끝까지 이어진다), `image_game(image, kind, id, flags=0)`은 그림을 게임 자기 데이터의 그림으로 정한다(`abi.GAME_IMAGE_*`. 준비될 때까지 `image_state`는 `IMAGE_STATE_PENDING`이다. 아이콘과 와이어프레임은 회색 마스크이므로 sprite의 `color`로 색을 입힌다). `target`, `target_id`, `layer`, `key`, `duration`, `ease`, `backdrop_blur`와 관련 열을 가진 `Shape`는 대상 위에 놓이고, 게임의 레이어 사이에 그려지고, 목록 사이에서 움직이고, 유리처럼 그려진다. 방법은 [그리기와 입력](BUILDING-TOOLS.ko.md#그리기와-입력)에 있다. 둘 다 `CAP_SCREEN_PARTS`가 필요하다(`image_game`은 `CAP_SCREEN`이 필요하다).
- 모듈 함수 `native.picture_read(game, kind, ids, max_side=0, flags=0)`는 게임 자기 그림(`abi.GAME_IMAGE_*`)의 픽셀을 `GamePicture`(`id`, `status`, `width`, `height`, `rgba` 바이트, straight alpha)로 돌려준다. HD 그림(`IMAGE_FLAG_SD`면 SD 그림)을 긴 변이 `max_side`가 되게 줄인다(0: 데이터에 든 그대로). `flags`는 `IMAGE_FLAG_TINT`와 `IMAGE_FLAG_SD`를 받는다. `game`은 게임의 실행 파일이나 설치 폴더다(None: 이 프로세스의 실행 파일). 설치의 데이터를 이 프로세스에서 읽으며, 세션, 실행 중인 게임, 게임 안 DLL이 필요 없다([`examples/python/abi_game_pictures.py`](../examples/python/abi_game_pictures.py)).
- `events_subscribe(kinds)`는 `kinds`에 비트 `1 << abi.EVENT_*`가 켜진 게임 사건을 따라가고(0이면 멈춘다), `events_poll(capacity=64)`는 쌓인 `abi.Event` 목록과 잃은 수를 돌려준다(`CAP_EVENTS`). `sound_set(sound, wav_bytes)`, `sound_play(sound, volume=1.0, pan=0.0, flags=0)`(목소리 번호를 돌려준다), `sound_stop(voice=None)`(None이면 모든 목소리를 멈춘다), `sound_rule(game_sound, action, value=1.0, sound=0)`은 세션 자기 WAV 소리를 재생하고(`CAP_SOUND`), 게임의 소리를 끄거나 크기를 바꾸거나 바꿔치운다(`CAP_GAME_SOUNDS`. `start_game`으로 켠 게임에 있다. 나중에 붙은 게임과 `abi.EVENT_GAME_SOUND`의 `events_subscribe`에는 `UnsupportedError`)([사건과 소리](BUILDING-TOOLS.ko.md#사건과-소리), [`examples/python/abi_events.py`](../examples/python/abi_events.py)).
- `panel_html_set(panel, html)`은 세션이 열려 있는 동안 게임이 웹 패널의 페이지를 서빙할 때마다 그 페이지의 `</head>` 앞에 `html`을 넣는다. 설정 화면(`OptionsPanel`)의 내 프로그램 탭 같은 것이다. None이면 거둔다(`CAP_PANEL_HTML`)([설정 화면의 탭](BUILDING-TOOLS.ko.md#설정-화면의-탭), [`examples/python/abi_settings_tab.py`](../examples/python/abi_settings_tab.py)).
- `chat_capture(enable)`는 플레이어가 치는 줄(그러면 보내지 않는다)과 게임이 받는 줄을 붙잡고, `chat_next()`가 하나씩 가져간다(`CAP_CHAT`). 게임 밖에서 된다. 게임은 세션이 가져갈 때까지 줄을 들고 있다.

게임 밖에서 쓰는 Python의 대응 호출: `step(timeout_ms)`와 `acquire()`는 게임 frame마다 기다리고 읽고, `render_wait(timeout_ms)`는 화면 갱신마다 기다리며, `input_capture`와 `input_poll`은 플레이어의 입력을 가져간다. Python으로 쓴 BWAPI 봇은 BWAPI 계층(`bwrapi_bwapi`, [bwapi/docs/PYTHON.ko.md](../bwapi/docs/PYTHON.ko.md) 참고)을 거쳐 게임이 frame마다 기다려 준다. frame, loop, input, render 콜백 자체는 게임 안 네이티브 모듈의 몫이다.

## 7. 원래 호출과 이름

**`size` 필드.** 감싼 호출은 struct의 `size`를 채운다(`Stage`, `Result`, `StartOptions` 등). 원래 호출에서는 직접 채운다: `abi.Stage(size=ctypes.sizeof(abi.Stage))`.

**원래 호출.** `session.lib`는 적재한 라이브러리이고 `session.handle`은 네이티브 세션 포인터다. `Session`이 감싸지 않은 호출에 쓴다. `native.inject(pid, module=None, export_name=None)`은 `bwr_inject`다. export가 없으면 게임 안 DLL만 적재한다(패키지의 것, 또는 `module`). `native.games()`는 `bwr_games`다. 세션 없이 실행 중인 StarCraft 프로세스를 `RunningGame(pid, bits, in_game_dll, window)`으로 나열한다. 원래 호출은 상태를 돌려주고, `lib.bwr_last_error(session.handle)`이 그 메시지를 준다. `Session` 없는 저수준 방법도 여전히 된다: `lib = native.load()`를 하고 C처럼 ctypes로 C 함수를 부른다.

- 이름: C 상수는 `BWR_` 접두사를 잃고(`BWR_OK`는 `native.abi.STATUS_OK`, `BWR_SOURCE_UNITS`는 `SOURCE_UNITS`, `BWR_CAP_COMMANDS`는 `CAP_COMMANDS`, `BWR_STAGE_MENU`는 `STAGE_MENU`, `BWR_RACE_ZERG`는 `RACE_ZERG`), struct는 `Bwr`를 잃는다(`BwrFrame`은 `native.abi.Frame`, `BwrLobbyConfig`는 `native.abi.LobbyConfig`). `native.abi`(`bwrapi/_native.py`)는 C 헤더와 함께 Rust 정의에서 생성된다.
- 텍스트 열은 표의 `text`를 가리키는 `abi.Text` 칸을 담는다. `native.text(frame.players, native.column(frame.players, "name")[row])`가 글 전체를 `str`로 돌려준다. 프레임 lease를 잡고 있는 동안 유효하다. C ABI의 글은 UTF-8이다.
- 웹 패널과 DAT, trigger, sprite, 리플레이 source는 C ABI 레퍼런스에 설명돼 있다. `abi.command_set_dat(...)`(게임 명령)은 DAT 표의 칸 하나를 표 번호, 열 order, 행으로 정해 쓴다. .NET의 대응은 [`dotnet/BwrApi.Client`](../dotnet/BwrApi.Client/README.ko.md)에 있다.

## 8. 패키지와 시험

휠을 빌드하고 시험을 돌리는 법은 [CONTRIBUTING.md](../CONTRIBUTING.ko.md)에 있다.
