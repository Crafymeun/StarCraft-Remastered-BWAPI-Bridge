# BWRAPI

[English](README.md)

BWRAPI는 내 프로그램이 StarCraft: Remastered를 다루게 해 준다. frame마다 게임 상태를 표로 읽고, 명령을 보내 결과를 받고, 게임을 켜서 메뉴와 로비를 조작하고, 리플레이를 읽고, 게임 화면에 그린다. C·C++용 C ABI 하나(`bwrapi.dll`)와 Python(`bwrapi.native`)·.NET(`BwrApi.Client`) 바인딩으로 이루어진다. launcher, 래더, overlay, 통계·리플레이 도구, 학습 환경을 이 위에 만든다.

- **게임**: StarCraft: Remastered **1.23.10.13515**의 x64 게임과 x86 게임. 다른 판은 거절한다.
- **시스템**: Windows 10 또는 11, 64비트.
- **읽기에는 아무것도 주입하지 않는다**: 내 프로그램이 자기 프로세스에서 게임의 메모리를 읽는다.
- **명령·그리기·입력에는 게임 안 DLL이 필요하다**: 게임에 적재된 `bwrapi.dll`. BWRAPI가 넣어 준다(`bwr_start`, `Session.attach`, `bwrapi-inject`).
- **BWAPI 4.4 봇**도 BWRAPI에서 돈다: [BWRAPI로 만든 것](#bwrapi로-만든-것).

## 고지

- BWRAPI는 독립적인 비공식 프로젝트다. Blizzard Entertainment가 만들거나 보증하거나 지원하지 않는다. StarCraft는 Blizzard Entertainment의 상표다.
- 표는 게임 메모리에서 읽은 값이라 로컬 플레이어에게 보이지 않는 유닛도 담는다.
- DLL과 주입기는 코드 서명이 없어 백신이 막을 수 있다([문제 해결](docs/TROUBLESHOOTING.ko.md#백신이-dll이나-주입기를-지우거나-막는다)).

## 용어

- **게임**: 실행 중인 StarCraft 프로세스 하나. **경기**(match): 한 게임 안에서 맵 하나를 시작부터 끝까지 하는 것(리플레이 포함). 게임 하나가 경기를 여러 번 한다.
- **frame**: 게임 시뮬레이션의 한 칸. 경기 안에서 게임의 `game_frame`이 센다.
- **source**, **표**, **열**: source는 게임 자료의 한 종류다(`BWR_SOURCE_UNITS`, `BWR_SOURCE_PLAYERS` 등). frame마다 구독한 source의 표가 실리고, 표는 열(`id`, `owner`, `x` 등)의 묶음이며 행마다 값이 하나다.
- **세션**: `bwr_open`이 돌려주는 것. 프로그램은 이것으로 게임 하나를 읽고 명령을 보낸다.
- **step**: `bwr_step`(Python `session.step`)은 마지막으로 가져온 것보다 새 frame이 게임에 생길 때까지 기다린다.
- **lease**: `bwr_acquire`로 가져온 frame. 놓을 때까지 그 표가 유효하다.
- **게임 안 DLL**: 게임에 적재된 `bwrapi.dll`. 같은 파일이 내 프로그램이 링크하는 C ABI 라이브러리다.
- **게임 안 모듈**: 게임 안에서 돌며 그 안에서 C ABI를 쓰는 내 DLL(`bwr_open_self`).
- **켠 게임**과 **붙은 게임**(조기·후기 주입): BWRAPI가 켠 게임은 게임 자기 코드가 돌기 전에 게임 안 DLL을 받는다. 직접 켠 게임은 도는 중에 받는다. 몇 가지 기능은 켠 게임이 필요하다([어디서 무엇이 되나](#어디서-무엇이-되나)).
- **relay**: 네트워크 경기의 turn을 게임들 사이에 나르는, 직접 만드는 TCP 서버([직접 만든 서버로 경기하기](docs/BUILDING-TOOLS.ko.md#직접-만든-서버로-경기하기)).
- **LAN 터널**: 서로 다른 네트워크의 게임이 내 relay를 거쳐 서로의 LAN 게임을 보고 들어간다([네트워크를 넘어 LAN 게임에 들어가기](docs/BUILDING-TOOLS.ko.md#네트워크를-넘어-lan-게임에-들어가기)).
- **C/C++ zip**: `bwrapi-windows.zip`.

## 여기서 시작

| 하려는 일 | 갈 곳 |
|---|---|
| 5분 안에 내 프로그램으로 게임 읽기 | [빠른 시작](#빠른-시작) |
| 명령 보내기, 게임 켜기, 메뉴·로비 조작, 경기를 돌리고 결과 모으기 | [도구 만들기](docs/BUILDING-TOOLS.ko.md) |
| 게임 화면에 그리기, 인터페이스 숨기기·색 입히기, 플레이어의 마우스·키보드 가져가기, 채팅 가로채기 | [그리기와 입력](docs/BUILDING-TOOLS.ko.md#그리기와-입력)과 [예제](#예제) |
| 어떤 호출이 어떤 일을 하는지, 언어별로 찾기 | [도구 만들기, 인터페이스 고르기](docs/BUILDING-TOOLS.ko.md#인터페이스-고르기)와 [C ABI가 하는 일](docs/BUILDING-TOOLS.ko.md#c-abi가-하는-일) |
| BWAPI 4.4 봇 실행, Python이나 C++로 봇 만들기 | [bwapi/README.md](bwapi/README.ko.md) |
| BWRAPI 고치기 | [소스에서 빌드](#소스에서-빌드)와 [CONTRIBUTING.md](CONTRIBUTING.ko.md) |

## 빠른 시작

세 언어 가운데 하나로 내 유닛을 읽는다. 게임에는 아무것도 넣지 않는다.

1. StarCraft: Remastered와 내 프로그램을 같은 권한 수준으로 실행한다(보통 둘 다 관리자가 아니게).
2. 평소처럼 Battle.net에서 게임을 켠다. `StarCraft.exe`를 직접 켤 때는 `StarCraft.exe -launch`로 실행한다([이유](docs/TROUBLESHOOTING.ko.md#게임이-시작하자마자-닫힌다)).
3. 경기를 시작한다: 컴퓨터 상대 사용자 지정 게임. 내 유닛이 화면에 보일 때까지 기다린다.

문서의 폴더 경로(`C:\Bots\...`, 게임 폴더)는 예시다. 내 폴더를 쓴다.

### Python

1. 64비트 Python 3.11 이상을 설치하고 BWRAPI를 설치한다.
   ```powershell
   pip install bwrapi
   ```
2. 게임의 프로세스 ID(PID)를 찾는다. `python -c "from bwrapi import native; print(native.games())"`가 실행 중인 게임을 `pid`·비트 수와 함께 나열한다.
3. [examples/python/abi_read_units.py](examples/python/abi_read_units.py)를 저장하고 `python abi_read_units.py <PID>`로 실행한다.
   ```python
   import sys

   from bwrapi import native

   abi = native.abi

   if len(sys.argv) != 2:
       sys.exit("usage: python abi_read_units.py <PID>")
   with native.Session.open(int(sys.argv[1])) as session:
       session.subscribe(abi.SOURCE_UNITS)
       session.step(1000)  # waits for the frame that carries the subscribed table
       lease = session.acquire()
       if lease is None:
           sys.exit("no match is running")
       with lease as frame:
           units = frame.units
           if units is None:
               sys.exit(f"frame {frame.game_frame} carries no units")
           print(f"frame {frame.game_frame}: {units.rows} units")
           ids, types, owners, xs, ys = (native.column(units, name) for name in ("id", "unit_type", "owner", "x", "y"))
           for row in range(units.rows):
               if owners[row] == frame.local_player:
                   print(f"  {ids[row]} type {types[row]} at {xs[row]},{ys[row]}")
   ```

명령을 보내려면 게임 안 DLL이 게임에 있어야 한다. `Session.attach`가 넣고 명령을 받을 때까지 기다린다. 아래는 플레이어가 선택한 유닛을 옮기고 명령 결과를 읽는다.

```python
with native.Session.attach(pid) as session:
    (command_id,) = session.submit(abi.command_move([], 1024, 768))   # 유닛 id 없음: 선택된 유닛
    outcome = session.result_wait(command_id, 1000)
    print(outcome.state == abi.RESULT_OK, outcome.message)
```

다음: [Python 안내](docs/PYTHON.ko.md).

### C와 C++

1. [GitHub Releases](https://github.com/moccohello/bwrapi/releases)에서 `bwrapi-windows.zip`을 받아 푼다. PowerShell에서는:
   ```powershell
   curl.exe -L -O https://github.com/moccohello/bwrapi/releases/latest/download/bwrapi-windows.zip
   Expand-Archive bwrapi-windows.zip
   ```
2. 푼 폴더에서 *x64 Native Tools Command Prompt for VS*를 열고 예제를 빌드한다.
   ```bat
   cl /I include examples\read_units.c x64\bwrapi.lib
   copy x64\bwrapi.dll .
   ```
3. 작업 관리자의 세부 정보 탭에서 게임의 PID를 찾아 `read_units <PID>`를 실행한다. 내 유닛 목록이 출력된다.

zip의 `README.txt`가 명령과 게임 안 모듈로 이어진다. [examples/c/submit_move.c](examples/c/submit_move.c)가 명령을 보낸다.

### .NET

.NET 10 SDK로:

```powershell
dotnet new console -n ReadUnits
cd ReadUnits
dotnet add package BwrApi.Client
```

`Program.cs`를 [examples/dotnet/ObserverQuickstart/Program.cs](examples/dotnet/ObserverQuickstart/Program.cs)로 바꾸고 `dotnet run -- <PID>`를 실행한다. 게임이 끝나거나 Ctrl+C를 누를 때까지 새 frame마다 내 유닛을 출력한다.

다음: 패키지의 [README](dotnet/BwrApi.Client/README.ko.md). 한 프로그램에서 게임을 켜고 읽는 법도 있다.

어느 언어든 다음은 [도구 만들기](docs/BUILDING-TOOLS.ko.md)다. 함수·상태 코드·열은 모두 [C ABI 레퍼런스](docs/C-ABI.md)(영어)에 있다.

## 어디서 무엇이 되나

- **경기**: 컴퓨터 상대 싱글, LAN, Battle.net(로비 호출이나 `auto_menu`로 방 만들기·참가). 리플레이와 관전 슬롯도 된다.
- **로비 없이**: 매칭 프로그램이 모든 게임에 같은 설명을 보내 경기를 시작할 수 있다(`bwr_match_start`, [자세히](docs/BUILDING-TOOLS.ko.md#로비-없이-경기-시작하기)).
- **네트워크 넘어**: 직접 만든 relay가 있으면 서로 다른 네트워크의 사람들이 서로의 LAN 게임에 들어간다([LAN 터널](docs/BUILDING-TOOLS.ko.md#네트워크를-넘어-lan-게임에-들어가기)).

| | x64 게임 | x86 게임 |
|---|---|---|
| 게임을 읽거나 켜는 프로그램(`bwr_open`, `bwr_start`) | x64 프로그램 | x64·x86 프로그램 |
| 게임 안 모듈 | x64 DLL. C, C++, .NET NativeAOT | x86 DLL. C, C++(.NET NativeAOT는 x86 Windows를 지원하지 않는다) |

`bwrapi.native`는 64비트 Python이 필요하고, 그 Python은 x86·x64 게임을 모두 읽고 켠다. `BwrApi.Client`는 x64·x86 프로세스에서 돈다.

**켠 게임과 붙은 게임.** BWRAPI가 켠 게임(`bwr_start`, Python `Session.start_game`, .NET `BwrSession.StartGame`)은 자기 코드가 돌기 전에 게임 안 DLL을 받는다. 그래서 BWRAPI가 *코드 패치*를 둘 수 있다: 게임 명령 몇 개를 작게 바꿔 match 루프의 모든 step에서 DLL이 불리게 하는 것이다. 직접 켜서 붙은 게임(`bwr_inject`, `Session.attach`, `bwrapi-inject`)에는 없다. 코드 패치가 없으면 경기가 멈춘 동안 게임 안 모듈의 loop 콜백이 감시 스레드에서 frame 시간마다 한 번 오고, relay의 turn, 사람이 둘 이상인 `bwr_match_start`, 게임 자체 소리의 규칙이 되지 않는다. 나머지는 같다. 전체 표: [도구 만들기, 켠 게임과 붙은 게임](docs/BUILDING-TOOLS.ko.md#켠-게임과-붙은-게임).

## 요구 사항

- Windows 10 또는 11, 64비트.
- StarCraft: Remastered **1.23.10.13515**, x64 또는 x86 게임.
  - 다른 빌드는 `BWR_UNSUPPORTED_BUILD`로 거절한다. 메시지에 찾은 빌드와 지원하는 빌드가 나온다.
  - Blizzard가 게임을 패치하면 새 빌드를 넣은 BWRAPI가 나올 때까지 거절된다([FAQ](docs/FAQ.ko.md#게임이-패치되면-어떻게-되는가)).
- Python: 64비트 Python 3.11 이상. 32비트 Python은 그렇다고 알리는 오류로 거절한다.
- .NET: .NET 10 이상.
- StarCraft와 내 프로그램을 같은 권한 수준으로 실행한다. 둘 다 관리자로, 또는 둘 다 일반으로. 다르면 Windows가 연결을 거부한다([문제 해결](docs/TROUBLESHOOTING.ko.md#access-is-denied)).

`bwrapi.dll`과 `bwrapi-inject.exe`는 C 런타임을 정적으로 링크해 Visual C++ Redistributable이 필요 없다.

## 설치

| 패키지 | 쓰는 사람 | 받는 법 | 시작할 곳 |
|---|---|---|---|
| Python `bwrapi` | Python 프로그램 | `pip install bwrapi` | [빠른 시작, Python](#python) |
| `bwrapi-windows.zip` | C·C++ 프로그램, 게임 안 모듈 | [GitHub Releases](https://github.com/moccohello/bwrapi/releases) | [빠른 시작, C와 C++](#c와-c), zip 안의 `README.txt` |
| NuGet `BwrApi.Client` | .NET 프로그램 | `dotnet add package BwrApi.Client` | [`BwrApi.Client`](dotnet/BwrApi.Client/README.ko.md) |

패키지마다 들어 있는 것:

- **Python 패키지 `bwrapi`**: 바인딩 `bwrapi.native`, 게임 비트 수별 `bwrapi.dll`·`bwrapi-inject.exe`. 설치된 패키지의 `bwrapi\bin\x64`·`bwrapi\bin\x86`에 있다(`native.dll_path("x64")`, `native.injector_path("x64")`). 주입기는 `PATH`에 없다. 경로로 직접 실행하거나 `native.inject(pid)`나 `Session.attach(pid)`를 부른다. 예제는 패키지가 아니라 [examples/python](examples/python)에 있다.
- **`bwrapi-windows.zip`**: `x64\`·`x86\`(`bwrapi.dll`, `bwrapi.lib`, `bwrapi-inject.exe`), `include\bwrapi.h`, `examples\`(C 예제), `README.txt`, `C-ABI.md`, `LICENSE`, `THIRD_PARTY_NOTICES.md`.
- **NuGet 패키지 `BwrApi.Client`**: .NET 바인딩과 x64·x86 프로세스용 `bwrapi.dll`·`bwrapi-inject.exe`.

BWAPI 4.4 봇의 패키지 `bwrapi-bwapi`와 `bwrapi-bwapi-windows.zip`은 [bwapi/README.md](bwapi/README.ko.md#설치)에 있다.

## 예제

| 예제 | 언어 | 보여 주는 것 |
|---|---|---|
| [examples/python/abi_read_units.py](examples/python/abi_read_units.py) | Python | 내 유닛 읽기(주입 없음) |
| [examples/python/abi_direct_match.py](examples/python/abi_direct_match.py) | Python | relay를 거쳐 두 게임에서 로비 화면 없이 경기 하나를 시작한다(`bwr_match_start`) |
| [examples/python/abi_lobby.py](examples/python/abi_lobby.py) | Python | 로비 호출로 게임과 컴퓨터 상대 싱글 경기를 시작하고, frame을 읽고, 경기를 떠난다 |
| [examples/python/abi_groups.py](examples/python/abi_groups.py) | Python | 유닛 선택, 부대 지정·호출, 선택된 유닛에 명령 |
| [examples/python/abi_input.py](examples/python/abi_input.py) | Python | 키와 마우스로 선택 상자 끌기, 부대 지정, 명령. 게임 저장과 게임 밖으로 파일 복사 |
| [examples/python/abi_menu.py](examples/python/abi_menu.py) | Python | 게임의 열린 메뉴 화면과 컨트롤 나열, 하나 누르기 |
| [examples/python/abi_replay_commands.py](examples/python/abi_replay_commands.py) | Python | 진행 중인 경기나 리플레이의 명령을 게임이 기록하는 대로 출력 |
| [examples/python/abi_match_result.py](examples/python/abi_match_result.py) | Python | 진행 중인 경기가 끝나길 기다렸다가 결과 출력(`acquire_last`) |
| [examples/python/abi_net_depth.py](examples/python/abi_net_depth.py) | Python | 진행 중인 경기의 relay 측정값(`BWR_SOURCE_NET`)을 출력하고 게임의 깊이를 설정 |
| [examples/python/relay_server.py](examples/python/relay_server.py) | Python | `[relay] server`용 relay 서버: 네트워크 경기의 turn과 LAN 터널의 방을 표준 라이브러리만으로 나른다 |
| [examples/python/abi_start_instances.py](examples/python/abi_start_instances.py) | Python | 같은 실행 파일로 게임 여러 개를 켜되 각자 자기 `bwapi.ini` 설정을 주고, 각각이 명령을 받을 때까지 기다리기 |
| [examples/c/read_units.c](examples/c/read_units.c) | C | 내 유닛 읽기(주입 없음) |
| [examples/c/submit_move.c](examples/c/submit_move.c) | C | 이동 명령을 보내고 결과 읽기 |
| [examples/c/in_game_module.c](examples/c/in_game_module.c) | C | 게임 안 모듈: 글자·상자·그림 그리고 채팅 보내고 클릭 받기 |
| [examples/c/overlay_pan.c](examples/c/overlay_pan.c) | C | 게임 안 모듈: 가운데 버튼으로 화면 끌기, 키 막기(입력 콜백) |
| [examples/c/hide_interface.c](examples/c/hide_interface.c) | C | 게임 안 모듈: 키로 켜고 끄며 `bwr_ui_hide`로 게임 자체의 월드나 인터페이스 숨기기 |
| [examples/c/screen_filter.c](examples/c/screen_filter.c) | C | 게임 안 모듈: `/tint` 같은 채팅 줄로 화면에 필터 씌우기(`bwr_filter_set`, 채팅 캡처) |
| [examples/c/outside_panel.c](examples/c/outside_panel.c) | C | 게임 밖 프로그램: 설치된 글꼴의 글자가 있는 반투명 둥근 패널, 패널 안 클릭 세기(게임에는 넘기지 않는다) |
| [examples/python/abi_panel.py](examples/python/abi_panel.py) | Python | 같은 일을 Python으로 |
| [examples/c/unit_alerts.c](examples/c/unit_alerts.c) | C | 게임 밖 프로그램: 다친 유닛의 체력 막대, 프로그램이 그리는 미니맵 점, 잃은 유닛과 공격마다 소리와 함께 뜨는 유리 알림 패널 |
| [examples/python/abi_events.py](examples/python/abi_events.py) | Python | 사건 줄을 Python으로: 공격받은 유닛을 1초 동안 따라다니는 고리 |
| [examples/python/abi_settings_tab.py](examples/python/abi_settings_tab.py) | Python | 게임 설정 화면에 내 프로그램의 탭 넣기(`bwr_panel_html_set`) |
| [examples/python/abi_game_pictures.py](examples/python/abi_game_pictures.py) | Python | 게임의 명령 아이콘을 게임 안 DLL 없이 게임 자료에서 읽어 TGA 파일로 쓰기(`bwr_picture_read`) |
| [examples/c/sharp_overlay.c](examples/c/sharp_overlay.c) | C | 게임 안 모듈: 게임 렌더 해상도에서 그림자 있는 둥근 패널, 그림 sprite, 지도 점의 배지, 글자에 맞춘 상자 |
| [examples/dotnet/ObserverQuickstart](examples/dotnet/ObserverQuickstart/Program.cs) | C# | 새 frame마다 유닛 읽기 |
| [examples/dotnet/StartAndRead](examples/dotnet/StartAndRead/Program.cs) | C# | 게임 안 DLL이 든 게임을 켜고 경기를 기다려 내 유닛을 출력 |
| [examples/dotnet/CommandQuickstart](examples/dotnet/CommandQuickstart/Program.cs) | C# | 켜진 게임에 붙어 내 유닛에 이동 명령을 보내고 명령 결과 읽기 |
| [examples/dotnet/LobbyAutomation](examples/dotnet/LobbyAutomation/Program.cs) | C# | 게임을 하나 이상 켜고, 메뉴 화면을 나열하고, 싱글 로비를 시작까지 조작 |
| [examples/dotnet/MatchResult](examples/dotnet/MatchResult/Program.cs) | C# | 켜진 게임에 붙어 경기를 따라가고 마지막 frame에서 승패 읽기 |
| [examples/dotnet/InGameOverlay](examples/dotnet/InGameOverlay/Module.cs) | C# | NativeAOT 라이브러리인 게임 안 모듈: 글자를 그리고 화면에 색을 씌우는 frame 콜백 |

C 예제는 zip의 `examples\`에도 있다. 각 파일 머리에 빌드·실행 방법이 있다. 도구의 어느 단계에 어느 예제가 맞는지: [도구 만들기](docs/BUILDING-TOOLS.ko.md#단계별-예제). BWAPI 4.4 봇의 예제는 [bwapi/README.md](bwapi/README.ko.md#예제)에 있다.

## BWRAPI로 만든 것

### BWAPI 4.4 봇

`bwrapi-bwapi`는 StarCraft: Remastered에서 BWAPI 4.4 봇을 돌린다. BWAPI 4.4 헤더로 빌드한 AIModule DLL, client 프로그램, TournamentModule은 다시 빌드하지 않고, Python 봇은 BWAPI 4.4 API로 만든다. 게임 안 BWAPI server `bwrapi_bwapi.dll`은 공개 C ABI로만 게임을 읽어 BWAPI의 `GameData`를 채우므로, 봇은 공식 프로토콜로 접속한다. launcher `bwrapi-launcher`가 Chaoslauncher를 대신한다.

```powershell
pip install bwrapi-bwapi                 # 같은 버전의 bwrapi도 함께 설치한다
bwrapi-run bot.py --inject               # 켜진 게임에서 Python 봇
bwrapi-launcher run C:\Bots\MyBot.dll    # AIModule DLL
```

설치, 첫 봇, launcher, BWAPI 4.4에서 옮겨 오기, BWAPI 4.4와 다른 점: [bwapi/README.md](bwapi/README.ko.md). 그 패키지에는 BWAPI 4.4로 빌드한 LGPL-3.0 바이너리도 들어 있다([라이선스](bwapi/README.ko.md#라이선스)).

## 문제가 생기면

- `bwr_games`(Python `native.games()`, .NET `BwrSession.Games()`)가 실행 중인 게임을 PID·비트 수·게임 안 DLL 여부와 함께 나열한다.
- 실패한 호출은 모두 이유를 말한다. C는 `bwr_last_error`, Python과 .NET은 예외의 메시지.
- 게임 안 DLL은 `%LOCALAPPDATA%\BWRAPI\<게임 PID>\bwrapi.log`에 로그를 쓴다. 두지 못한 코드 패치, `auto_menu`, relay, LAN 터널. 파일은 게임마다 새로 시작하므로 같은 PID의 앞선 게임이 적은 줄은 남지 않는다.
- 증상·원인·조치: [문제 해결](docs/TROUBLESHOOTING.ko.md). 자주 묻는 질문: [FAQ](docs/FAQ.ko.md).

## 알려진 한계

BWRAPI가 하지 않거나 다르게 하는 것. BWAPI 4.4 봇이 다르게 보는 것은 [bwapi/README.md, 알려진 한계](bwapi/README.ko.md#알려진-한계)에 있다.

- **게임과 시스템**: [요구 사항](#요구-사항)의 판과 시스템뿐이다. BWRAPI는 아는 판의 `Layout`으로만 게임을 읽으므로, 새 판은 BWRAPI 릴리스가 더할 때까지 거절된다([FAQ](docs/FAQ.ko.md#게임이-패치되면-어떻게-되는가)).
- **Battle.net**: 방을 만들고(Maps 폴더의 맵, 게임 종류, 컴퓨터 슬롯), 목록에 있는 공개 방에 이름으로, 비공개 방에 암호로 참가한다. 그 밖의 Battle.net 화면은 구동하지 않는다([자세히](bwapi/docs/BWAPI-COMPATIBILITY.ko.md#battlenet)).
- **BWRAPI가 붙은 게임**: `bwrapi.dll`이 들어오기 전에 게임이 자기 이미지를 다시 매핑했으므로 BWRAPI가 코드 패치를 둘 수 없다([켠 게임과 붙은 게임](docs/BUILDING-TOOLS.ko.md#켠-게임과-붙은-게임); [구조, 코드 패치](docs/ARCHITECTURE.ko.md#코드-패치)).
- **로비 없는 경기**: `bwr_match_start`는 팀 게임을 포함한 모든 게임 종류의 사람·컴퓨터·관전자를 앉힌다. 사람이 둘 이상이면 `[relay]`가 필요하다([자세히](docs/BUILDING-TOOLS.ko.md#로비-없이-경기-시작하기)).
- **LAN 터널**: IPv4만 나른다. 게임에 딸린 Bonjour 서비스가 있어야 한다. 한 PC에서 한 방에 함께 있을 수 있는 게임은 둘까지다([자세히](docs/BWAPI-INI.ko.md#lan-터널)).
- **Relay**: BWRAPI는 relay 서버를 운영하지 않는다. [relay 프로토콜](docs/BWAPI-INI.ko.md#프레임)을 따르는 서버를 직접 돌린다. [relay_server.py](examples/python/relay_server.py)가 출발점이다(한 번에 한 경기, 접속자 확인 없음). relay가 조용해지면 돌아오거나 경기를 떠날 때까지 경기가 멈춘다([자세히](docs/BWAPI-INI.ko.md#이탈과-재접속)).
- **x86 게임의 아주 긴 경기**: 한 경기가 약 1,100만 frame을 넘으면 x86 게임이 끝난다([문제 해결](docs/TROUBLESHOOTING.ko.md#x86-게임이-아주-긴-빠른-경기에서-끝난다)).
- **`auto_menu`**: `game_type`은 게임의 만들기 창이 내놓는 종류만 받고, 거절된 맵이 50번을 넘으면 메뉴 구동을 멈춘다([`auto_menu` 키](docs/BWAPI-INI.ko.md#auto_menu), [문제 해결](docs/TROUBLESHOOTING.ko.md#auto_menu가-경기-전에-멈춘다)).
- **게임 쓰기**: 명령은 게임 자신의 명령 경로와 함수를 지난다. 몇 가지만 게임 메모리에 직접 쓴다(DAT 규칙 표의 칸, 타일의 탐색 플래그, 플레이어 색, 리플레이·관전 슬롯의 시야). 자세한 내용은 [구조, 명령이 쓰는 것](docs/ARCHITECTURE.ko.md#명령이-쓰는-것)을 본다.

## 버전

패키지 버전과 C ABI 버전은 따로다. C ABI 버전은 `major.minor`다(`bwr_abi_version`, `BWR_ABI_MAJOR`).

- 프로그램은 ABI major가 같은 어떤 `bwrapi.dll`과도 동작한다.
- minor 버전은 추가만 한다. 새 함수·source·상수, 표 끝의 열, `size`가 있는 구조체 끝의 필드.
- `bwrapi.native`는 major가 다른 `bwrapi.dll`을 적재할 때 거절한다.

패키지 1.0.x는 C ABI 1.0을 담는다. Python 패키지 `bwrapi`와 `bwrapi-bwapi`는 버전이 같고, `bwrapi-bwapi`는 자기와 같은 버전의 `bwrapi`를 요구한다. 바뀐 내용은 [CHANGELOG.md](CHANGELOG.md)에 있다.

## 소스에서 빌드

저장소를 clone한 뒤 `cargo xtask build`, `test`, `package`를 실행한다. 범위를 빼면 두 제품을 모두 만들고, `cargo xtask build core`(그리고 `test core`, `package core`)는 BWAPI 소스 없이 C ABI, 바인딩, 핵심 패키지만 만든다.

Windows에는 Rust, C++ 데스크톱 워크로드를 넣은 Visual Studio, .NET 10 SDK, Python 3.11 이상이 필요하고, BWAPI 쪽에는 git도 필요하다. 빌드는 설치된 Visual Studio를 쓰고 toolset을 고정하지 않는다. 필요한 것, 옵션, 각 명령이 만드는 것: [CONTRIBUTING.md](CONTRIBUTING.ko.md#빌드와-시험).

## 문서

- [docs/BUILDING-TOOLS.md](docs/BUILDING-TOOLS.ko.md): 인터페이스 고르기, C ABI가 하는 일, 게임을 켜서 경기 결과를 얻기까지의 한 흐름, 그리기, relay와 로비 없는 경기
- [docs/C-ABI.md](docs/C-ABI.md): C ABI 레퍼런스(작업별 호출 표, 함수, 상태 코드, source와 열, 명령)
- [docs/PYTHON.md](docs/PYTHON.ko.md): `bwrapi.native` Python 안내
- [dotnet/BwrApi.Client/README.md](dotnet/BwrApi.Client/README.ko.md): .NET 바인딩
- [docs/BWAPI-INI.md](docs/BWAPI-INI.ko.md): 핵심이 읽는 `bwapi.ini` 키, relay 프로토콜, LAN 터널, 게임 여러 개
- [docs/FAQ.md](docs/FAQ.ko.md): 자주 묻는 질문
- [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.ko.md): 증상·원인·조치
- [bwapi/README.md](bwapi/README.ko.md): BWRAPI 위의 BWAPI 4.4 봇. 그 안내서는 [bwapi/docs](bwapi/docs)에 있다
- [CHANGELOG.md](CHANGELOG.md): 버전별 변경
- [CONTRIBUTING.md](CONTRIBUTING.ko.md): BWRAPI 빌드·시험·변경·릴리스
- [llms.txt](llms.txt): AI 코딩 에이전트용 짧은 안내
- [skills/bwrapi](skills/bwrapi/SKILL.md): 같은 내용을 AI 코딩 에이전트의 스킬로 만든 것. `skills/bwrapi` 폴더를 에이전트의 스킬 폴더에 복사한다(Claude Code는 프로젝트나 홈 폴더의 `.claude/skills/`)
- [docs/ARCHITECTURE.ko.md](docs/ARCHITECTURE.ko.md): 내부 구조와 새 게임 판을 더하는 법(기여자용)

코드에서 생성하는 [C ABI 레퍼런스](docs/C-ABI.md), CHANGELOG, 고지, zip 안의 `README.txt`는 영어뿐이고, 나머지 문서는 영어판 옆에 한글판 `<이름>.ko.md`가 있다.

## 문제 신고와 기여

[프로젝트 저장소](https://github.com/moccohello/bwrapi/issues)에 이슈를 남긴다. 다음을 함께 적어 주면 좋다.

- 게임 판(1.23.10), x64·x86, 게임을 켠 방법(Battle.net·직접·`bwr_start`). 지원하지 않는 판이면 `BWR_UNSUPPORTED_BUILD` 메시지 전체.
- 프로그램 종류(C·C++, 게임 안 모듈, Python `bwrapi.native`, .NET), 실패한 호출과 그 상태·메시지, 가능하면 문제가 재현되는 짧은 프로그램.
- 게임 안 DLL의 로그 `%LOCALAPPDATA%\BWRAPI\<게임 PID>\bwrapi.log`, 봇이면 같은 폴더의 BWAPI server 로그 `bwrapi_bwapi.log`.
- 기대한 동작과 실제 동작.

BWAPI 4.4 봇이면 [bwapi/README.md](bwapi/README.ko.md#문제-신고)가 적은 것도 함께 적는다. 빌드와 변경 방법은 [CONTRIBUTING.md](CONTRIBUTING.ko.md)에 있다.

## 라이선스

[MIT](LICENSE). 핵심 패키지인 Python 패키지 `bwrapi`, `bwrapi-windows.zip`, NuGet 패키지 `BwrApi.Client`에는 BWAPI 코드가 없다. `bwrapi.dll`과 `bwrapi-inject.exe`에 들어간 구성 요소는 그 파일을 담은 모든 패키지에 들어 있는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있다. BWAPI 패키지에는 BWAPI 4.4로 빌드한 바이너리와 그 코드를 따른 Python 파일(LGPL-3.0-only)도 들어 있다: [bwapi/README.md, 라이선스](bwapi/README.ko.md#라이선스).
