//! Turns flags, text and icons into images ready to upload as textures.
//!
//! Shared by both renderers (OpenGL ES on Android, Metal on iOS), so an
//! image has the same size, the same pixels and the same place on either.

use tiny_skia::Transform;

use crate::draw::{Align, Rect};
use crate::pack::Icon;
use crate::text::Weight;
use crate::ui::Assets;
use crate::vector::has_pale_edge;

/// Everything an image depends on, used as its cache key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Flag {
        index: usize,
        width: u32,
    },
    Text {
        text: String,
        weight: Weight,
        /// Font size in quarter pixels.
        size_q: u32,
    },
    Icon {
        icon: Icon,
        size: u32,
    },
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Flags: premultiplied RGBA8. Text and icons: 8-bit coverage.
    pub data: Vec<u8>,
    /// Text: baseline offset. Flags: 1 when the flag needs a hairline edge.
    pub extra: f32,
}

/// Flag images come in a few sizes, 1.5× apart, so animations that change a
/// flag's size don't rasterise it again every frame.
fn flag_bucket(width: f32) -> u32 {
    let mut b = 48.0f32;
    while b < width && b < 2048.0 {
        b *= 1.5;
    }
    b.round() as u32
}

impl Key {
    /// The image for a flag drawn `width` pixels wide.
    pub fn flag(index: usize, width: f32) -> Key {
        Key::Flag {
            index,
            width: flag_bucket(width),
        }
    }

    pub fn text(text: &str, weight: Weight, size: f32) -> Key {
        Key::Text {
            text: text.to_owned(),
            weight,
            size_q: (size * 4.0).round() as u32,
        }
    }

    /// The image for an icon drawn `width` pixels wide.
    pub fn icon(icon: Icon, width: f32) -> Key {
        Key::Icon {
            icon,
            size: width.round().max(1.0) as u32,
        }
    }

    /// True for coverage images (one byte per pixel), false for colour.
    pub fn is_mask(&self) -> bool {
        !matches!(self, Key::Flag { .. })
    }

    pub fn rasterise(&self, assets: &Assets) -> Image {
        match self {
            Key::Flag { index, width } => {
                let aspect = assets.pack.flags[*index].aspect();
                let height = ((*width as f32) * aspect).round().max(1.0) as u32;
                let s = *width as f32 / 8192.0;
                let pixmap = assets.pack.flag_drawing(*index).render(
                    *width,
                    height,
                    Transform::from_scale(s, s),
                );
                Image {
                    width: *width,
                    height,
                    extra: has_pale_edge(&pixmap) as u8 as f32,
                    data: pixmap.take(),
                }
            }
            Key::Text {
                text,
                weight,
                size_q,
            } => {
                let (mask, baseline) = assets.fonts.get(*weight).render(text, *size_q as f32 / 4.0);
                Image {
                    width: mask.width(),
                    height: mask.height(),
                    extra: baseline,
                    data: mask.take(),
                }
            }
            Key::Icon { icon, size } => {
                let s = *size as f32 / 8192.0;
                let mask = assets.pack.icon_drawing(*icon).render_mask(
                    *size,
                    *size,
                    Transform::from_scale(s, s),
                );
                Image {
                    width: *size,
                    height: *size,
                    extra: 0.0,
                    data: mask.take(),
                }
            }
        }
    }

    /// The left edge of a text image whose line is aligned to `x`. Images
    /// have a 2 px margin, and icons and flags are placed by their rect.
    pub fn text_left(&self, assets: &Assets, x: f32, align: Align) -> f32 {
        let Key::Text {
            text,
            weight,
            size_q,
        } = self
        else {
            return x;
        };
        let advance = assets
            .fonts
            .get(*weight)
            .measure(text, *size_q as f32 / 4.0);
        let left = match align {
            Align::Left => x,
            Align::Center => x - advance / 2.0,
            Align::Right => x - advance,
        } - 2.0;
        left.round()
    }
}

/// The quad a panel is drawn on: its rect plus the reach of its shadow.
pub fn panel_quad(rect: Rect, shadow: f32) -> Rect {
    let reach = shadow * 1.25 + 2.0;
    rect.inset(-reach)
}
