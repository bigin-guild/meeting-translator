//! JSON as Python's `json` module reads and writes it: `json.loads` and
//! `json.dumps(v, ensure_ascii=False, indent=2)`, key order kept.

use crate::events::py_float_repr;

/// A value as `json.loads` gives it.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    /// An integer past `i64`, as its decimal digits (Python keeps it exactly).
    BigInt(String),
    Float(f64),
    /// A Python `str`; a lone surrogate it holds is kept as [`LONE`] followed by a private-use char.
    Str(String),
    List(Vec<Json>),
    /// Keys in document order; a repeated key keeps its first place and its last value, as a Python `dict`.
    Object(Vec<(String, Json)>),
}

/// The value under `key` of an object's entries.
pub fn get<'a>(entries: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// A Python `str` may hold a lone surrogate (`json.loads` keeps `"\udc80"`), a Rust `String` cannot. In a string
/// `loads` gives, a lone surrogate U+D800 + n is `LONE` followed by U+E000 + n, and a real `LONE` (a noncharacter,
/// kept for internal use) is `LONE` twice, so every Python string has exactly one spelling.
pub const LONE: char = '\u{FDD0}';

fn push_code(out: &mut String, c: u32) {
    match c {
        0xd800..=0xdfff => {
            out.push(LONE);
            out.push(char::from_u32(0xe000 + c - 0xd800).expect("a private-use char"));
        }
        _ => {
            let c = char::from_u32(c).expect("not a surrogate");
            out.push(c);
            if c == LONE {
                out.push(LONE);
            }
        }
    }
}

// The chars of a string as Python holds it: `Err(code)` for a lone surrogate.
fn decode(s: &str) -> impl Iterator<Item = Result<char, u32>> + '_ {
    let mut chars = s.chars().peekable();
    std::iter::from_fn(move || {
        let c = chars.next()?;
        if c != LONE {
            return Some(Ok(c));
        }
        match chars.peek().copied() {
            Some(LONE) => {
                chars.next();
                Some(Ok(LONE))
            }
            Some(p @ '\u{e000}'..='\u{e7ff}') => {
                chars.next();
                Some(Err(0xd800 + (p as u32 - 0xe000)))
            }
            _ => Some(Ok(LONE)),
        }
    })
}

/// The code points of a string in this spelling, a lone surrogate as itself.
pub fn code_points(s: &str) -> impl Iterator<Item = u32> + '_ {
    decode(s).map(|c| c.map_or_else(|lone| lone, u32::from))
}

/// A Rust string in this spelling (each U+FDD0 doubled), to put in a [`Json::Str`].
pub fn spell(s: &str) -> String {
    s.replace(LONE, "\u{FDD0}\u{FDD0}")
}

/// Whether any string or key in `v` holds a lone surrogate: Python's `save` then raises `UnicodeEncodeError`.
pub fn has_lone_surrogate(v: &Json) -> bool {
    let lone = |s: &str| decode(s).any(|c| c.is_err());
    let mut todo = vec![v];
    while let Some(v) = todo.pop() {
        match v {
            Json::Str(s) if lone(s) => return true,
            Json::List(items) => todo.extend(items),
            Json::Object(entries) => {
                for (k, item) in entries {
                    if lone(k) {
                        return true;
                    }
                    todo.push(item);
                }
            }
            _ => {}
        }
    }
    false
}

/// Why `loads` refused a text: what Python's `json.loads` raises `ValueError` for (`recursion` false), or its
/// `RecursionError` (true).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub pos: usize,
    pub msg: &'static str,
    pub recursion: bool,
}

// Python 3.12's `sys.get_int_max_str_digits()`: a longer integer literal raises `ValueError`.
const MAX_INT_DIGITS: usize = 4300;
/// The most containers Python 3.12's `json.loads` opens one inside another before `RecursionError` (measured:
/// 2997 parse, 2998 raise, called from plain Python code as `mt.settings.load` is).
pub const MAX_DEPTH: usize = 2997;

enum Frame {
    List(Vec<Json>),
    Object(Vec<(String, Json)>, String),
}

