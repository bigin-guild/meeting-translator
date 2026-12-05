//! Estimated cost of the calls `usage` counts, from each provider's published prices (`mt/pricing.py`): the default
//! table, `prices.json` on top of it, and the cost and money strings.

use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};

use crate::pyjson::{self, Json, code_points};
use crate::pyval::{self, Num, PyStr};
use crate::settings::{self, Env, PyError, py_path};

pub const PRICES_DATE: &str = "2026-11-19";
pub const USD_VND: i64 = 26000;

// `DEFAULTS` as Python writes it: ints stay ints, floats keep their `.0`.
const DEFAULTS: &str = r#"{
  "anthropic": {
    "claude-opus-5-5": {"in": 4.0, "out": 20.0, "cache_read": 0.2},
    "claude-sonnet-5-5": {"in": 2.0, "out": 10.0, "cache_read": 0.1},
    "claude-haiku-5-5": {"in": 0.1, "out": 0.5, "cache_read": 0.01, "long": [100000, 5, 5]},
    "claude-fable-5-2": {"in": 8.0, "out": 40.0, "cache_read": 0.2},
    "claude-opus-5": {"in": 5.0, "out": 25.0},
    "claude-sonnet-5": {"in": 2.0, "out": 10.0},
    "claude-haiku-4-5": {"in": 1.0, "out": 5.0}
  },
  "openai": {
    "gpt-5": {"in": 1.25, "out": 10.0, "cache_read": 0.125},
    "gpt-5.6-luna": {"in": 0.2, "out": 1.2, "cache_read": 0.02, "long": [272000, 2, 1.5]},
    "gpt-5.6-terra": {"in": 2.0, "out": 12.0, "cache_read": 0.2, "long": [272000, 2, 1.5]}
  },
  "gemini": {
    "gemini-2.5-pro": {"in": 1.25, "out": 10.0, "cache_read": 0.125, "long": [200000, 2, 1.5]},
    "gemini-3.5-flash-lite": {"in": 0.3, "out": 2.5, "cache_read": 0.03}
  },
  "deepseek": {
    "deepseek-flash": {"in": 0.3, "out": 1.2, "cache_read": 0.006, "peak": {"utc": [[1, 4], [6, 10]], "offpeak": 0.5}},
    "deepseek-v4-flash": {"in": 0.3, "out": 1.2, "cache_read": 0.006, "peak": {"utc": [[1, 4], [6, 10]], "offpeak": 0.5}},
    "deepseek-v4-pro": {"in": 1.32, "out": 3.96, "cache_read": 0.044, "peak": {"utc": [[1, 4], [6, 10]], "offpeak": 0.5}}
  },
  "openrouter": {},
  "soniox": {
    "stt-rt-v6": {"audio_hour": 0.06, "out": 4.0},
    "tts-rt-v2": {"audio_hour": 0.7, "in": 4.0}
  }
}"#;

/// The built-in price table, `DEFAULTS`.
pub fn defaults() -> Json {
    pyjson::loads(DEFAULTS).expect("the default price table is JSON")
}

/// A provider's models and their price entries, in order.
pub type Models = Vec<(String, Json)>;

/// The price table and the USD to VND rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Prices {
    pub table: Vec<(String, Models)>,
    pub usd_vnd: Num,
}

impl Default for Prices {
    fn default() -> Self {
        let Json::Object(providers) = defaults() else {
            unreachable!("the default table is an object")
        };
        let table = providers
            .into_iter()
            .map(|(p, models)| match models {
                Json::Object(models) => (p, models),
                _ => unreachable!("each provider is an object"),
            })
            .collect();
        Prices {
            table,
            usd_vnd: Num::Int(i128::from(USD_VND)),
        }
    }
}

