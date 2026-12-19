# Architecture

## Ownership and threading

There are exactly two threads that matter:

1. **UI thread.** Owns a `ginger_queue`. It posts commands (`RunScript`,
   `LoadModule`, `SetModule`, `ApplySetting`, ...) and never touches the VM.
2. **Tick thread.** Owns the `Vm`. It drains the queue at the top of every
   `tick`, runs due tasks and callbacks, steps the governor, and publishes
   stats.

The game thread is a third producer, but it never runs script code: it calls
`ginger_report_frame`, which stores the sample in three atomics
(`frame_ms`, `frame_thermal`, `frame_count`). The next tick swaps the count to
zero, reads the last sample, and feeds it to the governor. This keeps the VM
single-threaded without making the game thread wait on a lock.

```
UI thread ──post──► Queue (Mutex<VecDeque>, bounded) ──drain──► Vm (tick thread)
Game thread ──store──► atomics ──swap──► Vm (tick thread)
```

## Tick sequence

`Vm::tick(dt)` runs in a fixed order:

1. Advance the scheduler clock by `dt`.
2. Drain the command queue. Commands may load/disable modules, which can add or
   remove tasks.
3. Arm the frame budget and resume every due task, up to the wall-clock budget.
4. Run `ginger.on_tick(dt)` callbacks under the same budget.
5. Apply knobs queued by modules or JNI (`ginger.perf.set`), then step the
   governor once.
6. Publish `render_scale`, `fps_cap`, and `quality_tier` to the host.

Applying knobs before stepping means a module that lowers the cap this tick is
visible to the controller this tick, not next tick.

## Scheduler

Tasks are Luau coroutine threads stored in a `BinaryHeap` keyed by `(due, seq)`.
The ordering is reversed so the max-heap yields the earliest deadline. `seq` is
monotonic, so equal deadlines run in spawn order; this is what makes ticks
deterministic in tests.

`pop_due` is O(log n). The older flat-vector implementation scanned for the
first due task, which is O(n) per pop and O(n²) when a burst of tasks is due.

`take_tag(tag)` rebuilds the heap without the module's tasks. `take_all()` is
used by reload. Registry keys are removed exactly once: when a task finishes,
when it errors, or when its module is removed.

## Execution budget

A tick that starts 10,000 coroutines is a tick that misses its frame. The budget
makes that impossible:

- `arm_budget(ms)` stores `now + ms` in an `AtomicU64` (nanoseconds since the
  VM's epoch).
- Luau calls the interrupt on function calls and loop back-edges.
- The interrupt compares `now` with the deadline and returns
  `Error::RuntimeError("ginger: execution budget exceeded")` when it is past.
- The error propagates through `resume`/`exec`; the task is removed and counted.

`budget_ms` is 6 ms by default, configurable from 0.5 to 16 ms. Module loads use
a separate 100 ms budget because top-level code legitimately does more work
than a per-frame task.

This is preemption, not cooperation: a module containing `while true do end`
cannot hang the tick. The tests assert that both a runaway task and a runaway
load return within a bounded time.

## Bytecode cache

`compile_cached(key, source)` hashes the source with FNV-1a and checks the
cache. A hit loads the bytecode directly; a miss compiles with Luau optimization
level 2 and debug level 1. The cache is keyed by module id (or
`__adhoc:<name>` for the Studio console) and bounded at 256 entries with FIFO
eviction, so a user who loads hundreds of ad-hoc scripts cannot grow it without
limit.

Compilation is the expensive part of module load; loading bytecode skips the
parser and optimizer entirely.

## Governor

Inputs per frame: frame time (ms) and Android thermal status (0..6).
Outputs per step: resolution scale, FPS cap, quality tier.

The controller:

1. Keeps a 90-sample window and an EWMA.
2. Computes p95 with `select_nth_unstable` into a reused scratch vector.
3. Drops the scale when p95 exceeds `deadline * 1.05` for two consecutive
   steps, by a factor that never collapses in one frame.
4. Raises the scale by 0.02 after 30 consecutive steps below
   `deadline * 0.80`.
5. Caps the effective scale by thermal status (85% at status 2, 70% at 3, 55%
   at 4+).
6. Maps the effective scale to a quality tier 0..3, then subtracts a thermal
   penalty.

Hysteresis is deliberate: a controller that reacts to every frame oscillates,
and oscillation is more visible than a slightly lower resolution.

## Error model

- A module error is logged to the bounded ring buffer, counted in `errors`, and
  the failing task is removed. Other modules keep running.
- A syntax error is reported at load time and counted; the module is not
  registered as running.
- Every C ABI entry point wraps its work in `catch_unwind`. A Rust panic becomes
  a null/zero return, never an unwind across the FFI boundary.

## Memory bounds

| Structure | Bound |
|---|---|
| Log ring | 2,048 lines |
| Command queue | bounded; producers drop oldest under backlog |
| Frame history | 180 samples |
| Governor window | 90 samples |
| Bytecode cache | 256 entries |

## Testing strategy

Unit tests live next to the code. Integration tests in
`tests/assets_modules.rs` load every shipped module through the real VM, tick
180 frames, and require zero errors. The benchmark in `examples/bench.rs` is a
regression guard for scheduler throughput, not a marketing number.

## Failure modes worth knowing

- **A module that allocates unboundedly.** The budget stops CPU time, not
  memory. Lua's GC will eventually reclaim garbage, but a module that retains a
  table forever will grow the heap. Module authors are trusted; the UI shows the
  module list and errors.
- **A device with a 30 Hz display and a 120 FPS target.** The governor will sit
  at the minimum scale because the deadline is unreachable. That is correct
  behavior: it stops pretending the device can hit 120.
- **Thermal status 6.** Scale is capped at 55% of max and the tier drops to 0.
  The app is still playable; it is not pretending otherwise.
