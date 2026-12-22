//! Reusable controls and layout helpers shared by the screens.

use super::{App, Id, ease_out};
use crate::draw::{Align, Cmd, Frame, Rect, Rgba, mix, rgb, with_alpha};
use crate::pack::Icon;
use crate::text::{Font, Weight};

pub(super) const ACCENT: u32 = 0x2f7bea;
pub(super) const GREEN: u32 = 0x30a46c;
pub(super) const RED: u32 = 0xe5484d;

/// Theme colours, blended between light and dark while the theme changes.
pub(super) struct Colors {
    /// Text on tinted (accent, green, red) surfaces.
    pub on_tint: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
}

/// How a line of text looks. Sizes are in dp.
#[derive(Clone, Copy)]
pub(super) struct TextStyle {
    pub weight: Weight,
    pub size: f32,
    pub color: Rgba,
    pub align: Align,
}

impl TextStyle {
    pub fn bold(size: f32, color: Rgba) -> TextStyle {
        TextStyle {
            weight: Weight::Bold,
            size,
            color,
            align: Align::Left,
        }
    }
    pub fn regular(size: f32, color: Rgba) -> TextStyle {
        TextStyle {
            weight: Weight::Regular,
            size,
            color,
            align: Align::Left,
        }
    }
    pub fn centered(self) -> TextStyle {
        TextStyle {
            align: Align::Center,
            ..self
        }
    }
    pub fn faded(self, alpha: f32) -> TextStyle {
        TextStyle {
            color: with_alpha(self.color, alpha),
            ..self
        }
    }
}

/// A full-width text button.
pub(super) struct Button<'a> {
    pub id: Id,
    pub rect: Rect,
    pub label: &'a str,
    /// Solid colour; `None` is plain glass.
    pub tint: Option<u32>,
    pub alpha: f32,
}

/// A segmented control: one of several labelled choices.
pub(super) struct Segmented<'a> {
    pub rect: Rect,
    pub labels: &'a [String],
    pub selected: usize,
    /// Animated position of the selection thumb, in segments.
    pub thumb: f32,
    pub id: fn(u8) -> Id,
    pub alpha: f32,
}

/// A key on the on-screen keyboard.
pub(super) struct KeyCap<'a> {
    pub id: Id,
    pub rect: Rect,
    pub label: &'a str,
    pub size: f32,
    pub tint: Option<u32>,
    pub alpha: f32,
    pub enabled: bool,
}

impl App {
    pub(super) fn colors(&self) -> Colors {
        let d = self.dark;
        Colors {
            on_tint: [1.0, 1.0, 1.0, 1.0],
            text: mix(rgb(0x0010_141c), rgb(0x00f2_f4f7), d),
            muted: mix(rgb(0x005b_6270), rgb(0x00a3_a9b4), d),
        }
    }

    pub(super) fn font(&self, w: Weight) -> &Font {
        self.assets.fonts.get(w)
    }

    /// The centred content column, inside the system bars.
    pub(super) fn content(&self) -> Rect {
        let w = (self.width - self.px(40.0)).min(self.px(480.0));
        Rect::new(
            (self.width - w) / 2.0,
            self.inset_top,
            w,
            self.height - self.inset_top - self.inset_bottom,
        )
    }

    /// Slide-and-fade for content entering after a screen change; `order`
    /// staggers groups. Returns (alpha, vertical offset in pixels).
    pub(super) fn entering(&self, order: f32) -> (f32, f32) {
        let t = ease_out(((self.enter - order * 0.08) / (1.0 - order * 0.08)).max(0.0));
        (t, (1.0 - t) * self.px(18.0))
    }

    pub(super) fn text(&self, f: &mut Frame, x: f32, y: f32, text: &str, style: TextStyle) {
        f.push(Cmd::Text {
            x,
            y,
            text: text.to_string(),
            weight: style.weight,
            size: self.px(style.size),
            color: style.color,
            align: style.align,
        });
    }

    /// Baseline that centres capital letters vertically in `rect`.
    pub(super) fn centered_baseline(&self, rect: Rect, weight: Weight, size: f32) -> f32 {
        rect.center_y() + self.font(weight).cap_px(self.px(size)) / 2.0
    }

    /// Hit-tests a widget. Returns (held, clicked).
    pub(super) fn button(&mut self, id: Id, rect: Rect, enabled: bool) -> (bool, bool) {
        let p = &mut self.pointer;
        if !enabled {
            return (false, false);
        }
        let hit = rect.contains(p.x, p.y);
        if p.pressed && hit && p.active.is_none() {
            p.active = Some(id);
        }
        let mine = p.active == Some(id);
        // A little slack so a finger that drifts off the edge still counts.
        let slack = rect.inset(-12.0 * self.dp).contains(p.x, p.y);
        let held = mine && p.down && slack && !(p.dragging && id == Id::List);
        let clicked = mine && p.released && slack && !p.dragging;
        (held, clicked)
    }

    /// Animated press amount (0..1) for a widget.
    pub(super) fn press_amount(&mut self, id: Id, held: bool) -> f32 {
        let dt = self.dt;
        let (v, drawn) = self.press.entry(id).or_default();
        *drawn = self.time;
        super::approach(
            v,
            f32::from(u8::from(held)),
            if held { 30.0 } else { 12.0 },
            dt,
        );
        *v
    }