/// A local time without a zone, to the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl LocalTime {
    /// `isoformat(timespec="seconds")`.
    pub fn isoformat(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// The machine's time zone: how far east of UTC a local time without a zone is, in seconds.
pub trait Zone {
    fn utc_offset(&self, local: &LocalTime) -> Result<i64, PyError>;
}

// A name `str()` gives for an entry's provider or model.
enum Name<'a> {
    Str(&'a str),
    Container,
}

fn as_name(n: &Option<String>) -> Name<'_> {
    n.as_deref().map_or(Name::Container, Name::Str)
}

fn opens_container(key: &str) -> bool {
    key.starts_with('[') || key.starts_with('{')
}

impl Prices {
    /// The defaults with `prices.json` on top (a broken file is ignored: the defaults stay).
    pub fn load(path: &Path) -> Result<Prices, PyError> {
        let mut prices = Prices::default();
        let Ok(bytes) = std::fs::read(path) else {
            return Ok(prices);
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok(prices);
        };
        let data = match pyjson::loads(&text) {
            Ok(data) => data,
            Err(e) if e.recursion => return Err(PyError::RecursionError),
            Err(_) => return Ok(prices),
        };
        let Json::Object(data) = data else {
            return Ok(prices);
        };
        if let Some(Json::Object(overrides)) = pyjson::get(&data, "prices") {
            for (provider, models) in overrides {
                let Json::Object(models) = models else {
                    continue;
                };
                let slot = match prices.table.iter().position(|(p, _)| p == provider) {
                    Some(n) => &mut prices.table[n].1,
                    None => {
                        prices.table.push((provider.clone(), vec![]));
                        &mut prices.table.last_mut().expect("just pushed").1
                    }
                };
                for (model, entry) in models.iter().filter(|(_, v)| valid(v)) {
                    match slot.iter_mut().find(|(m, _)| m == model) {
                        Some(found) => found.1 = entry.clone(),
                        None => slot.push((model.clone(), entry.clone())),
                    }
                }
            }
        }
        match pyjson::get(&data, "usd_vnd") {
            Some(v @ Json::BigInt(d)) if !d.starts_with('-') => {
                prices.usd_vnd = Num::Float(pyval::float(v)?)
            }
            Some(Json::BigInt(_)) | None => {}
            Some(v) => {
                if let Some(rate) = pyval::number(v)
                    && rate?.cmp(Num::Int(0)) == Some(Ordering::Greater)
                {
                    prices.usd_vnd = Num::Float(pyval::float(v)?);
                }
            }
        }
        Ok(prices)
    }

    /// The table as `json.dumps` writes Python's `Prices.table`.
    pub fn table_json(&self) -> Json {
        Json::Object(
            self.table
                .iter()
                .map(|(p, models)| (p.clone(), Json::Object(models.clone())))
                .collect(),
        )
    }

    /// The price entry of a model: its own, else the longest listed prefix of a dated or suffixed id, else for
    /// OpenRouter its vendor's.
    pub fn find(&self, provider: &str, model: &str) -> Option<&Json> {
        self.find_name(Name::Str(provider), Name::Str(model))
            .expect("string names need no repr")
    }

    fn find_name(&self, provider: Name, model: Name) -> Result<Option<&Json>, PyError> {
        let models: &[(String, Json)] = match provider {
            Name::Str(p) => self
                .table
                .iter()
                .find(|(k, _)| k == p)
                .map_or(&[], |(_, m)| m.as_slice()),
            Name::Container if self.table.iter().any(|(k, _)| opens_container(k)) => {
                return Err(PyError::Unsupported);
            }
            Name::Container => &[],
        };
        let model = match model {
            Name::Str(m) => m,
            Name::Container if models.iter().any(|(k, _)| opens_container(k)) => {
                return Err(PyError::Unsupported);
            }
            Name::Container => return Ok(None),
        };
        if let Some((_, v)) = models.iter().find(|(k, _)| k == model) {
            return Ok(Some(v));
        }
        let mut best: Option<(usize, &Json)> = None;
        // `if best:` in Python: the empty name, a prefix of every model, is never the best one
        for (k, v) in models
            .iter()
            .filter(|(k, _)| !k.is_empty() && model.starts_with(k.as_str()))
        {
            let len = code_points(k).count();
            if best.is_none_or(|(n, _)| len > n) {
                best = Some((len, v));
            }
        }
        if let Some((_, v)) = best {
            return Ok(Some(v));
        }
        if matches!(provider, Name::Str("openrouter"))
            && let Some((vendor, name)) = model.split_once('/')
        {
            let vendor = if vendor == "google" { "gemini" } else { vendor };
            if vendor != "openrouter" {
                let found = self.find_name(Name::Str(vendor), Name::Str(name))?;
                return match found {
                    Some(v) => Ok(Some(v)),
                    None => self.find_name(Name::Str(vendor), Name::Str(&name.replace('.', "-"))),
                };
            }
        }
        Ok(None)
    }

