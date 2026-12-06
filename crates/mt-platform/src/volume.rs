use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use mt_core::pyjson::{self, Json};
use mt_core::pyval;
use mt_core::settings::{self, Env};

use crate::process::Process;
use crate::{PlatformError, Result};

/// Other apps' mixer volume (`volume.OriginalVolume`) and what the mixer meters (`volume.peaks`, `app_pids`,
/// `app_levels`). Lowered volumes are backed up so `recover` can undo what a crashed run left.
pub trait AppVolume: Send {
    /// Sessions whose pid `matches` (never ours) to `level` times their program's original volume; sessions
    /// lowered before that no longer match, back to it.
    fn apply(&mut self, level: f64, matches: &dyn Fn(u32) -> bool) -> Result<()>;
    fn restore(&mut self) -> Result<()>;
    fn pending(&self) -> bool;
    /// The level last applied (1.0 when nothing is lowered).
    fn level(&self) -> f64;
    fn recover(&mut self) -> Result<()>;
    /// pid -> the peak (0..1) each app plays right now.
    fn peaks(&self) -> Result<BTreeMap<u32, f64>>;
    /// Every pid of an app's process tree.
    fn app_pids(&self, exe: &str) -> Result<BTreeSet<u32>>;
    /// exe -> the lowest mixer level of its sessions on one output device, for the exes listed that have one.
    fn app_levels(&self, device: &str, exes: &[&str]) -> Result<BTreeMap<String, f64>>;
}

/// One audio session's volume control in the mixer.
pub trait Session {
    fn volume(&mut self) -> Result<f64>;
    fn set_volume(&mut self, level: f64) -> Result<()>;
}

/// Called with each session's pid and volume control.
pub type Visit<'a> = &'a mut (dyn FnMut(u32, &mut dyn Session) + Send);

/// The machine's Volume Mixer, as `OriginalVolume` needs it.
pub trait Mixer: Send {
    /// This process: never turned down.
    fn own_pid(&self) -> u32;
    fn processes(&self) -> Vec<Process>;
    /// (endpoint id, name) of every active output device.
    fn outputs(&self) -> Result<Vec<(String, String)>>;
    /// Visits every session (pid 0, the system sounds, left out) on every active output device, or on the one whose
    /// endpoint id is `device`; a device or session that fails is skipped.
    fn sessions(&self, device: Option<&str>, visit: Visit) -> Result<()>;
    /// pid -> the highest peak of its sessions on every active output device.
    fn peaks(&self) -> Result<BTreeMap<u32, f64>>;
}

/// Volumes this close count as the same setting.
const SAME: f64 = 0.005;

#[derive(Clone, Copy, Debug)]
enum Mark {
    /// Written by an older version: what we set then is unknown, so any level is put back.
    Any,
    At(f64),
}

#[derive(Clone, Debug)]
struct Saved {
    original: f64,
    set: Vec<Mark>,
}

impl Saved {
    // the session sits at a volume we set on its program (or Windows handed it down)
    fn ours(&self, vol: f64) -> bool {
        self.set.iter().any(|m| match m {
            Mark::Any => true,
            Mark::At(x) => (vol - x).abs() < SAME,
        })
    }

    fn json(&self) -> Json {
        let set = self
            .set
            .iter()
            .map(|m| match m {
                Mark::Any => Json::Str("any".into()),
                Mark::At(x) => Json::Float(*x),
            })
            .collect();
        Json::List(vec![Json::Float(self.original), Json::List(set)])
    }
}

// Python's `max(0.0, min(1.0, v))`: NaN becomes 1.0.
fn clamp(v: f64) -> f64 {
    let low = if v < 1.0 { v } else { 1.0 };
    if low > 0.0 { low } else { 0.0 }
}

fn names(procs: &[Process]) -> HashMap<u32, String> {
    procs
        .iter()
        .map(|p| (p.pid, p.exe.to_lowercase()))
        .collect()
}

/// `%APPDATA%\MeetingTranslator\volume_restore.json` (else under the home folder), where Python keeps it too.
pub fn volume_backup_path_in(env: Env) -> Option<PathBuf> {
    Some(settings::path_in(env)?.with_file_name("volume_restore.json"))
}

