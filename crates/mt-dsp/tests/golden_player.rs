//! Parity tier 4: `mt_dsp::Player` against what `mt/audio.py`'s `Player` wrote to its device, its echo reference and
//! its recorder, and the sentence starts it reported, in `tests/golden/player.json` and `tests/golden/audio/player/`.

use mt_dsp::{Monotonic, Pacing, Player, Sink};
use serde_json::Value;
use std::io;
use std::sync::{Arc, Mutex};

// Largest difference allowed from Python's samples where the track is resampled (input and device rates differ):
// the resampler's own gap (C12).
const MAX_ABS_DIFF: i32 = 2;
// Where the rates are equal no resampler runs, and the mixing must match bit for bit.
const EQUAL_RATE_MAX_ABS_DIFF: i32 = 0;
// The clock the golden script gives `time.monotonic` while the Python player runs.
const CLOCK: f64 = 100.0;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");

fn golden() -> Value {
    let raw = std::fs::read_to_string(format!("{GOLDEN}/player.json")).expect(
        "tests/golden/player.json is missing: run python tests/golden_test.py --write player <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/player.json is not valid JSON")
}

fn int16(file: &Value) -> Vec<i16> {
    let name = file.as_str().expect("a file name");
    assert!(name.ends_with(".i16"), "{name} is not int16");
    let data = std::fs::read(format!("{GOLDEN}/audio/player/{name}"))
        .unwrap_or_else(|e| panic!("audio/player/{name}: {e}"));
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn bits(v: &Value) -> u64 {
    u64::from_str_radix(v.as_str().expect("bits"), 16).expect("16 hex digits")
}

fn float(v: &Value) -> f64 {
    v.as_str()
        .expect("a float repr")
        .parse()
        .expect("a float repr")
}

fn uint(v: &Value) -> u64 {
    v.as_u64().expect("a count")
}

type Shared<T> = Arc<Mutex<Vec<T>>>;

struct Capture(Shared<Vec<i16>>);

impl Sink for Capture {
    fn write(&mut self, frames: &[i16]) -> io::Result<()> {
        self.0.lock().unwrap().push(frames.to_vec());
        Ok(())
    }
}

struct Run {
    writes: Vec<Vec<i16>>,
    echo: Vec<i16>,
    echo_rates: Vec<u32>,
    rec: Vec<i16>,
    played: Vec<(usize, u64, u64)>,
}

fn run(case: &Value) -> Run {
    let in_rate = u32::try_from(uint(&case["in_rate"])).unwrap();
    let rate = u32::try_from(uint(&case["rate"])).unwrap();
    let ch = u16::try_from(uint(&case["channels"])).unwrap();
    let p = &case["pacing"];
    let pacing = Pacing {
        target_lag: float(&p["target_lag"]),
        max_speed: float(&p["max_speed"]),
        max_lag: float(&p["max_lag"]),
    };
    let writes: Shared<Vec<i16>> = Arc::default();
    let clock: Monotonic = Arc::new(|| CLOCK);
    let (player, playback) = Player::new(
        in_rate,
        rate,
        ch,
        pacing,
        Box::new(Capture(writes.clone())),
        clock,
    )
    .expect("a player");
    player.set_overlap(uint(&case["overlap"]) == 1);
    player.set_gain(float(&case["gain"]));
    let echo: Shared<i16> = Arc::default();
    let echo_rates: Shared<u32> = Arc::default();
    let rec: Shared<i16> = Arc::default();
    let played: Shared<(usize, u64, u64)> = Arc::default();
    let (e, er, r, pl) = (
        echo.clone(),
        echo_rates.clone(),
        rec.clone(),
        played.clone(),
    );
    player.set_echo_ref(Some(Box::new(move |x: &[i16], rate: u32| {
        e.lock().unwrap().extend_from_slice(x);
        er.lock().unwrap().push(rate);
    })));
    player.set_recorder(Some(Box::new(move |x: &[i16]| {
        r.lock().unwrap().extend_from_slice(x)
    })));
    player.set_on_played(Some(Box::new(move |k: usize, tempo: f64, at: f64| {
        pl.lock().unwrap().push((k, tempo.to_bits(), at.to_bits()))
    })));
    for op in case["ops"].as_array().expect("ops") {
        let op = op.as_array().expect("an op");
        let track = usize::try_from(uint(&op[1])).unwrap();
        match op[0].as_str().expect("an op name") {
            "start" => player.start_sentence(track),
            "end" => player.end_sentence(track),
            "write" => {
                let pcm = int16(&op[2]);
                assert_eq!(
                    pcm.len() as u64,
                    uint(&op[3]),
                    "{}: input length",
                    case["id"]
                );
                player.write(&pcm, track);
            }
            other => panic!("{}: unknown op {other}", case["id"]),
        }
    }
    player.close(true);
    playback.run().expect("played");
    let take = |s: &Shared<i16>| s.lock().unwrap().clone();
    Run {
        writes: writes.lock().unwrap().clone(),
        echo: take(&echo),
        echo_rates: echo_rates.lock().unwrap().clone(),
        rec: take(&rec),
        played: played.lock().unwrap().clone(),
    }
}

#[derive(Default)]
struct Diff {
    max: i32,
    differing: usize,
    first: Option<(usize, i16, i16)>,
}

fn compare(want: &[i16], have: &[i16]) -> Diff {
    let mut d = Diff::default();
    for (i, (&w, &h)) in want.iter().zip(have).enumerate() {
        let a = (i32::from(w) - i32::from(h)).abs();
        if a > 0 {
            d.differing += 1;
            d.first.get_or_insert((i, w, h));
        }
        d.max = d.max.max(a);
    }
    d
}

#[test]
fn player_matches_python_golden() {
    let g = golden();
    let cases = g["player"].as_array().expect("player cases");
    assert!(!cases.is_empty(), "no player cases");
    let mut failures = Vec::new();
    let (mut total_max, mut total_differing, mut total_samples) = (0, 0, 0);
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let got = run(case);
        let rate = uint(&case["rate"]);
        let limit = if uint(&case["in_rate"]) == rate {
            EQUAL_RATE_MAX_ABS_DIFF
        } else {
            MAX_ABS_DIFF
        };
        let ch = uint(&case["channels"]) as usize;
        let sizes: Vec<u64> = got.writes.iter().map(|w| (w.len() / ch) as u64).collect();
        let want_sizes: Vec<u64> = case["writes"]
            .as_array()
            .unwrap()
            .iter()
            .map(uint)
            .collect();
        if sizes != want_sizes {
            failures.push(format!(
                "{id}: frames per write {sizes:?}, Python {want_sizes:?}"
            ));
        }
        if got.echo_rates.iter().any(|&r| u64::from(r) != rate) {
            failures.push(format!(
                "{id}: echo reference told a rate other than {rate}"
            ));
        }
        let out = got.writes.concat();
        for (what, want, have) in [
            ("out", int16(&case["out"]), &out),
            ("echo", int16(&case["echo"]), &got.echo),
            ("rec", int16(&case["rec"]), &got.rec),
        ] {
            let d = compare(&want, have);
            println!(
                "{id} {what}: max |diff| {}, {} of {} samples differ, lengths {} / {}, first {:?}",
                d.max,
                d.differing,
                want.len(),
                want.len(),
                have.len(),
                d.first
            );
            total_max = total_max.max(d.max);
            total_differing += d.differing;
            total_samples += want.len();
            if want.len() != have.len() {
                failures.push(format!(
                    "{id} {what}: {} samples, Python {}",
                    have.len(),
                    want.len()
                ));
            }
            if d.max > limit {
                failures.push(format!(
                    "{id} {what}: max |diff| {} over {limit}, first (index, Python, Rust) {:?}",
                    d.max, d.first
                ));
            }
        }
        let want_played: Vec<(usize, u64, u64)> = case["played"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (uint(&p[0]) as usize, bits(&p[1]), bits(&p[2])))
            .collect();
        if got.played != want_played {
            failures.push(format!(
                "{id}: played {:?}, Python {want_played:?}",
                got.played
            ));
        }
    }
    println!(
        "player: {} cases, {total_samples} samples, max |diff| {total_max}, {total_differing} differ",
        cases.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