    /// USD for one counted call; `None` when its model has no price (or `Some(0.0)` when the call used nothing that
    /// can be priced, e.g. it failed before any token).
    pub fn cost(&self, e: &[(String, Json)], zone: &dyn Zone) -> Result<Option<f64>, PyError> {
        let get = |k: &str| pyjson::get(e, k);
        if let Some(reported) = get("cost_usd").filter(|v| pyval::number(v).is_some()) {
            return pyval::float(reported).map(Some);
        }
        let name = |k: &str| match get(k).map_or(PyStr::Str(String::new()), pyval::str_of) {
            PyStr::Str(s) => Some(s),
            PyStr::Container => None,
        };
        let (provider, model) = (name("provider"), name("model"));
        let Some(p) = self.find_name(as_name(&provider), as_name(&model))? else {
            let used = ["input", "output", "audio_s", "audio_out_s"]
                .iter()
                .any(|k| get(k).is_some_and(pyval::truthy));
            return Ok(if used { None } else { Some(0.0) });
        };
        let Json::Object(p) = p else {
            unreachable!("price entries are validated objects")
        };
        let price = |k: &str| pyjson::get(p, k).map(price_num).transpose();
        if let Some(audio_hour) = price("audio_hour")? {
            let secs =
                pyval::float_or_zero(get("audio_s"))? + pyval::float_or_zero(get("audio_out_s"))?;
            let audio = Num::Float(secs / 3600.0).mul(audio_hour)?.float();
            let out = Num::Int(pyval::int_or_zero(get("output"))?)
                .mul(price("out")?.unwrap_or(Num::Int(0)))?
                .div(Num::Float(1e6))?;
            let inp = Num::Int(pyval::int_or_zero(get("input"))?)
                .mul(price("in")?.unwrap_or(Num::Int(0)))?
                .div(Num::Float(1e6))?;
            return Ok(Some(audio + out + inp));
        }
        let inp = Num::Int(pyval::int_or_zero(get("input"))?);
        let out = Num::Int(pyval::int_or_zero(get("output"))?);
        let read = Num::Int(pyval::int_or_zero(get("cache_read"))?);
        let write = Num::Int(pyval::int_or_zero(get("cache_write"))?);
        let (mut k_in, mut k_out) = (Num::Float(1.0), Num::Float(1.0));
        if let Some(Json::List(long)) = pyjson::get(p, "long")
            && inp.cmp(price_num(&long[0])?) == Some(Ordering::Greater)
        {
            (k_in, k_out) = (price_num(&long[1])?, price_num(&long[2])?);
        }
        let rate = match pyjson::get(p, "peak") {
            Some(Json::Object(peak)) if !peak.is_empty() => {
                let hours = match pyjson::get(peak, "utc") {
                    Some(Json::List(hours)) => hours.as_slice(),
                    _ => unreachable!("validated"),
                };
                if peak_hour(get("time"), hours, zone)? {
                    Num::Float(1.0)
                } else {
                    price_num(pyjson::get(peak, "offpeak").expect("validated"))?
                }
            }
            _ => Num::Float(1.0),
        };
        let p_in = price("in")?.expect("validated");
        let cache_read = match price("cache_read")? {
            Some(c) => c,
            None => p_in.mul(Num::Float(0.1))?,
        };
        let cache_write = match price("cache_write")? {
            Some(c) => c,
            None => p_in.mul(Num::Float(1.25))?,
        };
        let fresh = match inp.sub(read)?.sub(write)? {
            n if n.cmp(Num::Int(0)) == Some(Ordering::Less) => Num::Int(0),
            n => n,
        };
        let usd = fresh
            .mul(p_in)?
            .mul(k_in)?
            .add(read.mul(cache_read)?.mul(k_in)?)?
            .add(write.mul(cache_write)?.mul(k_in)?)?
            .add(out.mul(price("out")?.expect("validated"))?.mul(k_out)?)?
            .div(Num::Float(1e6))?;
        Ok(Some(Num::Float(usd).mul(rate)?.float()))
    }

