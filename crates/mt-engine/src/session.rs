//! What the session puts around the captured audio before Soniox hears it, and the small pieces of a run
//! (`mt/session.py` at tag `python-baseline-2026-12-03`, and the silence hint of `app.py`), without `Session` itself.

mod cable;
mod lang_key;
mod mic;
mod original;
pub(crate) mod record;
mod routing;
mod run;
mod self_echo;
mod sources;

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::Stream;
use mt_core::echoguard::{EchoGate, Judge};
use mt_core::events::Event;
use mt_core::text::strip;
use mt_dsp::{OwnVoice, Translating, own_voice_off};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::soniox::Repair;
use crate::soniox::client::{AudioError, Chunk};
use crate::soniox::speak::Live;

pub use crate::soniox::speak::Clock;
pub use cable::{
    APP_AUDIBLE, FOLLOW_EVERY_S, QUIET_APP, app_playing, cable_level_notes, follow_default,
};
pub use lang_key::{LANG_NAMES, LangPick, LangSwitch, pick_speak_lang};
pub use mic::{IdleVoice, MicRouting, Speaking};
pub use original::{Listening, Original, listen_gain};
pub use record::{OnError, RawLog, Recorder, VoiceRecorder, recorded};
pub use routing::Routing;
pub use run::{OnEvent, Platform, Session};
pub use self_echo::{
    SELF_ECHO_KEEP_S, SELF_ECHO_SHARE, SELF_ECHO_SHORT, SELF_ECHO_TAIL_S, SelfEchoFilter, self_echo,
};
pub use sources::{
    CAPTURE_SILENT, FALLBACK_EVERY_S, FALLBACK_NEED, LOUD_RMS, METER_EVERY_S, OnDemand, PAUSE_S,
    PREROLL_S, TAIL_S, Utterance, WATCH_EVERY_S, WATCH_NEED, amplified, cable_watch,
    finalize_on_pause, mark_finalize, metered, on_demand, push_to_talk, with_fallback,
};

/// The audio a session sends: 16 kHz mono PCM16 chunks and finalize requests, as `soniox::speak` takes them.
pub type Audio = Pin<Box<dyn Stream<Item = Result<Chunk, AudioError>> + Send>>;
/// A yes/no read live (a key held, the voice playing).
pub type Held = Arc<dyn Fn() -> bool + Send + Sync>;
/// A level or gain read live.
pub type Gain = Arc<dyn Fn() -> f64 + Send + Sync>;
/// A blocking check (the mixer), run on a blocking thread.
pub type Check = Arc<dyn Fn() -> Result<bool, AudioError> + Send + Sync>;

pub use mt_dsp::TRANSLATE_WAIT_S;

/// Everything a direction needs to start: a snapshot of the settings (`session.Plan`).
pub struct Plan {
    pub src: String,
    pub dst: String,
    /// `"mic"`, `"loopback"` (a device), `"system"` (all but us), `"app"` (one app) or `"cable"` (the recording end
    /// of a virtual cable an app plays into).
    pub capture: String,
    /// Device name (`mic`, `loopback`, `cable`), exe name (`app`); `None`: the default.
    pub device: Option<String>,
    /// Device spec or `"none"`.
    pub voice_out: String,
    pub voice_name: String,
    pub terms: Option<Vec<String>>,
    /// Soniox's `{source, target}` objects.
    pub translation_terms: Option<Vec<Value>>,
    pub live: Arc<Mutex<Live>>,
    pub catch_up: f64,
    /// Push-to-talk: audio passes only while this is true.
    pub ptt: Option<Held>,
    /// With `ptt`: your own voice goes to `voice_out` while the key is up.
    pub passthrough: bool,
    /// No translation at all: your own voice goes to `voice_out`, Soniox is not used.
    pub own_voice: bool,
    /// Translated-voice volume (1.0 = as synthesized).
    pub voice_gain: f64,
    /// How your own voice sounds (shared: changes apply while running).
    pub own: Option<Arc<Mutex<OwnVoice>>>,
    /// Makes up for the original voice being turned down.
    pub capture_gain: Option<Gain>,
    /// `cable`: how loud the original is played on to the speakers (0..1, "Giọng gốc"), read live.
    pub original: Option<Gain>,
    /// Above 0: close a phrase after this many seconds of quiet.
    pub finalize_pause: f64,
    /// False: no translation requested, originals shown as captions.
    pub translate: bool,
    /// Also save the audio sent to Soniox as a 16 kHz mono WAV.
    pub record_path: Option<PathBuf>,
    /// Also save the translated voice played, 16 kHz mono WAV.
    pub voice_record_path: Option<PathBuf>,
    /// Tell the speakers apart.
    pub diarize: bool,
    /// Translates a sentence again when its start was misheard.
    pub repair: Option<Repair>,
    /// Test hook: replaces live capture.
    pub source: Option<Box<dyn FnOnce() -> Audio + Send>>,
}

