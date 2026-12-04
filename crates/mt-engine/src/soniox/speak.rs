//! `mt/soniox.py`'s `speak()` on one connection: the STT client's final translations gathered into sentences
//! (`SentenceBuffer`, flushed at sentence ends, pauses and endpoints), tidied (`fillers`), each read in its speaker's
//! voice (`Voices`, by gender when asked) through one warm TTS connection. Only final text is read: speech cannot be
//! taken back the way a caption can be corrected. A language switch, a line read again (C17), two overlapping voices
//! (C18) and the echo check (C20) are not here; `Feed` and `Gate` are the parts of `_Relay` the switch builds on.

use std::collections::HashMap;
use std::fmt;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{Stream, StreamExt, stream};
use mt_core::events::{Event, Num, Pitch, VoicePick};
use mt_core::fillers::{Repeats, backchannel, clean};
use mt_core::text::{SentenceBuffer, strip};
use mt_core::voices::{Gender, Voices, voice_gender};
use tokio::sync::{mpsc, watch};

use super::Output;
use super::client::{
    AudioError, Chunk, ClientError, IN_RATE, Meter, Options, Server, T0, lock, translate,
};
use super::tts::{Tts, TtsError, TtsServer};

/// A speaker's pitch is logged again once it moved this much (Hz), or when the verdict changed.
pub const PITCH_LOG_STEP_HZ: i64 = 5;
/// `SentenceBuffer`'s cut for a run-on sentence, as Python's default.
const MAX_CHARS: usize = 220;

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;
type Span = (f64, f64);

/// Settings read for every sentence, so they can change while `speak` runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    /// False: captions only, nothing is read.
    pub voice: bool,
    /// Soniox TTS speed, 0.7..1.3.
    pub tts_speed: f64,
    /// Speech already in the target language is read too.
    pub speak_same: bool,
    /// With diarization, every speaker is read in a voice of their own.
    pub voice_per_speaker: bool,
    /// ... a man's or a woman's, by the pitch of their voice.
    pub voice_by_gender: bool,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            voice: true,
            tts_speed: 1.0,
            speak_same: false,
            voice_per_speaker: false,
            voice_by_gender: false,
        }
    }
}

/// When pending text is read without an endpoint: `end` after a sentence's final punctuation, `burst` after a
/// piece of at least `min_chunk` characters, `idle` for a shorter tail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flush {
    pub idle: Duration,
    pub end: Duration,
    pub burst: Duration,
    pub min_chunk: usize,
}

impl Default for Flush {
    fn default() -> Self {
        Flush {
            idle: Duration::from_secs_f64(1.2),
            end: Duration::from_secs_f64(0.2),
            burst: Duration::from_secs_f64(0.15),
            min_chunk: 12,
        }
    }
}

/// What `pitch.Genders.stats` reports of a speaker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchStats {
    pub hz: Option<i64>,
    pub frames: u64,
    pub gender: Option<Gender>,
}

/// What `pitch.sentence_gender` says of one sentence's original audio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SentencePitch {
    pub gender: Option<Gender>,
    pub hz: Option<i64>,
    pub frames: u64,
}

/// Each speaker's man/woman verdict from the audio sent (`pitch.Tape` and `pitch.Genders`); times are ms from the
/// stream's start.
pub trait GenderSource: Send {
    /// The audio sent, in order (PCM16 mono 16 kHz).
    fn write(&mut self, pcm: &[u8]);
    /// A final word of `speaker`; the speakers whose numbers changed.
    fn speech(&mut self, speaker: &str, start_ms: f64, end_ms: f64) -> Vec<String>;
    /// Measures the words waiting; the speakers whose numbers changed.
    fn flush(&mut self) -> Vec<String>;
    fn gender(&self, speaker: Option<&str>) -> Option<Gender>;
    /// The verdict rests on enough voice that one sentence's pitch does not overrule it.
    fn settled(&self, speaker: Option<&str>) -> bool;
    fn stats(&self, speaker: &str) -> PitchStats;
    fn sentence(&self, start_ms: f64, end_ms: f64) -> SentencePitch;
}

