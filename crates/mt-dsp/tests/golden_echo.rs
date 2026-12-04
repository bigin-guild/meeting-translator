//! Parity tier 4: `mt_dsp::echo` against what `mt/echo.py` recorded in `tests/golden/echo.json` and
//! `tests/golden/audio/echo/`: `Reference` scripts (adds and gets on the timeline) and `cancel_echo` scenarios (a
//! fictional voice delayed and scaled into a capture with fictional meeting speech, subtracted chunk by chunk).

use mt_dsp::echo::{CancelEcho, CancelParams, Reference};
use serde_json::Value;

// Largest difference allowed from Python's reference samples (float, int16 scale).
const MAX_ABS_DIFF_REF: f32 = 0.0;
// Largest difference allowed from Python's output samples (int16): 1, the largest measured (ngưỡng tạm, chờ duyệt).
// numpy sums the normal equations (BLAS) and solves them (LAPACK) in another order, so a sample near an integer can
// truncate the other way.
const MAX_ABS_DIFF: i32 = 1;
// Largest difference allowed from Python's `stats["strength"]` after a chunk: the largest measured (ngưỡng tạm, chờ
// duyệt). numpy 2 runs the FFT and the dot products of a float32 signal in float32; the port runs them in f64.
const MAX_STRENGTH_DIFF: f64 = 1.76e-7;
// How much less echo (dB, second half) the Rust output may remove than Python's.
const MAX_REMOVED_SHORTFALL_DB: f64 = 0.0;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");

fn golden() -> Value {
    let raw = std::fs::read_to_string(format!("{GOLDEN}/echo.json")).expect(
        "tests/golden/echo.json is missing: run python tests/golden_test.py --write echo <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/echo.json is not valid JSON")
}

fn bytes(file: &Value, suffix: &str) -> Vec<u8> {
    let name = file.as_str().expect("a file name");
    assert!(name.ends_with(suffix), "{name} is not {suffix}");
    std::fs::read(format!("{GOLDEN}/audio/echo/{name}"))
        .unwrap_or_else(|e| panic!("audio/echo/{name}: {e}"))
}

fn int16(file: &Value) -> Vec<i16> {
    bytes(file, ".i16")
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn float32(file: &Value) -> Vec<f32> {
    bytes(file, ".f32")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f32::from_le_bytes(b))
        .collect()
}

fn cases<'a>(golden: &'a Value, kind: &str) -> &'a Vec<Value> {
    let cases = golden[kind].as_array().expect("a list of cases");
    assert!(!cases.is_empty(), "no {kind} case in the golden");
    cases
}

fn usize_at(op: &Value, i: usize) -> usize {
    usize::try_from(op[i].as_u64().expect("a count")).unwrap()
}

fn slice(x: &[i16], op: &Value) -> Vec<i16> {
    let (start, len) = (usize_at(op, 1), usize_at(op, 2));
    x[start..start + len].to_vec()
}

