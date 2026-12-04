//! Parity tiers 4 and 1: `mt_dsp::pitch` against what `mt/pitch.py` recorded in `tests/golden/pitch.json` and
//! `tests/golden/audio/pitch/`: the F0 of every frame and the sentence verdict on synthetic voices, `Tape` scripts,
//! and `Genders` scripts on fictional F0.

use mt_core::voices::Gender;
use mt_dsp::pitch::{Genders, SentencePitch, Stretch, Tape, f0_frames, sentence_gender};
use serde_json::{Value, json};

// Largest difference allowed from Python's F0 of a frame (Hz): 0, every frame's lag is Python's.
const MAX_ABS_DIFF_HZ: f64 = 0.0;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");

fn golden() -> Value {
    let raw = std::fs::read_to_string(format!("{GOLDEN}/pitch.json")).expect(
        "tests/golden/pitch.json is missing: run python tests/golden_test.py --write pitch <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/pitch.json is not valid JSON")
}

fn bytes(file: &Value, suffix: &str) -> Vec<u8> {
    let name = file.as_str().expect("a file name");
    assert!(name.ends_with(suffix), "{name} is not {suffix}");
    std::fs::read(format!("{GOLDEN}/audio/pitch/{name}"))
        .unwrap_or_else(|e| panic!("audio/pitch/{name}: {e}"))
}

fn int16(file: &Value) -> Vec<i16> {
    bytes(file, ".i16")
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn float64(file: &Value) -> Vec<f64> {
    bytes(file, ".f64")
        .as_chunks::<8>()
        .0
        .iter()
        .map(|&b| f64::from_le_bytes(b))
        .collect()
}

fn gender(g: Option<Gender>) -> Value {
    g.map_or(Value::Null, |g| json!(g.as_str()))
}

fn sentence(s: SentencePitch) -> Value {
    json!([gender(s.gender), s.hz, s.frames])
}

fn cases<'a>(golden: &'a Value, kind: &str) -> &'a Vec<Value> {
    let cases = golden[kind].as_array().expect("a list of cases");
    assert!(!cases.is_empty(), "no {kind} case in the golden");
    cases
}

