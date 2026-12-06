//! Token usage of every AI call, one JSON line per call in `usage.jsonl` next to the settings (`mt/usage.py`): numbers
//! and names only, never the text.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::io::Write;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::pricing::{LocalTime, Prices, Zone};
use crate::pyjson::{self, Json, code_points};
use crate::pyval::{self, Num, PyStr, int_json};
use crate::settings::{self, Env, PyError, py_path};

/// The counts of one call, in the order they were given (`input`, `output`, `cache_read`, `cache_write`, `reasoning`,
/// `audio_s`, `audio_out_s`, `chars`, `cost_usd`; other keys are not recorded).
pub type Counts = Vec<(String, Num)>;

/// The local time now and Python's `time.perf_counter()`, in seconds.
pub trait Clock {
    fn now(&self) -> LocalTime;
    fn perf_counter(&self) -> f64;
}

thread_local! {
    static FEATURE: RefCell<String> = RefCell::new("other".into());
    static RETRY: Cell<bool> = const { Cell::new(false) };
}

/// While it lives, calls on this thread are counted for its feature.
pub struct FeatureGuard {
    previous: String,
    _thread: PhantomData<*const ()>,
}

impl Drop for FeatureGuard {
    fn drop(&mut self) {
        FEATURE.with(|f| *f.borrow_mut() = std::mem::take(&mut self.previous));
    }
}

/// Calls made while the guard lives are counted for this feature.
#[must_use = "the feature is set only while the guard lives"]
pub fn feature(name: &str) -> FeatureGuard {
    let previous = FEATURE.with(|f| f.replace(name.into()));
    FeatureGuard {
        previous,
        _thread: PhantomData,
    }
}

/// Count this thread's calls for this feature from now on.
pub fn set_feature(name: &str) {
    FEATURE.with(|f| *f.borrow_mut() = name.into());
}

/// While it lives, calls on this thread are a second try.
pub struct RetryGuard {
    previous: bool,
    _thread: PhantomData<*const ()>,
}

impl Drop for RetryGuard {
    fn drop(&mut self) {
        RETRY.with(|r| r.set(self.previous));
    }
}

#[must_use = "the call counts as a retry only while the guard lives"]
pub fn retry() -> RetryGuard {
    RetryGuard {
        previous: RETRY.with(|r| r.replace(true)),
        _thread: PhantomData,
    }
}

fn count(counts: &Counts, key: &str) -> Option<Num> {
    counts.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

/// The counts as a JSON object, keys in order.
pub fn counts_json(counts: &Counts) -> Json {
    Json::Object(counts.iter().map(|(k, v)| (k.clone(), v.json())).collect())
}

fn field<'a>(u: &'a Json, key: &str) -> Option<&'a Json> {
    match u {
        Json::Object(entries) => pyjson::get(entries, key),
        _ => None,
    }
}

fn lenient(v: Option<&Json>) -> Result<Num, PyError> {
    pyval::int_lenient(v).map(Num::Int)
}

// `(v or {}).get(key)`: a value that is truthy and not an object has no `get` (`AttributeError`).
fn get_in<'a>(v: Option<&'a Json>, key: &str) -> Result<Option<&'a Json>, PyError> {
    match v {
        Some(v @ Json::Object(_)) => Ok(field(v, key)),
        Some(v) if pyval::truthy(v) => Err(PyError::AttributeError),
        _ => Ok(None),
    }
}

/// An Anthropic `Usage` in its dict form; input counts the cached part too.
pub fn from_anthropic(u: &Json) -> Result<Counts, PyError> {
    let read = lenient(field(u, "cache_read_input_tokens"))?;
    let write = lenient(field(u, "cache_creation_input_tokens"))?;
    let input = lenient(field(u, "input_tokens"))?.add(read)?.add(write)?;
    Ok(vec![
        ("input".into(), input),
        ("output".into(), lenient(field(u, "output_tokens"))?),
        ("cache_read".into(), read),
        ("cache_write".into(), write),
    ])
}

/// The `usage` of an OpenAI-format chat completion (OpenAI, DeepSeek, OpenRouter).
pub fn from_openai(u: &Json) -> Result<Counts, PyError> {
    if !matches!(u, Json::Object(_)) {
        return Ok(vec![]);
    }
    let mut cached = lenient(get_in(field(u, "prompt_tokens_details"), "cached_tokens")?)?;
    if !cached.truthy() {
        cached = lenient(field(u, "prompt_cache_hit_tokens"))?;
    }
    let mut out = vec![
        ("input".into(), lenient(field(u, "prompt_tokens"))?),
        ("output".into(), lenient(field(u, "completion_tokens"))?),
        ("cache_read".into(), cached),
        (
            "reasoning".into(),
            lenient(get_in(
                field(u, "completion_tokens_details"),
                "reasoning_tokens",
            )?)?,
        ),
    ];
    if let Some(cost) =
        field(u, "cost").filter(|c| !matches!(c, Json::Bool(_)) && pyval::number(c).is_some())
    {
        out.push(("cost_usd".into(), Num::Float(pyval::float(cost)?)));
    }
    Ok(out)
}