    pub fn vnd(&self, usd: f64) -> f64 {
        usd * self.usd_vnd.float()
    }
}

// A number of a validated price entry.
fn price_num(v: &Json) -> Result<Num, PyError> {
    pyval::number(v).expect("validated price entries hold numbers")
}

// `_num`: an int or float, not a bool, at least 0.
fn non_negative(v: &Json) -> bool {
    match v {
        Json::Int(i) => *i >= 0,
        Json::BigInt(d) => !d.starts_with('-'),
        Json::Float(f) => *f >= 0.0,
        _ => false,
    }
}

// `_valid`: whether a price entry from prices.json can be used by `cost` (a broken one keeps the default).
fn valid(p: &Json) -> bool {
    let Json::Object(p) = p else {
        return false;
    };
    let get = |k: &str| pyjson::get(p, k);
    let ok_if_present = |k: &str| get(k).is_none_or(non_negative);
    if let Some(audio_hour) = get("audio_hour") {
        return non_negative(audio_hour) && ok_if_present("in") && ok_if_present("out");
    }
    if !(get("in").is_some_and(non_negative) && get("out").is_some_and(non_negative)) {
        return false;
    }
    if !(ok_if_present("cache_read") && ok_if_present("cache_write")) {
        return false;
    }
    match get("long") {
        None | Some(Json::Null) => {}
        Some(Json::List(l)) if l.len() == 3 && l.iter().all(non_negative) => {}
        Some(_) => return false,
    }
    match get("peak") {
        None | Some(Json::Null) => true,
        Some(Json::Object(peak)) => {
            pyjson::get(peak, "offpeak").is_some_and(non_negative)
                && match pyjson::get(peak, "utc") {
                    Some(Json::List(hours)) => hours.iter().all(|h| {
                        matches!(h, Json::List(pair) if pair.len() == 2 && pair.iter().all(non_negative))
                    }),
                    _ => false,
                }
        }
        Some(_) => false,
    }
}

// `_peak`: whether a time falls in the provider's peak hours (UTC, Monday to Friday); a time that does not parse is
// taken as peak (the higher price).
fn peak_hour(time: Option<&Json>, hours: &[Json], zone: &dyn Zone) -> Result<bool, PyError> {
    let empty = Json::Str(String::new());
    let Json::Str(iso) = time.unwrap_or(&empty) else {
        return Ok(true);
    };
    let Some(t) = fromisoformat(iso) else {
        return Ok(true);
    };
    let offset_us = match t.offset_us {
        Some(us) => us,
        None => i128::from(zone.utc_offset(&t.local)?) * 1_000_000,
    };
    let utc_us = t.micros() - offset_us;
    let day = utc_us.div_euclid(DAY_US);
    if !(1..=MAX_ORDINAL).contains(&day) {
        return Err(PyError::OverflowError);
    }
    let weekday = (day + 6) % 7;
    let hour = Num::Int(utc_us.rem_euclid(DAY_US) / 3_600_000_000);
    if weekday >= 5 {
        return Ok(false);
    }
    for pair in hours {
        let Json::List(pair) = pair else {
            unreachable!("validated")
        };
        if !price_num(&pair[0])?
            .cmp(hour)
            .is_some_and(|o| o != Ordering::Greater)
        {
            continue;
        }
        if hour.cmp(price_num(&pair[1])?) == Some(Ordering::Less) {
            return Ok(true);
        }
    }
    Ok(false)
}

