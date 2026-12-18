//! The asset pack: every flag, icon and glyph as a compact vector drawing.
//!
//! `assets/pack.bin` is built by `cargo xtask pack` from the sources in
//! `assets/src` and embedded into the library with `include_bytes!`.
//! Layout (all integers little-endian):
//!
//! ```text
//! header   u16 flag_count, u16 icon_count, u16 font_count
//! flags    flag_count × {
//!              u8 len, [u8; len] "Name|Alias|Alias"     (UTF-8)
//!              [u8; 9]  backdrop palette, three RGB colours
//!              [u8; 12] signature (unused by the app, see `Flag::signature`)
//!              entry
//!          }
//! icons    icon_count × entry
//! fonts    font_count × { u32 0, u32 offset, u32 packed_len, u32 raw_len }
//! blob     raw-deflate streams, addressed by the offsets above
//!
//! entry    u16 width, u16 height, u32 offset, u32 packed_len, u32 raw_len
//! ```
//!
//! Widths are always 8192 drawing units, so `height / width` is the aspect
//! ratio of the flag. The drawing format itself lives in [`crate::vector`].

use crate::vector::Drawing;

static PACK: &[u8] = include_bytes!("../assets/pack.bin");

/// Where one compressed drawing lives in the blob.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub width: u16,
    pub height: u16,
    offset: u32,
    packed_len: u32,
    raw_len: u32,
}

/// The continent a flag belongs to. The pack stores flags grouped by region
/// in this order, and multiple-choice distractors come from the same region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Europe,
    Asia,
    Africa,
    Americas,
    Oceania,
}

#[derive(Clone, Debug)]
pub struct Flag {
    /// Display name, e.g. "United Kingdom".
    pub name: &'static str,
    /// Other accepted answers, e.g. "UK", "Great Britain".
    pub aliases: Vec<&'static str>,
    /// Three colours for the ribbons in the backdrop.
    pub palette: [[u8; 3]; 3],
    /// Twelve bytes per flag that the app never reads. They are kept so
    /// `cargo xtask pack` reproduces the shipped pack byte for byte.
    pub signature: [u8; 12],
    pub region: Region,
    pub entry: Entry,
}

impl Flag {
    /// Height divided by width.
    pub fn aspect(&self) -> f32 {
        self.entry.height as f32 / self.entry.width as f32
    }

    /// All accepted answers, display name first.
    pub fn answers(&self) -> impl Iterator<Item = &'static str> + '_ {
        std::iter::once(self.name).chain(self.aliases.iter().copied())
    }
}

/// Indices into [`Pack::icons`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Back = 0,
    Sun = 1,
    Moon = 2,
    Contrast = 3,
    Check = 4,
    Cross = 5,
}

pub struct Pack {
    pub flags: Vec<Flag>,
    pub icons: Vec<Entry>,
    pub fonts: Vec<Entry>,
    blob: &'static [u8],
}

#[derive(Debug)]
pub struct CorruptAsset;

impl std::fmt::Display for CorruptAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("corrupt asset")
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CorruptAsset> {
        let s = self.data.get(self.pos..self.pos + n).ok_or(CorruptAsset)?;
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, CorruptAsset> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, CorruptAsset> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, CorruptAsset> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn entry(&mut self) -> Result<Entry, CorruptAsset> {
        Ok(Entry {
            width: self.u16()?,
            height: self.u16()?,
            offset: self.u32()?,
            packed_len: self.u32()?,
            raw_len: self.u32()?,
        })
    }
}

/// Region boundaries in pack order: (first index of the next region).
const REGION_ENDS: [(usize, Region); 5] = [
    (45, Region::Europe),
    (92, Region::Asia),
    (146, Region::Africa),
    (181, Region::Americas),
    (usize::MAX, Region::Oceania),
];

fn region_of(index: usize) -> Region {
    REGION_ENDS.iter().find(|(end, _)| index < *end).unwrap().1
}

impl Pack {
    /// Parses the pack that is compiled into the library.
    pub fn embedded() -> Pack {
        Pack::parse(PACK).expect("embedded asset pack")
    }

