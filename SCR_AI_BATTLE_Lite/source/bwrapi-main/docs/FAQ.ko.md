# FAQ

[English](FAQ.md)

C ABI 위의 프로그램(핵심 패키지 `bwrapi`, `bwrapi-windows.zip`, `BwrApi.Client`)과 BWAPI 4.4 봇(패키지 `bwrapi-bwapi`)을 위한 짧은 답이다. 자세한 내용이 있는 쪽을 함께 적었다. 실패하는 일의 메시지와 조치는 [문제 해결](TROUBLESHOOTING.ko.md)에 있다.

차례: [공식 BWAPI인가?](#공식-bwapi인가) · [Brood War 1.16.1, Linux, Wine을 지원하는가?](#brood-war-1161-linux-wine을-지원하는가) · [게임이 패치되면 어떻게 되는가?](#게임이-패치되면-어떻게-되는가) · [Battle.net에서 되는가?](#battlenet에서-되는가) · [내 봇은 32비트여야 하는가, 64비트여야 하는가?](#내-봇은-32비트여야-하는가-64비트여야-하는가) · [봇이나 게임이 느리다](#봇이나-게임이-느리다) · [봇을 리플레이에서 돌릴 수 있는가?](#봇을-리플레이에서-돌릴-수-있는가) · [게임이나 봇을 여러 개 동시에 돌릴 수 있는가?](#게임이나-봇을-여러-개-동시에-돌릴-수-있는가) · [BWRAPI가 게임을 켜면 봇이 왜 다르게 동작하는가?](#bwrapi가-게임을-켜면-봇이-왜-다르게-동작하는가) · [붙은 게임에서 게임 소리 규칙이 왜 `BWR_UNSUPPORTED`로 실패하는가?](#붙은-게임에서-게임-소리-규칙이-왜-bwr_unsupported로-실패하는가) · [x86 게임이 아주 긴 빠른 경기에서 왜 끝나 버리는가?](#x86-게임이-아주-긴-빠른-경기에서-왜-끝나-버리는가)

## 공식 BWAPI인가?

아니다. BWRAPI는 자기 저장소를 가진 별도 프로젝트다. BWAPI 부분인 패키지 `bwrapi-bwapi`([bwapi/README.md](../bwapi/README.ko.md))는 공식 BWAPI 4.4의 헤더, client 라이브러리, 소스를 다시 쓴다(고정한 커밋의 것. [THIRD_PARTY_NOTICES.md](../bwapi/THIRD_PARTY_NOTICES.md) 참고). BWAPI 4.4용으로 빌드한 봇은 공식 공유 메모리·파이프 프로토콜로 BWRAPI의 server에 연결하고, server가 공식 `GameData`를 채운다. 봇이 보는 것은 BWAPI 4.4를 따르며, 남은 차이는 [BWAPI 호환](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md)에 나열했다. BWRAPI는 Blizzard Entertainment가 만들거나 보증하지 않는다([README, 고지](../README.ko.md#고지)).

## Brood War 1.16.1, Linux, Wine을 지원하는가?

셋 다 지원하지 않는다. BWRAPI는 StarCraft: Remastered 1.23.10.13515의 x64 게임과 x86 게임만 지원하고 다른 것은 지원하지 않는다. BWAPI 4.4 헤더로 빌드한 봇은 그대로 돌아간다. BWAPI 4.1~4.3 헤더로 빌드한 봇은 4.4 헤더로 다시 빌드해야 한다([BWAPI 4.4에서 옮기기](../bwapi/docs/PORTING.ko.md#그대로-두는-것과-바꾸는-것)).

게임에 연결하는 것은 Windows에서만 되고, BWRAPI는 Windows 10과 11 64비트를 지원한다. `bwapi.ini`의 `[config] shared_memory` 키는 BWAPI처럼 동작한다: `OFF`면 `GameData`를 게임 프로세스 안에만 두고 공유 메모리·game table·파이프를 만들지 않으므로, BWAPI 봇 중에는 x86 게임 안의 AI 모듈만 돈다([키](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#config)). `bwrapi-bwapi`의 순수 Python 부분은 다른 시스템에서도 import되고, Linux에서는 저장소의 `cargo xtask build`와 `test`가 Rust와 Python 부분만 돌린다([CONTRIBUTING.md](../CONTRIBUTING.ko.md#빌드와-시험)).

## 게임이 패치되면 어떻게 되는가?

BWRAPI는 게임의 메인 모듈의 이미지 크기와 빌드 시각으로 게임을 알아보고, 다른 판은 모두 `BWR_UNSUPPORTED_BUILD`로 거절한다. 메시지에 찾은 판과 지원하는 판이 나온다. BWRAPI에는 모르는 판을 읽는 수단이 없다. 새 판을 더한 BWRAPI 릴리스가 그 판을 지원한다. 판을 더하려면 `Layout`을 줘야 한다([구조, 지원하는 게임 판](ARCHITECTURE.ko.md#지원하는-게임-판)). 새 판에 대한 이슈를 열 때는 메시지 전체를 넣어라([이슈](../README.ko.md#문제-신고와-기여)).

## Battle.net에서 되는가?

BWRAPI는 C ABI의 로비 호출과 `auto_menu = BATTLE_NET`으로 Battle.net 게임을 열고 목록에 있는 게임에 들어갈 수 있고, 그 경기에서 봇이나 도구를 돌릴 수 있다. 그런 게임에서 `Game::isBattleNet()`은 참이다([Battle.net](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#battlenet)). 게임을 열고 목록에 있는 공개 게임에 들어가는 것(비공개 게임은 비밀번호로)이 BWRAPI가 Battle.net에서 조작하는 전부이고, 다른 화면은 조작하지 않는다([README, 알려진 한계](../README.ko.md#알려진-한계)).

## 내 봇은 32비트여야 하는가, 64비트여야 하는가?

- C++ AIModule DLL이나 client 프로그램은 BWAPI와 같이 BWAPI 4.4 헤더로 빌드한 32비트(Win32) 프로그램이다. x86 게임은 DLL을 직접 적재하고, x64 게임은 32비트 loader 프로세스에서 돌린다. 둘 다 된다([봇이 도는 곳](../bwapi/docs/LAUNCHER.ko.md#봇이-도는-곳)).
- Python 봇은 64비트 Python 3.11 이상이 필요하다. 32비트 Python은 그렇다고 알리는 오류로 거절한다. 64비트 Python은 x86 게임과 x64 게임을 모두 읽고 켠다.
- C ABI 프로그램은 x64여도 x86이어도 된다. x64 프로그램은 x64 게임과 x86 게임을 읽고, x86 프로그램은 x86 게임만 읽는다([도구 만들기](BUILDING-TOOLS.ko.md#인터페이스-고르기)).
- .NET 프로그램은 x64 또는 x86 프로세스의 net10.0이다([`BwrApi.Client`](../dotnet/BwrApi.Client/README.ko.md)).

## 봇이나 게임이 느리다

기본인 sync 모드에서는 BWAPI처럼 게임이 frame마다 봇을 기다리므로, `onFrame`이 느리면 게임이 느려진다. `onFrame`을 빠르게 만들거나 `--mode async`를 써라. async에서는 게임이 기다리지 않고, 봇의 명령은 봇이 답한 뒤 첫 frame에 실행된다([문제 해결](TROUBLESHOOTING.ko.md#봇과-함께-게임이-느리게-돈다), [Async 모드](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#비동기-모드)). 게임 창을 최소화하면 게임이 완전히 멈춘다([문제 해결](TROUBLESHOOTING.ko.md#게임을-최소화하면-모든-것이-멈춘다)).

## 봇을 리플레이에서 돌릴 수 있는가?

된다. BWAPI 봇은 BWAPI가 보여 주는 대로 리플레이를 본다(`Broodwar.isReplay()`, `self()` 없음). C ABI는 그 frame에 `BWR_FRAME_FLAG_REPLAY`를 달고 `local_player`를 255로 주며, `bwr_replay_commands`가 리플레이에 든 명령을 나열한다. `auto_menu`에서는 `map` 키에 리플레이 파일을 적을 수 있다([`map`](BWAPI-INI.ko.md#auto_menu)). 리플레이를 읽는 도구: [도구 만들기](BUILDING-TOOLS.ko.md#도구-네-가지).

## 게임이나 봇을 여러 개 동시에 돌릴 수 있는가?

된다.

- **게임 여러 개**: 각각 `bwrapi-launcher run ... --game <StarCraft.exe> --multi-instance`로 켜거나, 프로그램에서 `bwr_start`와 `BWR_START_FLAG_OTHER_INSTANCES`(Python `start_game(..., other_instances=True)`)로 켠다. 그렇게 하지 않으면 두 번째 게임이 바로 끝나므로 둘 다 켜기를 거절한다([문제 해결](TROUBLESHOOTING.ko.md#게임이-시작하자마자-닫힌다)). 게임마다 `environment`의 `BWAPI_CONFIG_<SECTION>__<KEY>` 변수로 자기 `bwapi.ini` 설정을 줄 수 있다([게임 여러 개](BWAPI-INI.ko.md#게임-여러-개), [도구 만들기](BUILDING-TOOLS.ko.md#도구-네-가지)).
- **봇끼리 대결**: 한 게임이 LAN 로비를 열고 다른 게임이 들어가며, 각자 자기 봇을 돌린다. `Game::getInstanceNumber()`로 구별한다. 게임이 여러 개 돌고 있으면 쓸 게임을 `--process-id <PID>`로 지정한다.
- **server마다 봇 하나**: BWAPI server는 한 번에 봇 하나만 받는다. 두 번째 봇은 첫 봇이 연결을 끊을 때까지 기다리거나 다른 게임에서 돈다([문제 해결](TROUBLESHOOTING.ko.md#server에-이미-client가-있다)).
- **C ABI 프로그램**: 세션 여러 개가 같은 게임을 읽을 수 있고, 명령을 보내는 세션은 수와 관계없이 각자 자기 명령 lane을 쓴다([구조, 제출과 결과](ARCHITECTURE.ko.md#제출과-결과)).

## BWRAPI가 게임을 켜면 봇이 왜 다르게 동작하는가?

BWRAPI가 켠 게임(`bwrapi-launcher run --game`, `bwr_start`)에는 게임 자기 코드가 돌기 전에 `bwrapi.dll`이 들어 있다. 그래서 BWRAPI가 x64 게임과 x86 게임에 *코드 패치*를 둘 수 있다. 코드 패치는 match 루프의 모든 step(경기나 리플레이가 멈춰 있을 때, 끝난 리플레이에서도)과 게임이 경기를 떠나기 전에 봇을 부른다. BWRAPI가 붙은 게임에는 이것이 없다. 멈춘 동안의 `onFrame`은 게임 안 DLL의 루프 통과를 따르고, 일찍 떠난 경기의 `onEnd`는 게임이 경기를 떠난 뒤에 온다. 표는 [BWAPI 봇, 어디서 무엇이 되나](../bwapi/README.ko.md#어디서-무엇이-되나)에 있고, 정확한 규칙은 [진행하지 않는 frame](../bwapi/docs/BWAPI-COMPATIBILITY.ko.md#멈춰-있는-frame)에 있다.

프로그램은 게임에게 둘 중 어느 쪽인지 물을 수 있다. 게임에 코드 패치가 있으면 `bwr_capabilities`의 `BWR_CAP_EVERY_FRAME`이 켜진다. 차이의 전체 목록: [도구 만들기, 켠 게임과 붙은 게임](BUILDING-TOOLS.ko.md#켠-게임과-붙은-게임).

## 붙은 게임에서 게임 소리 규칙이 왜 `BWR_UNSUPPORTED`로 실패하는가?

`bwr_sound_rule`과 `BWR_EVENT_GAME_SOUND` 사건에는 `BWR_CAP_GAME_SOUNDS`가 필요하다. 게임 안 DLL은 설치할 때 게임의 소리 재생 함수를 detour하는데, 게임 코드가 패치를 받는 곳에서만 된다. BWRAPI가 켠 게임(`bwr_start`, `bwrapi-launcher run --game`)에서는 되고, 나중에 붙은 게임에서는 안 된다. 내 소리를 재생하는 것(`bwr_sound_set`, `bwr_sound_play`)과 다른 사건은 둘 다에서 된다. [도구 만들기](BUILDING-TOOLS.ko.md#사건과-소리)를 보라.

## x86 게임이 아주 긴 빠른 경기에서 왜 끝나 버리는가?

경기 하나가 아주 길어지면 메모리가 부족해진다. 길고 빠른 실행에는 x64 게임을 써라. 한계와 조치는 [문제 해결](TROUBLESHOOTING.ko.md#x86-게임이-아주-긴-빠른-경기에서-끝난다)에 있다.
