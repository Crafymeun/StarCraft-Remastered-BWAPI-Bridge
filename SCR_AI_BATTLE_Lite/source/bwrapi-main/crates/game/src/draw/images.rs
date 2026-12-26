use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bwrapi_protocol::draw::{image_flag, DrawShape};

use crate::gpu::{self, Look};
use crate::lock;

use super::{DrawError, RENDER_HD};

/// An image a session set by number, or a block of a window-resolution list's pixels, by the number of the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ImageKey {
    Set(u32),
    Inline { pixels: u64, offset: u32, width: i32, height: i32 },
}

impl ImageKey {
    pub(super) fn inline(shape: &DrawShape, pixels: u64) -> Self {
        Self::Inline { pixels, offset: shape.data_offset, width: shape.extra1, height: shape.extra2 }
    }
}

/// Bytes that stay as they are while an image holds them: a copy, a list's pixels, or a mapping another process filled.
pub(crate) type Bytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// RGBA bytes, top row first, drawn as `look` says: `width * height * 4` bytes of `bytes` from `offset`, which a list's
/// image blocks share with the list.
pub(crate) struct Image {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) bytes: Bytes,
    pub(super) offset: usize,
    pub(super) look: Look,
}

impl Image {
    pub(super) fn pixels(&self) -> &[u8] {
        &(*self.bytes).as_ref()[self.offset..][..self.width * self.height * 4]
    }
}

fn look(flags: u32) -> Look {
    Look { premultiplied: flags & image_flag::PREMULTIPLIED != 0, nearest: flags & image_flag::NEAREST != 0 }
}

/// An empty buffer that holds `bytes` without growing, or `OutOfMemory` when the memory cannot hold them.
pub(super) fn buffer(bytes: usize) -> Result<Vec<u8>, DrawError> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).map_err(|_| DrawError::OutOfMemory)?;
    Ok(buffer)
}

pub(super) fn copied(bytes: &[u8]) -> Result<Vec<u8>, DrawError> {
    let mut copy = buffer(bytes.len())?;
    copy.extend_from_slice(bytes);
    Ok(copy)
}

struct ImagePixels(Arc<Image>);

impl AsRef<[u8]> for ImagePixels {
    fn as_ref(&self) -> &[u8] {
        self.0.pixels()
    }
}

/// A list the renderer draws shapes of, or an image of a session, needs the game's device: it is taken from the
/// render after the first.
pub(super) static DEVICE_WANTED: AtomicBool = AtomicBool::new(false);

/// The images of every session, with a count of their changes the atlas and the device follow, and the images that
/// are textures other processes share, which only the device holds.
#[derive(Default)]
pub(crate) struct Images {
    pub(super) version: u64,
    pub(super) entries: Vec<((usize, ImageKey), Arc<Image>)>,
    pub(super) shared: Vec<(usize, ImageKey)>,
}

impl Images {
    const fn new() -> Self {
        Self { version: 0, entries: Vec::new(), shared: Vec::new() }
    }

    pub(super) fn replace(&mut self, drop: impl Fn(&(usize, ImageKey)) -> bool, images: impl IntoIterator<Item = ((usize, ImageKey), Arc<Image>)>) {
        self.entries.retain(|(key, _)| !drop(key));
        self.entries.extend(images);
        self.version += 1;
    }
}

pub(super) static IMAGES: Mutex<Images> = Mutex::new(Images::new());

/// Sets the owner's image `image` to `width` by `height` RGBA `pixels` drawn as the `image_flag` bits `flags` say; `None`
/// drops it. Fails, keeping the image it would replace, when the memory cannot hold a copy of the pixels.
pub(crate) fn set_image(owner: usize, image: u32, width: usize, height: usize, pixels: Option<&[u8]>, flags: u32) -> Result<(), DrawError> {
    let bytes: Option<Bytes> = match pixels {
        Some(pixels) => Some(Arc::new(copied(pixels)?)),
        None => None,
    };
    set_image_bytes(owner, image, width, height, bytes, flags);
    Ok(())
}

/// [`set_image`] with bytes that are not copied: `width * height * 4` of them.
pub(crate) fn set_image_bytes(owner: usize, image: u32, width: usize, height: usize, bytes: Option<Bytes>, flags: u32) {
    crate::pictures::forget(owner, Some(image));
    put_image_bytes(owner, image, width, height, bytes, flags);
}

fn put_image_bytes(owner: usize, image: u32, width: usize, height: usize, bytes: Option<Bytes>, flags: u32) {
    let key = (owner, ImageKey::Set(image));
    let image = bytes.map(|bytes| {
        DEVICE_WANTED.store(true, Ordering::Release);
        (key, Arc::new(Image { width, height, bytes, offset: 0, look: look(flags) }))
    });
    let mut images = lock(&IMAGES);
    if let Some(at) = images.shared.iter().position(|known| *known == key) {
        images.shared.swap_remove(at);
        if image.is_none() {
            gpu::remove_image(key);
        }
    }
    images.replace(|known| *known == key, image);
}

