//! The few NDK declarations the app needs, written out by hand instead of
//! pulling in binding crates.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_int, c_long, c_void};

pub type ANativeWindow = c_void;
pub type AInputQueue = c_void;
pub type AInputEvent = c_void;
pub type ALooper = c_void;
pub type AChoreographer = c_void;
pub type AConfiguration = c_void;
pub type AAssetManager = c_void;
pub type ARect = [i32; 4];

/// `JNIEnv*`: a pointer to a pointer to the JNI function table.
pub type JNIEnv = *const *const c_void;

#[repr(C)]
pub struct ANativeActivity {
    pub callbacks: *mut ANativeActivityCallbacks,
    pub vm: *mut c_void,
    pub env: *mut JNIEnv,
    pub clazz: *mut c_void,
    pub internal_data_path: *const c_char,
    pub external_data_path: *const c_char,
    pub sdk_version: i32,
    pub instance: *mut c_void,
    pub asset_manager: *mut AAssetManager,
    pub obb_path: *const c_char,
}

type Cb = Option<unsafe extern "C" fn(*mut ANativeActivity)>;
type WindowCb = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>;
type QueueCb = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>;

#[repr(C)]
pub struct ANativeActivityCallbacks {
    pub on_start: Cb,
    pub on_resume: Cb,
    pub on_save_instance_state:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    pub on_pause: Cb,
    pub on_stop: Cb,
    pub on_destroy: Cb,
    pub on_window_focus_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, c_int)>,
    pub on_native_window_created: WindowCb,
    pub on_native_window_resized: WindowCb,
    pub on_native_window_redraw_needed: WindowCb,
    pub on_native_window_destroyed: WindowCb,
    pub on_input_queue_created: QueueCb,
    pub on_input_queue_destroyed: QueueCb,
    pub on_content_rect_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, *const ARect)>,
    pub on_configuration_changed: Cb,
    pub on_low_memory: Cb,
}

pub const WINDOW_FORMAT_RGBX_8888: i32 = 2;

pub const AINPUT_EVENT_TYPE_KEY: i32 = 1;
pub const AINPUT_EVENT_TYPE_MOTION: i32 = 2;
pub const AMOTION_EVENT_ACTION_MASK: i32 = 0xff;
pub const AMOTION_EVENT_ACTION_DOWN: i32 = 0;
pub const AMOTION_EVENT_ACTION_UP: i32 = 1;
pub const AMOTION_EVENT_ACTION_MOVE: i32 = 2;
pub const AMOTION_EVENT_ACTION_CANCEL: i32 = 3;
pub const AKEY_EVENT_ACTION_DOWN: i32 = 0;
pub const AKEY_EVENT_ACTION_UP: i32 = 1;
pub const AKEYCODE_BACK: i32 = 4;
pub const AKEYCODE_A: i32 = 29;
pub const AKEYCODE_Z: i32 = 54;
pub const AKEYCODE_SPACE: i32 = 62;
pub const AKEYCODE_ENTER: i32 = 66;
pub const AKEYCODE_DEL: i32 = 67;

pub const ACONFIGURATION_UI_MODE_NIGHT_YES: i32 = 2;
pub const ALOOPER_EVENT_INPUT: c_int = 1;

pub const ANDROID_LOG_ERROR: c_int = 6;

pub type ALooper_callbackFunc =
    unsafe extern "C" fn(fd: c_int, events: c_int, data: *mut c_void) -> c_int;
pub type AChoreographer_frameCallback =
    unsafe extern "C" fn(frame_time_nanos: c_long, data: *mut c_void);

