//! The game's own UI and unit pictures, read from its installed data and decoded to straight-alpha RGBA8: on a thread of
//! their own for the images sessions draw, in the art the game draws in, and in the caller's thread for the pixels a
//! program reads.

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use bwrapi_protocol::draw::{image_flag, image_state};

const KEPT_FILES: usize = 2;
/// The largest side of a picture.
const LARGEST: usize = 16384;

/// A game picture an owner's image shows.
struct Wanted {
    owner: usize,
    image: u32,
    kind: u32,
    id: u32,
    flags: u32,
    serial: u64,
    /// The resolution the image shows the picture in; `None` before the first read.
    hd: Option<bool>,
    failed: bool,
}

static WANTED: Mutex<Vec<Wanted>> = Mutex::new(Vec::new());
static WORK: Condvar = Condvar::new();

/// The owner's image `image` shows the picture once the pictures thread read it; the image it had shows until then.
pub(crate) fn want(owner: usize, image: u32, kind: u32, id: u32, flags: u32) {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static STARTED: std::sync::Once = std::sync::Once::new();
    let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut wanted = crate::lock(&WANTED);
    wanted.retain(|known| !(known.owner == owner && known.image == image));
    wanted.push(Wanted { owner, image, kind, id, flags, serial, hd: None, failed: false });
    drop(wanted);
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("bwrapi-pictures".to_owned()).spawn(serve);
    });
    WORK.notify_one();
}

/// The owner's image `image` (every image for `None`) no longer shows a game picture.
pub(crate) fn forget(owner: usize, image: Option<u32>) {
    crate::lock(&WANTED).retain(|known| !(known.owner == owner && image.is_none_or(|image| known.image == image)));
}

/// `PENDING` before the first read of the image's picture, `FAILED` when it could not be read; `None` once it shows,
/// or for an image of no game picture.
pub(crate) fn state(owner: usize, image: u32) -> Option<u32> {
    let wanted = crate::lock(&WANTED);
    let known = wanted.iter().find(|known| known.owner == owner && known.image == image)?;
    match (known.failed, known.hd) {
        (true, _) => Some(image_state::FAILED),
        (false, None) => Some(image_state::PENDING),
        (false, Some(_)) => None,
    }
}

/// Reads each wanted picture, and again in the other resolution when the game changes it.
fn serve() {
    let mut files: Option<Files> = None;
    let mut wanted = crate::lock(&WANTED);
    loop {
        let hd = crate::draw::game_images_hd();
        let next = wanted.iter().find(|known| !known.failed && known.hd != Some(hd)).map(|known| (known.serial, known.kind, known.id, known.flags));
        let Some((serial, kind, id, flags)) = next else {
            if let Some(files) = files.as_mut() {
                files.kept.clear();
            }
            let wait = if wanted.is_empty() { Duration::MAX } else { Duration::from_secs(1) };
            wanted = WORK.wait_timeout(wanted, wait).unwrap_or_else(std::sync::PoisonError::into_inner).0;
            continue;
        };
        drop(wanted);
        let read = catch_unwind(AssertUnwindSafe(|| {
            if files.is_none() {
                files = Some(Files::new(crate::open_game_data().map_err(PictureError::Unsupported)?));
            }
            read(files.as_mut().expect("opened above"), kind, id, drawn_art(kind, hd && flags & image_flag::SD == 0))
        }));
        wanted = crate::lock(&WANTED);
        let Some(known) = wanted.iter_mut().find(|known| known.serial == serial) else { continue };
        match read {
            Ok(Ok(mut picture)) => {
                known.hd = Some(hd);
                if known.flags & image_flag::TINT != 0 {
                    tint(&mut picture);
                }
                crate::draw::show_game_image(known.owner, known.image, picture, known.flags);
            }
            _ if known.hd.is_some() => known.hd = Some(hd),
            _ => known.failed = true,
        }
    }
}

/// The art the game draws in. In HD the icons and the group and transport wireframes come from the full-size files,
/// a few megabytes each; the wireframes of one unit and the unit pictures from the half-size ones, as the full-size
/// files of those are a hundred megabytes and tens of megabytes per image.
fn drawn_art(kind: u32, hd: bool) -> Art {
    match (hd, kind) {
        (false, _) => Art::Sd,
        (true, kind::WIREFRAME | kind::UNIT_IMAGE) => Art::Hd { at_least: Some(0) },
        (true, _) => Art::Hd { at_least: None },
    }
}

/// Reads the pictures `ids` of `kind` from the game's data, each scaled down to `side` pixels on its longer side (0: the
/// largest the data holds, as it is): from the HD art in the size that holds at least `side` where the data has one,
/// or with `image_flag::SD` from the SD art; `image_flag::TINT` turns them as it turns a game image.
pub(crate) fn read_scaled(
    storage: &'static bwrapi_casc::Storage,
    kind: u32,
    ids: &[u32],
    side: u32,
    flags: u32,
) -> Vec<Result<Picture, PictureError>> {
    let mut files = Files::new(storage);
    let art = if flags & image_flag::SD != 0 { Art::Sd } else { Art::Hd { at_least: (side != 0).then_some(side as usize) } };
    ids.iter()
        .map(|&id| {
            let mut picture = read(&mut files, kind, id, art)?;
            if flags & image_flag::TINT != 0 {
                self::tint(&mut picture);
            }
            fit(picture, side as usize)
        })
        .collect()
}

