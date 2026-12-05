//! Parity tier 1: `mt_core::pricing` and `mt_core::usage` against what `mt/pricing.py` and `mt/usage.py` recorded in
//! `tests/golden/usage.json`: the prices.json template, loading prices.json, costs, money strings, provider usage
//! conversion, the usage.jsonl lines written, loading usage.jsonl, the summaries and the file paths.

use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use mt_core::pricing::{self, LocalTime, Prices, Zone};
use mt_core::pyjson::{self, Json};
use mt_core::pyval::Num;
use mt_core::settings::PyError;
use mt_core::usage::{self, Call, Clock, Counts, Meter};
use serde_json::Value;

fn read(name: &str) -> Value {
    let path = format!("{}/../../tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!("{path} is missing: run python tests/golden_test.py --write usage <baseline label>")
    });
    serde_json::from_str(&raw).expect("golden JSON")
}

/// Each case of `kind` in the golden file with its corpus case, by id.
fn cases(kind: &str) -> Vec<(Value, Value)> {
    let (golden, corpus) = (read("usage.json"), read("usage_cases.json"));
    let corpus = corpus[kind].as_array().expect("corpus kind");
    let golden = golden[kind].as_array().expect("golden kind");
    assert_eq!(
        corpus.len(),
        golden.len(),
        "{kind}: corpus and golden differ in size"
    );
    golden
        .iter()
        .map(|g| {
            let c = corpus
                .iter()
                .find(|c| c["id"] == g["id"])
                .unwrap_or_else(|| panic!("{kind} {}: not in the corpus", g["id"]));
            (c.clone(), g.clone())
        })
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir = std::env::temp_dir().join(format!("mt-usage-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn text(v: &Value) -> &str {
    v.as_str().expect("a string")
}

fn loads(v: &Value) -> Json {
    pyjson::loads(text(v)).expect("corpus JSON text")
}

fn file_bytes(case: &Value) -> Option<Vec<u8>> {
    if case.get("missing").is_some() {
        return None;
    }
    if let Some(t) = case.get("file").and_then(Value::as_str) {
        return Some(t.as_bytes().to_vec());
    }
    let hex = text(&case["file_hex"]);
    Some(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
            .collect(),
    )
}

/// The text Python's text mode writes: `\n` as the platform's line end.
fn platform_lines(text: &str) -> Vec<u8> {
    let eol = if cfg!(windows) { "\r\n" } else { "\n" };
    text.replace('\n', eol).into_bytes()
}

fn repr(n: &Num) -> String {
    match n {
        Num::Int(i) => i.to_string(),
        Num::Float(f) => float_repr(*f),
    }
}

/// `repr(float)`: Python spells the non-finite ones `nan`, `inf`, `-inf`.
fn float_repr(f: f64) -> String {
    match f {
        f if f.is_nan() => "nan".into(),
        f if f.is_infinite() => if f > 0.0 { "inf" } else { "-inf" }.into(),
        f => mt_core::events::py_float_repr(f),
    }
}

fn raised(id: &str, want: &Value, got: Result<Value, PyError>) {
    match (want.get("raises").and_then(Value::as_str), got) {
        (Some(err), Err(e)) => assert_eq!(e.name(), err, "case {id}"),
        (Some(err), Ok(v)) => panic!("case {id}: Python raises {err}, Rust gave {v}"),
        (None, Err(e)) => panic!("case {id}: Rust raised {}, Python gave {}", e.name(), want),
        (None, Ok(v)) => assert_eq!(&v, want.get("out").unwrap_or(want), "case {id}"),
    }
}

struct Fixed(i64);

impl Zone for Fixed {
    fn utc_offset(&self, _local: &LocalTime) -> Result<i64, PyError> {
        Ok(self.0)
    }
}

fn zone(case: &Value) -> Fixed {
    let hours = case.get("zone").and_then(Value::as_f64).unwrap_or(7.0);
    Fixed((hours * 3600.0) as i64)
}

fn prices_of(case: &Value, dir: &Path) -> Prices {
    match case.get("prices").and_then(Value::as_str) {
        None => Prices::default(),
        Some(t) => {
            let p = dir.join("prices.json");
            std::fs::write(&p, t).expect("write prices.json");
            Prices::load(&p).expect("the corpus prices load")
        }
    }
}

fn local_time(s: &str) -> LocalTime {
    let n = |r: std::ops::Range<usize>| s[r].parse::<u32>().expect("a digit field");
    LocalTime {
        year: n(0..4),
        month: n(5..7),
        day: n(8..10),
        hour: n(11..13),
        minute: n(14..16),
        second: n(17..19),
    }
}

struct FakeClock {
    now: Cell<LocalTime>,
    t: Cell<f64>,
}

impl Clock for FakeClock {
    fn now(&self) -> LocalTime {
        self.now.get()
    }
    fn perf_counter(&self) -> f64 {
        self.t.get()
    }
}

const NOW: &str = "2026-11-18T14:05:09";

fn fake_clock() -> FakeClock {
    FakeClock {
        now: Cell::new(local_time(NOW)),
        t: Cell::new(0.0),
    }
}

fn usage_env(log: &Path) -> impl Fn(&str) -> Option<OsString> + '_ {
    move |name: &str| (name == "MT_USAGE_PATH").then(|| log.as_os_str().to_owned())
}

/// Counts as the corpus gives them: a JSON object of numbers.
fn counts_of(v: &Json) -> Counts {
    let Json::Object(entries) = v else {
        panic!("counts are an object")
    };
    entries
        .iter()
        .map(|(k, v)| {
            let n = match v {
                Json::Int(i) => Num::Int(i128::from(*i)),
                Json::BigInt(d) => Num::Int(d.parse().expect("an integer within i128")),
                Json::Float(f) => Num::Float(*f),
                other => panic!("a count is a number, not {other:?}"),
            };
            (k.clone(), n)
        })
        .collect()
}

fn json_of(v: &Value) -> Json {
    pyjson::loads(&v.to_string()).expect("serde JSON reads back")
}

/// Runs `f` on a new thread, so the usage feature and retry flag start from their defaults.
fn on_new_thread<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().expect("thread"))
}

