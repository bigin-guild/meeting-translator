//! The caption model, ported from `mt/captions.py`: engine events become the lines and paragraphs an overlay shows.
//!
//! Each finished translation is paired with the original sentence(s) it came from; the unfinished part is a live
//! line. Final text only grows, while partials are rewritten all the time, so a view that must never change words
//! already shown asks for lines without partials, and every line knows at which word of its stream it starts.
//! The clock is the caller's: `feed` takes the `time.monotonic()` Python would read.

use std::collections::{BTreeSet, VecDeque};

use crate::events::Event;
use crate::text::{SentenceBuffer, is_space, strip, words};

/// How a meeting speaker is labelled: "Nam 2" / "Nữ 3" once their voice's pitch told, else "Người 2".
pub fn speaker_name(speaker: &str, gender: Option<&str>) -> String {
    let name = match gender {
        Some("m") => "Nam",
        Some("f") => "Nữ",
        _ => "Người",
    };
    format!("{name} {speaker}")
}

/// One caption line: an original with its translation, or the one still being spoken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub src: String,
    pub dst: String,
    pub live: bool,
    /// Index of the line's first word in the stream of final originals.
    pub src_at: usize,
    /// Index of the line's first word in the stream of final translations.
    pub dst_at: usize,
    pub speaker: Option<String>,
}

/// The two word streams a caption view reveals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Src,
    Dst,
}

/// Sentence pairs and the live line, for the "lines" and "sentences" layouts.
pub struct Captions {
    keep: usize,
    pairs: VecDeque<Line>,
    src: SentenceBuffer,
    dst: SentenceBuffer,
    // Finished originals still waiting for their translation, and who said each.
    src_done: Vec<String>,
    done_spk: Vec<Option<String>>,
    partial: String,
    src_partial: String,
    same_partial: String,
    // Final words of each stream already in `pairs`, evicted ones included.
    at_src: usize,
    at_dst: usize,
    updated: f64,
    speaker: Option<String>,
    // Who began the original still in its buffer.
    buf_spk: Option<String>,
    speakers: BTreeSet<String>,
}

impl Default for Captions {
    fn default() -> Self {
        Self::new(12)
    }
}

impl Captions {
    /// `keep`: finished pairs kept, at least the largest history a view asks for.
    pub fn new(keep: usize) -> Self {
        Self {
            keep,
            pairs: VecDeque::new(),
            src: SentenceBuffer::new(220),
            dst: SentenceBuffer::new(220),
            src_done: Vec::new(),
            done_spk: Vec::new(),
            partial: String::new(),
            src_partial: String::new(),
            same_partial: String::new(),
            at_src: 0,
            at_dst: 0,
            updated: 0.0,
            speaker: None,
            buf_spk: None,
            speakers: BTreeSet::new(),
        }
    }

    pub fn keep(&self) -> usize {
        self.keep
    }

    /// The speaker now (diarization), `None` before the first one or after a new connection.
    pub fn speaker(&self) -> Option<&str> {
        self.speaker.as_deref()
    }

    /// The `now` of the last visible change.
    pub fn updated(&self) -> f64 {
        self.updated
    }

    fn take_src(&mut self, sentences: Vec<String>) {
        self.done_spk
            .extend(std::iter::repeat_n(self.buf_spk.clone(), sentences.len()));
        self.src_done.extend(sentences);
    }

    fn pair(&mut self, dst: String) {
        // the original may still sit in its buffer, waiting for the space that confirms its end
        if self.src.at_sentence_end() {
            let done = self.src.flush();
            self.take_src(done);
        }
        let src = self.src_done.join(" ");
        let spk = self
            .done_spk
            .first()
            .cloned()
            .unwrap_or_else(|| self.speaker.clone());
        let (src_words, dst_words) = (words(&src).len(), words(&dst).len());
        self.pairs.push_back(Line {
            src,
            dst,
            live: false,
            src_at: self.at_src,
            dst_at: self.at_dst,
            speaker: spk,
        });
        if self.pairs.len() > self.keep {
            self.pairs.pop_front();
        }
        self.at_src += src_words;
        self.at_dst += dst_words;
        self.src_done.clear();
        self.done_spk.clear();
    }

    fn pair_all(&mut self, sentences: Vec<String>) {
        for s in sentences {
            self.pair(s);
        }
    }