/// Makes the picture's brightness its coverage, the brightest pixel's full, over white pixels.
fn tint(picture: &mut Picture) {
    let brightness = |pixel: &[u8]| u32::from(pixel[0].max(pixel[1]).max(pixel[2]));
    let brightest = picture.rgba.chunks_exact(4).filter(|pixel| pixel[3] != 0).map(brightness).max().unwrap_or(0).max(1);
    for pixel in picture.rgba.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]) * brightness(pixel) / brightest;
        pixel.copy_from_slice(&[255, 255, 255, alpha.min(255) as u8]);
    }
}

/// The source pixels one pixel of a side scaled from `source` to `target` pixels covers, with the share of each.
fn covered(source: usize, target: usize) -> Vec<Vec<(usize, f32)>> {
    let step = source as f64 / target as f64;
    (0..target)
        .map(|index| {
            let (start, end) = (index as f64 * step, (index + 1) as f64 * step);
            (start.floor() as usize..(end.ceil() as usize).min(source))
                .map(|pixel| (pixel, (end.min(pixel as f64 + 1.0) - start.max(pixel as f64)) as f32))
                .filter(|(_, share)| *share > 0.0)
                .collect()
        })
        .collect()
}

/// The picture scaled down so its longer side is `side` pixels, each pixel the average of the area it covers in which
/// a pixel's color counts by its alpha; a picture within `side`, or a `side` of 0, stays as it is.
fn fit(picture: Picture, side: usize) -> Result<Picture, PictureError> {
    let longer = picture.width.max(picture.height);
    if side == 0 || longer <= side {
        return Ok(picture);
    }
    let scaled = |length: usize| ((length * side + longer / 2) / longer).max(1);
    let (width, height) = (scaled(picture.width), scaled(picture.height));
    let (columns, rows) = (covered(picture.width, width), covered(picture.height, height));
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(width * height * 4).map_err(|_| PictureError::OutOfMemory)?;
    for row in &rows {
        for column in columns.iter() {
            let (mut sums, mut area) = ([0f32; 4], 0f32);
            for &(y, row_share) in row {
                for &(x, column_share) in column {
                    let share = row_share * column_share;
                    let pixel = &picture.rgba[(y * picture.width + x) * 4..][..4];
                    let alpha = f32::from(pixel[3]) * share;
                    for channel in 0..3 {
                        sums[channel] += f32::from(pixel[channel]) * alpha;
                    }
                    sums[3] += alpha;
                    area += share;
                }
            }
            let color = |sum: f32| if sums[3] > 0.0 { (sum / sums[3]).round() as u8 } else { 0 };
            rgba.extend([color(sums[0]), color(sums[1]), color(sums[2]), (sums[3] / area).round() as u8]);
        }
    }
    Ok(Picture { width, height, rgba })
}

/// The data files read last, kept because the pictures read in a row mostly come from one file.
struct Files {
    storage: &'static bwrapi_casc::Storage,
    kept: Vec<(String, Arc<Vec<u8>>)>,
}

impl Files {
    fn new(storage: &'static bwrapi_casc::Storage) -> Self {
        Self { storage, kept: Vec::new() }
    }

    fn get(&mut self, name: &str) -> Result<Arc<Vec<u8>>, PictureError> {
        if let Some((_, bytes)) = self.kept.iter().find(|(known, _)| known == name) {
            return Ok(Arc::clone(bytes));
        }
        let bytes = Arc::new(self.storage.read(name).map_err(|error| PictureError::Missing(format!("{name}: {error}")))?);
        self.kept.insert(0, (name.to_owned(), Arc::clone(&bytes)));
        self.kept.truncate(KEPT_FILES);
        Ok(bytes)
    }
}

/// One decoded picture: `width * height` RGBA8 pixels, top row first, straight alpha.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub(crate) mod kind {
    /// Command card icons; a unit type's icon is the frame with its unit type id.
    pub(crate) const COMMAND_ICON: u32 = 1;
    /// Status wireframes of one selected unit, one frame per unit type id.
    pub(crate) const WIREFRAME: u32 = 2;
    /// Group selection wireframes.
    pub(crate) const GROUP_WIREFRAME: u32 = 3;
    /// Wireframes of units inside a transport.
    pub(crate) const TRANSPORT_WIREFRAME: u32 = 4;
    /// Sprite frames without team color; the id is `image id << 16 | frame`.
    pub(crate) const UNIT_IMAGE: u32 = 5;
}

#[derive(Debug)]
pub enum PictureError {
    UnknownKind(u32),
    NoSuchFrame {
        id: u32,
        frames: usize,
    },
    /// The game data has none of the files for this kind, or holds them in a format this build does not read.
    Unsupported(String),
    /// The game data has no file of this name.
    Missing(String),
    OutOfMemory,
}

impl PictureError {
    /// Whether the data holds no picture of the id asked for, as opposed to a picture it could not give.
    pub fn no_such_picture(&self) -> bool {
        matches!(self, PictureError::UnknownKind(_) | PictureError::NoSuchFrame { .. })
    }
}

