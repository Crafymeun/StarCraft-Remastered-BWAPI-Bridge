//! Reads files from the data archive (CASC) of a StarCraft: Remastered install.

mod blte;
mod encoding;
mod idx;
mod inflate;

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use blte::Blte;
use encoding::Encoding;
use idx::Index;

const ARCHIVE_ENTRY_HEADER_BYTES: u64 = 0x1e;
/// The build config's `encoding` line holds the encoding file's content key, then its encoded key.
const ENCODING_ENCODED_KEY: usize = 1;
/// How many folders above the executable are searched for `.build.info`.
const INSTALL_SEARCH_FOLDERS: usize = 3;

pub struct Storage {
    data_dir: PathBuf,
    index: Index,
    encoding: Encoding,
    root_content_key: Vec<u8>,
    root: OnceLock<Vec<u8>>,
}

impl Storage {
    pub fn open(install_dir: &Path) -> io::Result<Storage> {
        let data_root = install_dir.join("Data");
        let build_info = install_dir.join(".build.info");
        let build_key = std::fs::read_to_string(&build_info).and_then(|text| active_build_key(&text)).map_err(|error| in_file(error, &build_info))?;
        let config_path = data_root.join("config").join(&build_key[..2]).join(&build_key[2..4]).join(&build_key);
        let config = std::fs::read_to_string(&config_path).map_err(|error| in_file(error, &config_path))?;
        let root_content_key =
            config_values(&config, "root").first().and_then(|v| from_hex(v)).ok_or_else(|| in_file(invalid("no root key"), &config_path))?;
        let encoding_key = config_values(&config, "encoding")
            .get(ENCODING_ENCODED_KEY)
            .and_then(|v| from_hex(v))
            .ok_or_else(|| in_file(invalid("no encoding key"), &config_path))?;
        let data_dir = data_root.join("data");
        let index = Index::open(&data_dir).map_err(|error| in_file(error, &data_dir))?;
        let encoding = Encoding::open(load(&data_dir, &index, &encoding_key)?).map_err(|error| in_file(error, &data_dir))?;
        Ok(Storage { data_dir, index, encoding, root_content_key, root: OnceLock::new() })
    }

    pub fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let content_key = root_lookup(self.root()?, name).ok_or_else(|| not_found(name))?;
        let encoded_key = self.encoding.find(&content_key)?.ok_or_else(|| not_found(name))?;
        self.load_decoded(&encoded_key)
    }

    fn root(&self) -> io::Result<&[u8]> {
        if let Some(root) = self.root.get() {
            return Ok(root);
        }
        let encoded_key =
            self.encoding.find(&self.root_content_key)?.ok_or_else(|| in_file(invalid("the encoding lacks the root file"), &self.data_dir))?;
        let decoded = self.load_decoded(&encoded_key)?;
        Ok(self.root.get_or_init(|| decoded))
    }

    fn load_decoded(&self, encoded_key: &[u8]) -> io::Result<Vec<u8>> {
        load(&self.data_dir, &self.index, encoded_key)?.decode().map_err(|error| in_file(error, &self.data_dir))
    }
}

/// Install folder for `<install>/x86_64/StarCraft.exe` or `<install>/x86/StarCraft.exe`.
pub fn install_dir(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().skip(1).take(INSTALL_SEARCH_FOLDERS).find(|dir| dir.join(".build.info").is_file()).map(Path::to_path_buf)
}

pub(crate) fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn not_found(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("{what} is not in the game files"))
}

/// Names the file or folder an error came from and what to do about it; the game's data files break when an update is running or half installed.
fn in_file(error: io::Error, path: &Path) -> io::Error {
    let what = match error.kind() {
        io::ErrorKind::InvalidData => format!("is damaged ({error})"),
        _ => format!("cannot be read ({error})"),
    };
    io::Error::new(
        error.kind(),
        format!(
            "casc: {} {what}; check that StarCraft: Remastered is fully installed and not updating, or repair it in the Battle.net app",
            path.display()
        ),
    )
}

