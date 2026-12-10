//! Filler words and stammered repeats out of spoken text, ported from `mt/fillers.py`.
//!
//! The classes follow Python's `re` and `str`, not Rust's: Python's `\w` is exactly letters, numbers and `_`
//! (Rust's adds combining marks and drops `No` such as `½`), `str.isdigit` adds the `No` digits to `Nd`,
//! `re.IGNORECASE` lets `i` match `İ` and `ı`, and whitespace is `str.isspace` (see `text`). Python 3.12 has
//! Unicode 15.0 tables, `std` and `regex` newer ones: the characters assigned or re-cased since are listed and
//! treated as Python treats them (unassigned: no word, no digit, no case; re-cased: case kept).

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::text::{SPACE, is_space, strip};

/// Characters assigned after Unicode 15.0 that the Rust tables give a letter, digit or case; Python 3.12 has
/// them unassigned. Found by comparing every code point under Python 3.12, Rust 1.100 and `regex` 1.13.
macro_rules! newer {
    () => {
        r"\x{558}\x{58B}-\x{58C}\x{1C89}-\x{1C8A}\x{209D}-\x{209F}\x{A7CB}-\x{A7CF}\x{A7D2}\x{A7D4}\x{A7DA}-\x{A7DD}\x{A7E2}\x{A7F1}\x{AB6C}-\x{AB6D}\x{105C0}-\x{105F3}\x{107BB}-\x{107BF}\x{10D40}-\x{10D65}\x{10D6F}-\x{10D85}\x{10EC2}-\x{10EC4}\x{11380}-\x{11389}\x{1138B}\x{1138E}\x{11390}-\x{113B5}\x{113B7}\x{113D1}\x{113D3}\x{116D0}-\x{116E3}\x{11BC0}-\x{11BE0}\x{11BF0}-\x{11BF9}\x{13460}-\x{143FA}\x{16100}-\x{1611D}\x{16130}-\x{16139}\x{16D40}-\x{16D6C}\x{16D70}-\x{16D79}\x{16EA0}-\x{16EB8}\x{16EBB}-\x{16ED3}\x{18CFF}\x{1CCF0}-\x{1CCF9}\x{1D6A6}\x{1DF1F}-\x{1DF24}\x{1DF2B}-\x{1DF7F}\x{1DF90}-\x{1DF96}\x{1DFCD}-\x{1DFFF}\x{1E5D0}-\x{1E5ED}\x{1E5F0}-\x{1E5FA}\x{2EBF0}-\x{2EE5D}"
    };
}
/// Letters given an uppercase after Unicode 15.0: Python's `upper` keeps them. (U+0295 is also lowercase to
/// Python only; keeping its case here makes that difference invisible.)
const RECASED: [char; 9] = [
    '\u{19B}', '\u{264}', '\u{277}', '\u{27C}', '\u{295}', '\u{A7D3}', '\u{A7D5}', '\u{AB4B}',
    '\u{AB4C}',
];

/// Python's `[^\W_]` (letters and numbers), as a class.
pub(crate) const ALNUM: &str = concat!(r"[[\p{L}\p{N}]--[", newer!(), "]]");
/// Python's `\w`: letters, numbers and `_`, as a class.
const WORD: &str = concat!(r"[[\p{L}\p{N}_]--[", newer!(), "]]");
/// Python's `str.isdigit`, as a class: `Nd` plus the `No` characters whose Numeric_Type is Digit.
const DIGIT: &str = concat!(
    r"[[\p{Nd}\x{B2}\x{B3}\x{B9}\x{1369}-\x{1371}\x{19DA}\x{2070}\x{2074}-\x{2079}\x{2080}-\x{2089}\x{2460}-\x{2468}\x{2474}-\x{247C}\x{2488}-\x{2490}\x{24EA}\x{24F5}-\x{24FD}\x{24FF}\x{2776}-\x{277E}\x{2780}-\x{2788}\x{278A}-\x{2792}\x{10A40}-\x{10A43}\x{10E60}-\x{10E68}\x{11052}-\x{1105A}\x{1F100}-\x{1F10A}]--[",
    newer!(),
    "]]"
);
/// "kiểu như" as Python's `re.IGNORECASE` matches it, every case variant spelled out.
const KIEU_NHU: &str = r"[kK\x{212A}][iIİı][ểỂ][uU] [nN][hH][ưƯ]";