impl fmt::Display for PictureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PictureError::UnknownKind(kind) => write!(f, "picture kind {kind} is not known"),
            PictureError::NoSuchFrame { id, frames } => write!(f, "picture {id} is past the {frames} frames of its file"),
            PictureError::Unsupported(why) => write!(f, "the game data has no picture this build reads: {why}"),
            PictureError::Missing(why) => write!(f, "the game data has no such file: {why}"),
            PictureError::OutOfMemory => write!(f, "not enough memory for the picture"),
        }
    }
}

impl std::error::Error for PictureError {}

/// Which of the game's art a picture is read in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Art {
    Sd,
    /// The HD art: the half-size files when their picture is at least `at_least` pixels on its longer side, else the
    /// full-size ones; `None` reads the full-size ones.
    Hd {
        at_least: Option<usize>,
    },
}

const SD: &str = "SD/";
const HALF_HD: &str = "HD2/";
const FULL_HD: &str = "";

/// The picture `read` gives from the folder of the art asked for, or from another when the data lacks its file:
/// the other HD size, then the other art.
fn by_art(art: Art, mut read: impl FnMut(&str) -> Result<Picture, PictureError>) -> Result<Picture, PictureError> {
    let mut missing = Vec::new();
    let mut first = |folders: &[&str]| {
        for folder in folders {
            match read(folder) {
                Err(PictureError::Missing(why)) => missing.push(why),
                found => return Some(found),
            }
        }
        None
    };
    let found = match art {
        Art::Sd => first(&[SD, HALF_HD, FULL_HD]),
        Art::Hd { at_least: None } => first(&[FULL_HD, HALF_HD, SD]),
        Art::Hd { at_least: Some(side) } => match first(&[HALF_HD]) {
            Some(Ok(half)) if half.width.max(half.height) < side => Some(first(&[FULL_HD]).and_then(Result::ok).map_or(Ok(half), Ok)),
            None => first(&[FULL_HD, SD]),
            found => found,
        },
    };
    found.unwrap_or_else(|| Err(PictureError::Unsupported(missing.join("; "))))
}

fn read(files: &mut Files, kind: u32, id: u32, art: Art) -> Result<Picture, PictureError> {
    let path = match kind {
        kind::COMMAND_ICON => "unit/cmdicons/cmdicons.dds.grp",
        kind::WIREFRAME => "unit/wirefram/wirefram.dds.grp",
        kind::GROUP_WIREFRAME => "unit/wirefram/grpwire.dds.grp",
        kind::TRANSPORT_WIREFRAME => "unit/wirefram/tranwire.dds.grp",
        kind::UNIT_IMAGE => return read_unit_image(files, id, art),
        _ => return Err(PictureError::UnknownKind(kind)),
    };
    by_art(art, |folder| dds_grp_frame(&files.get(&format!("{folder}{path}"))?, id))
}

const SD_ANIM: &str = "SD/mainSD.anim";

fn read_unit_image(files: &mut Files, id: u32, art: Art) -> Result<Picture, PictureError> {
    let (image, frame) = ((id >> 16) as u16, id as u16);
    let hd_file = |files: &mut Files, folder: &str, image: u16| files.get(&format!("{folder}anim/main_{image:03}.anim"));
    by_art(art, |folder| {
        if folder != SD {
            return image_anim_frame(&hd_file(files, folder, image)?, frame);
        }
        let sd = files.get(SD_ANIM)?;
        // Images that reuse another image's frames have no HD file; the SD file names the image they reuse.
        let reused = reused_image(&sd, image)?;
        if art != Art::Sd && reused != image {
            let hd = by_art(art, |folder| {
                if folder == SD {
                    Err(PictureError::Missing(SD_ANIM.to_owned()))
                } else {
                    image_anim_frame(&hd_file(files, folder, reused)?, frame)
                }
            });
            if hd.is_ok() {
                return hd;
            }
        }
        sd_anim_frame(&sd, reused, frame)
    })
}

const DDS_GRP_HEADER_BYTES: usize = 8;
const DDS_GRP_FRAME_HEADER_BYTES: usize = 12;
const DDS_HEADER_BYTES: usize = 128;

/// Frame `id` of a DDS-in-GRP container: `u32 file size, u16 frames, u16 version`, then per frame `u32, u16 width, u16 height, u32 size` and a DDS file of `size` bytes.
fn dds_grp_frame(file: &[u8], id: u32) -> Result<Picture, PictureError> {
    let frames = usize::from(u16_at(file, 4).ok_or_else(|| damaged("container header"))?);
    let index = usize::try_from(id).ok().filter(|&i| i < frames).ok_or(PictureError::NoSuchFrame { id, frames })?;
    let mut offset = DDS_GRP_HEADER_BYTES;
    let frame_size = |offset: usize| u32_at(file, offset.checked_add(8)?).map(|size| size as usize);
    for _ in 0..index {
        let next = frame_size(offset).and_then(|size| offset.checked_add(DDS_GRP_FRAME_HEADER_BYTES)?.checked_add(size));
        offset = next.filter(|next| *next <= file.len()).ok_or_else(|| damaged("frame header"))?;
    }
    let size = frame_size(offset).ok_or_else(|| damaged("frame header"))?;
    let start = offset + DDS_GRP_FRAME_HEADER_BYTES;
    let dds = start.checked_add(size).and_then(|end| file.get(start..end)).ok_or_else(|| damaged("frame size"))?;
    let (width, height) = dds_size(dds)?;
    decode_dds(dds, Rect { x: 0, y: 0, width, height })
}

