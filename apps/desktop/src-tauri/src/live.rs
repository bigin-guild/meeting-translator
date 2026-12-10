//! The main window's session: the choices of the Listen and Speak cards, Start, Stop, Pause and the changes made
//! while running (`app.py` `toggle_run`, `toggle_pause`, `set_dir`, `plan`, `poll`, `quit`), over a [`Runner`], with
//! the meeting app's volume and the apps' devices put back whenever translating stops or the app quits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use mt_core::echoguard::EchoGuard;
use mt_core::events::{Direction, Event, ReplayToken};
use mt_core::settings::{Direction as DirCfg, Settings};
use mt_core::voices::{check_voice, voice_list};
use mt_dsp::OwnVoice;
use mt_engine::mishear;
use mt_engine::session::{
    Clock, IdleVoice, Listening, MicRouting, OnEvent, Original, Plan, Platform, Routing, Speaking,
    listen_gain, parse_translation_terms,
};
use mt_engine::soniox::Repair;
use mt_engine::soniox::speak::Live as LiveVoice;
use mt_platform::device::{cable_key, is_virtual_mic};
use mt_platform::process::MEETING_APPS;
use mt_platform::{
    AppRouter, AppVolume, AudioCapture, CaptureKind, DeviceKind, PTT_KEYS, VirtualMic,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lines::Ai;
use crate::runner::Runner;
use crate::watch::{Note, Problem, Watch, dir_name, slot};

/// The Tauri event carrying [`LiveStatus`] whenever it changes.
pub const LIVE_EVENT: &str = "mt-live";
/// How often [`Live::tick`] runs (`app.py` polls every 50 ms).
pub const POLL_EVERY: Duration = Duration::from_millis(50);
/// Listen: close a phrase at a 0.3 s pause (`app.py` `FINALIZE_PAUSE`).
const FINALIZE_PAUSE: f64 = 0.3;
const DIRS: [Direction; 2] = [Direction::Listen, Direction::Speak];

pub type KeySource = Arc<dyn Fn() -> Option<String> + Send + Sync>;
pub type KeyDown = Arc<dyn Fn(&str) -> bool + Send + Sync>;
pub type OnLive = Arc<dyn Fn(LiveStatus) + Send + Sync>;
/// Told when a run begins (with its echo guard), pauses and ends: the live transcript follows the runs.
pub type OnRun = Arc<dyn Fn(Run) + Send + Sync>;

/// A moment of the runs [`OnRun`] is told of.
pub enum Run {
    Open(Option<Arc<EchoGuard>>),
    /// A direction starts with these languages: its source, its translation's (`orig`: not translated).
    Langs(Direction, String, String),
    Pause,
    Close,
}

const NOT_SPEAKING: &str = "Bật đường Nói để phát vào cuộc họp";
const REAL_VOICE: &str = "Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch rồi phát vào cuộc họp";
const NO_VOICE_OUT: &str =
    "Chưa chọn nơi phát giọng dịch (tab Thiết bị), nên chưa phát được vào cuộc họp";

/// The one place the app reads the Soniox key: the process environment, as mt-cli does.
pub fn key_from_env() -> Option<String> {
    std::env::var("SONIOX_API_KEY")
        .ok()
        .filter(|k| !k.is_empty())
}

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the main window shows of the session.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LiveStatus {
    pub mode: &'static str,
    pub active: bool,
    pub paused: bool,
    pub listen: &'static str,
    pub speak: &'static str,
    /// Seconds translated in this run, at the time of the status.
    pub elapsed_s: f64,
    pub error: Option<Problem>,
    /// Listen's silence hint, `kind` `"no_audio"`.
    pub no_audio: Option<Problem>,
    /// Speak's: the mic has no signal.
    pub no_signal: Option<Problem>,
    pub note: Option<Note>,
    /// Why a transcript line cannot be read into the meeting now (`app.py` `replay_ready`); `None`: it can.
    pub replay_off: Option<String>,
    /// The language a line is read in: the Speak direction's.
    pub replay_lang: String,
    /// Grows with each status sent: an older one (a command's answer overtaken by an event) is not shown.
    pub seq: u64,
}

/// One choice of a list: what is saved and what the user reads.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeviceList {
    /// Where Listen hears the meeting from.
    pub sources: Vec<Choice>,
    /// Your mic for Speak; `""` is Windows' default.
    pub mics: Vec<Choice>,
    /// The outputs a translated voice can play into.
    pub outs: Vec<Choice>,
    /// Speak's translated voice goes there and it is plugged in.
    pub voice_out_found: bool,
}

