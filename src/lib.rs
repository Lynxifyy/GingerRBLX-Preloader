//! GingerClient preloader — the Rust "brain".
//!
//! Owns the Luau VM, the cooperative task scheduler, the module registry, the
//! adaptive performance governor, the cross-thread command queue, and the C ABI
//! that the C++ core and the JNI bridge call into.
//!
//! Layout:
//! * [`vm`]        — VM host: installs `task` + `ginger`, runs modules, ticks
//! * [`scheduler`] — Luau-coroutine task scheduler
//! * [`module`]    — manifests + registry
//! * [`perf`]      — adaptive resolution / quality governor
//! * [`ipc`]       — thread-safe command channel
//! * [`host`]      — C++ callbacks (optional)
//! * [`config`]    — user settings + profiles
//! * [`log`]       — bounded log ring
//! * [`abi`]       — `extern "C"` surface

pub mod abi;
pub mod config;
pub mod host;
pub mod ipc;
pub mod log;
pub mod module;
pub mod perf;
pub mod scheduler;
pub mod vm;

pub use vm::{StatsData, Vm};

/// Human-readable build tag used by the UI's "about" panel.
pub const BUILD_TAG: &str = concat!("ginger-preloader/", env!("CARGO_PKG_VERSION"));
