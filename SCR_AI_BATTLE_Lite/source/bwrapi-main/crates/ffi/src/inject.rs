#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;
    use std::process::ExitCode;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(pid), Some(dll)) = (args.first().and_then(|value| value.parse::<u32>().ok()), args.get(1)) else {
        eprintln!("usage: bwrapi-inject <pid> <dll> [export]");
        return ExitCode::FAILURE;
    };
    let dll = PathBuf::from(dll);
    // A game of the other width would hand the work back to this same file.
    let result = match bwrapi_client::same_pointer_width(pid) {
        Ok(true) => match args.get(2) {
            Some(export) => bwrapi_client::inject_module(pid, &dll, export),
            None => bwrapi_client::inject(pid, &dll),
        },
        Ok(false) => Err(format!(
            "game {pid} is not an {} process: use the bwrapi-inject.exe in the folder for the game's bit width",
            if cfg!(target_pointer_width = "64") { "x64" } else { "x86" }
        )),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => {
            println!("injected {} into {pid}", dll.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("inject {}: {error}", dll.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("bwrapi-inject runs on Windows only");
}
