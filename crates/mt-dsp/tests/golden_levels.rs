//! Parity tier 4: `mt_dsp`'s `Gate`, `VoiceGate`, `AutoLevel` and `amplify` against the samples `mt/audio.py` and
//! `mt/session.py` recorded in `tests/golden/levels.json` and `tests/golden/audio/levels/`.

use mt_dsp::{AutoLevel, Gate, VoiceGate, VoiceGateParams, amplify};
use serde_json::Value;

// Largest difference allowed from Python's output: 0, every stage matches bit for bit.
const MAX_ABS_DIFF: f64 = 0.0;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");

fn golden() -> Value {
    let raw = std::fs::read_to_string(format!("{GOLDEN}/levels.json")).expect(
        "tests/golden/levels.json is missing: run python tests/golden_test.py --write levels <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/levels.json is not valid JSON")
}

fn bytes(file: &Value) -> (String, Vec<u8>) {
    let name = file.as_str().expect("a file name").to_string();
    let data = std::fs::read(format!("{GOLDEN}/audio/levels/{name}"))
        .unwrap_or_else(|e| panic!("audio/levels/{name}: {e}"));
    (name, data)
}

fn int16(file: &Value) -> Vec<i16> {
    let (name, data) = bytes(file);
    assert!(name.ends_with(".i16"), "{name} is not int16");
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

// Every recorded output as f64: exact for int16 and float32 samples.
fn recorded(file: &Value) -> Vec<f64> {
    let (name, data) = bytes(file);
    match name.rsplit('.').next() {
        Some("i16") => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| f64::from(i16::from_le_bytes(b)))
            .collect(),
        Some("f32") => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f64::from(f32::from_le_bytes(b)))
            .collect(),
        Some("f64") => data
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&b| f64::from_le_bytes(b))
            .collect(),
        _ => panic!("{name}: unknown sample type"),
    }
}

fn bits(v: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().expect("bits"), 16).expect("16 hex digits"))
}

fn usizes(v: &Value) -> Vec<usize> {
    v.as_array()
        .expect("a list")
        .iter()
        .map(|n| n.as_u64().expect("a count") as usize)
        .collect()
}

fn param(case: &Value, group: &str, key: &str) -> Option<f64> {
    case.get(group)
        .and_then(|g| g.get(key))
        .map(|v| v.as_f64().expect("a number"))
}

fn cut(total: usize, blocks: &[usize]) -> Vec<(usize, usize)> {
    let (mut cuts, mut pos, mut k) = (Vec::new(), 0, 0);
    while pos < total {
        let n = blocks[k % blocks.len()].min(total - pos);
        cuts.push((pos, n));
        pos += n;
        k += 1;
    }
    cuts
}

struct Run {
    out: Vec<f64>,
    open: Option<String>,
    gain: Option<f64>,
}

