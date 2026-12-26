# BWRAPI BWAPI

[English](README.md)

StarCraft: Remastered용 BWAPI 4.4. C++나 Python으로 만든 BWAPI 4.4 봇을 StarCraft: Remastered 1.23.10의 x64 게임과 x86 게임에서 실행한다. 기존 C++ 봇은 다시 빌드할 필요가 없다. BWAPI 4.4 헤더로 빌드한 AIModule DLL, client 프로그램, TournamentModule을 그대로 쓴다.

게임 안의 BWAPI server인 `bwrapi_bwapi.dll`이 frame마다 공식 BWAPI 4.4 `GameData`를 채운다. 봇은 `BWAPI.dll`에 접속하던 것처럼 공식 공유 메모리·파이프 프로토콜(client 버전 10003)로 여기에 접속한다. server는 [BWRAPI](../README.ko.md)의 공개 C ABI(`bwrapi.h`와 게임 안의 `bwrapi.dll`)로만 게임을 읽는다. launcher `bwrapi-launcher`가 Chaoslauncher 대신 둘을 게임에 넣고 봇을 시작한다.

**고지.** BWRAPI는 독립적인 비공식 프로젝트이며 Blizzard Entertainment가 만들거나 보증하거나 지원하지 않는다. StarCraft는 Blizzard Entertainment의 상표다.

