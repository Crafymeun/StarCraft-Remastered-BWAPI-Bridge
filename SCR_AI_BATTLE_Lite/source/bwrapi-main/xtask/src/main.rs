//! `cargo xtask build|test|package [core|bwapi]`: builds, tests and packages the repository.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const BWAPI_REPOSITORY_URL: &str = "https://github.com/bwapi/bwapi.git";
const DOTNET_EXAMPLE_PROJECT: &str = "examples/dotnet/ObserverQuickstart/ObserverQuickstart.csproj";
const DOTNET_CLIENT_PROJECT: &str = "dotnet/BwrApi.Client/BwrApi.Client.csproj";
const DOTNET_TEST_PROJECT: &str = "dotnet/BwrApi.Client.Tests/BwrApi.Client.Tests.csproj";
const BWAPI_ROOT: &str = "bwapi";
const BWAPI_PYTHON_ROOT: &str = "bwapi/python";
const CORE_PACKAGE_README: &str = "package/README.txt";
const BWAPI_PACKAGE_README: &str = "bwapi/package/README.txt";
const SDK_ROOT: &str = "bwapi/sdk";
const PORTING_DOC: &str = "bwapi/docs/PORTING.md";
const NOTICE_FILE: &str = "THIRD_PARTY_NOTICES.md";
/// The BWAPI zip carries both notices: the core's under `NOTICE_FILE`, the one of `BWAPI_ROOT` under this name.
const BWAPI_NOTICE_FILE: &str = "THIRD_PARTY_NOTICES-BWAPI.md";
/// The pinned source does not contain the GPL-3.0; `BWAPI_ROOT` does.
const LGPL_TEXT: &str = "LICENSE-LGPL-3.0.txt";
const GPL_TEXT: &str = "LICENSE-GPL-3.0.txt";
const CORE_BUNDLE_STEM: &str = "bwrapi-windows";
const BWAPI_BUNDLE_STEM: &str = "bwrapi-bwapi-windows";
const C_EXAMPLE_ROOT: &str = "examples/c";
const C_EXAMPLES: &[&str] = &[
    "read_units.c",
    "submit_move.c",
    "in_game_module.c",
    "overlay_pan.c",
    "hide_interface.c",
    "screen_filter.c",
    "sharp_overlay.c",
    "outside_panel.c",
    "unit_alerts.c",
];
const BWAPI_FOLDER: &str = "bwapi";
const BWAPI_EXAMPLES: &[&str] = &["ExampleAIModule", "ExampleAIClient", "ExampleTournamentModule"];
const BWAPI_LIBRARIES: &[&str] = &["BWAPILIB.lib", "BWAPIClient.lib"];
const BWAPI_LIBRARY_SOURCES: &[&str] = &["BWAPILIB", "BWAPIClient", "Shared"];

struct Arch {
    name: &'static str,
    triple: Option<&'static str>,
    platform: &'static str,
    host_dir: &'static str,
}

const ARCHES: [Arch; 2] = [
    Arch { name: "x64", triple: None, platform: "x64", host_dir: "bwapi" },
    Arch { name: "x86", triple: Some("i686-pc-windows-msvc"), platform: "Win32", host_dir: "bwapi-x86" },
];

// The x86 loaders and the libraries of the C++ zip come from the Win32 build, and the loader test of the x64 build runs them.
const X86_HOST_DIR: &str = ARCHES[1].host_dir;

impl Arch {
    fn cargo_release(&self, target: &Path) -> PathBuf {
        match self.triple {
            Some(triple) => target.join(triple).join("release"),
            None => target.join("release"),
        }
    }
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

struct Options {
    root: PathBuf,
    out: PathBuf,
    bwapi_source: Option<PathBuf>,
    core: bool,
    bwapi: bool,
}

fn run(args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help();
        return Ok(());
    };
    if matches!(command, "help" | "--help" | "-h") {
        print_help();
        return Ok(());
    }
    if !matches!(command, "build" | "test" | "package") {
        return Err(format!("unsupported xtask command: {command}; `cargo xtask help` lists build, test and package"));
    }
    let options = parse_options(&args[1..])?;
    match command {
        "build" => build(&options),
        "test" => test(&options),
        _ => package(&options),
    }
}