/// One connection of `speak`.
pub struct Speak {
    pub stt: Server,
    pub tts: TtsServer,
    pub api_key: String,
    /// What Soniox STT is asked; its `t0` is replaced by the time the first audio is fed.
    pub options: Options,
    /// One voice, or one per speaker (`"Daniel, Maya"`): the first is the voice otherwise.
    pub voice: String,
    pub flush: Flush,
    pub live: Arc<Mutex<Live>>,
    /// The monotonic clock (s).
    pub clock: Arc<dyn Fn() -> f64 + Send + Sync>,
}

#[derive(Debug)]
pub enum SpeakError {
    Stt(ClientError),
    /// The TTS connection failed other than by a Soniox error (those are `error` events).
    Tts(TtsError),
    Audio(AudioError),
}

impl fmt::Display for SpeakError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SpeakError::Stt(e) => write!(f, "{e}"),
            SpeakError::Tts(e) => write!(f, "{e}"),
            SpeakError::Audio(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SpeakError {}

/// The audio of one connection, `None` ending it, and when its first sample was captured (`_Feed`).
pub struct Feed {
    tx: mpsc::UnboundedSender<Option<Chunk>>,
    rx: Option<mpsc::UnboundedReceiver<Option<Chunk>>>,
    t0: Arc<Mutex<Option<f64>>>,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl Feed {
    pub fn new(clock: Arc<dyn Fn() -> f64 + Send + Sync>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Feed {
            tx,
            rx: Some(rx),
            t0: Arc::default(),
            clock,
        }
    }

    pub fn put(&self, chunk: Option<Chunk>) {
        if let Some(Chunk::Audio(pcm)) = &chunk {
            let mut t0 = lock(&self.t0);
            if t0.is_none() {
                *t0 = Some((self.clock)() - pcm.len() as f64 / f64::from(2 * IN_RATE));
            }
        }
        let _ = self.tx.send(chunk);
    }

    pub fn t0(&self) -> Option<f64> {
        *lock(&self.t0)
    }

    /// What was put, up to the first `None`; empty when taken before.
    pub fn chunks(&mut self) -> impl Stream<Item = Result<Chunk, AudioError>> + Send + 'static {
        stream::unfold(self.rx.take(), |rx| async move {
            let mut rx = rx?;
            match rx.recv().await {
                Some(Some(chunk)) => Some((Ok(chunk), Some(rx))),
                _ => None,
            }
        })
    }

    fn t0_asked(&self) -> T0 {
        let t0 = Arc::clone(&self.t0);
        T0::Ask(Box::new(move || *lock(&t0)))
    }
}

/// Holds a connection's outputs back until it may speak, then hands them on in order (`_Gate`).
pub struct Gate<T> {
    open: bool,
    held: Vec<T>,
}

impl<T> Gate<T> {
    pub fn new(open: bool) -> Self {
        Gate {
            open,
            held: Vec::new(),
        }
    }

    pub fn call(&mut self, item: T, to: &mut dyn FnMut(T)) {
        if self.open {
            to(item);
        } else {
            self.held.push(item);
        }
    }

    pub fn release(&mut self, to: &mut dyn FnMut(T)) {
        self.open = true;
        for item in std::mem::take(&mut self.held) {
            to(item);
        }
    }
}

/// What the STT side hands the voice worker.
enum Item {
    Speaker(String),
    /// A final translation and when its original was said.
    Dst(String, Option<Span>),
    Same(String),
    Endpoint,
    End,
}

/// What the STT side and the voice worker share: whose voice is whose, and each speaker's pitch.
struct Shared {
    voices: Voices,
    genders: Box<dyn GenderSource>,
    /// The hz and verdict last reported per speaker: the log shows changes only.
    logged: HashMap<String, (Option<i64>, Option<Gender>)>,
    /// When the words awaiting translation, and those under translation, were said.
    seg_open: Option<Span>,
    seg_dst: Option<Span>,
    /// The translations carry their own speaker label (`dst_speaker`): the voice follows it.
    by_dst: bool,
}

impl Shared {
    fn report(&mut self, changed: Vec<String>) -> Vec<Event> {
        let mut out = Vec::new();
        for spk in changed {
            let st = self.genders.stats(&spk);
            if let Some(&(prev_hz, prev_gender)) = self.logged.get(&spk)
                && prev_gender == st.gender
                && let (Some(a), Some(b)) = (prev_hz, st.hz)
                && (b - a).abs() < PITCH_LOG_STEP_HZ
            {
                continue;
            }
            self.logged.insert(spk.clone(), (st.hz, st.gender));
            let voice = self.voices.voice_of(&spk).map(str::to_owned);
            out.push(Event::Pitch(Pitch {
                speaker: spk,
                hz: st.hz,
                frames: st.frames,
                gender: st.gender.map(|g| g.as_str().to_owned()),
                voice,
            }));
        }
        out
    }
}

fn ms(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
}

/// The STT side: passes every event on and hands the worker what it reads (`tap` and `heard`).
struct Tap {
    shared: Arc<Mutex<Shared>>,
    live: Arc<Mutex<Live>>,
    tx: mpsc::UnboundedSender<Item>,
    emit: Emit,
    diarize: bool,
}

impl Tap {
    fn output(&self, o: Output) {
        match o {
            Output::Event(e) => self.event(e),
            Output::Speech {
                speaker,
                start_ms,
                end_ms,
            } if self.diarize => {
                self.heard(&speaker, ms(start_ms), ms(end_ms.unwrap_or(start_ms)));
            }
            _ => {}
        }
    }

    fn send(&self, item: Item) {
        let _ = self.tx.send(item);
    }

    fn event(&self, e: Event) {
        match &e {
            Event::DstSpeaker(s) => {
                lock(&self.shared).by_dst = true;
                self.send(Item::Speaker(s.clone()));
            }
            Event::Speaker(s) if !lock(&self.shared).by_dst => self.send(Item::Speaker(s.clone())),
            _ => {}
        }
        (self.emit)(e.clone());
        match e {
            Event::Dst(text) => {
                let original = {
                    let mut s = lock(&self.shared);
                    if let Some(open) = s.seg_open.take() {
                        s.seg_dst = Some(open);
                    }
                    s.seg_dst
                };
                self.send(Item::Dst(text, original));
            }
            Event::Same(text) if lock(&self.live).speak_same => self.send(Item::Same(text)),
            Event::Endpoint => {
                let events = {
                    let mut s = lock(&self.shared);
                    let changed = s.genders.flush();
                    s.report(changed)
                };
                events.into_iter().for_each(|e| (self.emit)(e));
                self.send(Item::Endpoint);
            }
            _ => {}
        }
    }

    fn heard(&self, speaker: &str, start_ms: f64, end_ms: f64) {
        let live = *lock(&self.live);
        let events = {
            let mut s = lock(&self.shared);
            s.seg_open = Some(match s.seg_open {
                None => (start_ms, end_ms),
                Some((a, b)) => (a, b.max(end_ms)),
            });
            if live.voice_per_speaker && live.voice_by_gender {
                let changed = s.genders.speech(speaker, start_ms, end_ms);
                s.report(changed)
            } else {
                Vec::new()
            }
        };
        events.into_iter().for_each(|e| (self.emit)(e));
    }
}

/// The voice worker: gathers what the STT side hands it into sentences and reads them one after the other.
struct Worker {
    tts: Tts,
    rx: mpsc::UnboundedReceiver<Item>,
    shared: Arc<Mutex<Shared>>,
    live: Arc<Mutex<Live>>,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    emit: Emit,
    flush: Flush,
}

impl Worker {
    async fn work(mut self, mut stop: watch::Receiver<bool>) -> Result<(), TtsError> {
        self.tts.start();
        let result = tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => Ok(()),
            r = self.run() => r,
        };
        self.tts.close().await;
        result
    }

    async fn run(&mut self) -> Result<(), TtsError> {
        let mut buf = SentenceBuffer::new(MAX_CHARS);
        let mut speaker: Option<String> = None;
        // when the originals of the buffered translation were said
        let mut held: Option<Span> = None;
        let mut repeats = Repeats::default();
        loop {
            let wait = if buf.at_sentence_end() {
                self.flush.end
            } else if strip(buf.pending()).chars().count() >= self.flush.min_chunk {
                self.flush.burst
            } else {
                self.flush.idle
            };
            let item = match tokio::time::timeout(wait, self.rx.recv()).await {
                Err(_) => Item::Endpoint,
                Ok(None) => Item::End,
                Ok(Some(item)) => item,
            };
            let ended = matches!(item, Item::End);
            let mut next_speaker = None;
            // the sentences now ready were said then; what stays pending
            let (mut span, mut rest) = (held, held);
            let ready = match item {
                Item::End | Item::Endpoint => buf.flush(),
                Item::Speaker(s) => {
                    // a blank label is no speaker, as Python's `if next_speaker`
                    next_speaker = Some(s).filter(|s| !s.is_empty() && speaker.as_ref() != Some(s));
                    // what is pending was the previous speaker's: read in their voice
                    if next_speaker.is_some() && lock(&self.live).voice_per_speaker {
                        buf.flush()
                    } else {
                        Vec::new()
                    }
                }
                Item::Dst(text, original) => {
                    if let Some(original) = original {
                        // a sentence this piece releases is mostly the text already waiting: its original is the
                        // waiting text's, not mixed with the next segment's audio
                        span = held.or(Some(original));
                        rest = Some(original);
                    }
                    buf.push(&text)
                }
                Item::Same(text) => buf.push(&text),
            };
            if strip(buf.pending()).is_empty() {
                held = None;
            } else if !ready.is_empty() || held.is_none() {
                held = rest;
            } else if let (Some(h), Some(r)) = (held, rest)
                && h != r
            {
                held = Some((h.0.min(r.0), h.1.max(r.1)));
            }
            if lock(&self.live).voice {
                for sentence in ready {
                    let sentence = clean(&sentence);
                    if sentence.is_empty() || backchannel(&sentence) {
                        continue;
                    }
                    // "Let me—" cut off and said again
                    if repeats.again(&sentence, (self.clock)()) {
                        continue;
                    }
                    let voice = self.pick(speaker.as_deref(), &sentence, span);
                    let speed = lock(&self.live).tts_speed;
                    match self.tts.say(&sentence, voice.as_deref(), None, speed).await {
                        Ok(_) => {}
                        Err(TtsError::Server(why)) => (self.emit)(Event::Error(why)),
                        Err(e) => return Err(e),
                    }
                }
            }
            if next_speaker.is_some() {
                speaker = next_speaker;
            }
            if ended {
                return Ok(());
            }
        }
    }

    /// The voice for a sentence of this speaker's (`None`: the connection's own). By gender: the pitch of the
    /// sentence's own original when clear and the speaker is not settled, else the speaker's verdict; each choice is
    /// reported (`voice_pick`).
    fn pick(&self, speaker: Option<&str>, sentence: &str, span: Option<Span>) -> Option<String> {
        let live = *lock(&self.live);
        if !live.voice_per_speaker {
            return None;
        }
        let mut s = lock(&self.shared);
        if !live.voice_by_gender {
            return Some(s.voices.get(speaker, None));
        }
        let changed = s.genders.flush();
        let mut events = s.report(changed);
        let label = s.genders.gender(speaker);
        let mut v = s.voices.get(speaker, label);
        let SentencePitch {
            gender: mut own,
            hz,
            frames,
        } = span.map_or(
            SentencePitch {
                gender: None,
                hz: None,
                frames: 0,
            },
            |(a, b)| s.genders.sentence(a, b),
        );
        if own.is_some() && s.genders.settled(speaker) {
            own = None;
        }
        // a sentence of someone else filed under this speaker
        if let Some(g) = own
            && Some(g) != voice_gender(&v)
        {
            v = s.voices.other_kind(speaker, g);
        }
        events.push(Event::VoicePick(Box::new(VoicePick {
            speaker: speaker.map(str::to_owned),
            gender: own.or(label).map(|g| g.as_str().to_owned()),
            voice: Some(v.clone()),
            hz,
            frames,
            from: if own.is_some() { "sentence" } else { "speaker" }.into(),
            by: if s.by_dst { "dst" } else { "src" }.into(),
            text: sentence.into(),
        })));
        drop(s);
        events.into_iter().for_each(|e| (self.emit)(e));
        Some(v)
    }
}