#[test]
fn reference_scripts_match_python_golden() {
    let golden = golden();
    let (mut failures, mut compared, mut worst) = (Vec::new(), 0usize, 0.0f32);
    for case in cases(&golden, "reference") {
        let id = case["id"].as_str().unwrap();
        let x = int16(&case["in"]);
        let want = float32(&case["out"]);
        let reference = Reference::new(case["seconds"].as_f64().unwrap());
        let mut got = Vec::new();
        for (step, o) in case["ops"].as_array().unwrap().iter().enumerate() {
            let op = &o["op"];
            match op[0].as_str().unwrap() {
                "add" => {
                    let rate = u32::try_from(op[3].as_u64().unwrap()).unwrap();
                    let res = reference.add(&slice(&x, op), rate, op[4].as_f64().unwrap());
                    let have = match res {
                        Ok(()) => Value::from(reference.run_id()),
                        Err(_) => Value::from("error"),
                    };
                    if have != o["out"] {
                        failures.push(format!(
                            "{id}: step {step} {op}: {have}, Python {}",
                            o["out"]
                        ));
                    }
                }
                "get" => {
                    let y = reference.get(op[1].as_i64().unwrap(), usize_at(op, 2));
                    assert_eq!(Value::from(y.len()), o["out"], "{id}: step {step}");
                    got.extend(y);
                }
                other => panic!("{id}: unknown op {other}"),
            }
        }
        let diff = want
            .iter()
            .zip(&got)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        let differing = want.iter().zip(&got).filter(|(a, b)| a != b).count();
        println!(
            "{id}: {} samples (Python {}), largest difference {diff}, {differing} differ",
            got.len(),
            want.len()
        );
        compared += want.len().min(got.len());
        worst = worst.max(diff);
        if got.len() != want.len() || diff > MAX_ABS_DIFF_REF {
            failures.push(format!(
                "{id}: {} samples, Python {}; largest difference {diff}",
                got.len(),
                want.len()
            ));
        }
    }
    println!("reference: {compared} samples compared, largest difference {worst}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn params(p: &Value) -> CancelParams {
    CancelParams {
        window_s: p["window_s"].as_f64().unwrap(),
        max_delay_s: p["max_delay_s"].as_f64().unwrap(),
        taps: usize::try_from(p["taps"].as_u64().unwrap()).unwrap(),
        memory: p["memory"].as_f64().unwrap(),
        recheck_chunks: usize::try_from(p["recheck_chunks"].as_u64().unwrap()).unwrap(),
    }
}

// Runs one scenario as Python did; returns the output and the per-feed mismatches.
fn run_cancel(case: &Value) -> (Vec<i16>, Vec<String>, f64) {
    let id = case["id"].as_str().unwrap();
    let voice = int16(&case["voice"]);
    let capture = int16(&case["capture"]);
    let reference = Reference::default();
    let mut cancel = CancelEcho::new(params(&case["params"]));
    let rate = u32::try_from(case["rate"].as_u64().unwrap()).unwrap();
    let (mut out, mut failures, mut worst) = (Vec::new(), Vec::new(), 0.0f64);
    for (step, o) in case["ops"].as_array().unwrap().iter().enumerate() {
        let op = &o["op"];
        match op[0].as_str().unwrap() {
            "add" => {
                reference
                    .add(&slice(&voice, op), rate, op[3].as_f64().unwrap())
                    .expect("a valid rate");
                if reference.run_id() != o["out"] {
                    failures.push(format!(
                        "{id}: step {step}: run {}, Python {}",
                        reference.run_id(),
                        o["out"]
                    ));
                }
            }
            "feed" => {
                let y = cancel.process(&slice(&capture, op), &reference, op[3].as_f64().unwrap());
                let st = cancel.stats();
                let want = &o["out"];
                let offset = st.offset.map_or(Value::Null, Value::from);
                if y.len() != want[0] || offset != want[1] {
                    failures.push(format!(
                        "{id}: step {step}: {} samples, offset {offset}; Python {want}",
                        y.len()
                    ));
                }
                match (st.strength, want[2].as_f64()) {
                    (None, None) => {}
                    (Some(a), Some(b)) => {
                        worst = worst.max((a - b).abs());
                        if (a - b).abs() > MAX_STRENGTH_DIFF {
                            failures.push(format!("{id}: step {step}: strength {a}, Python {b}"));
                        }
                    }
                    (a, _) => failures.push(format!(
                        "{id}: step {step}: strength {a:?}, Python {}",
                        want[2]
                    )),
                }
                out.extend(y);
            }
            other => panic!("{id}: unknown op {other}"),
        }
    }
    (out, failures, worst)
}

#[test]
fn cancel_matches_python_golden() {
    let golden = golden();
    let (mut failures, mut compared, mut worst, mut worst_strength) =
        (Vec::new(), 0usize, 0i32, 0.0f64);
    for case in cases(&golden, "cancel") {
        let id = case["id"].as_str().unwrap();
        let want = int16(&case["out"]);
        let (got, problems, strength) = run_cancel(case);
        failures.extend(problems);
        let diffs: Vec<i32> = want
            .iter()
            .zip(&got)
            .map(|(&a, &b)| (i32::from(a) - i32::from(b)).abs())
            .collect();
        let diff = diffs.iter().copied().max().unwrap_or(0);
        let differing = diffs.iter().filter(|&&d| d != 0).count();
        let first = diffs.iter().position(|&d| d != 0);
        println!(
            "{id}: {} samples (Python {}), largest difference {diff}, {differing} differ, first at {first:?}, \
             largest strength difference {strength:e}",
            got.len(),
            want.len()
        );
        compared += want.len().min(got.len());
        worst = worst.max(diff);
        worst_strength = worst_strength.max(strength);
        if got.len() != want.len() || diff > MAX_ABS_DIFF {
            failures.push(format!(
                "{id}: {} samples, Python {}; largest difference {diff}",
                got.len(),
                want.len()
            ));
        }
    }
    println!(
        "cancel: {compared} samples compared, largest difference {worst}, largest strength difference {worst_strength:e}"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn db(a: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for v in a {
        sum += v * v;
        n += 1;
    }
    10.0 * (sum / n as f64 + 1e-9).log10()
}

#[test]
fn echo_removed_is_not_less_than_python() {
    let golden = golden();
    let mut checked = 0;
    let mut failures = Vec::new();
    for case in cases(&golden, "cancel") {
        if case["clean"].is_null() {
            continue;
        }
        let id = case["id"].as_str().unwrap();
        let capture = int16(&case["capture"]);
        let clean = int16(&case["clean"]);
        let (got, _, _) = run_cancel(case);
        let half = got.len() / 2..got.len();
        let echo = db(half
            .clone()
            .map(|i| f64::from(capture[i]) - f64::from(clean[i])));
        let left = db(half.map(|i| f64::from(got[i]) - f64::from(clean[i])));
        let removed = echo - left;
        let python = case["removed_db"].as_f64().unwrap();
        println!("{id}: removed {removed:.4} dB, Python {python:.4} dB");
        if removed < python - MAX_REMOVED_SHORTFALL_DB {
            failures.push(format!("{id}: removed {removed} dB, Python {python} dB"));
        }
        checked += 1;
    }
    assert!(checked > 0, "no cancel case records clean");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
