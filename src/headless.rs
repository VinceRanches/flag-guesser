//! Off-screen rendering on desktop Linux with Mesa (EGL pbuffer + GLES 3),
//! used to produce the screenshots in the README. Not part of the app.

use std::ffi::c_void;

use crate::draw::Frame;
use crate::gl::Renderer;

type EGLDisplay = *mut c_void;
type EGLConfig = *mut c_void;
type EGLSurface = *mut c_void;
type EGLContext = *mut c_void;

const EGL_NONE: i32 = 0x3038;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_PBUFFER_BIT: i32 = 0x0001;
const EGL_RENDERABLE_TYPE: i32 = 0x3040;
const EGL_OPENGL_ES3_BIT: i32 = 0x0040;
const EGL_RED_SIZE: i32 = 0x3024;
const EGL_GREEN_SIZE: i32 = 0x3023;
const EGL_BLUE_SIZE: i32 = 0x3022;
const EGL_ALPHA_SIZE: i32 = 0x3021;
const EGL_WIDTH: i32 = 0x3057;
const EGL_HEIGHT: i32 = 0x3056;
const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
const EGL_PLATFORM_SURFACELESS_MESA: u32 = 0x31DD;
const GL_RGBA: u32 = 0x1908;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

unsafe extern "C" {
    fn eglGetPlatformDisplay(
        platform: u32,
        native: *mut c_void,
        attribs: *const isize,
    ) -> EGLDisplay;
    fn eglInitialize(d: EGLDisplay, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(
        d: EGLDisplay,
        attribs: *const i32,
        configs: *mut EGLConfig,
        size: i32,
        n: *mut i32,
    ) -> u32;
    fn eglCreatePbufferSurface(d: EGLDisplay, c: EGLConfig, attribs: *const i32) -> EGLSurface;
    fn eglCreateContext(
        d: EGLDisplay,
        c: EGLConfig,
        share: EGLContext,
        attribs: *const i32,
    ) -> EGLContext;
    fn eglMakeCurrent(d: EGLDisplay, draw: EGLSurface, read: EGLSurface, ctx: EGLContext) -> u32;
    fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, data: *mut c_void);
    fn glFinish();
}

pub struct Headless {
    width: u32,
    height: u32,
}

impl Headless {
    /// Creates a current GLES 3 context with a `width` × `height` pbuffer.
    pub fn new(width: u32, height: u32) -> Headless {
        unsafe {
            let d = eglGetPlatformDisplay(
                EGL_PLATFORM_SURFACELESS_MESA,
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!d.is_null(), "no EGL display");
            assert!(
                eglInitialize(d, std::ptr::null_mut(), std::ptr::null_mut()) != 0,
                "no EGL display"
            );
            let attribs = [
                EGL_SURFACE_TYPE,
                EGL_PBUFFER_BIT,
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_ES3_BIT,
                EGL_RED_SIZE,
                8,
                EGL_GREEN_SIZE,
                8,
                EGL_BLUE_SIZE,
                8,
                EGL_ALPHA_SIZE,
                8,
                EGL_NONE,
            ];
            let mut config = std::ptr::null_mut();
            let mut n = 0;
            eglChooseConfig(d, attribs.as_ptr(), &mut config, 1, &mut n);
            assert!(n > 0, "no OpenGL ES 3 config");
            let size = [EGL_WIDTH, width as i32, EGL_HEIGHT, height as i32, EGL_NONE];
            let surface = eglCreatePbufferSurface(d, config, size.as_ptr());
            let ctx_attribs = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
            let ctx = eglCreateContext(d, config, std::ptr::null_mut(), ctx_attribs.as_ptr());
            assert!(
                eglMakeCurrent(d, surface, surface, ctx) != 0,
                "eglMakeCurrent"
            );
        }
        Headless { width, height }
    }

    /// Draws a frame and returns it as straight RGBA rows, top to bottom.
    pub fn render(&self, renderer: &mut Renderer, frame: &Frame) -> Vec<u8> {
        renderer.draw(frame);
        let (w, h) = (self.width as usize, self.height as usize);
        let mut px = vec![0u8; w * h * 4];
        unsafe {
            glFinish();
            glReadPixels(
                0,
                0,
                w as i32,
                h as i32,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_mut_ptr() as *mut c_void,
            );
        }
        let mut flipped = vec![0u8; px.len()];
        for y in 0..h {
            flipped[y * w * 4..(y + 1) * w * 4]
                .copy_from_slice(&px[(h - 1 - y) * w * 4..(h - y) * w * 4]);
        }
        flipped
    }
}

/// Minimal PNG encoder (8-bit RGBA, no filtering).
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(
        &mut out,
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6),
    );
    chunk(&mut out, b"IEND", &[]);
    out
}