fn read_log(p: &Path) -> String {
    let eol = if cfg!(windows) { "\r\n" } else { "\n" };
    std::fs::read(p)
        .map(|b| String::from_utf8(b).expect("UTF-8").replace(eol, "\n"))
        .unwrap_or_default()
}

#[test]
fn template_matches_python() {
    for (case, want) in cases("template") {
        let id = text(&case["id"]);
        let dir = scratch(&format!("template-{id}"));
        let p = dir.join("sub").join("prices.json");
        if let Some(existing) = case.get("existing").and_then(Value::as_str) {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, existing).unwrap();
        }
        assert_eq!(pricing::write_template(&p).expect("write_template"), p);
        let got = std::fs::read(&p).expect("template written");
        assert!(
            got == platform_lines(text(&want["text"])),
            "case {id}: the file differs from Python's"
        );
        assert_eq!(pricing::PRICES_DATE, text(&want["prices_date"]));
    }
}

#[test]
fn prices_load_matches_python() {
    for (case, want) in cases("prices") {
        let id = text(&case["id"]);
        let dir = scratch(&format!("prices-{id}"));
        let p = dir.join("prices.json");
        if let Some(bytes) = file_bytes(&case) {
            std::fs::write(&p, bytes).unwrap();
        }
        let got = Prices::load(&p).map(|pr| {
            serde_json::json!({"id": id, "table": pyjson::dumps_compact(&pr.table_json()), "usd_vnd": repr(&pr.usd_vnd)})
        });
        let want = match want.get("raises") {
            Some(_) => want,
            None => serde_json::json!({"out": want}),
        };
        raised(id, &want, got);
    }
}

