//! The C API of the iOS app, declared in `ios/include/flagguesser.h`.
//!
//! Swift owns the window, the save file and Metal; this module drives
//! [`App`] and turns each [`Frame`] into a flat list of quads with final
//! positions and texture ids, so the Swift renderer only uploads and draws.
//! What each quad looks like matches `gl.rs`.
//!
//! Every function must be called on the main thread, with a pointer from
//! [`fg_new`] that has not been freed.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use crate::draw::{Cmd, Frame, Rect, Rgba};
use crate::game::{Rng, Saved};
use crate::raster::{Image, Key, panel_quad};
use crate::ui::{App, Assets, Effect, Haptic, Touch};

pub const KIND_PANEL: u32 = 0;
pub const KIND_FLAG: u32 = 1;
pub const KIND_MASK: u32 = 2;

pub const TOUCH_DOWN: u32 = 0;
pub const TOUCH_MOVE: u32 = 1;
pub const TOUCH_UP: u32 = 2;

pub const EFFECT_SAVE: u32 = 0;
pub const EFFECT_HAPTIC_TAP: u32 = 1;
pub const EFFECT_HAPTIC_CONFIRM: u32 = 2;
pub const EFFECT_HAPTIC_REJECT: u32 = 3;
pub const EFFECT_DARK_STATUS_BAR: u32 = 4;
pub const EFFECT_LIGHT_STATUS_BAR: u32 = 5;
pub const EFFECT_FINISH: u32 = 6;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FgGlobals {
    pub width: f32,
    pub height: f32,
    pub dp: f32,
    pub dark: f32,
    pub phase: f32,
    pub palette: [[f32; 3]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FgQuad {
    pub quad: [f32; 4],
    pub rect: [f32; 4],
    pub tint: Rgba,
    pub radius: f32,
    pub shadow: f32,
    pub alpha: f32,
    pub edge: f32,
    pub clip: [u32; 4],
    pub texture: u64,
    pub kind: u32,
    pub glass: u32,
}

/// Textures not drawn for this many frames are dropped.
const KEEP_FRAMES: u64 = 300;

// The header asserts the same sizes.
const _: () = assert!(size_of::<FgGlobals>() == 56 && size_of::<FgQuad>() == 96);

#[repr(C)]
pub struct FgFrame {
    pub globals: FgGlobals,
    pub quads: *const FgQuad,
    pub quad_count: usize,
}

#[repr(C)]
pub struct FgImage {
    pub width: u32,
    pub height: u32,
    pub bytes_per_pixel: u32,
    pub data: *const u8,
}

#[repr(C)]
pub struct FgEffect {
    pub kind: u32,
    pub text: *const u8,
    pub text_len: usize,
}

struct Texture {
    id: u64,
    width: f32,
    height: f32,
    /// See [`Image::extra`].
    extra: f32,
    /// The pixels, until the renderer takes them.
    image: Option<Image>,
    last_used: u64,
}

pub struct FgApp {
    app: App,
    assets: Rc<Assets>,
    textures: HashMap<Key, Texture>,
    next_id: u64,
    frame_count: u64,
    quads: Vec<FgQuad>,
    frame: FgFrame,
    effects: VecDeque<Effect>,
    /// What the last pointers given to Swift point at.
    lent_image: Option<Image>,
    lent_text: String,
    #[cfg(feature = "scenes")]
    scenes: Vec<(std::ffi::CString, Frame)>,
}

impl FgApp {
    fn new(save: &str) -> FgApp {
        let assets = Assets::load();
        let saved = Saved::deserialize(save, assets.pack.flags.len());
        FgApp {
            app: App::new(assets.clone(), saved, Rng::from_os()),
            assets,
            textures: HashMap::new(),
            next_id: 1,
            frame_count: 0,
            quads: Vec::new(),
            frame: FgFrame {
                globals: FgGlobals::default(),
                quads: std::ptr::null(),
                quad_count: 0,
            },
            effects: VecDeque::new(),
            lent_image: None,
            lent_text: String::new(),
            #[cfg(feature = "scenes")]
            scenes: Vec::new(),
        }
    }

    /// The texture for `key`, rasterised the first time it is needed.
    fn texture(&mut self, key: Key) -> &Texture {
        let t = self.textures.entry(key).or_insert_with_key(|key| {
            let image = key.rasterise(&self.assets);
            let id = self.next_id;
            self.next_id += 1;
            Texture {
                id,
                width: image.width as f32,
                height: image.height as f32,
                extra: image.extra,
                image: Some(image),
                last_used: 0,
            }
        });
        t.last_used = self.frame_count;
        t
    }

    /// Turns a frame into quads. Mirrors `Renderer::draw` in `gl.rs`.
    fn resolve(&mut self, f: &Frame) -> &FgFrame {
        self.frame_count += 1;
        let mut quads = std::mem::take(&mut self.quads);
        quads.clear();
        let screen = [0, 0, f.width as u32, f.height as u32];
        let mut clip = screen;
        for cmd in &f.cmds {
            if let Cmd::Clip(rect) = cmd {
                clip = rect.map_or(screen, |r| scissor(r, f));
            } else if clip[2] > 0 && clip[3] > 0 {
                quads.extend(self.quad(cmd, f).map(|q| FgQuad { clip, ..q }));
            }
        }
        self.textures
            .retain(|_, t| self.frame_count - t.last_used <= KEEP_FRAMES);
        self.quads = quads;
        self.frame = FgFrame {
            globals: FgGlobals {
                width: f.width,
                height: f.height,
                dp: f.dp,
                dark: f.dark,
                phase: f.phase,
                palette: f.palette,
            },
            quads: self.quads.as_ptr(),
            quad_count: self.quads.len(),
        };
        &self.frame
    }

    /// The quad for one command, or `None` if it draws nothing.
    fn quad(&mut self, cmd: &Cmd, f: &Frame) -> Option<FgQuad> {
        match cmd {
            Cmd::Panel {
                rect,
                radius,
                tint,
                glass,
                shadow,
                alpha,
            } => (*alpha > 0.0).then(|| FgQuad {
                kind: KIND_PANEL,
                quad: xywh(panel_quad(*rect, *shadow)),
                rect: xywh(*rect),
                radius: radius.min(rect.w / 2.0).min(rect.h / 2.0),
                tint: *tint,
                glass: u32::from(*glass),
                shadow: *shadow,
                alpha: alpha.min(1.0),
                ..FgQuad::default()
            }),
            Cmd::Flag {
                rect,
                radius,
                index,
                alpha,
            } => (*alpha > 0.0).then(|| {
                let t = self.texture(Key::flag(*index, rect.w));
                FgQuad {
                    kind: KIND_FLAG,
                    texture: t.id,
                    quad: xywh(*rect),
                    rect: xywh(*rect),
                    radius: *radius,
                    edge: t.extra * (1.0 - 0.5 * f.dark),
                    alpha: alpha.min(1.0),
                    ..FgQuad::default()
                }
            }),
            Cmd::Text {
                x,
                y,
                text,
                weight,
                size,
                color,
                align,
            } => (color[3] > 0.0 && !text.is_empty()).then(|| {
                let key = Key::text(text, *weight, *size);
                let left = key.text_left(&self.assets, *x, *align);
                let t = self.texture(key);
                mask(t, left, (y - t.extra).round(), *color)
            }),
            Cmd::Icon { rect, icon, color } => (color[3] > 0.0).then(|| {
                let t = self.texture(Key::icon(*icon, rect.w));
                mask(t, rect.x.round(), rect.y.round(), *color)
            }),
            Cmd::Clip(_) => None,
        }
    }

    /// Hands over the pixels of a texture, making them again if they were
    /// already taken.
    fn image(&mut self, id: u64) -> Option<&Image> {
        let (key, t) = self.textures.iter_mut().find(|(_, t)| t.id == id)?;
        let image = t
            .image
            .take()
            .unwrap_or_else(|| key.rasterise(&self.assets));
        Some(self.lent_image.insert(image))
    }

    fn next_effect(&mut self) -> Option<FgEffect> {
        self.effects.extend(self.app.take_effects());
        let kind = match self.effects.pop_front()? {
            Effect::Save(text) => {
                self.lent_text = text;
                return Some(FgEffect {
                    kind: EFFECT_SAVE,
                    text: self.lent_text.as_ptr(),
                    text_len: self.lent_text.len(),
                });
            }
            Effect::Haptic(Haptic::Tap) => EFFECT_HAPTIC_TAP,
            Effect::Haptic(Haptic::Confirm) => EFFECT_HAPTIC_CONFIRM,
            Effect::Haptic(Haptic::Reject) => EFFECT_HAPTIC_REJECT,
            Effect::LightBars(true) => EFFECT_DARK_STATUS_BAR,
            Effect::LightBars(false) => EFFECT_LIGHT_STATUS_BAR,
            Effect::Finish => EFFECT_FINISH,
        };
        Some(FgEffect {
            kind,
            text: std::ptr::null(),
            text_len: 0,
        })
    }
}

fn xywh(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}

/// Text or an icon, drawn pixel for pixel with its top left at `x`, `y`.
fn mask(t: &Texture, x: f32, y: f32, tint: Rgba) -> FgQuad {
    let rect = [x, y, t.width, t.height];
    FgQuad {
        kind: KIND_MASK,
        texture: t.id,
        quad: rect,
        rect,
        tint,
        alpha: 1.0,
        ..FgQuad::default()
    }
}

/// A clip in whole pixels, limited to the screen. Rounds the way `glScissor`
/// is called in `gl.rs`, which counts from the bottom.
fn scissor(r: Rect, f: &Frame) -> [u32; 4] {
    let (width, height) = (f.width as i32, f.height as i32);
    let bottom = height - (f.height - r.bottom()) as i32;
    let (left, top) = (r.x as i32, bottom - r.h as i32);
    let right = left + r.w as i32;
    let (x0, y0) = (left.clamp(0, width), top.clamp(0, height));
    let (x1, y1) = (right.clamp(x0, width), bottom.clamp(y0, height));
    [x0, y0, x1 - x0, y1 - y0].map(|v| v as u32)
}

/// Starts the app from the contents of the save file.
///
/// # Safety
/// `save` points at `len` bytes, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_new(save: *const u8, len: usize) -> *mut FgApp {
    let bytes = if save.is_null() {
        &[]
    } else {
        // SAFETY: the caller passes `len` readable bytes.
        unsafe { std::slice::from_raw_parts(save, len) }
    };
    let app = FgApp::new(std::str::from_utf8(bytes).unwrap_or_default());
    Box::into_raw(Box::new(app))
}

/// # Safety
/// `app` came from [`fg_new`] and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_free(app: *mut FgApp) {
    // SAFETY: `app` came from `Box::into_raw` in `fg_new`.
    drop(unsafe { Box::from_raw(app) });
}

