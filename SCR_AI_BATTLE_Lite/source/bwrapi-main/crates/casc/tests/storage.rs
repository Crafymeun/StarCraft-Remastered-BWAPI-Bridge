use std::fs;
use std::path::{Path, PathBuf};

use bwrapi_casc::{install_dir, Storage};

const ROOT_CONTENT_KEY: [u8; 16] = [5; 16];
const ROOT_ENCODED_KEY: [u8; 16] = [0xcc; 16];
const FILE_CONTENT_KEY: [u8; 16] = [7; 16];
const FILE_ENCODED_KEY: [u8; 16] = [0xaa; 16];
const ENCODING_ENCODED_KEY: [u8; 16] = [0xbb; 16];
const BUILD_KEY: &str = "0123456789abcdef0123456789abcdef";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn blte(body: &[u8]) -> Vec<u8> {
    let mut blob = b"BLTE\0\0\0\0N".to_vec();
    blob.extend_from_slice(body);
    blob
}

fn encoding_table() -> Vec<u8> {
    let mut page = Vec::new();
    for (content, encoded) in [(ROOT_CONTENT_KEY, ROOT_ENCODED_KEY), (FILE_CONTENT_KEY, FILE_ENCODED_KEY)] {
        page.push(1);
        page.extend_from_slice(&[0, 0, 0, 0, 1]);
        page.extend_from_slice(&content);
        page.extend_from_slice(&encoded);
    }
    page.resize(1024, 0);
    let mut table = b"EN\x01\x10\x10\x00\x01\x00\x01".to_vec();
    table.extend_from_slice(&1u32.to_be_bytes());
    table.extend_from_slice(&[0; 5]);
    table.extend_from_slice(&0u32.to_be_bytes());
    table.extend_from_slice(&[5; 16]);
    table.extend_from_slice(&[0; 16]);
    table.extend_from_slice(&page);
    table
}

fn install(dir: &Path) {
    let root = format!("sd/font/test.fnt|{}\r\n", hex(&FILE_CONTENT_KEY));
    let payloads = [(FILE_ENCODED_KEY, blte(b"payload")), (ENCODING_ENCODED_KEY, blte(&encoding_table())), (ROOT_ENCODED_KEY, blte(root.as_bytes()))];
    let mut archive = Vec::new();
    let mut entries = Vec::new();
    for (key, blob) in &payloads {
        let mut entry = [0u8; 18];
        entry[..9].copy_from_slice(&key[..9]);
        entry[10..14].copy_from_slice(&(archive.len() as u32).to_be_bytes());
        entry[14..].copy_from_slice(&(blob.len() as u32 + 0x1e).to_le_bytes());
        entries.push(entry);
        archive.extend_from_slice(&[0; 0x1e]);
        archive.extend_from_slice(blob);
    }
    entries.sort();
    let mut idx = vec![0u8; 40];
    idx[0] = 16;
    idx[32..36].copy_from_slice(&(entries.len() as u32 * 18).to_le_bytes());
    entries.iter().for_each(|e| idx.extend_from_slice(e));

    let data = dir.join("Data/data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("000000000d.idx"), &idx).unwrap();
    fs::write(data.join("data.000"), &archive).unwrap();
    let config = dir.join("Data/config/01/23");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join(BUILD_KEY), format!("root = {}\nencoding = {} {}\n", hex(&ROOT_CONTENT_KEY), hex(&[1; 16]), hex(&ENCODING_ENCODED_KEY)))
        .unwrap();
    fs::write(dir.join(".build.info"), format!("Branch!STRING:0|Active!DEC:1|Build Key!HEX:16\nus|1|{BUILD_KEY}\n")).unwrap();
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn reads_file_by_name_through_root_encoding_and_index() {
    let dir = scratch("casc-read");
    install(&dir);
    let storage = Storage::open(&dir).unwrap();
    assert_eq!(storage.read("SD\\Font\\TEST.fnt").unwrap(), b"payload");
    assert_eq!(storage.read("sd/font/test.fnt").unwrap(), b"payload");
    assert_eq!(storage.read("sd/font/missing.fnt").unwrap_err().kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn install_dir_from_either_architecture_folder() {
    let dir = scratch("casc-install-dir");
    install(&dir);
    for arch in ["x86_64", "x86"] {
        let exe = dir.join(arch).join("StarCraft.exe");
        assert_eq!(install_dir(&exe), Some(dir.clone()));
    }
    assert_eq!(install_dir(Path::new("StarCraft.exe")), None);
}
