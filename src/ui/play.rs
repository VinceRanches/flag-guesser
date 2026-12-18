//! Play: the current flag with multiple-choice answers or the keyboard.

use super::widgets::{ACCENT, Button, GREEN, KeyCap, RED, TextStyle};
use super::{App, Id, Key, Screen, ease_out};
use crate::draw::{Cmd, Frame, Rect, mix, rgb, with_alpha};
use crate::game::{Game, Mode, Outcome};
use crate::pack::Icon;
use crate::text::Weight;

const KEY_ROWS: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];

impl App {
    pub(super) fn play(&mut self, f: &mut Frame) {
        let area = self.content();
        let bar_bottom = self.top_bar(f, area);
        if self.screen != Screen::Play {
            return;
        }
        let Some(game) = self.game.clone() else {
            return;
        };
        let bottom = area.bottom() - self.px(20.0);
        let button_h = self.px(56.0);
        let next_rect = Rect::new(area.x, bottom - button_h, area.w, button_h);

        let answers_top = match game.mode {
            Mode::MultipleChoice => self.choices(f, &game, next_rect, area),
            Mode::Typing => self.typing(f, &game, bottom, area),
        };
        if self.screen != Screen::Play {
            return;
        }

        // The flag fills whatever space is left above the answers.
        let top = bar_bottom + self.px(24.0);
        let flag_area = Rect::new(area.x, top, area.w, answers_top - self.px(24.0) - top);
        let (a, _) = self.entering(1.0);
        let t = ease_out(self.flag_in);
        self.flag_card(f, flag_area, game.flag(), a * t, self.px(48.0) * (1.0 - t));

        if game.answered.is_some() {
            let r = ease_out(self.reveal);
            let rect = next_rect.translate(0.0, (1.0 - r) * self.px(16.0));
            if self.text_button(
                f,
                &Button {
                    id: Id::Next,
                    rect,
                    label: "Next",
                    tint: Some(ACCENT),
                    alpha: r,
                },
            ) {
                self.next();
            }
        }
    }

    /// Back button, progress, score and a progress line. Returns its bottom.
    fn top_bar(&mut self, f: &mut Frame, area: Rect) -> f32 {
        let c = self.colors();
        let top = area.y + self.px(12.0);
        let (a, dy) = self.entering(0.0);
        let back = Rect::new(area.x, top + dy, self.px(44.0), self.px(44.0));
        if self.icon_button(f, Id::Back, back, Icon::Back, a) {
            self.go_home();
            return back.bottom();
        }
        let Some(g) = &self.game else {
            return back.bottom();
        };
        let (current, len, score) = (g.current, g.len(), g.score);
        let done = g.current + usize::from(g.answered.is_some());

        let progress = format!("{} / {len}", (current + 1).min(len));
        let base = self.centered_baseline(back, Weight::Bold, 17.0);
        self.text(
            f,
            area.center_x(),
            base,
            &progress,
            TextStyle::bold(17.0, c.text).centered().faded(a),
        );

        // Score chip.
        let score = score.to_string();
        let tw = self.font(Weight::Bold).measure(&score, self.px(16.0));
        let w = tw + self.px(16.0 + 20.0 + 6.0 + 16.0);
        let chip = Rect::new(area.right() - w, back.y, w, back.h);
        f.push(Cmd::Panel {
            rect: chip,
            radius: chip.h / 2.0,
            tint: [0.0; 4],
            glass: true,
            shadow: self.px(8.0),
            alpha: a,
        });
        let icon = Rect::new(
            chip.x + self.px(14.0),
            chip.center_y() - self.px(10.0),
            self.px(20.0),
            self.px(20.0),
        );
        f.push(Cmd::Icon {
            rect: icon,
            icon: Icon::Check,
            color: with_alpha(rgb(GREEN), a),
        });
        let base = self.centered_baseline(chip, Weight::Bold, 16.0);
        self.text(
            f,
            icon.right() + self.px(6.0),
            base,
            &score,
            TextStyle::bold(16.0, c.text).faded(a),
        );

        let line = Rect::new(area.x, back.bottom() + self.px(14.0), area.w, self.px(4.0));
        f.push(Cmd::Panel {
            rect: line,
            radius: line.h / 2.0,
            tint: with_alpha(c.text, 0.08),
            glass: false,
            shadow: 0.0,
            alpha: a,
        });
        if done > 0 {
            let fill = Rect::new(
                line.x,
                line.y,
                (line.w * done as f32 / len as f32).max(line.h),
                line.h,
            );
            f.push(Cmd::Panel {
                rect: fill,
                radius: line.h / 2.0,
                tint: rgb(ACCENT),
                glass: false,
                shadow: 0.0,
                alpha: a,
            });
        }
        line.bottom()
    }

