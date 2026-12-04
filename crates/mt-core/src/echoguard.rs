//! Telling the meeting's own words apart from yours when the microphone hears the speakers, ported from
//! `mt/echoguard.py`.
//!
//! A phrase of the speak direction is an echo when the listen direction was hearing speech while it was said (audio
//! times, or arrival times when a source gives none) and the listen direction heard its words around then. Every
//! method that Python lets read `time.monotonic()` takes `now` instead.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use regex::Regex;

use crate::events::Event;
use crate::fillers::{ALNUM, lower};
use crate::text::{CJK, is_space};

/// `(start, end)` on the session's monotonic clock, when the audio was captured.
pub type Span = (f64, f64);

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("{ALNUM}+(?:'{ALNUM}+)*")).unwrap());
static CJK_CHAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("[{CJK}]")).unwrap());

/// The words of `text`, lower-cased as Python does; a word holding kana, CJK ideographs or Hangul becomes those
/// characters, one word each (no spaces between such words).
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for w in WORD.find_iter(&lower(text)) {
        let w = w.as_str();
        if CJK_CHAR.is_match(w) {
            out.extend(CJK_CHAR.find_iter(w).map(|c| c.as_str().to_owned()));
        } else {
            out.push(w.to_owned());
        }
    }
    out
}

/// Share of `span` that the intervals, each widened by `pad`, cover; a span shorter than 0.3 s is judged on the
/// 0.3 s around its middle.
pub fn covered(span: Span, intervals: impl IntoIterator<Item = Span>, pad: f64) -> f64 {
    let (mut s, mut e) = span;
    if e - s < 0.3 {
        let mid = (s + e) / 2.0;
        (s, e) = (mid - 0.15, mid + 0.15);
    }
    let mut parts: Vec<Span> = intervals
        .into_iter()
        .filter(|&(a, b)| b + pad > s && a - pad < e)
        .map(|(a, b)| (s.max(a - pad), e.min(b + pad)))
        .collect();
    parts.sort_by(|x, y| x.partial_cmp(y).expect("no NaN in speech times"));
    let mut total = 0.0;
    let mut cur: Option<Span> = None;
    for (a, b) in parts {
        match cur {
            Some((ca, cb)) if a <= cb => cur = Some((ca, cb.max(b))),
            _ => {
                if let Some((ca, cb)) = cur {
                    total += cb - ca;
                }
                cur = Some((a, b));
            }
        }
    }
    if let Some((ca, cb)) = cur {
        total += cb - ca;
    }
    total / (e - s)
}

/// The guard's tuning, Python's constructor defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// How far back a match counts (no audio times).
    pub window_s: f64,
    /// ... for a phrase of one or two words.
    pub short_window_s: f64,
    /// Share of a phrase's words the listen side must have heard.
    pub share: f64,
    /// Judge on the last words of the phrase (0: all of them, as Python's `[-0:]`).
    pub tail_words: usize,
    /// How long what was heard is kept.
    pub keep_s: f64,
    /// No audio times: activity this close makes it simultaneous.
    pub active_margin_s: f64,
    /// Audio times: share of the phrase said while the meeting spoke.
    pub overlap: f64,
    /// ... the meeting's speech widened by this.
    pub pad_s: f64,
    /// ... matching words must have been said this close to the phrase.
    pub near_s: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            window_s: 12.0,
            short_window_s: 4.0,
            share: 0.6,
            tail_words: 12,
            keep_s: 90.0,
            active_margin_s: 1.5,
            overlap: 0.5,
            pad_s: 0.25,
            near_s: 1.5,
        }
    }
}

struct Heard {
    arrival: f64,
    times: Option<Span>,
    word: String,
}

#[derive(Default)]
struct State {
    active: VecDeque<f64>,
    speech: VecDeque<Span>,
    recent: VecDeque<Heard>,
    pending: String,
    pending_t: f64,
    pending_span: Option<Span>,
}

impl State {
    fn speech(&mut self, start: f64, end: f64, keep_s: f64) {
        match self.speech.back_mut() {
            Some(last) if start <= last.1 + 0.05 => *last = (last.0.min(start), last.1.max(end)),
            _ => self.speech.push_back((start, end)),
        }
        while self.speech.front().is_some_and(|s| s.1 < end - keep_s) {
            self.speech.pop_front();
        }
    }