    /// Soniox numbers speakers anew on every connection: forget who was heard (lines keep their labels).
    pub fn new_connection(&mut self) {
        self.speaker = None;
        self.buf_spk = None;
        self.speakers.clear();
    }

    /// More than one person spoke: lines are worth labelling with who said them.
    pub fn labelled(&self) -> bool {
        self.speakers.len() > 1
    }

    /// Returns true when what should be shown changed.
    pub fn feed(&mut self, event: &Event, now: f64) -> bool {
        match event {
            Event::Speaker(s) => {
                // announced before the new speaker's first words: nothing to redraw yet
                self.speaker = Some(s.clone());
                self.speakers.insert(s.clone());
                return false;
            }
            Event::Src(text) => {
                // Soniox sends a segment's translation before the next segment's original: new original speech
                // means a translation ending a sentence is complete.
                self.src_partial.clear();
                if strip(self.src.pending()).is_empty() {
                    self.buf_spk = self.speaker.clone();
                }
                let done = self.src.push(text);
                let released = !done.is_empty();
                self.take_src(done);
                if released && !strip(self.src.pending()).is_empty() {
                    self.buf_spk = self.speaker.clone();
                }
                if self.dst.at_sentence_end() {
                    let done = self.dst.flush();
                    self.pair_all(done);
                }
            }
            Event::Dst(text) | Event::Same(text) => {
                self.partial.clear();
                let done = self.dst.push(text);
                self.pair_all(done);
            }
            Event::DstPartial(text) => self.partial = text.clone(),
            Event::SamePartial(text) => self.same_partial = text.clone(),
            Event::SrcPartial(text) => self.src_partial = text.clone(),
            Event::Fin => {
                // a fast finalize can fall mid-sentence, even mid-word: close only what ends like a sentence
                if self.src.at_sentence_end() {
                    let done = self.src.flush();
                    self.take_src(done);
                }
                if self.dst.at_sentence_end() {
                    let done = self.dst.flush();
                    self.pair_all(done);
                }
            }
            Event::Endpoint => {
                self.partial.clear();
                self.src_partial.clear();
                self.same_partial.clear();
                let done = self.src.flush();
                self.take_src(done);
                let done = self.dst.flush();
                self.pair_all(done);
            }
            _ => return false,
        }
        self.updated = now;
        true
    }

    fn live(&self, partials: bool) -> (String, String) {
        let mut src_tail = self.src.pending().to_owned();
        let mut dst = self.dst.pending().to_owned();
        if partials {
            src_tail.push_str(&self.src_partial);
            dst.push_str(&self.partial);
        }
        let mut parts = self.src_done.clone();
        parts.push(strip(&src_tail).to_owned());
        (strip(&parts.join(" ")).to_owned(), strip(&dst).to_owned())
    }

    /// The newest `history + 1` lines, newest last: `history` finished pairs and the one being spoken or, while
    /// nobody speaks, the last `history + 1` finished pairs. `partials = false`: only final text.
    pub fn lines(&self, history: usize, partials: bool) -> Vec<Line> {
        let (src, dst) = self.live(partials);
        let speaker = match self.done_spk.first() {
            Some(first) => first.clone(),
            None if !strip(self.src.pending()).is_empty() => self.buf_spk.clone(),
            None => self.speaker.clone(),
        };
        let live = (!src.is_empty() || !dst.is_empty()).then_some(Line {
            src,
            dst,
            live: true,
            src_at: self.at_src,
            dst_at: self.at_dst,
            speaker,
        });
        let keep = history.saturating_add(usize::from(live.is_none()));
        let skip = self.pairs.len().saturating_sub(keep);
        self.pairs.iter().skip(skip).cloned().chain(live).collect()
    }

    /// Final words of a stream so far, the live line included.
    pub fn total(&self, stream: Stream) -> usize {
        let (src, dst) = self.live(false);
        match stream {
            Stream::Src => self.at_src + words(&src).len(),
            Stream::Dst => self.at_dst + words(&dst).len(),
        }
    }

    /// Speech in the target language not final yet (`same_partial`), which a final-only view shows faint.
    pub fn same_tail(&self) -> &str {
        strip(&self.same_partial)
    }

