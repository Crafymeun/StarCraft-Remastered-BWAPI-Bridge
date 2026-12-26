//! Text in the fonts installed in Windows or read from font files: the fonts each session numbers, the layout of a text
//! shape in one of them in the pixels of its list, and the coverage of each glyph at the size it is drawn, with its
//! distance to the glyph's edge for outlines and shadows.

mod dwrite;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use bwrapi_engine::game_font::{self, GameFont, LAST_FACE};
use bwrapi_protocol::draw::{align, valign, DrawShape};

use crate::bitmap::text_code;
use crate::draw::Pen;
use crate::gpu::d3d::Com;
use crate::lock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FontError {
    WriterUnavailable,
    FamilyNotFound,
    FontFileNotFound,
}

struct Face {
    face: Com,
    kerning: Option<Com>,
    metrics: dwrite::FontMetrics,
}

/// Every face a font or a fallback took, numbered by its place.
static FACES: Mutex<Vec<Arc<Face>>> = Mutex::new(Vec::new());

fn add_face(face: Com) -> u32 {
    let mut faces = lock(&FACES);
    if let Some(index) = faces.iter().position(|known| known.face == face) {
        return index as u32;
    }
    let metrics = dwrite::metrics(&face);
    let kerning = dwrite::kerning_face(&face);
    faces.push(Arc::new(Face { face, kerning, metrics }));
    (faces.len() - 1) as u32
}

fn face(id: u32) -> Option<Arc<Face>> {
    lock(&FACES).get(id as usize).cloned()
}

/// A font a session set: a face of an installed family or of a font file, or the faces of a game font, and its size in
/// the pixels of the list that draws it. A font set again is a new spec, so what was laid out in the old one is not
/// taken for it.
#[derive(Debug)]
pub(crate) struct FontSpec {
    pub(crate) serial: u64,
    face: u32,
    faces: u32,
    family: Vec<u16>,
    weight: u32,
    style: u32,
    pub(crate) size: f32,
}

type SetFonts = Vec<((usize, u32), Arc<FontSpec>)>;

static SET: Mutex<SetFonts> = Mutex::new(Vec::new());
static SERIAL: AtomicU64 = AtomicU64::new(0);
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// A count that changes whenever a font is set or dropped.
pub(crate) fn changes() -> u64 {
    CHANGES.load(Relaxed)
}

/// Sets the owner's font `number` to the family `name` at `size` pixels, the face nearest `weight` (1 to 999) and
/// italic or upright; `None` drops it. Fails, keeping the font the number had, when no installed family has the name.
pub(crate) fn set(owner: usize, number: u32, name: Option<&str>, size: f32, weight: u32, italic: bool) -> Result<(), FontError> {
    let Some(name) = name else {
        lock(&SET).retain(|(key, _)| *key != (owner, number));
        CHANGES.fetch_add(1, Relaxed);
        return Ok(());
    };
    let writer = dwrite::writer().ok_or(FontError::WriterUnavailable)?;
    let family: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let style = if italic { dwrite::STYLE_ITALIC } else { dwrite::STYLE_NORMAL };
    let face = writer.face(&family, weight, style).ok_or(FontError::FamilyNotFound)?;
    keep_spec(owner, number, FontSpec { serial: 0, face: add_face(face), faces: 0, family, weight, style, size });
    Ok(())
}

/// A font file: a path in the data of a game install (known by a number for the install), or bytes the game holds in its
/// memory, known by their hash and length.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FileKey {
    Data(usize, String),
    Memory(u64, usize),
}

impl FileKey {
    fn of_bytes(bytes: &[u8]) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self::Memory(hasher.finish(), bytes.len())
    }
}

/// The font files read so far, each loaded once in the process.
static FILES: Mutex<Vec<(FileKey, Arc<dwrite::FontFile>)>> = Mutex::new(Vec::new());

