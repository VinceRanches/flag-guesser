//! Smoke test for the real renderer: draws the home screen off-screen and
//! checks the result looks like a frame, not a blank or broken buffer.
//!
//! Runs with `cargo test --features headless` on Linux with Mesa.

#![cfg(feature = "headless")]

use flagguesser::game::{Rng, Saved};
use flagguesser::gl::Renderer;
use flagguesser::headless::Headless;
use flagguesser::ui::{App, Assets};

#[test]
fn renders_the_home_screen() {
    let (w, h) = (360u32, 780u32);
    let assets = Assets::load();
    let gl = Headless::new(w, h);
    let mut renderer = Renderer::new(assets.clone());
    let mut app = App::new(assets, Saved::default(), Rng::new(1));
    app.resize(w as f32, h as f32, 1.0, 24.0, 16.0);
    let mut frame = app.frame(0.0);
    for i in 1..60 {
        frame = app.frame(f64::from(i) * 0.016);
    }
    let px = gl.render(&mut renderer, &frame);
    assert_eq!(px.len(), (w * h * 4) as usize);

    // Every pixel is opaque: the backdrop covers the whole screen.
    assert!(px.chunks(4).all(|p| p[3] == 255), "backdrop left gaps");

    // Lots of distinct colours: ribbons, glass, the flag and text all drew.
    let mut colours: Vec<[u8; 3]> = px
        .chunks(4)
        .map(|p| [p[0] & 0xf8, p[1] & 0xf8, p[2] & 0xf8])
        .collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 500, "only {} colours", colours.len());

    // Text is drawn: the title row has dark pixels on the light theme.
    let row = (24 + 12 + 44 + 40) as usize;
    let dark = (row - 20..row)
        .flat_map(|y| (20..200).map(move |x| (y * w as usize + x) * 4))
        .filter(|&i| px[i] < 60 && px[i + 1] < 60 && px[i + 2] < 60)
        .count();
    assert!(dark > 50, "no title text found ({dark} dark pixels)");
}
