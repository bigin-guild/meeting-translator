//! Soniox STT server messages turned into the core's events, without the socket: the token handling of
//! `mt/soniox.py` (`_transcribe`, `_Mishear`, `_split_at_end`, `_report_tokens`, `_tail_span`, `language_hints`).
//! The caller owns the connection, hands each message to [`Transcriber::message`] and calls
//! [`Transcriber::finish`] when the stream ends.

pub mod client;
pub mod speak;
pub mod tracks;
pub mod tts;

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use mt_core::events::{Event, Mishear, Num};
use mt_core::text::{is_space, strip};
use serde_json::{Map, Value};

/// A silence this long (ms) between two final original words is a `pause`.
pub const PAUSE_BREAK_MS: i64 = 600;
/// A longer run of target-language words at a sentence's start was really said in it.
pub const MISHEAR_MAX_WORDS: usize = 5;
/// Past this the repair is given up and Soniox's own translation is used.
pub const MISHEAR_TIMEOUT_S: f64 = 2.0;
pub const SENTENCE_ENDS: &[char] = &['.', '?', '!', '…', '。', '？', '！'];
/// The source language "detect it".
pub const AUTO: &str = "auto";
/// How many final words an echo check judges (`EchoGuard.tail_words`).
pub const TAIL_WORDS: usize = 12;

/// Recognition hints: with an automatic source, the target language and the two most common meeting languages.
pub fn language_hints(src: &str, dst: &str) -> Vec<String> {
    let all = if src == AUTO {
        vec![dst, "en", "vi"]
    } else {
        vec![src, dst]
    };
    let mut out: Vec<String> = Vec::new();
    for h in all {
        if !out.iter().any(|o| o == h) {
            out.push(h.to_string());
        }
    }
    out
}

/// When the last `words` words of these final tokens `(text, start, end)` were said.
pub fn tail_span(toks: &[(String, f64, f64)], words: usize) -> Option<(f64, f64)> {
    let last = toks.last()?;
    let (mut i, mut n) = (toks.len() - 1, 0);
    while i > 0 {
        if toks[i].0.chars().next().is_some_and(is_space) {
            n += 1;
            if n >= words {
                break;
            }
        }
        i -= 1;
    }
    Some((toks[i].1, last.2))
}

/// What one server message gives, in Python's order.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Event(Event),
    /// `on_tokens(finals, heard)` of one utterance, on the caller's clock: `finals` are the final words
    /// `(text, start, end)`, `heard` the spans of every word, unstable ones too. Only once `t0` is known.
    Tokens {
        finals: Vec<(String, f64, f64)>,
        heard: Vec<(f64, f64)>,
    },
    /// `on_speech(speaker, start_ms, end_ms)` for every final original word with a speaker, in ms of the stream.
    Speech {
        speaker: String,
        start_ms: Num,
        end_ms: Option<Num>,
    },
}

#[derive(Debug, PartialEq)]
pub enum SttError {
    /// The message is not what Soniox sends: not a JSON object, or a field of the wrong type.
    Malformed(String),
}

impl fmt::Display for SttError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SttError::Malformed(why) => write!(f, "Soniox STT message not understood: {why}"),
        }
    }
}

impl std::error::Error for SttError {}

/// What the repair is asked: `head` was heard as the target language, `rest` is the same speaker in `langs`.
#[derive(Clone, Debug, PartialEq)]
pub struct RepairRequest {
    pub before: String,
    pub head: String,
    pub rest: String,
    pub langs: Vec<String>,
    pub dst: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RepairError {
    Timeout,
    Failed(String),
}

/// The `dst` translation of the whole sentence; it blocks, and runs on a thread of its own.
pub type RepairFn = dyn Fn(&RepairRequest) -> Result<String, RepairError> + Send + Sync;

/// A repair for sentences misheard at their start (`_Mishear`), with the target language and the monotonic clock
/// (seconds) the `ms` of the `mishear` event is measured on. A clone shares the same repair and clock (one per
/// connection of a run).
#[derive(Clone)]
pub struct Repair {
    repair: Arc<RepairFn>,
    dst: String,
    timeout: Duration,
    clock: Arc<Mutex<Box<dyn Fn() -> f64 + Send>>>,
}

impl Repair {
    pub fn new(repair: Arc<RepairFn>, dst: &str, clock: Box<dyn Fn() -> f64 + Send>) -> Self {
        Repair {
            repair,
            dst: dst.to_string(),
            timeout: Duration::from_secs_f64(MISHEAR_TIMEOUT_S),
            clock: Arc::new(Mutex::new(clock)),
        }
    }