/// The `usageMetadata` of a Gemini response (thinking is billed as output but counted apart).
pub fn from_gemini(u: &Json) -> Result<Counts, PyError> {
    if !matches!(u, Json::Object(_)) {
        return Ok(vec![]);
    }
    let thoughts = lenient(field(u, "thoughtsTokenCount"))?;
    Ok(vec![
        ("input".into(), lenient(field(u, "promptTokenCount"))?),
        (
            "output".into(),
            lenient(field(u, "candidatesTokenCount"))?.add(thoughts)?,
        ),
        (
            "cache_read".into(),
            lenient(field(u, "cachedContentTokenCount"))?,
        ),
        ("reasoning".into(), thoughts),
    ])
}

// `round((perf_counter() - t0) * 1000)`.
fn elapsed_ms(clock: &dyn Clock, t0: f64) -> i64 {
    ((clock.perf_counter() - t0) * 1000.0).round_ties_even() as i64
}

/// One metered API call: `Call::start`, `tokens` when the reply came, `finish` with the error when it failed (Python
/// records `str(exc)`, or the exception's name when that is empty).
pub struct Call {
    provider: String,
    model: String,
    counts: Counts,
    t0: f64,
}

impl Call {
    pub fn start(provider: &str, model: &str, clock: &dyn Clock) -> Call {
        Call {
            provider: provider.into(),
            model: model.into(),
            counts: vec![],
            t0: clock.perf_counter(),
        }
    }

    /// The call's counts, and the model that answered when it differs from the one asked for.
    pub fn tokens(&mut self, counts: Counts, model: Option<&str>) {
        self.counts = counts;
        if let Some(m) = model.filter(|m| !m.is_empty()) {
            self.model = m.into();
        }
    }

    pub fn finish(self, env: Env, clock: &dyn Clock, error: Option<&str>) -> Result<(), PyError> {
        let ms = elapsed_ms(clock, self.t0);
        record_in(
            env,
            clock,
            &self.provider,
            &self.model,
            &self.counts,
            ms,
            error,
        )
    }
}

/// The counts of a long-lived call (a meeting's connection), added as they come and recorded every `every_s`
/// seconds and at `flush`; the feature is the one current where the counts are added.
pub struct Meter {
    provider: String,
    model: String,
    every_s: f64,
    counts: Counts,
    t0: f64,
}

impl Meter {
    pub fn new(provider: &str, model: &str, every_s: f64, clock: &dyn Clock) -> Meter {
        Meter {
            provider: provider.into(),
            model: model.into(),
            every_s,
            counts: vec![],
            t0: clock.perf_counter(),
        }
    }

    pub fn add(&mut self, counts: &Counts, env: Env, clock: &dyn Clock) -> Result<(), PyError> {
        for (k, v) in counts {
            match self.counts.iter_mut().find(|(have, _)| have == k) {
                Some(slot) => slot.1 = slot.1.add(*v)?,
                None => self.counts.push((k.clone(), Num::Int(0).add(*v)?)),
            }
        }
        if clock.perf_counter() - self.t0 >= self.every_s {
            self.flush(None, env, clock)?;
        }
        Ok(())
    }

    pub fn flush(
        &mut self,
        error: Option<&str>,
        env: Env,
        clock: &dyn Clock,
    ) -> Result<(), PyError> {
        if self.counts.iter().any(|(_, v)| v.truthy()) || error.is_some_and(|e| !e.is_empty()) {
            let ms = elapsed_ms(clock, self.t0);
            record_in(
                env,
                clock,
                &self.provider,
                &self.model,
                &self.counts,
                ms,
                error,
            )?;
        }
        self.counts.clear();
        self.t0 = clock.perf_counter();
        Ok(())
    }
}

const TOKENS: [&str; 5] = ["input", "output", "cache_read", "cache_write", "reasoning"];

// `round(x, n)`: correctly rounded, half to even.
fn round_to(x: f64, n: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.n$}").parse().expect("a formatted float")
}

