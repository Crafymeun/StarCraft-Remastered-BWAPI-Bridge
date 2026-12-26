//! Read once per match through the game's own archive functions: the map may live in an archive nothing else can open.

use std::path::Path;
use std::sync::Mutex;

use bwrapi_engine::tables::{source, InitialUnitRow};
use bwrapi_engine::{Engine, InitialUnitsInput, Scenario};
use bwrapi_layout::bwgame::BWGAME_MAP_FILE_NAME_BYTES;
use bwrapi_layout::{Layout, ScenarioLayout};
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};

/// Far more than a replay holds; the size is read from game memory and sizes an allocation.
const REPLAY_BYTES_MAX: usize = 1 << 28;

static CURRENT: Mutex<Option<Scenario>> = Mutex::new(None);

pub(crate) fn current() -> Option<Scenario> {
    *crate::lock(&CURRENT)
}

static INITIAL_UNITS: Mutex<Option<InitialUnitsInput>> = Mutex::new(None);

pub(crate) fn initial_units() -> Option<InitialUnitsInput> {
    crate::lock(&INITIAL_UNITS).clone()
}

/// The units of the match's first frame, kept for the match: a module attached later takes its static units and their
/// initial values from them, as BWAPI.dll fixes them at that frame. At most the game's unit pool.
pub(crate) fn read_units_for_match(engine: &Mutex<Engine>, serial: u32) {
    let mut engine = crate::lock(engine);
    engine.set_match_serial(Some(serial));
    let units = crate::events::acquire_with(&mut engine, source::UNITS).ok().map(|frame| {
        let units = &frame.units;
        let rows: Vec<InitialUnitRow> = (0..units.id.len())
            .map(|row| InitialUnitRow {
                unit: units.id[row],
                unit_type: units.unit_type[row],
                owner: units.owner[row],
                x: units.x[row],
                y: units.y[row],
                hit_points: units.hit_points[row],
                resources: units.resources[row],
            })
            .collect();
        InitialUnitsInput(rows.into())
    });
    *crate::lock(&INITIAL_UNITS) = units;
}

pub(crate) fn read_for_match(memory: &InProcessMemory, layout: &Layout) {
    let scenario =
        read(memory, layout, &layout.scenario).map(|scenario| Scenario { map_sha1: map_file_sha1(memory, layout).unwrap_or([0; 40]), ..scenario });
    *crate::lock(&CURRENT) = scenario;
}

fn map_file_sha1(memory: &InProcessMemory, layout: &Layout) -> Option<[u8; 40]> {
    let root = (memory.module_word(layout.menu_root.pointer, layout.pointer_bytes).ok()? as u64 ^ layout.menu_root.xor_key) as usize;
    let mut path = [0; BWGAME_MAP_FILE_NAME_BYTES];
    memory.read_into(root.checked_add(layout.bwgame.map_file_name_offset)?, &mut path).ok()?;
    let file = crate::automenu::map_file(Path::new(&*bwrapi_engine::decode::text::decode(&path)))?;
    Some(sha1_hex(&std::fs::read(file).ok()?))
}

fn read(memory: &InProcessMemory, layout: &Layout, scenario: &ScenarioLayout) -> Option<Scenario> {
    if memory.module_u32(scenario.is_replay).ok()? != 0 {
        let size = memory.module_u32(scenario.replay_size).ok()? as usize;
        let mut bytes = vec![0; (size <= REPLAY_BYTES_MAX).then_some(size)?];
        memory.read_into(memory.module_word(scenario.replay_data, layout.pointer_bytes).ok()?, &mut bytes).ok()?;
        return Some(parse(&bytes));
    }
    let archive = map_archive(memory, layout).filter(|archive| *archive != 0)?;
    read_file(memory, layout, archive, b"staredit\\scenario.chk", parse)
}

fn map_archive(memory: &InProcessMemory, layout: &Layout) -> Option<usize> {
    memory.module_word(layout.scenario.map_archive, layout.pointer_bytes).ok()
}

/// The running map's archive first, then the game's own.
pub(crate) fn archive_file(memory: &InProcessMemory, layout: &Layout, name: &[u8]) -> Option<Vec<u8>> {
    let map = map_archive(memory, layout).unwrap_or(0);
    [map, 0].into_iter().find_map(|archive| read_file(memory, layout, archive, name, <[u8]>::to_vec))
}

fn read_file<T>(memory: &InProcessMemory, layout: &Layout, archive: usize, name: &[u8], use_file: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let scenario = &layout.scenario;
    let module = memory.main_module();
    let read = unsafe { scenario.read_whole_file.at(module.base_address) };
    let free = unsafe { scenario.free.at(module.base_address) };
    let name: Vec<u8> = name.iter().copied().chain(Some(0)).collect();
    let (mut data, mut size) = (std::ptr::null_mut(), 0);
    if unsafe { read(archive, name.as_ptr(), &mut data, &mut size, 0, 0, 0) } == 0 || data.is_null() {
        return None;
    }
    let result = use_file(unsafe { std::slice::from_raw_parts(data, size as usize) });
    unsafe { free(data, 0, 0, 0) };
    Some(result)
}

