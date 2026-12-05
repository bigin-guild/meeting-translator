//! The meeting transcript, ported from `mt/transcript.py`: what was said in both directions, appended to a Markdown
//! file as it happens (nothing is lost if the app crashes) and told to listeners (the live transcript window).
//!
//! Soniox streams a segment's original, then its translation, then the next segment's original, so the original and
//! the translation are cut together at the segment boundary, never each on its own; a block is written once its
//! segments end a sentence. Fillers and stammered repeats are left out of what is written (`fillers::clean`).
//! Your own entries wait `ECHO_WAIT_S` for the echo check, and whatever comes after them waits behind them.
//! The clock is the caller's (`Clock`), and so is the entry counter (`EntryIds`), shared by the run's transcripts.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use regex::Regex;
use serde::{Serialize, Serializer};

use crate::captions::speaker_name;
use crate::events::{Direction, Event};
use crate::fillers;
use crate::text::strip;

/// The minutes' title when the app gives none.
pub const TITLE: &str = "Biên bản dịch họp";
/// Characters of translation: a run-on speaker is written at a segment boundary anyway.
pub const MAX_BLOCK: usize = 800;
/// Your entries wait this long: the listen side may recognize the same words a bit later.
pub const ECHO_WAIT_S: f64 = 2.0;

static SENTENCE_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[.!?…]+["')\]]*\z"#).unwrap());

// Python's text mode writes `\n` as the platform's line end.
const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

fn who(direction: Direction) -> &'static str {
    match direction {
        Direction::Listen => "Người khác",
        Direction::Speak => "Tôi",
    }
}

fn index(direction: Direction) -> usize {
    match direction {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

const DIRECTIONS: [Direction; 2] = [Direction::Listen, Direction::Speak];

pub fn ends_sentence(text: &str) -> bool {
    SENTENCE_END.is_match(strip(text))
}

/// A broken-down local time, as Python's `time.localtime` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// The transcript's clock: `time.time()`, `time.monotonic()` and `time.localtime(t)` (whole seconds, floored).
pub trait Clock {
    fn time(&self) -> f64;
    fn monotonic(&self) -> f64;
    fn local(&self, t: f64) -> LocalTime;
}

/// Entry ids for the whole app run, first 1: the window keeps earlier meetings' lines, so ids never repeat.
#[derive(Clone, Debug, Default)]
pub struct EntryIds(Arc<AtomicU64>);

impl EntryIds {
    pub fn new() -> Self {
        Self::default()
    }

    fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// `(original, now, since, span)`: true when the speak direction heard the meeting through the mic, and the entry
/// is skipped. Times are monotonic; `span` is when the words were said (audio time), `None` if unknown.
pub type EchoCheck = Box<dyn FnMut(&str, f64, f64, Option<(f64, f64)>) -> bool + Send>;
/// Gets every item; an error is logged and the transcript goes on.
pub type Listener = Box<dyn FnMut(&Item) -> Result<(), String> + Send>;

fn direction_name<S: Serializer>(d: &Direction, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(match d {
        Direction::Listen => "listen",
        Direction::Speak => "speak",
    })
}

/// A written entry, as the window gets it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    #[serde(serialize_with = "direction_name")]
    pub direction: Direction,
    pub who: String,
    pub speaker: Option<String>,
    pub time: f64,
    pub src: String,
    pub dst: String,
    /// The codes as `set_langs` got them.
    pub src_lang: String,
    pub dst_lang: String,
    /// Its translation was made again (a misheard start): its original is wrong.
    pub repaired: bool,
    pub id: u64,
}

/// The meeting's block still being said; empty texts: nothing in progress.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Live {
    #[serde(rename = "live", serialize_with = "direction_name")]
    pub direction: Direction,
    pub who: String,
    pub src: String,
    pub dst: String,
    pub time: f64,
}

/// A line of the app's own between entries.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub note: String,
    pub time: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Item {
    Entry(Entry),
    Live(Live),
    Note(Note),
}

#[derive(Default)]
struct Dir {
    // the segment being received, and which side it is on ("src" / "dst" / "")
    cur_src: String,
    cur_dst: String,
    phase: &'static str,
    // finished segments not written yet
    blk_src: String,
    blk_dst: String,
    blk_t: f64,
    blk_mono: f64,
    blk_speaker: Option<String>,
    speaker: Option<String>,
    langs: (String, String),
    codes: (String, String),
    // the unstable tails: the line in progress
    src_part: String,
    dst_part: String,
    live_told: Option<(String, String, Option<String>)>,
    repaired: bool,
    // when the words were said; a span comes just before the words it times, which may be the next segment's
    cur_span: Option<(f64, f64)>,
    blk_span: Option<(f64, f64)>,
    next_span: Option<(f64, f64)>,
}

fn union(a: Option<(f64, f64)>, b: Option<(f64, f64)>) -> Option<(f64, f64)> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
    }
}