fn font_file(writer: &dwrite::Writer, file: &FileKey, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<dwrite::FontFile>> {
    if let Some((_, known)) = lock(&FILES).iter().find(|(known, _)| known == file) {
        return Some(Arc::clone(known));
    }
    let loaded = Arc::new(writer.file(&read()?)?);
    lock(&FILES).push((file.clone(), Arc::clone(&loaded)));
    Some(loaded)
}

fn simulations(weight: u32, italic: bool) -> u32 {
    let bold = if weight >= 600 { dwrite::SIMULATE_BOLD } else { 0 };
    bold | if italic { dwrite::SIMULATE_OBLIQUE } else { 0 }
}

/// Face `index` of the font file `file` with the simulations `simulations`, its bytes from `read` the first time the
/// process takes the file.
fn file_face(writer: &dwrite::Writer, file: &FileKey, read: impl FnOnce() -> Option<Vec<u8>>, index: u32, simulations: u32) -> Option<u32> {
    static FACES_OF_FILES: Mutex<Vec<(FileKey, u32, u32, u32)>> = Mutex::new(Vec::new());
    let known = lock(&FACES_OF_FILES)
        .iter()
        .find(|(name, known, bits, _)| name == file && *known == index && *bits == simulations)
        .map(|(_, _, _, face)| *face);
    if known.is_some() {
        return known;
    }
    let loaded = font_file(writer, file, read)?;
    let face = add_face(writer.file_face(&loaded, index, simulations)?);
    lock(&FACES_OF_FILES).push((file.clone(), index, simulations, face));
    Some(face)
}

/// Sets the owner's font `number` to the first face of the font file `file` in the data of the game install `install`, its
/// bytes from `read` the first time the process takes it; a `weight` of 600 or more is drawn bold and `italic` slanted.
/// Fails, keeping the font the number had, when the bytes cannot be read or are no font.
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_file(
    owner: usize,
    number: u32,
    install: usize,
    file: &str,
    read: impl FnOnce() -> Option<Vec<u8>>,
    size: f32,
    weight: u32,
    italic: bool,
) -> Result<(), FontError> {
    let writer = dwrite::writer().ok_or(FontError::WriterUnavailable)?;
    let face =
        file_face(writer, &FileKey::Data(install, file.to_owned()), read, 0, simulations(weight, italic)).ok_or(FontError::FontFileNotFound)?;
    let style = if italic { dwrite::STYLE_ITALIC } else { dwrite::STYLE_NORMAL };
    keep_spec(owner, number, FontSpec { serial: 0, face, faces: 0, family: vec![0], weight, style, size });
    Ok(())
}

/// A game font's faces as a font takes them: each face's number and its em over that of the last face at the same
/// height, and the order the game tries the faces in.
#[derive(Debug, PartialEq)]
struct GameFaces {
    faces: Vec<Option<(u32, f32)>>,
    priority: Vec<usize>,
}

static GAME_FACES: Mutex<Vec<Arc<GameFaces>>> = Mutex::new(Vec::new());

fn add_game_faces(faces: GameFaces) -> u32 {
    let mut known = lock(&GAME_FACES);
    let index = known.iter().position(|old| **old == faces).unwrap_or_else(|| {
        known.push(Arc::new(faces));
        known.len() - 1
    });
    index as u32 + 1
}

fn game_faces(id: u32) -> Option<Arc<GameFaces>> {
    lock(&GAME_FACES).get((id as usize).checked_sub(1)?).cloned()
}

/// Sets the owner's font `number` to the faces of a game font, each character in the face the game picks for it and
/// at the size the game draws that face at beside the last face, which is `size` pixels to the em; a `weight` of 600
/// or more is drawn bold and `italic` slanted. Fails, keeping the font the number had, when the last face is empty or
/// is no font.
pub(crate) fn set_game(owner: usize, number: u32, font: &GameFont, size: f32, weight: u32, italic: bool) -> Result<(), FontError> {
    let writer = dwrite::writer().ok_or(FontError::WriterUnavailable)?;
    let bits = simulations(weight, italic);
    let last = font.faces.get(LAST_FACE).and_then(Option::as_ref).and_then(game_font::em_per_height).ok_or(FontError::FontFileNotFound)?;
    let faces: Vec<Option<(u32, f32)>> = font
        .faces
        .iter()
        .map(|file| {
            let file = file.as_ref()?;
            let scale = game_font::em_per_height(file)? / last;
            Some((file_face(writer, &FileKey::of_bytes(&file.bytes), || Some(file.bytes.clone()), file.index, bits)?, scale))
        })
        .collect();
    let (face, _) = faces.get(LAST_FACE).copied().flatten().ok_or(FontError::FontFileNotFound)?;
    let faces = add_game_faces(GameFaces { faces, priority: font.priority.clone() });
    let style = if italic { dwrite::STYLE_ITALIC } else { dwrite::STYLE_NORMAL };
    keep_spec(owner, number, FontSpec { serial: 0, face, faces, family: vec![0], weight, style, size });
    Ok(())
}

fn keep_spec(owner: usize, number: u32, mut spec: FontSpec) {
    spec.serial = SERIAL.fetch_add(1, Relaxed) + 1;
    let mut set = lock(&SET);
    set.retain(|(key, _)| *key != (owner, number));
    set.push(((owner, number), Arc::new(spec)));
    CHANGES.fetch_add(1, Relaxed);
}

pub(crate) fn remove_owner(owner: usize) {
    lock(&SET).retain(|((known, _), _)| *known != owner);
    CHANGES.fetch_add(1, Relaxed);
}

pub(crate) fn spec(owner: usize, number: u32) -> Option<Arc<FontSpec>> {
    lock(&SET).iter().find(|(key, _)| *key == (owner, number)).map(|(_, spec)| Arc::clone(spec))
}

/// The face and glyph each character takes in a font's face or game faces asked for at a weight and style (which pick
/// its fallback), and the scale of a face other than the font's own; `None` when no installed font holds the character.
type Mapped = HashMap<(u32, u32, u32, u32, char), Option<(u32, u16, f32)>>;

static MAPPED: LazyLock<Mutex<Mapped>> = LazyLock::new(Mutex::default);

fn glyph_of(spec: &FontSpec, primary: &Face, character: char) -> Option<(u32, u16, f32)> {
    let key = (spec.face, spec.faces, spec.weight, spec.style, character);
    if let Some(found) = lock(&MAPPED).get(&key) {
        return *found;
    }
    let own = match game_faces(spec.faces) {
        Some(faces) => game_glyph(&faces, character),
        None => Some(dwrite::glyph_index(&primary.face, character)).filter(|&glyph| glyph != 0).map(|glyph| (spec.face, glyph, 1.0)),
    };
    let found = own.or_else(|| fallback(spec, character));
    lock(&MAPPED).insert(key, found);
    found
}

/// The first face the game tries for `character` that has it.
fn game_glyph(faces: &GameFaces, character: char) -> Option<(u32, u16, f32)> {
    game_font::tried(character, &faces.priority).find_map(|index| {
        let (id, scale) = faces.faces.get(index).copied().flatten()?;
        let glyph = dwrite::glyph_index(&face(id)?.face, character);
        (glyph != 0).then_some((id, glyph, scale))
    })
}

fn fallback(spec: &FontSpec, character: char) -> Option<(u32, u16, f32)> {
    let writer = dwrite::writer()?;
    let mut units = [0u16; 2];
    let (face, scale) = writer.fallback(character.encode_utf16(&mut units), &spec.family, spec.weight, spec.style)?;
    let glyph = dwrite::glyph_index(&face, character);
    (glyph != 0).then(|| (add_face(face), glyph, scale))
}

/// How a text shape flows, in the pixels of its list: the width its lines wrap at (0 none), the lines it keeps (0 all),
/// the room added between lines and after each character, and where its anchor lies across and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Flow {
    pub(crate) wrap: f32,
    pub(crate) max_lines: usize,
    pub(crate) line_gap: f32,
    pub(crate) letter_gap: f32,
    pub(crate) align: u8,
    pub(crate) valign: u8,
}