fn run(case: &Value) -> Run {
    let rate = u32::try_from(case["rate"].as_u64().expect("rate")).expect("rate fits u32");
    let x = int16(&case["in"]);
    let blocks = usizes(&case["blocks"]);
    let stages: Vec<&str> = case["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    let cuts = cut(x.len(), &blocks);
    if stages == ["amplify"] {
        let gain = case["gain"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .expect("gain is a float repr");
        let out = cuts
            .iter()
            .flat_map(|&(i, n)| amplify(&x[i..i + n], gain))
            .map(f64::from)
            .collect();
        return Run {
            out,
            open: None,
            gain: None,
        };
    }
    let f: Vec<f32> = x.iter().map(|&v| f32::from(v) / 32768.0).collect();
    if stages == ["gate"] {
        let closed = usizes(&case["closed"]);
        let dt: Vec<f64> = case["dt"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        let mut gate = Gate::with_times(
            rate,
            param(case, "gate", "fade_s").unwrap_or(Gate::FADE_S),
            param(case, "gate", "hold_s").unwrap_or(Gate::HOLD_S),
        );
        let mut now = 1000.0;
        let mut out = Vec::new();
        for (k, &(i, n)) in cuts.iter().enumerate() {
            now += dt[k % dt.len()];
            out.extend(gate.apply(&f[i..i + n], closed[k % closed.len()] == 1, now));
        }
        return Run {
            out,
            open: None,
            gain: None,
        };
    }
    let mut vg = stages.contains(&"voice_gate").then(|| {
        let d = VoiceGateParams::default();
        VoiceGate::with_params(
            rate,
            VoiceGateParams {
                below_db: param(case, "voice_gate", "below_db").unwrap_or(d.below_db),
                cut_db: param(case, "voice_gate", "cut_db").unwrap_or(d.cut_db),
                hold_s: param(case, "voice_gate", "hold_s").unwrap_or(d.hold_s),
                open_s: param(case, "voice_gate", "open_s").unwrap_or(d.open_s),
                close_s: param(case, "voice_gate", "close_s").unwrap_or(d.close_s),
            },
        )
    });
    let mut lv = stages.contains(&"auto_level").then(|| {
        AutoLevel::with_block(param(case, "auto_level", "block_s").unwrap_or(AutoLevel::BLOCK_S))
    });
    let learn = case.get("learn").map(usizes).unwrap_or_else(|| vec![1]);
    let (mut out, mut open) = (Vec::new(), String::new());
    for (k, &(i, n)) in cuts.iter().enumerate() {
        let mut y = f[i..i + n].to_vec();
        let mut learns = learn[k % learn.len()] == 1;
        if let Some(g) = vg.as_mut() {
            y = g.apply(&y);
            learns = g.is_open();
            open.push(if learns { '1' } else { '0' });
        }
        if let Some(a) = lv.as_mut() {
            y = a.apply(&y, learns);
        }
        out.extend(y.into_iter().map(f64::from));
    }
    Run {
        out,
        open: vg.map(|_| open),
        gain: lv.map(|a| a.gain()),
    }
}

#[test]
fn levels_match_python_golden() {
    let g = golden();
    let cases = g["levels"].as_array().expect("no `levels` cases");
    assert!(cases.len() >= 25, "the corpus is missing");
    let (mut worst, mut differing, mut total, mut failures) = (0.0f64, 0, 0, Vec::new());
    for case in cases {
        let id = &case["id"];
        let got = run(case);
        let want = recorded(&case["out"]);
        let (mut max_abs, mut n, mut first) = (0.0f64, 0, None);
        for (i, (&a, &b)) in got.out.iter().zip(&want).enumerate() {
            if a.to_bits() != b.to_bits() {
                n += 1;
                max_abs = max_abs.max((a - b).abs());
                first.get_or_insert((i, a, b));
            }
        }
        println!(
            "levels {id}: len rust {} python {}, max |diff| {max_abs:e}, differing samples {n}, first {first:?}",
            got.out.len(),
            want.len()
        );
        worst = worst.max(max_abs);
        differing += n;
        total += want.len();
        let state = &case["state"];
        let open_ok = got.open.as_deref() == state.get("open").and_then(Value::as_str);
        let gain_ok = got.gain.map(f64::to_bits)
            == state
                .get("gain")
                .filter(|_| got.gain.is_some())
                .map(|v| bits(v).to_bits());
        if got.out.len() != want.len()
            || max_abs > MAX_ABS_DIFF
            || (n > 0 && MAX_ABS_DIFF == 0.0)
            || !open_ok
            || !gain_ok
        {
            failures.push(format!(
                "{id}: len {} vs {}, max |diff| {max_abs:e} over {n} samples, first (index, rust, python) {first:?}, \
                 voice gate open flags match {open_ok}, AutoLevel gain matches {gain_ok}",
                got.out.len(),
                want.len()
            ));
        }
    }
    println!(
        "levels total: {} cases, {total} samples, max |diff| {worst:e}, differing samples {differing}",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "past tolerance {MAX_ABS_DIFF}:\n{}",
        failures.join("\n")
    );
}
