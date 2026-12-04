//! `mt/soniox.py`'s `_Tracks` and `_on_track`: with `Live::overlap`, sentences go to up to [`OVERLAP_VOICES`] slots,
//! each with a TTS connection and a Player track of its own, so the next speaker's voice starts while the previous
//! one is still being read.
//!
//! A speaker keeps their slot while it has sentences to read (their own order is kept); a speaker with fewer than
//! [`OVERLAP_MIN_SENTENCES`] read so far goes behind the voice read last, as without overlap; otherwise the free slot
//! used least recently (a new speaker lands next to the one still playing). With every slot busy, the next voice
//! waits behind the slot with the least to read.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mt_core::events::Event;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::client::lock;
use super::tts::{Tts, TtsError};

/// Voices at once: a third gave almost nothing more (37% against 36% of speaker changes saving 1 s or more).
pub const OVERLAP_VOICES: usize = 2;
/// A speaker gets a voice of their own only after this many sentences in this connection: a label Soniox made up for
/// a moment would read one person twice at once.
pub const OVERLAP_MIN_SENTENCES: u64 = 2;
/// How often [`Tracks::idle`] looks again.
const IDLE_POLL: Duration = Duration::from_millis(20);

pub type Said<'a> = Pin<Box<dyn Future<Output = Result<bool, TtsError>> + Send + 'a>>;
type Emit = Arc<dyn Fn(Event) + Send + Sync>;
type Make<T> = Box<dyn FnMut(usize, &str) -> Arc<T> + Send>;
type Speaker = Option<String>;

/// What a slot reads with: a TTS connection, as [`Tts`].
pub trait TrackVoice: Send + Sync + 'static {
    /// Opens the connection in the background and keeps it alive.
    fn start(&self);
    /// Reads one sentence between `tts_start` and `tts_end`, as [`Tts::say`].
    fn say<'a>(
        &'a self,
        text: &'a str,
        voice: Option<&'a str>,
        language: &'a str,
        speed: f64,
    ) -> Said<'a>;
    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

impl TrackVoice for Tts {
    fn start(&self) {
        Tts::start(self);
    }

    fn say<'a>(
        &'a self,
        text: &'a str,
        voice: Option<&'a str>,
        language: &'a str,
        speed: f64,
    ) -> Said<'a> {
        Box::pin(Tts::say(self, text, voice, Some(language), speed))
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(Tts::close(self))
    }
}

/// An event of a track's connection as the session gets it: `tts_start`, `tts_end` and `audio` say their track.
pub fn on_track(e: Event, k: u64) -> Event {
    match e {
        Event::TtsStart { text, .. } => Event::TtsStart { track: k, text },
        Event::TtsEnd { .. } => Event::TtsEnd { track: k },
        Event::Audio { pcm, .. } => Event::Audio { track: k, pcm },
        other => other,
    }
}

enum Job {
    Say {
        text: String,
        voice: Option<String>,
        /// The connection the speaker's number belongs to, and the speaker.
        conn: u64,
        who: Speaker,
    },
    Lang(String),
    End,
}

struct Slot {
    jobs: VecDeque<Job>,
    saying: bool,
    used: f64,
}

struct State {
    slots: Vec<Slot>,
    /// Each connection's language, by number.
    langs: Vec<String>,
    of: HashMap<Speaker, usize>,
    /// Sentences given to read in this connection, per speaker.
    count: HashMap<Speaker, u64>,
    /// Sentences given to a slot and not read yet, per speaker.
    left: HashMap<Speaker, u64>,
    /// The connection the speaker numbers belong to ([`Tracks::language`]).
    conn: u64,
    last: Option<usize>,
}

/// The slots of one `speak`: slot 0 reads on the main connection, the others on connections `make` opens.
pub struct Tracks<T: TrackVoice> {
    /// Behind a mutex so the worker's future, which holds `&Tracks` across `idle`, stays `Send`.
    make: Mutex<Make<T>>,
    emit: Emit,
    speed: Arc<dyn Fn() -> f64 + Send + Sync>,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    tts: Vec<Arc<T>>,
    state: Arc<Mutex<State>>,
    wake: Vec<Arc<Notify>>,
    /// Each slot's task; `None` once it was awaited.
    tasks: Vec<Option<JoinHandle<()>>>,
    /// What a connection opened now starts in.
    lang: String,
}

impl<T: TrackVoice> Tracks<T> {
    /// `main` reads slot 0 in `lang`; `make(k, lang)` opens slot k's connection; `emit` gets a slot's failures;
    /// `speed` is read for every sentence; `clock` is the monotonic clock (s).
    pub fn new(
        main: Arc<T>,
        lang: &str,
        make: Make<T>,
        emit: Emit,
        speed: Arc<dyn Fn() -> f64 + Send + Sync>,
        clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    ) -> Self {
        Tracks {
            make: Mutex::new(make),
            emit,
            speed,
            clock,
            tts: vec![main],
            state: Arc::new(Mutex::new(State {
                slots: Vec::new(),
                langs: vec![lang.to_owned()],
                of: HashMap::new(),
                count: HashMap::new(),
                left: HashMap::new(),
                conn: 0,
                last: None,
            })),
            wake: Vec::new(),
            tasks: Vec::new(),
            lang: lang.to_owned(),
        }
    }