/// # Safety
/// See the module documentation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_resize(
    app: *mut FgApp,
    width: f32,
    height: f32,
    scale: f32,
    inset_top: f32,
    inset_bottom: f32,
) {
    // SAFETY: `app` is live and only used on this thread.
    let app = unsafe { &mut *app };
    app.app
        .resize(width, height, scale, inset_top, inset_bottom);
}

/// # Safety
/// See the module documentation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_touch(app: *mut FgApp, phase: u32, x: f32, y: f32) {
    // SAFETY: `app` is live and only used on this thread.
    let app = unsafe { &mut *app };
    app.app.touch(match phase {
        TOUCH_DOWN => Touch::Down(x, y),
        TOUCH_MOVE => Touch::Move(x, y),
        TOUCH_UP => Touch::Up(x, y),
        _ => Touch::Cancel,
    });
}

/// # Safety
/// See the module documentation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_back(app: *mut FgApp) {
    // SAFETY: `app` is live and only used on this thread.
    unsafe { &mut *app }.app.back();
}

/// # Safety
/// See the module documentation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_set_system_dark(app: *mut FgApp, dark: bool) {
    // SAFETY: `app` is live and only used on this thread.
    unsafe { &mut *app }.app.set_system_dark(dark);
}

/// Lays out the screen at `time` seconds. The frame is valid until the next
/// call to this function or `fg_scene`.
///
/// # Safety
/// See the module documentation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_frame(app: *mut FgApp, time: f64) -> *const FgFrame {
    // SAFETY: `app` is live and only used on this thread.
    let app = unsafe { &mut *app };
    let frame = app.app.frame(time);
    app.resolve(&frame)
}