impl Plan {
    /// A plan with Python's defaults for everything else.
    pub fn new(src: &str, dst: &str, capture: &str, device: Option<&str>, voice_out: &str) -> Plan {
        Plan {
            src: src.to_string(),
            dst: dst.to_string(),
            capture: capture.to_string(),
            device: device.map(str::to_string),
            voice_out: voice_out.to_string(),
            voice_name: "Adrian".to_string(),
            terms: None,
            translation_terms: None,
            live: Arc::default(),
            catch_up: 1.0,
            ptt: None,
            passthrough: false,
            own_voice: false,
            voice_gain: 1.0,
            own: None,
            capture_gain: None,
            original: None,
            finalize_pause: 0.0,
            translate: true,
            record_path: None,
            voice_record_path: None,
            diarize: false,
            repair: None,
            source: None,
        }
    }
}

/// The translation-terms box (`app.parse_translation_terms`), "rent roll, cap rate = tỷ suất vốn hoá": Soniox's
/// `{source, target}` objects; a bare term maps to itself (kept untranslated).
pub fn parse_translation_terms(text: &str) -> Vec<Value> {
    text.split([',', ';', '\n'])
        .filter_map(|part| {
            let (src, dst) = part.split_once('=').unwrap_or((part, ""));
            let (src, dst) = (strip(src), strip(dst));
            let dst = if dst.is_empty() { src } else { dst };
            (!src.is_empty()).then(|| json!({"source": src, "target": dst}))
        })
        .collect()
}

/// Hold-to-translate (`session.own_voice_gate`): true (your own voice off) while the key is held, while what you said
/// is still being translated (`translating.n > 0`, for at most `wait_s` after the key was last held,
/// [`TRANSLATE_WAIT_S`] by default) and while the translated voice plays.
pub fn own_voice_gate(
    held: Held,
    playing: Held,
    translating: Arc<Mutex<Translating>>,
    wait_s: Option<f64>,
    clock: Clock,
) -> Held {
    let wait_s = wait_s.unwrap_or(TRANSLATE_WAIT_S);
    Arc::new(move || {
        let now = clock();
        let held = held();
        // Python asks whether the voice plays only when the key is up
        let playing = !held && playing();
        let mut tr = translating.lock().unwrap_or_else(PoisonError::into_inner);
        own_voice_off(held, playing, &mut tr, wait_s, now)
    })
}

/// Below this level (0..1, about −48 dBFS) the input counts as silence (`app.py`).
pub const SILENT_LEVEL: f64 = 0.2;
/// The hint comes after this long without any sound.
pub const SILENT_HINT_S: f64 = 12.0;

/// When to say that a running direction hears nothing at all (`app.py`'s `_silence_check` and its `level` events).
pub struct SilenceHint {
    started_at: f64,
    heard: f64,
    warned: bool,
}

impl SilenceHint {
    /// The direction started at `now`.
    pub fn start(now: f64) -> SilenceHint {
        SilenceHint {
            started_at: now,
            heard: 0.0,
            warned: false,
        }
    }

    /// A `level` event; true when sound is back after the hint was given, so the stale hint goes.
    pub fn level(&mut self, level: f64, now: f64) -> bool {
        if level < SILENT_LEVEL {
            return false;
        }
        self.heard = now;
        std::mem::take(&mut self.warned)
    }

    /// True once, when the hint is due.
    pub fn due(&mut self, now: f64) -> bool {
        if self.warned || now - self.started_at < SILENT_HINT_S || now - self.heard < SILENT_HINT_S
        {
            return false;
        }
        self.warned = true;
        true
    }
}

/// Stops a run once: a second stop does nothing, and never reaches the run's cleanup (`Session._cancel`). One per
/// run, as Python's task per start: a run started again takes a new `Cancel`.
#[derive(Clone)]
pub struct Cancel(Arc<watch::Sender<bool>>);

impl Default for Cancel {
    fn default() -> Self {
        Cancel(Arc::new(watch::Sender::new(false)))
    }
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Runs `work` until it ends (`Some`) or the run is cancelled (`None`, `work` dropped). What the caller does
    /// after it (the cleanup) runs to its end whatever `cancel` does meanwhile.
    pub async fn run<F: Future>(&self, work: F) -> Option<F::Output> {
        let mut stop = self.0.subscribe();
        tokio::select! {
            biased;
            _ = stop.wait_for(|c| *c) => None,
            out = work => Some(out),
        }
    }
}

/// Runs a blocking close on a blocking thread and returns once it is done (`session._finish`); a close that panics
/// is dropped, so what comes after it in a cleanup still runs.
pub async fn finish(close: impl FnOnce() + Send + 'static) {
    let _ = tokio::task::spawn_blocking(close).await;
}

/// Starts the speak direction again (`App._start_dir`): what the old echo gate still holds is decided and shown
/// now, not lost, the gate is replaced by `fresh`, then `plan` is started.
pub fn start_speak<G: Judge>(
    gate: &mut EchoGate<G>,
    fresh: EchoGate<G>,
    now: f64,
    plan: Plan,
    show: &mut dyn FnMut(Event),
    start: impl FnOnce(Plan),
) {
    for event in gate.flush(now) {
        show(event);
    }
    *gate = fresh;
    start(plan);
}
