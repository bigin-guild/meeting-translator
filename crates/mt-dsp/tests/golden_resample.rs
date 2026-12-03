//! Parity tier 4: `mt_dsp::Resampler` against the samples `mt/audio.py` recorded in `tests/golden/resample.json` and
//! `tests/golden/audio/resample/`.

use mt_dsp::Resampler;
use serde_json::Value;

// Largest sample difference allowed from Python's output (provisional, waiting for review: ngưỡng tạm, chờ duyệt).
// Python's soxr wheel builds libsoxr with its SIMD engine; soxr-sys builds the plain one, so a few float results
// differ in their last bits, which moves the rounding of some samples and the dither seed salted with them.
const MAX_ABS_DIFF: i32 = 2;

// Silent input gives the same floats in both engines, so there every sample, dither included, must match.
const SILENCE_MAX_ABS_DIFF: i32 = 0;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");

fn golden() -> Value {
    let raw = std::fs::read_to_string(format!("{GOLDEN}/resample.json")).expect(
        "tests/golden/resample.json is missing: run python tests/golden_test.py --write resample <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/resample.json is not valid JSON")
}

fn samples(file: &Value) -> Vec<i16> {
    let name = file.as_str().expect("a file name");
    let bytes = std::fs::read(format!("{GOLDEN}/audio/resample/{name}"))
        .unwrap_or_else(|e| panic!("audio/resample/{name}: {e}"));
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn count(v: &Value) -> usize {
    v.as_u64().expect("a count") as usize
}

fn run(case: &Value) -> (Vec<usize>, Vec<i16>) {
    let rate = |k: &str| u32::try_from(case[k].as_u64().expect("a rate")).expect("rate fits u32");
    let channels =
        u16::try_from(case["channels"].as_u64().expect("channels")).expect("channels fit u16");
    let chunks: Vec<usize> = case["chunks"]
        .as_array()
        .unwrap()
        .iter()
        .map(count)
        .collect();
    let x = samples(&case["in"]);
    assert_eq!(
        x.len(),
        count(&case["in_len"]),
        "case {}: input length",
        case["id"]
    );
    let mut rs =
        Resampler::new(rate("in_rate"), channels, rate("out_rate")).expect("a valid resampler");
    let (mut lens, mut out, mut pos, mut i) = (Vec::new(), Vec::new(), 0, 0);
    while pos < x.len() {
        let end = (pos + chunks[i % chunks.len()]).min(x.len());
        let y = rs.process(&x[pos..end]).expect("process");
        lens.push(y.len());
        out.extend(y);
        pos = end;
        i += 1;
    }
    let y = rs.flush().expect("flush");
    lens.push(y.len());
    out.extend(y);
    (lens, out)
}

// The shift of `b` against `a`, within ±8 samples, at which they correlate best.
fn lag(a: &[i16], b: &[i16]) -> i64 {
    let score = |l: i64| -> f64 {
        a.iter()
            .enumerate()
            .filter_map(|(i, &v)| {
                let j = i as i64 + l;
                (0..b.len() as i64)
                    .contains(&j)
                    .then(|| f64::from(v) * f64::from(b[j as usize]))
            })
            .sum()
    };
    (-8..=8)
        .max_by(|&p, &q| score(p).total_cmp(&score(q)))
        .unwrap()
}

#[test]
fn resample_matches_python_golden() {
    let g = golden();
    let cases = g["resample"].as_array().expect("no `resample` cases");
    assert!(cases.len() >= 20, "the corpus is missing");
    let (mut worst, mut differing, mut total, mut failures) = (0, 0, 0, Vec::new());
    for case in cases {
        let id = &case["id"];
        let want_lens: Vec<usize> = case["lens"].as_array().unwrap().iter().map(count).collect();
        let (lens, got) = run(case);
        let want = samples(&case["out"]);
        let (mut max_abs, mut n, mut first) = (0, 0, None);
        for (i, (&a, &b)) in got.iter().zip(&want).enumerate() {
            let d = (i32::from(a) - i32::from(b)).abs();
            if d > 0 {
                n += 1;
                max_abs = max_abs.max(d);
                first.get_or_insert((i, a, b));
            }
        }
        let shift = if want.iter().any(|&v| v != 0) {
            lag(&want, &got)
        } else {
            0
        };
        println!(
            "resample {id}: len rust {} python {}, calls match {}, max |diff| {max_abs}, differing samples {n}, \
             lag {shift}, first {first:?}",
            got.len(),
            want.len(),
            lens == want_lens
        );
        worst = worst.max(max_abs);
        differing += n;
        total += want.len();
        let silent = samples(&case["in"]).iter().all(|&v| v == 0);
        let limit = if silent {
            SILENCE_MAX_ABS_DIFF
        } else {
            MAX_ABS_DIFF
        };
        if lens != want_lens || max_abs > limit || shift != 0 {
            failures.push(format!(
                "{id}: output per call {lens:?} vs Python's {want_lens:?}, max |diff| {max_abs} over {n} samples, \
                 lag {shift}, first (index, rust, python) {first:?}"
            ));
        }
    }
    println!(
        "resample total: {} cases, {total} samples, max |diff| {worst}, differing samples {differing}",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "past tolerance {MAX_ABS_DIFF} ({SILENCE_MAX_ABS_DIFF} on silent input):\n{}",
        failures.join("\n")
    );
}

#[test]
fn resampler_refuses_zero_rates_and_ratios_out_of_range() {
    for (a, b) in [(0, 16000), (16000, 0), (1, 1_000_000_000)] {
        let e = Resampler::new(a, 1, b)
            .err()
            .unwrap_or_else(|| panic!("{a} -> {b} Hz was accepted"));
        assert!(!e.to_string().is_empty());
    }
    assert!(
        Resampler::new(0, 1, 0).is_ok(),
        "equal rates need no resampler, as in Python"
    );
}