    fn active(&mut self, now: f64, keep_s: f64) {
        if self.active.back().is_none_or(|&last| now - last >= 0.1) {
            self.active.push_back(now);
        }
        while self.active.front().is_some_and(|&t| t < now - keep_s) {
            self.active.pop_front();
        }
    }

    fn release(&mut self) {
        let (arrival, times) = (self.pending_t, self.pending_span);
        for word in words(&self.pending) {
            self.recent.push_back(Heard {
                arrival,
                times,
                word,
            });
        }
        self.pending.clear();
        self.pending_span = None;
    }
}

/// Fed with the listen direction's text, asked about the speak direction's. Shared between threads: the session
/// feeds it while the transcript and the voice ask it.
#[derive(Default)]
pub struct EchoGuard {
    params: Params,
    state: Mutex<State>,
}

impl EchoGuard {
    pub fn new(params: Params) -> Self {
        EchoGuard {
            params,
            state: Mutex::default(),
        }
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // The state stays consistent between statements, so a panic elsewhere leaves it usable.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Final text of the listen direction as streamed (pieces of words), with when the piece was said if known.
    pub fn heard(&self, text: &str, now: f64, times: Option<Span>) {
        let keep_s = self.params.keep_s;
        let mut st = self.lock();
        if text.chars().next().is_none_or(is_space) {
            st.release();
        }
        st.pending.push_str(text);
        st.pending_t = now;
        if let Some((start, end)) = times {
            st.pending_span = Some(match st.pending_span {
                None => (start, end),
                Some((a, b)) => (a, b.max(end)),
            });
            st.speech(start, end, keep_s);
        }
        st.active(now, keep_s);
        while st.recent.front().is_some_and(|h| h.arrival < now - keep_s) {
            st.recent.pop_front();
        }
    }

    /// The listen direction's audio had speech from `start` to `end` (any token, unstable ones too).
    pub fn heard_speech(&self, start: f64, end: f64, now: f64) {
        let keep_s = self.params.keep_s;
        let mut st = self.lock();
        st.speech(start, end, keep_s);
        st.active(now, keep_s);
    }

    /// The listen direction is hearing speech now (a partial result came in, no audio times).
    pub fn activity(&self, now: f64) {
        self.lock().active(now, self.params.keep_s);
    }

    /// The listen direction's speaker stopped (endpoint): the last word is complete.
    pub fn boundary(&self) {
        self.lock().release();
    }

    /// Whether `text` repeats the meeting. With `span` (audio times of the judged words) the meeting must have been
    /// speaking during it; without, `now` is when `text` was said or finished and `since` when it started (arrival
    /// times). Only the last `tail_words` count unless `whole`.
    pub fn is_echo(
        &self,
        text: &str,
        now: f64,
        whole: bool,
        since: Option<f64>,
        span: Option<Span>,
    ) -> bool {
        let p = &self.params;
        let mut ws = words(text);
        if !whole && p.tail_words > 0 && ws.len() > p.tail_words {
            ws.drain(..ws.len() - p.tail_words);
        }
        if ws.is_empty() {
            return false;
        }
        let (heard, near): (Vec<String>, HashSet<String>) = {
            let st = self.lock();
            if let Some(span) = span {
                if covered(span, st.speech.iter().copied(), p.pad_s) < p.overlap {
                    return false;
                }
                let (lo, hi) = (span.0 - p.near_s, span.1 + p.near_s);
                let mut heard: Vec<String> = st
                    .recent
                    .iter()
                    .filter(|h| h.times.is_some_and(|(a, b)| b >= lo && a <= hi))
                    .map(|h| h.word.clone())
                    .collect();
                if st.pending_span.is_some_and(|(a, b)| b >= lo && a <= hi) {
                    heard.extend(words(&st.pending));
                }
                let near = heard.iter().cloned().collect();
                (heard, near)
            } else {
                let began = now.min(since.unwrap_or(now));
                let (lo, hi) = (began - p.active_margin_s, now + p.active_margin_s);
                if !st.active.iter().any(|&t| lo <= t && t <= hi) {
                    return false;
                }
                let mut recent: Vec<(f64, String)> = st
                    .recent
                    .iter()
                    .filter(|h| h.arrival >= began - p.window_s)
                    .map(|h| (h.arrival, h.word.clone()))
                    .collect();
                recent.extend(words(&st.pending).into_iter().map(|w| (st.pending_t, w)));
                let near = recent
                    .iter()
                    .filter(|(t, _)| *t >= now - p.short_window_s)
                    .map(|(_, w)| w.clone())
                    .collect();
                (recent.into_iter().map(|(_, w)| w).collect(), near)
            }
        };
        if ws.len() < 3 {
            return ws.iter().all(|w| near.contains(w));
        }
        let mut have: HashMap<&str, usize> = HashMap::new();
        for w in &heard {
            *have.entry(w).or_default() += 1;
        }
        let mut want: HashMap<&str, usize> = HashMap::new();
        for w in &ws {
            *want.entry(w).or_default() += 1;
        }
        let hit: usize = want
            .iter()
            .map(|(w, &n)| n.min(have.get(w).copied().unwrap_or(0)))
            .sum();
        hit as f64 >= p.share * ws.len() as f64
    }

    /// The listen direction recognized something lately: an echo is possible at all.
    pub fn recently_heard(&self, now: f64) -> bool {
        let st = self.lock();
        !crate::text::strip(&st.pending).is_empty()
            || st
                .recent
                .back()
                .is_some_and(|h| h.arrival >= now - self.params.window_s)
    }
}

/// What [`EchoGate`] asks about the speak direction's words: [`EchoGuard`], or a scripted stand-in in tests.
pub trait Judge {
    fn recently_heard(&self, now: f64) -> bool;
    /// [`EchoGuard::is_echo`] on the last words; named apart so that an `Arc<EchoGuard>` still reaches the
    /// guard's own `is_echo` (with `whole`) while this trait is in scope.
    fn judge(&self, text: &str, now: f64, since: Option<f64>, span: Option<Span>) -> bool;
}

impl Judge for EchoGuard {
    fn recently_heard(&self, now: f64) -> bool {
        EchoGuard::recently_heard(self, now)
    }