const DAY_US: i128 = 86_400_000_000;
// `date(9999, 12, 31).toordinal()`
const MAX_ORDINAL: i128 = 3_652_059;

fn is_leap(y: i128) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

fn days_in_month(y: i128, m: i128) -> i128 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

// `date(y, m, d).toordinal()`, day 1 being 0001-01-01.
fn ordinal(y: i128, m: i128, d: i128) -> i128 {
    let py = y - 1;
    let before_year = py * 365 + py / 4 - py / 100 + py / 400;
    let before_month: i128 = (1..m).map(|m| days_in_month(y, m)).sum();
    before_year + before_month + d
}

// A time `datetime.fromisoformat` read: the local fields, and the zone's offset when the text gave one.
struct Parsed {
    local: LocalTime,
    micro: i128,
    offset_us: Option<i128>,
}

impl Parsed {
    fn micros(&self) -> i128 {
        let l = &self.local;
        let day = ordinal(i128::from(l.year), i128::from(l.month), i128::from(l.day));
        let secs = i128::from(l.hour) * 3600 + i128::from(l.minute) * 60 + i128::from(l.second);
        day * DAY_US + secs * 1_000_000 + self.micro
    }
}

// The text as CPython 3.12's C `datetime.fromisoformat` reads it: a non-ASCII character at position 7, 8 or 10 (the
// first found) becomes `T`, any other non-ASCII character makes it invalid, then the bytes are parsed with a NUL after
// them, as the C code reads them.
fn fromisoformat(s: &str) -> Option<Parsed> {
    let mut cps: Vec<u32> = code_points(s).collect();
    for pos in [7, 8, 10] {
        if pos > cps.len() {
            break;
        }
        if cps.get(pos).is_some_and(|&c| c >= 0x80) {
            cps[pos] = u32::from(b'T');
            break;
        }
    }
    if cps.len() < 7 || cps.iter().any(|&c| c >= 0x80) {
        return None;
    }
    let len = cps.len();
    let b: Vec<u8> = cps.into_iter().map(|c| c as u8).chain([0]).collect();
    let sep = find_separator(&b, len)?;
    let (year, month, day) = parse_date(&b, sep)?;
    let mut time = Time::default();
    let mut offset_us = None;
    if len > sep {
        offset_us = parse_time(&b[sep + 1..], len - sep - 1, &mut time)?;
    }
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || time.hour > 23
        || time.minute > 59
        || time.second > 59
    {
        return None;
    }
    if offset_us.is_some_and(|us: i128| us.abs() >= DAY_US) {
        return None;
    }
    Some(Parsed {
        local: LocalTime {
            year: year as u32,
            month: month as u32,
            day: day as u32,
            hour: time.hour as u32,
            minute: time.minute as u32,
            second: time.second as u32,
        },
        micro: time.micro,
        offset_us,
    })
}

#[derive(Default)]
struct Time {
    hour: i128,
    minute: i128,
    second: i128,
    micro: i128,
}

fn at(b: &[u8], i: usize) -> u8 {
    b.get(i).copied().unwrap_or(0)
}

fn digits(b: &[u8], i: usize, n: usize) -> Option<i128> {
    (0..n).try_fold(0i128, |acc, k| {
        let c = at(b, i + k);
        c.is_ascii_digit().then(|| acc * 10 + i128::from(c - b'0'))
    })
}

