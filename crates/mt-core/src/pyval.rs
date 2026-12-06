//! Python's rules for values `json.loads` gives: truthiness, `int()`, `float()`, `str()`, `isinstance(x, (int, float))`,
//! int and float arithmetic and comparison, and the float `sum()` of Python 3.12.

use std::cmp::Ordering;

use crate::events::py_float_repr;
use crate::pyjson::{Json, code_points};
use crate::settings::PyError;

/// A Python `int` (within `i128`) or `float`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Num {
    Int(i128),
    Float(f64),
}

impl Num {
    pub(crate) fn float(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }

    pub(crate) fn truthy(self) -> bool {
        match self {
            Num::Int(i) => i != 0,
            Num::Float(f) => f != 0.0,
        }
    }

    pub(crate) fn json(self) -> Json {
        match self {
            Num::Int(i) => int_json(i),
            Num::Float(f) => Json::Float(f),
        }
    }

    pub(crate) fn add(self, o: Num) -> Result<Num, PyError> {
        match (self, o) {
            (Num::Int(a), Num::Int(b)) => {
                a.checked_add(b).map(Num::Int).ok_or(PyError::Unsupported)
            }
            (a, b) => Ok(Num::Float(a.float() + b.float())),
        }
    }

    pub(crate) fn sub(self, o: Num) -> Result<Num, PyError> {
        match (self, o) {
            (Num::Int(a), Num::Int(b)) => {
                a.checked_sub(b).map(Num::Int).ok_or(PyError::Unsupported)
            }
            (a, b) => Ok(Num::Float(a.float() - b.float())),
        }
    }

    pub(crate) fn mul(self, o: Num) -> Result<Num, PyError> {
        match (self, o) {
            (Num::Int(a), Num::Int(b)) => {
                a.checked_mul(b).map(Num::Int).ok_or(PyError::Unsupported)
            }
            (a, b) => Ok(Num::Float(a.float() * b.float())),
        }
    }

    /// `a / b`, always a float; of two ints, their exact quotient correctly rounded, as Python divides them.
    pub(crate) fn div(self, o: Num) -> Result<f64, PyError> {
        match (self, o) {
            (_, Num::Int(0)) => Err(PyError::ZeroDivisionError),
            (_, Num::Float(0.0)) => Err(PyError::ZeroDivisionError),
            (Num::Int(a), Num::Int(b)) => Ok(int_div(a, b)),
            (a, b) => Ok(a.float() / b.float()),
        }
    }

    /// Python's exact comparison of ints and floats; `None` when a NaN is involved.
    pub(crate) fn cmp(self, o: Num) -> Option<Ordering> {
        match (self, o) {
            (Num::Int(a), Num::Int(b)) => Some(a.cmp(&b)),
            (Num::Float(a), Num::Float(b)) => a.partial_cmp(&b),
            (Num::Int(a), Num::Float(b)) => cmp_int_float(a, b),
            (Num::Float(a), Num::Int(b)) => cmp_int_float(b, a).map(Ordering::reverse),
        }
    }
}

// `a / b` correctly rounded: 55 significant bits of the quotient, the last one also set when anything is left over,
// so that the conversion to `f64` rounds as the exact quotient would.
fn int_div(a: i128, b: i128) -> f64 {
    let negative = (a < 0) != (b < 0);
    let (a, b) = (a.unsigned_abs(), b.unsigned_abs());
    if a == 0 {
        return if negative { -0.0 } else { 0.0 };
    }
    let bits = |q: u128| 128 - q.leading_zeros();
    let (mut q, mut r) = (a / b, a % b);
    let mut scale = 0i32;
    if bits(q) >= 55 {
        let shift = bits(q) - 55;
        let dropped = q & ((1u128 << shift) - 1);
        q = (q >> shift) | u128::from(dropped != 0 || r != 0);
        scale = shift as i32;
    } else {
        while bits(q) < 55 {
            r <<= 1;
            q = (q << 1) | u128::from(r >= b);
            if r >= b {
                r -= b;
            }
            scale -= 1;
        }
        q |= u128::from(r != 0);
    }
    let f = q as f64 * 2f64.powi(scale);
    if negative { -f } else { f }
}

