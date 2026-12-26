use std::io;

use crate::blte::Blte;
use crate::invalid;

const HEADER_BYTES: usize = 22;
const PAGE_MD5_BYTES: usize = 16;

pub(crate) struct Encoding {
    blte: Blte,
    content_key_bytes: usize,
    encoded_key_bytes: usize,
    page_bytes: usize,
    page_count: usize,
    page_index: Vec<u8>,
    pages_offset: usize,
}

impl Encoding {
    pub fn open(blte: Blte) -> io::Result<Encoding> {
        let header = blte.read(0, HEADER_BYTES)?;
        if header.len() < HEADER_BYTES || &header[..2] != b"EN" {
            return Err(invalid("encoding header"));
        }
        let content_key_bytes = usize::from(header[3]);
        let encoded_key_bytes = usize::from(header[4]);
        let page_bytes = usize::from(u16::from_be_bytes([header[5], header[6]])) * 1024;
        let page_count = u32::from_be_bytes([header[9], header[10], header[11], header[12]]) as usize;
        let spec_bytes = u32::from_be_bytes([header[18], header[19], header[20], header[21]]) as usize;
        let index_offset = HEADER_BYTES.checked_add(spec_bytes).ok_or_else(|| invalid("encoding spec size"))?;
        let index_bytes = page_count.checked_mul(content_key_bytes + PAGE_MD5_BYTES).ok_or_else(|| invalid("encoding page index"))?;
        let pages_offset = index_offset.checked_add(index_bytes).ok_or_else(|| invalid("encoding page index"))?;
        let page_index = blte.read(index_offset, index_bytes)?;
        if page_index.len() != index_bytes || page_bytes == 0 {
            return Err(invalid("encoding page index"));
        }
        Ok(Encoding { blte, content_key_bytes, encoded_key_bytes, page_bytes, page_count, page_index, pages_offset })
    }

    pub fn find(&self, content_key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let stride = self.content_key_bytes + PAGE_MD5_BYTES;
        let first_key = |page: usize| &self.page_index[page * stride..][..self.content_key_bytes];
        let (mut low, mut high) = (0, self.page_count);
        while low < high {
            let mid = (low + high) / 2;
            if first_key(mid) <= content_key {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let Some(page) = low.checked_sub(1) else {
            return Ok(None);
        };
        let at = page
            .checked_mul(self.page_bytes)
            .and_then(|bytes| bytes.checked_add(self.pages_offset))
            .ok_or_else(|| invalid("encoding page offset"))?;
        let bytes = self.blte.read(at, self.page_bytes)?;
        let (ckl, ekl) = (self.content_key_bytes, self.encoded_key_bytes);
        let mut at = 0;
        while at + 6 + ckl + ekl <= bytes.len() && bytes[at] != 0 {
            let key = &bytes[at + 6..at + 6 + ckl];
            if key == content_key {
                return Ok(Some(bytes[at + 6 + ckl..at + 6 + ckl + ekl].to_vec()));
            }
            at += 6 + ckl + ekl * usize::from(bytes[at]);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blte::tests::{multi_chunk, single_chunk};

    fn page(entries: &[([u8; 16], Vec<[u8; 16]>)], page_bytes: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (ckey, ekeys) in entries {
            bytes.push(ekeys.len() as u8);
            bytes.extend_from_slice(&[0, 0, 0, 0, 1]);
            bytes.extend_from_slice(ckey);
            ekeys.iter().for_each(|e| bytes.extend_from_slice(e));
        }
        bytes.resize(page_bytes, 0);
        bytes
    }

    fn table() -> Vec<u8> {
        let first = vec![([1; 16], vec![[0x11; 16]]), ([2; 16], vec![[0x22; 16], [0x23; 16]])];
        let second = vec![([9; 16], vec![[0x99; 16]])];
        let mut bytes = b"EN\x01\x10\x10\x00\x01\x00\x01".to_vec();
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&[0; 5]);
        bytes.extend_from_slice(&3u32.to_be_bytes());
        bytes.extend_from_slice(b"abc");
        for ckey in [[1u8; 16], [9u8; 16]] {
            bytes.extend_from_slice(&ckey);
            bytes.extend_from_slice(&[0; 16]);
        }
        bytes.extend_from_slice(&page(&first, 1024));
        bytes.extend_from_slice(&page(&second, 1024));
        bytes
    }

    #[test]
    fn finds_keys_by_page_index() {
        let encoding = Encoding::open(Blte::parse(single_chunk(b'N', &table())).unwrap()).unwrap();
        assert_eq!(encoding.find(&[1; 16]).unwrap().unwrap(), [0x11; 16]);
        assert_eq!(encoding.find(&[2; 16]).unwrap().unwrap(), [0x22; 16]);
        assert_eq!(encoding.find(&[9; 16]).unwrap().unwrap(), [0x99; 16]);
        assert!(encoding.find(&[3; 16]).unwrap().is_none());
        assert!(encoding.find(&[0; 16]).unwrap().is_none());
        assert!(encoding.find(&[10; 16]).unwrap().is_none());
    }

    #[test]
    fn reads_pages_across_blte_chunks() {
        let bytes = table();
        let (head, tail) = bytes.split_at(100);
        let blob = multi_chunk(&[(b'N', head, head.len() as u32), (b'N', tail, tail.len() as u32)]);
        let encoding = Encoding::open(Blte::parse(blob).unwrap()).unwrap();
        assert_eq!(encoding.find(&[9; 16]).unwrap().unwrap(), [0x99; 16]);
    }
}
