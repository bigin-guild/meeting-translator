//! `Session` and a direction's run (`session.Session`, `_run`): capture, Soniox, the voice on its player, and the
//! events of the contract, on a runtime of its own as Python's loop thread.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread;
use std::time::Duration;

use futures_util::{FutureExt, StreamExt, stream};
use mt_core::echoguard::EchoGuard;
use mt_core::events::{Direction, Event, Played, ReplayToken, Replayed};
use mt_core::voices::Voices;
use mt_dsp::echo::Reference;
use mt_dsp::{OwnVoice, Pacing, Player, Sink, Translating};
use mt_platform::device::{cable_input, cable_key, same_device};
use mt_platform::process::MEETING_APPS;
use mt_platform::{
    AppVolume, AudioCapture, AudioOutput, CaptureSource, Closed, DeviceKind, Level, OutputStream,
    Passthrough, RaiseOwn, Relay,
};
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::sources::{Captures, cancel_echo, captured};
use super::{
    Audio, Cancel, Clock, FALLBACK_EVERY_S, FALLBACK_NEED, FOLLOW_EVERY_S, Gain, LOUD_RMS,
    METER_EVERY_S, OnDemand, Plan, Recorder, SELF_ECHO_TAIL_S, SelfEchoFilter, Utterance,
    VoiceRecorder, WATCH_EVERY_S, WATCH_NEED, amplified, app_playing, cable_level_notes,
    cable_watch, finalize_on_pause, finish, follow_default, mark_finalize, metered, on_demand,
    own_voice_gate, recorded, with_fallback,
};
use crate::ApiKey;
use crate::soniox::Repair;
use crate::soniox::client::{AudioError, Count, Meter, Options, Server};
use crate::soniox::speak::{
    Echo, Emit, Flush, Line, Live, OnTokens, PitchSource, ReplayOnce, Replayers, SPEAK_STOPPED,
    Speak, replay, replay_once, speak,
};
use crate::soniox::tts::{OUT_RATE, Tts, TtsServer};

/// `on_event(direction, event)`, called from the session's thread and the player's.
pub type OnEvent = Arc<dyn Fn(Direction, Event) + Send + Sync>;

const OWN_VOICE_NEEDS_OUT: &str =
    "Giọng thật cần chọn nơi phát (CABLE Input) ở tab Thiết bị, mục “Phát giọng dịch vào”.";
/// How long `shutdown` waits for the runs to close what they opened.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);
const NOT_RUNNING: &str =
    "Chiều Nói không chạy, hoặc chưa chọn nơi phát giọng dịch (tab Thiết bị).";
/// How long a run's cleanup waits for its captures to close their devices (a read takes about 100 ms).
const CAPTURE_CLOSE_WAIT: Duration = Duration::from_secs(2);

type OpenRelay = Arc<dyn Fn(&str, Option<&str>, Level) -> mt_platform::Result<Relay> + Send + Sync>;
/// (mic, out, closed, own, clock)
type OpenPassthrough = Arc<
    dyn Fn(
            Option<&str>,
            Option<&str>,
            Closed,
            Arc<Mutex<OwnVoice>>,
            Clock,
        ) -> mt_platform::Result<Passthrough>
        + Send
        + Sync,
>;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a session needs of the operating system: audio in and out, the mixer, and the relay of a cable.
#[derive(Clone)]
pub struct Platform {
    capture: Arc<dyn AudioCapture>,
    output: Arc<dyn AudioOutput>,
    volume: Arc<Mutex<dyn AppVolume>>,
    open_relay: OpenRelay,
    open_passthrough: OpenPassthrough,
}

impl Platform {
    /// `raise_own` is the relay's (`volume.raise_own`).
    pub fn new<A: AudioCapture + AudioOutput + 'static>(
        audio: Arc<A>,
        volume: Arc<Mutex<dyn AppVolume>>,
        raise_own: RaiseOwn,
    ) -> Platform {
        let (relay_audio, pass_audio) = (audio.clone(), audio.clone());
        Platform {
            capture: audio.clone(),
            output: audio,
            volume,
            open_relay: Arc::new(move |cable, out, level| {
                Relay::open(relay_audio.clone(), cable, out, level, raise_own.clone())
            }),
            open_passthrough: Arc::new(move |mic, out, closed, own, clock| {
                Passthrough::open(&*pass_audio, mic, out, closed, 1.0, own, clock)
            }),
        }
    }

    pub(super) fn passthrough(
        &self,
        mic: Option<&str>,
        out: &str,
        own: Arc<Mutex<OwnVoice>>,
        clock: Clock,
    ) -> mt_platform::Result<Passthrough> {
        (self.open_passthrough)(mic, Some(out), Arc::new(|| false), own, clock)
    }
}

struct Ctx {
    api_key: ApiKey,
    stt: Server,
    tts: TtsServer,
    platform: Platform,
    clock: Clock,
    on_event: OnEvent,
    /// What the Listen direction recognized: the Speak direction drops it when the mic hears it again.
    echo_guard: Arc<EchoGuard>,
    /// Lines read outside `speak`, of either direction: one at a time.
    replay_lock: tokio::sync::Mutex<()>,
    answers: Answers,
}

/// What a line read again needs of a direction's run while its voice may play (Python's `plans`, `players` and
/// `replay_tts`).
#[derive(Clone)]
struct Replay {
    live: Arc<Mutex<Live>>,
    voice: String,
    /// The run's `speak` that takes lines, when one runs.
    replayers: Replayers,
    /// Push-to-talk: the connection kept open for lines read between presses.
    warm: Option<Arc<Tts>>,
    /// Onto the direction's player (`_replay_emit`).
    emit: Emit,
}

