//! Draws a [`Frame`] with OpenGL ES 3.
//!
//! Three programs share one vertex shader that expands `gl_VertexID` into
//! a quad, so there are no vertex buffers at all:
//!
//! - **backdrop**: the flag-coloured ribbons, a pure function of position
//!   (`shaders/common.glsl`), so it needs no clear and no offscreen pass;
//! - **panel**: rounded rectangles of frosted glass that refract and blur
//!   the backdrop by evaluating the same function, plus tint and shadow;
//! - **image**: flags (colour, rounded corners) and text or icons
//!   (single-channel coverage tinted with a colour).
//!
//! Rasterised flags, text and icons are cached as textures and dropped
//! after a few seconds without use.

use std::collections::HashMap;
use std::ffi::{CString, c_char, c_void};
use std::rc::Rc;

use tiny_skia::Transform;

use crate::draw::{Align, Cmd, Frame, Rect, Rgba};
use crate::pack::Icon;
use crate::text::Weight;
use crate::ui::Assets;
use crate::vector::has_pale_edge;

#[allow(non_camel_case_types, dead_code)]
pub mod ffi {
    use std::ffi::{c_char, c_void};
    pub type GLenum = u32;
    pub type GLuint = u32;
    pub type GLint = i32;
    pub type GLsizei = i32;

    pub const TRIANGLE_STRIP: GLenum = 0x0005;
    pub const BLEND: GLenum = 0x0BE2;
    pub const SCISSOR_TEST: GLenum = 0x0C11;
    pub const ONE: GLenum = 1;
    pub const ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
    pub const TEXTURE_2D: GLenum = 0x0DE1;
    pub const TEXTURE_MIN_FILTER: GLenum = 0x2801;
    pub const TEXTURE_MAG_FILTER: GLenum = 0x2800;
    pub const TEXTURE_WRAP_S: GLenum = 0x2802;
    pub const TEXTURE_WRAP_T: GLenum = 0x2803;
    pub const LINEAR: GLint = 0x2601;
    pub const CLAMP_TO_EDGE: GLint = 0x812F;
    pub const UNPACK_ALIGNMENT: GLenum = 0x0CF5;
    pub const UNSIGNED_BYTE: GLenum = 0x1401;
    pub const RED: GLenum = 0x1903;
    pub const R8: GLint = 0x8229;
    pub const RGBA: GLenum = 0x1908;
    pub const RGBA8: GLint = 0x8058;
    pub const VERTEX_SHADER: GLenum = 0x8B31;
    pub const FRAGMENT_SHADER: GLenum = 0x8B30;
    pub const COMPILE_STATUS: GLenum = 0x8B81;
    pub const LINK_STATUS: GLenum = 0x8B82;

    #[cfg_attr(target_os = "android", link(name = "GLESv2"))]
    unsafe extern "C" {
        pub fn glViewport(x: GLint, y: GLint, w: GLsizei, h: GLsizei);
        pub fn glScissor(x: GLint, y: GLint, w: GLsizei, h: GLsizei);
        pub fn glEnable(cap: GLenum);
        pub fn glDisable(cap: GLenum);
        pub fn glBlendFunc(s: GLenum, d: GLenum);
        pub fn glCreateShader(kind: GLenum) -> GLuint;
        pub fn glShaderSource(s: GLuint, n: GLsizei, src: *const *const c_char, len: *const GLint);
        pub fn glCompileShader(s: GLuint);
        pub fn glGetShaderiv(s: GLuint, p: GLenum, out: *mut GLint);
        pub fn glGetShaderInfoLog(s: GLuint, max: GLsizei, len: *mut GLsizei, log: *mut c_char);
        pub fn glCreateProgram() -> GLuint;
        pub fn glAttachShader(p: GLuint, s: GLuint);
        pub fn glLinkProgram(p: GLuint);
        pub fn glGetProgramiv(p: GLuint, n: GLenum, out: *mut GLint);
        pub fn glGetUniformLocation(p: GLuint, name: *const c_char) -> GLint;
        pub fn glUseProgram(p: GLuint);
        pub fn glUniform1f(l: GLint, v: f32);
        pub fn glUniform2f(l: GLint, a: f32, b: f32);
        pub fn glUniform3fv(l: GLint, n: GLsizei, v: *const f32);
        pub fn glUniform4f(l: GLint, a: f32, b: f32, c: f32, d: f32);
        pub fn glGenVertexArrays(n: GLsizei, out: *mut GLuint);
        pub fn glBindVertexArray(v: GLuint);
        pub fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei);
        pub fn glGenTextures(n: GLsizei, out: *mut GLuint);
        pub fn glDeleteTextures(n: GLsizei, t: *const GLuint);
        pub fn glBindTexture(target: GLenum, t: GLuint);
        pub fn glTexParameteri(target: GLenum, p: GLenum, v: GLint);
        pub fn glPixelStorei(p: GLenum, v: GLint);
        #[allow(clippy::too_many_arguments)]
        pub fn glTexImage2D(
            target: GLenum,
            level: GLint,
            internal: GLint,
            w: GLsizei,
            h: GLsizei,
            border: GLint,
            format: GLenum,
            ty: GLenum,
            data: *const c_void,
        );
    }
}

