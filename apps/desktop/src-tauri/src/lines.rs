//! The live transcript window's side in the app (`mt/transcriptwin.py`, and `app.py`'s `replay_line`,
//! `prefetch_line`, `_line_translation`): each run's sentences of both directions through `mt_core::transcript`, the
//! 500 newest kept with the line being said, a line read into the meeting with the Speak voice, translated by the AI
//! first when it is not in that language yet (on a click, or ahead when the mouse rests on its button).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use mt_core::events::{Direction, Event, ReplayToken};
use mt_core::pricing::LocalTime;
use mt_core::transcript::{self, Entry, EntryIds, Item, Live as Said, TITLE, Transcript};
use mt_core::usage;
use mt_engine::linetrans;
use mt_engine::llm::Term;
use mt_engine::mishear::SharedEnv;
use mt_engine::proxy::Proxies;
use mt_engine::session::{Clock, parse_translation_terms};
use mt_platform::{local_time, now_epoch};
use serde::Serialize;

use crate::live::{Live, POLL_EVERY, Run};
use crate::options::Mode;
use crate::watch::slot;

/// The Tauri event carrying each [`Update`].
pub const LINES_EVENT: &str = "mt-lines";
/// Older lines leave the window (`transcriptwin.MAX_ENTRIES`).
pub const MAX_ENTRIES: usize = 500;
/// The ids of the notes window's lines start here, above any row's (`noteswin.is_note`); within JavaScript's exact
/// integers.
pub const NOTE_BASE: u64 = 1 << 52;
/// Translations kept, oldest dropped first (`_line_cache`).
const MAX_JOBS: usize = 2000;
const GONE: &str = "Dòng này không còn trong bản ghi.";
const NO_TRANSLATION: &str = "Dòng này không có bản dịch để dịch lại.";
const NO_ANSWER: &str = "AI không trả lời kịp.";
const EMPTY_NOTE: &str = "Dòng này trống.";

/// What the app's AI calls get: the keys' environment, the usage log's clock, the proxy.
#[derive(Clone)]
pub struct Ai {
    pub env: SharedEnv,
    pub clock: Arc<dyn usage::Clock + Send + Sync>,
    pub proxies: Proxies,
}

/// The real engine's AI reads the process environment, as the Soniox key; the replay's reads nothing, so it never
/// reaches a provider.
pub fn ai_for(mode: Mode) -> Ai {
    let env: SharedEnv = match mode {
        Mode::Replay => Arc::new(|_| None),
        Mode::Real => Arc::new(|name| std::env::var_os(name)),
    };
    let proxies = match mode {
        Mode::Replay => Proxies::default(),
        Mode::Real => Proxies::system(),
    };
    Ai {
        env,
        clock: Arc::new(Wall(Instant::now())),
        proxies,
    }
}

struct Wall(Instant);

impl usage::Clock for Wall {
    fn now(&self) -> LocalTime {
        local_time(now_epoch())
    }

    fn perf_counter(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

/// The transcript's clock: wall time, the session's monotonic clock (the echo guard's), local time.
struct Times(Clock);

impl transcript::Clock for Times {
    fn time(&self) -> f64 {
        now_epoch()
    }

    fn monotonic(&self) -> f64 {
        (self.0)()
    }

    fn local(&self, t: f64) -> transcript::LocalTime {
        let l = local_time(t);
        transcript::LocalTime {
            year: l.year as i32,
            month: l.month,
            day: l.day,
            hour: l.hour,
            minute: l.minute,
            second: l.second,
        }
    }
}

/// One change for the window, numbered: a row written, or a direction's line being said (empty texts: none).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Update {
    Row { seq: u64, row: Entry },
    Live { seq: u64, line: Said },
}

impl Update {
    pub fn seq(&self) -> u64 {
        match self {
            Update::Row { seq, .. } | Update::Live { seq, .. } => *seq,
        }
    }
}

/// Everything the window shows, as of update `seq`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinesView {
    pub seq: u64,
    pub rows: Vec<Entry>,
    pub live: Vec<Said>,
}

/// A line handed to the Speak voice: its request and the words read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sent {
    pub token: ReplayToken,
    pub text: String,
}

pub type OnUpdate = Arc<dyn Fn(Update) + Send + Sync>;

type Answer = Option<Result<String, String>>;
type Job = Arc<(Mutex<Answer>, Condvar)>;

