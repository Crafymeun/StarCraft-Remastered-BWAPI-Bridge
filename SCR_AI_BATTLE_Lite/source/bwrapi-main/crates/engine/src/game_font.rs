//! The faces of the game's TrueType fonts as the game holds them: each font's font files in memory and the order it
//! takes them in for a character.

use bwrapi_layout::Layout;
use bwrapi_memory::{MemoryResult, ProcessMemory, ProcessMemoryExt};

/// The face the game takes first for a Hangul character.
pub const KOREAN_FACE: usize = 1;
/// The face the game takes for a character no face of its order has.
pub const LAST_FACE: usize = 0;

const HANGUL: [(u32, u32); 5] = [(0xac00, 0xd7af), (0x1100, 0x11ff), (0x3130, 0x318f), (0xa960, 0xa97f), (0xd7b0, 0xd7ff)];
const MOST_FILE_BYTES: usize = 256 << 20;
const MOST_TABLES: usize = 512;
const MOST_COLLECTION_FACES: usize = 256;

/// A game font's faces: each face's font file (`None` for an empty face) and the faces in the order the game tries them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameFont {
    pub faces: Vec<Option<FaceFile>>,
    pub priority: Vec<usize>,
}

/// The font file of a game font's face: its bytes and which face of the file the game uses, 0 but in a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceFile {
    pub bytes: Vec<u8>,
    pub index: u32,
}

/// A face of a game font that holds a font file: its place in the font, its place in the game's order (`None` when the
/// order leaves it out), the bytes of its file and the family the file names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameFace {
    pub face: usize,
    pub rank: Option<usize>,
    pub bytes: usize,
    pub family: Option<String>,
}

/// The faces the game tries for `character`, in order: the Korean face first for Hangul, then its order, then
/// [`LAST_FACE`]. The first that has the character draws it; the game draws in the last when none has.
pub fn tried(character: char, priority: &[usize]) -> impl Iterator<Item = usize> + '_ {
    let code = character as u32;
    let hangul = HANGUL.iter().any(|&(first, last)| (first..=last).contains(&code));
    hangul.then_some(KOREAN_FACE).into_iter().chain(priority.iter().copied()).chain([LAST_FACE])
}

/// Game font `font` (0 to 3, as the game's text sizes number them) with the bytes of its faces' files; `None` when the
/// font is not loaded or the memory cannot be read.
pub fn read(memory: &dyn ProcessMemory, layout: &Layout, font: usize) -> Option<GameFont> {
    let set = GlyphSet::read(memory, layout, font).ok().flatten()?;
    let faces = set.faces.iter().map(|file| file.as_ref()?.file(memory)).collect();
    Some(GameFont { faces, priority: set.priority })
}

/// The faces of game font `font` that hold a file, in the order the game tries them, then those its order leaves out
/// by their place; none while the font is not loaded.
pub fn faces(memory: &dyn ProcessMemory, layout: &Layout, font: usize) -> MemoryResult<Vec<GameFace>> {
    let Some(set) = GlyphSet::read(memory, layout, font)? else { return Ok(Vec::new()) };
    let held = |face: usize| set.faces.get(face).is_some_and(Option::is_some);
    let mut listed: Vec<(usize, Option<usize>)> = Vec::new();
    let ranked = set.priority.iter().copied().enumerate().map(|(rank, face)| (face, Some(rank)));
    for (face, rank) in ranked.chain((0..set.faces.len()).map(|face| (face, None))) {
        if held(face) && !listed.iter().any(|(known, _)| *known == face) {
            listed.push((face, rank));
        }
    }
    let face = |(face, rank): (usize, Option<usize>)| {
        let file = set.faces[face].as_ref()?;
        Some(GameFace { face, rank, bytes: file.length, family: file.table(memory, b"name").and_then(|name| family(&name)) })
    };
    Ok(listed.into_iter().filter_map(face).collect())
}

struct GlyphSet {
    faces: Vec<Option<HeldFile>>,
    priority: Vec<usize>,
}

