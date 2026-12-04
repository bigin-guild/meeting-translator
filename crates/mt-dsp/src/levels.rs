//! The level stages of `mt/audio.py` (`Gate`, `VoiceGate`, `AutoLevel`, `OwnVoice`) and of `mt/session.py`
//! (`amplified`, `own_voice_gate`), block by block with the same float types numpy uses, so the samples match.

use std::collections::VecDeque;

/// Smooth on/off gain for the original voice: a short fade instead of a click, and closed for `hold_s` after the
/// last block that came with `closed`.
pub struct Gate {
    hold_s: f64,
    step: f64,
    g: f64,
    last_closed: f64,
}

impl Gate {
    pub const FADE_S: f64 = 0.015;
    pub const HOLD_S: f64 = 0.3;

    pub fn new(rate: u32) -> Self {
        Self::with_times(rate, Self::FADE_S, Self::HOLD_S)
    }

    pub fn with_times(rate: u32, fade_s: f64, hold_s: f64) -> Self {
        Gate {
            hold_s,
            step: 1.0 / steps(fade_s, rate),
            g: 1.0,
            last_closed: -1e9,
        }
    }

    /// One block with the gate's gain applied; `now` is the monotonic clock in seconds.
    pub fn apply(&mut self, x: &[f32], closed: bool, now: f64) -> Vec<f64> {
        if closed {
            self.last_closed = now;
        }
        let target = if now - self.last_closed < self.hold_s {
            0.0
        } else {
            1.0
        };
        if self.g == target {
            return if target == 1.0 {
                x.iter().map(|&v| f64::from(v)).collect()
            } else {
                vec![0.0; x.len()]
            };
        }
        let step = if target > self.g {
            self.step
        } else {
            -self.step
        };
        let out: Vec<f64> = x
            .iter()
            .enumerate()
            .map(|(k, &v)| f64::from(v) * (self.g + (k + 1) as f64 * step).clamp(0.0, 1.0))
            .collect();
        // Python raises on an empty block here; the gain then stays where it was
        if !x.is_empty() {
            self.g = (self.g + x.len() as f64 * step).clamp(0.0, 1.0);
        }
        out
    }
}

/// The settings of a [`VoiceGate`], as `VoiceGate.__init__` takes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceGateParams {
    pub below_db: f64,
    pub cut_db: f64,
    pub hold_s: f64,
    pub open_s: f64,
    pub close_s: f64,
}

impl Default for VoiceGateParams {
    fn default() -> Self {
        VoiceGateParams {
            below_db: 14.0,
            cut_db: 24.0,
            hold_s: 0.15,
            open_s: 0.005,
            close_s: 0.08,
        }
    }
}

/// Turns down by `cut_db` whatever stays more than `below_db` under your learned voice level, opening at once
/// when you speak and holding `hold_s` so the ends of words are kept.
pub struct VoiceGate {
    rate: f64,
    hold_s: f64,
    below: f64,
    cut: f64,
    voice: f64,
    heard: VecDeque<f64>,
    open_step: f64,
    close_step: f64,
    g: f64,
    t: f64,
    last_voice: f64,
    open: bool,
}

impl VoiceGate {
    const FLOOR_DB: f64 = -60.0;
    const RELAX_AFTER_S: f64 = 5.0;
    const RELAX_DB_S: f64 = 0.5;
    const HEARD: usize = 600;

    pub fn new(rate: u32) -> Self {
        Self::with_params(rate, VoiceGateParams::default())
    }

    pub fn with_params(rate: u32, p: VoiceGateParams) -> Self {
        VoiceGate {
            rate: f64::from(rate),
            hold_s: p.hold_s,
            below: db(-p.below_db),
            cut: db(-p.cut_db),
            voice: db(-35.0),
            heard: VecDeque::with_capacity(Self::HEARD),
            open_step: 1.0 / steps(p.open_s, rate),
            close_step: 1.0 / steps(p.close_s, rate),
            g: 1.0,
            t: 0.0,
            last_voice: -1e9,
            open: true,
        }
    }

    /// Whether the last block counted as your voice (or its hold).
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn apply(&mut self, x: &[f32]) -> Vec<f32> {
        if x.is_empty() {
            return Vec::new();
        }
        let floor = db(Self::FLOOR_DB);
        let dt = x.len() as f64 / self.rate;
        self.t += dt;
        let level = rms(x);
        if level > floor.max(self.voice * self.below) {
            self.last_voice = self.t;
            if self.heard.len() == Self::HEARD {
                self.heard.pop_front();
            }
            self.heard.push_back(level);
            if self.heard.len() >= 20 {
                self.voice = (floor / self.below).max(percentile80(&self.heard));
            }
        } else if self.t - self.last_voice > Self::RELAX_AFTER_S {
            self.voice =
                (floor / self.below).max(self.voice * 10f64.powf(-Self::RELAX_DB_S * dt / 20.0));
        }
        self.open = self.t - self.last_voice < self.hold_s;
        let target = if self.open { 1.0 } else { self.cut };
        if self.g == target {
            let t = target as f32;
            return x.iter().map(|&v| v * t).collect();
        }
        // numpy: float32 arange times a Python float stays float32, as do the clip bounds
        let step = (if target > self.g {
            self.open_step
        } else {
            -self.close_step
        }) as f32;
        let (g, lo, hi) = (
            self.g as f32,
            self.g.min(target) as f32,
            self.g.max(target) as f32,
        );
        let mut last = g;
        let out = x
            .iter()
            .enumerate()
            .map(|(k, &v)| {
                last = (g + (k + 1) as f32 * step).max(lo).min(hi);
                v * last
            })
            .collect();
        self.g = f64::from(last);
        out
    }
}