fn print_help() {
    println!("BWRAPI tasks: cargo xtask <task> [core|bwapi] [options]");
    println!("  build     core: cargo release (x64 and x86 bwrapi.dll), the bindings and dotnet build; bwapi: the CMake build of the server and loaders for both widths (Linux: cargo only)");
    println!("  test      core: cargo tests (x64 and x86 on Windows), pytest of python/, dotnet build and tests; bwapi: ctest and pytest of bwapi/python (Linux: cargo and pytest)");
    println!("  package   core: the wheel bwrapi, the NuGet package and bwrapi-windows.zip; bwapi: the wheel bwrapi-bwapi and bwrapi-bwapi-windows.zip; to <out>/dist (Windows)");
    println!(
        "  No scope runs both. core neither fetches nor reads the BWAPI sources; bwapi first builds the core files it uses when they are missing."
    );
    println!("Options:");
    println!("  --out <path>          output root shared by build, test and package (default <repo>/build)");
    println!("  --bwapi-source <path> local BWAPI 4.4 upstream mirror replacing the pinned git fetch");
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(1).expect("the xtask crate lives at <repository>/xtask").to_path_buf()
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    // std::path::absolute works on a path that does not exist and adds no `\?\` prefix.
    let resolve = |path: &str| -> Result<PathBuf, String> {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            Ok(path)
        } else {
            std::path::absolute(&path).map_err(|error| format!("{}: {error}", path.display()))
        }
    };
    let root = repository_root();
    let mut out: Option<PathBuf> = None;
    let mut bwapi_source: Option<PathBuf> = None;
    let (core, bwapi) = match args.first().map(String::as_str) {
        Some("core") => (true, false),
        Some("bwapi") => (false, true),
        _ => (true, true),
    };
    let mut index = usize::from(!(core && bwapi));
    while index < args.len() {
        let name = args[index].as_str();
        if !matches!(name, "--out" | "--bwapi-source") {
            return Err(format!("unsupported option: {name}; `cargo xtask help` lists --out and --bwapi-source"));
        }
        let value = resolve(args.get(index + 1).ok_or_else(|| format!("missing value for {name}"))?)?;
        if name == "--out" {
            out = Some(value);
        } else {
            bwapi_source = Some(value);
        }
        index += 2;
    }
    Ok(Options { out: out.unwrap_or_else(|| root.join("build")), root, bwapi_source, core, bwapi })
}

fn is_windows() -> bool {
    env::consts::OS == "windows"
}

/// A tool a command runs, run once before the first step so a missing one is named with what to install.
struct Tool {
    program: &'static str,
    check: &'static [&'static str],
    install: &'static str,
    /// The least major version the first number of the check's output may name.
    minimum_major: Option<u32>,
}

const GIT: Tool = Tool {
    program: "git",
    check: &["--version"],
    install: "Git (https://git-scm.com), which fetches the pinned BWAPI 4.4 sources",
    minimum_major: None,
};
const DOTNET: Tool = Tool {
    program: "dotnet",
    check: &["--version"],
    install: "the .NET 10 SDK or later (https://dotnet.microsoft.com/download), which the .NET projects target",
    minimum_major: Some(10),
};

fn python_tool() -> Tool {
    let program = if is_windows() { "python" } else { "python3" };
    Tool {
        program,
        check: &["-m", "pytest", "--version"],
        install: "Python 3 from python.org (not the Microsoft Store stub) and pytest (`python -m pip install pytest`)",
        minimum_major: None,
    }
}

fn require(tools: &[Tool]) -> Result<(), String> {
    for tool in tools {
        let ran = Command::new(tool.program).args(tool.check).output();
        let Some(output) = ran.ok().filter(|output| output.status.success()) else {
            return Err(format!("`{} {}` did not run: install {}, and put it on PATH", tool.program, tool.check.join(" "), tool.install));
        };
        if let Some(minimum) = tool.minimum_major {
            let output = String::from_utf8_lossy(&output.stdout);
            let major = output.split(|character: char| !character.is_ascii_digit()).find_map(|number| number.parse::<u32>().ok());
            if major.is_none_or(|major| major < minimum) {
                return Err(format!(
                    "`{} {}` printed `{}`, which is older than the {minimum} this build needs: install {}",
                    tool.program,
                    tool.check.join(" "),
                    output.trim(),
                    tool.install
                ));
            }
        }
    }
    Ok(())
}

fn build(options: &Options) -> Result<(), String> {
    let cargo_target = options.out.join("cargo");
    if !is_windows() {
        if options.core {
            cargo_step(&options.root, &["build", "--workspace"], &cargo_target, "cargo build")?;
        }
        return abi(options, &cargo_target);
    }
    let mut tools = Vec::new();
    if options.core {
        tools.push(DOTNET);
    }
    if options.bwapi {
        // The host CMake needs Python for the frame fixture of its tests.
        tools.extend([GIT, Tool { check: &["--version"], install: "Python 3 from python.org (not the Microsoft Store stub)", ..python_tool() }]);
        windows_cmake()?;
    }
    require(&tools)?;
    abi(options, &cargo_target)?;
    if options.bwapi {
        build_host(options)?;
    }
    if options.core {
        dotnet_build(options)?;
    }
    Ok(())
}

/// The files of the core that the BWAPI build, tests and packages use.
fn core_outputs(options: &Options) -> Vec<PathBuf> {
    let bindings = options.out.join("bindings");
    let mut files = vec![bindings.join("bwrapi.h"), bindings.join("_native.py")];
    if is_windows() {
        for arch in &ARCHES {
            let release = arch.cargo_release(&options.out.join("cargo"));
            files.extend(["bwrapi.dll", "bwrapi.dll.lib", "bwrapi-inject.exe"].map(|name| release.join(name)));
        }
    }
    files
}

/// Builds the ABI in a run that includes the core; a `bwapi` run builds it only when a file of it is missing.
fn abi(options: &Options, target: &Path) -> Result<(), String> {
    if options.core || !core_outputs(options).iter().all(|path| path.is_file()) {
        build_abi(options, target)
    } else {
        install_python_binding(options)
    }
}

