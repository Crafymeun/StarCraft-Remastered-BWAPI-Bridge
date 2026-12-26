//! Detours on the ntdll calls that open, create and look up files give a path holding `LastReplay.rep` that the game's
//! executable names the `save_replay` path of the match, and the instance number when several games run.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleExW, GetModuleHandleW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};

use crate::bwapi::MatchNames;
use crate::config::{instance_replay, names_last_replay, replay_path};

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum: u16,
    buffer: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjectAttributes {
    length: u32,
    root: HANDLE,
    name: *const UnicodeString,
    attributes: u32,
    security: *mut c_void,
    quality: *mut c_void,
}

pub(crate) struct Match {
    pub(crate) generation: u64,
    pub(crate) replay: bool,
    pub(crate) won: bool,
    pub(crate) names: MatchNames,
    pub(crate) pattern: String,
}

/// Decided once per match.
struct Named {
    generation: u64,
    desired: Option<Vec<u16>>,
}

static MATCH: Mutex<Option<Arc<Match>>> = Mutex::new(None);
static NAMED: Mutex<Option<Arc<Named>>> = Mutex::new(None);
static INSTANCE: AtomicUsize = AtomicUsize::new(1);

pub(crate) fn publish(state: Match) {
    *crate::lock(&MATCH) = Some(Arc::new(state));
}

fn variable(state: &Match, name: &str) -> Option<String> {
    let names = &state.names;
    Some(match name {
        "BOTNAME" => names.bot_name.clone(),
        "BOTNAME6" => crate::bwapi::first_bytes(&names.bot_name, 6),
        "BOTRACE" => names.bot_race.clone(),
        "MAP" => names.map.clone(),
        "ALLYNAMES" => names.allies_names.clone(),
        "ALLYRACES" => names.allies_races.clone(),
        "ENEMYNAMES" => names.enemies_names.clone(),
        "ENEMYRACES" => names.enemies_races.clone(),
        "GAMERESULT" => if state.won { "win" } else { "loss" }.to_owned(),
        _ => return None,
    })
}

fn desired_path(state: &Match) -> Option<Vec<u16>> {
    let path = replay_path(&state.pattern, &|name| variable(state, name), &crate::bwapi::local_strftime);
    if let Some(directory) = std::path::Path::new(&path).parent().filter(|directory| !directory.as_os_str().is_empty()) {
        if let Err(error) = std::fs::create_dir_all(directory) {
            crate::bwapi::log(&format!("save_replay: cannot create {}: {error}", directory.display()));
        }
    }
    let dos: Vec<u16> = instance_replay(&path.encode_utf16().collect::<Vec<_>>(), INSTANCE.load(Acquire));
    let named = nt_path(&dos);
    if named.is_none() {
        crate::bwapi::log(&format!("save_replay: {path} is not a file path"));
    }
    named
}

type DosToNt = unsafe extern "system" fn(*const u16, *mut UnicodeString, *mut *mut u16, *mut c_void) -> i32;
type FreeString = unsafe extern "system" fn(*mut UnicodeString);

/// The DOS path as an NT path.
fn nt_path(dos: &[u16]) -> Option<Vec<u16>> {
    let convert: DosToNt =
        unsafe { std::mem::transmute(bwrapi_client::system::procedure("ntdll.dll", b"RtlDosPathNameToNtPathName_U_WithStatus\0")?) };
    let free: FreeString = unsafe { std::mem::transmute(bwrapi_client::system::procedure("ntdll.dll", b"RtlFreeUnicodeString\0")?) };
    let terminated: Vec<u16> = dos.iter().copied().chain(Some(0)).collect();
    let mut converted = UnicodeString { length: 0, maximum: 0, buffer: std::ptr::null() };
    if unsafe { convert(terminated.as_ptr(), &mut converted, null_mut(), null_mut()) } < 0 {
        return None;
    }
    let path = unsafe { std::slice::from_raw_parts(converted.buffer, usize::from(converted.length) / 2) }.to_vec();
    unsafe { free(&mut converted) };
    Some(path)
}