/// The restore file of this user, as [`volume_backup_path_in`] with the process environment.
pub fn volume_backup_path() -> Option<PathBuf> {
    Some(settings::path()?.with_file_name("volume_restore.json"))
}

/// Scales other programs' volume to `level` times what it was, and puts it back (`volume.OriginalVolume`).
///
/// The original is kept per program (exe name), since Windows starts a new session of a program at the volume it last
/// had; only sessions at a level we set are put back, so a volume the user changed stays. Every program lowered is in
/// the restore file before its volume changes, and stays there until it was put back.
pub struct OriginalVolume<M: Mixer> {
    mixer: M,
    // exe -> what it was before we touched it and the levels we set, in the order first saved (Python's dict)
    saved: Vec<(String, Saved)>,
    level: f64,
    backup: Option<PathBuf>,
}

impl<M: Mixer> OriginalVolume<M> {
    /// `backup`: the restore file ([`volume_backup_path`]); `None` keeps no file.
    pub fn new(mixer: M, backup: Option<PathBuf>) -> Self {
        OriginalVolume {
            mixer,
            saved: Vec::new(),
            level: 1.0,
            backup,
        }
    }

    fn position(&self, exe: &str) -> Option<usize> {
        self.saved.iter().position(|(e, _)| e == exe)
    }

    fn insert(&mut self, exe: String, entry: Saved) {
        match self.position(&exe) {
            Some(i) => self.saved[i].1 = entry,
            None => self.saved.push((exe, entry)),
        }
    }
}

// The whole list ([`replace_file`]); no file when nothing is listed.
fn write_backup(path: &Path, saved: &[(String, Saved)]) -> std::io::Result<()> {
    if saved.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let data = Json::Object(saved.iter().map(|(e, s)| (e.clone(), s.json())).collect());
    replace_file(path, &pyjson::dumps_compact(&data))
}

// `text` written to a `.tmp` beside the file and renamed over it, so a kill leaves the old or the new file whole.
pub(crate) fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    // flushed to the disk before the rename, so a power cut cannot leave the new name on empty blocks
    let mut f = fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

// A file entry as `recover` reads it: Python's `float()` of each number, `None` where that raises.
fn parse_entry(v: &[Json]) -> Option<Saved> {
    let original = pyval::float(&v[0]).ok()?;
    let Json::List(levels) = &v[1] else {
        return None;
    };
    let set = levels
        .iter()
        .map(|x| pyval::float(x).ok().map(Mark::At))
        .collect::<Option<Vec<_>>>()?;
    Some(Saved { original, set })
}

