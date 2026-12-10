//! Sentence segmentation for streamed text, ported from `mt/text.py`.
//!
//! Whitespace means Python's `str.isspace`: Unicode White_Space plus U+001C..U+001F, which Rust's `\s` and
//! `trim()` leave out. Lengths count code points, as Python does; cut indices are bytes, which equal Python's
//! `cut + 1` only because the found character (',' or ' ') is one byte.

use std::sync::LazyLock;

use regex::Regex;

/// Python's `\s` inside a character class.
pub(crate) const SPACE: &str = r"\s\x1C-\x1F";
/// Kana, CJK ideographs and Hangul syllables: each character is one word.
pub(crate) const CJK: &str = r"\x{3040}-\x{30FF}\x{3400}-\x{9FFF}\x{AC00}-\x{D7AF}";

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"[{SPACE}]*(?:[{CJK}]|[^{SPACE}{CJK}]+)")).unwrap());
static END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r#"[.!?…]+["')\]]*[{SPACE}]+"#)).unwrap());
static TAIL_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r#"[.!?…]+["')\]]*[{SPACE}]*\z"#)).unwrap());

/// Python's `str.isspace` for one character.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1C'..='\x1F').contains(&c)
}

/// Python's `str.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

// `noteswin._MARKER`: a list marker at a line's start ("- ", "• ", "1. ", "2) ").
static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^[{SPACE}]*(?:[-*•–+>]+|\d{{1,3}}[.)])[{SPACE}]+"
    ))
    .unwrap()
});

/// A notes line as it is read into the meeting (`noteswin.note_entry`'s `src`): stripped, without its list marker.
pub fn note_text(line: &str) -> String {
    let text = strip(line);
    let bare = MARKER.replace(text, "");
    match strip(&bare) {
        "" => text.to_string(),
        bare => bare.to_string(),
    }
}

/// Python's `str.casefold()` (Python 3.12, Unicode 15.0): full case folding, without `lower`'s final-sigma rule.
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c as u32 {
            // Cherokee folds to its capitals: the capitals stay, the small letters go up
            0x13A0..=0x13F5 => out.push(c),
            n @ 0xAB70..=0xABBF => out.push(char::from_u32(n - 0xAB70 + 0x13A0).expect("Cherokee")),
            _ => match FOLD.binary_search_by_key(&c, |&(k, _)| k) {
                Ok(i) => out.push_str(FOLD[i].1),
                Err(_) if crate::fillers::newer(c) => out.push(c),
                Err(_) => out.extend(c.to_lowercase()),
            },
        }
    }
    out
}