fn build_abi(options: &Options, target: &Path) -> Result<(), String> {
    let bindings = options.out.join("bindings");
    let bindings = bindings.to_str().ok_or("bindings path must be UTF-8")?;
    cargo_step(&options.root, &["build", "--release", "-p", "bwrapi-ffi"], target, "ABI library build")?;
    if is_windows() {
        for triple in ARCHES.iter().filter_map(|arch| arch.triple) {
            cargo_step(&options.root, &["build", "--release", "-p", "bwrapi-ffi", "--target", triple], target, "ABI library build")?;
        }
    }
    cargo_step(&options.root, &["run", "--release", "-p", "bwrapi-ffi", "--bin", "bwrapi-gen", "--", bindings], target, "ABI bindings generation")?;
    let reference = options.root.join("docs").join("C-ABI.md");
    let reference = reference.to_str().ok_or("docs path must be UTF-8")?;
    cargo_step(
        &options.root,
        &["run", "--release", "-p", "bwrapi-ffi", "--bin", "bwrapi-gen", "--", "--doc", reference],
        target,
        "ABI reference generation",
    )?;
    install_python_binding(options)
}

fn build_host(options: &Options) -> Result<PathBuf, String> {
    let cmake = windows_cmake()?;
    for arch in &ARCHES {
        cmake_configure(&cmake, options, arch)?;
        cmake_build(&cmake, &options.out.join(arch.host_dir), &[])?;
    }
    Ok(cmake)
}

fn test(options: &Options) -> Result<(), String> {
    let cargo_target = options.out.join("cargo");
    let mut tools = vec![python_tool()];
    if options.bwapi {
        tools.push(GIT);
    }
    if is_windows() && options.core {
        tools.push(DOTNET);
    }
    require(&tools)?;
    if is_windows() && options.bwapi {
        windows_cmake()?;
    }
    if options.core {
        cargo_step(&options.root, &["test", "--workspace", "--lib", "--tests"], &cargo_target, "cargo test")?;
        if is_windows() {
            for triple in ARCHES.iter().filter_map(|arch| arch.triple) {
                cargo_step(&options.root, &["test", "--workspace", "--lib", "--tests", "--target", triple], &cargo_target, "cargo test")?;
            }
        }
    }
    abi(options, &cargo_target)?;
    if options.core {
        python_step(&options.root.join("python"), &["-m", "pytest", "-q", "-p", "no:cacheprovider"], "pytest")?;
    }
    if options.bwapi {
        test_bwapi(options)?;
    }
    if is_windows() && options.core {
        dotnet_build(options)?;
        dotnet_test(options)?;
    }
    Ok(())
}

fn test_bwapi(options: &Options) -> Result<(), String> {
    if is_windows() {
        let cmake = build_host(options)?;
        cmake_build(&cmake, &options.out.join(X86_HOST_DIR), &["BWRAPIBwapi44LoaderTestPrograms"])?;
        for arch in &ARCHES {
            let host_build = options.out.join(arch.host_dir);
            for name in ctest_target_names(&host_build)? {
                cmake_build(&cmake, &host_build, &[&name])?;
            }
            ctest_run(&ctest_executable(&cmake), &host_build)?;
        }
    }
    let upstream = ensure_bwapi_source(options)?;
    let upstream_option = format!("--bwapi-source={}", upstream.to_string_lossy());
    let host_option = format!("--host-build={}", options.out.join(ARCHES[0].host_dir).to_string_lossy());
    python_step(
        &options.root.join(BWAPI_PYTHON_ROOT),
        &[
            "-m",
            "pytest",
            "-q",
            "-p",
            "no:cacheprovider",
            // The equals form keeps pytest from taking the path as a testpath before conftest.py registers the option.
            &upstream_option,
            &host_option,
        ],
        "pytest",
    )
}

fn package(options: &Options) -> Result<(), String> {
    if !is_windows() {
        return Err("cargo xtask package builds Windows files; run it on Windows".to_owned());
    }
    let mut tools = vec![Tool { check: &["-m", "pip", "--version"], ..python_tool() }];
    if options.core {
        tools.push(DOTNET);
    }
    if options.bwapi {
        tools.push(GIT);
        windows_cmake()?;
    }
    require(&tools)?;
    abi(options, &options.out.join("cargo"))?;
    if options.bwapi {
        build_host(options)?;
    }
    let dist = options.out.join("dist");
    fs::create_dir_all(&dist).map_err(|error| format!("{}: {error}", dist.display()))?;
    remove_old_packages(options, &dist)?;
    if options.core {
        build_wheel(options, &stage_core_python_package(options)?, &dist)?;
        run_step(
            Command::new("dotnet")
                .arg("pack")
                .arg(options.root.join(DOTNET_CLIENT_PROJECT))
                .args(["--configuration", "Release", "--output"])
                .arg(&dist)
                .args(dotnet_properties(options))
                .arg(format!("-p:Version={}", workspace_version(&options.root)?)),
            "dotnet pack",
        )?;
        write_core_bundle(options, &dist)?;
    }
    if options.bwapi {
        let licenses = stage_licenses(options)?;
        build_wheel(options, &stage_bwapi_python_package(options, &licenses)?, &dist)?;
        write_bwapi_bundle(options, &dist, &licenses)?;
    }
    println!("packages written: {}", dist.display());
    Ok(())
}

