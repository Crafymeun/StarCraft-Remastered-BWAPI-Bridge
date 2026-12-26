use std::io;

use crate::invalid;

const LENGTH_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCE_BASE: [u16; 30] =
    [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DISTANCE_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const CODE_LENGTH_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// The header check bits and the Adler-32 are not verified: a stream that decodes to the length its chunk states is taken as intact.
pub fn zlib(data: &[u8], out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    match data {
        [cmf, flg, rest @ ..] if cmf & 0x0f == 8 && flg & 0x20 == 0 => inflate(rest, out, limit),
        _ => Err(invalid("zlib header")),
    }
}

pub fn inflate(data: &[u8], out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    let start = out.len();
    let limit = Limit { start, end: start.saturating_add(limit) };
    let mut bits = Bits { data, pos: 0, buffer: 0, count: 0 };
    loop {
        let last = bits.take(1)?;
        match bits.take(2)? {
            0 => stored(&mut bits, out, &limit)?,
            1 => {
                let (literals, distances) = fixed_tables();
                block(&mut bits, out, &limit, &literals, &distances)?;
            }
            2 => {
                let (literals, distances) = dynamic_tables(&mut bits)?;
                block(&mut bits, out, &limit, &literals, &distances)?;
            }
            _ => return Err(invalid("deflate block type")),
        }
        if last == 1 {
            return Ok(());
        }
    }
}

struct Limit {
    start: usize,
    end: usize,
}

impl Limit {
    fn allow(&self, out: &[u8], more: usize) -> io::Result<()> {
        match out.len().checked_add(more) {
            Some(total) if total <= self.end => Ok(()),
            _ => Err(invalid("inflate output exceeds length")),
        }
    }
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buffer: u64,
    count: u32,
}

impl Bits<'_> {
    fn peek(&mut self, n: u32) -> u32 {
        if self.count < 32 {
            while self.count <= 56 && self.pos < self.data.len() {
                self.buffer |= u64::from(self.data[self.pos]) << self.count;
                self.pos += 1;
                self.count += 8;
            }
        }
        (self.buffer & ((1 << n) - 1)) as u32
    }

    fn consume(&mut self, n: u32) -> io::Result<()> {
        if n > self.count {
            return Err(invalid("deflate stream truncated"));
        }
        self.buffer >>= n;
        self.count -= n;
        Ok(())
    }

    fn take(&mut self, n: u32) -> io::Result<u32> {
        let value = self.peek(n);
        self.consume(n)?;
        Ok(value)
    }
}

fn stored(bits: &mut Bits, out: &mut Vec<u8>, limit: &Limit) -> io::Result<()> {
    bits.consume(bits.count % 8)?;
    let length = bits.take(16)?;
    if bits.take(16)? != !length & 0xffff {
        return Err(invalid("stored block length"));
    }
    let mut remaining = length as usize;
    limit.allow(out, remaining)?;
    while remaining > 0 && bits.count >= 8 {
        out.push(bits.take(8)? as u8);
        remaining -= 1;
    }
    let rest = bits.data.get(bits.pos..bits.pos + remaining).ok_or_else(|| invalid("stored block truncated"))?;
    out.extend_from_slice(rest);
    bits.pos += remaining;
    Ok(())
}

struct Huffman {
    table: Vec<u16>,
    bits: u32,
}

impl Huffman {
    fn new(lengths: &[u8]) -> io::Result<Huffman> {
        let mut counts = [0u16; 16];
        for &length in lengths {
            counts[usize::from(length)] += 1;
        }
        counts[0] = 0;
        let max = (1..16).rev().find(|&l| counts[l] > 0).unwrap_or(1) as u32;
        let mut next = [0u32; 17];
        let mut left = 1i32;
        for length in 1..16 {
            left = (left << 1) - i32::from(counts[length]);
            if left < 0 {
                return Err(invalid("huffman code oversubscribed"));
            }
            next[length + 1] = (next[length] + u32::from(counts[length])) << 1;
        }
        let mut table = vec![0u16; 1 << max];
        for (symbol, &length) in lengths.iter().enumerate() {
            if length == 0 {
                continue;
            }
            let length = u32::from(length);
            let code = next[length as usize];
            next[length as usize] += 1;
            let reversed = (code as u16).reverse_bits() >> (16 - length);
            let entry = (symbol as u16) << 4 | length as u16;
            for slot in (usize::from(reversed)..table.len()).step_by(1 << length) {
                table[slot] = entry;
            }
        }
        Ok(Huffman { table, bits: max })
    }

    fn decode(&self, bits: &mut Bits) -> io::Result<usize> {
        let entry = self.table[bits.peek(self.bits) as usize];
        if entry & 15 == 0 {
            return Err(invalid("huffman code"));
        }
        bits.consume(u32::from(entry & 15))?;
        Ok(usize::from(entry >> 4))
    }
}

