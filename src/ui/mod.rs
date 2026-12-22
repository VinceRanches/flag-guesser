//! Screens, layout, input and animation.
//!
//! The UI is immediate mode: every frame [`App::frame`] lays out the
//! current screen from scratch, hit-tests the pointer against what it lays
//! out, and emits a [`Frame`] of draw commands. Sizes are in dp and scaled
//! by the display density.
//!
//! - `widgets`: buttons, segmented controls, keys, flag cards, text
//! - `home`, `play`, `results`: one module per screen

mod home;
mod play;
mod results;
mod widgets;

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use crate::draw::Frame;
use crate::game::{Game, Mode, Outcome, Rng, Saved, Theme};
use crate::pack::Pack;
use crate::text::{Font, Fonts};

/// Everything loaded from the asset pack, shared with the renderer.
pub struct Assets {
    pub pack: Pack,
    pub fonts: Fonts,
}

impl Assets {
    pub fn load() -> Rc<Assets> {
        let pack = Pack::embedded();
        let fonts = Fonts {
            regular: Font::parse(&pack.font_data(0)),
            bold: Font::parse(&pack.font_data(1)),
        };
        Rc::new(Assets { pack, fonts })
    }
}

/// Side effects for the platform layer to carry out after a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Haptic(Haptic),
    /// Write this text to the save file.
    Save(String),
    /// Whether the status and navigation bar icons should be dark.
    LightBars(bool),
    /// Close the activity.
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    Tap,
    Confirm,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Space,
    Delete,
    Enter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Play,
    Results,
}

/// Widget identity for press tracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Id {
    Theme,
    Mode(u8),
    Length(u8),
    Continue,
    NewGame,
    Back,
    Option(u8),
    Next,
    Key(char),
    Skip,
    Check,
    Home,
    PlayAgain,
    List,
}

#[derive(Default)]
struct Pointer {
    x: f32,
    y: f32,
    down: bool,
    pressed: bool,
    released: bool,
    start: (f32, f32),
    active: Option<Id>,
    dragging: bool,
    last_y: f32,
}