/// The pixels of a texture named by the last frame, valid until the next call.
///
/// # Safety
/// See the module documentation; `out` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_texture(app: *mut FgApp, id: u64, out: *mut FgImage) -> bool {
    // SAFETY: `app` is live and only used on this thread.
    let app = unsafe { &mut *app };
    let Some(image) = app.image(id) else {
        return false;
    };
    let image = FgImage {
        width: image.width,
        height: image.height,
        bytes_per_pixel: image.data.len() as u32 / (image.width * image.height),
        data: image.data.as_ptr(),
    };
    // SAFETY: the caller passes a valid place for the result.
    unsafe { out.write(image) };
    true
}

/// Takes the next pending effect, valid until the next call.
///
/// # Safety
/// See the module documentation; `out` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_next_effect(app: *mut FgApp, out: *mut FgEffect) -> bool {
    // SAFETY: `app` is live and only used on this thread.
    let app = unsafe { &mut *app };
    let Some(effect) = app.next_effect() else {
        return false;
    };
    // SAFETY: the caller passes a valid place for the result.
    unsafe { out.write(effect) };
    true
}

/// # Safety
/// See the module documentation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_is_animating(app: *const FgApp) -> bool {
    // SAFETY: `app` is live and only used on this thread.
    unsafe { &*app }.app.is_animating()
}