// Every other character whose `casefold()` differs from its `lower()` in Python 3.12, sorted.
const FOLD: &[(char, &str)] = &[
    ('\u{b5}', "\u{3bc}"),
    ('\u{df}', "ss"),
    ('\u{149}', "\u{2bc}n"),
    ('\u{17f}', "s"),
    ('\u{1f0}', "j\u{30c}"),
    ('\u{345}', "\u{3b9}"),
    ('\u{390}', "\u{3b9}\u{308}\u{301}"),
    ('\u{3b0}', "\u{3c5}\u{308}\u{301}"),
    ('\u{3c2}', "\u{3c3}"),
    ('\u{3d0}', "\u{3b2}"),
    ('\u{3d1}', "\u{3b8}"),
    ('\u{3d5}', "\u{3c6}"),
    ('\u{3d6}', "\u{3c0}"),
    ('\u{3f0}', "\u{3ba}"),
    ('\u{3f1}', "\u{3c1}"),
    ('\u{3f5}', "\u{3b5}"),
    ('\u{587}', "\u{565}\u{582}"),
    ('\u{13f8}', "\u{13f0}"),
    ('\u{13f9}', "\u{13f1}"),
    ('\u{13fa}', "\u{13f2}"),
    ('\u{13fb}', "\u{13f3}"),
    ('\u{13fc}', "\u{13f4}"),
    ('\u{13fd}', "\u{13f5}"),
    ('\u{1c80}', "\u{432}"),
    ('\u{1c81}', "\u{434}"),
    ('\u{1c82}', "\u{43e}"),
    ('\u{1c83}', "\u{441}"),
    ('\u{1c84}', "\u{442}"),
    ('\u{1c85}', "\u{442}"),
    ('\u{1c86}', "\u{44a}"),
    ('\u{1c87}', "\u{463}"),
    ('\u{1c88}', "\u{a64b}"),
    ('\u{1e96}', "h\u{331}"),
    ('\u{1e97}', "t\u{308}"),
    ('\u{1e98}', "w\u{30a}"),
    ('\u{1e99}', "y\u{30a}"),
    ('\u{1e9a}', "a\u{2be}"),
    ('\u{1e9b}', "\u{1e61}"),
    ('\u{1e9e}', "ss"),
    ('\u{1f50}', "\u{3c5}\u{313}"),
    ('\u{1f52}', "\u{3c5}\u{313}\u{300}"),
    ('\u{1f54}', "\u{3c5}\u{313}\u{301}"),
    ('\u{1f56}', "\u{3c5}\u{313}\u{342}"),
    ('\u{1f80}', "\u{1f00}\u{3b9}"),
    ('\u{1f81}', "\u{1f01}\u{3b9}"),
    ('\u{1f82}', "\u{1f02}\u{3b9}"),
    ('\u{1f83}', "\u{1f03}\u{3b9}"),
    ('\u{1f84}', "\u{1f04}\u{3b9}"),
    ('\u{1f85}', "\u{1f05}\u{3b9}"),
    ('\u{1f86}', "\u{1f06}\u{3b9}"),
    ('\u{1f87}', "\u{1f07}\u{3b9}"),
    ('\u{1f88}', "\u{1f00}\u{3b9}"),
    ('\u{1f89}', "\u{1f01}\u{3b9}"),
    ('\u{1f8a}', "\u{1f02}\u{3b9}"),
    ('\u{1f8b}', "\u{1f03}\u{3b9}"),
    ('\u{1f8c}', "\u{1f04}\u{3b9}"),
    ('\u{1f8d}', "\u{1f05}\u{3b9}"),
    ('\u{1f8e}', "\u{1f06}\u{3b9}"),
    ('\u{1f8f}', "\u{1f07}\u{3b9}"),
    ('\u{1f90}', "\u{1f20}\u{3b9}"),
    ('\u{1f91}', "\u{1f21}\u{3b9}"),
    ('\u{1f92}', "\u{1f22}\u{3b9}"),
    ('\u{1f93}', "\u{1f23}\u{3b9}"),
    ('\u{1f94}', "\u{1f24}\u{3b9}"),
    ('\u{1f95}', "\u{1f25}\u{3b9}"),
    ('\u{1f96}', "\u{1f26}\u{3b9}"),
    ('\u{1f97}', "\u{1f27}\u{3b9}"),
    ('\u{1f98}', "\u{1f20}\u{3b9}"),
    ('\u{1f99}', "\u{1f21}\u{3b9}"),
    ('\u{1f9a}', "\u{1f22}\u{3b9}"),
    ('\u{1f9b}', "\u{1f23}\u{3b9}"),
    ('\u{1f9c}', "\u{1f24}\u{3b9}"),
    ('\u{1f9d}', "\u{1f25}\u{3b9}"),
    ('\u{1f9e}', "\u{1f26}\u{3b9}"),
    ('\u{1f9f}', "\u{1f27}\u{3b9}"),
    ('\u{1fa0}', "\u{1f60}\u{3b9}"),
    ('\u{1fa1}', "\u{1f61}\u{3b9}"),
    ('\u{1fa2}', "\u{1f62}\u{3b9}"),
    ('\u{1fa3}', "\u{1f63}\u{3b9}"),
    ('\u{1fa4}', "\u{1f64}\u{3b9}"),
    ('\u{1fa5}', "\u{1f65}\u{3b9}"),
    ('\u{1fa6}', "\u{1f66}\u{3b9}"),
    ('\u{1fa7}', "\u{1f67}\u{3b9}"),
    ('\u{1fa8}', "\u{1f60}\u{3b9}"),
    ('\u{1fa9}', "\u{1f61}\u{3b9}"),
    ('\u{1faa}', "\u{1f62}\u{3b9}"),
    ('\u{1fab}', "\u{1f63}\u{3b9}"),
    ('\u{1fac}', "\u{1f64}\u{3b9}"),
    ('\u{1fad}', "\u{1f65}\u{3b9}"),
    ('\u{1fae}', "\u{1f66}\u{3b9}"),
    ('\u{1faf}', "\u{1f67}\u{3b9}"),
    ('\u{1fb2}', "\u{1f70}\u{3b9}"),
    ('\u{1fb3}', "\u{3b1}\u{3b9}"),
    ('\u{1fb4}', "\u{3ac}\u{3b9}"),
    ('\u{1fb6}', "\u{3b1}\u{342}"),
    ('\u{1fb7}', "\u{3b1}\u{342}\u{3b9}"),
    ('\u{1fbc}', "\u{3b1}\u{3b9}"),
    ('\u{1fbe}', "\u{3b9}"),
    ('\u{1fc2}', "\u{1f74}\u{3b9}"),
    ('\u{1fc3}', "\u{3b7}\u{3b9}"),
    ('\u{1fc4}', "\u{3ae}\u{3b9}"),
    ('\u{1fc6}', "\u{3b7}\u{342}"),
    ('\u{1fc7}', "\u{3b7}\u{342}\u{3b9}"),
    ('\u{1fcc}', "\u{3b7}\u{3b9}"),
    ('\u{1fd2}', "\u{3b9}\u{308}\u{300}"),
    ('\u{1fd3}', "\u{3b9}\u{308}\u{301}"),
    ('\u{1fd6}', "\u{3b9}\u{342}"),
    ('\u{1fd7}', "\u{3b9}\u{308}\u{342}"),
    ('\u{1fe2}', "\u{3c5}\u{308}\u{300}"),
    ('\u{1fe3}', "\u{3c5}\u{308}\u{301}"),
    ('\u{1fe4}', "\u{3c1}\u{313}"),
    ('\u{1fe6}', "\u{3c5}\u{342}"),
    ('\u{1fe7}', "\u{3c5}\u{308}\u{342}"),
    ('\u{1ff2}', "\u{1f7c}\u{3b9}"),
    ('\u{1ff3}', "\u{3c9}\u{3b9}"),
    ('\u{1ff4}', "\u{3ce}\u{3b9}"),
    ('\u{1ff6}', "\u{3c9}\u{342}"),
    ('\u{1ff7}', "\u{3c9}\u{342}\u{3b9}"),
    ('\u{1ffc}', "\u{3c9}\u{3b9}"),
    ('\u{fb00}', "ff"),
    ('\u{fb01}', "fi"),
    ('\u{fb02}', "fl"),
    ('\u{fb03}', "ffi"),
    ('\u{fb04}', "ffl"),
    ('\u{fb05}', "st"),
    ('\u{fb06}', "st"),
    ('\u{fb13}', "\u{574}\u{576}"),
    ('\u{fb14}', "\u{574}\u{565}"),
    ('\u{fb15}', "\u{574}\u{56b}"),
    ('\u{fb16}', "\u{57e}\u{576}"),
    ('\u{fb17}', "\u{574}\u{56d}"),
];