/// `ANIM` files: `"ANIM", u8 scale, u8, u16, u16 layers, u16 entries`, ten 32-byte layer names, then the entries.
const ANIM_HEADER_BYTES: usize = 12 + 10 * 32;
const ANIM_ENTRY_HEADER_BYTES: usize = 12;
const ANIM_FRAME_BYTES: usize = 16;
/// Per-image HD files give frame rectangles in pixels of the full-size HD texture, whose scale byte is this.
const FULL_HD_SCALE: u8 = 4;

enum AnimEntry {
    /// Offset of the frame table and of the first layer (diffuse) record.
    Frames(usize),
    /// Reuses the frames of another image.
    Same(u16),
}

/// The SD file holds every image; a `u32` offset per image follows the header.
fn anim_table_entry(file: &[u8], image: u16) -> Result<usize, PictureError> {
    anim_header(file)?;
    let entries = u16_at(file, 10).ok_or_else(|| damaged("anim header"))?;
    if image >= entries {
        return Err(PictureError::NoSuchFrame { id: u32::from(image) << 16, frames: usize::from(entries) });
    }
    Ok(u32_at(file, ANIM_HEADER_BYTES + usize::from(image) * 4).ok_or_else(|| damaged("anim entry table"))? as usize)
}

/// An entry: `u16 frames` (0 then `u16` image it reuses), `u16, u16 width, u16 height, u32 frame table`, then per layer `u32 offset, u32 size, u16 width, u16 height`.
fn anim_entry(file: &[u8], at: usize) -> AnimEntry {
    match (u16_at(file, at), u16_at(file, at + 2)) {
        (Some(0), Some(other)) => AnimEntry::Same(other),
        _ => AnimEntry::Frames(at),
    }
}

fn anim_header(file: &[u8]) -> Result<u8, PictureError> {
    match file.get(..5) {
        Some([b'A', b'N', b'I', b'M', scale]) if *scale > 0 => Ok(*scale),
        _ => Err(damaged("anim header")),
    }
}

/// The image whose frames the SD file holds for `image`: itself, or the one it reuses.
fn reused_image(file: &[u8], image: u16) -> Result<u16, PictureError> {
    let mut image = image;
    for _ in 0..=u16::MAX {
        match anim_entry(file, anim_table_entry(file, image)?) {
            AnimEntry::Same(other) => image = other,
            AnimEntry::Frames(_) => return Ok(image),
        }
    }
    Err(damaged("anim images reuse each other"))
}

fn sd_anim_frame(file: &[u8], image: u16, frame: u16) -> Result<Picture, PictureError> {
    anim_frame(file, anim_table_entry(file, reused_image(file, image)?)?, frame, 1)
}

/// A per-image HD file holds one entry right after the header.
fn image_anim_frame(file: &[u8], frame: u16) -> Result<Picture, PictureError> {
    let scale = anim_header(file)?;
    match anim_entry(file, ANIM_HEADER_BYTES) {
        AnimEntry::Frames(at) => anim_frame(file, at, frame, usize::from(FULL_HD_SCALE / scale.min(FULL_HD_SCALE))),
        AnimEntry::Same(_) => Err(damaged("HD anim entry")),
    }
}

/// Frame table rows: `u16 x, u16 y, i16 x offset, i16 y offset, u16 width, u16 height, u32`.
fn anim_frame(file: &[u8], at: usize, frame: u16, divisor: usize) -> Result<Picture, PictureError> {
    let frames = usize::from(u16_at(file, at).ok_or_else(|| damaged("anim entry"))?);
    if usize::from(frame) >= frames {
        return Err(PictureError::NoSuchFrame { id: u32::from(frame), frames });
    }
    let table = u32_at(file, at + 8).ok_or_else(|| damaged("anim entry"))? as usize;
    let row = table.checked_add(usize::from(frame) * ANIM_FRAME_BYTES).ok_or_else(|| damaged("anim frame table"))?;
    let value = |i: usize| {
        let at = row.checked_add(i * 2).ok_or_else(|| damaged("anim frame table"))?;
        u16_at(file, at).map(|v| usize::from(v) / divisor).ok_or_else(|| damaged("anim frame table"))
    };
    let rect = Rect { x: value(0)?, y: value(1)?, width: value(4)?, height: value(5)? };
    let layer = at + ANIM_ENTRY_HEADER_BYTES;
    let (offset, size) =
        (u32_at(file, layer).ok_or_else(|| damaged("anim layer"))? as usize, u32_at(file, layer + 4).ok_or_else(|| damaged("anim layer"))? as usize);
    let dds = offset.checked_add(size).and_then(|end| file.get(offset..end)).ok_or_else(|| damaged("anim layer"))?;
    decode_dds(dds, rect)
}

type BlockDecoder = fn(&[u8], &mut [[u8; 4]; 16]);

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

