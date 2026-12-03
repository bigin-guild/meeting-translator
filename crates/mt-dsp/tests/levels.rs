//! The cases of tests/app_test.py's `test_auto_level`, `test_voice_gate`, `test_own_voice_gate`,
//! `test_capture_compensation` and the `Gate` part of `test_passthrough`, run on the Rust port.

use mt_dsp::{
    AutoLevel, Gate, OwnVoice, TRANSLATE_WAIT_S, Translating, VoiceGate, amplify, own_voice_off,
};
use std::f64::consts::PI;

// tests/app_test.py's voice: a 180 Hz tone at a 3 Hz syllable rate, scaled to an RMS of `db` dBFS.
fn speech(rate: u32, seconds: f64, db: f64) -> Vec<f32> {
    let n = (f64::from(rate) * seconds) as usize;
    let v: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            (2.0 * PI * 180.0 * t).sin() * (0.6 + 0.4 * (2.0 * PI * 3.0 * t).sin())
        })
        .collect();
    let rms = (v.iter().map(|x| x * x).sum::<f64>() / n as f64).sqrt();
    v.iter()
        .map(|x| (x * 10f64.powf(db / 20.0) / rms) as f32)
        .collect()
}

// Uniform noise from a 32-bit LCG with an RMS of `db` dBFS.
fn noise(n: usize, seed: u32, db: f64) -> Vec<f32> {
    let amp = 10f64.powf(db / 20.0) * 3f64.sqrt();
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((f64::from(s >> 8) / f64::from(1u32 << 24) * 2.0 - 1.0) * amp) as f32
        })
        .collect()
}

fn db(x: &[f32]) -> f64 {
    let ms = x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64;
    20.0 * (ms.sqrt() + 1e-12).log10()
}

fn level_run(x: &[f32], block: usize, a: &mut AutoLevel) -> Vec<f32> {
    x.chunks(block).flat_map(|c| a.apply(c, true)).collect()
}

#[test]
fn test_auto_level_raises_a_quiet_mic_leaves_a_loud_one_and_never_clips() {
    let (sr, b) = (48000, 480);
    let quiet = speech(sr, 4.0, -35.0);
    let mut a = AutoLevel::new();
    let y = level_run(&quiet, b, &mut a);
    let last = db(&y[y.len() - sr as usize..]);
    assert!(-23.0 < last && last < -16.0, "{last}");

    let loud = speech(sr, 4.0, -12.0);
    let mut a = AutoLevel::new();
    let y = level_run(&loud, b, &mut a);
    let (got, was) = (
        db(&y[y.len() - sr as usize..]),
        db(&loud[loud.len() - sr as usize..]),
    );
    assert!(
        a.gain() < 1.05 && (got - was).abs() < 0.5,
        "{} {got} {was}",
        a.gain()
    );

    let mut a = AutoLevel::new();
    level_run(&noise(sr as usize * 2, 7, -60.0), b, &mut a);
    assert_eq!(
        a.gain(),
        1.0,
        "room noise between words never raises the gain"
    );

    let mut clicks = quiet[..sr as usize].to_vec();
    for v in clicks.iter_mut().step_by(4800) {
        *v += 0.99;
    }
    let y = level_run(&clicks, b, &mut AutoLevel::new());
    let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(f64::from(peak) <= AutoLevel::LIMIT + 1e-6, "{peak}");
}

