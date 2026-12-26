//! DirectWrite through its COM vtables: the system font collection and its fallback, font faces, and the coverage of
//! one glyph.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

use crate::gpu::d3d::{export, Com, Raw};

macro_rules! call {
    ($this:expr, $index:expr, fn($($ty:ty),*) -> $ret:ty $(, $arg:expr)*) => {{
        let this: Raw = $this;
        let entry = *(*(this as *const *const usize)).add($index);
        let function = std::mem::transmute::<usize, unsafe extern "system" fn(Raw $(, $ty)*) -> $ret>(entry);
        function(this $(, $arg)*)
    }};
}

const IID_UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_FACTORY2: GUID = GUID::from_u128(0x0439fc60_ca44_4994_8dee_3a9af7b732ec);
const IID_FACTORY5: GUID = GUID::from_u128(0x958db99a_be2a_4f09_af7d_65189803d1d3);
const IID_FONT_FACE1: GUID = GUID::from_u128(0xa71efdb4_9fdb_4838_ad90_cfc3be8c3daf);
const IID_ANALYSIS_SOURCE: GUID = GUID::from_u128(0x688e1a58_5094_47c8_adc8_fbcea60ae92b);

const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as HRESULT;
const E_FAIL: HRESULT = 0x8000_4005_u32 as HRESULT;

const FACTORY_SHARED: u32 = 0;
const STRETCH_NORMAL: u32 = 5;
pub(super) const STYLE_NORMAL: u32 = 0;
pub(super) const STYLE_ITALIC: u32 = 2;
pub(super) const SIMULATE_BOLD: u32 = 1;
pub(super) const SIMULATE_OBLIQUE: u32 = 2;
const RENDER_NATURAL_SYMMETRIC: u32 = 5;
const MEASURE_NATURAL: u32 = 0;
pub(super) const GRID_FIT_DEFAULT: u32 = 0;
const ANTIALIAS_GRAYSCALE: u32 = 1;
const TEXTURE_ALIASED: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FontMetrics {
    pub units_per_em: u16,
    pub ascent: u16,
    pub descent: u16,
    pub line_gap: i16,
    cap_height: u16,
    x_height: u16,
    underline_position: i16,
    underline_thickness: u16,
    strikethrough_position: i16,
    strikethrough_thickness: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GlyphMetrics {
    left_side_bearing: i32,
    advance_width: u32,
    right_side_bearing: i32,
    top_side_bearing: i32,
    advance_height: u32,
    bottom_side_bearing: i32,
    vertical_origin_y: i32,
}

#[repr(C)]
struct GlyphRun {
    face: Raw,
    em: f32,
    count: u32,
    indices: *const u16,
    advances: *const f32,
    offsets: *const c_void,
    sideways: i32,
    bidi_level: u32,
}

fn succeeded(result: HRESULT) -> bool {
    result >= 0
}

unsafe fn out(result: HRESULT, raw: Raw) -> Option<Com> {
    if succeeded(result) {
        unsafe { Com::take(raw) }
    } else {
        None
    }
}

/// The shared DirectWrite factory, the system's fonts and its fallback, the user's locale, which picks among the fonts
/// that hold a character, and the loader of font files held in memory (Windows 10 1703 and later).
pub(super) struct Writer {
    factory: Com,
    collection: Com,
    fallback: Option<Com>,
    locale: Vec<u16>,
    memory_files: Option<Com>,
}

/// A font file held in memory and the type of the faces in it.
pub(super) struct FontFile {
    file: Com,
    face_type: u32,
}

/// `None` where DirectWrite 2 (Windows 8.1) is missing.
pub(super) fn writer() -> Option<&'static Writer> {
    static WRITER: OnceLock<Option<Writer>> = OnceLock::new();
    WRITER.get_or_init(Writer::new).as_ref()
}

type CreateFactory = unsafe extern "system" fn(u32, *const GUID, *mut Raw) -> HRESULT;