fn build_wheel(options: &Options, stage: &Path, dist: &Path) -> Result<(), String> {
    let (stage, dist) = (stage.to_string_lossy(), dist.to_string_lossy());
    python_step(&options.root, &["-m", "pip", "wheel", &stage, "--no-deps", "--wheel-dir", &dist], "python wheel build")
}

fn remove_old_packages(options: &Options, dist: &Path) -> Result<(), String> {
    let entries = fs::read_dir(dist).map_err(|error| format!("{}: {error}", dist.display()))?;
    for entry in entries {
        let path = entry.map_err(|error| format!("{}: {error}", dist.display()))?.path();
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let core = name.starts_with("bwrapi-") && name.ends_with(".whl")
            || name.starts_with("BwrApi.Client.") && (name.ends_with(".nupkg") || name.ends_with(".snupkg"));
        let bwapi = name.starts_with("bwrapi_bwapi-") && name.ends_with(".whl");
        if path.is_file() && (options.core && core || options.bwapi && bwapi) {
            fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }
    Ok(())
}

fn run_step(command: &mut Command, description: &str) -> Result<(), String> {
    let status = command.status().map_err(|error| format!("start {description}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{description} failed: {status}"))
    }
}

fn cargo_step(root: &Path, args: &[&str], target: &Path, description: &str) -> Result<(), String> {
    run_step(Command::new("cargo").args(args).current_dir(root).env("CARGO_TARGET_DIR", target), description)
}

fn python_step(directory: &Path, args: &[&str], description: &str) -> Result<(), String> {
    let program = if is_windows() { "python" } else { "python3" };
    run_step(Command::new(program).args(args).current_dir(directory), description)
}

fn dotnet_properties(options: &Options) -> [String; 3] {
    [
        format!("-p:BwrApiCargoTarget={}", options.out.join("cargo").display()),
        format!("-p:BwrApiBindings={}", options.out.join("bindings").display()),
        format!("-p:BwrApiOut={}", options.out.display()),
    ]
}

fn dotnet_build(options: &Options) -> Result<(), String> {
    run_step(
        Command::new("dotnet")
            .arg("build")
            .arg(options.root.join(DOTNET_EXAMPLE_PROJECT))
            .args(["--configuration", "Release"])
            .args(dotnet_properties(options)),
        ".NET build",
    )
}

fn dotnet_test(options: &Options) -> Result<(), String> {
    run_step(
        Command::new("dotnet")
            .arg("test")
            .arg(options.root.join(DOTNET_TEST_PROJECT))
            .args(["--configuration", "Release"])
            .args(dotnet_properties(options)),
        ".NET test",
    )
}

fn windows_cmake() -> Result<PathBuf, String> {
    if Command::new("cmake").arg("--version").output().map(|output| output.status.success()).unwrap_or(false) {
        return Ok(PathBuf::from("cmake"));
    }
    let missing =
        "CMake was found neither on PATH nor in a Visual Studio installation: install Visual Studio with the C++ workload, which brings CMake";
    // The Visual Studio Installer keeps vswhere at this path for every installation.
    let vswhere = env::var_os("ProgramFiles(x86)")
        .map(|root| PathBuf::from(root).join("Microsoft Visual Studio").join("Installer").join("vswhere.exe"))
        .ok_or(missing)?;
    let output = Command::new(&vswhere)
        .args(["-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.CMake.Project", "-property", "installationPath"])
        .output()
        .map_err(|_| missing)?;
    let installation = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let cmake = Path::new(&installation).join(r"Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe");
    if installation.is_empty() || !cmake.is_file() {
        return Err(missing.to_owned());
    }
    Ok(cmake)
}

// One source for both platforms: a FetchContent population cannot be shared between two generator platforms.
fn cmake_configure(cmake: &Path, options: &Options, arch: &Arch) -> Result<(), String> {
    let source = ensure_bwapi_source(options)?;
    let mut command = Command::new(cmake);
    command
        .arg("-S")
        .arg(options.root.join("bwapi"))
        .arg("-B")
        .arg(options.out.join(arch.host_dir))
        .args(["-A", arch.platform, "-DCMAKE_SUPPRESS_REGENERATION=ON"])
        .arg(format!("-DFETCHCONTENT_BASE_DIR={}", options.out.join("_deps").display()))
        .arg(format!("-DBWRAPI_X86_BUILD_DIR={}", options.out.join(X86_HOST_DIR).display()))
        .arg(format!("-DBWRAPI_ABI_INCLUDE_DIR={}", options.out.join("bindings").display()))
        .arg(format!("-DBWRAPI_ABI_LIBRARY={}", arch.cargo_release(&options.out.join("cargo")).join("bwrapi.dll.lib").display()));
    command.arg(format!("-DFETCHCONTENT_SOURCE_DIR_BWAPI={}", source.display()));
    run_step(&mut command, "host CMake configure")
}

fn cmake_build(cmake: &Path, build_dir: &Path, targets: &[&str]) -> Result<(), String> {
    let mut command = Command::new(cmake);
    command.arg("--build").arg(build_dir).args(["--config", "Release"]);
    for target in targets {
        command.args(["--target", target]);
    }
    run_step(&mut command, "host CMake build")
}