impl Flow {
    pub(crate) fn of(shape: &DrawShape) -> Self {
        Self {
            wrap: shape.wrap_width.max(0) as f32,
            max_lines: usize::from(shape.max_lines),
            line_gap: shape.line_gap as f32,
            letter_gap: shape.letter_gap as f32,
            align: shape.align,
            valign: shape.valign,
        }
    }
}

/// A glyph of a laid out text: its face, its pen in [`TextLayout::pens`], its origin on its baseline from the text's
/// anchor and its size, in the pixels of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub(crate) face: u32,
    pub(crate) glyph: u16,
    pub(crate) pen: u16,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) em: f32,
}

/// The glyphs of a text, the pens its color codes switch to, the width of its widest line and the height of its lines.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct TextLayout {
    pub(crate) glyphs: Vec<Placed>,
    pub(crate) pens: Vec<Pen>,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) lines: usize,
}

#[derive(Clone, Copy, Debug)]
struct Item {
    character: char,
    face: u32,
    glyph: u16,
    em: f32,
    pen: u16,
    space: bool,
    tab: bool,
    advance: f32,
}

/// A tab is four spaces wide, as in the game's TrueType text.
const TAB_SPACES: f32 = 4.0;
const ELLIPSIS: char = '\u{2026}';

fn pen_index(pens: &mut Vec<Pen>, pen: Pen) -> u16 {
    match pens.iter().position(|known| *known == pen) {
        Some(index) => index as u16,
        None => {
            pens.push(pen);
            (pens.len() - 1) as u16
        }
    }
}

/// Lays out `text` (UTF-8 with the game's text codes) in `spec`, starting in `pen`, as `flow` says. Newlines start a
/// paragraph, color codes switch the pen, tabs are four spaces wide; the codes that align the game's text are left out.
pub(crate) fn layout(spec: &FontSpec, text: &[u8], pen: Pen, flow: Flow) -> TextLayout {
    let Some(primary) = face(spec.face) else { return TextLayout::default() };
    let mut pens = vec![pen];
    let mut paragraphs: Vec<Vec<Item>> = vec![Vec::new()];
    let (mut color, mut previous) = (pen, pen);
    let item = |character: char, pen: u16| {
        glyph_of(spec, &primary, character).map(|(face, glyph, scale)| Item {
            character,
            face,
            glyph,
            em: spec.size * scale,
            pen,
            space: matches!(character, ' ' | '\u{3000}'),
            tab: false,
            advance: 0.0,
        })
    };
    for character in String::from_utf8_lossy(text).chars() {
        let code = character as u32;
        match code {
            text_code::PREVIOUS => color = previous,
            text_code::TAB => {
                let pen = pen_index(&mut pens, color);
                let paragraph = paragraphs.last_mut().expect("a paragraph");
                paragraph.push(Item { character, face: spec.face, glyph: 0, em: spec.size, pen, space: true, tab: true, advance: 0.0 });
            }
            text_code::NEWLINE => paragraphs.push(Vec::new()),
            text_code::INVISIBLE | text_code::INVISIBLE2 => color = Pen::of_code(code),
            code if text_code::is_color(code) => {
                previous = color;
                color = Pen::of_code(code);
            }
            0..=31 => {}
            _ => {
                let pen = pen_index(&mut pens, color);
                if let Some(item) = item(character, pen) {
                    paragraphs.last_mut().expect("a paragraph").push(item);
                }
            }
        }
    }
    let space = item(' ', 0).map_or(0.0, |mut space| {
        advance(std::slice::from_mut(&mut space), 0.0);
        space.advance
    });
    for paragraph in &mut paragraphs {
        advance(paragraph, flow.letter_gap);
        for item in paragraph.iter_mut().filter(|item| item.tab) {
            item.advance = space * TAB_SPACES + flow.letter_gap;
        }
    }
    let mut spans = Vec::new();
    for (index, paragraph) in paragraphs.iter().enumerate() {
        if flow.max_lines > 0 && spans.len() > flow.max_lines {
            break;
        }
        wrap(paragraph, index, &flow, &mut spans);
    }
    let mut lines: Vec<Vec<Item>> = spans.iter().map(|&(paragraph, start, end)| paragraphs[paragraph][start..end].to_vec()).collect();
    if flow.max_lines > 0 && lines.len() > flow.max_lines {
        let kept = flow.max_lines - 1;
        let (paragraph, start, _) = spans[kept];
        let pen = paragraphs[paragraph].get(start).map_or(0, |item| item.pen);
        let mut dots: Vec<Item> = [ELLIPSIS].into_iter().filter_map(|character| item(character, pen)).collect();
        if dots.is_empty() {
            dots = ['.'; 3].into_iter().filter_map(|character| item(character, pen)).collect();
        }
        advance(&mut dots, flow.letter_gap);
        let rest = &paragraphs[paragraph][start..];
        let room = flow.wrap - dots.iter().map(|item| item.advance).sum::<f32>() + flow.letter_gap;
        let mut sum = 0.0;
        let fits = rest
            .iter()
            .position(|item| {
                sum += item.advance;
                flow.wrap > 0.0 && !item.space && sum > room
            })
            .unwrap_or(rest.len());
        let mut last = rest[..fits].to_vec();
        while last.last().is_some_and(|item| item.space) {
            last.pop();
        }
        if let Some(pen) = last.last().map(|item| item.pen) {
            dots.iter_mut().for_each(|dot| dot.pen = pen);
        }
        last.extend(dots);
        lines.truncate(kept);
        lines.push(last);
    }
    place(spec, &primary, lines, pens, &flow)
}