struct Run {
    cancel: Cancel,
    task: JoinHandle<()>,
}

/// Runs the two directions in the background; every call may come from any thread.
pub struct Session {
    ctx: Arc<Ctx>,
    handle: Handle,
    runs: Mutex<[Option<Run>; 2]>,
    // each direction's voice while it may play: an old run clears it only when it ends, before the next run opens its
    // own (Python's `players`)
    players: [Arc<Mutex<Option<Player>>>; 2],
    replays: [Arc<Mutex<Option<Replay>>>; 2],
    stop: Mutex<Option<oneshot::Sender<()>>>,
    thread: Mutex<Option<thread::JoinHandle<()>>>,
    thread_id: thread::ThreadId,
}

fn slot(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

impl Session {
    pub fn new(
        api_key: &str,
        stt: Server,
        tts: TtsServer,
        platform: Platform,
        clock: Clock,
        on_event: OnEvent,
    ) -> io::Result<Session> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let handle = rt.handle().clone();
        let (stop, stopped) = oneshot::channel::<()>();
        let thread = thread::Builder::new()
            .name("session".into())
            .spawn(move || {
                rt.block_on(async {
                    let _ = stopped.await;
                });
                rt.shutdown_timeout(Duration::from_secs(1));
            })?;
        let thread_id = thread.thread().id();
        Ok(Session {
            thread_id,
            ctx: Arc::new(Ctx {
                api_key: api_key.into(),
                stt,
                tts,
                platform,
                clock,
                answers: Answers {
                    asked: Arc::default(),
                    on_event: on_event.clone(),
                },
                on_event,
                echo_guard: Arc::default(),
                replay_lock: tokio::sync::Mutex::new(()),
            }),
            handle,
            runs: Mutex::default(),
            players: Default::default(),
            replays: Default::default(),
            stop: Mutex::new(Some(stop)),
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Starts a direction with `plan`; a run of it still going is stopped first and closes its devices before the new
    /// one opens them.
    pub fn start(&self, dir: Direction, plan: Plan) {
        // languages switched to while running are the plan's own now
        lock(&plan.live).langs = Some((plan.src.clone(), plan.dst.clone()));
        let mut runs = lock(&self.runs);
        let previous = runs[slot(dir)].take().map(|old| {
            old.cancel.cancel();
            old.task
        });
        let cancel = Cancel::new();
        let task = self.handle.spawn(run(
            self.ctx.clone(),
            dir,
            plan,
            previous,
            cancel.clone(),
            self.players[slot(dir)].clone(),
            self.replays[slot(dir)].clone(),
        ));
        runs[slot(dir)] = Some(Run { cancel, task });
    }

    pub fn stop(&self, dir: Direction) {
        if let Some(r) = &lock(&self.runs)[slot(dir)] {
            r.cancel.cancel();
        }
    }

    /// The translated voice of this direction is playing now.
    pub fn speaking(&self, dir: Direction) -> bool {
        lock(&self.players[slot(dir)])
            .as_ref()
            .is_some_and(Player::active)
    }

    /// Reads `text` into the meeting in `lang` with this direction's voice, after the sentence being read; answered by
    /// `replayed`.
    pub fn replay(&self, dir: Direction, text: &str, lang: &str, token: ReplayToken) {
        let target = if self.running(dir) {
            lock(&self.replays[slot(dir)]).clone()
        } else {
            None
        };
        let line = Line {
            text: text.into(),
            lang: lang.into(),
            token,
        };
        let ctx = self.ctx.clone();
        // every event on the session's thread, as Python's `call_soon_threadsafe`: the caller's own handler is never
        // re-entered. Handing the line to a running worker says nothing, so it is done here, in order.
        let Some(target) = target else {
            self.handle.spawn(async move {
                let error = NOT_RUNNING.into();
                let token = line.token;
                (ctx.on_event)(dir, Event::Replayed(Replayed::Failed { token, error }));
            });
            return;
        };
        // answered once, by whoever reads it, or when its reader ends without answering (a worker stopped while
        // reading it, the session shut down): the window never waits for it forever
        let mut pending = ctx.answers.ask(dir, line.token.clone());
        let ended = target.replayers.replay_until_ended(line.clone());
        self.handle.spawn(async move {
            match ended {
                Some(ended) => {
                    tokio::select! {
                        _ = ended => {}
                        _ = &mut pending.answered => {}
                    }
                }
                // push-to-talk between presses: nothing is reading
                None => replay_alone(&ctx, target, line).await,
            }
            drop(pending);
        });
    }

    /// The fastest catch-up tempo of every voice playing now.
    pub fn set_catch_up(&self, value: f64) {
        for p in &self.players {
            if let Some(p) = lock(p).as_ref() {
                p.set_max_speed(value);
            }
        }
    }

    /// The translated-voice volume of this direction (1.0 = as synthesized).
    pub fn set_voice_gain(&self, dir: Direction, value: f64) {
        if let Some(p) = lock(&self.players[slot(dir)]).as_ref() {
            p.set_gain(value);
        }
    }

    /// The guard the Listen direction feeds and the Speak direction asks, for the transcript and the echo gate.
    pub fn echo_guard(&self) -> Arc<EchoGuard> {
        self.ctx.echo_guard.clone()
    }

    pub fn running(&self, dir: Direction) -> bool {
        lock(&self.runs)[slot(dir)]
            .as_ref()
            .is_some_and(|r| !r.task.is_finished())
    }

    /// Stops both directions, waits up to 5 s for them to close what they opened, and ends the session's thread.
    /// Called from an event (the session's own thread) it does not wait: what the runs opened is closed as the
    /// runtime drops them.
    pub fn shutdown(&self) {
        let Some(stop) = lock(&self.stop).take() else {
            return;
        };
        let tasks: Vec<JoinHandle<()>> = lock(&self.runs)
            .iter_mut()
            .filter_map(Option::take)
            .map(|r| {
                r.cancel.cancel();
                r.task
            })
            .collect();
        if thread::current().id() == self.thread_id {
            let _ = stop.send(());
            return;
        }
        let (done, all_done) = std::sync::mpsc::channel();
        self.handle.spawn(async move {
            for t in tasks {
                let _ = t.await;
            }
            let _ = done.send(());
        });
        let _ = all_done.recv_timeout(SHUTDOWN_WAIT);
        let _ = stop.send(());
        if let Some(t) = lock(&self.thread).take() {
            let _ = t.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A line read while no `speak` takes lines: on the connection the run keeps open for it, else on one of its own (a new
/// one each time costs about 1 s more, measured 2026-11-28).
async fn replay_alone(ctx: &Ctx, target: Replay, line: Line) {
    let _one = ctx.replay_lock.lock().await;
    let live = lock(&target.live).clone();
    let token = line.token.clone();
    let done = match &target.warm {
        Some(tts) => replay(tts, &live, &target.emit, line).await,
        None => {
            let cfg = ReplayOnce {
                tts: ctx.tts.clone(),
                api_key: ctx.api_key.clone(),
                voice: target.voice.clone(),
                clock: ctx.clock.clone(),
            };
            replay_once(cfg, &live, line, Box::new(NoMeter), target.emit.clone()).await
        }
    };
    if let Err(e) = done {
        let error = e.to_string();
        (target.emit)(Event::Replayed(Replayed::Failed { token, error }));
    }
}

/// The lines asked for and not answered yet. `replayed` goes to `on_event` itself, also after its run's `stopped`
/// (as Python), and once per line: a second answer is dropped.
#[derive(Clone)]
struct Answers {
    asked: Arc<Mutex<Vec<Asked>>>,
    on_event: OnEvent,
}

/// A line asked for, and who waits for its answer.
type Asked = (Direction, ReplayToken, oneshot::Sender<()>);

impl Answers {
    fn ask(&self, dir: Direction, token: ReplayToken) -> Pending {
        let (tx, answered) = oneshot::channel();
        lock(&self.asked).push((dir, token.clone(), tx));
        Pending {
            answers: self.clone(),
            dir,
            token,
            answered,
        }
    }

    fn answer(&self, dir: Direction, r: Replayed) {
        let token = match &r {
            Replayed::Read { token, .. } | Replayed::Failed { token, .. } => token,
        };
        let asked = {
            let mut asked = lock(&self.asked);
            let at = asked.iter().position(|(d, t, _)| *d == dir && t == token);
            at.map(|i| asked.remove(i))
        };
        if let Some((_, _, answered)) = asked {
            (self.on_event)(dir, Event::Replayed(r));
            let _ = answered.send(());
        }
    }
}

/// A line asked for: when it is let go unanswered, answered that it was not read.
struct Pending {
    answers: Answers,
    dir: Direction,
    token: ReplayToken,
    /// Resolves once the line is answered.
    answered: oneshot::Receiver<()>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let token = self.token.clone();
        let error = SPEAK_STOPPED.into();
        self.answers
            .answer(self.dir, Replayed::Failed { token, error });
    }
}

/// The sentences each player track is about to play, in order: the `played` event says which one went out.
type Playing = Arc<Mutex<HashMap<u64, VecDeque<String>>>>;

/// What a TTS reading a line outside `speak` emits, onto the direction's player (`_replay_emit`): its `played` event
/// names the sentence, as for every sentence of the run; `replayed` goes to [`Answers`].
fn replay_emit(
    player: Player,
    playing: Playing,
    ev: Emit,
    answers: Answers,
    dir: Direction,
) -> Emit {
    Arc::new(move |e| match e {
        Event::Replayed(r) => answers.answer(dir, r),
        Event::Audio { pcm, .. } => player.write(&pcm16(&pcm), 0),
        Event::TtsStart { text, .. } => {
            lock(&playing).entry(0).or_default().push_back(text.clone());
            player.start_sentence(0);
            ev(Event::Speaking(text));
        }
        Event::TtsEnd { .. } => player.end_sentence(0),
        e => ev(e),
    })
}

/// Nothing is counted: usage records come with the `usage` port.
struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

struct Device(Box<dyn OutputStream>);

impl Sink for Device {
    fn write(&mut self, frames: &[i16]) -> io::Result<()> {
        self.0.write(frames).map_err(io::Error::other)
    }
}

/// The translated voice: its player, the thread that plays it, and its recording.
struct Voice {
    player: Player,
    name: String,
    playback: Option<thread::JoinHandle<()>>,
    recorder: Option<Arc<VoiceRecorder>>,
}

impl Voice {
    async fn close(mut self) {
        let (player, playback) = (self.player.clone(), self.playback.take());
        finish(move || {
            player.close(false);
            if let Some(t) = playback {
                let _ = t.join();
            }
        })
        .await;
        if let Some(r) = self.recorder.take() {
            r.close();
        }
    }
}

/// What a run opened, closed at its end whatever ended it.
#[derive(Default)]
struct Opened {
    voice: Option<Voice>,
    /// The voice's player while it may play, for `Session::speaking`.
    speaking: Arc<Mutex<Option<Player>>>,
    relay: Option<Arc<Relay>>,
    follow: Option<JoinHandle<()>>,
    passthrough: Option<Passthrough>,
    /// What a line read again needs, while the voice may play.
    replay: Arc<Mutex<Option<Replay>>>,
    /// Push-to-talk: the TTS connection kept open for lines read between presses.
    warm: Option<Arc<Tts>>,
}

impl Drop for Opened {
    // Only when the run did not reach its cleanup (its task dropped by the runtime): nothing may stay open.
    fn drop(&mut self) {
        lock(&self.replay).take();
        self.warm.take();
        lock(&self.speaking).take();
        if let Some(f) = self.follow.take() {
            f.abort();
        }
        if let Some(relay) = self.relay.take() {
            relay.close();
        }
        if let Some(voice) = self.voice.take() {
            voice.player.close(false);
            if let Some(r) = &voice.recorder {
                r.close();
            }
        }
    }
}

/// Says `stopped` once, last: at the end of the run, or when its task is dropped before (the session shut down from
/// one of its events, or past its wait). Events are let through under a read lock so that the player's thread and
/// the session's never wait on each other; `stopped` takes the write lock.
struct Ending {
    on_event: OnEvent,
    dir: Direction,
    ended: Arc<RwLock<bool>>,
}

impl Ending {
    fn emit(&self) -> Emit {
        let (on_event, dir, ended) = (self.on_event.clone(), self.dir, self.ended.clone());
        Arc::new(move |e| {
            let ended = ended.read().unwrap_or_else(PoisonError::into_inner);
            if !*ended {
                on_event(dir, e);
            }
        })
    }

    fn stopped(&self) {
        let mut ended = self.ended.write().unwrap_or_else(PoisonError::into_inner);
        if !*ended {
            (self.on_event)(self.dir, Event::Stopped);
            *ended = true;
        }
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.stopped();
    }
}

fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".into())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> mt_platform::Result<T> + Send + 'static,
) -> Result<T, String> {
    match tokio::task::spawn_blocking(work).await {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

// Python's round(x, 3)
fn round3(x: f64) -> f64 {
    format!("{x:.3}").parse().unwrap_or(x)
}

fn pcm16(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect()
}

async fn run(
    ctx: Arc<Ctx>,
    dir: Direction,
    mut plan: Plan,
    previous: Option<JoinHandle<()>>,
    cancel: Cancel,
    speaking: Arc<Mutex<Option<Player>>>,
    replay: Arc<Mutex<Option<Replay>>>,
) {
    if let Some(p) = previous {
        let _ = p.await; // the old run releases its devices first
        if cancel.is_cancelled() {
            return; // as Python's run cancelled while it waits: nothing opened, nothing said
        }
    }
    // nothing after `stopped`: the voice's worker may still be ending behind the dropped `speak`. Declared before
    // `opened`, so a dropped task closes its devices before it says `stopped`.
    let ending = Ending {
        on_event: ctx.on_event.clone(),
        dir,
        ended: Arc::default(),
    };
    let ev = ending.emit();
    let mut opened = Opened::default();
    opened.speaking = speaking;
    opened.replay = replay;
    let captures = Captures::default();
    let work = AssertUnwindSafe(body(&ctx, dir, &mut plan, &mut opened, &captures, &ev));
    match cancel.run(work.catch_unwind()).await {
        Some(Ok(Err(e))) => ev(Event::Error(e)),
        Some(Err(panic)) => ev(Event::Error(panic_text(&*panic))),
        _ => {}
    }
    // each capture's thread ends with its current read, which closes its device
    let c = captures.clone();
    finish(move || c.wait(CAPTURE_CLOSE_WAIT)).await;
    if let Some(p) = opened.passthrough.take() {
        finish(move || p.close()).await;
    }
    if let Some(f) = opened.follow.take() {
        // stopped before the relay closes: it may be moving the relay's output
        f.abort();
        let _ = f.await;
    }
    if let Some(relay) = opened.relay.take() {
        finish(move || relay.close()).await;
    }
    lock(&opened.replay).take();
    if let Some(tts) = opened.warm.take() {
        tts.close().await;
    }
    lock(&opened.speaking).take();
    if let Some(voice) = opened.voice.take() {
        voice.close().await;
    }
    ending.stopped();
}

/// The loopback of an output device; when our voice plays on that same device it is subtracted from the capture,
/// so the meeting stays audible.
#[derive(Clone)]
struct Loopback {
    capture: Arc<dyn AudioCapture>,
    voice: Option<(Player, String)>,
    self_heard: Arc<AtomicBool>,
    captures: Captures,
    ev: Emit,
    clock: Clock,
}

impl Loopback {
    fn open(self, spec: Option<String>, note: String) -> Audio {
        Box::pin(
            stream::once(async move {
                let src = captured(
                    self.capture.clone(),
                    CaptureSource::Loopback(spec.clone()),
                    &self.captures,
                );
                let capture = self.capture.clone();
                let name = match blocking(move || {
                    capture.device_name(DeviceKind::Loopback, spec.as_deref())
                })
                .await
                {
                    Ok(n) => n,
                    Err(e) => return Box::pin(stream::once(async move { Err(e.into()) })) as Audio,
                };
                let mut src = src;
                if let Some((player, out)) = &self.voice
                    && same_device(&name, out)
                {
                    let reference = Arc::new(Reference::default());
                    let (r, clock) = (reference.clone(), self.clock.clone());
                    let mut told = false;
                    player.set_echo_ref(Some(Box::new(move |x, rate| {
                        if let Err(e) = r.add(x, rate, clock())
                            && !std::mem::replace(&mut told, true)
                        {
                            eprintln!("[echo] reference: {e}");
                        }
                    })));
                    self.self_heard.store(true, Ordering::SeqCst);
                    src = cancel_echo(src, reference, self.clock.clone());
                }
                if !note.trim().is_empty() {
                    (self.ev)(Event::Warning(note.trim().to_string()));
                }
                src
            })
            .flatten(),
        )
    }
}

async fn body(
    ctx: &Ctx,
    dir: Direction,
    plan: &mut Plan,
    opened: &mut Opened,
    captures: &Captures,
    ev: &Emit,
) -> Result<(), String> {
    let clock = ctx.clock.clone();
    if plan.own_voice {
        return own_voice(ctx, plan, opened, captures, ev).await;
    }
    if plan.voice_out != "none" && plan.source.is_none() {
        let spec = (plan.voice_out != "speakers").then(|| plan.voice_out.clone());
        let output = ctx.platform.output.clone();
        let stream = blocking(move || output.output(spec.as_deref())).await?;
        let name = stream.name().to_string();
        let pacing = Pacing {
            max_speed: plan.catch_up,
            ..Pacing::default()
        };
        let (rate, channels) = (stream.rate(), stream.channels());
        let (player, playback) = Player::new(
            OUT_RATE,
            rate,
            channels,
            pacing,
            Box::new(Device(stream)),
            clock.clone(),
        )
        .map_err(|e| e.to_string())?;
        let playback = thread::Builder::new().name("player".into()).spawn(move || {
            if let Err(e) = playback.run() {
                eprintln!("[audio] player: {e}");
            }
        });
        let playback = match playback {
            Ok(t) => t,
            Err(e) => {
                player.close(false);
                return Err(e.to_string());
            }
        };
        player.set_gain(plan.voice_gain);
        *lock(&opened.speaking) = Some(player.clone());
        let voice = opened.voice.insert(Voice {
            player,
            name,
            playback: Some(playback),
            recorder: None,
        });
        if let Some(path) = &plan.voice_record_path {
            let warn = ev.clone();
            let rec = VoiceRecorder::new(
                path,
                voice.player.rate(),
                Some(Box::new(move |m| warn(Event::Warning(m)))),
                clock.clone(),
            )
            .map_err(|e| e.to_string())?;
            let rec = Arc::new(rec);
            let r = rec.clone();
            voice
                .player
                .set_recorder(Some(Box::new(move |pcm| r.write(pcm))));
            voice.recorder = Some(rec);
        }
        if plan.capture == "cable"
            && cable_key(&voice.name) == cable_key(plan.device.as_deref().unwrap_or(""))
        {
            // e.g. "speakers" while Windows' default output is the cable itself: the translated voice would go into
            // the cable and be translated again
            let why = if plan.voice_out == "speakers" {
                "loa mặc định của Windows đang là cáp này: vào Cài đặt Windows → Âm thanh → Đầu ra, chọn loa hoặc tai \
                 nghe thật"
            } else {
                "chọn loa hoặc tai nghe thật ở mục “Phát giọng dịch vào” (tab Thiết bị)"
            };
            return Err(format!(
                "Giọng dịch không thể phát vào chính cáp đang thu ({}): {why}.",
                voice.name
            ));
        }
    }

    // presses still being translated, for your own voice beside push-to-talk
    let translating: Arc<Mutex<Translating>> = Arc::default();
    if let Some(held) = plan.ptt.clone()
        && plan.passthrough
        && let Some(voice) = &opened.voice
    {
        // the meeting hears you as you are, except while translating
        let player = voice.player.clone();
        let closed = own_voice_gate(
            held,
            Arc::new(move || player.active()),
            translating.clone(),
            None,
            clock.clone(),
        );
        match open_passthrough(ctx, plan, closed).await {
            Ok(p) => opened.passthrough = Some(p),
            Err(e) => ev(Event::Warning(format!(
                "Không chuyển được giọng gốc vào {}: {e}",
                plan.voice_out
            ))),
        }
    }

    let player = opened.voice.as_ref().map(|v| v.player.clone());
    let playing: Playing = Arc::default();
    if let Some(p) = &player {
        let (playing, ev, clock) = (playing.clone(), ev.clone(), clock.clone());
        p.set_on_played(Some(Box::new(move |track, tempo, at| {
            let track = track as u64;
            let text = lock(&playing)
                .get_mut(&track)
                .and_then(VecDeque::pop_front)
                .unwrap_or_default();
            ev(Event::Played(Played {
                track,
                tempo: round3(tempo),
                text,
                delay: round3((at - clock()).max(0.0)),
            }));
        })));
    }
    let replayers = Replayers::default();
    if let Some(p) = &player {
        let answers = ctx.answers.clone();
        let emit = replay_emit(p.clone(), playing.clone(), ev.clone(), answers, dir);
        if plan.ptt.is_some() {
            // lines read again between presses: on a connection already open
            let voice = Voices::new(&plan.voice_name).main().to_string();
            let tts_emit = emit.clone();
            let tts = Arc::new(Tts::new(
                ctx.tts.clone(),
                ctx.api_key.expose(),
                &plan.dst,
                &voice,
                clock.clone(),
                Box::new(NoMeter),
                Box::new(move |e| tts_emit(e)),
            ));
            tts.start(); // keep-alives only (not billed) until a line is read
            opened.warm = Some(tts);
        }
        *lock(&opened.replay) = Some(Replay {
            live: plan.live.clone(),
            voice: plan.voice_name.clone(),
            replayers: replayers.clone(),
            warm: opened.warm.clone(),
            emit,
        });
    }

    // the languages the app was last told of: with push-to-talk a press opens its own connection in `Live::langs`, a
    // switch between presses is told before it
    let shown = Arc::new(Mutex::new((plan.src.clone(), plan.dst.clone())));
    // our voice plays on the device the capture listens to: what is left of it after the echo subtraction is heard
    // by Soniox as speech in the target language. Set by the loopback.
    let self_heard = Arc::new(AtomicBool::new(false));
    let filter = Arc::new(Mutex::new(SelfEchoFilter::new(clock.clone())));
    let listen = dir == Direction::Listen;
    // Soniox gave audio times: the echo check compares those, not arrival times
    let timed = Arc::new(AtomicBool::new(false));
    let deliver = {
        let (player, playing, filter, ev, live, shown) = (
            player.clone(),
            playing.clone(),
            filter.clone(),
            ev.clone(),
            plan.live.clone(),
            shown.clone(),
        );
        let (guard, timed, clock) = (ctx.echo_guard.clone(), timed.clone(), clock.clone());
        move |e: Event| match e {
            Event::Audio { track, pcm } => {
                if let Some(p) = &player {
                    p.write(&pcm16(&pcm), track as usize);
                }
            }
            Event::TtsStart { track, text } => {
                if let Some(p) = &player {
                    p.set_overlap(lock(&live).overlap); // mixing and left / right, read live
                    lock(&playing)
                        .entry(track)
                        .or_default()
                        .push_back(text.clone());
                    lock(&filter).read(&text);
                    p.start_sentence(track as usize);
                }
                ev(Event::Speaking(text));
            }
            Event::TtsEnd { track } => {
                if let Some(p) = &player {
                    p.end_sentence(track as usize);
                }
            }
            Event::Target(src, dst) => {
                *lock(&shown) = (src.clone(), dst.clone());
                ev(Event::Target(src, dst));
            }
            e => {
                if listen {
                    let untimed = !timed.load(Ordering::SeqCst);
                    match &e {
                        Event::Src(t) | Event::Same(t) if untimed => guard.heard(t, clock(), None),
                        // someone in the meeting is speaking now
                        Event::SrcPartial(t) | Event::DstPartial(t) if untimed && !t.is_empty() => {
                            guard.activity(clock())
                        }
                        Event::Endpoint => guard.boundary(),
                        _ => {}
                    }
                }
                ev(e)
            }
        }
    };
    let on_tokens: OnTokens = {
        let (guard, timed, ev, clock) = (
            ctx.echo_guard.clone(),
            timed.clone(),
            ev.clone(),
            clock.clone(),
        );
        Arc::new(move |finals, heard| {
            timed.store(true, Ordering::SeqCst);
            if listen {
                for (text, a, b) in finals {
                    guard.heard(text, clock(), Some((*a, *b)));
                }
                // unstable words too: someone in the meeting is speaking
                for &(a, b) in heard {
                    guard.heard_speech(a, b, clock());
                }
            } else if !finals.is_empty() {
                // the Speak direction: captions and transcript judge its words by these times
                let start = finals.iter().map(|f| f.1).fold(f64::INFINITY, f64::min);
                let end = finals.iter().map(|f| f.2).fold(f64::NEG_INFINITY, f64::max);
                ev(Event::Span(start, end));
            }
        })
    };
    let echo: Option<Echo> = (!listen).then(|| {
        let (guard, clock) = (ctx.echo_guard.clone(), clock.clone());
        Arc::new(move |text: &str, span| guard.is_echo(text, clock(), false, None, span)) as Echo
    });
    let emit: Emit = {
        let (self_heard, clock, answers) = (self_heard.clone(), clock.clone(), ctx.answers.clone());
        Arc::new(move |e: Event| {
            // also when the worker reading the line retires after `stopped`
            if let Event::Replayed(r) = e {
                answers.answer(dir, r);
                return;
            }
            if listen && self_heard.load(Ordering::SeqCst) {
                let hearing = matches!(e, Event::Same(_) | Event::SamePartial(_))
                    && player
                        .as_ref()
                        .is_some_and(|p| p.active() || clock() - p.busy_until() < SELF_ECHO_TAIL_S);
                let out = lock(&filter).feed(e, hearing);
                for e in out {
                    deliver(e);
                }
                return;
            }
            deliver(e);
        })
    };

    let platform = &ctx.platform;
    let loopback = Loopback {
        capture: platform.capture.clone(),
        voice: opened
            .voice
            .as_ref()
            .map(|v| (v.player.clone(), v.name.clone())),
        self_heard,
        captures: captures.clone(),
        ev: ev.clone(),
        clock: clock.clone(),
    };
    let mut source: Audio = if let Some(make) = plan.source.take() {
        make()
    } else {
        match plan.capture.as_str() {
            "system" | "app" => {
                let exe = match plan.capture.as_str() {
                    "app" => plan.device.clone().filter(|e| !e.is_empty()),
                    _ => None,
                };
                let who = exe.as_deref().map_or("Ứng dụng họp", |e| {
                    MEETING_APPS
                        .iter()
                        .find(|(x, _)| *x == e)
                        .map_or(e, |(_, name)| name)
                });
                let note = format!(
                    "{who} không cho thu riêng âm thanh cuộc gọi, app đã chuyển sang nghe từ loa mặc định của \
                     Windows."
                );
                let src = captured(
                    platform.capture.clone(),
                    exe.clone()
                        .map_or(CaptureSource::System, CaptureSource::App),
                    captures,
                );
                with_fallback(
                    src,
                    app_playing(platform.volume.clone(), exe.as_deref()),
                    move || loopback.open(None, note),
                    FALLBACK_EVERY_S,
                    FALLBACK_NEED,
                    plan.capture_gain.clone(),
                    clock.clone(),
                )
            }
            "loopback" => loopback.open(plan.device.clone(), String::new()),
            "cable" => {
                let (out, device, original) = (
                    plan.voice_out.clone(),
                    plan.device.clone(),
                    plan.original.clone(),
                );
                cable(ctx, out, device, original, opened, captures, ev).await?
            }
            "mic" => captured(
                platform.capture.clone(),
                CaptureSource::Mic(plan.device.clone()),
                captures,
            ),
            kind => return Err(format!("Unknown capture '{kind}'.")),
        }
    };
    if let Some(gain) = plan.capture_gain.clone() {
        source = amplified(source, gain);
    }
    let level = ev.clone();
    source = metered(
        source,
        move |v| level(Event::Level(v)),
        METER_EVERY_S,
        clock.clone(),
    );
    if let Some(held) = plan.ptt.clone() {
        // a connection to Soniox only while the key is held: nothing is billed in between
        let press = Press {
            ctx,
            src: plan.src.clone(),
            dst: plan.dst.clone(),
            voice: plan.voice_name.clone(),
            terms: plan.terms.clone().unwrap_or_default(),
            translation_terms: plan.translation_terms.clone().unwrap_or_default(),
            translate: plan.translate,
            diarize: plan.diarize,
            repair: plan.repair.take(),
            live: plan.live.clone(),
            replayers,
            shown,
            translating,
            failed: AtomicBool::new(false),
            emit,
            ev: ev.clone(),
            echo,
            on_tokens,
        };
        let mut rec = plan.record_path.as_ref().map(|path| {
            let warn = ev.clone();
            Recorder::new(path, Some(Box::new(move |m| warn(Event::Warning(m)))))
        });
        ev(Event::Started(format!("{}→{}", plan.src, plan.dst)));
        let out = {
            let mut write = rec.as_mut().map(|r| move |pcm: &[u8]| r.write(pcm));
            let sent = write.as_mut().map(|w| w as &mut (dyn FnMut(&[u8]) + Send));
            on_demand(
                source,
                held,
                |u| press.one(u),
                OnDemand::default(),
                clock,
                sent,
            )
            .await
        };
        if let Some(r) = rec.as_mut() {
            r.close();
        }
        return out.map_err(|e| e.to_string());
    }
    if plan.finalize_pause > 0.0 {
        source = finalize_on_pause(source, plan.finalize_pause, LOUD_RMS);
    }
    if let Some(path) = &plan.record_path {
        let warn = ev.clone();
        source = recorded(
            source,
            path,
            Some(Box::new(move |m| warn(Event::Warning(m)))),
        );
    }
    let fin = ev.clone();
    source = mark_finalize(source, move || fin(Event::Finalize));
    ev(Event::Started(format!("{}→{}", plan.src, plan.dst)));

    let mut options = Options::new(&plan.src, &plan.dst);
    options.terms = plan.terms.clone().unwrap_or_default();
    options.translate = plan.translate;
    options.translation_terms = plan.translation_terms.clone().unwrap_or_default();
    options.diarize = plan.diarize;
    options.repair = plan.repair.take();
    let cfg = Speak {
        stt: ctx.stt.clone(),
        tts: ctx.tts.clone(),
        api_key: ctx.api_key.clone(),
        options,
        voice: plan.voice_name.clone(),
        flush: Flush::default(),
        live: plan.live.clone(),
        replayers,
        clock,
        echo,
        on_tokens: Some(on_tokens),
    };
    speak(
        cfg,
        source,
        Box::new(PitchSource::default()),
        &mut || Box::new(NoMeter),
        Box::new(|| Box::new(NoMeter)),
        emit,
    )
    .await
    .map_err(|e| e.to_string())
}

/// What every press of push-to-talk is translated with (`_run`'s `one`).
struct Press<'a> {
    ctx: &'a Ctx,
    src: String,
    dst: String,
    voice: String,
    terms: Vec<String>,
    translation_terms: Vec<serde_json::Value>,
    translate: bool,
    diarize: bool,
    repair: Option<Repair>,
    live: Arc<Mutex<Live>>,
    /// The run's: a line asked for during a press is read by its voice.
    replayers: Replayers,
    shown: Arc<Mutex<(String, String)>>,
    translating: Arc<Mutex<Translating>>,
    /// The last press failed: the next one that works says `started` again.
    failed: AtomicBool,
    emit: Emit,
    ev: Emit,
    echo: Option<Echo>,
    on_tokens: OnTokens,
}

impl Press<'_> {
    async fn one(&self, utterance: Utterance) -> Result<(), AudioError> {
        let mut options = Options::new(&self.src, &self.dst);
        options.terms = self.terms.clone();
        options.translate = self.translate;
        options.translation_terms = self.translation_terms.clone();
        options.diarize = self.diarize;
        options.repair = self.repair.clone();
        let cfg = Speak {
            stt: self.ctx.stt.clone(),
            tts: self.ctx.tts.clone(),
            api_key: self.ctx.api_key.clone(),
            options,
            voice: self.voice.clone(),
            flush: Flush::default(),
            live: self.live.clone(),
            replayers: self.replayers.clone(),
            clock: self.ctx.clock.clone(),
            echo: self.echo.clone(),
            on_tokens: Some(self.on_tokens.clone()),
        };
        (self.ev)(Event::Connect);
        let langs = lock(&self.live)
            .langs
            .clone()
            .unwrap_or_else(|| (self.src.clone(), self.dst.clone()));
        if langs != *lock(&self.shown) {
            (self.emit)(Event::Target(langs.0, langs.1));
        }
        let done = {
            let _counted = Counted::new(&self.translating);
            speak(
                cfg,
                utterance,
                Box::new(PitchSource::default()),
                &mut || Box::new(NoMeter),
                Box::new(|| Box::new(NoMeter)),
                self.emit.clone(),
            )
            .await
        };
        match done {
            // this press failed; the next one tries again
            Err(e) => {
                self.failed.store(true, Ordering::SeqCst);
                (self.ev)(Event::Error(e.to_string()));
            }
            Ok(()) => {
                if self.failed.swap(false, Ordering::SeqCst) {
                    (self.ev)(Event::Started(format!("{}→{}", self.src, self.dst)));
                }
            }
        }
        Ok(())
    }
}

/// A press being translated, counted until it ends or is dropped (Python's `finally`).
struct Counted<'a>(&'a Mutex<Translating>);

impl<'a> Counted<'a> {
    fn new(translating: &'a Mutex<Translating>) -> Counted<'a> {
        lock(translating).n += 1;
        Counted(translating)
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        let mut tr = lock(self.0);
        tr.n = tr.n.saturating_sub(1);
    }
}

fn own_of(plan: &Plan) -> Arc<Mutex<OwnVoice>> {
    plan.own.clone().unwrap_or_default()
}

/// Your own voice from the plan's mic to its voice device.
fn open_passthrough(
    ctx: &Ctx,
    plan: &Plan,
    closed: Closed,
) -> impl Future<Output = Result<Passthrough, String>> + Send + use<> {
    let (open, mic, out, own, clock) = (
        ctx.platform.open_passthrough.clone(),
        plan.device.clone(),
        plan.voice_out.clone(),
        own_of(plan),
        ctx.clock.clone(),
    );
    blocking(move || open(mic.as_deref(), Some(&out), closed, own, clock))
}

/// "Giọng thật": a straight line from the mic to the meeting; only the level meter hears the 16 kHz capture.
async fn own_voice(
    ctx: &Ctx,
    plan: &mut Plan,
    opened: &mut Opened,
    captures: &Captures,
    ev: &Emit,
) -> Result<(), String> {
    if plan.voice_out == "none" {
        return Err(OWN_VOICE_NEEDS_OUT.into());
    }
    let source = match plan.source.take() {
        Some(make) => make(),
        None => {
            opened.passthrough = Some(open_passthrough(ctx, plan, Arc::new(|| false)).await?);
            captured(
                ctx.platform.capture.clone(),
                CaptureSource::Mic(plan.device.clone()),
                captures,
            )
        }
    };
    ev(Event::Started("giọng thật".into()));
    let level = ev.clone();
    let mut source = metered(
        source,
        move |v| level(Event::Level(v)),
        METER_EVERY_S,
        ctx.clock.clone(),
    );
    while let Some(item) = source.next().await {
        item.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The app plays into the cable and nothing of it reaches the speakers: the relay plays it on (turned down by us,
/// not by Windows), Soniox gets the cable at full volume.
async fn cable(
    ctx: &Ctx,
    voice_out: String,
    device: Option<String>,
    original: Option<Gain>,
    opened: &mut Opened,
    captures: &Captures,
    ev: &Emit,
) -> Result<Audio, String> {
    let platform = &ctx.platform;
    let out = match voice_out.as_str() {
        "none" => "speakers".to_string(),
        o => o.to_string(),
    };
    let follow = out == "speakers";
    let level: Level = original.unwrap_or_else(|| Arc::new(|| 1.0));
    let (open, cable) = (
        platform.open_relay.clone(),
        device.clone().unwrap_or_default(),
    );
    let relay = Arc::new(blocking(move || open(&cable, Some(&out), level)).await?);
    opened.relay = Some(relay.clone());
    let (cable_name, out_name) = relay.names();
    ev(Event::Warning(format!(
        "Tiếng gốc của cuộc họp phát ra “{out_name}”{}",
        if follow {
            " (thiết bị mặc định của Windows, đổi theo khi bạn đổi thiết bị mặc định)."
        } else {
            "."
        }
    )));
    let (volume, r, c) = (platform.volume.clone(), relay.clone(), cable_name.clone());
    let notes = blocking(move || Ok(cable_level_notes(&c, r.raised(), &*lock(&volume)))).await?;
    for note in notes {
        ev(Event::Warning(note));
    }
    if follow {
        let warn = ev.clone();
        opened.follow = Some(tokio::spawn(follow_default(
            relay,
            move |m| warn(Event::Warning(m)),
            FOLLOW_EVERY_S,
        )));
    }
    let message = format!(
        "Cáp ảo chưa có tiếng trong khi máy đang phát âm thanh: đặt đầu ra của ứng dụng họp / trình duyệt là “{}” \
         (Teams: chọn loa này trong Cài đặt → Thiết bị, hoặc mũi tên cạnh nút Mic khi đang họp; chọn tai nghe ở đó \
         thì app không nghe được cuộc họp).",
        cable_input(&cable_name)
    );
    let warn = ev.clone();
    Ok(cable_watch(
        captured(
            platform.capture.clone(),
            // the cable the relay resolved: with no device given, Soniox hears what the relay plays on
            CaptureSource::Mic(Some(cable_name.clone())),
            captures,
        ),
        app_playing(platform.volume.clone(), None),
        move || warn(Event::Warning(message.clone())),
        WATCH_EVERY_S,
        WATCH_NEED,
        ctx.clock.clone(),
    ))
}
