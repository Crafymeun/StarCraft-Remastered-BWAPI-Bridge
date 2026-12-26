# BWRAPI 위에 도구 만들기

[English](BUILDING-TOOLS.md)

BWAPI 봇이 아닌 프로그램을 위한 문서다. 게임을 켜고 경기를 돌리는 launcher, 관전자 overlay, 리플레이 분석기, 학습 환경이 그렇다. 이런 프로그램은 `bwrapi.dll`의 C ABI 1.0을 쓴다. 이 문서는 인터페이스를 고르고, C ABI가 하는 일을 말하고, 게임을 켜는 데서 경기 결과까지 프로그램 하나를 따라간다.

모든 함수, 상태 코드, 열은 [C ABI 레퍼런스](C-ABI.md)에 있다. 작업을 찾을 때는 먼저 C 함수 이름을 적은 [Find a call by task](C-ABI.md#find-a-call-by-task) 표를 본다. 같은 호출을 Python과 .NET에서는 이렇게 부른다.

- **Python**: 함수 이름에서 `bwr_`를 뺀 이름의 `Session` 메서드(`bwr_lobby_create`는 `session.lobby_create`).
- **.NET**: 같은 이름을 PascalCase로 쓴 `BwrSession` 메서드(`BwrSession.LobbyCreate`).
- 세션이 필요 없는 호출은 Python에서는 모듈 함수, .NET에서는 정적 메서드다. 이름이 다른 몇 가지는 다음과 같다.

| C | Python (`bwrapi.native`) | .NET (`BwrSession`) |
|---|---|---|
| `bwr_start` | `Session.start_game` | `StartGame` |
| `bwr_open`, `bwr_open_self` | `Session.open`(`bwr_open_self`에는 Python 이름이 없다) | `Open`, `OpenSelf` |
| `bwr_acquire`, `bwr_acquire_last` | `acquire`, `acquire_last` (frame이 없으면 `None`을 돌려준다) | `TryAcquire`, `TryAcquireLast` |
| `bwr_release`, `bwr_close` | `with` 블록의 끝, 또는 `release()`, `close()` | `Dispose` |
| `bwr_inject` | `native.inject` | `Inject`, 게임 안 DLL만 넣는 `InjectDll` |
| `bwr_games`, `bwr_dat_read`, `bwr_picture_read` | `native.games`, `native.dat_read`, `native.picture_read` | `Games`, `DatRead`, `PictureRead` |
| `bwr_config_string`, `bwr_config_int`, `bwr_instance_number` | `native.config_string`, `native.config_int`, `native.instance_number` | `ConfigString`, `ConfigInt`, `InstanceNumber` |
| `bwr_result_message` | `result_message`, 또는 `Outcome.message` | `BwrOutcome.Message` |
| `bwr_*_callback_set` 호출 넷 | 없음(Python은 게임 스레드에서 돌 수 없다) | `FrameCallbackSet`, `LoopCallbackSet`, `InputCallbackSet`, `RenderCallbackSet` |

목차: [인터페이스 고르기](#인터페이스-고르기) · [C ABI가 하는 일](#c-abi가-하는-일) · [이 세션이 할 수 있는 일](#이-세션이-할-수-있는-일) · [켠 게임과 붙은 게임](#켠-게임과-붙은-게임) · [시작에서 결과까지](#시작에서-결과까지) · [도구 네 가지](#도구-네-가지) · [그리기와 입력](#그리기와-입력) · [사건과 소리](#사건과-소리) · [설정 화면의 탭](#설정-화면의-탭) · [직접 만든 서버로 경기하기](#직접-만든-서버로-경기하기) · [네트워크를 넘어 LAN 게임에 들어가기](#네트워크를-넘어-lan-게임에-들어가기) · [로비 없이 경기 시작하기](#로비-없이-경기-시작하기) · [단계별 예제](#단계별-예제)

## 인터페이스 고르기

| 필요한 것 | 쓸 것 |
|---|---|
| 유닛 객체, `can*` 검사, BWAPI 사건과 지연 보정 | C ABI가 아니라 `bwrapi-bwapi` 위의 BWAPI 4.4 봇([bwapi/README.md](../bwapi/README.ko.md)) |
| 게임 자신의 값을 열 표로(유닛, 플레이어, 지도, order, sprite, 규칙 표, 리플레이 자료) | C ABI: `bwr_open`, `bwr_subscribe`, `bwr_step`, `bwr_acquire`, `bwr_release` |
| 결과가 있는 명령, 플레이어의 선택과 부대, 키와 마우스 | 게임 안 DLL이 게임에 있는 C ABI(`bwr_submit`, `bwr_result_poll`, `bwr_key`, `bwr_mouse`) |
| 게임 켜기, 메뉴와 로비 조작, Battle.net 참가 | `bwr_start`, `bwr_stage`, `bwr_capabilities`, `bwr_lobby_*`, `bwr_menu_*`, `bwr_panel_*` |
| 프로그램이 정한 경기를 로비 화면 없이 시작 | `bwr_match_start`([자세히](#로비-없이-경기-시작하기)) |
| 게임 화면에 그리기, 인터페이스 숨기기·색 입히기, 플레이어의 마우스·키보드 가져가기 | 게임 안 DLL이 게임에 있는 상태에서, 내 프로그램에서 쓰는 C ABI(`bwr_open`, `bwr_draw`, `bwr_image_set`, `bwr_font_set`, `bwr_text_size`, `bwr_ui_hide`, `bwr_tint_set`, `bwr_input_capture`, `bwr_input_poll`, `bwr_render_wait`; [자세히](#그리기와-입력)), 또는 게임 안 모듈에서 쓰는 C ABI(`bwr_open_self`) |
| 내 도구의 설정을 게임 자체 설정 화면에 넣기, 게임의 웹 패널 페이지에 다른 HTML 넣기 | 게임 안 DLL이 있는 C ABI(`bwr_panel_html_set`; [자세히](#설정-화면의-탭)) |
| 경기에서 일어나는 일(유닛 생산·손실·공격, 연구, 핑)을 frame마다 표를 비교하지 않고 따라가기, 내 소리 재생, 게임 소리 끄기·바꾸기 | 게임 안 DLL이 있는 C ABI(`bwr_events_subscribe`, `bwr_events_poll`, `bwr_sound_set`, `bwr_sound_play`, `bwr_sound_rule`; [자세히](#사건과-소리)) |
| 게임 스레드에서 코드 실행(frame, loop, input, render 콜백) | 게임 안 모듈: 게임 안에서 도는 내 DLL(`bwr_open_self`, `bwr_frame_callback_set`, `bwr_input_callback_set`, `bwr_render_callback_set`) |

열이 담는 숫자는 언어마다 이름이 있다. `unit_type` 7은 C에서 `BWR_UNIT_TYPE_TERRAN_SCV`, Python에서 `abi.UNIT_TYPE_TERRAN_SCV`, .NET에서 `UnitType.TerranScv`이고, order, 무기 종류, upgrade 종류, tech 종류, 플레이어 종류도 같다([Type numbers](C-ABI.md#type-numbers)).

C ABI는 세 언어로 쓰는 하나의 인터페이스다.

| 언어 | 패키지 | 참고 |
|---|---|---|
| C, C++ | [C/C++ zip](../README.ko.md#설치)의 `bwrapi.h`, `bwrapi.lib`, `bwrapi.dll` | 모든 호출. `bwrapi.h`에는 명령마다 생성자 `bwr_command_<kind>(...)`도 있다. 게임 안 모듈은 이것으로 만든 DLL이다 |
| Python | `bwrapi.native`([Python 안내](PYTHON.ko.md)) | `Session`이 Python 프로그램이 할 수 있는 모든 호출을 감싼다. 그리기·입력 호출(`draw`, `image_set`, `font_set`, `text_size`, `ui_hide`, `input_capture`, `input_poll` 등), 채팅 호출, 콜백 넷도 들어 있고, `abi.command_<kind>(...)`가 명령을 만든다. 64비트 Python만 된다. x86·x64 게임을 켜고 읽는다 |
| .NET 10 | `BwrApi.Client`([README](../dotnet/BwrApi.Client/README.ko.md)) | `BwrSession`이 호출을 감싸고, `BwrRequest.WaitAsync`, 명령용 `BwrCommandBatch`, NativeAOT 게임 안 모듈용 콜백이 있다(x64 게임만: .NET NativeAOT는 x86 Windows를 지원하지 않는다). x64 또는 x86 프로세스 |

비트 수가 어느 쪽이든 프로그램은 C ABI를 쓸 수 있다. x64 프로그램은 x64·x86 게임을 읽고, x86 프로그램은 x86 게임만 읽는다(x64 게임을 `bwr_open`하면 `BWR_UNSUPPORTED`). x86 프로그램은 `bwr_start`로 x64 게임을 켤 수도 없다.

## C ABI가 하는 일

| 작업 | 필요한 것 | 참고 |
|---|---|---|
| 게임 상태 읽기 | 게임 안에 아무것도 필요 없다 | `bwr_open(pid)`가 게임 메모리를 읽는다. 게임 안 DLL이 게임에 있으면 세션은 대신 게임 스레드가 frame 경계에서 게시한 frame을 복사한다. 표는 같다. DLL이 없으면 게임이 아직 갱신 중인 frame을 읽을 수 있다(`BWR_FRAME_FLAG_TORN`) |
| 실행 중인 게임 찾기 | 게임 안에 아무것도 필요 없다 | `bwr_games`(`native.games()`, `BwrSession.Games()`)가 실행 중인 모든 StarCraft 프로세스를 프로세스 id, 비트 수, 게임 안 DLL이 도는지 여부, 창 handle과 함께 나열한다. 세션이 필요 없다. 게임을 끝내는 호출은 없다. 자기가 켠 게임이 필요 없어진 프로그램은 시스템 자체의 호출로 그 프로세스를 끝낸다 |
| 경기 없이 유닛·무기·upgrade·tech 값과 아이콘 번호 읽기 | 게임 안에 아무것도 필요 없고 세션도 필요 없다 | `bwr_dat_read(game, sources, &frame)`가 게임 설치(실행 파일이나 폴더)의 데이터 파일에서 `BWR_SOURCE_DAT_*` 표를 읽어 `bwr_release`가 해제하는 frame에 담는다. 값은 파일 그대로이며 경기가 바꾼 것이 없다([`bwr_dat_read`](C-ABI.md#bwr_dat_read)) |
| 끝난 경기의 결과 읽기 | 게임 안에 아무것도 필요 없다 | `bwr_acquire_last`는 가장 최근에 끝난 경기에서 게임이 마지막으로 게시한 frame을 준다. 경기가 끝나기 전에 구독한 표가 담기고 `victory`와 `local_result`도 있다([6단계](#시작에서-결과까지)) |
| 게임 안 DLL이 든 게임 켜기 | `bwr_start` | 게임 자기 코드가 돌기 전에 적재된다([켠 게임과 붙은 게임](#켠-게임과-붙은-게임)). 옵션: 인자, 작업 폴더, 게임마다 추가하는 환경 변수, 같은 실행 파일의 게임 여러 개를 함께 돌리는 플래그 |
| 실행 중인 게임에 게임 안 DLL 넣기 | `bwrapi-inject`, `bwr_inject`(모듈과, 이 DLL에 넣는 export는 NULL), `Session.attach`, `BwrSession.Attach`, 또는 launcher의 어떤 명령이든 | 명령, 요청, 게임 안 모듈에 필요하다 |
| 싱글, LAN, Battle.net 로비 | 게임 안 DLL | 방 만들기나 참가, 컴퓨터 슬롯, 경기 시작. Battle.net: Maps 폴더의 맵과 게임 종류로 방 만들기, 목록에 있는 공개 방에 이름으로, 비공개 방에 암호로 참가([자세히](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#battlenet)) |
| 네트워크 경기의 지연이나 turn 속도 바꾸기 | 게임 안 DLL | `BWR_COMMAND_SET_LATENCY`와 `BWR_COMMAND_SET_TURN_RATE`: 경기의 모든 게임이 같은 frame에 값을 받고, 네트워크 경기가 아닌 게임은 명령을 `FAILED`로 끝낸다([Commands](C-ABI.md#game-commands)). 내 relay를 거치는 경기에서는 `BWR_COMMAND_SET_NET_DEPTH`가 이 게임만의 깊이를 1 turn까지 낮춰 정한다([깊이](BWAPI-INI.ko.md#깊이)) |
| 로비 호출이 다루지 않는 메뉴 | 게임 안 DLL | `bwr_menu_read`, `bwr_menu_press`, `bwr_menu_select`, `bwr_menu_hide`; Battle.net 웹 패널은 `bwr_panel_*`. `bwr_menu_read`의 행마다 컨트롤의 사각형(게임 화면 픽셀)과 종류(`kind`)가 있다([`BwrMenuControl`](C-ABI.md#bwrmenucontrol)). `text`는 게임의 글자 그대로라서 단축 글자가 라벨 앞에 올 수 있다 |
| order, 선택, 부대, 게임 명령 | 게임 안 DLL | 결과는 `bwr_result_poll`이나 `bwr_result_wait`로 오고, `OK`로 끝나지 않은 이유는 `bwr_result_message`가 말한다. `BWR_RESULT_OK`는 게임의 함수를 불렀다는 뜻이고, 효과는 뒤의 frame에 나타난다([구조, 4절](ARCHITECTURE.ko.md#4-명령)). |
| 리플레이나 관전자 슬롯 보기 | 읽기에는 없음, 조작에는 게임 안 DLL | frame에 `BWR_FRAME_FLAG_REPLAY`나 `BWR_FRAME_FLAG_OBSERVER`가 붙고 `local_player`는 255다. 보는 사람의 조작은 명령이다: 어느 플레이어의 유닛이든 고르는 `SELECT`, 플레이어의 시야를 보이거나 숨기는 `SET_VISION`, `SET_REVEAL_ALL`, `SET_SCREEN_POSITION`, `SEEK_REPLAY`, `SET_SPEED`, `PAUSE`. 화면이 보여 주는 것은 `BWR_SOURCE_SELECTION`과 `Game.viewed_players`, `reveal_all`이 읽는다. `bwr_replay_commands`는 경기나 리플레이의 명령을 나열하고, `BWR_SOURCE_REPLAY_HEADER`에 리플레이의 머리가 있다 |
| 경기 저장, 게임 밖으로 파일 복사 | 게임 안 DLL | `bwr_game_save`, `bwr_file_copy` |
| 그리기, 인터페이스 숨기기·색 입히기, 화면 필터, 플레이어 입력 가져가기 | 게임에 게임 안 DLL | `BWR_CAP_SCREEN`. 다른 프로세스의 `bwr_open` 세션도 `bwr_open_self` 세션과 같다. DLL이 없는 게임에서 다른 프로세스의 세션은 `BWR_NO_DLL`을 받는다([그리기와 입력](#그리기와-입력)) |
| 콜백 등록 | 게임 안 모듈 | 콜백 넷은 `bwr_open_self` 세션에서만 된다(`BWR_CAP_CALLBACKS`). `bwr_open` 세션은 `BWR_UNSUPPORTED`를 받는다 |
| 게임이 렌더하는 해상도로 그리기: 둥글고 가장자리가 부드러운 모양, 그림, 설치된 글꼴의 글자, 지도 점 위의 모양, 잰 글자 | 게임에 게임 안 DLL | `BwrDrawList.resolution`의 `BWR_RESOLUTION_RENDER`, `bwr_image_set`, `bwr_image_share`, `bwr_font_set`, `BWR_COORDINATES_MAP_ANCHOR`, `bwr_text_size`([그리기와 입력](#그리기와-입력)). `Viewport.render_width`, `render_height`, `hd`가 크기와 그래픽을 알려 준다 |
| `bwapi.ini` 읽기와 적용 | `bwr_config_apply`는 게임 안 DLL이 필요하다 | `bwr_config_string`과 `bwr_config_int`는 부르는 프로세스(그러니 게임 안 모듈)의 키를 읽는다. `bwr_config_apply`는 게임 안 DLL이 메뉴, seed, drop, 창, 리플레이 저장을 적용하게 하는 요청이며, 게임 안에서도 다른 프로세스에서도 보낼 수 있다. 세션이 요청하기 전에는 아무것도 적용되지 않는다. BWAPI server는 시작할 때 요청한다 |
| 내 서버로 네트워크 경기하기 | 코드 패치가 있는 게임(BWRAPI가 켠 게임) | [`[relay]`](#직접-만든-서버로-경기하기) |
| 네트워크를 넘어 LAN 게임에 들어가기 | 게임 안 DLL이 있는 아무 게임 | [`[relay] room`](#네트워크를-넘어-lan-게임에-들어가기) |
| 프로그램이 정한 플레이어, 슬롯, 종족, 맵, seed로 로비 없이 네트워크 경기 시작 | 게임 안 DLL. 사람이 둘 이상이면 `[relay]` | [`bwr_match_start`](#로비-없이-경기-시작하기): 게임 안 DLL이 있는 아무 게임에서 사람 한 명과 컴퓨터, BWRAPI가 켠 게임에서 사람 둘 이상 |

BWRAPI가 하지 않는 것: Windows에서만 돈다. 1.23.10.13515가 아닌 판은 거절한다. Battle.net에서는 방 만들기와 목록에 있는 방 참가만 구동한다.

## 이 세션이 할 수 있는 일

`bwr_capabilities`는 이 세션과 그 게임이 지금 할 수 있는 일을 비트로 돌려준다. 프로그램은 호출이 실패한 뒤에 알아내지 않고 비트를 물어본다. 비트가 필요한 호출은 비트가 0인 동안 아래에 적은 상태로 실패한다.

| 비트 | 값 | 켜지는 때 | 없으면 |
|---|---|---|---|
| `BWR_CAP_COMMANDS` | 1 | 게임이 이 빌드의 게임 안 DLL을 돌린다 | `bwr_submit`, 요청, 결과 호출, 수정 키가 있는 `bwr_mouse`와 `bwr_key`가 `BWR_NO_DLL`로 실패한다 |
| `BWR_CAP_CALLBACKS` | 2 | frame hook이 도는 프로세스의 `bwr_open_self` 세션 | 콜백 넷이 `BWR_UNSUPPORTED`로 실패한다 |
| `BWR_CAP_SCREEN` | 4 | 세션이 그리고 플레이어의 입력을 가져갈 수 있다: 게임이 이 빌드의 게임 안 DLL을 돌린다. 다른 프로세스의 `bwr_open` 세션도 그렇다 | `bwr_draw`, `bwr_image_set`, `bwr_image_share`, `bwr_image_game`, `bwr_image_state`, `bwr_font_set`, `bwr_text_size`, `bwr_ui_hide`, `bwr_filter_set`, `bwr_input_capture`, `bwr_render_wait`가 `BWR_NO_DLL`로 실패하고, frame hook이 돌지 않는 프로세스에서는 `BWR_UNSUPPORTED`로 실패한다 |
| `BWR_CAP_CHAT` | 8 | 세션이 채팅을 가로챌 수 있다 | `bwr_chat_capture`가 `BWR_NO_DLL`이나 `BWR_UNSUPPORTED`로 실패한다 |
| `BWR_CAP_EVERY_FRAME` | 16 | 게임에 코드 패치가 있다: frame 콜백이 게임 frame마다 돌고, loop 콜백은 frame을 진행하지 않는 step(멈춘 경기, 멈추거나 끝난 리플레이)에서 frame 시간마다 한 번 돈다 | frame 콜백은 게임 loop를 한 번 지날 때마다 한 번 돌고, loop 콜백은 감시 스레드가 보낸다 |
| `BWR_CAP_RELAY` | 32 | 게임이 내 relay를 위해 turn 함수를 hook했다. 네트워크 경기는 turn을 relay에서 받고, relay에 닿지 못한 동안은 기다린다(`EVERY_FRAME`이 필요하다) | 게임이 자기 네트워크를 쓴다 |
| `BWR_CAP_LAN_TUNNEL` | 64 | 게임이 `[relay] room`이 가리키는 내 relay의 방에 있다: 게임의 LAN 방과 LAN datagram이 relay를 거친다 | 게임이 자기 네트워크의 LAN 방만 나열한다 |
| `BWR_CAP_SCREEN_PARTS` | 128 | `SCREEN`에 더해, 게임 판이 게임의 그리기 대기열에서 게임 안 DLL이 화면의 자체 부분을 구별할 수 있는 판이다 | `bwr_tint_set`, `bwr_cursor_scale`, `bwr_cursor_read`, `bwr_target_read`, `bwr_target_unwatch`, `bwr_world_height`, `bwr_unexplored_shade`와 `BWR_PART_HUD`를 넘는 `bwr_ui_hide` 부분이 `BWR_UNSUPPORTED`로 실패하고, `target`에 놓은 모양은 아무것도 그리지 않는다 |
| `BWR_CAP_COMPOSER` | 256 | 게임의 Direct3D 11 device가 게임 렌더러가 그리는 것을 합성한다: 어느 세션이든 첫 sprite, `BWR_RESOLUTION_RENDER` 목록, 그림이 화면 갱신 때 device를 요청한 뒤에 켜진다 | 둥글고 흐리고 부드러운 모양과 `bwr_image_share` 질감은 게임 렌더러의 사각형으로 그려지거나 아예 그려지지 않는다 |
| `BWR_CAP_EVENTS` | 512 | 게임 안 DLL이 게임 사건을 알려 준다. 다른 프로세스의 `bwr_open` 세션도 그렇다 | `bwr_events_subscribe`와 `bwr_events_poll`이 `BWR_NO_DLL`로 실패하고, frame hook이 돌지 않는 프로세스에서는 `BWR_UNSUPPORTED`로 실패한다 |
| `BWR_CAP_SOUND` | 1024 | 게임 안 DLL이 세션들의 소리를 재생한다 | `bwr_sound_set`과 `bwr_sound_play`가 사건 호출처럼 실패한다 |
| `BWR_CAP_GAME_SOUNDS` | 2048 | 게임 안 DLL이 설치될 때 게임의 소리 재생 함수를 detour했다. BWRAPI가 켠 게임이 그렇고(`BWR_CAP_EVERY_FRAME`과 같다), 나중에 붙은 게임은 아니다 | `bwr_sound_rule`과 `BWR_EVENT_GAME_SOUND` 사건이 `BWR_UNSUPPORTED`로 실패한다 |
| `BWR_CAP_PANEL_HTML` | 4096 | 게임 안 DLL이 설치될 때(조기든 후기든) 게임의 Winsock send를 detour해서 HTML이 게임의 웹 패널 페이지에 들어간다. 다른 프로세스의 `bwr_open` 세션도 그렇다 | `bwr_panel_html_set`이 `BWR_UNSUPPORTED`로 실패하고, DLL이 없는 게임에서는 `BWR_NO_DLL`로 실패한다 |

Python은 `session.capabilities() & abi.CAP_COMMANDS`로 읽고, .NET은 `Capabilities()`에서 플래그 enum `BwrCapabilities`를 돌려준다.

상태 코드는 뜻이 하나씩이다([Status codes](C-ABI.md#status-codes)).

- `BWR_GONE`: 게임 프로세스가 끝났거나 그 id의 프로세스가 없다. 재시도 loop는 `GONE`에서만 멈춘다.
- `BWR_FAILED`: 메시지를 읽는다.
- `BWR_UNSUPPORTED`: 다시 불러도 달라지지 않는다.
- `BWR_NO_DLL`: 게임 안 DLL을 기다리거나 적재한다.

Python은 각각에 `NativeCallError`의 하위 클래스를 던지고(`GameExitedError`, `CallFailedError`, `UnsupportedError`, `NoInGameDllError`, `OtherGameError`), .NET은 `Status`에 상태를 담은 `BwrException`을 던진다.

## 켠 게임과 붙은 게임

게임 안 DLL이 게임에 어떻게 들어갔는지가 몇 가지를 정한다. x64와 x86 게임이 같다. BWRAPI가 켠 게임은 자기 코드가 돌기 전에 `bwrapi.dll`을 적재한다(조기 주입). *코드 패치*는 이런 게임만 받는다. 코드 패치는 게임 명령 몇 개를 메모리에서 작게 바꿔, match 루프의 모든 step에서, 경기를 떠나기 전에, 수리와 환불마다 DLL이 불리게 하는 것이다. `BWR_CAP_EVERY_FRAME`이 게임에 코드 패치가 있다고 알려 준다. 붙은 게임에 둘 수 없는 이유: [구조, 코드 패치](ARCHITECTURE.ko.md#코드-패치).

| | BWRAPI가 게임을 켰다 | BWRAPI가 실행 중인 게임에 붙었다 |
|---|---|---|
| 방법 | `bwr_start`(Python `Session.start_game`, .NET `BwrSession.StartGame`) | 직접 켠 게임(Battle.net이나 직접): `bwr_inject`, `bwrapi-inject`, Python `Session.attach`, .NET `BwrSession.Attach` |
| `bwrapi.dll`이 적재되는 때 | 게임 자기 코드가 돌기 전(조기) | 게임이 도는 동안(후기) |
| 코드 패치 | 있다 | 없다 |
| 경기나 리플레이가 멈췄거나 리플레이가 끝난 동안 게임 안 모듈의 loop 콜백 | 게임 match 루프의 step이 부른다 | 게임 안 DLL의 감시 스레드가 게임 속도의 frame 시간마다 한 번 부른다 |
| 경기의 turn을 나르는 `[relay]` 키(`server`, `depth`) | 동작한다 | 효과 없다 |
| 사람이 둘 이상인 `bwr_match_start` | 동작한다 | `BWR_UNSUPPORTED` |
| 사람 한 명과 컴퓨터인 `bwr_match_start` | 동작한다 | 동작한다 |
| `bwr_sound_rule`, `BWR_EVENT_GAME_SOUND` | 동작한다 | `BWR_UNSUPPORTED` |
| `[relay] room`([LAN 터널](#네트워크를-넘어-lan-게임에-들어가기)) | 동작한다 | 동작한다 |

나머지는 어느 쪽이든 같게 동작한다. `bwr_open`으로 읽기는 주입이 전혀 필요 없다.

## 시작에서 결과까지

게임 하나를 프로세스에서 경기 결과까지 따라간다. Python 열은 이 흐름을 돌리는 [`examples/python/abi_lobby.py`](../examples/python/abi_lobby.py)와 [`abi_match_result.py`](../examples/python/abi_match_result.py)다. .NET 이름은 `BwrSession` 메서드이며, [LobbyAutomation](../examples/dotnet/LobbyAutomation/Program.cs)과 [MatchResult](../examples/dotnet/MatchResult/Program.cs)가 이 흐름을 돌린다.

| 단계 | C | Python (`bwrapi.native`) | .NET |
|---|---|---|---|
| 1. 게임을 켜거나 붙는다 | `BwrStartOptions`를 쓴 `bwr_start(&options, &pid)`, 또는 도는 게임에 `bwr_inject(pid, NULL, NULL)` | `Session.start_game(exe, environment=..., other_instances=...)`, 또는 `Session.attach(pid)` | `BwrSession.StartGame(new BwrGameStartOptions(exe) { ... })`, 또는 `BwrSession.Attach(pid, timeout)` |
| 2. 게임 안 DLL을 기다린다 | `bwr_open(pid)` 뒤 `BWR_CAP_COMMANDS`가 될 때까지 `bwr_capabilities` | `Session.open_with_commands(pid, timeout_ms)`(`attach`가 한다) | `BwrSession.OpenWithCommands(pid, timeout)`(`Attach`가 한다) |
| 3. 메뉴를 기다린다 | `BWR_STAGE_FLAG_IMAGES_READY`가 붙은 `BWR_STAGE_MENU`가 될 때까지 `bwr_stage` | `session.stage()` | `Stage()` |
| 4. 로비를 열고 시작하거나, 로비 없이 경기를 시작한다 | `bwr_lobby_create`, `bwr_lobby_set_slot`, `bwr_lobby_read`, `bwr_lobby_start`, 또는 `bwr_match_start`. 각각 `bwr_result_wait`에 쓸 id를 돌려준다 | `lobby_create(...)`, `lobby_set_slot(...)`, `lobby_read()`, `lobby_start()`, 또는 `match_start(...)`. 각각 `Request`를 돌려주고, `.wait(ms)`가 `Outcome(state, frame_hint, message)`를 준다 | `LobbyCreate`, `LobbySetSlot`, `LobbyRead`, `LobbyStart`, 또는 `MatchStart`. 각각 `BwrRequest`를 돌려주고, `Wait(timeout)`이 `BwrOutcome`을 준다 |
| 5. 경기한다: 읽고 명령한다 | `bwr_subscribe` 뒤 `bwr_step`, `bwr_acquire`, `bwr_release`. `bwr_command_<kind>(...)`를 `bwr_submit`하고 `bwr_result_wait` | `subscribe`, `step`, `acquire`. `submit(abi.command_<kind>(...))`, `result_wait(id)` | `Subscribe`, `Step`, `TryAcquire`. `BwrCommandBatch`를 `Submit(batch)`, `ResultWait(id, timeout)` |
| 6. 끝과 결과 | `bwr_acquire_last`: `BWR_SOURCE_PLAYERS`의 `victory` 열, `BWR_SOURCE_GAME`의 `local_result` 열 | `session.acquire_last()` | `TryAcquireLast(out lease)` |
| 7. 다음 경기나 종료 | 4단계로 돌아가거나 세션을 닫는다. 게임이 끝나면 `BWR_GONE` | 같다 | 같다 |

단계별 참고:

1. `bwr_start`는 게임이 시작될 때 `bwrapi.dll`이 적재되게 하여 게임을 켠다. `BwrStartOptions`에 들어 있는 것:
   - `executable`, `directory`, `bwrapi`(NULL: 이 함수를 담은 DLL).
   - `arguments`: NULL이면 게임에 `-launch`를 준다([이유](TROUBLESHOOTING.ko.md#게임이-시작하자마자-닫힌다)). 빈 문자열을 포함한 문자열은 그대로 쓴다.
   - `environment`: 게임의 환경에 더하는 `NAME=value` 변수. 게임의 `bwapi.ini` 설정은 `BWAPI_CONFIG_<SECTION>__<KEY>` 변수로 줄 수 있어서 게임마다 따로 줄 수 있다.
   - `flags`: `BWR_START_FLAG_OTHER_INSTANCES`는 같은 실행 파일의 게임이 도는 중에도 게임을 켜게 한다. 첫 번째 뒤의 모든 시작에 준다. 없으면 다른 StarCraft가 도는 동안 `bwr_start`는 `BWR_OTHER_GAME`을 돌려주고 아무것도 켜지 않는다.

   게임을 켤 수 없으면 `bwr_start`는 Windows 오류와 함께 `BWR_FAILED`를 돌려주고, 이때 남는 게임은 없다. 이미 도는 게임에는 `bwrapi-inject <pid> <folder>\bwrapi.dll`이나 `bwr_inject`가 DLL을 넣는다([구조, 주입](ARCHITECTURE.ko.md#주입)).
2. DLL이 들어오기 전에 연 세션은 DLL이 들어온 뒤부터 명령과 요청을 보낸다. 기다림을 멈출 때는 `BWR_INSTALL_FAILED`(메시지가 이유를 말한다. 나중에도 설치되지 않는다), 다른 빌드를 알리는 메시지가 붙은 `BWR_NO_DLL`(프로그램과 빌드가 다른 `bwrapi.dll`), `BWR_UNSUPPORTED_BUILD`, `BWR_GONE`이다. `bwr_open`의 `BWR_FAILED`는 프로세스를 열 수 없다는 뜻이고, 흔히 [권한 수준이 다르다](TROUBLESHOOTING.ko.md#access-is-denied)는 것이다.
3. 메뉴는 `BWR_STAGE_FLAG_IMAGES_READY` 전에는 요청을 받지 않는다. 단계는 `STARTUP`, `MENU`, `LOADING`, `MATCH`, `ENDING`이다. 점수 화면은 `MENU`이고, 승패가 정해진 경기의 결과 대화상자는 진행 중인 경기(`MATCH`) 위에 서 있다. `bwr_stage`는 게임 메모리를 읽으므로 DLL이 있든 없든 어느 프로세스에서나 된다. BWRAPI가 켠 게임은 세션이 요청할 때만 `bwapi.ini`를 적용한다. `auto_menu`, seed, 속도, 리플레이 저장 키가 필요하면 로비 전에 `bwr_config_apply`(Python `session.config_apply()`, .NET `ConfigApply()`)를 부르고 그 결과를 기다린다(BWAPI server는 스스로 요청한다). 리플레이 저장 이름이나 seed 덮어쓰기에 필요한 detour가 서 있지 않으면 요청은 그 detour를 밝히며 `BWR_RESULT_FAILED`로 끝난다. 나머지는 적용되고, 다시 부르면 그 detour를 다시 시도한다.
4. 요청은 효과가 게임에 나타난 뒤에야 `BWR_RESULT_OK`로 끝나고, 아니면 `BWR_RESULT_FAILED`로 끝나며 이유를 `bwr_result_message`가 준다(문장 하나이고 게임 자체의 메시지가 들어 있을 수 있다). Python과 .NET은 이유를 결과의 `message`에 담는다. 메뉴를 움직이는 요청은 온 순서대로 하나씩 돈다. `bwr_lobby_cancel`은 로비 화면에서 빠져나오고 그 요청들을 끝낸다. 슬롯·이동·시작 요청은 요청이 열었든 플레이어가 열었든 게임이 보여 주는 로비에 작용한다. 모드: `BWR_LOBBY_SINGLE_PLAYER`, `BWR_LOBBY_LAN_HOST`, `BWR_LOBBY_LAN_JOIN`, `BWR_LOBBY_BATTLE_NET_HOST`, `BWR_LOBBY_BATTLE_NET_JOIN`. 로비에는 플레이어 슬롯 8개와 관전자 슬롯 4개가 있다(`bwr_lobby_move`). 종족에는 상수가 있다(`BWR_RACE_ZERG`, `BWR_RACE_TERRAN`, `BWR_RACE_PROTOSS`, `BWR_RACE_RANDOM`. Python `abi.RACE_*`, .NET `BwrRace`).
5. `bwr_step`은 경기 밖에서 `BWR_NOT_IN_GAME`을, 새 frame이 오지 않았을 때 `BWR_TIMEOUT`을 돌려준다(멈춘 게임은 frame을 진행하지 않는다). `bwr_acquire`는 경기가 돌지만 지금 읽을 수 없을 때 한 번 `BWR_TIMEOUT`을 돌릴 수 있다. frame은 `bwr_release`까지 쥐고 있고, 세션은 한 번에 한 스레드에서만 쓴다. 명령에는 가져온 frame이 필요 없다. 생성된 생성자는 읽는 필드로 한 종류의 `BwrCommand`를 채운다. 이를 `sizeof(BwrCommand)`와 함께 `bwr_submit`에 넘긴다. 명령은 frame 경계가 실행할 때까지 `BWR_RESULT_PENDING`으로 읽힌다.
6. 끝과 결과:
   - **결정됨**: `BWR_SOURCE_PLAYERS`의 플레이어 `victory`가 경기가 결정된 frame부터 `BWR_VICTORY_WON`(3, 승리)이거나 마스크 `BWR_VICTORY_DEFEATS`에 비트가 켜진 값(1, 2, 4, 6, 패배)으로 읽힌다.
   - **결정된 경기는 저절로 끝나지 않는다**: 게임은 경기 위에 결과 대화상자를 띄우고 플레이어를 기다린다. 단계는 `BWR_STAGE_MATCH`로 남고, 싱글 경기는 곧 step을 멈추며(`bwr_step`이 `BWR_TIMEOUT`을 돌려준다), 로비 요청은 "a match is running"과 함께 `BWR_RESULT_FAILED`로 끝난다.
   - **떠나기**: 경기를 무인으로 돌리는 프로그램은 결정을 읽는 대로 `BWR_COMMAND_LEAVE`를 보낸다. 대화상자를 누를 필요가 없다. BWAPI server가 도는 게임에서는 server가 대화상자를 누른다([`auto_restart`](BWAPI-INI.ko.md#auto_menu)).
   - **경기 뒤의 결과**: **경기가 끝나기 전에 `BWR_SOURCE_PLAYERS | BWR_SOURCE_GAME`을 구독한다.** `bwr_step`과 `bwr_acquire`가 경기가 없다고 하면 `bwr_acquire_last`를 읽는다. 가장 최근에 끝난 경기에서 게임이 마지막으로 게시한 frame이고, `game_frame`이 그 길이, `match_id`가 그 경기다.
   - `BWR_SOURCE_GAME`의 `local_result`는 로컬 플레이어에게 1(승리)이나 2(패배)이고 경기가 정해지지 않은 동안은 0이다. 플레이어가 떠나거나 다시 시작한 경기도 0이다.
   - 끝난 경기가 하나도 없으면 `bwr_acquire_last`는 `BWR_NOT_IN_GAME`을 돌려준다. 게임 안 DLL이 있으면 경기당 한 번 읽는 표(지형에서 trigger까지)는 들어 있지 않고, 이것에게 경기는 메뉴에서, 다시 시작에서, 리플레이가 뒤로 되감길 때 끝난다. 게임 메모리를 스스로 읽는 세션(게임 안 DLL이 없거나 `bwr_open_self`)은 그 경기에서 마지막으로 acquire한 frame을 구독한 표와 함께 받는다. 이때 경기는 acquire가 경기를 못 찾거나 다른 경기를 찾으면 끝난다.
   - **리플레이와 저장**: 리플레이를 남기려면 `bwapi.ini`에 `save_replay`를 두고([키](BWAPI-INI.ko.md#auto_menu)) 설정을 적용시킨다. `bwr_game_save`는 진행 중인 경기를 저장 게임으로 저장한다.
7. 게임 프로세스가 끝나면 `bwr_step`과 `bwr_stage`는 `BWR_GONE`을 돌려준다.

기다림과 실패 처리를 뺀 같은 흐름을 Python으로 쓰면 이렇다(그것들은 `abi_lobby.py`와 `abi_match_result.py`를 본다).

```python
from bwrapi import native

abi = native.abi
pid = native.Session.start_game(game_exe)
with native.Session.open_with_commands(pid, 120_000) as session:
    # wait until session.stage() is STAGE_MENU with STAGE_FLAG_IMAGES_READY in its flags
    session.lobby_create(abi.LOBBY_SINGLE_PLAYER, "maps/(2)Boxer.scm", race=abi.RACE_TERRAN).wait(60_000)
    session.lobby_set_slot(1, abi.SLOT_COMPUTER, abi.RACE_PROTOSS).wait(60_000)
    session.lobby_start().wait(60_000)                       # RESULT_OK once the match runs
    session.subscribe(abi.SOURCE_PLAYERS | abi.SOURCE_GAME)
    leaving = False
    while True:
        if not session.step(1000):
            if session.stage().stage != abi.STAGE_MATCH:
                break                                        # the match is left
            continue                                         # no new frame yet
        if (lease := session.acquire()) is None:
            continue
        with lease as frame:                                 # read the tables, session.submit(abi.command_move(...))
            decided = native.column(frame.game, "local_result")[0] != 0
        if decided and not leaving:
            session.submit(abi.command_leave())              # a decided match stays under its result dialog until it is left
            leaving = True
    with session.acquire_last() as last:                     # the last frame of the match that ended
        victory = native.column(last.players, "victory")
```

## 도구 네 가지

**launcher나 대회 진행기.** 게임을 켜고, 경기를 차례로 돌리고, 결과를 모은다.

- 게임마다 `bwr_start`로 켠다. 각 게임의 설정은 `environment`에 `BWAPI_CONFIG_<SECTION>__<KEY>` 변수로 따로 준다(예: `BWAPI_CONFIG_AUTO_MENU__MAP`). 첫 번째 뒤의 모든 시작에 `BWR_START_FLAG_OTHER_INSTANCES`를 주어 게임들이 나란히 돌게 한다([abi_start_instances.py](../examples/python/abi_start_instances.py)). 또는 `StarCraft.exe` 옆 `bwapi-data`에 `bwapi.ini` 하나를 두고, 설정을 적용해 달라고 요청한다(`bwr_config_apply`).
- 경기마다 위의 2~7단계를 돈다: 모드를 정한 `bwr_lobby_create`, `bwr_lobby_start`, 경기가 정해지면 떠나기(`BWR_COMMAND_LEAVE`), `bwr_acquire_last`로 결과 읽기, 로비로 돌아가기. 로비 요청은 다른 종류의 로비 화면에서 스스로 메인 메뉴로 나온다.
- 봇 대 봇: 게임 둘을 켜서 하나는 방을 만들고(`BWR_LOBBY_LAN_HOST`) 다른 하나는 참가하고(`BWR_LOBBY_LAN_JOIN`), 각 게임의 프로세스 id로 BWAPI 봇을 하나씩 돌린다(`bwrapi-run bot.py --inject --process-id <PID>`, 또는 [`bwrapi-bwapi`](../bwapi/README.ko.md)의 launcher `--process-id`). `bwr_instance_number`와 `Game::getInstanceNumber()`가 게임들을 구별한다([게임 여러 개](BWAPI-INI.ko.md#게임-여러-개)).

**관전자 overlay.** 표는 로컬 플레이어의 화면이 보여 주는 것이 아니라 게임 메모리에서 읽는다. 모든 플레이어의 유닛이 들어 있고, 안개 속의 유닛도 있다. 관전자나 리플레이 도구는 이를 게임 위에나 게임 옆에 보여 준다.

- 게임 위에: 내 프로그램이나 게임 안 모듈에서 게임 자체 화면에 그린다([그리기와 입력](#그리기와-입력)). [outside_panel.c](../examples/c/outside_panel.c)와 [abi_panel.py](../examples/python/abi_panel.py)는 게임 밖 프로그램이다. 게임 안 모듈은 [in_game_module.c](../examples/c/in_game_module.c), [hide_interface.c](../examples/c/hide_interface.c), [overlay_pan.c](../examples/c/overlay_pan.c), [screen_filter.c](../examples/c/screen_filter.c), [sharp_overlay.c](../examples/c/sharp_overlay.c)이고, .NET은 [InGameOverlay](../examples/dotnet/InGameOverlay/Module.cs)다. frame 콜백은 게임이 기다리는 동안 게임 스레드에서 frame마다 한 번 도므로 짧게 둔다.
- 게임 옆에: 자기 프로세스에서 `bwr_open(pid)`로 읽고 자기 창을 그리는 프로그램. `bwr_games`가 그 창을 놓을 기준인 프로세스 id와 게임 창의 handle을 준다. `BWR_SOURCE_VIEWPORT`는 게임 화면의 크기를 게임 자체 픽셀로 준다(`screen_width` 곱하기 `screen_height`. 4:3 창은 640 곱하기 480, 16:9 창은 853 곱하기 480). 창의 클라이언트 영역은 이것을 늘려서 보여 주므로, 게임 화면 픽셀 하나는 클라이언트 영역 높이 나누기 `screen_height`개의 창 픽셀이다. `x`, `y`, `zoom`은 화면이 지도의 어느 부분을 보여 주는지 말한다. 그래서 지도 위치는 왼쪽 가장자리에서 `(position - x) * zoom` 게임 화면 픽셀 떨어져 있고, 위쪽에서는 `y`로 똑같이 한다.
- 무엇을 볼지: 관전자로 참가하거나(`bwr_lobby_move`로 관전자 슬롯에 들어가거나 `bwapi.ini`에 `observer = ON`) 리플레이를 연다. 어느 쪽이든 frame에 로컬 플레이어가 없고(`local_player` 255) `BWR_FRAME_FLAG_OBSERVER`나 `BWR_FRAME_FLAG_REPLAY`가 붙는다.
- 보는 사람이 게임 자체 컨트롤로 하는 일을 프로그램은 명령으로 한다([Commands](C-ABI.md#commands)): `BWR_COMMAND_SELECT`, `SELECT_ADD`, `SELECT_REMOVE`는 클릭처럼 어느 플레이어의 유닛이든 고른다(`BWR_SOURCE_SELECTION`이 화면 선택을 읽는다). `SET_VISION`은 한 플레이어의 시야를, `SET_REVEAL_ALL`은 리플레이의 지도 전체를 보이거나 숨기고(`Game.viewed_players`와 `Game.reveal_all`이 읽으며, 게임 자체 메뉴에서 바꾼 것도 읽힌다), `SET_SCREEN_POSITION`은 화면을 옮긴다. 부대 키는 보는 사람에게는 동작하지 않는다. 확대는 읽기만 된다(`Viewport.zoom`).

**리플레이 분석기.** 리플레이나 게임이 기록하는 경기를 읽는다.

- 플레이어처럼 게임에서 리플레이를 열거나, `auto_menu`를 쓰는 `bwapi.ini`의 `map`에 리플레이 파일을 적는다([`map`](BWAPI-INI.ko.md#auto_menu)). 리플레이를 고르는 동안과 재생하는 동안 단계 플래그 `BWR_STAGE_FLAG_REPLAY`가 켜져 있다. `bwr_lobby_create`는 `BWR_LOBBY_SINGLE_PLAYER`에서 리플레이 경로를 `map`으로 받고, `bwr_lobby_start`가 그것을 재생한다([`BwrLobbyConfig.map`](C-ABI.md#bwrlobbyconfig)).
- 표: 분석할 것을 구독한다(`BWR_SOURCE_REPLAY_HEADER`, `BWR_SOURCE_PLAYERS`, `BWR_SOURCE_UNITS` 등). 명령: 직접 기억해 둔 offset부터 `bwr_replay_commands`([abi_replay_commands.py](../examples/python/abi_replay_commands.py)). 끝을 넘은 offset(새 경기가 시작됨)은 0바이트와 offset 0을 읽는다.
- 게임 명령은 리플레이가 하는 일을 바꾸고(`BWR_COMMAND_SEEK_REPLAY`, `SET_SPEED`, `SET_FRAME_SKIP`, `SET_GUI`), 리플레이가 보여 주는 것도 바꾼다(`SET_VISION`, `SET_REVEAL_ALL`, `SELECT`)([Commands](C-ABI.md#game-commands)).

**학습 환경.** 경기를 많이, 빠르게 돌리고 frame마다 상태를 읽는다.

- `bwapi.ini`: 경기를 계속 이어 돌리는 `[auto_menu] auto_menu`, `map`, `auto_restart`, `[starcraft] seed_override`와 `speed_override`, `save_replay`([키](BWAPI-INI.ko.md#bwapiini)). 위처럼 `BWAPI_CONFIG_*` 변수로 게임마다 줄 수 있다. 또는 `bwr_lobby_*`로 로비를 직접 돌린다.
- 게임 명령 `SET_SPEED`, `SET_FRAME_SKIP`, `SET_GUI`는 프로그램에서 속도와 그리기를 바꾼다. 봇에서는 BWAPI 호출 `setLocalSpeed`, `setFrameSkip`, `setGUI`가 같은 일을 한다.
- 경기마다 `bwr_acquire_last`로 결과를 모은 뒤(6단계) 다음 경기를 시작한다.
- 쓰는 source만 구독하면 읽기가 싸다("Fewer sources make a faster read": `bwr_subscribe`).
- 오래 빠르게 돌릴 때는 x64 게임을 쓴다. x86 게임은 아주 긴 경기에서 끝난다([문제 해결](TROUBLESHOOTING.ko.md#x86-게임이-아주-긴-빠른-경기에서-끝난다)).

## 그리기와 입력

프로그램은 두 곳에서 같은 호출로 게임 화면에 그리고, 게임 자체 인터페이스의 모양을 바꾸고, 플레이어의 마우스와 키보드를 가져간다. 하나는 `bwr_open(pid)`로 게임을 여는 내 프로그램이고, 다른 하나는 `bwr_open_self`로 여는 게임 안 모듈이다. 둘 다 게임에 게임 안 DLL이 있어야 한다(`BWR_CAP_SCREEN`). 내 프로그램은 게임에 아무것도 적재하지 않는다. [outside_panel.c](../examples/c/outside_panel.c)와 [abi_panel.py](../examples/python/abi_panel.py)는 설치된 글꼴의 글자가 있는 둥근 패널을 그리고 그 안의 클릭을 세는데, 게임 밖에서 한다.

### 프로그램이 그리는 곳

- **다른 프로세스에서.** 세션은 자기 그리기 목록, 그림, 글꼴, 숨기거나 색 입힌 부분, 필터, 입력 가로채기를 게임 안 DLL에 넘기고, DLL은 게임 자체 세션들의 목록과 함께 그린다. 세션이 닫히거나 그 프로세스가 끝나면 모두 끝난다.
- 다른 프로세스의 세션 몇 개든 한 게임에 그릴 수 있다.
- 내 프로그램에는 게임 화면 갱신에 거는 콜백이 없다. `bwr_render_wait`로 기다렸다가 갱신마다 그리고, 플레이어의 입력은 `bwr_input_poll`로 읽는다.
- **게임 안에서만**: 콜백(`bwr_frame_callback_set`, `bwr_loop_callback_set`, `bwr_input_callback_set`, `bwr_render_callback_set`)과 게임 자체 글꼴(`Shape.font` 0)의 `bwr_text_size`. 마지막은 게임 스레드에서 게임의 글꼴 함수를 돌린다. `bwr_open` 세션은 이것들에 `BWR_UNSUPPORTED`를 받는다. `bwr_font_set` 글꼴의 `bwr_text_size`는 어느 스레드에서나, 어느 종류의 세션에서나 된다.

### 해상도와 레이어

- `BWR_RESOLUTION_GAME`(0, 기본값) 그리기 목록은 게임 화면의 480행(`Viewport.screen_width` 곱하기 `screen_height`)을 기준으로 세고 BWAPI의 모양을 픽셀 단위로 그린다.
- `BWR_RESOLUTION_RENDER` 목록은 게임이 렌더하는 픽셀(`Viewport.render_width` 곱하기 `render_height`, 게임이 화면을 한 번 그리기 전에는 모른다)을 기준으로 센다. 게임 렌더러가 모양마다 목록의 순서대로, 아래 있는 것 위에 알파로 섞고 가장자리를 부드럽게 해서 그린다.
- 모든 세션의 목록은 세 레이어로 그려지고, 각 레이어 안에서는 세션이 처음 그린 순서다.
  1. 맨 아래에 GAME 목록의 모양과 비트맵 글꼴 글자.
  2. 그 위에 sprite, 설치된 글꼴의 글자, RENDER 목록의 모양.
  3. 맨 위에 게임의 TrueType 글꼴 글자. 글자가 아닌 모양은 목록 안에서 그런 글자 뒤 어디에나 있을 수 있다.
- `bwr_draw`가 받지 않는 종류, 좌표, 열 값이 든 목록은 통째로 `BWR_INVALID`로 거절된다. 메시지가 모양과 그 열을 말한다. 목록 픽셀의 사본을 메모리에 담을 수 없을 때는 `BWR_FAILED`이며 세션의 이전 목록을 유지한다.

### 모양의 열

[`BwrShape`](C-ABI.md#bwrshape)에 나열되어 있다.

- `radius`는 상자의 모서리를 둥글게 하고, `feather`는 가장자리를 흐려 지우며(그림자는 옆으로 옮긴 흐린 상자다), `stroke`는 선과 윤곽선의 두께를 정한다.
- `color2`와 `angle`은 채움이나 윤곽선을 두 색 사이에서 바꾸고, `dash`와 `gap`은 선이나 윤곽선을 점선으로 만들며, `arc_start`와 `arc_sweep`은 원이나 타원을 호나 부채꼴로 자른다.
- `rotation`은 상자, 그림, sprite를 돌리고, `slice`는 그림이나 sprite를 가운데만 늘린다.
- `BWR_SHAPE_CLIP`은 뒤따르는 모양을 사각형으로 자르고 `BWR_SHAPE_OPACITY`는 그 알파를 곱한다. 둘 다 같은 종류의 다음 모양이나 목록 끝까지 적용된다.
- 길이는 목록의 픽셀로 센다. `stroke`, `feather`, `dash`, `gap`, 글꼴 크기는 지도가 확대되어도 화면에서 크기를 유지한다.

### 그림

- `bwr_image_set`은 RGBA 픽셀로 세션의 그림 번호 `n`을 만든다. 픽셀은 호출이 돌아오기 전에 복사된다. `pixels`가 NULL이면 그림을 지운다. 사본을 메모리에 담을 수 없으면 `BWR_FAILED`이며 그 번호의 그림을 유지한다.
- 플래그: `BWR_IMAGE_FLAG_PREMULTIPLIED`는 알파가 이미 색에 곱해져 있다는 뜻이고, `BWR_IMAGE_FLAG_NEAREST`는 그림을 확대할 때 픽셀을 네모로 유지한다.
- `n`을 가리키는 `BWR_SHAPE_SPRITE` 모양이 그것을 그린다. 전체 또는 `source_*` 부분을 `color`에 곱해 어떤 크기에서도 부드럽게 그린다.
- 그림은 대체로 호출 몇 밀리초 뒤에 준비된다. `bwr_image_state`가 `BWR_IMAGE_STATE_PENDING`, `READY`, `FAILED`를 알려 준다. 세션이 만들지 않은 번호의 sprite, 준비하지 못한 그림의 sprite는 아무것도 그리지 않는다.
- `bwr_image_share`는 번호를 다른 프로세스가 공유하는 Direct3D 11 질감으로 만들고, 화면 갱신마다 그대로 그린다. 복사도, 다른 프로세스를 기다리는 일도 없다. handle은 `IDXGIResource1::CreateSharedHandle`의 NT handle이며 호출하는 프로세스에서 유효해야 한다(`IDXGIResource::GetSharedHandle`의 handle은 받지 않는다). 다른 프로세스의 세션은 게임의 DLL에 자기 사본을 넘긴다.
- 게임의 Direct3D 11 device는 그것이 필요한 첫 호출(`bwr_image_share`, 픽셀을 준 `bwr_image_set`, sprite나 RENDER 목록이 있는 `bwr_draw`) 뒤 게임의 다음 화면 갱신에서 가져온다. `bwr_open_self` 세션의 `bwr_image_share`가 그 갱신 전에 오면 `BWR_FAILED`로 실패하고, 그 뒤에 오면 device를 찾는다.
- device가 handle로 질감을 열 수 없을 때도 `bwr_image_share`는 `BWR_FAILED`로 실패하고(메시지가 두 경우를 구별한다), 게임이 Direct3D 11 없이 렌더하거나 device가 그 질감을 그릴 수 없으면 `BWR_UNSUPPORTED`로 실패한다.
- 쓸 수 있는 Direct3D 11 device가 없으면(`BWR_CAP_COMPOSER`가 0) 게임 렌더러가 같은 모양을 둥글거나 흐리거나 부드러운 가장자리 없이 평범한 사각형으로 그린다.

### 글자

- `bwr_font_set(font, &spec)`은 세션 글꼴 번호 `font`(1 이상. 0은 게임 자체 글꼴)를 `BwrFont` `spec`으로 정한다. `source`가 글꼴 면이 어디서 오는지 말하고, `pixel_size`는 그것을 그리는 목록의 픽셀로 센 em이다.
  - `BWR_FONT_SOURCE_SYSTEM`: Windows에 설치된 family `name`.
  - `BWR_FONT_SOURCE_GAME`: 게임의 TrueType 글꼴 `game_font`(0~3)의 면. 게임이 메모리에 가진 그대로다. 도구는 파일을 지정하거나 싣지 않고도 게임의 글자로 어떤 크기로든 쓴다. 문자마다 게임이 그리는 면으로 그린다(한글은 먼저 한국어 면, 그다음 게임 자체의 면 순서, 그다음 면 0). 면마다 게임이 하듯 면 0에 맞춰 크기를 정한다. `bwr_game_font_read(game_font, ...)`는 그 면들을 면마다 family, 위치, 바이트와 함께 나열한다. 게임은 메뉴용 면과 경기용 면을 다르게 적재할 수 있으므로 단계가 바뀌면 글꼴을 다시 정한다.
  - `BWR_FONT_SOURCE_GAME_DATA`: 게임 데이터의 경로 `name`(`font/<file>.ttf`)에 있는 글꼴 파일.
- 게임과 게임 데이터의 면은 게임이 도는 곳(게임의 메모리, 설치 폴더)에서 읽는다. `weight` 600부터의 굵게와 `italic`은 흉내 낸다. Windows 10 1703 이상이 필요하다. 다른 프로세스의 세션은 자기 프로세스에서 재기 위해 게임의 메모리와 설치 폴더를 같은 방식으로 읽는다.
- `font`가 그 번호인 글자 모양은 그 글꼴로 그려지고, 어떤 해상도에서도 선명하며, 두 해상도 어느 목록에서나, 렌더러의 다른 모양처럼 자기 목록의 순서대로 그려진다. 그래서 뒤의 모양이 그것을 덮고, `rotation`, `BWR_SHAPE_CLIP`, `BWR_SHAPE_OPACITY`가 그것에 작용한다.
- `font` 뒤의 열은 `outline`, `shadow_*`, (`x1`, `y1`) 둘레의 `align`과 `valign`, 줄이 바뀌는 `wrap_width`, 줄 사이(`line_gap`)와 문자 사이(`letter_gap`)의 간격, `max_lines`를 준다.
- 설치되지 않은 family나 게임 데이터에 없는 파일은 `BWR_FAILED`로 실패한다. 다른 글꼴로 대신하지 않는다. 글꼴에 없는 문자는 그 문자가 있는 설치된 글꼴로 그린다.
- 문자는 글꼴의 kerning으로 하나씩 배치한다. 합자, 이어지거나 결합하는 문자, 오른쪽에서 왼쪽으로 쓰는 줄, 순서를 바꾸는 문자 체계는 없다.
- 처음 보는 glyph는 게임의 스레드 곁에서 만들고, 글자는 그것들이 준비된 뒤의 화면 갱신부터 온전히 보인다.
- **잰 글자.** `bwr_text_size(shape, text, resolution)`는 글자 모양 `shape`가 그리는 대로(`text_size`, `font`, `wrap_width`, `max_lines`, 간격. 위치, 종류, 색은 아니다) 가장 넓은 줄의 너비와 모든 줄의 높이를 해상도의 픽셀로 돌려준다. 그 크기의 상자를 글자 뒤에 틈 없이 세운다. 게임 자체 글꼴에서는 게임 스레드에서만 된다(`bwr_open_self` 세션의 frame, loop, input, render 콜백). 다른 곳에서는 `BWR_INVALID`로 실패한다. `BWR_RESOLUTION_RENDER`에서는 게임이 화면을 처음 갱신하기 전에 `BWR_FAILED`로 실패한다.

### 모양 놓기

- **지도 점.** `BWR_COORDINATES_MAP_ANCHOR`는 모양의 좌표를 목록의 픽셀로, 화면이 지도 픽셀(`anchor_x`, `anchor_y`)을 보여 주는 곳에서부터 잰다. 배지는 화면에서 크기를 유지하고, 화면이 스크롤되면 그 지도 점을 따라간다. `BWR_COORDINATES_MAP`은 화면이 지도를 보여 주는 대로 모양을 놓고 크기를 맞춘다.
- **대상.** `target`이 있는 모양은 다음 위에 놓인다.
  - 유닛(`BWR_TARGET_UNIT`, `target_id`는 그 `BwrUnits.id`. `target_box`가 충돌 상자나 게임이 그 유닛을 그리는 그림을 고른다).
  - 콘솔의 한 부분(`BWR_TARGET_PART`, `target_id`는 `BWR_PART_*` 비트 하나).
  - 메뉴 화면의 컨트롤(`BWR_TARGET_CONTROL`. 화면 이름은 목록의 글자에서 `target_name_offset`과 `target_name_len`으로 가리키고, `target_id`는 `bwr_menu_read`가 나열하는 컨트롤 id). 유닛 여러 개를 선택한 칸도 컨트롤이다: 화면 `StatData`와 선택 순서의 칸 컨트롤 id.
  - 미니맵의 지도(`BWR_TARGET_MINIMAP`, `target_x`와 `target_y`는 지도 픽셀).
  - 또는 화면 전체(`BWR_TARGET_SCREEN`).
- 게임 안 DLL이 화면 갱신마다 대상의 사각형을 찾으므로, 새 목록 없이도 모양이 움직이는 유닛과 스크롤되는 화면을 따라간다.
- 모양의 첫 점은 `target_x`, `target_y`(사각형의 너비와 높이에 대한 비율)에 목록 픽셀의 `x1`, `y1`을 더한 곳이다. 다른 점들은 사각형에서 `span_x`, `span_y`만큼 더 떨어진 곳에서 시작한다. 그래서 (0, 1)에서 시작해 span이 (`fraction`, 0)인 막대는 유닛 너비의 `fraction`이다.
- 화면 밖 유닛 위의 모양은 `BWR_TARGET_EDGE_KEEP`(화면 가장자리에 둔다)이나 `BWR_TARGET_EDGE_TURN`(유닛 쪽으로 돌린다)일 때만 그려진다. 보이지 않는 대상(죽었거나, 실렸거나, 시야 밖인 유닛. 열려 있지 않은 부분이나 화면) 위의 모양은 그려지지 않는다.
- `bwr_target_read`는 사각형 자체(`BwrTargetRect`)를 렌더 픽셀과 게임 화면 픽셀로 준다. 대상 둘레에 자기 인터페이스를 배치하는 프로그램을 위한 것이다. `BWR_CAP_SCREEN_PARTS`가 필요하고, 감시가 시작된 뒤의 화면 갱신부터 답한다. 대상을 처음 읽으면 감시가 시작되고, `bwr_target_unwatch`가 끝내거나 세션이 닫힐 때까지 이어진다. DLL이 화면 갱신마다 감시 중인 사각형을 모두 구하므로, 많은 유닛을 차례로 따라가는 도구는 더 필요 없는 감시를 끝낸다.
- **레이어.** `layer`는 모양을 게임 자체 그리기 사이에 놓는다.
  - `BWR_LAYER_CONSOLE`(기본값): 콘솔 위.
  - `TERRAIN`: 땅과 creep 위, 모든 유닛 아래.
  - `SPRITES`: 모든 유닛 위.
  - `WORLD`: 세상, 그 전장의 안개와 탐험하지 않은 곳의 검정 위, 콘솔과 게임 메뉴 아래.
  - `CURSOR`.
  - 유닛 위 모양은 `UNDER_UNIT`과 `OVER_UNIT`: 그 유닛의 그림 바로 아래나 바로 위.

  세상 레이어(`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`)는 게임의 전장의 안개보다 먼저 그려지므로 안개가 이것들을 어둡게 한다.

### 움직임과 유리

- **움직임.** 0이 아닌 `key`가 있는 모양은 세션이 보내는 목록들 사이에서 움직인다. 다음 목록에 같은 key가 있으면, 모양은 `delay` 밀리초 뒤부터 `duration` 밀리초 동안 `ease`(`BWR_EASE_LINEAR`, `IN`, `OUT`, `IN_OUT`, `SPRING`)대로 지금 보이는 곳에서 새 위치, 크기, 색으로 간다.
- 새로 나타나는 key는 `enter_*` 열(offset, 크기, 알파)에서 들어오고, 목록에서 빠진 key는 거기로 사라진다. 사라지는 중에 돌아온 key는 지금 보이는 곳에서 이어 간다.
- DLL이 그 사이의 모든 화면 갱신을 그리므로 프로그램은 무언가 바뀔 때만 목록을 보낸다. `pulse_*`와 `wave`는 모양의 먼 상태를 반복하고(깜박임, 물결), `spin`은 그것을 돌린다. 각도는 가까운 쪽으로 돈다. 나머지는 [`BwrShape`](C-ABI.md#bwrshape)에 있다.
- **유리.** `backdrop_blur`가 있는 상자, 원, 타원은 유리다: 그 아래의 게임 화면을 흐려서 그 색 아래에 그린다(`backdrop_darken`과 `backdrop_desaturate`가 음영을 준다). 유리 아래에 있는 것은 화면 갱신이 보여 주는 게임의 세상이며, 유닛과 안개가 들어 있고, 콘솔, 메뉴, 어느 목록의 모양이든 그 위에 얹히기 전의 것이다.
- `BWR_CAP_COMPOSER`가 없을 때, 세상 레이어(게임이 아직 세상을 그리는 곳)에서, 게임이 화면을 그리지 않는 동안(최소화한 창)에는 유리가 자기 색만 그린다.

### 게임 그림

- `bwr_image_game(image, kind, id, flags)`는 그림 번호를 게임 자체 데이터의 그림(`BWR_GAME_IMAGE_*`: 명령 아이콘, wireframe, 부대나 수송 wireframe, 유닛 틀)으로 정한다. 게임이 그리는 그 아트다.
  - SD를 그리는 게임은 SD 그림을 준다(아이콘은 최대 32픽셀).
  - HD를 그리는 게임은 아이콘과 부대·수송 wireframe을 원래 크기로 주고(아이콘은 최대 128픽셀), wireframe과 유닛 틀은 절반 크기로 준다(원래 크기 파일은 그림 하나가 백 메가바이트와 수십 메가바이트다).
  - `BWR_IMAGE_FLAG_SD`는 게임이 무엇으로 그리든 SD 아트를 가져온다.
- 크기가 다른 sprite는 그림을 부드럽게 늘이거나 줄인다. `BWR_CAP_COMPOSER`가 있을 때 작게 그리면 일렁이지 않는다.
- 게임 안 DLL의 스레드가 그림을 해독하므로 `bwr_image_state`는 `READY`(게임 데이터에 그런 그림이 없으면 `FAILED`)가 될 때까지 `BWR_IMAGE_STATE_PENDING`이다.
- 아이콘과 wireframe은 회색 마스크다. sprite의 `color`가 그 회색에 곱해지므로 마스크보다 밝게 나오지 않는다. `BWR_IMAGE_FLAG_TINT`를 주면 마스크의 밝기가 흰색 위의 덮는 정도가 되고(가장 밝은 픽셀이 불투명), sprite는 그림 전체를 자기 `color`로 그린다.
- **픽셀 자체.** `bwr_picture_read(game, kind, ids, count, max_side, flags, &pictures)`는 같은 그림의 RGBA 픽셀을 내준다. 그림 파일을 싣지 않고 다른 곳(launcher의 창, 설정 페이지)에 그림을 보여 주려는 프로그램을 위한 것이다.
  - 데이터에 있으면 긴 변이 `max_side` 픽셀 이상인 HD 아트를 주고, `BWR_IMAGE_FLAG_SD`가 있으면 SD 아트를 준다. `max_side`로 면적 평균으로 줄인다(0: 데이터가 가진 그대로, HD 아이콘은 128픽셀). `BWR_IMAGE_FLAG_TINT`는 `bwr_image_game`과 같게 동작한다. 이 함수가 받는 플래그는 이 둘이다.
  - `game`은 게임의 실행 파일(`bwr_start`가 켜는 것, 또는 실행 중인 게임의 프로세스 이미지)이나 설치 폴더다. NULL이면 호출하는 프로세스 자신의 실행 파일이다.
  - 세션도, 실행 중인 게임도, 게임 안 DLL도 필요 없다. 호출한 스레드에서 설치 폴더의 데이터 파일을 읽고, 해독이 끝나면 돌아온다. 모든 명령 아이콘이 몇 밀리초, 유닛 그림이 수십 밀리초다. 같은 종류의 그림은 한 호출로 많이 읽고, frame 콜백에서는 부르지 않는다.
  - 결과(`BwrPictures`. id마다 순서대로 `BwrPicture`가 있고 각각 자기 `status`가 있다)는 `bwr_picture_release`까지 유지된다. Python `native.picture_read`와 .NET `BwrSession.PictureRead`는 픽셀을 복사해 내고 해제한다.
  - 유닛의 명령 아이콘은 그 유닛 id다. upgrade나 tech의 아이콘은 `BWR_SOURCE_DAT_UPGRADES`나 `BWR_SOURCE_DAT_TECH`의 `icon` 열이며, `bwr_dat_read`가 경기 없이 읽는다. [abi_game_pictures.py](../examples/python/abi_game_pictures.py)는 아이콘 몇 개를 파일로 쓴다.

### 게임 자체 인터페이스

- `bwr_ui_hide`는 게임의 세상과 인터페이스를 [`BWR_PART_*`](C-ABI.md#screen-parts) 부분별로 숨긴다. HUD 전체, 또는 하나씩 미니맵, 초상화, 유닛 정보, 명령 카드, 메뉴 버튼, 자원, 점수판, 채팅 입력, 콘솔 틀, 커서, 그림자, 선택 원, 체력 막대, 글자.
- `bwr_tint_set`은 세션의 색 입히기 표(`BwrTint`)를 바꾼다. 각각은 모양이 대상을 이름 붙이는 방식으로 이름 붙인 대상에 곱하는 색이다(알파가 1보다 작으면 반투명).
  - 유닛은 자기 그림에 색이 입혀지고, 색을 주면 게임이 그 주인의 부분을 그리는 색으로 입힌다.
  - 콘솔 부분, 메뉴 컨트롤, 미니맵, 화면은 자기 사각형(대상에 대한 비율. 0, 0, 1, 1이 전체)에서 색이 입혀지고, `parts`(0: 모든 명령)의 `BWR_PART_*` 비트에 해당하는 게임의 그리기 명령이 곱해진다. 선택한 유닛 패널의 칸마다 자기 명령으로 그려지므로 칸마다 사각형을 두면 칸 하나에 색이 입혀진다. 사각형 여럿에 걸치는 글자나 색 입힌 quad는 quad마다 색이 입혀진다. 체력 막대는 색을 입힐 수 없다.
- `bwr_cursor_scale`은 제자리에 있는 한 점을 중심으로 게임 커서를 더 크게 그린다. `bwr_cursor_read`는 게임이 커서를 그린 quad(`BwrCursor`)를 렌더 픽셀과 게임 화면 픽셀로 주고, 숨겨져 있을 때도 준다.
- `bwr_world_height(session, share)`는 게임의 세상이 화면 높이의 위쪽 `share`(0.5~1)를 차지하게 요청한다. 1은 세상을 콘솔 뒤, 화면 아래까지 그리고, 0은 요청을 거둔다.
- `bwr_unexplored_shade(session, shade)`는 플레이어가 아직 탐험하지 않은 지도 부분을 게임 화면과 미니맵에 얼마나 어둡게 그릴지 정한다. 1은 게임 그대로의 검정, 0은 탐험했지만 시야 밖인 곳과 같은 어둡기다. 1보다 작으면 그 검정 밑의 지면이 비쳐 보인다. 게임이 아는 것과 게임이 그곳에 그리지 않는 것은 그대로다. 게임이 Direct3D 11로 그릴 때(`BWR_CAP_COMPOSER`)만 효과가 있다. 그곳의 건물과 자원은 `BWR_COMMAND_ADD_FOG_SPRITES` 명령이 fog sprite를 남기기 전까지 그려지지 않는다. fog sprite는 시야 밖 건물·자원에 대해 게임이 간직하는 그림(`BWR_SOURCE_FOG_SPRITES`의 행)이고, 이 명령은 플레이어가 본 적 없는 유닛의 것을 만든다. 게임은 그것을 안개 밑에 그리고 그 자리가 시야에 들어오면 지운다. 이 게임의 화면만 바뀐다.
- 콘솔을 화면에서 치우려면 숨기고(`BWR_PART_HUD`, 또는 `BWR_PART_CONSOLE_FRAME`에 대화상자 부분 `BWR_PART_MINIMAP`부터 `CHAT_INPUT`까지를 부분별로 골라 더해) 세상 비율 1을 요청한다. 그러면 세상이 화면을 채운다. 게임이 다시 배치하는 것은 [`bwr_ui_hide`](C-ABI.md#bwr_ui_hide)와 [`bwr_world_height`](C-ABI.md#bwr_world_height)가 말한다.
- 이 호출들은 HUD 숨기기를 넘어서면 `BWR_CAP_SCREEN_PARTS`가 필요하다. 프로그램이 숨기거나 요청한 것은 세션이 사는 동안만 유지되고, 세션 여럿이 같은 부분을 숨기거나 색 입힐 수 있다.
- 게임의 한계 둘: 세상 비율이 없으면 숨긴 미니맵이나 콘솔의 자리는 어둡게 남는다. 게임이 그 뒤에 아무것도 그리지 않기 때문이다. 그리고 숨긴 요소의 자리는 여전히 플레이어의 클릭을 받는다. 그 자리의 세상에 대한 클릭이 아니라 게임 자체 요소의 클릭이다. 그 자리 위에 입력 가로채기를 두어 가져간다.
- **미니맵.** `BWR_PART_MINIMAP_TERRAIN`, `_UNITS`, `_ALERTS`, `_VIEW`는 미니맵의 부분을 하나씩 숨기고, `parts`가 이것을 가리키는 `bwr_tint_set` 색은 그 부분에 색을 입힌다. 게임은 모든 유닛의 점을 한 그림에 그리므로 점의 색이나 크기를 하나씩 바꿀 수 없다. `BWR_PART_MINIMAP_UNITS`를 숨기고 [unit_alerts.c](../examples/c/unit_alerts.c)처럼 `BWR_TARGET_MINIMAP` 위의 모양으로 점을 그린다.

### 플레이어의 입력

- `bwr_input_capture`는 게임 대신 세션의 대기열에 넣는다: 사각형(게임 화면 픽셀이나 렌더 픽셀) 안의 마우스 사건, 키보드(`BWR_CAPTURE_FLAG_KEYBOARD`), 마우스 전체(`BWR_CAPTURE_FLAG_MOUSE`). `BWR_CAPTURE_FLAG_WATCH`는 가져가지 않는 사건도 대기열에 넣고, 그 사건들은 게임에 계속 간다.
- 세션이 가져가는 곳에서 눌린 마우스 버튼이나 키는 올라올 때까지 세션의 것으로 남고, 게임에서 눌린 것은 게임에서 올라온다.
- 키보드 가로채기는 시스템 키(F10, alt, alt와 F4)도 가져간다. Windows가 게임 창보다 먼저 처리하는 것(alt와 tab, Windows 키, control과 alt와 delete)만 붙잡아 둘 수 없고, focus와 leave 사건도 그렇다.
- 가로채기가 포인터의 움직임을 쥐고 있는 동안 게임은 포인터를 마지막으로 본 곳(게임에 닿은 마지막 이동, 또는 `bwr_mouse`의 점)에서 본다. 게임 자체의 포인터가 거기 머물고 화면은 가장자리에서 스크롤되지 않는다. 그동안 움직이는 포인터가 필요한 도구는 `BWR_PART_CURSOR`를 숨기고 사건의 점에 자기 포인터를 그린다.
- `bwr_input_poll`은 대기열의 `BwrInput` 사건을 가져간다. 대기열은 마지막 512개를 담고(대기열을 채우는 게임의 창 프로시저가 세션을 기다리거나 자리를 늘리지 않으므로 수가 정해져 있다), 호출이 몇 개를 잃었는지 말해 준다. 점은 게임 화면 픽셀의 `x`, `y`와 렌더 픽셀의 `render_x`, `render_y`로 온다. 종류에는 휠, 가로 휠, leave, focus, IME 사건이 있다. IME로 입력한 문자열은 `BWR_INPUT_IME_UPDATE`와 `BWR_INPUT_IME_RESULT` 사건으로 오고, `bwr_input_text`가 그 글자를 읽는다.
- 게임 안 모듈은 input 콜백에서 같은 사건을 가져올 수 있고, 콜백이 0이 아닌 값을 돌려주면 사건을 게임에 주지 않을 수 있다.
- `bwr_mouse`의 사건(`BWR_MOUSE_WHEEL_UP`과 `WHEEL_DOWN`은 휠을 돌린다)은 플레이어의 마우스와 같은 경로로 가므로 도구가 이것으로 자기 가로채기를 시험할 수 있다.
- `Viewport.menu_open`은 게임 메뉴나 대화상자(F10과 그것이 여는 화면)가 경기 위에 서 있는 동안 1이다. 메뉴가 게임을 멈추지 않는 네트워크 경기에서도 그렇다. `BWR_LAYER_WORLD`의 HUD는 그런 메뉴 아래에 저절로 놓이고, 다른 레이어의 것은 1을 읽는 동안 숨길 수 있다.

## 사건과 소리

경기에서 일어나는 일에 반응하는 프로그램은 frame마다 표를 비교하는 대신 사건 대기열을 따라가고, 게임 소리 곁에서 자기 소리를 재생한다.

- 사건. `bwr_events_subscribe(session, kinds)`는 비트 `1 << BWR_EVENT_*`가 켜진 종류를 따라간다(0이면 멈춘다). `bwr_events_poll`은 `BwrEvent` 대기열을 오래된 것부터 가져가고, 프로그램이 제때 가져가지 않아 잃은 사건의 수를 함께 준다(대기열은 1024개를 담는다). 종류:
  - 경기의 시작, 끝, 일시정지, seek. 떠나는 플레이어와 그 결과.
  - 유닛의 생성, 완성, 변태, 파괴, 주인 바뀜, 탑승, 하차, 보임, 숨음. 보임과 숨음은 화면이 그리는 것을 따른다: 로컬 플레이어 자신의 유닛과 그와 시야를 공유하는 플레이어의 유닛이며, 투명화하거나 땅에 묻은 유닛은 자기 것이거나 탐지될 때만이다.
  - 핵. 생산(건물이 생산하는 유닛, 또는 larva, Hydralisk, Mutalisk가 변하는 유닛. 일꾼의 건설, 애드온, 건물의 다음 형태는 아니다. 부화하는 알은 `BWR_EVENT_TRAIN_COMPLETE`다). 연구와 upgrade의 시작, 취소, 완료.
  - `BWR_EVENT_UNDER_ATTACK`, 미니맵 핑, 그리고 `BWR_CAP_GAME_SOUNDS`가 있는 게임에서는 게임 자체 소리(`BWR_EVENT_GAME_SOUND`).

  유닛 사건은 유닛, 그 주인, 종류, 위치를 담는다. 사건이 이름 붙이지 않은 필드에는 없음 값이 들어간다([Events and sounds](C-ABI.md#events-and-sounds)). 세션이 따라가기 시작할 때 이미 있던 유닛과 플레이어는 사건을 일으키지 않는다.
- 사건이 오는 때. 게임 안 DLL은 frame을 진행하는 frame 경계마다, frame을 게시하는 것과 같은 읽기로 사건을 정하고, 따라가는 종류에 필요한 것만 읽는다. `bwr_open_self` 세션의 frame 콜백은 자기 frame의 사건을 가져가고, 다른 프로세스의 `bwr_open` 세션은 DLL이 자기를 위해 대기열에 넣은 것을 가져간다. `BWR_CAP_EVENTS`가 이것이 동작한다고 알려 준다.
- 소리. `bwr_sound_set(session, number, wav, bytes)`는 세션에 WAV 파일을 준다(8~32비트 정수 PCM이나 32비트 float, 아무 rate나. 복사된다). `bwr_sound_play(session, number, volume, pan, flags, &voice)`는 그것을 voice로 곧바로 재생하고, `BWR_SOUND_FLAG_LOOP`는 반복하며, `bwr_sound_stop`은 voice 하나나 세션의 모든 voice를 끝낸다. 모든 세션의 voice는 게임 자체 소리 곁에서 게임 안 DLL의 출력 하나로 섞이고, 게임의 효과 음량을 따른다. 설정에서 게임 소리가 꺼져 있으면 조용하다. 64개 voice가 동시에 재생되고, 새 voice는 가장 오래된 것을 멈춘다. `BWR_CAP_SOUND`가 이것이 동작한다고 알려 준다.
- 게임 자체 소리. `bwr_sound_rule(session, game_sound, action, value, sound)`는 게임의 효과음(`BWR_SOURCE_SOUND_EFFECTS`의 행)을 끄거나(`BWR_SOUND_RULE_MUTE`), 음량을 바꾸거나(`VOLUME`), 세션의 소리로 바꾼다(`REPLACE`). `BWR_EVENT_GAME_SOUND`는 게임이 어떤 소리를 재생하는지 알려 준다. 둘 다 `BWR_CAP_GAME_SOUNDS`가 필요하다. `bwr_start`로 켠 게임에는 있고, 프로그램이 나중에 붙은 게임에는 없어서 거기서는 `BWR_UNSUPPORTED`로 실패한다.

Python: `session.events_subscribe(1 << abi.EVENT_UNIT_DESTROY)`, `events_poll`, `sound_set`, `sound_play`, `sound_stop`, `sound_rule`. .NET: `EventsSubscribe`, `EventsPoll`, `SoundSet`, `SoundPlay`, `SoundStop`, `SoundRule`. [unit_alerts.c](../examples/c/unit_alerts.c)는 다친 유닛에 체력 막대를 달고, 미니맵의 점을 그리고, 잃은 유닛과 공격마다 삐 소리와 함께 유리 패널을 보여 준다. [abi_events.py](../examples/python/abi_events.py)는 공격받은 유닛에 고리를 두른다.

## 설정 화면의 탭

게임의 설정 화면(메인 메뉴의 것과 경기 중 메뉴의 것: F10, 그다음 Options)은 게임이 자기 브라우저에 내주는 웹 페이지, 곧 패널 `OptionsPanel`이다. `bwr_panel_html_set(session, "OptionsPanel", html)`은 세션이 열려 있는 동안 게임이 그 페이지를 내줄 때마다 도구의 HTML을 `</head>` 바로 앞에 넣는다(`BWR_CAP_PANEL_HTML`. 내 프로그램에서도 게임 안 모듈에서도 된다). 자기 탭을 더하는 도구의 흐름은 [abi_settings_tab.py](../examples/python/abi_settings_tab.py)가 하는 대로 다음과 같다.

1. 도구가 127.0.0.1에서 작은 HTTP 서버를 시작하고, 거기서 자기 탭 스크립트를 적재하는 `<script>`를 등록한다. 이미 열린 페이지는 가지고 있던 것을 유지한다. 화면이 열릴 때마다 페이지를 새로 적재하므로 탭은 화면이 다음에 열릴 때부터 보인다.
2. 탭 스크립트가 페이지 안에 탭을 만든다: 탭 목록의 라벨 하나와 내용을 담을 pane. 페이지와 그 마크업은 게임의 것이므로(Preact가 그린다) 스크립트는 게임이 만든 대로 페이지에서 자기 자리를 찾고, 게임이 노드를 치운 곳에서는 다시 만든다(`MutationObserver`). 게임 업데이트가 그 이름을 바꿀 수 있다. 지원하는 판에서 탭 목록은 `nav.Tab-nav`이고 항목은 `label.Tab-label`이며 끝에 `div.Tab-nav-fill`이 있고, 열린 탭은 그 뒤의 `section.Tab.active` 하나다. section은 내용 위에 클릭을 받는 레이어를 깔므로 도구의 내용에 `position: relative; z-index: 1`을 준다. 페이지 자체 스타일이 `input` 요소의 모양도 정한다.
3. 페이지는 도구의 서버와 이야기한다. 페이지의 origin은 `http://127.0.0.1:<game port>`이고 페이지에 content security policy가 없어서 `fetch`와 `<script src>`가 도구의 port에 닿는다. 서버는 페이지가 답을 읽을 수 있도록 `Access-Control-Allow-Origin`으로 답한다. `text/plain`의 `POST`는 preflight가 필요 없다. 스크립트가 실행될 때 보내는 요청이 도구에게 화면이 열렸음을 알린다. 페이지 URL(`location.search`)의 `locale=`은 게임의 언어다.

탭 스크립트는 `async`로 적재한다. 답하지 않는 도구가 화면을 붙잡는다. 게임은 자기 화면의 일부 컨트롤을 페이지 위에 그린다. 한국어 클라이언트에서는 `IDD_OPTIONS_POPUP` 화면(`bwr_menu_read`가 나열하는 이름)의 이용 등급 그림이 탭 목록의 아래쪽과 도구가 거기 보여 주는 모든 것을 덮는다. `bwr_menu_hide(session, "IDD_OPTIONS_POPUP", id, 1)`은 도구의 탭이나 창이 열려 있는 동안 그런 컨트롤을 숨기고, 닫힐 때 `bwr_menu_hide(session, "IDD_OPTIONS_POPUP", id, 0)`이 다시 보이게 한다. 호출은 화면이 열릴 때마다 무엇을 숨길지 말하고, 게임의 컨트롤은 아무 세션도 숨기지 않으면 자기 보임 플래그를 되찾으며, 세션을 닫으면 그 세션이 숨긴 것이 보인다. id는 도구에 적어 넣지 말고 `bwr_menu_read`에서 읽는다(그림은 `BWR_MENU_KIND_IMAGE`). 게임 업데이트가 번호를 새로 매길 수 있다. 다른 패널(`GameCreatePanel`, `MapBrowserPanel` 등)도 그 페이지의 `<route path="panel/<Name>">`이 주는 이름으로 같은 방식으로 HTML을 받는다.

## 직접 만든 서버로 경기하기

BWRAPI는 relay 서버를 운영하지 않는다. [bwapi.ini, `[relay]`](BWAPI-INI.ko.md#프레임)의 frame으로 말하는 서버를 직접 돌리고 게임들이 거기에 접속한다. [relay_server.py](../examples/python/relay_server.py)는 출발점으로 쓰라고 Python 파일 하나로 만든 서버다.

- `[relay] server`를 정하면 코드 패치가 있는 게임([BWRAPI가 켠 게임](#켠-게임과-붙은-게임))은 x64든 x86이든 네트워크 경기의 turn을 내 TCP relay에 보내고 frame마다 turn을 거기서 받는다. relay를 함께 쓰는 게임들은 lockstep으로 경기한다.
- 로비, 메뉴, 네트워크 플레이어가 없는 경기는 여전히 게임 자체 네트워크를 쓴다.
- 코드 패치가 없는 게임에서는 이 키들이 아무것도 하지 않고, 게임 안 DLL의 로그(`bwrapi.log`)가 그렇다고 적는다. `[relay] room`은 어느 게임에서나 동작한다.
- `BWR_CAP_RELAY`는 게임이 relay를 위해 turn 함수를 hook하면 켜지고 그대로 있다. 그 뒤 모든 네트워크 경기는 turn을 relay에서 받는다. relay에 닿기 전이나 연결이 끊긴 뒤 시작한 경기는 게임 자신의 대기 대화상자를 보이며 relay를 기다리고, 게임이 relay에 닿으면 계속한다. 지금 relay 상태는 `BWR_SOURCE_NET`의 `link` 열이 알려 준다. 1은 연결됨, 2는 연결되지 않음(아직 닿지 않았거나 연결이 끊겼다. 게임은 계속 시도하고 경기는 기다린다), 3은 relay가 진행 중인 경기를 거절함(경기는 기다리고 떠날 수만 있다), 0은 게임의 turn을 relay가 나르지 않음이다. hook이 설 때 이미 돌던 경기는 끝까지 게임 자신의 네트워크로 진행한다.

| 키 | 뜻 |
|---|---|
| `server` | relay의 `host:port`. 비우면 끈다 |
| `timeout` | relay에서 frame이 하나도 오지 않아 게임이 연결이 끝났다고 보고 다시 연결하기까지의 초, 1 이상(기본값 5). relay는 1초마다 `K`를 보낸다 |
| `depth` | 경기에서 이 게임이 자기 turn을 몇 turn 앞서 두는지, 1~15(기본값 0: relay의 `B`나 게임 자체의 지연). `BWR_COMMAND_SET_NET_DEPTH`가 경기 중에 바꾼다 |

게임이 시작되기 전에, `bwapi-data\bwapi.ini`에 또는 `BWAPI_CONFIG_RELAY__SERVER`, `BWAPI_CONFIG_RELAY__TIMEOUT`, `BWAPI_CONFIG_RELAY__DEPTH`로 정한다(`BwrStartOptions`의 `environment`가 게임마다 따로 준다). 게임은 `bwrapi.dll`이 frame hook을 설치할 때, 그리고 relay가 정해졌을 때만 turn 함수를 hook한다.

각 게임은 relay에 경기에 슬롯이 무엇이 있고 어느 것이 자기 것인지 알린다: 사람은 network id로, 관전자는 8~11로, 게임 자체의 플레이어 표에서 가져온다([경기의 슬롯](BWAPI-INI.ko.md#경기의-슬롯)). 이를 이름 붙이는 키는 없고, relay는 플레이어 수가 필요 없다. frame, 깊이, 떠남과 drop, 재연결은 [bwapi.ini, `[relay]`](BWAPI-INI.ko.md#relay)에 있다. turn 함수를 hook하는 방법은 [구조, 코드 패치](ARCHITECTURE.ko.md#코드-패치)에 있다.

**깊이 고르기.** 깊이를 고르는 launcher나 래더는 `BWR_SOURCE_NET`을 읽고 스스로 정한다. BWRAPI는 재기만 하고 정책을 정하지 않는다.

- 표의 첫 행이 이 게임이다. `rtt_us`는 relay까지의 왕복(1초에 한 번 잰다)이고, `stalls`와 `stall_us`는 relay가 다음 step을 주지 않아 게임이 멈춰 선 횟수와 시간이며, `slack_us`와 `slack_min_us`는 게임이 step을 요구하기 얼마 전에 게임에 온전히 와 있었는지 말한다(음수: 게임이 기다렸다).
- 나머지 행은 relay가 슬롯마다 말하는 것이다. `late_us`는 그 슬롯의 turn이 relay에 얼마나 늦게 닿는지이고, `rtt_us`는 그 슬롯의 게임이 재서 보고한 왕복이다.
- 프로그램은 여유가 넓게 유지되는 동안 깊이를 낮추고, 기다림이 늘면 올린다. 이 게임에는 `BWR_COMMAND_SET_NET_DEPTH`, 어느 슬롯에든 relay의 `B` frame을 쓴다.
- 표는 적용 중인 깊이와 누가 정했는지를 보여 준다(`depth`, `depth_source`). BWAPI의 `getLatencyFrames()`가 이것을 따르므로 봇의 지연 보정이 명령의 실제 지연과 맞는다.

측정값을 나르는 relay frame은 [bwapi.ini, `[relay]`](BWAPI-INI.ko.md#측정)에 있다. [abi_net_depth.py](../examples/python/abi_net_depth.py)는 표를 읽고 인자로 준 깊이를 정한다.

## 네트워크를 넘어 LAN 게임에 들어가기

각 게임에 `[relay] server`와 `[relay] room`을 정하면, 한 방의 게임들은 relay를 거쳐 서로의 LAN 방을 나열하고 한 LAN에 있는 것처럼 들어간다([bwapi.ini, LAN 터널](BWAPI-INI.ko.md#lan-터널)). 이 위에 launcher를 만들려면:

1. 경기의 방 key를 고르고(최대 255바이트. key의 뜻은 relay가 정한다), 모든 게임에 `BwrStartOptions`의 `environment`로 같은 `BWAPI_CONFIG_RELAY__SERVER`와 `BWAPI_CONFIG_RELAY__ROOM`을 준다.
2. `bwr_capabilities`에서 `BWR_CAP_LAN_TUNNEL`을 기다린다. 게임이 방에 있다는 뜻이다.
3. 첫 게임에는 게임 이름과 함께 `BWR_LOBBY_LAN_HOST`를, 나머지에는 그 이름과 함께 `BWR_LOBBY_LAN_JOIN`을 요청한다(또는 `bwapi.ini`의 `auto_menu = LAN`). 플레이어, 관전자, 컴퓨터 슬롯은 LAN 게임과 같다.

게임에는 자기 LAN 화면처럼 게임에 딸린 Bonjour 서비스가 필요하다.

## 로비 없이 경기 시작하기

`bwr_match_start`(`session.match_start`, `BwrSession.MatchStart`)는 메뉴에서 로비 화면 없이 네트워크 경기를 시작한다. 게임이 로비가 했을 대로 세션, 맵, 플레이어, seed를 정한 뒤 경기로 간다. 매칭 서버가 경기를 정하고 모든 플레이어의 프로그램에 같은 설명을 보낸다: 맵 파일, 게임 종류, seed, turn 속도와 지연, 명단(`BwrMatchPlayer`: 플레이어마다 슬롯, 종족, 이름, 사람마다 network id). 각 프로그램은 자기 게임을 켜고 그 설명과 자기 사람의 network id(`local_network_id`)로 `bwr_match_start`를 부른다. 같은 설명을 받은 게임들은 첫 frame부터 같은 경기를 한다. DLL은 게임이 명단을 앉힐 수 있는지만 확인하고 아무것도 정하지 않는다.

1. 게임마다 `bwr_start`와 `[relay]` 키 `server`(relay)로 켠다(`BwrStartOptions`의 `environment`가 게임마다 따로 준다). 게임 자기 슬롯은 그 `local_network_id`이고, 경기의 슬롯은 명단의 network id다.
2. 사람이 둘 이상이면 `BWR_STAGE_FLAG_IMAGES_READY`가 붙은 `BWR_STAGE_MENU`와 `BWR_CAP_RELAY`를, 아니면 앞의 것만 기다린다. 이 capability는 relay가 설정되었고 turn hook이 서 있다는 뜻이지 게임이 relay에 닿았다는 뜻이 아니다. 닿기 전에 시작한 경기는 relay를 기다린다. 연결된 뒤에 시작하려면 `BWR_SOURCE_NET`의 `link` 1도 기다린다.
3. 모든 게임에서 `bwr_match_start`를 부르고 그 요청을 기다린다. 경기가 seed와 함께 돌면 `BWR_RESULT_OK`로 끝난다. 먼저 열려 있는 메뉴 화면(로비, 게임 목록, 지난 경기의 점수 화면)에서 빠져나온다.
4. 경기의 turn은 relay를 거친다. 첫 step은 모든 게임을 기다리므로 각각이 얼마나 걸렸든 게임들은 함께 시작한다.

경기 전에는 어느 게임도 다른 게임과 이야기하지 않으므로 사람이 둘 이상인 경기는 relay가 필요하다. `bwr_match_start`는 `BWR_CAP_RELAY`가 없으면 `BWR_UNSUPPORTED`를 돌려준다. 사람 한 명과 컴퓨터만 있으면 relay가 필요 없다. 각 사람의 network id는 relay가 그 사람을 아는 슬롯이다. 플레이어는 0~7이고 관전자는 8에 그 관전자 슬롯을 더한 값이다. id가 이어질 필요는 없다.

이 방식으로 되는 것(x64와 x86 게임 모두, 섞어서도): 사람, 컴퓨터, 관전자(최대 넷, 게임 자체의 수)가 있는 Melee, 그리고 맵이 슬롯, 종족, 세력을 정하는 Use Map Settings(사람은 맵이 열어 둔 슬롯을 차지하고, 맵의 컴퓨터 슬롯은 컴퓨터가 차지한다). 팀 게임 종류(Team Melee, Team Free For All, Team Capture The Flag)도 된다. `game_subtype` 1, 2, 3이 2팀, 3팀, 4팀이고, 어느 맵에서나 플레이어 슬롯 여덟 개가 모두 열리며, 슬롯은 순서대로 팀에 돌아간다(2팀은 0~3과 4~7, 3팀은 0~2, 3~5, 6~7, 4팀은 둘씩). 한 팀의 슬롯에 앉은 사람들은 그 팀을 함께 조종한다. 컴퓨터가 있는 팀은 로비에서처럼 팀 전체가 그 컴퓨터의 종족인 컴퓨터가 된다. Top vs Bottom에서 `game_subtype`은 첫 팀의 인원수이고, 첫 팀이 맵의 앞쪽 플레이어 슬롯을 차지한다. 같은 설명은 x64 게임과 x86 게임에서 같은 경기를 준다. 설명에 `game`이 없으면 경기 이름은 network id가 가장 낮은 사람의 이름을 따른다.

요청이 거절하는 것(`BWR_INVALID`. 아무것도 시작되기 전에):

- 게임이 앉힐 수 없는 명단: network id나 슬롯이 같은 사람 둘, 7을 넘는 플레이어 슬롯이나 3을 넘는 관전자 슬롯, network id가 8에 슬롯을 더한 값이 아닌 관전자, 이름이 없는 사람, 플레이어가 없음.

맵이 플레이어를 주지 않는 슬롯, 컴퓨터가 사람이나 다른 종족의 컴퓨터와 함께 있는 팀, 찾지 못했거나 적재하지 못한 맵 파일, 게임에 없는 게임 종류, 이미 도는 경기, 게임이 띄운 메시지는 요청을 `BWR_RESULT_FAILED`로 끝내고 단계와 이유를 준다. 요청이 게임에 쓴 것은 되돌려지고, 다른 요청이 취소할 때처럼 요청이 만든 세션은 남는다.

경기가 끝나면 게임은 늘 하던 대로 점수 화면을 보여 준다. 그 화면을 떠나면 메뉴는 메인 메뉴로 빠져나오고, 경기가 게임에 준 플레이어 이름은 그 전에 가지고 있던 것으로 돌아간다. 다음 요청(LAN 방 만들기, LAN 참가, 싱글 게임, 다른 경기)은 메인 메뉴에서 시작해 게임이 하는 대로 화면을 지나간다. 그동안 보낸 요청은 메인 메뉴가 설 때까지 기다린다.

[examples/python/abi_direct_match.py](../examples/python/abi_direct_match.py)는 [relay_server.py](../examples/python/relay_server.py) 같은 relay를 거쳐 두 게임에서 경기 하나를 시작한다.

## 단계별 예제

| 단계 | 예제 |
|---|---|
| 상태 읽기 | [abi_read_units.py](../examples/python/abi_read_units.py), [read_units.c](../examples/c/read_units.c), [ObserverQuickstart](../examples/dotnet/ObserverQuickstart/Program.cs), 아래 프로그램 |
| 시작, 게임 여러 개, 로비 | [abi_lobby.py](../examples/python/abi_lobby.py), [abi_start_instances.py](../examples/python/abi_start_instances.py), [abi_menu.py](../examples/python/abi_menu.py), [LobbyAutomation](../examples/dotnet/LobbyAutomation/Program.cs) |
| 로비 없는 경기 | [abi_direct_match.py](../examples/python/abi_direct_match.py) |
| 명령, 선택, 키와 마우스 | [submit_move.c](../examples/c/submit_move.c), [abi_groups.py](../examples/python/abi_groups.py), [abi_input.py](../examples/python/abi_input.py), [CommandQuickstart](../examples/dotnet/CommandQuickstart/Program.cs) |
| 경기 결과 | [abi_match_result.py](../examples/python/abi_match_result.py), [MatchResult](../examples/dotnet/MatchResult/Program.cs) |
| 게임 밖 프로그램에서 그리기와 입력 | [outside_panel.c](../examples/c/outside_panel.c), [abi_panel.py](../examples/python/abi_panel.py) |
| 유닛과 미니맵 위의 모양, 사건 대기열, 소리 | [unit_alerts.c](../examples/c/unit_alerts.c), [abi_events.py](../examples/python/abi_events.py) |
| 게임 설정 화면의 탭 | [abi_settings_tab.py](../examples/python/abi_settings_tab.py) |
| 게임 안 모듈 | [in_game_module.c](../examples/c/in_game_module.c), [overlay_pan.c](../examples/c/overlay_pan.c), [hide_interface.c](../examples/c/hide_interface.c), [screen_filter.c](../examples/c/screen_filter.c), [sharp_overlay.c](../examples/c/sharp_overlay.c), [InGameOverlay](../examples/dotnet/InGameOverlay/Module.cs) |
| 봇 클래스 없이 관전 | [observe.py](../bwapi/examples/observe.py) |
| 리플레이 명령 | [abi_replay_commands.py](../examples/python/abi_replay_commands.py) |
| relay 측정값과 깊이 | [abi_net_depth.py](../examples/python/abi_net_depth.py) |
| relay 서버 | [relay_server.py](../examples/python/relay_server.py) |

다음 C 프로그램은 게임이 끝날 때까지 새 frame마다 유닛 수를 출력한다.

```c
/* units.c: units <PID> */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

#include "bwrapi.h"

int main(int argc, char** argv) {
    BwrSession* session = NULL;
    BwrStatus status;

    if (argc < 2) {
        fprintf(stderr, "usage: units <PID>\n");
        return 2;
    }
    if (bwr_open((uint32_t)strtoul(argv[1], NULL, 10), &session) != BWR_OK) {
        fprintf(stderr, "open: %s\n", bwr_last_error(NULL));
        return 1;
    }
    bwr_subscribe(session, BWR_SOURCE_UNITS);
    for (;;) {
        const BwrFrame* frame = NULL;
        status = bwr_step(session, 1000);       /* wait for a newer game frame */
        if (status == BWR_GONE) break;           /* the game exited */
        if (status == BWR_NOT_IN_GAME) { Sleep(500); continue; }   /* in the menus */
        if (status != BWR_OK) continue;          /* BWR_TIMEOUT: no new frame yet */
        if (bwr_acquire(session, &frame) != BWR_OK) continue;
        if (frame->units != NULL)
            printf("frame %u: %zu units\n", frame->game_frame, frame->units->rows);
        bwr_release(frame);
    }
    bwr_close(session);
    return 0;
}
```

`read_units.c`처럼 빌드한다. 푼 C/C++ zip에서 `cl /I include units.c x64\bwrapi.lib`를 실행하고 `x64\bwrapi.dll`을 `units.exe` 옆에 둔다. `bwrapi.h`는 zip의 `include\`에 있다. 소스 checkout에서는 `cargo xtask build`가 만든다(git에는 없다).

- **`size` 필드가 있는 구조체**: 호출 전에 `size`를 자기 `sizeof`로 정한다. 입력과 출력 모두 그렇다: `BwrStage stage = { sizeof stage };`.
- **다른 판**의 게임은 `bwr_open`을 `BWR_UNSUPPORTED_BUILD`로 실패시킨다. `bwr_last_error(NULL)`이 찾은 판과 지원하는 판을 말한다.
- **비트 수**: 내 프로그램에 맞게 `x64\bwrapi.lib`나 `x86\bwrapi.lib`를 링크하고 맞는 `bwrapi.dll`을 함께 낸다.
