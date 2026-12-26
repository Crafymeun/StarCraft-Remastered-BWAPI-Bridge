use std::cell::Cell;
use std::hash::Hash;

use bwrapi_protocol::draw::TEXT_COLORS;

use crate::bitmap::{text_code, COLOR_ROWS, INVISIBLE_PIXELS};

use super::{DrawList, FontColors, GameColors, Palette};

pub(super) const WHITE_ROW: usize = 2;

/// What a text's glyphs are drawn in: a text color code, the color the game gives a code whatever the list's
/// `text_colors`, or a color of the text's own. The invisible codes are [`text_code::INVISIBLE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Pen {
    Code(u8),
    Game(u8),
    Own(u32),
}

impl Pen {
    pub(crate) fn of_code(code: u32) -> Self {
        match code {
            text_code::INVISIBLE | text_code::INVISIBLE2 => Self::Code(text_code::INVISIBLE as u8),
            code => Self::Code(code as u8),
        }
    }

    pub(crate) fn visible(self) -> bool {
        self != Self::Code(text_code::INVISIBLE as u8)
    }
}

/// The pixel colors of one list: game palette indices through the current palette, or RGBA colors with text shaded as
/// the game's white text. Records the palette indices it reads.
pub(crate) struct Colors<'a> {
    palette: &'a Palette,
    font: &'a FontColors,
    used: &'a Cell<[u64; 4]>,
    shades: Option<Shades>,
}

/// An RGBA list's text colors by code, 0 for the game's, and the brightness of the steps of the game's white text.
struct Shades {
    codes: [u32; TEXT_COLORS],
    steps: [u32; 8],
}

impl<'a> Colors<'a> {
    pub(crate) fn new(list: &DrawList, game: GameColors<'a>, used: &'a Cell<[u64; 4]>) -> Self {
        let GameColors { palette, font } = game;
        let mut colors = Self { palette, font, used, shades: None };
        if !list.palette {
            let steps = font[WHITE_ROW].map(|index| brightness(colors.index(index)));
            colors.shades = Some(Shades { codes: list.text_colors, steps });
        }
        colors
    }

    fn index(&self, index: u8) -> u32 {
        let mut used = self.used.get();
        used[usize::from(index >> 6)] |= 1 << (index & 63);
        self.used.set(used);
        self.palette[usize::from(index)]
    }

    pub(crate) fn shape(&self, color: u32) -> u32 {
        match self.shades {
            Some(_) => color,
            None => self.index(color as u8),
        }
    }

    /// The pen a text shape of `color` starts in: its own color in an RGBA list, else the game's default text color.
    pub(crate) fn pen(&self, color: u32) -> Pen {
        match self.shades {
            Some(_) if color != 0 => Pen::Own(color),
            Some(_) => Pen::Game(text_code::DEFAULT as u8),
            None => Pen::Code(text_code::DEFAULT as u8),
        }
    }

    /// The color of step `step` of a bitmap glyph's pixels; step 1 is the color a TrueType glyph takes.
    pub(crate) fn glyph(&self, pen: Pen, step: u8) -> u32 {
        let step = usize::from(step);
        let code = match pen {
            Pen::Own(rgba) => return self.shaded(rgba, step),
            Pen::Code(code) | Pen::Game(code) => usize::from(code),
        };
        if code == text_code::INVISIBLE as usize {
            return self.index(INVISIBLE_PIXELS[step]);
        }
        match &self.shades {
            Some(shades) if matches!(pen, Pen::Code(_)) && shades.codes[code] != 0 => self.shaded(shades.codes[code], step),
            _ => self.index(self.font[usize::from(COLOR_ROWS[code])][step]),
        }
    }

    fn shaded(&self, rgba: u32, step: usize) -> u32 {
        match &self.shades {
            Some(shades) => shade(rgba, shades.steps[step], shades.steps[1]),
            None => rgba,
        }
    }
}

fn brightness(rgba: u32) -> u32 {
    (rgba & 0xff) + (rgba >> 8 & 0xff) + (rgba >> 16 & 0xff)
}

fn shade(rgba: u32, brightness: u32, base: u32) -> u32 {
    let channel = |shift: u32| ((rgba >> shift & 0xff) * brightness / base.max(1)).min(0xff) << shift;
    channel(0) | channel(8) | channel(16) | rgba & 0xff00_0000
}
