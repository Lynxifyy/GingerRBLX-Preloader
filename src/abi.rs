#![allow(non_camel_case_types)]
// These are `extern "C"` entry points. Every pointer is null-checked before it
// is dereferenced, and the contract is documented in ginger_preloader.h; marking
// them `unsafe fn` would only make the C side noisier without adding a check.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

//! Stable C ABI. Two handles:
//!  * `ginger_queue`  — thread-safe command channel (UI thread → tick thread)
//!  * `ginger_ctx`    — the VM, owned by the tick thread only
//!
//! All strings crossing the boundary are `(ptr, len)` UTF-8, never assumed NUL
//! terminated, so Kotlin/C++ can pass byte buffers without copying.

use std::ffi::c_char;
use std::os::raw::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::Mutex;

use crate::host::HostOps;
use crate::ipc::{Command, Queue};
use crate::vm::Vm;

#[repr(C)]
pub struct ginger_host_ops {
    pub user: *mut c_void,
    pub apply_quality: Option<unsafe extern "C" fn(*mut c_void, *const c_char, f64)>,
    pub log: Option<unsafe extern "C" fn(*mut c_void, i32, *const c_char)>,
    pub inject_payload: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> i32>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ginger_stats {
    pub tasks: u32,
    pub ticks: u64,
    pub frames: u64,
    pub frame_ms: f64,
    pub p95_ms: f64,
    pub fps: f64,
    pub resolution_scale: f32,
    pub fps_cap: u32,
    pub quality_tier: u32,
    pub thermal: i32,
    pub modules_enabled: u32,
    pub errors: u64,
    pub budget_ms: f64,
    pub jitter_ms: f64,
    pub smoothness: u32,
}

pub struct ginger_queue {
    q: Queue,
}

/// The VM is only ever touched while holding `vm`. Frame reports arrive from
/// the game thread, so they land in atomics and are drained by the next tick
/// instead of racing the VM.
pub struct ginger_ctx {
    vm: Mutex<Vm>,
    frame_ms: AtomicU64,
    frame_thermal: AtomicI32,
    frame_count: AtomicU64,
}

fn utf8(ptr: *const c_char, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let bytes = unsafe { slice::from_raw_parts(ptr as *const u8, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

fn cstr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn host_from(ops: *const ginger_host_ops) -> HostOps {
    if ops.is_null() {
        return HostOps::default();
    }
    let o = unsafe { &*ops };
    HostOps {
        user: o.user,
        apply_quality: o.apply_quality,
        log: o.log,
        inject_payload: o.inject_payload,
    }
}

#[no_mangle]
pub extern "C" fn ginger_abi_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn ginger_queue_new() -> *mut ginger_queue {
    Box::into_raw(Box::new(ginger_queue { q: Queue::new() }))
}

#[no_mangle]
pub extern "C" fn ginger_queue_free(p: *mut ginger_queue) {
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)) };
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_run_script(
    p: *mut ginger_queue,
    name: *const c_char,
    src: *const c_char,
    len: usize,
) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::RunScript {
            name: cstr(name),
            source: utf8(src, len),
        });
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_set_module(p: *mut ginger_queue, id: *const c_char, enabled: i32) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::SetModule {
            id: cstr(id),
            enabled: enabled != 0,
        });
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_load_module(
    p: *mut ginger_queue,
    manifest: *const c_char,
    src: *const c_char,
    len: usize,
) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::LoadModule {
            manifest: cstr(manifest),
            source: utf8(src, len),
        });
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_unload_module(p: *mut ginger_queue, id: *const c_char) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::UnloadModule { id: cstr(id) });
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_reload(p: *mut ginger_queue) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::Reload);
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_target_fps(p: *mut ginger_queue, fps: u32) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::SetTargetFps(fps));
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_setting(p: *mut ginger_queue, key: *const c_char, value: f64) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::ApplySetting {
            key: cstr(key),
            value,
        });
    }
}

#[no_mangle]
pub extern "C" fn ginger_queue_inject(p: *mut ginger_queue, path: *const c_char) {
    if let Some(q) = unsafe { p.as_ref() } {
        q.q.post(Command::InjectPayload { path: cstr(path) });
    }
}

#[no_mangle]
pub extern "C" fn ginger_create(
    q: *mut ginger_queue,
    ops: *const ginger_host_ops,
) -> *mut ginger_ctx {
    let Some(queue) = (unsafe { q.as_ref() }) else {
        return std::ptr::null_mut();
    };
    let host = host_from(ops);
    match catch_unwind(AssertUnwindSafe(|| Vm::new(queue.q.clone(), host))) {
        Ok(Ok(vm)) => Box::into_raw(Box::new(ginger_ctx {
            vm: Mutex::new(vm),
            frame_ms: AtomicU64::new(0),
            frame_thermal: AtomicI32::new(0),
            frame_count: AtomicU64::new(0),
        })),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn ginger_destroy(p: *mut ginger_ctx) {
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)) };
    }
}