    /// A slot was opened.
    pub fn started(&self) -> bool {
        !self.tasks.is_empty()
    }

    /// Opens every slot's connection now and keeps it alive, so a second voice's first sentence does not wait for
    /// the handshake (1.5 s instead of 0.5–0.7 s measured on a real meeting). Keep-alives are not billed.
    pub fn warm(&mut self) {
        while self.tts.len() < OVERLAP_VOICES {
            self.connect();
        }
    }

    fn connect(&mut self) {
        let k = self.tts.len();
        let t = (lock(&self.make))(k, &self.lang);
        t.start();
        self.tts.push(t);
        lock(&self.state).langs.push(self.lang.clone());
    }

    fn open(&mut self, k: usize) {
        if k >= self.tts.len() {
            self.connect();
        }
        lock(&self.state).slots.push(Slot {
            jobs: VecDeque::new(),
            saying: false,
            used: 0.0,
        });
        let wake = Arc::new(Notify::new());
        self.wake.push(Arc::clone(&wake));
        self.tasks.push(Some(tokio::spawn(run(
            k,
            Arc::clone(&self.tts[k]),
            Arc::clone(&self.state),
            wake,
            Arc::clone(&self.emit),
            Arc::clone(&self.speed),
        ))));
    }

    /// Slot `k` still has a sentence to read (a slot whose task ended never will).
    pub fn busy(&self, k: usize) -> bool {
        busy(&lock(&self.state), &self.tasks, k)
    }

    fn choose(&self, st: &mut State, speaker: &Speaker) -> usize {
        let cur = st.of.get(speaker).copied();
        let k = match cur {
            // still reading theirs: after it
            Some(cur) if st.left.get(speaker).copied().unwrap_or(0) > 0 => cur,
            _ if st.count.get(speaker).copied().unwrap_or(0) < OVERLAP_MIN_SENTENCES => {
                st.last.unwrap_or(0)
            }
            _ => {
                let free: Vec<usize> = (0..OVERLAP_VOICES)
                    .filter(|&j| !busy(st, &self.tasks, j))
                    .collect();
                if free.is_empty() {
                    (0..OVERLAP_VOICES)
                        .min_by_key(|&j| st.slots[j].jobs.len())
                        .unwrap_or(0)
                } else if let Some(cur) = cur.filter(|c| free.contains(c)) {
                    cur
                } else {
                    let used = |j: usize| st.slots.get(j).map_or(-1.0, |s| s.used);
                    free.iter()
                        .copied()
                        .min_by(|&a, &b| used(a).total_cmp(&used(b)))
                        .unwrap_or(0)
                }
            }
        };
        st.of.insert(speaker.clone(), k);
        *st.count.entry(speaker.clone()).or_default() += 1;
        st.last = Some(k);
        k
    }

    /// Gives `sentence` of `speaker` to a slot to read in `voice` (`None`: the connection's).
    pub fn say(&mut self, speaker: Option<&str>, sentence: &str, voice: Option<String>) {
        let speaker = speaker.map(str::to_owned);
        let k = {
            let mut st = lock(&self.state);
            self.choose(&mut st, &speaker)
        };
        while self.tasks.len() <= k {
            self.open(self.tasks.len());
        }
        {
            let mut st = lock(&self.state);
            st.slots[k].used = (self.clock)();
            *st.left.entry(speaker.clone()).or_default() += 1;
            let conn = st.conn;
            st.slots[k].jobs.push_back(Job::Say {
                text: sentence.to_owned(),
                voice,
                conn,
                who: speaker,
            });
        }
        self.wake[k].notify_one();
    }

    /// A new connection in another language: each slot reads what it holds in the old one first; the speakers are
    /// numbered anew.
    pub fn language(&mut self, lang: &str) {
        {
            let mut st = lock(&self.state);
            for slot in &mut st.slots {
                slot.jobs.push_back(Job::Lang(lang.to_owned()));
            }
            let opened = st.slots.len();
            for l in st.langs.iter_mut().skip(opened) {
                *l = lang.to_owned();
            }
            st.of.clear();
            st.count.clear();
            // the old numbers' sentences are still read, under the old generation
            st.left.clear();
            st.conn += 1;
            st.last = None;
        }
        self.wake.iter().for_each(|w| w.notify_one());
        self.lang = lang.to_owned();
    }

    /// Until every slot has read what it was given.
    pub async fn idle(&self) {
        while (0..self.tasks.len()).any(|k| self.busy(k)) {
            tokio::time::sleep(IDLE_POLL).await;
        }
    }

