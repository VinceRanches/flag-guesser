//! NativeActivity entry point.
//!
//! Everything runs on the activity's main thread: lifecycle callbacks come
//! from `NativeActivity`, input arrives through a looper callback on the
//! same thread, and frames are driven by `AChoreographer` vsync callbacks.
//! With no second thread there is nothing to lock.

mod ffi;
mod jni;

use std::ffi::{CStr, CString, c_int, c_long, c_void};
use std::path::PathBuf;
use std::rc::Rc;

use ffi::*;
use jni::Env;

use crate::game::{Rng, Saved};
use crate::gl::Renderer;
use crate::ui::{App, Assets, Effect, Haptic, Key, Touch};

const SAVE_FILE: &str = "flagguesser.txt";

struct Egl {
    display: EGLDisplay,
    config: EGLConfig,
    context: EGLContext,
    surface: EGLSurface,
}

struct State {
    activity: *mut ANativeActivity,
    app: App,
    assets: Rc<Assets>,
    renderer: Option<Renderer>,
    egl: Option<Egl>,
    window: *mut ANativeWindow,
    queue: *mut AInputQueue,
    resumed: bool,
    frame_pending: bool,
    size: (i32, i32),
    insets: Option<(i32, i32)>,
    dp: f32,
    save_path: PathBuf,
    light_bars: bool,
}

fn log(msg: &str) {
    let tag = c"FlagGuesser";
    if let Ok(text) = CString::new(msg) {
        unsafe { __android_log_write(ANDROID_LOG_ERROR, tag.as_ptr(), text.as_ptr()) };
    }
}

thread_local! {
    /// The live state, or null once the activity is destroyed. Vsync and
    /// input callbacks can still arrive after `onDestroy`, so they look the
    /// state up here instead of trusting the pointer they were given.
    static CURRENT: std::cell::Cell<*mut State> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

unsafe fn state<'a>(activity: *mut ANativeActivity) -> &'a mut State {
    unsafe { &mut *((*activity).instance as *mut State) }
}

unsafe fn current<'a>() -> Option<&'a mut State> {
    let ptr = CURRENT.with(|c| c.get());
    unsafe { ptr.as_mut() }
}

/// Called by `android.app.NativeActivity` on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut ANativeActivity,
    _saved: *mut c_void,
    _saved_size: usize,
) {
    std::panic::set_hook(Box::new(|info| log(&info.to_string())));
    unsafe {
        let cb = &mut *(*activity).callbacks;
        cb.on_start = None;
        cb.on_resume = Some(on_resume);
        cb.on_save_instance_state = None;
        cb.on_pause = Some(on_pause);
        cb.on_stop = None;
        cb.on_destroy = Some(on_destroy);
        cb.on_window_focus_changed = Some(on_window_focus_changed);
        cb.on_native_window_created = Some(on_window_created);
        cb.on_native_window_resized = Some(on_window_changed);
        cb.on_native_window_redraw_needed = Some(on_window_changed);
        cb.on_native_window_destroyed = Some(on_window_destroyed);
        cb.on_input_queue_created = Some(on_input_queue_created);
        cb.on_input_queue_destroyed = Some(on_input_queue_destroyed);
        cb.on_content_rect_changed = None;
        cb.on_configuration_changed = Some(on_configuration_changed);
        cb.on_low_memory = None;

        ANativeActivity_setWindowFormat(activity, WINDOW_FORMAT_RGBX_8888);

        let dir = CStr::from_ptr((*activity).internal_data_path)
            .to_string_lossy()
            .into_owned();
        let save_path = PathBuf::from(dir).join(SAVE_FILE);
        let assets = Assets::load();
        let text = std::fs::read_to_string(&save_path).unwrap_or_default();
        let saved = Saved::deserialize(&text, assets.pack.flags.len());
        let app = App::new(assets.clone(), saved, Rng::from_os());

        let boxed = Box::new(State {
            activity,
            app,
            assets,
            renderer: None,
            egl: None,
            window: std::ptr::null_mut(),
            queue: std::ptr::null_mut(),
            resumed: false,
            frame_pending: false,
            size: (0, 0),
            insets: None,
            dp: 1.0,
            save_path,
            light_bars: true,
        });
        let ptr = Box::into_raw(boxed);
        CURRENT.with(|c| c.set(ptr));
        (*activity).instance = ptr as *mut c_void;
        let s = state(activity);
        s.read_configuration();
    }
}