fn load(data_dir: &Path, index: &Index, encoded_key: &[u8]) -> io::Result<Blte> {
    let location = index.find(encoded_key).ok_or_else(|| in_file(invalid("the index lacks an entry the encoding lists"), data_dir))?;
    let archive = data_dir.join(format!("data.{:03}", location.archive));
    let size = u64::from(location.size).checked_sub(ARCHIVE_ENTRY_HEADER_BYTES).ok_or_else(|| in_file(invalid("archive entry size"), &archive))?;
    let mut bytes = Vec::new();
    let mut read = || -> io::Result<()> {
        let mut file = File::open(&archive)?;
        file.seek(SeekFrom::Start(u64::from(location.offset) + ARCHIVE_ENTRY_HEADER_BYTES))?;
        file.take(size).read_to_end(&mut bytes).map(drop)
    };
    read().map_err(|error| in_file(error, &archive))?;
    Blte::parse(bytes).map_err(|error| in_file(error, &archive))
}

fn active_build_key(build_info: &str) -> io::Result<String> {
    let mut lines = build_info.lines();
    let header: Vec<&str> =
        lines.next().ok_or_else(|| invalid(".build.info empty"))?.split('|').map(|column| column.split('!').next().unwrap_or("")).collect();
    let column = |name: &str| header.iter().position(|h| *h == name);
    let key_column = column("Build Key").ok_or_else(|| invalid(".build.info build key"))?;
    let active_column = column("Active");
    let rows: Vec<Vec<&str>> = lines.map(|line| line.split('|').collect()).collect();
    let row = rows
        .iter()
        .find(|row| active_column.is_some_and(|c| row.get(c) == Some(&"1")))
        .or(rows.first())
        .ok_or_else(|| invalid(".build.info rows"))?;
    match row.get(key_column) {
        Some(key) if key.len() >= 4 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) => Ok((*key).to_string()),
        _ => Err(invalid(".build.info build key")),
    }
}

fn config_values<'a>(config: &'a str, name: &str) -> Vec<&'a str> {
    config
        .lines()
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == name)
        .map(|(_, values)| values.split_whitespace().collect())
        .unwrap_or_default()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 == 1 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

fn root_lookup(root: &[u8], name: &str) -> Option<Vec<u8>> {
    let wanted: Vec<u8> = name.bytes().map(|b| if b == b'\\' { b'/' } else { b }).collect();
    root.split(|&b| b == b'\n').find_map(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let bar = line.iter().rposition(|&b| b == b'|')?;
        if !line[..bar].eq_ignore_ascii_case(&wanted) {
            return None;
        }
        from_hex(std::str::from_utf8(&line[bar + 1..]).ok()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_lookup_ignores_case_and_separator_style() {
        let root = b"a/b.txt|00ff\r\nSD/font/Font8.fnt|0102030405060708090a0b0c0d0e0f10\r\n";
        let expected: Vec<u8> = (1..=16).collect();
        assert_eq!(root_lookup(root, "sd\\FONT\\font8.FNT").unwrap(), expected);
        assert_eq!(root_lookup(root, "a/b.txt").unwrap(), [0, 255]);
        assert!(root_lookup(root, "SD/font").is_none());
    }

    #[test]
    fn build_info_prefers_active_row() {
        let info = "Branch!STRING:0|Active!DEC:1|Build Key!HEX:16\nkr|0|aaaa\nus|1|bbbb\n";
        assert_eq!(active_build_key(info).unwrap(), "bbbb");
        let none_active = "Active!DEC:1|Build Key!HEX:16\n0|cccc\n";
        assert_eq!(active_build_key(none_active).unwrap(), "cccc");
    }

    #[test]
    fn config_values_split_on_whitespace() {
        let config = "# comment\nroot = ab\nencoding = c1 e2\n";
        assert_eq!(config_values(config, "encoding"), ["c1", "e2"]);
        assert!(config_values(config, "missing").is_empty());
    }
}
