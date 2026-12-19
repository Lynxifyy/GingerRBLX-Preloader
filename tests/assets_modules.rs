//! Loads every bundled Luau module through the real VM and ticks it.
//!
//! This is the regression that keeps the shipped modules honest: a typo in an
//! asset fails the build instead of silently erroring on a user's device.

use ginger_preloader::host::HostOps;
use ginger_preloader::ipc::Queue;
use ginger_preloader::Vm;
use std::path::PathBuf;

fn modules_dir() -> PathBuf {
    // The standalone preloader repo vendors the modules next to the crate; in
    // the GingerClient monorepo they live in the Android assets tree.
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/modules");
    if local.is_dir() {
        return local;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/modules")
        .canonicalize()
        .expect("assets/modules must exist")
}

#[test]
fn every_bundled_module_loads_and_ticks_cleanly() {
    let dir = modules_dir();
    let mut vm = Vm::new(Queue::new(), HostOps::default()).expect("vm");

    let mut ids = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .expect("read modules dir")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    entries.sort();

    for manifest_path in &entries {
        let manifest = std::fs::read_to_string(manifest_path).expect("manifest");
        let id = serde_json::from_str::<serde_json::Value>(&manifest)
            .expect("manifest json")
            .get("id")
            .and_then(|v| v.as_str())
            .expect("manifest id")
            .to_string();
        let source = std::fs::read_to_string(manifest_path.with_extension("luau")).expect("source");
        vm.load_module(&manifest, &source)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        vm.enable_module(&id);
        ids.push(id);
    }

    assert!(
        ids.len() >= 8,
        "expected the bundled module set, found {:?}",
        ids
    );

    for _ in 0..180 {
        vm.tick(1.0 / 60.0);
    }

    let stats = vm.stats();
    assert_eq!(stats.errors, 0, "module errors:\n{}", vm.log_snapshot());
    assert_eq!(stats.modules_enabled as usize, ids.len());
    assert!(stats.ticks >= 180);
}

#[test]
fn modules_survive_disable_and_reenable() {
    let dir = modules_dir();
    let mut vm = Vm::new(Queue::new(), HostOps::default()).expect("vm");
    let manifest_path = dir.join("fps_booster.json");
    let manifest = std::fs::read_to_string(&manifest_path).expect("manifest");
    let source = std::fs::read_to_string(manifest_path.with_extension("luau")).expect("source");
    vm.load_module(&manifest, &source).expect("load");
    vm.enable_module("fps_booster");
    for _ in 0..30 {
        vm.tick(1.0 / 60.0);
    }
    vm.disable_module("fps_booster");
    for _ in 0..10 {
        vm.tick(1.0 / 60.0);
    }
    vm.enable_module("fps_booster");
    for _ in 0..10 {
        vm.tick(1.0 / 60.0);
    }
    assert_eq!(vm.stats().errors, 0, "{}", vm.log_snapshot());
}
