//! `mt/echo.py`: remove our own translated voice from a speaker loopback capture.
//!
//! When the meeting can only be heard through the speaker loopback and the translated voice plays on that same
//! device, the capture holds both. The loopback is digital, so our voice is subtracted rather than the capture muted:
//! the player tells a [`Reference`] what it writes and when, and [`CancelEcho`] finds where that voice sits in the
//! capture (cross correlation), fits a short FIR filter by least squares (fractional delay, resampling, volume) and
//! subtracts it, leaving uncorrelated meeting speech alone.

use std::sync::{Mutex, MutexGuard};

use crate::ResampleError;
use crate::resample::FloatStream;

/// The rate of the reference timeline and of the capture.
pub const RATE: u32 = 16000;

const RATE_F: f64 = RATE as f64;
// A write later than this after the end of the current run starts a new run (the device went quiet meanwhile).
const RUN_GAP_S: f64 = 0.1;
// Below this correlation strength the voice is not taken as located.
const MIN_STRENGTH: f64 = 0.05;
// Mean square per sample under which the reference counts as silent.
const QUIET: f64 = 1e3;

struct Timeline {
    buf: Vec<f32>,
    end: i64, // absolute index just after the last sample written
    run_t0: f64,
    run_len: i64,
    rs: Option<FloatStream>,
    rs_rate: u32,
    run_id: u64,
}

/// What the player sent to the device, resampled to [`RATE`] and placed on a wall-clock timeline
/// (sample index = monotonic time × `RATE`).
pub struct Reference {
    n: i64,
    timeline: Mutex<Timeline>,
}

// The player and the capture share the reference; a panic on one side must not lock the other out.
fn lock(m: &Mutex<Timeline>) -> MutexGuard<'_, Timeline> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Reference {
    /// Keeps the last `seconds` of the timeline.
    pub fn new(seconds: f64) -> Self {
        let n = (seconds * RATE_F) as i64;
        assert!(n > 0, "a reference of {seconds} s holds no sample");
        Reference {
            n,
            timeline: Mutex::new(Timeline {
                buf: vec![0.0; n as usize],
                end: 0,
                run_t0: -1.0,
                run_len: 0,
                rs: None,
                rs_rate: 0,
                run_id: 0,
            }),
        }
    }

    /// `x`: mono int16 at the device `rate`, about to be written to the device at time `t` (seconds, monotonic).
    pub fn add(&self, x: &[i16], rate: u32, t: f64) -> Result<(), ResampleError> {
        let mut s = lock(&self.timeline);
        if s.rs.is_none()
            || rate != s.rs_rate
            || t > s.run_t0 + s.run_len as f64 / RATE_F + RUN_GAP_S
        {
            let rs = FloatStream::new(rate, RATE)?;
            s.rs = Some(rs);
            s.rs_rate = rate;
            s.run_t0 = t;
            s.run_len = 0;
            s.run_id += 1;
            s.end = s.end.max((t * RATE_F) as i64);
        }
        let x: Vec<f32> = x.iter().map(|&v| f32::from(v)).collect();
        let y = s.rs.as_mut().expect("a stream for the run").process(&x)?;
        let pos = s.end;
        for (i, &v) in y.iter().enumerate() {
            s.buf[(pos + i as i64).rem_euclid(self.n) as usize] = v;
        }
        s.end += y.len() as i64;
        s.run_len += y.len() as i64;
        Ok(())
    }

    /// Samples `[start, start + n)` of the timeline; zeros where nothing was played or kept.
    pub fn get(&self, start: i64, n: usize) -> Vec<f32> {
        let s = lock(&self.timeline);
        let mut out = vec![0.0; n];
        let (lo, hi) = (start.max(s.end - self.n), (start + n as i64).min(s.end));
        for i in lo..hi {
            out[(i - start) as usize] = s.buf[i.rem_euclid(self.n) as usize];
        }
        out
    }

    /// Changes whenever playback restarts after a pause or at another rate.
    pub fn run_id(&self) -> u64 {
        lock(&self.timeline).run_id
    }
}

impl Default for Reference {
    fn default() -> Self {
        Reference::new(12.0)
    }
}

/// `cancel_echo`'s keyword arguments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CancelParams {
    pub window_s: f64,
    pub max_delay_s: f64,
    pub taps: usize,
    pub memory: f64,
    pub recheck_chunks: usize,
}

impl Default for CancelParams {
    fn default() -> Self {
        CancelParams {
            window_s: 0.5,
            max_delay_s: 0.9,
            taps: 8,
            memory: 0.97,
            recheck_chunks: 10,
        }
    }
}