impl State {
    unsafe fn env(&self) -> (Env, *mut c_void) {
        unsafe { (Env((*self.activity).env), (*self.activity).clazz) }
    }

    unsafe fn read_configuration(&mut self) {
        unsafe {
            let config = AConfiguration_new();
            AConfiguration_fromAssetManager(config, (*self.activity).asset_manager);
            let density = AConfiguration_getDensity(config);
            let night = AConfiguration_getUiModeNight(config) == ACONFIGURATION_UI_MODE_NIGHT_YES;
            AConfiguration_delete(config);
            self.dp = if density > 0 {
                density as f32 / 160.0
            } else {
                1.0
            };
            self.app.set_system_dark(night);
        }
    }

    /// Asks the choreographer for the next vsync, once.
    unsafe fn schedule(&mut self) {
        if self.frame_pending || !self.resumed || self.window.is_null() {
            return;
        }
        self.frame_pending = true;
        unsafe {
            AChoreographer_postFrameCallbackDelayed(
                AChoreographer_getInstance(),
                on_frame,
                std::ptr::null_mut(),
                0,
            );
        }
    }

    unsafe fn ensure_egl(&mut self) -> bool {
        unsafe {
            if self.egl.is_none() {
                let display = eglGetDisplay(std::ptr::null_mut());
                if display.is_null()
                    || eglInitialize(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0
                {
                    log("no EGL display");
                    return false;
                }
                let attribs = [
                    EGL_SURFACE_TYPE,
                    EGL_WINDOW_BIT,
                    EGL_RENDERABLE_TYPE,
                    EGL_OPENGL_ES3_BIT,
                    EGL_RED_SIZE,
                    8,
                    EGL_GREEN_SIZE,
                    8,
                    EGL_BLUE_SIZE,
                    8,
                    EGL_NONE,
                ];
                let mut config = std::ptr::null_mut();
                let mut n = 0;
                if eglChooseConfig(display, attribs.as_ptr(), &mut config, 1, &mut n) == 0 || n < 1
                {
                    log("no OpenGL ES 3 config");
                    return false;
                }
                let ctx_attribs = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                let context =
                    eglCreateContext(display, config, std::ptr::null_mut(), ctx_attribs.as_ptr());
                self.egl = Some(Egl {
                    display,
                    config,
                    context,
                    surface: std::ptr::null_mut(),
                });
            }
            let egl = self.egl.as_mut().unwrap();
            if egl.surface.is_null() && !self.window.is_null() {
                egl.surface =
                    eglCreateWindowSurface(egl.display, egl.config, self.window, std::ptr::null());
            }
            if egl.surface.is_null()
                || eglMakeCurrent(egl.display, egl.surface, egl.surface, egl.context) == 0
            {
                return false;
            }
            if self.renderer.is_none() {
                self.renderer = Some(Renderer::new(self.assets.clone()));
            }
            true
        }
    }

    unsafe fn drop_surface(&mut self) {
        unsafe {
            if let Some(egl) = &mut self.egl
                && !egl.surface.is_null()
            {
                eglMakeCurrent(
                    egl.display,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    egl.context,
                );
                eglDestroySurface(egl.display, egl.surface);
                egl.surface = std::ptr::null_mut();
            }
        }
    }

    unsafe fn drop_context(&mut self) {
        unsafe {
            self.drop_surface();
            if let Some(r) = self.renderer.take() {
                r.context_lost();
            }
            if let Some(egl) = self.egl.take() {
                eglMakeCurrent(
                    egl.display,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                eglDestroyContext(egl.display, egl.context);
            }
        }
    }

    unsafe fn render(&mut self, time: f64) {
        unsafe {
            if self.window.is_null() || !self.ensure_egl() {
                return;
            }
            let size = (
                ANativeWindow_getWidth(self.window),
                ANativeWindow_getHeight(self.window),
            );
            if size != self.size {
                self.size = size;
                self.insets = None;
            }
            if self.insets.is_none() {
                let (env, activity) = self.env();
                self.insets = env.insets(activity);
            }
            let (top, bottom) = self.insets.unwrap_or((0, 0));
            self.app.resize(
                size.0 as f32,
                size.1 as f32,
                self.dp,
                top as f32,
                bottom as f32,
            );

            let frame = self.app.frame(time);
            self.renderer.as_mut().unwrap().draw(&frame);
            let egl = self.egl.as_ref().unwrap();
            if eglSwapBuffers(egl.display, egl.surface) == 0 && eglGetError() == EGL_CONTEXT_LOST {
                self.drop_context();
            }
            self.apply_effects();
        }
    }

    unsafe fn apply_effects(&mut self) {
        for effect in self.app.take_effects() {
            unsafe {
                match effect {
                    Effect::Save(text) => self.save(&text),
                    Effect::Haptic(h) => {
                        let (env, activity) = self.env();
                        let sdk = (*self.activity).sdk_version;
                        // CONFIRM and REJECT exist from Android 11; older
                        // devices get the closest classic constant.
                        let (constant, fallback) = match h {
                            Haptic::Tap => (3, 3),
                            Haptic::Confirm => (16, 1),
                            Haptic::Reject => (17, 0),
                        };
                        if sdk < 30 || !env.haptic(activity, constant) {
                            env.haptic(activity, fallback);
                        }
                    }
                    Effect::LightBars(light) => {
                        self.light_bars = light;
                        let (env, activity) = self.env();
                        env.system_ui(activity, light, (*self.activity).sdk_version);
                    }
                    Effect::Finish => ANativeActivity_finish(self.activity),
                }
            }
        }
    }

    /// Writes next to the old file and renames over it, so a crash mid-write
    /// never leaves a torn save behind.
    fn save(&self, text: &str) {
        let tmp = self.save_path.with_extension("tmp");
        let result =
            std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &self.save_path));
        if let Err(e) = result {
            log(&format!("save failed: {e}"));
        }
    }

