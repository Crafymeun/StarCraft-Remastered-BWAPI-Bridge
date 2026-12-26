# BWRAPI 구조와 변경 규칙

[English](ARCHITECTURE.md)

게임 안 DLL은 게임 스레드의 frame 경계에서 게임 상태를 한 번 읽어 표로 게시하고, 명령도 같은 경계에서 실행한다.

저장소에는 버전이 하나인 제품 둘이 있다. 핵심은 `bwapi/` 밖의 전부다: C ABI를 가진 `bwrapi.dll`, 주입기, Python(`bwrapi`)·.NET(`BwrApi.Client`) 바인딩. BWAPI 4.4 호환은 `bwapi/`다: 게임 안 BWAPI server, x86 loader, Python 패키지 `bwrapi-bwapi`. `bwapi/`는 공개 C ABI(`bwrapi.h`와 게임 안의 `bwrapi.dll`)로만 핵심에 기대고, 핵심은 `bwapi/`의 어느 것도, BWAPI 소스도 없이 빌드·시험된다. `bwapi.ini`의 동작(메뉴, seed, 리플레이 이름, 창, relay)은 핵심에 있다. launcher와 래더도 쓰기 때문이다.

규칙이 있는 곳:

- **엔진 표**(`crates/engine`)는 게임의 값을 BWAPI 번호 체계(유닛 종류·order·tech·upgrade)로 담는다. 게임 원값과 BWAPI의 뜻이 다른 몇 열은 모든 소비자가 같은 값을 읽도록 BWAPI의 뜻을 따른다. Units의 `completed` 열(Zerg 변태 order 중인 유닛은 완성이 아니다. 게임 자체 플래그는 `raw_completed`), 지도의 walkable(맵 아래쪽 가장자리를 walkable로 보지 않는 BWAPI `Map::walkable`), 유닛의 transport, 모든 Hatchery·Lair·Hive의 larva 타이머, interceptor에만 주는 carrier, 플레이어의 경기 시작 참가 여부가 그렇다.
- **BWAPI server**(`bwapi/`)는 봇이 `GameData`에서 보는 값을 정하는 BWAPI 4.4 규칙을 모두 가진다. 정보 가리기, 모르는 값의 BWAPI 기본값, player ID, 사건, 지연 보정, 명령 검사, 명령 최적화가 여기 있다. 나머지 소비자는 표나 `GameData`를 읽기만 한다.
- **Python client**(`bwapi/python/bwrapi_bwapi`)는 공식 client가 `GameData`에서 스스로 계산하는 것(`can*`, `hasPath` 등)만 같은 방식으로 계산한다.

공개 API 사용법은 [C-ABI.md](C-ABI.md)와 [PYTHON.md](PYTHON.ko.md), 봇은 [bwapi/docs/PYTHON.md](../bwapi/docs/PYTHON.ko.md)에, `bwapi.ini` 키는 [BWAPI-INI.md](BWAPI-INI.ko.md), BWAPI와의 차이는 [BWAPI-COMPATIBILITY.md](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md)에 있다.

## 1. 구성과 소유

