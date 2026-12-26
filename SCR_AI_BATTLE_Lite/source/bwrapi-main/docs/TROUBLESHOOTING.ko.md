# 문제 해결

[English](TROUBLESHOOTING.md)

보이는 메시지나 증상을 찾은 뒤 조치를 따른다. 따옴표로 인용한 메시지는 BWRAPI가 출력하는 글자 그대로다. `<...>` 부분은 상황마다 다르다.

이 문서는 두 제품을 모두 다룬다.

- **BWAPI 4.4 봇과 launcher**(`bwrapi-bwapi`): [Python 봇이 영원히 기다린다](#python-봇이-영원히-기다린다), [server에 이미 client가 있다](#server에-이미-client가-있다), [Client 버전 불일치](#client-버전-불일치), [봇이 시작되지 않는다](#봇이-시작되지-않는다), [봇과 함께 게임이 느리게 돈다](#봇과-함께-게임이-느리게-돈다), [`--mode`가 무시된다](#--mode가-무시된다), [게임 창 설정이 바뀐 채로 남는다](#게임-창-설정이-바뀐-채로-남는다), 그리고 `--game` 메시지.
- **C ABI를 쓰는 프로그램**(`bwrapi.native`, C/C++ zip, `BwrApi.Client`): [C ABI와 바인딩](#c-abi와-바인딩).
- 나머지는 둘 다에 해당한다.

먼저 대부분의 질문에 답해 주는 명령이다. `bwrapi-bwapi`가 있을 때:

```powershell
bwrapi-launcher doctor C:\Bots\MyBot.dll    # checks the bot's files; lists games with PID, x64/x86, server, log
bwrapi-launcher doctor                      # the same without a bot
```

패키지 `bwrapi`만 있으면 `python -c "from bwrapi import native; print(native.games())"`가 게임을 PID, 비트 수, 게임 안 DLL이 도는지와 함께 나열한다(C는 `bwr_games`, .NET은 `BwrSession.Games()`).

목차: [로그가 있는 곳](#로그가-있는-곳) · [게임에 연결하기](#게임에-연결하기) · [봇이 시작되지 않는다](#봇이-시작되지-않는다) · [`--game`으로 게임 켜기](#--game으로-게임-켜기) · [게임이나 봇이 멈춘다](#게임이나-봇이-멈춘다) · [파일과 설정](#파일과-설정) · [C ABI와 바인딩](#c-abi와-바인딩)

## 로그가 있는 곳

| 로그 | 경로 | 내용 |
|---|---|---|
| DLL 로그 | `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log` | 게임 안 DLL이 알리는 것: 두지 못한 코드 패치, `auto_menu`(와 실패한 맵 복사), `save_replay`, relay, LAN 터널. 파일은 게임 프로세스마다 새로 시작한다 |
| server 로그 | 같은 폴더의 `bwrapi_bwapi.log` | BWAPI server가 알리는 것: 봇이 연결될 때 `[bwapi44] client connected mode=sync`, server가 실행하지 않은 명령, 적재하지 못한 모듈 |
| 실행 로그 | `<bot folder>\<bot name>.run.jsonl`(`bwapi.ini`가 가리키는 봇과 client는 `%TEMP%`) | launcher 단계마다 JSON 한 줄 |
| loader 출력 | 실행 로그 경로 + `.<game PID>.loader` | x64 게임에서 AIModule DLL이 `cout`과 `cerr`에 쓰는 것 |

`doctor`는 실행 중인 각 게임의 두 로그 경로를 출력하고, `run`은 `[Injected]` 뒤에 출력한다. 더 보기: [launcher 안내, Checking a run](../bwapi/docs/LAUNCHER.ko.md#실행-확인과-결과-읽기).

## 게임에 연결하기

### Access is denied

```
cannot open process <PID> (Windows error 5: Access is denied.): StarCraft and this program run at different privilege levels: run both at the same level (both as administrator, or both not)
cannot connect to a BWAPI server: Windows error 5: Access is denied.; StarCraft and this program run at different privilege levels: ...
process attach failed: failed to open process for read/query access: access denied (Windows error 5): the game runs with higher privileges than this program; run this program as administrator too
```

마지막 줄은 C ABI(`bwr_open`, `bwr_inject`)와 그 위에 만든 모든 것이 알리는 메시지이며, 게임이 막혀 있는 주입도 포함한다.

**원인**: 둘 중 하나는 관리자로, 다른 하나는 아니게 실행 중이다. Windows는 일반 프로세스가 권한이 높은 프로세스를 열지 못하게 한다.

**조치**: StarCraft(또는 그것을 켜는 Battle.net)와 터미널을 같은 수준으로 실행한다. 보통은 둘 다 관리자가 아니게 한다.

### 백신이 DLL이나 주입기를 지우거나 막는다

패키지를 풀거나 설치한 뒤 `bwrapi.dll`이나 `bwrapi-inject.exe`가 사라지거나, 시작이나 주입이 실패하며 백신이 탐지를 알린다.

**원인**: 두 파일 모두 코드 서명이 없고, 다른 프로세스에 DLL을 넣는 것은 악성코드도 하는 일이라 일부 백신이 이를 표시한다.

**조치**: 파일이 무엇인지 확인하고 싶으면 이 저장소의 소스로 직접 빌드한다([빌드와 시험](../CONTRIBUTING.ko.md#빌드와-시험)). 그런 다음 파일이 든 폴더를 예외로 추가하거나 격리에서 복원한다.

### 실행 중인 StarCraft가 없거나 여러 개다

```
no StarCraft process is running: start the game first
<N> StarCraft processes are running (<PID>, <PID>): choose one with --process-id
```

**조치**: 게임을 켜거나 `--process-id <PID>`를 붙인다. `doctor`가 PID를 나열한다.

### 게임 판이 지원되지 않는다

```
unsupported game build (image size <hex>, build time <hex>): this bwrapi reads StarCraft: Remastered 1.23.10.13515 x64, 1.23.10.13515 x86
```

C ABI는 이 메시지와 함께 `BWR_UNSUPPORTED_BUILD`를 돌려준다.

**원인**: BWRAPI는 StarCraft: Remastered 1.23.10.13515만 지원하는데, 내 게임은 다른 판이다(보통 게임 패치 뒤).

**조치**: 내 판이 적힌 BWRAPI 릴리스를 쓴다. 모르는 판을 BWRAPI가 읽게 하는 설정은 없다. 이슈를 열 때 이 메시지 전체를 적는다([FAQ](FAQ.ko.md#게임이-패치되면-어떻게-되는가)).

### Python 봇이 영원히 기다린다

```
waiting for the BWAPI server in a running game (start StarCraft; pass --inject to put the server into it)
```

**원인**: 도는 게임에 BWAPI server가 없다.

**조치**: `--inject`로 실행하거나(`bwrapi-run bot.py --inject`), 먼저 launcher로 server를 넣는다. 영원히 기다리는 대신 일정 시간 뒤 포기하려면 `--wait <seconds>`를 붙인다. 그러면 봇이 다음 메시지와 함께 끝난다.

```
no BWAPI server found: start StarCraft, and inject the server if it is not in the game yet (python -m bwrapi_bwapi.run <bot.py> --inject)
```

`connecting to the BWAPI server in process <PID>: it does not answer yet, trying every second` 줄은 그 게임에 server를 조금 전에 넣어서 아직 연결을 열지 않았다는 뜻이다. 봇은 몇 초 안에 연결하고 `connected to the BWAPI server in StarCraft process <PID>`를 출력한다. 경기가 시작되면 `match on <map> in StarCraft process <PID>: the bot runs`를 출력한다.

### server에 이미 client가 있다

```
waiting for a free BWAPI server: process <PID> already has a client (stop that bot)
the BWAPI server in process <PID> already has a client: stop that bot
```

**원인**: server는 한 번에 봇 하나만 받는다.

**조치**: 다른 봇을 멈추거나, 이 봇을 다른 게임에서 실행한다.

### Client 버전 불일치

Python 봇은 두 client 버전을 출력하고 그 server를 포기한다. loader는 코드 17로 끝난다.

**원인**: 봇을 BWAPI 4.1~4.3 헤더로 빌드했다. server는 BWAPI 4.4(client 버전 10003)로 말한다.

**조치**: BWAPI 4.4 헤더로 봇을 다시 빌드한다(헤더는 `bwrapi-bwapi-windows.zip`에 있다).

## 봇이 시작되지 않는다

### x86 게임에서 아무 일도 없다

`run`이 출력한다.

```
[Exited] pid=<PID> the in-game server loads <bot.dll> at match start
```

**원인**: x86 게임은 AIModule DLL을 게임이 직접 **다음** 경기가 시작될 때 적재한다. 경기 중에 launcher를 실행했다면 봇은 다음 경기를 기다린다.

**조치**: 경기를 떠나 새 경기를 시작하거나, 게임이 메뉴에 있을 때 launcher를 실행한다. x64 게임에서는 봇이 도는 경기에 참가한다. 자세히: [봇이 도는 곳](../bwapi/docs/LAUNCHER.ko.md#봇이-도는-곳).

### launcher가 `[Injected]`와 `[Running]`을 보이는데 봇이 아무것도 하지 않는다

`Injected`는 server가 게임에 있다는 뜻일 뿐이고, `Running`은 loader 프로세스가 시작했다는 뜻일 뿐이다.

**조치**: server 로그에서 `[bwapi44] client connected`를 찾는다. 없으면 봇이 연결하지 못한 것이다. loader 출력(`<run log>.<game PID>.loader`)을 읽는다. 있으면 봇은 연결되었고, 무엇을 하는지는 봇 자신의 논리가 정한다.

### 게임에 `ERROR: Failed to load the AI Module`이 보이고 로그에 `Could not find ai under ai`가 있다

```
ERROR: Failed to load the AI Module ""
[bwapi44] Could not find ai under ai in the bwapi.ini
```

**원인**: 경기가 시작될 때 연결된 client가 없으면 server는 BWAPI가 하는 대로 `bwapi.ini`의 `ai` 키에서 AIModule을 찾는다. Python 봇이나 client 프로그램은 `ai` 키를 쓰지 않으므로, 아직 연결된 것이 없을 때는 두 줄이 모두 정상 결과다. server는 BWAPI의 더미 모듈처럼 전체 맵 정보와 사용자 입력을 켜고 경기는 계속된다. 봇이 경기 시작 전에 연결되어 있으면 두 줄은 나오지 않는다.

**조치**: 봇이 나중에 연결되면(로그에 `client connected`가 보인다) 문제가 없다. 두 줄을 피하려면 `bwrapi-run bot.py`나 내 client 프로그램을 먼저 시작한다. server를 기다렸다가 바로 연결한다.

### 게임이 시작되기 전의 `[Warning]`이나 `[FAIL]`, 또는 나중의 `[Failed]`

```
[Warning] bwrapi-loader error <code>: <message>
```

**원인**: loader는 게임을 시작하기 전에 모든 AIModule DLL을 검사한다. `doctor`는 찾은 것을 `[FAIL]`로 출력하고 2를 돌려준다. `run`은 `[Warning]`으로 출력하고 계속한다. 게임은 `ERROR: Failed to load the AI Module`을 보이고 경기는 봇 없이 진행된다. x64 게임에서도 loader가 같은 방식으로 경기에 빈 모듈을 주고 경기를 한다.

**조치**: 코드(2와 11~17. loader가 코드로 끝나는 것은 `--check`, 16·17, tournament loader가 적재하지 못한 TournamentModule뿐이다), 원인, 조치는 [Moving from BWAPI 4.4, 시작하지 않을 때](../bwapi/docs/PORTING.ko.md#시작하지-않을-때)에 있다.

loader 자체가 시작하지 못하면 메시지는 `the loader could not start: a DLL it needs is missing from this PC (status 0xC0000135)`이다.

### 봇이 `bwapi-data\read`나 `write`를 찾지 못한다

**원인**: 봇은 자기 작업 폴더에서 찾는데, 작업 폴더는 게임의 비트 수와 봇에 이름을 붙인 방식에 따라 다르다.

**조치**: x64 게임이면 `--directory <the folder that holds bwapi-data>`를 붙인다. x86 게임의 작업 폴더는 게임의 폴더다. server 로그가 경기 시작 때 그 폴더를 알려 준다. [작업 폴더](../bwapi/docs/LAUNCHER.ko.md#작업-폴더)를 본다.

### `bwapi.ini`가 쓰이지 않는다

아무것도 알리지 않는다. `bwapi.ini`가 없으면 BWAPI의 기본값이다. `[auto_menu]`는 OFF이므로 게임은 메뉴에 머물고, 대상 없이 하는 `run`은 `ai` 키를 찾지 못해 server만 넣는다.

**원인**: 파일이 `StarCraft.exe` 옆의 `bwapi-data\bwapi.ini`에 없거나, `BWAPI_CONFIG_INI`가 없는 파일을 가리킨다. launcher와 server는 같은 곳을 읽는다.

**조치**: 파일을 거기에 두거나 `BWAPI_CONFIG_INI`가 그것을 가리키게 한다. 키는 `BWAPI_CONFIG_<SECTION>__<KEY>`로도 지정할 수 있고, 이것이 파일보다 우선한다.

### `auto_menu`가 경기 전에 멈춘다

**원인**: `map`과 맞는 파일이 없거나, 게임의 만들기 화면이 뽑은 맵을 받지 않는다. `map`은 `StarCraft.exe` 옆, 그 위 폴더, `Documents\StarCraft`에서 찾는다. 게임이 나열하는 폴더 밖의 파일은 `Documents\StarCraft\Maps\BWRAPI`에 복사한다. 복사가 실패하면 DLL 로그에 `auto_menu: <file> could not be copied into the BWRAPI map folder: <reason>`으로 쓴다.

**조치**: `map` 경로(파일 이름에는 `*`와 `?`가 된다)와 DLL 로그를 확인한다. 만들기 화면이 거절한 맵은 다음 맵을 뽑는다. 거절된 맵이 50개를 넘으면 메뉴는 구동을 멈추고 게임을 그 자리에 둔다. C ABI의 로비 요청(`bwr_lobby_create`)은 대신 메시지 `no map file matches <map>` 또는 `the game's map list does not hold <map>`과 함께 `BWR_RESULT_FAILED`로 끝난다.

메뉴가 로그인 화면이나 그 새 ID 팝업에 서 있으면 DLL 로그에 `auto_menu: the game did not create the character <name>: ...`가 있다. 게임이 `character_name`의 새 이름을 받지 않은 것이다(한 예로 다른 게임이 조금 전에 같은 캐릭터를 만들었는데 이 로그인 화면은 아직 옛 캐릭터 목록을 보이는 경우). 이름은 한 번만 입력한다. **조치**: 있는 캐릭터의 이름을 쓰거나, 게임마다 자기 `character_name`을 준다.

### LAN 경기가 관전자 없이 시작하거나 frame 0에 머문다

**원인**: 관전자가 참가하기 전에 host가 시작했거나, 플레이어 슬롯이 아직 열려 있는 동안 참가한 플레이어와 다른 비트 수의 관전자가 참가했다. 게임은 경기가 시작할 때 그런 관전자를 플레이어들의 네트워크 id 밖으로 옮기는데, 비트 수가 다른 게임은 이 이동을 서로 다른 시점에 한다.

**조치**: host의 `wait_for_min_players`가 관전자를 세게 하고(플레이어 둘과 관전자 하나면 3), 플레이어 수만큼의 플레이어 슬롯이 있는 맵을 쓴다. 그러면 `observer = ON`인 관전자는 언제 시작하든 플레이어들 뒤에 스스로 참가한다. C ABI의 로비 요청에서는 관전자가 플레이어들 뒤에 참가하게 한다([`observer`](BWAPI-INI.ko.md#관전자)).

## `--game`으로 게임 켜기

launcher가 게임을 켰는데 뒤의 단계가 실패하면, 그 게임을 닫고 이유를 출력한다.

### 게임이 시작하자마자 닫힌다

시작한 지 몇 초 안에 끝나는 게임은 두 가지 원인 중 하나다.

**원인 1: `-launch`가 없다.** 바로 가기, 탐색기, 스크립트로 인자 없이 시작한 `StarCraft.exe`는 몇 초 안에 스스로 끝난다. Battle.net이 켜지 않은 게임은 `-launch`가 필요하다. **조치**: `StarCraft.exe -launch`로 시작한다. `bwrapi-launcher run --game`과 `bwr_start`는 `-launch`를 스스로 붙인다.

**원인 2: 다른 StarCraft가 돌고 있다.** 게임들은 단일 인스턴스 이벤트 하나를 나눠 쓰므로, 첫 게임 옆에서 시작한 두 번째 게임은 누가 켰든 바로 끝난다. launcher, `bwr_start`, 두 SDK는 도는 게임 옆에서 게임을 시작하기 전에 거절한다.

```
launcher error: cannot start <StarCraft.exe>: another StarCraft is already running, and a game started beside it ends at once: close that game, or start this one beside it (--multi-instance, or --process-id to attach to that game instead of --game)
```

**조치**: 메시지가 말하는 세 가지 중 하나를 한다. `bwr_start`는 이 문장의 앞부분과 함께 `BWR_OTHER_GAME`을 돌려주고, Python `start_game`은 `OtherGameError`를 일으키며 `other_instances=True`를 알려 주고, .NET `StartGame`은 `BwrStatus.OtherGame`인 `BwrException`을 던지며 `BwrStartFlags.OtherInstances`를 알려 준다. 도는 게임 옆에서 직접 켠 게임에는 이런 검사가 없으므로, 먼저 다른 게임을 닫는다. `--multi-instance`나 `BWR_START_FLAG_OTHER_INSTANCES`로 켠 게임은 여러 프로그램에서 같은 순간에 시작해도 된다. 시작은 차례대로 하고, 같은 순간에 직접 켠 게임이 그들을 끝내지는 않지만, 그 게임은 그 가운데 하나 뒤에 올라오면 스스로 끝난다.

`--multi-instance`를 이미 주었는데도 메시지가 이렇게 나온다.

```
StarCraft process <PID> exited (code <n>) before its window was up although --multi-instance let it start beside process <PID>: start this one again
```

**조치**: 게임을 다시 시작한다.

### 창이 뜨기 전에 게임이 끝난다

```
StarCraft process <PID> exited (code <n>) before its window was up: start the game by hand to see why it does not run
```

**조치**: 게임을 직접 켠다. 그래도 안 돌면 문제는 게임 설치에 있다.

### frame hook이나 server가 들어가지 않는다

```
the frame hook did not install in StarCraft process <PID> within 60 seconds: <reason>
cannot inject the server into StarCraft process <PID>: <reason>
```

**조치**: 콜론 뒤의 이유를 읽는다. `unsupported game build` 이유는 [판이 지원되지 않는 것](#게임-판이-지원되지-않는다)이고, 접근 오류는 [권한 수준이 다른 것](#access-is-denied)이다.

### 게임 자기 코드보다 먼저 DLL이 적재되지 않는다

```
bwrapi.dll did not load into game <PID> before its own code ran, so the code hooks cannot go in: <reason>
```

**원인**: `--game`은 `bwrapi.dll`을 게임 코드보다 먼저 적재한다. 이 단계가 실패하면 시작이 실패하고 launcher가 게임을 닫는다. DLL을 나중에 적재하는 것으로 대신하지 않는다.

**조치**: 콜론 뒤의 이유를 읽는다. 이미 도는 게임에는 `--process-id`로 붙을 수 있다. 다만 코드 패치(BWRAPI가 자기가 켠 게임에서 게임 자신의 코드에 하는 변경)는 없다([그것이 무엇인지](BUILDING-TOOLS.ko.md#켠-게임과-붙은-게임), [멈춰 있는 frame](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#멈춰-있는-frame)).

### 32비트 프로세스는 x64 게임을 켤 수 없다

```
this 32-bit process cannot load bwrapi.dll into the 64-bit game <PID>: start it from a 64-bit process
```

**원인**: 게임을 켜면 게임 자기 코드가 돌기 전에 `bwrapi.dll`을 그 게임에 적재하는데, 32비트 프로세스는 64비트 게임에 그것을 할 수 없다. 32비트 Python이나 32비트 프로그램이 x64 `StarCraft.exe`로 `bwr_start`나 launcher의 `--game`을 부르면 이렇게 된다. 게임은 다시 닫힌다.

**조치**: 시작을 64비트 프로세스(64비트 Python, 64비트 프로그램)에서 하거나, 대신 x86 `StarCraft.exe`를 시작한다.

### `--game`과 `--process-id`를 함께 준다

```
launcher error: --game starts a new game and --process-id attaches to a running one: use one
```

**조치**: 하나만 쓴다. `--multi-instance`도 `--game`이 필요하다.

## 게임이나 봇이 멈춘다

### 게임을 최소화하면 모든 것이 멈춘다

최소화한 게임 창은 게임을 멈춘다. 복원할 때까지 어떤 frame도 진행하지 않는다. sync 모드에서는 봇도 frame을 받지 못한다.

**조치**: 게임을 최소화하지 않는다. 숨긴 창(`ShowWindow(hwnd, SW_HIDE)`)은 계속 돈다([봇용 Python 안내, 1절](../bwapi/docs/PYTHON.ko.md#1-설치와-실행)).

### 봇과 함께 게임이 느리게 돈다

sync 모드에서는 BWAPI처럼 게임이 매 frame 봇을 기다리므로, 느린 `onFrame`이 게임을 느리게 한다.

**조치**: `onFrame`을 빠르게 하거나, 게임이 기다리지 않는 async 모드(`--mode async`)로 실행한다.

### x86 게임이 아주 긴 빠른 경기에서 끝난다

**원인**: x86 게임 자신의 경기 기록은 frame마다 커지고, 한 경기가 약 1,100만 frame을 넘으면 게임의 메모리가 바닥난다. 속도 0에 화면을 끄면 6~7분이다.

**조치**: 긴 빠른 실행에는 x64 게임을 쓰거나, 그 전에 새 경기를 시작한다. frame 수는 frame의 `game_frame`, 또는 `Broodwar.getFrameCount()`다.

### relay를 지정했는데 경기가 멈춰 있다

**원인**: 경기가 turn을 내 relay(`[relay] server`)에서 받고 있고 게임이 그것을 기다린다. relay는 경기 집합에서 아직 경기에 남은 모든 슬롯(게임이 앉힌 사람과 관전자, [경기의 슬롯](BWAPI-INI.ko.md#경기의-슬롯))이 turn을 보낼 때까지 step을 보내지 않으며, 게임이 relay에 닿지 못해도 그렇다. DLL 로그가 어느 쪽인지 알려 준다. 게임이 다시 시도하는 동안은 `relay: cannot reach ...`나 `relay: the connection ended (...); reconnecting`이고, relay가 경기를 거절하면 `relay: ...; the match waits for the relay and can only be left`다. BWRAPI에는 relay 서버가 없고, 조용한 슬롯을 언제 빠진 것으로 볼지는 내 relay가 정한다([bwapi.ini, 이탈과 재접속](BWAPI-INI.ko.md#이탈과-재접속)).

**조치**: relay를 되살리거나 경기를 떠난다. relay에 닿지 않았거나, relay가 경기를 거절했거나, 아직 그 경기의 step을 보내지 않았을 때 `leaveGame()`(`BWR_COMMAND_LEAVE` 명령)은 경기의 나머지를 로컬 turn만으로 진행하고 끝낸다. 그 밖에는 relay가 다음 step에서 떠남을 진행한다. DLL 로그에 `this game takes no code patches`가 있는 게임에는 코드 패치가 없다. BWRAPI가 켠 것이 아니라 붙은 게임이거나, 그 앞의 `code patches: not installed, <reason>` 줄이 패치를 둘 수 없었던 이유를 말한다. 그런 게임에서 `[relay]`의 turn 키는 아무것도 하지 않는다.

### 게임이 다른 PC의 LAN 방을 나열하지 않는다

**원인**: LAN 터널이 방에 들어가 있지 않다. DLL 로그에서 `tunnel:` 줄을 읽는다. `[relay] room is set but [relay] server is not`(두 키가 게임마다 모두 필요하다), `the relay refused the room`(relay가 그런 방을 모르거나 방이 가득 찼다), `cannot reach <server>`(relay가 꺼져 있다), `the Bonjour service does not answer on 127.0.0.1:5354`(게임은 함께 오는 Bonjour 서비스로 LAN 방을 찾는다. 그것이 없으면 터널이 있든 없든 하나도 나열하지 못한다)다. 게임이 방에 있는 동안 `bwr_capabilities`의 `BWR_CAP_LAN_TUNNEL`이 선다.

**조치**: 모든 게임에 `server`와 같은 `room`을 지정하고, relay를 먼저 켜고, Bonjour 서비스가 도는지 확인한다([LAN 터널](BWAPI-INI.ko.md#lan-터널)). PC 자신의 네트워크가 이미 나열하는 방은 터널이 복사하지 않는다. 한 LAN의 게임들은 터널 없이도 그 방을 본다.

### `--mode`가 무시된다

```
--mode async is ignored without --inject: the server in the game keeps the mode it was injected with
```

**조치**: 모드는 server를 넣을 때 정해진다. `bwrapi-run bot.py --inject --mode async` 또는 `bwrapi-launcher run --mode async`를 쓴다.

## 파일과 설정

### 게임 창 설정이 바뀐 채로 남는다

**원인**: `--game`으로 게임을 켠 launcher가 게임이 끝나기 전에 강제 종료되어, `Documents\StarCraft\CSettings.json`의 창 설정을 되돌리지 못했다.

**조치**:

```powershell
bwrapi-launcher restore
```

이 명령은 `The StarCraft settings are put back.`, `Nothing to restore.`, 또는 `A launcher is still running; it puts the settings back when it ends.`를 출력한다. 다음 `run --game`도 같은 일을 한다.

### server나 `bwrapi.dll`을 교체할 수 없다

**원인**: 게임은 끝날 때까지 server DLL을 적재하고 잠가 둔다.

**조치**: 게임을 닫은 뒤 파일을 교체하거나 다시 빌드한다.

## C ABI와 바인딩

### `bwrapi.native`가 DLL을 거절한다

```
<path> implements C ABI <major>.<minor> but this package is built for C ABI 1.x: use the bwrapi.dll that ships with this package version
```

**조치**: 패키지와 함께 온 `bwrapi.dll`을 적재한다(경로 없는 `native.load()`가 그렇게 한다).

.NET 바인딩은 `BwrApi.Client`에서 같은 글로 `BwrLibraryException`을 던진다. C 프로그램은 `bwr_abi_version() >> 16`을 `BWR_ABI_MAJOR`와 직접 비교한다. 한 zip의 `bwrapi.h`와 `bwrapi.dll`을 쓴다.

### x86 프로그램이 x64 게임을 읽을 수 없다

x86 프로그램이 x64 게임을 `bwr_open`하면 `BWR_UNSUPPORTED`(Python `UnsupportedError`, .NET `BwrStatus.Unsupported`)가 돌아오고 메시지는 `this 32-bit process cannot read the 64-bit game <pid>: open it from a 64-bit process (a 64-bit program, or 64-bit Python)`이다.

**조치**: 프로그램을 x64로 빌드한다. x64 프로그램은 x64 게임과 x86 게임을 모두 읽는다.

### 명령이 `BWR_NO_DLL`을 돌려준다

**원인**: 게임이 아직 게임 안 DLL을 돌리지 않거나, 내 프로그램과 다른 빌드의 DLL을 돌린다(메시지가 어느 쪽인지 말한다).

**조치**: `bwrapi-inject <PID> <zip>\x64\bwrapi.dll`(x86 게임은 `x86\`), `bwr_inject(pid, NULL, NULL)`(Python `Session.attach(pid)`, .NET `BwrSession.Attach`), 또는 어떤 launcher 명령으로든 적재한다. 전에 연 세션은 DLL이 들어오면 명령을 보낼 수 있다. 들어오면 `bwr_capabilities`에 `BWR_CAP_COMMANDS`가 보인다. 다른 빌드이면 내 프로그램의 `bwrapi.h`와 맞는 `bwrapi.dll`을 쓴다. Python에서 예외는 `NoInGameDllError`다.

### 명령이 `OK`로 끝났는데 아무 일도 없다

**원인**: 명령의 `BWR_RESULT_OK`는 게임 자신의 함수가 실행되었다는 뜻이다. 게임은 일부 order를 말없이 거절한다. 명령할 유닛이 적 유닛인 경우, 미네랄이 모자라거나 자리가 없는 건설이 그렇다.

**조치**: 효과는 결과가 아니라 다음 frame의 값에서 확인한다(명령을 실행한 frame 경계 뒤의 `bwr_acquire`).

### 그린 것이 보이지 않거나, 숨긴 부분이 여전히 클릭을 받는다

**원인**: 그리기 호출에는 게임 안 DLL이 게임에 있어야 한다(`BWR_CAP_SCREEN`. 없으면 위와 같이 `BWR_NO_DLL`). 그러고도 다음 중 하나다.

- 준비되지 않았거나 실패한 image의 sprite는 아무것도 그리지 않는다(어느 쪽인지는 `bwr_image_state`가 말한다).
- 세션이 `bwr_font_set`으로 `font`를 지정하지 않은 글자 shape는 아무것도 그리지 않는다. 설치되지 않은 글꼴 family, 게임 자료에 없는 파일, 게임이 적재하지 않은 게임 글꼴은 `bwr_font_set`을 `BWR_FAILED`로 실패시킨다(어느 쪽인지는 메시지가 말한다).
- `BWR_CAP_COMPOSER`가 0이면 둥글거나 흐리거나 부드러운 shape는 평범한 사각형으로 그린다.
- `Viewport.render_width`는 게임이 화면을 한 번 그리기 전까지 모름이므로, 그때까지 게임 자신의 글꼴의 `BWR_RESOLUTION_RENDER` 측정은 `BWR_FAILED`로 실패한다.
- `bwr_draw`가 받지 않는 값이 하나라도 든 목록은 통째로 `BWR_INVALID`로 거절된다. 메시지가 shape와 열을 알려 준다.
- 숨긴 미니맵이나 콘솔은 `bwr_world_height`가 그 뒤에 월드를 그리지 않으면 자리가 검게 남고, 숨긴 컨트롤은 게임 자신의 것처럼 그 자리의 클릭을 여전히 받는다.

**조치**: 호출마다 상태와 메시지를 읽고, 먼저 `bwr_capabilities`에 묻고, `bwr_image_state`가 준비됨이라고 할 때까지 기다린다. 한 자리의 클릭을 가져가려면 그 위에 사각형으로 `bwr_input_capture`한다.

### 유닛 위의 shape가 보이지 않거나 `bwr_target_read`가 실패한다

**원인**: `target`이 있는 shape와 `bwr_target_read`에는 `BWR_CAP_SCREEN_PARTS`가 필요하다(없으면 `BWR_UNSUPPORTED`). 그러고도 다음 중 하나다.

- 보이지 않는 target 위의 shape는 그리지 않는다. 죽었거나, 실려 있거나, 플레이어의 시야 밖인 유닛, 열리지 않은 콘솔 부분이나 메뉴 화면이 그렇다.
- 화면 밖 유닛 위의 shape는 `BWR_TARGET_EDGE_KEEP`이나 `BWR_TARGET_EDGE_TURN`일 때만 그린다.
- `BWR_LAYER_UNDER_UNIT`이나 `OVER_UNIT`의 shape는 유닛의 그림을 찾을 때까지 기다린다. 월드 레이어(`TERRAIN`, `SPRITES`, `UNDER_UNIT`, `OVER_UNIT`)의 shape는 fog of war 아래에 있다.
- `bwr_target_read`는 watch를 시작한 뒤 게임이 다음 화면을 그릴 때까지 `BWR_FAILED`로 실패한다.
- 유리 shape(`backdrop_blur`)는 `BWR_CAP_COMPOSER`가 없을 때, 월드 레이어에서, 게임이 화면을 그리지 않는 동안(최소화한 창) 색만 그린다.

**조치**: 먼저 `bwr_capabilities`에 묻고, shape에 의도한 레이어를 주고, 다음 화면 갱신 뒤(`bwr_render_wait`) `bwr_target_read`를 다시 부른다.

### `bwr_sound_rule`이나 `GAME_SOUND` 사건이 `BWR_UNSUPPORTED`다

**원인**: 이것들에는 `BWR_CAP_GAME_SOUNDS`가 필요하고, 이는 BWRAPI가 켠 게임(`bwr_start`, `bwrapi-launcher run --game`)에서만 선다. 프로그램이 나중에 붙은 게임에서는 0이다([FAQ](FAQ.ko.md#붙은-게임에서-게임-소리-규칙이-왜-bwr_unsupported로-실패하는가)).

**조치**: `bwr_start`로 게임을 켠다. 내 소리와 다른 사건은 붙은 게임에서도 된다.

### 호출이 실패하는데 다음에 무엇을 해야 할지 모르겠다

모든 상태가 다음에 할 일을 말해 주고, `bwr_last_error`에 문장이 있다([Status codes](C-ABI.md#status-codes)).

| 상태(Python 예외, .NET `BwrStatus`) | 할 일 |
|---|---|
| `BWR_NOT_IN_GAME` | 경기를 기다린다 |
| `BWR_TIMEOUT`, `BWR_BUSY` | 다시 부른다 |
| `BWR_GONE`(`GameExitedError`, `Gone`) | 멈춘다. 게임이 끝났거나 그 id의 프로세스가 없다. 재시도 loop를 끝내는 것은 이것뿐이다 |
| `BWR_FAILED`(`CallFailedError`, `Failed`) | 메시지를 읽는다. 시스템 오류, 아직 없는 창이나 패널, 닫힌 메뉴 화면 등이다. 그것이 바뀌면 될 수 있다 |
| `BWR_INVALID` | 호출을 고친다 |
| `BWR_UNSUPPORTED`(`UnsupportedError`, `Unsupported`) | 다른 방법을 쓴다. 다시 불러도 바뀌지 않는다(예를 들어 `bwr_open`으로 연 세션의 콜백이나 채팅 캡처) |
| `BWR_UNSUPPORTED_BUILD`, `BWR_INSTALL_FAILED` | 게임 판에 레이아웃이 없거나 frame hook이 설치되지 않았다. 메시지가 어느 쪽인지와 이유를 말한다 |
| `BWR_NO_DLL`(`NoInGameDllError`, `NoDll`) | 게임 안 DLL을 기다리거나 적재한다(위) |
| `BWR_OTHER_GAME`(`OtherGameError`, `OtherGame`) | `bwr_start`가 다른 StarCraft가 돌고 있는 것을 보고 아무것도 시작하지 않았다. 그것을 닫거나 `BWR_START_FLAG_OTHER_INSTANCES`를 지정한다 |

`BWR_RESULT_OK`가 아닌 채로 끝난 명령이나 요청의 이유는 `bwr_result_message`(Python `outcome.message`, .NET `BwrOutcome.Message`)에 있다. 로비 요청이면 게임이 띄운 글(게임 언어)이거나, `no map file matches <map>` 같은 BWRAPI 자신의 문장이다.

### 그 밖의 문제

[이슈 신고와 기여](../README.ko.md#문제-신고와-기여)에 적힌 정보와 함께 이슈를 연다.