impl GlyphSet {
    /// `None` while the game has not loaded the font.
    fn read(memory: &dyn ProcessMemory, layout: &Layout, font: usize) -> MemoryResult<Option<Self>> {
        let (fonts, width) = (&layout.fonts, layout.pointer_bytes);
        if font >= fonts.count {
            return Ok(None);
        }
        let object = memory.module_word(fonts.table + font * width, width)?;
        let set = if object == 0 { 0 } else { memory.word_at(object + fonts.glyph_set, width)? };
        if set == 0 {
            return Ok(None);
        }
        let faces = (0..fonts.face_count).map(|face| HeldFile::read(memory, layout, set + fonts.faces + face * fonts.face_bytes)).collect();
        let count = memory.word_at(set + fonts.priority_count, width)?.min(fonts.face_count * 4);
        let mut priority = Vec::with_capacity(count);
        if count > 0 {
            let list = memory.word_at(set + fonts.priority, width)?;
            if list == 0 {
                return Ok(None);
            }
            for index in 0..count {
                if let Ok(face) = usize::try_from(memory.u32_at(list + index * 4)? as i32) {
                    if face < fonts.face_count {
                        priority.push(face);
                    }
                }
            }
        }
        Ok(Some(Self { faces, priority }))
    }
}

/// A face's font file in the game's memory: where it starts, the table directory of the face the game uses, that face's
/// index in the file and the file's length to the end of its last table (of every face of a collection).
struct HeldFile {
    data: usize,
    directory: Vec<u8>,
    index: u32,
    length: usize,
}

impl HeldFile {
    fn read(memory: &dyn ProcessMemory, layout: &Layout, face: usize) -> Option<Self> {
        let fonts = &layout.fonts;
        let data = memory.pointer_at(face + fonts.face_data, layout.pointer_bytes)?;
        let start = memory.u32_at(face + fonts.face_start).ok()? as usize;
        let directory = directory(memory, data + start)?;
        let (index, length) = match collection(memory, data)? {
            Some(starts) => {
                let index = starts.iter().position(|&known| known == start)?;
                let ends: Option<Vec<usize>> = starts.iter().map(|&start| directory_end(&directory_of(memory, data, start)?, start)).collect();
                (index as u32, ends?.into_iter().max()?)
            }
            None => (0, directory_end(&directory, start)?),
        };
        (length <= MOST_FILE_BYTES).then_some(Self { data, directory, index, length })
    }

    fn file(&self, memory: &dyn ProcessMemory) -> Option<FaceFile> {
        let mut bytes = vec![0u8; self.length];
        memory.read_into(self.data, &mut bytes).ok()?;
        Some(FaceFile { bytes, index: self.index })
    }

    fn table(&self, memory: &dyn ProcessMemory, tag: &[u8; 4]) -> Option<Vec<u8>> {
        let entry = self.directory.chunks_exact(16).find(|entry| &entry[..4] == tag)?;
        let (offset, length) = (be32(entry, 8)?, be32(entry, 12)?);
        let mut table = vec![0u8; length.min(self.length.saturating_sub(offset))];
        memory.read_into(self.data + offset, &mut table).ok()?;
        Some(table)
    }
}

/// The table directory of the face whose offset table is at `at`.
fn directory(memory: &dyn ProcessMemory, at: usize) -> Option<Vec<u8>> {
    let mut header = [0u8; 12];
    memory.read_into(at, &mut header).ok()?;
    let tables = usize::from(u16::from_be_bytes([header[4], header[5]]));
    if tables == 0 || tables > MOST_TABLES {
        return None;
    }
    let mut directory = vec![0u8; tables * 16];
    memory.read_into(at + 12, &mut directory).ok()?;
    Some(directory)
}

fn directory_of(memory: &dyn ProcessMemory, data: usize, start: usize) -> Option<Vec<u8>> {
    directory(memory, data.checked_add(start)?)
}

/// Where a face whose offset table is at `start` and names `directory` ends in its file.
fn directory_end(directory: &[u8], start: usize) -> Option<usize> {
    Some(file_length(directory)?.max(start + 12 + directory.len()))
}