| 구성 | 소유하는 것 |
|---|---|
| `crates/layout` | SCR 레코드 크기·필드 오프셋·BWGame 안 오프셋(`bwgame`)·명령 크기표·모듈 RVA·판 식별(`Layout::{X64,X86}`)의 유일한 원천. 다른 구성은 SCR 오프셋과 레코드 크기를 적지 않는다 |
| `crates/memory`, `crates/engine` | 프로세스 메모리 읽기(게임 안 직접 읽기·ReadProcessMemory), 해독, source별 열 표, 명령 인코딩 |
| `crates/casc` | 게임 설치 폴더의 데이터 파일(CASC)을 이름으로 읽기(그리기에 쓰는 비트맵 글꼴) |
| `crates/protocol` | 게임 안 DLL과 게임을 쓰는 프로그램이 함께 지키는 약속: 공유 블록(상태·명령 lane·요청 mailbox)과 그 이름, ABI가 게임 안 DLL에 넘기는 값, 게임 창을 알아보는 법 |
| `crates/client` | 게임 자기 코드 밖에서 게임에 닿기: `bwrapi.dll`과 함께 시작, 주입, 창에 키·마우스 게시, 게임 안 DLL이 공유하는 블록 열기, 웹 패널 |
| `crates/game`, `crates/ffi` | `bwrapi.dll`: 게임 안에서 도는 코드인 frame hook·게시·명령 실행(`game`)과 공개 C ABI 1.0·헤더/바인딩 생성(`ffi`). ffi의 세션은 자기 프로세스의 게임 안 DLL(`platform/in_game.rs`)과 밖에서 게임 프로세스(`platform/outside.rs`)에 닿는다 |
| `python/bwrapi/` | ABI 1.0 바인딩(`native`) |
| `dotnet/` | ABI 1.0 .NET 바인딩 `BwrApi.Client`와 그 xUnit 시험 |
| `examples/` | C ABI 예제(C, Python, C#) |
| `xtask/` | 핵심, `bwapi/`, 또는 둘 다의 `cargo xtask build`·`test`·`package` |
| `bwapi/server/`, `bwapi/loader/` | 게임 안 BWAPI 4.4 server `bwrapi_bwapi.dll`(표 → `GameData`, 공유 메모리·파이프, 게임 안 AIModule·TournamentModule 적재, draw shape → `bwr_draw`)와 x64 게임용 x86 loader([6절](#6-bwapi-44-경로), 폴더는 [bwapi/README.md](../bwapi/README.ko.md#폴더)) |
| `bwapi/python/bwrapi_bwapi/` | BWAPI 4.4 client, launcher |

```mermaid
flowchart LR
    subgraph GAME[StarCraft 프로세스]
      HK[frame hook: 게임 스레드] --> RD[engine: 직접 읽기·해독]
      RD --> PB[게시 frame 표]
      RING[명령 lane] --> EX[frame 경계 명령 실행]
      PB --> SV[bwrapi_bwapi.dll: GameData 채우기]
      SV --> RING
    end
    SV <-->|공유 메모리·파이프| BOT[AIModule·client·Python 봇]
    PB --> APP[bwr_open 소비자: HUD·AI]
    APP -->|bwr_submit| RING
```

### 지원하는 게임 판

판은 주 모듈의 두 값, 이미지 크기와 PE 머리의 빌드 시각으로 알아본다. 두 값을 `Layout::SUPPORTED`(`crates/layout`)의 항목마다 비교하고, 맞는 판이 없으면 찾은 값을 담아 `UnsupportedBuild`로 실패한다.

게임 판은 비트 수마다 `Layout` 값 하나다(`Layout::X64`, `Layout::X86`). 판은 그 값이 `Layout::SUPPORTED`에 있는 동안만 지원되므로, 옛 값을 새 값 옆에 그대로 두면 옛 게임도 계속 지원된다.

새 게임 판을 더하려면:

1. `crates/layout/src/lib.rs`에 그 판의 `Layout` 값을 만든다. `module_size`(이미지 크기), `build_timestamp`, `build_name`, 그리고 같은 비트 수의 기존 값에 있는 모든 RVA·레코드 크기·필드 오프셋을 새 실행 파일에서 다시 찾아 넣는다([방법](#새-판의-값-찾기)). 각 값을 `Layout::SUPPORTED`에 올린다. 배열의 길이는 그 타입의 일부이므로 컴파일러가 함께 바뀌어야 할 곳을 알려 준다.
2. BWGame 객체 안 오프셋은 `Layout.bwgame`(`BwgameLayout`)이다. 지원하는 두 판은 오프셋이 같아서 같은 `BwgameLayout::BUILD_13515`를 가리킨다. 새 판은 오프셋을 확인한 뒤 자기 값을 둔다.
3. 패치·hook 코드만 읽는 값: `code_sites`(match 루프 step, trigger 실행이 받는 frame 시간, leave 호출), `turn_seam`(게임 turn 전송 함수들), 그리고 함께 `leave`(떠난 플레이어의 turn을 위한, 게임의 대기 중인 이탈 표와 그것을 적용하는 호출), `resource_writes`(플레이어의 미네랄·가스를 바꾸는 명령)와 `crt_clock_returns`(seed 지정이 읽는 시계의 호출자).
4. x64와 x86은 같은 코드를 지난다. `#[cfg]` 분기는 hook 같은 모듈 단위 코드에만 있다.
5. 확인: `cargo xtask test`는 레이아웃 시험(판 식별에는 두 값이 모두 필요함, 지원하는 판이 서로 다름, 비트 수별 포인터 해독, 레코드·union 모양, 명령 길이)을 돌린다. 이 시험은 값들이 서로 맞는지만 보고 게임에 맞는지는 보지 않는다. 그것은 새 판의 게임이 있어야 한다. `bwr_open`이 `BWR_UNSUPPORTED_BUILD` 없이 열어야 하고, 예제로 읽고 명령한다: 표([abi_read_units.py](../examples/python/abi_read_units.py)), 명령([submit_move.c](../examples/c/submit_move.c)), 로비와 메뉴([abi_lobby.py](../examples/python/abi_lobby.py), [abi_menu.py](../examples/python/abi_menu.py)), 그리기([in_game_module.c](../examples/c/in_game_module.c)), BWAPI 봇([bot.py](../bwapi/examples/bot.py)).
6. 판을 적은 문서: `README.md`(첫머리와 요구 사항), `bwapi/README.md`, `python/README.md`, `bwapi/python/README.md`, `docs/FAQ.md`, `docs/BUILDING-TOOLS.md`, [TROUBLESHOOTING.md](TROUBLESHOOTING.ko.md#게임-판이-지원되지-않는다)의 오류 문구와 각각의 한글판(`<이름>.ko.md`), 그리고 `llms.txt`, `package/README.txt`, `bwapi/package/README.txt`, [CHANGELOG](../CHANGELOG.md). 새 판은 새 BWRAPI 릴리스에 담아 낸다([CONTRIBUTING.md, 릴리스](../CONTRIBUTING.ko.md#릴리스)).

### 새 판의 값 찾기

이 저장소에는 값을 찾아 주는 도구가 없다. 코드에 스캐너도 시그니처 검색도 없고, 레이아웃 시험은 값들이 서로 맞는지만 비교한다. 기준은 이미 지원하는 판이다. 새 실행 파일도 같은 게임이므로, 지원하는 판의 같은 값이 가리키는 것(같은 표, 레코드 필드, 함수, 명령어)을 새 실행 파일에서 찾아 값을 얻고, 새 판의 게임이 그 값으로 하는 동작으로 확인한다. 종류별로:

| 값 | 무엇인가 | 틀린 값을 무엇이 보여 주는가 |
|---|---|---|
| `module_size`, `build_timestamp` | 게임 주 모듈의 이미지 크기와 빌드 시각(`TimeDateStamp`). BWRAPI가 거부한 새 판의 게임은 `unsupported game build (image size <hex>, build time <hex>)`로 두 값을 알려 주므로 따로 찾지 않는다 | `Layout::detect`는 두 값이 모두 맞아야 판을 받는다. 틀리면 그 판은 계속 거부된다 |
| 데이터 주소와 레코드 배치: 표·스칼라의 모듈 RVA, 레코드 크기, 필드 오프셋(`cunit`, `players`, `map`, `scalars`, `stage`, `dialogs` 등)과 `bwgame` | 게임이 표나 값을 두는 곳(모듈 기준 주소)과 레코드 안 필드 위치 | 단위 시험은 아니다. 그 모양 시험은 틀린 값에도 서로 맞는다. 새 판의 게임이 보여 준다. `bwr_open`이 틀리거나 알 수 없는 칸을 주고, 5단계의 예제가 그것을 읽는다 |
| 함수 RVA(`crates/layout/src/function.rs`의 `function`, `entry`, `handler`) | 게임 함수의 주소와, Rust 타입에 적은 시그니처의 호출 규약·인자 타입 | 호출 전에 주소를 검사하는 것은 없다. 틀린 주소는 엉뚱한 코드를 실행한다. 그 함수를 부르는 명령과 요청이 게임에서 보여 준다(5단계) |
| 코드 지점(`code_sites`, `resource_writes`, `turn_seam`, `leave`, `crt_clock_returns`) | 코드 패치가 jump로 바꾸는 명령어의 주소, turn 전송·이탈 표·시계의 함수와 호출자 | 패치는 그 주소의 온전한 명령어들로 만들고, 명령어 경계가 아니거나 명령어를 옮길 수 없으면 거부한다. 모든 지점을 넣거나 하나도 넣지 않으며, 그러면 게임은 코드 패치 없이 돈다(`BWR_CAP_EVERY_FRAME`이 서지 않는다). 경계이지만 맞는 명령어가 아닌 주소는 이 검사를 지나며, 패치가 도는 게임에서만 드러난다 |

## 2. 읽기와 frame

### 주입

게임 안 DLL은 게임이 실행 중일 때(`bwr_inject`) 또는 BWRAPI가 게임을 켜는 도중에(`bwr_start`, [5절](#5-시작-단계-로비-요청)) 들어간다. 게임 창의 첫 메시지부터는 경로가 하나다. 거기서 frame hook을 설치한다.

- **비트 수**: hook DLL은 비트 수가 같은 프로세스에만 들어가고, 그 DLL을 읽어 hook을 거는 프로세스도 비트 수가 같아야 한다. 그래서 x64·x86 배포물은 비트 수별 폴더에 `bwrapi.dll`과 같은 비트 수의 `bwrapi-inject.exe`를 둔다(BWAPI zip은 server도). 게임의 비트 수(`IsWow64Process`)가 자기와 다르면 `bwr_inject`는 넣을 DLL 옆의 `bwrapi-inject.exe`에 같은 인자를 넘기고, 그 프로세스가 hook을 건다. launcher는 패키지 `bwrapi`에서 게임 비트 수의 `bwrapi.dll`을 게임에 넣은 뒤, 같은 패키지의 같은 비트 수 `bwrapi-inject.exe`로 그 비트 수의 server를 넣는다. 게임이 이미 `bwrapi.dll`을 돌리므로 server 폴더에는 `bwrapi.dll`이 필요 없다. 읽기는 다르다. 32비트 프로세스는 64비트 프로세스의 모듈 목록을 읽을 수 없으므로 x86 프로그램이 x64 게임을 `bwr_open`하면 `BWR_UNSUPPORTED`가 오고 메시지가 64비트 프로세스에서 열라고 알려 준다. 이 때문에 NuGet 패키지도 `runtimes/win-x64/native`·`runtimes/win-x86/native`의 `bwrapi.dll` 옆에 주입 프로그램을 담는다.

### frame hook

- **frame 진행**: 게임이 다음 frame 번호를 쓰는 명령이 실행되기 전에 frame 콜백을 부른다(자원 페이지의 쓰기 fault로 그 명령을 옮겨 실행한다. [수리·환불 합계](#수리환불-합계) 참고). 코드 패치가 걸린 게임에서는 대신 match 루프의 모든 step이 콜백을 부른다([코드 패치](#코드-패치) 참고). 그래서 loop 한 번에 frame이 몇 개 돌든 빠지지 않는다.
- **감시 스레드**: 감시 스레드가 250 µs마다 살핀다. frame 번호가 바뀌면 게임 창에 메시지를 보내고, 게임 스레드가 그 메시지를 대기열에서 꺼낼 때 DLL이 받아(그 스레드의 메시지 hook, 어떤 루프가 먼저 dispatch하면 창 procedure) 거기서 frame 콜백을 실행한다. 코드 패치가 걸린 게임에서는 match loop의 step이 경기의 frame과 명령을 맡는다: step이 오는 동안 창 procedure는 경기를 step에 맡기고, 감시 스레드는 메뉴·요청·보낸 turn만 2 ms마다 살핀다.
- 콜백이 도는 동안 **게임은 기다린다**.
- **콜백 해제**: 다른 스레드에서 콜백을 지우거나 바꾸면(`bwr_close`도) 그 콜백의 진행 중인 호출이 끝난 뒤에 돌아오고, 그 뒤로는 불리지 않는다. 한 바퀴는 부를 등록을 한 단어에 적은 뒤 목록이 바뀌었는지 보고, 변경은 목록을 바꾼 뒤 그 단어를 읽으므로 둘 중 하나는 반드시 상대를 본다. 콜백 안에서 한 변경은 기다리지 않는다.
- **loop 콜백**: 게임이 frame을 진행하지 않을 때(메뉴, 일시정지, 끝난 리플레이)는 감시 스레드가 메뉴에서는 10 ms마다 loop 콜백을 한 번 돌린다(`crates/game/src/hook.rs`의 `LOOP_EVERY_MS`). 일시정지된 경기·일시정지된 리플레이·끝난 리플레이에서는 게임 속도의 frame 시간마다 한 번 보낸다(게임 자신의 일시정지 루프가 도는 박자와 같다). 주기는 QPC 시계로 잰다(대기 타이머가 요청한 것보다 드물게 깨어나기 때문이다). 경기가 일시정지됐거나 다른 플레이어의 turn을 250 ms 넘게 기다리는 동안은 50 ms마다, 그리고 일시정지가 시작되거나 끝난 다음 pass에서 frame을 다시 게시한다. 코드 패치가 걸린 게임은 일시정지 중 50 ms가 지난 뒤의 첫 정지 pass에서 게시한다. 코드 패치가 걸린 게임에서 match 루프가 도는 동안은 step마다 스스로 pass가 돌아 감시 스레드는 loop pass를 보내지 않는다([코드 패치](#코드-패치) 참고).
- **입력 콜백**: 플레이어가 게임 창에 보내는 마우스·키 메시지를 게임이 처리하기 전에 창 procedure가 게임 스레드에서 입력 콜백(`bwr_input_callback_set`)에 먼저 주고, 콜백이 가져간 메시지는 게임에 넘기지 않는다. frame·loop 콜백이 도는 중에 온 메시지는 콜백 없이 그대로 게임에 간다.

### 함수 포인터 칸

게임은 함수 포인터 몇 개를 쓰기 가능한 메모리에 둔다. hook 표(`crates/game`의 `slots`)가 frame hook 설치 직후와 매 frame 경계에 이 칸들을 맞춘다. 칸에 DLL의 함수가 없으면 그 값을 원래 함수로 저장하고 바꾸며, 칸을 못 찾으면 건너뛴다. 그래서 경기 전에 붙든 경기 중에 붙든, 게임이 객체를 새로 만들든 같게 동작한다. 칸은 셋이다.

- **채팅 대화상자의 사건 처리 칸**: 채팅 capture가 켜져 있으면 Enter 줄을 받아 상자를 Escape처럼 닫아 게임이 보내지 않게 한다.
- **renderer 객체의 vtable 포인터 칸**: DLL 안의 vtable 사본을 넣는다(원래 vtable에서 한 번 복사하고, 원래 vtable이 바뀌면 다시 만든다). 사본의 `render`가 도형을 그리고, 게임이 렌더하는 크기와 그래픽(`Viewport.render_width`, `render_height`, `hd`)을 게시한다. [그리기](#그리기) 참고.
- **입력 객체의 vtable 포인터 칸**: 게임 포인터와 가장자리 스크롤이 따르는 cursor 질의에 게임이 마지막으로 본 점(`bwr_mouse`의 점, 또는 잡기가 플레이어의 이동을 가져가기 전 마지막 답)으로 답한다. 플레이어 마우스의 이동·클릭이 게임에 닿으면 멈춘다.

### 그리기

사본 `render`는 세션마다 `bwr_draw`로 마지막에 받은 도형 목록을 쓴다(한 세션의 목록은 그 세션의 다음 호출이나 종료까지 남는다). 목록의 해상도는 둘 중 하나이고, 목록의 도형은 세 층에 그려진다. 아래부터 위로, 각 층 안에서는 세션이 처음 그린 순서대로다.

- **캔버스.** `BWR_RESOLUTION_GAME` 목록의 도형은 게임 화면 크기(폭 × 480, 메뉴는 640×480)의 RGBA 버퍼 하나에 공식 BWAPI의 방식(`crates/game`의 `bitmap`)으로 그리고, 글자는 비트맵 글꼴로 쓴다. 그림 도형은 RGBA 픽셀을 도형 사각형 크기에 맞게 가장 가까운 원본 픽셀을 골라 늘이거나 줄여 다른 도형과 같은 순서로 버퍼에 복사하며, alpha가 중간인 픽셀은 앞서 그린 것 위에 얹힌다. `render`는 그 버퍼를 렌더러 texture 하나로 게임의 그리기 queue에 덧붙이고(형식은 게임 자신의 그리기 코드와 같다. vertex·index buffer 끝에 덧붙인 사각형, 정렬 layer 하나의 명령), 그다음 원래 `render`를 부른다. 그래서 도형은 게임 화면·콘솔 위, cursor 아래에 그려지고, 다음 목록이 올 때까지 표시 frame마다 다시 그려진다.
- **합성 층.** `BWR_RESOLUTION_RENDER` 목록의 도형과 모든 목록의 sprite는 게임이 렌더하는 크기의 층 하나(`crates/game`의 `gpu`)로 게임 자신의 Direct3D 11 장치에서 합성한다. 장치는 그것이 필요한 첫 호출(픽셀이 있는 `bwr_image_set`, `bwr_image_share`, sprite나 render 목록이 있는 `bwr_draw`)에서 한 번 얻는다. swap chain vtable의 `Present`와 `Present1` 칸을 DLL의 함수로 한 번 돌려 두면 게임이 자기 swap chain에 다음에 부르는 present가 장치를 준다. 도형은 가장자리를 부드럽게 하고 둥글리고 흐리는 shader로 그리고, 이미지는 `bwr_image_set`의 픽셀로 작업 스레드가 만든 mipmap texture이거나 다른 프로세스가 공유해 handle로 연 texture(`bwr_image_share`)다. 층은 GPU에서 게임이 만든 texture로 복사되어 캔버스처럼 사각형 하나로 그리기 queue에 들어가므로 캔버스 위, cursor 아래, 콘솔 위에 있다. 목록·이미지·크기가 바뀔 때만 다시 합성하고 복사한다.
- **쓸 만한 장치가 없으면** 같은 도형을 게임 그리기 queue의 quad로 그린다. 둥글거나 흐려지거나 부드러운 가장자리는 없고, 이미지는 atlas texture의 quad다.
- **TrueType 글꼴의 글자.** render 목록의 글자, 캔버스 목록에서 U+00FF 위의 글자, 비트맵 글꼴을 읽기 전의 모든 글자는 게임의 glyph cache와 atlas texture로 다른 층 위에 그린다. `bwr_text_size`는 이 그리기와 같은 글꼴 계산으로 재므로 그 크기의 상자에 글자가 들어맞는다.
- 게임의 정렬된 그리기 명령 목록에 항목이 들어갈 자리가 없으면 `render`가 도는 동안 더 긴 사본을 빌려 쓰고 끝나면 게임 자신의 목록을 돌려놓는다.
- 화면 필터(`bwr_filter_set`: 색조·주사선·비네트)는 사본 `render`가 자기가 그린 모든 것 위에 덧붙이는 반투명 층이다. 세션의 필터는 그 세션의 다음 호출, `BWR_FILTER_NONE`, 강도 0, 또는 세션 종료까지 남고, 여러 세션이면 가장 나중에 정한 것이 보인다.
- **설치된 글꼴의 글자.** `font`가 `bwr_font_set`의 글꼴인 글자 도형은 게임의 glyph cache가 아니라 합성 층이 그린다. 글꼴 family는 DirectWrite 2(Windows 8.1 이상)로 찾고, 게임 자료의 글꼴 파일은 CASC 저장소에서 읽어 프로세스마다 한 번 DirectWrite의 메모리 loader에 올린다. 게임 글꼴의 face는 게임이 glyph set의 face마다 메모리에 둔 글꼴 파일(`Layout.fonts`)을 호출 시점에 게임 메모리에서 읽어(게임 안, 또는 다른 프로세스 세션의 프로세스에서) 같은 방식으로 올리고, 바이트로 구분해 프로세스마다 한 번 둔다. 글자마다 게임 규칙이 시도하는 face 중 그 글자가 있는 첫 face를 쓰고(한글은 한국어 face 먼저, 그다음 glyph set의 우선순위 목록, 마지막 face 0), 각 face는 게임처럼 em을 ascender~descender 높이로 나눈 비로 face 0에 맞춰 키운다. glyph는 화면에서 차지하는 크기로 게임 스레드 옆의 작업 스레드에서 래스터화해 글꼴의 kerning으로 하나씩 배치하므로 합자, 이어 쓰는 문자, 오른쪽에서 왼쪽으로 쓰는 줄은 shaping하지 않는다. 이런 글자의 `bwr_text_size`는 호출한 프로세스에서 같은 배치로 재므로 다른 프로세스의 세션은 게임에 묻지 않고 잰다.
- **다른 프로세스의 세션.** 그리는 `bwr_open` 세션은 자기 객체를 만들고 게임의 overlay mailslot에 메시지 하나로 자기를 알린다(`crates/protocol/src/overlay.rs`). DLL은 세션의 자리를 만들고 거기에 답하며, 세션 수에는 제한이 없다. 도형 목록, 이미지 픽셀과 공유 texture handle, 글꼴, 화면 부위 표, 입력 capture를 통째로 바꿔 끼우는 버퍼로 DLL에 넘기고, DLL의 스레드가 오는 대로 받아 게임 안 세션들이 자기 것을 두는 자리에 자기 소유자로 둔다. 그래서 render가 모든 목록을 같은 규칙으로 그린다. DLL은 이미지마다 상태를 이미지 수에 따라 커지는 세션의 mapping에 알리고, 세션이 지켜보는 대상의 사각형을 다른 mapping에 쓰고, 받은 입력을 512칸 ring에 쌓고(긴 IME 글자는 사건 뒤 칸들에 이어진다), 가로챈 채팅 줄은 64 KiB ring에 세션이 읽은 만큼만 채워 넘기고 나머지는 세션의 채팅 큐에 둔 채 기다리며, `bwr_render_wait`에는 자기가 그린 화면 갱신으로 답한다. 세션의 항목은 세션이 닫히거나 프로세스가 끝나면 사라진다.
- **화면 부위.** 한 화면 갱신의 게임 그리기 명령은 게임이 그리기 전에 queue를 한 번 훑으며 고친다(`crates/game/src/scene.rs`). 세션들의 요청(숨긴 부위, 물들인 유닛과 화면 사각형, 크기를 바꾼 커서)의 합이 계획 하나다. DLL이 게임의 그리기 queue에서 부위를 가려내고, `BWR_CAP_SCREEN_PARTS`는 이 빌드가 그럴 수 있다는 뜻이다. 숨기는 길은 셋이다. 게임이 플래그로 보여 주는 콘솔 대화창(미니맵·초상화·유닛 정보·명령 카드·메뉴 버튼·자원)과 `bwr_menu_hide`가 화면 이름과 id로 가리킨 메뉴 control은 열린 화면을 한 번 훑으며 보임 플래그를 지우고, 숨기는 세션이 없어지면 돌려준다. 게임이 대화창 레이어를 갱신하는 함수의 입구, 곧 그리기 전에 하므로 화면이 열리는 갱신부터 숨는다. 게임은 그 함수를 화면 레이어 표의 포인터로 부르고, DLL은 renderer의 vtable처럼 조기·늦은 주입 모두 그 포인터를 자기 입구로 바꾸며, 게임이 표를 새로 쓰면 DLL이 다음에 보는 화면 갱신에 다시 바꾼다. 게임은 메뉴 화면이 열릴 때가 아니라 경기를 위해 레이어를 꾸밀 때 표를 새로 쓰고, DLL이 그다음 보는 갱신은 경기의 첫 갱신이므로 경기 로딩 화면은 게임의 원래 update로 그려진다. 게임이 스스로 열고 닫는 점수판과 채팅 줄은 그 사각형 안에 그린 명령을 버린다. 나머지 부위는 명령을 비운다. 월드 전체와 HUD 전체는 `draw`의 별도 pass가 숨긴다. 세션이 여럿이면 숨긴 부위는 합쳐지고, 겹치는 tint는 곱해지며, 커서 크기와 유닛 소유자 색은 마지막 세션의 값이 이긴다. 유닛 tint는 화면이 그 유닛에 그린 그림에 닿고, 그림은 위치로 유닛과 짝지어진다. 다른 대상의 tint는 쿼드 중심이 그 사각형 안에 있는 게임 명령에 닿는다. 사각형은 `anchor.rs`가 그 pass 전에 이번 갱신 값으로 구하므로 tint는 같은 갱신에서 대상을 따라간다. 쿼드들이 여러 사각형에 걸친 명령은 정점에 색이 있으면 쿼드마다 정점 색으로 물들인다. 커서의 quad는 세션이 `bwr_cursor_read`로 읽거나 그 위에 도형을 놓는 동안 보관한다. 숨긴 대화창은 그리지만 않는다. 게임이 그대로 들고 있어서 그 자리는 계속 플레이어의 클릭을 받는다.
- **입력.** 게임 창의 procedure는 마우스·키·포커스·IME 메시지마다, 게임이 처리하기 전에, 게임 안 세션들의 입력 callback에 먼저 알리고 그다음 capture 큐에 알린다. 순서는 세션이 callback이나 capture를 처음 정한 순서다. 마우스 점은 게임 화면 픽셀과 render 픽셀로 준다(`crates/game/src/input.rs`).
- **월드 비율.** `bwr_world_height`는 게임의 월드가 화면 높이에서 차지하는 비율을 정한다(`crates/game/src/world_height.rs`). 게임 스레드가 경기 중 pass마다, 또 게임이 자기 값을 다시 쓴 뒤에, 게임 자신의 설정 함수를 불러 월드의 높이·지도 보기·마우스의 월드 영역을 다시 배치하게 한다. 마지막에 요청한 세션이 이기고, 요청하는 세션이 없어지면 그사이 게임이 다른 값을 쓰지 않은 한 게임의 원래 비율을 돌려준다. 콘솔은 월드 위에 그대로 그려지고 그 자리의 클릭은 계속 콘솔이 받는다.
- **대상.** `target`이 있는 도형은 render가 화면 갱신마다 목록을 그리기 전에 한 번 구하는 사각형 위에 놓인다(`crates/game`의 `anchor`). 유닛은 `units.dat`의 충돌 상자, 또는 `target_box`가 청하면 게임이 그리기 queue에 그린 그림들 중 그 유닛과 짝지은 것의 합이다(그림을 못 찾는 동안은 충돌 상자). 콘솔 부위는 보이거나 세션이 숨기는 동안, 메뉴 화면의 컨트롤은 화면 이름과 컨트롤 id로, 미니맵의 지도는 지도 픽셀로, 화면 전체도 대상이다. 유닛은 화면이 그리는 동안에만 사각형이 있어서, 수송 중이거나 플레이어의 시야 밖이거나 탐지되지 않은 cloak 유닛에는 없다. 화면 밖 유닛에 놓인 도형은 `BWR_TARGET_EDGE_KEEP`이 화면 가장자리에 붙이거나 `BWR_TARGET_EDGE_TURN`이 유닛 쪽으로 돌릴 때만 그린다. 어떤 목록·tint·`bwr_target_read`가 이름 붙인 대상만 구한다. 화면의 자리(콘솔 부위, control, 미니맵의 맵)는 queue pass 전에, 그 pass가 찾는 유닛과 커서는 그 뒤에 구한다. 다른 프로세스의 세션은 DLL이 화면 갱신마다 그 세션이 지켜보는 대상으로 채우는 overlay 블록에서 사각형을 읽는다.
- **층과 시트.** 도형의 `layer`는 게임의 그리기 명령 사이 어디에 들어가는지 정한다(지형 위, 모든 유닛 위, 놓인 유닛의 그림 바로 아래·위, 월드 위, 콘솔 위, 커서 위). 월드 안의 층은 queue의 월드 부분에 들어가므로 안개와 콘솔이 그 위에 그려지고, 유닛의 아래·위 층 도형은 그 유닛의 그림을 못 찾는 동안 그리지 않는다. 한 화면 갱신의 합성 도형은 같은 기준(화면, 지도, 마우스, 대상의 한 점)에 놓이고 원점·alpha·유리가 같은 연속한 도형끼리 묶는다. `key`로 움직이는 도형은 혼자 한 묶음이다. 묶음마다 render 크기 시트 최대 여덟 장 중 하나에 자리를 받고(유리는 자기 시트에), 그 자리의 quad로 보인다. 묶음은 도형·clip·보이는 부분이 바뀔 때만, 유리나 공유 텍스처가 들어 있으면 갱신마다 다시 합성하고, 움직이기만 하면 quad만 옮긴다. 시트에 다 들어가지 않는 묶음은 게임 그리기 queue의 quad로 그린다(`crates/game`의 `sheets`).
- **움직임과 유리.** `key`가 있는 도형은 render가 목록 사이에 이어 준다(`crates/game`의 `motion`). key마다 상태를 들고 있다가 화면 갱신마다 점·크기·색·대상 비율을 보간하므로 프로그램은 무언가 바뀔 때만 목록을 보내면 된다. 도형은 종류·coordinates·대상·이미지·글꼴·텍스트가 그대로일 때만 key를 이어 가고, 아니면 옛 도형이 나가고 새 도형이 들어온다. 각도(`rotation`, `angle`, `arc_start`)는 짧은 쪽으로 돈다. 목록이 뺀 key는 `enter_*` 모습으로 돌아가며 목록 순서의 제자리에서 그려지고, 그동안 돌아온 key는 보이는 자리에서 이어 간다. `backdrop_blur`가 있는 도형(유리)은 게임이 한 갱신에서 그 시트를 처음 묶을 때, 곧 월드가 화면의 render target에 그려지고 콘솔과 메뉴가 그려지기 전에 합성한다. 그 target을 도형 둘레만 복사해 단계마다 절반으로 줄였다가 다시 키우며 흐리고(`crates/game/src/gpu/glass.rs`) 그 위에 도형의 색을 그린다. 월드 층의 유리와, 게임이 몇 갱신 동안 시트를 묶지 않는 동안(최소화한 창)의 유리는 색만 그리고, 얼마 뒤 다시 기다린다.
- **미탐험 어둡기.** 게임은 다 그린 월드 위에 안개를 화면용 사각형 하나와 미니맵용 사각형 하나로 그린다. 그 pixel shader는 mask texture를 읽어 검정을 쓰고 mask 값을 불투명도로 낸다. 세션이 `bwr_unexplored_shade`를 1보다 낮게 둔 동안에는 device context의 `PSSetShader`에 둔 DLL의 입구(`crates/game/src/gpu/unexplored.rs`)가 그 shader 대신 자기 shader를 장치에 넘기고, 이 shader는 mask가 미탐험이라고 하는 곳의 불투명도를 낮춘다. DLL은 게임의 shader를 게임 안 위치가 아니라 그리는 결과로 알아본다. 게임이 묶는 shader마다 두 값이 든 mask 위에 DLL 자신의 texture로 한 번 그려 보고, 검정에 mask 값을 불투명도로 내는 것이 안개의 shader다. 정한 어둡기가 없으면 입구는 모든 호출을 받은 그대로 넘긴다.
- **Fog sprite.** 게임은 시야에서 벗어난 건물·자원마다 그 sprite와 image의 사본을 유닛의 지도 줄에 두어 안개 밑에 그리고, 그 기록을 목록에 둔다. `ADD_FOG_SPRITES`는 이름 받은 유닛에 대해 frame 경계에서 같은 것을 만든다(`crates/game/src/fog_sprites.rs`). 사본은 게임의 빈 sprite·image·fog sprite 레코드에서 꺼내고, 모든 플레이어의 시야 비트를 켜고 image script를 멈춘 상태로 두며, 게임이 자기 것을 넣는 자리인 각 목록의 첫 레코드 바로 뒤에 넣는다. 게임 코드는 호출하지 않고, 그 자리가 시야에 들어오면 게임이 자기 것처럼 지운다.
- **게임 그림.** `bwr_image_game`은 종류와 id를 DLL의 스레드에 넘기고, 그 스레드가 게임의 설치 자료를 읽어 straight RGBA로 디코드한다(`crates/game`의 `pictures`). 끝나기 전 이미지 상태는 PENDING이고 이미지는 전에 가지던 것을 보이며, 읽지 못한 그림은 FAILED가 되고, 게임이 SD와 HD를 바꾸면 다시 디코드한다. HD에서는 아이콘과 작은 와이어프레임을 원래 크기 파일에서, 와이어프레임과 유닛 그림은 절반 크기 파일에서 읽는다(원래 크기 파일이 크다). composer의 텍스처는 작은 단계(mip)를 함께 가지므로 작게 그린 sprite가 깜박이지 않는다. `BWR_IMAGE_FLAG_SD`는 어느 쪽에서든 SD 파일을 읽는다. `bwr_picture_read`는 같은 읽기 코드를 호출한 스레드에서, 받은 경로가 가리키는 설치(설치 폴더, 또는 실행 파일 위에서 `.build.info`를 가진 폴더)의 자료로 돌린다(세션·게임 안 DLL 불필요, 설치마다 프로세스에서 한 번 연다). 요청한 변 길이를 담는 HD 크기(또는 SD 그림)를 골라 면적 평균으로 줄이고, `bwr_picture_release`까지 픽셀을 내준다.
- 비트맵 글꼴(`SD/font/font*.fnt`)은 frame hook 설치 때 백그라운드 스레드가 게임 데이터(`crates/casc`)에서 읽는다.

### 코드 패치

코드 패치는 DLL이 게임 자기 코드의 명령 몇 개를 메모리에서 바꿔 페이지 예외 경로가 닿지 못하는 지점, 곧 match 루프의 모든 step(멈추거나 끝난 리플레이의 것도), leave 호출, 모든 수리·환불 쓰기에서 불리게 하는 것이다. `bwrapi.dll`이 게임 자기 코드보다 먼저 적재된 게임만 받는다.

- **게임 자기 코드의 쓰기 지점**, `bwrapi.dll`이 게임 자기 코드보다 먼저 적재된 게임에서(조기 주입, 아래): match 루프의 모든 step, match 정리의 leave 호출 앞 지점, 지점이 trigger 실행에 넘기는 frame 시간, 모든 수리·환불 쓰기에 스텁으로 가는 점프를 넣고, 스텁은 지점의 옮긴 명령 앞뒤로 DLL을 부르므로 페이지를 읽기 전용으로 두지 않는다(`crates/game/src/codehook.rs`). 지점 하나라도 패치하지 못하면 이미 패치한 지점을 되돌리고, 게임은 아래의 페이지 예외 경로를 유지한다. 패치 없이 남은 게임은 로그에 `code patches: not installed, <reason>`으로 이유를 적는다. 패치는 이미지 섹션의 쓰기 가능한 둘째 뷰로 쓴다. 둘째 뷰는 섹션 감시(`sections.rs`)가 확보한다. 감시는 게임이 자기 이미지의 기준 주소에 매핑한 섹션을 지키며, 그동안 게임이나 시스템이 다른 큰 섹션을 매핑해도 같다. DLL이 늦게 들어온 게임은 아래의 페이지 예외 경로를 유지한다. 늦게 들어온 게임은 이미 이미지를 다시 매핑했으므로 감시가 쓰기 가능한 둘째 뷰를 줄 수 없다.
- **turn 전송 seam**: 코드 패치가 걸린 게임에서 `[relay]` server가 설정돼 있으면([bwapi.ini](BWAPI-INI.ko.md#relay)) DLL은 게임이 끝난 로컬 turn을 보내는 함수, frame의 turn을 받는 함수, 로컬 turn을 latency 깊이까지 흘려 보내는 함수를 hook한다(`crates/game/src/transport.rs`). 모든 네트워크 경기에서 로컬 turn이 relay로 가고 거기서 헤아려지며, relay가 그 turn을 경기에 남은 모든 slot(게임 자신의 플레이어 표가 앉힌 사람과 관전자)에게서 받으면 frame의 turn이 relay에서 돌아오고, 아니면 게임이 기다린다. 경기의 처음 turn들은 경기가 시작하기 전에 보내졌으므로 게임 자신의 파이프라인으로 온다. pipe는 날아가는 turn을 그 파이프라인에 남은 게임 자신의 것과 relay로 보냈지만 마지막으로 한 step보다 뒤인 것의 합으로 세어 깊이까지 채운다. 깊이는 게임에 정한 값(`[relay] depth`, `SET_NET_DEPTH`), 없으면 relay의 지시, 그것도 없으면 지연 설정에서 나오는 게임 자신의 깊이다. relay는 어떤 플레이어가 어느 step부터 경기에 없는지도 알리고, 모든 게임이 그 퇴장을 같은 step에 게임 자신의 보류 퇴장 표와 적용 함수로 적용하므로(`crates/game/src/leaves.rs`) 나머지는 lockstep으로 계속한다. DLL의 스레드 하나가 relay에 접속해 읽고, 연결이 끊기거나 `[relay] timeout` 동안 아무것도 오지 않으면 게임이 도는 동안 계속 다시 붙고, 경기가 끝나면 relay에 알린다. relay에 닿지 못한 경기는 relay를 기다리고, 게임은 자기 대기 대화상자를 보인다. 경기의 시작과 끝은 게임 스레드가 hook 호출 안에서 찾는다. 경기 밖의 호출(로비, 또는 메뉴에서 시작하는 `bwr_match_start` 요청)이나 frame이 뒤로 간 경기의 호출은 앞 경기를 끝내고, 다음 네트워크 경기는 relay에 참가한다. 점수 화면처럼 호출이 더 오지 않으면 감시 스레드가 경기를 끝내 relay가 제때 알게 한다. 네트워크 경기 밖에서, 그리고 hook이 설 때 이미 돌던 경기에서는 모든 hook이 게임 자신의 함수를 그대로 부른다. 세 hook은 모두 서거나 하나도 서지 않는다. relay가 설정되지 않은 동안은 아무것도 hook하지 않는다.
- **LAN 터널**: `[relay] room`이 설정되면 `crates/game/src/tunnel.rs`가 자기 연결로 relay의 방에 들어가 게임의 LAN 방과 LAN 세션의 데이터그램을 게임이나 Winsock을 hook하지 않고 relay로 나른다. 호스트의 DNS-SD 방 레코드를 mDNS multicast에서 방으로 복사하고, 다른 구성원의 복사본은 호스트 이름의 주소가 `127.77.<구성원 번호>`인 레코드로 자기 PC에 다시 multicast하며, 그 주소에 UDP 소켓을 묶어 게임의 데이터그램을 나른다([상세](BWAPI-INI.ko.md#lan-터널)).
- **ntdll의 detour**: DLL은 ntdll 호출의 진입부에 detour를 건다. `NtReadFile` detour(`crates/game/src/fileread.rs`)는 자원 페이지 감시(`resources.rs`)와 함께 설치된다. 감시는 게임이 frame을 진행하는 동안 BWGame root 페이지를 읽기 전용으로 둔다. 그런데 게임은 저장 게임을 불러올 때 그 페이지로 `NtReadFile`을 바로 읽어 들이고, 이 시스템 호출은 읽기 전용 페이지에서 fault를 내지 않고 실패한다. detour는 감시하는 페이지에 닿는 읽기 동안만 페이지를 열고, 그 읽기가 끝날 때까지 기다린다.
- **리플레이 이름**: 세션이 게임 안 DLL에 `bwapi.ini` 적용을 요청할 때(`bwr_config_apply`, BWAPI server는 시작할 때 요청한다) DLL은 `NtCreateFile`·`NtOpenFile`·`NtQueryAttributesFile`·`NtQueryFullAttributesFile` 진입부에 detour를 건다(`crates/game/src/replayname.rs`). `LastReplay.rep`이 들어 있는 경로는 BWAPI가 리플레이 이름을 정하는 대로 `save_replay` 경로와 인스턴스 번호로 바뀐다. 다른 경로는 이름을 한 번 찾아보는 비용만 든다.
- **seed 지정**: 세션이 게임 안 DLL에 `bwapi.ini` 적용을 요청할 때 DLL은 kernelbase의 `GetSystemTimePreciseAsFileTime` 진입부에 detour를 건다(`crates/game/src/clock.rs`). 싱글·호스트 경기는 게임의 C runtime `time()`으로 seed를 정한다. `time()`으로 돌아가는 호출(`Layout::crt_clock_returns`)은 `seed_override`가 정해져 있는 동안 그 값을 시각으로 읽고, 다른 호출은 시계를 읽는다.

### 받은 채팅

- 같은 경계에서 게임의 리플레이 기록 버퍼를 읽는 `crates/engine`의 `recorder`에서 온다.
- 읽는 쪽이 자기 오프셋을 들고, 닫힌 frame의 기록만 읽는다(열린 frame은 크기 바이트가 아직 비어 있다).
- 받은 줄(채팅 명령의 보낸 플레이어 번호와 글)은 chat 큐로 간다.
- 리플레이 재생 중에는 게임이 기록하지 않고 버퍼가 리플레이 전체를 담으므로, 게임 frame까지의 기록만 읽는다.
- `bwr_replay_commands`는 같은 읽기를 reader가 넘기는 오프셋에서 한다. 게임 쪽 frame 경로에는 비용이 없다.

### 수리·환불 합계

- 게임이 플레이어 광물·가스를 바꾸는 명령 중 BWAPI가 세는 것(`Layout`의 `resource_writes`)에서 온다.
- 경기 동안 그 배열이 든 페이지를 읽기 전용으로 두므로, 쓰기마다 vectored 예외 처리기(`crates/game`의 `resources`)가 불린다.
- 처리기는 페이지를 잠시 쓰기 가능으로 돌리고, 그 명령 하나를 DLL이 마련한 실행 메모리로 옮겨 실행하게 한다(`instruction`). 옮긴 명령 뒤에 DLL로 돌아와 페이지를 다시 막고, 세는 명령이면 바뀐 양을 그 플레이어 합계에 더한 뒤 원래 명령 다음으로 이어 간다.
- single step은 쓰지 않는다. x86 판 네트워크 게임은 게임 스레드에 single step 예외가 나면 멈춘다.
- 합계는 players 표의 열로 나간다.

### turn 시각

감시 스레드는 같은 주기로 보낸 turn 수를 읽어, 바뀌면 그 시각(QPC)을 기록한다. frame을 읽는 쪽도 읽기 직전에 한 번 더 본다. 게시되는 게임 표가 그 시각을 싣고 나간다.

### 경기 구분

- BWGame root 주소는 한 프로세스의 모든 경기에서(메뉴·리플레이에서도) 같으므로 root로는 경기를 가를 수 없다.
- frame hook은 경기 밖이었다가 들어온 첫 frame, frame 번호가 전보다 작아진 frame(메뉴를 거치지 않은 재시작. 리플레이가 아닌 경기에서는 24 frame보다 많이 작아진 때만이다: 롤백 넷코드처럼 게임이 잠깐 전 상태로 되돌린 경기는 이어진다), root가 전과 다른 frame을 새 경기로 센다. 그 수를 명령 큐 블록에 두고 `match_id`로 쓴다.
- 게임 안 세션과 명령 큐를 연 세션은 그 수를 엔진에 알려 같은 `match_id`를 쓴다.
- DLL 없이 읽을 때는 게임 밖 상태, root 변경, 같은 규칙의 frame 역행으로 가른다.
- 지형 표, pool 버퍼, 수리·환불 합계, 채팅 cursor, turn 시각은 새 경기에서 새로 시작한다.

### 게시

- 콜백에서 엔진은 구독한 source만 읽어 열 단위 표를 게시한다. 같은 표를 게임 안 server(`bwr_open_self`)와 다른 프로세스(`bwr_open(pid)`)가 읽는다.
- 한 frame 경계에서는 게임이 명령을 실행하기 전까지 바뀌지 않으므로, 게임 스레드의 같은 프로세스 안 reader(frame hook, server, 다른 `bwr_open_self` 세션)는 게임 메모리를 한 번 읽은 것을 나눠 쓴다. 첫 reader가 지난 경계에서 모든 reader가 구독한 source를 읽고, 뒤의 reader는 그 frame이 자기 source를 덮고 같은 경기 수와 게임 입력으로 읽혔으면 그것을 받는다. 각 reader는 여전히 자기가 구독한 표만 보고, 다른 스레드의 reader는 자기 몫을 따로 읽는다.
- 게임 안 DLL이 없는 게임은 `bwr_open(pid)`가 ReadProcessMemory로 읽고, frame 번호로 찢어진 읽기를 확인한다. 어느 쪽이든 표는 같다.
- 유닛 id는 `(slot+1) | uniqueness<<16`(0은 없음)로 기록 없이 계산하므로, 같은 게임을 읽는 모든 세션이 같은 id를 쓴다.
- 메뉴·로딩·일시정지·경기 끝은 정상 상태다. 일시정지 중에도 게시 frame이 바뀔 수 있으며, 이것이 게임 진행의 증거는 아니다.

### 사건과 소리

- **사건.** frame을 한 칸 진행하는 frame 경계마다, frame callback보다 먼저, frame 단계가 위 게시와 같은 공유 읽기로 세션이 따르는 것을 읽고, 검출기가 앞 경계와 비교하고, 세션마다의 줄이 자기 종류의 사건을 받는다(`crates/game`의 `events`, 검출기는 `crates/engine`). 아무도 따르지 않는 종류는 읽지 않고, 아무것도 따르지 않으면 한 단계는 atomic load 한 번이다. 경기 중에 따르기 시작한 세션은 그 순간의 게임을 그대로 받고 이미 있던 것에는 사건이 없다. frame 사이의 pass는 일시정지와 경기의 끝을 알리고, 미니맵 ping은 리플레이의 명령 기록에서, `GAME_SOUND`는 아래 detour에서 온다. `UNIT_SHOW`·`UNIT_HIDE`는 화면이 유닛을 그리는지를 따른다. 유닛의 sprite가 로컬 플레이어와 그에게 시야를 공유하는 플레이어(리플레이나 관전자면 화면이 보여 주는 플레이어)에게 보이고, cloak나 burrow 유닛이면 그들의 것이거나 그들 중 하나가 탐지해야 한다(`sight.rs`). `TRAIN_*`은 유닛의 생산 queue에 든 유닛 종류를 따른다. queue 맨 앞의 건물(일꾼의 건설, addon, 건물의 다음 형태)은 생산이 아니고, 알이나 고치가 종류로 바뀌는 것은 `TRAIN_COMPLETE`다.
- **다른 프로세스의 신호.** 사건을 따르거나 소리를 내는 `bwr_open` 세션은 자기 사건 줄을 만들고, 따르는 종류, 넘기는 소리(소리마다 따로 mapping에 든다), 게임 소리에 건 규칙, 재생과 정지를 만든 순서대로 게임의 signal mailslot에 통째 메시지로 보낸다(`crates/protocol/src/signals.rs`). DLL의 스레드가 세션 수와 관계없이 받는다. 어느 쪽도 상대를 기다리지 않는다. 세션이 제때 비우지 못한 사건 줄은 가장 오래된 사건을 잃고 세션이 그 수를 센다.
- **소리.** 세션의 WAV 파일은 자기 표본 그대로 둔다. DLL의 스레드가 모든 세션의 voice(최대 64개)를 게임 자신의 소리 옆의 출력 하나로 섞는다. 게임 설정 파일의 효과 음량과 소리 스위치를 따르고, 게임이 배경에 있을 때는 그 파일이 허락하지 않으면 조용하며, 출력 장치는 DLL이 직접 열고 시스템이 주지 않는 동안 다시 시도한다. 게임 소리에 건 규칙은 게임의 재생 함수 입구에 DLL이 설치 때(게임 코드가 patch를 받는 곳에서) 넣은 detour가 적용하고(`BWR_CAP_GAME_SOUNDS`), 한 소리에 세션 여럿이 건 규칙은 마지막에 정한 것이 이기며, 같은 detour가 `GAME_SOUND`를 따르는 세션에 게임이 내는 소리를 알린다.

## 3. 값 규칙

- 표 칸의 모르는 값과 없음 값의 정의는 [C-ABI.md](C-ABI.md) Overview의 None and unknown에 있다. 값은 추정으로 채우지 않는다.
- ABI 직접 읽기는 모르는 값을 sentinel 그대로 돌려준다(Python은 바인딩 값 그대로). BWAPI 봇 경로(server·Python client)는 BWAPI 기본값을 돌려준다.

## 4. 명령

### 명령이 쓰는 것

명령은 세 가지 방법으로 게임에 쓴다.

| 방법 | 명령 | 미치는 곳 |
|---|---|---|
| 게임의 명령 경로: 게임 자신의 queue에 넣는 패킷 | 유닛 명령(게임의 선택 호출 뒤, 선택에 내리는 명령은 선택 호출 없이), 선택·부대 명령(클릭·부대 키에 쓰이는 게임 화면 함수로), `PAUSE`, `RESUME`, `RESTART`, `PING_MINIMAP`, `USE_CHEAT`, 경기 중의 `SET_ALLIES`·`SET_VISION` | 플레이어 자신의 명령처럼 리플레이에 기록되고, 네트워크 게임에서는 모든 참가자에게 간다 |
| 게임 자신의 함수와 이 게임의 설정 | `LEAVE`, `SEND_TEXT`, `PRINT_TEXT`, `SET_SCREEN_POSITION`, `SET_SPEED`, `SET_FRAME_SKIP`, `SET_GUI`, `SET_LOCAL_ORDERS`, `PLAY_SOUND`, `SEEK_REPLAY`, `SET_MAP` | 게임 함수가 하는 일 그대로다. 채팅 줄은 다른 플레이어에게 가고, 나머지는 이 게임에만 작용한다 |
| 게임 메모리에 직접 쓰기 | `SET_DAT`(DAT 규칙표 칸), `SET_EXPLORED`(타일의 탐사 플래그), `SET_PLAYER_COLOR`(플레이어의 유닛 색 음영과 색 바이트), 리플레이와 관전자 칸의 `SET_VISION`·`SET_REVEAL_ALL` | 이 프로세스에만. 리플레이에 기록되지 않고 아무에게도 가지 않는다 |

`SET_LATENCY`·`SET_TURN_RATE`도 첫 번째 방법의 패킷이며 네트워크 경기에서만 쓴다. 모든 플레이어의 게임이 같은 frame에 값을 받고, 리플레이 기록기는 이 패킷을 기록하지 않는다.

게임의 시뮬레이션이 읽는 값을 직접 쓰는 경우(DAT 칸, 탐사 플래그), 네트워크 경기에서는 모든 참가자의 게임이 같은 값을 써야 한다. 그렇지 않으면 게임끼리 어긋난다.

### 제출과 결과

- `bwr_submit`은 명령을 게임의 명령 큐(`Local\bwrapi_game_commands_<pid>`)에 넣고 바로 돌아온다. 큐가 없는 세션은 제출하거나 결과를 읽을 때 큐를 연다. 그래서 게임 안 DLL이 돌기 전에 연 세션도 DLL이 돌면 닿는다.
- **lane**: 세션은 처음 제출할 때 자기 mapping에 ring 하나로 된 명령 lane을 만들고, 게임의 명령 mailslot(`\\.\mailslot\bwrapi_game_commands_<pid>`)에 메시지 하나로 알린다. 감시 스레드가 알려진 lane을 수와 관계없이 받는다. ring에 들어가지 않는 명령은 더 큰 새 lane에 넣고, 세션은 옛 lane을 다 썼다고 게임에 알리며 게임은 옛 lane을 먼저 비운다. 그래서 세션의 명령 순서가 지켜지고 명령 하나가 유닛을 몇 개든 지정한다. lane은 그 세션만 쓰고 게임 스레드만 읽으므로, 제출 도중 어디서 멈추거나 끝난 프로그램도 다른 lane과 게임을 막지 않는다. 게임은 세션이 다 쓴 lane이나 프로세스가 사라진 lane을, 든 것을 실행한 뒤 놓는다.
- 다른 프로세스에서 게시 frame을 읽는 reader는 자기가 구독한 source를 적는 블록과 깨우기 event를 직접 만들고, 소유자(프로세스 id와 프로세스 생성 시각의 아래 절반. 그래서 재사용된 id는 다른 소유자다)와 함께 게시 mailslot으로 게임에 알린다. 떠날 때는 크기 0으로 다시 알린다. 감시 스레드가 알려 온 reader를 목록에 넣으므로 수에 제한이 없고, 게임 스레드는 시스템 호출 없이 그 목록을 읽어 게시 뒤 각 reader의 event를 켠다. 사라진 소유자의 reader는 감시 스레드가 10초마다 놓는다.
- 명령에는 acquire한 frame이 필요 없다. 게임 스레드가 실행할 때 필요한 값(유닛 pool 주소, local player)을 읽는다.
- 마지막 acquire로 frame을 얻은 세션은 명령을 그 frame의 `match_id`에 묶는다. 게임 스레드는 묶인 경기 밖에서 그 명령을 `UNAVAILABLE`로 끝낸다. acquire한 적이 없거나 마지막 acquire가 경기 없음이었던 세션의 명령은 실행될 때 돌고 있는 경기에서 실행된다. 경기 밖에서는 `SET_MAP`만 실행되고 나머지는 `UNAVAILABLE`이다.
- 게임 안 DLL은 다음 frame 경계(frame 콜백 안에서 넣었으면 바로 그 경계)에서 게임 함수로 명령을 id 순서대로 실행한다. 한 세션의 명령은 넣은 순서대로 실행된다. `LEAVE`는 같은 경계의 다른 명령 뒤에 실행한다.
- 결과 `OK`는 게임 함수를 불렀다는 뜻이다. 게임 효과는 이후 frame의 값으로 확인한다. 결과는 `bwr_result_poll`로 읽고([C-ABI.md](C-ABI.md#bwr_result_poll)), `OK`가 아닌 이유는 `bwr_result_message`로 읽는다.
- BWAPI server는 `GameData`의 unit·game command를 같은 경로로 제출한다. 결과를 읽지도 봇에 돌려주지도 않고, 자신의 검사가 거절한 명령만 로그에 남긴다.

## 5. 시작, 단계, 로비 요청

### 조기 주입(`bwr_start`)

`bwr_start`는 게임을 `CREATE_SUSPENDED`로 만들고, 재개하기 전에 x64 게임은 첫 TLS 콜백 항목을, 게임 스레드에서 게임 자기 코드보다 먼저 `bwrapi.dll`을 적재하고 `bwr_boot`를 부르는 짧은 루틴으로 바꾸고, x86 게임은 `bwrapi.dll`을 import 맨 앞에 놓아 loader가 적재하게 하고 게임의 첫 콜백보다 먼저 DLL 자신의 TLS 콜백이 돌게 한다(`crates/client/src/early.rs`·`crates/game/src/boot.rs`). 이어서 둘 다 메모리 관리자를 감시해 이미지 재매핑을 잡는다([코드 패치](#코드-패치)). 게임은 자기 첫 TLS 콜백에서 이미지를 다시 매핑한다. 그다음 게임을 재개한다. 대상의 모듈 목록에 KERNEL32가 나타나면 곧바로 게임 메모리에서 PE export 표를 읽어 `LoadLibraryW` 주소를 구하고, 원격 스레드로 `bwrapi.dll`을 적재한다. `bwr_early_hook`도 같은 방식으로 찾아 부르면 게임 안에서 스레드 하나가 뜨고, 이 스레드는 주 스레드가 메시지 큐를 가지는 즉시 `bwr_callwndproc`를 `WH_CALLWNDPROC`으로 건다. hook은 게임 창의 첫 메시지에서 `bwr_inject`와 같은 코드로 frame hook을 설치한다(`crates/client/src/inject.rs`).

- **조기 적재가 실패하면 시작이 실패한다.** 루틴을 놓지 못하면 `bwr_start`는 오류("bwrapi.dll did not load into game <pid> before its own code ran, so the code hooks cannot go in: <사유>")를 돌려주고 게임을 닫는다. 늦은 적재로 조용히 떨어지지 않는다.
- 호출 프로세스와 게임의 비트 수를 비교하는 코드가 없다. 주소를 대상의 모듈과 export 표에서 읽으므로, x64·x86 프로세스와 게임의 모든 조합이 같은 경로를 지난다.
- **실행 중인 게임 옆에서**: 게임들은 단일 인스턴스 event 하나를 쥐고, 다른 게임이 쥐고 있는 동안 켠 게임은 곧 끝난다. `BWR_START_FLAG_OTHER_INSTANCES`가 없으면 `bwr_start`는 먼저 그 event를 열어 보고, 있으면 프로세스를 만들기 전에 `BWR_OTHER_GAME`을 돌려준다. flag가 있으면 같은 실행 파일 이름의 실행 중인 모든 게임에서 그 event를 닫은 뒤 켠다(`crates/client/src/launch.rs`, `crates/ffi/src/platform/outside.rs`).
- x86 프로세스는 Windows 제한 때문에 x64 게임의 모듈 목록을 읽지 못한다. 그래서 `bwr_start`는 게임을 닫고, 메시지로 64비트 프로세스에서 시작하라고 알린다.
- `bwrapi-inject.exe`는 늦은 주입 전용이다. 늦게 주입한 게임에는 코드 패치가 없다.

### 단계

- `bwr_stage`는 게임 밖에서도 `Layout.stage`와 기존 scalars가 가리키는 값(main loop 상태, match loop 실행, images 로딩, 세션, 네트워크, 리플레이)을 읽는다. 게임 쪽 비용이 없다.
- 단계는 `STARTUP`·`MENU`·`LOADING`·`MATCH`·`ENDING`과 플래그다. `ENDING`은 승리·패배로 끝난 경기에서 점수 화면으로 가는 0.3초다(`game_mode` 7·8, 나가기는 거치지 않음). 그 밖의 상태는 `game_mode` 원값으로 본다. 점수 화면은 `MENU`다.
- `REPLAY` 플래그는 만들기 화면에서 리플레이 파일을 고르면 켜지고 메뉴로 돌아오면 꺼지는 전역 값이다(x64·x86 같은 값).
- `bwr_capabilities`는 세션과 그 게임이 지금 할 수 있는 일을 비트로 알린다: 명령과 요청(같은 판 게임 안 DLL), 채팅(같은 판 게임 안 DLL, 또는 frame hook이 있는 프로세스의 `bwr_open_self` 세션), 게임 안 호출(frame hook이 있는 프로세스의 `bwr_open_self` 세션), frame hook이 설치한 것인 match loop의 코드 패치(`EVERY_FRAME`), 네트워크 경기가 relay에서 turn을 받는 게임의 relay seam(`RELAY`), 방에 들어 있는 게임의 LAN 터널(`LAN_TUNNEL`). DLL은 앞의 둘을 hook을 설치됨으로 표시하기 전에 상태 메모리에 쓰므로, 설치됨을 본 reader는 두 비트도 본다. 터널 비트는 게임이 방에 있는 동안 켜지고 연결이 끝나면 꺼진다.
- frame flag `BWR_FRAME_FLAG_OBSERVER`(stage가 아니라 `BwrFrame.flags`의 것)는 리플레이가 아닐 때 게임이 가진 로컬 플레이어의 칸 번호가 로비의 관전 칸이면 켜진다. BWAPI server는 그런 경기에서 리플레이처럼 모든 flag를 켠다.

### 로비 요청

요청이 화면에서 하는 일과 `OK`·`FAILED`의 뜻은 [`bwr_lobby_create`](C-ABI.md#bwr_lobby_create)에 있다. 실행 방식은 다음과 같다.

- **게시**: 요청을 게시하는 세션은 요청 메모리(`Local\bwrapi_game_requests_<pid>`)에서 게시자 번호를 받고(원자 덧셈 한 번) 자기 요청에 1부터 번호를 매긴다. 요청 id는 이 둘이다. 요청은 id와 함께 메시지 하나로 게임의 mailslot(`\\.\mailslot\bwrapi_game_requests_<pid>`)에 간다. 시스템이 메시지를 통째로, 온 순서대로, 세션·프로세스 수와 관계없이 쌓으므로 게시하는 쪽은 자리를 잡지 않고, 멈추거나 끝난 프로그램도 반쯤 보낸 것을 남기지 않으며, 게임은 각 세션의 요청을 그 세션이 매긴 순서대로 받는다. 요청의 글자(맵 경로, 게임 이름)는 길이 제한이 없다. 게임 스레드가 메시지를 꺼내(`crates/game`의 `request`) 세션마다 다음 번호만 받고, 결과를 결과 칸에 쓰며, 칸보다 긴 메시지는 따로 mapping에 쓴다. 칸은 요청 메모리가 세대 번호로 가리키는 mapping에 세션마다 게임이 받은 요청 수와 함께 있고, 모든 칸이 끝나지 않은 요청을 담고 있거나 세션의 수를 둘 자리가 없으면 게임이 더 큰 mapping을 만들므로 요청은 몇 개든 동시에 돌 수 있다. 요청은 끝날 때까지 자기 칸을 지킨다. 어느 칸에도 없는 id는 번호가 그 세션의 수 이하일 때, 그리고 그때만 게임이 받았고 결과가 칸을 내준 것이다. 그것이 `EXPIRED`이고, 게임이 아직 받지 않은 요청은 다른 세션이 무엇을 하든 `PENDING`이다. 세션은 열려 있는 동안 자기 표지(`Local\bwrapi_game_requests_<pid>_<instance>_poster<number>`, event)를 쥔다. 게임 프로세스 안의 세션도 같다. 끝난 결과는 게시한 세션의 표지가 있고 아무 세션도 읽지 않은 동안 칸을 지킨다. 읽는 쪽은 끝난 결과를 처음 조회할 때 칸에 읽음 표시를 한다(칸 id 낱말의 한 비트, 칸이 아직 그 id를 담을 때만). 읽힌 결과와 닫힌 세션의 결과는 64개보다 많이 남아 있을 때만, 먼저 끝난 것부터 새 요청에 칸을 내준다. 그렇지 않으면 게임이 mapping을 키우고, 그럴 메모리가 없으면 요청은 칸을 줄 수 있을 때까지 받지 않은 채 기다린다. 그래서 요청을 몇 개 게시하든 그 세션은 나중에 모든 결과를 읽고, 메모리는 열린 세션이 읽지 않은 결과만큼 늘며, 읽힌 결과와 닫힌 세션의 결과는 새 요청에 필요한 칸 외에 많아야 64칸을 차지한다. 요청 메모리는 게임 프로세스 id로만 이름이 붙고 같은 id였던 끝난 게임의 세션이 아직 쥐고 있을 수 있으므로, 시작하는 게임이 이를 초기화한다. 요청 메모리는 instance(프로세스 시작 시각)를 담고, 칸·긴 메시지·표지는 이것으로도 이름이 붙으므로 늘 이 게임의 것이다.
- **함께 도는 것**: 메뉴는 한 번에 한 가지만 하므로, 메뉴를 움직이는 요청(로비·경기·메뉴 누르기·고르기)은 게임이 받은 순서대로 하나씩 돌고 뒤의 것은 기다린다. 취소는 도는 요청과 기다리는 요청을 끝낸다. 이미 읽어 들이는 경기는 예외다. 메뉴가 필요 없는 요청(파일 복사·저장·설정)은 그 옆에서 함께 돈다.
- **걸음**: 게임 스레드는 40 ms마다 `automenu`(`bwapi.ini`의 `auto_menu`와 같은 메뉴 걸음)를 요청의 설정으로 한 걸음씩 돌려, 게임 자신의 대화상자 처리기로 메뉴를 눌러 간다.
- **효과가 보여야 `OK`**: 만들기는 생성·로비 화면의 지도 목록·게임 종류·종족·슬롯 콤보가 요청대로 선 것을 본 뒤, 시작은 `MATCH`와 그 지도의 `map_file`을 본 뒤에 `OK`로 끝난다.
- **어느 로비인가**: 슬롯·이동·시작 요청은 누가 열었든 게임이 보여 주는 로비에 작용한다. 네트워크 로비는 `Chat` 화면이고, 시작 버튼이 보이는 쪽이 host다. 싱글 플레이 게임은 생성 화면이다. 요청이 열지 않은 로비는 화면이 보여 주는 그대로 받는다. 지도·게임 종류·종족·슬롯은 그대로 서 있고, 요청은 자기가 지정한 것만 바꾼다. 로비는 다음 요청을 화면을 건드리지 않고 기다리고, 사용자가 로비 화면을 떠나면 끝나며 메뉴가 사용자에게 돌아간다.
- **로비 없는 경기**(`bwr_match_start`): `direct.rs`가 게임의 로비가 하듯 경기를 차린다. 게임 스레드에서 한 pass에 한 단계씩, 주 메뉴로 물러나기, 지역 플레이어 이름, 네트워크 공급자, 지도, 게임 종류, 세션, 게임 데이터, 게임 네트워크, 자리(네트워크 플레이어와 플레이어 표), 시드 명령, 로비가 시작 때 남기는 상태, 주 메뉴를 끝내 경기로 들어가기 순이다. 단계는 호출에 필요한 것을 호출 전에 읽고, 다음 단계는 호출의 반환값과 메뉴의 모달 수가 정한다. 실패하는 게임 함수는 호출 안에서 메시지를 띄우고 돌아오지 않을 수 있기 때문이다. 단계가 쓴 값은 게임이 갖고 있던 값과 함께 기록한다. 경기가 돌지 못하고 요청이 끝나면(실패하거나 다른 요청이 취소하면) 요청이 만든 세션은 게임의 나가기 호출로 떠나고 값은 쓴 순서의 반대로 돌아간다. 주 메뉴가 끝나 경기로 들어간 뒤에는 게임이 경기를 읽어 들이고 되돌릴 것이 없으므로, 그때의 취소는 실패하고 요청은 계속된다. 경기가 돌면 경기 뒤 메뉴가 돌아왔을 때 플레이어 이름이 돌아가고 메뉴는 주 메뉴로 물러난다. 게임의 게임 목록·로비 화면은 플레이어가 주 메뉴에서 거쳐 오는 화면을 전제하고, 로비 화면이 이끈 적 없는 게임 목록에서 방을 만들면 게임이 끝난다. 그 사이 메뉴를 움직이는 요청은 주 메뉴가 설 때까지 기다린다.

### Battle.net 화면과 웹 패널

glue 버튼(만들기 12, 참가 13, 나가기 14)으로 지나가는 채널 화면 뒤, 만들기(`Create`)·참가(`JoinMultiBattlenet`) 화면의 지도·게임 종류·게임 목록은 glue 컨트롤이 아니다. 게임이 127.0.0.1의 자체 HTTP 서버로 내놓는 웹 패널(`GameCreatePanel`·`MapBrowserPanel`·`GameSearchPanel`)이고, 게임은 패널마다 WebSocket `/panel/<Panel>/<guid>`로 JSON을 주고받는다. host가 보내는 메시지는 [Panel messages](C-ABI.md#panel-messages)에, 진행 순서는 `crates/client`의 `panel.rs`와 `crates/game`의 `battlenet.rs`에 있다.

- 포트와 guid는 게임이 브라우저에 넘기는 패널 URL에만 있다. 그래서 `crates/client`의 `panel`이 게임이 띄운 브라우저 프로세스(`SceneCefBrowser.exe`, 게임보다 메모리가 훨씬 작다)의 private 읽기·쓰기 메모리(`crates/memory`의 `private_writable_regions`)에서 그 URL을 찾고, 후보에 차례로 연결해 `101`로 답하는 것을 쓴다(지난 인스턴스의 guid는 `404`).
- 패널 페이지보다 먼저 붙은 연결은 페이지가 붙은 뒤 게임이 더는 답하지 않는다. 그래서 게임이 문자열 요청(`GetStrings`)에 답하는지로 연결을 확인하고, 답이 없으면 다시 연결해 처음부터 한다.
- 보낸 변경은 그 연결이 열려 있는 동안만 유지된다. 연결을 닫으면 게임의 패널이 이전 선택으로 돌아간다. 네트워크 로비의 호스트가 로비 패널로 정한 칸은 게임의 네트워크 상태라 연결을 닫아도 남는다.
- Battle.net 요청에서 자동 메뉴는 이 일을 게임 스레드가 아닌 작업 스레드(`battlenet`)에 맡기고, 메뉴 걸음마다 그 실패만 읽는다.

같은 패널 연결은 `bwr_panel_*` 호출로 다른 프로세스에서도 쓸 수 있다.

**패널 페이지**(`bwr_panel_html_set`, `crates/game/src/panel_pages.rs`). 패널마다(메인 메뉴와 경기 중 메뉴의 설정 화면 `OptionsPanel`도) 자기 페이지 `gamedata/webui/dist/<Panel>/<Panel>.html`을 게임의 HTTP 서버에서 받는다. 이 서버는 게임 프로세스 안에서 Winsock으로 답한다: `Content-Length`가 있는 HTTP/1.0 응답을 `WSASend` 여러 번(상태 줄 앞부분, 나머지 머리, 본문)으로 보낸다. DLL은 설치할 때(일찍이든 늦게든) ws2_32의 `WSASend`와 `closesocket` 입구를 detour하고, 둘 다 서 있으면 `BWR_CAP_PANEL_HTML`이 켜진다. 어느 세션도 HTML을 걸지 않은 동안 send 한 번의 비용은 atomic 읽기 하나다. 그 밖에는 바이트가 `HTTP/1.`로 시작하는 send가 그 소켓의 보관함(8개 중 하나)을 잡고, 머리가 끝나고 `Content-Length`가 64 KiB 이하인 `200`이면 본문이 다 올 때까지 그 소켓의 send를 모두 보낸 것으로 답하며 모아 둔다. 다 모이면 `<route path="panel/<Panel>">`이 가리키는 패널에 세션들이 건 HTML을 `</head>` 앞에 넣고 길이를 맞춰 원래 함수로 한 번에 보낸다. 다른 소켓의 send는 건드리지 않고, 보관 중인 소켓의 overlapped send는 모아 둔 것을 먼저 보내며, `closesocket`은 닫기 전에 남은 것을 보낸다. 브라우저가 이미 보이는 페이지는 다시 불러오지 않으므로, HTML은 패널을 다음에 불러올 때(화면을 열 때마다 URL의 `guid`가 새로 바뀐다) 들어간다.

## 6. BWAPI 4.4 경로

server와 loader는 `bwapi/`에 있다([폴더](../bwapi/README.ko.md#폴더)). 이 절은 그것이 어떻게 도는지다.

- 엔진 표가 slot 순서라 projection은 frame마다 배열을 한 번 훑어 채운다. 유닛 사건은 frame별 유닛 집합의 차이로, 공식 `GameUnits`의 단계 순서대로 만든다.
- AI 모듈은 x86 게임의 server, AIModule loader, tournament loader 어디서나 하나의 module host(`bwapi/loader/common/module_host.*`) 위에서 돈다. client나 dummy 모듈 옆의 TournamentModule도 x86 게임의 server나 tournament loader의 referee에서 같은 호출로 돈다. module host는 BWAPIClient의 `GameImpl`로, `BWAPI.dll`이 모듈에 보여 주는 것을 보여 준다: `onGameStart`가 만드는 force, frame 콜백 뒤의 interface event, 바로 켜지는 `enableFlag`, `setScreenPosition`이 화면을 옮길 곳을 바로 주는 `getScreenPosition()`, 경기가 끝날 때마다 지우는 `clientInfo`·interface event. server의 공유 메모리는 `GameData` 뒤에 BWAPI client가 매핑하지 않는 module channel(`module_channel.h`)을 둔다: loader는 연결마다 거기에 module host라고(자기 TournamentModule을 돌리는지도) 표시하고, server는 frame마다 게임의 화면 위치 한계, round 명령 가운데 server 자신의 것의 수, referee가 쓰는 값(TournamentModule 경로, client 왕복 시간, 게임 작업 폴더)을 써 넣는다. referee는 pipe `\\.\pipe\bwrapi_tournament_<pid>`로 붙고, frame의 단계마다(load, events, 판정, 광고, release) 한 번씩 호출을 받는다. 모듈이 client와 다르게 보는 값은 [BWAPI-COMPATIBILITY.md](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#플레이어-값-모듈과-client)의 표에 있다.
- `Game::getInstanceNumber()`는 `bwr_instance_number`에서 온다. 게임 실행 파일의 실행 중인 프로세스 수이고, 게임 자신을 센다.
- server와 loader를 빌드하는 방법과 업스트림 BWAPIClient에서 고치는 것은 [bwapi/README.md, 빌드](../bwapi/README.ko.md#빌드)에 있다.

### server의 round

- 게임 안 server DLL(export `bwrapi_bwapi_callwndproc`)은 `bwrapi.dll`이 도는 게임에 들어간다. launcher는 `bwrapi` 패키지의 `bwrapi.dll`을 먼저 넣고, 그 패키지의 `bwrapi-inject.exe`로 server를 넣는다. 게임에 `bwrapi.dll`이 없으면 `bwrapi-inject.exe`가 server 옆의 `bwrapi.dll`을 먼저 넣는다(BWAPI zip처럼). server는 이미 적재된 `bwrapi.dll`의 ABI를 `GetProcAddress`로 쓴다(import 라이브러리 없음). 정적 CRT를 써서 게임에 C++ 런타임 의존을 더하지 않는다.
- `BwapiServer`는 `GameTable` 행, `GameData`, 파이프를 연다. `[config] shared_memory`가 `OFF`면 `GameData`를 게임 프로세스 안에 두고 행·공유 메모리·파이프를 열지 않는다. round마다 ready(2)를 보내고, client의 update(1)를 기다린 뒤, client가 남긴 명령을 넘긴다.
- 접속하는 client는 업스트림 `Client::connect`가 고르는 `GameTable` 행에 붙는다(server PID는 게임 PID다).
- **동기**: frame 콜백은 경기 frame마다 acquire, projection, ready, client update 대기, 명령 submit, release를 한다. 그래서 게임이 client를 기다린다. client가 없으면 server는 기다리지 않는다. frame을 source 없이 읽거나, overlay(`/grid`, `/fps`)가 보이는 동안 viewport와 함께 읽는다. 경기의 첫 frame만은 설정된 모듈을 시도하려고 전부 읽는다.
- **비동기**: 접속 뒤 첫 round만 답을 기다린다. client가 일하는 동안 frame은 읽히지 않고 지나간다. client의 update가 들어온 뒤 첫 frame이 그 명령을 실행하고 client에 넘겨진다. 경기가 바뀌면 server는 옛 경기의 답을 기다려 받기는 하지만 그 명령은 실행하지 않는다.
- 실패한 round는 그 client만 끊고, server는 계속 기다린다.
- `onFrame`은 경기 frame마다 한 번 온다. 같은 frame 번호가 되풀이되는 것은 BWAPI 4.4도 frame 없이 게임 루프를 도는 곳뿐이다: 일시정지 중, 끝난 리플레이, 손으로 경기를 떠나거나 다시 시작할 때 `onEnd` 바로 앞의 `MatchFrame` 하나.
- **모드 파일**: client가 접속하면 server는 `%LOCALAPPDATA%\BWRAPI\<게임 PID>\bwrapi_bwapi.mode`를 읽는다. `async`면 그 연결은 게임이 기다리지 않게 받고, 그 밖은 동기다. server 로그는 접속 때 모드를 `[bwapi44] client connected mode=sync`(또는 `mode=async`)로 보여 주고, module host면 뒤에 ` module`을 붙인다.
- **module host**: server의 공유 메모리는 `GameData` 뒤에 BWAPI client가 매핑하지 않는 module host용 값 몇 개를 둔다. loader는 접속하면서 거기에 AI 모듈을 돌린다고 표시한다. 그 연결에 server는 플레이어 값(동맹, 종족, 플레이어 종류, 시작 위치)을 client가 받는 경기 시작 때 값 대신, `BWAPI.dll` 안의 모듈이 읽듯 frame마다의 값으로 준다. server는 게임의 화면 위치 한계도 거기에 두어, 모듈의 `getScreenPosition()`이 `setScreenPosition`의 위치를 바로 준다. 게임에 적재된 모듈은 늘 현재 값을 받는다.
- **로그와 상태**: `bwrapi_bwapi.log`와 `bwrapi_bwapi.status.jsonl`은 같은 `%LOCALAPPDATA%\BWRAPI\<게임 PID>\` 폴더(shell의 로컬 애플리케이션 데이터 폴더)에 있다. 설치 폴더에는 아무것도 쓰지 않는다. server는 시작할 때 더 이상 돌지 않고 최근 7일 동안 쓴 파일이 없는 게임의 `<번호>` 폴더를 지운다. 그래서 잘못 끝난 게임의 로그가 다음 게임이 시작된 뒤에도 남는다. PID가 다시 쓰인 폴더에서는 이 게임이 시작되기 전의 파일을 지운다.

### server의 스레드

- **게임 스레드**가 모든 round를 돈다:
  - frame 콜백: 게임이 나아가는 frame마다;
  - loop 콜백(`bwr_loop_callback_set`): frame이 나아가지 않는 pass마다. 메뉴, 일시정지, 250 ms 동안 나아가지 않은 리플레이(끝난 리플레이). 게임 안 DLL은 메뉴에서는 10 ms마다, 멈춘 경기·멈춘 리플레이·끝난 리플레이에서는 게임 속도의 frame 시간마다 한 번 돌린다(`game_server.cpp`의 `on_loop`). 코드 패치가 있는 게임에서는 match 루프의 step이 멈춘 것까지 스스로 지나가고, match 루프가 도는 동안 DLL은 loop pass를 보내지 않는다([코드 패치](#코드-패치)).
- **server 스레드**는 연결을 지킨다: `GameTable`과 파이프를 열고, 플레이어 채팅 캡처를 켜고, client를 받아 그 첫 round(client의 첫 update를 기다린다)를 돌리고, 파이프를 살려 두고, 죽은 프로세스의 행을 비우고, client가 떠난 것을 알아챈다.
- 둘은 같은 lock을 잡으므로, server 스레드가 client의 첫 round를 도는 동안 게임 frame이 기다린다.

### x86 게임의 모듈

- 경기가 시작되면 server는 공식 `initializeTournamentModule`과, client가 없으면 `initializeAIModule`이 하는 일을 한다. DLL을 게임 프로세스에 적재한다(`module_session.cpp`의 `ModuleSession::load`): `bwrapi_bwapi.ai`의 것(launcher가 쓰는 `ai=`·`tournament=` 줄, UTF-8), 없으면 `bwapi.ini`의 `[ai]`의 것. 접속한 tournament loader referee가 있으면 그것이 TournamentModule을 적재한다.
- 게임이 TournamentModule을 적재하지 못하고(x64 게임의 32비트 DLL) 도는 AI 모듈도 없으면 경기는 referee를 기다리는 상태가 된다. tournament loader referee가 접속할 때까지 아무것도 경기를 심판하지 않으며, referee는 경기 중에도 접속할 수 있다. 그러면 referee가 다음 frame에 TournamentModule을 적재하고(그 모듈은 그 frame의 사건보다 먼저 `onStart`를 받는다), tournament 광고가 뒤따른다. referee pipe는 공유 메모리가 있을 때만 있다(`[config] shared_memory`).
- 게임 스레드에서 AIModule 콜백으로 사건을 보낸다(`ModuleSession::process_events`).
- 경기를 떠나면 이 순서로 내린다: `Game`·플레이어·유닛의 `clientInfo`와 interface event와 force, 그다음 공식처럼 `delete AIModule`, 그 DLL의 `FreeLibrary`, TournamentModule과 그 AI의 `delete`, 그 DLL의 `FreeLibrary`, 마지막으로 `Game`. 다음 경기에 다시 적재한다.
- 적재 실패는 공식 메시지와 dummy 모듈 규칙을 따른다. 이유(비트 수, 필요한 DLL이 없음)는 server 로그와 상태 파일에 남는다.
- 모듈이 경기를 맡은 동안 server는 client를 받지 않는다. client 옆의 TournamentModule은 client가 떠나도 경기를 맡는다.
- 봇의 C++ 예외는 공식에서 잡히지 않은 예외처럼 프로세스를 끝낸다.

### loader

- 두 loader는 한 루프(`loader_loop.*`) 위의 이 저장소 자체 소스이고, 업스트림 `AIModuleLoader`의 출력 줄(`Connecting...`, `waiting to enter match`, `entered match`, `starting match!`, `Game ended`, `Reconnecting...`)을 낸다. 정적 CRT로 빌드해 Visual C++ Redistributable이 필요 없다.
- AIModule loader(`bwrapi-aimodule-loader.exe`)는 업스트림 `AIModuleLoader`의 명령줄(경로가 없으면 묻는다)에 `--pid`와 `--check`를 더해 받는다. tournament loader(`bwrapi-tournament-loader.exe`)는 `<aimodule.dll> <tournament.dll>`에 같은 두 옵션을 받는다. 모듈이 없으면 client나 dummy 모듈의 경기의 referee(`--pid <게임>`)이고, `<tournament.dll> --check`는 TournamentModule 하나를 검사한다.
- 둘 다 적재 전에 모듈을 검사한다. 검사나 적재에 실패한 AI 모듈은 공식처럼 빈 모듈이 된다: loader는 경고와 게임의 오류 줄을 내고 경기를 한다. 종료 코드([PORTING.md](../bwapi/docs/PORTING.ko.md#시작하지-않을-때)에 있다)는 받지 않는 명령줄(2), `--check`(11~15), server가 없거나 다른 출시판의 server일 때(16, 17), tournament loader가 적재하지 못한 TournamentModule(11~15)에만 남는다.
- 둘 다 server처럼 모듈을 전체 경로로 적재한다. 적재는 먼저 필요한 DLL을 공식 `LoadLibrary`처럼 찾고(프로그램 폴더, 시스템 폴더, 작업 폴더, `PATH`), 거기서 못 찾은 것이 있을 때만 모듈 자기 폴더부터 한 번 더 적재한다(`LOAD_WITH_ALTERED_SEARCH_PATH`, `module_check.h`의 `load_module`). 모듈 검사와 실패한 적재의 메시지는 첫 검색이 찾거나 모듈 폴더에 있는 DLL을 찾은 것으로 센다.
- 붙은 게임이 끝나면 두 loader는 다른 게임을 기다리지 않고 끝난다(코드 0).

### GameData 채우기

- 공식 C++ `GameData`의 수와 bool에는 모르는 상태가 없으므로, 모르는 엔진 값(sentinel)은 BWAPI 기본값(0, false, `Unknown` 종류, 빈 목록)이 된다. 그런 0이나 false는 원천에 대해 아무것도 증명하지 않는다. 값을 아는지 알아야 하면 ABI 1.0 표를 쓴다.
- 유닛 사건은 frame마다의 유닛 집합을 지난번과 비교해, 공식 `GameUnits`의 단계 순서로 만든다(산 유닛은 Create, Complete, Discover, Show/Hide, Evade; 사라진 유닛은 Hide, Evade, Destroy; 그다음 NukeDetect; 그다음 Morph와 Renegade). 표에서 사라진 유닛은 죽은 것으로 보고 Hide, Evade, Destroy를 받는다.
- player ID는 공식 server처럼 경기 시작 때 한 번 정한다. 종류가 정해졌고 `Closed`보다 작은 플레이 가능한 slot(0~7)이 slot 순서로 0부터 ID를 받고, 중립(slot 11)이 그다음이다. `playerCount`가 그 수이고, `PlayerData`, `self`, `enemy`, `neutral`, `isAlly`/`isEnemy`, 유닛의 `player`, `isVisible`, bullet, `PlayerLeft`가 이 ID를 쓴다. 다른 slot은 처음 유닛을 가질 때 다음 ID를 빈 `PlayerData` 행과 함께 받는다. `lastAttackerPlayer`는 공식처럼 slot 그대로다. `setAlliance`와 `setVision`은 ID를 slot으로 되돌린다.
- 공식 server가 경기 시작 때 한 번 복사하는 플레이어 값은 client에는 경기 시작 때 값으로 두고, 모듈에는 frame마다의 값으로 준다(위의 module host).
- `getID`는 유닛을 발견한 순서로 커지는 값이고, 엔진 유닛 id(`(slot+1) | uniqueness<<16`)마다 하나다. `unitArray`는 공식의 1700칸이고, 공유 slot 할당기가 SC:R 확장 한도의 CUnit 3400개를 거기에 맞춘다. `CompleteMapInformation` 아래의 `replayID`는 BWAPI 4.4처럼 `(unitArray 번호 + 1) | uniqueness << 11`이다.
- `mapTileRegionId`는 게임의 region 격자 항목을, split 배열은 게임의 split 항목 0~4999를 공식 server가 복사하듯 담는다. 그래서 split 항목이 그 너머인 타일의 client `getRegionAt()`은 공식 client처럼 null이다.

### 봇의 명령

- 봇의 유닛 명령은 frame마다 한 번 `bwr_submit`으로, 결과를 기다리지 않고 낸다.
- client가 `SetCommandOptimizerLevel`을 0보다 크게 두면, 같은 frame의 맞는 유닛 명령(종류, 대상, 위치, 인자가 같음)을 BWAPI 4.4 최적화 수준 규칙으로 여러 유닛 명령 하나(최대 12유닛)로 묶는다.
- 게임 명령(`PauseGame`, `ResumeGame`, `RestartGame`, `LeaveGame`, `SetLocalSpeed`, `SetFrameSkip`, `Printf`, `SendText`, `SetScreenPosition`, `SetAllies`, `SetVision`, `PingMinimap`, `SetRevealAll`, `SetMap`)도 같은 길로, 유닛 명령보다 먼저 간다.
- **글자 길이**: `SendText`는 78바이트, `Printf`는 510바이트로(시스템 코드 페이지의 글자 경계에서) 자른다. 공식의 80·512 버퍼가 자르는 대로다. 모듈의 `printf`도 같은 길이로 게임에 닿는다. `SetMap` 파일 이름은 자르지 않는다. 잘린 이름은 다른 파일을 가리키기 때문이다. C ABI의 명령 글자보다 긴 것은 실행하지 않는다.
- 일시정지 중이나 끝난 리플레이에서는 loop 콜백의 round가 명령을 내고, 게임 스레드가 멈춰 선 frame에서 실행한다.
- `UserInput` 플래그를 켠 client는 게임 창 스레드의 키·마우스 버튼 상태와 마우스 위치를 받는다.
- draw shape는 round마다 `bwr_draw`로 넘기고 게임 화면 안에 그린다(Screen, Map, Mouse 좌표. client가 끊기면 지운다).
- frame 0의 `SetLatCom`, `SetCommandOptimizerLevel`, `EnableFlag`는 server 안의 설정이다. `SetGui`는 게임의 화면 갱신도 켜고 끈다.
- 대응시킬 수 없거나 명령 검사에 걸린 명령은 `[command] status=not_executed`로 기록한다. server는 결과를 읽지 않고, client에게도 돌려주지 않는다.

## 7. 변경 규칙

- ABI 1.0 헤더와 C#·Python 선언은 Rust 정의에서 `bwrapi-gen`(`cargo xtask build`)이 생성한다.
- **ABI 늘리기**: `size`로 시작하는 구조체는 끝에만 필드를 붙이고, 표는 끝에만 열을 붙인다. 이런 추가와 새 함수·source·상수는 minor 번호를 올린다. `size`가 없는 구조체는 major 판 동안 배치를 바꾸지 않는다.
- **속도**: 읽기·해독·명령 경로는 게임이 기다리는 frame 안에서 돈다. 봇과 다른 작업이 frame 안에서 쓸 시간이 남도록 가능한 한 빠르게 유지하고, 이 경로를 바꾸면 측정한다.

## 8. 현재 한계

- BWAPI 4.4와의 차이는 [BWAPI-COMPATIBILITY.md](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md)에 있다.
- 부하·timeout·crash 때 명령 결과가 뜻하는 것은 [C-ABI.md](C-ABI.md) Overview의 Commands 문단에 있다.