/// Sets the advance of each glyph of `items`, kerned with the next of its face, plus `letter_gap`.
fn advance(items: &mut [Item], letter_gap: f32) {
    let mut start = 0;
    while start < items.len() {
        if items[start].tab {
            start += 1;
            continue;
        }
        let id = items[start].face;
        let end = (start..items.len()).find(|&at| items[at].face != id || items[at].tab).unwrap_or(items.len());
        let run = &mut items[start..end];
        if let Some(face) = face(id) {
            let glyphs: Vec<u16> = run.iter().map(|item| item.glyph).collect();
            let advances = dwrite::advances(&face.face, &glyphs);
            let kerning = face.kerning.as_ref().map(|kerning| dwrite::kerning(kerning, &glyphs)).unwrap_or_default();
            let units = f32::from(face.metrics.units_per_em.max(1));
            for (at, item) in run.iter_mut().enumerate() {
                let design = advances[at] as f32 + kerning.get(at).copied().unwrap_or(0) as f32;
                item.advance = design * item.em / units + letter_gap;
            }
        }
        start = end;
    }
}

fn ideographic(character: char) -> bool {
    matches!(u32::from(character), 0x2E80..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// A line may end after a run of spaces, after a hyphen, and before or after an ideograph or kana.
fn breaks_after(items: &[Item], at: usize) -> bool {
    let (item, next) = (&items[at], items.get(at + 1));
    let next_space = next.is_some_and(|next| next.space);
    (!next_space && (item.space || item.character == '-')) || ideographic(item.character) || next.is_some_and(|next| ideographic(next.character))
}

/// The lines of one paragraph as `(paragraph, start, end)`, each as wide as fits `flow.wrap`, a word too wide for it
/// broken between its characters; an empty paragraph is one empty line. Past `flow.max_lines` and one more, the
/// rest is not wrapped.
fn wrap(items: &[Item], paragraph: usize, flow: &Flow, lines: &mut Vec<(usize, usize, usize)>) {
    if flow.wrap <= 0.0 || items.is_empty() {
        lines.push((paragraph, 0, items.len()));
        return;
    }
    let mut start = 0;
    while start < items.len() && (flow.max_lines == 0 || lines.len() <= flow.max_lines) {
        let (mut sum, mut last_break, mut end) = (0.0, None, items.len());
        for at in start..items.len() {
            let item = &items[at];
            if !item.space && at > start && sum + item.advance - flow.letter_gap > flow.wrap {
                end = last_break.map_or(at, |after| after + 1);
                break;
            }
            sum += item.advance;
            if breaks_after(items, at) {
                last_break = Some(at);
            }
        }
        lines.push((paragraph, start, end));
        start = end;
    }
}

/// The width of a line: its spaces at the end and the room after its last character take none.
fn line_width(items: &[Item], letter_gap: f32) -> f32 {
    match items.iter().rposition(|item| !item.space) {
        Some(last) => items[..=last].iter().map(|item| item.advance).sum::<f32>() - letter_gap,
        None => 0.0,
    }
}

fn place(spec: &FontSpec, primary: &Face, lines: Vec<Vec<Item>>, pens: Vec<Pen>, flow: &Flow) -> TextLayout {
    let metrics = primary.metrics;
    let unit = spec.size / f32::from(metrics.units_per_em.max(1));
    let ascent = f32::from(metrics.ascent) * unit;
    let line_height = (f32::from(metrics.ascent) + f32::from(metrics.descent) + f32::from(metrics.line_gap)) * unit;
    let count = lines.len().max(1);
    let height = count as f32 * line_height + (count - 1) as f32 * flow.line_gap;
    let top = match flow.valign {
        valign::MIDDLE => -height / 2.0,
        valign::BOTTOM => -height,
        valign::BASELINE => -ascent,
        _ => 0.0,
    };
    let mut layout = TextLayout { pens, height, lines: count, ..TextLayout::default() };
    for (index, line) in lines.iter().enumerate() {
        let width = line_width(line, flow.letter_gap);
        layout.width = layout.width.max(width);
        let mut x = match flow.align {
            align::CENTER => -width / 2.0,
            align::RIGHT => -width,
            _ => 0.0,
        };
        let y = top + ascent + index as f32 * (line_height + flow.line_gap);
        for item in line {
            if !item.space {
                layout.glyphs.push(Placed { face: item.face, glyph: item.glyph, pen: item.pen, x, y, em: item.em });
            }
            x += item.advance;
        }
    }
    layout
}

/// The width and height `text` takes in the owner's font `number` as a text shape of `flow` lays it out; `None` when
/// the owner has no such font.
pub(crate) fn measure(owner: usize, number: u32, text: &[u8], flow: Flow) -> Option<(f32, f32)> {
    let spec = spec(owner, number)?;
    let layout = layout(&spec, text, Pen::Code(0), flow);
    Some((layout.width.max(0.0), layout.height.max(0.0)))
}

/// A glyph's bitmap: its face, the size it is rasterized at in 64ths of a pixel, the quarter pixel its origin lies at,
/// and the pixels of distance to its edge it keeps (0 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub(crate) face: u32,
    pub(crate) em: u32,
    pub(crate) glyph: u16,
    pub(crate) sub: u8,
    pub(crate) spread: u8,
}

/// Two bytes a pixel, top row first, the top-left at (`left`, `top`) from the glyph's origin on its baseline: the
/// coverage, then the distance to the glyph's edge, 128 on it and falling outward to 0 at `spread` pixels (the coverage
/// again for a spread of 0). A border of transparent pixels lies around the glyph.
pub(crate) struct GlyphBitmap {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) pixels: Vec<u8>,
}