#[cfg_attr(target_os = "android", link(name = "android"))]
unsafe extern "C" {
    pub fn ANativeActivity_finish(activity: *mut ANativeActivity);
    pub fn ANativeActivity_setWindowFormat(activity: *mut ANativeActivity, format: i32);

    pub fn ANativeWindow_getWidth(window: *mut ANativeWindow) -> i32;
    pub fn ANativeWindow_getHeight(window: *mut ANativeWindow) -> i32;

    pub fn ALooper_forThread() -> *mut ALooper;
    pub fn AInputQueue_attachLooper(
        queue: *mut AInputQueue,
        looper: *mut ALooper,
        ident: c_int,
        callback: Option<ALooper_callbackFunc>,
        data: *mut c_void,
    );
    pub fn AInputQueue_detachLooper(queue: *mut AInputQueue);
    pub fn AInputQueue_getEvent(queue: *mut AInputQueue, event: *mut *mut AInputEvent) -> i32;
    pub fn AInputQueue_preDispatchEvent(queue: *mut AInputQueue, event: *mut AInputEvent) -> i32;
    pub fn AInputQueue_finishEvent(
        queue: *mut AInputQueue,
        event: *mut AInputEvent,
        handled: c_int,
    );
    pub fn AInputEvent_getType(event: *const AInputEvent) -> i32;
    pub fn AMotionEvent_getAction(event: *const AInputEvent) -> i32;
    pub fn AMotionEvent_getX(event: *const AInputEvent, pointer: usize) -> f32;
    pub fn AMotionEvent_getY(event: *const AInputEvent, pointer: usize) -> f32;
    pub fn AKeyEvent_getKeyCode(event: *const AInputEvent) -> i32;
    pub fn AKeyEvent_getAction(event: *const AInputEvent) -> i32;

    pub fn AChoreographer_getInstance() -> *mut AChoreographer;
    pub fn AChoreographer_postFrameCallbackDelayed(
        choreographer: *mut AChoreographer,
        callback: AChoreographer_frameCallback,
        data: *mut c_void,
        delay_millis: c_long,
    );

    pub fn AConfiguration_new() -> *mut AConfiguration;
    pub fn AConfiguration_fromAssetManager(config: *mut AConfiguration, assets: *mut AAssetManager);
    pub fn AConfiguration_getDensity(config: *mut AConfiguration) -> i32;
    pub fn AConfiguration_getUiModeNight(config: *mut AConfiguration) -> i32;
    pub fn AConfiguration_delete(config: *mut AConfiguration);
}

#[cfg_attr(target_os = "android", link(name = "log"))]
unsafe extern "C" {
    pub fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

// EGL --------------------------------------------------------------------

pub type EGLDisplay = *mut c_void;
pub type EGLConfig = *mut c_void;
pub type EGLSurface = *mut c_void;
pub type EGLContext = *mut c_void;

pub const EGL_NONE: i32 = 0x3038;
pub const EGL_SURFACE_TYPE: i32 = 0x3033;
pub const EGL_WINDOW_BIT: i32 = 0x0004;
pub const EGL_RENDERABLE_TYPE: i32 = 0x3040;
pub const EGL_OPENGL_ES3_BIT: i32 = 0x0040;
pub const EGL_RED_SIZE: i32 = 0x3024;
pub const EGL_GREEN_SIZE: i32 = 0x3023;
pub const EGL_BLUE_SIZE: i32 = 0x3022;
pub const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
pub const EGL_CONTEXT_LOST: i32 = 0x300E;

#[cfg_attr(target_os = "android", link(name = "EGL"))]
unsafe extern "C" {
    pub fn eglGetDisplay(native: *mut c_void) -> EGLDisplay;
    pub fn eglInitialize(d: EGLDisplay, major: *mut i32, minor: *mut i32) -> u32;
    pub fn eglChooseConfig(
        d: EGLDisplay,
        attribs: *const i32,
        configs: *mut EGLConfig,
        size: i32,
        n: *mut i32,
    ) -> u32;
    pub fn eglCreateWindowSurface(
        d: EGLDisplay,
        c: EGLConfig,
        window: *mut ANativeWindow,
        attribs: *const i32,
    ) -> EGLSurface;
    pub fn eglCreateContext(
        d: EGLDisplay,
        c: EGLConfig,
        share: EGLContext,
        attribs: *const i32,
    ) -> EGLContext;
    pub fn eglMakeCurrent(
        d: EGLDisplay,
        draw: EGLSurface,
        read: EGLSurface,
        ctx: EGLContext,
    ) -> u32;
    pub fn eglSwapBuffers(d: EGLDisplay, s: EGLSurface) -> u32;
    pub fn eglDestroySurface(d: EGLDisplay, s: EGLSurface) -> u32;
    pub fn eglDestroyContext(d: EGLDisplay, c: EGLContext) -> u32;
    pub fn eglGetError() -> i32;
}
