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