fn cmp_int_float(i: i128, f: f64) -> Option<Ordering> {
    if f.is_nan() {
        return None;
    }
    if f >= 2f64.powi(127) {
        return Some(Ordering::Less);
    }
    if f < -(2f64.powi(127)) {
        return Some(Ordering::Greater);
    }
    let t = f.trunc();
    Some(
        i.cmp(&(t as i128))
            .then(0f64.partial_cmp(&(f - t)).expect("finite")),
    )
}

pub(crate) fn int_json(i: i128) -> Json {
    i64::try_from(i).map_or_else(|_| Json::BigInt(i.to_string()), Json::Int)
}

/// The number a JSON number is, `isinstance(v, (int, float))` (a bool counts, as 0 or 1); `None` for other values.
pub(crate) fn number(v: &Json) -> Option<Result<Num, PyError>> {
    match v {
        Json::Bool(b) => Some(Ok(Num::Int(i128::from(*b)))),
        Json::Int(i) => Some(Ok(Num::Int(i128::from(*i)))),
        Json::BigInt(d) => Some(d.parse().map(Num::Int).map_err(|_| PyError::Unsupported)),
        Json::Float(f) => Some(Ok(Num::Float(*f))),
        _ => None,
    }
}

pub(crate) fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Int(i) => *i != 0,
        Json::BigInt(_) => true,
        Json::Float(f) => *f != 0.0,
        Json::Str(s) => !s.is_empty(),
        Json::List(items) => !items.is_empty(),
        Json::Object(entries) => !entries.is_empty(),
    }
}

/// `int(v)`.
pub(crate) fn int(v: &Json) -> Result<i128, PyError> {
    match v {
        Json::Float(f) if f.is_nan() => Err(PyError::ValueError),
        Json::Float(f) if f.is_infinite() => Err(PyError::OverflowError),
        Json::Float(f) => {
            let t = f.trunc();
            if t.abs() >= 2f64.powi(127) {
                Err(PyError::Unsupported)
            } else {
                Ok(t as i128)
            }
        }
        Json::Str(s) => int_of_str(s),
        Json::Null | Json::List(_) | Json::Object(_) => Err(PyError::TypeError),
        v => match number(v).expect("an int") {
            Ok(Num::Int(i)) => Ok(i),
            Ok(Num::Float(_)) => unreachable!("floats are matched above"),
            Err(e) => Err(e),
        },
    }
}

/// `int(v or 0)`.
pub(crate) fn int_or_zero(v: Option<&Json>) -> Result<i128, PyError> {
    match v {
        Some(v) if truthy(v) => int(v),
        _ => Ok(0),
    }
}

/// `usage._int`: `int(v or 0)`, 0 where that raises `TypeError` or `ValueError`.
pub(crate) fn int_lenient(v: Option<&Json>) -> Result<i128, PyError> {
    match int_or_zero(v) {
        Err(PyError::TypeError | PyError::ValueError) => Ok(0),
        r => r,
    }
}

/// `float(v)`.
pub(crate) fn float(v: &Json) -> Result<f64, PyError> {
    match v {
        Json::Null | Json::List(_) | Json::Object(_) => Err(PyError::TypeError),
        Json::Str(s) => float_of_str(s),
        Json::BigInt(d) => {
            let f: f64 = d.parse().expect("an integer literal");
            if f.is_finite() {
                Ok(f)
            } else {
                Err(PyError::OverflowError)
            }
        }
        v => number(v).expect("a number").map(Num::float),
    }
}

/// `float(v or 0)`.
pub(crate) fn float_or_zero(v: Option<&Json>) -> Result<f64, PyError> {
    match v {
        Some(v) if truthy(v) => float(v),
        _ => Ok(0.0),
    }
}

/// `str(v)`: a string, or a container's `repr` (`[...]`, `{...}`), which this port does not spell.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PyStr {
    Str(String),
    Container,
}

/// `str(v)`, a string in `pyjson`'s spelling.
pub(crate) fn str_of(v: &Json) -> PyStr {
    PyStr::Str(match v {
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        Json::Int(i) => i.to_string(),
        Json::BigInt(d) => d.clone(),
        Json::Float(f) => float_str(*f),
        Json::Str(s) => s.clone(),
        Json::List(_) | Json::Object(_) => return PyStr::Container,
    })
}