/// A card's choices.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DirConfig {
    pub enabled: bool,
    pub src: String,
    pub dst: String,
    pub source: String,
    pub device: String,
    pub mode: String,
    pub captions: bool,
    pub voice: bool,
    pub voice_out: String,
    pub quick_langs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MainConfig {
    pub listen: DirConfig,
    pub speak: DirConfig,
    /// The push-to-talk key as the user reads it.
    pub ptt_label: String,
    pub profile: String,
    /// The Start hotkey as saved (`Ctrl+Alt+S`).
    pub run_hotkey: String,
}

/// One choice changed on a card.
#[derive(Clone, Debug, Deserialize)]
pub struct Change {
    pub dir: String,
    pub key: String,
    pub value: Value,
}

/// What reaches the operating system: the platform for passthroughs, the mixer and the routers.
pub struct Ops {
    original: Original,
    routing: Routing,
    mic: MicRouting,
    idle: IdleVoice,
}

impl Ops {
    /// Each part puts back first what a run that crashed left changed (its restore file).
    pub fn new(
        platform: Platform,
        volume: Arc<Mutex<dyn AppVolume>>,
        router: Box<dyn AppRouter>,
        mic_router: Box<dyn AppRouter>,
        cables: Arc<dyn VirtualMic>,
        own: Arc<Mutex<OwnVoice>>,
        clock: Clock,
    ) -> Ops {
        Ops {
            original: Original::new(volume),
            routing: Routing::new(router),
            mic: MicRouting::new(mic_router, cables),
            idle: IdleVoice::new(platform, own, clock),
        }
    }
}

pub struct Deps {
    pub mode: &'static str,
    pub audio: Arc<dyn AudioCapture>,
    pub runner: Box<dyn Runner>,
    /// `None`: nothing of the system is changed (the replay).
    pub ops: Option<Ops>,
    pub own: Arc<Mutex<OwnVoice>>,
    pub key: KeySource,
    pub key_down: KeyDown,
    pub clock: Clock,
    pub settings: Settings,
}

struct Inner {
    cfg: Settings,
    active: bool,
    paused: bool,
    watch: Watch,
    voices: [Arc<Mutex<LiveVoice>>; 2],
    run_started: f64,
    run_elapsed: f64,
    sent: Option<LiveStatus>,
    seq: u64,
    closed: bool,
}

struct Shared {
    mode: &'static str,
    audio: Arc<dyn AudioCapture>,
    own: Arc<Mutex<OwnVoice>>,
    key: KeySource,
    key_down: KeyDown,
    clock: Clock,
    sink: OnEvent,
    on_status: OnLive,
    // lock order: runner, ops, inner; an engine event takes inner alone, so nothing waits on the runner holding it
    runner: Mutex<Box<dyn Runner>>,
    ops: Mutex<Option<Ops>>,
    inner: Mutex<Inner>,
    polling: AtomicBool,
    poll: Mutex<Option<thread::JoinHandle<()>>>,
    ai: OnceLock<Ai>,
    on_run: OnceLock<OnRun>,
}

/// The main window's controller; every call may come from any thread.
#[derive(Clone)]
pub struct Live(Arc<Shared>);

fn voice_of(cfg: &Settings, dir: Direction) -> LiveVoice {
    let listen = dir == Direction::Listen;
    let d = dir_cfg(cfg, dir);
    LiveVoice {
        voice: d.voice,
        tts_speed: if listen {
            cfg.tts_speed
        } else {
            cfg.speak_tts_speed
        },
        speak_same: !listen,
        voice_per_speaker: listen && cfg.voice_per_speaker,
        voice_by_gender: listen && cfg.voice_by_gender,
        langs: None,
        overlap: listen && cfg.overlap_voices,
    }
}

fn dir_cfg(cfg: &Settings, dir: Direction) -> &DirCfg {
    match dir {
        Direction::Listen => &cfg.listen,
        Direction::Speak => &cfg.speak,
    }
}

fn dir_cfg_mut(cfg: &mut Settings, dir: Direction) -> &mut DirCfg {
    match dir {
        Direction::Listen => &mut cfg.listen,
        Direction::Speak => &mut cfg.speak,
    }
}

/// The direction's voice(s) as saved, without names Soniox would refuse (`app.py` `_voices`); Speak: the first only.
fn voice_names(cfg: &Settings, dir: Direction) -> String {
    let saved = match dir {
        Direction::Listen => &cfg.voice_name,
        Direction::Speak => &cfg.speak_voice_name,
    };
    let ok: Vec<String> = voice_list(saved)
        .into_iter()
        .filter_map(check_voice)
        .collect();
    let ok = if dir == Direction::Speak {
        &ok[..ok.len().min(1)]
    } else {
        &ok[..]
    };
    if ok.is_empty() {
        "Adrian".into()
    } else {
        ok.join(", ")
    }
}