/// `json.loads(text)`, without recursion so that Python's whole depth fits any thread's stack.
pub fn loads(text: &str) -> Result<Json, JsonError> {
    let mut p = Parser { text, i: 0 };
    let mut stack: Vec<Frame> = vec![];
    p.ws();
    'value: loop {
        let mut v = match p.peek() {
            Some(open @ (b'{' | b'[')) => {
                if stack.len() == MAX_DEPTH {
                    return Err(JsonError {
                        recursion: true,
                        ..p.err("maximum recursion depth exceeded")
                    });
                }
                p.i += 1;
                p.ws();
                match (open, p.peek()) {
                    (b'{', Some(b'}')) => {
                        p.i += 1;
                        Json::Object(vec![])
                    }
                    (b'[', Some(b']')) => {
                        p.i += 1;
                        Json::List(vec![])
                    }
                    (b'{', _) => {
                        stack.push(Frame::Object(vec![], p.key()?));
                        continue 'value;
                    }
                    _ => {
                        stack.push(Frame::List(vec![]));
                        continue 'value;
                    }
                }
            }
            _ => p.scalar()?,
        };
        loop {
            p.ws();
            let close = match stack.last_mut() {
                None if p.i == text.len() => return Ok(v),
                None => return Err(p.err("Extra data")),
                Some(Frame::List(items)) => {
                    items.push(v);
                    b']'
                }
                Some(Frame::Object(entries, key)) => {
                    let key = std::mem::take(key);
                    match entries.iter_mut().find(|(k, _)| *k == key) {
                        Some(slot) => slot.1 = v,
                        None => entries.push((key, v)),
                    }
                    b'}'
                }
            };
            match p.peek() {
                Some(b',') => {
                    p.i += 1;
                    p.ws();
                    if let Some(Frame::Object(_, key)) = stack.last_mut() {
                        *key = p.key()?;
                    }
                    continue 'value;
                }
                Some(c) if c == close => {
                    p.i += 1;
                    v = match stack.pop() {
                        Some(Frame::List(items)) => Json::List(items),
                        Some(Frame::Object(entries, _)) => Json::Object(entries),
                        None => unreachable!("a frame was on the stack"),
                    };
                }
                _ => return Err(p.err("Expecting ',' delimiter")),
            }
        }
    }
}

struct Parser<'a> {
    text: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn err(&self, msg: &'static str) -> JsonError {
        JsonError {
            pos: self.i,
            msg,
            recursion: false,
        }
    }

    // An object key and its colon, up to the value.
    fn key(&mut self) -> Result<String, JsonError> {
        if self.peek() != Some(b'"') {
            return Err(self.err("Expecting property name enclosed in double quotes"));
        }
        let key = self.string()?;
        self.ws();
        if self.peek() != Some(b':') {
            return Err(self.err("Expecting ':' delimiter"));
        }
        self.i += 1;
        self.ws();
        Ok(key)
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn word(&mut self, w: &str) -> bool {
        let found = self.text[self.i..].starts_with(w);
        if found {
            self.i += w.len();
        }
        found
    }

    fn scalar(&mut self) -> Result<Json, JsonError> {
        match self.peek() {
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'n') if self.word("null") => Ok(Json::Null),
            Some(b't') if self.word("true") => Ok(Json::Bool(true)),
            Some(b'f') if self.word("false") => Ok(Json::Bool(false)),
            Some(b'N') if self.word("NaN") => Ok(Json::Float(f64::NAN)),
            Some(b'I') if self.word("Infinity") => Ok(Json::Float(f64::INFINITY)),
            Some(b'-') if self.word("-Infinity") => Ok(Json::Float(f64::NEG_INFINITY)),
            _ => self.number(),
        }
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.i;
        let b = self.text.as_bytes();
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => {
                self.i = start;
                return Err(self.err("Expecting value"));
            }
        }
        let int_end = self.i;
        if self.peek() == Some(b'.') && b.get(self.i + 1).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let mut j = self.i + 1;
            if matches!(b.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if b.get(j).is_some_and(u8::is_ascii_digit) {
                self.i = j;
                self.digits();
            }
        }
        let lit = &self.text[start..self.i];
        if self.i != int_end {
            return Ok(Json::Float(lit.parse().expect("a JSON float literal")));
        }
        if lit.trim_start_matches('-').len() > MAX_INT_DIGITS {
            return Err(self.err("Exceeds the limit (4300 digits) for integer string conversion"));
        }
        Ok(lit
            .parse::<i64>()
            .map_or_else(|_| Json::BigInt(lit.into()), Json::Int))
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let s = self.text.get(self.i..self.i + 4);
        match s.filter(|s| s.bytes().all(|c| c.is_ascii_hexdigit())) {
            Some(s) => {
                self.i += 4;
                Ok(u32::from_str_radix(s, 16).expect("four hex digits"))
            }
            None => Err(self.err("Invalid \\uXXXX escape")),
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let run = self.i;
            while matches!(self.peek(), Some(c) if c >= 0x20 && c != b'"' && c != b'\\') {
                self.i += 1;
            }
            let run = &self.text[run..self.i];
            if run.contains(LONE) {
                out.push_str(&run.replace(LONE, "\u{FDD0}\u{FDD0}"));
            } else {
                out.push_str(run);
            }
            match self.peek() {
                None => return Err(self.err("Unterminated string")),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let esc = self.peek();
                    self.i += 1;
                    match esc {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'b') => out.push('\u{8}'),
                        Some(b'f') => out.push('\u{c}'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'u') => push_code(&mut out, self.unicode_escape()?),
                        _ => {
                            self.i -= 1;
                            return Err(self.err("Invalid \\escape"));
                        }
                    }
                }
                Some(_) => return Err(self.err("Invalid control character")),
            }
        }
    }

    // A code point, or a lone surrogate as Python keeps it.
    fn unicode_escape(&mut self) -> Result<u32, JsonError> {
        let c = self.hex4()?;
        if (0xd800..0xdc00).contains(&c) && self.text[self.i..].starts_with("\\u") {
            let save = self.i;
            self.i += 2;
            if let Ok(low) = self.hex4()
                && (0xdc00..0xe000).contains(&low)
            {
                return Ok(0x10000 + ((c - 0xd800) << 10) + (low - 0xdc00));
            }
            self.i = save;
        }
        Ok(c)
    }
}

