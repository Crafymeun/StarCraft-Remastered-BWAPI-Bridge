use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, FindNextFileW, FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};

use crate::ini;
use crate::mapfile::{self, FileKind};
use crate::random::Mt19937;

use super::config::{Config, MapOrder};
use super::{MAP_ROOT, SHARED_FOLDER};

/// The map draw's engine, seeded once as BWAPI seeds it: `seed_override`, or else the system clock in its 100 ns ticks.
pub(super) fn map_engine(seed: Option<i32>) -> Mt19937 {
    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_nanos() / 100) as u32);
    Mt19937::new(seed.map_or(clock, |seed| seed as u32))
}

pub(super) struct Saved {
    pub(super) config: Config,
    pub(super) maps: Maps,
}

#[derive(Default)]
pub(crate) struct Maps {
    pub(super) source: String,
    pub(super) folders: Vec<String>,
    pub(super) pool: Vec<(String, FileKind)>,
    pub(super) iteration: Option<MapOrder>,
    pub(super) cursor: usize,
    pub(super) chosen: String,
    pub(super) chosen_kind: FileKind,
    /// The directory of the files when it is outside the game's map folders, which the game does not list:
    /// the chosen file is copied into the BWRAPI map folder and picked there.
    pub(super) outside: Option<PathBuf>,
}

impl Maps {
    pub(crate) fn scan(map: &str) -> Self {
        let map = map.replace('/', "\\");
        let map = map.as_str();
        let mut maps = Self { source: map.to_owned(), ..Self::default() };
        if map.is_empty() {
            return maps;
        }
        let directory = map.rfind('\\').map_or("", |position| &map[..position]);
        let components: Vec<&str> = directory.split('\\').filter(|part| !part.is_empty() && *part != ".").collect();
        let after_root = components.iter().position(|part| part.eq_ignore_ascii_case(MAP_ROOT)).map_or(0, |at| at + 1);
        maps.folders = components[after_root..].iter().map(|part| (*part).to_owned()).collect();
        for root in search_roots() {
            let found = list_files(&root.join(map));
            if !found.is_empty() {
                let folder = root.join(directory);
                if !in_game_maps(&folder) {
                    maps.folders = vec![SHARED_FOLDER.to_owned()];
                    maps.outside = Some(folder.clone());
                }
                maps.pool = found.into_iter().filter_map(|name| mapfile::kind(&folder.join(&name)).map(|kind| (name, kind))).collect();
                break;
            }
        }
        maps
    }
}

/// The game lists a map by its extension and plays a file as a map or a replay by it too, so a copy takes the one its content has.
pub(super) fn listed_name(file: &str, kind: FileKind) -> String {
    let (stem, extension) = file.rsplit_once('.').unwrap_or((file, ""));
    let extension = match kind {
        FileKind::Replay => "rep",
        FileKind::Map if extension.eq_ignore_ascii_case("scm") => "scm",
        FileKind::Map => "scx",
    };
    format!("{stem}.{extension}")
}

fn in_game_maps(folder: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase().replace('/', "\\");
    let folder = lower(folder);
    search_roots().iter().any(|root| {
        let maps = format!("{}\\{}", lower(root).trim_end_matches('\\'), MAP_ROOT.to_lowercase());
        folder == maps || folder.starts_with(&format!("{maps}\\"))
    })
}

pub(super) fn shared_folder() -> Option<PathBuf> {
    Some(ini::documents_directory()?.join("StarCraft").join(MAP_ROOT).join(SHARED_FOLDER))
}

/// The file a map path the game holds names: the path as given, else, for a relative path, under each folder the game
/// finds maps in.
pub(crate) fn map_file(path: &Path) -> Option<PathBuf> {
    let roots = if path.is_relative() { search_roots() } else { Vec::new() };
    std::iter::once(path.to_path_buf()).chain(roots.into_iter().map(|root| root.join(path))).find(|file| file.is_file())
}

fn search_roots() -> Vec<PathBuf> {
    let install = ini::install_directory();
    let mut roots = vec![install.clone()];
    if let Some(parent) = install.parent() {
        roots.push(parent.to_path_buf());
    }
    if let Some(documents) = ini::documents_directory() {
        roots.push(documents.join("StarCraft"));
    }
    roots
}

fn list_files(pattern: &Path) -> Vec<String> {
    let wide = bwrapi_protocol::names::wide_os(pattern.as_os_str());
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    let handle = unsafe { FindFirstFileW(wide.as_ptr(), &mut data) };
    let mut names = Vec::new();
    if handle == INVALID_HANDLE_VALUE {
        return names;
    }
    loop {
        if data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            let length = data.cFileName.iter().position(|unit| *unit == 0).unwrap_or(data.cFileName.len());
            names.push(String::from_utf16_lossy(&data.cFileName[..length]));
        }
        if unsafe { FindNextFileW(handle, &mut data) } == 0 {
            break;
        }
    }
    unsafe { FindClose(handle) };
    names
}
