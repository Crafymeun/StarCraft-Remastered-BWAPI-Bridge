use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::invalid;

pub(crate) const KEY_BYTES: usize = 9;
const ENTRY_BYTES: usize = 18;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Location {
    pub archive: u32,
    pub offset: u32,
    pub size: u32,
}

struct Table {
    bytes: Vec<u8>,
    first: usize,
    count: usize,
}

pub(crate) struct Index {
    tables: Vec<Table>,
}

impl Index {
    pub fn open(data_dir: &Path) -> io::Result<Index> {
        let mut newest: BTreeMap<u8, (u32, std::path::PathBuf)> = BTreeMap::new();
        for entry in std::fs::read_dir(data_dir)? {
            let path = entry?.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".idx").filter(|s| s.len() == 10) else {
                continue;
            };
            let (Ok(bucket), Ok(version)) = (u8::from_str_radix(&stem[..2], 16), u32::from_str_radix(&stem[2..], 16)) else {
                continue;
            };
            if newest.get(&bucket).is_none_or(|(v, _)| version > *v) {
                newest.insert(bucket, (version, path));
            }
        }
        let files = newest.into_values().map(|(_, path)| std::fs::read(path)).collect::<io::Result<_>>()?;
        Index::parse(files)
    }

    pub fn parse(files: Vec<Vec<u8>>) -> io::Result<Index> {
        let tables = files
            .into_iter()
            .map(|bytes| {
                let header = le32(&bytes, 0)? as usize;
                let at = header.checked_add(8 + 15).ok_or_else(|| invalid("idx header"))? & !15;
                let count = le32(&bytes, at)? as usize / ENTRY_BYTES;
                let first = at + 8;
                let end = (count * ENTRY_BYTES).checked_add(first);
                if end.is_none_or(|end| end > bytes.len()) {
                    return Err(invalid("idx entries truncated"));
                }
                Ok(Table { bytes, first, count })
            })
            .collect::<io::Result<_>>()?;
        Ok(Index { tables })
    }

    pub fn find(&self, key: &[u8]) -> Option<Location> {
        let key = key.get(..KEY_BYTES)?;
        self.tables.iter().find_map(|table| table.find(key))
    }
}

impl Table {
    fn find(&self, key: &[u8]) -> Option<Location> {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let mid = (low + high) / 2;
            let at = self.first + mid * ENTRY_BYTES;
            let entry = &self.bytes[at..at + ENTRY_BYTES];
            match entry[..KEY_BYTES].cmp(key) {
                Ordering::Less => low = mid + 1,
                Ordering::Greater => high = mid,
                Ordering::Equal => {
                    let high_byte = u32::from(entry[9]);
                    let low_word = u32::from_be_bytes([entry[10], entry[11], entry[12], entry[13]]);
                    return Some(Location {
                        archive: high_byte << 2 | low_word >> 30,
                        offset: low_word & 0x3fff_ffff,
                        size: u32::from_le_bytes([entry[14], entry[15], entry[16], entry[17]]),
                    });
                }
            }
        }
        None
    }
}

fn le32(data: &[u8], at: usize) -> io::Result<u32> {
    data.get(at..at.saturating_add(4)).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| invalid("idx header truncated"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: [u8; KEY_BYTES], archive: u32, offset: u32, size: u32) -> [u8; 18] {
        let mut out = [0u8; 18];
        out[..9].copy_from_slice(&key);
        out[9] = (archive >> 2) as u8;
        let low = (archive & 3) << 30 | offset;
        out[10..14].copy_from_slice(&low.to_be_bytes());
        out[14..].copy_from_slice(&size.to_le_bytes());
        out
    }

    fn file(entries: &[[u8; 18]]) -> Vec<u8> {
        let mut bytes = vec![0u8; 40];
        bytes[0] = 16;
        bytes[32..36].copy_from_slice(&(entries.len() as u32 * 18).to_le_bytes());
        entries.iter().for_each(|e| bytes.extend_from_slice(e));
        bytes
    }

    #[test]
    fn finds_entries_across_tables() {
        let index =
            Index::parse(vec![file(&[entry([1; 9], 0, 100, 10), entry([5; 9], 3, 0x2000_0001, 20)]), file(&[entry([3; 9], 7, 5, 30)])]).unwrap();
        let found = index.find(&[5; 16]).unwrap();
        assert_eq!(found, Location { archive: 3, offset: 0x2000_0001, size: 20 });
        assert_eq!(index.find(&[3; 9]).unwrap().archive, 7);
        assert_eq!(index.find(&[1; 9]).unwrap().offset, 100);
        assert!(index.find(&[2; 9]).is_none());
    }

    #[test]
    fn rejects_truncated_table() {
        let mut bytes = file(&[entry([1; 9], 0, 0, 0)]);
        bytes.truncate(50);
        assert!(Index::parse(vec![bytes]).is_err());
    }
}
