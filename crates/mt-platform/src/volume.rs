use std::collections::{BTreeMap, BTreeSet};

use crate::Result;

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