#[test]
fn cost_matches_python() {
    for (case, want) in cases("cost") {
        let id = text(&case["id"]);
        let dir = scratch(&format!("cost-{id}"));
        let prices = prices_of(&case, &dir);
        let Json::List(entries) = loads(&case["entries"]) else {
            panic!("{id}: entries is a list")
        };
        let z = zone(&case);
        for (n, (e, w)) in entries
            .iter()
            .zip(want["costs"].as_array().unwrap())
            .enumerate()
        {
            let Json::Object(e) = e else {
                panic!("{id}: an entry is an object")
            };
            let got = prices
                .cost(e, &z)
                .map(|c| c.map_or(Value::Null, |c| Value::from(float_repr(c))));
            let w = match w.get("raises") {
                Some(_) => w.clone(),
                None => serde_json::json!({"out": w}),
            };
            raised(&format!("{id} #{n}"), &w, got);
        }
        let finds = case
            .get("find")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (f, w) in finds.iter().zip(want["find"].as_array().unwrap()) {
            let got = prices.find(text(&f[0]), text(&f[1]));
            let got = got.map_or("null".into(), pyjson::dumps_compact);
            assert_eq!(got, text(w), "case {id}: find {f}");
        }
    }
}

#[test]
fn fmt_matches_python() {
    for (case, want) in cases("fmt") {
        let id = text(&case["id"]);
        let mut prices = Prices::default();
        if let Some(rate) = case.get("usd_vnd").and_then(Value::as_f64) {
            prices.usd_vnd = Num::Float(rate);
        }
        let Json::List(values) = loads(&case["values"]) else {
            panic!("{id}: values is a list")
        };
        for (v, w) in values.iter().zip(want["out"].as_array().unwrap()) {
            let v = match v {
                Json::Float(f) => Some(*f),
                Json::Null => None,
                other => panic!("{id}: a value is a float or null, not {other:?}"),
            };
            assert_eq!(
                pricing::fmt_usd(v),
                text(&w["usd"]),
                "case {id}: fmt_usd({v:?})"
            );
            let Some(v) = v else { continue };
            assert_eq!(
                float_repr(prices.vnd(v)),
                text(&w["vnd"]),
                "case {id}: vnd({v})"
            );
            let fmt = &w["fmt_vnd"];
            match (pricing::fmt_vnd(v), fmt.get("raises")) {
                (Ok(s), None) => assert_eq!(s, text(fmt), "case {id}: fmt_vnd({v})"),
                (Err(e), Some(err)) => assert_eq!(e.name(), text(err), "case {id}: fmt_vnd({v})"),
                (got, _) => panic!("case {id}: fmt_vnd({v}) gave {got:?}, Python {fmt}"),
            }
        }
    }
}

#[test]
fn convert_matches_python() {
    for (case, want) in cases("convert") {
        let id = text(&case["id"]);
        let u = loads(&case["u"]);
        let got = match text(&case["fn"]) {
            "anthropic" => usage::from_anthropic(&u),
            "openai" => usage::from_openai(&u),
            _ => usage::from_gemini(&u),
        };
        let got = got.map(|c| Value::from(pyjson::dumps_compact(&usage::counts_json(&c))));
        raised(id, &want, got);
    }
}

/// Enters the op's feature and retry flag for as long as the guards live.
fn context(op: &Value) -> (Option<usage::FeatureGuard>, Option<usage::RetryGuard>) {
    let f = op
        .get("feature")
        .and_then(Value::as_str)
        .map(usage::feature);
    let r = op
        .get("retry")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        .then(usage::retry);
    (f, r)
}

#[test]
fn entry_lines_match_python_bytes() {
    for (case, want) in cases("entry") {
        let id = text(&case["id"]).to_string();
        let dir = scratch(&format!("entry-{id}"));
        let log = dir.join("u.jsonl");
        let got = on_new_thread(|| {
            let clock = fake_clock();
            if let Some(now) = case.get("now").and_then(Value::as_str) {
                clock.now.set(local_time(now));
            }
            let _ctx = context(&case);
            let env = usage_env(&log);
            usage::record_in(
                &env,
                &clock,
                text(&case["provider"]),
                text(&case["model"]),
                &counts_of(&loads(&case["counts"])),
                case["ms"].as_i64().unwrap(),
                case.get("error").and_then(Value::as_str),
            )
        });
        match (got, want.get("raises")) {
            (Ok(()), None) => {
                let bytes = std::fs::read(&log).expect("a line written");
                assert!(
                    bytes == platform_lines(text(&want["out"])),
                    "case {id}: Rust wrote {:?}, Python {:?}",
                    String::from_utf8_lossy(&bytes),
                    want["out"]
                );
            }
            (Err(e), Some(err)) => assert_eq!(e.name(), text(err), "case {id}"),
            (got, _) => panic!("case {id}: Rust {got:?}, Python {want}"),
        }
    }
}