/// `cancel_echo`'s `stats`: each value absent until first set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EchoStats {
    pub offset: Option<i64>,
    pub strength: Option<f64>,
}

/// `cancel_echo` for a capture of PCM16 mono at [`RATE`] from the speaker loopback our voice plays on, one chunk at
/// a time.
///
/// Within one playback run the capture and our voice keep a fixed offset (same device clock), so the offset is found
/// once by cross correlation and only re-checked now and then, and the filter is fitted on everything heard so far
/// (normal equations with slow forgetting): the meeting talking over us then barely disturbs the fit.
pub struct CancelEcho {
    win: usize,
    search: i64,
    taps: usize,
    memory: f64,
    recheck: usize,
    hist: Vec<f32>,
    captured: i64,       // capture samples so far: the capture's own clock
    offset: Option<i64>, // reference timeline index minus capture clock index
    run_id: Option<u64>,
    since_check: usize,
    a: Vec<f64>,
    b: Vec<f64>,
    stats: EchoStats,
}

impl CancelEcho {
    pub fn new(params: CancelParams) -> Self {
        let t = 2 * params.taps + 1;
        CancelEcho {
            win: (params.window_s * RATE_F) as usize,
            search: (params.max_delay_s * RATE_F) as i64,
            taps: params.taps,
            memory: params.memory,
            recheck: params.recheck_chunks,
            hist: Vec::new(),
            captured: 0,
            offset: None,
            run_id: None,
            since_check: 0,
            a: vec![0.0; t * t],
            b: vec![0.0; t],
            stats: EchoStats::default(),
        }
    }

    /// One capture chunk read at `now` (seconds, the reference's clock), with our voice subtracted.
    pub fn process(&mut self, chunk: &[i16], reference: &Reference, now: f64) -> Vec<i16> {
        if chunk.is_empty() {
            return Vec::new();
        }
        let taps = self.taps as i64;
        let t = 2 * self.taps + 1;
        let y: Vec<f32> = chunk.iter().map(|&v| f32::from(v)).collect();
        let n = y.len() as i64;
        self.hist.extend_from_slice(&y);
        // numpy's `[-0:]` keeps everything
        if self.win > 0 && self.hist.len() > self.win {
            self.hist.drain(..self.hist.len() - self.win);
        }
        self.captured += n;
        let end = (now * RATE_F) as i64;
        let h = self.hist.len() as i64;
        let region_start = end - h - self.search - taps;
        let region = reference.get(region_start, (h + self.search + 2 * taps) as usize);
        let energy: f64 = region.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
        if energy < QUIET * region.len() as f64 {
            return chunk.to_vec(); // we were silent lately: nothing to remove
        }
        let run_id = reference.run_id();
        if self.run_id != Some(run_id) {
            // playback restarted: the offset may have moved
            self.run_id = Some(run_id);
            self.offset = None;
        }
        self.since_check += 1;
        if (self.offset.is_none() || self.since_check >= self.recheck) && self.hist.len() >= 4 * t {
            self.since_check = 0;
            let (k, strength) = lag(&self.hist, &region[self.taps..region.len() - self.taps]);
            if strength >= MIN_STRENGTH {
                let new = region_start + taps + k as i64 - (self.captured - h);
                if self.offset != Some(new) {
                    self.offset = Some(new);
                    self.a.fill(0.0);
                    self.b.fill(0.0);
                }
                self.stats.strength = Some(strength);
            }
        }
        let Some(offset) = self.offset else {
            // our voice is playing but not located yet: mute as before
            return vec![0; chunk.len()];
        };
        let r: Vec<f64> = reference
            .get(self.captured - n + offset - taps, (n + 2 * taps) as usize)
            .into_iter()
            .map(f64::from)
            .collect();
        let rows = chunk.len();
        for v in self.a.iter_mut().chain(self.b.iter_mut()) {
            *v *= self.memory;
        }
        for j in 0..t {
            for l in 0..t {
                self.a[j * t + l] += (0..rows).map(|i| r[i + j] * r[i + l]).sum::<f64>();
            }
            self.b[j] += (0..rows).map(|i| r[i + j] * f64::from(y[i])).sum::<f64>();
        }
        let trace: f64 = (0..t).map(|j| self.a[j * t + j]).sum();
        let mut m = self.a.clone();
        for j in 0..t {
            m[j * t + j] += 1e-6 * trace / t as f64 + 1e-9;
        }
        let w = solve(m, self.b.clone(), t);
        self.stats.offset = Some(offset);
        (0..rows)
            .map(|i| {
                let fit: f64 = (0..t).map(|j| r[i + j] * w[j]).sum();
                // numpy's astype(int16) after clipping cuts toward zero
                (f64::from(y[i]) - fit).clamp(-32768.0, 32767.0) as i16
            })
            .collect()
    }