    fn now(&self) -> f64 {
        (self.clock.lock().unwrap_or_else(PoisonError::into_inner))()
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn call(&self, req: RepairRequest) -> Result<String, RepairError> {
        let (tx, rx) = mpsc::channel();
        let repair = Arc::clone(&self.repair);
        thread::spawn(move || {
            let _ = tx.send(repair(&req));
        });
        match rx.recv_timeout(self.timeout) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(RepairError::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(RepairError::Failed("the repair panicked".into()))
            }
        }
    }
}

/// One token's fields, typed as Soniox sends them; `end_ms` keeps a null apart from an absent key.
struct Tok<'a> {
    text: &'a str,
    is_final: bool,
    status: Option<&'a str>,
    speaker: Option<&'a str>,
    language: Option<&'a str>,
    start_ms: Option<Num>,
    end_ms: Option<Num>,
    end_or_start: Option<Num>,
}

fn malformed(why: impl Into<String>) -> SttError {
    SttError::Malformed(why.into())
}

fn opt_str<'a>(t: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, SttError> {
    match t.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(other) => Err(malformed(format!("token {key} is {other}"))),
    }
}

fn opt_num(t: &Map<String, Value>, key: &str) -> Result<Option<Num>, SttError> {
    match t.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v @ Value::Number(_)) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|e| malformed(format!("token {key}: {e}"))),
        Some(other) => Err(malformed(format!("token {key} is {other}"))),
    }
}

impl<'a> Tok<'a> {
    fn read(v: &'a Value) -> Result<Self, SttError> {
        let t = v
            .as_object()
            .ok_or_else(|| malformed(format!("a token is {v}")))?;
        let is_final = match t.get("is_final") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(other) => return Err(malformed(format!("token is_final is {other}"))),
        };
        let start_ms = opt_num(t, "start_ms")?;
        let end_ms = opt_num(t, "end_ms")?;
        Ok(Tok {
            text: opt_str(t, "text")?.unwrap_or(""),
            is_final,
            status: opt_str(t, "translation_status")?,
            speaker: opt_str(t, "speaker")?,
            language: opt_str(t, "language")?,
            start_ms,
            end_ms,
            end_or_start: if t.contains_key("end_ms") {
                end_ms
            } else {
                start_ms
            },
        })
    }

    fn is_marker(&self) -> bool {
        self.text == "<end>" || self.text == "<fin>"
    }
}

fn ms_f64(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
}

/// `a - b`; a difference past i64 becomes a float, where Python keeps the exact int (no real stream comes near).
fn ms_sub(a: Num, b: Num) -> Num {
    match (a, b) {
        (Num::Int(a), Num::Int(b)) => {
            let gap = i128::from(a) - i128::from(b);
            i64::try_from(gap).map_or(Num::Float(gap as f64), Num::Int)
        }
        _ => Num::Float(ms_f64(a) - ms_f64(b)),
    }
}

fn at_least(n: Num, limit: i64) -> bool {
    match n {
        Num::Int(i) => i >= limit,
        Num::Float(f) => f >= limit as f64,
    }
}

/// The tokens cut after each `<end>`: (first, past the last) index of each part.
fn split_at_end(tokens: &[Tok]) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, tok) in tokens.iter().enumerate() {
        if tok.text == "<end>" || i == tokens.len() - 1 {
            parts.push((start, i + 1));
            start = i + 1;
        }
    }
    parts
}

