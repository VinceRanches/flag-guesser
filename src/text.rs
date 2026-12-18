//! Text with Manrope glyph outlines baked into the asset pack.
//!
//! Font data layout:
//!
//! ```text
//! u16 units_per_em (2000), u16 glyph_count
//! glyph_count × { u32 codepoint, u16 advance, u16 len, [u8; len] drawing }
//! u16 pair_count
//! pair_count × { u8 left_glyph, u8 right_glyph, i16 adjustment }
//! ```
//!
//! Glyph drawings use the same vector format as flags, in font units with
//! the baseline at y = 0 and y growing downwards.

use std::collections::HashMap;

use tiny_skia::{FillRule, Mask, PathBuilder, Transform};

use crate::vector::{Drawing, Op};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular = 0,
    Bold = 1,
}

struct Glyph {
    advance: f32,
    drawing: Drawing,
}

pub struct Font {
    units_per_em: f32,
    glyphs: Vec<Glyph>,
    index: HashMap<char, usize>,
    kerning: HashMap<(u8, u8), f32>,
    /// Height of capital letters in font units, for vertical centring.
    pub cap_height: f32,
}

pub struct Fonts {
    pub regular: Font,
    pub bold: Font,
}

impl Fonts {
    pub fn get(&self, weight: Weight) -> &Font {
        match weight {
            Weight::Regular => &self.regular,
            Weight::Bold => &self.bold,
        }
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

impl Font {
    pub fn parse(b: &[u8]) -> Font {
        let units_per_em = u16_at(b, 0) as f32;
        let count = u16_at(b, 2) as usize;
        let mut i = 4;
        let mut glyphs = Vec::with_capacity(count);
        let mut index = HashMap::with_capacity(count);
        for g in 0..count {
            let cp = u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
            let advance = u16_at(b, i + 4) as f32;
            let len = u16_at(b, i + 6) as usize;
            i += 8;
            // The space glyph has no outline; give it an empty drawing.
            let drawing = Drawing::decode(&b[i..i + len]).unwrap_or(Drawing { ops: Vec::new() });
            i += len;
            index.insert(char::from_u32(cp).unwrap(), g);
            glyphs.push(Glyph { advance, drawing });
        }
        let pairs = u16_at(b, i) as usize;
        i += 2;
        let mut kerning = HashMap::with_capacity(pairs);
        for _ in 0..pairs {
            let adj = i16::from_le_bytes([b[i + 2], b[i + 3]]) as f32;
            kerning.insert((b[i], b[i + 1]), adj);
            i += 4;
        }
        let mut font = Font {
            units_per_em,
            glyphs,
            index,
            kerning,
            cap_height: 0.0,
        };
        font.cap_height = font
            .glyph('H')
            .and_then(|g| {
                g.drawing.ops.iter().find_map(|op| match op {
                    Op::Fill { path, .. } => Some(-path.bounds().top()),
                    _ => None,
                })
            })
            .unwrap_or(0.72 * units_per_em);
        font
    }

    fn glyph(&self, c: char) -> Option<&Glyph> {
        self.index.get(&c).map(|&i| &self.glyphs[i])
    }

    /// Glyph indices and pen positions (font units) for a string. Characters
    /// the font lacks fall back to a close match or are dropped.
    fn layout(&self, text: &str) -> (Vec<(usize, f32)>, f32) {
        let mut out = Vec::with_capacity(text.len());
        let mut pen = 0.0;
        let mut prev: Option<usize> = None;
        for c in text.chars() {
            let c = match c {
                '\'' if !self.index.contains_key(&'\'') => '’',
                'ô' | 'ó' | 'ò' => 'o',
                'ç' => 'c',
                c => c,
            };
            let Some(&g) = self.index.get(&c) else {
                continue;
            };
            if let Some(p) = prev
                && let (Ok(a), Ok(b)) = (u8::try_from(p), u8::try_from(g))
            {
                pen += self.kerning.get(&(a, b)).copied().unwrap_or(0.0);
            }
            out.push((g, pen));
            pen += self.glyphs[g].advance;
            prev = Some(g);
        }
        (out, pen)
    }

    /// Width of `text` in pixels at `size_px`.
    pub fn measure(&self, text: &str, size_px: f32) -> f32 {
        self.layout(text).1 * size_px / self.units_per_em
    }

    /// Height of capital letters in pixels at `size_px`.
    pub fn cap_px(&self, size_px: f32) -> f32 {
        self.cap_height * size_px / self.units_per_em
    }

    /// Rasterises a single line into a coverage mask. Returns the mask and
    /// the baseline's y offset inside it.
    pub fn render(&self, text: &str, size_px: f32) -> (Mask, f32) {
        let scale = size_px / self.units_per_em;
        let (glyphs, advance) = self.layout(text);
        // Room for ascenders, descenders and accents.
        let ascent = (1.12 * size_px).ceil();
        let descent = (0.34 * size_px).ceil();
        let pad = 2.0;
        let width = (advance * scale + 2.0 * pad).ceil().max(1.0) as u32;
        let height = (ascent + descent).max(1.0) as u32;

        let mut pb = PathBuilder::new();
        for (g, x) in glyphs {
            let t = Transform::from_row(scale, 0.0, 0.0, scale, pad + x * scale, ascent);
            for op in &self.glyphs[g].drawing.ops {
                if let Op::Fill { path, .. } = op
                    && let Some(p) = path.clone().transform(t)
                {
                    pb.push_path(&p);
                }
            }
        }
        let mut mask = Mask::new(width, height).unwrap();
        if let Some(path) = pb.finish() {
            mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
        }
        (mask, ascent)
    }

    /// Shortens `text` with an ellipsis until it fits in `max_px`.
    pub fn ellipsize(&self, text: &str, size_px: f32, max_px: f32) -> String {
        if self.measure(text, size_px) <= max_px {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let s: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            if self.measure(&s, size_px) <= max_px {
                return s;
            }
        }
        "…".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Pack;

    fn fonts() -> Fonts {
        let pack = Pack::embedded();
        Fonts {
            regular: Font::parse(&pack.font_data(0)),
            bold: Font::parse(&pack.font_data(1)),
        }
    }

    #[test]
    fn manrope_metrics() {
        let f = fonts();
        assert_eq!(f.regular.units_per_em, 2000.0);
        assert_eq!(f.regular.cap_height, 1440.0);
        assert_eq!(f.regular.glyphs.len(), 104);
        assert!(f.bold.measure("Flag Guesser", 20.0) > f.regular.measure("Flag Guesser", 20.0));
    }

    #[test]
    fn kerning_applies() {
        let f = fonts();
        let pair = f.regular.measure("AV", 100.0);
        let apart = f.regular.measure("A", 100.0) + f.regular.measure("V", 100.0);
        assert!(pair < apart);
    }

    #[test]
    fn covers_every_country_name() {
        let f = fonts();
        let pack = Pack::embedded();
        for flag in &pack.flags {
            for c in flag.name.chars() {
                assert!(f.bold.index.contains_key(&c), "{c:?} in {}", flag.name);
            }
        }
    }

    #[test]
    fn ellipsis() {
        let f = fonts();
        let s = f
            .regular
            .ellipsize("Democratic Republic of the Congo", 20.0, 120.0);
        assert!(s.ends_with('…'));
        assert!(f.regular.measure(&s, 20.0) <= 120.0);
    }
}
