//! Renders the screenshots in `docs/` by driving the real app off-screen.
//!
//! ```sh
//! cargo run --release --example screenshots --features headless
//! ```
//!
//! Needs Linux with Mesa (llvmpipe is fine).

use flagguesser::draw::{Cmd, Frame};
use flagguesser::game::{Mode, Rng, Saved, Settings, Theme};
use flagguesser::gl::Renderer;
use flagguesser::headless::{Headless, encode_png};
use flagguesser::ui::{App, Assets, Key, Touch};

const W: u32 = 1080;
const H: u32 = 2340;
const DP: f32 = 2.75;

struct Shooter {
    app: App,
    t: f64,
    gl: Headless,
    renderer: Renderer,
    last: Frame,
}

impl Shooter {
    fn new(settings: Settings, seed: u64) -> Shooter {
        let assets = Assets::load();
        let gl = Headless::new(W, H);
        let renderer = Renderer::new(assets.clone());
        let saved = Saved {
            settings,
            ..Saved::default()
        };
        let mut app = App::new(assets, saved, Rng::new(seed));
        app.resize(W as f32, H as f32, DP, 36.0 * DP, 24.0 * DP);
        Shooter {
            app,
            t: 10.0,
            gl,
            renderer,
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

    fn shoot(&mut self, file: &str) {
        self.t += 0.016;
        let frame = self.app.frame(self.t);
        let rgba = half(&self.gl.render(&mut self.renderer, &frame));
        std::fs::create_dir_all("docs").unwrap();
        std::fs::write(format!("docs/{file}"), encode_png(W / 2, H / 2, &rgba)).unwrap();
        println!("docs/{file}");
    }
}

/// Halves the image with a 2×2 box filter, for smaller files in the repo.
fn half(rgba: &[u8]) -> Vec<u8> {
    let (w, h) = (W as usize / 2, H as usize / 2);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    rgba[((2 * y + dy) * W as usize + 2 * x + dx) * 4 + c] as u32
                };
                out[(y * w + x) * 4 + c] =
                    ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
            }
        }
    }
    out
}

fn main() {
    // Home, light.
    let mut s = Shooter::new(
        Settings {
            mode: Mode::MultipleChoice,
            length: 0,
            theme: Theme::Light,
        },
        11,
    );
    s.settle(1.5);
    s.shoot("home.png");

    // A question, then the reveal after a wrong pick.
    s.tap("New game");
    s.settle(1.2);
    s.shoot("choice.png");
    let wrong = s.wrong();
    s.tap(&wrong);
    s.settle(1.0);
    s.shoot("choice-answered.png");

    // Typing, dark.
    let mut s = Shooter::new(
        Settings {
            mode: Mode::Typing,
            length: 0,
            theme: Theme::Dark,
        },
        5,
    );
    s.settle(1.0);
    s.shoot("home-dark.png");
    s.tap("New game");
    s.settle(1.2);
    let name = s.name().to_uppercase();
    for c in name.chars().take(name.len().min(5)) {
        s.app.key(if c == ' ' { Key::Space } else { Key::Char(c) });
    }
    s.settle(0.7);
    s.shoot("typing.png");
    let rest: String = name.chars().skip(5).collect();
    for c in rest.chars() {
        s.app.key(if c == ' ' { Key::Space } else { Key::Char(c) });
    }
    s.app.key(Key::Enter);
    s.settle(1.0);
    s.shoot("typing-answered.png");

    // Results after a ten-flag game with a few misses.
    let mut s = Shooter::new(
        Settings {
            mode: Mode::MultipleChoice,
            length: 0,
            theme: Theme::Light,
        },
        23,
    );
    s.settle(0.5);
    s.tap("New game");
    s.settle(1.0);
    for i in 0..10 {
        if i % 3 == 1 {
            let wrong = s.wrong();
            s.tap(&wrong);
        } else {
            let right = s.name();
            s.tap(right);
        }
        s.settle(0.6);
        s.tap("Next");
        s.settle(0.8);
    }
    s.settle(1.0);
    s.shoot("results.png");
}