impl Dir {
    fn started(&self) -> bool {
        !(self.cur_src.is_empty()
            && self.cur_dst.is_empty()
            && self.blk_src.is_empty()
            && self.blk_dst.is_empty())
    }

    fn take_span(&mut self) {
        self.cur_span = union(self.cur_span, self.next_span.take());
    }

    fn close_unit(&mut self) {
        let (src, dst) = (
            std::mem::take(&mut self.cur_src),
            std::mem::take(&mut self.cur_dst),
        );
        self.blk_src += &src;
        self.blk_dst += &dst;
        self.blk_span = union(self.blk_span, self.cur_span.take());
        self.phase = "";
    }
}

enum Pending {
    Entry(Entry, Vec<String>),
    Note(Note),
}

struct Held {
    due: f64,
    item: Pending,
    began: f64,
    span: Option<(f64, f64)>,
    // what the echo check compares; None: nothing to check
    original: Option<String>,
}

pub struct Transcript<C: Clock> {
    path: Option<PathBuf>,
    d: [Dir; 2],
    echo: Option<EchoCheck>,
    // entries waiting to be written, in order: yours wait for the echo check, and any entry after one of yours
    // waits behind it, so the file keeps the order things were said in
    held: VecDeque<Held>,
    lines: usize,
    echo_dropped: usize,
    genders: [HashMap<String, Option<String>>; 2],
    listeners: Vec<Listener>,
    ids: EntryIds,
    clock: C,
}

fn stamp(t: LocalTime, fmt: &str) -> String {
    match fmt {
        "file" => format!(
            "{}-{:02}-{:02}_{:02}{:02}{:02}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        ),
        "title" => format!(
            "{:02}/{:02}/{} {:02}:{:02}",
            t.day, t.month, t.year, t.hour, t.minute
        ),
        _ => format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second),
    }
}

fn append(path: &Path, text: &str) -> io::Result<()> {
    let mut f = OpenOptions::new().append(true).create(true).open(path)?;
    f.write_all(text.replace('\n', NEWLINE).as_bytes())
}

