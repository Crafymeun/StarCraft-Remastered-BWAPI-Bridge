use std::io;

use crate::{inflate, invalid};

const UNKNOWN_LENGTH: usize = usize::MAX / 2;
/// Deflate expands a stream 1032 times at most; the limit holds a chunk that does not state its length to that.
const MAX_INFLATE_RATIO: usize = 1032;

struct Chunk {
    start: usize,
    size: usize,
    output: usize,
    length: usize,
}

pub struct Blte {
    data: Vec<u8>,
    chunks: Vec<Chunk>,
}

impl Blte {
    pub fn parse(data: Vec<u8>) -> io::Result<Blte> {
        if data.get(..4) != Some(b"BLTE") {
            return Err(invalid("blte magic"));
        }
        let header_size = be32(&data, 4)? as usize;
        let mut chunks = Vec::new();
        if header_size == 0 {
            chunks.push(Chunk { start: 8, size: data.len().saturating_sub(8), output: 0, length: UNKNOWN_LENGTH });
        } else {
            let count = (be32(&data, 8)? & 0x00ff_ffff) as usize;
            let table_end = count
                .checked_mul(24)
                .and_then(|bytes| bytes.checked_add(12))
                .filter(|end| *end <= data.len())
                .ok_or_else(|| invalid("blte header truncated"))?;
            if header_size < table_end {
                return Err(invalid("blte header size"));
            }
            let (mut start, mut output) = (header_size, 0usize);
            for i in 0..count {
                let entry = 12 + i * 24;
                let size = be32(&data, entry)? as usize;
                let length = be32(&data, entry + 4)? as usize;
                chunks.push(Chunk { start, size, output, length });
                start = start.checked_add(size).ok_or_else(|| invalid("blte chunk size"))?;
                output = output.checked_add(length).ok_or_else(|| invalid("blte chunk length"))?;
            }
            if start > data.len() {
                return Err(invalid("blte chunks truncated"));
            }
        }
        Ok(Blte { data, chunks })
    }

    pub fn decode(&self) -> io::Result<Vec<u8>> {
        let claimed = self.chunks.iter().fold(0usize, |sum, c| sum.saturating_add(c.length));
        let mut out = Vec::with_capacity(claimed.min(self.data.len()));
        for chunk in &self.chunks {
            self.decode_chunk(chunk, &mut out)?;
        }
        Ok(out)
    }

    pub fn read(&self, offset: usize, length: usize) -> io::Result<Vec<u8>> {
        let end = offset.saturating_add(length);
        let mut out = Vec::with_capacity(length.min(self.data.len()));
        let mut decoded = Vec::new();
        for chunk in &self.chunks {
            if chunk.output >= end {
                break;
            }
            if chunk.output.saturating_add(chunk.length) <= offset {
                continue;
            }
            decoded.clear();
            self.decode_chunk(chunk, &mut decoded)?;
            let from = offset.saturating_sub(chunk.output).min(decoded.len());
            let to = (end - chunk.output).min(decoded.len());
            out.extend_from_slice(&decoded[from..to]);
        }
        Ok(out)
    }

    fn decode_chunk(&self, chunk: &Chunk, out: &mut Vec<u8>) -> io::Result<()> {
        let start = out.len();
        let bytes = &self.data[chunk.start..chunk.start + chunk.size];
        let limit = match chunk.length {
            UNKNOWN_LENGTH => bytes.len().saturating_mul(MAX_INFLATE_RATIO),
            length => length,
        };
        match bytes {
            [b'N', body @ ..] => out.extend_from_slice(body),
            [b'Z', body @ ..] => inflate::zlib(body, out, limit)?,
            [mode, ..] => return Err(invalid(&format!("blte chunk mode {mode:#04x}"))),
            [] => return Err(invalid("blte chunk is empty")),
        }
        if chunk.length != UNKNOWN_LENGTH && out.len() - start != chunk.length {
            return Err(invalid("blte chunk length"));
        }
        Ok(())
    }
}

