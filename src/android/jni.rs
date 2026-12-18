//! Just enough JNI to reach the activity's decor view.
//!
//! JNI functions are called through the `JNIEnv` function table by index;
//! the indices are fixed by the JNI specification.

use std::ffi::{CString, c_char, c_void};

use super::ffi::JNIEnv;

type JObject = *mut c_void;
type JMethod = *mut c_void;

const DELETE_LOCAL_REF: usize = 23;
const EXCEPTION_CLEAR: usize = 17;
const GET_OBJECT_CLASS: usize = 31;
const GET_METHOD_ID: usize = 33;
const CALL_OBJECT_METHOD_A: usize = 36;
const CALL_BOOLEAN_METHOD_A: usize = 39;
const CALL_INT_METHOD_A: usize = 51;
const CALL_VOID_METHOD_A: usize = 63;
const EXCEPTION_CHECK: usize = 228;

pub struct Env(pub *mut JNIEnv);

impl Env {
    unsafe fn fun<F: Copy>(&self, index: usize) -> F {
        unsafe {
            let table = *self.0;
            let f = *table.add(index);
            std::mem::transmute_copy(&f)
        }
    }

    unsafe fn method(&self, obj: JObject, name: &str, sig: &str) -> JMethod {
        unsafe {
            let get_class: unsafe extern "C" fn(*mut JNIEnv, JObject) -> JObject =
                self.fun(GET_OBJECT_CLASS);
            let get_method: unsafe extern "C" fn(
                *mut JNIEnv,
                JObject,
                *const c_char,
                *const c_char,
            ) -> JMethod = self.fun(GET_METHOD_ID);
            let class = get_class(self.0, obj);
            let (n, s) = (CString::new(name).unwrap(), CString::new(sig).unwrap());
            let m = get_method(self.0, class, n.as_ptr(), s.as_ptr());
            self.delete(class);
            m
        }
    }

    unsafe fn delete(&self, obj: JObject) {
        unsafe {
            if !obj.is_null() {
                let f: unsafe extern "C" fn(*mut JNIEnv, JObject) = self.fun(DELETE_LOCAL_REF);
                f(self.0, obj);
            }
        }
    }

    /// Clears a pending Java exception. Returns true if there was one.
    unsafe fn failed(&self) -> bool {
        unsafe {
            let check: unsafe extern "C" fn(*mut JNIEnv) -> u8 = self.fun(EXCEPTION_CHECK);
            if check(self.0) != 0 {
                let clear: unsafe extern "C" fn(*mut JNIEnv) = self.fun(EXCEPTION_CLEAR);
                clear(self.0);
                return true;
            }
            false
        }
    }

    unsafe fn call_object(&self, obj: JObject, name: &str, sig: &str) -> JObject {
        unsafe {
            if obj.is_null() {
                return std::ptr::null_mut();
            }
            let m = self.method(obj, name, sig);
            if m.is_null() || self.failed() {
                return std::ptr::null_mut();
            }
            let f: unsafe extern "C" fn(*mut JNIEnv, JObject, JMethod, *const u64) -> JObject =
                self.fun(CALL_OBJECT_METHOD_A);
            let r = f(self.0, obj, m, std::ptr::null());
            if self.failed() {
                std::ptr::null_mut()
            } else {
                r
            }
        }
    }

    unsafe fn call_int(&self, obj: JObject, name: &str) -> Option<i32> {
        unsafe {
            let m = self.method(obj, name, "()I");
            if m.is_null() || self.failed() {
                return None;
            }
            let f: unsafe extern "C" fn(*mut JNIEnv, JObject, JMethod, *const u64) -> i32 =
                self.fun(CALL_INT_METHOD_A);
            let r = f(self.0, obj, m, std::ptr::null());
            if self.failed() { None } else { Some(r) }
        }
    }

    /// `activity.getWindow().getDecorView()`, as a local reference.
    unsafe fn decor_view(&self, activity: JObject) -> JObject {
        unsafe {
            let window = self.call_object(activity, "getWindow", "()Landroid/view/Window;");
            let view = self.call_object(window, "getDecorView", "()Landroid/view/View;");
            self.delete(window);
            view
        }
    }

    /// Heights of the status and navigation bars in pixels, once the view
    /// is attached.
    pub unsafe fn insets(&self, activity: JObject) -> Option<(i32, i32)> {
        unsafe {
            let view = self.decor_view(activity);
            let insets =
                self.call_object(view, "getRootWindowInsets", "()Landroid/view/WindowInsets;");
            let result = if insets.is_null() {
                None
            } else {
                let top = self.call_int(insets, "getSystemWindowInsetTop");
                let bottom = self.call_int(insets, "getSystemWindowInsetBottom");
                top.zip(bottom)
            };
            self.delete(insets);
            self.delete(view);
            result
        }
    }

    /// Lays the window out edge to edge, with dark bar icons on light themes.
    pub unsafe fn system_ui(&self, activity: JObject, light_bars: bool, sdk: i32) {
        const LAYOUT_STABLE: i32 = 0x100;
        const LAYOUT_HIDE_NAVIGATION: i32 = 0x200;
        const LAYOUT_FULLSCREEN: i32 = 0x400;
        const LIGHT_STATUS_BAR: i32 = 0x2000;
        const LIGHT_NAVIGATION_BAR: i32 = 0x10;
        unsafe {
            let view = self.decor_view(activity);
            if view.is_null() {
                return;
            }
            let mut flags = LAYOUT_STABLE | LAYOUT_HIDE_NAVIGATION | LAYOUT_FULLSCREEN;
            if light_bars {
                flags |= LIGHT_STATUS_BAR;
                if sdk >= 26 {
                    flags |= LIGHT_NAVIGATION_BAR;
                }
            }
            let m = self.method(view, "setSystemUiVisibility", "(I)V");
            if !m.is_null() && !self.failed() {
                let f: unsafe extern "C" fn(*mut JNIEnv, JObject, JMethod, *const u64) =
                    self.fun(CALL_VOID_METHOD_A);
                let args = [flags as u32 as u64];
                f(self.0, view, m, args.as_ptr());
                self.failed();
            }
            self.delete(view);
        }
    }

    /// `View.performHapticFeedback(constant)`. Returns false if the device
    /// does not know the constant.
    pub unsafe fn haptic(&self, activity: JObject, constant: i32) -> bool {
        unsafe {
            let view = self.decor_view(activity);
            if view.is_null() {
                return false;
            }
            let m = self.method(view, "performHapticFeedback", "(I)Z");
            let mut done = false;
            if !m.is_null() && !self.failed() {
                let f: unsafe extern "C" fn(*mut JNIEnv, JObject, JMethod, *const u64) -> u8 =
                    self.fun(CALL_BOOLEAN_METHOD_A);
                let args = [constant as u32 as u64];
                done = f(self.0, view, m, args.as_ptr()) != 0;
                done &= !self.failed();
            }
            self.delete(view);
            done
        }
    }
}