async fn pump<S>(
    audio: S,
    feed: &Feed,
    shared: &Mutex<Shared>,
    taped: bool,
) -> Result<(), AudioError>
where
    S: Stream<Item = Result<Chunk, AudioError>> + Send,
{
    let mut audio = pin!(audio);
    while let Some(chunk) = audio.next().await {
        let chunk = chunk?;
        if taped && let Chunk::Audio(pcm) = &chunk {
            lock(shared).genders.write(pcm);
        }
        feed.put(Some(chunk));
    }
    feed.put(None);
    Ok(())
}

/// `translate` plus the voice: every STT event is passed to `emit`, then final translations are read through Soniox
/// TTS, which adds `tts_start`, `audio`, `tts_end` (track 0), `voice_pick` and `pitch` (with `voice_by_gender`), and
/// `error` for a sentence Soniox refused. `genders` hears the audio sent when diarizing (or repairing) and gives each
/// speaker's gender. A failing STT connection or audio source stops the voice at once (the backlog is not read).
pub async fn speak<S>(
    cfg: Speak,
    audio: S,
    genders: Box<dyn GenderSource>,
    stt_meter: &mut (dyn Meter + Send),
    tts_meter: Box<dyn Meter + Send>,
    emit: Emit,
) -> Result<(), SpeakError>
where
    S: Stream<Item = Result<Chunk, AudioError>> + Send,
{
    let Speak {
        stt,
        tts,
        api_key,
        mut options,
        voice,
        flush,
        live,
        clock,
    } = cfg;
    let taped = options.diarize || options.repair.is_some();
    let voices = Voices::new(&voice);
    let tts_emit = Arc::clone(&emit);
    let tts = Tts::new(
        tts,
        &api_key,
        &options.dst,
        voices.main(),
        Arc::clone(&clock),
        tts_meter,
        Box::new(move |e| tts_emit(e)),
    );
    let shared = Arc::new(Mutex::new(Shared {
        voices,
        genders,
        logged: HashMap::new(),
        seg_open: None,
        seg_dst: None,
        by_dst: false,
    }));
    let (tx, rx) = mpsc::unbounded_channel();
    let (stop, stopped) = watch::channel(false);
    let worker = tokio::spawn(
        Worker {
            tts,
            rx,
            shared: Arc::clone(&shared),
            live: Arc::clone(&live),
            clock: Arc::clone(&clock),
            emit: Arc::clone(&emit),
            flush,
        }
        .work(stopped),
    );

    let mut feed = Feed::new(Arc::clone(&clock));
    options.t0 = feed.t0_asked();
    let chunks = feed.chunks();
    let tap = Tap {
        shared: Arc::clone(&shared),
        live,
        tx: tx.clone(),
        emit,
        diarize: options.diarize,
    };
    let mut gate = Gate::new(true);
    let mut on_output = |o: Output| gate.call(o, &mut |o| tap.output(o));
    let result = {
        let mut stt_run = pin!(translate(
            &stt,
            &api_key,
            options,
            chunks,
            &*clock,
            stt_meter,
            &mut on_output
        ));
        let mut pumping = pin!(pump(audio, &feed, &shared, taped));
        let mut fed = false;
        loop {
            tokio::select! {
                biased;
                r = &mut stt_run => break r.map_err(SpeakError::Stt),
                r = &mut pumping, if !fed => match r {
                    Ok(()) => fed = true,
                    Err(e) => break Err(SpeakError::Audio(e)),
                },
            }
        }
    };
    if result.is_err() {
        stop.send_replace(true);
    } else {
        let _ = tx.send(Item::End);
    }
    let worked = match worker.await {
        Ok(r) => r,
        Err(e) => match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("the voice worker did not finish: {e}"),
        },
    };
    result?;
    worked.map_err(SpeakError::Tts)
}