fn fixed_tables() -> (Huffman, Huffman) {
    let mut lengths = [8u8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    let complete = "the fixed deflate code lengths form complete codes";
    (Huffman::new(&lengths).expect(complete), Huffman::new(&[5; 30]).expect(complete))
}

fn dynamic_tables(bits: &mut Bits) -> io::Result<(Huffman, Huffman)> {
    let literal_count = bits.take(5)? as usize + 257;
    let distance_count = bits.take(5)? as usize + 1;
    let code_length_count = bits.take(4)? as usize + 4;
    if literal_count > 286 || distance_count > 30 {
        return Err(invalid("dynamic block table sizes"));
    }
    let mut code_lengths = [0u8; 19];
    for &slot in &CODE_LENGTH_ORDER[..code_length_count] {
        code_lengths[slot] = bits.take(3)? as u8;
    }
    let code_length_code = Huffman::new(&code_lengths)?;
    let mut lengths = vec![0u8; literal_count + distance_count];
    let mut filled = 0;
    while filled < lengths.len() {
        let symbol = code_length_code.decode(bits)?;
        let (value, repeat) = match symbol {
            0..=15 => (symbol as u8, 1),
            16 => {
                let previous = filled.checked_sub(1).ok_or_else(|| invalid("repeat without previous length"))?;
                (lengths[previous], 3 + bits.take(2)? as usize)
            }
            17 => (0, 3 + bits.take(3)? as usize),
            _ => (0, 11 + bits.take(7)? as usize),
        };
        let end = filled + repeat;
        if end > lengths.len() {
            return Err(invalid("code lengths overrun"));
        }
        lengths[filled..end].fill(value);
        filled = end;
    }
    let (literals, distances) = lengths.split_at(literal_count);
    Ok((Huffman::new(literals)?, Huffman::new(distances)?))
}

fn block(bits: &mut Bits, out: &mut Vec<u8>, limit: &Limit, literals: &Huffman, distances: &Huffman) -> io::Result<()> {
    loop {
        let symbol = literals.decode(bits)?;
        if symbol < 256 {
            limit.allow(out, 1)?;
            out.push(symbol as u8);
            continue;
        }
        if symbol == 256 {
            return Ok(());
        }
        let index = symbol - 257;
        if index >= LENGTH_BASE.len() {
            return Err(invalid("length symbol"));
        }
        let length = usize::from(LENGTH_BASE[index]) + bits.take(u32::from(LENGTH_EXTRA[index]))? as usize;
        let index = distances.decode(bits)?;
        if index >= DISTANCE_BASE.len() {
            return Err(invalid("distance symbol"));
        }
        let distance = usize::from(DISTANCE_BASE[index]) + bits.take(u32::from(DISTANCE_EXTRA[index]))? as usize;
        if distance > out.len() - limit.start {
            return Err(invalid("distance beyond output"));
        }
        limit.allow(out, length)?;
        let from = out.len() - distance;
        if distance >= length {
            out.extend_from_within(from..from + length);
        } else {
            for i in 0..length {
                out.push(out[from + i]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORED: &[u8] = &[0x01, 0x0c, 0x00, 0xf3, 0xff, 0x73, 0x74, 0x6f, 0x72, 0x65, 0x64, 0x20, 0x62, 0x6c, 0x6f, 0x63, 0x6b];
    const FIXED: &[u8] = &[0x4b, 0x4c, 0x4a, 0x4e, 0x84, 0x21, 0x85, 0x8c, 0xd4, 0x9c, 0x9c, 0x7c, 0x08, 0x09, 0x00];
    const DYNAMIC: &[u8] = &[
        0xed, 0xcc, 0x31, 0x0e, 0xc0, 0x30, 0x08, 0x04, 0xc1, 0xb7, 0x02, 0x07, 0x9c, 0x31, 0xfe, 0x7f, 0x1b, 0x47, 0xca, 0x1b, 0x52, 0xb1, 0xf5,
        0x6a, 0x44, 0x44, 0x0d, 0xc1, 0x6a, 0x75, 0xb6, 0xe5, 0x36, 0x9e, 0x68, 0xdf, 0xde, 0x21, 0x0b, 0x4d, 0x9c, 0x4a, 0x48, 0x17, 0x33, 0x1c,
        0x37, 0x8f, 0xbc, 0xaf, 0x20, 0xeb, 0x80, 0x8d, 0x25, 0xdf, 0x7c, 0x68, 0x3b, 0xad, 0xe9, 0x7a, 0xdf, 0x80, 0xa9, 0xbc, 0x0d, 0x3d, 0xf4,
        0xd0, 0x43, 0x0f, 0x3d, 0xf4, 0xd0, 0x7f, 0xd0, 0x0f,
    ];
    const ZLIB: &[u8] = &[0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68, 0x03, 0x08, 0xb1];

    fn run(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        inflate(data, &mut out, usize::MAX)?;
        Ok(out)
    }

    #[test]
    fn stored_block() {
        assert_eq!(run(STORED).unwrap(), b"stored block");
    }

    #[test]
    fn fixed_block_with_overlapping_copy() {
        assert_eq!(run(FIXED).unwrap(), b"abcabcabcabc hello hello");
    }

    #[test]
    fn dynamic_block() {
        let expected: Vec<u8> = (0..2000usize).map(|i| ((i * i / 7) % 13) as u8 + 97).collect();
        assert_eq!(run(DYNAMIC).unwrap(), expected);
    }

    #[test]
    fn zlib_wrapper() {
        let mut out = Vec::new();
        zlib(ZLIB, &mut out, 23).unwrap();
        assert_eq!(out, b"hello hello hello hello");
    }

    #[test]
    fn output_beyond_limit_fails() {
        for (data, size) in [(STORED, 12), (FIXED, 24), (DYNAMIC, 2000)] {
            let mut out = Vec::new();
            inflate(data, &mut out, size).unwrap();
            assert_eq!(out.len(), size);
            assert!(inflate(data, &mut Vec::new(), size - 1).is_err());
        }
    }

    #[test]
    fn truncated_stream_fails() {
        assert!(run(&DYNAMIC[..40]).is_err());
        assert!(run(&STORED[..10]).is_err());
    }
}