/// Lines of `width` bytes, top row first, and where the top-left pixel lies from the glyph's origin.
pub(super) struct Coverage {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Writer {
    fn new() -> Option<Self> {
        let function = export("dwrite.dll", c"DWriteCreateFactory");
        if function == 0 {
            return None;
        }
        unsafe {
            let create = std::mem::transmute::<usize, CreateFactory>(function);
            let mut raw = null_mut();
            let factory = out(create(FACTORY_SHARED, &IID_FACTORY2, &mut raw), raw)?;
            let mut raw = null_mut();
            let collection = out(call!(factory.raw(), 3, fn(*mut Raw, i32) -> HRESULT, &mut raw, 0), raw)?;
            let mut raw = null_mut();
            let fallback = out(call!(factory.raw(), 26, fn(*mut Raw) -> HRESULT, &mut raw), raw);
            let mut locale = vec![0u16; 85];
            let length = GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32);
            if length <= 1 {
                locale = "en-us".encode_utf16().collect();
            } else {
                locale.truncate(length as usize - 1);
            }
            locale.push(0);
            let memory_files = factory.query(&IID_FACTORY5).and_then(|factory5| {
                let mut raw = null_mut();
                let loader = out(call!(factory5.raw(), 44, fn(*mut Raw) -> HRESULT, &mut raw), raw)?;
                succeeded(call!(factory.raw(), 13, fn(Raw) -> HRESULT, loader.raw())).then_some(loader)
            });
            Some(Self { factory, collection, fallback, locale, memory_files })
        }
    }

    /// The face of the family `name` (NUL-terminated) closest to `weight` and `style`; `None` when no installed family
    /// has the name.
    pub(super) fn face(&self, name: &[u16], weight: u32, style: u32) -> Option<Com> {
        unsafe {
            let (mut index, mut exists) = (0u32, 0i32);
            let result = call!(self.collection.raw(), 5, fn(*const u16, *mut u32, *mut i32) -> HRESULT, name.as_ptr(), &mut index, &mut exists);
            if !succeeded(result) || exists == 0 {
                return None;
            }
            let mut raw = null_mut();
            let family = out(call!(self.collection.raw(), 4, fn(u32, *mut Raw) -> HRESULT, index, &mut raw), raw)?;
            let mut raw = null_mut();
            let result = call!(family.raw(), 7, fn(u32, u32, u32, *mut Raw) -> HRESULT, weight, STRETCH_NORMAL, style, &mut raw);
            font_face(&out(result, raw)?)
        }
    }

    /// A copy of the font file `bytes` for [`Writer::file_face`]; `None` when they are no font DirectWrite reads or this
    /// Windows cannot load fonts from memory.
    pub(super) fn file(&self, bytes: &[u8]) -> Option<FontFile> {
        let loader = self.memory_files.as_ref()?;
        unsafe {
            let mut raw = null_mut();
            let result = call!(
                loader.raw(),
                4,
                fn(Raw, *const u8, u32, Raw, *mut Raw) -> HRESULT,
                self.factory.raw(),
                bytes.as_ptr(),
                u32::try_from(bytes.len()).ok()?,
                null_mut(),
                &mut raw
            );
            let file = out(result, raw)?;
            let (mut supported, mut file_type, mut face_type, mut faces) = (0i32, 0u32, 0u32, 0u32);
            let result = call!(
                file.raw(),
                5,
                fn(*mut i32, *mut u32, *mut u32, *mut u32) -> HRESULT,
                &mut supported,
                &mut file_type,
                &mut face_type,
                &mut faces
            );
            (succeeded(result) && supported != 0 && faces > 0).then_some(FontFile { file, face_type })
        }
    }

    /// Face `index` of `file` (0 but in a collection), with the `SIMULATE_*` bits `simulations`.
    pub(super) fn file_face(&self, file: &FontFile, index: u32, simulations: u32) -> Option<Com> {
        let files = [file.file.raw()];
        let mut raw = null_mut();
        unsafe {
            let result = call!(
                self.factory.raw(),
                9,
                fn(u32, u32, *const Raw, u32, u32, *mut Raw) -> HRESULT,
                file.face_type,
                1,
                files.as_ptr(),
                index,
                simulations,
                &mut raw
            );
            out(result, raw)
        }
    }