fn ctest_executable(cmake: &Path) -> PathBuf {
    if cmake.as_os_str() == "cmake" {
        PathBuf::from("ctest.exe")
    } else {
        cmake.with_file_name("ctest.exe")
    }
}

// ctest -N hides tests whose executable is not built yet; read the CTestTestfile.cmake manifests instead.
// The first add_test argument is the test name, the second the CMake target name.
fn ctest_target_names(build_dir: &Path) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut queue = vec![build_dir.to_path_buf()];
    while let Some(directory) = queue.pop() {
        let manifest = directory.join("CTestTestfile.cmake");
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("subdirs(") {
                for entry in rest.trim_end_matches(')').split(';') {
                    let subdirectory = entry.trim().trim_matches('"');
                    if !subdirectory.is_empty() {
                        queue.push(directory.join(subdirectory));
                    }
                }
            } else if let Some(rest) = line.strip_prefix("add_test(") {
                if rest.contains("NOT_AVAILABLE") {
                    continue;
                }
                let name = match rest.find("[=[") {
                    Some(open) => rest[open + 3..].find("]=]").map(|close| &rest[open + 3..open + 3 + close]).unwrap_or_default(),
                    None => rest.split('"').nth(1).unwrap_or_default(),
                };
                if !name.is_empty() {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Err(format!("host CMake registered no CTest targets under {}", build_dir.display()));
    }
    Ok(names)
}

fn ctest_run(ctest: &Path, build_dir: &Path) -> Result<(), String> {
    run_step(Command::new(ctest).arg("--test-dir").arg(build_dir).args(["-C", "Release", "--output-on-failure"]), "host ctest")
}

fn ensure_bwapi_source(options: &Options) -> Result<PathBuf, String> {
    if let Some(mirror) = &options.bwapi_source {
        if !upstream_include_dir(mirror).is_dir() {
            return Err(format!("BWAPI upstream mirror does not contain bwapi/include: {}", mirror.display()));
        }
        ensure_svnrev_header(mirror)?;
        return Ok(mirror.clone());
    }
    let target = options.out.join("_deps").join("bwapi-src");
    if upstream_include_dir(&target).is_dir() && !target.join(".git").exists() {
        ensure_svnrev_header(&target)?;
        return Ok(target);
    }
    if target.exists() && !target.join(".git").is_dir() {
        return Err(format!("BWAPI upstream location is not a git checkout: {}", target.display()));
    }
    if !target.exists() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        run_step(Command::new("git").args(["clone", BWAPI_REPOSITORY_URL]).arg(&target), "BWAPI upstream clone").map_err(|error| {
            format!("{error}: the pinned BWAPI 4.4 sources are cloned from {BWAPI_REPOSITORY_URL}, which needs the network; with no network, clone or copy BWAPI 4.4 yourself and pass its folder as `--bwapi-source <folder>`")
        })?;
    }
    let commit = pinned_bwapi_commit(&options.root)?;
    let head = Command::new("git").arg("-C").arg(&target).args(["rev-parse", "HEAD"]).output();
    let at_commit = head.is_ok_and(|output| String::from_utf8_lossy(&output.stdout).trim() == commit);
    if !at_commit {
        run_step(Command::new("git").arg("-C").arg(&target).args(["checkout", "--detach", &commit]), "BWAPI upstream checkout")
            .map_err(|error| format!("{error}: commit {commit} is not in {}; delete that folder to clone again, or pass another BWAPI 4.4 folder as `--bwapi-source <folder>`", target.display()))?;
    }
    if !upstream_include_dir(&target).is_dir() {
        return Err(format!("BWAPI upstream checkout does not contain bwapi/include: {}", target.display()));
    }
    ensure_svnrev_header(&target)?;
    Ok(target)
}

fn upstream_root(options: &Options) -> PathBuf {
    options.bwapi_source.clone().unwrap_or_else(|| options.out.join("_deps").join("bwapi-src"))
}

// Upstream does not track include/svnrev.h; the tournament loader and the Python tests read it.
fn ensure_svnrev_header(source: &Path) -> Result<(), String> {
    let header = source.join("bwapi").join("include").join("svnrev.h");
    let current = fs::read_to_string(&header).ok();
    // A copy that is no checkout of its own would count the commits of a repository around it.
    if !source.join(".git").exists() {
        return current.map(|_| ()).ok_or_else(|| {
            format!("{} is no git checkout and has no {}: pass a BWAPI 4.4 checkout, or a copy with that header", source.display(), header.display())
        });
    }
    let output = Command::new("git")
        .arg("-C")
        .arg(source)
        .args(["rev-list", "HEAD", "--count"])
        .output()
        .map_err(|error| format!("start BWAPI revision count: {error}"))?;
    if !output.status.success() {
        return if current.is_some() {
            Ok(())
        } else {
            Err(format!("BWAPI revision count failed: {}", String::from_utf8_lossy(&output.stderr).trim()))
        };
    }
    let count: u64 =
        String::from_utf8_lossy(&output.stdout).trim().parse().map_err(|error| format!("BWAPI revision count is not a number: {error}"))?;
    // Upstream's revisionUpdate.vbs adds this migration offset to the git commit count.
    let revision = 2383 + count;
    let text = format!("#pragma once\nstatic const int SVN_REV = {revision};\n\n#include \"starcraftver.h\"\n");
    if current.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    fs::write(&header, text)
        .map_err(|error| format!("{}: {error}: the BWAPI source folder gets this generated header, so it must be writable", header.display()))
}