fn dds_size(dds: &[u8]) -> Result<(usize, usize), PictureError> {
    if dds.get(..4) != Some(b"DDS ") || dds.len() < DDS_HEADER_BYTES {
        return Err(damaged("DDS header"));
    }
    Ok((u32_at(dds, 16).unwrap_or(0) as usize, u32_at(dds, 12).unwrap_or(0) as usize))
}

/// `rect` of a DDS file with one BC1, BC2 or BC3 surface; only its first mip level is read.
fn decode_dds(dds: &[u8], rect: Rect) -> Result<Picture, PictureError> {
    let (width, height) = dds_size(dds)?;
    if rect.x + rect.width > width || rect.y + rect.height > height {
        return Err(damaged("frame rectangle"));
    }
    if rect.width > LARGEST || rect.height > LARGEST {
        return Err(PictureError::Unsupported(format!("a picture of {} by {} pixels, above {LARGEST} on a side", rect.width, rect.height)));
    }
    let (block, block_bytes): (BlockDecoder, usize) = match &dds[84..88] {
        b"DXT1" => (decode_bc1, 8),
        b"DXT2" | b"DXT3" => (decode_bc2, 16),
        b"DXT4" | b"DXT5" => (decode_bc3, 16),
        other => return Err(PictureError::Unsupported(format!("DDS format {:?}", String::from_utf8_lossy(other)))),
    };
    decode_blocks(&dds[DDS_HEADER_BYTES..], width, height, rect, block_bytes, block)
}

fn decode_blocks(data: &[u8], width: usize, height: usize, rect: Rect, block_bytes: usize, block: BlockDecoder) -> Result<Picture, PictureError> {
    let (blocks_x, blocks_y) = (width.div_ceil(4), height.div_ceil(4));
    let surface = blocks_x.checked_mul(blocks_y).and_then(|blocks| blocks.checked_mul(block_bytes));
    if surface.is_none_or(|surface| data.len() < surface) {
        return Err(damaged("DDS surface size"));
    }
    let len = rect.width.checked_mul(rect.height).and_then(|pixels| pixels.checked_mul(4)).ok_or(PictureError::OutOfMemory)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(len).map_err(|_| PictureError::OutOfMemory)?;
    rgba.resize(len, 0);
    let mut texels = [[0; 4]; 16];
    for by in rect.y / 4..(rect.y + rect.height).div_ceil(4) {
        for bx in rect.x / 4..(rect.x + rect.width).div_ceil(4) {
            let start = (by * blocks_x + bx) * block_bytes;
            block(&data[start..start + block_bytes], &mut texels);
            for (t, texel) in texels.iter().enumerate() {
                let (x, y) = (bx * 4 + t % 4, by * 4 + t / 4);
                if (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y) {
                    let at = ((y - rect.y) * rect.width + x - rect.x) * 4;
                    rgba[at..at + 4].copy_from_slice(texel);
                }
            }
        }
    }
    Ok(Picture { width: rect.width, height: rect.height, rgba })
}

