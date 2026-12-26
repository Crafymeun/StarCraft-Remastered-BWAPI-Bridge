use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileIntW, GetPrivateProfileStringW, WritePrivateProfileStringW};
use windows_sys::Win32::UI::Shell::SHGetFolderPathW;

use bwrapi_client::system::visit_processes;

use bwrapi_protocol::names::{wide, wide_os};

const VALUE_CHARS: usize = 1024;
const MAX_VALUE_CHARS: usize = 1 << 20;

pub(crate) fn install_directory() -> PathBuf {
    static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
    DIRECTORY
        .get_or_init(|| {
            let mut buffer = [0u16; 1024];
            let length = unsafe { GetModuleFileNameW(0, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
            let path = PathBuf::from(OsString::from_wide(&buffer[..length]));
            path.parent().map(Path::to_path_buf).unwrap_or_default()
        })
        .clone()
}

fn known_folder(csidl: i32) -> Option<PathBuf> {
    let mut buffer = [0u16; 520];
    let status = unsafe { SHGetFolderPathW(0, csidl, 0, 0, buffer.as_mut_ptr()) };
    if status != 0 {
        return None;
    }
    let length = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    Some(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

pub(crate) fn documents_directory() -> Option<PathBuf> {
    const CSIDL_PERSONAL: i32 = 5;
    known_folder(CSIDL_PERSONAL)
}

/// BWAPI's instance number: the processes of this executable, this one included.
pub(crate) fn instance_number() -> usize {
    static NUMBER: OnceLock<usize> = OnceLock::new();
    *NUMBER.get_or_init(count_instances)
}

fn count_instances() -> usize {
    let mut path = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(0, path.as_mut_ptr(), path.len() as u32) } as usize;
    let own = String::from_utf16_lossy(&path[..length]);
    let name = own.rsplit('\\').next().unwrap_or("").to_lowercase();
    let mut count = 0;
    visit_processes(|_, _, exe| {
        if exe.to_lowercase() == name {
            count += 1;
        }
        false
    });
    count.max(1)
}

pub(crate) fn config_path() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        std::env::var_os("BWAPI_CONFIG_INI").map(PathBuf::from).unwrap_or_else(|| install_directory().join("bwapi-data").join("bwapi.ini"))
    })
}

fn environment_key(section: &str, key: &str) -> String {
    format!("BWAPI_CONFIG_{}__{}", section.to_uppercase(), key.to_uppercase())
}

fn config_path_wide() -> Vec<u16> {
    wide_os(config_path().as_os_str())
}

fn from_file(section: &str, key: &str, default: &str) -> String {
    let path = config_path_wide();
    let (section, key, default) = (wide(section), wide(key), wide(default));
    let mut buffer = vec![0u16; VALUE_CHARS];
    loop {
        let length = unsafe {
            GetPrivateProfileStringW(section.as_ptr(), key.as_ptr(), default.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32, path.as_ptr())
        } as usize;
        if length + 1 < buffer.len() || buffer.len() >= MAX_VALUE_CHARS {
            return String::from_utf16_lossy(&buffer[..length.min(buffer.len())]);
        }
        buffer = vec![0u16; buffer.len() * 4];
    }
}

pub(crate) fn write(section: &str, key: &str, value: &str) {
    if from_file(section, key, "_NULL") == value {
        return;
    }
    let path = config_path_wide();
    unsafe { WritePrivateProfileStringW(wide(section).as_ptr(), wide(key).as_ptr(), wide(value).as_ptr(), path.as_ptr()) };
}

pub(crate) fn string(section: &str, key: &str, default: &str) -> String {
    match std::env::var(environment_key(section, key)) {
        Ok(value) => value,
        Err(_) => from_file(section, key, default),
    }
}

/// The folder of this process's game under `%LOCALAPPDATA%\BWRAPI`, named by the process number, made where it is not.
pub(crate) fn game_directory() -> Option<PathBuf> {
    let directory = game_folder()?;
    std::fs::create_dir_all(&directory).ok()?;
    Some(directory)
}

pub(crate) fn game_folder() -> Option<PathBuf> {
    const CSIDL_LOCAL_APPDATA: i32 = 0x1c;
    Some(known_folder(CSIDL_LOCAL_APPDATA)?.join("BWRAPI").join(std::process::id().to_string()))
}

pub(crate) fn upper(section: &str, key: &str, default: &str) -> String {
    string(section, key, default).to_uppercase()
}

pub(crate) fn int(section: &str, key: &str, default: i32) -> i32 {
    match std::env::var(environment_key(section, key)) {
        Ok(value) => parse_int(&value).unwrap_or(default),
        Err(_) => file_int(&config_path_wide(), section, key, default),
    }
}

fn file_int(path: &[u16], section: &str, key: &str, default: i32) -> i32 {
    unsafe { GetPrivateProfileIntW(wide(section).as_ptr(), wide(key).as_ptr(), default, path.as_ptr()) as i32 }
}

fn parse_int(text: &str) -> Option<i32> {
    let text = text.trim_start();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let length = digits.bytes().take_while(u8::is_ascii_digit).count();
    let value: i64 = digits[..length].parse().ok()?;
    i32::try_from(sign * value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_name_is_the_upper_case_section_and_key() {
        assert_eq!(environment_key("auto_menu", "wait_for_time"), "BWAPI_CONFIG_AUTO_MENU__WAIT_FOR_TIME");
    }

    #[test]
    fn file_integers_read_as_the_profile_api_does() {
        let path = std::env::temp_dir().join(format!("bwrapi-ini-{}.ini", std::process::id()));
        std::fs::write(&path, "[s]\nabc=abc\nprefix=12abc\nnegative=-3\nhex=0x10\nbinary=0b11\nwrapped=99999999999\nempty=\nupper=0X1F\n").unwrap();
        let wide_path: Vec<u16> = wide_os(path.as_os_str());
        let values =
            ["abc", "prefix", "negative", "hex", "binary", "wrapped", "empty", "upper", "missing"].map(|key| file_int(&wide_path, "s", key, 777));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(values, [0, 12, -3, 16, 3, 1215752191, 777, 0, 777]);
    }

    #[test]
    fn environment_integers_read_as_stoi_does() {
        assert_eq!(parse_int("  12abc"), Some(12));
        assert_eq!(parse_int("-3"), Some(-3));
        assert_eq!(parse_int("+7"), Some(7));
        assert_eq!(parse_int("abc"), None);
        assert_eq!(parse_int("99999999999"), None);
    }
}