fn run_session(case: &Value, log: &Path) -> Result<(), PyError> {
    let clock = fake_clock();
    let env = usage_env(log);
    let mut meter: Option<Meter> = None;
    for op in case["ops"].as_array().unwrap() {
        clock.now.set(local_time(
            op.get("now").and_then(Value::as_str).unwrap_or(NOW),
        ));
        let _ctx = context(op);
        let t = |k: &str| op[k].as_f64().unwrap();
        match text(&op["op"]) {
            "set_feature" => usage::set_feature(text(&op["name"])),
            "call" => {
                let counts = match op.get("u") {
                    Some(u) => match text(&op["from"]) {
                        "anthropic" => usage::from_anthropic(&json_of(u))?,
                        "openai" => usage::from_openai(&json_of(u))?,
                        _ => usage::from_gemini(&json_of(u))?,
                    },
                    None => counts_of(&json_of(op.get("counts").unwrap_or(&serde_json::json!({})))),
                };
                clock.t.set(t("t0"));
                let mut call = Call::start(text(&op["provider"]), text(&op["model"]), &clock);
                if op.get("tokens").and_then(Value::as_bool).unwrap_or(true) {
                    call.tokens(counts, op.get("answered").and_then(Value::as_str));
                }
                clock.t.set(t("t1"));
                call.finish(&env, &clock, op.get("error").and_then(Value::as_str))?;
            }
            "meter" => {
                clock.t.set(t("t"));
                let every = op.get("every_s").and_then(Value::as_f64).unwrap_or(300.0);
                meter = Some(Meter::new(
                    text(&op["provider"]),
                    text(&op["model"]),
                    every,
                    &clock,
                ));
            }
            "add" => {
                clock.t.set(t("t"));
                let counts = counts_of(&json_of(&op["counts"]));
                meter.as_mut().unwrap().add(&counts, &env, &clock)?;
            }
            _ => {
                clock.t.set(t("t"));
                let error = op.get("error").and_then(Value::as_str);
                meter.as_mut().unwrap().flush(error, &env, &clock)?;
            }
        }
    }
    Ok(())
}

#[test]
fn session_matches_python() {
    for (case, want) in cases("session") {
        let id = text(&case["id"]).to_string();
        let dir = scratch(&format!("session-{id}"));
        let log = dir.join("u.jsonl");
        on_new_thread(|| run_session(&case, &log))
            .unwrap_or_else(|e| panic!("case {id}: {}", e.name()));
        assert_eq!(read_log(&log), text(&want["lines"]), "case {id}: lines");
        let entries = usage::load(&log, None).expect("load");
        assert_eq!(
            pyjson::dumps_compact(&Json::List(entries.clone())),
            text(&want["entries"]),
            "case {id}: entries"
        );
        let rows = usage::summarize(&entries, &["feature"], &Prices::default(), &zone(&case))
            .expect("summarize");
        assert_eq!(
            pyjson::dumps_compact(&Json::List(rows)),
            text(&want["rows"]),
            "case {id}: rows"
        );
    }
}

#[test]
fn load_matches_python() {
    for (case, want) in cases("load") {
        let id = text(&case["id"]);
        let dir = scratch(&format!("load-{id}"));
        let p = dir.join("usage.jsonl");
        if let Some(bytes) = file_bytes(&case) {
            std::fs::write(&p, bytes).unwrap();
        }
        let since = case.get("since").and_then(Value::as_str).map(local_time);
        let got = usage::load(&p, since.as_ref()).map(|es| {
            if case.get("features_only").is_some() {
                let feature = |e: &Json| match e {
                    Json::Object(entries) => json_value(pyjson::get(entries, "feature").unwrap()),
                    _ => unreachable!(),
                };
                Value::from(es.iter().map(feature).collect::<Vec<_>>())
            } else {
                Value::from(pyjson::dumps_compact(&Json::List(es)))
            }
        });
        raised(id, &want, got);
    }
}

