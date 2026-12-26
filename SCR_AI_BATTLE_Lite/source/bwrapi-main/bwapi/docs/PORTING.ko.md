# BWAPI 4.4에서 BWRAPI로 옮기기

[English](PORTING.md)

이 안내는 Brood War 1.16.1에서 BWAPI 4.4 봇을 돌리던 사람이 같은 봇을 StarCraft: Remastered 1.23.10에서 돌리려는 경우를 위한 것이다.

BWAPI 4.4 API는 바뀌지 않고, 봇을 다시 빌드할 필요도 없다. 바뀌는 것은 봇이 게임에 들어가는 방법이다. Chaoslauncher도 없고 `StarCraft.exe` 안의 `BWAPI.dll`도 없다. 대신 [Launcher](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md)가 BWAPI server를 게임에 넣고, 봇이 그 server에 연결한다. BWAPI 4.4와 다르게 동작하는 부분은 [BWAPI 호환](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.ko.md)에 나열돼 있다.

예제는 Battle.net 기본 설치 폴더 `C:\Program Files (x86)\Battle.net\StarCraft`를 쓴다. 내 설치 경로를 쓴다.

## 옛 이름과 대체하는 것

| BWAPI 4.4 | BWRAPI |
|---|---|
| Chaoslauncher, BWAPI Injector 플러그인, Injectory | `bwrapi-launcher run`(게임을 켜거나 실행 중인 게임에 붙고, server를 넣고, 봇을 시작한다). 직접 하려면 `bwrapi-inject.exe`(BWAPI zip의 `x64\`와 `x86\`에 있다. Python 패키지 `bwrapi`에서는 `bwrapi\bin\x64`와 `bwrapi\bin\x86`에 있고 어떤 `PATH`에도 없다) |
| `StarCraft.exe` 안의 `BWAPI.dll` | BWAPI server `bwrapi_bwapi.dll`. `bwrapi.dll`이 도는 게임에 들어가며, server는 그것을 통해 게임을 읽는다. 게임의 비트 수에 맞는 `x64` 또는 `x86` 파일을 쓴다. launcher가 골라서 둘 다 직접 넣는다 |
| `bwapi-data\AI`의 AIModule DLL | 같은 DLL을 아무 폴더에나 둔다. x86 게임은 BWAPI처럼 경기가 시작할 때 적재하고, x64 게임은 x86 loader에서 돌린다([봇이 도는 곳](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md#봇이-도는-곳)) |
| BWAPI 소스의 `AIModuleLoader.exe` | `bwrapi-aimodule-loader.exe`. 명령줄은 같고 `--pid`와 `--check`가 더해졌다 |
| `bwapi.ini`의 `ai`, `ai_dbg` 키 | 같은 키. `ai_dbg`는 `--debug`로 쓴다 |
| `tournament` 키, TournamentModule | 같은 키와 DLL. AIModule이나 client 프로그램 옆에 둔다. x64 게임은 `bwrapi-tournament-loader.exe`에서 돌린다 |
| `BWAPIClient.lib`, client 프로그램 | 같은 라이브러리와 프로그램. client는 예전처럼 `Local\bwapi_shared_memory_game_list`로 server를 찾는다 |
| `bwapi-data\bwapi.ini` | 같은 파일. 게임 안에서 server가 시작할 때 읽는다. `StarCraft.exe` 옆의 `bwapi-data\bwapi.ini`나 `BWAPI_CONFIG_INI`의 파일이다. 모든 키: [키 표](https://github.com/moccohello/bwrapi/blob/main/docs/BWAPI-INI.ko.md)와 [server와 launcher만 읽는 키](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.ko.md#bwapiini) |
| `bwapi-data\read`, `write` | 같은 상대 경로. 봇의 작업 폴더에서 센다([아래](#3-bwapi-data-폴더-놓기)) |
| Brood War 1.16.1, `Starcraft\` 폴더 | StarCraft: Remastered 1.23.10: `StarCraft\x86\StarCraft.exe`(x86, 32비트) 또는 `StarCraft\x86_64\StarCraft.exe`(x64, 64비트) |
| `maps` 폴더 | `bwapi.ini`의 `map =`은 `StarCraft.exe` 옆, 그 위 폴더(게임의 `Maps` 폴더가 있는 곳), `Documents\StarCraft`에서 찾는다 |
| `Broodwar->getRevision()`, `isDebug()`, `BWAPI_getRevision()` | server는 revision 5030과 Release 빌드를 알린다. `BWAPI_getRevision()`은 봇이 링크한 `BWAPILIB`의 revision이다(zip의 것은 5030). BWAPI 4.4도 BWRAPI도 둘을 비교하지 않는다. 유일한 버전 검사는 봇이 연결될 때의 client 버전(10003)이다 |

## 그대로 두는 것과 바꾸는 것

| 가진 것 | 그대로 두는 것 | 바꾸는 것 |
|---|---|---|
| BWAPI 4.4 헤더로 빌드한 AIModule DLL(Win32) | DLL, 소스, `bwapi-data` 폴더 | 다시 빌드할 것은 없다. Chaoslauncher 대신 launcher로 시작한다. BWAPI 4.1~4.3 헤더로 빌드한 DLL은 4.4 헤더로 다시 빌드해야 한다 |
| BWAPIClient 프로그램(`.exe`) | 프로그램 | server를 먼저 시작하고(봇 없이 `bwrapi-launcher run`, 또는 `client` product로), 그다음 프로그램을 시작한다 |
| TournamentModule DLL | DLL | `bwapi.ini`의 `tournament`를 정하거나, products 파일에서 `entrypoint: "tournament"` 또는 `"client"`와 `tournament_module`을 정한다 |
| Chaoslauncher 설정(플러그인, W-MODE, 게임 속도) | `bwapi.ini` 키 | W-MODE는 `[window]`다. `speed_override`, `sound` 등은 [bwapi.ini](https://github.com/moccohello/bwrapi/blob/main/docs/BWAPI-INI.ko.md)와 [BWAPI 호환](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.ko.md#bwapiini)의 키 표에 있다. 다른 플러그인은 대체품이 없다 |
| 맵이 있는 Starcraft 폴더 | 맵 | `map =`이 그 맵을 가리키게 하거나, 게임 로비에서 고른다 |
| 32비트 봇 | 봇 | 없다. x86 게임은 봇을 적재하고, x64 게임은 32비트 loader에서 돌린다. 64비트 DLL은 BWAPI에서처럼 쓸 수 없다 |

## AIModule DLL 옮기기

### 1. 설치

64비트 Python 3.11 이상을 설치하고 `pip install bwrapi-bwapi`를 실행한다. `bwrapi-launcher`가 생긴다(`python -m bwrapi_bwapi.launcher`와 같다).

Python 없이 쓰려면 `bwrapi-bwapi-windows.zip`을 쓴다. 그 [README.txt](https://github.com/moccohello/bwrapi/blob/main/bwapi/package/README.txt)가 server와 loader를 직접 실행하는 법을 알려 준다.

### 2. 파일 검사

아무것도 시작하지 않는다.

```powershell
bwrapi-launcher doctor C:\Bots\MyBot\bwapi-data\AI\MyBot.dll
```

DLL이 `gameInit`과 `newAIModule`이 있는 32비트 DLL인지, 필요한 DLL이 설치돼 있는지 알려 준다. 없는 것이 있으면 그 이름과 설치할 것(보통 *Microsoft Visual C++ Redistributable (x86)*)을 알려 준다.

### 3. `bwapi-data` 폴더 놓기

BWAPI는 모든 것을 Brood War 폴더에 두었다: `bwapi-data\bwapi.ini`, `bwapi-data\AI\MyBot.dll`, `bwapi-data\read`, `bwapi-data\write`. 봇은 `read`와 `write`를 상대 경로로 열므로 이 폴더가 봇의 작업 폴더에 있어야 한다. 선택지는 둘이다.

**A. BWAPI처럼 `StarCraft.exe` 옆에 둔다**(두 비트 수 모두 된다). `bwapi-data` 폴더를 x64 게임이면 `C:\Program Files (x86)\Battle.net\StarCraft\x86_64\`에, x86 게임이면 `...\StarCraft\x86\`에 복사한다. 게임마다 자기 폴더를 읽는다. 그다음 launcher로 게임을 켜면 그 폴더가 작업 폴더가 된다.

```powershell
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
```

**B. 자기 폴더에 둔다**(x64 게임만). 예를 들어 `C:\Bots\MyBot\bwapi-data`. 그 폴더를 `--directory`로 loader에 준다.

```powershell
bwrapi-launcher run C:\Bots\MyBot\bwapi-data\AI\MyBot.dll --directory C:\Bots\MyBot
```

x86 게임은 봇을 게임 자신의 작업 폴더에서 돌리므로 `--directory`가 적용되지 않는다. A를 쓴다. `bwapi.ini` 자체를 `C:\Bots\MyBot`에서 가져오게 하려면 환경 변수 `BWAPI_CONFIG_INI`를 `C:\Bots\MyBot\bwapi-data\bwapi.ini`로 정한다. server는 이 변수를 게임의 환경에서 읽으므로, 변수를 정한 터미널에서 `--game`으로 게임을 켠다.

두 선택지의 규칙: [작업 폴더](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md#작업-폴더).

### 4. 실행

A를 골랐다면 위 명령이 게임과 `ai` 키가 지정한 봇을 시작한다. `ai`의 상대 경로(`ai = bwapi-data\AI\MyBot.dll`)는 `StarCraft.exe`가 있는 폴더에서 센다. `bwapi.ini`에 `auto_menu`를 정하면 BWAPI에서처럼 게임이 스스로 경기까지 간다.

이미 실행 중인 게임에 봇을 주려면 DLL을 지정한다. 게임이 여럿 돌면 `--process-id <PID>`를 더한다.

```powershell
bwrapi-launcher run C:\Bots\MyBot\bwapi-data\AI\MyBot.dll --directory C:\Bots\MyBot
```

x86 게임에서는 메뉴에서 실행한다. 봇은 다음 경기가 시작할 때 적재된다.

`--debug`(`ai_dbg` 키), `--log`, `--multi-instance`와 다른 옵션은 launcher 안내의 [옵션 표](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md#명령과-옵션)에, 종료 코드는 [종료 코드](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md#종료-코드)에 있다.

### 5. 결과 확인

launcher는 `[Phase]` 줄을 출력하고, x64 게임에서는 봇이 `cout`에 쓰는 것도 출력한다.

- x86 게임: 경기가 시작할 때 server 로그(아래와 같은 파일)에 `[bwapi44] working folder <folder>`가 나온다. 시작하지 못한 봇은 게임에 `ERROR: Failed to load the AI Module`을 보여 준다.
- x64 게임: server 로그 `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.log`에 `client connected`가 나온다. launcher는 `[Injected]` 뒤에 로그 경로를 출력한다. `auto_menu`와 relay는 같은 폴더의 `bwrapi.log`에 쓴다.

loader가 쓸 수 없는 module은 게임을 켜기 전에 `[Warning]` 줄에 이름이 나오고, 경기는 봇 없이 진행된다([코드는 아래](#시작하지-않을-때)). 다른 문제: [문제 해결](https://github.com/moccohello/bwrapi/blob/main/docs/TROUBLESHOOTING.ko.md).

## client 프로그램 옮기기

1. 봇 없이 게임과 server를 시작한다. `ai` 키가 없는 `bwapi.ini`를 쓰거나,
   ```powershell
   bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
   ```
   `{"product_id": "client", "entrypoint": "client"}`가 있는 products 파일을 쓴다.
   ```powershell
   bwrapi-launcher --config products.json run client --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
   ```
2. 프로그램을 예전처럼 시작한다. `BWAPIClient.connect()`로 연결한다. BWAPI 4.1~4.3 헤더로 빌드한 프로그램은 4.4 헤더로 다시 빌드해야 한다.

## TournamentModule 옮기기

1. 두 DLL을 제자리에 놓고 `bwapi.ini`에 `ai`와 `tournament`를 정한다(또는 products 파일에 `entrypoint: "tournament"`, `module`, `tournament_module`).
2. `bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"`를 실행한다. x64 게임에서는 launcher가 `bwrapi-tournament-loader.exe <bot.dll> <tournament.dll>`을 실행한다.

봇이 client 프로그램이면 `bwapi.ini`에 `tournament`만 정하고(또는 products 파일에 `entrypoint: "client"`와 `tournament_module`), launcher를 실행한 뒤 프로그램을 시작한다. x86 게임은 TournamentModule을 스스로 적재한다. x64 게임에서는 launcher가 심판인 `bwrapi-tournament-loader.exe --pid <game>`을 실행하고, 이것이 경기가 시작할 때마다 server가 알려 주는 TournamentModule을 적재한다. 경기 중에 시작해도 되며, 접속할 때까지는 아무것도 경기를 심판하지 않고 접속하면 다음 frame에 TournamentModule을 적재한다.

### TournamentModule 만들기

TournamentModule은 AIModule처럼 BWAPI 4.4 헤더와 `BWAPILIB`로 빌드한 x86 DLL이다. 게임이나 tournament loader가 AIModule이나 client 옆에서 적재하고 export 셋을 부른다. 모두 `extern "C"`이고 모두 필수다.

```cpp
extern "C" __declspec(dllexport) void gameInit(BWAPI::Game* game) { BWAPI::BroodwarPtr = game; }
extern "C" __declspec(dllexport) BWAPI::AIModule* newTournamentAI() { return new MyTournamentAI(); }
extern "C" __declspec(dllexport) BWAPI::TournamentModule* newTournamentModule() { return new MyTournamentModule(); }
```

`newTournamentAI`는 봇 옆에서 돌며 같은 이벤트를 보는 `AIModule`을 돌려준다. `newTournamentModule`은 `TournamentModule`을 돌려주며, 이것이 `onAction`에서 봇의 어떤 행동을 허용할지 정한다. products 파일에서는 `tournament_module`을 이 DLL로 정하고, `entrypoint`는 `tournament`에 `module`을 봇의 AIModule DLL로 하거나, `entrypoint`를 `client`로 한다.

## zip의 헤더와 라이브러리로 봇 빌드하기

`bwrapi-bwapi-windows.zip`에는 BWAPI 4.4 헤더, `BWAPILIB.lib`, `BWAPIClient.lib`, `bwapi.props`, 공식 예제가 든 `bwapi\` 폴더가 있다. 그래서 BWAPI를 따로 받지 않고 봇을 빌드할 수 있다.

C++ 데스크톱 워크로드가 있는 Visual Studio가 필요하다. 라이브러리는 릴리스 빌드에 쓴 Visual Studio로 빌드했다. 같거나 더 새 toolset으로 링크하거나, 먼저 다시 빌드한다(5단계).

1. zip을 푼다. 푼 폴더에서 *Developer Command Prompt for VS*를 연다.
2. 공식 예제 module을 Win32 Release DLL로 빌드한다.
   ```bat
   msbuild bwapi\examples\ExampleAIModule\ExampleAIModule.vcxproj /p:Configuration=Release /p:Platform=Win32
   ```
   DLL은 `bwapi\examples\ExampleAIModule\Release\ExampleAIModule.dll`이다. client 프로그램은 `bwapi\examples\ExampleAIClient\ExampleAIClient.vcxproj`를 같은 방법으로 빌드한다.
3. module을 실행한다. 게임이 도는 상태에서 `bwrapi-launcher run bwapi\examples\ExampleAIModule\Release\ExampleAIModule.dll`을 실행하거나 `--game`을 더한다.
4. 내 프로젝트를 시작하려면 폴더를 만들고 다음 파일 넷을 둔다. 이것이 봇의 전부이고, 놀고 있는 일꾼을 24 frame마다 채집하러 보내는 module이다. `MyBot.h`:
   ```cpp
   #pragma once
   #include <BWAPI.h>

   class MyBot : public BWAPI::AIModule {
   public:
     void onStart() override;
     void onFrame() override;
   };
   ```
   `MyBot.cpp`:
   ```cpp
   #include "MyBot.h"

   using namespace BWAPI;

   void MyBot::onStart() {
     Broodwar->printf("MyBot started on %s", Broodwar->mapName().c_str());
   }

   void MyBot::onFrame() {
     if (Broodwar->getFrameCount() % 24 != 0 || !Broodwar->self()) return;
     for (auto& unit : Broodwar->self()->getUnits()) {
       if (!unit->getType().isWorker() || !unit->isIdle() || !unit->isCompleted()) continue;
       Unit mineral = unit->getClosestUnit(Filter::IsMineralField);
       if (mineral) unit->gather(mineral);
     }
   }
   ```
   `Dll.cpp`에는 게임이나 loader가 모든 module에서 찾는 세 가지가 있다(공식 `ExampleAIModule`과 같은 줄):
   ```cpp
   #include <BWAPI.h>
   #include <Windows.h>
   #include "MyBot.h"

   extern "C" __declspec(dllexport) void gameInit(BWAPI::Game* game) { BWAPI::BroodwarPtr = game; }
   BOOL APIENTRY DllMain(HANDLE, DWORD, LPVOID) { return TRUE; }
   extern "C" __declspec(dllexport) BWAPI::AIModule* newAIModule() { return new MyBot(); }
   ```
   `CMakeLists.txt`는 라이브러리에 필요한 것을 정한다: 32비트 빌드, `/MD` 런타임, `NOMINMAX`(없으면 BWAPI 헤더가 `Windows.h`의 `min`과 `max` 매크로와 충돌한다), `BWAPILIB.lib`.
   ```cmake
   cmake_minimum_required(VERSION 3.20)
   project(MyBot CXX)
   set(BWAPI_DIR "" CACHE PATH "the bwapi folder of the unzipped bwrapi-bwapi-windows.zip")
   set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")
   add_library(MyBot SHARED Dll.cpp MyBot.cpp)
   target_include_directories(MyBot PRIVATE ${BWAPI_DIR}/include)
   target_compile_definitions(MyBot PRIVATE NOMINMAX)
   target_link_libraries(MyBot PRIVATE ${BWAPI_DIR}/lib/Release/BWAPILIB.lib)   # BWAPIClient.lib too for a client program
   ```
   *Developer Command Prompt for VS*(`cmake`가 있다)에서 그 폴더에서:
   ```bat
   cmake -S . -B build -A Win32 -DBWAPI_DIR=C:\path\to\bwrapi-bwapi-windows\bwapi
   cmake --build build --config Release
   bwrapi-launcher run build\Release\MyBot.dll
   ```
   CMake 대신 내 Visual Studio 프로젝트를 쓰려면:
   - Release | Win32 구성을 고른다.
   - `bwapi\bwapi.props`를 더한다(View > Other Windows > Property Manager > Add Existing Property Sheet). 이 시트가 `BWAPILIB.lib`를 더하고, client 프로그램은 링크 입력에 `BWAPIClient.lib`도 더한다.
   - *Runtime Library*를 *Multi-threaded DLL*(`/MD`)로 둔다. 라이브러리는 그 런타임용 Release 라이브러리다. Debug(`/MDd`)와 정적 런타임(`/MT`)은 링크 오류 LNK2038(`RuntimeLibrary` 불일치)로 멈춘다.
5. 라이브러리는 whole program optimization 없이 빌드했다. 링커는 오브젝트를 만든 컴파일러보다 같거나 새로워야 하므로 더 옛 Visual Studio는 거절할 수 있다. 두 라이브러리의 소스는 `bwapi\`(`BWAPILIB`, `BWAPIClient`, `Shared`)에 있고, `bwapi\README.txt`에 가진 toolset으로 다시 빌드하는 `msbuild` 두 줄이 있다.

봇 DLL에는 그것을 빌드한 Visual Studio의 Visual C++ 런타임(*Microsoft Visual C++ Redistributable (x86)*)이 필요하다. server와 loader에는 필요 없다. 런타임이 없으면 `doctor`와 `run`이 게임을 켜기 전에 그 이름을 알려 준다.

## 시작하지 않을 때

`run`과 `doctor`는 게임을 켜기 전에 먼저 module DLL에 loader를 `--check`로 실행한다. loader가 쓸 수 없는 module이 있으면 `doctor`는 loader의 메시지를 `[FAIL]` 줄로 출력하고 2를 돌려준다(`--json`이면 loader의 코드가 `checks[].exit_code`다). `run`은 그것을 `[Warning]` 줄로 출력하고(`--json`이면 loader의 코드가 `exit_code`인 `Warning` 이벤트) 계속 진행한다. BWAPI가 적재할 수 없는 module을 두고 계속 가는 것과 같다. x86 게임은 경기 시작 때 `ERROR: Failed to load the AI Module`을 보여 주고 봇 없이 진행하며, x64 게임은 loader가 게임에 같은 줄을 보여 주고 더미 모듈로 계속 가며, 전체 메시지는 loader 출력에 있다. 실행 중인 loader가 아래 코드로 끝나는 것은 16과 17뿐이고, tournament loader는 쓸 수 없는 TournamentModule에서도 끝난다. launcher는 실패한 loader의 메시지를 `[Failed]` 뒤에 출력하고 그 코드를 돌려준다. 메시지는 `bwrapi-loader error <code>:`로 시작한다.

| 코드 | 뜻 | 할 일 |
|---|---|---|
| 2 | 명령줄이 틀렸다 | 메시지가 옵션 이름을 알려 준다. `--help`가 옵션을 나열한다 |
| 11 | module 파일을 찾지 못했다 | 경로를 고친다(상대 경로 `ai =`는 `StarCraft.exe`의 폴더에서 읽는다) |
| 12 | 32비트 DLL이 아니다(64비트 DLL, EXE, 다른 파일). 또는 module이 필요로 하는 DLL의 비트 수가 다르다 | 봇과 그것이 필요로 하는 DLL을 Win32(x86) DLL로 빌드한다 |
| 13 | `gameInit` 또는 `newAIModule`(tournament는 `newTournamentAI`, `newTournamentModule`도)이 export되지 않았다 | ExampleAIModule의 `Dll.cpp`처럼 `extern "C" __declspec(dllexport)`로 선언한다 |
| 14 | module이 필요로 하는 DLL이 없다 | 메시지가 알려 주는 것을 설치하거나, DLL을 module 옆, loader 옆, 작업 폴더, `PATH`의 폴더에 둔다 |
| 15 | 다른 이유로 module을 적재하지 못했다 | 메시지가 Windows 오류를 알려 준다. FALSE를 돌려준 `DllMain`인 경우가 많다 |
| 16 | server가 있는 게임이 돌고 있지 않다(`--pid`와 함께) | 게임을 켠다. launcher는 PID를 직접 넘긴다 |
| 17 | server와 client 라이브러리의 client 버전이 다르거나, server와 loader가 다른 릴리스의 것이다 | BWAPI 4.4 헤더로 봇을 다시 빌드한다. server와 loader는 한 릴리스의 것을 쓴다 |

loader는 직접 실행할 수 있다: `bwrapi-aimodule-loader.exe <bot.dll> [--pid <PID>] [--check]`. `--check`는 파일만 살펴보고 위 코드로 끝난다.
