# BWRAPI

[English](README.md)

BWRAPI는 StarCraft: Remastered 1.23.10의 x64 판과 x86 판에서 게임 상태를 표로 읽고 C ABI로 명령을 보낸다. HUD, launcher, 래더, 분석 도구를 위한 것이다.

이것은 C ABI의 Python 패키지다. 프로젝트 홈과 전체 문서: [github.com/moccohello/bwrapi](https://github.com/moccohello/bwrapi). BWAPI 4.4 봇은 별도 패키지 `bwrapi-bwapi`로 돌리며, 그 패키지가 이 패키지를 설치한다.

BWRAPI는 Blizzard Entertainment가 만들거나 보증하지 않은 비공식 프로젝트다.

## 패키지에 든 것

- `bwrapi.native`: `bwrapi.dll`의 C ABI 1.0 바인딩.
- x64 게임과 x86 게임용 네이티브 파일: `bwrapi.dll`과 주입기 `bwrapi-inject.exe`.

요구 사항: Windows 10/11 64비트, StarCraft: Remastered 1.23.10.13515(다른 판은 거절한다), 64비트 Python 3.11 이상. BWRAPI가 다루지 않는 것: [알려진 한계](https://github.com/moccohello/bwrapi#known-limitations).

## C ABI로 게임 읽기

게임에 아무것도 넣을 필요가 없다. `native.games()`가 실행 중인 게임을 PID와 함께 나열한다.

```python
from bwrapi import native

abi = native.abi
pid = native.games()[0].pid                   # the first running game
with native.Session.open(pid) as session:
    session.subscribe(abi.SOURCE_UNITS)
    session.step(1000)                        # wait up to 1000 ms for a frame that carries the table
    lease = session.acquire()                 # None when no match is running
    if lease is not None:
        with lease as frame:                  # read tables only inside this block
            if frame.units is not None:       # None when the frame does not carry this source
                print(frame.units.rows, "units")
```

호출이 실패하면 `bwrapi.errors.NativeCallError`가 발생한다. 더 긴 예제: [examples/python/abi_read_units.py](https://github.com/moccohello/bwrapi/blob/main/examples/python/abi_read_units.py).

- **명령**에는 게임 안 DLL이 게임에 있어야 한다. `native.Session.attach(pid)`가 DLL을 넣고 명령을 받을 때까지 기다린다(`timeout_ms`, 기본 30 000 ms). `native.Session.start_game(executable)`은 처음부터 DLL이 있는 게임을 켠다.
- **그리기**, 이미지, 글꼴, 플레이어의 입력은 게임이 게임 안 DLL을 돌리고 있으면(`session.capabilities() & abi.CAP_SCREEN`) 내 프로그램에서도 된다. [abi_panel.py](https://github.com/moccohello/bwrapi/blob/main/examples/python/abi_panel.py)를 보라. 유닛에 붙는 도형, 사건, 소리는 [abi_events.py](https://github.com/moccohello/bwrapi/blob/main/examples/python/abi_events.py)를 보라.
- 콜백, `bwr_open_self`, 게임 자기 글꼴로 글자 재기는 Python이 아니라 게임 안 네이티브 모듈(C, C++, Rust, .NET)이 필요하다. 채팅 캡처는 게임 밖에서 된다.
- 기다리는 호출은 모두 밀리초(`timeout_ms`)를 받는다. `help(bwrapi.native)`가 어떤 C 함수가 어떤 Python 이름인지 나열한다.

`session.acquire_last()`는 방금 끝난 경기의 결과를 읽는다([abi_match_result.py](https://github.com/moccohello/bwrapi/blob/main/examples/python/abi_match_result.py)). `start_game(..., environment=..., other_instances=True)`는 게임 여러 개를 각자의 설정으로 켠다([abi_start_instances.py](https://github.com/moccohello/bwrapi/blob/main/examples/python/abi_start_instances.py)).

`native.dll_path(arch)`와 `native.injector_path(arch)`는 패키지에 든 비트 수별 `bwrapi.dll`과 `bwrapi-inject.exe`의 경로를 준다.

휠이 `py3-none-win_amd64`인 것은 Windows 네이티브 파일을 담기 때문이다. 게임에 연결하는 것은 Windows에서만 된다.

## 클론에서 빌드

휠에는 `cargo xtask package`가 빌드하는 파일(`bwrapi.dll`, 주입기)과 생성되는 `bwrapi/_native.py`가 들어가므로, 깨끗한 클론에서 `pip install ./python`은 되지 않는다. 저장소 루트에서 `cargo xtask test`(`_native.py`를 만들고 이 시험을 돌린다)나 `cargo xtask package`(`<out>/dist`에 휠도 빌드한다)를 실행하라.

## 문서

- [README](https://github.com/moccohello/bwrapi#readme): 개요, 빠른 시작, 패키지
- [Python 안내](https://github.com/moccohello/bwrapi/blob/main/docs/PYTHON.ko.md)
- [문제 해결](https://github.com/moccohello/bwrapi/blob/main/docs/TROUBLESHOOTING.ko.md)
- [C ABI 레퍼런스](https://github.com/moccohello/bwrapi/blob/main/docs/C-ABI.md): 함수, source, 열, 명령
