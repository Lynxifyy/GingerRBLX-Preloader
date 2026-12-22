# GingerRBLX-Preloader

The Rust half of [GingerClient](https://github.com/Lynxifyy/GingerClient): a Luau
module runtime, a cooperative scheduler, and a frame-time governor built for
low-end Android devices.

This crate runs **Ginger's own** Luau modules in **Ginger's own** VM. It does not
inject code into Roblox, does not touch Roblox's Luau state, and does not bypass
anti-cheat. Roblox runs in its own process; this runtime decides *how much work
Ginger itself does* and *which quality knobs to request*.

```
Ginger UI (Compose)
        │  commands (MPSC queue, lock-free producer side)
        ▼
┌──────────────────────────── ginger_preloader (this crate) ────────────────────────────┐
│  Vm                                                                                   │
│   ├─ Luau state + sandboxed module environments                                       │
│   ├─ Scheduler (binary min-heap, coroutine tasks, per-module tags)                    │
│   ├─ Governor (p95 frame time, thermal caps, resolution scale, FPS cap, tier)         │
│   ├─ Bytecode cache (compile once per source hash, load bytecode afterwards)          │
│   └─ Instruction budget (Luau interrupt aborts runaway modules mid-execution)         │
└───────────────────────────────────────┬───────────────────────────────────────────────┘
                                        │  C ABI (include/ginger_preloader.h)
                                        ▼
                         ginger_core (C++/JNI) ──► Android app
```

## What is real here

- **A real Luau VM.** `mlua` with the `luau` feature, compiled from Luau source.
  Modules are compiled to Luau bytecode, not interpreted as text on every run.
- **A real scheduler.** Tasks are Luau coroutines. Due tasks are popped from a
  binary min-heap in O(log n); ties are FIFO, so ticks are deterministic.
- **A real frame budget.** Each tick arms a deadline. Luau calls a native
  interrupt on function calls and loop back-edges; when the deadline passes the
  interrupt returns an error and the runaway module is stopped. This is
  preemption, not a cooperative "please yield" convention.
- **A real controller.** The governor consumes measured frame times, drives the
  95th percentile toward the deadline implied by the target FPS, applies
  hysteresis, and caps scale/tier under Android thermal status. Unlocked FPS
  paces against a 360 Hz burst deadline so the adapter stays aggressive on
  high-refresh panels, and frame-time jitter feeds a 0-100 smoothness score
  (`ginger.stats().smoothness`) plus a `has_headroom()` signal the UI can use
  to display "we can push harder" headroom.
- **A real module system.** Manifests are validated; each module gets its own
  environment; disabling a module removes exactly its tasks and callbacks.
- **A real C ABI.** Stable `extern "C"` surface, `(ptr, len)` UTF-8 strings,
  panic containment at every entry point.

## What it is not

- Not an executor. There is no `loadstring` bridge into Roblox.
- Not an injector. `libroblox.so` is never loaded or patched by this crate.
- Not a magic FPS button. It removes Ginger-side overhead and asks the host to
  lower render cost; the game's own frame time is still the game's.

Those boundaries are deliberate. A performance companion that patches the game
is a cheat client, and this project is not one.

## Build

```bash
# Host tests
cargo test

# Benchmark (x86_64 host; phone numbers differ)
cargo run --release --example bench

# Android shared library (needs the NDK and cargo-ndk)
cargo ndk -t arm64-v8a -t armeabi-v7a -o ../jniLibs build --release
```

Requirements: Rust 1.88+, a C/C++ toolchain (Luau is built by `cc`), and CMake
on some platforms. The crate produces `staticlib`, `cdylib`, and `rlib`.

## The Luau surface

Each module runs with a sandboxed environment containing only what it needs:

| API | Purpose |
|---|---|
| `task.spawn(fn)`, `task.wait(s)`, `task.defer(fn)` | coroutine tasks driven by `Vm::tick` |
| `ginger.log(level, msg)` | module log line (bounded ring buffer) |
| `ginger.perf.set(key, value)` | request a performance knob |
| `ginger.perf.get(key)` | read the current knob |
| `ginger.stats()` | tasks, ticks, frame_ms, p95_ms, fps, scale, cap, tier, thermal, errors, compiles, budget_ms |
| `ginger.on_tick(fn)` | run `fn(dt)` once per tick |

Knobs understood by the VM: `target_fps`/`fps_cap`, `render_scale`,
`quality_tier`, `budget_ms`, `thermal_guard`, `shaders`, `bloom`, `ssao`,
`sharpen`, `fxaa`, `unlock_fps`. Unknown keys are forwarded to the host's
`apply_quality` callback, so the app can add its own knobs without changing the
preloader.

### Module format

`assets/modules/fps_booster.json`:

```json
{
  "id": "fps_booster",
  "name": "FPS Booster",
  "author": "Ginger",
  "version": "1.2.0",
  "category": "Performance",
  "description": "Holds the frame cap and keeps the governor honest.",
  "builtin": true,
  "default_enabled": true
}
```

`assets/modules/fps_booster.luau`:

```lua
local target = 120
ginger.perf.set("fps_cap", target)
ginger.perf.set("unlock_fps", 1)

task.spawn(function()
    while true do
        task.wait(0.5)
        local s = ginger.stats()
        if s.p95_ms > 1000 / target then
            ginger.perf.set("render_scale", math.max(0.6, s.resolution_scale - 0.05))
        end
    end
end)
```

The integration test in `tests/assets_modules.rs` loads every bundled module,
ticks the VM for three seconds of simulated time, and fails on any module error.

## Performance engineering

Measured on an x86_64 container (Rust release, LTO, `opt-level=3`):

| Live tasks | Cost per `Vm::tick` |
|---:|---:|
| 0 | 0.11 µs |
| 64 | 29.7 µs |
| 256 | 118.8 µs |

That is roughly 0.46 µs per resumed coroutine. At 60 Hz, 256 live tasks cost
about 7 ms of CPU per second — about 0.7% of one core. The idle tick is the
number that matters most: the preloader adds ~0.1 µs to a frame when no module
has work due.

Why it stays flat:

- **Min-heap scheduler.** `pop_due` is O(log n). The old flat-vector scan was
  O(n) per task popped, which is O(n²) when many tasks are due.
- **Bytecode cache.** A module is compiled once and loaded as Luau bytecode.
  The source hash invalidates the cache when the module changes.
- **No per-frame allocation in the governor.** Percentiles use a reused scratch
  vector and `select_nth_unstable` (O(n) selection, no full sort).
- **Bounded command queue.** UI producers never block; the tick drains a bounded
  queue, so a spammed button cannot grow memory without limit.
- **Preemptive budget.** A module that ignores `task.wait` is aborted at the
  deadline instead of stalling the frame.

## C ABI

See `include/ginger_preloader.h`. Two handles:

- `ginger_queue` — thread-safe command channel (`ginger_queue_run_script`,
  `ginger_queue_load_module`, `ginger_queue_setting`, ...).
- `ginger_ctx` — the VM; owned by the tick thread (`ginger_tick`,
  `ginger_report_frame`, `ginger_get_stats`, `ginger_copy_frames`, ...).

Frame reports arrive from the game thread and land in atomics; the next tick
drains them, so the VM is never touched from two threads at once. Every entry
point contains panics; a bad module cannot unwind across the FFI boundary.

## Design notes

See `docs/ARCHITECTURE.md` for the threading model, tick order, budget
arithmetic, cache eviction, and governor math.

## Tests

```bash
cargo test          # 38 unit tests + 2 integration tests
```

Covered: manifest validation, queue backpressure, scheduler ordering and FIFO
ties, bytecode cache hits and invalidation, instruction-budget preemption of
both tasks and module loads, governor hysteresis, thermal caps, manual quality
locks, and every bundled module.

## Relationship to GingerClient

This repository is the standalone home of
`GingerClient/native/ginger_preloader`. The source is mirrored; the Android app
builds it with `build_preloader.sh` into `app/src/main/jniLibs`. The C++ half
(`ginger_core`) resolves `libginger_preloader.so` with `dlopen`, so a missing
Rust library degrades to "engine unavailable" instead of breaking the build.

## License

MIT. See `LICENSE`.
