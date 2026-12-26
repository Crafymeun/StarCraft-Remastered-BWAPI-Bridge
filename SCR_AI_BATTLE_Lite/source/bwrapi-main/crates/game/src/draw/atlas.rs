use std::sync::Arc;

use crate::bitmap::{Canvas, Rect};

use super::images::{Image, ImageKey, Images};

/// The side of a page the images are packed into; a wider or taller image takes a page of its own size.
pub(super) const ATLAS_PAGE: usize = 2048;
/// The opaque white block at the first page's corner, which the plain shapes draw from its middle.
pub(super) const ATLAS_WHITE: usize = 4;
pub(super) const ATLAS_GRID: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) page: usize,
    pub(super) left: usize,
    pub(super) top: usize,
    pub(super) width: usize,
    pub(super) height: usize,
}

/// The pixels of one atlas texture, straight alpha, the part of them not yet in the texture, and whether the texture
/// takes the nearest pixel.
pub(super) struct AtlasPage {
    pub(super) canvas: Canvas,
    pub(super) pending: Option<Rect>,
    pub(super) nearest: bool,
}

/// Every session's images packed into pages, a transparent pixel apart, the `NEAREST` ones on pages of their own, as the
/// game's textures sample one way each. The first page also holds the white block.
#[derive(Default)]
pub(super) struct Atlas {
    version: Option<u64>,
    pub(super) pages: Vec<AtlasPage>,
    placed: Vec<((usize, ImageKey), Place, Arc<Image>)>,
}

impl Atlas {
    pub(super) fn place(&self, owner: usize, key: ImageKey) -> Option<Place> {
        self.placed.iter().find(|(known, _, _)| *known == (owner, key)).map(|(_, place, _)| *place)
    }

    pub(super) fn page_size(&self, page: usize) -> Option<(usize, usize)> {
        self.pages.get(page).map(|page| (page.canvas.width(), page.canvas.height()))
    }

    pub(super) fn white(&self) -> Option<(f32, f32)> {
        let middle = ATLAS_WHITE as f32 / 2.0;
        self.page_size(0).map(|(width, height)| (middle / width as f32, middle / height as f32))
    }

    /// Follows `images`: images that kept their place and size are written in place, any other change packs all anew.
    pub(super) fn follow(&mut self, images: &Images) {
        if self.version == Some(images.version) {
            return;
        }
        self.version = Some(images.version);
        let kept = self.placed.len() == images.entries.len()
            && self.placed.iter().zip(&images.entries).all(|((key, place, old), (new_key, image))| {
                key == new_key && (place.width, place.height) == (image.width, image.height) && old.look == image.look
            });
        if kept && !self.pages.is_empty() {
            for ((_, place, image), (_, new_image)) in self.placed.iter_mut().zip(&images.entries) {
                if !Arc::ptr_eq(image, new_image) {
                    *image = Arc::clone(new_image);
                    write(&mut self.pages[place.page], place, image);
                }
            }
            return;
        }
        self.pack(images);
    }

    fn pack(&mut self, images: &Images) {
        let mut order: Vec<usize> = (0..images.entries.len()).collect();
        order.sort_by_key(|&index| (images.entries[index].1.look.nearest, std::cmp::Reverse(images.entries[index].1.height)));
        // (width, height, nearest) of each page in use, and the shelf being filled on the last packed page.
        let mut sizes = vec![(ATLAS_WHITE, ATLAS_WHITE, false)];
        let (mut shelf_page, mut x, mut y, mut shelf_height) = (0, ATLAS_WHITE + 1, 0, ATLAS_WHITE);
        let mut places = vec![None; images.entries.len()];
        for index in order {
            let image = &images.entries[index].1;
            let (width, height, nearest) = (image.width, image.height, image.look.nearest);
            if width > ATLAS_PAGE || height > ATLAS_PAGE {
                sizes.push((width, height, nearest));
                places[index] = Some(Place { page: sizes.len() - 1, left: 0, top: 0, width, height });
                continue;
            }
            if x + width > ATLAS_PAGE {
                (x, y) = (0, y + shelf_height + 1);
                shelf_height = 0;
            }
            if y + height > ATLAS_PAGE || sizes[shelf_page].2 != nearest {
                sizes.push((0, 0, nearest));
                (shelf_page, x, y, shelf_height) = (sizes.len() - 1, 0, 0, 0);
            }
            places[index] = Some(Place { page: shelf_page, left: x, top: y, width, height });
            let size = &mut sizes[shelf_page];
            *size = (size.0.max(x + width), size.1.max(y + height), nearest);
            x += width + 1;
            shelf_height = shelf_height.max(height);
        }
        self.pages.truncate(sizes.len());
        // A page the memory cannot hold stays empty, and its images are not drawn.
        let mut made = Vec::with_capacity(sizes.len());
        for (index, (width, height, nearest)) in sizes.into_iter().enumerate() {
            let size = (width.next_multiple_of(ATLAS_GRID), height.next_multiple_of(ATLAS_GRID));
            if index == self.pages.len() {
                self.pages.push(AtlasPage { canvas: Canvas::new(0, 0), pending: None, nearest });
            }
            let page = &mut self.pages[index];
            page.nearest = nearest;
            let fits = page.canvas.try_resize(size.0, size.1);
            page.pending = fits.then_some(Rect { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 });
            made.push(fits);
        }
        self.placed.clear();
        if !made[0] {
            self.pages.clear();
            return;
        }
        let white = Place { page: 0, left: 0, top: 0, width: ATLAS_WHITE, height: ATLAS_WHITE };
        self.pages[0].canvas.copy(white.left, white.top, white.width, &[0xff; ATLAS_WHITE * ATLAS_WHITE * 4]);
        for ((key, image), place) in images.entries.iter().zip(places) {
            let Some(place) = place.filter(|place| made[place.page]) else {
                continue;
            };
            self.pages[place.page].canvas.copy(place.left, place.top, place.width, &straight(image));
            self.placed.push((*key, place, Arc::clone(image)));
        }
    }
}

/// An image's pixels with straight alpha, as the game's renderer blends them. A premultiplied pixel brighter than its
/// alpha allows, which only premultiplied colors hold, comes out clamped.
fn straight(image: &Image) -> std::borrow::Cow<'_, [u8]> {
    if !image.look.premultiplied {
        return std::borrow::Cow::Borrowed(image.pixels());
    }
    let unmultiply =
        |channel: u8, alpha: u8| if alpha == 0 { 0 } else { ((u32::from(channel) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255) as u8 };
    std::borrow::Cow::Owned(
        image.pixels().chunks_exact(4).flat_map(|pixel| [0, 1, 2].map(|at| unmultiply(pixel[at], pixel[3])).into_iter().chain([pixel[3]])).collect(),
    )
}

fn write(page: &mut AtlasPage, place: &Place, image: &Image) {
    page.canvas.copy(place.left, place.top, place.width, &straight(image));
    let rect =
        Rect { left: place.left as i32, top: place.top as i32, right: (place.left + place.width) as i32, bottom: (place.top + place.height) as i32 };
    page.pending = union(page.pending, Some(rect));
}

pub(super) fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some(a), Some(b)) => {
            Some(Rect { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) })
        }
        (a, b) => a.or(b),
    }
}
