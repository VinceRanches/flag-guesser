//! Compact vector drawings and their rasterisation with tiny-skia.
//!
//! A drawing is a header of paint operations followed by a stream of
//! coordinates:
//!
//! ```text
//! drawing := varint(header_len) header coords
//! header  := op* 0x00
//! op      := 0x01 rule:u8 rgba:[u8; 4] verb* 0x00     fill a path
//!          | 0x02 rule:u8 verb* 0x00                 push a clip path
//!          | 0x03                                    pop the last clip
//! verb    := 1 move | 2 line | 3 quad | 4 cubic | 5 close
//! coords  := zigzag varint (dx, dy) per point
//! ```
//!
//! `rule` is 0 for non-zero winding and 1 for even-odd. Coordinates are
//! deltas from the previous point (across paths too), on a grid where the
//! drawing is 8192 units wide. Most flags are a few dozen bytes; detailed
//! coats of arms are a few kilobytes after deflate.

use tiny_skia::{FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Transform};

pub enum Op {
    Fill {
        rule: FillRule,
        rgba: [u8; 4],
        path: Path,
    },
    PushClip {
        rule: FillRule,
        path: Path,
    },
    PopClip,
}

pub struct Drawing {
    pub ops: Vec<Op>,
}

#[derive(Debug)]
pub struct EmptyDrawing;

fn varint(b: &[u8], i: &mut usize) -> Result<u32, EmptyDrawing> {
    let (mut v, mut shift) = (0u32, 0);
    loop {
        let c = *b.get(*i).ok_or(EmptyDrawing)?;
        *i += 1;
        v |= ((c & 0x7f) as u32) << shift;
        if c < 0x80 {
            return Ok(v);
        }
        shift += 7;
        if shift > 28 {
            return Err(EmptyDrawing);
        }
    }
}

fn zigzag(v: u32) -> i32 {
    (v >> 1) as i32 ^ -((v & 1) as i32)
}

struct Header {
    tag: u8,
    rule: FillRule,
    rgba: [u8; 4],
    verbs: Vec<u8>,
}

impl Drawing {
    pub fn decode(b: &[u8]) -> Result<Drawing, EmptyDrawing> {
        let mut i = 0;
        let header_len = varint(b, &mut i)? as usize;
        let mut coords = i + header_len;

        let mut headers = Vec::new();
        loop {
            let tag = *b.get(i).ok_or(EmptyDrawing)?;
            i += 1;
            match tag {
                0 => break,
                3 => headers.push(Header {
                    tag,
                    rule: FillRule::Winding,
                    rgba: [0; 4],
                    verbs: vec![],
                }),
                1 | 2 => {
                    let rule = if *b.get(i).ok_or(EmptyDrawing)? == 1 {
                        FillRule::EvenOdd
                    } else {
                        FillRule::Winding
                    };
                    i += 1;
                    let mut rgba = [0; 4];
                    if tag == 1 {
                        rgba.copy_from_slice(b.get(i..i + 4).ok_or(EmptyDrawing)?);
                        i += 4;
                    }
                    let end = i + b[i..].iter().position(|&v| v == 0).ok_or(EmptyDrawing)?;
                    headers.push(Header {
                        tag,
                        rule,
                        rgba,
                        verbs: b[i..end].to_vec(),
                    });
                    i = end + 1;
                }
                _ => return Err(EmptyDrawing),
            }
        }

        let (mut x, mut y) = (0i32, 0i32);
        let mut next = |coords: &mut usize| -> Result<(f32, f32), EmptyDrawing> {
            x += zigzag(varint(b, coords)?);
            y += zigzag(varint(b, coords)?);
            Ok((x as f32, y as f32))
        };

        let mut ops = Vec::with_capacity(headers.len());
        for h in headers {
            if h.tag == 3 {
                ops.push(Op::PopClip);
                continue;
            }
            let mut pb = PathBuilder::with_capacity(h.verbs.len(), h.verbs.len() * 2);
            for verb in h.verbs {
                match verb {
                    1 => {
                        let (px, py) = next(&mut coords)?;
                        pb.move_to(px, py)
                    }
                    2 => {
                        let (px, py) = next(&mut coords)?;
                        pb.line_to(px, py)
                    }
                    3 => {
                        let (x1, y1) = next(&mut coords)?;
                        let (px, py) = next(&mut coords)?;
                        pb.quad_to(x1, y1, px, py)
                    }
                    4 => {
                        let (x1, y1) = next(&mut coords)?;
                        let (x2, y2) = next(&mut coords)?;
                        let (px, py) = next(&mut coords)?;
                        pb.cubic_to(x1, y1, x2, y2, px, py)
                    }
                    5 => pb.close(),
                    _ => return Err(EmptyDrawing),
                }
            }
            // A degenerate path (e.g. a hairline that collapsed) is skipped, not an error.
            let Some(path) = pb.finish() else { continue };
            ops.push(match h.tag {
                1 => Op::Fill {
                    rule: h.rule,
                    rgba: h.rgba,
                    path,
                },
                _ => Op::PushClip { rule: h.rule, path },
            });
        }
        if coords != b.len() || ops.is_empty() {
            return Err(EmptyDrawing);
        }
        Ok(Drawing { ops })
    }