#[derive(Default)]
struct State {
    transcript: Option<Transcript<Times>>,
    rows: VecDeque<Entry>,
    live: [Option<Said>; 2],
    seq: u64,
    /// The direction translates (its `config`): a `target` change keeps it.
    translate: [bool; 2],
    jobs: HashMap<(u64, String), Job>,
    order: VecDeque<(u64, String)>,
    /// A notes line's text to its id: its translation is kept per text.
    notes: HashMap<String, u64>,
}

struct Shared {
    live: Live,
    clock: Clock,
    ai: Ai,
    on_update: OnUpdate,
    ids: EntryIds,
    /// What the transcript's listener got, taken under `state` (the transcript sits inside it).
    outbox: Arc<Mutex<Vec<Item>>>,
    state: Mutex<State>,
    replays: AtomicU64,
    ticking: AtomicBool,
}

/// The live transcript; every call may come from any thread.
#[derive(Clone)]
pub struct Lines(Arc<Shared>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lines {
    /// Follows `live`'s runs; its events come through [`Lines::feed`].
    pub fn new(live: Live, clock: Clock, ai: Ai, on_update: OnUpdate) -> Lines {
        let lines = Lines(Arc::new(Shared {
            live: live.clone(),
            clock,
            ai,
            on_update,
            ids: EntryIds::new(),
            outbox: Arc::default(),
            state: Mutex::default(),
            replays: AtomicU64::new(0),
            ticking: AtomicBool::new(false),
        }));
        let weak: Weak<Shared> = Arc::downgrade(&lines.0);
        live.on_run(Arc::new(move |run| {
            if let Some(shared) = weak.upgrade() {
                Lines(shared).run(run);
            }
        }));
        lines
    }

    // Called with the runner held: takes only this state's lock.
    fn run(&self, run: Run) {
        let mut st = lock(&self.0.state);
        match run {
            Run::Open(guard) => {
                if let Some(old) = st.transcript.as_mut() {
                    let _ = old.close();
                }
                let echo: Option<transcript::EchoCheck> = guard.map(|g| {
                    Box::new(move |text: &str, now: f64, since: f64, span| {
                        g.is_echo(text, now, true, Some(since), span)
                    }) as transcript::EchoCheck
                });
                let made = Transcript::new(
                    None,
                    TITLE,
                    echo,
                    self.0.ids.clone(),
                    Times(self.0.clock.clone()),
                );
                st.transcript = match made {
                    Ok(mut t) => {
                        let outbox = self.0.outbox.clone();
                        t.add_listener(Box::new(move |item| {
                            lock(&outbox).push(item.clone());
                            Ok(())
                        }));
                        Some(t)
                    }
                    Err(e) => {
                        eprintln!("[lines] no transcript: {e}");
                        None
                    }
                };
                st.translate = [true; 2];
            }
            // the real engine sends no `config`: the languages are the direction's as it starts (`_start_dir`)
            Run::Langs(dir, src, dst) => {
                // a later `target` keeps a direction that does not translate untranslated
                st.translate[slot(dir)] = dst != "orig";
                if let Some(t) = st.transcript.as_mut() {
                    t.set_langs(dir, &src, &dst);
                }
            }
            // what is held is written now, not after the pause
            Run::Pause => {
                if let Some(t) = st.transcript.as_mut()
                    && let Err(e) = t.close()
                {
                    eprintln!("[lines] {e}");
                }
            }
            Run::Close => {
                if let Some(mut t) = st.transcript.take()
                    && let Err(e) = t.close()
                {
                    eprintln!("[lines] {e}");
                }
            }
        }
        self.drain(&mut st);
    }

    /// One event of the run, as `app.py` hands it to `transcript.feed` (and `set_langs` on `config` and `target`).
    pub fn feed(&self, dir: Direction, event: &Event) {
        // the meters and the voice's events come many times a second and write nothing
        if !matches!(
            event,
            Event::Config(_)
                | Event::Target(..)
                | Event::Pitch(_)
                | Event::Src(_)
                | Event::Dst(_)
                | Event::Same(_)
                | Event::SrcPartial(_)
                | Event::DstPartial(_)
                | Event::Endpoint
                | Event::Fin
                | Event::Pause(_)
                | Event::Mishear(_)
                | Event::Speaker(_)
                | Event::Span(..)
        ) {
            return;
        }
        let i = slot(dir);
        let mut st = lock(&self.0.state);
        let st = &mut *st;
        let Some(t) = st.transcript.as_mut() else {
            return;
        };
        let langs = |translate: bool, dst: &str| {
            if translate {
                dst.to_string()
            } else {
                "orig".into()
            }
        };
        let fed = match event {
            Event::Config(c) => {
                st.translate[i] = c.translate;
                t.set_langs(dir, &c.src, &langs(c.translate, &c.dst));
                Ok(())
            }
            Event::Target(src, dst) => {
                t.set_langs(dir, src, &langs(st.translate[i], dst));
                Ok(())
            }
            // the speaker's measured voice names them, as in the captions (`app.py` on `pitch`)
            Event::Pitch(p) if dir == Direction::Listen => {
                let gender = p.gender.as_deref().filter(|g| *g == "m" || *g == "f");
                t.set_gender(dir, &p.speaker, gender);
                Ok(())
            }
            Event::Src(_)
            | Event::Dst(_)
            | Event::Same(_)
            | Event::SrcPartial(_)
            | Event::DstPartial(_)
            | Event::Endpoint
            | Event::Fin
            | Event::Pause(_)
            | Event::Mishear(_)
            | Event::Speaker(_)
            | Event::Span(..) => t.feed(dir, event),
            _ => return,
        };
        if let Err(e) = fed {
            eprintln!("[lines] {e}");
        }
        self.drain(st);
    }

    /// Your entries are written once checked, even in a quiet moment (`app.py` `poll`).
    pub fn tick(&self) {
        let mut st = lock(&self.0.state);
        if let Some(t) = st.transcript.as_mut()
            && let Err(e) = t.tick()
        {
            eprintln!("[lines] {e}");
        }
        self.drain(&mut st);
    }

    pub fn spawn_tick(&self) {
        if self.0.ticking.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        thread::spawn(move || {
            while me.0.ticking.load(Ordering::SeqCst) {
                me.tick();
                thread::sleep(POLL_EVERY);
            }
        });
    }

    pub fn close(&self) {
        self.0.ticking.store(false, Ordering::SeqCst);
    }

    // The window is told under the lock, so its updates keep their order; telling it never calls back here.
    fn drain(&self, st: &mut State) {
        let items = std::mem::take(&mut *lock(&self.0.outbox));
        for item in items {
            st.seq += 1;
            let seq = st.seq;
            let update = match item {
                Item::Entry(row) => {
                    st.rows.push_back(row.clone());
                    while st.rows.len() > MAX_ENTRIES {
                        st.rows.pop_front();
                    }
                    Update::Row { seq, row }
                }
                Item::Live(line) => {
                    let said = !(line.src.is_empty() && line.dst.is_empty());
                    st.live[slot(line.direction)] = said.then(|| line.clone());
                    Update::Live { seq, line }
                }
                Item::Note(_) => {
                    st.seq -= 1;
                    continue;
                }
            };
            (self.0.on_update)(update);
        }
    }

    pub fn view(&self) -> LinesView {
        let st = lock(&self.0.state);
        LinesView {
            seq: st.seq,
            rows: st.rows.iter().cloned().collect(),
            live: st.live.iter().flatten().cloned().collect(),
        }
    }

    fn entry(&self, id: u64) -> Option<Entry> {
        lock(&self.0.state)
            .rows
            .iter()
            .find(|e| e.id == id)
            .cloned()
    }

    /// A line read into the meeting in the Speak direction's language (`replay_line`): as it is when it already is
    /// in it, else the AI's translation; answered once the voice has it, the `replayed` event telling the rest.
    pub fn replay(&self, id: u64) -> Result<Sent, String> {
        let entry = self.entry(id).ok_or(GONE)?;
        self.read(&entry)
    }

    /// A line of the notes read into the meeting as a row is (`replay_line` with `note_entry`): its language is not
    /// known, so the AI translates it, giving it back as it is when it already is in that language.
    pub fn replay_note(&self, line: &str) -> Result<Sent, String> {
        let entry = self.note(line).ok_or(EMPTY_NOTE)?;
        self.read(&entry)
    }

    /// The mouse rests on a notes line's read button: translated now.
    pub fn prefetch_note(&self, line: &str) {
        let Some(entry) = self.note(line) else {
            return;
        };
        let status = self.0.live.status();
        if status.replay_off.is_none() {
            self.translation(&entry, &status.replay_lang, false);
        }
    }

    // `note_entry`: the line without its list marker, no language, an id of its own per text.
    fn note(&self, line: &str) -> Option<Entry> {
        let text = mt_core::text::strip(line);
        if text.is_empty() {
            return None;
        }
        let mut st = lock(&self.0.state);
        let next = NOTE_BASE + st.notes.len() as u64;
        let id = *st.notes.entry(text.to_string()).or_insert(next);
        Some(Entry {
            direction: Direction::Speak,
            who: String::new(),
            speaker: None,
            time: 0.0,
            src: mt_core::text::note_text(text),
            dst: String::new(),
            src_lang: String::new(),
            dst_lang: String::new(),
            repaired: false,
            id,
        })
    }

    fn read(&self, entry: &Entry) -> Result<Sent, String> {
        let id = entry.id;
        let status = self.0.live.status();
        if let Some(why) = status.replay_off {
            return Err(why);
        }
        let lang = status.replay_lang;
        let n = self.0.replays.fetch_add(1, Ordering::SeqCst) + 1;
        let token = ReplayToken(n, id, lang.clone());
        let text = match linetrans::ready_text(entry, &lang) {
            Some(text) => text.to_string(),
            None => wait(&self.translation(entry, &lang, false))?,
        };
        // it may have stopped while translating
        self.0.live.replay(&text, &lang, token.clone())?;
        Ok(Sent { token, text })
    }

    /// The mouse rests on a line's read button: translated now, so the click reads it sooner (`prefetch_line`).
    pub fn prefetch(&self, id: u64) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        let status = self.0.live.status();
        if status.replay_off.is_none()
            && linetrans::ready_text(&entry, &status.replay_lang).is_none()
        {
            self.translation(&entry, &status.replay_lang, false);
        }
    }

    /// "Dịch lại bằng AI": the line's original translated again by the AI into its own translation's language, the
    /// AI asked anew each time.
    pub fn again(&self, id: u64) -> Result<String, String> {
        let entry = self.entry(id).ok_or(GONE)?;
        let lang = entry.dst_lang.clone();
        if lang.is_empty() || lang == "orig" || entry.dst.trim().is_empty() {
            return Err(NO_TRANSLATION.into());
        }
        wait(&self.translation(&entry, &lang, true))
    }

    /// The line in `lang`, translated once and kept, or being translated (`_line_translation`); a failed one, or
    /// any when `fresh`, is asked again.
    fn translation(&self, entry: &Entry, lang: &str, fresh: bool) -> Job {
        let key = (entry.id, lang.to_string());
        let job = {
            let mut st = lock(&self.0.state);
            if !fresh
                && let Some(job) = st.jobs.get(&key)
                && !matches!(*lock(&job.0), Some(Err(_)))
            {
                return job.clone();
            }
            let job: Job = Arc::default();
            if st.jobs.insert(key.clone(), job.clone()).is_none() {
                st.order.push_back(key);
            }
            while st.order.len() > MAX_JOBS {
                if let Some(old) = st.order.pop_front() {
                    st.jobs.remove(&old);
                }
            }
            job
        };
        let terms: Vec<Term> = parse_translation_terms(&self.0.live.settings().translation_terms)
            .iter()
            .map(|t| Term {
                source: t["source"].as_str().unwrap_or_default().to_string(),
                target: t["target"].as_str().unwrap_or_default().to_string(),
            })
            .collect();
        let (ai, entry, lang, done) = (
            self.0.ai.clone(),
            entry.clone(),
            lang.to_string(),
            job.clone(),
        );
        thread::spawn(move || {
            let text = linetrans::translate_now(
                ai.env,
                ai.clock,
                &ai.proxies,
                linetrans::source_text(&entry),
                &lang,
                (!terms.is_empty()).then_some(&terms[..]),
                linetrans::reference(&entry),
            );
            *lock(&done.0) = Some(text);
            done.1.notify_all();
        });
        job
    }
}

/// The job's answer, waited for at most as long as `app.py` waits (two timeouts and 2 s).
fn wait(job: &Job) -> Result<String, String> {
    let limit = linetrans::TIMEOUT * 2 + Duration::from_secs(2);
    let answer = lock(&job.0);
    let (answer, _) = job
        .1
        .wait_timeout_while(answer, limit, |a| a.is_none())
        .unwrap_or_else(PoisonError::into_inner);
    answer.clone().unwrap_or_else(|| Err(NO_ANSWER.into()))
}
