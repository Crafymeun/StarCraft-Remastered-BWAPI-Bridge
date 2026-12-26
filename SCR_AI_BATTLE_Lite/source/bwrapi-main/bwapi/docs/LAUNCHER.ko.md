# Launcher

[English](LAUNCHER.md)

launcher는 BWAPI server(`bwrapi_bwapi.dll`)를 StarCraft: Remastered에 넣고 BWAPI 4.4 봇을 시작한다. 봇은 AIModule DLL, client 프로그램, TournamentModule 중 하나다. Python 패키지 `bwrapi-bwapi`(`pip install bwrapi-bwapi`)에 들어 있다.

`bwrapi-launcher` 또는 `python -m bwrapi_bwapi.launcher`로 실행한다. 둘은 같은 프로그램이다. `bwrapi-launcher --help`는 옵션을 나열하고 `--version`은 `bwrapi-bwapi`의 버전을 출력한다.

```powershell
bwrapi-launcher doctor C:\Bots\MyBot.dll    # check the bot and list the running games
bwrapi-launcher run C:\Bots\MyBot.dll       # put the server into the running game and start the bot
```

차례: [launcher가 내 PC에서 바꾸는 것](#launcher가-내-pc에서-바꾸는-것) · [용어](#용어) · [명령과 옵션](#명령과-옵션) · [봇이 도는 곳](#봇이-도는-곳) · [`run`이 하는 일](#run이-하는-일) · [작업 폴더](#작업-폴더) · [bwapi.ini](#bwapiini) · [products 파일](#products-파일) · [실행 확인과 결과 읽기](#실행-확인과-결과-읽기)

## launcher가 내 PC에서 바꾸는 것

| 위치 | 내용 | 시점 |
|---|---|---|
| `Documents\StarCraft\CSettings.json` | product의 `game_settings` 키들. `bwapi.ini`에 `[window] windowed = ON`이 있으면 `WindowMode`도 창으로 바뀐다 | launcher가 켠 게임(`--game`)에만 쓴다. 그 게임이 끝나면 원래 값(또는 값이 없던 상태)을 되돌려 놓는다. |
| `%LOCALAPPDATA%\BWRAPI\settings-restore.json` | `CSettings.json`에 쓴 키의 원래 값. `--game` 실행이 도는 동안 보관한다 | 설정을 되돌려 놓으면 지운다 |
| `%LOCALAPPDATA%\BWRAPI\<game PID>\` | `bwrapi_bwapi.mode`(sync 또는 async), `bwrapi_bwapi.ai`(x86 게임이 적재할 봇), server 로그 `bwrapi_bwapi.log`, 게임 안 DLL의 로그 `bwrapi.log` | 모든 `run`. server가 시작하면 끝난 게임의 폴더를 지운다. |
| 봇의 [작업 폴더](#작업-폴더) | 실행 로그 `<product_id>.run.jsonl`과 loader 출력 `<product_id>.run.jsonl.<game PID>.loader` | AIModule이나 TournamentModule의 모든 `run`([정확한 위치](#실행-확인과-결과-읽기)) |

패키지가 설치된 폴더에는 아무것도 쓰지 않는다. StarCraft 폴더는 그 폴더가 봇의 작업 폴더일 때만 파일이 생긴다. `--directory` 없이 `bwapi-data\AI`에 둔 DLL이 그런 경우다. 작업 폴더에 쓸 수 없으면 `run`이 `cannot open the run log`로 멈춘다. `--log`로 다른 곳의 파일을 지정할 수 있다. 실행 중인 게임에 붙을 때는 `CSettings.json`을 건드리지 않는다.

게임이 도는 중에 launcher가 강제로 끝나면(작업 관리자, 닫힌 터미널) 설정이 바로 돌아오지 않는다. 다음 명령으로 되돌린다.

```powershell
bwrapi-launcher restore
```

설정을 되돌렸는지, 되돌릴 것이 없는지, 아직 도는 launcher에 맡겼는지를 출력한다. `--json`을 주면 `{"ok": true, "status": "restored"}`(또는 `"nothing"`, `"running"`)를 출력한다. 다음 `run --game`도 강제로 끝난 launcher가 남긴 것을 되돌린다.

## 용어

- **product**: launcher가 실행할 수 있는 봇 항목 하나. AIModule DLL, AIModule이 딸린 TournamentModule, client(스스로 연결하는 프로그램) 중 하나다. 명령줄의 DLL 경로는 기본 설정의 product이고, [products 파일](#products-파일)은 설정이 있는 product를 나열한다.
- **loader**: `bwrapi-aimodule-loader.exe`(또는 `bwrapi-tournament-loader.exe`). x64 게임에서 AIModule DLL이나 client 옆의 TournamentModule을 실행하는 x86 프로세스다. [봇이 도는 곳](#봇이-도는-곳)을 본다.
- **sync / async**: sync 모드(BWAPI처럼 기본값)에서는 게임이 매 frame 봇을 기다린다. async 모드에서는 기다리지 않고, 봇의 명령은 봇이 답한 뒤 첫 frame에 실행된다.

## 명령과 옵션

| 명령 | 하는 일 |
|---|---|
| `doctor [target]` | 아무것도 시작하지 않고 봇의 파일을 검사한다. 실행 중인 StarCraft 프로세스를 PID, 비트 수(x64 또는 x86), BWAPI server가 들어 있는지, 로그와 함께 나열한다. target이 없으면 server 파일만 검사한다. target으로 준 DLL은 AIModule로 검사하고, TournamentModule은 product의 `tournament_module`로 검사한다. client 프로그램의 `.exe`는 server를 스스로 찾으므로 검사하지 않는다. 이때 `doctor`는 server 파일을 검사하고 게임을 나열한다. 검사가 통과하면 종료 코드 0, 아니면 2다. |
| `run [target]` | server를 게임에 넣고 봇을 시작한다. target이 없으면 봇은 `bwapi.ini`가 지정한 것이다(`ai`와 `tournament` 키). `ai` 키가 없으면 server만 넣고, `tournament` TournamentModule을 client 옆에 둔다. |
| `list` | `--config`의 product를 나열한다. |
| `restore` | launcher가 강제로 끝난 뒤 창 설정을 되돌린다(위를 본다). |

target은 AIModule DLL 경로 또는 `--config`의 `product_id`다.

| 옵션 | 뜻 |
|---|---|
| `--process-id <PID>` | 쓸 실행 중인 게임. StarCraft가 둘 이상 돌 때 필요하다. |
| `--game <StarCraft.exe>` | 실행 중인 게임을 쓰지 않고 이 게임을 켠다. `--process-id`와 함께 쓸 수 없다. |
| `--multi-instance` | `--game`과 함께: 이미 도는 게임 옆에서 새 게임을 켠다. 없으면 다른 StarCraft가 돌 때 `--game`은 켜기를 거절한다. 새 게임이 바로 끝나기 때문이다([메시지](../../docs/TROUBLESHOOTING.ko.md#게임이-시작하자마자-닫힌다)). |
| `--mode sync\|async` | product의 `mode` 대신 쓸 server 모드. |
| `--directory <folder>` | 봇의 작업 폴더. `bwapi-data`가 있는 폴더다([작업 폴더](#작업-폴더)). |
| `--debug` | target이 없을 때: `ai` 대신 `bwapi.ini`의 `ai_dbg`를 쓴다. |
| `--config <products.json>` | products 파일. |
| `--json` | 결과를 JSON으로 출력한다. |
| `--log <file>` | 실행 로그 경로(JSON lines). |

`--process-id`, `--game`, `--multi-instance`, `--debug`, `--log`는 `run`의 옵션이다. `doctor`, `list`, `restore`는 이 옵션을 무시하지 않고 거절한다.

### 종료 코드

- `run`은 기다린 대상의 종료 코드를 돌려준다. 기다린 대상은 loader(실패한 loader의 코드는 [BWAPI 4.4에서 옮기기](PORTING.ko.md#시작하지-않을-때)에 있다)이거나, loader가 돌지 않을 때 `--game`으로 켠 게임이다. server를 게임에 넣기만 하고 기다리지 않았으면 0을 돌려준다.
- 2: launcher 오류. 잘못된 target이나 products 파일, 시작 실패, launcher 자신의 파일 누락, `doctor` 검사 실패가 해당한다.
- 130: Ctrl+C로 멈췄다. launcher가 켠 loader는 함께 끝난다. `--game`이면 launcher는 창 설정을 되돌리려고 게임이 끝날 때까지 기다리며 `press Ctrl+C again to restore it now`를 출력한다. Ctrl+C를 한 번 더 누르면 게임이 도는 채로 설정을 바로 되돌린다.

예(내 StarCraft 설치 경로를 쓴다):

```powershell
bwrapi-launcher run C:\Bots\MyBot.dll --mode async
bwrapi-launcher run C:\Bots\MyBot.dll --game "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
bwrapi-launcher run --game "C:\Program Files (x86)\Battle.net\StarCraft\x86\StarCraft.exe" --multi-instance
bwrapi-launcher --config products.json run my-bot --process-id 1234
```

## 봇이 도는 곳

64비트 프로세스는 32비트 DLL을 적재할 수 없고, BWAPI 4.4 AIModule DLL은 모두 32비트다. 그래서 봇이 도는 곳은 게임의 비트 수에 따라 다르다. `doctor`가 실행 중인 각 게임의 비트 수를 보여 준다. 64비트 게임은 `StarCraft\x86_64\StarCraft.exe`, 32비트 게임은 `StarCraft\x86\StarCraft.exe`다.

| | x86 게임 | x64 게임 |
|---|---|---|
| AIModule DLL을 실행하는 쪽 | 게임 자신이 자기 프로세스에서, BWAPI처럼 | loader. server에 연결된 별도의 x86 프로세스 |
| 봇이 시작하는 때 | **다음** 경기가 시작할 때. 메뉴에서 launcher를 실행한다. 경기가 이미 진행 중이면 다음 경기까지 아무 일도 없다. | loader가 연결되는 즉시. 경기 도중에도 된다 |
| 주입한 뒤 `run`이 하는 일 | 바로 끝난다(`--game`이면 게임이 끝날 때) | loader가 끝날 때까지 기다린다 |
| 작업 폴더(`bwapi-data\read`와 `write`용) | 게임의 것: `--game`으로 켠 게임은 `StarCraft.exe`가 있는 폴더, Battle.net에서 켠 게임은 Battle.net이 정해 준 폴더(server 로그가 경기 시작 때 알려 준다) | product의 [작업 폴더](#작업-폴더) |
| 봇이 시작했는지 보는 법 | 경기 시작 때 server 로그에 `[bwapi44] working folder <folder>`가 있다. 시작하지 못한 봇은 게임에 `ERROR: Failed to load the AI Module`을 보여 준다 | server 로그에 `[bwapi44] client connected`가 있다 |
| 봇의 콘솔 출력이 가는 곳 | `bwapi.ini`의 `console_*_on_startup` 키가 `TRUE`이면 콘솔 | launcher의 콘솔과 `<run log>.<game PID>.loader` |

client 프로그램과 Python 봇은 두 비트 수에서 같은 방식으로 server에 연결한다. BWAPI 4.4와의 차이는 [BWAPI 호환](BWAPI-COMPATIBILITY.ko.md#차이의-자세한-내용)에 있다.

## `run`이 하는 일

1. **파일을 검사한다**(`doctor`와 같은 검사). loader가 각 module DLL을 살펴본다(`--check`). DLL이 있는지, `gameInit`과 `newAIModule`이 있는 32비트 DLL인지, 필요한 DLL이 설치돼 있는지 본다. 실패한 DLL에는 `run`이 이유와 함께 `[Warning]` 줄을 출력하고(`--json`이면 `exit_code`가 loader 자신의 코드인 `Warning` 이벤트, [코드](PORTING.ko.md#시작하지-않을-때)) 계속 진행한다. BWAPI가 적재할 수 없는 module을 두고 계속 가는 것과 같다. 게임에 `ERROR: Failed to load the AI Module`이 뜨고 경기는 봇 없이 진행된다. server, `bwrapi.dll`, loader 파일이 없으면 게임을 켜기 전에 `run`이 멈추고 `[FAIL]` 줄을 출력한 뒤 2를 돌려준다.
2. **게임을 고른다.** 기본은 실행 중인 StarCraft가 하나뿐일 때 거기에 붙는다. 없거나 둘 이상이면 실패한다. `--game`이면 그 `StarCraft.exe`를 켜면서 `bwrapi.dll`을 함께 적재한다.
3. **모드를 쓴다.** `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi_bwapi.mode`에 `sync` 또는 `async`를 쓴다. server는 client가 연결될 때마다 이 파일을 읽는다. loader는 AI module을 돌린다고 server에 직접 알리고, 그러면 BWAPI가 module에 주는 것처럼 플레이어 값(동맹, 종족, 플레이어 종류, 시작 위치)을 매 frame의 값 그대로 받는다. client 프로그램은 경기 시작 때의 값을 받는다([자세히](BWAPI-COMPATIBILITY.ko.md#플레이어-값-모듈과-client)).
4. **`bwrapi.dll`과 BWAPI server를 게임에 넣는다.** 게임의 비트 수에 맞는 파일이다. 이미 그것들이 있는 게임은 자기 server를 유지한다. launcher가 켠 게임이 끝나거나 server를 넣을 수 없으면 launcher가 그 게임을 닫고 이유를 출력한다.
5. **봇을 시작한다.**
   - AIModule 또는 TournamentModule, x86 게임: module 경로를 같은 폴더의 `bwrapi_bwapi.ai`에 쓰고, server가 다음 경기 시작 때 적재한다.
   - TournamentModule이 있는 client product: 그 경로를 `bwrapi_bwapi.ai`에 쓴다. x86 게임은 client 옆에서 적재한다. x64 게임에서는 `run`이 tournament loader를 심판으로 시작한다(`--pid <game PID>`, module 없음). 이 loader는 server가 경기 시작마다 알려 주는 TournamentModule을 적재하고, `run`은 loader를 기다리듯 이것을 기다린다.
   - AIModule 또는 TournamentModule, x64 게임: 작업 폴더에서 `--pid <game PID>`로 loader를 시작해 이 게임에만 연결하게 하고 기다린다. loader가 0이 아닌 코드로 끝나면 `run`은 loader의 메시지와 함께 `[Failed]`를 출력하고 그 코드를 돌려준다.
   - client product: 더 하는 일이 없다. client 프로그램을 직접 시작하거나, Python 봇이면 `bwrapi-run bot.py`를 실행한다.

   server에 적재할 module을 주지 않는 실행(TournamentModule 없는 client product, `bwrapi-run --inject`, loader가 module을 돌리는 x64 게임)은 `bwrapi_bwapi.ai`를 앞선 `run`이 쓴 그대로 둔다. 그래서 그 게임에 넣은 TournamentModule은 다음 경기들에도 남는다.

`--game`이면 loader가 끝난 뒤에도 `run`은 창 설정을 되돌리려고 게임이 끝날 때까지 기다린다. 그 게임이 끝나면 launcher는 server를 아직 기다리는 loader도 끝낸다.

`--game`으로 켠 게임은 StarCraft: Remastered의 확장된 유닛 한도(유닛 3400, bullet 400)로 돈다.

server DLL은 게임이 끝날 때까지 적재된 채로 있다. 교체하려면 먼저 게임을 닫는다.

## 작업 폴더

작업 폴더는 loader가 봇을 돌리는 **x64 게임**에서만 중요하다. 봇의 상대 경로(`bwapi-data\read`, `bwapi-data\write`)를 찾는 곳이며, BWAPI에서 Brood War 폴더가 하던 일이다. x86 게임은 봇을 게임 자신의 작업 폴더에서 돌린다([봇이 도는 곳](#봇이-도는-곳)).

| 봇이 오는 곳 | 작업 폴더 |
|---|---|
| 명령줄의 DLL 경로 | 명령을 어느 폴더에서 실행하든 DLL이 있는 폴더 |
| `bwapi.ini`의 `ai` 키(target 없는 `run`) | `StarCraft.exe`가 있는 폴더 |
| products 파일 | product의 `directory` |
| 위 어느 것이든 `--directory <folder>`를 주면 | 그 폴더 |

그래서 `bwapi-data\AI` 안에 둔 DLL은 `bwapi-data`가 있는 폴더를 `--directory`로 줘야 한다.

```powershell
bwrapi-launcher run C:\Bots\MyBot\bwapi-data\AI\MyBot.dll --directory C:\Bots\MyBot
```

## bwapi.ini

BWAPI server는 `StarCraft.exe` 옆의 공식 `bwapi-data\bwapi.ini`(또는 환경 변수 `BWAPI_CONFIG_INI`가 가리키는 파일)를 읽는다. `BWAPI_CONFIG_<SECTION>__<KEY>`는 키 하나를 덮어쓴다. 이 파일이 메뉴, 속도와 seed 덮어쓰기, 리플레이 저장, 창을 정한다. 키는 [bwapi.ini](../../docs/BWAPI-INI.ko.md)에 있고, server와 launcher만 읽는 키는 [BWAPI 호환](BWAPI-COMPATIBILITY.ko.md#bwapiini)에 있다. launcher는 같은 파일에서 다음 키를 읽는다.

- `[ai] ai`(`--debug`이면 `ai_dbg`)와 `tournament`: target 없는 `run`의 봇. 쉼표 목록이면 게임의 인스턴스 번호에 해당하는 항목을 쓴다. 인스턴스 번호는 server가 열릴 때 도는 StarCraft 프로세스의 수이고 이 게임도 센다. 상대 경로는 게임의 `LoadLibrary`가 먼저 찾는 `StarCraft.exe`의 폴더에서 센다. `--directory`는 작업 폴더만 정한다. 명령줄의 target은 이 키들을 대신한다.
- `[config] console_*`: `console_attach_on_startup`, `console_alloc_on_startup`, `console_attach_auto`, `console_alloc_auto` 중 하나라도 `TRUE`이면 loader의 출력(봇이 `cout`과 `cerr`에 쓰는 것)이 launcher의 콘솔에 나온다. 뒤의 둘은 기본값이 `TRUE`다. `--json`이면 출력은 `<run log>.<game PID>.loader`로만 간다.
- `[starcraft] sound = OFF`: `--game`으로 켠 게임이 소리 없이 시작한다.
- `[window] windowed = ON`: `--game`으로 켠 게임이 창으로 시작한다([바뀌는 것](#launcher가-내-pc에서-바꾸는-것)).

## products 파일

봇 여러 개의 설정을 보관하거나 client나 TournamentModule product를 실행하려면 products 파일을 쓴다. 파일에는 `"schema_version": 1`과 `products` 배열이 있다.

```json
{
  "schema_version": 1,
  "products": [
    {"product_id": "my-bot", "module": "C:\\Bots\\MyBot.dll"}
  ]
}
```

봇 종류별 가장 작은 항목:

| 봇 종류 | 항목 |
|---|---|
| AIModule DLL | `{"product_id": "my-bot", "module": "C:\\Bots\\MyBot.dll"}` |
| client 프로그램(또는 Python 봇) | `{"product_id": "my-client", "entrypoint": "client"}` |
| TournamentModule이 있는 AIModule | `{"product_id": "my-tm", "entrypoint": "tournament", "module": "C:\\Bots\\MyBot.dll", "tournament_module": "C:\\Bots\\Tournament.dll"}` |
| TournamentModule이 있는 client | `{"product_id": "my-client-tm", "entrypoint": "client", "tournament_module": "C:\\Bots\\Tournament.dll"}` |

예제 파일이 패키지에 들어 있다. `--config` 없이 `bwrapi-launcher list`를 실행하면 그 경로를 출력한다. 복사해서 복사본을 고친다.

```powershell
Copy-Item <the printed path> .\products.json
bwrapi-launcher --config products.json list
bwrapi-launcher --config products.json doctor sample-bwapi-ai
```

product에는 다음 필드가 있다.

| 필드 | 뜻 |
|---|---|
| `product_id` | `run`과 `doctor`에 넘기는 이름(필수) |
| `name` | 표시 이름 |
| `entrypoint` | `aimodule`(기본값), `client`, `tournament` |
| `module` | AIModule DLL(`aimodule`, `tournament`) |
| `tournament_module` | TournamentModule DLL(`tournament`, 또는 client 옆에서 하나 돌리려면 `client`) |
| `directory` | [작업 폴더](#작업-폴더) |
| `mode` | `sync`(기본값) 또는 `async` |
| `process_id` | 붙을 게임 |
| `game_settings` | `--game`으로 켠 게임을 위해 `CSettings.json`에 쓰는 키. 예: `{"ShowFPS": true, "music": 0}`. 값은 boolean, 숫자, 문자열이다. |
| `server_x64`, `server_x86`, `loader` | 기본값이 아닌 server나 loader 파일 |
| `required_files` | `doctor`가 더 검사할 파일 |

이 표에 없는 필드는 무시하고, launcher가 그 필드를 알리는 경고 한 줄을 출력한다.

entrypoint별로:

- `aimodule`: `module`을 정한다. x64 게임은 loader에서 돌린다.
- `client`: `module`과 `loader`가 없다. `run`은 server를 넣고 끝난다. `tournament_module`이 있으면 TournamentModule이 client 옆에서 돈다(x64 게임에서는 `run`이 시작하고 기다리는 tournament loader에서).
- `tournament`: `module`과 `tournament_module`을 정한다. tournament loader는 저절로 고른다. DLL 만들기: [TournamentModule 만들기](PORTING.ko.md#tournamentmodule-만들기).

상대 경로 `module`, `tournament_module`, `directory`는 products 파일이 있는 폴더에서 센다. 상대 경로 `server_x64`, `server_x86`, `loader`, `required_files`는 product의 `directory`에서 센다. 파일이 없으면 `doctor`가 필드와 찾아본 전체 경로를 알려 준다.

기본적으로 launcher는 x64와 x86 server(와 product가 필요로 하는 loader)가 모두 있는 첫 번째 위치에서 server와 loader 파일을 가져온다. 소스 체크아웃에서는 `cargo xtask build` 출력(`build\bwapi`와 `build\bwapi-x86`), 아니면 패키지의 `bwrapi_bwapi\bin\x64`와 `bwrapi_bwapi\bin\x86`이다. 각 비트 수의 `bwrapi.dll`과 `bwrapi-inject.exe`는 server가 어느 폴더에 있든 `bwrapi` 패키지(`bwrapi.native.dll_path`와 `injector_path`)에서 가져온다. 없는 것이 있으면 `doctor`가 알려 준다.

## 실행 확인과 결과 읽기

`run`은 각 단계를 `[Phase] pid=N reason`으로 출력하고, `[Injected]` 뒤에 아래 두 로그의 경로를 출력한다.

- `Injected`는 server가 게임에 들어갔다는 뜻이다.
- `Running`은 loader 프로세스가 시작했다는 뜻이다.
- 둘 다 봇이 연결됐다거나 봇의 명령이 동작한다는 뜻이 아니다.

로그:

- **게임 안 DLL 로그**: `%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log`. 놓지 못한 코드 패치, `auto_menu`, `save_replay`, relay, LAN 터널이 기록된다. 파일은 게임 프로세스마다 새로 시작한다.
- **server 로그**: 같은 폴더의 `bwrapi_bwapi.log`. 연결된 봇은 `[bwapi44] client connected mode=sync`(또는 `mode=async`)로 나타나고, loader가 봇을 돌리면 그 뒤에 ` module`이 붙는다. server가 실행하지 않은 명령은 `[command] status=not_executed reason=<reason> frame=<n>`으로 나타난다. 처음 32개는 하나씩, 그 뒤로는 256번째마다 기록한다. 실행된 명령은 기록하지 않는다.
- **실행 로그**: 단계마다 JSON 한 줄. 실행할 때마다 이어 쓴다. 기본은 `<working folder>\<product_id>.run.jsonl`이다. `--directory` 없이 명령줄에 준 DLL이면 `<DLL folder>\<DLL name without .dll>.run.jsonl`이다. client product와 `bwapi.ini`가 지정한 봇은 임시 폴더(`%TEMP%`)에 있다. `--log`로 다른 경로를 정한다.
- **loader 출력**: 실행 로그 경로에 `.<game PID>.loader`를 붙인 파일(x64 게임). 같은 봇이 게임 둘에서 돌면 파일 둘이 생긴다.

봇이 잘 두는지는 게임에서만 보인다. frame, 경제, 유닛을 지켜본다. 무언가 실패하면 [문제 해결](../../docs/TROUBLESHOOTING.ko.md)을 본다.
