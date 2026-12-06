//! `mt/soniox.py`'s `speak()` on one connection: the STT client's final translations gathered into sentences
//! (`SentenceBuffer`, flushed at sentence ends, pauses and endpoints), tidied (`fillers`), each read in its speaker's
//! voice (`Voices`, by gender when asked) through one warm TTS connection. Only final text is read: speech cannot be
//! taken back the way a caption can be corrected. New languages move the audio to a new STT connection without a gap
//! (`_Relay`), and a transcript line can be read again between sentences (`_replay`, `replay_once`). With
//! `Live::overlap`, a new speaker's sentence is read on a second connection while the previous voice is still read
//! ([`Tracks`]). With an echo check, what the mic heard of the meeting is not read (`echo` events).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::stream::FuturesUnordered;
use futures_util::{FutureExt, Stream, StreamExt, stream};
use mt_core::events::{Event, Num, Pitch, ReplayToken, Replayed, VoicePick};
use mt_core::fillers::{Repeats, backchannel, clean};
use mt_core::text::{SentenceBuffer, strip};
use mt_core::voices::{Gender, Voices, voice_gender};
use mt_dsp::pitch::{Genders, RATE, Stretch, Tape, f0_frames, sentence_gender};
pub use mt_dsp::pitch::{PitchStats, SentencePitch};
use tokio::sync::{mpsc, watch};

use super::client::{
    AudioError, Chunk, ClientError, IN_RATE, Meter, Options, Server, T0, lock, translate,
};
use super::tracks::{Tracks, on_track};
use super::tts::{Tts, TtsError, TtsServer};
use super::{Output, Repair, RepairFn, TAIL_WORDS, tail_span};
use crate::ApiKey;

/// A speaker's pitch is logged again once it moved this much (Hz), or when the verdict changed.
pub const PITCH_LOG_STEP_HZ: i64 = 5;
/// A misheard sentence's audio is kept with this much around it (ms).
const MISHEAR_CLIP_PAD_MS: f64 = 500.0;
/// `SentenceBuffer`'s cut for a run-on sentence, as Python's default.
const MAX_CHARS: usize = 220;

/// What `replayed` says when the line was not read, in Python's words.
const VOICE_OFF: &str = "Giọng dịch của chiều Nói đang tắt.";
const REPLAY_LOST: &str = "Mất kết nối giọng đọc, câu chưa được đọc vào cuộc họp.";
pub(crate) const SPEAK_STOPPED: &str = "Chiều Nói đã dừng trước khi kịp đọc.";

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;
pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;
/// `echo(original, span)`: the original is the meeting heard through the mic; span: when its last words were said.
pub type Echo = Arc<dyn Fn(&str, Option<(f64, f64)>) -> bool + Send + Sync>;
/// `on_tokens(finals, heard)`: when each word was said, as [`Output::Tokens`].
pub type OnTokens = Arc<dyn Fn(&[(String, f64, f64)], &[(f64, f64)]) + Send + Sync>;
type Span = (f64, f64);
/// An original so far and when its last words were said: what the echo check judges.
type Said = (String, Option<Span>);

/// Settings read for every sentence, so they can change while `speak` runs.
#[derive(Clone, Debug, PartialEq)]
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
    /// (source, target) now; `None`: the ones `speak` started with. Changed while running, the audio moves to a new
    /// connection without stopping the audio or the voice.
    pub langs: Option<(String, String)>,
    /// Up to two voices at once when the speaker changes (`OVERLAP_VOICES`), each on a Player track of its own.
    pub overlap: bool,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            voice: true,
            tts_speed: 1.0,
            speak_same: false,
            voice_per_speaker: false,
            voice_by_gender: false,
            langs: None,
            overlap: false,
        }
    }
}

/// A transcript line to read again: its text, the language it is read in, and the token `replayed` answers with.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub lang: String,
    pub token: ReplayToken,
}

/// Where a line read again goes (`Speak::replayers`, Python's `Live.replayers`): the voice of the `speak` started last
/// that still runs.
#[derive(Clone, Default)]
pub struct Replayers(Arc<Mutex<Vec<Taker>>>);

/// A running `speak`'s voice worker, by id.
type Taker = (u64, mpsc::UnboundedSender<Item>);

impl Replayers {
    /// Reads `line` after the sentence being read, answered by a `replayed` event; false when no `speak` takes lines.
    pub fn replay(&self, line: Line) -> bool {
        lock(&self.0)
            .last()
            .is_some_and(|(_, tx)| tx.send(Item::Say(line)).is_ok())
    }