    fn judge(&self, text: &str, now: f64, since: Option<f64>, span: Option<Span>) -> bool {
        EchoGuard::is_echo(self, text, now, false, since, span)
    }
}

impl<J: Judge + ?Sized> Judge for &J {
    fn recently_heard(&self, now: f64) -> bool {
        (**self).recently_heard(now)
    }

    fn judge(&self, text: &str, now: f64, since: Option<f64>, span: Option<Span>) -> bool {
        (**self).judge(text, now, since, span)
    }
}

impl<J: Judge + ?Sized> Judge for Arc<J> {
    fn recently_heard(&self, now: f64) -> bool {
        (**self).recently_heard(now)
    }

    fn judge(&self, text: &str, now: f64, since: Option<f64>, span: Option<Span>) -> bool {
        (**self).judge(text, now, since, span)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// No text in this utterance yet.
    New,
    Hold,
    Pass,
    Drop,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::New => "new",
            Mode::Hold => "hold",
            Mode::Pass => "pass",
            Mode::Drop => "drop",
        }
    }
}

/// [`EchoGate`]'s default hold before an utterance is decided, in seconds.
pub const HOLD_S: f64 = 1.0;
/// [`EchoGate`]'s default number of new words before an utterance is judged again.
pub const SWITCH_WORDS: usize = 5;

fn union(a: Option<Span>, b: Span) -> Option<Span> {
    Some(match a {
        None => b,
        Some(a) => (a.0.min(b.0), a.1.max(b.1)),
    })
}

/// Keeps the speak direction's echo off its captions: an utterance's events are held for `hold_s`, then passed on
/// or dropped; later words of the same utterance are judged again at a word start once there are `switch_words` of
/// them. Nothing is held while the listen direction heard nothing lately.
pub struct EchoGate<G> {
    guard: G,
    hold_s: f64,
    switch_words: usize,
    since: String,
    mode: Mode,
    utt: String,
    utt_span: Option<Span>,
    since_span: Option<Span>,
    buf: Vec<Event>,
    // The held utterance ended before its decision: the events after its endpoint, with their arrival times. They
    // are the next utterance, judged on its own once this one is decided.
    after: Option<Vec<(Event, f64)>>,
    deadline: f64,
    dropped: u64,
}

