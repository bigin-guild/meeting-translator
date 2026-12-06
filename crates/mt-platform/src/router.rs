//! Other apps' speaker and mic moved to one device and put back (`approute.AppRouter`), over the machine's per-app
//! device setting.
//!
//! [`Router`] keeps Python's bookkeeping (who is sent, what each had, the restore file); [`RouteOs`] is the
//! machine under it: Windows' undocumented `AudioPolicyConfig` in the real one, a recording fake in the tests, which
//! must never move a real app (constitution IV).

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

use mt_core::pyjson::{self, Json};

use crate::process::Process;
use crate::volume::replace_file;
use crate::{AppRouter, PlatformError, Result};

/// Listen's restore file ("Qua cáp ảo"), in the settings folder, as the Python app names it.
pub const ROUTE_BACKUP: &str = "route_restore.json";
/// Nói's restore file (the meeting apps' mic), in the settings folder, as the Python app names it.
pub const MIC_ROUTE_BACKUP: &str = "mic_route_restore.json";

/// Windows 10 1803: the first build with a device per app.
pub const MIN_BUILD: u32 = 17134;
/// The runtime class behind Settings' "App volume and device preferences".
pub const AUDIO_POLICY_CONFIG: &str = "Windows.Media.Internal.AudioPolicyConfig";
/// Its factory's IID below [`NEW_FACTORY_BUILD`].
pub const IID_FACTORY_OLD: u128 = 0x2a59116d_6c4f_45e0_a74f_707e3fef9258;
/// Its factory's IID from [`NEW_FACTORY_BUILD`] (Windows 11); the methods kept their places.
pub const IID_FACTORY_NEW: u128 = 0xab3d4648_e242_459f_b02f_541c70306324;
pub const NEW_FACTORY_BUILD: u32 = 21390;
/// Vtable slot of `SetPersistedDefaultAudioEndpoint(pid, flow, role, HSTRING id)`: IInspectable's 6, then 19 others.
pub const SET_PERSISTED: usize = 25;
/// Vtable slot of `GetPersistedDefaultAudioEndpoint(pid, flow, role, HSTRING* id)`.
pub const GET_PERSISTED: usize = 26;
pub const E_CONSOLE: i32 = 0;
pub const E_MULTIMEDIA: i32 = 1;
/// The roles a device is set for, in Python's order; it is read for eMultimedia.
pub const SET_ROLES: [i32; 2] = [E_MULTIMEDIA, E_CONSOLE];
/// What the API puts before an endpoint id.
pub const MMDEVAPI_TOKEN: &str = "\\\\?\\SWD#MMDEVAPI#";

/// Which side of an app is routed: its output (speaker) or its input (mic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Render,
    Capture,
}

impl Flow {
    /// The API's `EDataFlow` value.
    pub fn value(self) -> i32 {
        match self {
            Flow::Render => 0,
            Flow::Capture => 1,
        }
    }

    /// The device interface class the API puts after an endpoint id (KSCATEGORY_RENDER / KSCATEGORY_CAPTURE).
    pub fn devinterface(self) -> &'static str {
        match self {
            Flow::Render => "#{e6327cad-dcec-4949-ae8a-991e976a79d2}",
            Flow::Capture => "#{2eef81be-33fa-4800-9670-1cd474972c3f}",
        }
    }
}

/// Whether a Windows build has a device per app (`approute.supported`).
pub fn supported_build(build: u32) -> bool {
    build >= MIN_BUILD
}

/// The factory IID this build answers to.
pub fn factory_iid(build: u32) -> u128 {
    if build >= NEW_FACTORY_BUILD {
        IID_FACTORY_NEW
    } else {
        IID_FACTORY_OLD
    }
}

/// An endpoint id as the API takes it (`approute._full_id`).
pub fn full_id(id: &str, flow: Flow) -> String {
    format!("{MMDEVAPI_TOKEN}{id}{}", flow.devinterface())
}

/// The endpoint id in what the API answers (`approute._short_id`); `""`, the default device, stays `""`.
pub fn short_id(full: &str) -> String {
    let rest = full.strip_prefix(MMDEVAPI_TOKEN).unwrap_or(full);
    rest.split('#').next().unwrap_or_default().to_string()
}