use ffi::*;

const COMMON: &str = include_str!("../shaders/common.glsl");
const QUAD_VERT: &str = include_str!("../shaders/quad.vert");
const BACKDROP_FRAG: &str = include_str!("../shaders/backdrop.frag");
const ROUNDED_RECT: &str = include_str!("../shaders/rounded_rect.glsl");
const PANEL_FRAG: &str = include_str!("../shaders/panel.frag");
const IMAGE_FRAG: &str = include_str!("../shaders/image.frag");

/// Uniform names, indexed by [`U`]. The sampler `u_tex` is not listed: it
/// stays at its default, texture unit 0.
const UNIFORMS: [&str; 14] = [
    "u_res", "u_pal", "u_phase", "u_dark", "u_quad", "u_rect", "u_radius", "u_tint", "u_glass",
    "u_shadow", "u_dp", "u_alpha", "u_mask", "u_edge",
];

#[derive(Clone, Copy)]
enum U {
    Res,
    Pal,
    Phase,
    Dark,
    Quad,
    Rect,
    Radius,
    Tint,
    Glass,
    Shadow,
    Dp,
    Alpha,
    Mask,
    Edge,
}

struct Program {
    id: GLuint,
    loc: [GLint; UNIFORMS.len()],
}

unsafe fn compile(kind: GLenum, parts: &[&str]) -> GLuint {
    unsafe {
        let src = CString::new(parts.concat()).unwrap();
        let s = glCreateShader(kind);
        glShaderSource(s, 1, &src.as_ptr(), std::ptr::null());
        glCompileShader(s);
        let mut ok = 0;
        glGetShaderiv(s, COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 4096];
            let mut len = 0;
            glGetShaderInfoLog(
                s,
                log.len() as GLsizei,
                &mut len,
                log.as_mut_ptr() as *mut c_char,
            );
            panic!(
                "shader: {}",
                String::from_utf8_lossy(&log[..len.max(0) as usize])
            );
        }
        s
    }
}

impl Program {
    unsafe fn new(fragment: &[&str]) -> Program {
        unsafe {
            let vs = compile(VERTEX_SHADER, &[COMMON, QUAD_VERT]);
            let fs = compile(FRAGMENT_SHADER, fragment);
            let id = glCreateProgram();
            glAttachShader(id, vs);
            glAttachShader(id, fs);
            glLinkProgram(id);
            let mut ok = 0;
            glGetProgramiv(id, LINK_STATUS, &mut ok);
            assert!(ok != 0, "shader link failed");
            let loc = UNIFORMS.map(|name| {
                let c = CString::new(name).unwrap();
                glGetUniformLocation(id, c.as_ptr())
            });
            Program { id, loc }
        }
    }

    fn f(&self, u: U, v: f32) {
        unsafe { glUniform1f(self.loc[u as usize], v) }
    }
    fn v4(&self, u: U, v: [f32; 4]) {
        unsafe { glUniform4f(self.loc[u as usize], v[0], v[1], v[2], v[3]) }
    }
    fn rect(&self, u: U, r: Rect) {
        self.v4(u, [r.x, r.y, r.w, r.h]);
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Flag {
        index: usize,
        width: u32,
    },
    Text {
        text: String,
        weight: Weight,
        size_q: u32,
    },
    Icon {
        icon: Icon,
        size: u32,
    },
}

struct Texture {
    id: GLuint,
    width: f32,
    height: f32,
    /// Text: baseline offset. Flags: 1 when the flag needs a hairline edge.
    extra: f32,
    last_used: u64,
}

pub struct Renderer {
    assets: Rc<Assets>,
    backdrop: Program,
    panel: Program,
    image: Program,
    textures: HashMap<Key, Texture>,
    frame: u64,
}

/// Flag textures come in a few sizes, 1.5× apart, so animations that
/// change a flag's size don't rasterise it again every frame.
fn flag_bucket(width: f32) -> u32 {
    let mut b = 48.0f32;
    while b < width && b < 2048.0 {
        b *= 1.5;
    }
    b.round() as u32
}

unsafe fn upload(width: u32, height: u32, data: &[u8], single_channel: bool) -> GLuint {
    unsafe {
        let mut id = 0;
        glGenTextures(1, &mut id);
        glBindTexture(TEXTURE_2D, id);
        glTexParameteri(TEXTURE_2D, TEXTURE_MIN_FILTER, LINEAR);
        glTexParameteri(TEXTURE_2D, TEXTURE_MAG_FILTER, LINEAR);
        glTexParameteri(TEXTURE_2D, TEXTURE_WRAP_S, CLAMP_TO_EDGE);
        glTexParameteri(TEXTURE_2D, TEXTURE_WRAP_T, CLAMP_TO_EDGE);
        glPixelStorei(UNPACK_ALIGNMENT, 1);
        let (internal, format) = if single_channel {
            (R8, RED)
        } else {
            (RGBA8, RGBA)
        };
        glTexImage2D(
            TEXTURE_2D,
            0,
            internal,
            width as GLsizei,
            height as GLsizei,
            0,
            format,
            UNSIGNED_BYTE,
            data.as_ptr() as *const c_void,
        );
        id
    }
}

impl Renderer {
    /// Needs a current OpenGL ES 3 context.
    pub fn new(assets: Rc<Assets>) -> Renderer {
        unsafe {
            let mut vao = 0;
            glGenVertexArrays(1, &mut vao);
            glBindVertexArray(vao);
            Renderer {
                assets,
                backdrop: Program::new(&[COMMON, BACKDROP_FRAG]),
                panel: Program::new(&[COMMON, ROUNDED_RECT, PANEL_FRAG]),
                image: Program::new(&[COMMON, ROUNDED_RECT, IMAGE_FRAG]),
                textures: HashMap::new(),
                frame: 0,
            }
        }
    }