/// Brings a quiet mic up to the loudness of the translated voice; only speech moves the gain, and a peak limiter
/// keeps the result under [`AutoLevel::LIMIT`].
pub struct AutoLevel {
    level: f64,
    gain: f64,
    k_up: f64,
    k_down: f64,
    k_gain: f64,
}

impl AutoLevel {
    pub const BLOCK_S: f64 = 0.01;
    pub const LIMIT: f64 = 0.9;

    pub fn new() -> Self {
        Self::with_block(Self::BLOCK_S)
    }

    pub fn with_block(block_s: f64) -> Self {
        AutoLevel {
            level: db(-14.0),
            gain: 1.0,
            k_up: (block_s / 0.1).min(1.0),
            k_down: (block_s / 1.5).min(1.0),
            k_gain: (block_s / 0.2).min(1.0),
        }
    }

    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// One block with the gain applied; `learn` false (the voice gate is shut) keeps the gain where it is.
    pub fn apply(&mut self, x: &[f32], learn: bool) -> Vec<f32> {
        if x.is_empty() {
            return Vec::new();
        }
        let level = rms(x);
        if learn && level > db(-50.0) {
            self.level += (level - self.level)
                * if level > self.level {
                    self.k_up
                } else {
                    self.k_down
                };
            let want = db(20.0).min(1f64.max(db(-14.0) / self.level.max(1e-6)));
            self.gain += (want - self.gain) * self.k_gain;
        }
        let g = self.gain as f32;
        let y: Vec<f32> = x.iter().map(|&v| v * g).collect();
        // np.max: a NaN sample makes the peak NaN, which then never triggers the limiter
        let peak = f64::from(y.iter().fold(0.0f32, |m, v| {
            if m.is_nan() || v.is_nan() {
                f32::NAN
            } else {
                m.max(v.abs())
            }
        }));
        if peak > Self::LIMIT {
            let k = (Self::LIMIT / peak) as f32;
            return y.into_iter().map(|v| v * k).collect();
        }
        y
    }
}

impl Default for AutoLevel {
    fn default() -> Self {
        Self::new()
    }
}

/// How your own voice sounds in the meeting: volume after the automatic level, and whether each helper runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnVoice {
    pub volume: f64,
    pub auto_level: bool,
    pub reduce_room: bool,
}

impl Default for OwnVoice {
    fn default() -> Self {
        OwnVoice {
            volume: 1.0,
            auto_level: true,
            reduce_room: true,
        }
    }
}

/// Hold-to-translate: the longest your own voice stays off waiting for a translation.
pub const TRANSLATE_WAIT_S: f64 = 10.0;

/// What `own_voice_off` keeps between calls: translations still running, and when the key was last held.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Translating {
    pub n: u32,
    pub held_at: f64,
}

/// Whether your own voice is off: while the key is held, while a translation of it is running (at most `wait_s`
/// after the key was released) and while the translated voice plays.
pub fn own_voice_off(
    held: bool,
    playing: bool,
    tr: &mut Translating,
    wait_s: f64,
    now: f64,
) -> bool {
    if held {
        tr.held_at = now;
        return true;
    }
    playing || (tr.n > 0 && now - tr.held_at < wait_s)
}

/// Scales captured int16 audio by `gain`, clipped; a gain within 1 % leaves it untouched.
pub fn amplify(pcm: &[i16], gain: f64) -> Vec<i16> {
    if (gain - 1.0).abs() < 0.01 {
        return pcm.to_vec();
    }
    let g = gain as f32;
    pcm.iter()
        .map(|&v| (f32::from(v) * g).clamp(-32768.0, 32767.0) as i16)
        .collect()
}

fn db(v: f64) -> f64 {
    10f64.powf(v / 20.0)
}

// max(1, int(seconds * rate)): the samples of a fade
fn steps(seconds: f64, rate: u32) -> f64 {
    ((seconds * f64::from(rate)) as i64).max(1) as f64
}

/// `float(np.sqrt(np.mean(x * x)))` of a float32 block: float32 all the way, numpy's pairwise sum.
pub fn rms(x: &[f32]) -> f64 {
    let sq: Vec<f32> = x.iter().map(|&v| v * v).collect();
    f64::from((pairwise(&sq) / x.len() as f32).sqrt())
}

fn pairwise(a: &[f32]) -> f32 {
    let n = a.len();
    if n < 8 {
        a.iter().fold(0.0, |s, &v| s + v)
    } else if n <= 128 {
        let mut r: [f32; 8] = a[..8].try_into().unwrap();
        let whole = n - n % 8;
        for c in a[8..whole].as_chunks::<8>().0 {
            for (r, &v) in r.iter_mut().zip(c) {
                *r += v;
            }
        }
        let s = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        a[whole..].iter().fold(s, |s, &v| s + v)
    } else {
        let half = n / 2;
        let half = half - half % 8;
        pairwise(&a[..half]) + pairwise(&a[half..])
    }
}

// np.percentile(values, 80) with numpy's default linear method
fn percentile80(values: &VecDeque<f64>) -> f64 {
    let mut v: Vec<f64> = values.iter().copied().collect();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let vi = (n - 1) as f64 * 0.8;
    if vi >= (n - 1) as f64 {
        return v[n - 1];
    }
    let lo = vi.floor();
    let (g, a, b) = (vi - lo, v[lo as usize], v[lo as usize + 1]);
    let d = b - a;
    if g >= 0.5 {
        b - d * (1.0 - g)
    } else {
        a + d * g
    }
}
