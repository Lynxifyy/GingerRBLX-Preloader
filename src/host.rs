//! The C++ host callbacks the Rust side may invoke.
//!
//! Kept intentionally tiny: the Rust half never reaches into C++ types. Every
//! callback is optional; a missing one is a no-op so the preloader can run in
//! isolation (tests, host tools) without a graphics backend.

use std::ffi::CString;
use std::os::raw::{c_char, c_void};

pub type ApplyQualityFn = unsafe extern "C" fn(*mut c_void, *const c_char, f64);
pub type LogFn = unsafe extern "C" fn(*mut c_void, i32, *const c_char);
pub type InjectFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> i32;

#[derive(Clone, Copy)]
pub struct HostOps {
    pub user: *mut c_void,
    pub apply_quality: Option<ApplyQualityFn>,
    pub log: Option<LogFn>,
    pub inject_payload: Option<InjectFn>,
}

impl Default for HostOps {
    fn default() -> Self {
        Self {
            user: std::ptr::null_mut(),
            apply_quality: None,
            log: None,
            inject_payload: None,
        }
    }
}

impl HostOps {
    pub fn log(&self, level: i32, msg: &str) {
        if let Some(f) = self.log {
            if let Ok(c) = CString::new(msg) {
                unsafe { f(self.user, level, c.as_ptr()) }
            }
        }
    }

    pub fn apply_quality(&self, key: &str, value: f64) {
        if let Some(f) = self.apply_quality {
            if let Ok(c) = CString::new(key) {
                unsafe { f(self.user, c.as_ptr(), value) }
            }
        }
    }

    pub fn inject_payload(&self, path: &str) -> bool {
        match (self.inject_payload, CString::new(path)) {
            (Some(f), Ok(c)) => unsafe { f(self.user, c.as_ptr()) != 0 },
            _ => false,
        }
    }
}