    pub fn parse(data: &'static [u8]) -> Result<Pack, CorruptAsset> {
        let mut r = Reader { data, pos: 0 };
        let (flag_count, icon_count, font_count) = (r.u16()?, r.u16()?, r.u16()?);

        let mut flags = Vec::with_capacity(flag_count as usize);
        for index in 0..flag_count as usize {
            let len = r.u8()? as usize;
            let names = std::str::from_utf8(r.take(len)?).map_err(|_| CorruptAsset)?;
            let mut parts = names.split('|').filter(|s| !s.is_empty());
            let name = parts.next().ok_or(CorruptAsset)?;
            let aliases = parts.collect();
            let p = r.take(9)?;
            let palette = [[p[0], p[1], p[2]], [p[3], p[4], p[5]], [p[6], p[7], p[8]]];
            let signature = r.take(12)?.try_into().unwrap();
            let entry = r.entry()?;
            flags.push(Flag {
                name,
                aliases,
                palette,
                signature,
                region: region_of(index),
                entry,
            });
        }
        let icons = (0..icon_count)
            .map(|_| r.entry())
            .collect::<Result<Vec<_>, _>>()?;
        let mut fonts = Vec::with_capacity(font_count as usize);
        for _ in 0..font_count {
            let _reserved = r.u32()?;
            fonts.push(Entry {
                width: 0,
                height: 0,
                offset: r.u32()?,
                packed_len: r.u32()?,
                raw_len: r.u32()?,
            });
        }
        Ok(Pack {
            flags,
            icons,
            fonts,
            blob: &data[r.pos..],
        })
    }

    /// Inflates the raw bytes of one entry.
    pub fn raw(&self, entry: &Entry) -> Result<Vec<u8>, CorruptAsset> {
        let start = entry.offset as usize;
        let packed = self
            .blob
            .get(start..start + entry.packed_len as usize)
            .ok_or(CorruptAsset)?;
        let raw =
            miniz_oxide::inflate::decompress_to_vec_with_limit(packed, entry.raw_len as usize)
                .map_err(|_| CorruptAsset)?;
        if raw.len() != entry.raw_len as usize {
            return Err(CorruptAsset);
        }
        Ok(raw)
    }

    pub fn flag_drawing(&self, index: usize) -> Drawing {
        Drawing::decode(&self.raw(&self.flags[index].entry).expect("flag")).expect("flag drawing")
    }

    pub fn icon_drawing(&self, icon: Icon) -> Drawing {
        Drawing::decode(&self.raw(&self.icons[icon as usize]).expect("icon")).expect("icon drawing")
    }

    /// Raw glyph table of a font, see [`crate::text::Font`].
    pub fn font_data(&self, index: usize) -> Vec<u8> {
        self.raw(&self.fonts[index]).expect("font")
    }

    /// Byte offset of the blob inside `pack.bin`, for the packer's round-trip check.
    pub fn blob_offset(&self) -> usize {
        PACK.len() - self.blob.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_everything() {
        let pack = Pack::embedded();
        assert_eq!(pack.flags.len(), 195);
        assert_eq!(pack.icons.len(), 6);
        assert_eq!(pack.fonts.len(), 2);
        for i in 0..pack.flags.len() {
            let d = pack.flag_drawing(i);
            assert!(!d.ops.is_empty(), "{}", pack.flags[i].name);
        }
    }

    #[test]
    fn regions_line_up() {
        let pack = Pack::embedded();
        let at = |name: &str| pack.flags.iter().find(|f| f.name == name).unwrap().region;
        assert_eq!(at("Vatican City"), Region::Europe);
        assert_eq!(at("Afghanistan"), Region::Asia);
        assert_eq!(at("Yemen"), Region::Asia);
        assert_eq!(at("Algeria"), Region::Africa);
        assert_eq!(at("Zimbabwe"), Region::Africa);
        assert_eq!(at("Antigua and Barbuda"), Region::Americas);
        assert_eq!(at("Venezuela"), Region::Americas);
        assert_eq!(at("Australia"), Region::Oceania);
    }

    #[test]
    fn aliases() {
        let pack = Pack::embedded();
        let uk = pack
            .flags
            .iter()
            .find(|f| f.name == "United Kingdom")
            .unwrap();
        assert_eq!(uk.aliases, ["UK", "Great Britain", "Britain"]);
        let austria = pack.flags.iter().find(|f| f.name == "Austria").unwrap();
        assert!(austria.aliases.is_empty());
        assert!((austria.aspect() - 2.0 / 3.0).abs() < 0.001);
    }
}