    fn texture(&mut self, key: Key) -> &Texture {
        let frame = self.frame;
        let assets = &self.assets;
        let t = self
            .textures
            .entry(key.clone())
            .or_insert_with(|| match &key {
                Key::Flag { index, width } => {
                    let aspect = assets.pack.flags[*index].aspect();
                    let h = ((*width as f32) * aspect).round().max(1.0) as u32;
                    let s = *width as f32 / 8192.0;
                    let pixmap = assets.pack.flag_drawing(*index).render(
                        *width,
                        h,
                        Transform::from_scale(s, s),
                    );
                    let pale = has_pale_edge(&pixmap) as u8 as f32;
                    let id = unsafe { upload(*width, h, pixmap.data(), false) };
                    Texture {
                        id,
                        width: *width as f32,
                        height: h as f32,
                        extra: pale,
                        last_used: frame,
                    }
                }
                Key::Text {
                    text,
                    weight,
                    size_q,
                } => {
                    let (mask, baseline) =
                        assets.fonts.get(*weight).render(text, *size_q as f32 / 4.0);
                    let id = unsafe { upload(mask.width(), mask.height(), mask.data(), true) };
                    Texture {
                        id,
                        width: mask.width() as f32,
                        height: mask.height() as f32,
                        extra: baseline,
                        last_used: frame,
                    }
                }
                Key::Icon { icon, size } => {
                    let s = *size as f32 / 8192.0;
                    let mask = assets.pack.icon_drawing(*icon).render_mask(
                        *size,
                        *size,
                        Transform::from_scale(s, s),
                    );
                    let id = unsafe { upload(*size, *size, mask.data(), true) };
                    Texture {
                        id,
                        width: *size as f32,
                        height: *size as f32,
                        extra: 0.0,
                        last_used: frame,
                    }
                }
            });
        t.last_used = frame;
        t
    }

    fn globals(&self, p: &Program, f: &Frame) {
        unsafe {
            glUseProgram(p.id);
            glUniform2f(p.loc[U::Res as usize], f.width, f.height);
            glUniform3fv(p.loc[U::Pal as usize], 3, f.palette.as_ptr() as *const f32);
        }
        p.f(U::Phase, f.phase);
        p.f(U::Dark, f.dark);
        p.f(U::Dp, f.dp);
    }

    fn quad() {
        unsafe { glDrawArrays(TRIANGLE_STRIP, 0, 4) }
    }

