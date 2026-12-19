//! Tick-throughput benchmark for the preloader.
//!
//! Run with: `cargo run --release --example bench`
//!
//! It measures the cost of one `Vm::tick` at three task counts. The point is
//! not a headline number (that depends on the device) but to catch scheduler
//! regressions: the min-heap path should stay flat as the task count grows.

use std::time::Instant;

use ginger_preloader::host::HostOps;
use ginger_preloader::ipc::Queue;
use ginger_preloader::Vm;

fn bench(tasks: usize, ticks: u32) -> f64 {
    let mut vm = Vm::new(Queue::new(), HostOps::default()).expect("vm");
    if tasks > 0 {
        let source = format!(
            "for i = 1, {tasks} do task.spawn(function() while true do task.wait(0.016) end end) end"
        );
        vm.run_script("bench", &source).expect("spawn tasks");
    }
    // Warm up so allocator and branch predictors are hot.
    for _ in 0..2_000 {
        vm.tick(1.0 / 60.0);
    }
    let start = Instant::now();
    for _ in 0..ticks {
        vm.tick(1.0 / 60.0);
    }
    let elapsed = start.elapsed().as_secs_f64();
    let per_tick_us = elapsed * 1e6 / ticks as f64;
    let stats = vm.stats();
    println!(
        "{tasks:>4} tasks: {per_tick_us:8.2} us/tick  ({:.0} ticks/s)  tasks_live={} errors={} compiles={}",
        ticks as f64 / elapsed,
        stats.tasks,
        stats.errors,
        stats.compiles
    );
    per_tick_us
}

fn main() {
    println!("ginger_preloader tick benchmark");
    let ticks = 20_000;
    let a = bench(0, ticks);
    let b = bench(64, ticks);
    let c = bench(256, ticks);
    println!(
        "scaling: 0->64 tasks x{:.2}, 64->256 tasks x{:.2}",
        b / a.max(0.001),
        c / b.max(0.001)
    );
}
