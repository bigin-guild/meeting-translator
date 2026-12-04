use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::{find, lock};
use crate::{AppVolume, Result};

/// Audio sessions (pid, exe, device, mixer volume, peak) and the original volume kept per program.
#[derive(Clone)]
pub struct FakeVolume {
    state: Arc<Mutex<State>>,
}

struct State {
    own_pid: u32,
    devices: Vec<String>,
    sessions: Vec<Session>,
    saved: BTreeMap<String, f64>,
    level: f64,
    backup: Option<BTreeMap<String, f64>>,
}

struct Session {
    pid: u32,
    exe: String,
    device: String,
    volume: f64,
    peak: f64,
}

impl State {
    fn apply(&mut self, level: f64, matched: &BTreeSet<u32>) {
        if level >= 0.999 && self.saved.is_empty() {
            self.level = 1.0;
            return;
        }
        let own_exe = self
            .sessions
            .iter()
            .find(|s| s.pid == self.own_pid)
            .map(|s| s.exe.clone());
        let (mut lowered, mut seen) = (BTreeSet::new(), BTreeSet::new());
        for s in &mut self.sessions {
            if s.pid == self.own_pid {
                continue;
            }
            if level < 0.999 && Some(&s.exe) != own_exe.as_ref() && matched.contains(&s.pid) {
                let original = *self.saved.entry(s.exe.clone()).or_insert(s.volume);
                s.volume = original * level;
                lowered.insert(s.exe.clone());
            } else if let Some(&original) = self.saved.get(&s.exe) {
                s.volume = original;
                seen.insert(s.exe.clone());
            }
        }
        self.level = level;
        for exe in seen.difference(&lowered) {
            self.saved.remove(exe);
        }
    }

    fn restore(&mut self) {
        if !self.saved.is_empty() {
            self.apply(1.0, &BTreeSet::new());
        }
        self.level = 1.0;
    }
}

impl FakeVolume {
    /// `own_pid`: this process, never turned down.
    pub fn new(own_pid: u32) -> Self {
        FakeVolume {
            state: Arc::new(Mutex::new(State {
                own_pid,
                devices: Vec::new(),
                sessions: Vec::new(),
                saved: BTreeMap::new(),
                level: 1.0,
                backup: None,
            })),
        }
    }

    /// An output device, in the order devices are listed (a session's device is added with it).
    pub fn add_device(&self, name: &str) {
        let mut s = lock(&self.state);
        if !s.devices.iter().any(|d| d == name) {
            s.devices.push(name.to_string());
        }
    }

    pub fn add_session(&self, pid: u32, exe: &str, device: &str, volume: f64, peak: f64) {
        self.add_device(device);
        lock(&self.state).sessions.push(Session {
            pid,
            exe: exe.to_lowercase(),
            device: device.to_string(),
            volume,
            peak,
        });
    }

    /// The mixer volume of a pid's (first) session.
    pub fn volume_of(&self, pid: u32) -> Option<f64> {
        lock(&self.state)
            .sessions
            .iter()
            .find(|s| s.pid == pid)
            .map(|s| s.volume)
    }

    /// What a previous run that crashed left in its backup: exe -> its original volume.
    pub fn crashed_with(&self, saved: &[(&str, f64)]) {
        lock(&self.state).backup =
            Some(saved.iter().map(|(e, v)| (e.to_lowercase(), *v)).collect());
    }
}

impl AppVolume for FakeVolume {
    fn apply(&mut self, level: f64, matches: &dyn Fn(u32) -> bool) -> Result<()> {
        let pids: Vec<u32> = lock(&self.state).sessions.iter().map(|s| s.pid).collect();
        // Unlocked: `matches` may ask this same fake (app_pids, peaks).
        let matched = if level < 0.999 {
            pids.into_iter().filter(|&pid| matches(pid)).collect()
        } else {
            BTreeSet::new()
        };
        lock(&self.state).apply(level, &matched);
        Ok(())
    }

    fn restore(&mut self) -> Result<()> {
        lock(&self.state).restore();
        Ok(())
    }

    fn pending(&self) -> bool {
        !lock(&self.state).saved.is_empty()
    }

    fn level(&self) -> f64 {
        lock(&self.state).level
    }

    fn recover(&mut self) -> Result<()> {
        let mut s = lock(&self.state);
        if let Some(backup) = s.backup.take() {
            s.saved.extend(backup);
            s.restore();
        }
        Ok(())
    }

    fn peaks(&self) -> Result<BTreeMap<u32, f64>> {
        let mut out = BTreeMap::new();
        for s in &lock(&self.state).sessions {
            let p = out.entry(s.pid).or_insert(s.peak);
            *p = f64::max(*p, s.peak);
        }
        Ok(out)
    }

    fn app_pids(&self, exe: &str) -> Result<BTreeSet<u32>> {
        let exe = exe.to_lowercase();
        Ok(lock(&self.state)
            .sessions
            .iter()
            .filter(|s| s.exe == exe)
            .map(|s| s.pid)
            .collect())
    }

    fn app_levels(&self, device: &str, exes: &[&str]) -> Result<BTreeMap<String, f64>> {
        let state = lock(&self.state);
        let Some(device) = find(&state.devices, device) else {
            return Ok(BTreeMap::new());
        };
        let exes: BTreeSet<String> = exes.iter().map(|e| e.to_lowercase()).collect();
        let mut out = BTreeMap::new();
        for s in &state.sessions {
            if &s.device == device && exes.contains(&s.exe) {
                let v = out.entry(s.exe.clone()).or_insert(1.0);
                *v = f64::min(*v, s.volume);
            }
        }
        Ok(out)
    }
}