fn find_separator(b: &[u8], len: usize) -> Option<usize> {
    if len == 7 {
        return Some(7);
    }
    if at(b, 4) == b'-' {
        if at(b, 5) == b'W' {
            if len > 8 && at(b, 8) == b'-' {
                if len == 9 {
                    return None;
                }
                if len > 10 && at(b, 10).is_ascii_digit() {
                    return Some(8);
                }
                return Some(10);
            }
            return Some(8);
        }
        return Some(10);
    }
    if at(b, 4) == b'W' {
        let mut idx = 7;
        while idx < len && at(b, idx).is_ascii_digit() {
            idx += 1;
        }
        if idx < 9 {
            return Some(idx);
        }
        return Some(if idx % 2 == 0 { 7 } else { 8 });
    }
    Some(8)
}

fn parse_date(b: &[u8], len: usize) -> Option<(i128, i128, i128)> {
    let year = digits(b, 0, 4)?;
    let mut p = 4;
    let dash = at(b, p) == b'-';
    if dash {
        p += 1;
    }
    if at(b, p) == b'W' {
        p += 1;
        let week = digits(b, p, 2)?;
        p += 2;
        let mut weekday = 1;
        if p < len {
            if dash {
                if at(b, p) != b'-' {
                    return None;
                }
                p += 1;
            }
            weekday = digits(b, p, 1)?;
        }
        return iso_to_ymd(year, week, weekday);
    }
    let month = digits(b, p, 2)?;
    p += 2;
    if dash {
        if at(b, p) != b'-' {
            return None;
        }
        p += 1;
    }
    let day = digits(b, p, 2)?;
    Some((year, month, day))
}

fn iso_to_ymd(year: i128, week: i128, day: i128) -> Option<(i128, i128, i128)> {
    if !(1..=9999).contains(&year) {
        return None;
    }
    let first_weekday = ordinal(year, 1, 1) % 7; // 0 is Sunday
    if !(1..53).contains(&week)
        && !(week == 53 && (first_weekday == 4 || (first_weekday == 3 && is_leap(year))))
    {
        return None;
    }
    if !(1..8).contains(&day) {
        return None;
    }
    let jan1 = ordinal(year, 1, 1);
    let jan1_weekday = (jan1 + 6) % 7; // 0 is Monday
    let mut week1_monday = jan1 - jan1_weekday;
    if jan1_weekday > 3 {
        week1_monday += 7;
    }
    let mut ord = week1_monday + (week - 1) * 7 + (day - 1);
    let mut y = year;
    if ord < 1 {
        return None;
    }
    loop {
        let days = if is_leap(y) { 366 } else { 365 };
        let start = ordinal(y, 1, 1);
        if ord < start {
            y -= 1;
            continue;
        }
        if ord >= start + days {
            y += 1;
            continue;
        }
        ord -= start - 1;
        break;
    }
    let mut m = 1;
    while ord > days_in_month(y, m) {
        ord -= days_in_month(y, m);
        m += 1;
    }
    Some((y, m, ord))
}

// `parse_isoformat_time`: the time and, when the text has one, the zone's offset in microseconds.
fn parse_time(b: &[u8], len: usize, t: &mut Time) -> Option<Option<i128>> {
    let mut tz = 0;
    loop {
        if matches!(at(b, tz), b'Z' | b'+' | b'-') {
            break;
        }
        tz += 1;
        if tz >= len {
            break;
        }
    }
    let rv = hh_mm_ss_ff(b, 0, tz, t)?;
    if tz == len {
        return if rv { None } else { Some(None) };
    }
    if at(b, tz) == b'Z' {
        return if at(b, tz + 1) != 0 {
            None
        } else {
            Some(Some(0))
        };
    }
    let sign = if at(b, tz) == b'-' { -1 } else { 1 };
    let mut off = Time::default();
    let rv = hh_mm_ss_ff(b, tz + 1, len, &mut off)?;
    if rv {
        return None;
    }
    let secs = off.hour * 3600 + off.minute * 60 + off.second;
    Some(Some(sign * (secs * 1_000_000 + off.micro)))
}