/// Decided at the first look since the match began; a replay or an empty `save_replay` keeps the previous match's.
/// The path is worked out outside the locks: it creates directories through the detoured calls.
fn named() -> Arc<Named> {
    let state = crate::lock(&MATCH).clone();
    let generation = state.as_ref().map_or(0, |state| state.generation);
    let previous = crate::lock(&NAMED).clone();
    if let Some(named) = previous.as_ref().filter(|named| named.generation == generation) {
        return Arc::clone(named);
    }
    let desired = match state.as_deref() {
        Some(state) if !state.replay && !state.pattern.is_empty() => desired_path(state),
        _ => previous.and_then(|named| named.desired.clone()),
    };
    let mut named = crate::lock(&NAMED);
    match named.as_ref().filter(|named| named.generation == generation) {
        Some(winner) => Arc::clone(winner),
        None => Arc::clone(named.insert(Arc::new(Named { generation, desired }))),
    }
}

unsafe fn renamed(attributes: *const ObjectAttributes) -> Option<(HANDLE, Vec<u16>)> {
    let name = attributes.as_ref()?.name.as_ref()?;
    if name.buffer.is_null() {
        return None;
    }
    let path = std::slice::from_raw_parts(name.buffer, usize::from(name.length) / 2);
    if !names_last_replay(path) || !called_by_game() {
        return None;
    }
    let instance = INSTANCE.load(Acquire);
    match &named().desired {
        Some(desired) => Some((0, desired.clone())),
        None if instance > 1 => Some(((*attributes).root, instance_replay(path, instance))),
        None => None,
    }
}

fn module_of(address: usize) -> isize {
    let mut module = 0;
    unsafe {
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, address as *const u16, &mut module)
    };
    module
}

fn loaded(name: &str) -> isize {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { GetModuleHandleW(name.as_ptr()) }
}

/// As BWAPI's hooks on the executable's imports: the first caller past the system's file calls and this DLL is the game.
fn called_by_game() -> bool {
    type Capture = unsafe extern "system" fn(u32, u32, *mut *mut c_void, *mut u32) -> u16;
    let Some(capture) = bwrapi_client::system::procedure("kernel32.dll", b"RtlCaptureStackBackTrace\0") else { return false };
    let capture: Capture = unsafe { std::mem::transmute(capture) };
    let mut frames = [null_mut(); 16];
    let count = usize::from(unsafe { capture(1, 16, frames.as_mut_ptr(), null_mut()) });
    let passed = [module_of(called_by_game as *const () as usize), loaded("ntdll.dll"), loaded("kernelbase.dll"), loaded("kernel32.dll")];
    frames[..count].iter().map(|frame| module_of(*frame as usize)).find(|module| !passed.contains(module))
        == Some(unsafe { GetModuleHandleW(null()) })
}

unsafe fn with_name<R>(attributes: *const ObjectAttributes, call: impl FnOnce(*const ObjectAttributes) -> R) -> R {
    let Some((root, path)) = crate::contained("replay names", || renamed(attributes)).flatten() else { return call(attributes) };
    let Ok(length) = u16::try_from(path.len() * 2) else { return call(attributes) };
    let name = UnicodeString { length, maximum: length, buffer: path.as_ptr() };
    let copy = ObjectAttributes { root, name: &name, ..*attributes };
    call(&copy)
}

const CREATE: usize = 0;
const OPEN: usize = 1;
const QUERY: usize = 2;
const QUERY_FULL: usize = 3;
static ORIGINALS: [AtomicUsize; 4] = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)];

type CreateFile =
    unsafe extern "system" fn(*mut HANDLE, u32, *const ObjectAttributes, *mut c_void, *mut i64, u32, u32, u32, u32, *mut c_void, u32) -> i32;