    pub fn stats(&self) -> EchoStats {
        self.stats
    }
}

// `_lag`: the offset k maximizing the correlation of y with r[k..k + len(y)], and its strength.
fn lag(y: &[f32], r: &[f32]) -> (usize, f64) {
    let n = r.len() + y.len();
    let m = 1usize << (usize::BITS - (n - 1).leading_zeros());
    let spectrum = |x: &[f32]| {
        let mut re: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
        re.resize(m, 0.0);
        let mut im = vec![0.0; m];
        fft(&mut re, &mut im, false);
        (re, im)
    };
    let (rr, ri) = spectrum(r);
    let (yr, yi) = spectrum(y);
    // R · conj(Y), back to time: the cross correlation
    let mut re: Vec<f64> = (0..m).map(|i| rr[i] * yr[i] + ri[i] * yi[i]).collect();
    let mut im: Vec<f64> = (0..m).map(|i| ri[i] * yr[i] - rr[i] * yi[i]).collect();
    fft(&mut re, &mut im, true);
    let lags = r.len() - y.len() + 1;
    let mut k = 0;
    for i in 1..lags {
        // np.argmax: the first maximum
        if re[i].abs() > re[k].abs() {
            k = i;
        }
    }
    let dot = |a: &[f32], b: &[f32]| -> f64 {
        a.iter()
            .zip(b)
            .map(|(&p, &q)| f64::from(p) * f64::from(q))
            .sum()
    };
    let seg = &r[k..k + y.len()];
    let norm = (dot(y, y) * dot(seg, seg)).sqrt() + 1e-9;
    (k, (re[k] / m as f64).abs() / norm)
}

// In-place radix-2 FFT; the inverse is left unscaled.
fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let twiddle: Vec<(f64, f64)> = (0..n / 2)
        .map(|k| {
            let a = sign * 2.0 * std::f64::consts::PI * k as f64 / n as f64;
            (a.cos(), a.sin())
        })
        .collect();
    let mut len = 2;
    while len <= n {
        let (half, stride) = (len / 2, n / len);
        for start in (0..n).step_by(len) {
            for k in 0..half {
                let (wr, wi) = twiddle[k * stride];
                let (a, b) = (start + k, start + k + half);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

// np.linalg.solve (LAPACK gesv): Gaussian elimination with partial pivoting, the first largest pivot.
fn solve(mut m: Vec<f64>, mut b: Vec<f64>, t: usize) -> Vec<f64> {
    for col in 0..t {
        let mut p = col;
        for row in col + 1..t {
            if m[row * t + col].abs() > m[p * t + col].abs() {
                p = row;
            }
        }
        if p != col {
            for c in 0..t {
                m.swap(p * t + c, col * t + c);
            }
            b.swap(p, col);
        }
        let pivot = m[col * t + col];
        for row in col + 1..t {
            let f = m[row * t + col] / pivot;
            if f != 0.0 {
                for c in col..t {
                    m[row * t + c] -= f * m[col * t + c];
                }
                b[row] -= f * b[col];
            }
        }
    }
    let mut x = vec![0.0; t];
    for row in (0..t).rev() {
        let s: f64 = (row + 1..t).map(|c| m[row * t + c] * x[c]).sum();
        x[row] = (b[row] - s) / m[row * t + row];
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lag_finds_a_known_offset() {
        let mut state = 1u32;
        let r: Vec<f32> = (0..4000)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 20) as f32 - 2048.0
            })
            .collect();
        let y = r[1234..1234 + 800].to_vec();
        let (k, strength) = lag(&y, &r);
        assert_eq!(k, 1234);
        assert!((strength - 1.0).abs() < 1e-9, "{strength}");
    }

    #[test]
    fn solve_matches_a_known_system() {
        let m = vec![0.0, 2.0, 1.0, 1.0, 1.0, 0.0, 3.0, 0.0, 1.0];
        let x = solve(m, vec![3.0, 3.0, 7.0], 3);
        for (a, b) in x.iter().zip([2.0, 1.0, 1.0]) {
            assert!((a - b).abs() < 1e-12, "{x:?}");
        }
    }
}
