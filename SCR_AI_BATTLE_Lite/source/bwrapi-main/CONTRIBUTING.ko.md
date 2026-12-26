# 기여하기

[English](CONTRIBUTING.md)

이슈와 pull request를 환영한다. 버그와 봇 호환 보고에는 이슈 템플릿을 쓴다. 코드를 어디부터 읽을지는 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.ko.md)에 있다.

## 폴더

저장소에는 버전이 하나인 제품 둘이 있다. 핵심은 `bwapi/` 밖의 전부이고, BWAPI 4.4 호환은 `bwapi/`에 있으며 핵심을 공개 C ABI로만 쓴다.

- `crates/`: `bwrapi.dll`, 주입기, C ABI의 Rust 워크스페이스([구조, 1절](docs/ARCHITECTURE.ko.md#1-구성과-소유)).
- `python/`: Python 패키지 `bwrapi`(`bwrapi.native`)와 그 시험.
- `dotnet/`: .NET 바인딩 `BwrApi.Client`와 그 xUnit 시험.
- `examples/`: C, Python, C#으로 쓴 C ABI 예제.
- `docs/`: 핵심의 문서, 그리고 두 제품의 FAQ와 문제 해결.
- `package/`: `bwrapi-windows.zip`의 `README.txt`.
- `xtask/`: `cargo xtask`.
- `bwapi/`: BWAPI server, x86 loader, Python 패키지 `bwrapi-bwapi`, `bwrapi-bwapi-windows.zip`의 SDK 폴더, 그 예제와 문서([bwapi/README.md, 폴더](bwapi/README.ko.md#폴더)).
- `skills/bwrapi/`와 `llms.txt`: AI 코딩 에이전트용 안내.

## 빌드와 시험

### 도구

전부 빌드하는 Windows에서:

| 도구 | 버전 | 비고 |
|---|---|---|
| rustup으로 설치한 Rust | `rust-toolchain.toml`이 고정한 것(1.96.0). 대상은 `x86_64-pc-windows-msvc`와 `i686-pc-windows-msvc` | 체크아웃 안에서 `rustup toolchain install`을 하면 그 파일에서 둘 다 `rustfmt`, `clippy`와 함께 설치된다 |
| Visual Studio | C++ 데스크톱 워크로드 포함(x64·x86 MSVC 도구, Windows SDK, CMake). 빌드는 toolset을 고정하지 않는다 | CMake의 Visual Studio 생성기가 설치된 Visual Studio를 고르고, x86 loader와 `bwrapi-bwapi-windows.zip`의 라이브러리는 그 toolset으로 빌드한다(`-T`를 configure에 주면 다른 것을 지정한다). CI가 만드는 패키지는 CI 러너 이미지의 Visual Studio를 쓴다. Windows 작업의 `Show the tools` 단계가 그것을 출력한다 |
| CMake | `bwapi`용으로 3.20 이상 | `cargo xtask`는 `PATH`의 `cmake`를 쓰고, 없으면 가장 최신 Visual Studio 설치의 것을 쓴다 |
| Python | 3.11 이상, `python`으로, `pytest`와 함께(`pip install pytest`) | 패키징에는 `setuptools` 77 이상도 필요하며 `pip wheel`이 받는다 |
| .NET SDK | 10 이상 | 프로젝트의 대상은 `net10.0`이다 |
| git | `bwapi`용 | `cargo xtask`가 이것으로 공식 BWAPI 소스를 clone한다 |

Linux(WSL)에서: Rust, git, `python3`로 3.11 이상의 Python과 `pytest`, C++ 컴파일러(`g++` 또는 `clang++`. 일부 Python 시험은 작은 프로그램을 컴파일하며 컴파일러가 없으면 건너뛴다).

### 명령

```
cargo xtask build [core|bwapi]
cargo xtask test [core|bwapi]
cargo xtask package [core|bwapi]
```

범위를 생략하면 각 명령이 둘 다 한다. `core`는 `bwrapi.dll`, 바인딩, Python 패키지 `bwrapi`, .NET이며 BWAPI 소스를 받지도 읽지도 않는다. `bwapi`는 server, loader, Python 패키지 `bwrapi-bwapi`이며, 쓰는 핵심 파일이 없으면 먼저 빌드한다.

- `build`는 x64와 x86용 `bwrapi.dll`을 빌드하고, C 헤더와 .NET·Python 선언을 생성하고, BWAPI server, x86 loader, `bwrapi-bwapi-windows.zip`의 라이브러리를 빌드하고(모두 CMake), 예제가 있는 .NET 바인딩을 빌드한다.
- `test`는 Rust 시험, C++ 시험(ctest), Python 시험(`python -m pytest`이므로 `pytest`가 설치돼 있어야 한다), .NET 빌드와 그 xUnit 시험을 돌린다.
- `package`는 휠 `bwrapi`와 `bwrapi-bwapi`, NuGet 패키지, zip `bwrapi-windows.zip`과 `bwrapi-bwapi-windows.zip`을 `build\dist` 아래에 만든다.
- Linux에서 `build`와 `test`는 cargo와 pytest만 돌린다. `package`는 Windows가 필요하다.

출력은 `build\`로 간다(`--out <folder>`가 바꾼다). 환경 변수는 필요 없다.

**네트워크.** 공식 BWAPI 4.4 소스는 `bwapi/CMakeLists.txt`가 고정한 커밋의 `https://github.com/bwapi/bwapi.git`에서 `build\_deps\bwapi-src`로 clone된다. `test`(Linux도)와 Windows `build`가 그렇게 한다. 오프라인에서는 `--bwapi-source <folder>`로 로컬 사본을 쓴다. `bwapi/include`가 든 폴더다. .NET restore와 pip도 네트워크가 필요하다.

**새 체크아웃에서 가장 짧은 시험 경로**, 어느 시스템에서든:

1. `cargo xtask test`. 아래의 생성 파일을 만들므로, 이후에는 Python 시험만 돌려도 된다.
2. Python 시험만: `python/`(`bwrapi.native` 시험)에서 `python -m pytest -q -p no:cacheprovider`, `bwapi/python/`(BWAPI client와 launcher. `python/`의 `bwrapi`를 경로에 둔다)에서 `python -m pytest -q -p no:cacheprovider --bwapi-source=<BWAPI 4.4 source root>`. source root의 기본값은 `build/_deps/bwapi-src`다. `--host-build=<x64 host build folder>`는 지연 보정 시험 프로그램이 공식 기준값을 주는 빌드를 가리킨다. 이것이 없으면 그 시험은 건너뛴다. 일부만 돌리려면 폴더나 파일을 준다. Windows 전용 전송 시험은 Windows Python으로 돈다.

**게임 없이.** `cargo xtask build`, `test`, `package`의 어느 것도 StarCraft가 설치돼 있어야 하지 않는다. 시험은 fixture, 가짜 실행 파일, BWAPI 소스를 쓴다. 이것은 코드가 빌드되고 스스로와 맞는다는 것을 보여 준다.

**게임과 함께.** 실행 중인 게임에 닿는 것을 바꾸면 실제 게임에서 확인해야 한다. 단위 시험과 빌드는 게임 안 동작을 증명하지 않기 때문이다. frame hook과 다른 hook·패치, 요청, 로비와 메뉴, 그리기, `crates/layout`의 값, `bwapi/`의 server와 loader, launcher가 게임에 하는 일이 그렇다. pull request에 무엇을 확인했는지 적어라: 게임 판, x64인지 x86인지, 어떻게 켰는지(BWRAPI가 켰는지 붙었는지), 무엇을 봤는지. 게임에서 확인하지 않았다면 그렇게 적어라.

**스타일.** Rust는 `cargo fmt --all`로 포맷한다(`rustfmt.toml`이 체크인돼 있다). CI는 포맷하지 않은 코드를 거절한다. CI는 x64 대상과 x86 대상에 `cargo clippy --workspace --all-targets -- -D warnings`를 돌린다. 그 밖에는 변경 주변 코드의 스타일을 따른다. Python에는 포매터 설정이 없다.

## 생성 파일

일부 파일은 git에 없고 빌드가 만든다. `package`는 소스 트리에 아무것도 쓰지 않는다. 휠의 파일은 `build\wheel-src`와 `build\wheel-src-bwapi` 아래에서 조립한다.

| 파일 | 만드는 것 | 비고 |
|---|---|---|
| `python/bwrapi/_native.py` | `cargo xtask build`(와 `test`) | `bwrapi.native`와 launcher가 import하므로, 새 체크아웃에서는 `build`나 `test`를 한 번 돌리기 전에는 pytest가 실패한다 |
| C 헤더 `bwrapi.h`, `Native.g.cs`, `_native.py` | `cargo xtask build` | `build\bindings`에 쓰인다(`_native.py`는 이어서 `python/bwrapi`로 복사된다) |

C 헤더, .NET·Python 선언, [docs/C-ABI.md](docs/C-ABI.md)는 한 원천에서 나온다. `crates/ffi/src`의 공개 함수·struct·enum·상수 정의(`export!`, `abi_struct!`, `abi_enum!`, `constants!`가 각 항목의 Rust 정의와 그 설명인 `///` 주석을 함께 둔다), `crates/ffi/src/generate.rs`(생성기)의 Overview 글, `crates/ffi/src/panel_messages.md`, `crates/engine/src/tables.rs`의 표 정의다. 이것들을 바꾸고 `cargo xtask build`를 돌리면 `docs/C-ABI.md`를 포함해 전부 다시 생성된다. 출력은 직접 고치지 마라. `docs/C-ABI.md`는 git에 있으므로 원천의 변경은 그 파일의 변경으로 나타나고, 커밋하지 않으면 CI가 실패한다.

Python stub `bwrapi_bwapi/types.pyi`, `filters.pyi`, `input_text.pyi`, `game.pyi`, `global_game.pyi`, `api_namespaces.pyi`는 해당 모듈에서 생성된다. 하나를 바꾼 뒤 `bwapi/python/`에서 `python tools/generate_stubs.py`를 돌려라(`--check`는 낡은 stub을 알려 준다).

Python 형 표 `bwrapi_bwapi/_type_data.py`와 `crates/ffi/src/type_numbers.rs`(유닛 종류, order, 무기 종류, upgrade 종류, tech 종류, 플레이어 종류의 번호와 이름. 헤더, 바인딩, `docs/C-ABI.md`가 상수로 나열한다)는 공식 BWAPI 4.4 소스에서 생성된다. `bwapi/python/`에서 `python tools/generate_type_data.py <upstream root>`를 돌려라(root는 `--bwapi-source`처럼 `bwapi/`가 든 곳이다. `--check`는 낡은 파일을 알려 준다).

## 변경

- pull request 하나는 변경 하나로 하고, 그 시험과 영향을 받는 문서를 함께 넣어라.
- 모듈 주소, 레코드 크기, 필드 오프셋은 x64와 x86 모두 `crates/layout`에만 둔다. `crates/engine/src/decode`의 해독기가 이를 읽는다. 새 오프셋은 거기에 넣는다([구조, 1절](docs/ARCHITECTURE.ko.md#1-구성과-소유)). 새 게임 판: [지원하는 게임 판](docs/ARCHITECTURE.ko.md#지원하는-게임-판).
- 봇이 보는 동작은 공식 BWAPI 4.4를 따른다. 차이는 [bwapi/docs/BWAPI-COMPATIBILITY.md](bwapi/docs/BWAPI-COMPATIBILITY.ko.md)에 나열한다.
- 사용자에게 보이는 변경은 [CHANGELOG.md](CHANGELOG.md)에서 가장 새 버전 위의 `Unreleased` 제목 아래에 더한다(없으면 제목을 더한다).
- 코드는 MIT 라이선스다([LICENSE](LICENSE)). `bwapi/`는 공식 BWAPI 4.4 소스(LGPL-3.0)를 바탕으로 하며, 빌드가 그것을 받아 바꾼다(`bwapi/cmake/stage_bwapi44_client.cmake`). BWAPI 패키지에 요구되는 것은 [bwapi/THIRD_PARTY_NOTICES.md](bwapi/THIRD_PARTY_NOTICES.md)에, `bwrapi.dll`의 구성 요소는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있다.

사용자 문서는 영어이고, 손으로 쓴 문서마다 옆에 한국어판 `<name>.ko.md`가 있으며 절 단위로 서로 맞춰 둔다. 한쪽을 바꾸면 같은 변경에서 다른 쪽도 바꾼다. 코드에서 생성하는 레퍼런스([docs/C-ABI.md](docs/C-ABI.md)), 변경 기록, 고지, zip 안의 글은 영어뿐이며 코드와 그 주석도 그렇다. 구성과 변경 규칙의 지도는 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.ko.md)에 있다. 새 문서는 영어로 쓰고 한국어판을 함께 만든다. `llms.txt`와 스킬 `skills/bwrapi/SKILL.md`는 AI 코딩 에이전트에게 BWRAPI 쓰는 법을 알려 준다. 빌드와 시험은 이것을 읽지 않으므로, 공개 이름, 명령줄, 예제 파일, 호출이 게임 안에 필요로 하는 것을 바꾸면 같은 변경에서 둘 다 고친다.

## 지속적 통합

`.github/workflows/ci.yml`은 `main`에 push할 때, pull request에, 태그 `v*`에 돈다.

- **Linux**: `cargo fmt --all -- --check`, `cargo xtask test`(cargo와 pytest), 그리고 빌드가 다시 생성하는 `docs/C-ABI.md`, Python stub, 형 표가 커밋된 것과 같은지 확인한다.
- **Windows**: `cargo xtask build`, `test`, `package`를 돌리고 `build\dist`의 파일을 아티팩트 `packages`로 올린다.
- **릴리스**(태그일 때만): 아래를 보라.

`.github/workflows/publish.yml`은 GitHub release가 게시될 때 돈다. release의 휠과 NuGet 패키지를 받아 그 `SHA256SUMS`와 태그 버전에 맞는지 확인하고, trusted publishing(GitHub environment `pypi`와 `nuget`, API 키 없음)으로 휠은 PyPI에, `BwrApi.Client`와 그 기호 패키지는 nuget.org에 올린다. 이미 올라간 버전은 건너뛴다. release 게시는 태그 커밋의 워크플로 파일로 돌므로, `publish.yml`이 생기기 전에 만든 태그는 release를 게시한 뒤 `main`에서 그 태그를 넣어 워크플로를 직접 실행한다(Actions → Publish packages → Run workflow).

## 릴리스

1. **버전.** 번호가 든 모든 곳을 바꾼다: `Cargo.toml`(`[workspace.package] version`. Rust crate, `cargo xtask package`가 `dotnet pack`에 주는 NuGet 버전, 다음 빌드에서 cargo가 갱신하는 `Cargo.lock`), `python/bwrapi/__init__.py`(`__version__`. 두 휠이 이것을 받는다. `bwrapi-bwapi` 휠은 그 버전의 `bwrapi` 휠을 요구한다), `CHANGELOG.md`의 제목, `README.md`와 `README.ko.md`의 "Package ... carries C ABI ..." 줄. 패키지 버전과 C ABI의 `major.minor`는 별개다([버전](README.ko.md#버전)).
2. **변경 기록.** `CHANGELOG.md`의 `Unreleased` 제목을 그 버전으로 바꾼다.
3. Windows에서 **시험과 패키징**: `cargo xtask test`, 이어서 `cargo xtask package`. 그러면 `build\dist`에 `bwrapi-<version>-py3-none-win_amd64.whl`, `bwrapi_bwapi-<version>-py3-none-win_amd64.whl`, `BwrApi.Client.<version>.nupkg`와 그 `.snupkg`, `bwrapi-windows.zip`, `bwrapi-bwapi-windows.zip`이 있다.
4. **실제 게임.** StarCraft: Remastered를 켜고, 깨끗한 환경에서 패키지된 파일로 x64 게임과 x86 게임에서 빠른 시작을 돌린다: `bwrapi`만으로 핵심의 [빠른 시작](README.ko.md#빠른-시작)을, `bwrapi-bwapi`로 BWAPI 봇의 [빠른 시작](bwapi/README.ko.md#빠른-시작)을.
5. 릴리스 커밋에 **태그** `v<version>`을 달고 태그를 push한다. CI의 `release` 작업이 Windows에서 패키지를 빌드하고, 태그 버전의 휠이나 NuGet 패키지가 없으면(어떤 파일의 버전이 틀렸다는 뜻) 실패하며, zip, 휠, NuGet 패키지를 붙인 초안 GitHub release를 만든다. 초안을 확인하고 게시한다. 게시하면 `publish.yml`이 휠 둘은 PyPI에, NuGet 패키지는 nuget.org에 올린다.