/// `json.dumps(v, ensure_ascii=False, indent=2)`, a lone surrogate written as its `\udXXX` escape (Python writes
/// it raw, which UTF-8 cannot encode).
pub fn dumps(v: &Json) -> String {
    let mut out = String::new();
    write(v, 0, &mut out);
    out
}

/// `json.dumps(v, ensure_ascii=False)`: one line, `", "` and `": "` between items, a lone surrogate as its escape.
pub fn dumps_compact(v: &Json) -> String {
    let mut out = String::new();
    write_compact(v, &mut out);
    out
}

fn write_compact(v: &Json, out: &mut String) {
    match v {
        Json::List(items) => {
            out.push('[');
            for (n, item) in items.iter().enumerate() {
                if n > 0 {
                    out.push_str(", ");
                }
                write_compact(item, out);
            }
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (n, (k, item)) in entries.iter().enumerate() {
                if n > 0 {
                    out.push_str(", ");
                }
                write_str(k, out);
                out.push_str(": ");
                write_compact(item, out);
            }
            out.push('}');
        }
        v => write(v, 0, out),
    }
}

fn write(v: &Json, level: usize, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Int(i) => out.push_str(&i.to_string()),
        Json::BigInt(d) => out.push_str(d),
        Json::Float(f) => out.push_str(&py_float_repr(*f)),
        Json::Str(s) => write_str(s, out),
        Json::List(items) if items.is_empty() => out.push_str("[]"),
        Json::Object(entries) if entries.is_empty() => out.push_str("{}"),
        Json::List(items) => {
            out.push('[');
            for (n, item) in items.iter().enumerate() {
                newline(out, level + 1, n > 0);
                write(item, level + 1, out);
            }
            newline(out, level, false);
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (n, (k, item)) in entries.iter().enumerate() {
                newline(out, level + 1, n > 0);
                write_str(k, out);
                out.push_str(": ");
                write(item, level + 1, out);
            }
            newline(out, level, false);
            out.push('}');
        }
    }
}

fn newline(out: &mut String, level: usize, comma: bool) {
    if comma {
        out.push(',');
    }
    out.push('\n');
    out.push_str(&"  ".repeat(level));
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in decode(s) {
        let c = match c {
            Ok(c) => c,
            Err(lone) => {
                out.push_str(&format!("\\u{lone:04x}"));
                continue;
            }
        };
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
