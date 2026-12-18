//! Results: score, best score, and a scrollable list of missed flags.

use super::widgets::{ACCENT, Button, TextStyle};
use super::{App, Id, Screen, approach};
use crate::draw::{Cmd, Frame, Rect, rgb, with_alpha};
use crate::text::Weight;

impl App {
    pub(super) fn results(&mut self, f: &mut Frame) {
        let c = self.colors();
        let area = self.content();
        let Some(res) = self.results.as_ref() else {
            self.go(Screen::Home);
            return;
        };
        let (score, out_of, new_best) = (res.score, res.out_of, res.new_best);
        let missed = res.missed.clone();

        let (a0, dy0) = self.entering(0.0);
        let top = area.y + self.px(56.0);
        let cap = self.font(Weight::Bold).cap_px(self.px(60.0));
        let big = format!("{score} / {out_of}");
        self.text(
            f,
            area.center_x(),
            top + cap + dy0,
            &big,
            TextStyle::bold(60.0, c.text).centered().faded(a0),
        );
        let mut y = top + cap + self.px(40.0);

        let (a1, dy1) = self.entering(1.0);
        if missed.is_empty() {
            self.text(
                f,
                area.center_x(),
                y + dy1,
                "Every flag right",
                TextStyle::bold(22.0, c.text).centered().faded(a1),
            );
            y += self.px(22.0);
        }
        if new_best {
            let label = "New best score";
            let w = self.font(Weight::Bold).measure(label, self.px(15.0)) + self.px(32.0);
            let pill = Rect::new(
                area.center_x() - w / 2.0,
                y + self.px(6.0) + dy1,
                w,
                self.px(34.0),
            );
            f.push(Cmd::Panel {
                rect: pill,
                radius: pill.h / 2.0,
                tint: with_alpha(rgb(ACCENT), 0.92),
                glass: true,
                shadow: self.px(8.0),
                alpha: a1,
            });
            let base = self.centered_baseline(pill, Weight::Bold, 15.0);
            self.text(
                f,
                pill.center_x(),
                base,
                label,
                TextStyle::bold(15.0, c.on_tint).centered().faded(a1),
            );
            y = pill.bottom() - dy1;
        } else if let Some(b) = self.saved.best_for(&self.saved.settings) {
            let s = format!("Best score {} / {}", b.score, b.out_of);
            self.text(
                f,
                area.center_x(),
                y + self.px(4.0) + dy1,
                &s,
                TextStyle::regular(16.0, c.muted).centered().faded(a1),
            );
            y += self.px(8.0);
        }

        let button_h = self.px(56.0);
        let half = (area.w - self.px(12.0)) / 2.0;
        let (a3, dy3) = self.entering(3.0);
        let home = Rect::new(
            area.x,
            area.bottom() - self.px(20.0) - button_h + dy3,
            half,
            button_h,
        );
        let again = Rect::new(area.x + half + self.px(12.0), home.y, half, button_h);

        if !missed.is_empty() {
            let (a2, dy2) = self.entering(2.0);
            let list_top = y + self.px(28.0) + dy2;
            let list = Rect::new(area.x, list_top, area.w, home.y - self.px(20.0) - list_top);
            if list.h > self.px(80.0) {
                self.missed_list(f, list, &missed, a2);
            }
        }

        if self.text_button(
            f,
            &Button {
                id: Id::Home,
                rect: home,
                label: "Home",
                tint: None,
                alpha: a3,
            },
        ) {
            self.go_home();
            return;
        }
        if self.text_button(
            f,
            &Button {
                id: Id::PlayAgain,
                rect: again,
                label: "Play again",
                tint: Some(ACCENT),
                alpha: a3,
            },
        ) {
            self.results = None;
            self.start(false);
        }
    }

    fn missed_list(&mut self, f: &mut Frame, list: Rect, missed: &[usize], alpha: f32) {
        let c = self.colors();
        let dt = self.dt;
        f.push(Cmd::Panel {
            rect: list,
            radius: self.px(24.0),
            tint: [0.0; 4],
            glass: true,
            shadow: self.px(18.0),
            alpha,
        });
        let header_h = self.px(52.0);
        let base = list.y
            + header_h / 2.0
            + self.font(Weight::Bold).cap_px(self.px(16.0)) / 2.0
            + self.px(4.0);
        let title = format!("Missed {}", missed.len());
        self.text(
            f,
            list.x + self.px(20.0),
            base,
            &title,
            TextStyle::bold(16.0, c.muted).faded(alpha),
        );

        let view = Rect::new(
            list.x,
            list.y + header_h,
            list.w,
            list.h - header_h - self.px(8.0),
        );
        let row_h = self.px(56.0);
        let max_scroll = (missed.len() as f32 * row_h - view.h).max(0.0);

        // Drag to scroll, with momentum that comes to rest.
        let (held, _) = self.button(Id::List, view, true);
        if held && self.pointer.dragging {
            let dy = self.pointer.y - self.pointer.last_y;
            self.scroll -= dy;
            if dt > 0.0 {
                self.scroll_velocity = -dy / dt;
            }
        } else {
            self.scroll += self.scroll_velocity * dt;
            self.scroll_velocity *= (-4.0 * dt).exp();
            if self.scroll_velocity.abs() < self.px(2.0) {
                self.scroll_velocity = 0.0;
            }
        }
        if self.scroll < 0.0 || self.scroll > max_scroll {
            let edge = self.scroll.clamp(0.0, max_scroll);
            approach(&mut self.scroll, edge, 14.0, dt);
            self.scroll_velocity = 0.0;
        }

        f.push(Cmd::Clip(Some(view)));
        let first = (self.scroll / row_h).floor().max(0.0) as usize;
        for (i, &index) in missed.iter().enumerate().skip(first) {
            let y = view.y + i as f32 * row_h - self.scroll;
            if y > view.bottom() {
                break;
            }
            let thumb_area = Rect::new(
                view.x + self.px(20.0),
                y + self.px(10.0),
                self.px(54.0),
                row_h - self.px(20.0),
            );
            let aspect = self.assets.pack.flags[index].aspect();
            let (mut w, mut h) = (thumb_area.w, thumb_area.w * aspect);
            if h > thumb_area.h {
                h = thumb_area.h;
                w = h / aspect;
            }
            let thumb = Rect::new(
                thumb_area.x + (thumb_area.w - w) / 2.0,
                thumb_area.center_y() - h / 2.0,
                w,
                h,
            );
            f.push(Cmd::Flag {
                rect: thumb,
                radius: self.px(5.0),
                index,
                alpha,
            });
            let x = thumb_area.right() + self.px(16.0);
            let name = self.assets.pack.flags[index].name;
            let name = self.font(Weight::Bold).ellipsize(
                name,
                self.px(16.0),
                view.right() - x - self.px(16.0),
            );
            let base = self.centered_baseline(thumb_area, Weight::Bold, 16.0);
            self.text(
                f,
                x,
                base,
                &name,
                TextStyle::bold(16.0, c.text).faded(alpha),
            );
        }
        f.push(Cmd::Clip(None));
    }
}