// `_int` of a count.
fn int_count(v: Option<Num>) -> Result<i128, PyError> {
    match v {
        Some(Num::Int(i)) => Ok(i),
        Some(Num::Float(f)) => pyval::int_lenient(Some(&Json::Float(f))),
        None => Ok(0),
    }
}

fn line(
    now: &LocalTime,
    provider: &str,
    model: &str,
    counts: &Counts,
    ms: i64,
    error: Option<&str>,
) -> Result<String, PyError> {
    let mut entry = vec![
        ("time".into(), Json::Str(now.isoformat())),
        (
            "feature".into(),
            Json::Str(pyjson::spell(&FEATURE.with(|f| f.borrow().clone()))),
        ),
        ("provider".into(), Json::Str(pyjson::spell(provider))),
        ("model".into(), Json::Str(pyjson::spell(model))),
        ("ms".into(), Json::Int(ms)),
        ("retry".into(), Json::Bool(RETRY.with(Cell::get))),
    ];
    for k in TOKENS {
        entry.push((k.into(), int_json(int_count(count(counts, k))?)));
    }
    for k in ["audio_s", "audio_out_s", "chars", "cost_usd"] {
        if let Some(v) = count(counts, k).filter(|v| v.truthy()) {
            let digits = if k == "cost_usd" { 6 } else { 1 };
            entry.push((k.into(), Json::Float(round_to(v.float(), digits))));
        }
    }
    if let Some(error) = error.filter(|e| !e.is_empty()) {
        let cut: String = error.chars().take(200).collect();
        entry.push(("error".into(), Json::Str(pyjson::spell(&cut))));
    }
    Ok(pyjson::dumps_compact(&Json::Object(entry)))
}

static LOCK: Mutex<()> = Mutex::new(());

fn append(path: &Path, line: &str) -> std::io::Result<()> {
    let _held = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let eol = if cfg!(windows) { "\r\n" } else { "\n" };
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)?;
    f.write_all(format!("{line}{eol}").as_bytes())
}

/// Appends one call's line to the usage file the environment names. A file that cannot be written is reported on
/// stdout and the call goes on, as in Python; `Err` where Python's `record` raises.
pub fn record_in(
    env: Env,
    clock: &dyn Clock,
    provider: &str,
    model: &str,
    counts: &Counts,
    ms: i64,
    error: Option<&str>,
) -> Result<(), PyError> {
    let text = line(&clock.now(), provider, model, counts, ms, error)?;
    let path = path_in(env).ok_or(PyError::RuntimeError)?;
    if let Err(e) = append(&path, &text) {
        println!("[usage] {e}");
    }
    Ok(())
}

pub fn record(
    clock: &dyn Clock,
    provider: &str,
    model: &str,
    counts: &Counts,
    ms: i64,
    error: Option<&str>,
) -> Result<(), PyError> {
    record_in(
        &settings::process_env,
        clock,
        provider,
        model,
        counts,
        ms,
        error,
    )
}

// Python's text-mode lines: `\n`, `\r\n` and a lone `\r` end a line.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let line = &rest[..end];
        let skip = match rest.as_bytes().get(end..end + 2) {
            Some(b"\r\n") => 2,
            _ if end < rest.len() => 1,
            _ => 0,
        };
        rest = &rest[end + skip..];
        Some(line)
    })
}

fn before(a: &PyStr, since: &str) -> bool {
    match a {
        PyStr::Container => false,
        PyStr::Str(s) => code_points(s).lt(since.chars().map(u32::from)),
    }
}

/// Every counted call in the file (a line cut by a crash, or that is not a call, is skipped), from `since` on.
pub fn load(path: &Path, since: Option<&LocalTime>) -> Result<Vec<Json>, PyError> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(vec![]);
    };
    let text = String::from_utf8(bytes).map_err(|_| PyError::UnicodeDecodeError)?;
    let since = since.map(LocalTime::isoformat);
    let mut out = vec![];
    for line in lines(&text) {
        let e = match pyjson::loads(line) {
            Ok(e) => e,
            Err(e) if e.recursion => return Err(PyError::RecursionError),
            Err(_) => continue,
        };
        let Json::Object(entries) = &e else { continue };
        if pyjson::get(entries, "feature").is_none() {
            continue;
        }
        if let Some(since) = &since {
            let time =
                pyjson::get(entries, "time").map_or(PyStr::Str(String::new()), pyval::str_of);
            if before(&time, since) {
                continue;
            }
        }
        out.push(e);
    }
    Ok(out)
}

