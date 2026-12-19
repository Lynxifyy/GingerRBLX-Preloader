//! Cooperative task scheduler built on Luau coroutines.
//!
//! Tasks are Luau threads. `task.wait(n)` yields `n` seconds; the scheduler
//! stores the due time and resumes when `now >= due`. The pop/resume/requeue
//! split exists so the scheduler never holds a borrow while Luau runs (a script
//! may call `task.spawn` from inside a resumed task).
//!
//! Tasks live in a binary min-heap ordered by `(due, seq)`, so `pop_due` is
//! O(log n) instead of the O(n) scan a flat vector needs. `seq` keeps ties in
//! spawn order, which makes ticks deterministic.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use mlua::{Function, Lua, RegistryKey};

pub struct Task {
    pub key: RegistryKey,
    pub due: f64,
    pub tag: Option<String>,
    pub name: String,
    pub id: u64,
}

/// Heap entry. `Ord` is reversed so `BinaryHeap` (a max-heap) yields the
/// earliest due time first.
struct HeapTask {
    due: f64,
    seq: u64,
    task: Task,
}

impl PartialEq for HeapTask {
    fn eq(&self, other: &Self) -> bool {
        self.due == other.due && self.seq == other.seq
    }
}

impl Eq for HeapTask {}

impl PartialOrd for HeapTask {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapTask {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .due
            .partial_cmp(&self.due)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

pub struct Scheduler {
    now: f64,
    tasks: BinaryHeap<HeapTask>,
    next_id: u64,
    next_seq: u64,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            now: 0.0,
            tasks: BinaryHeap::new(),
            next_id: 1,
            next_seq: 0,
        }
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    pub fn advance(&mut self, dt: f64) {
        if dt.is_finite() && dt > 0.0 {
            self.now += dt;
        }
    }

    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    fn push(&mut self, task: Task) {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.tasks.push(HeapTask {
            due: task.due,
            seq,
            task,
        });
    }

    /// Create a Luau thread for `f` and schedule its first resume.
    pub fn spawn(
        &mut self,
        lua: &Lua,
        f: Function,
        delay: f64,
        tag: Option<String>,
        name: String,
    ) -> mlua::Result<u64> {
        let thread = lua.create_thread(f)?;
        let key = lua.create_registry_value(thread)?;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let delay = if delay.is_finite() {
            delay.max(0.0)
        } else {
            0.0
        };
        self.push(Task {
            key,
            due: self.now + delay,
            tag,
            name,
            id,
        });
        Ok(id)
    }

    /// Remove one task whose due time has passed. Returns `None` when none are due.
    pub fn pop_due(&mut self) -> Option<Task> {
        let now = self.now;
        match self.tasks.peek() {
            Some(top) if top.due <= now => self.tasks.pop().map(|h| h.task),
            _ => None,
        }
    }

    pub fn requeue(&mut self, mut task: Task, wait_seconds: f64) {
        let wait = if wait_seconds.is_finite() {
            wait_seconds.max(0.0)
        } else {
            0.0
        };
        task.due = self.now + wait;
        self.push(task);
    }

    /// Remove and return every task belonging to a module tag.
    pub fn take_tag(&mut self, tag: &str) -> Vec<Task> {
        let mut taken = Vec::new();
        let mut keep = BinaryHeap::with_capacity(self.tasks.len());
        for h in std::mem::take(&mut self.tasks) {
            if h.task.tag.as_deref() == Some(tag) {
                taken.push(h.task);
            } else {
                keep.push(h);
            }
        }
        self.tasks = keep;
        taken
    }

    /// Remove every task (used on reload).
    pub fn take_all(&mut self) -> Vec<Task> {
        std::mem::take(&mut self.tasks)
            .into_iter()
            .map(|h| h.task)
            .collect()
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tasks
            .iter()
            .any(|h| h.task.tag.as_deref() == Some(tag))
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn func(lua: &Lua) -> Function {
        lua.load("return 1").into_function().unwrap()
    }

    #[test]
    fn spawn_schedules_at_delay() {
        let lua = Lua::new();
        let mut s = Scheduler::new();
        let f = func(&lua);
        s.spawn(&lua, f, 0.5, None, "t".into()).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s.pop_due().is_none(), "not due yet");
        s.advance(0.6);
        assert!(s.pop_due().is_some());
        assert!(s.is_empty());
    }

    #[test]
    fn tag_removal_is_scoped() {
        let lua = Lua::new();
        let mut s = Scheduler::new();
        let f = func(&lua);
        s.spawn(&lua, f.clone(), 0.0, Some("a".into()), "a".into())
            .unwrap();
        s.spawn(&lua, f, 0.0, Some("b".into()), "b".into()).unwrap();
        let removed = s.take_tag("a");
        assert_eq!(removed.len(), 1);
        assert!(s.has_tag("b"));
        assert!(!s.has_tag("a"));
    }

    #[test]
    fn pops_in_due_order() {
        let lua = Lua::new();
        let mut s = Scheduler::new();
        let f = func(&lua);
        s.spawn(&lua, f.clone(), 0.30, None, "c".into()).unwrap();
        s.spawn(&lua, f.clone(), 0.10, None, "a".into()).unwrap();
        s.spawn(&lua, f.clone(), 0.20, None, "b".into()).unwrap();
        s.advance(1.0);
        let order: Vec<String> = std::iter::from_fn(|| s.pop_due()).map(|t| t.name).collect();
        assert_eq!(order, vec!["a", "b", "c"]);
    }

    #[test]
    fn ties_are_fifo() {
        let lua = Lua::new();
        let mut s = Scheduler::new();
        let f = func(&lua);
        s.spawn(&lua, f.clone(), 0.0, None, "first".into()).unwrap();
        s.spawn(&lua, f.clone(), 0.0, None, "second".into())
            .unwrap();
        s.spawn(&lua, f, 0.0, None, "third".into()).unwrap();
        let order: Vec<String> = std::iter::from_fn(|| s.pop_due()).map(|t| t.name).collect();
        assert_eq!(order, vec!["first", "second", "third"]);
    }

    #[test]
    fn requeue_moves_to_the_back_of_the_heap() {
        let lua = Lua::new();
        let mut s = Scheduler::new();
        let f = func(&lua);
        s.spawn(&lua, f.clone(), 0.0, None, "a".into()).unwrap();
        s.spawn(&lua, f, 0.0, None, "b".into()).unwrap();
        let first = s.pop_due().unwrap();
        assert_eq!(first.name, "a");
        s.requeue(first, 0.0);
        let second = s.pop_due().unwrap();
        assert_eq!(second.name, "b");
        let third = s.pop_due().unwrap();
        assert_eq!(third.name, "a");
    }
}
