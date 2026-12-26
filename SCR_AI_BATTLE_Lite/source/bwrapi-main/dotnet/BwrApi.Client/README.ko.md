# BwrApi.Client

[English](README.md)

BWRAPI C ABI 1.0의 .NET 바인딩이다. BWRAPI는 프로그램이 StarCraft: Remastered 1.23.10(x64와 x86 게임)을 읽고 조종하게 해 준다. 이 패키지는 실행 중인 게임을 source(유닛, 플레이어, bullet, 지형 등)마다 하나씩인 열 표로 읽는다. 읽을 때는 게임에 아무것도 주입하지 않는다.

- Windows 전용, .NET 10 이상.
- 패키지에 x64와 x86 .NET 프로세스용 `bwrapi.dll`과 `bwrapi-inject.exe`가 들어 있다(`runtimes/win-x64`, `runtimes/win-x86`).
- x64 프로그램은 x64와 x86 게임을 읽는다. x86 프로그램은 x86 게임만 읽는다. x64 게임에 `BwrSession.Open`을 하면 `BwrStatus.Unsupported`와 함께 `BwrException`이 발생한다.

BWRAPI는 Blizzard Entertainment가 만들거나 보증하지 않은 비공식 프로젝트다.

## 설치

NuGet에서:

```
dotnet add package BwrApi.Client
```

## 빠른 시작

StarCraft: Remastered를 켜고, 유닛을 읽고, 내 유닛을 출력한다. 빈 폴더에서:

```
dotnet new console -n Quickstart
cd Quickstart
dotnet add package BwrApi.Client
```

`Program.cs`를 다음 코드([examples/StartAndRead](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/StartAndRead/Program.cs))로 바꾸고, `StarCraft.exe` 경로를 주어 실행한다(첫 줄의 기본값은 Battle.net 설치의 x64 게임이다).

```csharp
using BwrApi.Client;
using BwrApi.Native;

string executable = args.Length > 0 ? args[0] : @"C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe";
try
{
    uint processId = BwrSession.StartGame(new BwrGameStartOptions(executable));
    using BwrSession session = BwrSession.OpenWithCommands(processId, TimeSpan.FromSeconds(60));
    session.Subscribe(BwrSource.Units | BwrSource.Players);
    Console.WriteLine("Start a match in the game (a single player game is enough); your units are printed here.");
    while (true)
    {
        if (!session.Step(TimeSpan.FromSeconds(1)) || !session.TryAcquire(out BwrFrameLease? lease))
        {
            Thread.Sleep(100); // no match is running yet, or no new frame
            continue;
        }
        using (lease)
        {
            ref readonly BwrFrame frame = ref lease.Frame;
            if (frame.Units is not { } units)
            {
                Console.Error.WriteLine($"frame {frame.GameFrame} carries no units");
                return 1;
            }
            for (int row = 0; row < (int)units.Rows; row++)
            {
                if (units.Owner[row] == frame.LocalPlayer)
                    Console.WriteLine($"{frame.GameFrame}: unit {units.Id[row]} type {units.UnitType[row]} at {units.X[row]},{units.Y[row]}");
            }
        }
    }
}
catch (Exception error) when (error is BwrException or BwrLibraryException or TimeoutException)
{
    Console.Error.WriteLine($"stopped: {error.Message}"); // the game cannot be started, or it ended
    return 1;
}
```

```
dotnet run -- "C:\Program Files (x86)\Battle.net\StarCraft\x86_64\StarCraft.exe"
```

게임은 게임 안 DLL이 들어간 채로 시작한다. 컴퓨터 상대 싱글 플레이 게임을 열면 프로그램이 새 frame마다 내 유닛을 출력한다. `StartGame`은 게임을 켜는 프로그램에 필요한 `-launch` 인자를 게임에 준다. `BwrGameStartOptions.Arguments`가 이것을 대신한다.