#[test]
fn frames_match_python_golden() {
    let golden = golden();
    let (mut failures, mut compared, mut worst) = (Vec::new(), 0usize, 0.0f64);
    for case in cases(&golden, "frames") {
        let id = case["id"].as_str().unwrap();
        let rate = u32::try_from(case["rate"].as_u64().unwrap()).unwrap();
        let x = int16(&case["in"]);
        let want = float64(&case["out"]);
        let got = f0_frames(&x, rate);
        let diff = want
            .iter()
            .zip(&got)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        let differing = want.iter().zip(&got).filter(|(a, b)| a != b).count();
        println!(
            "{id}: {} frames (Python {}), largest difference {diff} Hz, {differing} differ",
            got.len(),
            want.len()
        );
        compared += want.len().min(got.len());
        worst = worst.max(diff);
        if got.len() != want.len() || diff > MAX_ABS_DIFF_HZ {
            failures.push(format!(
                "{id}: {} frames, Python {}; largest difference {diff} Hz",
                got.len(),
                want.len()
            ));
        }
        let verdict = sentence(sentence_gender(&x, rate));
        if verdict != case["sentence"] {
            failures.push(format!(
                "{id}: sentence_gender {verdict}, Python {}",
                case["sentence"]
            ));
        }
    }
    println!("{compared} frames compared, largest difference {worst} Hz");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `(start + i) mod 2^16` as int16 for i in 0..n, little-endian: the golden's counting samples.
fn counting(start: i64, n: i64) -> Vec<u8> {
    (start..start + n)
        .flat_map(|v| ((v.rem_euclid(65536)) as u16 as i16).to_le_bytes())
        .collect()
}

/// Samples as runs of consecutive values (each one more than the last, wrapping as int16): `[first, count]`.
fn runs(x: &[i16]) -> Value {
    let mut out: Vec<(i16, u64)> = Vec::new();
    for &v in x {
        match out.last_mut() {
            Some((first, n)) if first.wrapping_add(*n as i16) == v => *n += 1,
            _ => out.push((v, 1)),
        }
    }
    json!(out)
}

#[test]
fn tape_scripts_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in cases(&golden, "tape") {
        let id = case["id"].as_str().unwrap();
        let rate = u32::try_from(case["rate"].as_u64().unwrap()).unwrap();
        let mut tape = Tape::new(case["keep_s"].as_f64().unwrap(), rate);
        for (n, step) in case["ops"].as_array().unwrap().iter().enumerate() {
            let op = step["op"].as_array().unwrap();
            let got = match op[0].as_str().unwrap() {
                "write" => {
                    tape.write(&counting(op[1].as_i64().unwrap(), op[2].as_i64().unwrap()));
                    json!({"op": op, "total": tape.total()})
                }
                "get" => {
                    let x = tape.get(op[1].as_f64().unwrap(), op[2].as_f64().unwrap());
                    json!({"op": op, "out": runs(&x)})
                }
                other => panic!("{id}: unknown tape op {other}"),
            };
            if got != *step {
                failures.push(format!("{id} step {n}: golden {step} != now {got}"));
                break;
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The fictional F0 of a stretch: one frame per 20 ms hop as `f0_frames` would find (a 40 ms frame), each at
/// its centre taking the hz of the timeline's first segment holding it; none outside every segment.
fn fictional(timeline: &[Value], s: &Stretch) -> Vec<f64> {
    let span = s.end_ms - s.start_ms;
    if span < 40.0 {
        return Vec::new();
    }
    let count = ((span - 40.0) / 20.0).floor() as i64 + 1;
    (0..count)
        .filter_map(|k| {
            let t = s.start_ms + 20.0 * k as f64 + 20.0;
            timeline.iter().find_map(|seg| {
                let (a, b) = (seg[0].as_f64().unwrap(), seg[1].as_f64().unwrap());
                (a <= t && t < b).then(|| seg[2].as_f64().unwrap())
            })
        })
        .collect()
}

fn opt_str(v: &Value) -> Option<&str> {
    v.as_str()
}

fn stats(g: &Genders, spk: &str) -> Value {
    let st = g.stats(spk);
    json!([st.hz, st.frames, gender(st.gender), g.settled(Some(spk))])
}

#[test]
fn genders_scripts_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in cases(&golden, "genders") {
        let id = case["id"].as_str().unwrap();
        let timeline = case["f0"].as_array().unwrap();
        let mut g = Genders::default();
        let measure = |g: &mut Genders, due: Option<Stretch>| match due {
            Some(s) => g.measured(&s.speaker, &fictional(timeline, &s)),
            None => Vec::new(),
        };
        for (n, step) in case["ops"].as_array().unwrap().iter().enumerate() {
            let op = step["op"].as_array().unwrap();
            let got = match op[0].as_str().unwrap() {
                "speech" | "flush" => {
                    let due = if op[0] == "speech" {
                        g.speech(
                            op[1].as_str().unwrap(),
                            op[2].as_f64().unwrap(),
                            op[3].as_f64().unwrap(),
                        )
                    } else {
                        g.flush()
                    };
                    let out = measure(&mut g, due);
                    let mut shown: Vec<String> = out.clone();
                    if let Some(spk) = op.get(1).and_then(Value::as_str)
                        && !shown.iter().any(|s| s == spk)
                    {
                        shown.push(spk.to_owned());
                    }
                    let st: serde_json::Map<String, Value> =
                        shown.iter().map(|s| (s.clone(), stats(&g, s))).collect();
                    json!({"op": op, "out": out, "stats": st})
                }
                "gender" => json!({"op": op, "out": gender(g.gender(opt_str(&op[1])))}),
                "settled" => json!({"op": op, "out": g.settled(opt_str(&op[1]))}),
                other => panic!("{id}: unknown genders op {other}"),
            };
            if got != *step {
                failures.push(format!("{id} step {n}: golden {step} != now {got}"));
                break;
            }
        }
        let end: serde_json::Map<String, Value> = case["end"]
            .as_object()
            .unwrap()
            .keys()
            .map(|s| (s.clone(), stats(&g, s)))
            .collect();
        if Value::Object(end.clone()) != case["end"] {
            failures.push(format!(
                "{id} at the end: golden {} != now {}",
                case["end"],
                Value::Object(end)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