fn be32(data: &[u8], at: usize) -> io::Result<u32> {
    data.get(at..at.saturating_add(4)).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| invalid("blte header truncated"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ZLIB_HELLO: &[u8] = &[0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68, 0x03, 0x08, 0xb1];

    pub(crate) fn single_chunk(mode: u8, body: &[u8]) -> Vec<u8> {
        let mut blob = b"BLTE\0\0\0\0".to_vec();
        blob.push(mode);
        blob.extend_from_slice(body);
        blob
    }

    pub(crate) fn multi_chunk(chunks: &[(u8, &[u8], u32)]) -> Vec<u8> {
        let header_size = 12 + chunks.len() as u32 * 24;
        let mut blob = b"BLTE".to_vec();
        blob.extend_from_slice(&header_size.to_be_bytes());
        blob.extend_from_slice(&[0x0f, 0, 0, chunks.len() as u8]);
        for (_, body, length) in chunks {
            blob.extend_from_slice(&(body.len() as u32 + 1).to_be_bytes());
            blob.extend_from_slice(&length.to_be_bytes());
            blob.extend_from_slice(&[0; 16]);
        }
        for (mode, body, _) in chunks {
            blob.push(*mode);
            blob.extend_from_slice(body);
        }
        blob
    }

    #[test]
    fn single_chunk_plain() {
        let blte = Blte::parse(single_chunk(b'N', b"plain")).unwrap();
        assert_eq!(blte.decode().unwrap(), b"plain");
    }

    #[test]
    fn single_chunk_compressed() {
        let blte = Blte::parse(single_chunk(b'Z', ZLIB_HELLO)).unwrap();
        assert_eq!(blte.decode().unwrap(), b"hello hello hello hello");
        assert_eq!(blte.read(6, 5).unwrap(), b"hello");
    }

    #[test]
    fn multi_chunk_decode_and_range() {
        let blob = multi_chunk(&[(b'N', b"abcd", 4), (b'Z', ZLIB_HELLO, 23), (b'N', b"xyz", 3)]);
        let blte = Blte::parse(blob).unwrap();
        assert_eq!(blte.decode().unwrap(), b"abcdhello hello hello helloxyz");
        assert_eq!(blte.read(2, 4).unwrap(), b"cdhe");
        assert_eq!(blte.read(24, 100).unwrap(), b"lloxyz");
        assert_eq!(blte.read(100, 4).unwrap(), b"");
    }

    #[test]
    fn rejects_bad_magic_mode_and_length() {
        assert!(Blte::parse(b"XXXX\0\0\0\0Nx".to_vec()).is_err());
        let blte = Blte::parse(single_chunk(b'E', b"x")).unwrap();
        assert!(blte.decode().is_err());
        let blob = multi_chunk(&[(b'N', b"abcd", 5)]);
        assert!(Blte::parse(blob).unwrap().decode().is_err());
    }

    #[test]
    fn claimed_sizes_beyond_the_data_fail() {
        let huge = u32::MAX;
        let blob = multi_chunk(&[(b'N', b"abcd", huge), (b'N', b"efgh", huge)]);
        assert!(Blte::parse(blob).and_then(|blte| blte.decode()).is_err());
        let blob = multi_chunk(&[(b'N', b"abcd", huge)]);
        let blte = Blte::parse(blob).unwrap();
        assert!(blte.decode().is_err());
        assert!(blte.read(0, usize::MAX).is_err());

        let mut blob = b"BLTE".to_vec();
        blob.extend_from_slice(&12u32.to_be_bytes());
        blob.extend_from_slice(&[0x0f, 0xff, 0xff, 0xff]);
        assert!(Blte::parse(blob).is_err());

        let mut blob = multi_chunk(&[(b'N', b"abcd", 4)]);
        blob[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(Blte::parse(blob).is_err());
    }

    #[test]
    fn inflate_stops_at_the_chunk_length() {
        let blte = Blte::parse(multi_chunk(&[(b'Z', ZLIB_HELLO, 5)])).unwrap();
        assert!(blte.decode().is_err());
    }
}