/// Exponential approach: frame-rate independent easing towards a target.
/// Snaps once close enough, so settled animations compare equal.
fn approach(value: &mut f32, target: f32, rate: f32, dt: f32) {
    *value += (target - *value) * (1.0 - (-rate * dt).exp());
    if (target - *value).abs() < 1e-4 {
        *value = target;
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

struct Results {
    score: usize,
    out_of: usize,
    missed: Vec<usize>,
    new_best: bool,
}

/// After this long without input the ribbons ease to a stop and the app
/// stops asking for frames until something happens.
const IDLE_AFTER: f64 = 30.0;
/// Radians per second of the ribbon wave.
const RIBBON_SPEED: f32 = 0.35;

pub struct App {
    assets: Rc<Assets>,
    saved: Saved,
    rng: Rng,
    screen: Screen,
    game: Option<Game>,
    results: Option<Results>,
    typed: String,

    width: f32,
    height: f32,
    dp: f32,
    inset_top: f32,
    inset_bottom: f32,
    system_dark: bool,

    time: f64,
    dt: f32,
    last_time: Option<f64>,
    last_input: f64,
    busy: bool,
    events: VecDeque<Touch>,
    keys: VecDeque<Key>,
    pointer: Pointer,
    /// Press amount of each widget, with the time it was last drawn.
    press: HashMap<Id, (f32, f64)>,

    dark: f32,
    light_bars: Option<bool>,
    palette: [[f32; 3]; 3],
    /// Phase of the ribbon wave; advances only while `motion` is up.
    phase: f32,
    /// 1 while the ribbons drift, easing to 0 when idle.
    motion: f32,
    /// 0 → 1 after a screen change.
    enter: f32,
    /// 0 → 1 after a new flag appears.
    flag_in: f32,
    /// 0 → 1 after an answer.
    reveal: f32,
    mode_thumb: f32,
    length_thumb: f32,
    showcase: usize,
    showcase_prev: usize,
    showcase_t: f32,
    showcase_clock: f32,
    scroll: f32,
    scroll_velocity: f32,
    effects: Vec<Effect>,
}

impl App {
    pub fn new(assets: Rc<Assets>, saved: Saved, mut rng: Rng) -> App {
        let showcase = rng.below(assets.pack.flags.len());
        let palette = palette_of(&assets.pack, showcase);
        let mut game = saved.game.clone();
        if let Some(g) = &mut game
            && g.options.is_empty()
        {
            g.deal(&assets.pack.flags, &mut rng);
        }
        App {
            mode_thumb: f32::from(u8::from(saved.settings.mode == Mode::Typing)),
            length_thumb: saved.settings.length as f32,
            assets,
            saved,
            rng,
            screen: Screen::Home,
            game,
            results: None,
            typed: String::new(),
            width: 1.0,
            height: 1.0,
            dp: 1.0,
            inset_top: 0.0,
            inset_bottom: 0.0,
            system_dark: false,
            time: 0.0,
            dt: 0.0,
            last_time: None,
            last_input: f64::NEG_INFINITY,
            busy: true,
            events: VecDeque::new(),
            keys: VecDeque::new(),
            pointer: Pointer::default(),
            press: HashMap::new(),
            dark: f32::NAN,
            light_bars: None,
            palette,
            phase: 0.0,
            motion: 1.0,
            enter: 1.0,
            flag_in: 1.0,
            reveal: 0.0,
            showcase,
            showcase_prev: showcase,
            showcase_t: 1.0,
            showcase_clock: 0.0,
            scroll: 0.0,
            scroll_velocity: 0.0,
            effects: Vec::new(),
        }
    }

    /// Window size in pixels, density in pixels per dp, and the heights of
    /// the status and navigation bars in pixels.
    pub fn resize(&mut self, width: f32, height: f32, dp: f32, inset_top: f32, inset_bottom: f32) {
        self.width = width;
        self.height = height;
        self.dp = dp;
        self.inset_top = inset_top;
        self.inset_bottom = inset_bottom;
    }

    pub fn set_system_dark(&mut self, dark: bool) {
        self.system_dark = dark;
        self.busy = true;
    }

    pub fn touch(&mut self, t: Touch) {
        self.events.push_back(t);
        self.busy = true;
    }

    pub fn key(&mut self, k: Key) {
        self.keys.push_back(k);
        self.busy = true;
    }

    /// Handles Android back: from a game or the results it goes home, and
    /// from home it asks the platform to close the app ([`Effect::Finish`]).
    pub fn back(&mut self) {
        match self.screen {
            Screen::Home => self.effects.push(Effect::Finish),
            Screen::Play | Screen::Results => self.go_home(),
        }
        self.busy = true;
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// Whether another frame is needed. False once every animation has
    /// settled and the user has been idle for a while; input, a theme
    /// change or [`App::back`] make it true again.
    pub fn is_animating(&self) -> bool {
        self.busy
    }

    /// The flag currently being asked, if a game is on screen.
    pub fn current_flag(&self) -> Option<usize> {
        match (&self.screen, &self.game) {
            (Screen::Play, Some(g)) if !g.is_finished() => Some(g.flag()),
            _ => None,
        }
    }

    pub fn assets(&self) -> &Rc<Assets> {
        &self.assets
    }

    pub fn saved(&self) -> &Saved {
        &self.saved
    }

    fn px(&self, dp: f32) -> f32 {
        dp * self.dp
    }

    fn is_dark(&self) -> bool {
        match self.saved.settings.theme {
            Theme::System => self.system_dark,
            Theme::Light => false,
            Theme::Dark => true,
        }
    }

    fn save(&mut self) {
        let mut saved = self.saved.clone();
        saved.game.clone_from(&self.game);
        self.effects.push(Effect::Save(saved.serialize()));
    }

    fn haptic(&mut self, h: Haptic) {
        self.effects.push(Effect::Haptic(h));
    }

    // ------------------------------------------------------------------
    // Navigation

    fn go(&mut self, screen: Screen) {
        self.screen = screen;
        self.enter = 0.0;
        self.scroll = 0.0;
        self.scroll_velocity = 0.0;
        self.pointer.active = None;
    }

    fn go_home(&mut self) {
        self.save();
        self.results = None;
        self.go(Screen::Home);
    }

    fn start(&mut self, resume: bool) {
        if !resume || self.game.is_none() {
            self.game = Some(Game::new(
                &self.assets.pack.flags,
                &self.saved.settings,
                &mut self.rng,
            ));
        }
        self.typed.clear();
        self.flag_in = 0.0;
        self.reveal = 0.0;
        self.save();
        self.go(Screen::Play);
    }

    fn answered(&mut self, outcome: Outcome) {
        self.reveal = 0.0;
        self.haptic(if outcome == Outcome::Correct {
            Haptic::Confirm
        } else {
            Haptic::Reject
        });
        self.save();
    }

    fn next(&mut self) {
        let flags = &self.assets.pack.flags;
        let Some(game) = &mut self.game else { return };
        if game.answered.is_none() {
            return;
        }
        self.typed.clear();
        if game.advance(flags, &mut self.rng) {
            self.flag_in = 0.0;
            self.reveal = 0.0;
            self.save();
            return;
        }
        let game = self.game.take().unwrap();
        let settings = self.saved.settings;
        let new_best = self.saved.finish(&settings, &game);
        self.results = Some(Results {
            score: game.score,
            out_of: game.len(),
            missed: game.missed,
            new_best,
        });
        self.save();
        self.go(Screen::Results);
    }

    fn type_key(&mut self, key: Key) {
        let Some(game) = &mut self.game else { return };
        if game.mode != Mode::Typing {
            return;
        }
        if game.answered.is_some() {
            if key == Key::Enter {
                self.next();
            }
            return;
        }
        match key {
            Key::Char(c) if self.typed.chars().count() < 32 => {
                self.typed.push(c.to_ascii_uppercase())
            }
            Key::Space if !self.typed.is_empty() && !self.typed.ends_with(' ') => {
                self.typed.push(' ')
            }
            Key::Delete => {
                self.typed.pop();
            }
            Key::Enter if !self.typed.trim().is_empty() => {
                let outcome = game.submit(&self.assets.pack.flags, &self.typed);
                self.answered(outcome);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------
    // Input

    fn begin_input(&mut self) {
        let p = &mut self.pointer;
        p.pressed = false;
        p.released = false;
        // At most one press or release per frame, so a quick tap still
        // shows its pressed state for a frame and is seen by every widget.
        while let Some(e) = self.events.pop_front() {
            match e {
                Touch::Move(x, y) => {
                    p.x = x;
                    p.y = y;
                }
                Touch::Down(x, y) => {
                    if p.down {
                        continue;
                    }
                    (p.x, p.y, p.start, p.last_y) = (x, y, (x, y), y);
                    p.down = true;
                    p.pressed = true;
                    p.dragging = false;
                    break;
                }
                Touch::Up(x, y) => {
                    if !p.down {
                        continue;
                    }
                    (p.x, p.y) = (x, y);
                    p.down = false;
                    p.released = true;
                    break;
                }
                Touch::Cancel => {
                    p.down = false;
                    p.active = None;
                    break;
                }
            }
        }
        let slop = 10.0 * self.dp;
        if p.down && ((p.x - p.start.0).abs() > slop || (p.y - p.start.1).abs() > slop) {
            p.dragging = true;
        }
    }

    fn end_input(&mut self) {
        if self.pointer.released || !self.pointer.down {
            self.pointer.active = None;
        }
        self.pointer.last_y = self.pointer.y;
    }

    // ------------------------------------------------------------------
    // Frame

    /// Advances animations to `time` (seconds), handles queued input and
    /// returns the frame to draw.
    pub fn frame(&mut self, time: f64) -> Frame {
        let dt = self.last_time.map_or(0.0, |t| (time - t).clamp(0.0, 0.1)) as f32;
        self.last_time = Some(time);
        self.time = time;
        self.dt = dt;
        if !self.events.is_empty()
            || !self.keys.is_empty()
            || self.pointer.down
            || self.last_input.is_infinite()
        {
            self.last_input = time;
        }

        let target_dark = f32::from(u8::from(self.is_dark()));
        if self.dark.is_nan() {
            self.dark = target_dark;
        }
        approach(&mut self.dark, target_dark, 8.0, dt);
        if self.light_bars != Some(!self.is_dark()) {
            self.light_bars = Some(!self.is_dark());
            self.effects.push(Effect::LightBars(!self.is_dark()));
        }

        approach(&mut self.enter, 1.0, 7.0, dt);
        approach(&mut self.flag_in, 1.0, 7.0, dt);
        approach(&mut self.reveal, 1.0, 9.0, dt);
        approach(
            &mut self.mode_thumb,
            f32::from(u8::from(self.saved.settings.mode == Mode::Typing)),
            14.0,
            dt,
        );
        approach(
            &mut self.length_thumb,
            self.saved.settings.length as f32,
            14.0,
            dt,
        );

        // The ribbons drift while the user is around and ease to a stop after.
        let awake = time - self.last_input < IDLE_AFTER;
        approach(&mut self.motion, f32::from(u8::from(awake)), 1.5, dt);
        self.phase = (self.phase + dt * RIBBON_SPEED * self.motion) % std::f32::consts::TAU;

        // The backdrop takes the colours of the flag in focus.
        let target = palette_of(
            &self.assets.pack,
            self.current_flag().unwrap_or(self.showcase),
        );
        for (c, t) in self.palette.iter_mut().zip(target) {
            for (a, b) in c.iter_mut().zip(t) {
                approach(a, b, 2.5, dt);
            }
        }

        if self.screen == Screen::Home && awake {
            self.showcase_clock += dt;
            if self.showcase_clock > 4.5 {
                self.showcase_clock = 0.0;
                self.showcase_prev = self.showcase;
                self.showcase = self.rng.below(self.assets.pack.flags.len());
                self.showcase_t = 0.0;
            }
        }
        approach(&mut self.showcase_t, 1.0, 4.0, dt);

        self.begin_input();
        while let Some(k) = self.keys.pop_front() {
            self.type_key(k);
        }

        let mut f = Frame {
            width: self.width,
            height: self.height,
            dp: self.dp,
            dark: self.dark,
            palette: self.palette,
            phase: self.phase,
            cmds: Vec::with_capacity(128),
        };
        match self.screen {
            Screen::Home => self.home(&mut f),
            Screen::Play => self.play(&mut f),
            Screen::Results => self.results(&mut f),
        }
        self.end_input();
        // A tapped button that is gone has nothing left to animate.
        self.press.retain(|_, &mut (_, drawn)| drawn == time);
        self.busy = !self.settled();
        f
    }

    /// True when nothing on screen would change in the next frame.
    fn settled(&self) -> bool {
        let anims = [self.enter, self.flag_in, self.reveal, self.showcase_t];
        self.motion == 0.0
            && anims.iter().all(|&a| a == 1.0)
            && self.dark == f32::from(u8::from(self.is_dark()))
            && self.mode_thumb == f32::from(u8::from(self.saved.settings.mode == Mode::Typing))
            && self.length_thumb == self.saved.settings.length as f32
            && self.palette
                == palette_of(
                    &self.assets.pack,
                    self.current_flag().unwrap_or(self.showcase),
                )
            && self.press.values().all(|&(p, _)| p == 0.0)
            && self.scroll_velocity == 0.0
            && !self.pointer.down
            && self.events.is_empty()
            && self.keys.is_empty()
    }
}

fn palette_of(pack: &Pack, index: usize) -> [[f32; 3]; 3] {
    pack.flags[index]
        .palette
        .map(|c| c.map(|v| f32::from(v) / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Cmd;
    use crate::text::Weight;

    fn app() -> App {
        let mut app = App::new(Assets::load(), Saved::default(), Rng::new(42));
        app.resize(1080.0, 2340.0, 2.75, 80.0, 60.0);
        app
    }

    fn tap(app: &mut App, t: &mut f64, x: f32, y: f32) {
        app.touch(Touch::Down(x, y));
        *t += 0.016;
        app.frame(*t);
        app.touch(Touch::Up(x, y));
        *t += 0.016;
        app.frame(*t);
    }

    fn settle(app: &mut App, t: &mut f64) -> Frame {
        let mut f = Frame::default();
        for _ in 0..90 {
            *t += 0.016;
            f = app.frame(*t);
        }
        f
    }

    fn find_text(f: &Frame, needle: &str) -> Option<(f32, f32)> {
        f.cmds.iter().find_map(|c| match c {
            Cmd::Text { x, y, text, .. } if text == needle => Some((*x, *y)),
            _ => None,
        })
    }

    #[test]
    fn plays_a_full_multiple_choice_game() {
        let mut app = app();
        let mut t = 0.0;
        let f = settle(&mut app, &mut t);
        let (x, y) = find_text(&f, "10").unwrap();
        tap(&mut app, &mut t, x, y - 10.0);
        let f = settle(&mut app, &mut t);
        let (x, y) = find_text(&f, "New game").unwrap();
        tap(&mut app, &mut t, x, y - 10.0);
        let mut f = settle(&mut app, &mut t);
        for _ in 0..10 {
            let name = app.assets.pack.flags[app.current_flag().unwrap()].name;
            let label = app.font(Weight::Bold).ellipsize(name, app.px(17.0), 1.0e9);
            let (x, y) = find_text(&f, &label).unwrap_or_else(|| panic!("option {label}"));
            tap(&mut app, &mut t, x + 40.0, y - 10.0);
            f = settle(&mut app, &mut t);
            let (x, y) = find_text(&f, "Next").unwrap();
            tap(&mut app, &mut t, x, y - 10.0);
            f = settle(&mut app, &mut t);
        }
        assert_eq!(app.screen, Screen::Results);
        assert!(find_text(&f, "10 / 10").is_some());
        assert!(find_text(&f, "Every flag right").is_some());
        assert!(find_text(&f, "New best score").is_some());
        let saves: Vec<_> = app
            .take_effects()
            .into_iter()
            .filter(|e| matches!(e, Effect::Save(_)))
            .collect();
        let Effect::Save(last) = saves.last().unwrap() else {
            unreachable!()
        };
        assert!(last.contains("best=choice,0,10,10"));
    }

    #[test]
    fn typing_wrong_answer_reveals_the_country() {
        let mut app = app();
        app.saved.settings.mode = Mode::Typing;
        let mut t = 0.0;
        let f = settle(&mut app, &mut t);
        let (x, y) = find_text(&f, "New game").unwrap();
        tap(&mut app, &mut t, x, y - 10.0);
        settle(&mut app, &mut t);
        for c in "ZZZ".chars() {
            app.key(Key::Char(c));
        }
        app.key(Key::Enter);
        let f = settle(&mut app, &mut t);
        let name = app.assets.pack.flags[app.current_flag().unwrap()].name;
        let expected = app.font(Weight::Bold).ellipsize(
            &format!("It's {name}"),
            app.px(24.0),
            app.content().w,
        );
        assert!(find_text(&f, &expected).is_some(), "{expected}");
        assert_eq!(app.game.as_ref().unwrap().missed.len(), 1);
    }

    #[test]
    fn back_saves_and_continue_resumes() {
        let mut app = app();
        let mut t = 0.0;
        let f = settle(&mut app, &mut t);
        let (x, y) = find_text(&f, "New game").unwrap();
        tap(&mut app, &mut t, x, y - 10.0);
        settle(&mut app, &mut t);
        app.back();
        let f = settle(&mut app, &mut t);
        assert_eq!(app.screen, Screen::Home);
        assert!(find_text(&f, "Continue 0 / 25").is_some());
        app.back();
        settle(&mut app, &mut t);
        assert!(app.take_effects().contains(&Effect::Finish));
    }

    #[test]
    fn goes_idle_and_wakes_on_input() {
        let mut app = app();
        let mut t = 0.0;
        settle(&mut app, &mut t);
        assert!(app.is_animating(), "ribbons drift while the user is around");
        while t < IDLE_AFTER + 10.0 {
            t += 0.016;
            app.frame(t);
        }
        assert!(!app.is_animating(), "no frames needed once idle");
        let phase = app.phase;
        t += 5.0;
        app.frame(t);
        assert_eq!(app.phase, phase, "ribbons stay still while idle");
        app.touch(Touch::Down(1.0, 1.0));
        assert!(app.is_animating());
        t += 0.016;
        app.frame(t);
        assert!(app.is_animating());
    }

    #[test]
    fn goes_idle_after_a_tapped_button_disappears() {
        let mut app = app();
        let mut t = 0.0;
        let f = settle(&mut app, &mut t);
        let (x, y) = find_text(&f, "New game").unwrap();
        app.touch(Touch::Down(x, y - 10.0));
        settle(&mut app, &mut t);
        assert_eq!(app.press[&Id::NewGame].0, 1.0, "held all the way down");
        app.touch(Touch::Up(x, y - 10.0));
        t += 0.016;
        app.frame(t);
        assert_eq!(app.screen, Screen::Play);
        let end = t + IDLE_AFTER + 10.0;
        while t < end {
            t += 0.016;
            app.frame(t);
        }
        assert!(!app.is_animating(), "still busy: {:?}", app.press);
    }

    #[test]
    fn missed_list_scrolls_with_the_finger() {
        let mut app = app();
        let missed: Vec<usize> = (0..25).collect();
        app.results = Some(Results {
            score: 0,
            out_of: 25,
            missed,
            new_best: false,
        });
        app.go(Screen::Results);
        let mut t = 0.0;
        let first = app.assets.pack.flags[0].name;
        let last = app.assets.pack.flags[24].name;
        let f = settle(&mut app, &mut t);
        let (x, _) = find_text(&f, first).unwrap();
        assert!(
            find_text(&f, last).is_none(),
            "the list is longer than the screen"
        );

        // Past the first few pixels, which could still be a tap, the rows
        // follow the finger...
        let y = 1500.0;
        app.touch(Touch::Down(x, y));
        t += 0.016;
        app.frame(t);
        let mut drag_to = |app: &mut App, y: f32| {
            app.touch(Touch::Move(x, y));
            t += 0.016;
            find_text(&app.frame(t), first).unwrap().1
        };
        let before = drag_to(&mut app, y - 40.0);
        let after = drag_to(&mut app, y - 100.0);
        assert!((before - after - 60.0).abs() < 1.0, "{before} to {after}");

        // ...and stop at the last one.
        for _ in 0..20 {
            app.touch(Touch::Up(x, y - 300.0));
            t += 0.016;
            app.frame(t);
            app.touch(Touch::Down(x, y));
            t += 0.016;
            app.frame(t);
            app.touch(Touch::Move(x, y - 300.0));
            t += 0.016;
            app.frame(t);
        }
        app.touch(Touch::Up(x, y - 300.0));
        let f = settle(&mut app, &mut t);
        assert!(find_text(&f, last).is_some());
        assert!(find_text(&f, first).is_none());
        assert_eq!(app.screen, Screen::Results);
    }
}