const SUBPIXELS: f32 = 4.0;
/// The largest size a glyph is rasterized at: a larger one is drawn from a bitmap of this size, magnified, its edge
/// taken from its distance, which stays sharp.
const RASTER_EM: f32 = 256.0;
/// The smallest size a glyph is rasterized at to hold a wide outline or shadow.
const RASTER_LEAST: f32 = 4.0;
const SPREADS: [u8; 5] = [2, 4, 8, 16, 32];
const GLYPH_BYTES: usize = 64 << 20;

/// How a pass draws glyphs of one size: rasterized at `em` pixels, `magnify` pixels of the target to a pixel of the
/// bitmap, which keeps `spread` of its pixels of distance; grown by `grown` pixels of the target, cut to what the
/// spread holds. A bitmap of `sub` keeps its origin's quarter pixel; any other is drawn at the exact point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Raster {
    pub(crate) em: f32,
    pub(crate) magnify: f32,
    pub(crate) spread: u8,
    pub(crate) grown: Option<Grown>,
    sub: bool,
}

/// How a glyph `em` pixels of the target high is drawn, grown by `grown`: as it is up to [`RASTER_EM`], else from a
/// smaller bitmap with its distance; a bitmap with a distance is rasterized small enough that the distance of 32 of its
/// pixels holds the growth, but not below [`RASTER_LEAST`], past which the growth is cut.
pub(crate) fn raster(em: f32, grown: Option<Grown>) -> Raster {
    if grown.is_none() && em <= RASTER_EM {
        return Raster { em, magnify: 1.0, spread: 0, grown, sub: true };
    }
    let reach = |grown: Option<Grown>| grown.map_or(0.0, |grown| grown.width + 3.0 * grown.sigma);
    let most = f32::from(SPREADS[SPREADS.len() - 1]) - 2.0;
    let magnify = (em / RASTER_EM).max(reach(grown) / most).min(em / RASTER_LEAST).max(1.0);
    let held = most * magnify;
    let grown = grown.map(|grown| {
        let cut = (held / reach(Some(grown))).min(1.0);
        Grown { width: grown.width * cut, sigma: grown.sigma * cut }
    });
    let needed = reach(grown) / magnify + 2.0;
    let spread = SPREADS.into_iter().find(|spread| f32::from(*spread) >= needed).unwrap_or(SPREADS[SPREADS.len() - 1]);
    Raster { em: em / magnify, magnify, spread, grown, sub: false }
}

/// Each glyph of `layout` drawn from `origin` at `scale` pixels to a pixel of its list: the glyph, its size and its
/// origin on the target, whose baseline lies on a whole pixel.
pub(crate) fn glyph_points<'a>(layout: &'a TextLayout, origin: [f32; 2], scale: [f32; 2]) -> impl Iterator<Item = (&'a Placed, f32, [f32; 2])> + 'a {
    layout.glyphs.iter().filter_map(move |placed| {
        let at = [origin[0] + placed.x * scale[0], (origin[1] + placed.y * scale[1]).round()];
        let em = placed.em * scale[1];
        (em >= 0.5 && em.is_finite() && at[0].is_finite() && at[1].is_finite()).then_some((placed, em, at))
    })
}

/// The bitmap `raster` draws `placed` from, its origin at `at`, and the point on the target its bitmap's origin lies at.
pub(crate) fn glyph_key(placed: &Placed, raster: &Raster, at: [f32; 2]) -> (GlyphKey, [f32; 2]) {
    let key = GlyphKey { face: placed.face, em: (raster.em * 64.0).round() as u32, glyph: placed.glyph, sub: 0, spread: raster.spread };
    if !raster.sub {
        return (key, at);
    }
    let (mut whole, mut sub) = (at[0].floor(), ((at[0] - at[0].floor()) * SUBPIXELS).round());
    if sub >= SUBPIXELS {
        (whole, sub) = (whole + 1.0, 0.0);
    }
    (GlyphKey { sub: sub as u8, ..key }, [whole, at[1]])
}

/// The bitmaps of the other quarter pixels of a glyph [`glyph_key`] gives as `key` at `point`, nearest first, each with
/// the point its origin lies at for the glyph to keep its place; none for a glyph drawn at the exact point.
pub(crate) fn glyph_keys_near(key: GlyphKey, point: [f32; 2]) -> impl Iterator<Item = (GlyphKey, [f32; 2])> {
    let quarters = if key.spread == 0 { SUBPIXELS as u8 } else { 0 };
    let step = move |distance: u8| [key.sub.checked_add(distance), key.sub.checked_sub(distance)];
    (1..quarters).flat_map(step).flatten().filter(move |&sub| sub < quarters).map(move |sub| {
        let shift = (f32::from(key.sub) - f32::from(sub)) / SUBPIXELS;
        (GlyphKey { sub, ..key }, [point[0] + shift, point[1]])
    })
}

/// The pixels of the target `bitmap` covers, drawn by `raster` with its origin at `at`, before the text turns.
pub(crate) fn glyph_rect(bitmap: &GlyphBitmap, raster: &Raster, at: [f32; 2]) -> [f32; 4] {
    let (left, top) = (at[0] + bitmap.left as f32 * raster.magnify, at[1] + bitmap.top as f32 * raster.magnify);
    [left, top, left + bitmap.width as f32 * raster.magnify, top + bitmap.height as f32 * raster.magnify]
}

/// A rectangle the pixels of a glyph `em` high lie inside, drawn by `raster` from `at`, before the text turns.
pub(crate) fn glyph_reach(em: f32, raster: &Raster, at: [f32; 2]) -> [f32; 4] {
    let grow = raster.grown.map_or(0.0, |grown| grown.width + 3.0 * grown.sigma) + 2.0 * raster.magnify + 2.0;
    [at[0] - 2.0 * em - grow, at[1] - 2.0 * em - grow, at[0] + 3.0 * em + grow, at[1] + 2.0 * em + grow]
}

/// The bounds of the rectangle `rect` turned around `pivot` by the angle of `sin` and `cos`.
pub(crate) fn turned_about(rect: [f32; 4], pivot: [f32; 2], sin: f32, cos: f32) -> [f32; 4] {
    let corners = [[rect[0], rect[1]], [rect[2], rect[1]], [rect[2], rect[3]], [rect[0], rect[3]]];
    corners.into_iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |[left, top, right, bottom], [x, y]| {
        let (dx, dy) = (x - pivot[0], y - pivot[1]);
        let (x, y) = (pivot[0] + dx * cos - dy * sin, pivot[1] + dx * sin + dy * cos);
        [left.min(x), top.min(y), right.max(x), bottom.max(y)]
    })
}

