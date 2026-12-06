use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::lock;
use crate::process::Process;
use crate::{Mixer, PlatformError, Result, Session, Visit};

/// A Volume Mixer that behaves like Windows: each program remembers the volume it last had and a new session of it
/// starts there (`test_original_volume_logic`'s fake mixer). Sessions are listed in the order they started.
#[derive(Clone)]
pub struct FakeMixer {
    state: Arc<Mutex<State>>,
}

/// A volume set through the mixer, with the restore file's text at that moment (`None`: no file).
#[derive(Clone, Debug, PartialEq)]
pub struct SetSeen {
    pub pid: u32,
    pub exe: String,
    pub level: f64,
    pub file: Option<String>,
}

struct Sess {
    id: u64,
    pid: u32,
    device: String,
    volume: f64,
    peak: f64,
}

struct State {
    own_pid: u32,
    procs: Vec<Process>,
    outputs: Vec<(String, String)>,
    sessions: Vec<Sess>,
    remembered: HashMap<String, f64>,
    next: u64,
    watched: Option<PathBuf>,
    sets: Vec<SetSeen>,
}

impl State {
    fn exe(&self, pid: u32) -> String {
        self.procs
            .iter()
            .rev()
            .find(|p| p.pid == pid)
            .map(|p| p.exe.to_lowercase())
            .unwrap_or_default()
    }

    fn put(&mut self, id: u64, v: f64) -> Option<()> {
        let s = self.sessions.iter_mut().find(|s| s.id == id)?;
        s.volume = v;
        let pid = s.pid;
        let exe = self.exe(pid);
        self.remembered.insert(exe, v);
        Some(())
    }
}

const SPEAKERS: &str = "{speakers}";

impl FakeMixer {
    /// `own_pid` runs `own_exe`, with no audio session yet; one output device, "Speakers".
    pub fn new(own_pid: u32, own_exe: &str) -> Self {
        FakeMixer {
            state: Arc::new(Mutex::new(State {
                own_pid,
                procs: vec![Process {
                    pid: own_pid,
                    parent: 0,
                    exe: own_exe.into(),
                }],
                outputs: vec![(SPEAKERS.into(), "Speakers".into())],
                sessions: Vec::new(),
                remembered: HashMap::new(),
                next: 0,
                watched: None,
                sets: Vec::new(),
            })),
        }
    }

    pub fn add_output(&self, id: &str, name: &str) {
        lock(&self.state).outputs.push((id.into(), name.into()));
    }

    /// A running process with no audio session.
    pub fn process(&self, pid: u32, parent: u32, exe: &str) {
        lock(&self.state).procs.push(Process {
            pid,
            parent,
            exe: exe.into(),
        });
    }

    /// A session of `pid` on the speakers, at the volume its program last had (100 % the first time).
    pub fn start(&self, pid: u32, exe: &str) {
        self.start_on(pid, exe, SPEAKERS);
    }

    /// As [`FakeMixer::start`], on the output whose endpoint id is `device`.
    pub fn start_on(&self, pid: u32, exe: &str, device: &str) {
        let mut s = lock(&self.state);
        if s.exe(pid) != exe.to_lowercase() {
            s.procs.push(Process {
                pid,
                parent: 0,
                exe: exe.into(),
            });
        }
        let volume = s
            .remembered
            .get(&exe.to_lowercase())
            .copied()
            .unwrap_or(1.0);
        let id = s.next;
        s.next += 1;
        s.sessions.push(Sess {
            id,
            pid,
            device: device.into(),
            volume,
            peak: 0.0,
        });
    }

    /// The process ends: its program remembers the volume its session had.
    pub fn stop(&self, pid: u32) {
        let mut s = lock(&self.state);
        let exe = s.exe(pid);
        if let Some(last) = s.sessions.iter().rev().find(|x| x.pid == pid) {
            let v = last.volume;
            s.remembered.insert(exe, v);
        }
        s.sessions.retain(|x| x.pid != pid);
        s.procs.retain(|p| p.pid != pid);
    }