impl<C: Clock> Transcript<C> {
    /// `folder` None: nothing is written to disk, only the listeners get the items.
    pub fn new(
        folder: Option<&Path>,
        title: &str,
        echo: Option<EchoCheck>,
        ids: EntryIds,
        clock: C,
    ) -> io::Result<Self> {
        let mut path = None;
        if let Some(folder) = folder {
            fs::create_dir_all(folder)?;
            let name = stamp(clock.local(clock.time()), "file");
            path = Some(folder.join(format!("{name}.md")));
        }
        let t = Self {
            path,
            d: Default::default(),
            echo,
            held: VecDeque::new(),
            lines: 0,
            echo_dropped: 0,
            genders: Default::default(),
            listeners: Vec::new(),
            ids,
            clock,
        };
        if let Some(path) = &t.path {
            let head = format!(
                "# {title}: {}\n\n_Bản dịch máy, có thể sai. Dòng đầu là lời gốc, dòng sau là bản dịch._\n\n",
                stamp(t.clock.local(t.clock.time()), "title")
            );
            fs::write(path, head.replace('\n', NEWLINE))?;
        }
        Ok(t)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Entries written.
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Your entries the echo check dropped.
    pub fn echo_dropped(&self) -> usize {
        self.echo_dropped
    }

    pub fn add_listener(&mut self, listener: Listener) {
        self.listeners.push(listener);
    }

    /// A new connection: its languages (`auto` / `orig` are shown as "Gốc"), and speakers numbered again.
    pub fn set_langs(&mut self, direction: Direction, src: &str, dst: &str) {
        let st = &mut self.d[index(direction)];
        let label = |code: &str, same: &str| {
            if code == same {
                "Gốc".to_string()
            } else {
                code.to_uppercase()
            }
        };
        st.langs = (label(src, "auto"), label(dst, "orig"));
        st.codes = (src.to_string(), dst.to_string());
        st.speaker = None;
        self.genders[index(direction)].clear();
    }

    /// A speaker's voice was told a man's or a woman's: their lines say "Nam 2" / "Nữ 2".
    pub fn set_gender(&mut self, direction: Direction, speaker: &str, gender: Option<&str>) {
        if !speaker.is_empty() {
            self.genders[index(direction)].insert(speaker.to_string(), gender.map(str::to_string));
        }
    }

    pub fn feed(&mut self, direction: Direction, event: &Event) -> io::Result<()> {
        self.release_held(false)?;
        let i = index(direction);
        match event {
            // the block's start was misheard: its translation was made again by the AI
            Event::Mishear(m) => {
                let st = &mut self.d[i];
                st.repaired =
                    st.repaired || m.translation.as_deref().is_some_and(|t| !t.is_empty());
                return Ok(());
            }
            Event::SrcPartial(text) => self.d[i].src_part = text.clone(),
            Event::DstPartial(text) => self.d[i].dst_part = text.clone(),
            _ => {
                self.feed_final(direction, event)?;
                if matches!(
                    event,
                    Event::Dst(_) | Event::Same(_) | Event::Endpoint | Event::Fin
                ) {
                    self.d[i].dst_part.clear();
                }
            }
        }
        if direction == Direction::Listen
            && !self.listeners.is_empty()
            && !matches!(event, Event::Span(..) | Event::SamePartial(_))
        {
            self.tell_live(direction);
        }
        Ok(())
    }

    // Told only when it changed; empty: nothing in progress.
    fn tell_live(&mut self, direction: Direction) {
        let i = index(direction);
        let st = &self.d[i];
        let src = strip(&format!("{}{}{}", st.blk_src, st.cur_src, st.src_part)).to_string();
        let dst = strip(&format!("{}{}{}", st.blk_dst, st.cur_dst, st.dst_part)).to_string();
        let speaker = if st.started() {
            st.blk_speaker.clone()
        } else {
            st.speaker.clone()
        };
        let key = (!src.is_empty() || !dst.is_empty())
            .then(|| (src.clone(), dst.clone(), speaker.clone()));
        if key == st.live_told {
            return;
        }
        let time = if st.started() {
            st.blk_t
        } else {
            self.clock.time()
        };
        self.d[i].live_told = key;
        let who = self.who(direction, speaker.as_deref());
        self.tell(&Item::Live(Live {
            direction,
            who,
            src,
            dst,
            time,
        }));
    }

    fn who(&self, direction: Direction, speaker: Option<&str>) -> String {
        match speaker {
            Some(s) if direction == Direction::Listen && !s.is_empty() => {
                let gender = self.genders[index(direction)].get(s).cloned().flatten();
                speaker_name(s, gender.as_deref())
            }
            _ => who(direction).to_string(),
        }
    }

    fn feed_final(&mut self, direction: Direction, event: &Event) -> io::Result<()> {
        let i = index(direction);
        match event {
            // when the next words were said (the speak direction, for the echo check)
            Event::Span(a, b) => {
                let st = &mut self.d[i];
                if st.phase == "dst" {
                    // the next words may start a new segment: kept until they come
                    st.next_span = union(st.next_span, Some((*a, *b)));
                } else {
                    st.cur_span = union(st.cur_span, Some((*a, *b)));
                }
            }
            Event::Speaker(text) => {
                if self.d[i].speaker.as_deref() != Some(text.as_str()) {
                    if self.d[i].phase == "dst" {
                        self.d[i].close_unit();
                    }
                    if !self.d[i].blk_src.is_empty() || !self.d[i].blk_dst.is_empty() {
                        self.write(direction)?; // one block, one speaker
                    }
                    let st = &mut self.d[i];
                    st.speaker = Some(text.clone());
                    if !st.started() {
                        st.blk_speaker = Some(text.clone());
                    }
                }
            }
            Event::Src(text) => {
                if self.d[i].phase == "dst" {
                    // a new segment: the previous one is complete
                    self.d[i].close_unit();
                    self.maybe_write(direction)?;
                }
                self.mark_start(i);
                let st = &mut self.d[i];
                st.take_span();
                st.cur_src += text;
                st.phase = "src";
            }
            Event::Dst(text) | Event::Same(text) => {
                let same = matches!(event, Event::Same(_));
                self.mark_start(i);
                let st = &mut self.d[i];
                if same {
                    st.take_span(); // an original: the span before it is its own
                }
                st.cur_dst += text;
                st.phase = "dst";
                // speech in the target language has no segment boundaries: a long talk with no pause is still
                // cut, at a sentence end
                if same
                    && st.blk_dst.chars().count() + st.cur_dst.chars().count() > MAX_BLOCK
                    && ends_sentence(&st.cur_dst)
                {
                    st.close_unit();
                    self.write(direction)?;
                }
            }
            // a pause, or finalized at a short pause: a paragraph ends at a sentence end, not while this
            // segment's translation is still awaited
            Event::Pause(_) | Event::Fin => {
                if self.d[i].phase == "dst" {
                    self.d[i].close_unit();
                    self.maybe_write(direction)?;
                }
            }
            Event::Endpoint => {
                self.d[i].close_unit();
                self.write(direction)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Called often (the app's poll): entries whose echo check is due are written even when nothing else happens.
    pub fn tick(&mut self) -> io::Result<()> {
        self.release_held(false)
    }

    fn mark_start(&mut self, i: usize) {
        if !self.d[i].started() {
            let (t, mono) = (self.clock.time(), self.clock.monotonic());
            let st = &mut self.d[i];
            st.blk_t = t;
            st.blk_mono = mono;
            st.blk_speaker = st.speaker.clone();
        }
    }

    fn maybe_write(&mut self, direction: Direction) -> io::Result<()> {
        let st = &self.d[index(direction)];
        let text = if st.blk_dst.is_empty() {
            &st.blk_src
        } else {
            &st.blk_dst
        };
        if ends_sentence(text) || st.blk_dst.chars().count() > MAX_BLOCK {
            self.write(direction)?;
        }
        Ok(())
    }

    fn write(&mut self, direction: Direction) -> io::Result<()> {
        let i = index(direction);
        let st = &mut self.d[i];
        // as recognized: what the echo check compares
        let raw = strip(if st.blk_src.is_empty() {
            &st.blk_dst
        } else {
            &st.blk_src
        })
        .to_string();
        let span = st.blk_span.take();
        let src = fillers::clean(&std::mem::take(&mut st.blk_src));
        let dst = fillers::clean(&std::mem::take(&mut st.blk_dst));
        let repaired = std::mem::take(&mut st.repaired);
        if src.is_empty() && dst.is_empty() {
            // nothing but "um", "Mm-hmm", "Ừm"
            st.blk_speaker = st.speaker.clone();
            return Ok(());
        }
        let blk_speaker = st.blk_speaker.clone();
        let who = self.who(direction, blk_speaker.as_deref());
        let st = &mut self.d[i];
        let (a, b) = &st.langs;
        let mut lines = Vec::new();
        if !src.is_empty() {
            lines.push(format!("{a}: {src}"));
        }
        if !dst.is_empty() {
            lines.push(format!("{b}: {dst}"));
        }
        let entry = Entry {
            direction,
            who,
            speaker: blk_speaker,
            time: st.blk_t,
            src,
            dst,
            src_lang: st.codes.0.clone(),
            dst_lang: st.codes.1.clone(),
            repaired,
            id: 0,
        };
        st.blk_speaker = st.speaker.clone();
        let began = st.blk_mono;
        if direction == Direction::Speak && self.echo.is_some() {
            // judged a little later, see ECHO_WAIT_S
            self.held.push_back(Held {
                due: self.clock.monotonic() + ECHO_WAIT_S,
                item: Pending::Entry(entry, lines),
                began,
                span,
                original: Some(raw),
            });
        } else if !self.held.is_empty() {
            // an entry of yours is still waiting: this one comes after it
            self.held.push_back(Held {
                due: 0.0,
                item: Pending::Entry(entry, lines),
                began,
                span: None,
                original: None,
            });
        } else {
            self.append(entry, lines)?;
        }
        Ok(())
    }

    fn release_held(&mut self, everything: bool) -> io::Result<()> {
        let now = self.clock.monotonic();
        while let Some(head) = self.held.front() {
            if !(everything || head.due <= now) {
                break;
            }
            let Held {
                due,
                item,
                began,
                span,
                original,
            } = self.held.pop_front().unwrap();
            // as of when it was said: "Yeah." is judged on what the meeting said near it
            let echoed = match (original, self.echo.as_mut()) {
                (Some(original), Some(echo)) => echo(&original, due - ECHO_WAIT_S, began, span),
                _ => false,
            };
            if echoed {
                self.echo_dropped += 1;
            } else {
                match item {
                    Pending::Entry(entry, lines) => self.append(entry, lines)?,
                    Pending::Note(note) => self.write_note(note)?,
                }
            }
        }
        Ok(())
    }

    fn append(&mut self, mut entry: Entry, lines: Vec<String>) -> io::Result<()> {
        if let Some(path) = &self.path {
            let at = stamp(self.clock.local(entry.time), "clock");
            append(
                path,
                &format!("**{at} · {}**  \n{}\n\n", entry.who, lines.join("  \n")),
            )?;
        }
        self.lines += 1;
        entry.id = self.ids.next();
        self.tell(&Item::Entry(entry));
        Ok(())
    }

    fn tell(&mut self, item: &Item) {
        for listener in &mut self.listeners {
            // a window that went away must not stop the transcript
            if let Err(e) = listener(item) {
                eprintln!("[transcript] listener: {e}");
            }
        }
    }

    /// A line of the app's own between entries (e.g. translation paused); what is held is written first. Not an
    /// entry: a transcript of notes only still counts as empty.
    pub fn note(&mut self, text: &str) -> io::Result<()> {
        self.close()?;
        let time = self.clock.time();
        self.write_note(Note {
            note: text.to_string(),
            time,
        })
    }

    /// A note that does not end anything (e.g. a line read again into the meeting): sentences being said go on,
    /// entries still being checked are written before it.
    pub fn aside(&mut self, text: &str) -> io::Result<()> {
        let note = Note {
            note: text.to_string(),
            time: self.clock.time(),
        };
        if self.held.is_empty() {
            self.write_note(note)
        } else {
            self.held.push_back(Held {
                due: 0.0,
                item: Pending::Note(note),
                began: 0.0,
                span: None,
                original: None,
            });
            Ok(())
        }
    }

    fn write_note(&mut self, note: Note) -> io::Result<()> {
        if let Some(path) = &self.path {
            append(path, &format!("_— {} —_\n\n", note.note))?;
        }
        self.tell(&Item::Note(note));
        Ok(())
    }

    /// Ends both directions' blocks and writes everything held.
    pub fn close(&mut self) -> io::Result<()> {
        for d in DIRECTIONS {
            self.feed(d, &Event::Endpoint)?;
        }
        self.release_held(true)
    }

    /// The minutes as written (universal newlines), "" with no file.
    pub fn text(&self) -> io::Result<String> {
        match &self.path {
            Some(path) => Ok(fs::read_to_string(path)?
                .replace("\r\n", "\n")
                .replace('\r', "\n")),
            None => Ok(String::new()),
        }
    }
}