    /// Multiple-choice answers. Returns the top of the answer block.
    fn choices(&mut self, f: &mut Frame, game: &Game, next_rect: Rect, area: Rect) -> f32 {
        let c = self.colors();
        let h = self.px(56.0);
        let gap = self.px(10.0);
        let n = game.options.len() as f32;
        let top = next_rect.y - self.px(20.0) - (n * h + (n - 1.0) * gap);
        let answered = game.answered.clone();
        let ready = ease_out(self.flag_in) > 0.6;
        let reveal = ease_out(self.reveal);
        for (i, &option) in game.options.iter().enumerate() {
            let (a, dy) = self.entering(2.0 + i as f32 * 0.5);
            let stagger = ease_out(((self.flag_in - i as f32 * 0.06) / 0.82).clamp(0.0, 1.0));
            let rect = Rect::new(
                area.x + (1.0 - stagger) * self.px(24.0),
                top + i as f32 * (h + gap) + dy,
                area.w,
                h,
            );
            let id = Id::Option(i as u8);
            let (held, clicked) = self.button(id, rect, answered.is_none() && a > 0.5 && ready);
            let p = self.press_amount(id, held);
            let r = rect.scale(1.0 - 0.03 * p);

            let is_answer = option == game.flag();
            let picked = answered.as_ref().and_then(|ans| ans.picked) == Some(option);
            let (tint, fg, icon) = match (&answered, is_answer, picked) {
                (Some(_), true, _) => (
                    with_alpha(rgb(GREEN), 0.92 * reveal),
                    mix(c.text, c.on_tint, reveal),
                    Some(Icon::Check),
                ),
                (Some(_), false, true) => (
                    with_alpha(rgb(RED), 0.92 * reveal),
                    mix(c.text, c.on_tint, reveal),
                    Some(Icon::Cross),
                ),
                _ => (with_alpha(c.text, 0.06 * p), c.text, None),
            };
            let dim = if answered.is_some() && !is_answer && !picked {
                1.0 - 0.45 * reveal
            } else {
                1.0
            };
            let alpha = a * stagger * dim;
            f.push(Cmd::Panel {
                rect: r,
                radius: self.px(18.0),
                tint,
                glass: true,
                shadow: self.px(10.0),
                alpha,
            });
            let name = self.assets.pack.flags[option].name;
            let label = self
                .font(Weight::Bold)
                .ellipsize(name, self.px(17.0), r.w - self.px(72.0));
            let base = self.centered_baseline(r, Weight::Bold, 17.0);
            self.text(
                f,
                r.x + self.px(20.0),
                base,
                &label,
                TextStyle::bold(17.0, fg).faded(alpha),
            );
            if let Some(icon) = icon {
                let s = self.px(22.0);
                let ir = Rect::new(r.right() - self.px(20.0) - s, r.center_y() - s / 2.0, s, s);
                f.push(Cmd::Icon {
                    rect: ir.scale(0.6 + 0.4 * reveal),
                    icon,
                    color: with_alpha(c.on_tint, alpha * reveal),
                });
            }
            if clicked {
                let outcome = self.game.as_mut().unwrap().pick(option);
                self.answered(outcome);
            }
        }
        top
    }

