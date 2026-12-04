use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::lock;
use crate::{Callback, HotkeyRegistration, Hotkeys, Result};

type Shared = Arc<dyn Fn() + Send + Sync>;

/// Hotkeys pressed and keys held by the test; a pressed hotkey's callback runs on the test's thread.
#[derive(Clone, Default)]
pub struct FakeHotkeys {
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    next: u64,
    live: BTreeMap<u64, BTreeMap<String, Shared>>,
    taken: BTreeSet<String>,
    held: BTreeSet<String>,
}

impl FakeHotkeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Another app holds this hotkey.
    pub fn take(&self, spec: &str) {
        lock(&self.state).taken.insert(spec.to_string());
    }

    pub fn hold(&self, key: &str, down: bool) {
        let mut s = lock(&self.state);
        if down {
            s.held.insert(key.to_string());
        } else {
            s.held.remove(key);
        }
    }

    /// Presses a hotkey; returns whether a callback ran.
    pub fn press(&self, spec: &str) -> bool {
        let callback = lock(&self.state)
            .live
            .values()
            .find_map(|bound| bound.get(spec).cloned());
        // Unlocked: a callback may stop or register hotkeys, as the app's do.
        match callback {
            Some(callback) => {
                callback();
                true
            }
            None => false,
        }
    }
}

impl Hotkeys for FakeHotkeys {
    fn register(&self, bindings: Vec<(String, Callback)>) -> Result<Box<dyn HotkeyRegistration>> {
        let mut s = lock(&self.state);
        let mut bound: BTreeMap<String, Shared> = BTreeMap::new();
        let mut failed = Vec::new();
        let mut refused = Vec::new();
        for (spec, callback) in bindings {
            let busy = s.taken.contains(&spec)
                || bound.contains_key(&spec)
                || s.live.values().any(|b| b.contains_key(&spec));
            if busy {
                failed.push(spec);
                refused.push(callback);
            } else {
                bound.insert(spec, Arc::from(callback));
            }
        }
        s.next += 1;
        let id = s.next;
        s.live.insert(id, bound);
        drop(s);
        // Dropped unlocked: a callback may own a registration of this same fake, whose drop locks.
        drop(refused);
        Ok(Box::new(Registration {
            state: self.state.clone(),
            id,
            failed,
        }))
    }

    fn key_down(&self, name: &str) -> Result<bool> {
        Ok(lock(&self.state).held.contains(name))
    }
}

struct Registration {
    state: Arc<Mutex<State>>,
    id: u64,
    failed: Vec<String>,
}

impl HotkeyRegistration for Registration {
    fn failed(&self) -> &[String] {
        &self.failed
    }

    fn stop(&mut self) {
        let removed = lock(&self.state).live.remove(&self.id);
        drop(removed);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.stop();
    }
}