// `parse_hh_mm_ss_ff` over `b[start..end]`: `true` when the text goes on after it.
fn hh_mm_ss_ff(b: &[u8], start: usize, end: usize, t: &mut Time) -> Option<bool> {
    let mut p = start;
    let mut has_sep = true;
    for i in 0..3 {
        let v = digits(b, p, 2)?;
        match i {
            0 => t.hour = v,
            1 => t.minute = v,
            _ => t.second = v,
        }
        p += 2;
        let c = at(b, p);
        p += 1;
        if i == 0 {
            has_sep = c == b':';
        }
        if p >= end {
            return Some(c != 0);
        } else if has_sep && c == b':' {
            continue;
        } else if c == b'.' || c == b',' {
            break;
        } else if !has_sep {
            p -= 1;
        } else {
            return None;
        }
    }
    let to_parse = (end - p).min(6);
    let mut micro = digits(b, p, to_parse)?;
    if to_parse < 6 {
        micro *= [100_000, 10_000, 1000, 100, 10][to_parse.checked_sub(1)?];
    }
    t.micro = micro;
    p += to_parse;
    while at(b, p).is_ascii_digit() {
        p += 1;
    }
    Some(at(b, p) != 0)
}

/// prices.json with the current table, for the user to edit; kept if it exists.
pub fn write_template(path: &Path) -> io::Result<PathBuf> {
    if !path.exists() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let note = format!(
            "Giá USD cho 1 triệu token (Soniox: audio_hour = USD mỗi giờ âm thanh), lấy ngày {PRICES_DATE}. \
             Sửa số ở đây nếu nhà cung cấp đổi giá; xoá file để về giá mặc định."
        );
        let doc = Json::Object(vec![
            ("_note".into(), Json::Str(note)),
            ("usd_vnd".into(), Json::Int(USD_VND)),
            ("prices".into(), defaults()),
        ]);
        let eol = if cfg!(windows) { "\r\n" } else { "\n" };
        std::fs::write(path, pyjson::dumps(&doc).replace('\n', eol))?;
    }
    Ok(path.to_path_buf())
}

pub fn fmt_usd(usd: Option<f64>) -> String {
    let Some(usd) = usd else {
        return "?".into();
    };
    if usd == 0.0 {
        return "$0".into();
    }
    if usd < 0.01 {
        return format!("${}", fixed(usd, 4));
    }
    let digits = if usd < 1000.0 { 2 } else { 0 };
    format!("${}", thousands(&fixed(usd, digits), ','))
}

/// `round(vnd)` with `.` between thousands and ` đ` after.
pub fn fmt_vnd(vnd: f64) -> Result<String, PyError> {
    if vnd.is_nan() {
        return Err(PyError::ValueError);
    }
    if vnd.is_infinite() {
        return Err(PyError::OverflowError);
    }
    let mut n = fixed(vnd, 0);
    if n == "-0" {
        n = "0".into();
    }
    Ok(format!("{} đ", thousands(&n, '.')))
}

// `f"{x:.Nf}"`: correctly rounded, half to even; `nan`, `inf`, `-inf`.
fn fixed(x: f64, digits: usize) -> String {
    match x {
        x if x.is_nan() => "nan".into(),
        x if x.is_infinite() => if x > 0.0 { "inf" } else { "-inf" }.into(),
        x => format!("{x:.digits$}"),
    }
}

fn thousands(n: &str, sep: char) -> String {
    let (sign, rest) = n.strip_prefix('-').map_or(("", n), |r| ("-", r));
    let (int, frac) = rest
        .split_once('.')
        .map_or((rest, None), |(i, f)| (i, Some(f)));
    if !int.bytes().all(|c| c.is_ascii_digit()) {
        return n.into();
    }
    let mut out = String::from(sign);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

/// `prices.json` next to the settings, or `MT_PRICES_PATH`; `None` where Python finds no home folder.
pub fn path_in(env: Env) -> Option<PathBuf> {
    match env("MT_PRICES_PATH") {
        Some(p) if !p.is_empty() => Some(py_path(PathBuf::from(p))),
        _ => Some(settings::path_in(env)?.with_file_name("prices.json")),
    }
}

pub fn path() -> Option<PathBuf> {
    path_in(&settings::process_env)
}
