//! The events the core emits and the commands it takes, named and shaped as in the Python app
//! (`docs/parity/events.md`), and one line of its JSONL log as `main.Sink._write_log` and `app.App._raw_write`
//! write it: `{"t": <s>, "kind": <name>, "text": <payload>}` through `json.dumps(…, ensure_ascii=False)`.

use std::fmt;
use std::io;

use serde::de::{self, DeserializeOwned, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::value::RawValue;

/// The two translation directions (`on_event`'s first argument in Python).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Listen,
    Speak,
}

/// A JSON number kept as Python wrote it: `600` and `600.0` are different bytes in the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i64),
    Float(f64),
}

impl Serialize for Num {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match *self {
            Num::Int(i) => s.serialize_i64(i),
            Num::Float(f) => s.serialize_f64(f),
        }
    }
}

impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct NumVisitor;
        impl Visitor<'_> for NumVisitor {
            type Value = Num;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a number")
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Num, E> {
                Ok(Num::Int(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Num, E> {
                i64::try_from(v)
                    .map(Num::Int)
                    .map_err(|_| E::custom("an integer past i64"))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Num, E> {
                Ok(Num::Float(v))
            }
        }
        d.deserialize_any(NumVisitor)
    }
}

/// `mishear`: a sentence whose first words were heard in the target language, translated again (`soniox._Mishear`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mishear {
    pub before: String,
    pub head: String,
    pub rest: String,
    pub langs: Vec<String>,
    pub translation: Option<String>,
    pub soniox: String,
    pub error: Option<String>,
    pub speaker: Option<String>,
    pub start_ms: Option<Num>,
    pub end_ms: Option<Num>,
    pub ms: i64,
    /// The sentence's audio as `speak()` attaches it (PCM16 mono 16 kHz); the app drops it before logging.
    #[serde(skip)]
    pub pcm: Option<Vec<u8>>,
    /// The WAV file the app saved that audio to, added to the logged payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
}

/// `pitch`: a speaker's pitch measured and their man/woman verdict (`pitch.Genders.stats` plus the voice).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pitch {
    pub speaker: String,
    pub hz: Option<i64>,
    pub frames: u64,
    pub gender: Option<String>,
    pub voice: Option<String>,
}

/// `voice_pick`: the voice chosen for one sentence read, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoicePick {
    pub speaker: Option<String>,
    pub gender: Option<String>,
    pub voice: Option<String>,
    pub hz: Option<i64>,
    pub frames: u64,
    pub from: String,
    pub by: String,
    pub text: String,
}

/// `played`: a sentence of a Player track went out (`Session._run`'s `on_played`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Played {
    pub track: u64,
    pub tempo: f64,
    pub text: String,
    pub delay: f64,
}

/// What the app passes to `Session.replay` and gets back in `replayed`: (count, transcript entry id, language).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplayToken(pub u64, pub u64, pub String);

/// `replayed`: a transcript line read again, or why it was not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Replayed {
    Read {
        token: ReplayToken,
        text: String,
        lang: String,
    },
    Failed {
        token: ReplayToken,
        error: String,
    },
}

/// One `{source, target}` pair of the translation terms (`app.parse_translation_terms`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranslationTerm {
    pub source: String,
    pub target: String,
}

/// `config`: the first line of the app's raw log for a direction (`App._open_raw`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub src: String,
    pub dst: String,
    pub translate: bool,
    pub capture: String,
    pub device: Option<String>,
    pub finalize_pause: f64,
    pub ptt: bool,
    pub terms: Option<Vec<String>>,
    pub translation_terms: Option<Vec<TranslationTerm>>,
}

/// Every event kind of the Python app; `kind()` is its name there. `track` 0 is the bare Python payload, a
/// higher track the `(track, payload)` form of an overlap voice (`soniox._on_track`).
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Src(String),
    Dst(String),
    Same(String),
    SrcPartial(String),
    DstPartial(String),
    SamePartial(String),
    SameEcho(String),
    Speaker(String),
    DstSpeaker(String),
    Language(String),
    Pause(Num),
    Endpoint,
    Fin,
    Mishear(Box<Mishear>),
    Echo(String),
    Pitch(Pitch),
    VoicePick(Box<VoicePick>),
    Target(String, String),
    Replayed(Replayed),
    TtsStart { track: u64, text: String },
    TtsEnd { track: u64 },
    Audio { track: u64, pcm: Vec<u8> },
    Error(String),
    Speaking(String),
    Played(Played),
    Span(f64, f64),
    Level(f64),
    Connect,
    Finalize,
    Started(String),
    Stopped,
    Warning(String),
    Config(Box<Config>),
    AudioStart,
}