/// A chunk's size is signed: a negative one makes the next chunk one earlier in the file. A walk longer than the file
/// has come back to a chunk it read and would never end.
fn parse(file: &[u8]) -> Scenario {
    let (mut sides, mut owners) = ([0; 12], [0; 12]);
    let mut at = 0usize;
    for _ in 0..file.len() {
        let Some(header) = file.get(at..at.saturating_add(8)) else {
            break;
        };
        let size = i32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let body = at + 8;
        if size == 12 {
            if let Some(bytes) = file.get(body..body + 12) {
                match &header[..4] {
                    b"SIDE" => sides.copy_from_slice(bytes),
                    b"OWNR" => owners.copy_from_slice(bytes),
                    _ => {}
                }
            }
        }
        let Some(next) = body.checked_add_signed(size as isize) else {
            break;
        };
        at = next;
    }
    Scenario { sides, owners, sha1: sha1_hex(file), map_sha1: [0; 40] }
}

fn sha1_hex(message: &[u8]) -> [u8; 40] {
    let mut state: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let mut last = [0; 128];
    let tail = message.chunks_exact(64).remainder();
    last[..tail.len()].copy_from_slice(tail);
    last[tail.len()] = 0x80;
    let last_blocks = if tail.len() < 56 { 64 } else { 128 };
    last[last_blocks - 8..last_blocks].copy_from_slice(&(message.len() as u64 * 8).to_be_bytes());
    for block in message.chunks_exact(64).chain(last[..last_blocks].chunks_exact(64)) {
        let mut schedule = [0u32; 80];
        for (word, bytes) in schedule.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for index in 16..80 {
            schedule[index] = (schedule[index - 3] ^ schedule[index - 8] ^ schedule[index - 14] ^ schedule[index - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (index, word) in schedule.iter().enumerate() {
            let (mix, constant) = match index {
                0..=19 => ((b & c) | (!b & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a.rotate_left(5).wrapping_add(mix).wrapping_add(e).wrapping_add(constant).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (value, add) in state.iter_mut().zip([a, b, c, d, e]) {
            *value = value.wrapping_add(add);
        }
    }
    let mut hex = [0; 40];
    let digits = b"0123456789abcdef";
    for (index, byte) in state.iter().flat_map(|word| word.to_be_bytes()).enumerate() {
        hex[index * 2] = digits[usize::from(byte >> 4)];
        hex[index * 2 + 1] = digits[usize::from(byte & 15)];
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_of_known_messages() {
        assert_eq!(&sha1_hex(b"abc"), b"a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(&sha1_hex(b""), b"da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(&sha1_hex(long), b"84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn the_last_chunks_of_the_right_size_count_and_missing_ones_read_as_zeros() {
        let mut file = Vec::new();
        file.extend_from_slice(b"VER \x02\0\0\0\xcd\0");
        file.extend_from_slice(b"SIDE\x0c\0\0\0");
        file.extend_from_slice(&[4; 12]);
        file.extend_from_slice(b"SIDE\x02\0\0\0xx");
        file.extend_from_slice(b"SIDE\x0c\0\0\0");
        file.extend_from_slice(&[5; 12]);
        let scenario = parse(&file);
        assert_eq!(scenario.sides, [5; 12]);
        assert_eq!(scenario.owners, [0; 12]);
        file.extend_from_slice(b"OWNR\x0c\0\0\0");
        file.extend_from_slice(&[6; 12]);
        assert_eq!(parse(&file).owners, [6; 12]);
    }

    #[test]
    fn a_negative_size_reads_an_earlier_chunk_and_a_walk_that_comes_back_ends() {
        let mut file = Vec::new();
        file.extend_from_slice(b"JUMP\x1c\0\0\0");
        file.extend_from_slice(b"OWNR\x0c\0\0\0");
        file.extend_from_slice(&[8; 12]);
        file.extend_from_slice(b"END \xff\xff\xff\x7f");
        file.extend_from_slice(b"SIDE\x0c\0\0\0");
        file.extend_from_slice(&[7; 12]);
        file.extend_from_slice(b"BACK\xc8\xff\xff\xff");
        let scenario = parse(&file);
        assert_eq!((scenario.sides, scenario.owners), ([7; 12], [8; 12]));

        let mut looped = Vec::new();
        looped.extend_from_slice(b"SIDE\x0c\0\0\0");
        looped.extend_from_slice(&[7; 12]);
        looped.extend_from_slice(b"JUNK\xf8\xff\xff\xff");
        looped.extend_from_slice(b"OWNR\x0c\0\0\0");
        looped.extend_from_slice(&[8; 12]);
        let scenario = parse(&looped);
        assert_eq!((scenario.sides, scenario.owners), ([7; 12], [0; 12]));
        assert_eq!(parse(b"SIDE\x00\x00\x00\x80").sides, [0; 12]);
    }
}
