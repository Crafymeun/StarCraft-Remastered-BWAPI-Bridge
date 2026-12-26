# BWAPI 4.4 호환성

[English](BWAPI-COMPATIBILITY.md)

BWRAPI에서는 게임 안 BWAPI server(`bwrapi_bwapi.dll`)가 frame마다 공식 BWAPI 4.4 `GameData`를 채우고, 봇은 공식 공유 메모리·파이프 프로토콜(`Local\bwapi_shared_memory_*`, `\\.\pipe\bwapi_pipe_<pid>`, client 버전 10003)로 붙는다. 그래서 BWAPI 4.4로 빌드한 AIModule DLL과 client 프로그램은 다시 빌드할 필요가 없다. Chaoslauncher 대신 launcher가 이들을 시작한다([옮겨 오기](PORTING.ko.md)). 이 문서는 BWAPI 4.4와 같은 것과 다른 것을 적는다.

대상: StarCraft: Remastered 1.23.10, x64 게임과 x86 게임. 아래는 두 가지 예외를 빼면 두 비트 수에서 모두 같다.

- AIModule DLL이 도는 곳: x86 게임은 DLL을 직접 적재하고, x64 게임은 x86 loader에서 돌린다([봇이 도는 곳](LAUNCHER.ko.md#봇이-도는-곳)).
- 게임에 [코드 패치](../../docs/ARCHITECTURE.ko.md#코드-패치)가 있는지: 어느 비트 수의 게임이든 BWRAPI가 켠 경우에만 코드 패치를 갖는다. 경기의 turn을 나르는 [`[relay]`](../../docs/BWAPI-INI.ko.md#relay) 키는 코드 패치가 필요하다.

목차: [BWAPI 4.4와 같지 않은 것](#bwapi-44와-같지-않은-것) · [BWAPI 4.4처럼 동작하는 것](#bwapi-44처럼-동작하는-것) · [차이의 자세한 내용](#차이의-자세한-내용) · [bwapi.ini](#bwapiini) · [게임 여러 개](../../docs/BWAPI-INI.ko.md#게임-여러-개)

## BWAPI 4.4와 같지 않은 것

모든 차이와 그 자세한 내용으로 가는 링크다. **이유** 열은 차이가 어디서 오는지 말한다. BWRAPI에 기대기 전에 사용자가 알아야 할 한계는 [알려진 한계](../README.ko.md#알려진-한계)에도 모아 두었다.

- **Game**: 게임이나 Windows가 공식 동작을 허용하지 않는다.
- **No patches**: `bwrapi.dll`이 들어왔을 때 게임이 이미 돌고 있어서(게임이 자기 이미지를 다시 매핑했으므로 코드 패치를 둘 곳이 없다) 또는 패치 지점을 둘 수 없어서 게임에 코드 패치가 없다([Architecture, 코드 패치](../../docs/ARCHITECTURE.ko.md#코드-패치)).
- **Design**: BWRAPI가 일부러 다르게 한다.
- **Undefined**: 공식 동작이 정해져 있지 않다(메모리 주소를 따르거나 배열 밖에 쓴다). 그래서 따라 할 하나의 동작이 없다.
- **Extension**: BWAPI에 없는 것을 BWRAPI가 더한다.

| 영역 | BWRAPI | BWAPI 4.4 | 이유 | 자세히 |
|---|---|---|---|---|
| x64 게임의 AIModule DLL | 별도 프로세스인 x86 loader에서 돌며 loader의 작업 폴더를 쓴다. 실패한 DLL에는 BWAPI처럼 더미 모듈이 붙는다. | 게임 프로세스에 적재된다. 실패한 DLL에는 더미 모듈이 붙는다. | Game: 64비트 프로세스는 32비트 DLL을 적재할 수 없다 | [x64 게임](#x64-게임의-aimodule-dll) |
| frame이 멈춰 있는 동안의 `onFrame` | 메뉴에서, 그리고 플레이어의 turn을 250 ms 이상 기다리는 경기에서는 10 ms마다. 코드 패치가 없는 게임의 일시 정지된 경기, 일시 정지된 리플레이, 끝난 리플레이에서는 게임 속도의 frame 시간마다 한 번 | 게임 loop를 한 번 지날 때마다 | No patches: 코드 패치가 있는 게임만 경기 loop의 모든 step에서 지나간다 | [멈춰 있는 frame](#멈춰-있는-frame) |
| 일찍 떠난 뒤의 `onEnd`(코드 패치 없는 게임) | 게임이 경기를 떠난 뒤 한 번. 메뉴가 뜨기 전일 수 있다 | leave 호출 안에서 | No patches: 코드 패치가 있는 게임만 leave 호출 앞에서 지나간다 | [일찍 경기를 떠나기](#일찍-경기를-떠나기) |
| 지도 아래쪽으로의 `setScreenPosition` | 게임이 스크롤하는 데까지 간다: 지도 높이에서 콘솔 위쪽 게임 화면 부분을 뺀 값 | 지도 높이에서 화면 높이를 빼고 108을 뺀 값 | Game: 게임은 자기 한계 안에서만 화면을 옮긴다 | [게임 명령](#게임-명령) |
| 핵 목표 | `CastNuclearStrike`의 목표도 센다 | `NukePaint`의 목표 | Game: `NukePaint`를 건너뛴다 | [핵 목표](#핵-목표) |
| 관계가 가리키지만 본 적 없는 유닛 | `UnitData` 항목이 접근 불가 기본값이다(`exists=false`, 종류 `Unknown`, 위치 `Positions::Unknown`, 중립 플레이어) | 항목을 쓰지 않는다: 0이거나 이전 경기의 유닛이 남긴 값 | Design: 공식 값은 메모리에 있던 것이 무엇이든 그것이다 | [유닛](#유닛unitupdatecpp) |
| 넓은 화면에 그리기 | 버퍼가 게임 화면만큼 넓다 | 640×480 | Game: 화면이 더 넓다 | [그리기](#넓은-화면과-u00ff-위의-글자) |
| U+00FF 위의 글자 | 게임의 TrueType 글꼴로 그린다 | 비트맵 글꼴로 바이트 단위로 그린다 | Design | [그리기](#넓은-화면과-u00ff-위의-글자) |
| `bwrapi.dll`이 진행 중인 경기에 적재됐을 때의 `getStaticNeutralUnits()`, `getStaticMinerals()`, `getStaticGeysers()`, 그 유닛의 `getInitial*`, 모듈의 유닛 ID | DLL이 처음 돈 frame의 중립 유닛과 그때의 값. 그 frame의 유닛이 먼저 번호를 받는다 | frame 0의 것 | Game: DLL이 적재될 때 frame 0은 이미 없다(frame 0부터 도는 DLL은 나중에 붙는 모듈을 위해 그것을 보관한다) | [첫 frame](#가시성과-bullet) |
| 진행 중인 경기에 합류 | server를 진행 중인 경기에 넣을 수 있다. 경기를 가진 모듈이 없으면(AI 모듈도 TournamentModule도 없으면) client가 경기 중에 연결할 수 있다 | `BWAPI.dll`은 게임이 시작할 때부터 게임 안에 있다. 더미 모듈이 그런 경기를 가지며 client는 경기가 끝나길 기다린다 | Extension | [x86 게임 안의 모듈](#x86-게임-안의-모듈), [첫 frame](#가시성과-bullet) |
| 한 단계 안의 유닛 사건 순서 | 살아 있는 유닛은 게임의 유닛 표 순서, 이번 frame에 사라진 유닛은 ID순 | 포인터 집합의 순서로, 실행마다 다르다 | Design: 고정된 순서 | [사건](#사건) |
| 동맹 채팅(`sendTextEx(true)`) | 관전자의 client도 동맹 줄을 받는다 | 동맹 플레이어만 받는다 | Game: 동맹 채널을 누가 받을지는 게임이 정한다 | [사건](#사건) |
| 뒤 단계의 지연 보정 | 게임이 명령을 받는 frame을 지난 단계는 버퍼를 한 frame 일찍 떠난다 | 한 frame 더 남는다 | Game: frame은 게임 step 전체가 끝난 뒤의 상태를 보여 준다 | [지연 보정](#지연-보정) |
| 꽉 찬 훈련 대기열의 지연 보정 | 다섯 슬롯 밖에 쓰게 될 단계는 아무것도 바꾸지 않는다 | `CommandTemp`가 그 밖에 쓴다 | Undefined: 배열 밖에 쓴 값은 컴파일러가 다음 필드를 둔 곳에 들어간다 | [지연 보정](#지연-보정) |
| client의 force ID | 팀 4는 0, 팀 1~3은 1~3, 중립 force는 4 | 포인터 집합의 순서로, 실행마다 바뀔 수 있다 | Undefined: 순서가 팀들의 주소를 따른다 | [플레이어 값](#플레이어-값-모듈과-client) |
| 모듈 DLL 적재 | 모듈이 필요로 하는 DLL을 평범한 `LoadLibrary` 검색이 찾지 못하면 모듈을 자기 폴더부터 다시 적재한다 | 평범한 `LoadLibrary` 검색뿐 | Extension | [x64 게임의 AIModule DLL](#x64-게임의-aimodule-dll), [`[ai]`](#ai) |
| 비동기 모드 | 게임이 봇을 기다리지 않고 돌 수 있다 | server가 늘 기다린다 | Extension | [비동기 모드](#비동기-모드) |
| `[starcraft] screenshots` | 무시한다 | 스크린샷 형식을 정한다 | Game: 스크린샷은 늘 PNG다 | [bwapi.ini](#다른-section의-키) |
| 그 밖의 `bwapi.ini` 키 | 적힌 차이대로 동작한다 | BWAPI 문서대로 | 섞임 | [bwapi.ini](#bwapiini)에서 **differs**로 표시한 행 |
| 플랫폼 | Windows뿐. StarCraft: Remastered 1.23.10, x64와 x86 | Brood War 1.16.1 | Game | [어디서 무엇이 되나](../README.ko.md#어디서-무엇이-되나) |

## BWAPI 4.4처럼 동작하는 것

### 실행 방법

- **봇**: AIModule DLL과 TournamentModule, BWAPIClient 프로그램, Python client(`bwrapi_bwapi`). 실행 중인 게임에 붙는다.
- **버전 검사**: client 버전(10003)이 유일한 버전 검사다. BWAPI 4.4처럼 AI 모듈의 revision도 빌드 종류도 검사하지 않는다.
- **두 비트 수 모두**: x64 server와 x86 server는 `GameData`와 `GameTable` 배치가 같고, 시험이 두 빌드에서 확인한다. 그래서 x86 loader, BWAPIClient 프로그램, Python client가 그대로 붙는다.
- **주입**: launcher가 게임의 비트 수를 보고 그 비트 수의 server를 넣는다. launcher가 `--game`으로 켠 게임은 시작할 때 그 비트 수의 `bwrapi.dll`을 받는다.

#### x86 게임 안의 모듈

경기의 첫 frame에서 server는 `GameImpl::initializeTournamentModule`이 하는 일, 그리고 client가 붙지 않았으면 `initializeAIModule`이 하는 일을 한다.

- `[ai] tournament` DLL을 적재하고(client가 붙어 있어도), client가 없으면 `[ai] ai` DLL도 게임 프로세스에 적재해서 `gameInit(Game*)`, `newTournamentAI()`, `newTournamentModule()`, `newAIModule()`을 부른다.
- 모든 callback을 게임 스레드에서 실행한다. 메뉴, 일시 정지, 경기 끝에서도 그렇고, frame마다 파이프를 왕복하지 않는다.
- TournamentModule이 판단할 수 있는 모듈의 호출(`pauseGame`, `resumeGame`, `leaveGame`, `setLocalSpeed`, `setLatCom`, `setMap`, `setCommandOptimizationLevel`, `printf`, `sendText`, `enableFlag` 등)은 `BWAPI.dll`처럼 모듈이 호출할 때 TournamentModule에 묻고, 거부된 호출은 아무것도 바꾸지 않는다. client의 명령은 server가 그 update를 받을 때 묻는다([아래](#client-옆의-tournamentmodule)). loader가 돌리는 모듈도 같다.
- `BWAPI.dll`처럼 모듈의 글자 크기는 경기의 모든 frame의 사건이 끝난 뒤 `Default`로 돌아간다.
- `BWAPI.dll`처럼 모듈의 호출은 모듈이 한 순서대로 게임에 닿는다. 유닛 명령 둘 사이의 `pauseGame`, `sendText`, `setAlliance` 같은 게임 호출은 그 둘 사이에 들어가고, `setCommandOptimizationLevel`은 같은 callback 안에서 그 앞의 명령이 아니라 그 뒤에 준 유닛 명령에 적용된다. client의 게임 명령은 모두 유닛 명령 앞에 가며, 공식 server가 그렇게 실행한다.
- 모듈에서 `allies()`, `enemies()`, `observers()`는 떠난 frame에도 그 플레이어를 담고 있다. `BWAPI.dll`이 플레이어가 떠났는지 읽기 전에 플레이어를 정렬하기 때문이다.
- `BWAPI.dll`처럼 모듈의 `observers()`는 게임의 플레이어 표 12개 슬롯 전부에서 정렬된다. 중립 플레이어 옆에 `getPlayers()` 밖의 슬롯마다 플레이어 하나가 들어 있다: 1대1 경기에서는 아홉 명이다.
  - 그런 플레이어의 `getID()`는 -1이므로 `getPlayer`가 그를 주지 않는다. 그는 관전자이고 중립이 아니며, 누구의 동맹도 적도 아니고, 유닛이 없다.
  - `BWAPI.dll`처럼 게임이 그 슬롯에 두는 값을 읽으며 숨기는 것이 없다: 이름, 종족, 종류, 팀(슬롯 0~7의 팀은 force이고 그 위는 없음), 색, 시작 위치, 승패 상태, 자원, supply, 점수, 업그레이드, 기술, 생산할 수 있는 유닛, 죽은 수와 죽인 수. `setAlliance`와 `setVision`이 그 슬롯에 닿는다.
  - 게임의 플레이어 표가 플레이어 id에 연결하지 않은 슬롯은 BWAPI의 기본값을 갖는다.
  - client의 `observers()`는 공식 client처럼 `getPlayers()`의 플레이어만 담는다.
- `BWAPI.dll`처럼 모듈의 중립 플레이어는 `getID()`가 -1이다. `BWAPI.dll`이 플레이할 수 있는 슬롯에만 번호를 매기기 때문이다. 그래도 `getPlayers()`에 들어 있고, `getPlayer`가 GameData에 있는 그 ID로 그를 주고, 그 유닛의 `getPlayer()`가 그이고, 그에 대한 `isAlly`와 `isEnemy`는 false이고, `setAlliance`와 `setVision`이 그 슬롯에 닿는다. `Unit::isVisible(neutral)`은 `BWAPI.dll`처럼 유닛의 가시성 표의 시작을 넘어서 읽는다. client의 중립 플레이어는 자기 ID를 유지한다.
- 모듈에서 `getPlayer(id)`는 `getPlayers()` 밖의 ID에 대해, `getUnit(id)`는 경기에서 server가 준 적 없는 ID에 대해 null이다. 공식 server의 표가 그렇기 때문이다. client의 `getPlayer`와 `getUnit`은 공식 client처럼 12와 10000 미만의 모든 ID에 객체를 준다. `getRegion(id)`는 둘 다 경기의 지역 밖에서 null이다.
- `Game::issueCommand(Unitset)`와 `Unitset` 명령은 `BWAPI.dll`처럼 간다. 묶음으로 명령을 받을 수 없는 유닛(`canIssueCommandGrouped`)은 그 명령을 곧바로 혼자 받는다. 나머지는 optimizer를 지난 뒤 호출 후에 12개씩 선택되고, 각 묶음은 첫 유닛의 명령을 받는다. 남은 묶음이 없으면 호출은 `false`이고, optimizer가 모든 유닛을 가져간 경우도 그렇다.
- 모듈의 유닛 명령은 그것을 실행하는 유닛의 마지막 명령(`getLastCommand`, `getLastCommandFrame`)이다. Hatchery의 `Train`이나 `Morph`는 Hatchery가 아니라 그 larva의 것이고, Archon이나 Dark Archon 합체는 두 유닛 모두의 것이다.
- 모듈에서 게임 화면 버퍼의 한쪽 가장자리를 온전히 벗어난 `draw*` 도형(글자 제외. Map 도형은 버퍼가 보여 주는 지도 부분 기준이며 확대하면 줄어든다), 또는 지도의 지도 좌표에 놓인 도형은 `BWAPI.dll`처럼 그릴 때 버려진다. 판단에 쓰는 화면과 마우스 위치는 그 순간 게임의 것이므로 그 앞의 `setScreenPosition`이 반영된다. `getRemainingLatencyTime()`은 물을 때 게임이 마지막으로 보낸 turn부터 센다.
- 모듈에서 `getRegionAt`은 `GameData`가 담는 5000개 항목을 넘어 게임의 쪼갠 타일 표 전체를 읽고, `UserInput` 없는 `getSelectedUnits`는 `Access_Denied`와 함께 비어 있다.
- 경기가 시작할 때 게임은 BWAPI의 줄을 보여 준다: client면 `BWAPI: Connected to AI Client process`, 모듈이면 `Loaded the AI Module: <dll>`, 그다음 채팅 줄 `BWAPI 4.4.0.<revision> RELEASE is now live using "<module>".`(`<Client Connection>`, DLL 파일 이름 또는 `<Nothing>`). TournamentModule이 있으면 내지 않는다. x64 게임에서는 loader가 자기 모듈의 줄을 낸다. server 로그에는 경기 시작에 `[bwapi44] working folder <folder>`가 있다.
- 모듈이 시작하지 않으면 더미 모듈이 `CompleteMapInformation`과 `UserInput`을 켠 채 돌고, 게임이 `ERROR: Failed to load the AI Module "<dll>".` 또는 `ERROR: Failed to find the <exports> function in <dll>`과 Windows가 준 이유 한 줄을 보여 준다. export가 없는 TournamentModule은 `ERROR: Failed to find the ... function in tournament module.`을 준다.
- 모듈은 경기를 떠날 때 버려지고 다음 경기를 위해 다시 적재된다.
- 경기가 시작할 때 붙어 있는 client가 대신 경기를 받고, AI 모듈은 적재되지 않는다. 모듈이 경기를 가지는 동안 client는 그 끝을 기다린다.
- AI 모듈이 시작하지 않으면 더미 모듈이 경기를 가진다. TournamentModule이 있으면 더미 모듈 옆에서 돌고 client는 BWAPI처럼 경기 끝을 기다린다. 없으면 경기는 아무것도 없이 계속되고 client는 나중에 붙을 수 있다(확장).

#### client 옆의 TournamentModule

client가 붙어 있으면 모든 frame이 BWAPI의 `Server::update`가 실행하는 대로 돈다.

- 플레이어가 친 명령과 server 자신의 줄은 `parseText`와 모듈 시작의 `Broodwar` 호출처럼 먼저 `onAction`을 지난다. `/speed`는 묻지 않고 속도를 정하고(`setLocalSpeedDirect`), 그 메시지는 `Printf`로 묻는다.
- TournamentModule의 AI는 frame의 모든 사건을 client보다 먼저 tournament 호출로 받는다. 그것이 게임에 요청하는 것은 판단하지 않는다. 그 그리기는 frame의 도형 맨 앞에 간다.
- client가 frame을 가져간다. TournamentModule 자신의 지연 보정은 client가 받는 `GameData`에 없다. client는 `BWAPI.dll`에서처럼 자기 명령을 다음 frame부터 본다.
- client가 요청한 것은 `Server::processCommands`의 `Broodwar` 호출처럼 `onAction`을 지난다. `SendText`는 78바이트로 자르고, `SetMap`은 열리는 파일에 대해서만(게임의 작업 폴더 기준 상대 이름), `setGUI`는 `SetFrameSkip`도 묻고, 게임 밖으로는 latency·GUI·지도 호출만 나간다. 그다음 TournamentModule의 interface 사건이 돈다.
- frame의 사건 뒤에 server는 `GameImpl::update`처럼 경기의 모든 frame에서 `Default`에 대한 `setTextSize`를 TournamentModule에 묻고, GUI가 켜져 있으면 그려지는 `/grid`와 `/fps`마다 `Small`을 묻고 다시 `Default`를 한 번 더 묻는다.
- TournamentModule은 도는 동안 모듈이 읽는 플레이어 값을 읽고([표](#플레이어-값-모듈과-client)), client는 자기 값을 유지한다.
- `getLastEventTime()`은 client의 마지막 왕복이다. 더미 모듈 옆에서는 0이다.
- client가 떠나면 더미 모듈이 TournamentModule과 함께 계속하고, BWAPI처럼 경기가 끝날 때까지 어떤 client도 붙지 않는다.
- `/nogui`는 BWAPI처럼 TournamentModule이 `SetGUI`를 판단한 뒤의 GUI 상태를 출력한다: GUI가 켜져 있으면 `GUI: enabled`, 꺼져 있으면 아무것도 출력하지 않는다.
- 작업 폴더는 게임의 폴더다: launcher가 켠 게임은 실행 파일의 폴더다. Battle.net이 켠 게임은 Battle.net이 준 폴더를 유지하므로 `bwapi-data\read`와 `write`는 거기서 찾는다. server 로그가 경기 시작에 그 폴더를 적는다.
- 봇은 다른 BWAPI 4.4 봇처럼 빌드하며 빌드할 때 쓴 Visual C++ 런타임이 필요하다. server 자신은 정적 런타임을 쓰므로 게임에는 필요 없다.
- 봇이 던진 C++ 예외는 BWAPI에서처럼 게임을 끝낸다.

### frame, 동기, 비동기

- **frame**: 게임의 모든 frame이 `onFrame`에 한 번씩, 게임 스레드에서 순서대로 닿는다. 어떤 게임 속도와 frame skip에서도 그렇다. 봇이 도는 동안 게임이 기다린다.
- `setLocalSpeed(0)`은 게임을 loop가 step할 수 있는 한 빠르게 돌린다. `setFrameSkip(n)`은 화면 update 한 번이 제때보다 뒤처진 frame을 최대 `n`개 step하게 한다. 게임 자체의 규칙이다.
- **동기**: BWAPI처럼 게임이 frame마다 봇을 기다린다.
- **비동기**(확장, [아래](#비동기-모드)): 게임이 기다리지 않는다. 봇이 응답한 뒤 그 명령은 그다음 첫 frame에 실행되고, 그 frame이 봇에 넘어가므로 봇은 빈틈이 있는 frame을 받는다.
- 모드는 client가 연결할 때 연결마다 고른다.

### 사건

`onStart`, `onEnd`, `onFrame`, `onUnitCreate`, `onUnitDestroy`, `onUnitMorph`, `onUnitRenegade`, `onUnitComplete`, `onUnitDiscover`, `onUnitEvade`, `onUnitShow`, `onUnitHide`, `onPlayerLeft`, `onNukeDetect`, `onSendText`, `onReceiveText`, `onSaveGame`이 일어난다.

**유닛 사건의 순서.** frame의 단계는 공식 `GameUnits`의 단계다.

1. 아직 살아 있는 유닛: `UnitCreate`, `UnitComplete`, `UnitDiscover`, 그다음 `UnitShow` 또는 `UnitHide`. 접근할 수 없게 된 유닛은 `UnitHide`(보이고 있었다면)와 `UnitEvade`를 받는다.
2. 이번 frame에 사라진 유닛: `UnitHide`(보이고 있었다면), `UnitEvade`, `UnitDestroy`.
3. `NukeDetect`.
4. `UnitMorph`와 `UnitRenegade`.

한 단계 안에서 공식 server는 포인터 집합의 순서로 유닛을 지나는데, 이 순서는 실행마다 다르다. BWRAPI는 살아 있는 유닛은 게임의 유닛 표 순서로, 이번 frame에 사라진 유닛은 ID순으로 지난다.

**`onSendText`**: 로컬 플레이어가 채팅 상자에 친 줄은 전송되지 않는다. [채팅 명령](#채팅-명령)이 아닌 줄은 봇에 가고, 채팅 상자는 Escape를 누른 것처럼 닫힌다.

**`onEnd`**:

- 로컬 플레이어가 승리하거나 패배한 frame에 일어나며, 공식처럼 그 frame의 승패 상태와 그 앞 frame의 유닛을 가진다. 로컬 플레이어가 없으면 플레이할 수 있는 슬롯 여덟 개가 각각 이기거나 지거나 떠났을 때 온다. 빈 슬롯도 포함하며 공식 리플레이도 그렇다. BWAPI 4.4가 모르는 관전자도 로컬 플레이어가 없으므로 같은 규칙을 따른다. 빈 슬롯은 결코 그렇게 되지 않으므로, 플레이어가 여덟 명 미만인 리플레이나 관전한 경기는 떠날 때에만 `onEnd(false)`로 끝난다.
- 경기는 그 뒤 더는 callback을 받지 않는다. `onEnd`에서 쓴 명령은 실행된다. `restartGame`과 `setMap`도 그렇다.
- 결과가 끝내지 않은 경기를 게임이 떠나면 `onEnd(false)`가 따르고 `setMap`만 실행된다. frame 수는 마지막 `onFrame`보다 하나 많다(게임이 일시 정지 중이면 같다).
- 뒤로 건너뛰는 리플레이(`SEEK_REPLAY` 명령이나 게임 자체의 타임라인)는 게임이 새로 만든다. 그래서 이렇게 끝나고, server는 frame 0에서 새 경기를 시작하며 게임은 그것을 보내진 frame까지 재생한다.
- 메뉴에서는 client의 update마다 `MenuFrame`이 다시 일어난다.

**`onReceiveText`**:

- 받은 채팅은 그 플레이어의 줄로 전달된다. 게임이 리플레이 녹화 버퍼에 기록하는 채팅 명령에서 보낸 플레이어의 번호와 함께 가져온다.
- 공식처럼 `UserInput` flag가 켜져 있을 때만 오고, 네트워크가 줄을 받지 않는 리플레이에서는 오지 않는다(C ABI의 `bwr_chat_capture`는 여전히 준다).
- `sendTextEx(true)`는 플레이어의 동맹 채팅처럼 줄을 게임의 동맹 채널로 보내고, 누가 받을지는 게임이 정한다: 동맹과 관전자 슬롯이다. 관전자 슬롯은 공식 `players()` 항목이 아니므로, 공식 server가 동맹 플레이어에게만 보내는 동맹 줄을 관전자의 client가 받는다.
- 경기 중에 시작한 server는 그 경기에서 앞서 받은 줄을 첫 frame들에 순서대로 전달한다(frame당 최대 500개).

**`onSaveGame`**: 로컬 플레이어가 게임의 저장 창(덮어쓰기 확인 포함)으로 저장하거나, 프로그램이 저장 창처럼 이름을 보내는 `bwr_game_save`로 저장하면 그 저장 이름과 함께 다음 frame에(일시 정지 중에는 다음 일시 정지 회차에) 그 frame의 다른 사건보다 먼저 온다. 공식처럼 저장한 플레이어에게만 닿고, 네트워크 게임의 다른 플레이어에게는 가지 않는다.

### 명령

#### 명령 검사

공식처럼 server는 받은 모든 유닛 명령을 client에 넘기는 frame에서 client 자신의 쓰기 앞에, 같은 update에서 그 앞 명령들의 지연 보정을 적용한 상태로 공식 `canIssueCommand`로 다시 검사한다. 실패한 명령은 실행하지 않고 BWAPI server 로그([위치](LAUNCHER.ko.md#실행-확인과-결과-읽기))에 `[command] status=not_executed reason=canIssueCommand`로 남긴다.

BWAPI처럼 봇은 결과를 돌려받지 않는다. `true`는 명령이 넘겨졌다는 뜻이고, 효과는 이후 frame에 나타난다.

#### 유닛 명령

BWAPI의 `UnitCommandType`은 모두 게임 명령으로 실행된다: attack, move, stop, build, train, research, upgrade, gather, repair, load, unload, morph, burrow, cloak, siege, lift 등.

공식처럼 Hatchery, Lair, Hive에 보낸 larva 종류의 `Train`이나 `Morph`는 그것을 받을 수 있는 larva 하나에 간다.

#### 게임 명령

`pauseGame`, `resumeGame`, `leaveGame`, `restartGame`, `setLocalSpeed`, `setFrameSkip`, `printf`, `sendText`, `setScreenPosition`, `setAlliance`, `setVision`, `pingMinimap`, `setRevealAll`, `setMap`이 동작한다.

- 게임이 일시 정지된 동안에도 명령을 받으므로 봇이 일시 정지 안에서 `resumeGame`을 할 수 있다.
- 리플레이에서 `pauseGame`과 `resumeGame`은 리플레이 자신의 멈춤도 걸고 푼다. 그래서 리플레이가 일시 정지 버튼으로, `pauseGame`으로, 또는 끝에 닿아서 멈췄든 `isPaused`가 그것을 따른다. 끝난 리플레이의 `resumeGame`은 일시 정지 버튼처럼 첫 frame부터 다시 시작한다.
- `setScreenPosition`은 위치를 0과 게임 자신의 한계 안으로 잡고 8의 배수로 내린다. `y`에 대한 게임의 한계는 지도 높이에서 콘솔 위쪽 게임 화면 부분을 뺀 값이며, 공식의 화면 높이 빼기 108과 다르다. 모듈에서 `getScreenPosition()`은 `BWAPI.dll`처럼 그 위치를 곧바로 주고, client는 다음 frame에 받는다.
- `leaveGame`은 게임 자신의 나가기와 같은 식으로 경기를 끝낸다. 싱글 플레이와 리플레이에서는 종료 코드 4 다음에 게임의 leave 화면 호출. 네트워크 게임에서는 종료 코드 7(플레이어가 이겼다) 또는 8이며 점수 화면으로 간다. 리플레이는 저장된다. 같은 frame의 다른 명령 뒤에 실행되며, 그 경기에서 그 뒤의 명령은 실행되지 않는다.
- 한 frame의 `setAlliance` 호출 여러 개: 공식처럼 마지막 호출의 변경만 적용된다. 각 packet이 그 순간 게임의 동맹 상태에서 만들어지기 때문이다.
- `setAlliance`는 경기에서만, `setRevealAll`은 리플레이에서만 실행된다. `setVision`은 경기에서는 시야를 공유하고 리플레이에서는 그 플레이어의 시야를 보여 준다.
- `sendText`는 공식 버퍼 80이 자르는 대로 78바이트로 잘리고, client의 `printf`는 공식 client 라이브러리의 버퍼 256이 자르는 대로 254바이트로 잘린다(글자 경계에서). AIModule의 `printf`는 `BWAPI.dll`의 버퍼 512처럼 510바이트를 유지하고 게임에 온전히 닿는다.
- TournamentModule의 `onAction`이 `sendText`에 대해 받는 글은 78바이트다. `printf`에 대해서는 AIModule이 출력했으면 최대 510바이트, client가 출력했으면 client가 보낸 것이다.
- 네트워크 게임 밖에서 `sendText`는 공식 server처럼 알려진 치트 문자열(`power overwhelming` 등)을 게임의 치트 명령으로 바꾼다. 한 번 쓰는 치트와 켜고 끄는 치트도 공식처럼 처리한다. 다른 줄은 로컬 플레이어의 이름으로 메시지 영역에 나온다.
- `/`로 시작하는 `sendText` 줄은 채팅 명령이며, 게임 자신의 채팅이 친 것처럼 어떤 경기에서든 실행한다. `/help`가 명령을 나열하고, Battle.net이 필요한 명령은 그 밖에서는 서버에 연결돼 있지 않다고 답한다. 채팅으로 전송되지 않는다.

#### 명령 최적화

`setCommandOptimizationLevel`(0~4)은 같은 frame의 호환되는 유닛 명령을 게임 명령 하나로 묶는다. server는 자기 유닛에 공식 `CommandOptimizer`(`add`와 `flush`)를 실행한다. 묶음을 게임에 넘기는 것만 server의 일이다.

- 적 유닛 공격, 채집, rally, Infestation, 이동은 오른쪽 클릭으로 다시 쓴다.
- Carrier와 Reaver 생산은 자리표시 종류로 통일한다.
- siege, cloak, burrow의 `Use_Tech`는 유닛의 상태가 요구하는 구체적인 명령이 된다.
- 레벨 1은 건물을 묶지 않고, 레벨 1과 2는 위치 명령을 묶지 않는다.
- 레벨 4는 가까운 명령을 합치려고 위치를 32픽셀 격자에 맞추고, 유닛 대상 기술을 위치 기술로 바꾸고, 묶이도록 Archon과 Dark Archon 합체의 짝을 버린다.
- `Load`, `Attack_Unit`, `Unload_All`, `Cancel_Morph`는 유닛이 건물인지로 묶음을 나누고, 남은 `Use_Tech`는 siege, cloak, burrow 상태로 나눈다.
- 묶은 명령은 공식 server처럼 12개 유닛씩 선택한 뒤 공식 순서로 게임 명령 하나로 실행된다. 같은 frame의 같은 유닛에 대한 중복 명령은 공식처럼 묶음에 남는다. 묶음은 공식처럼 그 유닛 없이 실행되고, 유닛 하나의 묶음도 그렇다: Reaver나 Carrier의 `Stop`은 평범한 stop이고 Infested Terran의 `Attack_Move`는 평범한 attack move이다. `Load`, `Attack_Unit`, `Train`, `Unload_All`, `Cancel_Morph`, `Use_Tech`만 묶음의 첫 유닛을 쓴다.
- optimizer가 받지 않는 명령은 위의 다시 쓰기 없이 client가 쓴 대로 실행된다.

#### 지연 보정

공식 server처럼 server는 게임에 넘긴 유닛 명령을 client가 쓴 모양(최적화 전)으로 frame 버퍼에 보관한다. 공식 `CommandTemp.h`를 실행한다: 버퍼는 `insertIntoCommandBuffer`로 채워지고, 게임이 명령을 실행할 때까지(남은 지연 frame) 공식 `applyLatencyCompensation` loop가 frame마다 `GameData`에 다시 적용한다.

- 예: `gather` 뒤에 일꾼의 목표와 `MoveToMinerals`가 이어지는 frame에서도 보인다.
- 각 명령의 단계(취소, `Halt_Construction`, `Morph`, `Build_Addon`의 순서와 끝, `Train`, `Morph`, `Build_Addon`이 잡아 두는 자원과 supply)는 공식 `CommandTemp.h`의 것이며 같은 남은 지연으로 버퍼에 놓인다.
- frame이 보여 주는 게임 상태는 그 게임 step 전체가 끝난 뒤의 상태이므로, 게임이 명령을 받는 frame을 지난 frame에 대해 공식 버퍼가 유지하는 것(`Train`의 훈련 대기열과 supply, `Morph`와 `Build_Addon`의 나머지, 이후의 각 단계)은 그 frame의 게임 상태에 이미 들어 있다. 그 단계는 버퍼를 한 frame 일찍 떠나고, 어느 frame도 명령을 두 번 보여 주지 않는다.
- frame이 멈춰 있는 동안(게임이 일시 정지) 게임은 아무것도 step하지 않으므로 버퍼는 공식 배치를 유지하고 매 update가 공식 `applyLatencyCompensation`처럼 그 한 단계를 실행한다: 명령은 단계가 닿는 update를 통해 보이고, 버퍼를 떠나는 단계는 현재 frame 단계로 한 번 더 실행되며(그러면 `Train`이 대기열 슬롯과 supply를 보이지만 미네랄은 공식처럼 돌아와 있다), 게임이 여전히 아무것도 하지 않은 동안에는 그 뒤에 아무것도 남지 않는다.
- `setLatCom(false)`이거나 대기열(shift) 명령이면 아무것도 적용하지 않는다.
- AI 모듈이 낸 명령은 `BWAPI.dll`이 명령을 버퍼에 넣을 때 실행하는 대로 모듈의 `GameData`에 모든 단계가 한꺼번에 보인다. client 프로세스는 공식 client 라이브러리처럼 첫 단계만 보인다.
- 훈련 대기열은 다섯 슬롯을 지킨다: `CommandTemp`가 그 밖에 쓰게 될 곳(꽉 찬 대기열의 `Train`이나 `Morph`, 빈 대기열의 `Cancel_Train`, 슬롯 1~4 밖의 `Cancel_Train_Slot`)에서 그 단계는 아무것도 바꾸지 않는다.
- 버퍼는 경기 경계와 client가 다시 연결할 때 비운다.

#### 로컬 설정

`setLatCom`, `setGUI`, frame 0의 `enableFlag`가 동작한다. 진행 중인 경기에 합류한 client는 합류한 frame에 `onStart`를 받고, 그 frame에서 `enableFlag`가 동작한다.

- AI 모듈에서는 `BWAPI.dll`처럼 `enableFlag`가 돌아오는 즉시 flag가 켜지고, frame 0 뒤에는 호출이 `Access_Denied`로 실패한다. client는 공식 client처럼 다음 frame부터 flag를 본다.

- `setGUI(false)`는 공식처럼 `printf`와 `setScreenPosition`을 무시하고 frame skip을 9999999로 정한다. `setGUI(true)`는 공식 `setFrameSkip(-1)`이 거부되므로 frame skip을 그대로 둔다. 모듈에서는 그때 `getLastError()`가 `BWAPI.dll`처럼 `Invalid_Parameter`다.
- GUI가 꺼진 동안 게임의 화면 update가 멈추고, 공식의 큰 frame skip이 남기는 드문 update도 멈춘다. `setLocalSpeed(0)`과 함께면 게임은 기다림도 그리기도 없이 CPU 코어 하나를 쓰며 돈다. 다른 속도에서는 게임이 그 속도를 유지한다.
- 공식처럼 경기가 시작할 때마다 GUI가 다시 켜지고, 게임 속도는 게임 자신의 지연으로, frame skip은 1로 돌아간다. client가 연결돼 있든 아니든 같다. 진행 중인 경기에 합류한 client는 경기가 가진 GUI 상태를 본다.

#### `getAPM()`

server가 게임에 넘긴 명령에서 공식 `APMCounter` 공식(0.95분에 걸친 지수 감쇠, frame당 42 ms)으로 센다. 선택 수와 명령 수는 공식 optimizer의 것이다.

- 묶이지 않은 명령 하나마다 선택 하나와 명령 하나(합체는 유닛 둘을 한 번 선택한다).
- 묶인 명령은 같은 키와 나눔의 유닛 12개마다, 모듈의 `Unitset` 명령은 유닛 12개마다 선택 하나와 명령 하나.

client나 module이 로컬 플레이어를 맡고 있는 동안 server는 게임 자체의 HUD APM 카운터도 매 frame `getAPM(false)`에 맞춘다(내부 `SET_HUD_APM` 명령). Remastered는 원래 현재 frame 지연으로 작업 카운터를 감쇠하므로, 보통 속도에서는 BWAPI의 고정 42 ms 값과 달라지고 `/speed`로 가속하면 감쇠가 멈춰 HUD 값이 끝없이 커진다. 이 동기화는 로컬 플레이어의 감쇠 중인 HUD 가중치만 바꾸며, 경기의 행동 합계, replay, `getAPM(true)`, 다른 플레이어의 카운터는 바꾸지 않는다.

### 채팅 명령

server가 시작한 때부터 client가 있든 없든 server는 로컬 플레이어가 친 공식 BWAPI 채팅 명령을 공식 `parseText`처럼 실행한다. 이 명령은 게임 명령 경로를 지나며 `onSendText`로 가지 않는다.

- 명령: `/leave`, `/speed [n]`(인자가 없으면 -1), `/fs [n]`(인자가 없으면 1. 1보다 작은 숫자는 공식처럼 frame skip을 그대로 두고 줄은 여전히 출력한다), `/cheats`, `/restart`, `/nogui`, `/grid`, `/fps`, `/wmode`.
- `/wmode`는 창을 창 모드와 전체 화면(모니터를 덮는 테두리 없는 창, 돌아갈 때는 옛 자리로) 사이에서 바꾼다. 게임이 창을 바꾸고, server는 다른 명령의 메시지와 함께 "Toggled windowed mode."를 출력한다.
- `/latency`와 `/test`는 BWAPI의 Debug 빌드에만 있고 여기에도 없다.
- 확인 메시지("Changed game speed" 등)는 공식 문구이며 `printf` 경로로 출력한다.
- `/grid`의 격자와 `/fps` 표시는 client가 있든 없든 공식 `updateOverlays`와 같은 모양으로 그려지며, 격자는 콘솔 아래까지 게임 화면 버퍼 전체를 덮는다. `getScreenPosition()`과 `getMousePosition()`이 주는 화면·마우스 위치를 쓴다(`UserInput`이 없으면 `Positions::Unknown`).
- client가 없으면 경기는 모듈이 적재되지 않을 때의 공식 server처럼 `CompleteMapInformation`과 `UserInput`을 켠 채 시작하므로, 친 다른 모든 줄은 채팅으로 전송된다. client가 떠난 경기에서는 다음 경기가 시작할 때까지 친 줄이 채팅으로 전송되지 않는다.

### 입력

- `UserInput` flag가 켜져 있으면 게임 창의 키와 마우스 버튼 상태, 마우스 위치가 제공된다.
- client가 있고 flag가 꺼져 있으면 `onStart`부터 로컬 플레이어가 게임의 인터페이스로 내리는 order가 공식 명령 목록에 따라 게임에 닿지 않는다: 채팅, 일시 정지, 게임 자신의 packet은 지나가고 유닛 order는 지나가지 못한다.
- 진행 중인 경기에 합류한 client는 이 필터를 자기 flag의 상태로 맞춘다.
- client가 있으면 `onStart`부터 공식 명령 hook처럼 동작한다: 로컬 플레이어의 선택(클릭, 상자, 부대 불러오기)은 화면 선택만 바꾸고 packet을 보내지 않는다. 지나가는 플레이어의 order는 모두 화면 선택 전체를 보낸 바로 뒤에 간다. client의 명령은 자기 유닛의 선택 전체를 보내고 화면 선택은 그대로 둔다. 부대 키를 두 번 누르면 화면은 여전히 그 부대로 간다.
- client가 없으면 인터페이스는 평소처럼 동작한다.

### 다른 플레이어의 정보

공식 server처럼 `CompleteMapInformation`이 꺼져 있으면 다른 플레이어의 정보가 가려진다. 리플레이와 관전자 슬롯에서 보는 플레이어의 게임에서는 늘 켜져 있다.

#### 유닛(`UnitUpdate.cpp`)

- 봇이 소유하지 않은 유닛은 생산과 내부 값이 공식 기본값이다: `getTrainingQueue`, `getBuildType`, `getTech`, `getUpgrade`, 남은 훈련·연구·업그레이드·건설 시간, `getEnergy`, rally, `getTransport`, `hasNuke`, `isHallucination`.
- 보이지만 detect되지 않은 유닛은 체력, 보호막, 타이머, order, 목표, 관계, 상태 값도 공식 기본값이다. 자원, acid spore, `isGathering`, `isInvincible`은 공식처럼 마지막 값을 유지한다.
- Hatchery, Lair, Hive의 `getRemainingTrainTime`은 모든 상태에서 larva 카운트다운이다.
- 안개 속으로 사라진 살아 있는 유닛은 다시 보일 때까지 공식 접근 불가 기본값을 갖는다: `exists=false`, 종류 `Unknown`, 위치 `Positions::Unknown`, 중립 플레이어, `isVisible`과 `isDetected`가 모두 false. `getOrderTarget` 같은 관계가 가리키는, 본 적 없는 유닛도 여기서는 같은 기본값을 갖는다. 공식 server는 그 항목을 쓰지 않는다([같지 않은 것](#bwapi-44와-같지-않은-것)).
- 파괴된 유닛은 공식처럼 client가 읽는 `GameData`에 마지막 frame의 값을 유지하며, `exists`와 `isSelected`만 false가 되므로 `onUnitDestroy`에서 종류와 소유자를 읽을 수 있다.
- 게임에 적재됐거나 loader가 돌리는 AI 모듈은 그 frame이 끝날 때까지 같은 값을 본다. 다음 frame부터는 `UnitImpl::die`가 유닛을 남기는 대로 `clientInfo`와 interface 사건을 비운 위의 접근 불가 기본값을 본다.

#### 플레이어(`PlayerImpl::updateData`)

- 적은 미네랄, 가스, 채집량, 수리·환불 통계, 업그레이드, 기술, 생산할 수 있는 유닛, supply, 점수, `deadUnitCount`, `killedUnitCount`가 0이다.
- 적의 업그레이드 레벨은 그 업그레이드를 쓰는 완성된 유닛이 앞 frame에 보였을 때만 보인다.
- 중립 플레이어는 자원, 업그레이드, 기술, 생산할 수 있는 유닛이 0이다.
- 로비의 관전자 슬롯에 앉은 플레이어의 게임에서는 게임의 플레이어 표에 그 플레이어의 행이 없으므로 리플레이처럼 `self()`가 null이고 `observers()`와 `enemies()`는 비어 있다. 리플레이처럼 경기 시작부터 모든 flag가 켜져 있어 모든 플레이어의 유닛과 값, 지도 전체가 보인다. 타일의 `isVisible`은 어떤 플레이어든 보는 곳에서 true다. `isReplay()`는 false다.

#### 유닛 수와 종류(`GameUnits.cpp`)

- `allUnitCount`, `completedUnitCount`, `visibleUnitCount`는 게임의 카운터가 아니라 봇이 볼 수 있는 유닛(드러난 유닛)을 센다.
- Mineral Field Type 2와 3은 `Resource_Mineral_Field`이다.
- 변태 order 중인 Zerg 건물은 변태해 가는 종류를 갖는다(Lair로 변태 중인 Hatchery는 `Zerg_Lair`이다).
- 이것은 유닛 종류, 유닛 수, 사건 모두에 적용된다.

#### 가시성과 bullet

- `isVisible`, `isDetected`, `visibleUnitCount`는 공식 규칙을 따른다: sprite 가시성, detect가 필요한 유닛의 detect 조건, Scanner Sweep 주변 타일.
- `CompleteMapInformation`과 리플레이 밖에서 bullet은 보이는 동안에만 `exists`이고, 그 `isVisible`은 그 밑 타일의 가시성이다.
- bullet은 자기 게임 슬롯의 항목에 놓이므로 `Bullet` 핸들은 bullet이 끝날 때까지 같은 bullet을 계속 가리킨다. bullet이 없는 항목은 공식 기본값을 갖는다(`getID()` -1, `getType()` `Unknown`).
- **첫 frame**: 공식적으로 frame 0에서 중립 종류이거나 중립 플레이어가 소유한 유닛은 보이지 않아도 접근 가능하고 detect된 것으로 센다. 경기 전에 붙은 server는 frame 0에서 같은 규칙을 적용한다. 경기 중에 붙은 server(확장)는 자신이 만드는 첫 경기 frame에 그것을 적용한다.

#### 플레이어 값: 모듈과 client

공식 server는 일부 플레이어 값을 경기 시작에 한 번 client에 복사하지만, `BWAPI.dll` 안의 모듈은 그 값을 있는 그대로 읽는다. 또 공식 client 라이브러리는 force, interface 사건, flag를 `BWAPI.dll`과 다르게 만든다. BWRAPI는 봇의 종류마다 BWAPI가 주는 것을 준다.

| 값 | AI 모듈(x86 게임 안, 또는 x64 게임용 loader 안) | client 프로그램이나 Python client |
|---|---|---|
| 동맹: `isAlly`, `isEnemy`, `allies()`, `enemies()` | frame마다 현재 값 | 경기 시작의 값 |
| 종족: `getRace()` | Random을 고른 플레이어는 종족이 알려진 그의 유닛이 발견될 때까지 Unknown | 경기 시작의 값 |
| 종류: `getType()` | 플레이어가 떠나면 `PlayerLeft`가 된다 | 경기 시작의 값 |
| 적의 시작 위치 | `CompleteMapInformation`이 꺼져 있으면 `TilePositions::Unknown`. 켜지면 보인다 | 리플레이 밖에서는 `TilePositions::Unknown`(공식 server는 모든 flag가 꺼져 있을 때 이것을 가져간다) |
| `getForces()` | 네 팀. 각각 `getID()`가 -1이고 그 팀의 플레이어를 담는다 | 공식 client가 나열하는 대로 1부터 오르는 force ID: 팀 1~3과 중립 force |
| `Player::getForce()` | 플레이어의 팀. 중립 플레이어와 팀 1~4가 없는 플레이어는 `getForces()` 밖의 자기만의 force이며 그 유일한 플레이어가 중립 플레이어 | 그 플레이어의 force ID를 가진 force |
| `Game::getForce(id)` | 모든 ID에서 null | 그 ID의 force, 0~4 |
| interface 사건(`registerEvent`) | frame의 callback 뒤에 그 frame의 값으로 실행. 처음은 `onStart` 직후 | 다음 frame이 올 때 그 callback 앞에 실행 |
| `Game`, 플레이어, 유닛의 `clientInfo`와 interface 사건 | 경기가 끝날 때마다 비운다 | 유닛의 것을 빼고 경기 사이에 유지한다 |

- 여기서 모듈은 server가 x86 게임에 적재한 것, 또는 loader가 x64 게임용으로 돌리는 것이다. loader는 연결할 때 server에 그렇게 알리며 그 연결에만 적용된다: 손으로 시작한 loader는 모듈의 값을 받고 그 뒤에 연결하는 client는 client의 값을 받는다.
- force, interface 사건, `clientInfo`, flag는 server, AIModule loader, tournament loader가 모두 모듈을 돌리는 한 module host에서 온다.
- client의 force ID: 공식 server는 네 팀을 포인터 집합의 순회 순서로 번호 매긴 뒤 중립 force를 번호 매기는데, 이 순서는 실행마다 바뀔 수 있으므로 client가 나열하지 않는 팀은 고정되지 않는다. BWRAPI는 늘 팀 4에 ID 0을, 팀 1~3에 ID 1~3을 준다. 그래서 빠지는 팀은 melee 경기와 대부분의 지도가 비워 두는 팀이고, 중립 force는 4다.
- client에게는 로비에서 고른 종족이 첫 frame부터 보이고, 리플레이에서는 모든 종족이 보인다. Random을 고른 적은 경기 시작까지 종족이 알려진 그의 유닛이 발견되지 않았다면 경기 내내 `Races::Unknown`이다.
- 싱글 플레이 사용자 지정 게임은 시작할 때 플레이어를 지도의 슬롯에 섞어 넣고 컴퓨터의 선택은 로비 슬롯별로만 유지한다. 그래서 Random을 고른 컴퓨터는 자기가 뽑은 종족을 고른 컴퓨터 옆에서도 알 수 없고, 이것은 경기 중에 붙은 server에도 해당한다.
- 다른 경기 중에 붙은 server는 컴퓨터의 로비 선택을 지도 자신의 표에서만 안다.

### 그리기

`draw*` 도형과 글자는 공식처럼 픽셀 단위로 같게 그려진다: Screen, Map, Mouse 좌표, BWAPI 색, 글자 색 코드, 정렬.

- 공식 도형 알고리즘, 게임의 비트맵 글꼴과 글자 색, 게임의 현재 팔레트로 게임 픽셀 버퍼에 그리며, 도형 수에 제한이 없다.
- 버퍼는 게임 화면과 콘솔 위, 커서 아래에 보이고, SD와 HD에서 부드럽게 하지 않고 창에 맞춰 확대된다. 창 캡처(PrintWindow)에도 잡힌다.
- 창 모드와 두 전체 화면 모드에서 같다.
- `setGUI(false)`는 공식처럼 화면 update를 멈추므로 도형도 보이지 않는다.
- 게임 화면을 확대·축소하면 Map 도형은 지도와 함께 움직이고 크기가 바뀌며 Screen과 Mouse 도형은 그대로다. BWAPI 4.4 게임에는 확대가 없다.

넓은 화면과 U+00FF 위의 글자는 다르다: [아래](#넓은-화면과-u00ff-위의-글자)를 본다.

### 지연

- `getLatencyFrames()`는 공식 식이다: 게임 속도에서 turn이 지속하는 frame 수 곱하기 (latency 설정 + 호출 지연 + 1), 즉 명령이 실행되기 전에 기다리는 최대 frame 수. 게임은 속도마다 turn 길이를 frame의 1000분의 1 단위로 두고 자기 turn을 latency 설정 + 호출 지연 turn만큼 앞서 보낸다. 곱은 올림한다. turn rate가 24보다 낮은 네트워크 게임은 turn이 frame보다 길어서 값이 그와 함께 커진다(Fastest, turn rate 16, Low latency에서 5).
- 공식 `setLocalSpeedDirect`처럼 `setLocalSpeed`와 `/speed`는 로컬 frame 지연 표만 바꾼다. 게임이 cache한 turn 길이(frame 단위)는 다시 계산하지 않으므로 `getLatencyFrames()`는 바뀌지 않고, 한쪽의 속도 변경이 네트워크 turn 주기를 바꾸거나 다른 쪽도 같은 속도로 바꾸기를 요구하지 않는다. `speed_override`도 경기 시작 때 지연 표만 바꾼다. turn 중간에 준 명령은 다음 turn에 보내지므로, 가속한 속도에서는 frame 단위 latency가 실제 시간으로는 더 일찍 실행될 수 있다. `getLatencyTime()`은 frame 수 곱하기 frame 시간이며 `setLocalSpeed(0)`에서 0이다.
- `getRemainingLatencyFrames()`와 `getRemainingLatencyTime()`은 공식처럼 게임이 마지막으로 보낸 turn부터 센다: frame 단위 latency에서 그 turn 이후의 frame 수를 뺀 값, latency 시간에서 그 이후의 ms를 뺀 값. client는 자기 frame의 값을 받고, 모듈은 물을 때의 시간을 받는다.
- 게임은 frame을 진행하기 직전에, 그리고 일시 정지 중에도 turn을 보내므로 일시 정지 중에는 값이 latency와 같다.
- 네트워크 게임에서 `getLatency()`는 게임의 latency 설정(Low, High, Extra High)을 공식 순서대로 Lan/Battlenet의 Low, Medium, High로 대응시킨다.
- 게임은 경기 중 자기 명령으로 latency 설정과 turn rate를 바꾸며, 프로그램은 C ABI 명령 `SET_LATENCY`와 `SET_TURN_RATE`([Commands](../../docs/C-ABI.md#game-commands))로 이를 보낸다. 게임의 옵션 화면이 latency에 대해 하는 것과 같다. 명령은 게임의 명령 흐름을 지나므로 경기의 모든 게임이 같은 frame에서 새 값을 받으며, 리플레이는 그것을 기록하지 않는다. server는 매 frame 게임에서 설정, turn rate, turn 길이를 읽으므로 `getLatency()`, `getLatencyFrames()`, `getLatencyTime()`, `getRemainingLatencyFrames()`는 게임이 그것을 받은 frame부터 변화를 따른다. BWAPI 봇에는 이를 위한 호출이 없다.
- turn이 [relay](../../docs/BWAPI-INI.ko.md#relay)를 지나는 경기에서 게임은 turn을 latency 설정의 깊이와 다른 깊이로 유지할 수 있다([깊이](../../docs/BWAPI-INI.ko.md#깊이)). `getLatencyFrames()`, `getLatencyTime()`, `getRemainingLatencyFrames()`는 게임이 그 깊이로 유지하는 step을 재생하는 frame부터 적용 중인 깊이를 센다. 그래서 봇의 지연 보정이 명령이 기다리는 frame과 맞는다.

### Battle.net

- `isBattleNet()`은 게임의 네트워크 provider가 Battle.net일 때 true다(`BNET`, 매치메이킹은 `BNAU`).
- **로비 호출**(C ABI, `auto_menu`): Battle.net 로비 호출은 채널 화면을 만들기·참가 버튼으로 지나고, 그다음 만들기 화면과 게임 검색 화면을 게임의 웹 패널(`GameCreatePanel`, `MapBrowserPanel`, `GameSearchPanel`)로 구동한다.
- **방장**: 방장은 거기서 지도와 게임 종류를 고르고, 요청이 있으면 게임 이름, 비공개 게임의 암호, 공개 여부, turn rate를 정한 뒤 게임을 시작한다. 그 뒤의 로비는 로컬 네트워크와 같은 `Chat` 화면이다. 그 방장은 로컬 네트워크처럼 로비의 웹 패널로 컴퓨터 슬롯과 닫힌 슬롯을 정한다.
- **참가**: 참가자는 이름으로 게임을 고르고(이름이 비면 목록의 첫 게임) 맞는 것이 없으면 기다린다. 게임이 거절한 참가(빈 슬롯 없음)는 최대 세 번 다시 시도하고, 그다음 로컬 네트워크처럼 게임의 메시지와 함께 실패한다.
- **비공개 게임**: 비공개 게임은 자기 화면에서 암호를 묻는다. 암호를 가진 로비 호출은 거기서 확인하고, 없는 호출은 "the game needs a password"와 함께 `BWR_RESULT_FAILED`로 끝난다. 그래서 비공개 게임은 암호를 가진 로비 호출로만 참가한다.
- 참가자를 들이기 전에 시작하거나 닫힌 게임도 호출을 `BWR_RESULT_FAILED`로 끝낸다.
- **지원**: Maps 폴더나 하위 폴더의 지도와 게임 종류로 방 만들기, 컴퓨터 슬롯, 경기 시작, 경기 중 봇의 명령. 목록에 있는 공개 게임에 이름으로 참가하기와 메인 메뉴로 물러나기.
- **고정 종족**: 지도가 종족을 고정한 네트워크 로비에서는 로비의 패널이 로컬 종족을 바꿀 수 없다고 말하며, 요청한 종족 대신 지도의 종족이 적용된다.

### 로비 없이 시작한 경기

- `bwr_match_start`가 끝날 때 연결된 봇은 경기를 같은 플레이어가 있는 로비의 경기로 본다: `isMultiplayer()`는 true, `isReplay()`는 false, `mapFileName()`은 지도의 파일, `getFrameCount()`는 `onStart`에서 0, `self()`는 `local_network_id`의 사람으로 설명이 준 이름과 종족, 게임의 seed가 준 시작 위치를 갖고, 다른 플레이어와 중립 플레이어는 로비 경기처럼 관전자 flag를 가지며, `getStartLocations()`도 같다.
- 떠나거나 닫힌 게임은 다른 게임의 플레이어 표에 떠난 플레이어로 나타나고, 남은 게임은 로비 경기처럼 승리를 얻는다(relay를 지나는 경기의 이탈은 [`[relay]`](../../docs/BWAPI-INI.ko.md#relay)).
- 경기의 리플레이는 로비 뒤처럼 저장되며 같은 유닛을 재생한다.

### 통계, 지도, index

- **수리·환불 통계**: `Player::getRepairedMinerals()` 등은 공식 버전이 hook하는 것과 같은 게임 명령이 옮긴 양을 센다: 수리 한 단계의 지불, 유닛·훈련 대기열 항목·알·고치 취소의 전액 환불, 건물이나 Zerg 건물 변태 취소의 3/4 환불, 연구나 업그레이드 취소의 환불(파괴된 건물과 함께 잃는 것의 3/4 환불 포함). 리플레이에서는 재생이 그 명령을 실행할 때 센다.
- **지도 hash**: `mapHash()`는 지도 파일의 SHA-1이고, 파일을 열 수 없으면(게임의 archive 안 지도) 그 `scenario.chk`의 SHA-1이다. 리플레이는 게임이 여는 파일이므로 그 hash는 `.rep` 파일의 것이다.
- **시작 위치**: Use Map Settings 게임에서 `getStartLocations()`는 지도가 그 슬롯을 플레이어에게 내놓지 않는 한 관전자의 슬롯을 뺀다. 이는 지도의 `SIDE`와 `OWNR` chunk에서 읽는다: 게임의 파일 순회가 읽는 각 종류의 마지막 chunk가 적용되며, chunk가 없는 지도는 0으로 읽혀 어떤 슬롯도 내놓지 않는다.
- **유닛 index**: 게임은 SC:R의 확장 한계(유닛 3400개, bullet 400개)로 돈다. server는 BWAPI의 유닛 슬롯 1700개와 bullet 항목 100개를 그에 맞춰 채운다. 살아 있는 유닛이 1700개를 넘는 동안, 넘는 만큼의 유닛은 슬롯이 없다. 봇은 그 유닛도 본다(`getAllUnits`·이벤트·`UnitData`). 다만 `indexToUnit`으로는 닿지 않고 `getReplayID()`가 0이다. 슬롯은 자원이 없는 중립 유닛이 먼저 잃고, 다음은 보이지 않는 적 유닛, 다음은 보이는 유닛, 봇 자신의 유닛이 마지막이다. 게임 슬롯 100을 넘는 bullet은 그 frame의 가장 낮은 빈 항목을 받는다. 한 경기가 주는 유닛 ID는 `GameData::units`의 크기인 10000개까지다. 10000번째 다음에 나타난 유닛은 ID가 없고 봇에게 보이지 않는다. 공식 server는 그런 유닛을 표 끝 너머에 쓰므로 그대로 따라 할 수 없다.
- **`getLastEventTime()`**은 공식처럼 일반 client에서 0이다. Tournament에서는 앞 AI callback의 경과 시간(ms)이고, client 옆에서는 그 마지막 왕복이다.

### 리플레이 파일

- 공식처럼 `LastReplay.rep`(그 대소문자)을 담은 파일 경로는 게임이 그 파일을 열거나 만들거나 지우거나 찾을 때 이름이 바뀐다: 마지막 경기가 끝난 `save_replay` 경로로, 그리고 게임이 여러 개 돌면 첫 `.rep` 앞에 `[N]`(인스턴스 번호)을 붙여 `LastReplay[2].rep`처럼. 게임은 리플레이를 그 경로에 곧바로 쓰고, `Replays\AutoSave`에 두는 사본은 그것으로 만든다. 게임의 리플레이 목록에서 `LastReplay`를 고르면 이름이 바뀐 파일도 열린다.
- `save_replay` 경로는 경기가 끝날 때, 게임이 자기 리플레이 파일을 처음 볼 때 정해지고 다음 경기가 끝날 때까지 유지된다. 비어 있는 `save_replay`나 본 리플레이는 앞의 경로를 유지한다. 그 폴더는 그때 만들어지며, 만들지 못한 폴더는 게임 안 DLL의 로그 `bwrapi.log`에 남고 게임의 쓰기는 공식처럼 실패한다.
- 공식처럼 게임 실행 파일의 파일 호출만 이름이 바뀐다. 게임 프로세스 안 다른 모듈이 `LastReplay.rep`를 열면 그 파일이 열린다.

## 차이의 자세한 내용

### x64 게임의 AIModule DLL

32비트 DLL은 64비트 프로세스에 적재할 수 없다. 그래서 게임 안 server에 BWAPI client로 연결하는 별도 프로세스인 x86 loader가 AIModule(tournament loader에서는 TournamentModule)을 적재한다. loader는 모듈을 x86 게임의 server와 같은 module host에서 돌리므로 모듈은 `BWAPI.dll` 안의 모듈이 보는 것을 본다([표](#플레이어-값-모듈과-client)).

- 봇의 작업 폴더, 따라서 상대 경로 `bwapi-data`는 loader의 작업 폴더다: 제품의 `directory`(`--directory`).
- loader가 적재하지 못한 모듈에는 BWAPI처럼 더미 모듈이 붙는다: `CompleteMapInformation`과 `UserInput`이 켜지고, 게임이 `ERROR: Failed to load the AI Module "<dll>".`(또는 없는 export)과 이유를 보여 주며, 전체 메시지는 loader 출력에 있다. 종료 코드로 끝나는 것은 `--check`뿐이다: 코드는 [표](PORTING.ko.md#시작하지-않을-때)에 있다.
- client가 붙지 않은 상태에서 32비트 `[ai] ai` DLL을 받은 x64 게임은 BWAPI처럼 그것을 적재하지 못하며 더미 모듈과 `ERROR: Failed to load the AI Module`이 나온다. 이유는 server 로그에 있다.
- 모듈은 client의 값이 아니라 모듈이 받는 플레이어 값을 받는다([표](#플레이어-값-모듈과-client)).
- loader는 server가 x86 게임에서 하는 대로 모듈을 적재한다: 먼저 BWAPI의 평범한 `LoadLibrary` 검색으로, 모듈이 필요로 하는 DLL을 거기서 찾지 못할 때만 모듈 자신의 폴더부터 한 번 더.
- client나 더미 모듈 옆의 TournamentModule은 tournament loader의 referee(`bwrapi-tournament-loader.exe --pid <game>`)에서 돈다. referee는 같은 `GameData`에서 자기 파이프(`\\.\pipe\bwrapi_tournament_<pid>`)로 server에 연결한다. 경기가 시작할 때마다 server가 `[ai] tournament` DLL을 알려 주고 referee가 적재한다. 그때 referee가 연결돼 있지 않고 DLL이 게임이 적재할 수 없는 것(32비트 DLL)이면 경기가 referee를 기다린다: 경기 중에 연결한 referee는 다음 frame에 DLL을 적재하고, 그 frame의 사건보다 먼저 TournamentModule의 AI가 `onStart`를 받으며, tournament 광고가 뒤따른다. 그때까지는 아무것도 경기를 판단하지 않는다. 각 frame은 왕복이 두 번 더 든다: 사건, 그리고 client의 명령 판단. referee가 없어지면 경기는 TournamentModule 없이 계속되고 server 로그와 상태가 그렇게 알려 준다.

### 멈춰 있는 frame

게임이 일시 정지된 동안(일시 정지 버튼으로 멈춘 리플레이 포함. 게임 표의 `paused` 열도 그때 1이다), 메뉴에서, frame이 250 ms 동안 진행하지 않는 동안(끝난 리플레이, 플레이어의 turn을 기다리는 경기)에는 게임 frame이 지나가지 않는다. BWAPI는 게임 loop를 한 번 지날 때마다 `onFrame`(메뉴에서는 `MenuFrame`)을 실행한다.

**코드 패치가 있는 게임.** `bwrapi.dll`이 게임 자신의 코드가 돌기 전에 적재됐을 때 코드 패치가 있다: launcher가 `--game`으로 켠 게임이나 `bwr_start`가 켠 게임이며 x64든 x86이든 같다([Architecture, 코드 패치](../../docs/ARCHITECTURE.ko.md#코드-패치)).

- 경기 loop의 모든 step이 `onFrame`을 스스로 실행하며, 일시 정지된 step도 그렇다: 일시 정지된 경기와 일시 정지되거나 끝난 리플레이에서는 게임 속도(`setLocalSpeed`)의 frame 시간마다 한 번. 감시 스레드는 경기 loop가 step을 지나는 동안 회차를 게시하지 않는다.
- 플레이어의 turn을 기다리는 경기는 loop를 step 앞으로 되돌린다. frame 없이 250 ms가 지나면(`setLocalSpeed`가 frame을 더 길게 만들면 frame 시간 둘) 감시 스레드가 frame 시간마다 한 번 회차를 게시하므로 `onFrame`이 실행되고 `leaveGame()`이 경기를 끝낼 수 있다.

**그 밖의 게임**(launcher가 붙은 게임, 또는 패치를 둘 수 없었던 게임):

- 진행 중인 경기는 다음 frame 번호를 쓰는 명령어에서 frame을 가져온다. `onFrame`을 frame마다 한 번, 공식 hook과 같은 step 단계에서 실행한다: turn이 들어온 뒤, frame의 유닛이 update되기 전.
- 그런 step을 지나지 않는 것은 게임 안 DLL의 loop callback 회차마다 `onFrame`을 한 번 실행한다. 경기나 리플레이가 일시 정지된 동안과 끝난 리플레이에서는 게임 속도(`setLocalSpeed`)의 frame 시간마다 한 번 회차를 게시하며, 코드 패치가 있는 게임이 `onFrame`을 실행하는 것과 같은 박자다.
- 플레이어의 turn을 기다리는 경기는 frame 없이 250 ms가 지난 뒤 회차를 받는다. 메뉴에서는 10 ms마다 회차를 게시한다.

이것은 게임 안의 모듈과 client 모두에 해당한다.

### 일찍 경기를 떠나기

코드 패치가 없는 게임에서, 결과가 정해지기 전에 떠난 경기의 `onEnd`는 BWAPI처럼 leave 호출 안이 아니라 게임이 경기를 떠난 뒤 한 번 실행되며 이는 메뉴가 뜨기 전일 수 있다. 그 게임에는 leave 호출을 hook하는 것이 없기 때문이다. 코드 패치가 있는 게임은 정리 단계의 leave 호출에서 게임이 경기를 떠나기 전에 한 번 지나간다.

### 비동기 모드

공식 server는 늘 client를 기다리므로 비동기 모드가 없다.

- 비동기 client의 명령은 `canIssueCommand`로 검사되고([위와 같이](#명령-검사)), client가 응답한 frame 뒤에 게임이 계속 진행했으므로 server가 다음에 내주는 frame에서 지연 보정에 놓인다.
- 동기 모드보다 한 frame 늦게 게임에 닿는다.
- TournamentModule 옆에서는 server가 update를 받을 때 `onAction`을 지나고, `getLastEventTime()`은 준비된 때부터 그때까지의 시간이다.

### 핵 목표

공식적으로 Ghost의 `NukePaint` order의 목표가 핵 목표로 기억된다. 이 게임은 `CastNuclearStrike`에서 곧바로 `NukeTrack`으로 가므로 `CastNuclearStrike`의 목표도 쓴다. 그래서 `onNukeDetect`와 `getNukeDots`가 실제 목표를 준다.

### 넓은 화면과 U+00FF 위의 글자

- 그리기 버퍼는 게임 화면만큼 넓다: 4:3 화면에서는 공식처럼 640×480이고, 넓은 화면에서는 더 넓어 더 많이 보인다.
- 비트맵 글꼴은 U+00FF까지의 글자를 담는다. 공식 버전이 한 바이트씩 그리는 나머지(한글 포함)는 버퍼 위에 게임의 TrueType 글꼴로 글 속 제자리에 그린다.
- 비트맵 글꼴은 게임 안 DLL이 시작할 때 배경 스레드에서 게임의 데이터 파일에서 읽는다. 그때까지, 또는 읽을 수 없으면 모든 글자를 TrueType 글꼴로 그린다.

### 글자 인코딩

봇이 읽거나 쓰는 모든 글은 공식 server처럼 시스템 코드 페이지다: 플레이어와 force 이름, 지도 이름과 경로, 채팅 줄, `SaveGame` 사건의 글, `setMap`이 받는 것(한국어 Windows에서는 코드 페이지 949). 그 코드 페이지용으로 쓴 봇, 곧 C++ 모듈, client 프로그램, Python 봇은 x86 loader가 x64 게임용으로 돌리는 AIModule을 포함해 어디서나 같은 바이트를 본다. 게임은 지도 경로를 260바이트 칸에 UTF-8로 두므로, `setMap`은 UTF-8로 259바이트 이하인 이름을 받는다. ASCII가 아닌 글자의 이름은 코드 페이지로 260바이트보다 짧아 공식 server가 받는 것이어도 이 칸에 들어가지 않을 수 있다.

- StarCraft: Remastered는 글을 UTF-8로 보관하므로 server가 변환한다. 코드 페이지에 없는 글자는 `?` 하나가 되며 비슷한 글자로 바뀌지 않는다. 이름은 `PlayerData.name`의 24바이트에 맞춰 코드 페이지의 글자 경계에서 잘리고, 다른 글은 그 `GameData` 필드의 크기에 맞춰 잘린다.
- 옛 지도의 제목과 파일처럼 게임이 옛 코드 페이지로 보관하는 글은 게임이 화면용으로 변환하는 대로 server에 닿는다: 유효한 UTF-8이면 그대로, 아니면 맞을 때 코드 페이지 949로, 그렇지 않으면 Windows-1252로.
- `sendText`, `printf`, `drawText`가 받는 것은 화면에 보이는 글이므로 시스템 코드 페이지와 관계없이 게임이 글의 바이트를 읽는 대로 읽는다: 유효한 UTF-8이면 그대로, 아니면 맞을 때 코드 페이지 949로, 그렇지 않으면 Windows-1252로. 코드 페이지 949나 UTF-8 글은 어느 Windows에서나 같게 보인다.
- C ABI, `bwrapi.native`, .NET 바인딩은 UTF-8을 주고받는다.

## bwapi.ini

[bwapi.ini](../../docs/BWAPI-INI.ko.md)는 핵심이 읽는 키를 나열한다: 파일의 위치, 환경 변수, `[auto_menu]`, `[window]`, `[starcraft]`, `[relay]`, LAN 터널, 게임 여러 개. 아래 키는 BWAPI server나 launcher만 읽거나 아무도 읽지 않는다. support 값은 그 문서의 것이고, **ignored**는 여기서 아무도 읽지 않는다는 뜻이며 이유를 함께 적는다.

### [ai]

| key | default | support | BWRAPI |
|---|---|---|---|
| `ai` | none | differs | AI 모듈 DLL. 자세한 내용은 아래 |
| `ai_dbg` | none | differs | `--debug`가 `ai` 대신 이것을 쓴다. BWAPI는 `BWAPI.dll`이 Debug 빌드일 때 쓴다 |
| `tournament` | none | differs | TournamentModule DLL. 자세한 내용은 아래 |

**`ai`**:

- 쉼표 목록이면 게임의 인스턴스 번호가 고르는 항목을 쓴다([게임 여러 개](../../docs/BWAPI-INI.ko.md#게임-여러-개)).
- x86 게임은 BWAPI처럼 경기 시작에 적재한다. `run`이 그 항목을 server에 넘긴다. x64 게임에서는 `run`이 x86 loader에서 시작한다.
- 상대 경로는 BWAPI처럼 `LoadLibrary`에 그대로 넘긴다: x86 게임은 게임 실행 파일의 폴더, 시스템 폴더, 작업 폴더, `PATH` 순서로 찾는다. x64 게임에서는 `run`이 그 첫째인 `StarCraft.exe`의 폴더에서 읽는다. `--directory`는 작업 폴더만 정한다.
- 이 키가 없으면 `run`은 server만 넣는다.
- server와 loader는 모듈을 BWAPI의 평범한 `LoadLibrary`처럼 적재한다. 필요한 DLL이 그렇게 찾아지지 않으면 모듈 자신의 폴더부터 한 번 더 적재하므로 그 옆의 DLL도 찾아지며, BWAPI는 이것을 하지 않는다.

**`tournament`**:

- AI 모듈, client, 더미 모듈 옆에서 경기가 시작할 때마다 적재한다.
- x64 게임은 tournament loader에서 돌린다: AI 모듈과 함께, 또는 client나 더미 모듈 옆의 referee로. referee는 server가 알려 주는 DLL을 적재한다. 경기 중에 연결한 referee는 다음 frame에 맡는다.
- server는 경기가 시작할 때마다 키를 읽는다. BWAPI처럼 이 키가 있으면 server는 자기 "Enabled Flag ..."와 "is now live ..." 줄을 내지 않고, 다른 인스턴스의 것을 보지 못했다면 local 슬롯의 8배인 frame 뒤에 tournament 광고를 보낸다(그리고 모듈의 `onFirstAdvertisement`가 실행된다).
- BWAPI는 Debug 빌드에서 키를 무시한다. launcher에는 Debug 모드가 없다.

### [config]

| key | default | support | BWRAPI |
|---|---|---|---|
| `holiday` | `ON` | ignored | BWAPI 4.4가 읽지 않는다 |
| `shared_memory` | `ON` | yes | server가 열릴 때 읽는다. `OFF`면 BWAPI처럼 `GameData`를 게임 프로세스 안에만 둔다: game table·공유 메모리·파이프가 없어 client, x64 loader, tournament referee가 연결하지 못한다. x86 게임 안의 AI 모듈은 그대로 돈다 |
| `show_warnings` | `YES` | ignored | BWAPI는 아무도 쓰지 않는 변수에 읽어 들인다. server에는 경고 창이 없고 문제는 server 로그(`bwrapi_bwapi.log`)에 쓴다 |
| `console_attach_on_startup`, `console_alloc_on_startup` | `FALSE` | yes | BWAPI처럼 x86 게임은 부모의 콘솔에 붙거나 자기 콘솔을 열고, `/MD`로 빌드한 봇이 `cout`과 `cerr`에 쓰는 것이 거기로 간다(server는 게임의 C 런타임의 표준 스트림도 다시 연다. `/MT`로 빌드한 봇은 자기 런타임이 따로 있으며 BWAPI도 이를 리디렉션하지 않는다). x64 게임은 네 콘솔 키 중 하나라도 `TRUE`이면 `run`이 기다리는 동안 launcher가 loader의 출력을 자기 콘솔에 보여 준다(`<log>.<game PID>.loader`에도 쓴다). `--json`이면 파일에만 쓴다 |
| `console_attach_auto`, `console_alloc_auto` | `TRUE` | ignored | BWAPI 4.4는 첫 출력에서 콘솔을 여는 코드를 주석 처리해 두어 키가 아무것도 하지 않는다. x64 게임에서는 loader의 출력을 보여 주는 네 키 중 둘이다 |

### 다른 section의 키

| key | default | support | BWRAPI |
|---|---|---|---|
| `[auto_menu] pause_dbg` | `OFF` | ignored | BWAPI는 디버거를 기다리려고 Debug 빌드에서만 쓴다 |
| `[starcraft] sound` | `ON` | differs | `OFF`는 launcher가 켜는 게임(`--game`)을 오디오 드라이버를 적재하지 않는 게임 자신의 `nosound` 옵션으로 시작한다. 돌고 있는 게임의 소리는 바꿀 수 없다 |
| `[starcraft] screenshots` | `gif` | ignored | Brood War 1.16.1은 스크린샷 파일의 확장자를 바꿨다. StarCraft: Remastered는 모든 스크린샷을 PNG(`Screenshots\SCScrnShot_*.png`, 게임 안의 형식 문자열)로 저장하며 다른 형식의 설정이 없다 |
| `[starcraft] speed_override` | unset | yes | 모든 경기가 그 frame 지연(frame당 밀리초. 음수는 게임 자신의 지연 유지)으로 시작한다. `setLocalSpeed`는 무시하고 `/speed`는 여전히 동작한다 |

## 문제를 찾았다면

봇이 원래 BWAPI 4.4 환경과 다르게 동작하면 이 목록에 없는지 확인한 뒤, [문제 신고](../README.ko.md#문제-신고)에 적힌 정보와 함께 이슈를 연다.
