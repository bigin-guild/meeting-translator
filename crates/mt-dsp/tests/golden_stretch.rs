//! Parity tier 4: `mt_dsp::stretch` against the samples `mt/pace.py` recorded in `tests/golden/stretch.json` and
//! `tests/golden/audio/stretch/`.

use mt_dsp::stretch;
use serde_json::Value;

// Largest sample difference allowed from Python's output: 0, the port matches sample for sample.
const MAX_ABS_DIFF: i32 = 0;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");

fn golden() -> Value {
    let raw = std::fs::read_to_string(format!("{GOLDEN}/stretch.json")).expect(
        "tests/golden/stretch.json is missing: run python tests/golden_test.py --write stretch <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/stretch.json is not valid JSON")
}

fn samples(file: &Value) -> Vec<i16> {
    let name = file.as_str().expect("a file name");
    let bytes = std::fs::read(format!("{GOLDEN}/audio/stretch/{name}"))
        .unwrap_or_else(|e| panic!("audio/stretch/{name}: {e}"));
    assert_eq!(
        bytes.len() % 2,
        0,
        "audio/stretch/{name} has an odd byte count"
    );
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn run(case: &Value) -> (Vec<i16>, Vec<i16>) {
    let tempo = f64::from_bits(
        u64::from_str_radix(case["tempo_bits"].as_str().expect("tempo_bits"), 16)
            .expect("tempo_bits are 16 hex digits"),
    );
    let rate =
        u32::try_from(case["rate"].as_u64().expect("rate is a count")).expect("rate fits u32");
    let x = samples(&case["in"]);
    assert_eq!(
        x.len() as u64,
        case["in_len"].as_u64().unwrap(),
        "case {}: input length",
        case["id"]
    );
    (stretch(&x, tempo, rate), samples(&case["out"]))
}

#[derive(Default)]
struct Measure {
    max_abs: i32,
    differing: usize,
    first: Option<(usize, i16, i16)>,
}

fn measure(got: &[i16], want: &[i16]) -> Measure {
    let mut m = Measure::default();
    for (i, (&g, &w)) in got.iter().zip(want).enumerate() {
        let d = (i32::from(g) - i32::from(w)).abs();
        if d > 0 {
            m.differing += 1;
            m.max_abs = m.max_abs.max(d);
            m.first.get_or_insert((i, g, w));
        }
    }
    m
}

#[test]
fn stretch_matches_python_golden() {
    let g = golden();
    let cases = g["stretch"].as_array().expect("no `stretch` cases");
    assert!(cases.len() >= 20, "the corpus is missing");
    let (mut worst, mut differing, mut samples_total, mut failures) = (0, 0, 0, Vec::new());
    for case in cases {
        let id = &case["id"];
        let (got, want) = run(case);
        let m = measure(&got, &want);
        println!(
            "stretch {id}: len rust {} python {}, max |diff| {}, differing samples {}, first {:?}",
            got.len(),
            want.len(),
            m.max_abs,
            m.differing,
            m.first
        );
        worst = worst.max(m.max_abs);
        differing += m.differing;
        samples_total += want.len();
        if got.len() != want.len() || m.max_abs > MAX_ABS_DIFF {
            failures.push(format!(
                "{id}: len {} vs Python's {}, max |diff| {} over {} samples, first (index, rust, python) {:?}",
                got.len(),
                want.len(),
                m.max_abs,
                m.differing,
                m.first
            ));
        }
    }
    println!(
        "stretch total: {} cases, {samples_total} samples, max |diff| {worst}, differing samples {differing}",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "past tolerance {MAX_ABS_DIFF}:\n{}",
        failures.join("\n")
    );
}

// Hz from the rising zero crossings, interpolated between samples.
fn zero_crossing_hz(y: &[i16], rate: u32) -> f64 {
    let mut times = Vec::new();
    for i in 1..y.len() {
        let (a, b) = (f64::from(y[i - 1]), f64::from(y[i]));
        if a < 0.0 && b >= 0.0 {
            times.push((i - 1) as f64 + a / (a - b));
        }
    }
    assert!(times.len() > 2, "no tone in the output");
    (times.len() - 1) as f64 / ((times[times.len() - 1] - times[0]) / f64::from(rate))
}

#[test]
fn test_stretch_case_keeps_pitch_and_length() {
    let g = golden();
    let case = g["stretch"]
        .as_array()
        .expect("no `stretch` cases")
        .iter()
        .find(|c| c["id"] == "test-stretch-1.25")
        .expect("test_stretch's case is not in the golden");
    let (got, _) = run(case);
    let in_len = case["in_len"].as_u64().unwrap() as f64;
    assert!(
        (got.len() as f64 - in_len / 1.25).abs() < 2.0,
        "length {}",
        got.len()
    );
    let hz = zero_crossing_hz(&got, case["rate"].as_u64().unwrap() as u32);
    assert!((hz - 220.0).abs() < 3.0, "pitch {hz} Hz");
}