fn rgb565(color: u16) -> [u16; 3] {
    let (r, g, b) = (color >> 11, (color >> 5) & 0x3f, color & 0x1f);
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

fn mix(a: [u16; 3], b: [u16; 3], wa: u16, wb: u16) -> [u8; 4] {
    let channel = |i: usize| ((a[i] * wa + b[i] * wb) / (wa + wb)) as u8;
    [channel(0), channel(1), channel(2), 255]
}

/// The four colors of a BC color block; `three_color` lets `c0 <= c1` select the three-color mode with transparent black.
fn color_block(bytes: &[u8], three_color: bool, texels: &mut [[u8; 4]; 16]) {
    let (c0, c1) = (u16::from_le_bytes([bytes[0], bytes[1]]), u16::from_le_bytes([bytes[2], bytes[3]]));
    let (a, b) = (rgb565(c0), rgb565(c1));
    let palette = if three_color && c0 <= c1 {
        [mix(a, b, 1, 0), mix(a, b, 0, 1), mix(a, b, 1, 1), [0; 4]]
    } else {
        [mix(a, b, 1, 0), mix(a, b, 0, 1), mix(a, b, 2, 1), mix(a, b, 1, 2)]
    };
    let indices = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    for (t, texel) in texels.iter_mut().enumerate() {
        *texel = palette[(indices >> (t * 2) & 3) as usize];
    }
}

fn decode_bc1(bytes: &[u8], texels: &mut [[u8; 4]; 16]) {
    color_block(bytes, true, texels);
}

fn decode_bc2(bytes: &[u8], texels: &mut [[u8; 4]; 16]) {
    color_block(&bytes[8..], false, texels);
    let alpha = u64::from_le_bytes(bytes[..8].try_into().unwrap());
    for (t, texel) in texels.iter_mut().enumerate() {
        texel[3] = ((alpha >> (t * 4)) & 0xf) as u8 * 17;
    }
}

fn decode_bc3(bytes: &[u8], texels: &mut [[u8; 4]; 16]) {
    color_block(&bytes[8..], false, texels);
    let (a0, a1) = (u16::from(bytes[0]), u16::from(bytes[1]));
    let between = |steps: u16, i: u16| ((steps - i) * a0 + i * a1) / steps;
    let alphas = if a0 > a1 {
        [a0, a1, between(7, 1), between(7, 2), between(7, 3), between(7, 4), between(7, 5), between(7, 6)]
    } else {
        [a0, a1, between(5, 1), between(5, 2), between(5, 3), between(5, 4), 0, 255]
    };
    let mut index_bytes = [0; 8];
    index_bytes[..6].copy_from_slice(&bytes[2..8]);
    let indices = u64::from_le_bytes(index_bytes);
    for (t, texel) in texels.iter_mut().enumerate() {
        texel[3] = alphas[(indices >> (t * 3) & 7) as usize] as u8;
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn damaged(what: &str) -> PictureError {
    PictureError::Unsupported(format!("damaged {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u16 = 0xf800;
    const BLUE: u16 = 0x001f;

    fn bc1(c0: u16, c1: u16, indices: u32) -> Vec<u8> {
        [c0.to_le_bytes(), c1.to_le_bytes()].concat().into_iter().chain(indices.to_le_bytes()).collect()
    }

    fn dds(width: u32, height: u32, fourcc: &[u8; 4], surface: &[u8]) -> Vec<u8> {
        let mut file = vec![0; DDS_HEADER_BYTES];
        file[..4].copy_from_slice(b"DDS ");
        file[12..16].copy_from_slice(&height.to_le_bytes());
        file[16..20].copy_from_slice(&width.to_le_bytes());
        file[84..88].copy_from_slice(fourcc);
        file.extend_from_slice(surface);
        file
    }

    fn pixel(picture: &Picture, x: usize, y: usize) -> [u8; 4] {
        let at = (y * picture.width + x) * 4;
        picture.rgba[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_tinted_picture_covers_by_its_brightness_over_white() {
        let mut picture = Picture { width: 3, height: 1, rgba: vec![128, 128, 128, 255, 64, 32, 0, 255, 255, 255, 255, 0] };
        tint(&mut picture);
        assert_eq!(picture.rgba, [255, 255, 255, 255, 255, 255, 255, 127, 255, 255, 255, 0]);
    }

    #[test]
    fn bc1_four_color_block() {
        let mut texels = [[0; 4]; 16];
        decode_bc1(&bc1(RED, BLUE, 0b11_10_01_00), &mut texels);
        assert_eq!(texels[..4], [[255, 0, 0, 255], [0, 0, 255, 255], [170, 0, 85, 255], [85, 0, 170, 255]]);
        assert_eq!(texels[4], [255, 0, 0, 255]);
    }

    #[test]
    fn bc1_three_color_block_has_transparent_black() {
        let mut texels = [[0; 4]; 16];
        decode_bc1(&bc1(BLUE, RED, 0b11_10), &mut texels);
        assert_eq!(texels[..3], [[127, 0, 127, 255], [0; 4], [0, 0, 255, 255]]);
    }

    #[test]
    fn bc3_alpha_modes() {
        let mut block = vec![255, 0];
        block.extend_from_slice(&[0b010_001_000, 0, 0, 0, 0, 0]);
        block.extend(bc1(RED, RED, 0));
        let mut texels = [[0; 4]; 16];
        decode_bc3(&block, &mut texels);
        assert_eq!([texels[0][3], texels[1][3], texels[2][3]], [255, 0, 218]);
        let indices: u64 = 6 | 7 << 3;
        block[..2].copy_from_slice(&[0, 255]);
        block[2..8].copy_from_slice(&indices.to_le_bytes()[..6]);
        decode_bc3(&block, &mut texels);
        assert_eq!([texels[0][3], texels[1][3], texels[2][3]], [0, 255, 0]);
    }

    #[test]
    fn bc2_alpha_nibbles() {
        let mut block = 0xf0u64.to_le_bytes().to_vec();
        block.extend(bc1(BLUE, RED, 0));
        let mut texels = [[0; 4]; 16];
        decode_bc2(&block, &mut texels);
        assert_eq!(texels[0], [0, 0, 255, 0]);
        assert_eq!(texels[1][3], 255);
    }

    fn dds_grp(frames: &[Vec<u8>]) -> Vec<u8> {
        let mut file = vec![0; DDS_GRP_HEADER_BYTES];
        file[4..6].copy_from_slice(&(frames.len() as u16).to_le_bytes());
        for frame in frames {
            file.extend_from_slice(&[0; 8]);
            file.extend_from_slice(&(frame.len() as u32).to_le_bytes());
            file.extend_from_slice(frame);
        }
        file
    }

    #[test]
    fn dds_grp_frames_are_cropped_to_their_size() {
        let red = dds(4, 4, b"DXT1", &bc1(RED, RED, 0));
        let blocks: Vec<u8> = [bc1(BLUE, BLUE, 0), bc1(RED, RED, 0), bc1(RED, RED, 0), bc1(RED, RED, 0)].concat();
        let odd = dds(6, 5, b"DXT1", &blocks);
        let file = dds_grp(&[red, odd]);
        let picture = dds_grp_frame(&file, 1).unwrap();
        assert_eq!((picture.width, picture.height, picture.rgba.len()), (6, 5, 6 * 5 * 4));
        assert_eq!(pixel(&picture, 3, 3), [0, 0, 255, 255]);
        assert_eq!(pixel(&picture, 4, 0), [255, 0, 0, 255]);
        assert!(matches!(dds_grp_frame(&file, 2), Err(PictureError::NoSuchFrame { id: 2, frames: 2 })));
    }

    #[test]
    fn unknown_dds_format_is_unsupported() {
        let file = dds_grp(&[dds(4, 4, b"ATI2", &[0; 16])]);
        assert!(matches!(dds_grp_frame(&file, 0), Err(PictureError::Unsupported(_))));
    }

    /// Frame table rows and the diffuse DDS of an entry, or the image it reuses.
    type AnimTestEntry = Result<(Vec<[u16; 6]>, Vec<u8>), u16>;

    /// An anim file; `with_table` writes the SD file's entry offset table after the header.
    fn anim(scale: u8, entries: &[AnimTestEntry], with_table: bool) -> Vec<u8> {
        let mut file = vec![0; ANIM_HEADER_BYTES];
        file[..4].copy_from_slice(b"ANIM");
        file[4] = scale;
        file[8..10].copy_from_slice(&1u16.to_le_bytes());
        file[10..12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        let table = file.len();
        if with_table {
            file.resize(table + entries.len() * 4, 0);
        }
        for (i, entry) in entries.iter().enumerate() {
            let at = file.len();
            if with_table {
                file[table + i * 4..table + i * 4 + 4].copy_from_slice(&(at as u32).to_le_bytes());
            }
            match entry {
                Err(other) => file.extend([0, 0].into_iter().chain(other.to_le_bytes()).chain([0; 8])),
                Ok((rows, dds)) => {
                    let layer_at = (at + ANIM_ENTRY_HEADER_BYTES + 12) as u32;
                    let table_at = layer_at + dds.len() as u32;
                    file.extend((rows.len() as u16).to_le_bytes());
                    file.extend([0xff, 0xff, 0, 0, 0, 0]);
                    file.extend(table_at.to_le_bytes());
                    file.extend(layer_at.to_le_bytes());
                    file.extend((dds.len() as u32).to_le_bytes());
                    file.extend([0; 4]);
                    file.extend_from_slice(dds);
                    for [x, y, x_offset, y_offset, width, height] in rows {
                        for value in [x, y, x_offset, y_offset, width, height] {
                            file.extend(value.to_le_bytes());
                        }
                        file.extend([0; 4]);
                    }
                }
            }
        }
        file
    }

    #[test]
    fn sd_anim_frame_reads_its_rectangle_and_follows_reused_images() {
        let atlas = dds(8, 4, b"DXT1", &[bc1(BLUE, BLUE, 0), bc1(RED, RED, 0)].concat());
        let file = anim(1, &[Ok((vec![[0, 0, 0, 0, 4, 4], [4, 1, 0, 0, 3, 2]], atlas)), Err(0)], true);
        let picture = sd_anim_frame(&file, 1, 1).unwrap();
        assert_eq!((picture.width, picture.height), (3, 2));
        assert!(picture.rgba.chunks(4).all(|p| p == [255, 0, 0, 255]));
        assert_eq!(pixel(&sd_anim_frame(&file, 0, 0).unwrap(), 0, 0), [0, 0, 255, 255]);
        assert!(matches!(sd_anim_frame(&file, 0, 2), Err(PictureError::NoSuchFrame { id: 2, frames: 2 })));
        assert!(matches!(sd_anim_frame(&file, 2, 0), Err(PictureError::NoSuchFrame { .. })));
    }

    #[test]
    fn image_anim_frame_scales_full_hd_rectangles() {
        let atlas = dds(8, 4, b"DXT1", &[bc1(BLUE, BLUE, 0), bc1(RED, RED, 0)].concat());
        let file = anim(2, &[Ok((vec![[8, 0, 0, 0, 8, 8]], atlas))], false);
        let picture = image_anim_frame(&file, 0).unwrap();
        assert_eq!((picture.width, picture.height), (4, 4));
        assert!(picture.rgba.chunks(4).all(|p| p == [255, 0, 0, 255]));
    }

    #[test]
    fn rectangles_past_the_texture_are_rejected() {
        let atlas = dds(4, 4, b"DXT1", &bc1(RED, RED, 0));
        assert!(matches!(decode_dds(&atlas, Rect { x: 2, y: 0, width: 4, height: 4 }), Err(PictureError::Unsupported(_))));
    }

    #[test]
    fn cut_files_and_sizes_past_the_bytes_are_rejected() {
        let huge = dds(u32::MAX, u32::MAX, b"DXT5", &[0; 16]);
        assert!(matches!(decode_dds(&huge, Rect { x: 0, y: 0, width: 4, height: 4 }), Err(PictureError::Unsupported(_))));
        let wide = dds(1 << 20, 4, b"DXT1", &[0; 8]);
        assert!(matches!(decode_dds(&wide, Rect { x: 0, y: 0, width: 1 << 20, height: 4 }), Err(PictureError::Unsupported(_))));
        let mut file = dds_grp(&[dds(4, 4, b"DXT1", &bc1(RED, RED, 0)), dds(4, 4, b"DXT1", &bc1(RED, RED, 0))]);
        file[DDS_GRP_HEADER_BYTES + 8..DDS_GRP_HEADER_BYTES + 12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(dds_grp_frame(&file, 1), Err(PictureError::Unsupported(_))));
        let mut cut = dds_grp(&[dds(4, 4, b"DXT1", &bc1(RED, RED, 0))]);
        cut.truncate(cut.len() - 1);
        assert!(matches!(dds_grp_frame(&cut, 0), Err(PictureError::Unsupported(_))));
        let atlas = dds(8, 4, b"DXT1", &[bc1(BLUE, BLUE, 0), bc1(RED, RED, 0)].concat());
        let mut far = anim(1, &[Ok((vec![[0, 0, 0, 0, 4, 4]], atlas))], true);
        let entry = u32::from_le_bytes(far[ANIM_HEADER_BYTES..ANIM_HEADER_BYTES + 4].try_into().unwrap()) as usize;
        far[entry + 8..entry + 12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(sd_anim_frame(&far, 0, 0), Err(PictureError::Unsupported(_))));
    }

    fn square(side: usize) -> Picture {
        Picture { width: side, height: side, rgba: vec![255; side * side * 4] }
    }

    /// The folders `by_art` asked for, and the side of what it gave.
    fn asked(art: Art, held: &[(&str, usize)]) -> (Vec<String>, Option<usize>) {
        let mut folders = Vec::new();
        let picture = by_art(art, |folder| {
            folders.push(folder.to_owned());
            held.iter().find(|(known, _)| *known == folder).map(|(_, side)| square(*side)).ok_or_else(|| PictureError::Missing(folder.to_owned()))
        });
        (folders, picture.ok().map(|picture| picture.width))
    }

    #[test]
    fn hd_art_reads_the_half_size_file_when_it_is_large_enough_and_the_full_size_one_otherwise() {
        let all = [(SD, 32), (HALF_HD, 64), (FULL_HD, 128)];
        assert_eq!(asked(Art::Hd { at_least: Some(48) }, &all), (vec![HALF_HD.to_owned()], Some(64)));
        assert_eq!(asked(Art::Hd { at_least: Some(96) }, &all), (vec![HALF_HD.to_owned(), FULL_HD.to_owned()], Some(128)));
        assert_eq!(
            asked(Art::Hd { at_least: Some(96) }, &all[..2]),
            (vec![HALF_HD.to_owned(), FULL_HD.to_owned()], Some(64)),
            "the half size is the largest held"
        );
        assert_eq!(asked(Art::Hd { at_least: None }, &all), (vec![FULL_HD.to_owned()], Some(128)));
        assert_eq!(asked(Art::Hd { at_least: Some(0) }, &all[..1]), (vec![HALF_HD.to_owned(), FULL_HD.to_owned(), SD.to_owned()], Some(32)));
        assert_eq!(asked(Art::Sd, &all), (vec![SD.to_owned()], Some(32)));
        assert_eq!(asked(Art::Sd, &all[1..]), (vec![SD.to_owned(), HALF_HD.to_owned()], Some(64)));
        assert!(matches!(by_art(Art::Sd, |folder| Err(PictureError::Missing(folder.to_owned()))), Err(PictureError::Unsupported(_))));
    }

    #[test]
    fn a_damaged_half_size_picture_is_not_passed_over_for_another_folder() {
        let picture = by_art(Art::Hd { at_least: Some(10) }, |folder| match folder {
            HALF_HD => Err(damaged("DDS header")),
            _ => Ok(square(4)),
        });
        assert!(matches!(picture, Err(PictureError::Unsupported(_))));
    }

    #[test]
    fn a_fitted_picture_averages_the_area_of_each_pixel_by_alpha() {
        let red = [255, 0, 0, 255];
        let clear_blue = [0, 0, 255, 0];
        let picture = Picture { width: 4, height: 2, rgba: [red, clear_blue, red, red, red, clear_blue, red, red].concat() };
        let fitted = fit(picture, 2).unwrap();
        assert_eq!((fitted.width, fitted.height), (2, 1));
        assert_eq!(fitted.rgba, [255, 0, 0, 128, 255, 0, 0, 255]);
        let thirds = fit(Picture { width: 3, height: 1, rgba: [[0, 0, 0, 255], [90, 90, 90, 255], [180, 180, 180, 255]].concat() }, 2).unwrap();
        assert_eq!(thirds.rgba, [30, 30, 30, 255, 150, 150, 150, 255]);
        assert_eq!(fit(square(5), 8).unwrap().width, 5);
        assert_eq!(fit(square(5), 0).unwrap().width, 5);
        let tall = fit(Picture { width: 2, height: 128, rgba: vec![9; 2 * 128 * 4] }, 32).unwrap();
        assert_eq!((tall.width, tall.height), (1, 32));
    }

    #[test]
    fn a_picture_the_game_data_cannot_give_fails_and_leaves_with_its_image() {
        let owner = 0x5eed_7000;
        want(owner, 3, kind::COMMAND_ICON, 0, 0);
        let started = std::time::Instant::now();
        while state(owner, 3) != Some(image_state::FAILED) {
            assert!(started.elapsed() < Duration::from_secs(5), "{:?}", state(owner, 3));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(state(owner, 4), None);
        forget(owner, None);
        assert_eq!(state(owner, 3), None);
    }
}
