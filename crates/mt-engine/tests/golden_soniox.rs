//! Parity tier 2: `mt_engine::soniox` against what `mt/soniox.py` emitted for the fictional server messages recorded
//! in `tests/golden/soniox.json`: every event (as its event-log line), token time, speech time and repair request, in
//! order, with a `msg` marker before each message.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use mt_core::events::LogRecord;
use mt_engine::soniox::{
    Output, Repair, RepairError, RepairRequest, Transcriber, language_hints, tail_span,
};
use serde_json::{Value, json};

/// The golden script fixes `time.monotonic()` inside `mt.soniox` to this, so the `mishear` payload's `ms` is 0.
const CLOCK: f64 = 5000.0;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/soniox.json"
    );
    let raw = std::fs::read_to_string(path)
        .expect("tests/golden/soniox.json is missing: run python tests/golden_test.py --write soniox <baseline label>");
    serde_json::from_str(&raw).expect("tests/golden/soniox.json is not valid JSON")
}

fn op(output: Output) -> Value {
    match output {
        Output::Event(event) => json!([
            "event",
            LogRecord::at(0.0, event).to_line().expect("a log line")
        ]),
        Output::Tokens { finals, heard } => json!([
            "tokens",
            finals
                .iter()
                .map(|(t, a, b)| json!([t, a, b]))
                .collect::<Vec<_>>(),
            heard.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        ]),
        Output::Speech {
            speaker,
            start_ms,
            end_ms,
        } => json!(["speech", speaker, start_ms, end_ms]),
    }
}

fn scripted_repair(answers: &Value, dst: &str, ops: Arc<Mutex<Vec<Value>>>) -> Repair {
    let left: Mutex<VecDeque<Value>> = Mutex::new(
        answers
            .as_array()
            .expect("answers")
            .iter()
            .cloned()
            .collect(),
    );
    let repair = move |r: &RepairRequest| {
        ops.lock()
            .unwrap()
            .push(json!(["repair", r.before, r.head, r.rest, r.langs, r.dst]));
        let answer = left
            .lock()
            .unwrap()
            .pop_front()
            .expect("the golden has an answer for every request");
        if let Some(text) = answer["text"].as_str() {
            Ok(text.to_string())
        } else if let Some(error) = answer["error"].as_str() {
            Err(RepairError::Failed(error.to_string()))
        } else {
            Err(RepairError::Timeout)
        }
    };
    Repair::new(Arc::new(repair), dst, Box::new(|| CLOCK))
}

fn replay(case: &Value) -> Vec<Value> {
    let ops = Arc::new(Mutex::new(Vec::new()));
    let translate = case["translate"].as_bool().expect("translate");
    let dst = case["dst"].as_str().expect("dst");
    let repair = (!case["repair"].is_null())
        .then(|| scripted_repair(&case["repair"], dst, Arc::clone(&ops)));
    let mut machine = Transcriber::new(translate, repair);
    if let Some(t0) = case["t0"].as_f64() {
        machine.set_t0(t0);
    }
    let sink = Arc::clone(&ops);
    let mut out = move |o: Output| sink.lock().unwrap().push(op(o));
    for (n, msg) in case["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .enumerate()
    {
        ops.lock().unwrap().push(json!(["msg", n]));
        let finished = machine
            .message(&msg.to_string(), &mut out)
            .expect("a recorded message is valid");
        if finished {
            break;
        }
    }
    machine.finish(&mut out);
    ops.lock().unwrap().clone()
}

#[test]
fn streams_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in golden["streams"].as_array().expect("streams") {
        let id = case["id"].as_str().expect("id");
        let want = case["ops"].as_array().expect("ops");
        let got = replay(case);
        if let Some(n) = (0..want.len().max(got.len())).find(|&n| want.get(n) != got.get(n)) {
            failures.push(format!(
                "{id} step {n}: golden {} != rust {}",
                want.get(n).map_or("(none)".into(), Value::to_string),
                got.get(n).map_or("(none)".into(), Value::to_string)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn tail_span_and_hints_match_python_golden() {
    let golden = golden();
    for case in golden["tail_spans"].as_array().expect("tail_spans") {
        let toks: Vec<(String, f64, f64)> = case["toks"]
            .as_array()
            .expect("toks")
            .iter()
            .map(|t| {
                (
                    t[0].as_str().unwrap().to_string(),
                    t[1].as_f64().unwrap(),
                    t[2].as_f64().unwrap(),
                )
            })
            .collect();
        let words = case["words"].as_u64().expect("words") as usize;
        let got = tail_span(&toks, words)
            .map(|(a, b)| json!([a, b]))
            .unwrap_or(Value::Null);
        assert_eq!(got, case["out"], "tail_spans {}", case["id"]);
    }
    for case in golden["hints"].as_array().expect("hints") {
        let got = language_hints(case["src"].as_str().unwrap(), case["dst"].as_str().unwrap());
        assert_eq!(json!(got), case["out"], "hints {}", case["id"]);
    }
}