    pub(super) fn text_button(&mut self, f: &mut Frame, b: &Button) -> bool {
        let (held, clicked) = self.button(b.id, b.rect, b.alpha > 0.5);
        let p = self.press_amount(b.id, held);
        let c = self.colors();
        let r = b.rect.scale(1.0 - 0.03 * p);
        let (tint, fg) = match b.tint {
            Some(hex) => (with_alpha(rgb(hex), 0.92 - 0.1 * p), c.on_tint),
            None => ([c.text[0], c.text[1], c.text[2], 0.06 * p], c.text),
        };
        f.push(Cmd::Panel {
            rect: r,
            radius: self.px(18.0),
            tint,
            glass: true,
            shadow: self.px(10.0),
            alpha: b.alpha,
        });
        let base = self.centered_baseline(r, Weight::Bold, 17.0);
        self.text(
            f,
            r.center_x(),
            base,
            b.label,
            TextStyle::bold(17.0, fg).centered().faded(b.alpha),
        );
        if clicked {
            self.haptic(super::Haptic::Tap);
        }
        clicked
    }

    pub(super) fn icon_button(
        &mut self,
        f: &mut Frame,
        id: Id,
        rect: Rect,
        icon: Icon,
        alpha: f32,
    ) -> bool {
        let (held, clicked) = self.button(id, rect, alpha > 0.5);
        let p = self.press_amount(id, held);
        let c = self.colors();
        let r = rect.scale(1.0 - 0.06 * p);
        f.push(Cmd::Panel {
            rect: r,
            radius: r.h / 2.0,
            tint: with_alpha(c.text, 0.06 * p),
            glass: true,
            shadow: self.px(8.0),
            alpha,
        });
        f.push(Cmd::Icon {
            rect: r.scale(0.5),
            icon,
            color: with_alpha(c.text, alpha),
        });
        if clicked {
            self.haptic(super::Haptic::Tap);
        }
        clicked
    }

    /// Draws a segmented control. Returns the segment tapped, if it changed.
    pub(super) fn segmented(&mut self, f: &mut Frame, s: &Segmented) -> Option<usize> {
        let c = self.colors();
        let rect = s.rect;
        f.push(Cmd::Panel {
            rect,
            radius: self.px(14.0),
            tint: with_alpha(c.text, 0.07),
            glass: false,
            shadow: 0.0,
            alpha: s.alpha,
        });
        let pad = self.px(4.0);
        let seg_w = (rect.w - 2.0 * pad) / s.labels.len() as f32;
        let thumb = Rect::new(
            rect.x + pad + s.thumb * seg_w,
            rect.y + pad,
            seg_w,
            rect.h - 2.0 * pad,
        );
        f.push(Cmd::Panel {
            rect: thumb,
            radius: self.px(11.0),
            tint: [1.0, 1.0, 1.0, 0.0],
            glass: true,
            shadow: self.px(6.0),
            alpha: s.alpha,
        });
        let mut tapped = None;
        for (i, label) in s.labels.iter().enumerate() {
            let seg = Rect::new(rect.x + pad + i as f32 * seg_w, rect.y, seg_w, rect.h);
            let (_, clicked) = self.button((s.id)(i as u8), seg, s.alpha > 0.5);
            if clicked && i != s.selected {
                tapped = Some(i);
            }
            let near = (1.0 - (s.thumb - i as f32).abs()).clamp(0.0, 1.0);
            let style = TextStyle::bold(15.0, mix(c.muted, c.text, near))
                .centered()
                .faded(s.alpha);
            let base = self.centered_baseline(seg, Weight::Bold, 15.0);
            self.text(f, seg.center_x(), base, label, style);
        }
        if tapped.is_some() {
            self.haptic(super::Haptic::Tap);
        }
        tapped
    }

    pub(super) fn key_cap(&mut self, f: &mut Frame, k: &KeyCap) -> bool {
        let (held, clicked) = self.button(k.id, k.rect, k.enabled && k.alpha > 0.3);
        let p = self.press_amount(k.id, held);
        let c = self.colors();
        let (tint, fg) = match k.tint {
            Some(hex) => (with_alpha(rgb(hex), 0.92), c.on_tint),
            None => (with_alpha(c.text, 0.10 * p), c.text),
        };
        let r = k.rect.scale(1.0 - 0.05 * p);
        f.push(Cmd::Panel {
            rect: r,
            radius: self.px(11.0),
            tint,
            glass: true,
            shadow: self.px(4.0),
            alpha: k.alpha,
        });
        let base = self.centered_baseline(r, Weight::Bold, k.size) - p * self.px(1.0);
        self.text(
            f,
            r.center_x(),
            base,
            k.label,
            TextStyle::bold(k.size, fg).centered().faded(k.alpha),
        );
        if clicked {
            self.haptic(super::Haptic::Tap);
        }
        clicked
    }

    /// Draws a flag fitted inside `area`, with a soft shadow, shifted by `dx`.
    pub(super) fn flag_card(&self, f: &mut Frame, area: Rect, index: usize, alpha: f32, dx: f32) {
        let aspect = self.assets.pack.flags[index].aspect();
        let mut w = area.w;
        let mut h = w * aspect;
        if h > area.h {
            h = area.h;
            w = h / aspect;
        }
        let rect = Rect::new(
            area.center_x() - w / 2.0 + dx,
            area.center_y() - h / 2.0,
            w,
            h,
        );
        let radius = self.px(14.0).min(h * 0.12);
        f.push(Cmd::Panel {
            rect,
            radius,
            tint: [0.0; 4],
            glass: false,
            shadow: self.px(22.0),
            alpha,
        });
        f.push(Cmd::Flag {
            rect,
            radius,
            index,
            alpha,
        });
    }
}