    /// Something is being recognized or translated that is not final yet.
    pub fn hearing(&self) -> bool {
        !strip(&self.partial).is_empty() || !strip(&self.src_partial).is_empty()
    }

    pub fn empty(&self, partials: bool) -> bool {
        self.lines(0, partials).is_empty()
    }

    pub fn clear(&mut self) {
        self.pairs.clear();
        self.src_done.clear();
        self.done_spk.clear();
        self.new_connection();
        self.partial.clear();
        self.src_partial.clear();
        self.same_partial.clear();
        self.at_src = 0;
        self.at_dst = 0;
        self.src.flush();
        self.dst.flush();
    }
}

const SENTENCE_END: [char; 7] = ['.', '!', '?', '…', '。', '？', '！'];

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(is_space)
        .trim_end_matches(['"', '\'', ')', ']'])
        .ends_with(SENTENCE_END)
}

/// One turn of speech in the paragraph layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paragraph {
    pub speaker: Option<String>,
    pub src: String,
    pub dst: String,
    pub done: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    None,
    Src,
    Dst,
}

// The paragraph waiting for a late translation: still kept (by its running number), or already dropped from the
// kept ones, where Python's reference still takes the translation.
enum Waiting {
    Kept(u64),
    Dropped(Paragraph),
}

/// The "paragraph" layout: each turn of speech one flowing paragraph, the translation as one text. A paragraph
/// ends when the speaker changes, at the endpoint, or at a pause where its text ends a sentence; a long talk
/// with no pause is cut past `MAX_CHARS` at a sentence end.
pub struct Paragraphs {
    paras: VecDeque<Paragraph>,
    // Running number of `paras[0]`.
    first: u64,
    speaker: Option<String>,
    speakers: BTreeSet<String>,
    phase: Phase,
    src_part: String,
    same_part: String,
    updated: f64,
    // The previous speaker's paragraph whose translation had not come when the next speaker began; it takes that
    // translation until it ends a sentence, an original follows it, or an endpoint.
    waiting: Option<Waiting>,
    waiting_dst: bool,
    // Whose words the arriving translation is (`dst_speaker`).
    dst_spk: Option<String>,
}

impl Default for Paragraphs {
    fn default() -> Self {
        Self::new()
    }
}

impl Paragraphs {
    /// Paragraphs kept.
    pub const KEEP: usize = 8;
    /// A paragraph with no pause is cut past this many characters, at a sentence end.
    pub const MAX_CHARS: usize = 600;

    pub fn new() -> Self {
        Self {
            paras: VecDeque::new(),
            first: 0,
            speaker: None,
            speakers: BTreeSet::new(),
            phase: Phase::None,
            src_part: String::new(),
            same_part: String::new(),
            updated: 0.0,
            waiting: None,
            waiting_dst: false,
            dst_spk: None,
        }
    }

    /// The kept paragraphs, oldest first.
    pub fn paras(&self) -> Vec<Paragraph> {
        self.paras.iter().cloned().collect()
    }

    /// The paragraph taking a late translation, with its index in `paras()` while it is still kept.
    pub fn waiting(&self) -> Option<(Option<usize>, Paragraph)> {
        match self.waiting.as_ref()? {
            Waiting::Kept(n) => {
                let at = (n - self.first) as usize;
                Some((Some(at), self.paras[at].clone()))
            }
            Waiting::Dropped(p) => Some((None, p.clone())),
        }
    }

    /// The unstable tail of the original.
    pub fn src_part(&self) -> &str {
        &self.src_part
    }

    /// The unstable tail of speech already in the target language.
    pub fn same_part(&self) -> &str {
        &self.same_part
    }

    pub fn speaker(&self) -> Option<&str> {
        self.speaker.as_deref()
    }

    /// The `now` of the last change `feed` counted, except a paragraph closed by a pause, as in Python.
    pub fn updated(&self) -> f64 {
        self.updated
    }

    fn current(&mut self) -> Option<&mut Paragraph> {
        self.paras.back_mut().filter(|p| !p.done)
    }

    fn open(&mut self) -> &mut Paragraph {
        if self.current().is_none() {
            self.paras.push_back(Paragraph {
                speaker: self.speaker.clone(),
                ..Paragraph::default()
            });
            if self.paras.len() > Self::KEEP {
                let dropped = self.paras.pop_front().expect("more than KEEP");
                if matches!(self.waiting, Some(Waiting::Kept(n)) if n == self.first) {
                    self.waiting = Some(Waiting::Dropped(dropped));
                }
                self.first += 1;
            }
        }
        self.paras.back_mut().expect("just opened")
    }