/// The keywords box (`app.split_terms`): one term per comma or per line.
fn split_terms(text: &str) -> Vec<String> {
    text.split([',', '\n'])
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn app_name(exe: &str) -> &str {
    MEETING_APPS
        .iter()
        .find(|(e, _)| e.eq_ignore_ascii_case(exe))
        .map_or(exe, |(_, name)| name)
}

impl Live {
    pub fn new(deps: Deps, sink: OnEvent, on_status: OnLive) -> Live {
        let voices = DIRS.map(|d| Arc::new(Mutex::new(voice_of(&deps.settings, d))));
        Live(Arc::new(Shared {
            mode: deps.mode,
            audio: deps.audio,
            own: deps.own,
            key: deps.key,
            key_down: deps.key_down,
            clock: deps.clock,
            sink,
            on_status,
            runner: Mutex::new(deps.runner),
            ops: Mutex::new(deps.ops),
            inner: Mutex::new(Inner {
                cfg: deps.settings,
                active: false,
                paused: false,
                watch: Watch::new(),
                voices,
                run_started: 0.0,
                run_elapsed: 0.0,
                sent: None,
                seq: 0,
                closed: false,
            }),
            polling: AtomicBool::new(false),
            poll: Mutex::default(),
            ai: OnceLock::new(),
            on_run: OnceLock::new(),
        }))
    }

    /// The AI the mishear repair calls (`mishear_ai`); set once, before the first Start.
    pub fn set_ai(&self, ai: Ai) {
        let _ = self.0.ai.set(ai);
    }

    /// Set once: told while the runner is held, so it must not call back into this controller.
    pub fn on_run(&self, f: OnRun) {
        let _ = self.0.on_run.set(f);
    }

    fn told(&self, run: Run) {
        if let Some(f) = self.0.on_run.get() {
            f(run);
        }
    }

    /// Why a line cannot be read into the meeting now (`app.py` `replay_ready`), from the window's state alone.
    fn replay_off(inner: &Inner) -> Option<&'static str> {
        let d = &inner.cfg.speak;
        if !(inner.active && d.enabled && inner.watch.state[1] == crate::watch::ON) {
            Some(NOT_SPEAKING)
        } else if d.mode == "real" {
            Some(REAL_VOICE)
        } else if d.voice_out == "none" {
            Some(NO_VOICE_OUT)
        } else {
            None
        }
    }

    /// Reads a transcript line into the meeting with the Speak voice, if it can be now (`_replay_send`); answered by
    /// a `replayed` event.
    pub fn replay(&self, text: &str, lang: &str, token: ReplayToken) -> Result<(), String> {
        let mut runner = lock(&self.0.runner);
        if let Some(why) = Self::replay_off(&lock(&self.0.inner)) {
            return Err(why.into());
        }
        if !runner.running(Direction::Speak) {
            return Err(NOT_SPEAKING.into());
        }
        runner.replay(Direction::Speak, text, lang, token)
    }

    fn now(&self) -> f64 {
        (self.0.clock)()
    }

    /// The events of a run: the window's state first, then the webview and the log.
    fn on_event(&self) -> OnEvent {
        let weak: Weak<Shared> = Arc::downgrade(&self.0);
        let sink = self.0.sink.clone();
        Arc::new(move |dir, event: Event| {
            if let Some(shared) = weak.upgrade() {
                let live = Live(shared);
                let changed = {
                    let now = live.now();
                    let mut inner = lock(&live.0.inner);
                    !inner.closed && inner.watch.event(dir, &event, now)
                };
                if changed {
                    live.publish();
                }
            }
            sink(dir, event);
        })
    }

    fn status_of(&self, inner: &Inner) -> LiveStatus {
        let w = &inner.watch;
        let elapsed_s = if inner.active {
            self.now() - inner.run_started
        } else {
            inner.run_elapsed
        };
        let quiet = |d: Direction| {
            w.quiet[slot(d)].then(|| Problem {
                kind: "no_audio",
                dir: dir_name(d),
                text: quiet_text(&inner.cfg, d),
            })
        };
        LiveStatus {
            mode: self.0.mode,
            active: inner.active,
            paused: inner.paused,
            listen: if inner.cfg.listen.enabled || w.state[0] == crate::watch::ERROR {
                w.state[0]
            } else {
                crate::watch::OFF
            },
            speak: if inner.cfg.speak.enabled || w.state[1] == crate::watch::ERROR {
                w.state[1]
            } else {
                crate::watch::OFF
            },
            elapsed_s: elapsed_s.max(0.0),
            error: w.error.clone(),
            no_audio: quiet(Direction::Listen),
            no_signal: quiet(Direction::Speak),
            note: w.note.clone(),
            replay_off: Self::replay_off(inner).map(str::to_string),
            replay_lang: inner.cfg.speak.dst.clone(),
            seq: inner.seq,
        }
    }

    pub fn status(&self) -> LiveStatus {
        self.status_of(&lock(&self.0.inner))
    }

    /// Tells the window when something other than the clock changed.
    fn publish(&self) {
        let status = {
            let mut inner = lock(&self.0.inner);
            let status = self.status_of(&inner);
            let same = inner.sent.as_ref().is_some_and(|s| {
                LiveStatus {
                    elapsed_s: status.elapsed_s,
                    seq: status.seq,
                    ..s.clone()
                } == status
            });
            if same {
                return;
            }
            inner.seq += 1;
            let status = LiveStatus {
                seq: inner.seq,
                ..status
            };
            inner.sent = Some(status.clone());
            status
        };
        (self.0.on_status)(status);
    }

    pub fn config(&self) -> MainConfig {
        let inner = lock(&self.0.inner);
        let c = &inner.cfg;
        let card = |d: &DirCfg| DirConfig {
            enabled: d.enabled,
            src: d.src.clone(),
            dst: d.dst.clone(),
            source: d.source.clone(),
            device: d.device.clone(),
            mode: d.mode.clone(),
            captions: d.captions,
            voice: d.voice,
            voice_out: d.voice_out.clone(),
            quick_langs: d.quick_langs.clone(),
        };
        let ptt = PTT_KEYS
            .iter()
            .find(|(n, _, _)| *n == c.speak.ptt_key)
            .or_else(|| PTT_KEYS.iter().find(|(n, _, _)| *n == "RCTRL"))
            .map_or(String::new(), |(_, label, _)| (*label).to_string());
        MainConfig {
            listen: card(&c.listen),
            speak: card(&c.speak),
            ptt_label: ptt,
            profile: c.current_profile.clone(),
            run_hotkey: c.run_hotkey.clone(),
        }
    }

    /// The settings as the session holds them now.
    pub fn settings(&self) -> Settings {
        lock(&self.0.inner).cfg.clone()
    }

    /// Settings changed in the settings window: kept for the next start, the voices' and your own voice's taken at
    /// once (`app.py` `set_speed`, `set_voice_per_speaker`, `set_own_voice`…). `restart`: the directions running
    /// start again with them (`restart_later`); `system`: the apps' devices follow at once (`set_cable_auto`).
    pub fn update(&self, change: impl FnOnce(&mut Settings), restart: bool, system: bool) {
        {
            let mut runner = lock(&self.0.runner);
            let mut ops = lock(&self.0.ops);
            let mut inner = lock(&self.0.inner);
            change(&mut inner.cfg);
            Self::retune(&inner);
            if restart && inner.active {
                for dir in DIRS {
                    if dir_cfg(&inner.cfg, dir).enabled && runner.running(dir) {
                        self.start_dir(&mut runner, &mut ops, &mut inner, dir);
                    }
                }
            }
        }
        self.retune_own();
        if system {
            self.update_system(true);
        }
        self.publish();
    }

    /// A profile's settings in place of these (`app.py` `_load_cfg`); refused while translating.
    pub fn load(&self, new: Settings) -> Result<(), String> {
        {
            let mut inner = lock(&self.0.inner);
            if inner.active {
                return Err("Dừng dịch trước khi đổi hồ sơ.".into());
            }
            inner.cfg = new;
            Self::retune(&inner);
        }
        self.retune_own();
        self.publish();
        Ok(())
    }

    // The running voices take the settings now; their languages stay as the run set them.
    fn retune(inner: &Inner) {
        for dir in DIRS {
            let want = voice_of(&inner.cfg, dir);
            let mut v = lock(&inner.voices[slot(dir)]);
            v.voice = want.voice;
            v.tts_speed = want.tts_speed;
            v.voice_per_speaker = want.voice_per_speaker;
            v.voice_by_gender = want.voice_by_gender;
            v.overlap = want.overlap;
        }
    }

    fn retune_own(&self) {
        let cfg = self.settings();
        let mut own = lock(&self.0.own);
        own.volume = cfg.own_volume;
        own.auto_level = cfg.own_auto_level;
        own.reduce_room = cfg.own_reduce_room;
    }

    /// The Listen sources and the mics (`app.py` `refresh_sources`, `_cables`, the device boxes).
    pub fn devices(&self) -> Result<DeviceList, String> {
        let audio = &self.0.audio;
        let devices = audio.devices().map_err(|e| e.to_string())?;
        let (source, voice_out) = {
            let inner = lock(&self.0.inner);
            (
                inner.cfg.listen.source.clone(),
                inner.cfg.speak.voice_out.clone(),
            )
        };
        let mut sources = Vec::new();
        if audio.supports(CaptureKind::System) {
            sources.push(Choice {
                value: "system".into(),
                label: "Toàn bộ âm thanh hệ thống".into(),
            });
        } else {
            sources.push(Choice {
                value: "system".into(),
                label: "Âm thanh loa mặc định".into(),
            });
        }
        if audio.supports(CaptureKind::App) {
            let mut apps = audio.running_apps().unwrap_or_default();
            if let Some(exe) = source.strip_prefix("app:")
                && !apps.iter().any(|a| a.eq_ignore_ascii_case(exe))
            {
                apps.push(exe.to_string());
            }
            for exe in apps {
                sources.push(Choice {
                    label: format!("Ứng dụng: {}", app_name(&exe)),
                    value: format!("app:{exe}"),
                });
            }
        }
        let voice_out_name = audio
            .device_name(DeviceKind::Out, Some(&voice_out))
            .ok()
            .filter(|_| voice_out != "none");
        let taken = voice_out_name
            .as_deref()
            .filter(|n| is_virtual_mic(n))
            .map(cable_key);
        for m in &devices.mic {
            if is_virtual_mic(m)
                && m.to_lowercase().contains("output")
                && taken.as_deref() != Some(cable_key(m).as_str())
            {
                sources.push(Choice {
                    value: format!("cable:{m}"),
                    label: format!("Cable: {m}"),
                });
            }
        }
        if let Some(cable) = source.strip_prefix("cable:")
            && !sources.iter().any(|c| c.value == source)
        {
            sources.push(Choice {
                value: source.clone(),
                label: format!("Cable: {cable}"),
            });
        }
        let mut mics = vec![Choice {
            value: String::new(),
            label: "Mặc định của Windows".into(),
        }];
        mics.extend(devices.mic.iter().map(|m| Choice {
            value: m.clone(),
            label: m.clone(),
        }));
        let outs = devices
            .out
            .iter()
            .map(|o| Choice {
                value: o.clone(),
                label: o.clone(),
            })
            .collect();
        Ok(DeviceList {
            sources,
            mics,
            outs,
            voice_out_found: voice_out_name.is_some(),
        })
    }

    /// The plan of a direction from the choices now (`app.py` `plan`).
    fn plan(&self, inner: &Inner, ops: Option<&Ops>, dir: Direction) -> Plan {
        let cfg = &inner.cfg;
        let d = dir_cfg(cfg, dir);
        let listen = dir == Direction::Listen;
        let audio = &self.0.audio;
        let (capture, device) = if !listen {
            ("mic", (!d.device.is_empty()).then(|| d.device.clone()))
        } else if let Some(cable) = d.source.strip_prefix("cable:") {
            ("cable", Some(cable.to_string()))
        } else if let Some(exe) = d.source.strip_prefix("app:")
            && audio.supports(CaptureKind::App)
        {
            ("app", Some(exe.to_string()))
        } else if audio.supports(CaptureKind::System) {
            ("system", None)
        } else {
            ("loopback", None)
        };
        let mut p = Plan::new(&d.src, &d.dst, capture, device.as_deref(), &d.voice_out);
        p.voice_name = voice_names(cfg, dir);
        p.terms = Some(split_terms(&cfg.terms)).filter(|t| !t.is_empty());
        p.translation_terms =
            Some(parse_translation_terms(&cfg.translation_terms)).filter(|t| !t.is_empty());
        p.live = inner.voices[slot(dir)].clone();
        p.catch_up = cfg.catch_up;
        if !listen && d.mode == "key" {
            let (key, down) = (d.ptt_key.clone(), self.0.key_down.clone());
            p.ptt = Some(Arc::new(move || down(&key)));
        }
        p.voice_gain = d.voice_volume;
        p.own = Some(self.0.own.clone());
        p.passthrough = !listen && d.mode == "key";
        p.own_voice = !listen && d.mode == "real";
        let input = d.input_volume;
        let input: mt_engine::session::Gain = Arc::new(move || input);
        match ops {
            Some(ops) => {
                p.capture_gain = Some(if listen {
                    listen_gain(ops.original.level(), input, capture)
                } else {
                    input
                });
                p.original = Some(ops.original.cable_level());
            }
            None => p.capture_gain = Some(input),
        }
        p.finalize_pause = if listen && cfg.fast_finalize {
            FINALIZE_PAUSE
        } else {
            0.0
        };
        p.translate = d.translate || !listen;
        p.diarize = listen;
        if cfg.mishear_ai
            && let Some(ai) = self.0.ai.get()
        {
            let fix = mishear::repair(ai.env.clone(), ai.clock.clone(), ai.proxies.clone());
            let clock = self.0.clock.clone();
            p.repair = Some(Repair::new(fix, &d.dst, Box::new(move || clock())));
        }
        p
    }

    fn start_dir(
        &self,
        runner: &mut Box<dyn Runner>,
        ops: &mut Option<Ops>,
        inner: &mut Inner,
        dir: Direction,
    ) {
        if dir == Direction::Speak
            && let Some(ops) = ops.as_mut()
        {
            ops.idle.close(); // the Speak direction takes the cable over
        }
        let plan = self.plan(inner, ops.as_ref(), dir);
        let dst = if plan.translate {
            plan.dst.clone()
        } else {
            "orig".into()
        };
        self.told(Run::Langs(dir, plan.src.clone(), dst));
        let started = runner.start(dir, plan);
        let now = self.now();
        inner.watch.starting(dir, now);
        if let Err(text) = started {
            inner.watch.event(dir, &Event::Error(text), now);
        }
    }

    /// A direction stopped by the app; its run ends on its own, without the caller waiting.
    fn stop_dir(runner: &mut Box<dyn Runner>, inner: &mut Inner, dir: Direction) {
        runner.stop(dir);
        inner.watch.stopped(dir);
    }

    /// Start (`toggle_run`): a new run of every direction switched on, with the key read now.
    pub fn start(&self) -> Result<LiveStatus, String> {
        {
            let mut runner = lock(&self.0.runner);
            {
                let inner = lock(&self.0.inner);
                if inner.closed || inner.active || inner.paused {
                    return Ok(self.status_of(&inner));
                }
                if !(inner.cfg.listen.enabled || inner.cfg.speak.enabled) {
                    return Err("Hãy bật ít nhất một chiều (Nghe hoặc Nói).".into());
                }
            }
            // a previous run's last events may still arrive while it closes: nothing else is locked
            runner.close();
            runner.open((self.0.key)(), self.on_event())?;
            self.told(Run::Open(runner.echo_guard()));
            let mut ops = lock(&self.0.ops);
            let mut inner = lock(&self.0.inner);
            inner.active = true;
            inner.watch = Watch::new();
            inner.run_started = self.now();
            inner.run_elapsed = 0.0;
            for dir in DIRS {
                if dir_cfg(&inner.cfg, dir).enabled {
                    self.start_dir(&mut runner, &mut ops, &mut inner, dir);
                }
            }
        }
        self.update_system(true);
        self.publish();
        Ok(self.status())
    }

    /// Stop: both directions stopped and closed, the meeting app's volume and the apps' devices put back.
    pub fn stop(&self) -> LiveStatus {
        self.halt();
        self.status()
    }

    fn halt(&self) {
        {
            let mut runner = lock(&self.0.runner);
            {
                let mut inner = lock(&self.0.inner);
                if inner.active {
                    inner.run_elapsed = self.now() - inner.run_started;
                }
                inner.active = false;
                inner.paused = false;
                inner.watch.stop_wanted = false;
                for dir in DIRS {
                    Self::stop_dir(&mut runner, &mut inner, dir);
                }
            }
            // the runs end (and their last events arrive) without the window's state locked
            runner.close();
            self.told(Run::Close);
        }
        self.update_system(true);
        self.publish();
    }

    /// Pause or go on (`toggle_pause`): paused, nothing runs and the volume is put back; the timer goes on after it.
    pub fn pause(&self) -> Result<LiveStatus, String> {
        {
            let mut runner = lock(&self.0.runner);
            let mut ops = lock(&self.0.ops);
            let mut inner = lock(&self.0.inner);
            if inner.active {
                inner.active = false;
                inner.paused = true;
                inner.run_elapsed = self.now() - inner.run_started;
                for dir in DIRS {
                    Self::stop_dir(&mut runner, &mut inner, dir);
                }
                drop(inner);
                self.told(Run::Pause);
            } else if inner.paused {
                if !(inner.cfg.listen.enabled || inner.cfg.speak.enabled) {
                    return Err("Hãy bật ít nhất một chiều (Nghe hoặc Nói) rồi tiếp tục.".into());
                }
                inner.active = true;
                inner.paused = false;
                inner.run_started = self.now() - inner.run_elapsed;
                inner.watch.error = None;
                for dir in DIRS {
                    if dir_cfg(&inner.cfg, dir).enabled {
                        self.start_dir(&mut runner, &mut ops, &mut inner, dir);
                    }
                }
            } else {
                return Err("Chưa bắt đầu dịch: bấm Bắt đầu trước.".into());
            }
        }
        self.update_system(true);
        self.publish();
        Ok(self.status())
    }

    /// The error shown is put away (the key was replaced outside the app, for one).
    pub fn dismiss(&self) -> LiveStatus {
        {
            let mut inner = lock(&self.0.inner);
            inner.watch.error = None;
            for state in inner.watch.state.iter_mut() {
                if *state == crate::watch::ERROR {
                    *state = crate::watch::OFF;
                }
            }
        }
        self.publish();
        self.status()
    }

    /// One choice of a card changed (`app.py` `set_dir`, `set_source`); applied at once while running.
    pub fn set(&self, change: &Change) -> Result<MainConfig, String> {
        let dir = match change.dir.as_str() {
            "listen" => Direction::Listen,
            "speak" => Direction::Speak,
            other => return Err(format!("không có chiều “{other}”")),
        };
        let text = || {
            change
                .value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("{}: cần một chuỗi", change.key))
        };
        let flag = || {
            change
                .value
                .as_bool()
                .ok_or_else(|| format!("{}: cần đúng hoặc sai", change.key))
        };
        let mut force = false;
        {
            let mut runner = lock(&self.0.runner);
            let mut ops = lock(&self.0.ops);
            let mut inner = lock(&self.0.inner);
            let active = inner.active;
            let restart;
            match change.key.as_str() {
                "enabled" => {
                    let on = flag()?;
                    dir_cfg_mut(&mut inner.cfg, dir).enabled = on;
                    if active && on {
                        self.start_dir(&mut runner, &mut ops, &mut inner, dir);
                    } else if active {
                        Self::stop_dir(&mut runner, &mut inner, dir);
                    }
                    restart = false;
                    force = true;
                }
                "src" | "dst" => {
                    let lang = text()?;
                    if lang.is_empty() {
                        return Err("chưa chọn ngôn ngữ".into());
                    }
                    let d = dir_cfg_mut(&mut inner.cfg, dir);
                    if change.key == "src" {
                        d.src = lang;
                    } else {
                        d.dst = lang;
                    }
                    let langs = (d.src.clone(), d.dst.clone());
                    let real = dir == Direction::Speak && d.mode == "real";
                    if active && runner.running(dir) && !real {
                        // no restart: the run moves to a connection in the new languages, the voice keeps going
                        lock(&inner.voices[slot(dir)]).langs = Some(langs);
                        restart = false;
                    } else {
                        restart = true;
                    }
                }
                "source" if dir == Direction::Listen => {
                    inner.cfg.listen.source = text()?;
                    if let Some(ops) = ops.as_mut() {
                        ops.routing.retry();
                    }
                    restart = true;
                    force = true;
                }
                "device" if dir == Direction::Speak => {
                    inner.cfg.speak.device = text()?;
                    restart = true;
                    force = true;
                }
                "voice_out" => {
                    dir_cfg_mut(&mut inner.cfg, dir).voice_out = text()?;
                    restart = true;
                    // Speak's cable takes the apps' mic with it (`set_device`)
                    force = dir == Direction::Speak;
                }
                "mode" if dir == Direction::Speak => {
                    let mode = text()?;
                    if !mt_core::settings::SPEAK_MODES.contains(&mode.as_str()) {
                        return Err(format!("không có chế độ “{mode}”"));
                    }
                    if mode != "real" {
                        inner.cfg.speak.last_mode = mode.clone();
                    }
                    inner.cfg.speak.mode = mode;
                    restart = true;
                    force = true;
                }
                "captions" => {
                    dir_cfg_mut(&mut inner.cfg, dir).captions = flag()?;
                    restart = false;
                }
                "voice" if dir == Direction::Listen => {
                    let on = flag()?;
                    inner.cfg.listen.voice = on;
                    lock(&inner.voices[0]).voice = on;
                    restart = false;
                }
                other => return Err(format!("không đổi được “{other}” ở chiều {}", change.dir)),
            }
            if restart && active && dir_cfg(&inner.cfg, dir).enabled {
                self.start_dir(&mut runner, &mut ops, &mut inner, dir);
            }
        }
        if force {
            self.update_system(true);
        }
        self.publish();
        Ok(self.config())
    }

    /// The meeting app's volume, the apps' devices and your own voice into the cable, as the state asks now
    /// (`app.py` `_update_original`, `_update_routing`, `_update_idle_voice`); `force` skips their rate limits.
    fn update_system(&self, force: bool) {
        let runner = lock(&self.0.runner);
        let mut guard = lock(&self.0.ops);
        let Some(ops) = guard.as_mut() else {
            return;
        };
        let (cfg, active, paused, state) = {
            let inner = lock(&self.0.inner);
            if inner.closed {
                return;
            }
            (
                inner.cfg.clone(),
                inner.active,
                inner.paused,
                inner.watch.state,
            )
        };
        let speaking = runner.speaking(Direction::Listen);
        let speak_running = runner.running(Direction::Speak);
        drop(runner);
        let now = self.now();
        let l = Listening {
            active,
            paused,
            enabled: cfg.listen.enabled,
            source: &cfg.listen.source,
            state: state[0],
            original_volume: cfg.original_volume,
            duck_only: cfg.duck_only,
            cable_auto: cfg.cable_auto,
        };
        let s = Speaking {
            active,
            paused,
            enabled: cfg.speak.enabled,
            voice_out: &cfg.speak.voice_out,
            device: &cfg.speak.device,
            state: state[1],
            mode: &cfg.speak.mode,
            dst: &cfg.speak.dst,
            mic_auto: cfg.mic_auto,
        };
        let mut notes = Vec::new();
        if let Some(e) = ops.original.update(&l, speaking, now, force) {
            notes.push(Note {
                text: e,
                error: true,
            });
        }
        for routed in [
            ops.routing.update(&l, now, force),
            ops.mic.update(&s, now, force),
        ]
        .into_iter()
        .flatten()
        {
            notes.push(match routed {
                Ok(text) => Note { text, error: false },
                Err(text) => Note { text, error: true },
            });
        }
        if let Some(e) = ops.idle.update(&s, speak_running) {
            notes.push(Note {
                text: e,
                error: true,
            });
        }
        drop(guard);
        // a failure is not hidden by a later line that something went well
        let shown = match notes.iter().rposition(|n| n.error) {
            Some(i) => Some(notes.swap_remove(i)),
            None => notes.pop(),
        };
        if let Some(note) = shown {
            lock(&self.0.inner).watch.note = Some(note);
            self.publish();
        }
    }

    /// The poll: a refused key, or a run with nothing more to come (a replay at its end), stops everything; then
    /// the silence hints, then the system's side.
    pub fn tick(&self) {
        let ended = lock(&self.0.runner).ended();
        let (stop, changed) = {
            let now = self.now();
            let mut inner = lock(&self.0.inner);
            if inner.closed {
                return;
            }
            let changed = inner.active && inner.watch.tick(now);
            (inner.watch.stop_wanted || (ended && inner.active), changed)
        };
        if stop {
            self.halt();
            return;
        }
        if changed {
            self.publish();
        }
        self.update_system(false);
    }

    /// Runs [`Live::tick`] every [`POLL_EVERY`] on a thread of its own until [`Live::shutdown`].
    pub fn spawn_poll(&self) {
        if self.0.polling.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        let spawned = thread::Builder::new()
            .name("live-poll".into())
            .spawn(move || {
                loop {
                    thread::sleep(POLL_EVERY);
                    let Some(shared) = weak.upgrade() else {
                        return;
                    };
                    if !shared.polling.load(Ordering::SeqCst) {
                        return;
                    }
                    Live(shared).tick();
                }
            });
        match spawned {
            Ok(h) => *lock(&self.0.poll) = Some(h),
            Err(e) => eprintln!("[live] poll not started: {e}"),
        }
    }

    /// The app quits (`app.py` `quit`): translating stops, and the volume, the apps' speakers and mics are put back
    /// before the session closes; nothing runs after it.
    pub fn shutdown(&self) {
        self.0.polling.store(false, Ordering::SeqCst);
        if let Some(h) = lock(&self.0.poll).take() {
            let _ = h.join();
        }
        let mut runner = lock(&self.0.runner);
        {
            let mut ops = lock(&self.0.ops);
            {
                let mut inner = lock(&self.0.inner);
                if inner.closed {
                    return;
                }
                inner.closed = true;
                if inner.active {
                    inner.run_elapsed = self.now() - inner.run_started;
                }
                inner.active = false;
                inner.paused = false;
            }
            for dir in DIRS {
                runner.stop(dir);
            }
            if let Some(ops) = ops.as_mut() {
                for (what, done) in [
                    ("volume", ops.original.restore().map(|_| Vec::new())),
                    ("route", ops.routing.restore()),
                    ("mic route", ops.mic.restore()),
                ] {
                    if let Err(e) = done {
                        eprintln!("[live] {what} not put back: {e}");
                    }
                }
                ops.idle.close();
            }
        }
        runner.close();
        self.told(Run::Close);
    }
}

/// The silence hint of a direction, in the words of the approved window.
fn quiet_text(cfg: &Settings, dir: Direction) -> String {
    let secs = mt_engine::session::SILENT_HINT_S;
    if dir == Direction::Speak {
        return format!(
            "Micro chưa có tín hiệu nào trong {secs} giây. Kiểm tra micro đang bật, hoặc đổi micro."
        );
    }
    let src = &cfg.listen.source;
    if let Some(cable) = src.strip_prefix("cable:") {
        return format!(
            "Cáp ảo chưa có âm thanh nào trong {secs} giây. Đặt đầu ra của ứng dụng họp là “{}”.",
            mt_platform::device::cable_input(cable)
        );
    }
    let who = match src.strip_prefix("app:") {
        Some(exe) => app_name(exe).to_string(),
        None => "Máy tính".to_string(),
    };
    format!(
        "{who} chưa phát tiếng nào trong {secs} giây. Kiểm tra cuộc họp đang có tiếng, hoặc đổi nguồn."
    )
}