다른 StarCraft가 이미 실행 중이면 `StartGame`은 아무것도 켜지 않고 `BwrStatus.OtherGame`과 함께 `BwrException`을 던진다. 그 게임을 닫거나, `new BwrGameStartOptions(executable) { Flags = BwrStartFlags.OtherInstances }`로 그 옆에서 켠다(첫 번째 이후의 모든 시작에 정한다).

## 예제

각각 [examples/dotnet](https://github.com/moccohello/bwrapi/tree/main/examples/dotnet)에 있는 작은 프로그램이며 테스트와 함께 빌드된다.

| 예제 | 보여 주는 것 |
|---|---|
| [ObserverQuickstart](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/ObserverQuickstart/Program.cs) | 읽기만 한다. 프로세스 ID를 준 게임의 새 game frame마다 로컬 플레이어의 유닛을 출력한다. source를 구독하고, `Step`으로 새 frame을 기다리고, `TryAcquire`로 읽고, 게임 프로세스가 사라지면 끝난다. |
| [CommandQuickstart](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/CommandQuickstart/Program.cs) | `Attach`로 게임 안 DLL을 게임에 넣고, 로컬 플레이어의 유닛을 읽어 `Submit`으로 Move를 보낸 뒤, `ResultPoll`로 명령의 결과를 읽는다. |
| [LobbyAutomation](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/LobbyAutomation/Program.cs) | `StartGame`으로 게임을 하나 이상 켜고(`BwrStartFlags.OtherInstances`로 여럿을 동시에 돌린다), `MenuRead`로 열린 메뉴 화면을 나열하고, `LobbyCreate`, `LobbySetSlot`, `LobbyStart`로 싱글 플레이 게임의 로비를 시작까지 조작한다. |
| [MatchResult](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/MatchResult/Program.cs) | `Attach`로 게임 안 DLL을 실행 중인 게임에 넣고, 경기를 따라가고, `TryAcquireLast`로 끝난 경기의 마지막 frame에서 승자를 읽는다. |
| [InGameOverlay](https://github.com/moccohello/bwrapi/blob/main/examples/dotnet/InGameOverlay/Module.cs) | x64 게임 안에서 도는 module(NativeAOT로 게시하고 `Inject`로 적재). `Draw`로 글자를 그리는 frame callback과 `FilterSet`으로 화면 색조를 입힌다. |

- **이 저장소 밖에서 InGameOverlay 빌드하기.** 저장소 안에서는 `InGameOverlay.csproj`가 라이브러리 프로젝트를 참조하므로 테스트와 함께 빌드된다. NuGet 패키지만으로 폴더 사본을 빌드하려면, 사본에서 `<ProjectReference Include="..\..\..\dotnet\BwrApi.Client\BwrApi.Client.csproj" />`를 `<PackageReference Include="BwrApi.Client" Version="1.0.0" />`(설치한 패키지 버전)로 바꾼다.
- **InGameOverlay module 게시하기**에는 Visual Studio의 C++ 빌드 도구(NativeAOT 링커)와 `PATH`의 `vswhere.exe`(`C:\Program Files (x86)\Microsoft Visual Studio\Installer`에 있다)가 필요하다. 없으면 빌드가 `vswhere.exe`에 대한 `MSB3073`으로 멈춘다. 게시한 뒤 DLL을 실행 중인 x64 게임에 적재한다. .NET NativeAOT는 x86 Windows를 지원하지 않으므로 x86 게임용 module은 C DLL이다([in_game_module.c](https://github.com/moccohello/bwrapi/blob/main/examples/c/in_game_module.c)).

  ```
  dotnet publish examples\dotnet\InGameOverlay -c Release -r win-x64 -p:PublishAot=true -p:NativeLib=Shared -o overlay
  ```

  ```csharp
  BwrSession.Inject(processId, @"overlay\InGameOverlay.dll", "overlay_callwndproc");
  ```

## 바인딩 사용

`BwrSession`은 C ABI를 감싼다. 메서드는 C 함수에서 `bwr_`를 빼고 PascalCase로 쓴 것이다(`bwr_lobby_create`는 `LobbyCreate`). 세션이 필요 없는 호출은 static이다(`Games`, `StartGame`, `Attach`, `Inject`, `InjectDll`, `DatRead`, `PictureRead`, `ConfigString`, `ConfigInt`, `InstanceNumber`). 모든 대기는 `TimeSpan`을 받는다. 작업별 함수는 C ABI 레퍼런스의 [작업으로 호출 찾기](https://github.com/moccohello/bwrapi/blob/main/docs/C-ABI.md#find-a-call-by-task)에 있다.

### frame 읽기

- `Step`은 더 새로운 game frame을 기다린다. 시간이 지나면 false를 돌려주고, 경기가 돌고 있지 않으면 즉시 돌려준다.
- `TryAcquire`는 경기가 돌고 있지 않으면 false를 돌려준다. 둘 다 게임 프로세스가 사라지면 `BwrException`을 던지므로, 이것을 잡아 루프를 깔끔하게 끝낸다.
- 표와 열 span은 lease를 dispose할 때까지 유효하다. lease는 모두 dispose한다. span이 lease를 붙잡지 않아 수집기가 lease를 해제하지 않으므로, dispose하지 않은 lease는 프로세스가 끝날 때까지 프레임을 잡고 있다. 세션은 한 번에 한 스레드에서만 쓴다.
- `frame.Flags`는 enum `BwrFrameFlags`(`Torn`, `Replay`, `Observer`)다.
- 텍스트 열은 `BwrTextColumn`이다. 인덱서가 행의 글 전체를 `string`으로, `Utf8(row)`가 그 UTF-8 바이트를 돌려준다. 프레임 lease를 잡고 있는 동안 유효하다.
- 읽지 못한 값은 그 형의 sentinel이다(부호 없는 형은 최댓값, 부호 있는 형은 최솟값). 없음으로 알려진 값은 0이거나 BWAPI의 None id(유닛 종류는 228)다.
- 유닛 id는 `(slot + 1) | uniqueness << 16`이고, 0은 유닛 없음이다.
- `TryAcquireLast`는 마지막으로 끝난 경기의 마지막 frame을 돌려준다. 그래서 경기가 끝난 뒤에도 `Players`(`Victory`, 점수)와 `Game`(`LocalResult`)을 읽을 수 있다. 경기가 끝나기 전에 구독한 source를 담고, 게임 안 DLL이 도는 게임이 필요하다.
- `BwrMenuControl`의 `ControlText()`, `MenuRead`가 돌려준 행들의 `ScreenName(index)`(`ScreenRow`를 따라감), `BwrGameFace`의 `FamilyName()`은 행의 글 전체를 읽는다. 세션은 그 글을 다음 `MenuRead`나 `GameFontRead`까지 들고 있다. `BwrLobby`의 `SlotKind(slot)`과 `SlotRace(slot)`은 슬롯 배열을 읽는다. 모두 `unsafe` 코드가 필요 없다.

### 오류와 native 라이브러리

- `Open`과 `StartGame`은 처음 쓸 때 `bwrapi.dll`을 적재한다. 그것을 찾지 못하거나, 프로세스와 포인터 폭이 다르거나(메시지가 맞는 것이 든 `runtimes` 폴더를 알려 준다), 다른 C ABI 주 버전을 구현하면 `BwrLibraryException`을 던진다. 특정 파일을 적재하려면 먼저 `BwrLibrary.Load(path)`를 부른다. `Load()`는 기본 파일을 검사한다.
- 게임이 거절한 호출은 native 상태를 `Status`에, native 메시지를 메시지에 담은 `BwrException`을 던진다.

| 상태 | 뜻 |
|---|---|
| `BwrStatus.Gone` | 게임 프로세스가 끝났다. 재시도를 멈춘다 |
| `BwrStatus.Failed` | 호출을 시도했으나 메시지에 있는 이유로 실패했다(권한 차이, 아직 없는 창이나 panel, 닫힌 메뉴 화면). 그 이유가 바뀌면 다시 불러서 될 수 있다 |
| `BwrStatus.Unsupported` | 이 세션, 게임, 시스템이 할 수 없다. 다시 불러도 달라지지 않는다(`Open`으로 연 세션의 게임 안 호출) |
| `BwrStatus.NoDll` | 게임에 게임 안 DLL이 없거나 다른 빌드의 것이다. `BwrCapabilities.Commands`를 기다리거나 `Attach`로 넣는다 |

- `Dispose`는 다른 스레드에서 도는 호출이 돌아온 뒤 세션을 닫는다. 이후의 호출은 `ObjectDisposedException`을 던진다. 다른 스레드에서 `Dispose`와 겹칠 수 있는 호출은 그 호출 앞뒤로 `session.SafeHandle`을 `DangerousAddRef`로 잡는다.

### 게임 켜기와 붙기

- `BwrSession.StartGame(new BwrGameStartOptions(executable) { ... })`는 게임 안 DLL을 시작할 때 적재하며 게임을 켠다. 포인터 폭이 다른 게임은 패키지의 `runtimes` 폴더에서 그 폭의 `bwrapi.dll`을 가져온다.
  - `Environment`는 그 게임을 위한 변수를 더한다. 인스턴스별 BWAPI 설정(`BWAPI_CONFIG_<SECTION>__<KEY>`) 같은 것이다.
  - `Flags = BwrStartFlags.OtherInstances`는 같은 실행 파일의 게임이 도는 중에도 게임을 켜게 한다.
- DLL은 `StartGame`이 돌아온 뒤에 설치된다. `BwrSession.OpenWithCommands(processId, timeout)`는 세션이 명령을 받게 되면 돌려준다.
- 실행 중인 게임에는 `BwrSession.Attach(processId, timeout)`(`timeout`이 null이면 Python처럼 30초)가 게임 안 DLL을 넣고 세션이 명령을 받게 되면 돌려준다. `InjectDll`은 적재만 한다.
- `Stage()`는 게임이 어디까지 왔는지, `Capabilities()`는 이 세션이 무엇을 할 수 있는지 알려 준다.
- `BwrSession.Games()`는 실행 중인 StarCraft 프로세스(프로세스 ID, 포인터 폭, 게임 안 DLL이 도는지, 창 핸들)를 세션 없이 나열한다.
- `BwrSession.ConfigString(section, key)`와 `ConfigInt(section, key, defaultValue)`는 이 프로세스의 BWAPI 설정(`BWAPI_CONFIG_<SECTION>__<KEY>` 변수, 없으면 `bwapi.ini`)을 읽는다. `InstanceNumber()`는 이 프로세스의 BWAPI 인스턴스 번호다(첫 게임이 1). `session.ConfigApply()`는 게임 안 DLL에 `bwapi.ini`를 게임에 적용하라고 요청한다. 스스로는 아무것도 적용하지 않는다.

### 로비, 메뉴, 웹 panel

- 요청: `LobbyCreate`(싱글 플레이, LAN, Battle.net 방 만들기·참가), `LobbySetSlot`, `LobbyMove`, `LobbyStart`, `LobbyCancel`, `MatchStart`(플레이어 설명으로 로비 화면 없이 경기를 시작)는 `BwrRequest`를 돌려준다. 한 번에 하나만 돈다.
- `Poll`, `Wait`, `WaitAsync`가 그 `BwrOutcome`을 준다. `Wait`는 취소할 수 없는 native 호출 하나이고, `WaitAsync`는 `CancellationToken`을 받는다.
  - `State`는 효과가 게임에 나타난 뒤에야 `Ok`다.
  - `Failed`(명령은 `Unavailable`, `NotExecuted`도)는 이유가 `Message`에 담겨 온다.
  - `Expired`는 게임이 그 결과를 버렸다는 뜻이다(끝나지 않은 요청은 몇 개든 전부 보관한다. 끝난 요청은 게시한 세션이 열려 있고 아무 세션도 읽지 않은 동안 남고, 읽혔거나 그 세션이 닫힌 뒤에는 그런 결과가 64개보다 많아질 때까지 남는다).
- `LobbyRead`는 플레이어 슬롯 8개, 이어서 관전자 슬롯 4개(없는 로비에서는 `None`), 로컬 플레이어의 슬롯을 보여 준다. 네트워크 host는 `LobbySetSlot`으로 관전자 슬롯을 열고 닫는다. `LobbyMove`는 플레이어를 슬롯 사이로 옮긴다(host는 아무 플레이어나, 참가한 플레이어는 자신만).
- `MenuRead`는 열린 메뉴 화면과 그 컨트롤을 나열하고, `MenuEntry`는 목록이나 combo box의 항목을 읽는다. `MenuPress`와 `MenuSelect`는 컨트롤을 누르고 항목을 고른다(각각 `BwrRequest`를 돌려준다).
- `MenuHide(screen, id)`는 그 이름의 열린 모든 화면에서 컨트롤(id 0은 화면 전체)을 숨긴다. `MenuHide(screen, id, hidden: false)`나 세션이 끝날 때까지 이어진다(`Capabilities()`에 `Screen`이 있다).
- `PanelHtmlSet(panel, html)`은 세션이 열려 있는 동안 게임이 web panel의 페이지를 서빙할 때마다 거기에 HTML을 넣는다. 설정 화면의 탭(`OptionsPanel`) 같은 것이다. null이면 뺀다(`Capabilities()`에 `PanelHtml`이 있다. [설정 화면의 탭](https://github.com/moccohello/bwrapi/blob/main/docs/BUILDING-TOOLS.ko.md#설정-화면의-탭)).
- `PanelOpen(panel)`은 `GameCreatePanel` 같은 Battle.net web panel에 연결한다. `PanelSend(panel, endpoint, dataJson)`은 그 panel 자신의 페이지처럼 메시지를 보내고, `PanelNext(panel, timeout)`은 게임의 다음 메시지를 JSON `{"endpoint":...,"data":...}`로 돌려주며(시간 안에 오지 않으면 null), `PanelClose(panel)`은 연결을 닫는다. 변경은 연결이 열려 있는 동안만 유지된다. 게임은 panel의 가장 새 연결에만 답하므로, 하나를 열면 게임이 다시 적재할 때까지 화면 자신의 페이지에서 panel을 가져간다.

### 명령

명령에는 게임 안 DLL이 필요하다. DLL이 들어가기 전에 연 세션은 DLL이 들어간 뒤에 명령을 보낸다.

- 명령 종류마다 메서드 하나가 있는 `BwrCommandBatch`를 만든다(`batch.Move(unitIds, x, y)`, `batch.PrintText("hello")`). 유닛 id와 텍스트의 사본을 보관한다.
- `Submit(batch)`는 순서대로 대기열에 넣고 그 id를 돌려준다(`Submit(batch, ids)`는 id를 내 span에 쓴다). `Clear()`는 다음 회차를 위해 batch를 비운다.
- `ResultPoll(id)` 또는 `ResultWait(id, timeout)`은 명령이나 요청의 `BwrOutcome`을 돌려준다. frame 경계가 명령을 실행하기 전까지는 `Pending`, 이유가 `Message`에 담긴 `Failed`, `Unavailable`, `NotExecuted`, 마지막 1024개보다 오래된 명령은 `Expired`다.
- 선택과 그룹: `Select`, `SelectAdd`, `SelectRemove`는 유닛 id를 1~12개 받는다. `GroupSet`과 `GroupAdd`는 선택을 그룹에 저장하거나 더하고, `GroupSelect`는 숫자 키처럼 그것을 불러온다. 유닛 id가 없는 order는 그때 선택된 유닛에게 간다. `BwrSource.Groups`는 모든 플레이어의 그룹을 읽는다.

```csharp
BwrCommandBatch batch = new BwrCommandBatch()
    .Select([firstUnitId, secondUnitId])
    .GroupSet(1)
    .GroupSelect(1)
    .Move([], 640, 480)
    .PrintText("hello");
ulong[] ids = session.Submit(batch);
batch.Clear();
BwrOutcome result = session.ResultWait(ids[0], TimeSpan.FromSeconds(1));
if (result.State != BwrResultState.Ok)
    Console.WriteLine(result.Message);
```

- 세션 메서드는 구조체의 `Size`를 채운다. 직접 `BwrNative`를 부를 때는 `Size`를 정하고 `BwrCommand`의 요소 크기를 직접 넘긴다.
- 키와 마우스: `Key(key, BwrKeyAction.Press)`는 어느 프로세스에서든 게임 창에 키보드 메시지(Windows virtual-key 코드)를 게시한다. `Mouse(x, y, action)`은 게임 화면 픽셀에 마우스 이벤트를 넣고(`WheelUp`과 `WheelDown`은 휠을 돌린다) 게임 안 DLL이 필요하다. 수정 키는 `Shift`, `Control`, `Alt`를 action에 합친다(`BwrKeyAction.Press | BwrKeyAction.Control`). 게임 안 DLL이 있으면 게임은 정확히 그 키들을 본다.
- 파일과 저장(게임 안 DLL): `FileCopy(name, path)`는 게임의 archive에서 파일을 꺼내 복사하고, `GameSave(name)`는 진행 중인 경기를 저장한다. 각각 `BwrRequest`를 돌려준다.
- `ReplayCommands(fromOffset, buffer, out nextOffset)`은 경기의 리플레이 스트림의 명령을 `buffer`(1024바이트 이상)에 복사하고 쓴 바이트 수를 돌려준다. `nextOffset`을 다음 `fromOffset`으로 넘기면 각 명령을 한 번씩 받는다. 0바이트에 `nextOffset`이 0이면 새 경기가 시작했다는 뜻이다. 항목은 little-endian packed `u32` game frame, `u8` 플레이어 슬롯, `u8` 길이, 명령 바이트다.

### 그리기, 인터페이스, 입력

이것들은 게임이 게임 안 DLL을 돌리면(`Capabilities()`에 `Screen`이 있다) `Open`(게임 밖)으로 연 세션에서도 `OpenSelf()`로 연 세션처럼 된다.

- `Draw`는 게임 화면에 도형과 글자를 보여 준다. `resolution: BwrDrawResolution.Render`이면 게임의 렌더러가 자신이 렌더하는 해상도로 그리며, 둥글고 부드러운 가장자리의 도형, 설치된 글꼴, `BwrShapeKind.Sprite` 이미지를 쓸 수 있다. `RenderWait`는 게임의 다음 화면 갱신을 기다린다.
- 이미지: `ImageSet(image, width, height, rgbaPixels)`, 또는 다른 프로세스의 Direct3D 11 공유 texture는 `ImageShare(image, handle)`. `ImageState`가 준비된 때를 알려 준다. `ImageGame(image, BwrGameImage.Wireframe, id)`는 게임 자신의 자료의 그림을 쓴다.
- 글꼴: `FontSet(font, BwrFontSource.System, family, pixelSize)`는 도형이 `BwrShape.Font`에 지정하는 설치된 글꼴을 정한다. `BwrFontSource.Game`은 게임 글꼴의 face를 쓰고(`GameFontRead(gameFont)`가 나열한다), `BwrFontSource.GameData`는 게임 데이터의 글꼴 파일을 쓴다. `TextSize(text, shape, resolution)`는 텍스트를 잰다.
- 인터페이스: `UiHide(BwrPart.Hud | BwrPart.World)`, `TintSet`(`SetMultiply`와 `SetPlayerColor`로 정하는 `BwrTint` 표), `CursorScale`, `CursorRead`, 콘솔 뒤에 월드를 그리는 `WorldHeight(1)`, 탐험하지 않은 지도 부분을 밝히는 `UnexploredShade`. HUD 너머는 `BwrCapabilities.ScreenParts`가 필요하다.
- `FilterSet(BwrFilterKind.Tint, 0.5f, [1f, 0f, 0f, 1f])`는 화면 전체에 색조, 주사선, 비네트를 보여 준다.
- 대상: `Target`, `TargetId`, `Layer`, `Key`, `Duration`, `BackdropBlur`가 있는 `BwrShape`는 유닛, 콘솔 부분, 메뉴 컨트롤, 미니맵 위에 놓이고, 게임의 layer 사이에 그려지고, 목록 사이를 부드럽게 오가며, 유리처럼 만들 수 있다. `TargetRead(BwrShapeTarget.Unit, id)`는 대상의 사각형을 읽고, 같은 인자의 `TargetUnwatch`는 그 감시를 끝낸다(`ScreenParts`).
- 입력: `InputCapture`, `InputPoll`, `InputText`는 플레이어의 마우스와 키보드를 게임 대신 대기열로 가져간다.
- 이벤트와 소리: `EventsSubscribe([BwrEventKind.UnitDestroy, BwrEventKind.UnderAttack])`와 `EventsPoll(Span<BwrEvent>, out lost)`(`BwrCapabilities.Events`). `SoundSet`, `SoundPlay`, `SoundStop`은 WAV 파일을 재생한다(`Sound`). `BwrEventKind.GameSound`를 쓴 `SoundRule`은 `StartGame`이 켠 게임에서 게임 자신의 소리를 끄거나, 크기를 바꾸거나, 바꿔 놓는다(`GameSounds`).

### 세션 없이

- `BwrSession.DatRead(game, BwrSource.DatUpgrades | BwrSource.DatTech)`는 `DatUnits`부터 `DatOrders`까지의 표를 게임 설치의 데이터 파일(실행 파일이나 폴더)에서 lease로 읽는다. upgrade와 tech의 아이콘 번호(`BwrDatUpgrades.Icon`, `BwrDatTech.Icon`)를 경기 전에도 알 수 있다. 값은 파일 자신의 값이며, 경기 중 `TryAcquire`가 가지는 경기 시작 때의 목표 획득 거리 변경과 `SetDat` 변경은 들어 있지 않다.
- `BwrSession.PictureRead(gameExecutable, BwrGameImage.CommandIcon, ids, maxSide: 48)`는 게임 자신의 그림의 픽셀을 꺼내 복사한다(`BwrGamePicture`).
- 둘 다 실행 중인 게임이나 게임 안 DLL이 필요 없다.

### 게임 안에서

- `BwrSession.OpenSelf()`는 게임 안에서 도는 module의 세션을 연다. .NET module은 `Inject`가 적재하는 x64 게임용 NativeAOT 라이브러리다. InGameOverlay 예제를 본다.
- 이런 세션에서 `FrameCallbackSet`, `LoopCallbackSet`, `InputCallbackSet`, `RenderCallbackSet`은 게임이 자기 스레드에서 부르는 함수(`UnmanagedCallersOnly` 메서드, 게임은 그것이 돌아올 때까지 기다린다)를 등록한다.
- 거기서 `TextSize`는 게임 자신의 글꼴(`BwrShape.Font` 0)로 텍스트를 잰다.
- `Open`으로 연 세션에서 이것들은 `BwrStatus.Unsupported`를 던진다. `Capabilities()`가 미리 알려 준다(`Callbacks`).
- `ChatCapture`와 `ChatNext`는 두 종류의 세션 모두에서 채팅 줄을 가져간다(`Chat`).
- `BwrSession.Inject(processId, module, exportName)`는 module DLL을 실행 중인 게임에 적재한다.

## 문서

- C ABI 레퍼런스(함수, 상태 코드, 모든 source와 열과 그 단위): https://github.com/moccohello/bwrapi/blob/main/docs/C-ABI.md
- BWRAPI: https://github.com/moccohello/bwrapi