impl<M: Mixer> AppVolume for OriginalVolume<M> {
    fn apply(&mut self, level: f64, matches: &dyn Fn(u32) -> bool) -> Result<()> {
        if level >= 0.999 && self.saved.is_empty() {
            self.level = 1.0;
            return Ok(());
        }
        let names = names(&self.mixer.processes());
        let me = self.mixer.own_pid();
        let mine = names.get(&me).cloned().unwrap_or_default();
        // asked here: `matches` may not be sent to the mixer's thread
        let matched: HashSet<u32> = if level < 0.999 {
            names.keys().copied().filter(|&p| matches(p)).collect()
        } else {
            HashSet::new()
        };
        let (mut lowered, mut seen) = (HashSet::new(), HashSet::new());
        let mut changed = false;
        let mut refused: Option<String> = None;
        let refuse = |path: &Path, e: std::io::Error| {
            format!(
                "không ghi được file khôi phục âm lượng: {}: {e}",
                path.display()
            )
        };
        // every program this pass lowers, and each new level, goes in the file in one write before any volume
        // changes: a refused write then refuses the whole pass, and the level reported is the mixer's
        if level < 0.999
            && let Some(path) = self.backup.clone()
        {
            let mut plan = self.saved.clone();
            let mut grew = false;
            self.mixer.sessions(None, &mut |pid, s| {
                let Some(exe) = names.get(&pid).filter(|e| !e.is_empty()) else {
                    return;
                };
                if pid == me || *exe == mine || !matched.contains(&pid) {
                    return;
                }
                match plan.iter_mut().find(|(e, _)| e == exe) {
                    Some((_, entry)) => {
                        let target = entry.original * level;
                        if !entry
                            .set
                            .iter()
                            .any(|m| matches!(m, Mark::At(x) if (target - x).abs() < SAME))
                        {
                            entry.set.push(Mark::At(target));
                            grew = true;
                        }
                    }
                    None => {
                        if let Ok(original) = s.volume() {
                            plan.push((
                                exe.clone(),
                                Saved {
                                    original,
                                    set: vec![Mark::At(original * level)],
                                },
                            ));
                            grew = true;
                        }
                    }
                }
            })?;
            if grew {
                match write_backup(&path, &plan) {
                    Ok(()) => {
                        self.saved = plan;
                        changed = true;
                    }
                    Err(e) => refused = Some(refuse(&path, e)),
                }
            }
        }
        let Self {
            mixer,
            saved,
            backup,
            ..
        } = self;
        mixer.sessions(None, &mut |pid, s| {
            let Some(exe) = names.get(&pid).filter(|e| !e.is_empty()) else {
                return;
            };
            if pid == me {
                return;
            }
            let at = saved.iter().position(|(e, _)| e == exe);
            if level < 0.999 && *exe != mine && matched.contains(&pid) {
                if refused.is_some() {
                    // still at the level a pass before set: kept until it is put back
                    if at.is_some() {
                        lowered.insert(exe.clone());
                    }
                    return;
                }
                let original = match at {
                    Some(i) => saved[i].1.original,
                    None => match s.volume() {
                        Ok(v) => v,
                        Err(_) => return,
                    },
                };
                let target = original * level;
                let known = at.is_some_and(|i| {
                    saved[i]
                        .1
                        .set
                        .iter()
                        .any(|m| matches!(m, Mark::At(x) if (target - x).abs() < SAME))
                });
                if !known {
                    match at {
                        Some(i) => saved[i].1.set.push(Mark::At(target)),
                        None => saved.push((
                            exe.clone(),
                            Saved {
                                original,
                                set: vec![Mark::At(target)],
                            },
                        )),
                    }
                    changed = true;
                    if let Some(path) = backup.as_deref()
                        && let Err(e) = write_backup(path, saved)
                    {
                        match at {
                            Some(i) => {
                                saved[i].1.set.pop();
                                lowered.insert(exe.clone());
                            }
                            None => {
                                saved.pop();
                            }
                        }
                        refused = Some(refuse(path, e));
                        return;
                    }
                }
                let _ = s.set_volume(clamp(target));
                lowered.insert(exe.clone());
            } else if let Some(i) = at {
                seen.insert(exe.clone());
                if let Ok(v) = s.volume()
                    && saved[i].1.ours(v)
                {
                    let _ = s.set_volume(clamp(saved[i].1.original));
                }
            }
        })?;
        // a refused pass lowered nothing: the capture's gain must follow what the mixer really is
        if refused.is_none() {
            self.level = level;
        }
        // a program seen and put back (and not lowered anywhere) is done: Windows now remembers its original. One
        // not seen at all is still lowered in Windows' memory: kept for later
        let before = self.saved.len();
        self.saved
            .retain(|(e, _)| !seen.contains(e) || lowered.contains(e));
        changed |= self.saved.len() != before;
        if changed && let Some(path) = &self.backup {
            // putting back never waits on the file
            let _ = write_backup(path, &self.saved);
        }
        refused.map_or(Ok(()), |e| Err(PlatformError::Failed(e)))
    }

    fn restore(&mut self) -> Result<()> {
        if !self.saved.is_empty() {
            self.apply(1.0, &|_| false)?;
        }
        self.level = 1.0;
        Ok(())
    }

    fn pending(&self) -> bool {
        !self.saved.is_empty()
    }

    fn level(&self) -> f64 {
        self.level
    }

