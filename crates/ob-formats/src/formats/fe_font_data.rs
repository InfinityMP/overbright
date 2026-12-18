//! The front end's bitmap fonts as the text drawing uses them. The data only; [`super::fe_font`] reads the original's
//! font chunks into it, the open files' reader (`ob_asset_format::ui`) the same from text.

#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub advance: f32,
    /// (previous character, adjust) pairs.
    pub kerning: Vec<(u16, f32)>,
}

impl Glyph {
    /// The pen adjustment after `previous` (0x6F45F0).
    pub fn kerning(&self, previous: char) -> f32 {
        self.kerning.iter().find(|(c, _)| *c as u32 == previous as u32).map_or(0.0, |(_, k)| *k)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: String,
    pub texture: String,
    pub line_height: f32,
    pub texture_size: [f32; 2],
    pub glyphs: ob_core::fxhash::FxHashMap<u32, Glyph>,
}

impl Font {
    /// Width of `text` in font pixels: the advances plus the kerning
    /// after each previous character (0x50BCE0).
    pub fn measure(&self, text: &str) -> f32 {
        let mut previous = None;
        let mut width = 0.0;
        for c in text.chars() {
            if let Some(g) = self.glyphs.get(&(c as u32)) {
                width += g.advance + previous.map_or(0.0, |p| g.kerning(p));
            }
            previous = Some(c);
        }
        width
    }
}