struct Glyphs {
    bitmaps: HashMap<GlyphKey, Arc<GlyphBitmap>>,
    bytes: usize,
    pending: HashSet<GlyphKey>,
}

static GLYPHS: LazyLock<Mutex<Glyphs>> = LazyLock::new(|| Mutex::new(Glyphs { bitmaps: HashMap::new(), bytes: 0, pending: HashSet::new() }));

/// The bitmap of `key` once it is rasterized; an empty one for a glyph that covers nothing.
pub(crate) fn ready(key: GlyphKey) -> Option<Arc<GlyphBitmap>> {
    lock(&GLYPHS).bitmaps.get(&key).cloned()
}

/// Has the glyph thread rasterize `key` unless it is ready or on its way; without that thread it is rasterized here.
pub(crate) fn want(key: GlyphKey) {
    static WORKER: OnceLock<Option<Mutex<Sender<GlyphKey>>>> = OnceLock::new();
    {
        let mut glyphs = lock(&GLYPHS);
        if glyphs.bitmaps.contains_key(&key) || !glyphs.pending.insert(key) {
            return;
        }
    }
    let worker = WORKER.get_or_init(|| {
        let (sender, receiver) = channel::<GlyphKey>();
        let spawned = std::thread::Builder::new().name("bwrapi-glyphs".to_owned()).spawn(move || {
            for key in receiver {
                keep(key, rasterize(key));
            }
        });
        spawned.ok().map(|_| Mutex::new(sender))
    });
    if worker.as_ref().is_none_or(|sender| lock(sender).send(key).is_err()) {
        keep(key, rasterize(key));
    }
}

/// The bitmap of `key`, rasterized on this thread when it is not ready.
#[cfg(test)]
pub(crate) fn bitmap(key: GlyphKey) -> Arc<GlyphBitmap> {
    ready(key).unwrap_or_else(|| keep(key, rasterize(key)))
}

fn keep(key: GlyphKey, made: GlyphBitmap) -> Arc<GlyphBitmap> {
    let mut glyphs = lock(&GLYPHS);
    glyphs.pending.remove(&key);
    if let Some(known) = glyphs.bitmaps.get(&key) {
        return Arc::clone(known);
    }
    if glyphs.bytes + made.pixels.len() > GLYPH_BYTES {
        glyphs.bitmaps.clear();
        glyphs.bytes = 0;
    }
    glyphs.bytes += made.pixels.len();
    Arc::clone(glyphs.bitmaps.entry(key).or_insert_with(|| Arc::new(made)))
}

fn rasterize(key: GlyphKey) -> GlyphBitmap {
    let empty = GlyphBitmap { left: 0, top: 0, width: 0, height: 0, pixels: Vec::new() };
    let (Some(writer), Some(face)) = (dwrite::writer(), face(key.face)) else { return empty };
    let (em, x) = (key.em as f32 / 64.0, f32::from(key.sub) / SUBPIXELS);
    if !(em > 0.0 && em <= RASTER_EM + 1.0) {
        return empty;
    }
    let Some(coverage) = writer.coverage(&face.face, em, key.glyph, x, dwrite::GRID_FIT_DEFAULT) else { return empty };
    if coverage.width == 0 || coverage.height == 0 {
        return empty;
    }
    let spread = usize::from(key.spread);
    let pad = spread + 1;
    let (width, height) = (coverage.width + 2 * pad, coverage.height + 2 * pad);
    let mut pixels = Vec::new();
    if pixels.try_reserve_exact(width * height * 2).is_err() {
        return empty;
    }
    pixels.resize(width * height * 2, 0u8);
    for (row, line) in coverage.pixels.chunks_exact(coverage.width).enumerate() {
        for (column, &value) in line.iter().enumerate() {
            pixels[((row + pad) * width + column + pad) * 2] = value;
        }
    }
    if spread == 0 {
        for pixel in pixels.chunks_exact_mut(2) {
            pixel[1] = pixel[0];
        }
    } else if !distances(&mut pixels, width, height, spread as f32) {
        return empty;
    }
    GlyphBitmap { left: coverage.left - pad as i32, top: coverage.top - pad as i32, width, height, pixels }
}