/// The starts of the faces' offset tables of the font collection at `data`; `Some(None)` for a file of one face.
fn collection(memory: &dyn ProcessMemory, data: usize) -> Option<Option<Vec<usize>>> {
    let mut header = [0u8; 12];
    memory.read_into(data, &mut header).ok()?;
    if &header[..4] != b"ttcf" {
        return Some(None);
    }
    let count = be32(&header, 8)?;
    if count == 0 || count > MOST_COLLECTION_FACES {
        return None;
    }
    let mut offsets = vec![0u8; count * 4];
    memory.read_into(data + 12, &mut offsets).ok()?;
    Some(Some(offsets.chunks_exact(4).filter_map(|four| be32(four, 0)).collect()))
}

/// The end of the last table a font's table directory names, padded to 4 bytes as tables are.
fn file_length(directory: &[u8]) -> Option<usize> {
    directory
        .chunks_exact(16)
        .map(|entry| be32(entry, 8)?.checked_add(be32(entry, 12)?).map(|end| end.next_multiple_of(4)))
        .try_fold(0usize, |most, end| end.map(|end| most.max(end)))
}

fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..at + 2).map(|pair| usize::from(u16::from_be_bytes([pair[0], pair[1]])))
}

fn be32(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..at + 4).map(|four| u32::from_be_bytes([four[0], four[1], four[2], four[3]]) as usize)
}

/// Where the table `tag` of face `index` of a font file starts.
fn table(bytes: &[u8], index: u32, tag: &[u8; 4]) -> Option<usize> {
    let start = if bytes.get(..4) == Some(b"ttcf") { be32(bytes, 12 + 4 * index as usize)? } else { 0 };
    let entry = (0..be16(bytes, start + 4)?).map(|index| start + 12 + index * 16).find(|&entry| bytes.get(entry..entry + 4) == Some(tag))?;
    be32(bytes, entry + 8)
}

/// A face's em over the height from its ascender to its descender (`hhea`), the height the game sizes each face by: a
/// face drawn `h` pixels high in the game has an em of `h` times this.
pub fn em_per_height(file: &FaceFile) -> Option<f32> {
    let bytes = &file.bytes;
    let em = be16(bytes, table(bytes, file.index, b"head")? + 18)?;
    let hhea = table(bytes, file.index, b"hhea")?;
    let ascender = i32::from(be16(bytes, hhea + 4)? as u16 as i16);
    let descender = i32::from(be16(bytes, hhea + 6)? as u16 as i16);
    (ascender > descender).then(|| em as f32 / (ascender - descender) as f32)
}

