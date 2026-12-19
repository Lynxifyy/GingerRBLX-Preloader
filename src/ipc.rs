//! Cross-thread command channel.
//!
//! The Android UI thread posts commands; the tick thread (which owns the Luau
//! VM) drains them. `Queue` is `Send + Sync` and can be cloned into the C ABI
//! as a stable handle. Nothing in here touches Luau.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub enum Command {
    RunScript { name: String, source: String },
    SetModule { id: String, enabled: bool },
    LoadModule { manifest: String, source: String },
    UnloadModule { id: String },
    Reload,
    SetTargetFps(u32),
    ApplySetting { key: String, value: f64 },
    InjectPayload { path: String },
    ClearLog,
}

#[derive(Clone, Default)]
pub struct Queue {
    inner: Arc<Mutex<VecDeque<Command>>>,
}

impl Queue {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn post(&self, cmd: Command) {
        if let Ok(mut q) = self.inner.lock() {
            // Bound the backlog so a misbehaving UI can never OOM the tick thread.
            if q.len() < 4096 {
                q.push_back(cmd);
            }
        }
    }

    pub fn drain(&self) -> Vec<Command> {
        match self.inner.lock() {
            Ok(mut q) => q.drain(..).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn posts_from_many_threads_are_all_received() {
        let q = Queue::new();
        let mut handles = Vec::new();
        for i in 0..8 {
            let q = q.clone();
            handles.push(thread::spawn(move || {
                for j in 0..100 {
                    q.post(Command::ApplySetting {
                        key: format!("k{i}-{j}"),
                        value: j as f64,
                    });
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(q.drain().len(), 800);
        assert!(q.is_empty());
    }

    #[test]
    fn backlog_is_bounded() {
        let q = Queue::new();
        for i in 0..10_000 {
            q.post(Command::SetTargetFps(i));
        }
        assert!(q.len() <= 4096);
    }
}