/// `str(f)` (`repr`): `nan`, `inf`, `-inf` where JSON writes `NaN`, `Infinity`, `-Infinity`.
pub(crate) fn float_str(f: f64) -> String {
    match f {
        f if f.is_nan() => "nan".into(),
        f if f.is_infinite() => if f > 0.0 { "inf" } else { "-inf" }.into(),
        f => py_float_repr(f),
    }
}

/// Python's `str.isspace`, Unicode 15.0.
pub(crate) fn is_py_space(c: u32) -> bool {
    matches!(
        c,
        0x9..=0xd | 0x1c..=0x20 | 0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000
    )
}

// The zero of each run of ten decimal digits (`unicodedata.decimal`) in Python's Unicode 15.0.
const DECIMAL_ZEROS: [u32; 68] = [
    0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
    0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
    0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10,
    0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0, 0x11650,
    0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x11f50, 0x16a60, 0x16ac0,
    0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950,
    0x1fbf0,
];

// `_PyUnicode_TransformDecimalAndSpaceToASCII`: below 127 kept as is (so U+001C..U+001F stay, and the number
// parsers refuse them), other spaces to ' ', decimal digits to ASCII, anything else to '?' (which no parser accepts).
fn to_ascii(s: &str) -> Vec<u8> {
    code_points(s)
        .map(|c| {
            if c < 127 {
                c as u8
            } else if is_py_space(c) {
                b' '
            } else if let Some(z) = DECIMAL_ZEROS.iter().find(|&&z| (z..z + 10).contains(&c)) {
                b'0' + (c - z) as u8
            } else {
                b'?'
            }
        })
        .collect()
}

fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

// Python 3.12's `sys.get_int_max_str_digits()`.
const MAX_INT_DIGITS: usize = 4300;

/// `int(s)` for a `str`.
fn int_of_str(s: &str) -> Result<i128, PyError> {
    let b = to_ascii(s);
    let mut i = 0;
    while i < b.len() && is_c_space(b[i]) {
        i += 1;
    }
    let negative = match b.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut digits = String::new();
    let mut prev = b'_';
    while let Some(&c) = b.get(i) {
        match c {
            b'0'..=b'9' => digits.push(c as char),
            b'_' if prev != b'_' => {}
            _ => break,
        }
        prev = c;
        i += 1;
    }
    if digits.is_empty() || prev == b'_' {
        return Err(PyError::ValueError);
    }
    while i < b.len() && is_c_space(b[i]) {
        i += 1;
    }
    if i != b.len() || digits.len() > MAX_INT_DIGITS {
        return Err(PyError::ValueError);
    }
    let value: i128 = digits.parse().map_err(|_| PyError::Unsupported)?;
    Ok(if negative { -value } else { value })
}

/// `float(s)` for a `str`.
fn float_of_str(s: &str) -> Result<f64, PyError> {
    let b = to_ascii(s);
    let mut kept = Vec::with_capacity(b.len());
    let mut prev = 0u8;
    for &c in &b {
        if c == b'_' {
            if !prev.is_ascii_digit() {
                return Err(PyError::ValueError);
            }
        } else {
            if prev == b'_' && !c.is_ascii_digit() {
                return Err(PyError::ValueError);
            }
            kept.push(c);
        }
        prev = c;
    }
    if prev == b'_' {
        return Err(PyError::ValueError);
    }
    let text = std::str::from_utf8(&kept).expect("ASCII");
    let text = text.trim_matches(|c: char| c.is_ascii() && is_c_space(c as u8));
    if !text
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
    {
        return Err(PyError::ValueError);
    }
    text.parse().map_err(|_| PyError::ValueError)
}

/// Python 3.12's `sum()` of floats from the integer start 0: the first float added to 0, then Neumaier's compensated
/// sum, its compensation added at the end only when it is non-zero and finite.
pub(crate) fn fsum(items: impl IntoIterator<Item = f64>) -> Num {
    let mut items = items.into_iter();
    let Some(first) = items.next() else {
        return Num::Int(0);
    };
    let mut f = 0.0 + first;
    let mut c = 0.0;
    for x in items {
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    Num::Float(f)
}