    /// As `replay`, with what resolves once the voice that took the line has ended: a line it was reading when it
    /// stopped is cut without an answer.
    pub fn replay_until_ended(
        &self,
        line: Line,
    ) -> Option<impl Future<Output = ()> + Send + 'static> {
        let takers = lock(&self.0);
        let tx = takers.last()?.1.clone();
        tx.send(Item::Say(line)).ok()?;
        Some(async move { tx.closed().await })
    }

    /// No `speak` takes lines.
    pub fn is_empty(&self) -> bool {
        lock(&self.0).is_empty()
    }

    fn add(&self, tx: mpsc::UnboundedSender<Item>) -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(&self.0).push((id, tx));
        id
    }

    fn remove(&self, id: u64) {
        lock(&self.0).retain(|(i, _)| *i != id);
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

/// Each speaker's man/woman verdict from the audio sent (`pitch.Tape` and `pitch.Genders`); times are ms from the
/// stream's start. Shared by the audio pump, the STT side and the voice worker, so it locks inside.
pub trait GenderSource: Send + Sync {
    /// The audio sent, in order (PCM16 mono 16 kHz).
    fn write(&self, pcm: &[u8]);
    /// A final word of `speaker`; the speakers whose numbers changed.
    fn speech(&self, speaker: &str, start_ms: f64, end_ms: f64) -> Vec<String>;
    /// Measures the words waiting; the speakers whose numbers changed.
    fn flush(&self) -> Vec<String>;
    fn gender(&self, speaker: Option<&str>) -> Option<Gender>;
    /// The verdict rests on enough voice that one sentence's pitch does not overrule it.
    fn settled(&self, speaker: Option<&str>) -> bool;
    fn stats(&self, speaker: &str) -> PitchStats;
    fn sentence(&self, start_ms: f64, end_ms: f64) -> SentencePitch;
    /// The audio sent between two stream times (PCM16 mono 16 kHz), what is still kept of it.
    fn audio(&self, start_ms: f64, end_ms: f64) -> Vec<u8>;
    /// A new connection numbers the speakers anew: what was learned of them is dropped, the audio heard is kept.
    fn restart(&self);
}

/// The gender source of the app: the audio sent kept on a `Tape`, each speaker's pitch measured by `Genders`. A
/// measurement copies its audio off the tape first, so writing the audio never waits for one.
#[derive(Default)]
pub struct PitchSource {
    tape: Mutex<Tape>,
    genders: Mutex<Genders>,
}

impl PitchSource {
    // The genders stay locked while the stretch is measured, so stretches are added in the order they were due.
    fn measure(&self, genders: &mut Genders, due: Option<Stretch>) -> Vec<String> {
        let Some(s) = due else {
            return Vec::new();
        };
        let (samples, rate) = {
            let tape = lock(&self.tape);
            (tape.get(s.start_ms, s.end_ms), tape.rate())
        };
        genders.measured(&s.speaker, &f0_frames(&samples, rate))
    }
}

impl GenderSource for PitchSource {
    fn write(&self, pcm: &[u8]) {
        lock(&self.tape).write(pcm);
    }

    fn speech(&self, speaker: &str, start_ms: f64, end_ms: f64) -> Vec<String> {
        let mut genders = lock(&self.genders);
        let due = genders.speech(speaker, start_ms, end_ms);
        self.measure(&mut genders, due)
    }

    fn flush(&self) -> Vec<String> {
        let mut genders = lock(&self.genders);
        let due = genders.flush();
        self.measure(&mut genders, due)
    }

    fn gender(&self, speaker: Option<&str>) -> Option<Gender> {
        lock(&self.genders).gender(speaker)
    }

    fn settled(&self, speaker: Option<&str>) -> bool {
        lock(&self.genders).settled(speaker)
    }

    fn stats(&self, speaker: &str) -> PitchStats {
        lock(&self.genders).stats(speaker)
    }

    fn sentence(&self, start_ms: f64, end_ms: f64) -> SentencePitch {
        let samples = lock(&self.tape).get(start_ms, end_ms);
        // Python's sentence_gender at its default rate
        sentence_gender(&samples, RATE)
    }

    fn audio(&self, start_ms: f64, end_ms: f64) -> Vec<u8> {
        let samples = lock(&self.tape).get(start_ms, end_ms);
        samples.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn restart(&self) {
        *lock(&self.genders) = Genders::default();
    }
}

/// One connection of `speak`.
pub struct Speak {
    pub stt: Server,
    pub tts: TtsServer,
    pub api_key: ApiKey,
    /// What Soniox STT is asked; its `t0` is replaced by the time the first audio is fed.
    pub options: Options,
    /// One voice, or one per speaker (`"Daniel, Maya"`): the first is the voice otherwise.
    pub voice: String,
    pub flush: Flush,
    pub live: Arc<Mutex<Live>>,
    pub replayers: Replayers,
    /// The monotonic clock (s).
    pub clock: Clock,
    /// Drops what the mic heard of the meeting; `None`: everything is read.
    pub echo: Option<Echo>,
    /// Gets the token times of every report, on `clock`.
    pub on_tokens: Option<OnTokens>,
}

/// A line read while no `speak` runs: a TTS connection of its own.
pub struct ReplayOnce {
    pub tts: TtsServer,
    pub api_key: ApiKey,
    /// As `Speak::voice`: the first voice reads it.
    pub voice: String,
    pub clock: Clock,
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

/// What the STT side and the replayers hand the voice worker.
enum Item {
    Speaker(String),
    /// A final translation and when its original was said.
    Dst(String, Option<Span>),
    /// Speech already in the target language, with its original so far.
    Same(String, Said),
    /// `None`: the translation went quiet, no endpoint from Soniox.
    Endpoint(Option<Said>),
    /// A new connection's target language: what is pending is read in the old one first.
    Lang(String),
    Say(Line),
    End,
}

/// What the STT side and the voice worker share: whose voice is whose. Each speaker's pitch is the gender source's,
/// kept outside this lock: the audio is written without waiting for a measurement, and a sentence is measured with
/// no lock held; a speaker's stretch is measured under this lock, so a new connection's restart never falls between
/// a measurement and its report.
struct Shared {
    voices: Voices,
    /// The hz and verdict last reported per speaker: the log shows changes only.
    logged: HashMap<String, (Option<i64>, Option<Gender>)>,
    /// When the words awaiting translation, and those under translation, were said.
    seg_open: Option<Span>,
    seg_dst: Option<Span>,
    /// The translations carry their own speaker label (`dst_speaker`): the voice follows it.
    by_dst: bool,
}

impl Shared {
    fn report(&mut self, genders: &dyn GenderSource, changed: Vec<String>) -> Vec<Event> {
        let mut out = Vec::new();
        for spk in changed {
            let st = genders.stats(&spk);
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

/// What is being said since the last endpoint: what the echo check compares.
#[derive(Default)]
struct Utt {
    text: String,
    /// The verdict on the segment's translation; `None`: not judged yet.
    unit_echo: Option<bool>,
    toks: Vec<(String, f64, f64)>,
}

impl Utt {
    fn said(&self) -> Said {
        (self.text.clone(), tail_span(&self.toks, TAIL_WORDS))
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
    genders: Arc<dyn GenderSource>,
    live: Arc<Mutex<Live>>,
    tx: mpsc::UnboundedSender<Item>,
    emit: Emit,
    diarize: bool,
    utt: Mutex<Utt>,
    echo: Option<Echo>,
    on_tokens: Option<OnTokens>,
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
            Output::Tokens { finals, heard } => {
                lock(&self.utt).toks.extend(finals.iter().cloned());
                if let Some(on_tokens) = &self.on_tokens {
                    on_tokens(&finals, &heard);
                }
            }
            Output::Speech { .. } => {}
        }
    }

    fn send(&self, item: Item) {
        let _ = self.tx.send(item);
    }

    fn event(&self, mut e: Event) {
        if let Event::Mishear(m) = &mut e {
            // its audio, for checking by ear (times: already the whole stream's)
            m.pcm = Some(match (m.start_ms, m.end_ms) {
                (Some(a), Some(b)) => self.genders.audio(
                    (ms(a) - MISHEAR_CLIP_PAD_MS).max(0.0),
                    ms(b) + MISHEAR_CLIP_PAD_MS,
                ),
                _ => Vec::new(),
            });
        }
        match &e {
            Event::DstSpeaker(s) => {
                lock(&self.shared).by_dst = true;
                self.send(Item::Speaker(s.clone()));
            }
            Event::Speaker(s) if !lock(&self.shared).by_dst => self.send(Item::Speaker(s.clone())),
            _ => {}
        }
        (self.emit)(e.clone());
        if let Event::Src(text) | Event::Same(text) = &e {
            let mut utt = lock(&self.utt);
            utt.text += text;
            // a new segment's original: its translation is judged anew
            utt.unit_echo = None;
        }
        match e {
            Event::Dst(text) => {
                let echoed = self.unit_echo();
                let original = {
                    let mut s = lock(&self.shared);
                    if let Some(open) = s.seg_open.take() {
                        s.seg_dst = Some(open);
                    }
                    s.seg_dst
                };
                if !echoed {
                    self.send(Item::Dst(text, original));
                }
            }
            Event::Same(text) if lock(&self.live).speak_same => {
                // judged when it is about to be read
                let said = lock(&self.utt).said();
                self.send(Item::Same(text, said));
            }
            Event::Endpoint => {
                let events = {
                    // under the shared lock, so a new connection's restart can't fall between the two
                    let mut s = lock(&self.shared);
                    let changed = self.genders.flush();
                    s.report(&*self.genders, changed)
                };
                events.into_iter().for_each(|e| (self.emit)(e));
                let said = std::mem::take(&mut *lock(&self.utt)).said();
                self.send(Item::Endpoint(Some(said)));
            }
            _ => {}
        }
    }

    /// The segment's translation is the meeting heard through the mic: judged on its first piece, said once.
    fn unit_echo(&self) -> bool {
        let Some(echo) = &self.echo else {
            return false;
        };
        let (said, judged) = {
            let utt = lock(&self.utt);
            (utt.unit_echo.is_none().then(|| utt.said()), utt.unit_echo)
        };
        let Some((text, span)) = said else {
            return judged.unwrap_or(false);
        };
        // judged with no lock held: the check takes the guard's own
        let echoed = echo(&text, span);
        lock(&self.utt).unit_echo = Some(echoed);
        if echoed {
            (self.emit)(Event::Echo(strip(&text).to_string()));
        }
        echoed
    }

    fn heard(&self, speaker: &str, start_ms: f64, end_ms: f64) {
        let by_gender = {
            let live = lock(&self.live);
            live.voice_per_speaker && live.voice_by_gender
        };
        let events = {
            let mut s = lock(&self.shared);
            s.seg_open = Some(match s.seg_open {
                None => (start_ms, end_ms),
                Some((a, b)) => (a, b.max(end_ms)),
            });
            if by_gender {
                let changed = self.genders.speech(speaker, start_ms, end_ms);
                s.report(&*self.genders, changed)
            } else {
                Vec::new()
            }
        };
        events.into_iter().for_each(|e| (self.emit)(e));
    }
}

/// The voice worker: gathers what the STT side hands it into sentences and reads them one after the other, with the
/// lines asked for again in between.
struct Worker {
    tts: Arc<Tts>,
    /// The overlap voices; slot 0 reads on `tts`.
    tracks: Tracks<Tts>,
    rx: mpsc::UnboundedReceiver<Item>,
    shared: Arc<Mutex<Shared>>,
    genders: Arc<dyn GenderSource>,
    live: Arc<Mutex<Live>>,
    clock: Clock,
    emit: Emit,
    flush: Flush,
    /// The target language of the sentences being released now.
    lang: String,
    replayers: Replayers,
    /// This worker's entry in `replayers`.
    id: u64,
    echo: Option<Echo>,
}

/// A worker that was aborted retires too; while the thread unwinds it only stops taking lines, since a panic in `emit`
/// then would abort the process.
impl Drop for Worker {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.replayers.remove(self.id);
        } else {
            self.retire();
        }
    }
}

impl Worker {
    async fn work(mut self, mut stop: watch::Receiver<bool>) -> Result<(), TtsError> {
        self.tts.start();
        // a panic is held until the lines waiting are answered and the connection is closed, as Python's `finally`
        let result = tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => Ok(Ok(())),
            r = AssertUnwindSafe(self.run()).catch_unwind() => r,
        };
        // a track's panic is held the same way
        let closed = AssertUnwindSafe(self.tracks.close()).catch_unwind().await;
        self.retire();
        self.tts.close().await;
        let result = match (result, closed) {
            (Ok(_), Err(panic)) => Err(panic),
            (result, _) => result,
        };
        result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }

    /// Takes no more lines, and answers those asked for but not read: the window must not wait for them forever.
    fn retire(&mut self) {
        self.replayers.remove(self.id);
        while let Ok(item) = self.rx.try_recv() {
            if let Item::Say(line) = item {
                (self.emit)(Event::Replayed(Replayed::Failed {
                    token: line.token,
                    error: SPEAK_STOPPED.into(),
                }));
            }
        }
    }

    async fn run(&mut self) -> Result<(), TtsError> {
        let mut buf = SentenceBuffer::new(MAX_CHARS);
        let mut speaker: Option<String> = None;
        // when the originals of the buffered translation were said
        let mut held: Option<Span> = None;
        let mut repeats = Repeats::default();
        // the buffer holds speech already in the target language: its original so far
        let mut same_of: Option<Said> = None;
        loop {
            if lock(&self.live).overlap {
                // at once, or as soon as it is switched on
                self.tracks.warm();
            }
            let wait = if buf.at_sentence_end() {
                self.flush.end
            } else if strip(buf.pending()).chars().count() >= self.flush.min_chunk {
                self.flush.burst
            } else {
                self.flush.idle
            };
            let item = match tokio::time::timeout(wait, self.rx.recv()).await {
                // translation went quiet: read what we have
                Err(_) => Item::Endpoint(None),
                Ok(None) => Item::End,
                Ok(Some(item)) => item,
            };
            let ended = matches!(item, Item::End);
            let (mut next_speaker, mut next_lang, mut again) = (None, None, None);
            // the sentences now ready were said then; what stays pending
            let (mut span, mut rest) = (held, held);
            let mut ready = match item {
                Item::End => buf.flush(),
                Item::Endpoint(original) => {
                    // the whole utterance
                    if let Some(o) = original
                        && !o.0.is_empty()
                        && same_of.is_some()
                    {
                        same_of = Some(o);
                    }
                    buf.flush()
                }
                Item::Speaker(s) => {
                    // a blank label is no speaker, as Python's `if next_speaker`
                    next_speaker = Some(s).filter(|s| !s.is_empty() && speaker.as_ref() != Some(s));
                    // what is pending was the previous speaker's: read in their voice (and on their track)
                    let per_speaker = {
                        let live = lock(&self.live);
                        live.voice_per_speaker || live.overlap
                    };
                    if next_speaker.is_some() && per_speaker {
                        buf.flush()
                    } else {
                        Vec::new()
                    }
                }
                Item::Dst(text, original) => {
                    same_of = None;
                    if let Some(original) = original {
                        // a sentence this piece releases is mostly the text already waiting: its original is the
                        // waiting text's, not mixed with the next segment's audio
                        span = held.or(Some(original));
                        rest = Some(original);
                    }
                    buf.push(&text)
                }
                Item::Same(text, original) => {
                    same_of = Some(original);
                    buf.push(&text)
                }
                Item::Lang(lang) => {
                    next_lang = Some(lang);
                    same_of = None;
                    buf.flush()
                }
                // after the sentence being read; yours stay pending
                Item::Say(line) => {
                    again = Some(line);
                    Vec::new()
                }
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
            if !ready.is_empty()
                && let (Some((text, span)), Some(echo)) = (&same_of, &self.echo)
                && echo(text, *span)
            {
                (self.emit)(Event::Echo(ready.join(" ")));
                ready.clear();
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
                    if lock(&self.live).overlap {
                        // read on the speaker's own track, this loop goes on at once
                        let voice = self.pick(speaker.as_deref(), &sentence, span);
                        self.tracks.say(speaker.as_deref(), &sentence, voice);
                        continue;
                    }
                    if self.tracks.started() {
                        // overlap was just switched off: what the tracks hold comes first
                        self.tracks.idle().await;
                    }
                    let voice = self.pick(speaker.as_deref(), &sentence, span);
                    let speed = lock(&self.live).tts_speed;
                    let said = self
                        .tts
                        .say(&sentence, voice.as_deref(), Some(&self.lang), speed)
                        .await;
                    match said {
                        Ok(_) => {}
                        Err(TtsError::Server(why)) => (self.emit)(Event::Error(why)),
                        Err(e) => return Err(e),
                    }
                }
            }
            if let Some(line) = again {
                let live = lock(&self.live).clone();
                replay(&self.tts, &live, &self.emit, line).await?;
            }
            if next_speaker.is_some() {
                speaker = next_speaker;
            }
            if let Some(lang) = next_lang {
                // each track reads what it holds in the old language first; a connection reading nothing changes now
                self.tracks.language(&lang);
                self.lang = lang;
            }
            if ended {
                self.tracks.finish().await;
                return Ok(());
            }
        }
    }

    /// The voice for a sentence of this speaker's (`None`: the connection's own). By gender: the pitch of the
    /// sentence's own original when clear and the speaker is not settled, else the speaker's verdict; each choice is
    /// reported (`voice_pick`).
    fn pick(&self, speaker: Option<&str>, sentence: &str, span: Option<Span>) -> Option<String> {
        let (per_speaker, by_gender) = {
            let live = lock(&self.live);
            (live.voice_per_speaker, live.voice_by_gender)
        };
        if !per_speaker {
            return None;
        }
        if !by_gender {
            return Some(lock(&self.shared).voices.get(speaker, None));
        }
        // the sentence measured with no lock held; it reads only the tape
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
            |(a, b)| self.genders.sentence(a, b),
        );
        let mut s = lock(&self.shared);
        // their latest words count too; flushed under the shared lock, so a new connection's restart can't fall
        // between the flush and the verdict
        let changed = self.genders.flush();
        let mut events = s.report(&*self.genders, changed);
        let label = self.genders.gender(speaker);
        let mut v = s.voices.get(speaker, label);
        if own.is_some() && self.genders.settled(speaker) {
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

/// A line read again on `tts` in its own language for this stream only (`_replay`), answered by `replayed`: the line,
/// or why it was not read. A Soniox error is the answer; another TTS failure is returned.
pub async fn replay(tts: &Tts, live: &Live, emit: &Emit, line: Line) -> Result<(), TtsError> {
    let Line { text, lang, token } = line;
    let answer = if !live.voice {
        Replayed::Failed {
            token,
            error: VOICE_OFF.into(),
        }
    } else {
        match tts.say(&text, None, Some(&lang), live.tts_speed).await {
            Ok(true) => Replayed::Read { token, text, lang },
            Ok(false) => Replayed::Failed {
                token,
                error: REPLAY_LOST.into(),
            },
            Err(TtsError::Server(why)) => Replayed::Failed { token, error: why },
            Err(e) => return Err(e),
        }
    };
    emit(Event::Replayed(answer));
    Ok(())
}

/// Reads `line` while no `speak` runs (push-to-talk between presses), on a TTS connection opened for it and closed
/// after; answered by `replayed`, as a line read during `speak`.
pub async fn replay_once(
    cfg: ReplayOnce,
    live: &Live,
    line: Line,
    meter: Box<dyn Meter + Send>,
    emit: Emit,
) -> Result<(), TtsError> {
    let tts_emit = Arc::clone(&emit);
    let tts = Tts::new(
        cfg.tts,
        cfg.api_key.expose(),
        &line.lang,
        Voices::new(&cfg.voice).main(),
        cfg.clock,
        meter,
        Box::new(move |e| tts_emit(e)),
    );
    let result = replay(&tts, live, &emit, line).await;
    tts.close().await;
    result
}

/// What every STT connection is asked besides its languages, and how a connection after a switch is built.
struct Ask {
    /// The languages the caller's options were given for, and their hints.
    given: (String, String),
    hints: Vec<String>,
    terms: Vec<String>,
    translate: bool,
    translation_terms: Vec<serde_json::Value>,
    diarize: bool,
    repair: Option<(Arc<RepairFn>, Duration)>,
}

impl Ask {
    fn of(o: &Options) -> Self {
        Ask {
            given: (o.src.clone(), o.dst.clone()),
            hints: o.hints.clone(),
            terms: o.terms.clone(),
            translate: o.translate,
            translation_terms: o.translation_terms.clone(),
            diarize: o.diarize,
            repair: o
                .repair
                .as_ref()
                .map(|r| (Arc::clone(&r.repair), r.timeout)),
        }
    }

    /// A connection in `langs`: the caller's hints when they were given for them, else hints from them; the repair
    /// into their target.
    fn options(&self, langs: &(String, String), clock: &Clock) -> Options {
        let mut o = Options::new(&langs.0, &langs.1);
        if *langs == self.given {
            o.hints = self.hints.clone();
        }
        o.terms = self.terms.clone();
        o.translate = self.translate;
        o.translation_terms = self.translation_terms.clone();
        o.diarize = self.diarize;
        o.repair = self.repair.as_ref().map(|(repair, timeout)| {
            let clock = Arc::clone(clock);
            Repair::new(Arc::clone(repair), &langs.1, Box::new(move || clock())).timeout(*timeout)
        });
        o
    }
}

type Running<'a> = Pin<Box<dyn Future<Output = (usize, Result<(), ClientError>)> + Send + 'a>>;

/// What every STT connection of one `speak` shares.
struct Dial<'a> {
    stt: &'a Server,
    api_key: &'a ApiKey,
    clock: &'a Clock,
    tap: &'a Tap,
}

impl<'a> Dial<'a> {
    /// Connection `k` on `feed`'s audio: its outputs move by `base_ms` (where its audio starts in the whole stream)
    /// and wait behind `gate` until the connections before it have ended.
    fn open(
        &self,
        k: usize,
        mut options: Options,
        feed: &mut Feed,
        mut meter: Box<dyn Meter + Send>,
        gate: Arc<Mutex<Gate<Output>>>,
        base_ms: f64,
    ) -> Running<'a> {
        let Dial {
            stt,
            api_key,
            clock,
            tap,
        } = *self;
        options.t0 = feed.t0_asked();
        let chunks = feed.chunks();
        Box::pin(async move {
            let mut on_output = |o: Output| {
                let o = shifted(o, base_ms);
                lock(&gate).call(o, &mut |o| tap.output(o));
            };
            let r = translate(
                stt,
                api_key.expose(),
                options,
                chunks,
                &**clock,
                &mut *meter,
                &mut on_output,
            )
            .await;
            (k, r)
        })
    }
}

/// A connection's times, which count from its own first sample, moved to where its audio sits in the whole stream.
fn shifted(o: Output, base_ms: f64) -> Output {
    let at = |n: Num| Num::Float(ms(n) + base_ms);
    match o {
        Output::Speech {
            speaker,
            start_ms,
            end_ms,
        } => Output::Speech {
            speaker,
            start_ms: at(start_ms),
            end_ms: end_ms.map(at),
        },
        Output::Event(Event::Mishear(mut m)) => {
            m.start_ms = m.start_ms.map(at);
            m.end_ms = m.end_ms.map(at);
            Output::Event(Event::Mishear(m))
        }
        o => o,
    }
}

/// `translate` plus the voice: every STT event is passed to `emit`, then final translations are read through Soniox
/// TTS, which adds `tts_start`, `audio`, `tts_end` (track 0), `voice_pick` and `pitch` (with `voice_by_gender`), and
/// `error` for a sentence Soniox refused. `genders` hears the audio sent when diarizing (or repairing) and gives each
/// speaker's gender. `stt_meter` gives each STT connection its meter, `tts_meter` each TTS connection.
///
/// With `Live::overlap`, sentences are read on up to two TTS connections at once ([`Tracks`]): the second one's
/// `tts_start`, `audio` and `tts_end` carry track 1. Dropping the future stops the voice as a failure does.
///
/// When `Live::langs` changes, the audio from that chunk on goes to a new connection at once, and the old one is
/// finalized and ends: what was said before is still translated and read in the old language, then `target` and the
/// new connection's results follow, with the speakers numbered anew. A line given to `Speak::replayers` is read after
/// the sentence being read. A failing STT connection or audio source stops the voice at once (the backlog is not
/// read, lines waiting are answered that the voice stopped).
pub async fn speak<S>(
    cfg: Speak,
    audio: S,
    genders: Box<dyn GenderSource>,
    stt_meter: &mut (dyn FnMut() -> Box<dyn Meter + Send> + Send),
    mut tts_meter: Box<dyn FnMut() -> Box<dyn Meter + Send> + Send>,
    emit: Emit,
) -> Result<(), SpeakError>
where
    S: Stream<Item = Result<Chunk, AudioError>> + Send,
{
    let Speak {
        stt,
        tts,
        api_key,
        options,
        voice,
        flush,
        live,
        replayers,
        clock,
        echo,
        on_tokens,
    } = cfg;
    let taped = options.diarize || options.repair.is_some();
    let diarize = options.diarize;
    let ask = Ask::of(&options);
    let given = (options.src.clone(), options.dst.clone());
    let mut langs = lock(&live).langs.clone().unwrap_or_else(|| given.clone());
    let voices = Voices::new(&voice);
    let main_voice = voices.main().to_owned();
    let tts_emit = Arc::clone(&emit);
    let main = Arc::new(Tts::new(
        tts.clone(),
        api_key.expose(),
        &langs.1,
        &main_voice,
        Arc::clone(&clock),
        tts_meter(),
        Box::new(move |e| tts_emit(e)),
    ));
    let tracks = Tracks::new(
        Arc::clone(&main),
        &langs.1,
        Box::new({
            let (api_key, clock, emit) = (api_key.clone(), Arc::clone(&clock), Arc::clone(&emit));
            move |k, lang| {
                let emit = Arc::clone(&emit);
                Arc::new(Tts::new(
                    tts.clone(),
                    api_key.expose(),
                    lang,
                    &main_voice,
                    Arc::clone(&clock),
                    tts_meter(),
                    Box::new(move |e| emit(on_track(e, k as u64))),
                ))
            }
        }),
        Arc::clone(&emit),
        {
            let live = Arc::clone(&live);
            Arc::new(move || lock(&live).tts_speed)
        },
        Arc::clone(&clock),
    );
    let genders: Arc<dyn GenderSource> = Arc::from(genders);
    let shared = Arc::new(Mutex::new(Shared {
        voices,
        logged: HashMap::new(),
        seg_open: None,
        seg_dst: None,
        by_dst: false,
    }));
    let (tx, rx) = mpsc::unbounded_channel();
    // dropped with this future, `stop` stops the worker as a failure does
    let (stop, stopped) = watch::channel(false);
    let id = replayers.add(tx.clone());
    let worker = tokio::spawn(
        Worker {
            tts: main,
            tracks,
            rx,
            shared: Arc::clone(&shared),
            genders: Arc::clone(&genders),
            live: Arc::clone(&live),
            clock: Arc::clone(&clock),
            emit: Arc::clone(&emit),
            flush,
            lang: langs.1.clone(),
            replayers,
            id,
            echo: echo.clone(),
        }
        .work(stopped),
    );

    let tap = Tap {
        shared: Arc::clone(&shared),
        genders: Arc::clone(&genders),
        live: Arc::clone(&live),
        tx: tx.clone(),
        emit: Arc::clone(&emit),
        diarize,
        utt: Mutex::default(),
        echo,
        on_tokens,
    };
    // a new connection's target and speakers, once every connection before it has ended
    let switched = |langs: &(String, String)| {
        {
            let mut s = lock(&shared);
            // the old connection's audio times mean nothing to the new one
            s.seg_open = None;
            s.seg_dst = None;
            if diarize {
                s.voices = Voices::new(&voice);
                genders.restart();
                s.logged.clear();
                s.by_dst = false;
            }
        }
        let _ = tx.send(Item::Lang(langs.1.clone()));
        emit(Event::Target(langs.0.clone(), langs.1.clone()));
    };

    let mut feed = Feed::new(Arc::clone(&clock));
    let first = if langs == given {
        options
    } else {
        ask.options(&langs, &clock)
    };
    let mut gates = vec![Arc::new(Mutex::new(Gate::new(true)))];
    let mut conn_langs = vec![langs.clone()];
    let mut results: Vec<Option<Result<(), ClientError>>> = vec![None];
    let dial = Dial {
        stt: &stt,
        api_key: &api_key,
        clock: &clock,
        tap: &tap,
    };
    let mut running: FuturesUnordered<Running> = FuturesUnordered::new();
    running.push(dial.open(0, first, &mut feed, stt_meter(), Arc::clone(&gates[0]), 0.0));
    // the connection whose results are being handed on: those after it wait
    let mut head = 0;
    let mut audio = pin!(audio);
    let mut fed = false;
    // where the chunk being handed on starts in the whole stream (ms), counted only when the audio is taped
    let (mut samples, mut at_ms) = (0u64, 0.0);
    let result = loop {
        tokio::select! {
            biased;
            Some((k, r)) = running.next() => {
                results[k] = Some(r);
                let mut failed = None;
                while head < results.len() {
                    match results[head].take() {
                        None => break,
                        Some(Err(e)) => {
                            failed = Some(e);
                            break;
                        }
                        Some(Ok(())) => {
                            results[head] = Some(Ok(()));
                            head += 1;
                            if head < gates.len() {
                                switched(&conn_langs[head]);
                                lock(&gates[head]).release(&mut |o| tap.output(o));
                            }
                        }
                    }
                }
                if let Some(e) = failed {
                    break Err(SpeakError::Stt(e));
                }
                if head == results.len() {
                    break Ok(());
                }
            }
            chunk = audio.next(), if !fed => match chunk {
                None => {
                    feed.put(None);
                    fed = true;
                }
                Some(Err(e)) => break Err(SpeakError::Audio(e)),
                Some(Ok(chunk)) => {
                    if taped && let Chunk::Audio(pcm) = &chunk {
                        at_ms = samples as f64 * 1000.0 / f64::from(IN_RATE);
                        samples += pcm.len() as u64 / 2;
                        genders.write(pcm);
                    }
                    let want = lock(&live).langs.clone();
                    if let Some(want) = want
                        && want != langs
                        && !matches!(chunk, Chunk::Finalize)
                    {
                        feed.put(Some(Chunk::Finalize));
                        feed.put(None);
                        langs = want;
                        feed = Feed::new(Arc::clone(&clock));
                        let k = results.len();
                        gates.push(Arc::new(Mutex::new(Gate::new(false))));
                        conn_langs.push(langs.clone());
                        results.push(None);
                        let options = ask.options(&langs, &clock);
                        let gate = Arc::clone(&gates[k]);
                        running.push(dial.open(k, options, &mut feed, stt_meter(), gate, at_ms));
                    }
                    feed.put(Some(chunk));
                }
            },
        }
    };
    drop(running);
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
