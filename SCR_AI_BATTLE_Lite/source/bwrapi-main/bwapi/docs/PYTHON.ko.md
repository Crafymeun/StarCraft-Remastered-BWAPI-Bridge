# BWAPI 봇용 Python 안내(`bwrapi_bwapi`)

[English](PYTHON.md)

패키지 `bwrapi-bwapi`로 StarCraft: Remastered(x64 게임과 x86 게임)에서 BWAPI 4.4 봇을 Python으로 실행하는 법. BWAPI 없이 Python에서 C ABI로 게임을 읽는 법은 [`bwrapi.native` Python 안내](../../docs/PYTHON.ko.md)에 있다.

- 값을 정하는 BWAPI 규칙은 게임 안에서 도는 BWAPI server(`bwrapi_bwapi.dll`)에 있다. server가 frame마다 공식 BWAPI 4.4 GameData를 채우고, `bwrapi_bwapi`는 그 GameData를 읽고 공식 client와 같은 프로토콜로 명령을 쓴다. 공식 client가 GameData에서 스스로 계산하는 것(`can*` 검사, `getBuildLocation`, 피해, `hasPath`, `getRegionAt`, 지연 보정)은 Python에서도 같은 방식으로 계산한다(3절).
- server 접속은 Windows에서만 된다. 패키지의 순수 Python 부분(종류 표, 위치, 명령 값)은 다른 운영체제에서도 import된다.

## 1. 설치와 실행