impl Event {
    /// Every kind, in the order of `docs/parity/events.md`.
    pub const KINDS: &'static [&'static str] = &[
        "src",
        "dst",
        "same",
        "src_partial",
        "dst_partial",
        "same_partial",
        "same_echo",
        "speaker",
        "dst_speaker",
        "language",
        "pause",
        "endpoint",
        "fin",
        "mishear",
        "echo",
        "pitch",
        "voice_pick",
        "target",
        "replayed",
        "tts_start",
        "tts_end",
        "audio",
        "error",
        "speaking",
        "played",
        "span",
        "level",
        "connect",
        "finalize",
        "started",
        "stopped",
        "warning",
        "config",
        "audio_start",
    ];

    pub fn kind(&self) -> &'static str {
        match self {
            Event::Src(_) => "src",
            Event::Dst(_) => "dst",
            Event::Same(_) => "same",
            Event::SrcPartial(_) => "src_partial",
            Event::DstPartial(_) => "dst_partial",
            Event::SamePartial(_) => "same_partial",
            Event::SameEcho(_) => "same_echo",
            Event::Speaker(_) => "speaker",
            Event::DstSpeaker(_) => "dst_speaker",
            Event::Language(_) => "language",
            Event::Pause(_) => "pause",
            Event::Endpoint => "endpoint",
            Event::Fin => "fin",
            Event::Mishear(_) => "mishear",
            Event::Echo(_) => "echo",
            Event::Pitch(_) => "pitch",
            Event::VoicePick(_) => "voice_pick",
            Event::Target(..) => "target",
            Event::Replayed(_) => "replayed",
            Event::TtsStart { .. } => "tts_start",
            Event::TtsEnd { .. } => "tts_end",
            Event::Audio { .. } => "audio",
            Event::Error(_) => "error",
            Event::Speaking(_) => "speaking",
            Event::Played(_) => "played",
            Event::Span(..) => "span",
            Event::Level(_) => "level",
            Event::Connect => "connect",
            Event::Finalize => "finalize",
            Event::Started(_) => "started",
            Event::Stopped => "stopped",
            Event::Warning(_) => "warning",
            Event::Config(_) => "config",
            Event::AudioStart => "audio_start",
        }
    }

    fn write_payload(&self, out: &mut Vec<u8>) -> Result<(), LogError> {
        let mut ser = serde_json::Serializer::with_formatter(out, PyFormatter);
        let done = match self {
            Event::Src(s)
            | Event::Dst(s)
            | Event::Same(s)
            | Event::SrcPartial(s)
            | Event::DstPartial(s)
            | Event::SamePartial(s)
            | Event::SameEcho(s)
            | Event::Speaker(s)
            | Event::DstSpeaker(s)
            | Event::Language(s)
            | Event::Echo(s)
            | Event::Error(s)
            | Event::Speaking(s)
            | Event::Started(s)
            | Event::Warning(s) => s.serialize(&mut ser),
            Event::Endpoint
            | Event::Fin
            | Event::Connect
            | Event::Finalize
            | Event::Stopped
            | Event::AudioStart => "".serialize(&mut ser),
            Event::Pause(n) => n.serialize(&mut ser),
            Event::Mishear(m) => m.serialize(&mut ser),
            Event::Pitch(p) => p.serialize(&mut ser),
            Event::VoicePick(p) => p.serialize(&mut ser),
            Event::Target(src, dst) => (src, dst).serialize(&mut ser),
            Event::Replayed(r) => r.serialize(&mut ser),
            Event::Played(p) => p.serialize(&mut ser),
            Event::Span(a, b) => (a, b).serialize(&mut ser),
            Event::Level(v) => v.serialize(&mut ser),
            Event::Config(c) => c.serialize(&mut ser),
            Event::TtsStart { .. } | Event::TtsEnd { .. } | Event::Audio { .. } => {
                return Err(LogError::NotLogged(self.kind().to_string()));
            }
        };
        done.map_err(|e| LogError::Payload {
            kind: self.kind().to_string(),
            message: e.to_string(),
        })
    }

    fn from_payload(kind: &str, raw: &str) -> Result<Event, LogError> {
        fn p<T: DeserializeOwned>(kind: &str, raw: &str) -> Result<T, LogError> {
            serde_json::from_str(raw).map_err(|e| LogError::Payload {
                kind: kind.to_string(),
                message: e.to_string(),
            })
        }
        let empty = |event: Event| -> Result<Event, LogError> {
            let s: String = p(kind, raw)?;
            if s.is_empty() {
                Ok(event)
            } else {
                Err(LogError::Payload {
                    kind: kind.to_string(),
                    message: format!("expected \"\", got {raw}"),
                })
            }
        };
        Ok(match kind {
            "src" => Event::Src(p(kind, raw)?),
            "dst" => Event::Dst(p(kind, raw)?),
            "same" => Event::Same(p(kind, raw)?),
            "src_partial" => Event::SrcPartial(p(kind, raw)?),
            "dst_partial" => Event::DstPartial(p(kind, raw)?),
            "same_partial" => Event::SamePartial(p(kind, raw)?),
            "same_echo" => Event::SameEcho(p(kind, raw)?),
            "speaker" => Event::Speaker(p(kind, raw)?),
            "dst_speaker" => Event::DstSpeaker(p(kind, raw)?),
            "language" => Event::Language(p(kind, raw)?),
            "pause" => Event::Pause(p(kind, raw)?),
            "endpoint" => empty(Event::Endpoint)?,
            "fin" => empty(Event::Fin)?,
            "mishear" => Event::Mishear(p(kind, raw)?),
            "echo" => Event::Echo(p(kind, raw)?),
            "pitch" => Event::Pitch(p(kind, raw)?),
            "voice_pick" => Event::VoicePick(p(kind, raw)?),
            "target" => {
                let (src, dst) = p(kind, raw)?;
                Event::Target(src, dst)
            }
            "replayed" => Event::Replayed(p(kind, raw)?),
            "error" => Event::Error(p(kind, raw)?),
            "speaking" => Event::Speaking(p(kind, raw)?),
            "played" => Event::Played(p(kind, raw)?),
            "span" => {
                let (a, b) = p(kind, raw)?;
                Event::Span(a, b)
            }
            "level" => Event::Level(p(kind, raw)?),
            "connect" => empty(Event::Connect)?,
            "finalize" => empty(Event::Finalize)?,
            "started" => Event::Started(p(kind, raw)?),
            "stopped" => empty(Event::Stopped)?,
            "warning" => Event::Warning(p(kind, raw)?),
            "config" => Event::Config(p(kind, raw)?),
            "audio_start" => empty(Event::AudioStart)?,
            "tts_start" | "tts_end" | "audio" => return Err(LogError::NotLogged(kind.to_string())),
            other => return Err(LogError::UnknownKind(other.to_string())),
        })
    }
}