    unsafe fn handle_event(&mut self, event: *mut AInputEvent) -> bool {
        unsafe {
            match AInputEvent_getType(event) {
                AINPUT_EVENT_TYPE_MOTION => {
                    let (x, y) = (AMotionEvent_getX(event, 0), AMotionEvent_getY(event, 0));
                    let touch = match AMotionEvent_getAction(event) & AMOTION_EVENT_ACTION_MASK {
                        AMOTION_EVENT_ACTION_DOWN => Touch::Down(x, y),
                        AMOTION_EVENT_ACTION_MOVE => Touch::Move(x, y),
                        AMOTION_EVENT_ACTION_UP => Touch::Up(x, y),
                        AMOTION_EVENT_ACTION_CANCEL => Touch::Cancel,
                        _ => return false,
                    };
                    self.app.touch(touch);
                    true
                }
                AINPUT_EVENT_TYPE_KEY => {
                    let code = AKeyEvent_getKeyCode(event);
                    let action = AKeyEvent_getAction(event);
                    if code == AKEYCODE_BACK {
                        if action == AKEY_EVENT_ACTION_UP {
                            self.app.back();
                            self.apply_effects();
                        }
                        return true;
                    }
                    if action != AKEY_EVENT_ACTION_DOWN {
                        return false;
                    }
                    let key = match code {
                        AKEYCODE_A..=AKEYCODE_Z => {
                            Key::Char((b'A' + (code - AKEYCODE_A) as u8) as char)
                        }
                        AKEYCODE_SPACE => Key::Space,
                        AKEYCODE_DEL => Key::Delete,
                        AKEYCODE_ENTER => Key::Enter,
                        _ => return false,
                    };
                    self.app.key(key);
                    true
                }
                _ => false,
            }
        }
    }
}

