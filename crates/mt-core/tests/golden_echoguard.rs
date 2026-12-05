//! Parity tiers 1 and 2: `mt_core::echoguard` against what `mt/echoguard.py` recorded in
//! `tests/golden/echoguard.json`: `words`, `covered`, every answer of the timed guard scripts, and after every op of
//! the gate scripts the events let through, the mode, the drop count and the guard calls. Each gate event arrives
//! through its line in the event log (`mt_core::events::LogRecord`).

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use mt_core::echoguard::{EchoGate, EchoGuard, Judge, Params, Span, covered, words};
use mt_core::events::{Event, LogRecord};
use serde_json::{Value, json};

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/echoguard.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/echoguard.json is missing: run python tests/golden_test.py --write echoguard <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/echoguard.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a [Value] {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is not a number"))
}

fn opt_num(v: &Value) -> Option<f64> {
    if v.is_null() { None } else { Some(num(v)) }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("{v} is not a string"))
}

fn span(v: &Value) -> Option<Span> {
    v.as_array().map(|a| (num(&a[0]), num(&a[1])))
}

fn params(v: &Value) -> Params {
    let mut p = Params::default();
    for (k, x) in v.as_object().expect("params") {
        match k.as_str() {
            "window_s" => p.window_s = num(x),
            "short_window_s" => p.short_window_s = num(x),
            "share" => p.share = num(x),
            "tail_words" => p.tail_words = x.as_u64().expect("tail_words") as usize,
            "keep_s" => p.keep_s = num(x),
            "active_margin_s" => p.active_margin_s = num(x),
            "overlap" => p.overlap = num(x),
            "pad_s" => p.pad_s = num(x),
            "near_s" => p.near_s = num(x),
            other => panic!("unknown parameter {other}"),
        }
    }
    p
}

/// Runs a guard op and gives its answer (null for the ops that feed); `None` when the op is not a guard op.
fn guard_op(g: &EchoGuard, op: &[Value]) -> Option<Value> {
    Some(match text(&op[0]) {
        "heard" => {
            let times = match (opt_num(&op[3]), opt_num(&op[4])) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            };
            g.heard(text(&op[1]), num(&op[2]), times);
            Value::Null
        }
        "heard_speech" => {
            g.heard_speech(num(&op[1]), num(&op[2]), num(&op[3]));
            Value::Null
        }
        "activity" => {
            g.activity(num(&op[1]));
            Value::Null
        }
        "boundary" => {
            g.boundary();
            Value::Null
        }
        "is_echo" => json!(g.is_echo(
            text(&op[1]),
            num(&op[2]),
            op[3].as_bool().expect("whole"),
            opt_num(&op[4]),
            span(&op[5]),
        )),
        "recently_heard" => json!(g.recently_heard(num(&op[1]))),
        _ => return None,
    })
}