fn json_value(v: &Json) -> Value {
    serde_json::from_str(&pyjson::dumps_compact(v)).expect("plain JSON")
}

#[test]
fn summarize_matches_python() {
    for (case, want) in cases("summarize") {
        let id = text(&case["id"]);
        let dir = scratch(&format!("summarize-{id}"));
        let prices = prices_of(&case, &dir);
        let entries = match case.get("entries") {
            Some(t) => match pyjson::loads(text(t)).expect("entries") {
                Json::List(es) => es,
                _ => panic!("{id}: entries is a list"),
            },
            None => {
                let p = dir.join("usage.jsonl");
                std::fs::write(&p, file_bytes(&case).unwrap()).unwrap();
                usage::load(&p, None).expect("load")
            }
        };
        let by: Vec<&str> = case
            .get("by")
            .and_then(Value::as_array)
            .map(|b| b.iter().map(text).collect())
            .unwrap_or_else(|| vec!["feature"]);
        let got = usage::summarize(&entries, &by, &prices, &zone(&case))
            .map(|rows| Value::from(pyjson::dumps_compact(&Json::List(rows))));
        raised(id, &want, got);
    }
}

#[test]
fn paths_match_python() {
    for (case, want) in cases("paths") {
        let id = text(&case["id"]);
        let env_map = case["env"].as_object().unwrap().clone();
        let env = move |name: &str| {
            env_map
                .get(name)
                .and_then(Value::as_str)
                .map(OsString::from)
        };
        let spell = |p: Option<PathBuf>| p.map(|p| p.to_string_lossy().into_owned());
        assert_eq!(
            spell(usage::path_in(&env)).as_deref(),
            want["usage"].as_str(),
            "case {id}: usage path"
        );
        assert_eq!(
            spell(pricing::path_in(&env)).as_deref(),
            want["prices"].as_str(),
            "case {id}: prices path"
        );
    }
}

/// What the golden cannot hold: integers past `i128`, which Python keeps exactly and this port refuses.
#[test]
fn integers_past_i128_are_refused_not_misread() {
    let e = pyjson::loads(r#"{"provider": "openai", "model": "gpt-5", "input": 1000000000000000000000000000000000000000}"#)
        .unwrap();
    let Json::Object(e) = e else { unreachable!() };
    assert_eq!(
        Prices::default().cost(&e, &Fixed(0)).map_err(PyError::name),
        Err("Unsupported")
    );
}

/// A price bound past `i128` in prices.json is refused where Python reads it, never taken as off-peak or short.
#[test]
fn price_bounds_past_i128_are_refused_not_misread() {
    let big = "10000000000000000000000000000000000000000";
    let files = [
        format!(
            r#"{{"prices": {{"deepseek": {{"deepseek-v4-pro": {{"in": 1, "out": 2, "peak": {{"utc": [[1, {big}]], "offpeak": 0.5}}}}}}}}}}"#
        ),
        format!(
            r#"{{"prices": {{"openai": {{"gpt-5": {{"in": 1, "out": 2, "long": [{big}, 2, 1.5]}}}}}}}}"#
        ),
    ];
    let entries = [
        r#"{"provider": "deepseek", "model": "deepseek-v4-pro", "input": 1000, "time": "2026-11-18T02:00:00Z"}"#,
        r#"{"provider": "openai", "model": "gpt-5", "input": 1000}"#,
    ];
    let dir = scratch("price-bounds-past-i128");
    for (file, entry) in files.iter().zip(entries) {
        let p = dir.join("prices.json");
        std::fs::write(&p, file).expect("write prices.json");
        let prices = Prices::load(&p).expect("prices load");
        let Json::Object(e) = pyjson::loads(entry).unwrap() else {
            unreachable!()
        };
        assert_eq!(
            prices.cost(&e, &Fixed(0)).map_err(PyError::name),
            Err("Unsupported"),
            "{entry}"
        );
    }
}
