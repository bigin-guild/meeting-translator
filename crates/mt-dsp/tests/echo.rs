//! `tests/app_test.py`'s `test_echo_cancel` on `mt_dsp::echo`, on a fixed clock, and the chunks it leaves alone.

use std::f64::consts::PI;

use mt_dsp::Resampler;
use mt_dsp::echo::{CancelEcho, CancelParams, Reference};

const R: usize = 16000;
const DEV: usize = 48000;

// xorshift64* with Box-Muller: the signals only need to be noise-like, not numpy's draw.
struct Rng(u64);

impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        let (u, v) = (self.uniform().max(1e-300), self.uniform());
        (-2.0 * u.ln()).sqrt() * (2.0 * PI * v).cos()
    }
}

/// Noise bursts shaped like syllables, as the Python test's `speechy`.
fn speechy(n: usize, seed: u64) -> Vec<f64> {
    let mut g = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let on: Vec<bool> = (0..n / 1600 + 1).map(|_| g.uniform() > 0.3).collect();
    (0..n)
        .map(|i| {
            let env = if on[i / 1600] {
                (PI * (i % 1600) as f64 / 1600.0).sin()
            } else {
                0.0
            };
            g.normal() * env * 6000.0
        })
        .collect()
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
fn test_echo_cancel() {
    // Our voice in the speaker loopback (delayed by an unknown, fractional amount, resampled, quieter) is
    // subtracted; the meeting talking at the same time stays.
    let secs = 4.0;
    let voice_dev: Vec<i16> = speechy((secs * DEV as f64) as usize, 2)
        .iter()
        .map(|&v| v.clamp(-32768.0, 32767.0) as i16)
        .collect();
    let mut rs = Resampler::new(DEV as u32, 1, R as u32).unwrap();
    let mut voice16 = rs.process(&voice_dev).unwrap();
    voice16.extend(rs.flush().unwrap());
    voice16.truncate((secs * R as f64) as usize);
    let n = voice16.len();
    let delay = 0.1503; // device latency, not a whole sample
    let heard_voice: Vec<f64> = (0..n)
        .map(|i| {
            let x = (i as f64 / R as f64 - delay) * R as f64;
            if x < 0.0 {
                return 0.0;
            }
            let (k, frac) = (x.floor() as usize, x - x.floor());
            let a = f64::from(voice16[k]);
            let b = f64::from(*voice16.get(k + 1).unwrap_or(&voice16[k]));
            0.8 * (a + (b - a) * frac)
        })
        .collect();
    let meeting: Vec<f64> = speechy(n, 3).iter().map(|v| v * 0.7).collect();
    let mut rng = Rng(1);
    let capture: Vec<i16> = (0..n)
        .map(|i| (heard_voice[i] + meeting[i] + rng.normal() * 3.0).clamp(-32768.0, 32767.0) as i16)
        .collect();

    let reference = Reference::default();
    let mut cancel = CancelEcho::new(CancelParams::default());
    let (step, t0) = (R / 10, 1000.0);
    let mut out = Vec::new();
    for (k, i) in (0..=n - step).step_by(step).enumerate() {
        reference
            .add(
                &voice_dev[i * 3..(i + step) * 3],
                DEV as u32,
                t0 + k as f64 * 0.1,
            )
            .unwrap();
        out.extend(cancel.process(&capture[i..i + step], &reference, t0 + (k + 1) as f64 * 0.1));
    }
    let y: Vec<f64> = out.iter().map(|&v| f64::from(v)).collect();
    let half = y.len() / 2..y.len();
    let left = db(half.clone().map(|i| y[i] - meeting[i]));
    let removed = db(half.clone().map(|i| heard_voice[i])) - left;
    assert!(removed > 25.0, "{removed}");
    let kept = db(half.clone().map(|i| y[i])) - db(half.map(|i| meeting[i]));
    assert!(kept.abs() < 1.0, "the meeting moved by {kept} dB");
}

#[test]
fn quiet_reference_passes_and_unlocated_voice_is_muted() {
    let reference = Reference::default();
    let mut cancel = CancelEcho::new(CancelParams::default());
    let meeting: Vec<i16> = speechy(1600, 5).iter().map(|&v| v as i16).collect();
    // nothing played yet: the capture is left as it is
    assert_eq!(cancel.process(&meeting, &reference, 100.0), meeting);
    assert_eq!(cancel.process(&[], &reference, 100.05), Vec::<i16>::new());

    // our voice plays, but a chunk shorter than four filter lengths cannot locate it yet
    let voice: Vec<i16> = (0..1600)
        .map(|i| (3000.0 * (i as f64 * 0.07).sin()) as i16)
        .collect();
    reference.add(&voice, R as u32, 100.0).unwrap();
    let mut fresh = CancelEcho::new(CancelParams::default());
    assert_eq!(
        fresh.process(&meeting[..32], &reference, 100.1),
        vec![0i16; 32]
    );
    assert_eq!(fresh.stats().offset, None);
}
