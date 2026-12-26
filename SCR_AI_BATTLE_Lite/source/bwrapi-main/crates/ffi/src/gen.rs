/// Skips an unchanged file so the build that includes the header does not recompile.
fn write_if_changed(path: &std::path::Path, text: String) {
    if std::fs::read_to_string(path).is_ok_and(|current| current == text) {
        return;
    }
    std::fs::write(path, text).expect("write");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [flag, file] if flag == "--doc" => write_if_changed(std::path::Path::new(file), bwrapi::generate::markdown()),
        [out] => {
            let out = std::path::PathBuf::from(out);
            std::fs::create_dir_all(&out).expect("out dir");
            for (name, text) in
                [("bwrapi.h", bwrapi::generate::c_header()), ("Native.g.cs", bwrapi::generate::csharp()), ("_native.py", bwrapi::generate::python())]
            {
                write_if_changed(&out.join(name), text);
            }
        }
        _ => {
            eprintln!("usage: bwrapi-gen <out-dir> | bwrapi-gen --doc <file>");
            std::process::exit(2);
        }
    }
}
