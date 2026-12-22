//! Renders the screenshots in `docs/` by drawing [`flagguesser::scenes`]
//! off-screen.
//!
//! ```sh
//! cargo run --release --example screenshots --features headless
//! ```
//!
//! Needs Linux with Mesa (llvmpipe is fine).

use flagguesser::gl::Renderer;
use flagguesser::headless::{Headless, encode_png};
use flagguesser::scenes::{self, HEIGHT as H, WIDTH as W};
use flagguesser::ui::Assets;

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
    let assets = Assets::load();
    let gl = Headless::new(W, H);
    let mut renderer = Renderer::new(assets.clone());
    std::fs::create_dir_all("docs").unwrap();
    for scene in scenes::all(&assets) {
        let rgba = half(&gl.render(&mut renderer, &scene.frame));
        let file = format!("docs/{}.png", scene.name);
        std::fs::write(&file, encode_png(W / 2, H / 2, &rgba)).unwrap();
        println!("{file}");
    }
}