/// The screens in `docs/`, by index, or null past the last one. Played
/// through on the first call.
///
/// # Safety
/// See the module documentation; `name` is writable.
#[cfg(feature = "scenes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_scene(
    app: *mut FgApp,
    index: usize,
    name: *mut *const std::ffi::c_char,
) -> *const FgFrame {
    // SAFETY: `app` is live and only used on this thread.
    let app = unsafe { &mut *app };
    if app.scenes.is_empty() {
        app.scenes = crate::scenes::all(&app.assets)
            .into_iter()
            .map(|s| (std::ffi::CString::new(s.name).unwrap(), s.frame))
            .collect();
    }
    let Some((scene_name, frame)) = app.scenes.get(index) else {
        return std::ptr::null();
    };
    // SAFETY: the caller passes a valid place for the result.
    unsafe { name.write(scene_name.as_ptr()) };
    let frame = frame.clone();
    app.resolve(&frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Align;
    use crate::text::Weight;

    const W: f32 = 1206.0;
    const H: f32 = 2622.0;

    /// Drives the C functions the way the Swift side does.
    struct Client {
        app: *mut FgApp,
        t: f64,
    }

    impl Client {
        fn new(save: &str) -> Client {
            // SAFETY: the pointer and length describe `save`.
            let app = unsafe { fg_new(save.as_ptr(), save.len()) };
            // SAFETY: `app` is live until the client is dropped.
            unsafe { fg_resize(app, W, H, 3.0, 186.0, 102.0) };
            Client { app, t: 10.0 }
        }

        fn inner(&mut self) -> &mut FgApp {
            // SAFETY: `app` is live, and nothing else borrows it.
            unsafe { &mut *self.app }
        }

        fn settle(&mut self, seconds: f64) -> Vec<FgQuad> {
            let mut quads = Vec::new();
            for _ in 0..(seconds / 0.016) as usize {
                self.t += 0.016;
                // SAFETY: the frame is read before the next call.
                quads = unsafe {
                    let f = &*fg_frame(self.app, self.t);
                    if f.quad_count == 0 {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts(f.quads, f.quad_count).to_vec()
                    }
                };
            }
            quads
        }

        /// Taps the text on screen that starts with `label`.
        fn tap(&mut self, label: &str) {
            let quads = self.settle(0.05);
            let id = self
                .inner()
                .textures
                .iter()
                .find_map(|(k, t)| match k {
                    Key::Text { text, .. } if text.starts_with(label) => Some(t.id),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no {label:?} on screen"));
            let r = quads.iter().find(|q| q.texture == id).unwrap().quad;
            let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            // SAFETY: `app` is live.
            unsafe { fg_touch(self.app, TOUCH_DOWN, x, y) };
            self.settle(0.05);
            // SAFETY: `app` is live.
            unsafe { fg_touch(self.app, TOUCH_UP, x, y) };
            self.settle(0.05);
        }

        fn image(&mut self, id: u64) -> Option<(u32, u32, u32, Vec<u8>)> {
            let mut out = FgImage {
                width: 0,
                height: 0,
                bytes_per_pixel: 0,
                data: std::ptr::null(),
            };
            // SAFETY: the pixels are copied before the next call.
            unsafe {
                fg_texture(self.app, id, &mut out).then(|| {
                    let len = (out.width * out.height * out.bytes_per_pixel) as usize;
                    let data = std::slice::from_raw_parts(out.data, len).to_vec();
                    (out.width, out.height, out.bytes_per_pixel, data)
                })
            }
        }

        fn effects(&mut self) -> Vec<(u32, String)> {
            let mut all = Vec::new();
            let mut out = FgEffect {
                kind: u32::MAX,
                text: std::ptr::null(),
                text_len: 0,
            };
            // SAFETY: the text is copied before the next call.
            unsafe {
                while fg_next_effect(self.app, &mut out) {
                    let text = if out.text.is_null() {
                        &[]
                    } else {
                        std::slice::from_raw_parts(out.text, out.text_len)
                    };
                    all.push((out.kind, String::from_utf8(text.to_vec()).unwrap()));
                }
            }
            all
        }
    }

    impl Drop for Client {
        fn drop(&mut self) {
            // SAFETY: `app` is live and not used again.
            unsafe { fg_free(self.app) };
        }
    }

    fn text(label: &str) -> Cmd {
        Cmd::Text {
            x: 100.3,
            y: 200.0,
            text: label.into(),
            weight: Weight::Bold,
            size: 40.0,
            color: [1.0, 0.5, 0.25, 0.75],
            align: Align::Left,
        }
    }

    fn frame(cmds: Vec<Cmd>) -> Frame {
        Frame {
            width: 1000.0,
            height: 2000.0,
            dp: 3.0,
            cmds,
            ..Frame::default()
        }
    }

    /// Catches a quad that names an image the renderer can't get, or whose
    /// image has another size than its quad and would be drawn blurred.
    #[test]
    fn every_quad_on_the_home_screen_has_its_image() {
        let mut c = Client::new("");
        let quads = c.settle(1.5);
        for kind in [KIND_PANEL, KIND_FLAG, KIND_MASK] {
            assert!(quads.iter().any(|q| q.kind == kind), "no quad of {kind}");
        }
        for q in &quads {
            if q.kind == KIND_PANEL {
                assert_eq!(q.texture, 0);
                continue;
            }
            let (w, h, bpp, data) = c.image(q.texture).expect("unknown texture");
            assert!(data.iter().any(|&b| b != 0), "blank image");
            if q.kind == KIND_FLAG {
                assert_eq!(bpp, 4);
            } else {
                assert_eq!((bpp, w as f32, h as f32), (1, q.quad[2], q.quad[3]));
                assert_eq!((q.quad[0].fract(), q.quad[1].fract()), (0.0, 0.0));
            }
        }
        assert!(c.image(u64::MAX).is_none());
    }

    /// Catches lost touches, lost effects, and a save that can't be read back.
    #[test]
    fn a_game_survives_a_restart_through_the_save_effect() {
        let mut c = Client::new("");
        c.settle(1.0);
        assert_eq!(c.effects(), [(EFFECT_DARK_STATUS_BAR, String::new())]);
        c.tap("New game");
        let effects = c.effects();
        assert!(effects.iter().any(|e| e.0 == EFFECT_HAPTIC_TAP));
        let save = &effects.iter().find(|e| e.0 == EFFECT_SAVE).unwrap().1;
        let whole = Saved::deserialize(save, 1000).serialize();
        assert_eq!(*save, whole, "part of the save is missing");
        let game = c.inner().app.current_flag();
        assert!(game.is_some(), "the tap did not start a game");

        let mut restarted = Client::new(save);
        restarted.settle(1.0);
        restarted.tap("Continue");
        assert_eq!(restarted.inner().app.current_flag(), game);
    }

    #[test]
    fn back_goes_home_first_and_then_asks_to_finish() {
        let mut c = Client::new("");
        c.settle(0.5);
        c.tap("New game");
        c.effects();
        // SAFETY: `app` is live.
        unsafe { fg_back(c.app) };
        assert!(c.inner().app.current_flag().is_none());
        assert!(c.effects().iter().all(|e| e.0 != EFFECT_FINISH));
        // SAFETY: `app` is live.
        unsafe { fg_back(c.app) };
        assert_eq!(c.effects(), [(EFFECT_FINISH, String::new())]);
    }

    /// Catches a view that never pauses, or never wakes up again.
    #[test]
    fn stops_animating_when_idle_and_wakes_for_the_dark_theme() {
        let mut c = Client::new("");
        c.settle(1.0);
        // SAFETY: `app` is live.
        assert!(unsafe { fg_is_animating(c.app) });
        c.settle(60.0);
        // SAFETY: `app` is live.
        assert!(!unsafe { fg_is_animating(c.app) });
        c.effects();
        // SAFETY: `app` is live.
        unsafe { fg_set_system_dark(c.app, true) };
        // SAFETY: `app` is live.
        assert!(unsafe { fg_is_animating(c.app) });
        c.settle(1.0);
        assert_eq!(c.effects(), [(EFFECT_LIGHT_STATUS_BAR, String::new())]);
    }

    /// Metal stops the app when a scissor rectangle leaves the target.
    #[test]
    fn clips_stay_inside_the_screen() {
        let clip = |x, y, w, h| Cmd::Clip(Some(Rect::new(x, y, w, h)));
        let cases = [
            (clip(10.0, 20.0, 30.0, 40.0), Some([10, 20, 30, 40])),
            (
                clip(-10.0, 1900.0, 1200.0, 300.0),
                Some([0, 1900, 1000, 100]),
            ),
            (clip(0.0, -50.0, 500.0, 80.0), Some([0, 0, 500, 30])),
            (clip(0.0, 2100.0, 500.0, 80.0), None),
            (Cmd::Clip(None), Some([0, 0, 1000, 2000])),
        ];
        let mut c = Client::new("");
        for (cmd, expected) in cases {
            let f = frame(vec![clip(1.0, 1.0, 1.0, 1.0), cmd.clone(), text("a")]);
            c.inner().resolve(&f);
            let clips: Vec<_> = c.inner().quads.iter().map(|q| q.clip).collect();
            assert_eq!(clips, expected.into_iter().collect::<Vec<_>>(), "{cmd:?}");
        }
    }

    /// Catches a texture made again every frame, one that is never freed,
    /// and an id that comes back with another image.
    #[test]
    fn textures_keep_their_id_until_unused_for_a_while() {
        let mut c = Client::new("");
        let mut id = |label: &str| {
            c.inner().resolve(&frame(vec![text(label)]));
            c.inner().quads.first().map_or(0, |q| q.texture)
        };
        let a = id("a");
        assert_ne!(a, 0);
        for _ in 0..KEEP_FRAMES {
            id("b");
        }
        assert_eq!(id("a"), a, "dropped too early");
        for _ in 0..KEEP_FRAMES + 1 {
            id("b");
        }
        let again = id("a");
        assert!(again > a, "kept for ever, or its id was reused");
        assert!(c.image(a).is_none());
        // The renderer may ask twice, for example after losing the texture.
        let image = c.image(again);
        assert!(image.is_some());
        assert_eq!(c.image(again), image);
    }
}