    pub fn draw(&mut self, f: &Frame) {
        self.frame += 1;
        unsafe {
            glViewport(0, 0, f.width as GLsizei, f.height as GLsizei);
            glDisable(SCISSOR_TEST);
            glDisable(BLEND);
        }
        self.globals(&self.backdrop, f);
        self.backdrop.v4(U::Quad, [0.0, 0.0, f.width, f.height]);
        Self::quad();
        self.globals(&self.panel, f);
        self.globals(&self.image, f);
        unsafe {
            glEnable(BLEND);
            glBlendFunc(ONE, ONE_MINUS_SRC_ALPHA);
        }

        let mut current = 0;
        let mut use_program = |p: &Program| {
            if current != p.id {
                unsafe { glUseProgram(p.id) };
                current = p.id;
            }
        };
        for cmd in &f.cmds {
            match cmd {
                Cmd::Panel {
                    rect,
                    radius,
                    tint,
                    glass,
                    shadow,
                    alpha,
                } => {
                    if *alpha <= 0.0 {
                        continue;
                    }
                    let p = &self.panel;
                    use_program(p);
                    let reach = shadow * 1.25 + 2.0;
                    p.rect(
                        U::Quad,
                        Rect::new(
                            rect.x - reach,
                            rect.y - reach,
                            rect.w + 2.0 * reach,
                            rect.h + 2.0 * reach,
                        ),
                    );
                    p.rect(U::Rect, *rect);
                    p.f(U::Radius, radius.min(rect.w / 2.0).min(rect.h / 2.0));
                    p.v4(U::Tint, *tint);
                    p.f(U::Glass, *glass as u8 as f32);
                    p.f(U::Shadow, *shadow);
                    p.f(U::Alpha, alpha.min(1.0));
                    Self::quad();
                }
                Cmd::Flag {
                    rect,
                    radius,
                    index,
                    alpha,
                } => {
                    if *alpha <= 0.0 {
                        continue;
                    }
                    let tex = self.texture(Key::Flag {
                        index: *index,
                        width: flag_bucket(rect.w),
                    });
                    let (id, pale) = (tex.id, tex.extra);
                    let p = &self.image;
                    use_program(p);
                    unsafe { glBindTexture(TEXTURE_2D, id) };
                    p.rect(U::Quad, *rect);
                    p.rect(U::Rect, *rect);
                    p.f(U::Radius, *radius);
                    p.f(U::Mask, 0.0);
                    p.f(U::Edge, pale * (1.0 - 0.5 * f.dark));
                    p.f(U::Alpha, alpha.min(1.0));
                    Self::quad();
                }
                Cmd::Text {
                    x,
                    y,
                    text,
                    weight,
                    size,
                    color,
                    align,
                } => {
                    if color[3] <= 0.0 || text.is_empty() {
                        continue;
                    }
                    let size_q = (size * 4.0).round() as u32;
                    let advance = self
                        .assets
                        .fonts
                        .get(*weight)
                        .measure(text, size_q as f32 / 4.0);
                    let tex = self.texture(Key::Text {
                        text: text.clone(),
                        weight: *weight,
                        size_q,
                    });
                    let (id, w, h, baseline) = (tex.id, tex.width, tex.height, tex.extra);
                    let left = match align {
                        Align::Left => *x,
                        Align::Center => x - advance / 2.0,
                        Align::Right => x - advance,
                    } - 2.0;
                    let rect = Rect::new(left.round(), (y - baseline).round(), w, h);
                    self.draw_mask(&mut use_program, id, rect, *color);
                }
                Cmd::Icon { rect, icon, color } => {
                    if color[3] <= 0.0 {
                        continue;
                    }
                    let size = rect.w.round().max(1.0) as u32;
                    let id = self.texture(Key::Icon { icon: *icon, size }).id;
                    let r = Rect::new(rect.x.round(), rect.y.round(), size as f32, size as f32);
                    self.draw_mask(&mut use_program, id, r, *color);
                }
                Cmd::Clip(Some(r)) => unsafe {
                    glEnable(SCISSOR_TEST);
                    glScissor(
                        r.x as GLint,
                        (f.height - r.bottom()) as GLint,
                        r.w as GLsizei,
                        r.h as GLsizei,
                    );
                },
                Cmd::Clip(None) => unsafe { glDisable(SCISSOR_TEST) },
            }
        }
        unsafe { glDisable(SCISSOR_TEST) };
        self.evict();
    }

    fn draw_mask(
        &self,
        use_program: &mut impl FnMut(&Program),
        id: GLuint,
        rect: Rect,
        color: Rgba,
    ) {
        let p = &self.image;
        use_program(p);
        unsafe { glBindTexture(TEXTURE_2D, id) };
        p.rect(U::Quad, rect);
        p.rect(U::Rect, rect);
        p.f(U::Radius, 0.0);
        p.f(U::Mask, 1.0);
        p.v4(U::Tint, color);
        p.f(U::Alpha, 1.0);
        Self::quad();
    }

    /// Deletes textures that have not been drawn for a while.
    fn evict(&mut self) {
        let frame = self.frame;
        let stale: Vec<Key> = self
            .textures
            .iter()
            .filter(|(_, t)| frame - t.last_used > 300)
            .map(|(k, _)| k.clone())
            .collect();
        for k in stale {
            let t = self.textures.remove(&k).unwrap();
            unsafe { glDeleteTextures(1, &t.id) };
        }
    }

    /// Forgets all GL objects without deleting them, after the context
    /// that owned them is gone.
    pub fn context_lost(self) {
        std::mem::forget(self.textures);
    }
}
