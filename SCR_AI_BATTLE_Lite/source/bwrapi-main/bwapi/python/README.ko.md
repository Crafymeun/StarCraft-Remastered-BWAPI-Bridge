# BWRAPI BWAPI

[English](README.md)

StarCraft: Remastered 1.23.10의 x64판과 x86판에서 Python이나 C++로 만든 BWAPI 4.4 봇을 실행한다. 기존 C++ 봇은 다시 빌드할 필요가 없다. 같은 버전의 패키지 `bwrapi` 위에 만들어졌으며, 설치할 때 함께 설치된다.

문서: [bwapi/README.md](https://github.com/moccohello/bwrapi/blob/main/bwapi/README.ko.md). 프로젝트 홈: [github.com/moccohello/bwrapi](https://github.com/moccohello/bwrapi).

BWRAPI는 비공식 프로젝트이며 Blizzard Entertainment가 만들거나 보증하지 않는다.

## 패키지에 든 것

- `bwrapi_bwapi`: Python으로 쓴 BWAPI 4.4 API. 이름과 규칙은 BWAPI 4.4 C++와 같다. 봇은 `bwrapi-run`으로 실행한다.
- `bwrapi_bwapi.launcher`: BWAPI server를 StarCraft에 넣고(실행 중인 게임이든 직접 켠 게임이든) BWAPI 4.4 봇(AIModule DLL과 client 프로그램)을 시작한다. `bwrapi-launcher`로 실행한다.
- 네이티브 파일: x64·x86 게임용 BWAPI server `bwrapi_bwapi.dll`과 x86 loader. `bwrapi.dll`과 주입기는 패키지 `bwrapi`에 들어 있다.

요구 사항: Windows 10/11 64비트, StarCraft: Remastered 1.23.10.13515(다른 판은 거절한다), 64비트 Python 3.11 이상. 봇이 BWAPI 4.4와 다르게 보는 것: [알려진 한계](https://github.com/moccohello/bwrapi/blob/main/bwapi/README.ko.md#알려진-한계).

## 첫 봇

[bwapi/examples/bot.py](https://github.com/moccohello/bwrapi/blob/main/bwapi/examples/bot.py)를 `bot.py`로 저장한다. 일꾼을 보내 채집하게 하고 일꾼을 더 훈련한다.

StarCraft: Remastered를 켜고 컴퓨터 상대 사용자 지정 게임을 연 다음 실행한다.

```powershell
bwrapi-run bot.py --inject        # puts the server into the running game, then connects
```

게임 화면에 frame 카운터가 나오고 일꾼이 채집한다. 봇은 Ctrl+C로 멈춘다.

## 기존 C++ 봇

```powershell
bwrapi-launcher doctor C:\Bots\MyBot.dll    # checks the DLL and lists the running games
bwrapi-launcher run C:\Bots\MyBot.dll       # puts the server in and starts the bot
```

x86 게임은 다음 경기가 시작될 때 봇을 적재한다. x64 게임은 별도의 x86 프로세스에서 봇을 바로 실행하며, 작업 폴더는 DLL이 있는 폴더다(`--directory <bwapi-data가 든 폴더>`로 바꾼다, [작업 폴더](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md#작업-폴더)). [봇이 도는 곳](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md#봇이-도는-곳)과 [BWAPI 4.4에서 옮겨 오기](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/PORTING.ko.md)를 본다.

`bwrapi-run`과 `bwrapi-launcher`는 각각 `python -m bwrapi_bwapi.run`, `python -m bwrapi_bwapi.launcher`와 같다.

## 봇 없이 경기 보기

`connect(inject=True)`는 BWAPI server를 실행 중인 게임에 넣고 연결된 client를 돌려준다. [bwapi/examples/observe.py](https://github.com/moccohello/bwrapi/blob/main/bwapi/examples/observe.py)는 내가 플레이하는 동안 플레이어별 유닛 수를 출력한다.

## 문서

- [BWAPI README](https://github.com/moccohello/bwrapi/blob/main/bwapi/README.ko.md): 설치, 첫 봇, 봇 실행, 라이선스
- [Python 안내](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/PYTHON.ko.md): Python BWAPI API와 C++와 다른 점
- [Launcher 안내](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/LAUNCHER.ko.md): 명령, 봇이 도는 곳, launcher가 내 PC에서 바꾸는 것
- [BWAPI 4.4에서 옮겨 오기](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/PORTING.ko.md)
- [BWAPI 4.4와의 호환](https://github.com/moccohello/bwrapi/blob/main/bwapi/docs/BWAPI-COMPATIBILITY.ko.md)
- [BWAPI 문서](https://bwapi.github.io/): BWAPI 4.4 API의 이름과 뜻
