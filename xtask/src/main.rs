//! Asset tooling for the asset pack.
//!
//! ```text
//! cargo xtask unpack   assets/pack.bin -> assets/src   (SVGs + manifest)
//! cargo xtask pack     assets/src      -> assets/pack.bin
//! cargo xtask check    pack in memory and compare with assets/pack.bin
//! ```
//!
//! The SVGs use a strict subset (absolute M/L/Q/C/Z with integer
//! coordinates, solid fills, clip paths) so they round-trip exactly; they
//! also render as-is on GitHub and in any browser. See `src/pack.rs` and
//! `src/vector.rs` in the app for the binary formats.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------------------
// Drawing format (raw, without rasterisation)

#[derive(Clone, Debug, PartialEq)]
enum Op {
    Fill {
        evenodd: bool,
        rgba: [u8; 4],
        segs: Vec<Seg>,
    },
    Clip {
        evenodd: bool,
        segs: Vec<Seg>,
    },
    Pop,
}

#[derive(Clone, Debug, PartialEq)]
enum Seg {
    Move(i32, i32),
    Line(i32, i32),
    Quad(i32, i32, i32, i32),
    Cubic(i32, i32, i32, i32, i32, i32),
    Close,
}

fn varint(b: &[u8], i: &mut usize) -> Result<u32> {
    let (mut v, mut s) = (0u32, 0);
    loop {
        let c = *b.get(*i).ok_or("truncated varint")?;
        *i += 1;
        v |= ((c & 0x7f) as u32) << s;
        if c < 0x80 {
            return Ok(v);
        }
        s += 7;
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn zz(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

fn unzz(v: u32) -> i32 {
    (v >> 1) as i32 ^ -((v & 1) as i32)
}

fn decode(b: &[u8]) -> Result<Vec<Op>> {
    let mut i = 0;
    let hl = varint(b, &mut i)? as usize;
    let mut c = i + hl;
    let byte = |i: usize| {
        b.get(i)
            .copied()
            .ok_or_else(|| "truncated drawing".to_string())
    };
    let mut heads: Vec<(u8, bool, [u8; 4], Vec<u8>)> = Vec::new();
    loop {
        let tag = byte(i)?;
        i += 1;
        match tag {
            0 => break,
            3 => heads.push((3, false, [0; 4], vec![])),
            1 | 2 => {
                let evenodd = byte(i)? == 1;
                i += 1;
                let mut rgba = [0; 4];
                if tag == 1 {
                    rgba.copy_from_slice(b.get(i..i + 4).ok_or("truncated colour")?);
                    i += 4;
                }
                let rest = b.get(i..).ok_or("truncated verbs")?;
                let end = i + rest
                    .iter()
                    .position(|&v| v == 0)
                    .ok_or("unterminated verbs")?;
                heads.push((tag, evenodd, rgba, b[i..end].to_vec()));
                i = end + 1;
            }
            t => return Err(format!("bad tag {t}")),
        }
    }
    let (mut x, mut y) = (0i32, 0i32);
    let mut pt = |c: &mut usize| -> Result<(i32, i32)> {
        x += unzz(varint(b, c)?);
        y += unzz(varint(b, c)?);
        Ok((x, y))
    };
    let mut ops = Vec::new();
    for (tag, evenodd, rgba, verbs) in heads {
        if tag == 3 {
            ops.push(Op::Pop);
            continue;
        }
        let mut segs = Vec::new();
        for v in verbs {
            segs.push(match v {
                1 => {
                    let (a, b) = pt(&mut c)?;
                    Seg::Move(a, b)
                }
                2 => {
                    let (a, b) = pt(&mut c)?;
                    Seg::Line(a, b)
                }
                3 => {
                    let (a, b) = pt(&mut c)?;
                    let (d, e) = pt(&mut c)?;
                    Seg::Quad(a, b, d, e)
                }
                4 => {
                    let (a, b) = pt(&mut c)?;
                    let (d, e) = pt(&mut c)?;
                    let (g, h) = pt(&mut c)?;
                    Seg::Cubic(a, b, d, e, g, h)
                }
                5 => Seg::Close,
                v => return Err(format!("bad verb {v}")),
            });
        }
        ops.push(if tag == 1 {
            Op::Fill {
                evenodd,
                rgba,
                segs,
            }
        } else {
            Op::Clip { evenodd, segs }
        });
    }
    if c != b.len() {
        return Err("trailing bytes".into());
    }
    Ok(ops)
}

fn encode(ops: &[Op]) -> Vec<u8> {
    let mut head = Vec::new();
    let mut coords = Vec::new();
    let (mut x, mut y) = (0i32, 0i32);
    let mut pt = |coords: &mut Vec<u8>, px: i32, py: i32| {
        put_varint(coords, zz(px - x));
        put_varint(coords, zz(py - y));
        (x, y) = (px, py);
    };
    for op in ops {
        let segs = match op {
            Op::Pop => {
                head.push(3);
                continue;
            }
            Op::Fill {
                evenodd,
                rgba,
                segs,
            } => {
                head.extend_from_slice(&[1, *evenodd as u8]);
                head.extend_from_slice(rgba);
                segs
            }
            Op::Clip { evenodd, segs } => {
                head.extend_from_slice(&[2, *evenodd as u8]);
                segs
            }
        };
        for s in segs {
            match *s {
                Seg::Move(a, b) => {
                    head.push(1);
                    pt(&mut coords, a, b);
                }
                Seg::Line(a, b) => {
                    head.push(2);
                    pt(&mut coords, a, b);
                }
                Seg::Quad(a, b, c, d) => {
                    head.push(3);
                    pt(&mut coords, a, b);
                    pt(&mut coords, c, d);
                }
                Seg::Cubic(a, b, c, d, e, f) => {
                    head.push(4);
                    pt(&mut coords, a, b);
                    pt(&mut coords, c, d);
                    pt(&mut coords, e, f);
                }
                Seg::Close => head.push(5),
            }
        }
        head.push(0);
    }
    head.push(0);
    let mut out = Vec::new();
    put_varint(&mut out, head.len() as u32);
    out.extend_from_slice(&head);
    out.extend_from_slice(&coords);
    out
}

// ---------------------------------------------------------------------------
// SVG subset

fn path_data(segs: &[Seg]) -> String {
    let mut d = String::new();
    for s in segs {
        match *s {
            Seg::Move(a, b) => write!(d, "M{a} {b}"),
            Seg::Line(a, b) => write!(d, "L{a} {b}"),
            Seg::Quad(a, b, c, e) => write!(d, "Q{a} {b} {c} {e}"),
            Seg::Cubic(a, b, c, e, f, g) => write!(d, "C{a} {b} {c} {e} {f} {g}"),
            Seg::Close => write!(d, "Z"),
        }
        .unwrap();
    }
    d
}

fn to_svg(ops: &[Op], w: u16, h: u16) -> String {
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{}\" height=\"{}\">\n",
        w / 32,
        h / 32
    );
    let mut clip = 0;
    let mut depth = 0;
    for op in ops {
        let indent = "  ".repeat(depth + 1);
        match op {
            Op::Fill {
                evenodd,
                rgba,
                segs,
            } => {
                let [r, g, b, a] = *rgba;
                s += &format!("{indent}<path fill=\"#{r:02x}{g:02x}{b:02x}\"");
                if a != 255 {
                    s += &format!(" fill-opacity=\"{:.4}\"", a as f32 / 255.0);
                }
                if *evenodd {
                    s += " fill-rule=\"evenodd\"";
                }
                s += &format!(" d=\"{}\"/>\n", path_data(segs));
            }
            Op::Clip { evenodd, segs } => {
                let rule = if *evenodd {
                    " clip-rule=\"evenodd\""
                } else {
                    ""
                };
                s += &format!(
                    "{indent}<clipPath id=\"c{clip}\"><path{rule} d=\"{}\"/></clipPath>\n",
                    path_data(segs)
                );
                s += &format!("{indent}<g clip-path=\"url(#c{clip})\">\n");
                clip += 1;
                depth += 1;
            }
            Op::Pop => {
                depth -= 1;
                s += &format!("{}</g>\n", "  ".repeat(depth + 1));
            }
        }
    }
    s + "</svg>\n"
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    Some(&tag[start..start + tag[start..].find('"')?])
}

fn parse_d(d: &str) -> Result<Vec<Seg>> {
    let mut segs = Vec::new();
    let mut rest = d;
    while let Some(cmd) = rest.chars().next() {
        let end = rest[1..]
            .find(|c: char| c.is_ascii_alphabetic())
            .map_or(rest.len(), |e| e + 1);
        let n: Vec<i32> = rest[1..end]
            .split_ascii_whitespace()
            .map(|v| v.parse().map_err(|_| format!("bad number in {d}")))
            .collect::<Result<_>>()?;
        segs.push(match (cmd, n.as_slice()) {
            ('M', [a, b]) => Seg::Move(*a, *b),
            ('L', [a, b]) => Seg::Line(*a, *b),
            ('Q', [a, b, c, e]) => Seg::Quad(*a, *b, *c, *e),
            ('C', [a, b, c, e, f, g]) => Seg::Cubic(*a, *b, *c, *e, *f, *g),
            ('Z', []) => Seg::Close,
            _ => return Err(format!("unsupported path command {cmd} {n:?}")),
        });
        rest = &rest[end..];
    }
    Ok(segs)
}

/// Parses SVGs written by [`to_svg`] (hand edits must keep to the subset).
fn from_svg(svg: &str) -> Result<(Vec<Op>, u16, u16)> {
    let vb = attr(svg, "viewBox").ok_or("missing viewBox")?;
    let nums: Vec<u16> = vb
        .split_ascii_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let [0, 0, w, h] = nums[..] else {
        return Err(format!("bad viewBox {vb}"));
    };
    let mut ops = Vec::new();
    let mut in_clip = false;
    for raw in svg.split('<').skip(1) {
        let tag = raw.trim_end();
        if tag.starts_with("clipPath") {
            in_clip = true;
        } else if tag.starts_with("/clipPath") {
            in_clip = false;
        } else if tag.starts_with("/g") {
            ops.push(Op::Pop);
        } else if tag.starts_with("path ") {
            let segs = parse_d(attr(tag, "d").ok_or("path without d")?)?;
            if in_clip {
                ops.push(Op::Clip {
                    evenodd: attr(tag, "clip-rule") == Some("evenodd"),
                    segs,
                });
                continue;
            }
            let fill = attr(tag, "fill").ok_or("path without fill")?;
            let hex = fill.trim_start_matches('#');
            let v = u32::from_str_radix(hex, 16).map_err(|_| format!("bad colour {fill}"))?;
            let a = match attr(tag, "fill-opacity") {
                Some(o) => {
                    let v: f32 = o.parse().map_err(|_| format!("bad opacity {o}"))?;
                    (v.clamp(0.0, 1.0) * 255.0).round() as u8
                }
                None => 255,
            };
            let rgba = [(v >> 16) as u8, (v >> 8) as u8, v as u8, a];
            ops.push(Op::Fill {
                evenodd: attr(tag, "fill-rule") == Some("evenodd"),
                rgba,
                segs,
            });
        }
    }
    Ok((ops, w, h))
}

// ---------------------------------------------------------------------------
// Pack container

struct Entry {
    w: u16,
    h: u16,
    raw: Vec<u8>,
}

struct FlagMeta {
    names: String,
    palette: [u8; 9],
    signature: [u8; 12],
}

struct Unpacked {
    flags: Vec<(FlagMeta, Entry)>,
    icons: Vec<Entry>,
    fonts: Vec<Vec<u8>>,
}

fn rd16(b: &[u8], i: &mut usize) -> u16 {
    *i += 2;
    u16::from_le_bytes([b[*i - 2], b[*i - 1]])
}

fn rd32(b: &[u8], i: &mut usize) -> u32 {
    *i += 4;
    u32::from_le_bytes(b[*i - 4..*i].try_into().unwrap())
}

fn read_pack(b: &[u8]) -> Result<Unpacked> {
    let mut i = 0;
    let (nf, ni, nfo) = (rd16(b, &mut i), rd16(b, &mut i), rd16(b, &mut i));
    let mut flags = Vec::new();
    let mut spans = Vec::new();
    for _ in 0..nf {
        let n = b[i] as usize;
        let names = String::from_utf8(b[i + 1..i + 1 + n].to_vec()).map_err(|e| e.to_string())?;
        i += 1 + n;
        let palette = b[i..i + 9].try_into().unwrap();
        let signature = b[i + 9..i + 21].try_into().unwrap();
        i += 21;
        let (w, h) = (rd16(b, &mut i), rd16(b, &mut i));
        spans.push((rd32(b, &mut i), rd32(b, &mut i), rd32(b, &mut i)));
        flags.push((
            FlagMeta {
                names,
                palette,
                signature,
            },
            (w, h),
        ));
    }
    let mut icon_meta = Vec::new();
    for _ in 0..ni {
        let (w, h) = (rd16(b, &mut i), rd16(b, &mut i));
        icon_meta.push((w, h));
        spans.push((rd32(b, &mut i), rd32(b, &mut i), rd32(b, &mut i)));
    }
    for _ in 0..nfo {
        rd32(b, &mut i);
        spans.push((rd32(b, &mut i), rd32(b, &mut i), rd32(b, &mut i)));
    }
    let blob = &b[i..];
    let mut raws = spans.into_iter().map(|(off, len, raw_len)| {
        let packed = &blob[off as usize..(off + len) as usize];
        let raw = miniz_oxide::inflate::decompress_to_vec(packed).map_err(|e| format!("{e:?}"))?;
        if raw.len() != raw_len as usize {
            return Err("length mismatch".to_string());
        }
        Ok(raw)
    });
    let flags = flags
        .into_iter()
        .map(|(m, (w, h))| {
            Ok((
                m,
                Entry {
                    w,
                    h,
                    raw: raws.next().unwrap()?,
                },
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let icons = icon_meta
        .into_iter()
        .map(|(w, h)| {
            Ok(Entry {
                w,
                h,
                raw: raws.next().unwrap()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let fonts = raws.collect::<Result<Vec<_>>>()?;
    Ok(Unpacked {
        flags,
        icons,
        fonts,
    })
}

fn deflate(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = zopfli::DeflateEncoder::new(
        zopfli::Options::default(),
        zopfli::BlockType::Dynamic,
        &mut out,
    );
    enc.write_all(raw).unwrap();
    enc.finish().unwrap();
    out
}

fn write_pack(u: &Unpacked) -> Vec<u8> {
    let mut head = Vec::new();
    let mut blob = Vec::new();
    head.extend_from_slice(&(u.flags.len() as u16).to_le_bytes());
    head.extend_from_slice(&(u.icons.len() as u16).to_le_bytes());
    head.extend_from_slice(&(u.fonts.len() as u16).to_le_bytes());
    let mut span = |head: &mut Vec<u8>, raw: &[u8]| {
        let packed = deflate(raw);
        head.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        head.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        head.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        blob.extend_from_slice(&packed);
    };
    for (m, e) in &u.flags {
        head.push(m.names.len() as u8);
        head.extend_from_slice(m.names.as_bytes());
        head.extend_from_slice(&m.palette);
        head.extend_from_slice(&m.signature);
        head.extend_from_slice(&e.w.to_le_bytes());
        head.extend_from_slice(&e.h.to_le_bytes());
        span(&mut head, &e.raw);
    }
    for e in &u.icons {
        head.extend_from_slice(&e.w.to_le_bytes());
        head.extend_from_slice(&e.h.to_le_bytes());
        span(&mut head, &e.raw);
    }
    for f in &u.fonts {
        head.extend_from_slice(&0u32.to_le_bytes());
        span(&mut head, f);
    }
    head.extend_from_slice(&blob);
    head
}

// ---------------------------------------------------------------------------
// Source tree: assets/src

const ICONS: [&str; 6] = ["back", "sun", "moon", "contrast", "check", "cross"];
const FONTS: [&str; 2] = ["manrope-regular", "manrope-bold"];

fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        let c = match c {
            'ã' | 'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ü' => 'u',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    s.trim_end_matches('-').to_string()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|v| format!("{v:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| format!("bad hex {s}")))
        .collect()
}

fn unpack(root: &Path) -> Result<()> {
    let pack = fs::read(root.join("assets/pack.bin")).map_err(|e| e.to_string())?;
    let u = read_pack(&pack)?;
    let src = root.join("assets/src");
    for dir in ["flags", "icons", "fonts"] {
        fs::create_dir_all(src.join(dir)).map_err(|e| e.to_string())?;
    }
    let mut manifest = String::from(
        "# One flag per line, in pack order (grouped by region).\n\
         # file | name | aliases... ; palette (3 × RGB) ; signature\n\
         # The palette colours the backdrop ribbons. The signature is opaque\n\
         # data carried over from the original pack.\n",
    );
    for (i, (m, e)) in u.flags.iter().enumerate() {
        let file = format!("{i:03}-{}.svg", slug(m.names.split('|').next().unwrap()));
        let svg = to_svg(&decode(&e.raw)?, e.w, e.h);
        fs::write(src.join("flags").join(&file), svg).map_err(|e| e.to_string())?;
        writeln!(
            manifest,
            "{file} | {} ; {} ; {}",
            m.names.replace('|', " | ").trim_end_matches(" | "),
            hex(&m.palette),
            hex(&m.signature)
        )
        .unwrap();
    }
    fs::write(src.join("flags.txt"), manifest).map_err(|e| e.to_string())?;
    for (e, name) in u.icons.iter().zip(ICONS) {
        fs::write(
            src.join(format!("icons/{name}.svg")),
            to_svg(&decode(&e.raw)?, e.w, e.h),
        )
        .map_err(|e| e.to_string())?;
    }
    for (f, name) in u.fonts.iter().zip(FONTS) {
        fs::write(src.join(format!("fonts/{name}.glyphs")), f).map_err(|e| e.to_string())?;
    }
    println!(
        "unpacked {} flags, {} icons, {} fonts into {}",
        u.flags.len(),
        u.icons.len(),
        u.fonts.len(),
        src.display()
    );
    Ok(())
}

fn load_sources(root: &Path) -> Result<Unpacked> {
    let src = root.join("assets/src");
    let manifest = fs::read_to_string(src.join("flags.txt")).map_err(|e| e.to_string())?;
    let mut flags = Vec::new();
    for line in manifest
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let parts: Vec<&str> = line.split(';').map(str::trim).collect();
        let [names, palette, signature] = parts[..] else {
            return Err(format!("bad manifest line: {line}"));
        };
        let mut names = names.split('|').map(str::trim);
        let file = names.next().unwrap();
        let names: Vec<&str> = names.collect();
        // A name without aliases keeps its trailing '|', as in the original pack.
        let joined = if names.len() == 1 {
            format!("{}|", names[0])
        } else {
            names.join("|")
        };
        let svg =
            fs::read_to_string(src.join("flags").join(file)).map_err(|e| format!("{file}: {e}"))?;
        let (ops, w, h) = from_svg(&svg).map_err(|e| format!("{file}: {e}"))?;
        let meta = FlagMeta {
            names: joined,
            palette: unhex(palette)?
                .try_into()
                .map_err(|_| "palette must be 9 bytes")?,
            signature: unhex(signature)?
                .try_into()
                .map_err(|_| "signature must be 12 bytes")?,
        };
        flags.push((
            meta,
            Entry {
                w,
                h,
                raw: encode(&ops),
            },
        ));
    }
    let icons = ICONS
        .iter()
        .map(|name| {
            let svg = fs::read_to_string(src.join(format!("icons/{name}.svg")))
                .map_err(|e| e.to_string())?;
            let (ops, w, h) = from_svg(&svg)?;
            Ok(Entry {
                w,
                h,
                raw: encode(&ops),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let fonts = FONTS
        .iter()
        .map(|name| fs::read(src.join(format!("fonts/{name}.glyphs"))).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>>>()?;
    Ok(Unpacked {
        flags,
        icons,
        fonts,
    })
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn main() {
    let root = root();
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let result = match cmd.as_str() {
        "unpack" => unpack(&root),
        "pack" => load_sources(&root).and_then(|u| {
            let bytes = write_pack(&u);
            fs::write(root.join("assets/pack.bin"), &bytes).map_err(|e| e.to_string())?;
            println!(
                "wrote assets/pack.bin ({} bytes, {} flags)",
                bytes.len(),
                u.flags.len()
            );
            Ok(())
        }),
        "check" => load_sources(&root).and_then(|u| {
            let built = write_pack(&u);
            let current = fs::read(root.join("assets/pack.bin")).map_err(|e| e.to_string())?;
            if built == current {
                println!(
                    "assets/pack.bin is up to date ({} bytes, byte-identical)",
                    built.len()
                );
                Ok(())
            } else {
                Err("assets/pack.bin differs from assets/src; run `cargo xtask pack`".into())
            }
        }),
        _ => Err("usage: cargo xtask <unpack|pack|check>".into()),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 8192 4096\">\n{body}\n</svg>"
        )
    }

    #[test]
    fn accepts_the_subset() {
        let (ops, w, h) = from_svg(&svg(r##"<path fill="#ff0000" fill-opacity="0.5020" fill-rule="evenodd" d="M0 0L8192 0Q10 10 20 20C1 2 3 4 5 6Z"/>"##)).unwrap();
        assert_eq!((w, h), (8192, 4096));
        assert_eq!(
            ops,
            [Op::Fill {
                evenodd: true,
                rgba: [255, 0, 0, 128],
                segs: vec![
                    Seg::Move(0, 0),
                    Seg::Line(8192, 0),
                    Seg::Quad(10, 10, 20, 20),
                    Seg::Cubic(1, 2, 3, 4, 5, 6),
                    Seg::Close
                ],
            }]
        );
    }

    #[test]
    fn rejects_what_the_packer_cannot_encode() {
        let cases = [
            (
                "<svg><path fill=\"#000000\" d=\"M0 0\"/></svg>",
                "missing viewBox",
            ),
            (
                &svg(r##"<path fill="#000000" d="m0 0l10 10z"/>"##),
                "unsupported path command",
            ),
            (&svg(r##"<path fill="#000000" d="M0.5 0"/>"##), "bad number"),
            (&svg(r##"<path fill="red" d="M0 0"/>"##), "bad colour"),
            (&svg(r##"<path fill="#000000"/>"##), "path without d"),
            (&svg(r##"<path d="M0 0"/>"##), "path without fill"),
            (
                &svg(r##"<path fill="#000000" fill-opacity="half" d="M0 0"/>"##),
                "bad opacity",
            ),
        ];
        for (input, expected) in cases {
            let err = from_svg(input).unwrap_err();
            assert!(
                err.contains(expected),
                "{input:?}: got {err:?}, expected {expected:?}"
            );
        }
    }

    #[test]
    fn rejects_corrupt_drawings() {
        assert!(decode(&[2, 9, 0]).is_err(), "unknown tag");
        assert!(decode(&[5, 1, 0, 0, 0, 0]).is_err(), "truncated");
        let mut ok = encode(&[Op::Fill {
            evenodd: false,
            rgba: [1, 2, 3, 255],
            segs: vec![Seg::Move(1, 2), Seg::Close],
        }]);
        assert!(decode(&ok).is_ok());
        ok.push(0);
        assert!(decode(&ok).is_err(), "trailing bytes");
    }

    #[test]
    fn drawings_round_trip_through_svg() {
        let u = read_pack(&fs::read(root().join("assets/pack.bin")).unwrap()).unwrap();
        for (m, e) in &u.flags {
            let ops = decode(&e.raw).unwrap();
            assert_eq!(encode(&ops), e.raw, "{}", m.names);
            let (back, w, h) = from_svg(&to_svg(&ops, e.w, e.h)).unwrap();
            assert_eq!((back, w, h), (ops, e.w, e.h), "{}", m.names);
        }
    }
}