// Whether two values of group keys are one dict key in Python (hashable ones: no list or object). `json.loads` gives
// every `NaN` as the same float object, which a dict finds by identity.
fn py_eq(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::Float(x), Json::Float(y)) if x.is_nan() && y.is_nan() => true,
        (Json::Str(x), Json::Str(y)) => x == y,
        (Json::BigInt(x), Json::BigInt(y)) => x == y,
        (Json::BigInt(d), Json::Float(f)) | (Json::Float(f), Json::BigInt(d)) => {
            f.is_finite() && f.fract() == 0.0 && format!("{f:.0}") == *d
        }
        (Json::BigInt(_), _) | (_, Json::BigInt(_)) => false,
        (x, y) => match (pyval::number(x), pyval::number(y)) {
            (Some(Ok(x)), Some(Ok(y))) => x.cmp(y) == Some(Ordering::Equal),
            _ => false,
        },
    }
}

fn entries_of(e: &Json) -> Result<&[(String, Json)], PyError> {
    match e {
        Json::Object(entries) => Ok(entries),
        _ => Err(PyError::AttributeError),
    }
}

// `_pct`: the value at the nearest rank of the sorted values.
fn pct(mut values: Vec<i128>, q: f64) -> i128 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    let n = values.len();
    values[(n - 1).min((q * (n - 1) as f64 + 0.5) as usize)]
}

fn set(row: &mut Vec<(String, Json)>, key: &str, v: Json) {
    match row.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = v,
        None => row.push((key.into(), v)),
    }
}

/// One row per group of `by`, the costliest first (by cost, then tokens): calls, errors, retries, token totals and
/// averages, tokens and cost spent on retries, audio seconds, latency p50/p95, the estimated cost (`cost_unknown`
/// counts calls whose model has no price) and the group's share of the cost (of the tokens when nothing is priced).
pub fn summarize(
    entries: &[Json],
    by: &[&str],
    prices: &Prices,
    zone: &dyn Zone,
) -> Result<Vec<Json>, PyError> {
    let empty = Json::Str(String::new());
    let mut groups: Vec<(Vec<&Json>, Vec<usize>)> = vec![];
    for (n, e) in entries.iter().enumerate() {
        let fields = entries_of(e)?;
        let key: Vec<&Json> = by
            .iter()
            .map(|k| pyjson::get(fields, k).unwrap_or(&empty))
            .collect();
        if key
            .iter()
            .any(|v| matches!(v, Json::List(_) | Json::Object(_)))
        {
            return Err(PyError::TypeError);
        }
        let same =
            |(k, _): &&mut (Vec<&Json>, Vec<usize>)| k.iter().zip(&key).all(|(a, b)| py_eq(a, b));
        match groups.iter_mut().find(same) {
            Some((_, members)) => members.push(n),
            None => groups.push((key, vec![n])),
        }
    }
    let costs = entries
        .iter()
        .map(|e| prices.cost(entries_of(e)?, zone))
        .collect::<Result<Vec<_>, _>>()?;
    let get = |n: usize, k: &str| pyjson::get(entries_of(&entries[n]).expect("checked"), k);
    let int = |n: usize, k: &str| pyval::int_lenient(get(n, k));
    let cost_or_zero = |n: usize| costs[n].filter(|c| *c != 0.0).unwrap_or(0.0);
    let grand_cost = pyval::fsum(costs.iter().flatten().copied().filter(|c| *c != 0.0));
    let mut grand_tokens = 0i128;
    for n in 0..entries.len() {
        grand_tokens = checked(checked(grand_tokens, int(n, "input")?)?, int(n, "output")?)?;
    }
    if grand_tokens == 0 {
        grand_tokens = 1;
    }
    let mut rows = vec![];
    for (key, es) in &groups {
        let ok: Vec<usize> = es
            .iter()
            .copied()
            .filter(|&n| !get(n, "error").is_some_and(pyval::truthy))
            .collect();
        let mut tot = [0i128; 5];
        for (t, k) in tot.iter_mut().zip(TOKENS) {
            for &n in es {
                *t = checked(*t, int(n, k)?)?;
            }
        }
        let cost = pyval::fsum(es.iter().map(|&n| cost_or_zero(n)));
        let n_ok = ok.len().max(1) as i128;
        let retried: Vec<usize> = es
            .iter()
            .copied()
            .filter(|&n| get(n, "retry").is_some_and(pyval::truthy))
            .collect();
        let mut retry_tokens = 0i128;
        for &n in &retried {
            retry_tokens = checked(retry_tokens, checked(int(n, "input")?, int(n, "output")?)?)?;
        }
        let total = checked(tot[0], tot[1])?;
        let mut row: Vec<(String, Json)> = vec![];
        for (k, v) in by.iter().zip(key) {
            set(&mut row, k, (*v).clone());
        }
        set(&mut row, "calls", int_json(es.len() as i128));
        set(&mut row, "errors", int_json((es.len() - ok.len()) as i128));
        set(&mut row, "retries", int_json(retried.len() as i128));
        set(&mut row, "retry_tokens", int_json(retry_tokens));
        set(
            &mut row,
            "retry_cost",
            pyval::fsum(retried.iter().map(|&n| cost_or_zero(n))).json(),
        );
        for (k, t) in TOKENS.iter().zip(tot) {
            set(&mut row, k, int_json(t));
        }
        set(&mut row, "total", int_json(total));
        for k in ["audio_s", "audio_out_s"] {
            let secs = es
                .iter()
                .map(|&n| pyval::float_or_zero(get(n, k)))
                .collect::<Result<Vec<_>, _>>()?;
            set(&mut row, k, pyval::fsum(secs).json());
        }
        for (name, k) in [("avg_input", "input"), ("avg_output", "output")] {
            let mut sum = 0i128;
            for &n in &ok {
                sum = checked(sum, int(n, k)?)?;
            }
            let avg = Num::Int(sum).div(Num::Int(n_ok))?.round_ties_even();
            set(&mut row, name, int_json(avg as i128));
        }
        let ms = ok
            .iter()
            .map(|&n| int(n, "ms"))
            .collect::<Result<Vec<_>, _>>()?;
        set(&mut row, "p50_ms", int_json(pct(ms.clone(), 0.5)));
        set(&mut row, "p95_ms", int_json(pct(ms, 0.95)));
        set(&mut row, "cost", cost.json());
        let unknown = es.iter().filter(|&&n| costs[n].is_none()).count();
        set(&mut row, "cost_unknown", int_json(unknown as i128));
        let share = if grand_cost.truthy() {
            cost.float() / grand_cost.float()
        } else {
            Num::Int(total).div(Num::Int(grand_tokens))?
        };
        set(&mut row, "share", Json::Float(share));
        rows.push((cost.float(), total, Json::Object(row)));
    }
    sort_rows(&mut rows)?;
    Ok(rows.into_iter().map(|(_, _, row)| row).collect())
}

