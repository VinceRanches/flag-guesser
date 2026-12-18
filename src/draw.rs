//! A retained list of drawing commands for one frame.
//!
//! The UI builds a [`Frame`] without touching OpenGL; the renderer in
//! [`crate::gl`] turns it into draw calls. Keeping the two apart means the
//! game and layout code build and test on any host.

use crate::pack::Icon;
use crate::text::Weight;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    pub fn translate(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    /// Scales around the centre.
    pub fn scale(&self, s: f32) -> Rect {
        let (w, h) = (self.w * s, self.h * s);
        Rect::new(
            self.x + (self.w - w) / 2.0,
            self.y + (self.h - h) / 2.0,
            w,
            h,
        )
    }
    pub fn center_x(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
}

pub type Rgba = [f32; 4];

pub fn rgb(hex: u32) -> Rgba {
    [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
        1.0,
    ]
}

pub fn with_alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// A rounded rectangle: frosted glass over the backdrop and/or a flat
    /// tint, with an optional soft shadow (`u_glass`, `u_tint`, `u_shadow`).
    Panel {
        rect: Rect,
        radius: f32,
        tint: Rgba,
        glass: bool,
        shadow: f32,
        alpha: f32,
    },
    /// A flag with rounded corners. Pale flags get a hairline edge.
    Flag {
        rect: Rect,
        radius: f32,
        index: usize,
        alpha: f32,
    },
    /// One line of text. `y` is the baseline.
    Text {
        x: f32,
        y: f32,
        text: String,
        weight: Weight,
        size: f32,
        color: Rgba,
        align: Align,
    },
    Icon {
        rect: Rect,
        icon: Icon,
        color: Rgba,
    },
    /// Restricts the following commands to a rectangle (`None` lifts it).
    Clip(Option<Rect>),
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    /// Pixels per dp.
    pub dp: f32,
    pub dark: f32,
    /// Ribbon colours of the backdrop, linear 0..1 RGB.
    pub palette: [[f32; 3]; 3],
    /// Phase of the ribbon wave, in radians.
    pub phase: f32,
    pub cmds: Vec<Cmd>,
}

impl Frame {
    pub fn push(&mut self, cmd: Cmd) {
        self.cmds.push(cmd);
    }
}