const FILLERS: [&str; 20] = [
    "um", "umm", "uh", "uhh", "uhm", "erm", "er", "hmm", "hm", "mm", "mmm", "mhm", "mm-hmm",
    "uh-huh", "uh-uh", "ờ", "ừm", "ờm", "ơ", "hừm",
];
const BACKCHANNEL: [&str; 8] = ["ừ", "ờ", "à", "vâng", "ừ ừ", "vâng vâng", "à à", "ờ ờ"];
const CUT_OFF: [&str; 5] = ["—", "–", "-", "…", "..."];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"\A([^{WORD}]*)([{WORD}'’-]*{WORD}|{WORD})?([^{WORD}]*)\z"
    ))
});
static END: LazyLock<Regex> = LazyLock::new(|| re(r"[.!?…]"));
static TRAIL_SEP: LazyLock<Regex> = LazyLock::new(|| re(r"[,;:]+\z"));
static KIEU_NHU_MID: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r",[{SPACE}]*{KIEU_NHU}[{SPACE}]*,")));
static KIEU_NHU_END: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r",[{SPACE}]*{KIEU_NHU}[{SPACE}]*,[{SPACE}]*\z")));
static KIEU_NHU_HEAD: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"(\A|[.!?…][{SPACE}]+){KIEU_NHU}[{SPACE}]*,[{SPACE}]*({WORD})"
    ))
});
static SPACE_BEFORE_PUNCT: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"[{SPACE}]+([,.!?…;:])")));
static COMMAS: LazyLock<Regex> = LazyLock::new(|| re(&format!(r",(?:[{SPACE}]*,)+")));
static LEADING_SEP: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"\A[{SPACE},;:]+")));
static COMMA_BEFORE_END: LazyLock<Regex> = LazyLock::new(|| re(&format!(r",[{SPACE}]*([.!?…])")));
static ANY_WORD: LazyLock<Regex> = LazyLock::new(|| re(WORD));
static ALL_DIGITS: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"\A{DIGIT}+\z")));
/// Python's `[\W_]`.
static NOT_WORD: LazyLock<Regex> = LazyLock::new(|| re(&format!("[^{ALNUM}]+")));
static NEWER: LazyLock<Regex> = LazyLock::new(|| re(concat!(r"\A[", newer!(), r"]\z")));
/// Case_Ignorable as Python 3.12 has it: `regex` adds marks assigned since Unicode 15.0, and U+1171E stopped being one.
static CASE_IGNORABLE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\A[[\p{Case_Ignorable}--[\x{897}\x{10D4E}\x{10D69}-\x{10D6D}\x{10D6F}\x{10EFC}\x{113BB}-\x{113C0}\x{113CE}\x{113D0}\x{113D2}\x{113E1}-\x{113E2}\x{11F5A}\x{1611E}-\x{16129}\x{1612D}-\x{1612F}\x{16D40}-\x{16D42}\x{16D6B}-\x{16D6C}\x{1E5EE}-\x{1E5EF}]]\x{1171E}]\z",
    )
});
/// Cased as Python 3.12 has it: `regex` adds letters assigned since Unicode 15.0.
static CASED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\A[\p{Cased}--[\x{1C89}-\x{1C8A}\x{A7CB}-\x{A7CD}\x{A7DA}-\x{A7DC}\x{10D50}-\x{10D65}\x{10D70}-\x{10D85}]]\z",
    )
});

struct Tok {
    lead: String,
    word: String,
    trail: String,
}

fn split(text: &str) -> Vec<Tok> {
    text.split(is_space)
        .filter(|raw| !raw.is_empty())
        .map(|raw| match TOKEN.captures(raw) {
            Some(c) => Tok {
                lead: c[1].to_owned(),
                word: c.get(2).map_or("", |m| m.as_str()).to_owned(),
                trail: c[3].to_owned(),
            },
            None => Tok {
                lead: String::new(),
                word: raw.to_owned(),
                trail: String::new(),
            },
        })
        .collect()
}

pub(crate) fn newer(c: char) -> bool {
    is(&NEWER, c)
}

fn is(class: &Regex, c: char) -> bool {
    class.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Python's final-sigma rule (`handle_capital_sigma`): a cased character before, skipping case-ignorable ones, and
/// none after.
fn final_sigma(chars: &[char], i: usize) -> bool {
    let before = chars[..i].iter().rev().find(|&&c| !is(&CASE_IGNORABLE, c));
    let after = chars[i + 1..].iter().find(|&&c| !is(&CASE_IGNORABLE, c));
    before.is_some_and(|&c| is(&CASED, c)) && !after.is_some_and(|&c| is(&CASED, c))
}

/// Python's `str.lower`, character by character so that the Unicode 15.0 exceptions and Python's sigma rule
/// apply, not the newer tables `str::to_lowercase` would use.
pub(crate) fn lower(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == 'Σ' {
            out.push(if final_sigma(&chars, i) { 'ς' } else { 'σ' });
        } else if newer(c) {
            out.push(c);
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

fn core(tok: &Tok) -> String {
    lower(&tok.word).replace('’', "'")
}

fn upper_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) if newer(first) || RECASED.contains(&first) => s.to_owned(),
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn starts_upper(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_uppercase() && !newer(c))
}

fn starts_lower(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_lowercase() && !newer(c))
}

fn starts_sentence(toks: &[Tok], i: usize) -> bool {
    i == 0 || END.is_match(&toks[i - 1].trail)
}