/// A setting of a running direction (`soniox.Live`), changed without a restart.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveSetting {
    Voice(bool),
    TtsSpeed(f64),
    SpeakSame(bool),
    VoicePerSpeaker(bool),
    VoiceByGender(bool),
    Overlap(bool),
}

/// What the interface asks of the core, one per entry point of the Python `Session` and app.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Start(Direction),
    Stop(Direction),
    /// Stopped like `Stop`, but the transcript goes on when it resumes (`App.toggle_pause`).
    Pause(Direction),
    Resume(Direction),
    SetLive(Direction, LiveSetting),
    /// Every player's catch-up speed (`Session.set_catch_up`).
    SetCatchUp(f64),
    SetVoiceGain(Direction, f64),
    /// A transcript line read again; the answer is a `replayed` event with this token.
    Replay {
        direction: Direction,
        text: String,
        lang: String,
        token: ReplayToken,
    },
    /// New languages without a restart (`Live.langs`); a `target` event follows.
    SetTarget {
        direction: Direction,
        src: String,
        dst: String,
    },
}

impl Command {
    /// Every command, in the order of `docs/parity/events.md`.
    pub const NAMES: &'static [&'static str] = &[
        "start",
        "stop",
        "pause",
        "resume",
        "set_live",
        "set_catch_up",
        "set_voice_gain",
        "replay",
        "set_target",
    ];

    pub fn name(&self) -> &'static str {
        match self {
            Command::Start(_) => "start",
            Command::Stop(_) => "stop",
            Command::Pause(_) => "pause",
            Command::Resume(_) => "resume",
            Command::SetLive(..) => "set_live",
            Command::SetCatchUp(_) => "set_catch_up",
            Command::SetVoiceGain(..) => "set_voice_gain",
            Command::Replay { .. } => "replay",
            Command::SetTarget { .. } => "set_target",
        }
    }
}

