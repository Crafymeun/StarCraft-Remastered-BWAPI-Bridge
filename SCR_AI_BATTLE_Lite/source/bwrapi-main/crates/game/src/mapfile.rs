use std::io::{Read, Seek, SeekFrom};
use std::sync::OnceLock;
use std::{fs::File, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FileKind {
    #[default]
    Map,
    Replay,
}

const SCENARIO: &str = "staredit\\scenario.chk";
const ARCHIVE_ALIGN: u64 = 512;
const HEADER_BYTES: usize = 32;
const MAX_HASH_ENTRIES: usize = 1 << 20;
const EMPTY_BLOCK: u32 = 0xffff_ffff;
const DELETED_BLOCK: u32 = 0xffff_fffe;
const REPLAY_MAGICS: [&[u8; 4]; 2] = [b"reRS", b"seRS"];

const HASH_TABLE_OFFSET: usize = 0;
const HASH_NAME_A: usize = 1;
const HASH_NAME_B: usize = 2;
const HASH_FILE_KEY: usize = 3;
const HASH_ENCRYPT: usize = 4;

pub(crate) fn kind(path: &Path) -> Option<FileKind> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    kind_of(&mut file, length)
}

fn kind_of<R: Read + Seek>(reader: &mut R, length: u64) -> Option<FileKind> {
    let mut head = [0u8; 16];
    if read_at(reader, 0, &mut head) && REPLAY_MAGICS.iter().any(|magic| head[12..16] == magic[..]) {
        return Some(FileKind::Replay);
    }
    holds_scenario(reader, length).then_some(FileKind::Map)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_at<R: Read + Seek>(reader: &mut R, at: u64, bytes: &mut [u8]) -> bool {
    reader.seek(SeekFrom::Start(at)).is_ok() && reader.read_exact(bytes).is_ok()
}

fn holds_scenario<R: Read + Seek>(reader: &mut R, length: u64) -> bool {
    let mut start = 0;
    while start + HEADER_BYTES as u64 <= length {
        let mut header = [0u8; HEADER_BYTES];
        if !read_at(reader, start, &mut header) {
            return false;
        }
        match &header[..4] {
            b"MPQ\x1a" => return archive_holds_scenario(reader, start, &header),
            b"MPQ\x1b" => {
                let archive = start + u64::from(word(&header, 8));
                let mut real = [0u8; HEADER_BYTES];
                return read_at(reader, archive, &mut real) && &real[..4] == b"MPQ\x1a" && archive_holds_scenario(reader, archive, &real);
            }
            _ => start += ARCHIVE_ALIGN,
        }
    }
    false
}

fn archive_holds_scenario<R: Read + Seek>(reader: &mut R, start: u64, header: &[u8; HEADER_BYTES]) -> bool {
    let offset = u64::from(word(header, 16));
    let entries = word(header, 24) as usize;
    if entries == 0 || entries > MAX_HASH_ENTRIES || !entries.is_power_of_two() {
        return false;
    }
    let mut raw = vec![0u8; entries * 16];
    if !read_at(reader, start + offset, &mut raw) {
        return false;
    }
    let mut table: Vec<u32> = raw.chunks_exact(4).map(|chunk| word(chunk, 0)).collect();
    decrypt(&mut table, hash("(hash table)", HASH_FILE_KEY));
    let (name_a, name_b) = (hash(SCENARIO, HASH_NAME_A), hash(SCENARIO, HASH_NAME_B));
    let mask = entries - 1;
    let mut index = hash(SCENARIO, HASH_TABLE_OFFSET) as usize & mask;
    for _ in 0..entries {
        let entry = &table[index * 4..index * 4 + 4];
        if entry[3] == EMPTY_BLOCK {
            return false;
        }
        if entry[0] == name_a && entry[1] == name_b && entry[3] != DELETED_BLOCK {
            return true;
        }
        index = (index + 1) & mask;
    }
    false
}

fn crypt_table() -> &'static [u32; 0x500] {
    static TABLE: OnceLock<[u32; 0x500]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 0x500];
        let mut seed: u32 = 0x0010_0001;
        for first in 0..0x100 {
            let mut at = first;
            for _ in 0..5 {
                seed = (seed * 125 + 3) % 0x002a_aaab;
                let high = (seed & 0xffff) << 16;
                seed = (seed * 125 + 3) % 0x002a_aaab;
                table[at] = high | (seed & 0xffff);
                at += 0x100;
            }
        }
        table
    })
}

