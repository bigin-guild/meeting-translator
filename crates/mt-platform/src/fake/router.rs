use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::{find, lock};
use crate::{AppRouter, PlatformError, Result};

/// Running apps, each on a device ("" is the default device), and the router's own record of what it sent.
#[derive(Clone)]
pub struct FakeRouter {
    state: Arc<Mutex<State>>,
}

struct State {
    devices: Vec<String>,
    own_exe: String,
    only: Option<BTreeSet<String>>,
    apps: BTreeMap<String, App>,
    saved: BTreeMap<String, String>,
    target: String,
    backup: Option<BTreeMap<String, String>>,
}

struct App {
    device: String,
    playing: bool,
}

impl State {
    fn allowed(&self, exe: &str) -> bool {
        exe != self.own_exe && self.only.as_ref().is_none_or(|o| o.contains(exe))
    }

    fn put_back(&mut self) -> Vec<String> {
        let mut back = Vec::new();
        for (exe, before) in std::mem::take(&mut self.saved) {
            match self.apps.get_mut(&exe) {
                Some(app) => {
                    app.device = before;
                    back.push(exe);
                }
                None => {
                    self.saved.insert(exe, before);
                }
            }
        }
        back
    }
}

impl FakeRouter {
    /// `devices`: the endpoints that can be routed to; `only`: the exes it may move (`None`: any).
    pub fn new(devices: &[&str], own_exe: &str, only: Option<&[&str]>) -> Self {
        FakeRouter {
            state: Arc::new(Mutex::new(State {
                devices: devices.iter().map(|d| d.to_string()).collect(),
                own_exe: own_exe.to_lowercase(),
                only: only.map(|o| o.iter().map(|e| e.to_lowercase()).collect()),
                apps: BTreeMap::new(),
                saved: BTreeMap::new(),
                target: String::new(),
                backup: None,
            })),
        }
    }

    /// The app runs (again) on `device`, playing sound or not.
    pub fn run_app(&self, exe: &str, device: &str, playing: bool) {
        lock(&self.state).apps.insert(
            exe.to_lowercase(),
            App {
                device: device.to_string(),
                playing,
            },
        );
    }

    pub fn quit_app(&self, exe: &str) {
        lock(&self.state).apps.remove(&exe.to_lowercase());
    }

    /// The device a running app uses now.
    pub fn device_of(&self, exe: &str) -> Option<String> {
        lock(&self.state)
            .apps
            .get(&exe.to_lowercase())
            .map(|a| a.device.clone())
    }

    /// What a previous run that crashed left in its backup: exe -> the device it had before.
    pub fn crashed_with(&self, saved: &[(&str, &str)]) {
        lock(&self.state).backup = Some(
            saved
                .iter()
                .map(|(e, d)| (e.to_lowercase(), d.to_string()))
                .collect(),
        );
    }
}

impl AppRouter for FakeRouter {
    fn supported(&self) -> bool {
        true
    }

    fn route(&mut self, device: &str, also: &[&str]) -> Result<Vec<String>> {
        let mut s = lock(&self.state);
        let target = find(&s.devices, device)
            .cloned()
            .ok_or_else(|| PlatformError::Failed(format!("không thấy thiết bị phát “{device}”")))?;
        if target != s.target {
            let State { apps, saved, .. } = &mut *s;
            for exe in saved.keys() {
                if let Some(app) = apps.get_mut(exe) {
                    app.device = target.clone();
                }
            }
        }
        s.target = target.clone();
        let also: BTreeSet<String> = also.iter().map(|e| e.to_lowercase()).collect();
        let send: Vec<String> = s
            .apps
            .iter()
            .filter(|(exe, app)| {
                (app.playing || also.contains(*exe))
                    && !s.saved.contains_key(*exe)
                    && s.allowed(exe)
            })
            .map(|(exe, _)| exe.clone())
            .collect();
        for exe in &send {
            let app = s.apps.get_mut(exe).expect("listed above");
            let before = std::mem::replace(&mut app.device, target.clone());
            s.saved.insert(exe.clone(), before);
        }
        Ok(send)
    }

    fn restore(&mut self) -> Result<Vec<String>> {
        Ok(lock(&self.state).put_back())
    }

    fn pending(&self) -> bool {
        !lock(&self.state).saved.is_empty()
    }

    fn recover(&mut self) -> Result<()> {
        let mut s = lock(&self.state);
        if let Some(backup) = s.backup.take() {
            s.saved = backup;
            s.put_back();
        }
        Ok(())
    }
}