type OpenFile = unsafe extern "system" fn(*mut HANDLE, u32, *const ObjectAttributes, *mut c_void, u32, u32) -> i32;
type QueryAttributes = unsafe extern "system" fn(*const ObjectAttributes, *mut c_void) -> i32;

fn original<T>(index: usize) -> T {
    unsafe { std::mem::transmute_copy(&ORIGINALS[index].load(Acquire)) }
}

unsafe extern "system" fn nt_create_file(
    handle: *mut HANDLE,
    access: u32,
    attributes: *const ObjectAttributes,
    status: *mut c_void,
    size: *mut i64,
    file_attributes: u32,
    share: u32,
    disposition: u32,
    options: u32,
    extended: *mut c_void,
    extended_length: u32,
) -> i32 {
    with_name(attributes, |attributes| {
        original::<CreateFile>(CREATE)(
            handle,
            access,
            attributes,
            status,
            size,
            file_attributes,
            share,
            disposition,
            options,
            extended,
            extended_length,
        )
    })
}

unsafe extern "system" fn nt_open_file(
    handle: *mut HANDLE,
    access: u32,
    attributes: *const ObjectAttributes,
    status: *mut c_void,
    share: u32,
    options: u32,
) -> i32 {
    with_name(attributes, |attributes| original::<OpenFile>(OPEN)(handle, access, attributes, status, share, options))
}

unsafe extern "system" fn nt_query_attributes_file(attributes: *const ObjectAttributes, information: *mut c_void) -> i32 {
    with_name(attributes, |attributes| original::<QueryAttributes>(QUERY)(attributes, information))
}

unsafe extern "system" fn nt_query_full_attributes_file(attributes: *const ObjectAttributes, information: *mut c_void) -> i32 {
    with_name(attributes, |attributes| original::<QueryAttributes>(QUERY_FULL)(attributes, information))
}

/// The detours that do not stand yet are tried again; the error names those that still do not.
pub(crate) fn install() -> Result<(), String> {
    INSTANCE.store(crate::ini::instance_number(), Release);
    let detours: [(usize, &[u8], usize); 4] = [
        (CREATE, b"NtCreateFile\0", nt_create_file as *const () as usize),
        (OPEN, b"NtOpenFile\0", nt_open_file as *const () as usize),
        (QUERY, b"NtQueryAttributesFile\0", nt_query_attributes_file as *const () as usize),
        (QUERY_FULL, b"NtQueryFullAttributesFile\0", nt_query_full_attributes_file as *const () as usize),
    ];
    let refused: Vec<String> = detours
        .into_iter()
        .filter(|(index, ..)| ORIGINALS[*index].load(Acquire) == 0)
        .filter_map(|(index, name, replacement)| {
            let refusal = crate::detour::detour("ntdll.dll", name, replacement, &ORIGINALS[index]).err()?;
            Some(format!("{}: {refusal}", String::from_utf8_lossy(&name[..name.len() - 1])))
        })
        .collect();
    match refused.is_empty() {
        true => Ok(()),
        false => Err(format!("the replay name cannot detour {}", refused.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matched(bot_name: &str) -> Match {
        let text = String::new;
        let names = MatchNames {
            bot_name: bot_name.to_owned(),
            bot_race: text(),
            map: text(),
            allies_names: text(),
            allies_races: text(),
            enemies_names: text(),
            enemies_races: text(),
        };
        Match { generation: 1, replay: false, won: false, names, pattern: text() }
    }

    #[test]
    fn the_short_bot_name_is_six_bytes_not_six_characters() {
        assert_eq!(variable(&matched("Stardust"), "BOTNAME6").as_deref(), Some("Stardu"));
        assert_eq!(variable(&matched("가나다라"), "BOTNAME6").as_deref(), Some("가나"));
        assert_eq!(variable(&matched("가나다라"), "BOTNAME").as_deref(), Some("가나다라"));
    }
}