/// Words with their leading whitespace; joined, they give the text without its trailing whitespace.
pub fn words(text: &str) -> Vec<&str> {
    TOKEN.find_iter(text).map(|m| m.as_str()).collect()
}

/// Accumulates streamed text and releases complete sentences.
///
/// A sentence is released only once whitespace follows its end punctuation, so "3.5" arriving token by token is
/// never split; a run-on longer than `max_chars` is cut at its last ", " or space; `flush` releases the rest.
pub struct SentenceBuffer {
    pending: String,
    max_chars: usize,
}

impl SentenceBuffer {
    pub fn new(max_chars: usize) -> Self {
        Self {
            pending: String::new(),
            max_chars,
        }
    }

    pub fn push(&mut self, text: &str) -> Vec<String> {
        self.pending.push_str(text);
        let mut out = Vec::new();
        while let Some(m) = END.find(&self.pending) {
            out.push(strip(&self.pending[..m.end()]).to_owned());
            self.pending.drain(..m.end());
        }
        if self.pending.chars().count() > self.max_chars {
            // As in Python, a ", " at index 0 is found and cuts nothing; only a missing one falls back to a space.
            let cut = self.pending.rfind(", ").or_else(|| self.pending.rfind(' '));
            if let Some(cut) = cut.filter(|&c| c > 0) {
                out.push(strip(&self.pending[..=cut]).to_owned());
                self.pending.drain(..=cut);
            }
        }
        out.retain(|s| !s.is_empty());
        out
    }

    /// The pending text ends like a sentence; only the confirming whitespace is missing.
    pub fn at_sentence_end(&self) -> bool {
        TAIL_END.is_match(&self.pending)
    }

    pub fn flush(&mut self) -> Vec<String> {
        let s = strip(&std::mem::take(&mut self.pending)).to_owned();
        if s.is_empty() { Vec::new() } else { vec![s] }
    }

    /// Text received but not yet released as a sentence.
    pub fn pending(&self) -> &str {
        &self.pending
    }
}

/// Cuts text at sentence ends by the same rule as [`SentenceBuffer`] ("3.5" stays whole).
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    for m in END.find_iter(text) {
        parts.push(strip(&text[start..m.end()]));
        start = m.end();
    }
    parts.push(strip(&text[start..]));
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}