#[test]
fn test_voice_gate_turns_the_room_down_in_pauses_and_keeps_your_speech() {
    let (sr, b) = (16000u32, 160);
    let n = sr as usize * 6;
    let mut me = speech(sr, 6.0, -35.0);
    me[sr as usize * 4..].iter_mut().for_each(|v| *v = 0.0);
    let far = noise(n, 1, -57.0);
    let x: Vec<f32> = me.iter().zip(&far).map(|(a, b)| a + b).collect();
    let run = |gated: bool| -> Vec<f32> {
        let (mut g, mut a) = (VoiceGate::new(sr), AutoLevel::new());
        x.chunks(b)
            .flat_map(|c| {
                if gated {
                    let y = g.apply(c);
                    a.apply(&y, g.is_open())
                } else {
                    a.apply(c, true)
                }
            })
            .collect()
    };
    let (plain, gated) = (run(false), run(true));
    let pause = sr as usize * 4 + sr as usize / 2..;
    assert!(db(&gated[pause.clone()]) < db(&plain[pause.clone()]) - 18.0);
    let talk = sr as usize..sr as usize * 4;
    assert!((db(&gated[talk.clone()]) - db(&plain[talk])).abs() < 0.5);

    let (mut g, mut a) = (VoiceGate::new(sr), AutoLevel::new());
    for c in far[..sr as usize * 3].chunks(b) {
        let y = g.apply(c);
        a.apply(&y, g.is_open());
    }
    assert!(
        !g.is_open() && a.gain() == 1.0,
        "the room alone never opens the gate nor raises the gain"
    );

    let bang = |sec: f64| -> Vec<f32> {
        (0..(f64::from(sr) * sec) as usize)
            .map(|i| 0.35 * ((i as f64 * 0.3).sin().signum() as f32))
            .collect()
    };
    let cat = |parts: &[Vec<f32>]| parts.concat();
    for (name, sig, after) in [
        (
            "knock",
            cat(&[speech(sr, 2.0, -35.0), bang(0.03), speech(sr, 5.0, -35.0)]),
            2.03,
        ),
        (
            "cough",
            cat(&[speech(sr, 2.0, -35.0), bang(0.3), speech(sr, 5.0, -35.0)]),
            2.3,
        ),
        (
            "softer",
            cat(&[speech(sr, 4.0, -35.0), speech(sr, 5.0, -41.0)]),
            4.0,
        ),
    ] {
        let mut g = VoiceGate::new(sr);
        let opened: Vec<bool> = sig
            .chunks(b)
            .map(|c| {
                g.apply(c);
                g.is_open()
            })
            .collect();
        let tail = &opened[((after + 0.3) * 100.0) as usize..];
        assert!(
            tail.iter().all(|&o| o),
            "{name}: open {} of {}",
            tail.iter().filter(|&&o| o).count(),
            tail.len()
        );
    }
}

#[test]
fn test_own_voice_gate_keeps_you_off_until_the_translation_played() {
    let wait = 0.2;
    let mut tr = Translating::default();
    let mut now = 100.0;
    assert!(
        !own_voice_off(false, false, &mut tr, wait, now),
        "idle: the meeting hears you"
    );
    tr.n = 1;
    assert!(
        own_voice_off(true, false, &mut tr, wait, now),
        "holding the key"
    );
    assert!(
        own_voice_off(false, false, &mut tr, wait, now),
        "released, translation not done yet: still off"
    );
    tr.n = 0;
    assert!(
        own_voice_off(false, true, &mut tr, wait, now),
        "translated voice playing: still off"
    );
    assert!(
        !own_voice_off(false, false, &mut tr, wait, now),
        "all done: your voice is back"
    );
    tr.n = 1;
    own_voice_off(true, false, &mut tr, wait, now);
    now += 0.25;
    assert!(
        !own_voice_off(false, false, &mut tr, wait, now),
        "a stuck translation does not keep you muted"
    );
    assert_eq!(TRANSLATE_WAIT_S, 10.0);
}

#[test]
fn test_capture_compensation_scales_the_capture() {
    assert_eq!(amplify(&[100; 10], 1.0 / 0.2), vec![500; 10]);
    assert_eq!(
        amplify(&[100, -7], 1.005),
        vec![100, -7],
        "a gain within 1 % leaves the capture alone"
    );
}

#[test]
fn test_passthrough_gate_fades_out_holds_and_fades_back() {
    let mut g = Gate::with_times(48000, Gate::FADE_S, 0.05);
    let one = [1.0f32; 480];
    let mut now = 10.0;
    assert!(
        g.apply(&one, false, now).iter().all(|&v| v == 1.0),
        "key up: voice passes untouched"
    );
    let y = g.apply(&one, true, now);
    assert!(y[0] < 1.0 && y[479] < y[0], "fades out instead of cutting");
    let mut y = y;
    for _ in 0..3 {
        y = g.apply(&one, true, now);
    }
    assert!(
        y.iter().all(|&v| v == 0.0),
        "key held: nothing of your voice gets through"
    );
    assert!(
        g.apply(&one, false, now).iter().all(|&v| v == 0.0),
        "still closed during the tail after release"
    );
    now += 0.06;
    let y = g.apply(&one, false, now);
    assert!(0.0 < y[479] && y[0] < y[479], "fades back in");
    let mut y = y;
    for _ in 0..3 {
        y = g.apply(&one, false, now);
    }
    assert!(y.iter().all(|&v| v == 1.0));
}

#[test]
fn gate_returns_nothing_for_an_empty_block_while_fading() {
    let mut g = Gate::new(48000);
    assert!(g.apply(&[], true, 1.0).is_empty());
    let y = g.apply(&[1.0; 10], true, 1.0);
    assert!(y[0] < 1.0, "the fade starts where it was");
}

#[test]
fn own_voice_defaults_are_full_volume_with_both_helpers_on() {
    let o = OwnVoice::default();
    assert_eq!((o.volume, o.auto_level, o.reduce_room), (1.0, true, true));
}