/// Sets the owner's image `image` to the game's own picture `id` of the `game_image` kind `kind`, read from the game's
/// data in the resolution the game draws in, drawn as the `image_flag` bits `flags` say. The pictures thread reads it;
/// [`image_state`] tells when it shows.
pub(crate) fn set_game_image(owner: usize, image: u32, kind: u32, id: u32, flags: u32) -> Result<(), DrawError> {
    crate::pictures::want(owner, image, kind, id, flags);
    Ok(())
}

/// Whether the game pictures are read in HD: unless the game is known to draw SD.
pub(crate) fn game_images_hd() -> bool {
    RENDER_HD.load(Ordering::Relaxed) != 0
}

/// Shows a game picture the pictures thread read as the owner's image.
pub(crate) fn show_game_image(owner: usize, image: u32, picture: crate::pictures::Picture, flags: u32) {
    put_image_bytes(owner, image, picture.width, picture.height, Some(Arc::new(picture.rgba)), flags);
}

/// How the owner's image `image` stands, as an `image_state` value. Without the device an image is drawn from the atlas
/// at once.
pub(crate) fn image_state(owner: usize, image: u32) -> u32 {
    use bwrapi_protocol::draw::image_state::{FAILED, NONE, PENDING, READY};
    if let Some(state) = crate::pictures::state(owner, image) {
        return state;
    }
    let key = (owner, ImageKey::Set(image));
    {
        let images = lock(&IMAGES);
        if !images.shared.contains(&key) && !images.entries.iter().any(|(known, _)| *known == key) {
            return NONE;
        }
    }
    match gpu::state() {
        gpu::State::Ready(_) => match gpu::image(key) {
            Some((true, true)) => READY,
            Some((true, false)) => FAILED,
            _ => PENDING,
        },
        gpu::State::Pending | gpu::State::Unusable => READY,
    }
}

pub fn remove_images(owner: usize) {
    crate::pictures::forget(owner, None);
    let mut images = lock(&IMAGES);
    if images.shared.iter().any(|(known, _)| *known == owner) {
        images.shared.retain(|(known, _)| *known != owner);
        gpu::remove_owner(owner);
    }
    if images.entries.iter().any(|((known, _), _)| *known == owner) {
        images.replace(|(known, _)| *known == owner, []);
    }
}

/// Makes the texture another process shares by `handle` the owner's image `image`, in place of the pixels set for it,
/// drawn as the `image_flag` bits `flags` say.
pub(crate) fn share_image(owner: usize, image: u32, handle: isize, flags: u32) -> Result<(), DrawError> {
    crate::pictures::forget(owner, Some(image));
    let key = (owner, ImageKey::Set(image));
    DEVICE_WANTED.store(true, Ordering::Release);
    let mut images = lock(&IMAGES);
    match gpu::state() {
        gpu::State::Ready(_) => {}
        gpu::State::Pending => return Err(DrawError::NoDevice),
        gpu::State::Unusable => return Err(DrawError::NoComposer),
    }
    if !gpu::open_shared(key, handle, look(flags)) {
        return Err(DrawError::SharedTexture);
    }
    images.replace(|known| *known == key, []);
    if !images.shared.contains(&key) {
        images.shared.push(key);
    }
    Ok(())
}

/// Where the images go while there is a device.
pub(super) trait ImageSink {
    fn set(&mut self, key: (usize, ImageKey), image: &Arc<Image>);
    fn remove(&mut self, key: (usize, ImageKey));
}

pub(super) struct Device;

impl ImageSink for Device {
    fn set(&mut self, key: (usize, ImageKey), image: &Arc<Image>) {
        gpu::set_image(key, image.width as u32, image.height as u32, ImagePixels(Arc::clone(image)), image.look);
    }

    fn remove(&mut self, key: (usize, ImageKey)) {
        gpu::remove_image(key);
    }
}

/// The images the device of `generation` was given, as of `version` of [`IMAGES`].
#[derive(Default)]
pub(super) struct Sent {
    generation: Option<u64>,
    version: Option<u64>,
    entries: Vec<((usize, ImageKey), Arc<Image>)>,
}

impl Sent {
    /// Gives the device what changed since; a new device gets every image.
    pub(super) fn follow(&mut self, generation: u64, images: &Images, sink: &mut impl ImageSink) {
        if self.generation != Some(generation) {
            *self = Self { generation: Some(generation), ..Self::default() };
        }
        if self.version == Some(images.version) {
            return;
        }
        self.version = Some(images.version);
        let has = |entries: &[((usize, ImageKey), Arc<Image>)], key: &(usize, ImageKey)| entries.iter().any(|(known, _)| known == key);
        for (key, _) in &self.entries {
            if !has(&images.entries, key) && !images.shared.contains(key) {
                sink.remove(*key);
            }
        }
        for (key, image) in &images.entries {
            if !self.entries.iter().any(|(known, sent)| known == key && Arc::ptr_eq(sent, image)) {
                sink.set(*key, image);
            }
        }
        self.entries.clone_from(&images.entries);
    }
}