    /// Puts back what a previous run that did not exit cleanly left lowered; an unreadable file is nothing to do.
    fn recover(&mut self) -> Result<()> {
        let Some(path) = self.backup.clone().filter(|p| p.exists()) else {
            return Ok(());
        };
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|t| pyjson::loads(&t).ok());
        let mut running: Option<HashMap<u32, String>> = None;
        if let Some(Json::Object(entries)) = data {
            for (k, v) in entries {
                match &v {
                    Json::List(items) if items.len() == 2 && matches!(items[1], Json::List(_)) => {
                        if let Some(entry) = parse_entry(items) {
                            self.insert(k.to_lowercase(), entry);
                        }
                    }
                    // an older version's file: pid -> original volume
                    _ if !k.is_empty() && k.chars().all(char::is_numeric) => {
                        let Ok(pid) = pyval::int(&Json::Str(k.clone())) else {
                            continue;
                        };
                        let names = running.get_or_insert_with(|| names(&self.mixer.processes()));
                        let Some(exe) =
                            u32::try_from(pid).ok().and_then(|p| names.get(&p)).cloned()
                        else {
                            continue;
                        };
                        let Ok(original) = pyval::float(&v) else {
                            continue;
                        };
                        if self.position(&exe).is_none() {
                            self.saved.push((
                                exe,
                                Saved {
                                    original,
                                    set: vec![Mark::Any],
                                },
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.restore()
    }

    fn peaks(&self) -> Result<BTreeMap<u32, f64>> {
        self.mixer.peaks()
    }

    fn app_pids(&self, exe: &str) -> Result<BTreeSet<u32>> {
        Ok(app_pids(&self.mixer.processes(), exe))
    }

    fn app_levels(&self, device: &str, exes: &[&str]) -> Result<BTreeMap<String, f64>> {
        let outs = self.mixer.outputs()?;
        let wanted = device.to_lowercase();
        let id = outs
            .iter()
            .find(|(_, n)| n == device)
            .or_else(|| {
                outs.iter()
                    .find(|(_, n)| n.to_lowercase().contains(&wanted))
            })
            .map(|(id, _)| id.clone())
            .ok_or_else(|| PlatformError::Failed(format!("không thấy thiết bị phát “{device}”")))?;
        let names = names(&self.mixer.processes());
        let mut out = BTreeMap::new();
        self.mixer.sessions(Some(&id), &mut |pid, s| {
            let Some(exe) = names.get(&pid).filter(|e| exes.contains(&e.as_str())) else {
                return;
            };
            if let Ok(v) = s.volume() {
                let low = out.entry(exe.clone()).or_insert(1.0);
                *low = f64::min(*low, v);
            }
        })?;
        Ok(out)
    }
}

/// Our own sessions (this process, every output device) back to 100 % (`volume.raise_own`): the lowest level one had
/// before, or `None` when all were at 100 % already. The app has its own volume settings, so its mixer level is not one
/// to keep.
pub fn raise_own(mixer: &dyn Mixer) -> Result<Option<f64>> {
    let me = mixer.own_pid();
    let mut before: Option<f64> = None;
    mixer.sessions(None, &mut |pid, s| {
        if pid != me {
            return;
        }
        if let Ok(v) = s.volume()
            && v < 0.999
            && s.set_volume(1.0).is_ok()
        {
            before = Some(before.map_or(v, |b| b.min(v)));
        }
    })?;
    Ok(before)
}

/// Every pid in the process trees of an app (Teams and Chrome play from children), the name ignoring case.
pub fn app_pids(procs: &[Process], exe: &str) -> BTreeSet<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in procs {
        children.entry(p.parent).or_default().push(p.pid);
    }
    let exe = exe.to_lowercase();
    let mut todo: Vec<u32> = procs
        .iter()
        .filter(|p| p.exe.to_lowercase() == exe)
        .map(|p| p.pid)
        .collect();
    let mut out = BTreeSet::new();
    while let Some(p) = todo.pop() {
        if out.insert(p) {
            todo.extend(children.get(&p).into_iter().flatten());
        }
    }
    out
}