impl<G: Judge> EchoGate<G> {
    pub fn new(guard: G, hold_s: f64, switch_words: usize) -> Self {
        EchoGate {
            guard,
            hold_s,
            switch_words,
            since: String::new(),
            mode: Mode::New,
            utt: String::new(),
            utt_span: None,
            since_span: None,
            buf: Vec::new(),
            after: None,
            deadline: 0.0,
            dropped: 0,
        }
    }

    pub fn guard(&self) -> &G {
        &self.guard
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Utterances (or parts) kept off the captions.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// An event of the speak direction in; the events to show now out (maybe none).
    pub fn feed(&mut self, event: Event, now: f64) -> Vec<Event> {
        let mut out = self.poll(now);
        if let Some(after) = self.after.as_mut() {
            after.push((event, now));
            return out;
        }
        out.extend(self.feed_now(event, now));
        out
    }

    fn feed_now(&mut self, event: Event, now: f64) -> Vec<Event> {
        let mut out = Vec::new();
        if let Event::Span(a, b) = event {
            self.utt_span = union(self.utt_span, (a, b));
            self.since_span = union(self.since_span, (a, b));
            return out;
        }
        if let Event::Src(text) | Event::Same(text) = &event {
            if matches!(self.mode, Mode::Pass | Mode::Drop)
                && text.chars().next().is_some_and(is_space)
            {
                self.rejudge(now);
            }
            self.utt.push_str(text);
            self.since.push_str(text);
        }
        if self.mode == Mode::New && matches!(event, Event::Src(_) | Event::Same(_) | Event::Dst(_))
        {
            if self.guard.recently_heard(now) {
                (self.mode, self.deadline) = (Mode::Hold, now + self.hold_s);
            } else {
                self.mode = Mode::Pass;
            }
        }
        let endpoint = matches!(event, Event::Endpoint);
        if self.mode == Mode::Hold {
            self.buf.push(event);
            if endpoint {
                // Keep waiting the full hold_s (the listen side may not have this speech yet), but what comes next
                // must not join this utterance's verdict.
                self.after = Some(Vec::new());
            }
            return out;
        }
        if self.mode != Mode::Drop || endpoint {
            out.push(event);
        }
        if endpoint {
            self.mode = Mode::New;
            self.utt.clear();
            self.since.clear();
            self.utt_span = None;
            self.since_span = None;
        }
        out
    }

    /// Called often (UI tick): releases a held utterance once it is decided.
    pub fn poll(&mut self, now: f64) -> Vec<Event> {
        if self.mode != Mode::Hold || now < self.deadline {
            return Vec::new();
        }
        let echo = self.guard.judge(
            &self.utt,
            now,
            Some(self.deadline - self.hold_s),
            self.utt_span,
        );
        self.dropped += u64::from(echo);
        self.mode = if echo { Mode::Drop } else { Mode::Pass };
        self.since.clear();
        self.since_span = None;
        let pass = self.mode == Mode::Pass;
        let mut out: Vec<Event> = std::mem::take(&mut self.buf)
            .into_iter()
            .filter(|e| pass || matches!(e, Event::Endpoint))
            .collect();
        if let Some(mut after) = self.after.take() {
            self.mode = Mode::New;
            self.utt.clear();
            self.utt_span = None;
            let mut i = 0;
            while i < after.len() {
                let t = after[i].1;
                out.extend(self.poll(t));
                if let Some(waiting) = self.after.as_mut() {
                    // Another utterance ended, still undecided at t.
                    waiting.extend(after.drain(i..));
                    break;
                }
                let event = after[i].0.clone();
                out.extend(self.feed_now(event, t));
                i += 1;
            }
            out.extend(self.poll(now));
        }
        out
    }

    /// Decides everything still held at once (the connection ends): nothing is lost. Each utterance is judged as at
    /// its own deadline, or `now` when that has passed.
    pub fn flush(&mut self, now: f64) -> Vec<Event> {
        let mut out = Vec::new();
        while self.mode == Mode::Hold {
            out.extend(self.poll(self.deadline.max(now)));
        }
        out
    }

    fn rejudge(&mut self, now: f64) {
        if words(&self.since).len() < self.switch_words {
            return;
        }
        let mode = if self.guard.judge(&self.since, now, None, self.since_span) {
            Mode::Drop
        } else {
            Mode::Pass
        };
        if mode != self.mode {
            self.dropped += u64::from(mode == Mode::Drop);
            self.mode = mode;
            self.since.clear();
            self.since_span = None;
        }
    }
}