// A repeated key keeps its first place and its last value, as a Python dict.
fn put(entries: &mut Vec<(String, String)>, key: String, value: String) {
    match entries.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 = value,
        None => entries.push((key, value)),
    }
}

/// The id of the device called `name` in `endpoints` (name, id): that exact name, else the first containing it,
/// ignoring case (`approute.endpoint_id`).
pub fn endpoint_id(endpoints: &[(String, String)], name: &str, flow: Flow) -> Result<String> {
    let mut eps = Vec::new();
    for (n, id) in endpoints {
        put(&mut eps, n.clone(), id.clone());
    }
    let wanted = name.to_lowercase();
    eps.iter()
        .find(|(n, _)| n == name)
        .or_else(|| eps.iter().find(|(n, _)| n.to_lowercase().contains(&wanted)))
        .map(|(_, id)| id.clone())
        .ok_or_else(|| {
            let kind = match flow {
                Flow::Render => "phát",
                Flow::Capture => "thu",
            };
            PlatformError::Failed(format!("không thấy thiết bị {kind} “{name}”"))
        })
}

/// The machine under [`Router`]: what it asks and the one thing it changes.
pub trait RouteOs: Send {
    fn supported(&self) -> bool;
    /// This process: never moved.
    fn own_pid(&self) -> u32;
    fn processes(&self) -> Vec<Process>;
    /// The pids with an audio session on any active device of `flow` (pid 0, the system sounds, left out).
    fn session_pids(&self, flow: Flow) -> Result<Vec<u32>>;
    /// (name, endpoint id) of every active device of `flow`.
    fn endpoints(&self, flow: Flow) -> Result<Vec<(String, String)>>;
    /// The endpoint id process `pid`'s program is set to (`""`: the default device).
    fn get_output(&self, pid: u32, flow: Flow) -> Result<String>;
    /// Sets process `pid`'s program to endpoint `device` (`""`: back to the default device).
    fn set_output(&mut self, pid: u32, device: &str, flow: Flow) -> Result<()>;
}

/// `approute.AppRouter`: sends apps to one device, keyed by exe, each change in the restore file before it is made.
pub struct Router<O: RouteOs> {
    os: O,
    backup: Option<PathBuf>,
    flow: Flow,
    only: Option<BTreeSet<String>>,
    own_exe: String,
    // exe -> the endpoint id it had before ("" the default device), in the order sent (Python's dict)
    saved: Vec<(String, String)>,
    // recorded, but every set_output was refused part way: tried again on the next route
    unsent: BTreeSet<String>,
    target: String,
}

// Python's `str()` of a value `json.loads` gave; `None` for the types a device id never is.
fn py_str(v: &Json) -> Option<String> {
    match v {
        Json::Str(s) => Some(s.clone()),
        Json::Int(i) => Some(i.to_string()),
        Json::BigInt(digits) => Some(digits.clone()),
        Json::Bool(true) => Some("True".into()),
        Json::Bool(false) => Some("False".into()),
        Json::Null => Some("None".into()),
        Json::Float(_) | Json::List(_) | Json::Object(_) => None,
    }
}