    /// Reads what was given, then stops.
    pub async fn finish(&mut self) {
        {
            let mut st = lock(&self.state);
            for slot in &mut st.slots {
                slot.jobs.push_back(Job::End);
            }
        }
        self.wake.iter().for_each(|w| w.notify_one());
        if let Some(panic) = join(&mut self.tasks).await {
            std::panic::resume_unwind(panic);
        }
    }

    /// Stops every slot at once and closes the connections the slots opened (the main one is the caller's); a slot
    /// that panicked panics here, once they are closed.
    pub async fn close(&mut self) {
        self.tasks.iter().flatten().for_each(JoinHandle::abort);
        let panic = join(&mut self.tasks).await;
        for t in &self.tts[1..] {
            t.close().await;
        }
        if let Some(panic) = panic {
            std::panic::resume_unwind(panic);
        }
    }

    /// Each connection's language, by number.
    pub fn languages(&self) -> Vec<String> {
        lock(&self.state).langs.clone()
    }

    /// The slot `speaker`'s sentences go to in this connection.
    pub fn slot_of(&self, speaker: Option<&str>) -> Option<usize> {
        lock(&self.state)
            .of
            .get(&speaker.map(str::to_owned))
            .copied()
    }

    #[doc(hidden)]
    pub fn count(&self, speaker: Option<&str>) -> u64 {
        lock(&self.state)
            .count
            .get(&speaker.map(str::to_owned))
            .copied()
            .unwrap_or(0)
    }

    #[doc(hidden)]
    pub fn set_count(&self, speaker: Option<&str>, n: u64) {
        lock(&self.state)
            .count
            .insert(speaker.map(str::to_owned), n);
    }

    /// Ends slot `k`'s task, as a slot whose task failed.
    #[doc(hidden)]
    pub async fn abort(&mut self, k: usize) {
        if let Some(task) = &self.tasks[k] {
            task.abort();
        }
        if let Some(panic) = join(&mut self.tasks[k..=k]).await {
            std::panic::resume_unwind(panic);
        }
    }
}

impl<T: TrackVoice> Drop for Tracks<T> {
    fn drop(&mut self) {
        self.tasks.iter().flatten().for_each(JoinHandle::abort);
    }
}

/// Waits for every task not awaited yet; the first one's panic, if any panicked. A handle is let go only once its
/// task ended, so a `join` dropped midway leaves the rest for `close` to stop.
async fn join(tasks: &mut [Option<JoinHandle<()>>]) -> Option<Box<dyn Any + Send>> {
    let mut panic = None;
    for task in tasks {
        let Some(handle) = task.as_mut() else {
            continue;
        };
        let ended = handle.await;
        *task = None;
        if let Err(e) = ended
            && e.is_panic()
        {
            panic.get_or_insert(e.into_panic());
        }
    }
    panic
}

fn busy(st: &State, tasks: &[Option<JoinHandle<()>>], k: usize) -> bool {
    let ended = tasks
        .get(k)
        .is_some_and(|t| t.as_ref().is_none_or(JoinHandle::is_finished));
    if k >= st.slots.len() || ended {
        return false;
    }
    st.slots[k].saying || !st.slots[k].jobs.is_empty()
}

/// A sentence's end, however its reading ended (Python's `finally`): the slot is free and the speaker has one less
/// to read, unless the label belongs to an older connection.
struct Read<'a> {
    state: &'a Mutex<State>,
    k: usize,
    conn: u64,
    who: Speaker,
}

impl Drop for Read<'_> {
    fn drop(&mut self) {
        let mut st = lock(self.state);
        st.slots[self.k].saying = false;
        let conn = st.conn;
        if self.conn == conn
            && let Some(n) = st.left.get_mut(&self.who)
            && *n > 0
        {
            *n -= 1;
        }
    }
}

async fn run<T: TrackVoice>(
    k: usize,
    tts: Arc<T>,
    state: Arc<Mutex<State>>,
    wake: Arc<Notify>,
    emit: Emit,
    speed: Arc<dyn Fn() -> f64 + Send + Sync>,
) {
    loop {
        let (job, lang) = loop {
            {
                let mut st = lock(&state);
                if let Some(job) = st.slots[k].jobs.pop_front() {
                    match &job {
                        Job::Lang(l) => st.langs[k] = l.clone(),
                        Job::Say { .. } => st.slots[k].saying = true,
                        Job::End => {}
                    }
                    break (job, st.langs[k].clone());
                }
            }
            wake.notified().await;
        };
        let Job::Say {
            text,
            voice,
            conn,
            who,
        } = job
        else {
            if matches!(job, Job::End) {
                return;
            }
            continue;
        };
        let _read = Read {
            state: &state,
            k,
            conn,
            who,
        };
        // e.g. the handshake refused: this sentence is lost, the slot goes on with the next one
        if let Err(e) = tts.say(&text, voice.as_deref(), &lang, speed()).await {
            emit(Event::Error(match e {
                TtsError::Connect(why) | TtsError::Server(why) => why,
                other => other.to_string(),
            }));
        }
    }
}
