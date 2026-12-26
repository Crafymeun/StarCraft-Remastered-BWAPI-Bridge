# Contributing

[한국어](CONTRIBUTING.ko.md)

Issues and pull requests are welcome. Use the issue templates for bugs and bot compatibility reports. Where to start reading the code: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Folders

The repository holds two products of one version: the core, which is everything outside `bwapi/`, and BWAPI 4.4 compatibility in `bwapi/`, which uses the core only through the public C ABI.

- `crates/`: the Rust workspace of `bwrapi.dll`, the injector and the C ABI ([Architecture, section 1](docs/ARCHITECTURE.md#1-parts-and-what-they-own)).
- `python/`: the Python package `bwrapi` (`bwrapi.native`) and its tests.
- `dotnet/`: the .NET binding `BwrApi.Client` and its xUnit tests.
- `examples/`: the C ABI examples in C, Python and C#.
- `docs/`: the documents of the core, and the FAQ and Troubleshooting of both products.
- `package/`: the `README.txt` of `bwrapi-windows.zip`.
- `xtask/`: `cargo xtask`.
- `bwapi/`: the BWAPI server, the x86 loaders, the Python package `bwrapi-bwapi`, the SDK folder of `bwrapi-bwapi-windows.zip`, its examples and documents ([bwapi/README.md, Folders](bwapi/README.md#folders)).
- `skills/bwrapi/` and `llms.txt`: the guides for AI coding agents.

## Build and test

### Tools

On Windows, which builds everything:

| Tool | Version | Note |
|---|---|---|
| Rust, through rustup | The one `rust-toolchain.toml` pins (1.96.0), with the targets `x86_64-pc-windows-msvc` and `i686-pc-windows-msvc` | `rustup toolchain install` in the checkout installs both from the file, with `rustfmt` and `clippy` |
| Visual Studio | With the C++ desktop workload (x64 and x86 MSVC tools, the Windows SDK, CMake). The build pins no toolset | CMake's Visual Studio generator picks the installed Visual Studio, and the x86 loaders and the libraries of `bwrapi-bwapi-windows.zip` are built with its toolset (`-T` in the configure names another). The packages CI builds use the Visual Studio of the CI runner image: the `Show the tools` step of the Windows job prints it |
| CMake | 3.20 or later, for `bwapi` | `cargo xtask` uses the `cmake` on `PATH`, else the one of the latest Visual Studio installation |
| Python | 3.11 or later, as `python`, with `pytest` (`pip install pytest`) | Packaging also needs `setuptools` 77 or later, which `pip wheel` fetches |
| .NET SDK | 10 or later | The projects target `net10.0` |
| git | For `bwapi` | `cargo xtask` clones the official BWAPI sources with it |

On Linux (WSL): Rust, git, Python 3.11 or later as `python3` with `pytest`, and a C++ compiler (`g++` or `clang++`; some Python tests compile a small program and skip without one).

### Commands

```
cargo xtask build [core|bwapi]
cargo xtask test [core|bwapi]
cargo xtask package [core|bwapi]
```

Without a scope each command does both. `core` is `bwrapi.dll`, the bindings, the Python package `bwrapi` and .NET, and neither fetches nor reads the BWAPI sources; `bwapi` is the server, the loaders and the Python package `bwrapi-bwapi`, and first builds the core files it uses when they are missing.

- `build` builds `bwrapi.dll` for x64 and x86, generates the C header and the .NET and Python declarations, and builds the BWAPI servers, the x86 loaders and the libraries of `bwrapi-bwapi-windows.zip` (all with CMake), and the .NET binding with an example.
- `test` runs the Rust tests, the C++ tests (ctest), the Python tests (`python -m pytest`, so `pytest` must be installed) and the .NET build with its xUnit tests.
- `package` produces the wheels `bwrapi` and `bwrapi-bwapi`, the NuGet package and the zips `bwrapi-windows.zip` and `bwrapi-bwapi-windows.zip` under `build\dist`.
- On Linux, `build` and `test` run only cargo and pytest; `package` needs Windows.

Output goes to `build\` (`--out <folder>` changes it). No environment variables are needed.

**Network.** The official BWAPI 4.4 sources are cloned from `https://github.com/bwapi/bwapi.git` at the commit `bwapi/CMakeLists.txt` pins, into `build\_deps\bwapi-src`, by `test` (Linux too) and by the Windows `build`. Offline, `--bwapi-source <folder>` uses a local copy: the folder that holds `bwapi/include`. The .NET restore and pip need the network as well.

**The shortest test path in a fresh checkout**, on either system:

1. `cargo xtask test`. It makes the generated files below, so a later run of the Python tests alone works.
2. Python tests alone: in `python/` (the `bwrapi.native` tests), `python -m pytest -q -p no:cacheprovider`; in `bwapi/python/` (the BWAPI client and the launcher, with the `bwrapi` of `python/` on the path), `python -m pytest -q -p no:cacheprovider --bwapi-source=<BWAPI 4.4 source root>`. The source root defaults to `build/_deps/bwapi-src`. `--host-build=<x64 host build folder>` points at the build whose latency compensation test program gives the official reference; without it that test is skipped. Give a folder or file to run part of them. Windows-only transport tests run with Windows Python.

**Without a game.** Nothing in `cargo xtask build`, `test` or `package` needs StarCraft installed: the tests use fixtures, fake executables and the BWAPI sources. They show that the code builds and agrees with itself.

**With a game.** A change to anything that touches a running game needs a check in a real one, because unit tests and builds do not prove in-game behavior: the frame hook and the other hooks and patches, requests, the lobby and menus, drawing, the values in `crates/layout`, the server and loaders in `bwapi/`, and what the launcher does with a game. Say in the pull request what you checked: the game build, x64 or x86, how it was started (by BWRAPI or attached), and what you saw. If you did not check in a game, say that.

**Style.** Format Rust with `cargo fmt --all` (`rustfmt.toml` is checked in); CI rejects unformatted code. CI runs `cargo clippy --workspace --all-targets -- -D warnings` for the x64 and the x86 target. Otherwise follow the style of the code around your change. Python has no formatter configuration.

## Generated files

Some files are not in git and are made by the build. `package` writes nothing into the source tree: it assembles the wheels' files under `build\wheel-src` and `build\wheel-src-bwapi`.

| File | Made by | Note |
|---|---|---|
| `python/bwrapi/_native.py` | `cargo xtask build` (and `test`) | `bwrapi.native` and the launcher import it, so pytest fails in a fresh checkout until you run `build` or `test` once |
| The C header `bwrapi.h`, `Native.g.cs`, `_native.py` | `cargo xtask build` | Written to `build\bindings` (`_native.py` is then copied into `python/bwrapi`) |

The C header, the .NET and Python declarations and [docs/C-ABI.md](docs/C-ABI.md) come from one source: the definitions of the public functions, structs, enums and constants in `crates/ffi/src` (`export!`, `abi_struct!`, `abi_enum!` and `constants!` keep each item's Rust definition and its description, the `///` comments, together), the Overview text in `crates/ffi/src/generate.rs` (the generator), `crates/ffi/src/panel_messages.md`, and the table definitions of `crates/engine/src/tables.rs`. Change those and run `cargo xtask build`, which regenerates all of them, `docs/C-ABI.md` included; do not edit the outputs. `docs/C-ABI.md` is in git, so a change to its source shows as a change to it, and CI fails when it is not committed.

The Python stubs `bwrapi_bwapi/types.pyi`, `filters.pyi`, `input_text.pyi`, `game.pyi`, `global_game.pyi` and `api_namespaces.pyi` are generated from their modules: run `python tools/generate_stubs.py` in `bwapi/python/` after changing one (`--check` reports a stale stub).

The Python type tables `bwrapi_bwapi/_type_data.py` and `crates/ffi/src/type_numbers.rs` (the numbers and names of unit types, orders, weapon types, upgrade types, tech types and player types, which the header, the bindings and `docs/C-ABI.md` list as constants) are generated from the official BWAPI 4.4 sources: run `python tools/generate_type_data.py <upstream root>` in `bwapi/python/` (the root holds `bwapi/`, as for `--bwapi-source`; `--check` reports a stale file).

## Changes

- Keep each pull request to one change, with its tests and the documentation it affects.
- Module addresses, record sizes and field offsets live only in `crates/layout`, for both x64 and x86; the decoders in `crates/engine/src/decode` read them. New offsets go there ([Architecture, section 1](docs/ARCHITECTURE.md#1-parts-and-what-they-own)). A new game build: [Supported game builds](docs/ARCHITECTURE.md#supported-game-builds).
- Bot-facing behavior follows the official BWAPI 4.4; differences are listed in [bwapi/docs/BWAPI-COMPATIBILITY.md](bwapi/docs/BWAPI-COMPATIBILITY.md).
- Add user-visible changes to [CHANGELOG.md](CHANGELOG.md), under an `Unreleased` heading above the newest version (add the heading when there is none).
- The code is under the MIT license ([LICENSE](LICENSE)). `bwapi/` builds on the official BWAPI 4.4 sources (LGPL-3.0), which the build fetches and changes (`bwapi/cmake/stage_bwapi44_client.cmake`); [bwapi/THIRD_PARTY_NOTICES.md](bwapi/THIRD_PARTY_NOTICES.md) says what that asks of the BWAPI packages; [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists the components of `bwrapi.dll`.

User documentation is in English, and each document written by hand has a Korean version beside it, `<name>.ko.md`, kept in step with it section by section: a change to one changes the other in the same change. The reference generated from the code ([docs/C-ABI.md](docs/C-ABI.md)), the changelog, the notices and the texts inside the zips are English only, as are the code and its comments. The map of the parts and the rules for changing them are in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). A new document is English with its Korean version. `llms.txt` and the skill `skills/bwrapi/SKILL.md` tell AI coding agents how to use BWRAPI; no build or test reads them, so a change to a public name, a command line, an example file or to what a call needs in the game updates both in the same change.

## Continuous integration

`.github/workflows/ci.yml` runs on pushes to `main`, on pull requests and on tags `v*`:

- **Linux**: `cargo fmt --all -- --check`, `cargo xtask test` (cargo and pytest), then checks that `docs/C-ABI.md` and the Python stubs and type tables the build regenerates match what is committed.
- **Windows**: `cargo xtask build`, `test` and `package`, and uploads the files of `build\dist` as the artifact `packages`.
- **Release** (tags only): see below.

`.github/workflows/publish.yml` runs when a GitHub release is published: it downloads the release's wheels and NuGet packages, checks them against its `SHA256SUMS` and the tag's version, and uploads the wheels to PyPI and `BwrApi.Client` with its symbols to nuget.org through trusted publishing (the GitHub environments `pypi` and `nuget`, no API keys). A version already there is skipped. A release is published with the workflow file of its tag's commit, so for a tag made before `publish.yml` existed, run the workflow by hand from `main` with the tag (Actions → Publish packages → Run workflow) after publishing the release.

## Releasing

1. **Version.** Change the number in every place that carries it: `Cargo.toml` (`[workspace.package] version`; the Rust crates, the NuGet version that `cargo xtask package` gives `dotnet pack`, and `Cargo.lock`, which cargo updates on the next build), `python/bwrapi/__init__.py` (`__version__`, which both wheels take; the `bwrapi-bwapi` wheel requires the `bwrapi` wheel of that version), the heading in `CHANGELOG.md`, and the line "Package ... carries C ABI ..." in `README.md` and `README.ko.md`. The package version and the C ABI `major.minor` are separate ([Versions](README.md#versions)).
2. **Changelog.** Rename the `Unreleased` heading of `CHANGELOG.md` to the version.
3. **Test and package** on Windows: `cargo xtask test`, then `cargo xtask package`. `build\dist` then holds `bwrapi-<version>-py3-none-win_amd64.whl`, `bwrapi_bwapi-<version>-py3-none-win_amd64.whl`, `BwrApi.Client.<version>.nupkg` with its `.snupkg`, `bwrapi-windows.zip` and `bwrapi-bwapi-windows.zip`.
4. **Real game.** Start StarCraft: Remastered and run the quick starts with the packaged files from a clean environment, on the x64 and the x86 game: the [Quick start](README.md#quick-start) of the core with `bwrapi` alone, and the [Quick start](bwapi/README.md#quick-start) of BWAPI bots with `bwrapi-bwapi`.
5. **Tag** `v<version>` on the release commit and push the tag. The `release` job of CI builds the packages on Windows, fails when a wheel or the NuGet package of the tag's version is missing (the version in some file is wrong), and creates a draft GitHub release with the zips, the wheels and the NuGet packages attached. Check the draft and publish it. Publishing it runs `publish.yml`, which uploads the two wheels to PyPI and the NuGet package to nuget.org.