fn upstream_include_dir(root: &Path) -> PathBuf {
    root.join("bwapi").join("include")
}

fn workspace_version(root: &Path) -> Result<String, String> {
    let manifest = fs::read_to_string(root.join("Cargo.toml")).map_err(|error| format!("read Cargo.toml: {error}"))?;
    manifest
        .split("[workspace.package]")
        .nth(1)
        .and_then(|section| section.lines().find_map(|line| line.strip_prefix("version = \"")))
        .and_then(|rest| rest.split('"').next())
        .map(str::to_owned)
        .ok_or_else(|| "Cargo.toml has no [workspace.package] version".to_owned())
}

fn pinned_bwapi_commit(root: &Path) -> Result<String, String> {
    let manifest = fs::read_to_string(root.join("bwapi").join("CMakeLists.txt")).map_err(|error| format!("read bwapi CMakeLists.txt: {error}"))?;
    let Some(after_tag) = manifest.split("GIT_TAG").nth(1) else {
        return Err("bwapi/CMakeLists.txt does not pin a BWAPI GIT_TAG".to_owned());
    };
    let commit: String = after_tag.trim_start().chars().take_while(|character| character.is_ascii_hexdigit()).collect();
    if commit.len() == 40 {
        Ok(commit)
    } else {
        Err(format!("bwapi/CMakeLists.txt BWAPI GIT_TAG is not a commit hash: {commit}"))
    }
}

// `bwrapi.dll` and its injector come from the cargo build, not the copies the host build leaves beside the server (refreshed only when the server relinks).
const HOST_SERVER_FILES: &[&str] = &["Release/bwrapi_bwapi.dll"];
const ABI_FILES: &[&str] = &["bwrapi.dll", "bwrapi-inject.exe"];
const HOST_LOADERS: &[&str] = &["bwapi44-aimodule-loader/bwrapi-aimodule-loader.exe", "bwapi44-tournament-loader/bwrapi-tournament-loader.exe"];

fn host_output(options: &Options, host_dir: &str, relative: &str) -> Result<PathBuf, String> {
    let source = options.out.join(host_dir).join(relative);
    if source.is_file() {
        Ok(source)
    } else {
        Err(format!("{} is missing; the host build makes the server and loaders", source.display()))
    }
}

/// `bwrapi.dll` and `bwrapi-inject.exe` of each width, as `<arch>/<name>`.
fn abi_files(options: &Options) -> Result<Vec<(PathBuf, String)>, String> {
    let mut files = Vec::new();
    for arch in &ARCHES {
        for name in ABI_FILES {
            let source = arch.cargo_release(&options.out.join("cargo")).join(name);
            if !source.is_file() {
                return Err(format!("{} is missing; the ABI build makes it", source.display()));
            }
            files.push((source, format!("{}/{name}", arch.name)));
        }
    }
    Ok(files)
}

/// The server of each width and the x86 loaders, as `<arch>/<name>`.
fn bwapi_files(options: &Options) -> Result<Vec<(PathBuf, String)>, String> {
    let mut files = Vec::new();
    for arch in &ARCHES {
        for relative in HOST_SERVER_FILES {
            let source = host_output(options, arch.host_dir, relative)?;
            files.push((source, format!("{}/{}", arch.name, file_name(relative))));
        }
    }
    for relative in HOST_LOADERS {
        files.push((host_output(options, X86_HOST_DIR, relative)?, format!("x86/{}", file_name(relative))));
    }
    Ok(files)
}

fn file_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
}

fn install_python_binding(options: &Options) -> Result<(), String> {
    copy_file(&options.out.join("bindings").join("_native.py"), &options.root.join("python").join("bwrapi").join("_native.py"))
}

// Each wheel is built from a fresh copy of its package, so the source tree gets no `bin` and setuptools finds no stale files.
// `bwrapi.native` finds the per-width native files under `bwrapi/bin`, the launcher the server and loaders under `bwrapi_bwapi/bin`.
fn stage_python_package(
    options: &Options,
    source: &Path,
    package_name: &str,
    stage_name: &str,
    files: Vec<(PathBuf, String)>,
) -> Result<PathBuf, String> {
    let stage = options.out.join(stage_name);
    remove_directory_if_present(&stage)?;
    for name in ["pyproject.toml", "README.md"] {
        copy_file(&source.join(name), &stage.join(name))?;
    }
    let package = stage.join(package_name);
    copy_tree(&source.join(package_name), &package, &|name| matches!(name, "bin" | "__pycache__"))?;
    let bin = package.join("bin");
    for (source, relative) in files {
        copy_file(&source, &bin.join(relative))?;
    }
    Ok(stage)
}

fn stage_core_python_package(options: &Options) -> Result<PathBuf, String> {
    let mut files = abi_files(options)?;
    files.push((options.root.join("LICENSE"), "LICENSE".to_owned()));
    files.push((options.root.join(NOTICE_FILE), NOTICE_FILE.to_owned()));
    let stage = stage_python_package(options, &options.root.join("python"), "bwrapi", "wheel-src", files)?;
    copy_file(&options.out.join("bindings").join("_native.py"), &stage.join("bwrapi").join("_native.py"))?;
    Ok(stage)
}