    /// The face the system takes for the first character of `text` in place of the family `name` (NUL-terminated), and
    /// the scale its glyphs take to match the family's size; `None` when no installed font holds the character.
    pub(super) fn fallback(&self, text: &[u16], name: &[u16], weight: u32, style: u32) -> Option<(Com, f32)> {
        let fallback = self.fallback.as_ref()?;
        let mut source = Source { table: &SOURCE, text: text.as_ptr(), length: text.len() as u32, locale: self.locale.as_ptr() };
        let (mut mapped, mut font, mut scale) = (0u32, null_mut(), 1.0f32);
        unsafe {
            let result = call!(
                fallback.raw(),
                3,
                fn(*mut Source, u32, u32, Raw, *const u16, u32, u32, u32, *mut u32, *mut Raw, *mut f32) -> HRESULT,
                &mut source,
                0,
                text.len() as u32,
                self.collection.raw(),
                name.as_ptr(),
                weight,
                style,
                STRETCH_NORMAL,
                &mut mapped,
                &mut font,
                &mut scale
            );
            let font = out(result, font)?;
            Some((font_face(&font)?, if scale > 0.0 { scale } else { 1.0 }))
        }
    }

    /// The grayscale coverage of `glyph` of `face` at `em` pixels, its origin `x` pixels right of a pixel's left edge.
    pub(super) fn coverage(&self, face: &Com, em: f32, glyph: u16, x: f32, grid: u32) -> Option<Coverage> {
        let advance = 0.0f32;
        let run = GlyphRun { face: face.raw(), em, count: 1, indices: &glyph, advances: &advance, offsets: null(), sideways: 0, bidi_level: 0 };
        unsafe {
            let mut raw = null_mut();
            let result = call!(
                self.factory.raw(),
                30,
                fn(*const GlyphRun, *const c_void, u32, u32, u32, u32, f32, f32, *mut Raw) -> HRESULT,
                &run,
                null(),
                RENDER_NATURAL_SYMMETRIC,
                MEASURE_NATURAL,
                grid,
                ANTIALIAS_GRAYSCALE,
                x,
                0.0,
                &mut raw
            );
            let analysis = out(result, raw)?;
            let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if !succeeded(call!(analysis.raw(), 3, fn(u32, *mut RECT) -> HRESULT, TEXTURE_ALIASED, &mut rect)) {
                return None;
            }
            let (width, height) = ((rect.right - rect.left).max(0) as usize, (rect.bottom - rect.top).max(0) as usize);
            let mut pixels = Vec::new();
            if width > 0 && height > 0 {
                pixels.try_reserve_exact(width * height).ok()?;
                pixels.resize(width * height, 0);
                let result = call!(
                    analysis.raw(),
                    4,
                    fn(u32, *const RECT, *mut u8, u32) -> HRESULT,
                    TEXTURE_ALIASED,
                    &rect,
                    pixels.as_mut_ptr(),
                    pixels.len() as u32
                );
                if !succeeded(result) {
                    return None;
                }
            }
            Some(Coverage { left: rect.left, top: rect.top, width, height, pixels })
        }
    }
}

fn font_face(font: &Com) -> Option<Com> {
    let mut raw = null_mut();
    unsafe { out(call!(font.raw(), 13, fn(*mut Raw) -> HRESULT, &mut raw), raw) }
}

pub(super) fn metrics(face: &Com) -> FontMetrics {
    let mut metrics = FontMetrics::default();
    unsafe { call!(face.raw(), 8, fn(*mut FontMetrics) -> (), &mut metrics) };
    metrics
}

/// The glyph of `character`; 0 when the face has none.
pub(super) fn glyph_index(face: &Com, character: char) -> u16 {
    let (code, mut index) = (u32::from(character), 0u16);
    let result = unsafe { call!(face.raw(), 11, fn(*const u32, u32, *mut u16) -> HRESULT, &code, 1, &mut index) };
    if succeeded(result) {
        index
    } else {
        0
    }
}

/// The advance of each of `glyphs` in design units.
pub(super) fn advances(face: &Com, glyphs: &[u16]) -> Vec<u32> {
    let mut metrics = vec![GlyphMetrics::default(); glyphs.len()];
    if glyphs.is_empty() {
        return Vec::new();
    }
    let result = unsafe {
        call!(face.raw(), 10, fn(*const u16, u32, *mut GlyphMetrics, i32) -> HRESULT, glyphs.as_ptr(), glyphs.len() as u32, metrics.as_mut_ptr(), 0)
    };
    if !succeeded(result) {
        return vec![0; glyphs.len()];
    }
    metrics.iter().map(|metrics| metrics.advance_width).collect()
}