    /// Renders in colour into a premultiplied RGBA pixmap. `transform` maps
    /// drawing units to pixels.
    pub fn render(&self, width: u32, height: u32, transform: Transform) -> Pixmap {
        let mut pixmap = Pixmap::new(width.max(1), height.max(1)).unwrap();
        let mut clips: Vec<Mask> = Vec::new();
        let mut paint = Paint::default();
        for op in &self.ops {
            match op {
                Op::Fill { rule, rgba, path } => {
                    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
                    pixmap.fill_path(path, &paint, *rule, transform, clips.last());
                }
                Op::PushClip { rule, path } => {
                    let mask = match clips.last() {
                        Some(outer) => {
                            let mut m = outer.clone();
                            m.intersect_path(path, *rule, true, transform);
                            m
                        }
                        None => {
                            let mut m = Mask::new(pixmap.width(), pixmap.height()).unwrap();
                            m.fill_path(path, *rule, true, transform);
                            m
                        }
                    };
                    clips.push(mask);
                }
                Op::PopClip => {
                    clips.pop();
                }
            }
        }
        pixmap
    }

    /// Renders coverage only, ignoring colours; used for icons, which are
    /// tinted at draw time.
    pub fn render_mask(&self, width: u32, height: u32, transform: Transform) -> Mask {
        let mut pb = PathBuilder::new();
        for op in &self.ops {
            if let Op::Fill { path, .. } = op {
                pb.push_path(path);
            }
        }
        let mut mask = Mask::new(width.max(1), height.max(1)).unwrap();
        if let Some(path) = pb.finish() {
            mask.fill_path(&path, FillRule::Winding, true, transform);
        }
        mask
    }
}

/// True when a rendered flag is mostly pale along its border, so it needs a
/// hairline to stand out from a light background (Japan, Cyprus, ...).
pub fn has_pale_edge(pixmap: &Pixmap) -> bool {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let px = pixmap.data();
    let mut pale = 0;
    let mut total = 0;
    let mut check = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        let (r, g, b) = (px[i] as u32, px[i + 1] as u32, px[i + 2] as u32);
        total += 1;
        if r + g + b > 3 * 225 {
            pale += 1;
        }
    };
    for x in 0..w {
        check(x, 0);
        check(x, h - 1);
    }
    for y in 0..h {
        check(0, y);
        check(w - 1, y);
    }
    pale * 5 > total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Pack;

    fn pixel(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.width() + x) * 4) as usize;
        p.data()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn austria_is_red_white_red() {
        let pack = Pack::embedded();
        let i = pack.flags.iter().position(|f| f.name == "Austria").unwrap();
        let d = pack.flag_drawing(i);
        let s = 90.0 / 8192.0;
        let p = d.render(90, 60, Transform::from_scale(s, s));
        assert_eq!(pixel(&p, 45, 5), [0xed, 0x29, 0x39, 0xff]);
        assert_eq!(pixel(&p, 45, 30), [0xff, 0xff, 0xff, 0xff]);
        assert_eq!(pixel(&p, 45, 55), [0xed, 0x29, 0x39, 0xff]);
    }

    #[test]
    fn every_drawing_decodes_and_uses_every_byte() {
        let pack = Pack::embedded();
        for f in &pack.flags {
            Drawing::decode(&pack.raw(&f.entry).unwrap()).unwrap_or_else(|_| panic!("{}", f.name));
        }
        for e in &pack.icons {
            Drawing::decode(&pack.raw(e).unwrap()).unwrap();
        }
    }

    #[test]
    fn pale_edges() {
        let pack = Pack::embedded();
        let pale = |name: &str| {
            let i = pack.flags.iter().position(|f| f.name == name).unwrap();
            let f = &pack.flags[i];
            let w = 120;
            let h = (w as f32 * f.aspect()).round() as u32;
            let s = w as f32 / 8192.0;
            has_pale_edge(
                &pack
                    .flag_drawing(i)
                    .render(w, h, Transform::from_scale(s, s)),
            )
        };
        assert!(pale("Japan"));
        assert!(pale("Cyprus"));
        assert!(!pale("Germany"));
        assert!(!pale("Brazil"));
    }
}