// One version for both wheels: the BWAPI wheel takes the core package's and requires the core wheel of that version.
fn stage_bwapi_python_package(options: &Options, licenses: &Path) -> Result<PathBuf, String> {
    let mut files = bwapi_files(options)?;
    files.push((options.root.join("LICENSE"), "LICENSE".to_owned()));
    files.push((options.root.join(BWAPI_ROOT).join(NOTICE_FILE), NOTICE_FILE.to_owned()));
    files.extend([LGPL_TEXT, GPL_TEXT].map(|name| (licenses.join(name), name.to_owned())));
    let stage = stage_python_package(options, &options.root.join(BWAPI_PYTHON_ROOT), "bwrapi_bwapi", "wheel-src-bwapi", files)?;
    let version = python_version(&options.root)?;
    write_file(&stage.join("VERSION"), &format!("{version}\n"))?;
    write_file(&stage.join("requirements.txt"), &format!("bwrapi=={version}\n"))?;
    Ok(stage)
}

fn python_version(root: &Path) -> Result<String, String> {
    let module = root.join("python").join("bwrapi").join("__init__.py");
    let text = fs::read_to_string(&module).map_err(|error| format!("{}: {error}", module.display()))?;
    text.lines()
        .find_map(|line| line.strip_prefix("__version__ = \""))
        .and_then(|rest| rest.split('"').next())
        .map(str::to_owned)
        .ok_or_else(|| format!("{} sets no __version__", module.display()))
}

fn write_file(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

fn copy_tree(source: &Path, destination: &Path, skip: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let entries = fs::read_dir(source).map_err(|error| format!("{}: {error}", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", source.display()))?;
        if skip(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        let target = destination.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target, skip)?;
        } else {
            copy_file(&path, &target)?;
        }
    }
    Ok(())
}

fn stage_licenses(options: &Options) -> Result<PathBuf, String> {
    let folder = options.out.join("licenses");
    copy_file(&upstream_root(options).join("LICENSE"), &folder.join(LGPL_TEXT))?;
    copy_file(&options.root.join(BWAPI_ROOT).join(GPL_TEXT), &folder.join(GPL_TEXT))?;
    Ok(folder)
}

/// From System32 so Git for Windows' copy earlier on PATH does not take its place.
fn system_tool(name: &str) -> PathBuf {
    env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join(name))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

fn collect_bwapi_files(
    root: &Path,
    directory: &Path,
    destination: &str,
    keep: &dyn Fn(&Path) -> bool,
    files: &mut Vec<(PathBuf, String)>,
) -> Result<(), String> {
    let entries = fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !keep(&path) {
            continue;
        }
        if path.is_dir() {
            collect_bwapi_files(root, &path, destination, keep, files)?;
        } else {
            let relative = path.strip_prefix(root).map_err(|error| error.to_string())?;
            let relative = relative.to_string_lossy().replace('\\', "/");
            files.push((path, format!("{destination}/{relative}")));
        }
    }
    Ok(())
}

fn is_header_source(path: &Path) -> bool {
    if path.is_dir() {
        path.file_name().is_some_and(|name| name != "swig_lib")
    } else {
        path.extension().is_some_and(|extension| extension == "h")
    }
}

fn bwapi_sdk_files(options: &Options) -> Result<Vec<(PathBuf, String)>, String> {
    let upstream = upstream_root(options);
    let package = options.root.join(SDK_ROOT);
    let mut files = Vec::new();
    let include = upstream.join("bwapi").join("include");
    collect_bwapi_files(&include, &include, &format!("{BWAPI_FOLDER}/include"), &is_header_source, &mut files)?;
    let sources = upstream.join("bwapi");
    for name in BWAPI_LIBRARY_SOURCES {
        collect_bwapi_files(&sources, &sources.join(name), BWAPI_FOLDER, &|_| true, &mut files)?;
    }
    for name in BWAPI_LIBRARIES {
        files.push((options.out.join(X86_HOST_DIR).join("bwapi-sdk").join("lib").join(name), format!("{BWAPI_FOLDER}/lib/Release/{name}")));
    }
    for example in BWAPI_EXAMPLES {
        let sources = upstream.join("bwapi").join(example).join("Source");
        let entries = fs::read_dir(&sources).map_err(|error| format!("{}: {error}", sources.display()))?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            files.push((entry.path(), format!("{BWAPI_FOLDER}/examples/{example}/Source/{name}")));
        }
        files.push((
            package.join("examples").join(example).join(format!("{example}.vcxproj")),
            format!("{BWAPI_FOLDER}/examples/{example}/{example}.vcxproj"),
        ));
    }
    files.push((package.join("bwapi.props"), format!("{BWAPI_FOLDER}/bwapi.props")));
    files.push((package.join("README.txt"), format!("{BWAPI_FOLDER}/README.txt")));
    Ok(files)
}

