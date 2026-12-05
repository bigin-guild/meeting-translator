//! `tests/app_test.py`'s `test_pitch_gender` on `mt_dsp::pitch` (its `Voices` half is ported with `voices`).

use std::f64::consts::PI;

use mt_core::voices::Gender;
use mt_dsp::pitch::{Genders, SETTLED_FRAMES, Stretch, Tape, f0_frames, sentence_gender};

const RATE: u32 = 16000;

/// `_voice_like`: a vowel-ish sound at pitch `f0`, harmonics falling off, a slight vibrato, int16.
fn voice_like(f0: f64, seconds: f64) -> Vec<i16> {
    let rate = f64::from(RATE);
    let n = (seconds * rate) as usize;
    let mut phase = 0.0;
    let x: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            phase += f0 * (1.0 + 0.02 * (2.0 * PI * 5.0 * t).sin());
            let p = 2.0 * PI * phase / rate;
            (1..12)
                .map(|k| (f64::from(k) * p).sin() / f64::from(k))
                .sum()
        })
        .collect();
    let max = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter().map(|v| (v / max * 8000.0) as i16).collect()
}

/// test_pitch_gender's rumbling noise (a hall, breath, music) exactly: numpy's `default_rng(1)` cannot be drawn here,
/// and whether a random walk shows a stray "period" depends on the draw, so the golden corpus keeps that signal.
fn rumble() -> Vec<i16> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/pitch.json")).unwrap())
            .unwrap();
    let case = manifest["frames"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "from-test-pitch-gender-rumble")
        .expect("the golden keeps test_pitch_gender's rumble");
    let data = std::fs::read(format!(
        "{dir}/audio/pitch/{}",
        case["in"].as_str().unwrap()
    ))
    .unwrap();
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn le(x: &[i16]) -> Vec<u8> {
    x.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn measure(g: &mut Genders, tape: &Tape, due: Option<Stretch>) -> Vec<String> {
    match due {
        Some(s) => g.measured(
            &s.speaker,
            &f0_frames(&tape.get(s.start_ms, s.end_ms), tape.rate()),
        ),
        None => Vec::new(),
    }
}

#[test]
fn test_pitch_gender() {
    for f0 in [100.0, 120.0, 140.0, 190.0, 210.0, 240.0] {
        let hz = f0_frames(&voice_like(f0, 1.0), RATE);
        assert!(
            hz.len() > 40 && (median(&hz) - f0).abs() < 8.0,
            "{f0}: {} frames, median {}",
            hz.len(),
            if hz.is_empty() { f64::NAN } else { median(&hz) }
        );
    }
    assert!(f0_frames(&vec![0; 16000], RATE).is_empty());
    // its autocorrelation peaks on the edge of the range, which once came out as a run of "400 Hz" voice
    assert_eq!(f0_frames(&rumble(), RATE), Vec::<f64>::new());

    // a speaker heard long enough is settled: one sentence's pitch no longer overrules the verdict
    let mut g = Genders::default();
    g.measured("1", &vec![115.0; SETTLED_FRAMES - 1]);
    assert_eq!(g.gender(Some("1")), Some(Gender::M));
    assert!(!g.settled(Some("1")) && !g.settled(Some("2")) && !g.settled(None));
    g.measured("1", &[115.0]);
    assert!(g.settled(Some("1")));

    let mut tape = Tape::new(2.0, RATE);
    let chunk: Vec<i16> = (0..9600).collect();
    for _ in 0..5 {
        // 3 s through a 2 s ring, 0.6 s each
        tape.write(&le(&chunk));
    }
    assert_eq!(tape.total(), 48000);
    assert_eq!(
        tape.get(0.0, 3000.0).len(),
        32000,
        "the oldest second is gone"
    );
    // from sample 38400: the 5th chunk's start
    assert_eq!(tape.get(2400.0, 2401.0), (0..16).collect::<Vec<i16>>());

    let mut tape = Tape::default();
    let (man, woman) = (voice_like(120.0, 1.0), voice_like(210.0, 1.0));
    tape.write(&le(&[man.clone(), woman, man].concat()));
    let mut g = Genders::default();
    for ms in (0..1000).step_by(100) {
        // words 100 ms apart: one stretch, measured as it grows
        let due = g.speech("1", f64::from(ms), f64::from(ms + 100));
        measure(&mut g, &tape, due);
    }
    // a new speaker: the first one's words are measured
    let due = g.speech("2", 1000.0, 1900.0);
    measure(&mut g, &tape, due);
    let due = g.flush();
    measure(&mut g, &tape, due);
    assert_eq!(
        (g.gender(Some("1")), g.gender(Some("2"))),
        (Some(Gender::M), Some(Gender::F)),
        "{:?} {:?}",
        g.stats("1"),
        g.stats("2")
    );
    assert!((110..=130).contains(&g.stats("1").hz.unwrap()));
    assert_eq!(g.gender(None), None);

    // a sentence's own audio: clear man / woman, else no verdict (the speaker's decides)
    assert_eq!(
        sentence_gender(&voice_like(120.0, 1.0), RATE).gender,
        Some(Gender::M)
    );
    let s = sentence_gender(&voice_like(210.0, 1.0), RATE);
    assert!(s.gender == Some(Gender::F) && (s.hz.unwrap() - 210).abs() < 8 && s.frames > 40);
    // in between: e.g. two voices mixed
    assert_eq!(sentence_gender(&voice_like(162.0, 1.0), RATE).gender, None);
    // a short "Yes.": too little voice
    assert_eq!(sentence_gender(&voice_like(210.0, 0.1), RATE).gender, None);
    // a short sentence decides only when clearly low or high
    assert_eq!(
        sentence_gender(&voice_like(113.0, 0.25), RATE).gender,
        Some(Gender::M)
    );
    assert_eq!(
        sentence_gender(&voice_like(210.0, 0.2), RATE).gender,
        Some(Gender::F)
    );
    // clear enough when long, not when short
    assert_eq!(sentence_gender(&voice_like(180.0, 0.25), RATE).gender, None);
    let none = sentence_gender(&[], RATE);
    assert_eq!((none.gender, none.hz, none.frames), (None, None, 0));
}