#[no_mangle]
pub extern "C" fn ginger_tick(p: *mut ginger_ctx, dt: f64) -> i32 {
    let Some(ctx) = (unsafe { p.as_mut() }) else {
        return -1;
    };
    let Ok(mut vm) = ctx.vm.lock() else { return -1 };

    let reports = ctx.frame_count.swap(0, Ordering::AcqRel);
    if reports > 0 {
        let frame_ms = f64::from_bits(ctx.frame_ms.load(Ordering::Acquire));
        let thermal = ctx.frame_thermal.load(Ordering::Acquire);
        let _ = catch_unwind(AssertUnwindSafe(|| {
            vm.report_frame(frame_ms, thermal);
            if reports > 1 {
                vm.note_frames(reports - 1);
            }
        }));
    }

    match catch_unwind(AssertUnwindSafe(|| vm.tick(dt))) {
        Ok(n) => n as i32,
        Err(_) => -1,
    }
}

#[no_mangle]
pub extern "C" fn ginger_report_frame(p: *mut ginger_ctx, frame_ms: f64, thermal: i32) {
    if let Some(ctx) = unsafe { p.as_ref() } {
        ctx.frame_ms.store(frame_ms.to_bits(), Ordering::Release);
        ctx.frame_thermal.store(thermal, Ordering::Release);
        ctx.frame_count.fetch_add(1, Ordering::AcqRel);
    }
}

#[no_mangle]
pub extern "C" fn ginger_set_thermal(p: *mut ginger_ctx, thermal: i32) {
    let Some(ctx) = (unsafe { p.as_mut() }) else {
        return;
    };
    if let Ok(mut vm) = ctx.vm.lock() {
        let _ = catch_unwind(AssertUnwindSafe(|| vm.set_thermal(thermal)));
    }
}

#[no_mangle]
pub extern "C" fn ginger_get_stats(p: *const ginger_ctx) -> ginger_stats {
    let Some(ctx) = (unsafe { p.as_ref() }) else {
        return ginger_stats::default();
    };
    let Ok(vm) = ctx.vm.lock() else {
        return ginger_stats::default();
    };
    match catch_unwind(AssertUnwindSafe(|| vm.stats())) {
        Ok(s) => ginger_stats {
            tasks: s.tasks,
            ticks: s.ticks,
            frames: s.frames,
            frame_ms: s.frame_ms,
            p95_ms: s.p95_ms,
            fps: s.fps,
            resolution_scale: s.resolution_scale,
            fps_cap: s.fps_cap,
            quality_tier: s.quality_tier,
            thermal: s.thermal,
            modules_enabled: s.modules_enabled,
            errors: s.errors,
            budget_ms: s.budget_ms,
            jitter_ms: s.jitter_ms,
            smoothness: s.smoothness,
        },
        Err(_) => ginger_stats::default(),
    }
}

fn copy_out(s: &str, buf: *mut c_char, len: usize) -> usize {
    let bytes = s.as_bytes();
    if !buf.is_null() && len > 0 {
        let n = bytes.len().min(len - 1);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr() as *const c_char, buf, n);
            *buf.add(n) = 0;
        }
    }
    bytes.len()
}

#[no_mangle]
pub extern "C" fn ginger_copy_log(p: *const ginger_ctx, buf: *mut c_char, len: usize) -> usize {
    let Some(ctx) = (unsafe { p.as_ref() }) else {
        return 0;
    };
    let Ok(vm) = ctx.vm.lock() else { return 0 };
    copy_out(&vm.log_snapshot(), buf, len)
}

#[no_mangle]
pub extern "C" fn ginger_copy_modules(p: *const ginger_ctx, buf: *mut c_char, len: usize) -> usize {
    let Some(ctx) = (unsafe { p.as_ref() }) else {
        return 0;
    };
    let Ok(vm) = ctx.vm.lock() else { return 0 };
    copy_out(&vm.modules_json(), buf, len)
}

#[no_mangle]
pub extern "C" fn ginger_copy_frames(p: *const ginger_ctx, buf: *mut f32, len: usize) -> usize {
    let Some(ctx) = (unsafe { p.as_ref() }) else {
        return 0;
    };
    let Ok(vm) = ctx.vm.lock() else { return 0 };
    let frames = vm.frames_snapshot();
    let n = frames.len().min(len);
    if !buf.is_null() && n > 0 {
        unsafe { std::ptr::copy_nonoverlapping(frames.as_ptr(), buf, n) };
    }
    n
}

#[no_mangle]
pub extern "C" fn ginger_uptime(p: *const ginger_ctx) -> f64 {
    let Some(ctx) = (unsafe { p.as_ref() }) else {
        return 0.0;
    };
    let Ok(vm) = ctx.vm.lock() else { return 0.0 };
    vm.uptime()
}