/// Removes `toks[i..i + n]`; a sentence end they carried goes to the word before, and a capital at a sentence
/// start goes to the word after.
fn remove(toks: &mut Vec<Tok>, i: usize, n: usize, keep_trail: bool) {
    let gone: Vec<Tok> = toks.drain(i..i + n).collect();
    let last = &gone[n - 1].trail;
    if keep_trail && END.is_match(last) && i > 0 {
        let prev = &mut toks[i - 1].trail;
        *prev = TRAIL_SEP.replace(prev, "").into_owned()
            + last.trim_matches(|c| matches!(c, ',' | ';' | ':' | ' '));
    }
    if i < toks.len() && starts_upper(&gone[0].word) && starts_sentence(toks, i) {
        toks[i].word = upper_first(&toks[i].word);
    }
    if i < toks.len() && !gone[0].lead.is_empty() && toks[i].lead.is_empty() {
        toks[i].lead = gone[0].lead.clone();
    }
}

/// Python's `,\s*kiểu như\s*,(?=\s*\S)` removed: the lookahead only asks that something other than whitespace
/// follows, and a match it rejects ends at the text's last comma, so no other match hides inside it.
fn drop_kieu_nhu_mid(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in KIEU_NHU_MID.find_iter(text) {
        if text[m.end()..].chars().any(|c| !is_space(c)) {
            out.push_str(&text[last..m.start()]);
            last = m.end();
        }
    }
    out.push_str(&text[last..]);
    out
}

fn phrases(text: &str) -> String {
    let text = KIEU_NHU_END.replace_all(text, ",");
    let text = drop_kieu_nhu_mid(&text);
    KIEU_NHU_HEAD
        .replace_all(&text, |c: &Captures| {
            format!("{}{}", &c[1], upper_first(&c[2]))
        })
        .into_owned()
}

fn tidy(text: &str, repeats: bool) -> String {
    let mut toks = split(&phrases(text));
    let mut i = 0;
    while i < toks.len() {
        if FILLERS.contains(&core(&toks[i]).as_str()) {
            remove(&mut toks, i, 1, true);
        } else {
            i += 1;
        }
    }
    let mut changed = repeats;
    while changed {
        changed = false;
        for n in [4, 3, 2, 1] {
            let mut i = 0;
            while i + 2 * n <= toks.len() {
                let same = (0..n).all(|k| {
                    let a = core(&toks[i + k]);
                    !a.is_empty() && a == core(&toks[i + n + k])
                });
                let last = &toks[i + n - 1].trail;
                if same
                    && !END.is_match(last)
                    && (n > 1 || last.contains(','))
                    && !ALL_DIGITS.is_match(&toks[i].word)
                {
                    remove(&mut toks, i, n, false);
                    changed = true;
                } else {
                    i += 1;
                }
            }
        }
    }
    let out = toks
        .iter()
        .map(|t| format!("{}{}{}", t.lead, t.word, t.trail))
        .collect::<Vec<_>>()
        .join(" ");
    let out = SPACE_BEFORE_PUNCT.replace_all(&out, "${1}");
    let out = COMMAS.replace_all(&out, ",");
    let out = LEADING_SEP.replace_all(&out, "");
    let mut out = COMMA_BEFORE_END.replace_all(&out, "${1}").into_owned();
    if !ANY_WORD.is_match(&out) {
        return String::new();
    }
    if starts_upper(strip(text)) && starts_lower(&out) {
        out = upper_first(&out);
    }
    strip(&out).to_owned()
}

/// Fillers and stammered repeats out (the transcript, the voice).
pub fn clean(text: &str) -> String {
    tidy(text, true)
}

/// Filler words out, repeats kept (live captions); "" when nothing but fillers is left.
pub fn live(text: &str) -> String {
    if strip(text).is_empty() {
        text.to_owned()
    } else {
        tidy(text, false)
    }
}

/// The whole sentence is only an answer ("Ừ."): kept on screen, not read out.
pub fn backchannel(sentence: &str) -> bool {
    let lowered = lower(sentence);
    let key = NOT_WORD.replace_all(&lowered, " ");
    BACKCHANNEL.contains(&strip(&key))
}

/// Cut-off fragments ("Let me—") already read within a window, so the voice reads each once.
pub struct Repeats {
    window: f64,
    max_words: usize,
    seen: Vec<(String, f64)>,
}

impl Repeats {
    pub fn new(window: f64, max_words: usize) -> Self {
        Self {
            window,
            max_words,
            seen: Vec::new(),
        }
    }

    /// True when this cut-off fragment was read within the window; otherwise it is remembered.
    pub fn again(&mut self, sentence: &str, now: f64) -> bool {
        let text = strip(sentence);
        let words = text.split(is_space).filter(|w| !w.is_empty()).count();
        if !CUT_OFF.iter().any(|end| text.ends_with(end)) || words > self.max_words {
            return false;
        }
        let key = strip(&NOT_WORD.replace_all(&lower(text), " ")).to_owned();
        self.seen.retain(|(_, t)| now - t <= self.window);
        if self.seen.iter().any(|(k, _)| *k == key) {
            return true;
        }
        self.seen.push((key, now));
        false
    }
}

impl Default for Repeats {
    fn default() -> Self {
        Self::new(6.0, 6)
    }
}