/// The family a font's `name` table names: its Windows name in US English, else its first Windows name, else its
/// first Macintosh name.
fn family(name: &[u8]) -> Option<String> {
    let be16 = |at: usize| be16(name, at);
    let strings = be16(4)?;
    let mut windows = None;
    let mut macintosh = None;
    for record in (0..be16(2)?).map(|index| 6 + index * 12) {
        let (platform, language, id) = (be16(record)?, be16(record + 4)?, be16(record + 6)?);
        if id != 1 {
            continue;
        }
        let at = strings + be16(record + 10)?;
        let text = name.get(at..at + be16(record + 8)?)?;
        match platform {
            3 => {
                let units: Vec<u16> = text.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
                let decoded = String::from_utf16_lossy(&units);
                if language == 0x409 {
                    return Some(decoded);
                }
                windows.get_or_insert(decoded);
            }
            1 => {
                macintosh.get_or_insert_with(|| text.iter().map(|&byte| char::from(byte)).collect::<String>());
            }
            _ => {}
        }
    }
    windows.or(macintosh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{each_layout, encode_pointer, FakeMemory};

    fn name_table(names: &[(u16, u16, u16, &[u8])]) -> Vec<u8> {
        let mut name = Vec::new();
        let mut strings = Vec::new();
        for value in [0, names.len() as u16, (6 + names.len() * 12) as u16] {
            name.extend_from_slice(&value.to_be_bytes());
        }
        for &(platform, language, id, text) in names {
            for value in [platform, 1, language, id, text.len() as u16, strings.len() as u16] {
                name.extend_from_slice(&value.to_be_bytes());
            }
            strings.extend_from_slice(text);
        }
        name.extend_from_slice(&strings);
        name
    }

    fn font_file(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut file = vec![0, 1, 0, 0, 0, tables.len() as u8, 0, 0, 0, 0, 0, 0];
        let mut at = 12 + tables.len() * 16;
        let mut bodies = Vec::new();
        for (tag, body) in tables {
            file.extend_from_slice(*tag);
            file.extend_from_slice(&0u32.to_be_bytes());
            file.extend_from_slice(&(at as u32).to_be_bytes());
            file.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let mut padded = body.clone();
            padded.resize(body.len().next_multiple_of(4), 0);
            at += padded.len();
            bodies.extend(padded);
        }
        file.extend(bodies);
        file
    }

    /// A font collection of `faces`, each a face's tables; table offsets count from the start of the file.
    fn collection_file(faces: &[Vec<(&[u8; 4], Vec<u8>)>]) -> Vec<u8> {
        let directories: usize = faces.iter().map(|tables| 12 + tables.len() * 16).sum();
        let mut file = b"ttcf".to_vec();
        file.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        file.extend_from_slice(&(faces.len() as u32).to_be_bytes());
        let mut directory_at = 12 + faces.len() * 4;
        let mut body_at = directory_at + directories;
        let (mut directory, mut bodies) = (Vec::new(), Vec::new());
        for tables in faces {
            file.extend_from_slice(&(directory_at as u32).to_be_bytes());
            directory.extend_from_slice(&[0, 1, 0, 0, 0, tables.len() as u8, 0, 0, 0, 0, 0, 0]);
            for (tag, body) in tables {
                directory.extend_from_slice(*tag);
                directory.extend_from_slice(&0u32.to_be_bytes());
                directory.extend_from_slice(&(body_at as u32).to_be_bytes());
                directory.extend_from_slice(&(body.len() as u32).to_be_bytes());
                let mut padded = body.clone();
                padded.resize(body.len().next_multiple_of(4), 0);
                body_at += padded.len();
                bodies.extend(padded);
            }
            directory_at += 12 + tables.len() * 16;
        }
        file.extend(directory);
        file.extend(bodies);
        file
    }

    fn metrics(em: u16, ascender: i16, descender: i16) -> Vec<(&'static [u8; 4], Vec<u8>)> {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&em.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&ascender.to_be_bytes());
        hhea[6..8].copy_from_slice(&descender.to_be_bytes());
        vec![(b"head", head), (b"hhea", hhea)]
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    #[test]
    fn the_family_is_the_us_english_windows_name_before_other_names() {
        let korean = utf16("코스타");
        let english = utf16("Kostar");
        let table = name_table(&[(1, 0, 1, b"Mac"), (3, 0x412, 1, &korean), (3, 0x409, 4, b"\0F\0u\0l\0l"), (3, 0x409, 1, &english)]);
        assert_eq!(family(&table).as_deref(), Some("Kostar"));
        assert_eq!(family(&name_table(&[(1, 0, 1, b"Mac"), (3, 0x412, 1, &korean)])).as_deref(), Some("코스타"));
        assert_eq!(family(&name_table(&[(1, 0, 1, b"Mac")])).as_deref(), Some("Mac"));
        assert_eq!(family(b"junk"), None);
    }

    #[test]
    fn the_em_over_the_height_is_from_head_and_hhea() {
        assert_eq!(em_per_height(&FaceFile { bytes: font_file(&metrics(2048, 1638, -410)), index: 0 }), Some(1.0));
    }

    #[test]
    fn a_face_of_a_collection_is_the_face_whose_offset_table_the_game_starts_at() {
        each_layout(|layout| {
            let memory = FakeMemory::new(layout);
            let fonts = &layout.fonts;
            let (object, set, file_at) = (0x2000_0000, 0x2100_0000, 0x2300_0000);
            let file = collection_file(&[metrics(1000, 400, -100), metrics(2048, 1638, -410)]);
            let second = be32(&file, 16).unwrap();
            memory.put_module(fonts.table, &encode_pointer(layout, object));
            memory.put(object + fonts.glyph_set, &encode_pointer(layout, set));
            let mut slots = vec![0u8; fonts.face_count * fonts.face_bytes];
            slots[fonts.faces + fonts.face_data..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, file_at));
            slots[fonts.faces + fonts.face_start..][..4].copy_from_slice(&(second as u32).to_le_bytes());
            memory.put(set, &slots);
            memory.put(set + fonts.priority_count, &encode_pointer(layout, 0));
            memory.put(file_at, &file);
            let font = read(&memory, layout, 0).expect("the font");
            let face = font.faces[0].clone().expect("the face");
            assert_eq!((face.index, face.bytes.len()), (1, file.len()));
            assert_eq!(em_per_height(&face), Some(1.0));
            assert_eq!(em_per_height(&FaceFile { index: 0, ..face }), Some(2.0), "face 0 of the file is another face");
        });
    }

    #[test]
    fn hangul_tries_the_korean_face_before_the_order() {
        let priority = [1, 0, 2];
        assert_eq!(tried('한', &priority).collect::<Vec<_>>(), [1, 1, 0, 2, 0]);
        assert_eq!(tried('\u{3131}', &[3, 2]).collect::<Vec<_>>(), [1, 3, 2, 0]);
        assert_eq!(tried('A', &[3, 2]).collect::<Vec<_>>(), [3, 2, 0]);
    }

    #[test]
    fn a_game_font_is_read_from_its_glyph_set_in_memory() {
        each_layout(|layout| {
            let memory = FakeMemory::new(layout);
            let fonts = &layout.fonts;
            let (object, set, list) = (0x2000_0000, 0x2100_0000, 0x2200_0000);
            let files = [(0x2300_0000, "Latin"), (0x2400_0000, "Korean"), (0x2500_0000, "Chinese")];
            memory.put_module(fonts.table + 2 * layout.pointer_bytes, &encode_pointer(layout, object));
            memory.put(object + fonts.glyph_set, &encode_pointer(layout, set));
            let mut slots = vec![0u8; fonts.face_count * fonts.face_bytes];
            for (face, (address, _)) in files.iter().enumerate() {
                let at = fonts.faces + face * fonts.face_bytes + fonts.face_data;
                slots[at..at + layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, *address));
            }
            memory.put(set, &slots);
            memory.put(set + fonts.priority, &encode_pointer(layout, list));
            memory.put(set + fonts.priority_count, &encode_pointer(layout, 4));
            memory.put(list, &[2u32, 0, 9, u32::MAX].iter().flat_map(|face| face.to_le_bytes()).collect::<Vec<_>>());
            let mut written = Vec::new();
            for (address, family) in files {
                let file = font_file(&[(b"name", name_table(&[(3, 0x409, 1, &utf16(family))]))]);
                memory.put(address, &file);
                written.push(file);
            }
            let font = read(&memory, layout, 2).expect("the font");
            assert_eq!(font.priority, [2, 0], "faces outside the glyph set are no faces");
            assert_eq!(font.faces[..3], written.iter().cloned().map(|bytes| Some(FaceFile { bytes, index: 0 })).collect::<Vec<_>>()[..]);
            assert!(font.faces[3..].iter().all(Option::is_none));
            let listed = faces(&memory, layout, 2).expect("the faces");
            let rows: Vec<_> = listed.iter().map(|face| (face.face, face.rank, face.bytes, face.family.as_deref())).collect();
            let size = |face: usize| written[face].len();
            assert_eq!(rows, [(2, Some(0), size(2), Some("Chinese")), (0, Some(1), size(0), Some("Latin")), (1, None, size(1), Some("Korean"))]);
            assert_eq!(read(&memory, layout, 1), None, "a font the game has not loaded");
        });
    }
}
