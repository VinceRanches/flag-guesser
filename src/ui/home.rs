//! Home: title, a rotating showcase flag, settings, best score and start.

use super::widgets::{ACCENT, Button, Segmented, TextStyle};
use super::{App, Id, ease_out};
use crate::draw::{Cmd, Frame, Rect};
use crate::game::{LENGTHS, Mode, Theme};
use crate::pack::Icon;
use crate::text::Weight;

impl App {
    pub(super) fn home(&mut self, f: &mut Frame) {
        let c = self.colors();
        let area = self.content();
        let top = area.y + self.px(12.0);

        // Theme switch: system → light → dark.
        let (a0, dy0) = self.entering(0.0);
        let icon = match self.saved.settings.theme {
            Theme::System => Icon::Contrast,
            Theme::Light => Icon::Sun,
            Theme::Dark => Icon::Moon,
        };
        let theme_rect = Rect::new(
            area.right() - self.px(44.0),
            top + dy0,
            self.px(44.0),
            self.px(44.0),
        );
        if self.icon_button(f, Id::Theme, theme_rect, icon, a0) {
            self.saved.settings.theme = self.saved.settings.theme.next();
            self.save();
        }

        let title_base = top + self.px(44.0 + 48.0);
        self.text(
            f,
            area.x,
            title_base + dy0,
            "Flag Guesser",
            TextStyle::bold(36.0, c.text).faded(a0),
        );

        // Buttons, anchored to the bottom.
        let button_h = self.px(56.0);
        let gap = self.px(12.0);
        let bottom = area.bottom() - self.px(20.0);
        let new_rect = Rect::new(area.x, bottom - button_h, area.w, button_h);
        let continue_rect = new_rect.translate(0.0, -(button_h + gap));
        let resume = self
            .game
            .as_ref()
            .map(|g| (g.current + usize::from(g.answered.is_some()), g.len()));
        let buttons_top = if resume.is_some() {
            continue_rect.y
        } else {
            new_rect.y
        };

        // Settings panel geometry.
        let seg_h = self.px(46.0);
        let pad = self.px(18.0);
        let line = self.px(22.0);
        let panel_h =
            pad + line + seg_h + self.px(16.0) + line + seg_h + self.px(18.0) + line + pad
                - self.px(6.0);

        // The showcase flag takes whatever room is left between the title
        // and the panel, and the leftover is shared above and below.
        let space_top = title_base + self.px(28.0);
        let free = buttons_top - self.px(24.0) - panel_h - space_top;
        let flag_h = (free - self.px(28.0)).clamp(0.0, self.px(170.0));
        let leftover = (free - self.px(28.0) - flag_h).max(0.0);
        let flag_area = Rect::new(area.x, space_top + leftover * 0.5, area.w, flag_h);
        let panel_rect = Rect::new(area.x, flag_area.bottom() + self.px(28.0), area.w, panel_h);

        if flag_h > self.px(40.0) {
            let (a1, dy1) = self.entering(1.0);
            let t = ease_out(self.showcase_t);
            let fa = flag_area.translate(0.0, dy1);
            if t < 1.0 {
                self.flag_card(
                    f,
                    fa,
                    self.showcase_prev,
                    a1 * (1.0 - t),
                    -self.px(30.0) * t,
                );
            }
            self.flag_card(f, fa, self.showcase, a1 * t, self.px(30.0) * (1.0 - t));
        }

        let (a2, dy2) = self.entering(2.0);
        let panel = panel_rect.translate(0.0, dy2);
        f.push(Cmd::Panel {
            rect: panel,
            radius: self.px(24.0),
            tint: [0.0; 4],
            glass: true,
            shadow: self.px(18.0),
            alpha: a2,
        });
        let inner = panel.inset(pad);
        let label = TextStyle::regular(14.0, c.muted).faded(a2);
        let label_base = self.font(Weight::Regular).cap_px(self.px(14.0)) + self.px(2.0);
        let mut y = inner.y;

        self.text(f, inner.x, y + label_base, "Answer by", label);
        y += line;
        let modes = ["Multiple choice".to_string(), "Typing".to_string()];
        let mode = Segmented {
            rect: Rect::new(inner.x, y, inner.w, seg_h),
            labels: &modes,
            selected: usize::from(self.saved.settings.mode == Mode::Typing),
            thumb: self.mode_thumb,
            id: Id::Mode,
            alpha: a2,
        };
        if let Some(i) = self.segmented(f, &mode) {
            self.saved.settings.mode = if i == 1 {
                Mode::Typing
            } else {
                Mode::MultipleChoice
            };
            self.save();
        }
        y += seg_h + self.px(16.0);

        self.text(f, inner.x, y + label_base, "Flags per game", label);
        y += line;
        let total = self.assets.pack.flags.len();
        let lengths: Vec<String> = LENGTHS
            .iter()
            .map(|&n| if n == 0 { total } else { n }.to_string())
            .collect();
        let length = Segmented {
            rect: Rect::new(inner.x, y, inner.w, seg_h),
            labels: &lengths,
            selected: self.saved.settings.length,
            thumb: self.length_thumb,
            id: Id::Length,
            alpha: a2,
        };
        if let Some(i) = self.segmented(f, &length) {
            self.saved.settings.length = i;
            self.save();
        }
        y += seg_h + self.px(18.0);

        let best = match self.saved.best_for(&self.saved.settings) {
            Some(b) => format!("Best score {} / {}", b.score, b.out_of),
            None => "No score yet".to_string(),
        };
        let cap = self.font(Weight::Bold).cap_px(self.px(15.0));
        self.text(
            f,
            inner.center_x(),
            y + cap,
            &best,
            TextStyle::bold(15.0, c.text).centered().faded(a2),
        );

        let (a3, dy3) = self.entering(3.0);
        if let Some((done, len)) = resume {
            let label = format!("Continue {done} / {len}");
            let b = Button {
                id: Id::Continue,
                rect: continue_rect.translate(0.0, dy3),
                label: &label,
                tint: None,
                alpha: a3,
            };
            if self.text_button(f, &b) {
                self.start(true);
                return;
            }
        }
        let b = Button {
            id: Id::NewGame,
            rect: new_rect.translate(0.0, dy3),
            label: "New game",
            tint: Some(ACCENT),
            alpha: a3,
        };
        if self.text_button(f, &b) {
            self.start(false);
        }
    }
}