/// The buffers the distance of a glyph is measured in, kept by each thread for its next glyph.
#[derive(Default)]
struct Scratch {
    near: Vec<f32>,
    rows: Vec<u32>,
    outside: Vec<f32>,
    outside_from: Vec<u32>,
    line: Vec<f32>,
    found: Vec<f32>,
    from: Vec<u32>,
    parabolas: Vec<u32>,
    bounds: Vec<f32>,
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch::default());
}

/// Writes into the second byte of each pixel of `pixels` (coverage first) its distance to the glyph's edge, encoded
/// over `spread` pixels each way: on a partly covered pixel from its coverage, elsewhere from the nearest pixel across
/// the edge and that pixel's coverage. False when the memory cannot hold the buffers.
fn distances(pixels: &mut [u8], width: usize, height: usize, spread: f32) -> bool {
    SCRATCH.with(|scratch| {
        let scratch = &mut *scratch.borrow_mut();
        let cells = width * height;
        let longest = width.max(height);
        let grown = [
            fit(&mut scratch.near, cells),
            fit(&mut scratch.rows, cells),
            fit(&mut scratch.outside, cells),
            fit(&mut scratch.outside_from, cells),
            fit(&mut scratch.line, longest),
            fit(&mut scratch.found, longest),
            fit(&mut scratch.from, longest),
            fit(&mut scratch.parabolas, longest),
            fit(&mut scratch.bounds, longest + 1),
        ];
        if grown.contains(&false) {
            return false;
        }
        nearest(scratch, width, height, |at| pixels[at * 2] > 0);
        std::mem::swap(&mut scratch.near, &mut scratch.outside);
        std::mem::swap(&mut scratch.rows, &mut scratch.outside_from);
        nearest(scratch, width, height, |at| pixels[at * 2] < 255);
        let coverage = |pixels: &[u8], at: usize| f32::from(pixels[at * 2]) / 255.0;
        for at in 0..cells {
            let own = coverage(pixels, at);
            let distance = if own > 0.0 && own < 1.0 {
                0.5 - own
            } else if own == 0.0 {
                scratch.outside[at].sqrt() + 0.5 - coverage(pixels, scratch.outside_from[at] as usize)
            } else {
                -(scratch.near[at].sqrt() - 0.5 + coverage(pixels, scratch.rows[at] as usize))
            };
            pixels[at * 2 + 1] = ((0.5 - distance / (2.0 * spread)).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        true
    })
}

fn fit<T: Default + Clone>(buffer: &mut Vec<T>, length: usize) -> bool {
    if buffer.len() < length && buffer.try_reserve(length - buffer.len()).is_err() {
        return false;
    }
    buffer.resize(length.max(buffer.len()), T::default());
    true
}

const FAR: f32 = 1e20;

/// Into `scratch.near` the squared distance from each cell to the nearest cell that `feature` holds, and into
/// `scratch.rows` that cell (Felzenszwalb and Huttenlocher, keeping the nearest parabola); far for none.
fn nearest(scratch: &mut Scratch, width: usize, height: usize, feature: impl Fn(usize) -> bool) {
    let Scratch { near, rows, line, found, from, parabolas, bounds, .. } = scratch;
    for x in 0..width {
        for (y, cell) in line.iter_mut().enumerate().take(height) {
            *cell = if feature(y * width + x) { 0.0 } else { FAR };
        }
        envelope(&line[..height], &mut found[..height], &mut from[..height], parabolas, bounds);
        for y in 0..height {
            near[y * width + x] = found[y];
            rows[y * width + x] = from[y];
        }
    }
    for y in 0..height {
        let row = y * width;
        line[..width].copy_from_slice(&near[row..row + width]);
        envelope(&line[..width], &mut found[..width], &mut from[..width], parabolas, bounds);
        for x in 0..width {
            let column = from[x] as usize;
            near[row + x] = found[x];
            from[x] = rows[row + column] * width as u32 + column as u32;
        }
        rows[row..row + width].copy_from_slice(&from[..width]);
    }
}

fn envelope(costs: &[f32], out: &mut [f32], from: &mut [u32], parabolas: &mut [u32], bounds: &mut [f32]) {
    if costs.is_empty() {
        return;
    }
    let meet = |q: usize, p: usize| ((costs[q] + (q * q) as f32) - (costs[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
    let mut k = 0;
    parabolas[0] = 0;
    bounds[0] = f32::NEG_INFINITY;
    bounds[1] = f32::INFINITY;
    for q in 1..costs.len() {
        let mut s = meet(q, parabolas[k] as usize);
        while s <= bounds[k] {
            k -= 1;
            s = meet(q, parabolas[k] as usize);
        }
        k += 1;
        parabolas[k] = q as u32;
        bounds[k] = s;
        bounds[k + 1] = f32::INFINITY;
    }
    k = 0;
    for q in 0..costs.len() {
        while bounds[k + 1] < q as f32 {
            k += 1;
        }
        let p = parabolas[k] as usize;
        out[q] = (q as f32 - p as f32).powi(2) + costs[p];
        from[q] = p as u32;
    }
}

/// The passes a text is drawn in, bottom first: its shadow `offset` away, grown by the outline and faded over `sigma`;
/// its outline; its glyphs. Each with its offset, how its glyphs grow, and its color (`None` for each glyph's pen).
pub(crate) fn passes<C: Copy>(outline: f32, outline_color: C, shadow: Option<([f32; 2], f32, C)>) -> Vec<([f32; 2], Option<Grown>, Option<C>)> {
    let mut passes = Vec::with_capacity(3);
    if let Some((offset, sigma, color)) = shadow {
        let grown = Some(Grown { width: outline, sigma }).filter(|grown| grown.width > 0.0 || grown.sigma > 0.0);
        passes.push((offset, grown, Some(color)));
    }
    if outline > 0.0 {
        passes.push(([0.0; 2], Some(Grown { width: outline, sigma: 0.0 }), Some(outline_color)));
    }
    passes.push(([0.0; 2], None, None));
    passes
}

/// A glyph grown by `width` pixels, its edge sharp or faded over a Gaussian of `sigma` pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grown {
    pub(crate) width: f32,
    pub(crate) sigma: f32,
}

/// The alpha of pixel `at` of `bitmap` as `raster` draws it (`shapes.hlsl` reads the same): its coverage, or its edge
/// from the distance in a magnified bitmap, grown by `raster.grown`.
pub(crate) fn cover(bitmap: &GlyphBitmap, raster: &Raster, at: usize) -> f32 {
    let coverage = f32::from(bitmap.pixels[at * 2]) / 255.0;
    if raster.spread == 0 {
        return coverage;
    }
    let distance = (0.5 - f32::from(bitmap.pixels[at * 2 + 1]) / 255.0) * 2.0 * f32::from(raster.spread) * raster.magnify;
    let coverage = if raster.magnify > 1.0 { (0.5 - distance).clamp(0.0, 1.0) } else { coverage };
    match raster.grown {
        None => coverage,
        Some(Grown { width, sigma }) if sigma > 0.0 => 0.5 - 0.5 * erf((distance - width) * std::f32::consts::FRAC_1_SQRT_2 / sigma),
        Some(Grown { width, .. }) => coverage.max((0.5 + width - distance).clamp(0.0, 1.0)),
    }
}

fn erf(x: f32) -> f32 {
    let a = x.abs();
    let t = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    let t = t * t;
    x.signum() * (1.0 - 1.0 / (t * t))
}

/// Rectangles packed in rows into a `width` by `height` area that may grow; a rectangle given back frees its room.
pub(crate) struct Shelves {
    width: u32,
    height: u32,
    rows: Vec<Shelf>,
    bottom: u32,
}

/// A row: its top, its height and its free spans (left, right), left to right.
struct Shelf {
    top: u32,
    height: u32,
    free: Vec<[u32; 2]>,
}

impl Shelf {
    fn empty(&self, width: u32) -> bool {
        self.free == [[0, width]]
    }
}

impl Shelves {
    pub(crate) const fn new(width: u32, height: u32) -> Self {
        Self { width, height, rows: Vec::new(), bottom: 0 }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub(crate) fn grow(&mut self, width: u32, height: u32) {
        let old = self.width;
        for row in &mut self.rows {
            match row.free.last_mut() {
                Some(span) if span[1] == old => span[1] = width,
                _ => row.free.push([old, width]),
            }
        }
        (self.width, self.height) = (width, height);
    }

    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.bottom = 0;
    }

    /// The top-left of a free `width` by `height` rectangle: in the lowest row of about its height that has room, an
    /// empty row high enough, or a new row; `None` when none has.
    pub(crate) fn place(&mut self, width: u32, height: u32) -> Option<[u32; 2]> {
        if width == 0 || width > self.width || height > self.height {
            return None;
        }
        let roomy = |row: &Shelf| row.free.iter().position(|span| span[1] - span[0] >= width);
        let close = |row: &Shelf| row.height >= height && row.height <= height + height / 4 + 2;
        let full_width = self.width;
        let found = (self.rows.iter().enumerate())
            .filter(|(_, row)| close(row))
            .filter_map(|(at, row)| Some((at, roomy(row)?, row.height)))
            .min_by_key(|found| found.2)
            .or_else(|| {
                self.rows.iter().enumerate().find(|(_, row)| row.height >= height && row.empty(full_width)).map(|(at, row)| (at, 0, row.height))
            });
        if let Some((at, span, _)) = found {
            let row = &mut self.rows[at];
            let left = row.free[span][0];
            row.free[span][0] += width;
            if row.free[span][0] == row.free[span][1] {
                row.free.remove(span);
            }
            return Some([left, row.top]);
        }
        if self.bottom + height > self.height {
            return None;
        }
        let at = [0, self.bottom];
        let free = if width < self.width { vec![[width, self.width]] } else { Vec::new() };
        self.rows.push(Shelf { top: self.bottom, height, free });
        self.bottom += height;
        Some(at)
    }

    /// Gives back the `width` wide rectangle placed at `at`; empty rows at the bottom are given back whole.
    pub(crate) fn free(&mut self, at: [u32; 2], width: u32) {
        let Some(row) = self.rows.iter_mut().find(|row| row.top == at[1]).filter(|_| width > 0) else { return };
        let span = [at[0], at[0] + width];
        let next = row.free.partition_point(|free| free[0] < span[0]);
        row.free.insert(next, span);
        if next + 1 < row.free.len() && row.free[next][1] == row.free[next + 1][0] {
            row.free[next][1] = row.free.remove(next + 1)[1];
        }
        if next > 0 && row.free[next - 1][1] == row.free[next][0] {
            row.free[next - 1][1] = row.free.remove(next)[1];
        }
        while self.rows.last().is_some_and(|row| row.empty(self.width)) {
            let row = self.rows.pop().expect("a last row");
            self.bottom = row.top;
        }
    }
}