    /// The user moves the slider of every session of `pid`.
    pub fn set(&self, pid: u32, v: f64) {
        let mut s = lock(&self.state);
        let ids: Vec<u64> = s
            .sessions
            .iter()
            .filter(|x| x.pid == pid)
            .map(|x| x.id)
            .collect();
        for id in ids {
            s.put(id, v);
        }
    }

    /// The user moves the slider of the `index`-th session listed.
    pub fn set_session(&self, index: usize, v: f64) {
        let mut s = lock(&self.state);
        let id = s.sessions[index].id;
        s.put(id, v);
    }

    pub fn set_peak(&self, pid: u32, peak: f64) {
        for s in lock(&self.state)
            .sessions
            .iter_mut()
            .filter(|s| s.pid == pid)
        {
            s.peak = peak;
        }
    }

    /// The volume of a pid's first session.
    pub fn volume(&self, pid: u32) -> Option<f64> {
        lock(&self.state)
            .sessions
            .iter()
            .find(|s| s.pid == pid)
            .map(|s| s.volume)
    }

    pub fn volumes_of(&self, pid: u32) -> Vec<f64> {
        lock(&self.state)
            .sessions
            .iter()
            .filter(|s| s.pid == pid)
            .map(|s| s.volume)
            .collect()
    }

    /// (pid, volume) of every session, in the order they started.
    pub fn volumes(&self) -> Vec<(u32, f64)> {
        lock(&self.state)
            .sessions
            .iter()
            .map(|s| (s.pid, s.volume))
            .collect()
    }

    /// From now on each volume set through the mixer records this file's text at that moment.
    pub fn watch(&self, path: &Path) {
        lock(&self.state).watched = Some(path.to_path_buf());
    }

    pub fn sets(&self) -> Vec<SetSeen> {
        lock(&self.state).sets.clone()
    }
}

struct FakeSession {
    state: Arc<Mutex<State>>,
    id: u64,
}

fn gone() -> PlatformError {
    PlatformError::Failed("the session closed".into())
}

impl Session for FakeSession {
    fn volume(&mut self) -> Result<f64> {
        lock(&self.state)
            .sessions
            .iter()
            .find(|s| s.id == self.id)
            .map(|s| s.volume)
            .ok_or_else(gone)
    }

    fn set_volume(&mut self, level: f64) -> Result<()> {
        let mut s = lock(&self.state);
        s.put(self.id, level).ok_or_else(gone)?;
        if let Some(path) = s.watched.clone() {
            let pid = s
                .sessions
                .iter()
                .find(|x| x.id == self.id)
                .map_or(0, |x| x.pid);
            let exe = s.exe(pid);
            s.sets.push(SetSeen {
                pid,
                exe,
                level,
                file: std::fs::read_to_string(path).ok(),
            });
        }
        Ok(())
    }
}

impl Mixer for FakeMixer {
    fn own_pid(&self) -> u32 {
        lock(&self.state).own_pid
    }

    fn processes(&self) -> Vec<Process> {
        lock(&self.state).procs.clone()
    }

    fn outputs(&self) -> Result<Vec<(String, String)>> {
        Ok(lock(&self.state).outputs.clone())
    }

    fn sessions(&self, device: Option<&str>, visit: Visit) -> Result<()> {
        // listed first and visited unlocked: a visit sets volumes through this same state
        let listed: Vec<(u64, u32)> = lock(&self.state)
            .sessions
            .iter()
            .filter(|s| s.pid != 0 && device.is_none_or(|d| s.device == d))
            .map(|s| (s.id, s.pid))
            .collect();
        for (id, pid) in listed {
            let mut s = FakeSession {
                state: self.state.clone(),
                id,
            };
            visit(pid, &mut s);
        }
        Ok(())
    }

    fn peaks(&self) -> Result<BTreeMap<u32, f64>> {
        let mut out = BTreeMap::new();
        for s in lock(&self.state).sessions.iter().filter(|s| s.pid != 0) {
            let p = out.entry(s.pid).or_insert(s.peak);
            *p = f64::max(*p, s.peak);
        }
        Ok(out)
    }
}