/// The face's kerning interface when it has kerning pairs.
pub(super) fn kerning_face(face: &Com) -> Option<Com> {
    let face1 = face.query(&IID_FONT_FACE1)?;
    let has = unsafe { call!(face1.raw(), 26, fn() -> i32) };
    (has != 0).then_some(face1)
}

/// How much the advance of each of `glyphs` changes by its pair with the next, in design units.
pub(super) fn kerning(face1: &Com, glyphs: &[u16]) -> Vec<i32> {
    let mut adjustments = vec![0i32; glyphs.len()];
    if glyphs.len() < 2 {
        return adjustments;
    }
    let result =
        unsafe { call!(face1.raw(), 25, fn(u32, *const u16, *mut i32) -> HRESULT, glyphs.len() as u32, glyphs.as_ptr(), adjustments.as_mut_ptr()) };
    if !succeeded(result) {
        adjustments.fill(0);
    }
    adjustments
}

/// A text the font fallback reads, made on the stack for one call: DirectWrite holds no reference after it.
#[repr(C)]
struct Source {
    table: &'static SourceTable,
    text: *const u16,
    length: u32,
    locale: *const u16,
}

#[repr(C)]
struct SourceTable {
    query: unsafe extern "system" fn(*mut Source, *const GUID, *mut Raw) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut Source) -> u32,
    release: unsafe extern "system" fn(*mut Source) -> u32,
    text_at: unsafe extern "system" fn(*mut Source, u32, *mut *const u16, *mut u32) -> HRESULT,
    text_before: unsafe extern "system" fn(*mut Source, u32, *mut *const u16, *mut u32) -> HRESULT,
    direction: unsafe extern "system" fn(*mut Source) -> u32,
    locale: unsafe extern "system" fn(*mut Source, u32, *mut u32, *mut *const u16) -> HRESULT,
    substitution: unsafe extern "system" fn(*mut Source, u32, *mut u32, *mut Raw) -> HRESULT,
}

fn same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

unsafe extern "system" fn source_query(this: *mut Source, iid: *const GUID, object: *mut Raw) -> HRESULT {
    contained(|| {
        if same(&*iid, &IID_UNKNOWN) || same(&*iid, &IID_ANALYSIS_SOURCE) {
            *object = this.cast();
            0
        } else {
            *object = null_mut();
            E_NOINTERFACE
        }
    })
}

/// A panic must not unwind into DirectWrite's frames: the call fails as its own fallback has it.
fn contained(body: impl FnOnce() -> HRESULT) -> HRESULT {
    crate::contained("font fallback", body).unwrap_or(E_FAIL)
}

unsafe extern "system" fn source_count(_this: *mut Source) -> u32 {
    1
}

unsafe extern "system" fn source_text_at(this: *mut Source, position: u32, text: *mut *const u16, length: *mut u32) -> HRESULT {
    contained(|| {
        let source = &*this;
        if position < source.length {
            *text = source.text.add(position as usize);
            *length = source.length - position;
        } else {
            *text = null();
            *length = 0;
        }
        0
    })
}

unsafe extern "system" fn source_text_before(this: *mut Source, position: u32, text: *mut *const u16, length: *mut u32) -> HRESULT {
    contained(|| {
        let source = &*this;
        if position > 0 && position <= source.length {
            *text = source.text;
            *length = position;
        } else {
            *text = null();
            *length = 0;
        }
        0
    })
}

unsafe extern "system" fn source_direction(_this: *mut Source) -> u32 {
    0
}

unsafe extern "system" fn source_locale(this: *mut Source, position: u32, length: *mut u32, locale: *mut *const u16) -> HRESULT {
    contained(|| {
        let source = &*this;
        *length = source.length.saturating_sub(position);
        *locale = source.locale;
        0
    })
}

unsafe extern "system" fn source_substitution(this: *mut Source, position: u32, length: *mut u32, substitution: *mut Raw) -> HRESULT {
    contained(|| {
        *length = (*this).length.saturating_sub(position);
        *substitution = null_mut();
        0
    })
}

static SOURCE: SourceTable = SourceTable {
    query: source_query,
    add_ref: source_count,
    release: source_count,
    text_at: source_text_at,
    text_before: source_text_before,
    direction: source_direction,
    locale: source_locale,
    substitution: source_substitution,
};
