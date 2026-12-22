//! The screens shown in `docs/`, made by driving the real app with fixed
//! seeds. `examples/screenshots.rs` draws them with OpenGL ES and the iOS
//! tests draw the same frames with Metal. Not part of the app.

use std::rc::Rc;

use crate::draw::{Cmd, Frame};
use crate::game::{Mode, Rng, Saved, Settings, Theme};
use crate::ui::{App, Assets, Key, Touch};

/// Size of the screen the scenes are laid out for, in pixels.
pub const WIDTH: u32 = 1080;
pub const HEIGHT: u32 = 2340;
const DP: f32 = 2.75;

pub struct Scene {
    /// Name of the PNG in `docs/`, without its extension.
    pub name: &'static str,
    pub frame: Frame,
}

struct Player {
    app: App,
    t: f64,
    last: Frame,
}

impl Player {
    fn new(assets: &Rc<Assets>, settings: Settings, seed: u64) -> Player {
        let saved = Saved {
            settings,
            ..Saved::default()
        };
        let mut app = App::new(assets.clone(), saved, Rng::new(seed));
        app.resize(WIDTH as f32, HEIGHT as f32, DP, 36.0 * DP, 24.0 * DP);
        Player {
            app,
            t: 10.0,
            last: Frame::default(),
        }
    }

    fn settle(&mut self, seconds: f64) {
        let steps = (seconds / 0.016) as usize;
        for _ in 0..steps {
            self.t += 0.016;
            self.last = self.app.frame(self.t);
        }
    }

    fn find(&self, label: &str) -> (f32, f32) {
        self.last
            .cmds
            .iter()
            .find_map(|c| match c {
                Cmd::Text { x, y, text, .. } if text == label => Some((*x, *y)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {label:?} on screen"))
    }

    fn tap(&mut self, label: &str) {
        let (x, y) = self.find(label);
        self.tap_at(x + 4.0, y - 12.0);
    }

    fn tap_at(&mut self, x: f32, y: f32) {
        self.app.touch(Touch::Down(x, y));
        self.settle(0.05);
        self.app.touch(Touch::Up(x, y));
        self.settle(0.05);
    }

    fn type_text(&mut self, text: impl Iterator<Item = char>) {
        for c in text {
            self.app
                .key(if c == ' ' { Key::Space } else { Key::Char(c) });
        }
    }

    /// Label of a multiple-choice option that is not the answer.
    fn wrong(&self) -> String {
        let right = self.name();
        self.last
            .cmds
            .iter()
            .find_map(|c| match c {
                Cmd::Text { text, size, .. }
                    if *size == 17.0 * DP
                        && text != right
                        && !text.contains(" / ")
                        && text != "Next" =>
                {
                    Some(text.clone())
                }
                _ => None,
            })
            .unwrap()
    }

    fn name(&self) -> &'static str {
        self.app.assets().pack.flags[self.app.current_flag().unwrap()].name
    }

    fn scene(&mut self, name: &'static str) -> Scene {
        self.t += 0.016;
        Scene {
            name,
            frame: self.app.frame(self.t),
        }
    }
}

/// Plays through the app and returns every documented screen.
pub fn all(assets: &Rc<Assets>) -> Vec<Scene> {
    let mut scenes = Vec::new();

    // Home, light.
    let mut p = Player::new(
        assets,
        Settings {
            mode: Mode::MultipleChoice,
            length: 0,
            theme: Theme::Light,
        },
        11,
    );
    p.settle(1.5);
    scenes.push(p.scene("home"));

    // A question, then the reveal after a wrong pick.
    p.tap("New game");
    p.settle(1.2);
    scenes.push(p.scene("choice"));
    let wrong = p.wrong();
    p.tap(&wrong);
    p.settle(1.0);
    scenes.push(p.scene("choice-answered"));

    // Typing, dark.
    let mut p = Player::new(
        assets,
        Settings {
            mode: Mode::Typing,
            length: 0,
            theme: Theme::Dark,
        },
        5,
    );
    p.settle(1.0);
    scenes.push(p.scene("home-dark"));
    p.tap("New game");
    p.settle(1.2);
    let name = p.name().to_uppercase();
    p.type_text(name.chars().take(5));
    p.settle(0.7);
    scenes.push(p.scene("typing"));
    p.type_text(name.chars().skip(5));
    p.app.key(Key::Enter);
    p.settle(1.0);
    scenes.push(p.scene("typing-answered"));

    // Results after a ten-flag game with a few misses.
    let mut p = Player::new(
        assets,
        Settings {
            mode: Mode::MultipleChoice,
            length: 0,
            theme: Theme::Light,
        },
        23,
    );
    p.settle(0.5);
    p.tap("New game");
    p.settle(1.0);
    for i in 0..10 {
        if i % 3 == 1 {
            let wrong = p.wrong();
            p.tap(&wrong);
        } else {
            let right = p.name();
            p.tap(right);
        }
        p.settle(0.6);
        p.tap("Next");
        p.settle(0.8);
    }
    p.settle(1.0);
    scenes.push(p.scene("results"));
    scenes
}