// `json.dumps`' default `ensure_ascii`: every character past `~` as `\uXXXX` (a pair past U+FFFF).
fn ensure_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        // the controls below space come escaped from `pyjson` already
        if (c as u32) < 0x7f {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

// (target, saved) of a restore file, or `None` for one `recover` cannot read.
fn read_backup(text: &str) -> Option<(String, Vec<(String, String)>)> {
    let Json::Object(top) = pyjson::loads(text).ok()? else {
        return None;
    };
    let mut saved = Vec::new();
    match pyjson::get(&top, "saved") {
        None => {}
        Some(Json::Object(entries)) => {
            for (k, v) in entries {
                put(&mut saved, k.to_lowercase(), py_str(v)?);
            }
        }
        Some(_) => return None,
    }
    let target = pyjson::get(&top, "target")
        .and_then(py_str)
        .unwrap_or_default();
    Some((target, saved))
}

impl<O: RouteOs> Router<O> {
    /// `backup`: the restore file (`None` keeps none); `own_exe`: our program, never moved; `only`: the exes it may
    /// move (`None`: any).
    pub fn new(
        os: O,
        backup: Option<PathBuf>,
        own_exe: &str,
        flow: Flow,
        only: Option<&[&str]>,
    ) -> Self {
        Router {
            os,
            backup,
            flow,
            only: only.map(|o| o.iter().map(|e| e.to_lowercase()).collect()),
            own_exe: own_exe.to_lowercase(),
            saved: Vec::new(),
            unsent: BTreeSet::new(),
            target: String::new(),
        }
    }

    fn check(&self) -> Result<()> {
        if self.os.supported() {
            Ok(())
        } else {
            Err(PlatformError::Unsupported("AppRouter"))
        }
    }

    fn is_saved(&self, exe: &str) -> bool {
        self.saved.iter().any(|(e, _)| e == exe)
    }

    fn unsave(&mut self, exe: &str) {
        self.unsent.remove(exe);
        self.saved.retain(|(e, _)| e != exe);
    }

    fn allowed(&self, exe: &str) -> bool {
        exe != self.own_exe && self.only.as_ref().is_none_or(|o| o.contains(exe))
    }

    fn write(&self) -> std::io::Result<()> {
        let Some(path) = &self.backup else {
            return Ok(());
        };
        if self.saved.is_empty() {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let saved = self
            .saved
            .iter()
            .map(|(e, d)| (e.clone(), Json::Str(d.clone())))
            .collect();
        let data = Json::Object(vec![
            ("target".into(), Json::Str(self.target.clone())),
            ("saved".into(), Json::Object(saved)),
        ]);
        replace_file(path, &ensure_ascii(&pyjson::dumps_compact(&data)))
    }

    // Running processes of exactly this program: Windows keeps the setting per program, so a child of another name
    // (msedgewebview2.exe under Teams) is its own entry.
    fn pids(&self, exe: &str) -> Vec<u32> {
        let me = self.os.own_pid();
        self.os
            .processes()
            .into_iter()
            .filter(|p| p.pid != me && p.exe.to_lowercase() == exe)
            .map(|p| p.pid)
            .collect()
    }

    // exe -> pids of the programs with an audio session now, ordered by their smallest pid: a fixed order
    // where Python's comes from a set's hash order.
    fn playing(&self) -> Result<Vec<(String, Vec<u32>)>> {
        let pids: BTreeSet<u32> = self.os.session_pids(self.flow)?.into_iter().collect();
        let me = self.os.own_pid();
        let names: HashMap<u32, String> = self
            .os
            .processes()
            .into_iter()
            .map(|p| (p.pid, p.exe.to_lowercase()))
            .collect();
        let mut out: Vec<(String, Vec<u32>)> = Vec::new();
        for pid in pids {
            let Some(exe) = names.get(&pid) else { continue };
            if pid == me || exe.is_empty() || !self.allowed(exe) {
                continue;
            }
            match out.iter_mut().find(|(e, _)| e == exe) {
                Some((_, list)) => list.push(pid),
                None => out.push((exe.clone(), vec![pid])),
            }
        }
        Ok(out)
    }

    // Every set_output refused: the record may go only if each process still reads as it was. A refusal can come
    // after part of the change (the first of two roles set), and one that cannot be read is unknown.
    fn unmoved(&self, pids: &[u32], before: &str) -> bool {
        pids.iter().all(|&pid| {
            self.os
                .get_output(pid, self.flow)
                .is_ok_and(|now| now == before)
        })
    }

    fn unwritable(&self, e: std::io::Error) -> PlatformError {
        let path = self.backup.as_deref().unwrap_or_else(|| "".as_ref());
        PlatformError::Failed(format!(
            "không ghi được file khôi phục thiết bị: {}: {e}",
            path.display()
        ))
    }
}

impl<O: RouteOs> AppRouter for Router<O> {
    fn supported(&self) -> bool {
        self.os.supported()
    }

    /// Another device than at the last call: the apps already sent move to it. An app Windows refuses (no audio
    /// entry yet) is skipped and sent on a later call; when not one playing app can be sent, its error is returned.
    fn route(&mut self, device: &str, also: &[&str]) -> Result<Vec<String>> {
        self.check()?;
        let target = endpoint_id(&self.os.endpoints(self.flow)?, device, self.flow)?;
        if target != self.target && !self.saved.is_empty() {
            self.target = target.clone();
            // the file's target is informative: what each app had is already in it
            let _ = self.write();
            let exes: Vec<String> = self.saved.iter().map(|(e, _)| e.clone()).collect();
            for exe in exes {
                for pid in self.pids(&exe) {
                    // a process of the tree without audio: the others carry it
                    let _ = self.os.set_output(pid, &target, self.flow);
                }
            }
        }
        self.target = target;
        let playing = self.playing()?;
        let mut apps = playing.clone();
        for exe in also {
            let exe = exe.to_lowercase();
            if !apps.iter().any(|(e, _)| *e == exe)
                && (!self.is_saved(&exe) || self.unsent.contains(&exe))
                && self.allowed(&exe)
            {
                let pids = self.pids(&exe);
                if !pids.is_empty() {
                    apps.push((exe, pids));
                }
            }
        }
        let mut sent = Vec::new();
        let mut error: Option<PlatformError> = None;
        for (exe, pids) in apps {
            let is_playing = playing.iter().any(|(e, _)| *e == exe);
            let before = if self.unsent.contains(&exe) {
                // already recorded: what it had before the first try
                self.saved
                    .iter()
                    .find(|(e, _)| *e == exe)
                    .map(|(_, b)| b.clone())
                    .unwrap_or_default()
            } else if self.is_saved(&exe) {
                continue;
            } else {
                let mut before = None;
                for &pid in &pids {
                    match self.os.get_output(pid, self.flow) {
                        Ok(b) => {
                            before = Some(b);
                            break;
                        }
                        Err(e) if is_playing => {
                            error.get_or_insert(e);
                        }
                        Err(_) => {}
                    }
                }
                let Some(before) = before else { continue };
                self.saved.push((exe.clone(), before.clone()));
                // before the change: a crash right after can still put it back; no record, no change
                if let Err(e) = self.write() {
                    self.saved.pop();
                    if is_playing {
                        error.get_or_insert(self.unwritable(e));
                    }
                    continue;
                }
                before
            };
            let mut ok = false;
            for &pid in &pids {
                match self.os.set_output(pid, &self.target, self.flow) {
                    Ok(()) => ok = true,
                    Err(e) if is_playing => {
                        error.get_or_insert(e);
                    }
                    Err(_) => {}
                }
            }
            if ok {
                self.unsent.remove(&exe);
                sent.push(exe);
            } else if self.unmoved(&pids, &before) {
                self.unsave(&exe);
                let _ = self.write();
            } else {
                self.unsent.insert(exe);
            }
        }
        match error {
            Some(e) if sent.is_empty() => Err(e),
            _ => Ok(sent),
        }
    }

    fn restore(&mut self) -> Result<Vec<String>> {
        self.check()?;
        if self.saved.is_empty() {
            return Ok(Vec::new());
        }
        let mut back = Vec::new();
        for (exe, before) in self.saved.clone() {
            let pids = self.pids(&exe);
            if pids.is_empty() {
                continue;
            }
            let mut ok = false;
            for &pid in &pids {
                // a process of the tree that has no audio: the others carry it
                ok |= self.os.set_output(pid, &before, self.flow).is_ok();
            }
            // not one accepted and not back by itself: it is still sent, so its record stays and a later restore
            // tries again
            if ok || self.unmoved(&pids, &before) {
                self.unsave(&exe);
                back.push(exe);
            }
        }
        let _ = self.write();
        Ok(back)
    }

    fn pending(&self) -> bool {
        !self.saved.is_empty()
    }

    /// Puts back what a run that did not stop cleanly left sent; a file it cannot read is left as it is.
    fn recover(&mut self) -> Result<()> {
        self.check()?;
        let Some(path) = self.backup.clone().filter(|p| p.exists()) else {
            return Ok(());
        };
        match fs::read_to_string(&path).ok().and_then(|t| read_backup(&t)) {
            Some((target, saved)) => {
                self.unsent.clear();
                self.saved = saved;
                self.target = target;
            }
            None => self.saved.clear(),
        }
        self.restore().map(|_| ())
    }
}
