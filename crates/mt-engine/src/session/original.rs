//! The meeting app turned down while translating (always, or only while the translated voice reads) and back up,
//! and the capture made up for it (`app.py` `_original_match`, `_update_original`, `plan()`'s `capture_gain`). The
//! platform's `AppVolume` backs each change up before it makes it; this side only says when.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mt_platform::AppVolume;

use super::Gain;

/// After the voice stops, the meeting stays down this long: no pumping between sentences.
pub const DUCK_HOLD_S: f64 = 0.6;
/// While turned down (or a program still pending), the volumes are applied again this often.
pub const REAPPLY_EVERY_S: f64 = 2.0;
/// An app's process tree is looked up again after this long (Teams spawns processes).
pub const PIDS_EVERY_S: f64 = 3.0;
/// The capture's make-up gain divides by the mixer level, never by less than this.
pub const MIN_LEVEL: f64 = 0.1;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app's side of the Listen direction now, as `app.py` reads it at every poll.
#[derive(Clone, Copy, Debug)]
pub struct Listening<'a> {
    /// Translating (not stopped, not paused).
    pub active: bool,
    pub paused: bool,
    /// The Listen direction is switched on.
    pub enabled: bool,
    /// `listen.source`: `"system"`, `"app:<exe>"` or `"cable:<recording end>"`.
    pub source: &'a str,
    /// The direction's state: `"starting"`, `"on"`, `"off"` or `"error"`.
    pub state: &'a str,
    /// "Giọng gốc": how loud the meeting stays while turned down (0.1..1).
    pub original_volume: f64,
    /// Turned down only while the translated voice reads.
    pub duck_only: bool,
    /// "Qua cáp ảo": move the apps into the cable by themselves.
    pub cable_auto: bool,
}

/// Turns the meeting app down and back up through the mixer (`App._update_original`).
pub struct Original {
    volume: Arc<Mutex<dyn AppVolume>>,
    target: f64,
    applied_at: Option<f64>,
    speak_seen: Option<f64>,
    pids: Option<(f64, BTreeSet<u32>)>,
    cable_level: Arc<Mutex<f64>>,
    // a copy of the mixer's level: the capture reads it for every chunk and must not wait on a mixer change
    level: Arc<Mutex<f64>>,
}

impl Original {
    /// Puts back what a run that crashed left turned down (its restore file); a failure is ignored as at Python's
    /// launch.
    pub fn new(volume: Arc<Mutex<dyn AppVolume>>) -> Original {
        let level = {
            let mut v = lock(&volume);
            let _ = v.recover();
            v.level()
        };
        Original {
            volume,
            target: 1.0,
            applied_at: None,
            speak_seen: None,
            pids: None,
            cable_level: Arc::new(Mutex::new(1.0)),
            level: Arc::new(Mutex::new(level)),
        }
    }

    /// Called at every poll and, `force`d, on stop, pause and source change. `speaking`: `Session::speaking(Listen)`.
    /// Returns the error to show when the mixer refused.
    pub fn update(
        &mut self,
        l: &Listening,
        speaking: bool,
        now: f64,
        force: bool,
    ) -> Option<String> {
        let mut level = 1.0;
        if l.active && l.enabled && l.original_volume < 0.999 {
            if !l.duck_only {
                level = l.original_volume;
            } else {
                if speaking {
                    self.speak_seen = Some(now);
                }
                if self.speak_seen.is_some_and(|t| now - t < DUCK_HOLD_S) {
                    level = l.original_volume;
                }
            }
        }
        if l.source.starts_with("cable:") {
            // the original goes through the relay: turned down there, at once and without touching Windows (Soniox
            // keeps hearing the cable at full volume); what another source turned down is put back
            *lock(&self.cable_level) = level;
            level = 1.0;
        }
        let changed = (level - self.target).abs() > 0.001;
        let due = self.applied_at.is_none_or(|t| now - t > REAPPLY_EVERY_S);
        // while turned down new sessions appear; back up, a program closed while lowered comes back later at the
        // lowered volume (Windows remembers it), so it keeps being put back
        if !(force || changed || (due && (level < 0.999 || lock(&self.volume).pending()))) {
            return None;
        }
        self.target = level;
        self.applied_at = Some(now);
        let done = if level >= 0.999 {
            self.changed(|v| v.restore())
        } else {
            self.matching(l.source, now).and_then(|pids| {
                let all = pids.is_none();
                let matches =
                    move |pid: u32| all || pids.as_ref().is_some_and(|p| p.contains(&pid));
                self.changed(|v| v.apply(level, &matches))
            })
        };
        done.err()
            .map(|e| format!("Không chỉnh được âm lượng giọng gốc: {e}"))
    }

    fn changed(
        &self,
        change: impl FnOnce(&mut dyn AppVolume) -> mt_platform::Result<()>,
    ) -> mt_platform::Result<()> {
        let mut v = lock(&self.volume);
        let done = change(&mut *v);
        *lock(&self.level) = v.level();
        done
    }

    /// Which audio sessions count as the original voice: an `app:` source's process tree, else every app (`None`;
    /// our own process is always skipped by the mixer).
    fn matching(&mut self, source: &str, now: f64) -> mt_platform::Result<Option<BTreeSet<u32>>> {
        let Some(exe) = source.strip_prefix("app:") else {
            return Ok(None);
        };
        if let Some((t, pids)) = &self.pids
            && now - t <= PIDS_EVERY_S
        {
            return Ok(Some(pids.clone()));
        }
        let pids = lock(&self.volume).app_pids(exe)?;
        self.pids = Some((now, pids.clone()));
        Ok(Some(pids))
    }

    /// `cable`: how loud the relay plays the original on (the plan's `original`), read live.
    pub fn cable_level(&self) -> Gain {
        let level = self.cable_level.clone();
        Arc::new(move || *lock(&level))
    }

    /// The mixer level last applied (1.0 when nothing is turned down), read live.
    pub fn level(&self) -> Gain {
        let level = self.level.clone();
        Arc::new(move || *lock(&level))
    }

    /// Everything turned down back up (quit).
    pub fn restore(&mut self) -> mt_platform::Result<()> {
        self.changed(|v| v.restore())
    }
}

/// The Listen capture's gain (the plan's `capture_gain`): the input volume, made up for our own turning-down of the
/// meeting app, `level` being [`Original::level`] (never for the cable, which Windows does not turn down); both read
/// live.
pub fn listen_gain(level: Gain, input: Gain, capture: &str) -> Gain {
    if capture == "cable" {
        return input;
    }
    Arc::new(move || input() / f64::max(MIN_LEVEL, level()))
}