fn hash(text: &str, kind: usize) -> u32 {
    let table = crypt_table();
    let (mut first, mut second) = (0x7fed_7fed_u32, 0xeeee_eeee_u32);
    for byte in text.bytes() {
        let upper = u32::from(byte.to_ascii_uppercase());
        first = table[kind * 0x100 + upper as usize] ^ first.wrapping_add(second);
        second = upper.wrapping_add(first).wrapping_add(second).wrapping_add(second << 5).wrapping_add(3);
    }
    first
}

fn decrypt(words: &mut [u32], mut key: u32) {
    let table = crypt_table();
    let mut seed = 0xeeee_eeee_u32;
    for word in words {
        seed = seed.wrapping_add(table[HASH_ENCRYPT * 0x100 + (key & 0xff) as usize]);
        let plain = *word ^ key.wrapping_add(seed);
        *word = plain;
        key = ((!key << 0x15).wrapping_add(0x1111_1111)) | (key >> 0x0b);
        seed = plain.wrapping_add(seed).wrapping_add(seed << 5).wrapping_add(3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn encrypt(words: &mut [u32], mut key: u32) {
        let table = crypt_table();
        let mut seed = 0xeeee_eeee_u32;
        for word in words {
            seed = seed.wrapping_add(table[HASH_ENCRYPT * 0x100 + (key & 0xff) as usize]);
            let plain = *word;
            *word = plain ^ key.wrapping_add(seed);
            key = ((!key << 0x15).wrapping_add(0x1111_1111)) | (key >> 0x0b);
            seed = plain.wrapping_add(seed).wrapping_add(seed << 5).wrapping_add(3);
        }
    }

    fn archive_with(name: &str, padding: usize) -> Vec<u8> {
        let entries = 4usize;
        let mut table = vec![EMPTY_BLOCK; entries * 4];
        let slot = hash(name, HASH_TABLE_OFFSET) as usize & (entries - 1);
        table[slot * 4..slot * 4 + 4].copy_from_slice(&[hash(name, HASH_NAME_A), hash(name, HASH_NAME_B), 0, 0]);
        encrypt(&mut table, hash("(hash table)", HASH_FILE_KEY));
        let mut bytes = vec![0u8; padding];
        let mut header = [0u8; HEADER_BYTES];
        header[..4].copy_from_slice(b"MPQ\x1a");
        header[4..8].copy_from_slice(&32u32.to_le_bytes());
        header[16..20].copy_from_slice(&32u32.to_le_bytes());
        header[24..28].copy_from_slice(&(entries as u32).to_le_bytes());
        bytes.extend_from_slice(&header);
        bytes.extend(table.iter().flat_map(|word| word.to_le_bytes()));
        bytes
    }

    fn kind_of_bytes(bytes: Vec<u8>) -> Option<FileKind> {
        let length = bytes.len() as u64;
        kind_of(&mut Cursor::new(bytes), length)
    }

    #[test]
    fn the_table_keys_are_the_archive_formats() {
        assert_eq!(hash("(hash table)", HASH_FILE_KEY), 0xc3af_3770);
        assert_eq!(hash("(block table)", HASH_FILE_KEY), 0xec83_b3a3);
    }

    #[test]
    fn an_archive_with_the_scenario_is_a_map_wherever_it_starts() {
        assert_eq!(kind_of_bytes(archive_with(SCENARIO, 0)), Some(FileKind::Map));
        assert_eq!(kind_of_bytes(archive_with(SCENARIO, 1024)), Some(FileKind::Map));
        assert_eq!(kind_of_bytes(archive_with("staredit\\other.chk", 0)), None);
    }

    #[test]
    fn a_replay_is_told_by_its_magic() {
        let mut replay = vec![0u8; 64];
        replay[12..16].copy_from_slice(b"seRS");
        assert_eq!(kind_of_bytes(replay.clone()), Some(FileKind::Replay));
        replay[12..16].copy_from_slice(b"reRS");
        assert_eq!(kind_of_bytes(replay), Some(FileKind::Replay));
        assert_eq!(kind_of_bytes(vec![7u8; 64]), None);
    }
}