fn write_core_bundle(options: &Options, dist: &Path) -> Result<(), String> {
    let examples = options.root.join(C_EXAMPLE_ROOT);
    let mut files = abi_files(options)?;
    for arch in &ARCHES {
        files.push((arch.cargo_release(&options.out.join("cargo")).join("bwrapi.dll.lib"), format!("{}/bwrapi.lib", arch.name)));
    }
    files.extend(C_EXAMPLES.iter().map(|name| (examples.join(name), format!("examples/{name}"))));
    files.extend([
        (options.out.join("bindings").join("bwrapi.h"), "include/bwrapi.h".to_owned()),
        (options.root.join(CORE_PACKAGE_README), "README.txt".to_owned()),
        (options.root.join("docs").join("C-ABI.md"), "C-ABI.md".to_owned()),
        (options.root.join("LICENSE"), "LICENSE".to_owned()),
        (options.root.join(NOTICE_FILE), NOTICE_FILE.to_owned()),
    ]);
    stage_bundle(dist, CORE_BUNDLE_STEM, &files)?;
    zip_bundle(dist, CORE_BUNDLE_STEM, &files)
}

// The injector loads the bwrapi.dll beside the DLL it puts in, so each width keeps the server with bwrapi.dll and the injector.
fn write_bwapi_bundle(options: &Options, dist: &Path, licenses: &Path) -> Result<(), String> {
    let mut files = abi_files(options)?;
    files.extend(bwapi_files(options)?);
    files.extend([
        (options.root.join(BWAPI_PACKAGE_README), "README.txt".to_owned()),
        (options.root.join(PORTING_DOC), "PORTING.md".to_owned()),
        (options.root.join("LICENSE"), "LICENSE".to_owned()),
        (options.root.join(NOTICE_FILE), NOTICE_FILE.to_owned()),
        (options.root.join(BWAPI_ROOT).join(NOTICE_FILE), BWAPI_NOTICE_FILE.to_owned()),
        (licenses.join(LGPL_TEXT), LGPL_TEXT.to_owned()),
        (licenses.join(GPL_TEXT), GPL_TEXT.to_owned()),
    ]);
    files.extend(bwapi_sdk_files(options)?);
    let folder = stage_bundle(dist, BWAPI_BUNDLE_STEM, &files)?;
    // The Vista API level; upstream asks for Windows XP, which the current Windows SDK headers do not support.
    let client_project = folder.join(BWAPI_FOLDER).join("BWAPIClient").join("BWAPIClient.vcxproj");
    let project = fs::read_to_string(&client_project).map_err(|error| format!("{}: {error}", client_project.display()))?;
    let project = project.replace("_WIN32_WINNT=0x0501", "_WIN32_WINNT=0x0600").replace("NTDDI_VERSION=0x05010300", "NTDDI_VERSION=0x06000000");
    fs::write(&client_project, project).map_err(|error| format!("{}: {error}", client_project.display()))?;
    zip_bundle(dist, BWAPI_BUNDLE_STEM, &files)
}

fn stage_bundle(dist: &Path, stem: &str, files: &[(PathBuf, String)]) -> Result<PathBuf, String> {
    let folder = dist.join(stem);
    remove_directory_if_present(&folder)?;
    for (source, relative) in files {
        copy_file(source, &folder.join(relative))?;
    }
    Ok(folder)
}

fn zip_bundle(dist: &Path, stem: &str, files: &[(PathBuf, String)]) -> Result<(), String> {
    let mut entries: Vec<&str> = files.iter().map(|(_, relative)| relative.split('/').next().unwrap_or(relative)).collect();
    entries.sort_unstable();
    entries.dedup();
    let zip = dist.join(format!("{stem}.zip"));
    if zip.exists() {
        fs::remove_file(&zip).map_err(|error| format!("{}: {error}", zip.display()))?;
    }
    // Windows' bsdtar writes zip archives; another tar earlier on PATH (Git for Windows) may not.
    run_step(Command::new(system_tool("tar.exe")).args(["-a", "-c", "-f"]).arg(&zip).arg("-C").arg(dist.join(stem)).args(entries), "zip")?;
    println!("zip written: {}", zip.display());
    Ok(())
}

fn copy_file(source: &Path, destination: &Path) -> Result<(), String> {
    if !source.is_file() {
        return Err(format!("package input is missing: {}", source.display()));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::copy(source, destination).map_err(|error| format!("{} -> {}: {error}", source.display(), destination.display()))?;
    Ok(())
}

fn remove_directory_if_present(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_inside_another_repository_keeps_its_revision() {
        let root = env::temp_dir().join(format!("bwrapi-xtask-svnrev-{}", std::process::id()));
        let copy = root.join("bwapi-src");
        let include = upstream_include_dir(&copy);
        fs::create_dir_all(&include).unwrap();
        let git = |args: &[&str]| Command::new("git").arg("-C").arg(&root).args(args).output().unwrap().status.success();
        assert!(git(&["init", "-q"]));
        assert!(git(&["-c", "user.name=test", "-c", "user.email=test@example.com", "commit", "-q", "--allow-empty", "-m", "outer"]));
        let header = include.join("svnrev.h");
        let text = "static const int SVN_REV = 4708;\n";
        fs::write(&header, text).unwrap();
        let result = ensure_svnrev_header(&copy);
        let written = fs::read_to_string(&header).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(written, text);
    }
}