fn report_tokens(tokens: &[Tok], t0: f64, out: &mut dyn FnMut(Output)) {
    let (mut finals, mut heard) = (Vec::new(), Vec::new());
    for tok in tokens {
        if tok.is_marker() || tok.status == Some("translation") {
            continue;
        }
        let (Some(a), Some(b)) = (tok.start_ms, tok.end_ms) else {
            continue;
        };
        let span = (t0 + ms_f64(a) / 1000.0, t0 + ms_f64(b) / 1000.0);
        heard.push(span);
        if tok.is_final {
            finals.push((tok.text.to_string(), span.0, span.1));
        }
    }
    if !heard.is_empty() {
        out(Output::Tokens { finals, heard });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Same,
    Src,
    Dst,
}

fn event(kind: Kind, text: String) -> Event {
    match kind {
        Kind::Same => Event::Same(text),
        Kind::Src => Event::Src(text),
        Kind::Dst => Event::Dst(text),
    }
}

struct HeadWord {
    text: String,
    speaker: Option<String>,
    start_ms: Option<Num>,
}

struct Held {
    before: String,
    head: String,
    rest: String,
    langs: Vec<String>,
    dst: Vec<String>,
    speaker: Option<String>,
    start_ms: Option<Num>,
    end_ms: Option<Num>,
}

/// A sentence's first words heard as the target language, the rest in another: its translation held back until the
/// first translated sentence end (or the utterance's end) and replaced by the repair's (`_Mishear`).
struct MishearCheck {
    repair: Repair,
    head: Vec<HeadWord>,
    before: String,
    translated: bool,
    held: Option<Held>,
}

impl MishearCheck {
    fn final_text(&mut self, kind: Kind, text: &str, tok: &Tok, out: &mut dyn FnMut(Output)) {
        let spk = tok.speaker.map(str::to_string);
        match kind {
            Kind::Same => {
                if self.held.is_some() {
                    self.resolve(out);
                }
                if self.head.last().is_some_and(|w| w.speaker != spk) {
                    self.head.clear();
                }
                self.head.push(HeadWord {
                    text: text.to_string(),
                    speaker: spk,
                    start_ms: tok.start_ms,
                });
            }
            Kind::Src => {
                if self.held.as_ref().is_some_and(|h| h.speaker != spk) {
                    self.resolve(out);
                }
                let head: String = self.head.iter().map(|w| w.text.as_str()).collect();
                if self.held.is_none()
                    && !strip(&head).is_empty()
                    && self.head.last().is_some_and(|w| w.speaker == spk)
                    && head.split(is_space).filter(|w| !w.is_empty()).count() <= MISHEAR_MAX_WORDS
                {
                    self.held = Some(Held {
                        before: if self.translated {
                            String::new()
                        } else {
                            self.before.clone()
                        },
                        head,
                        rest: String::new(),
                        langs: Vec::new(),
                        dst: Vec::new(),
                        speaker: spk,
                        start_ms: self.head[0].start_ms,
                        end_ms: None,
                    });
                }
                if let Some(held) = self.held.as_mut() {
                    held.rest.push_str(text);
                    if let Some(lang) = tok.language.filter(|l| !l.is_empty())
                        && !held.langs.iter().any(|l| l == lang)
                    {
                        held.langs.push(lang.to_string());
                    }
                    if tok.end_ms.is_some() {
                        held.end_ms = tok.end_ms;
                    }
                } else {
                    self.before.push_str(text);
                }
                self.head.clear();
            }
            Kind::Dst => {
                if let Some(held) = self.held.as_mut() {
                    held.dst.push(text.to_string());
                    // Soniox translates a segment once its originals are all in: a translated sentence end closes
                    // the part to translate again
                    if text
                        .trim_end_matches(is_space)
                        .chars()
                        .last()
                        .is_some_and(|c| SENTENCE_ENDS.contains(&c))
                    {
                        self.resolve(out);
                    }
                    return;
                }
                self.translated = true;
            }
        }
        out(Output::Event(event(kind, text.to_string())));
    }

    /// The utterance ended (endpoint, fin, end of stream).
    fn boundary(&mut self, out: &mut dyn FnMut(Output)) {
        if self.held.is_some() {
            self.resolve(out);
        }
        self.head.clear();
        self.before.clear();
        self.translated = false;
    }

    fn resolve(&mut self, out: &mut dyn FnMut(Output)) {
        let Some(h) = self.held.take() else { return };
        let t = self.repair.now();
        let req = RepairRequest {
            before: h.before.clone(),
            head: h.head.clone(),
            rest: h.rest.clone(),
            langs: h.langs.clone(),
            dst: self.repair.dst.clone(),
        };
        let (translation, error) = match self.repair.call(req) {
            Ok(answer) => (
                Some(strip(&answer).to_string()).filter(|a| !a.is_empty()),
                None,
            ),
            Err(RepairError::Timeout) => (
                None,
                Some(format!("quá {:.0} s", self.repair.timeout.as_secs_f64())),
            ),
            Err(RepairError::Failed(why)) => (None, Some(why)),
        };
        let ms = ((self.repair.now() - t) * 1000.0).round_ties_even() as i64;
        out(Output::Event(Event::Mishear(Box::new(Mishear {
            before: h.before,
            head: h.head,
            rest: h.rest,
            langs: h.langs,
            translation: translation.clone(),
            soniox: h.dst.concat(),
            error,
            speaker: h.speaker,
            start_ms: h.start_ms,
            end_ms: h.end_ms,
            ms,
            pcm: None,
            audio: None,
        }))));
        match translation {
            Some(text) => {
                let lead = if self.translated { " " } else { "" };
                out(Output::Event(Event::Dst(format!("{lead}{text}"))));
            }
            None => {
                for piece in h.dst {
                    out(Output::Event(Event::Dst(piece)));
                }
            }
        }
        self.translated = true;
        self.before.clear();
    }
}

/// The state `_transcribe` keeps across the messages of one connection.
pub struct Transcriber {
    translate: bool,
    mishear: Option<MishearCheck>,
    t0: Option<f64>,
    last_src_partial: String,
    last_same_partial: String,
    last_end: Option<Num>,
    speaker: Option<String>,
    dst_speaker: Option<String>,
    lang: Option<String>,
}

impl Transcriber {
    /// `translate` false: no translation was asked for, so all speech is passed on as `same` / `dst_partial`.
    /// The repair is used only when translating.
    pub fn new(translate: bool, repair: Option<Repair>) -> Self {
        Transcriber {
            translate,
            mishear: repair.filter(|_| translate).map(|repair| MishearCheck {
                repair,
                head: Vec::new(),
                before: String::new(),
                translated: false,
                held: None,
            }),
            t0: None,
            last_src_partial: String::new(),
            last_same_partial: String::new(),
            last_end: None,
            speaker: None,
            dst_speaker: None,
            lang: None,
        }
    }

    /// When the stream's first audio sample was captured, on the clock token times are reported on; the first
    /// call counts. Until it is known no `Tokens` are reported. Python takes a 0 from its `t0` function as not
    /// known and falls back to the time of sending: that fallback is the caller's.
    pub fn set_t0(&mut self, t0: f64) {
        self.t0.get_or_insert(t0);
    }

    pub fn t0(&self) -> Option<f64> {
        self.t0
    }

    fn final_text(&mut self, kind: Kind, tok: &Tok, out: &mut dyn FnMut(Output)) {
        match self.mishear.as_mut() {
            Some(m) => m.final_text(kind, tok.text, tok, out),
            None => out(Output::Event(event(kind, tok.text.to_string()))),
        }
    }

    fn boundary(&mut self, out: &mut dyn FnMut(Output)) {
        if let Some(m) = self.mishear.as_mut() {
            m.boundary(out);
        }
    }

    /// One server message; true when it is the last (`finished`). Nothing is emitted for a malformed message.
    /// Server errors (`error_code`) are not looked at: the client checks them first. A misheard sentence's repair
    /// runs here, so this may block up to the repair's timeout: call it off the audio thread.
    pub fn message(&mut self, msg: &str, out: &mut dyn FnMut(Output)) -> Result<bool, SttError> {
        let r: Value = serde_json::from_str(msg).map_err(|e| malformed(e.to_string()))?;
        let r = r
            .as_object()
            .ok_or_else(|| malformed("the message is not an object"))?;
        let tokens = match r.get("tokens") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => {
                items.iter().map(Tok::read).collect::<Result<Vec<_>, _>>()?
            }
            Some(other) => return Err(malformed(format!("tokens is {other}"))),
        };
        let reports = match self.t0 {
            Some(_) => split_at_end(&tokens),
            None => Vec::new(),
        };
        let (mut partial, mut src_partial, mut same_partial) =
            (String::new(), String::new(), String::new());
        for (i, tok) in tokens.iter().enumerate() {
            if let (Some(t0), Some(&(a, b))) = (self.t0, reports.iter().find(|(a, _)| *a == i)) {
                report_tokens(&tokens[a..b], t0, out);
            }
            if tok.text == "<end>" {
                self.boundary(out);
                out(Output::Event(Event::Endpoint));
                continue;
            }
            if tok.text == "<fin>" {
                self.boundary(out);
                out(Output::Event(Event::Fin));
                continue;
            }
            let is_dst = tok.status == Some("translation");
            let spk = tok.speaker.filter(|s| !s.is_empty());
            if let (Some(spk), Some(start)) = (spk, tok.start_ms)
                && !is_dst
                && tok.is_final
            {
                out(Output::Speech {
                    speaker: spk.to_string(),
                    start_ms: start,
                    end_ms: tok.end_or_start,
                });
            }
            if let Some(spk) = spk
                && !is_dst
                && tok.is_final
                && self.speaker.as_deref() != Some(spk)
            {
                self.speaker = Some(spk.to_string());
                out(Output::Event(Event::Speaker(spk.to_string())));
            }
            if let Some(spk) = spk
                && is_dst
                && tok.is_final
                && self.dst_speaker.as_deref() != Some(spk)
            {
                self.dst_speaker = Some(spk.to_string());
                out(Output::Event(Event::DstSpeaker(spk.to_string())));
            }
            if let Some(lang) = tok.language.filter(|l| !l.is_empty())
                && !is_dst
                && tok.is_final
                && self.lang.as_deref() != Some(lang)
            {
                self.lang = Some(lang.to_string());
                out(Output::Event(Event::Language(lang.to_string())));
            }
            if let Some(start) = tok.start_ms
                && !is_dst
                && tok.is_final
                && !strip(tok.text).is_empty()
            {
                if let Some(last) = self.last_end {
                    let gap = ms_sub(start, last);
                    if at_least(gap, PAUSE_BREAK_MS) {
                        out(Output::Event(Event::Pause(gap)));
                    }
                }
                self.last_end = tok.end_or_start;
            }
            if tok.status == Some("none") || !self.translate {
                if tok.is_final {
                    self.final_text(Kind::Same, tok, out);
                } else {
                    partial.push_str(tok.text);
                    if self.translate {
                        same_partial.push_str(tok.text);
                    }
                }
                continue;
            }
            if tok.is_final {
                self.final_text(if is_dst { Kind::Dst } else { Kind::Src }, tok, out);
            } else if is_dst {
                partial.push_str(tok.text);
            } else {
                src_partial.push_str(tok.text);
            }
        }
        if !partial.is_empty() {
            out(Output::Event(Event::DstPartial(partial)));
        }
        if src_partial != self.last_src_partial {
            out(Output::Event(Event::SrcPartial(src_partial.clone())));
            self.last_src_partial = src_partial;
        }
        if same_partial != self.last_same_partial {
            out(Output::Event(Event::SamePartial(same_partial.clone())));
            self.last_same_partial = same_partial;
        }
        Ok(r.get("finished").is_some_and(truthy))
    }

    /// The stream ended: what is held is resolved, then `endpoint`. Not called after a server error, as Python
    /// raises there and emits nothing more.
    pub fn finish(&mut self, out: &mut dyn FnMut(Output)) {
        self.boundary(out);
        out(Output::Event(Event::Endpoint));
    }
}

/// Python's truth value of a JSON value.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}