unsafe extern "C" fn on_frame(frame_time_nanos: c_long, _data: *mut c_void) {
    unsafe {
        let Some(s) = current() else { return };
        s.frame_pending = false;
        if !s.resumed {
            return;
        }
        s.render(frame_time_nanos as f64 / 1e9);
        if s.app.is_animating() {
            s.schedule();
        }
    }
}

unsafe extern "C" fn on_input(_fd: c_int, _events: c_int, _data: *mut c_void) -> c_int {
    unsafe {
        let Some(s) = current() else { return 0 };
        if s.queue.is_null() {
            return 0;
        }
        let mut event = std::ptr::null_mut();
        while AInputQueue_getEvent(s.queue, &mut event) >= 0 {
            if AInputQueue_preDispatchEvent(s.queue, event) != 0 {
                continue;
            }
            let handled = s.handle_event(event);
            AInputQueue_finishEvent(s.queue, event, handled as c_int);
        }
        s.schedule();
        1
    }
}

unsafe extern "C" fn on_resume(activity: *mut ANativeActivity) {
    unsafe {
        let s = state(activity);
        s.resumed = true;
        s.schedule();
    }
}

unsafe extern "C" fn on_pause(activity: *mut ANativeActivity) {
    unsafe {
        let s = state(activity);
        s.resumed = false;
        s.apply_effects();
    }
}

unsafe extern "C" fn on_destroy(activity: *mut ANativeActivity) {
    unsafe {
        let ptr = (*activity).instance as *mut State;
        if ptr.is_null() {
            return;
        }
        CURRENT.with(|c| c.set(std::ptr::null_mut()));
        (*activity).instance = std::ptr::null_mut();
        let mut s = Box::from_raw(ptr);
        s.apply_effects();
        s.drop_context();
    }
}

unsafe extern "C" fn on_window_focus_changed(activity: *mut ANativeActivity, focused: c_int) {
    unsafe {
        let s = state(activity);
        if focused != 0 {
            // The system resets the bar style when the window regains focus.
            let (env, clazz) = s.env();
            env.system_ui(clazz, s.light_bars, (*activity).sdk_version);
            s.insets = None;
            s.schedule();
        }
    }
}

unsafe extern "C" fn on_window_created(activity: *mut ANativeActivity, window: *mut ANativeWindow) {
    unsafe {
        let s = state(activity);
        s.window = window;
        s.insets = None;
        s.schedule();
    }
}

unsafe extern "C" fn on_window_changed(
    activity: *mut ANativeActivity,
    _window: *mut ANativeWindow,
) {
    unsafe {
        let s = state(activity);
        s.insets = None;
        s.schedule();
    }
}

unsafe extern "C" fn on_window_destroyed(
    activity: *mut ANativeActivity,
    _window: *mut ANativeWindow,
) {
    unsafe {
        let s = state(activity);
        s.drop_surface();
        s.window = std::ptr::null_mut();
    }
}

unsafe extern "C" fn on_input_queue_created(
    activity: *mut ANativeActivity,
    queue: *mut AInputQueue,
) {
    unsafe {
        let s = state(activity);
        s.queue = queue;
        AInputQueue_attachLooper(
            queue,
            ALooper_forThread(),
            ALOOPER_EVENT_INPUT,
            Some(on_input),
            activity as *mut c_void,
        );
    }
}

unsafe extern "C" fn on_input_queue_destroyed(
    activity: *mut ANativeActivity,
    queue: *mut AInputQueue,
) {
    unsafe {
        let s = state(activity);
        AInputQueue_detachLooper(queue);
        s.queue = std::ptr::null_mut();
    }
}

unsafe extern "C" fn on_configuration_changed(activity: *mut ANativeActivity) {
    unsafe {
        let s = state(activity);
        s.read_configuration();
        s.insets = None;
        s.schedule();
    }
}