Windows에서 64비트 Python 3.11 이상이 필요하다. 32비트 Python은 그렇다고 알리는 오류로 거절하고, 64비트 Python은 x86 게임과 x64 게임 모두에서 동작한다. `pip install bwrapi-bwapi`는 같은 버전의 패키지 `bwrapi`도 함께 설치한다. 소스 checkout에서 `pip install ./python`과 `pip install ./bwapi/python`을 하면 동작하는 패키지가 되지 않는다. 네이티브 파일이 든 wheel은 `cargo xtask package`가 만든다([CONTRIBUTING.md](../../CONTRIBUTING.ko.md#빌드와-시험)).

```powershell
pip install bwrapi-bwapi
# Start StarCraft: Remastered and open a custom game against the computer.
bwrapi-run mybot.py --inject
```

`bwrapi-run`은 `python -m bwrapi_bwapi.run`과 같다. `bwrapi-run --help`가 옵션을 나열하고 `--version`이 `bwrapi-bwapi`의 버전을 출력한다. 예제는 설치된 패키지에 없다. 파일에서 게임에서 보이는 것까지, 첫 봇을 따라가 본다.

### 첫 봇, 단계별

[`examples/bot.py`](../examples/bot.py)는 완전한 봇이다. 일꾼이 가장 가까운 미네랄을 채집하고 depot이 일꾼을 더 훈련한다. 코드는 [README](../README.ko.md#python으로-봇-만들기)에 있다. 그 파일을 `mybot.py`로 저장한다.

1. StarCraft: Remastered를 켜고 컴퓨터 상대 사용자 지정 게임을 연다. Battle.net은 평소처럼 게임을 켠다. `StarCraft.exe`를 직접 켤 때는 `StarCraft.exe -launch`로 실행한다([이유](../../docs/TROUBLESHOOTING.ko.md#게임이-시작하자마자-닫힌다)). [`auto_menu`](../README.ko.md#경기-열기)가 경기를 대신 열 수도 있다.
2. 터미널에서 `bwrapi-run mybot.py --inject`를 실행한다. server가 게임에 들어갔다는 것, 봇이 접속했다는 것, 경기가 돌고 있으면 어느 경기인지를 출력한다.
   ```
   BWAPI server is in StarCraft pid=<PID> (x64); logs: <path of bwrapi.log>, <path of bwrapi_bwapi.log>
   connected to the BWAPI server in StarCraft process <PID>
   match on <map> in StarCraft process <PID>: the bot runs
   ```
   아직 경기가 돌지 않으면 connected 줄이 `: the bot starts when a match does`로 끝나고, 경기가 시작되면 마지막 줄이 이어진다.
3. 게임에서 채팅 줄 `hello from Python`, 왼쪽 위의 frame과 미네랄 글자, 채집하는 일꾼, 일꾼을 하나씩 훈련하는 depot이 보인다.
4. 봇은 Ctrl+C로 멈춘다. 게임은 계속된다.

동작 방식:

- `bwrapi-run`은 경기가 시작될 때 `Bot`을 만들어 `onStart`를 한 번 부르고, 경기가 끝날 때까지 게임 frame마다 `onFrame`을 부른다. `Broodwar`는 게임이고, `Broodwar.self()`는 내 플레이어이며 리플레이에서는 `None`이다.
- 명령은 지연 뒤에 게임에 닿으므로 `onFrame`은 `Broodwar.getLatencyFrames()` frame마다 한 번 행동하고 그 사이에는 order를 반복하지 않는다.
- `unit.gather(mineral)`과 `unit.train(type)`은 게임이 order를 거절하면 `False`를 돌려준다. 이유는 `Broodwar.getLastError()`가 알려 준다.

**봇 파일**은 `AIModule`에서 파생한 클래스를 정의한다. 이름이 `Bot`인 클래스, 또는 파일에 그런 서브클래스가 하나뿐이면 그것이다(`--class`로 다른 것을 지정). 공식 AIModule loader처럼 경기마다 새 인스턴스를 만들고 경기가 끝나면 버린다.

**옵션**:

| 옵션 | 뜻 |
|---|---|
| `--inject` | 먼저 `bwrapi.dll`과 BWAPI server를 실행 중인 게임에 넣는다. 게임의 비트 수에 맞는 파일이다. 이미 가진 게임은 자기 server를 유지한다. |
| `--process-id <PID>` | 쓸 게임. 없으면 `--inject`는 실행 중인 유일한 게임을 쓰고, 봇은 비어 있는 server를 쓴다. |
| `--mode sync\|async` | `--inject`일 때만. `sync`(기본)는 BWAPI처럼 게임이 frame마다 봇을 기다리게 한다. `async`면 게임이 기다리지 않는다. 봇의 명령은 봇이 답한 뒤 첫 frame에서 실행되고, 그 frame이 봇에게 넘어간다. `--inject`가 없으면 server가 넣을 때 받은 mode를 유지하므로 이 옵션은 stderr에 알림만 남기고 무시한다. |
| `--wait <seconds>` | 비어 있는 server를 찾는 시간(기본: 무한). |
| `--class <name>` | 봇 클래스. |
| `--asyncio` | 봇을 asyncio 이벤트 loop에서 실행한다(4절). |

**server 기다리기.** `--inject`가 없으면 봇은 다른 누군가가 게임에 넣은 server를 기다린다. 예를 들어 client product로, 또는 봇 없이 `bwrapi-launcher run`을 한 경우다.

- 비어 있는 server가 없으면 기다린다는 줄을 한 번 출력하고 1초마다 다시 찾는다.
- server는 한 번에 봇 하나만 받는다. 두 번째 봇은 첫 봇이 접속을 끊을 때까지 기다리거나 다른 게임에서 돈다.
- 게임이 닫혀도 명령은 계속 돌며, 공식 client처럼 다음에 비는 server를 기다린다. `--process-id`가 있으면 그 프로세스만 기다린다. Ctrl+C로 멈춘다.
- `--inject`는 처음에 server를 한 번 넣는다.

**게임 창.** 숨긴 창(`ShowWindow(hwnd, SW_HIDE)`)은 경기를 제 속도로 계속 돌리고, `setGUI(false)`와 속도 0이면 보일 때만큼 빠르게 돈다. **최소화한** 창은 게임을 멈춘다. 복원할 때까지 frame이 진행하지 않고, sync mode에서는 봇도 함께 기다린다.

**권한 수준.** StarCraft와 Python을 같은 권한 수준으로 실행한다(둘 다 관리자로, 또는 둘 다 일반으로). 다르면 Windows 오류 5와 그렇다고 알리는 메시지로 접속이 실패한다.

### 로그와 동작 확인

- `bwrapi-launcher doctor`가 패키지의 파일을 점검하고 실행 중인 게임을 나열한다: PID, 비트 수, server가 들어 있는지, 게임 안 DLL의 로그 `bwrapi.log`와 server 로그 `bwrapi_bwapi.log`의 경로.
- server 로그에는 봇이 접속할 때 `[bwapi44] client connected`가, 그리고 server가 실행하지 않은 명령이 나온다. `--inject`는 임시 폴더에 실행 로그 `client.run.jsonl`도 쓴다. 둘 다 [launcher 안내](LAUNCHER.ko.md#실행-확인과-결과-읽기)에 설명이 있다.
- 봇의 명령이 동작하는지는 게임에서 보인다.
- 오류 메시지와 해결: [문제 해결](../../docs/TROUBLESHOOTING.ko.md).

### 오류

패키지의 모든 예외는 `bwrapi.errors.BwrapiError`에서 파생한다. `ServerConnectionError`와 `LauncherConfigError`는 `bwrapi_bwapi.errors`에, 나머지는 `bwrapi.errors`에 있다.

| 예외 | 일어나는 때 |
|---|---|
| `ServerConnectionError`(`ConnectionError`이기도 하다) | `connect()`가 `wait` 안에 비어 있는 server를 찾지 못하거나 닿지 못할 때. 메시지가 이유를 알려 주고, Windows 오류가 있으면 함께 적는다. |
| `LauncherConfigError`(`ValueError`이기도 하다) | products 파일, product의 파일, launcher의 인자가 틀렸을 때 |
| `LaunchError` | 게임 시작, 게임에 server 넣기, loader 실행, StarCraft 설정 복원이 실패했을 때 |
| `NativeLibraryError`, `NativeCallError`와 그 하위 클래스 | `bwrapi.dll` 호출이 실패했을 때([`bwrapi.native` Python 안내, 오류](../../docs/PYTHON.ko.md#3-오류)) |

`bwrapi-run`(`python -m bwrapi_bwapi.run`)은 봇이 끝나거나 Ctrl+C를 누르면 0으로, server를 찾지 못하거나(`--wait` 뒤) `--inject`가 실패하면 1로 끝나며 이때 메시지는 stderr에 나온다. 명령줄이 틀리면 2다. `bwrapi-launcher`의 종료 코드는 [launcher 안내](LAUNCHER.ko.md#종료-코드)에 있다.

## 2. BWAPI client

```python
from bwrapi_bwapi import AIModule, Broodwar, BwapiModuleRunner, connect

class Bot(AIModule):
    def onFrame(self):
        Broodwar.drawTextScreen(10, 10, "frame %d", Broodwar.getFrameCount())

client = connect(wait=60)            # attaches to one server
BwapiModuleRunner(client, Bot).run()   # a new Bot for each match; waits for the next game when this one closes
```

C++ client와 같은 순서도 된다.

```python
import time
from bwrapi_bwapi import BWAPIClient, Broodwar

while not BWAPIClient.connect():
    time.sleep(1)
while BWAPIClient.isConnected():
    BWAPIClient.update()
    for event in Broodwar.getEvents():
        ...
```

- `connect(server_pid=None, *, wait=0.0, inject=False, mode="sync", transport=None, on_wait=None)`은 접속된 `Client`를 돌려준다.
  - `inject=True`이면 `bwrapi-run --inject`처럼 먼저 BWAPI server를 실행 중인 게임(`server_pid`, 없으면 실행 중인 유일한 StarCraft)에 넣는다. `inject_server(process_id, mode=)`는 그 단계만 하고 게임의 프로세스 id를 돌려준다([`examples/observe.py`](../examples/observe.py)가 봇 클래스 없이 이렇게 접속한다).
  - 공식 client처럼 GameTable(`Local\bwapi_shared_memory_game_list`)에서 client가 없는 행 가운데 keep-alive가 가장 오래된 server를 고른 뒤, 그 파이프(`\\.\pipe\bwapi_pipe_<pid>`)와 GameData(`Local\bwapi_shared_memory_<pid>`)를 연다. `server_pid`가 있으면 그 server에 바로 붙는다.
  - client 버전(10003)이 다르면 두 버전을 stderr에 출력하고 2초 기다린 뒤 그 server를 포기한다(`Client.connect()`가 `False`를 돌려준다).
- `wait`는 응답하는 server가 없을 때 `connect`가 1초마다 시도하며 계속 찾는 시간(초)이다. 그 뒤 `ServerConnectionError`를 일으킨다. 기본값 `0.0`은 한 번만 시도하고, `math.inf`는 무한히 기다린다. `on_wait`는 첫 재시도 전에 무엇을 기다리는지 알리는 메시지와 함께 한 번 불린다. server는 한 번에 client 하나만 받는다. client가 있는 행(그리고 이미 끝난 프로세스의 행)은 고르지 않으며, 오류와 메시지가 그 프로세스를 알려 준다. `transport`는 Win32 전송을 바꾼다(시험이 쓴다). `Client.connect(server_pid=None)`(`BWAPIClient`에도 있다)은 한 번 시도하고 `True`나 `False`를 돌려준다.
- `update()`는 이번 frame의 명령, 글자, 도형을 server에 넘기고(코드 1), 다음 frame이 준비될 때까지 기다린 뒤(코드 2), GameData 사건으로 경기 상태를 갱신한다. 파이프가 끊어지면 오류 없이 접속을 정리한다. `isConnected()`가 `False`가 되고, `connect()`는 다음 게임에 붙는다.
- GameData는 공유 메모리를 그대로 가리킨다. 값은 복사하지 않고 읽으며, 다음 `update()`에서 server가 쓴 값으로 바뀐다. 다른 frame에서 필요한 값은 Python 값으로 복사한다.
- 접속 직후 `Game`은 메뉴 상태다. 경기 밖에서는 `update()`마다 `MenuFrame`이 온다.
- 경기 컬렉션(유닛, 플레이어, region, 시작 위치)은 server가 `MatchStart` 사건을 보내는 `update()`부터 있다. 경기 중에 접속한 client도, 경기가 이미 결정되지 않았다면 첫 frame에서 `MatchStart`를 받는다.
- 경기는 BWAPI처럼 결과가 정해지면 client에게 끝난다. `MatchFrame`과 `MatchEnd`를 가져오는 `update()`(`isInGame()`은 아직 true) 다음에 `MenuFrame`을 가져오는 `update()`가 오고, 그 뒤 경기는 아무것도 보내지 않는다. `self()`가 없는 리플레이에서는 모든 플레이어가 이기거나 지거나 떠났을 때다.
- `MatchEnd` update에서 쓴 게임 명령(`restartGame()`, `setMap()` 등)은 BWAPI처럼 실행된다.

## 3. 값과 사건

- 모든 값은 server가 채운 GameData에서 온다. 공식 client처럼 Python은 값을 고치거나 추정하지 않는다. 쓸 수 없는 값은 server가 넣은 BWAPI 기본값이다.
- `Game.getAllUnits()`, `Player.getUnits()`, `getMinerals()`, `getGeysers()`, `getNeutralUnits()`는 사건(`UnitDiscover`, `UnitEvade`, `UnitRenegade`, `UnitMorph`)으로 갱신된다. `getStatic*`은 경기 시작 때의 값을 돌려준다. 유닛, 플레이어, bullet, force 핸들은 접속 내내 같은 객체이므로 `is`로 비교한다. `Player.getUnits()`, `Game.allies()`, `Game.enemies()`, `Game.observers()`는 사본을 돌려준다. 하나를 바꿔도 client에는 아무 일도 없다.
- `getUnitsInRectangle`, `getUnitsInRadius`, `getClosestUnit`, `getBestUnit`은 server가 게임 자체의 unit finder에서 채운 unit finder 표를 공식 client와 같은 방식으로 검색한다.
- `can*` 검사(`canIssueCommand`, `canBuildHere`, `canMake`, ...), `getBuildLocation`, `getDamageFrom/To`, `hasPath`, `getRegionAt`은 공식 client처럼 GameData에서 Python으로 계산한다.
- `Player.supplyTotal()`과 `supplyUsed()`는 BWAPI처럼 절반 단위다. 저글링이 0.5를 쓰므로 게임이 보여 주는 보급의 두 배다. `UnitType.supplyRequired()`와 `supplyProvided()`도 같은 단위다.
- `Unit.getHitPoints()`, `getShields()`, `getEnergy()`는 게임이 보여 주는 값이며 server가 변환한다. 원값(1/256 단위)은 `bwrapi.native`의 C ABI 열뿐이다.
- 글자는 Windows ANSI 코드 페이지(시스템 코드 페이지, 한국어 Windows는 949)다. 공식 server와 client가 쓰는 방식이다. `getName()`, `mapName()`, 사건 글자는 그것으로 디코딩하고, `sendText`, `printf`, `drawText`, `setMap`은 그것으로 인코딩하며, 없는 문자는 Python의 `"replace"`처럼 바뀐다(`?`, 또는 Windows가 가장 가깝다고 보는 글자). Python의 `str`은 어느 시스템에서나 같고, 공유 메모리의 바이트만 다르다. `bwrapi_bwapi.gamedata.TEXT_CODEC`이 코덱 이름을(Windows에서는 `"mbcs"`), `bwrapi_bwapi.gamedata.decode_text`가 디코딩을 맡는다. C ABI의 글자는 UTF-8이다.
- `Game.getEvents()`는 그 frame의 사건을 server가 보낸 순서대로 돌려준다.
- `BwapiModuleRunner(client, new_module, *, server_pid=None)`는 AIModule 클래스(또는 모듈을 돌려주는 함수)를 받는다. 경기가 시작되면 모듈을 만들고 경기가 끝나면 버린다. 게임이 닫히면 `run()`은 다음 게임을 기다린다. `server_pid`가 가리키는 프로세스에서, 없으면 비어 있는 아무 server에서. `server_pid`가 가리키는 프로세스가 끝나면 `run()`이 돌아온다.
- `dispatch(module, event)`는 사건의 AIModule 콜백을 부른다. `MenuFrame`에는 콜백이 없다. 재정의하지 않으면 모든 콜백은 아무것도 하지 않는다.

```python
class AIModule:
    def onStart(self): ...
    def onEnd(self, isWinner): ...             # bool
    def onFrame(self): ...
    def onSendText(self, text): ...            # str
    def onReceiveText(self, player, text): ... # Player, str
    def onPlayerLeft(self, player): ...        # Player
    def onNukeDetect(self, target): ...        # Position
    def onSaveGame(self, gameName): ...        # str
    # Each takes one Unit:
    def onUnitDiscover(self, unit): ...
    def onUnitEvade(self, unit): ...
    def onUnitShow(self, unit): ...
    def onUnitHide(self, unit): ...
    def onUnitCreate(self, unit): ...
    def onUnitDestroy(self, unit): ...
    def onUnitMorph(self, unit): ...
    def onUnitRenegade(self, unit): ...
    def onUnitComplete(self, unit): ...
```

- `getLastEventTime()`은 공식 client처럼 0이다.

## 4. Sync와 async

- sync인지 async인지는 server의 mode다(1절의 `--mode`). client 프로토콜은 같다. sync server는 봇이 `update()`를 부를 때까지 게임을 붙잡는다.
- `Client.update_async()`, `BwrapiModuleRunner.step_async()`, `run_async()`는 server를 기다리는 동안 asyncio 이벤트 loop를 막지 않는다. 파이프 대기만 다른 스레드에서 돌고, `Game` 갱신과 콜백은 loop 스레드에서 돈다. `update_async`가 기다리는 동안 server가 GameData를 다시 쓰므로, 돌아올 때까지 다른 coroutine이 `Game` 값을 건드리면 안 된다. `update_async`를 취소하면(`--asyncio`에서 Ctrl+C) 그 대기를 바로 취소하고 client의 접속을 끊는다.
- `Client` 하나는 한 번에 한 스레드에서만 쓴다.

## 5. 명령과 그리기

- `Unit.attack`, `move`, `train` 등은 공식 client처럼 GameData에 유닛 명령을 쓰고 `canIssueCommand`가 통과하면 `True`를 돌려준다. 실패 이유는 `Broodwar.getLastError()`다. `True`의 뜻은 [명령 검사](BWAPI-COMPATIBILITY.ko.md#명령-검사)에 있다.
- 지연 보정: 지연 frame이 남아 있는 동안 내린 명령은, 공식 client처럼 기대한 결과(order, 자원, 훈련 대기열 등)를 이번 frame의 GameData에 바로 적용한다. server가 다음 frame에서 실제 값으로 덮어쓴다. `setLatCom(False)`로 끈다.
- hatchery의 `train`이나 `morph`는 명령을 받을 수 있는 larva 하나가 받는다.
- server는 명령을 묶고 중복을 없앤다(command optimizer). `setCommandOptimizationLevel`은 그 수준을 server에 보낸다.
- `printf`, `sendText`, `sendTextEx`, `pauseGame`, `leaveGame`, `setLocalSpeed`, `setFrameSkip`, `setMap`, `setAlliance`, `setVision`, `enableFlag`, `setScreenPosition`, `pingMinimap`, `setRevealAll`, `setGUI`, `setLatCom`은 GameData 명령으로 server에 간다. 형식 문자열은 Python `%` 서식을 쓰며 C `printf`처럼 적용된다(`"100%%"`는 `100%`).
- `setLocalSpeed(speed)`는 모든 게임 속도에서 frame당 시간을 밀리초로 정한다. `0`은 지연 없이 frame을 돌리고 음수는 게임 자체의 지연을 되돌린다(Fastest는 42). 가장 빠른 속도로 하려면 `setFrameSkip`과 함께 쓴다.
- `draw*` 도형과 글자는 `isGUIEnabled()`인 동안 GameData 도형으로 쓰이고, server가 `bwr_draw`로 게임 화면에 그린다.
- 글자 색: `Text.*` 값은 BWAPI의 제어 코드이며 문자열은 그것을 문자로 담는다. `Broodwar.drawTextScreen(8, 8, "%chello", Text.Yellow)`나 `Broodwar.printf("%cready", Text.Green)`처럼 `%c`에 넘기거나, `"%c" % Text.Yellow`나 `chr(Text.Yellow)`로 문자열을 먼저 만든다. `Broodwar << Text.Green`과 `bwout << Text.Green`은 같은 문자를 쓰고, `Player.getTextColor()`는 `Text` 값을 돌려준다. `setTextSize`는 `Text.Size.*`를 받는다.

## 6. C++ BWAPI와 다른 점

클래스·함수·상수의 이름과 뜻은 공식 BWAPI 4.4 API를 따르고, 인자 이름(`type`, `uType`, `targetUnit`, `tileX` 등)도 따른다. 그래서 키워드로 부르는 호출이 공식 문서와 같게 읽히고, [bwapi.github.io](https://bwapi.github.io/)의 문서가 그대로 적용된다. Python이 다른 곳:

- **형식 문자열**(`printf`, `sendText`, `sendTextEx`, `drawText*`)은 Python `%` 서식을 쓴다. `Broodwar.printf("%d minerals", n)`. C처럼 남는 인자는 무시한다. 정수는 32비트 C가 출력하듯 변환과 길이 지정자의 폭으로 잘린다(`%u`에 -1은 `4294967295`, `%hd`에 65537은 `1`). `%p`는 대문자 16진수 8자리를 출력한다(`printf("%p", 0x1234)`는 `00001234`). Python이 채울 수 없는 문자열(없는 인자)은 쓴 그대로 보내며, C `printf`라면 쓰레기를 읽는다.
- **`TournamentModule`**에는 BWAPI의 기본 `onAction`(`True`를 돌려준다)과 `onFirstAdvertisement`가 있지만 아무것도 이를 부르지 않는다. tournament 콜백은 게임 안에서 돌고, server에 Python tournament 진입점이 없기 때문이다.
- **집합**: `Unitset`, `Playerset`, `Forceset`, `Regionset`, `Bulletset`은 BWAPI 메서드(`size`, `contains`, `getUnitsInRadius`, ...)를 가진 Python `set`의 하위 클래스다.
- **필터**: 유닛 필터는 `Filter`에 있다(`Filter.IsWorker`, `Filter.HP`, ...). `&`, `|`, `~`로 합치고, 값 필터는 `<`, `==` 같은 비교 연산자로 비교한다(`Filter.HP < 20`). Python의 `and`, `or`, `not`은 필터에 쓰면 `TypeError`가 난다. 조건을 받는 곳에서는 유닛을 받는 일반 함수나 lambda도 된다. `Lowest(...)`와 `Highest(...)`는 `getBestUnit` 필터를 만든다.
- **"None" 값**은 `None`이 Python의 예약어이므로 `None_`이라 부른다. `UnitTypes.None_`, `Positions.None_`, `TilePositions.None_` 등 모든 종류 이름공간이 그렇다.
- **`Broodwar`**는 접속된 client의 `Game`으로 전달한다. client가 접속하지 않았을 때 게임 메서드를 부르면 `RuntimeError`가 난다(`dir()`와 `help()`는 된다). 경기 컬렉션은 `MatchStart` frame부터만 있다(2절). `bwrapi_bwapi.BroodwarPtr`는 접속된 `Game`이거나 `None`이며, 모듈에서 접근할 때마다 새로 읽는다. `from bwrapi_bwapi import BroodwarPtr`는 그 순간의 값을 유지하므로, 지금의 게임에는 `Broodwar`를 쓴다.
- **타입 검사와 도움말**: 패키지가 타입 정보를 싣는다. `Broodwar`는 `Game`으로 타입이 정해지고, `Unitset`을 순회하면 `Unit` 값이 나오며(다른 집합도 같다), `UnitTypes`, `Races`, `Orders`, `Colors`, `Text`, `Filter` 등의 이름공간이 상수를 각각 선언한다. `Position`, `TilePosition`, `WalkPosition`은 서로 다른 타입이라, 픽셀 위치 자리에 타일 위치를 넘기면 타입 검사기가 알려 준다. 모든 공개 함수에 docstring이 있고(`help(Unit.gather)`), 편집기가 그리기와 위치 호출의 인자를 보여 준다.
- **명령**은 `canIssueCommand`가 통과하고 명령이 server에 넘겨지면 `True`를 돌려준다(5절).

## 7. 패키지와 시험

wheel 빌드, 타입 stub 다시 만들기, 시험 실행은 [CONTRIBUTING.md](../../CONTRIBUTING.ko.md)에 있다.
