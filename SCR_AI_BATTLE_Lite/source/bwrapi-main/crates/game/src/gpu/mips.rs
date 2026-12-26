#[derive(Debug, PartialEq)]
pub(super) struct Level {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Whether the pixels come premultiplied, and whether every mip level is wanted or the first only.
#[derive(Clone, Copy)]
pub(super) struct Levels {
    pub premultiplied: bool,
    pub all: bool,
}

/// The mip levels of RGBA8 `pixels`, premultiplied: a box average then gives a transparent pixel no say in the color,
/// and the sampler's filtering stays right between texels. `None` when the memory cannot hold them.
pub(super) fn levels(width: u32, height: u32, pixels: &[u8], wanted: Levels) -> Option<Vec<Level>> {
    let first = if wanted.premultiplied { copied(pixels)? } else { premultiply(pixels)? };
    let mut levels = vec![Level { width, height, pixels: first }];
    while let Some(next) = levels.last().filter(|level| wanted.all && (level.width > 1 || level.height > 1)) {
        let next = half(next)?;
        levels.push(next);
    }
    Some(levels)
}

fn copied(pixels: &[u8]) -> Option<Vec<u8>> {
    let mut out = buffer(pixels.len())?;
    out.extend_from_slice(pixels);
    Some(out)
}

fn buffer(bytes: usize) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).ok()?;
    Some(buffer)
}

fn premultiply(pixels: &[u8]) -> Option<Vec<u8>> {
    let mut out = buffer(pixels.len())?;
    out.extend(pixels.chunks_exact(4).flat_map(|pixel| {
        let alpha = u32::from(pixel[3]);
        let scaled = |channel: u8| ((u32::from(channel) * alpha + 127) / 255) as u8;
        [scaled(pixel[0]), scaled(pixel[1]), scaled(pixel[2]), pixel[3]]
    }));
    Some(out)
}

/// The source pixels along one side the pixel `index` of the half level averages: two, and the last three of an odd side
/// so that no pixel is left out.
fn span(index: usize, size: usize, next: usize) -> std::ops::RangeInclusive<usize> {
    let first = 2 * index;
    let last = if index + 1 == next && size % 2 == 1 { size - 1 } else { (first + 1).min(size - 1) };
    first..=last
}

fn half(level: &Level) -> Option<Level> {
    let (width, height) = (level.width as usize, level.height as usize);
    let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
    let mut pixels = buffer(next_width * next_height * 4)?;
    let source = &level.pixels;
    for y in 0..next_height {
        let rows = span(y, height, next_height);
        for x in 0..next_width {
            let columns = span(x, width, next_width);
            let count = (rows.clone().count() * columns.clone().count()) as u32;
            let mut sums = [0u32; 4];
            for row in rows.clone() {
                for column in columns.clone() {
                    let at = (row * width + column) * 4;
                    for (sum, channel) in sums.iter_mut().zip(&source[at..at + 4]) {
                        *sum += u32::from(*channel);
                    }
                }
            }
            pixels.extend(sums.map(|sum| ((sum + count / 2) / count) as u8));
        }
    }
    Some(Level { width: next_width as u32, height: next_height as u32, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRAIGHT: Levels = Levels { premultiplied: false, all: true };

    fn premultiplied_levels(width: u32, height: u32, pixels: &[u8]) -> Option<Vec<Level>> {
        levels(width, height, pixels, STRAIGHT)
    }

    #[test]
    fn levels_halve_down_to_one_pixel() {
        let sizes: Vec<(u32, u32)> = premultiplied_levels(5, 3, &[255; 5 * 3 * 4]).unwrap().iter().map(|level| (level.width, level.height)).collect();
        assert_eq!(sizes, [(5, 3), (2, 1), (1, 1)]);
        assert_eq!(premultiplied_levels(1, 1, &[1, 2, 3, 4]).unwrap().len(), 1);
        assert_eq!(levels(5, 3, &[255; 5 * 3 * 4], Levels { all: false, ..STRAIGHT }).unwrap().len(), 1);
    }

    #[test]
    fn premultiplied_pixels_are_kept_as_they_are() {
        let glow = [40, 80, 120, 0];
        let level = levels(1, 1, &glow, Levels { premultiplied: true, all: true }).unwrap();
        assert_eq!(level[0].pixels, glow);
    }

    #[test]
    fn a_transparent_pixel_gives_no_color_to_the_average() {
        let red_but_transparent = [255, 0, 0, 0];
        let blue = [0, 0, 255, 255];
        let pixels = [red_but_transparent, blue, red_but_transparent, blue].concat();
        let levels = premultiplied_levels(2, 2, &pixels).unwrap();
        assert_eq!(levels[0].pixels[..4], [0, 0, 0, 0]);
        assert_eq!(levels[1].pixels, [0, 0, 128, 128]);
    }

    #[test]
    fn premultiplying_rounds_to_nearest() {
        let levels = premultiplied_levels(1, 1, &[255, 128, 1, 128]).unwrap();
        assert_eq!(levels[0].pixels, [128, 64, 1, 128]);
    }

    #[test]
    fn the_last_column_and_row_of_an_odd_side_count_in_the_average() {
        let gray = |value: u8| [value, value, value, 255];
        let row = [gray(30), gray(60), gray(90)].concat();
        assert_eq!(premultiplied_levels(3, 1, &row).unwrap()[1].pixels, gray(60));
        let column = [gray(0), gray(0), gray(255)].concat();
        assert_eq!(premultiplied_levels(1, 3, &column).unwrap()[1].pixels, gray(85));
    }

    #[test]
    fn a_level_the_memory_cannot_hold_is_none() {
        assert!(buffer(usize::MAX / 2).is_none());
    }
}