    /// Typed answers with the on-screen keyboard. Returns the top of the
    /// answer field.
    fn typing(&mut self, f: &mut Frame, game: &Game, bottom: f32, area: Rect) -> f32 {
        let c = self.colors();
        let answered = game.answered.clone();
        let reveal = ease_out(self.reveal);

        // Keyboard geometry: ten key units per row.
        let kb_w = (self.width - self.px(12.0)).min(self.px(560.0));
        let kb_x = (self.width - kb_w) / 2.0;
        let gap = self.px(6.0);
        let key_h = self.px(50.0);
        let row_gap = self.px(8.0);
        let unit = (kb_w - 9.0 * gap) / 10.0;
        let kb_top = bottom - (4.0 * key_h + 3.0 * row_gap);
        let field = Rect::new(
            area.x,
            kb_top - self.px(20.0) - self.px(60.0),
            area.w,
            self.px(60.0),
        );

        // Answer field.
        let (a, dy) = self.entering(2.0);
        let field_r = field.translate(0.0, dy);
        let (tint, fg) = match &answered {
            Some(ans) if ans.outcome == Outcome::Correct => (
                with_alpha(rgb(GREEN), 0.92 * reveal),
                mix(c.text, c.on_tint, reveal),
            ),
            Some(_) => (
                with_alpha(rgb(RED), 0.92 * reveal),
                mix(c.text, c.on_tint, reveal),
            ),
            None => ([0.0; 4], c.text),
        };
        f.push(Cmd::Panel {
            rect: field_r,
            radius: self.px(18.0),
            tint,
            glass: true,
            shadow: self.px(10.0),
            alpha: a,
        });
        let base = self.centered_baseline(field_r, Weight::Bold, 20.0);
        let shown = match &answered {
            Some(ans) if ans.outcome == Outcome::Skipped => String::new(),
            _ => self.typed.clone(),
        };
        if shown.is_empty() && answered.is_none() {
            let style = TextStyle::bold(20.0, c.muted).centered().faded(a * 0.8);
            self.text(f, field_r.center_x(), base, "Type the country", style);
        } else {
            let font = self.font(Weight::Bold);
            let label = font.ellipsize(&shown, self.px(20.0), field_r.w - self.px(80.0));
            let w = font.measure(&label, self.px(20.0));
            self.text(
                f,
                field_r.center_x(),
                base,
                &label,
                TextStyle::bold(20.0, fg).centered().faded(a),
            );
            // The caret blinks while the app is awake and stays solid when idle.
            let blink_on = self.motion < 1.0 || (self.time * 2.0).fract() < 0.6;
            if answered.is_none() && blink_on {
                let caret = Rect::new(
                    field_r.center_x() + w / 2.0 + self.px(2.0),
                    field_r.center_y() - self.px(13.0),
                    self.px(2.5),
                    self.px(26.0),
                );
                f.push(Cmd::Panel {
                    rect: caret,
                    radius: self.px(1.25),
                    tint: rgb(ACCENT),
                    glass: false,
                    shadow: 0.0,
                    alpha: a,
                });
            }
        }
        if let Some(ans) = &answered {
            let s = self.px(24.0);
            let ir = Rect::new(
                field_r.right() - self.px(18.0) - s,
                field_r.center_y() - s / 2.0,
                s,
                s,
            );
            let icon = if ans.outcome == Outcome::Correct {
                Icon::Check
            } else {
                Icon::Cross
            };
            f.push(Cmd::Icon {
                rect: ir.scale(0.6 + 0.4 * reveal),
                icon,
                color: with_alpha(c.on_tint, a * reveal),
            });

            // The keyboard gives way to the reveal. After a right answer, the
            // proper spelling shows only if it differs ("TURKEY" → "Türkiye").
            let name = self.assets.pack.flags[game.flag()].name;
            let line = match ans.outcome {
                Outcome::Correct if name.to_uppercase() == self.typed.trim() => String::new(),
                Outcome::Correct => name.to_string(),
                _ => format!("It's {name}"),
            };
            let line = self
                .font(Weight::Bold)
                .ellipsize(&line, self.px(24.0), area.w);
            let y = kb_top + self.px(48.0) + (1.0 - reveal) * self.px(12.0);
            self.text(
                f,
                area.center_x(),
                y,
                &line,
                TextStyle::bold(24.0, c.text).centered().faded(reveal),
            );
        }

        let kb_alpha = a * if answered.is_some() {
            1.0 - reveal
        } else {
            1.0
        };
        if kb_alpha <= 0.01 {
            return field.y;
        }
        let enabled = answered.is_none();
        let mut pressed: Option<Key> = None;
        let key = |id: Id, rect: Rect, label: &'static str, size: f32| KeyCap {
            id,
            rect,
            label,
            size,
            tint: None,
            alpha: kb_alpha,
            enabled,
        };
        let row_y = |r: f32| kb_top + r * (key_h + row_gap) + dy;

        for (r, row) in KEY_ROWS.iter().enumerate() {
            let offset = if r == 1 { (unit + gap) / 2.0 } else { 0.0 };
            for (i, ch) in row.char_indices() {
                let rect = Rect::new(
                    kb_x + offset + i as f32 * (unit + gap),
                    row_y(r as f32),
                    unit,
                    key_h,
                );
                if self.key_cap(f, &key(Id::Key(ch), rect, &row[i..=i], 20.0)) {
                    pressed = Some(Key::Char(ch));
                }
            }
        }
        let wide = 3.0 * unit + 2.0 * gap;
        let delete = Rect::new(kb_x + 7.0 * (unit + gap), row_y(2.0), wide, key_h);
        if self.key_cap(f, &key(Id::Key('\u{8}'), delete, "Delete", 15.0)) {
            pressed = Some(Key::Delete);
        }
        let skip = Rect::new(kb_x, row_y(3.0), wide, key_h);
        let space = Rect::new(skip.right() + gap, skip.y, 4.0 * unit + 3.0 * gap, key_h);
        let check = Rect::new(space.right() + gap, skip.y, wide, key_h);
        if self.key_cap(f, &key(Id::Skip, skip, "Skip", 15.0)) {
            let outcome = self.game.as_mut().unwrap().skip();
            self.answered(outcome);
        }
        if self.key_cap(f, &key(Id::Key(' '), space, "Space", 15.0)) {
            pressed = Some(Key::Space);
        }
        let can_check = !self.typed.trim().is_empty();
        let check_key = KeyCap {
            tint: Some(ACCENT),
            alpha: kb_alpha * if can_check { 1.0 } else { 0.55 },
            enabled: enabled && can_check,
            ..key(Id::Check, check, "Check", 15.0)
        };
        if self.key_cap(f, &check_key) {
            pressed = Some(Key::Enter);
        }
        if let Some(k) = pressed {
            self.type_key(k);
        }
        field.y
    }
}