목차: [어디서 무엇이 되나](#어디서-무엇이-되나) · [설치](#설치) · [빠른 시작](#빠른-시작) · [봇 실행](#봇-실행) · [BWAPI 4.4에서 옮겨 오기](#bwapi-44에서-옮겨-오기) · [문제가 생기면](#문제가-생기면) · [알려진 한계](#알려진-한계) · [문서](#문서) · [폴더](#폴더) · [빌드](#빌드) · [라이선스](#라이선스)

## 어디서 무엇이 되나

게임 판, 시스템, 경기 종류는 BWRAPI의 것과 같다([어디서 무엇이 되나](../README.ko.md#어디서-무엇이-되나)). 봇에 대해서는 다음과 같다.

| | x64 게임 | x86 게임 |
|---|---|---|
| C++ AIModule DLL(32비트 DLL) | 별도 프로세스인 x86 loader에서 돈다. 진행 중인 경기에 들어갈 수 있다 | 다음 경기가 시작될 때 게임이 적재한다 |
| client 프로그램, Python 봇 | 게임 안의 server에 접속한다 | 같다 |

게임을 어떻게 켰는지도 두 비트 수 모두에서 달라진다.

| | BWRAPI가 켠 게임 | BWRAPI가 붙은 실행 중인 게임 |
|---|---|---|
| 방법 | `bwrapi-launcher run --game <StarCraft.exe>` | 직접 켠 게임(Battle.net이나 직접): `bwrapi-launcher run`, `bwrapi-run --inject` |
| 경기나 리플레이가 멈춘 동안, 또는 리플레이가 끝난 뒤의 `onFrame` | 경기 loop의 모든 step마다 | 게임 속도의 frame 시간마다 한 번, 게임 안 DLL의 감시 스레드에서 |
| 중간에 떠난 경기의 `onEnd` | 게임이 경기를 떠나기 전에 | 게임이 경기를 떠난 뒤, 메뉴가 뜨기 전일 수 있다 |
| 게임의 작업 폴더(x86 게임의 AIModule이 `bwapi-data\read`와 `write`를 찾는 곳) | `StarCraft.exe`가 있는 폴더 | 게임을 켠 폴더. Battle.net은 자기 폴더를 쓴다 |

BWAPI의 나머지 동작은 어느 쪽이든 같다. 이유는 BWRAPI가 켠 게임만 받는 코드 패치다([README, 어디서 무엇이 되나](../README.ko.md#어디서-무엇이-되나)). 정확한 규칙은 [멈춰 있는 frame](docs/BWAPI-COMPATIBILITY.ko.md#멈춰-있는-frame)에 있다.

## 설치

| 패키지 | 대상 | 방법 |
|---|---|---|
| Python `bwrapi-bwapi` | Python 봇, launcher, 대부분의 C++ 봇 사용자 | `pip install bwrapi-bwapi` |
| `bwrapi-bwapi-windows.zip` | C++로 BWAPI 4.4 봇을 만들고 Python 없이 실행 | [GitHub Releases](https://github.com/moccohello/bwrapi/releases), zip의 `README.txt` |

- **Python 패키지 `bwrapi-bwapi`**: launcher(`bwrapi-launcher`), Python BWAPI API(`bwrapi_bwapi`, `bwrapi-run`으로 실행), 게임 비트 수별 BWAPI server와 x86 loader. 설치된 패키지의 `bwrapi_bwapi\bin\x64`·`bwrapi_bwapi\bin\x86`에 있다. 같은 버전의 패키지 `bwrapi`도 설치하며, 그 `bwrapi.dll`과 주입기를 게임에 넣는다. `bwrapi-launcher`와 `bwrapi-run`은 각각 `python -m bwrapi_bwapi.launcher`, `python -m bwrapi_bwapi.run`과 같다. 예제는 패키지에 없고 [examples](examples)에 있다.
- **`bwrapi-bwapi-windows.zip`**: `x64\`·`x86\`(`bwrapi_bwapi.dll`, `bwrapi.dll`, `bwrapi-inject.exe`), x86 loader, `bwapi\`(BWAPI 4.4 헤더, `BWAPILIB.lib`, `BWAPIClient.lib`, 그 소스, `bwapi.props`, 공식 예제 프로젝트), `README.txt`, `PORTING.md`, 라이선스·고지 파일. 봇이 돌려면 필요한 것이 모두 있다.

[BWRAPI](../README.ko.md#요구-사항)의 요구 사항 외에 필요한 것:

- launcher와 Python 봇에는 64비트 Python 3.11 이상. 64비트 Python은 x86 게임과 x64 게임을 모두 읽고 켠다.
- C++ 봇: BWAPI와 같이 BWAPI 4.4 헤더로 빌드한 x86(Win32) DLL이나 프로그램. 보통의 `/MD` 런타임으로 빌드한 봇은 그것을 빌드한 Visual Studio의 *Microsoft Visual C++ Redistributable (x86)*이 필요하다. 없으면 `doctor`가 이름을 알려 준다. server와 loader는 런타임이 필요 없다.

## 용어

핵심의 용어(세션, 게임 안 DLL, 코드 패치)는 [README, 용어](../README.ko.md#용어)에 있다. 봇에 대한 용어:

- **BWAPI server**: `bwrapi_bwapi.dll`. 게임 안에서 돌며 BWAPI의 `GameData`를 채워 BWAPI 4.4 봇이 접속하게 한다. BWAPI의 `BWAPI.dll` 역할을 한다.
- **게임 안 DLL**: 게임에 적재된 `bwrapi.dll`. launcher는 BWAPI server보다 먼저 이것을 게임에 적재하고, server는 이것을 거쳐 게임을 읽는다.
- **AIModule DLL**: DLL로 빌드한 BWAPI 봇(`gameInit`, `newAIModule`).
- **loader**: `bwrapi-aimodule-loader.exe`. x64 게임을 위해 AIModule DLL을 실행하는 x86 프로세스.
- **product**: launcher가 실행하는 봇 항목 하나(DLL 경로, 또는 products 파일의 한 항목).
- **BWAPI zip**: `bwrapi-bwapi-windows.zip`.

## 빠른 시작

### Python으로 봇 만들기

1. 64비트 Python 3.11 이상을 설치한 뒤 패키지를 설치한다.
   ```powershell
   pip install bwrapi-bwapi
   ```
2. 이 봇을 `bot.py`로 저장한다. [examples/bot.py](examples/bot.py) 파일이다. 일꾼을 보내 채집하게 하고 일꾼을 더 훈련한다.
   ```python
   from bwrapi_bwapi import AIModule, Broodwar, Filter

   class Bot(AIModule):
       def onStart(self):
           Broodwar.sendText("hello from Python")

       def onFrame(self):
           me = Broodwar.self()
           if me is None or Broodwar.isReplay():
               return
           Broodwar.drawTextScreen(10, 10, "frame %d  minerals %d", Broodwar.getFrameCount(), me.minerals())
           # Commands reach the game only after the latency, so do not repeat them in between.
           if Broodwar.getFrameCount() % max(Broodwar.getLatencyFrames(), 1):
               return
           for unit in me.getUnits():
               if not unit.exists() or not unit.isCompleted():
                   continue
               kind = unit.getType()
               if kind.isWorker() and unit.isIdle():
                   mineral = unit.getClosestUnit(Filter.IsMineralField)
                   if mineral is not None:
                       unit.gather(mineral)
               elif kind.isResourceDepot() and unit.isIdle():
                   unit.train(kind.getRace().getWorker())

       def onUnitDestroy(self, unit):
           if unit.getPlayer() is Broodwar.self():
               Broodwar.printf("lost %s", unit.getType())
   ```
3. StarCraft: Remastered를 켜고 컴퓨터 상대 사용자 지정 게임을 연다([BWRAPI가 열게 할 수도 있다](#경기-열기)). Battle.net은 평소처럼 게임을 켠다. `StarCraft.exe`를 직접 켤 때는 `StarCraft.exe -launch`로 실행한다([이유](../docs/TROUBLESHOOTING.ko.md#게임이-시작하자마자-닫힌다)).
4. 봇을 실행한다.
   ```powershell
   bwrapi-run bot.py --inject
   ```
   `--inject`는 먼저 `bwrapi.dll`과 BWAPI server를 실행 중인 게임에 넣는다.

게임 화면에 frame 카운터가 나오고 일꾼이 채집하는 것이 보인다. 봇은 Ctrl+C로 멈춘다. 다음: [Python 안내](docs/PYTHON.ko.md). 실패하면 [문제 해결](../docs/TROUBLESHOOTING.ko.md)을 본다.

### 기존 BWAPI 4.4 봇 실행

BWAPI 4.4 헤더로 빌드한 AIModule DLL, client 프로그램, TournamentModule을 위한 것이다. 공식 client 프로토콜(공유 메모리와 파이프, client 버전 10003)로 BWAPI server와 통신하는 다른 언어의 프로그램도 `BWAPIClient` 프로그램처럼 접속한다. JBWAPI의 Java 봇이 그 예다. `bwrapi-launcher run --game <StarCraft.exe>`로 게임을 켠 뒤 봇을 켠다.

1. `pip install bwrapi-bwapi`(64비트 Python 3.11 이상). Python이 없으면 `bwrapi-bwapi-windows.zip`과 그 [README.txt](package/README.txt)를 쓴다.
2. 봇을 점검한다.
   ```powershell
   bwrapi-launcher doctor C:\Bots\MyBot.dll
   ```
   DLL이 32비트 BWAPI 모듈인지, 필요한 DLL이 설치되어 있는지 알려 준다. 게임이 실행 중이면 x64인지 x86인지도 보여 준다. client 프로그램(`.exe`)은 점검이 필요 없다. 스스로 server를 찾으므로 `doctor`는 server 파일만 점검하고 게임을 나열한다.
3. BWAPI에서처럼 `bwapi.ini`, `read`, `write`가 든 `bwapi-data` 폴더를 `StarCraft.exe` 옆에 두고, `bwapi-data\bwapi.ini`의 `ai` 키에 DLL을 적는다([단계](docs/PORTING.ko.md#3-bwapi-data-폴더-놓기)).
   ```ini
   [ai]
   ai = C:\Bots\MyBot.dll
   ```
4. StarCraft: Remastered를 켜고([Python으로 봇 만들기](#python으로-봇-만들기) 3단계처럼) 메뉴에 머문 채, 키가 가리키는 봇을 실행한다.
   ```powershell
   bwrapi-launcher run
   ```
   명령줄에 DLL을 적으면(`run C:\Bots\MyBot.dll`), x64 게임은 봇의 `bwapi-data\read`와 `write`를 `StarCraft.exe` 옆이 아니라 DLL이 있는 폴더에서 찾는다. `--directory <bwapi-data가 든 폴더>`를 더한다([작업 폴더](docs/LAUNCHER.ko.md#작업-폴더)).
5. 컴퓨터 상대 사용자 지정 게임을 열거나 `bwapi.ini`의 `auto_menu`가 열게 한다([경기 열기](#경기-열기)).

보여야 하는 것(server 로그는 `%LOCALAPPDATA%\BWRAPI\<게임 PID>\bwrapi_bwapi.log`):

| 게임 | 봇이 시작되는 때 | 봇이 시작됨 | 봇이 시작되지 않음 |
|---|---|---|---|
| x86 | 다음 경기가 시작될 때 | server 로그: `[bwapi44] working folder <folder>` | 게임에 `ERROR: Failed to load the AI Module`이 뜬다 |
| x64 | 바로, x86 loader에서. 진행 중인 경기에 들어갈 수 있다 | server 로그: `client connected` | launcher가 이유와 함께 `[Warning]`이나 `[Failed]`를 출력한다 |

둘이 다른 이유: [봇이 도는 곳](docs/LAUNCHER.ko.md#봇이-도는-곳).

다음: `bwapi.ini`, `bwapi-data` 폴더, client 프로그램, tournament 모듈은 [BWAPI 4.4에서 옮겨 오기](docs/PORTING.ko.md), BWAPI 4.4와 다른 점은 [BWAPI 호환](docs/BWAPI-COMPATIBILITY.ko.md).

### C++로 봇 만들기

새 C++ 봇은 BWAPI 4.4 AIModule DLL이며 BWAPI와 같이 **Win32 (x86), Release**로 빌드한다.

1. `bwrapi-bwapi-windows.zip`을 푼다. `bwapi\` 폴더에 BWAPI 4.4 헤더, `BWAPILIB.lib`, `BWAPIClient.lib`, `bwapi.props`, 공식 `ExampleAIModule`, `ExampleAIClient`, `ExampleTournamentModule` 프로젝트가 있다.
2. 푼 폴더에서 *Developer Command Prompt for VS*를 열고:
   ```bat
   msbuild bwapi\examples\ExampleAIModule\ExampleAIModule.vcxproj /p:Configuration=Release /p:Platform=Win32
   ```
3. [AIModule DLL 실행](#aimodule-dll-실행)처럼 `bwapi\examples\ExampleAIModule\Release\ExampleAIModule.dll`을 실행한다.

라이브러리는 릴리스 빌드의 Visual Studio로 빌드했다. 같거나 더 새로운 toolset으로 링크하거나, 들어 있는 소스로 다시 빌드한다. 내 프로젝트, CMake, 다시 빌드하는 단계: [zip의 헤더와 라이브러리로 봇 빌드](docs/PORTING.ko.md#zip의-헤더와-라이브러리로-봇-빌드하기).

### 예제

| 예제 | 언어 | 보여 주는 것 |
|---|---|---|
| [examples/bot.py](examples/bot.py) | Python | BWAPI 봇: 일꾼이 채집하고 depot이 일꾼을 훈련한다 |
| [examples/observe.py](examples/observe.py) | Python | 봇 클래스 없이 경기 보기: BWAPI server를 실행 중인 게임에 넣고 접속해 플레이어별 유닛 수를 출력 |
| `bwrapi-bwapi-windows.zip`의 `bwapi\examples\` | C++ | 공식 BWAPI 4.4 `ExampleAIModule`, `ExampleAIClient`, `ExampleTournamentModule` |

## 봇 실행

### 경기 열기

경기는 직접 열 수도 있고 BWAPI server가 열게 할 수도 있다.

**직접**: StarCraft: Remastered를 평소처럼(Battle.net이나 직접) 켜고 컴퓨터 상대 사용자 지정 게임을 연다.

**자동으로**: BWAPI에서처럼 `StarCraft.exe` 옆의 `bwapi-data` 폴더에 `bwapi.ini`를 둔다(예: `C:\Program Files (x86)\Battle.net\StarCraft\x86_64\bwapi-data\bwapi.ini`). 무엇을 적는지는 경기를 누가 하느냐에 달렸다.

**Python 봇이나 client 프로그램**이면 `ai` 키를 뺀다.

```ini
[auto_menu]
auto_menu = SINGLE_PLAYER
map = Maps\(2)Boxer.scm
race = Terran
enemy_count = 1
```

**AIModule DLL**이면 `ai` 키에 DLL을 적는다.

```ini
[ai]
ai = C:\Bots\MyBot.dll

[auto_menu]
auto_menu = SINGLE_PLAYER
map = Maps\(2)Boxer.scm
race = Terran
enemy_count = 1
```

그다음 launcher가 게임을 켜게 한다.

```powershell
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
```

게임이 켜지고 메뉴를 거쳐 컴퓨터 하나와 하는 경기까지 간다. 이 명령은 게임이 끝날 때까지 돌아오지 않으므로 다른 일은 두 번째 터미널에서 한다.

- **`ai` 키가 있으면** launcher가 키가 가리키는 봇을 실행한다.
- **없으면** launcher는 server만 넣고 경기는 client를 기다린다. 두 번째 터미널에서 `bwrapi-run bot.py`(`--inject` 없이)나 client 프로그램을 실행한다. 둘 다 server를 기다렸다가 접속한다. 경기가 시작되기 전에 켠다. 경기가 시작될 때 접속한 client가 없으면 게임이 `ERROR: Failed to load the AI Module`을 띄우고 봇 없이 계속한다. 이때는 이 메시지가 정상이며, client는 경기 도중에 나중에 들어와도 된다([문제 해결](../docs/TROUBLESHOOTING.ko.md#게임에-error-failed-to-load-the-ai-module이-보이고-로그에-could-not-find-ai-under-ai가-있다)).

`map`은 `StarCraft.exe` 옆, 그 위 폴더, `Documents\StarCraft`에서 찾는다. `auto_restart`(경기를 이어서 계속)를 포함한 모든 키는 [bwapi.ini](../docs/BWAPI-INI.ko.md)에 있다. `ai`, `tournament`, `console_*` 키만 [BWAPI 호환](docs/BWAPI-COMPATIBILITY.ko.md#bwapiini)에 있다.

예제는 Battle.net 기본 설치 폴더를 쓴다. 내 설치 경로를 쓴다. x64 게임은 `StarCraft\x86_64\StarCraft.exe`, x86 게임은 `StarCraft\x86\StarCraft.exe`이며 각자 자기 `bwapi-data` 폴더를 읽는다. 다른 StarCraft가 이미 실행 중이면 `--game`은 시작을 거절한다. 그 게임을 닫거나 `--multi-instance`를 더한다.

**한 PC에서 봇 대 봇**: 한 게임이 LAN 게임을 열고 다른 게임이 들어간다. 위의 `bwapi.ini`에서 `auto_menu = SINGLE_PLAYER` 대신 `auto_menu = LAN`을 쓰고, `(2)Boxer.scm` 같은 2인 맵을 쓴다(플레이어 슬롯이 비지 않으면 방장이 시작한다). 방장은 한 터미널에서, 들어가는 게임은 두 번째 터미널에서 시작한다. 두 번째에서는 `BWAPI_CONFIG_<SECTION>__<KEY>` 변수가 그 게임에만 들어갈 게임을 정한다.

```powershell
# terminal 1: the host
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe" --multi-instance

# terminal 2: the joining game
$env:BWAPI_CONFIG_AUTO_MENU__GAME = "JOIN_FIRST"
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe" --multi-instance
```

- launcher마다 자기 게임에 대해 `[Starting] pid=<PID>`를 출력한다.
- `ai` 키가 있으면 각 게임은 키의 쉼표 목록에서 자기 인스턴스의 봇을 실행한다. 없으면 게임마다 Python 봇이나 client 프로그램을 실행한다. 예를 들어 세 번째와 네 번째 터미널에서 `bwrapi-run bot.py --process-id <PID>`.
- `JOIN_FIRST`는 LAN 목록의 첫 게임에 들어간다. 주변에 다른 LAN 게임이 있으면 `game`에 방장의 게임 이름, 곧 방장의 캐릭터 이름(`character_name`)을 적는다.
- 둘 중 어느 쪽이든 x86 게임이어도 된다.
- 관전자 게임(`observer = ON`)은 플레이어보다 먼저 또는 나중에 시작해도 된다. 플레이어가 슬롯을 차지한 뒤 들어가고, `wait_for_min_players`가 관전자를 세면 방장이 기다린다(플레이어 둘과 관전자 하나면 3). 그때 게임들은 비트 수가 달라도 된다([`observer`](../docs/BWAPI-INI.ko.md#bwapiini)). C ABI의 로비 요청을 쓰면 프로그램이 들어가는 순서를 정한다. 비트 수가 다른 관전자는 플레이어 뒤에 들어간다.

### AIModule DLL 실행

```powershell
bwrapi-launcher run C:\Bots\MyBot.dll
```

- StarCraft가 둘 이상 실행 중이면 `--process-id <PID>`를 더한다. `bwrapi-launcher doctor`가 게임을 PID와 함께 나열한다.
- `--mode async`: 게임이 봇을 기다리지 않는다.
- `--game <StarCraft.exe>`: launcher가 게임을 직접 켠다. 게임의 창 설정을 바꿀 수 있으며 항상 되돌려 놓는다([launcher가 내 PC에서 바꾸는 것](docs/LAUNCHER.ko.md#launcher가-내-pc에서-바꾸는-것)).
- x86 게임은 다음 경기가 시작될 때 봇을 적재하고, x64 게임은 loader에서 바로 실행한다([봇이 도는 곳](docs/LAUNCHER.ko.md#봇이-도는-곳)).
- 봇의 `bwapi-data\read`와 `write` 폴더는 작업 폴더에서 찾는다. `bwapi-data\AI`에 있는 DLL은 `--directory <bwapi-data가 든 폴더>`로 유지한다([작업 폴더](docs/LAUNCHER.ko.md#작업-폴더)).
- loader가 쓸 수 없는 DLL은 게임을 시작하기 전에 이유가 적힌 `[Warning]` 줄을 받고, 실행은 BWAPI에서처럼 계속된다. 게임이 `ERROR: Failed to load the AI Module`을 띄우고 봇 없이 경기를 한다([loader 코드](docs/PORTING.ko.md#시작하지-않을-때)).

모든 명령과 옵션: [launcher 안내](docs/LAUNCHER.ko.md).

### BWAPI 4.4 client 프로그램 실행

`BWAPIClient`로 접속하는 프로그램(`ExampleAIClient` 같은)은 게임에 server만 있으면 된다. 봇 없이 launcher를 실행한 뒤 내 프로그램을 실행한다.

```powershell
bwrapi-launcher run                  # with no ai key in bwapi.ini: puts the server in and ends
C:\Bots\MyClientBot.exe              # finds the server as with BWAPI
```

게임이 여러 개 실행 중이면 client 프로그램은 `BWAPIClient`처럼 아직 client가 없는 server에 접속하며 어느 것이 뽑힐지 모른다. 특정 게임을 쓰려면 한 번에 게임 하나만 실행한다. `bwapi.ini`에 `ai` 키가 있으면 대신 `client` product를 쓴다([products 파일](docs/LAUNCHER.ko.md#products-파일)). async로 하려면 `run`에 `--mode async`를 더한다. 프로그램은 접속할 때 mode를 받는다.

### Python 봇 실행

Python API는 BWAPI 4.4 C++의 이름과 규칙을 따르므로 [BWAPI 문서](https://bwapi.github.io/)가 그대로 적용된다. 모든 공개 함수에 docstring이 있어 편집기가 호출마다 인자를 보여 준다.

```powershell
bwrapi-run bot.py --inject                     # put the server in, then connect
bwrapi-run bot.py --inject --mode async        # the game does not wait for the bot
bwrapi-run bot.py                              # the server is already in the game: wait for it
```

`--mode`는 `--inject`와 함께일 때만 적용된다. 없으면 server는 넣을 때 받은 mode를 유지한다. Python의 세부 사항: [Python 안내](docs/PYTHON.ko.md).

## BWAPI 4.4에서 옮겨 오기

- launcher가 Chaoslauncher를 대신하고 BWAPI server가 `BWAPI.dll`을 대신한다. 봇은 공식 BWAPI 4.4 프로토콜로 server에 접속하므로 다시 빌드할 필요가 없다.
- 공식 `bwapi-data\bwapi.ini`가 그대로 동작한다. server가 메뉴, 게임 속도, seed, 리플레이 저장, 창 설정을 읽고, launcher는 그 `ai` 키가 가리키는 봇을 시작한다.
- AIModule DLL, client 프로그램, TournamentModule, 옛 launcher 설정, `bwapi-data` 폴더의 단계: [BWAPI 4.4에서 옮겨 오기](docs/PORTING.ko.md).
- 봇이 보는 동작은 BWAPI 4.4를 따른다. 차이는 [BWAPI 호환](docs/BWAPI-COMPATIBILITY.ko.md)에 있다.

## 문제가 생기면

- `bwrapi-launcher doctor <bot>`이 봇의 파일을 점검하고 실행 중인 게임을 PID, 비트 수, server, 로그와 함께 나열한다.
- server 로그는 `%LOCALAPPDATA%\BWRAPI\<게임 PID>\bwrapi_bwapi.log`다. `auto_menu`, relay, 코드 패치는 같은 폴더의 `bwrapi.log`에 쓴다.
- 증상·원인·조치: [문제 해결](../docs/TROUBLESHOOTING.ko.md). 자주 묻는 질문: [FAQ](../docs/FAQ.ko.md).

### 문제 신고

[프로젝트 저장소](https://github.com/moccohello/bwrapi/issues)에 이슈를 남기고, [README, 문제 신고와 기여](../README.ko.md#문제-신고와-기여)가 적은 것과 함께 다음을 적는다.

- sync인지 async인지, 게임을 켠 방법(Battle.net, 직접, `--game`).
- 봇의 종류(AIModule DLL, client 프로그램, TournamentModule, Python)와, 가능하면 문제가 드러나는 봇과 맵.
- launcher 출력(`--json`), 그 실행 로그와 `.loader` 파일, `bwrapi.log`와 `bwrapi_bwapi.log`([위치](docs/LAUNCHER.ko.md#실행-확인과-결과-읽기)).
- BWAPI 4.4와 다르다면 먼저 [BWAPI 호환](docs/BWAPI-COMPATIBILITY.ko.md)을 확인한다.

## 알려진 한계

Remastered에서 봇이 BWAPI 4.4와 다르게 보는 것. 게임, 시스템, Battle.net, relay, LAN 터널의 한계는 [README, 알려진 한계](../README.ko.md#알려진-한계)에 있다.

- **BWRAPI가 붙은 게임**: 코드 패치가 없으므로 경기가 멈춘 동안의 `onFrame`은 게임 안 DLL의 loop 횟수를 따르고, 중간에 떠난 경기의 `onEnd`는 게임이 경기를 떠난 뒤에 온다([자세히](docs/BWAPI-COMPATIBILITY.ko.md#멈춰-있는-frame)). BWRAPI가 켠 게임에는 패치가 있다([어디서 무엇이 되나](#어디서-무엇이-되나)).
- **x64 게임의 AIModule DLL**: 자기 작업 폴더를 가진 별도 프로세스인 x86 loader에서 돌고, loader가 적재하지 못한 DLL에는 BWAPI처럼 더미 모듈이 붙는다([자세히](docs/BWAPI-COMPATIBILITY.ko.md#x64-게임의-aimodule-dll)).
- **명령 결과**: BWAPI에서처럼 BWAPI 명령은 전달되었는지만 돌려준다([명령 검사](docs/BWAPI-COMPATIBILITY.ko.md#명령-검사)). C ABI는 명령 결과를 돌려준다.
- **Async mode**: 게임이 봇을 기다리지 않는다. 공식 BWAPI에는 없다([자세히](docs/BWAPI-COMPATIBILITY.ko.md#비동기-모드)).
- **그리기**: BWAPI의 `draw*` 호출은 BWAPI처럼 픽셀 단위로 똑같이 그린다. 두 가지가 다르다. 와이드 화면은 640픽셀보다 더 많이 보여 주고, U+00FF를 넘는 문자(예: 한글)는 게임의 TrueType 글꼴로 그린다([자세히](docs/BWAPI-COMPATIBILITY.ko.md#넓은-화면과-u00ff-위의-글자)).

BWAPI 4.4와 다른 점의 전체 목록과 각각의 이유는 [BWAPI 호환](docs/BWAPI-COMPATIBILITY.ko.md#bwapi-44와-같지-않은-것)의 표에 있다.

## 문서

- [docs/PYTHON.md](docs/PYTHON.ko.md): BWAPI API(`bwrapi_bwapi`)와 `bwrapi-run`의 Python 안내
- [docs/PORTING.md](docs/PORTING.ko.md): BWAPI 4.4 봇, client 프로그램, tournament 설정 옮기기
- [docs/LAUNCHER.md](docs/LAUNCHER.ko.md): launcher 명령, 봇이 도는 곳, products 파일
- [docs/BWAPI-COMPATIBILITY.md](docs/BWAPI-COMPATIBILITY.ko.md): BWAPI 4.4와 같은 것과 다른 것, server와 launcher만 읽는 `bwapi.ini` 키
- [bwapi.ini](../docs/BWAPI-INI.ko.md): BWRAPI와 함께 쓰는 나머지 `bwapi.ini` 키
- [문제 해결](../docs/TROUBLESHOOTING.ko.md)과 [FAQ](../docs/FAQ.ko.md): BWRAPI와 함께 쓴다
- [BWAPI 문서](https://bwapi.github.io/): BWAPI 4.4 API의 이름과 뜻
- server와 loader가 안에서 어떻게 도는지: [구조, BWAPI 4.4 경로](../docs/ARCHITECTURE.ko.md#6-bwapi-44-경로)

## 폴더

기여자용이다. 각 부분이 어떻게 도는지: [구조, BWAPI 4.4 경로](../docs/ARCHITECTURE.ko.md#6-bwapi-44-경로).

- `server/`: 게임 안 BWAPI server `bwrapi_bwapi.dll`과 그 단위 시험. `loader/`: x86 loader(`aimodule/`, `tournament/`)와 server와 공유하는 코드(`common/`: 모듈 호스팅, 모듈 검사와 종료 코드, 접속 loop).
- `python/`: 패키지 `bwrapi-bwapi`(`bwrapi_bwapi/`, `bwrapi_bwapi/launcher/`의 launcher, `tests/`, `tools/`의 stub·표 생성기). `examples/`: Python 예제.
- `sdk/`: BWAPI zip의 `bwapi\` 폴더. `package/`: zip의 `README.txt`. `tests/`: 시험용 자료와 loader 시험이 적재하는 시험용 모듈.
- `cmake/`: BWAPI 소스에 대한 변경(아래).

## 빌드

저장소 루트에서 `cargo xtask build bwapi`, `test bwapi`, `package bwapi`를 실행한다([CONTRIBUTING.md](../CONTRIBUTING.ko.md#빌드와-시험)).

- 빌드는 BWAPI 4.4를 고정 커밋으로 받는다(로컬 사본: `FETCHCONTENT_SOURCE_DIR_BWAPI` 또는 xtask `--bwapi-source`). loader와 server는 거기서 BWAPIClient와 BWAPILIB를 가져온다. `cmake/stage_bwapi44_client.cmake`의 `BWRAPI_PATCHED_UPSTREAM_FILES`가 모듈 호스트를 위해 바꾼 업스트림 파일을 모두 나열한다.
- x86 loader와 zip의 라이브러리는 Win32 configure에서만, 그 Visual Studio의 toolset으로 빌드한다(`-T`로 다른 것을 지정한다).
- `cargo xtask test bwapi`는 x64·x86 빌드에서 ctest를, 그리고 Python 시험을 돌린다. C++ 시험은 loader의 시험용 사본과 `bwrapi_test_`로 시작하는 객체 이름을 쓰므로, 실행 중인 게임이나 설치된 BWAPI를 건드리지 않는다.

## 라이선스

이 폴더의 코드는 저장소의 나머지와 같이 [MIT](../LICENSE) 라이선스다. 다만 `SPDX-License-Identifier: LGPL-3.0-only`가 붙은 Python 파일은 BWAPI 4.4 자체 코드를 따른다. BWAPI 4.4(LGPL-3.0-only)는 저장소에 없다. 빌드가 고정 커밋으로 받는다.

- `bwrapi_bwapi.dll`과 x86 loader는 BWAPI 소스로 빌드하고 그것을 링크하므로 그 바이너리에는 LGPL-3.0-only가 적용된다.
- BWAPI zip의 `bwapi\` 폴더에는 LGPL-3.0-only인 BWAPI 4.4의 헤더, 라이브러리, 소스, 예제가 들어 있다.
- 따라서 Python 패키지 `bwrapi-bwapi`는 `MIT AND LGPL-3.0-only`다.

소스 위치, 구성 요소 목록, `BWAPILIB.lib`를 링크한 봇에 LGPL이 요구하는 것은 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있다. 모든 BWAPI 패키지가 LGPL-3.0과 GPL-3.0 전문과 함께 이것을 담고 있다. zip에서는 `THIRD_PARTY_NOTICES-BWAPI.md`다. `bwrapi.dll`의 구성 요소는 루트의 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)에 있다.