    fn close(&mut self) {
        if let Some(p) = self.current() {
            p.done = true;
        }
        self.phase = Phase::None;
    }

    fn waiting_mut(&mut self) -> Option<&mut Paragraph> {
        match self.waiting.as_mut()? {
            Waiting::Kept(n) => self.paras.get_mut((*n - self.first) as usize),
            Waiting::Dropped(p) => Some(p),
        }
    }

    /// Returns true when what should be shown changed.
    pub fn feed(&mut self, event: &Event, now: f64) -> bool {
        match event {
            Event::Speaker(s) => {
                if self.speaker.as_deref() != Some(s.as_str()) {
                    let phase = self.phase;
                    if let Some(p) = self.current()
                        && phase == Phase::Src
                        && !strip(&p.src).is_empty()
                    {
                        // its translation is still to come
                        self.waiting =
                            Some(Waiting::Kept(self.first + self.paras.len() as u64 - 1));
                        self.waiting_dst = false;
                    }
                    self.close();
                    self.speaker = Some(s.clone());
                    self.speakers.insert(s.clone());
                }
                return false;
            }
            Event::DstSpeaker(s) => {
                self.dst_spk = Some(s.clone());
                if self
                    .waiting_mut()
                    .is_some_and(|w| w.speaker.as_deref() != Some(s.as_str()))
                {
                    // the next speaker's translation: the previous one's is complete
                    self.waiting = None;
                }
                return false;
            }
            Event::Dst(text) if self.waiting.is_some() => {
                self.waiting_dst = true;
                let guess = self.dst_spk.is_none();
                let w = self.waiting_mut().expect("waiting");
                w.dst.push_str(text);
                // whose translation it is, when Soniox tells (dst_speaker): until the next speaker's begins;
                // otherwise a guess: until it ends a sentence
                if guess && ends_sentence(&w.dst) {
                    self.waiting = None;
                }
            }
            Event::Src(text) => {
                if self.waiting.is_some() && self.waiting_dst && self.dst_spk.is_none() {
                    self.waiting = None; // an original after its translation: that translation is complete
                }
                self.open().src.push_str(text);
                self.phase = Phase::Src;
            }
            Event::Dst(text) | Event::Same(text) => {
                let p = self.open();
                p.dst.push_str(text);
                let cut = matches!(event, Event::Same(_))
                    && p.dst.chars().count() > Self::MAX_CHARS
                    && ends_sentence(&p.dst);
                self.phase = Phase::Dst;
                if cut {
                    self.close();
                }
            }
            Event::SrcPartial(text) => self.src_part = text.clone(),
            Event::SamePartial(text) => self.same_part = text.clone(),
            Event::Pause(_) => {
                // a segment's translation still to come: no paragraph ends here
                if self.phase != Phase::Dst {
                    return false;
                }
                let Some(p) = self.current() else {
                    return false;
                };
                let text = if p.dst.is_empty() { &p.src } else { &p.dst };
                if ends_sentence(text) || p.dst.chars().count() > Self::MAX_CHARS {
                    self.close();
                    return true;
                }
                return false;
            }
            Event::Endpoint => {
                self.close();
                self.waiting = None;
                self.src_part.clear();
                self.same_part.clear();
            }
            _ => return false,
        }
        self.updated = now;
        true
    }

    pub fn labelled(&self) -> bool {
        self.speakers.len() > 1
    }

    pub fn empty(&self) -> bool {
        !self
            .paras
            .iter()
            .any(|p| !p.src.is_empty() || !p.dst.is_empty())
            && strip(&self.same_part).is_empty()
    }

    /// Soniox numbers speakers anew: forget who was heard (paragraphs keep their labels).
    pub fn new_connection(&mut self) {
        self.close();
        self.waiting = None;
        self.dst_spk = None;
        self.speaker = None;
        self.speakers.clear();
    }

    pub fn clear(&mut self) {
        self.first += self.paras.len() as u64;
        self.paras.clear();
        self.new_connection();
        self.src_part.clear();
        self.same_part.clear();
    }
}