/// Why a log line could not be read or written.
#[derive(Clone, Debug, PartialEq)]
pub enum LogError {
    Line(String),
    UnknownKind(String),
    Payload { kind: String, message: String },
    NotLogged(String),
    NotAsPython(String),
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LogError::Line(m) => write!(f, "not a log line: {m}"),
            LogError::UnknownKind(k) => write!(f, "unknown event kind `{k}`"),
            LogError::Payload { kind, message } => write!(f, "`{kind}` payload: {message}"),
            LogError::NotLogged(k) => write!(f, "`{k}` is never written to a log"),
            LogError::NotAsPython(k) => {
                write!(f, "`{k}`: the line is not written the way Python writes it")
            }
        }
    }
}

impl std::error::Error for LogError {}

/// One line of the JSONL log.
#[derive(Clone, Debug, PartialEq)]
pub struct LogRecord {
    /// Seconds since the log was opened, as written (rounded to the millisecond).
    pub t: f64,
    pub event: Event,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line<'a> {
    t: f64,
    kind: String,
    #[serde(borrow)]
    text: &'a RawValue,
}

impl LogRecord {
    /// The record for an event `elapsed_s` seconds after the log was opened: `round(elapsed, 3)` as Python does it.
    pub fn at(elapsed_s: f64, event: Event) -> Self {
        LogRecord {
            t: py_round3(elapsed_s),
            event,
        }
    }

    /// Reads one line (without its line ending); it must be exactly what Python's writer would write.
    pub fn parse(line: &str) -> Result<Self, LogError> {
        let raw: Line = serde_json::from_str(line).map_err(|e| LogError::Line(e.to_string()))?;
        let event = Event::from_payload(&raw.kind, raw.text.get())?;
        let record = LogRecord { t: raw.t, event };
        if record.to_line()? != line {
            return Err(LogError::NotAsPython(raw.kind));
        }
        Ok(record)
    }

    /// The line as Python's writers write it, without the line ending; which kinds reach a log is the
    /// caller's choice, as in Python. `audio`, `tts_start` and `tts_end` have no log form.
    pub fn to_line(&self) -> Result<String, LogError> {
        let mut payload = Vec::new();
        self.event.write_payload(&mut payload)?;
        let payload = String::from_utf8(payload).expect("serde_json writes UTF-8");
        Ok(format!(
            "{{\"t\": {}, \"kind\": \"{}\", \"text\": {payload}}}",
            py_float_repr(self.t),
            self.event.kind()
        ))
    }
}

/// How Python's `json.dumps` writes a float: `repr` (shortest digits, fixed from 1e-4 to below 1e16, else
/// `1e-05` / `1e+16`), and `NaN`, `Infinity`, `-Infinity`.
pub fn py_float_repr(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x == 0.0 {
        return format!("{sign}0.0");
    }
    let shortest = format!("{:e}", x.abs());
    // Of two shortest spellings Rust may give either; Python gives the one nearest to x, which is the
    // correctly rounded one at that length whenever it still reads back as x.
    let len = shortest
        .split_once('e')
        .map_or(0, |(m, _)| m.replace('.', "").len());
    let nearest = format!("{:.*e}", len.saturating_sub(1), x.abs());
    let sci = if nearest.parse::<f64>() == Ok(x.abs()) {
        nearest
    } else {
        shortest
    };
    let (mantissa, exp) = sci.split_once('e').expect("`{:e}` has an exponent");
    let exp: i32 = exp.parse().expect("`{:e}` exponent");
    let digits = mantissa.replace('.', "");
    let n = digits.len() as i32;
    let body = if (-4..16).contains(&exp) {
        if exp < 0 {
            format!("0.{}{digits}", "0".repeat((-exp - 1) as usize))
        } else if exp + 1 >= n {
            format!("{digits}{}.0", "0".repeat((exp + 1 - n) as usize))
        } else {
            let (int, frac) = digits.split_at((exp + 1) as usize);
            format!("{int}.{frac}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let esign = if exp < 0 { '-' } else { '+' };
        format!("{first}{rest}e{esign}{:02}", exp.abs())
    };
    format!("{sign}{body}")
}

/// Python's `round(x, 3)`: the exact value correctly rounded to 3 decimals (ties to even), read back.
fn py_round3(x: f64) -> f64 {
    format!("{x:.3}").parse().unwrap_or(x)
}

/// `json.dumps`' default separators (`", "`, `": "`) and its float spelling; strings escape as with
/// `ensure_ascii=False`, which is what serde_json already does.
struct PyFormatter;

impl serde_json::ser::Formatter for PyFormatter {
    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        w.write_all(b": ")
    }

    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f64) -> io::Result<()> {
        w.write_all(py_float_repr(value).as_bytes())
    }
}