#[test]
fn words_match_python_golden() {
    let g = golden();
    for case in cases(&g, "words") {
        assert_eq!(
            json!(words(text(&case["in"]))),
            case["out"],
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn covered_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "covered") {
        let intervals: Vec<Span> = case["intervals"]
            .as_array()
            .expect("intervals")
            .iter()
            .map(|v| span(v).expect("an interval"))
            .collect();
        let got = covered(
            span(&case["span"]).expect("span"),
            intervals,
            num(&case["pad"]),
        );
        assert_eq!(json!(got), case["out"], "case {}", case["id"]);
    }
}

#[test]
fn guard_scripts_match_python_golden() {
    let g = golden();
    let mut steps = 0;
    for case in cases(&g, "guard") {
        let id = &case["id"];
        let guard = EchoGuard::new(params(&case["params"]));
        for (n, step) in case["ops"].as_array().expect("ops").iter().enumerate() {
            let op = step["op"].as_array().expect("an op");
            let out =
                guard_op(&guard, op).unwrap_or_else(|| panic!("case {id} step {n}: unknown op"));
            assert_eq!(out, step["out"], "case {id} step {n}: {op:?}");
            steps += 1;
        }
    }
    assert!(steps > 0, "no steps");
}

/// The Python tests' scripted guards: an echo when the text starts with `prefix`, holds `contains` and the gate's
/// clock has reached `from`.
struct Fake {
    heard: Cell<bool>,
    prefix: Option<String>,
    contains: Option<String>,
    from: Option<f64>,
}

enum Inner {
    Real(Arc<EchoGuard>),
    Fake(Fake),
}

/// Records every `is_echo` call the gate makes, as the golden script's probe does.
struct Probe {
    inner: Inner,
    clock: Cell<f64>,
    judged: RefCell<Vec<Value>>,
}

impl Judge for Probe {
    fn recently_heard(&self, now: f64) -> bool {
        match &self.inner {
            Inner::Real(g) => g.recently_heard(now),
            Inner::Fake(f) => f.heard.get(),
        }
    }

    fn judge(&self, text: &str, now: f64, since: Option<f64>, span: Option<Span>) -> bool {
        self.judged
            .borrow_mut()
            .push(json!([text, now, since, span.map(|(a, b)| [a, b])]));
        match &self.inner {
            Inner::Real(g) => Judge::judge(g, text, now, since, span),
            Inner::Fake(f) => {
                f.prefix.as_deref().is_none_or(|p| text.starts_with(p))
                    && f.contains.as_deref().is_none_or(|c| text.contains(c))
                    && f.from.is_none_or(|t| self.clock.get() >= t)
            }
        }
    }
}

fn events(out: Vec<Event>) -> Value {
    json!(
        out.into_iter()
            .map(|event| {
                let line = LogRecord { t: 0.0, event }
                    .to_line()
                    .expect("a loggable event");
                let v: Value = serde_json::from_str(&line).expect("a log line");
                json!([v["kind"], v["text"]])
            })
            .collect::<Vec<_>>()
    )
}

#[test]
fn gate_scripts_match_python_golden() {
    let g = golden();
    let mut steps = 0;
    for case in cases(&g, "gate") {
        let id = &case["id"];
        let spec = &case["guard"];
        let inner = if let Some(p) = spec.get("real") {
            Inner::Real(Arc::new(EchoGuard::new(params(p))))
        } else {
            let f = &spec["fake"];
            Inner::Fake(Fake {
                heard: Cell::new(f["heard"].as_bool().expect("heard")),
                prefix: f.get("prefix").and_then(Value::as_str).map(str::to_owned),
                contains: f.get("contains").and_then(Value::as_str).map(str::to_owned),
                from: f.get("from").and_then(Value::as_f64),
            })
        };
        let probe = Probe {
            inner,
            clock: Cell::new(0.0),
            judged: RefCell::new(Vec::new()),
        };
        let switch_words = case["switch_words"].as_u64().expect("switch_words") as usize;
        let mut gate = EchoGate::new(probe, num(&case["hold_s"]), switch_words);
        for (n, step) in case["ops"].as_array().expect("ops").iter().enumerate() {
            let op = step["op"].as_array().expect("an op");
            let out = match text(&op[0]) {
                "feed" => {
                    let now = num(&op[3]);
                    let record = LogRecord::parse(text(&step["line"]))
                        .unwrap_or_else(|e| panic!("case {id} step {n}: {e}"));
                    assert_eq!(record.t, now, "case {id} step {n}: the line's time");
                    gate.guard().clock.set(now);
                    events(gate.feed(record.event, now))
                }
                "poll" => {
                    let now = num(&op[1]);
                    gate.guard().clock.set(now);
                    events(gate.poll(now))
                }
                "flush" => {
                    let now = num(&op[1]);
                    gate.guard().clock.set(now);
                    events(gate.flush(now))
                }
                "set_heard" => match &gate.guard().inner {
                    Inner::Fake(f) => {
                        f.heard.set(op[1].as_bool().expect("a bool"));
                        Value::Null
                    }
                    Inner::Real(_) => panic!("case {id} step {n}: set_heard on a real guard"),
                },
                _ => match &gate.guard().inner {
                    Inner::Real(guard) => guard_op(guard, op)
                        .unwrap_or_else(|| panic!("case {id} step {n}: unknown op")),
                    Inner::Fake(_) => panic!("case {id} step {n}: a guard op on a scripted guard"),
                },
            };
            let judged = gate.guard().judged.take();
            assert_eq!(
                json!({"out": out, "mode": gate.mode().as_str(), "dropped": gate.dropped(), "judged": judged}),
                json!({"out": step["out"], "mode": step["mode"], "dropped": step["dropped"], "judged": step["judged"]}),
                "case {id} step {n}: {op:?}"
            );
            steps += 1;
        }
    }
    assert!(steps > 0, "no steps");
}

#[test]
fn guard_shared_across_threads_answers_as_on_one() {
    let g = golden();
    let case = cases(&g, "guard")
        .iter()
        .find(|c| c["id"] == "from-test-echo-guard-audio-times")
        .expect("the audio-times script");
    let ops: Vec<&[Value]> = case["ops"]
        .as_array()
        .expect("ops")
        .iter()
        .map(|s| s["op"].as_array().expect("an op").as_slice())
        .collect();
    let (feeding, asking): (Vec<&[Value]>, Vec<&[Value]>) = ops
        .iter()
        .partition(|op| !matches!(text(&op[0]), "is_echo" | "recently_heard"));

    // What each question may answer while feeding is under way: its answer after some prefix of the feed.
    let one = Arc::new(EchoGuard::default());
    let mut allowed: Vec<Vec<Value>> = vec![Vec::new(); asking.len()];
    for k in 0..=feeding.len() {
        for (j, op) in asking.iter().enumerate() {
            let answer = ask(&one, op);
            if !allowed[j].contains(&answer) {
                allowed[j].push(answer);
            }
        }
        if let Some(op) = feeding.get(k) {
            guard_op(&one, op);
        }
    }
    let want: Vec<Value> = asking.iter().map(|op| ask(&one, op)).collect();

    let shared = Arc::new(EchoGuard::default());
    let start = std::sync::Barrier::new(2);
    let during = std::thread::scope(|s| {
        s.spawn(|| {
            start.wait();
            for op in &feeding {
                guard_op(&shared, op);
            }
        });
        let asker = s.spawn(|| {
            start.wait();
            let mut seen = Vec::new();
            for _ in 0..200 {
                seen.extend(
                    asking
                        .iter()
                        .enumerate()
                        .map(|(j, op)| (j, ask(&shared, op))),
                );
            }
            seen
        });
        asker.join().expect("the asking thread")
    });
    for (j, answer) in during {
        assert!(
            allowed[j].contains(&answer),
            "{:?} answered {answer} while fed, never so after any prefix of the feed",
            asking[j]
        );
    }
    let got: Vec<Value> = asking.iter().map(|op| ask(&shared, op)).collect();
    assert_eq!(got, want);
}

/// Asks through the shared handle, `Judge` in scope, as the session will.
fn ask(g: &Arc<EchoGuard>, op: &[Value]) -> Value {
    match text(&op[0]) {
        "is_echo" => json!(g.is_echo(
            text(&op[1]),
            num(&op[2]),
            op[3].as_bool().expect("whole"),
            opt_num(&op[4]),
            span(&op[5]),
        )),
        "recently_heard" => json!(g.recently_heard(num(&op[1]))),
        other => panic!("{other} is not a question"),
    }
}