fn checked(a: i128, b: i128) -> Result<i128, PyError> {
    a.checked_add(b).ok_or(PyError::Unsupported)
}

// The `<` of the key tuples `(cost, total)`: a NaN cost is never equal, so its `<` is false both ways.
fn lt(a: &(f64, i128, Json), b: &(f64, i128, Json)) -> bool {
    if a.0 == b.0 { a.1 < b.1 } else { a.0 < b.0 }
}

// `rows.sort(key=lambda r: (r["cost"], r["total"]), reverse=True)`. Without a NaN cost every stable sort gives
// Python's order; with one, the order is CPython's for lists under 64 (its first run, then binary insertion).
fn sort_rows(rows: &mut [(f64, i128, Json)]) -> Result<(), PyError> {
    if !rows.iter().any(|r| r.0.is_nan()) {
        rows.sort_by(|a, b| {
            if lt(b, a) {
                Ordering::Less
            } else if lt(a, b) {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        });
        return Ok(());
    }
    let n = rows.len();
    if n >= 64 {
        return Err(PyError::Unsupported);
    }
    rows.reverse();
    let mut run = 1;
    if n > 1 {
        run = 2;
        if lt(&rows[1], &rows[0]) {
            while run < n && lt(&rows[run], &rows[run - 1]) {
                run += 1;
            }
            rows[..run].reverse();
        } else {
            while run < n && !lt(&rows[run], &rows[run - 1]) {
                run += 1;
            }
        }
    }
    for start in run..n {
        let (mut l, mut r) = (0, start);
        while l < r {
            let p = l + (r - l) / 2;
            if lt(&rows[start], &rows[p]) {
                r = p;
            } else {
                l = p + 1;
            }
        }
        rows[l..=start].rotate_right(1);
    }
    rows.reverse();
    Ok(())
}

/// `usage.jsonl` next to the settings, or `MT_USAGE_PATH`; `None` where Python finds no home folder.
pub fn path_in(env: Env) -> Option<PathBuf> {
    match env("MT_USAGE_PATH") {
        Some(p) if !p.is_empty() => Some(py_path(PathBuf::from(p))),
        _ => Some(settings::path_in(env)?.with_file_name("usage.jsonl")),
    }
}

pub fn path() -> Option<PathBuf> {
    path_in(&settings::process_env)
}
