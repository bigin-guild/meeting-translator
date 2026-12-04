//! `mt/pitch.py`: a man's voice from a woman's by its pitch (F0), so each meeting speaker can be read in a voice of
//! the same kind.

use std::collections::{HashMap, VecDeque};

use mt_core::voices::Gender;

pub const RATE: u32 = 16000;
/// 40 ms: at least two periods of the lowest pitch looked for.
pub const FRAME: usize = 640;
/// 20 ms.
pub const HOP: usize = 320;
pub const F0_MIN: f64 = 60.0;
pub const F0_MAX: f64 = 400.0;
/// Quieter frames are pauses or noise (int16 scale).
pub const MIN_RMS: f64 = 150.0;
/// Normalized autocorrelation peak: below it the frame is not voiced.
pub const MIN_CLARITY: f64 = 0.45;
/// A speaker's median below it: a man's voice.
pub const THRESHOLD_HZ: f64 = 160.0;
/// A verdict already given flips only this far past the threshold.
pub const HYSTERESIS_HZ: f64 = 5.0;
/// Voiced frames (~0.4 s of voice) before a sentence's own verdict.
pub const MIN_FRAMES: usize = 20;
/// ... and before a speaker's (~0.8 s).
pub const SPEAKER_MIN_FRAMES: usize = 40;
/// A speaker heard this long (~6 s of voice) with a verdict is trusted over any single sentence.
pub const SETTLED_FRAMES: usize = 300;
/// Per speaker: the latest ~30 s of voice.
pub const KEEP_FRAMES: usize = 1500;
/// One sentence's own audio is trusted over the speaker's verdict only when clearly on one side.
pub const SENTENCE_MALE_HZ: f64 = 125.0;
pub const SENTENCE_FEMALE_HZ: f64 = 190.0;
/// ... and a short one (fewer than `MIN_FRAMES`) only when far from the threshold.
pub const SHORT_FRAMES: usize = 8;
pub const SHORT_MALE_HZ: f64 = 130.0;
pub const SHORT_FEMALE_HZ: f64 = 200.0;
/// Words closer than this are one stretch of speech, measured at once...
pub const MERGE_GAP_MS: f64 = 300.0;
/// ... measured already once this long.
pub const MEASURE_MS: f64 = 1500.0;
/// The audio a `Tape` keeps by default (s).
pub const KEEP_S: f64 = 30.0;

/// What `sentence_gender` says of one sentence's original audio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SentencePitch {
    pub gender: Option<Gender>,
    pub hz: Option<i64>,
    pub frames: u64,
}

/// What `Genders::stats` reports of a speaker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchStats {
    pub hz: Option<i64>,
    pub frames: u64,
    pub gender: Option<Gender>,
}

/// The pitch (Hz) of every voiced 40 ms frame of int16 mono audio.
pub fn f0_frames(samples: &[i16], rate: u32) -> Vec<f64> {
    let rate = f64::from(rate);
    // int(): both are positive
    let (lo, hi) = ((rate / F0_MAX) as usize, (rate / F0_MIN) as usize);
    let mut out = Vec::new();
    // Python's r[lo - 1:hi + 2]; with lo 0 it starts at the last lag, too few to hold a peak
    if samples.len() < FRAME || lo == 0 {
        return out;
    }
    let (start, stop) = (lo - 1, (hi + 2).min(FRAME));
    if stop < start + 3 {
        return out;
    }
    let (mut fr, mut sq) = ([0.0; FRAME], [0.0; FRAME]);
    let mut w = vec![0.0; stop - start];
    for i in (0..=samples.len() - FRAME).step_by(HOP) {
        let frame = &samples[i..i + FRAME];
        // a sum of int16 is exact in any order, as numpy's
        let mean = frame.iter().map(|&v| f64::from(v)).sum::<f64>() / FRAME as f64;
        for ((f, s), &v) in fr.iter_mut().zip(sq.iter_mut()).zip(frame) {
            *f = f64::from(v) - mean;
            *s = *f * *f;
        }
        if (pairwise(&sq) / FRAME as f64).sqrt() < MIN_RMS {
            continue;
        }
        let r0 = lag(&fr, 0);
        if r0 <= 0.0 {
            continue;
        }
        for (k, w) in w.iter_mut().enumerate() {
            *w = lag(&fr, start + k) / r0;
        }
        // a real period is a peak of the autocorrelation; noise, breath or music decays from lag 0, and its
        // largest value in range sits on the edge
        let mut best: Option<usize> = None;
        for p in 0..w.len() - 2 {
            if w[p + 1] > w[p] && w[p + 1] >= w[p + 2] && best.is_none_or(|b| w[p + 1] > w[b + 1]) {
                best = Some(p);
            }
        }
        let Some(p) = best else {
            continue;
        };
        let at = |k: usize| w[k - start];
        let mut period = lo + p;
        let r_period = at(period);
        if r_period < MIN_CLARITY {
            continue;
        }
        // the peak at twice the period can win: prefer the true one when nearly as strong
        let half = period / 2;
        if half >= lo && at(half) > 0.85 * r_period {
            period = half;
        }
        out.push(rate / period as f64);
    }
    out
}

// The autocorrelation of a frame at one lag, as numpy's FFT gives it but summed directly.
fn lag(fr: &[f64], k: usize) -> f64 {
    fr[..fr.len() - k]
        .iter()
        .zip(&fr[k..])
        .map(|(a, b)| a * b)
        .sum()
}

// numpy's pairwise summation of float64, which `np.mean` uses.
fn pairwise(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        a.iter().fold(0.0, |s, &v| s + v)
    } else if n <= 128 {
        let mut r: [f64; 8] = a[..8].try_into().unwrap();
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

// `np.median`: the middle value, or the mean of the two middle ones.
fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<f64> = values.collect();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// The gender, median Hz and voiced frames of one sentence's original audio. The gender is `None` when there is
/// too little voice or the pitch sits between `SENTENCE_MALE_HZ` and `SENTENCE_FEMALE_HZ`; a short sentence
/// (`SHORT_FRAMES` or more) decides only when clearly low or high.
pub fn sentence_gender(samples: &[i16], rate: u32) -> SentencePitch {
    let hz = f0_frames(samples, rate);
    if hz.is_empty() {
        return SentencePitch {
            gender: None,
            hz: None,
            frames: 0,
        };
    }
    let med = median(hz.iter().copied());
    let (male, female) = if hz.len() >= MIN_FRAMES {
        (SENTENCE_MALE_HZ, SENTENCE_FEMALE_HZ)
    } else if hz.len() >= SHORT_FRAMES {
        (SHORT_MALE_HZ, SHORT_FEMALE_HZ)
    } else {
        (f64::NEG_INFINITY, f64::INFINITY)
    };
    let gender = if med < male {
        Some(Gender::M)
    } else if med > female {
        Some(Gender::F)
    } else {
        None
    };
    SentencePitch {
        gender,
        hz: Some(med.round_ties_even() as i64),
        frames: hz.len() as u64,
    }
}

/// The latest audio sent, addressable by stream times (ms from the stream's start): a ring where sample n sits at
/// n % its length.
pub struct Tape {
    rate: u32,
    buf: Vec<i16>,
    /// Samples written since the stream began.
    total: u64,
}

impl Tape {
    /// Keeps the latest `keep_s` seconds; panics when that is not one sample.
    pub fn new(keep_s: f64, rate: u32) -> Self {
        let len = (keep_s * f64::from(rate)) as usize;
        assert!(len > 0, "a tape keeps at least one sample");
        Tape {
            rate,
            buf: vec![0; len],
            total: 0,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    /// PCM16 little-endian; an odd last byte is not a sample.
    pub fn write(&mut self, chunk: &[u8]) {
        let samples = chunk.as_chunks::<2>().0;
        let len = self.buf.len();
        let x = &samples[samples.len().saturating_sub(len)..];
        let skipped = (samples.len() - x.len()) as u64;
        let i = ((self.total + skipped) % len as u64) as usize;
        let head = x.len().min(len - i);
        for (b, s) in self.buf[i..i + head].iter_mut().zip(&x[..head]) {
            *b = i16::from_le_bytes(*s);
        }
        for (b, s) in self.buf.iter_mut().zip(&x[head..]) {
            *b = i16::from_le_bytes(*s);
        }
        self.total += samples.len() as u64;
    }

    /// The samples between two stream times; what has left the ring (or not come yet) is missing.
    pub fn get(&self, start_ms: f64, end_ms: f64) -> Vec<i16> {
        let rate = f64::from(self.rate);
        let (len, total) = (self.buf.len() as i64, self.total as i64);
        let a = ((start_ms * rate / 1000.0) as i64).max(total - len).max(0);
        let b = ((end_ms * rate / 1000.0) as i64).min(total);
        (a..b).map(|n| self.buf[(n % len) as usize]).collect()
    }
}

impl Default for Tape {
    fn default() -> Self {
        Tape::new(KEEP_S, RATE)
    }
}

/// A speaker's words waiting to be measured together (ms from the stream's start).
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub speaker: String,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// Per speaker: the pitch heard so far and the verdict (`None` until enough voice). Told the times of each speaker's
/// final words (`speech`), it hands back the stretch due for measuring, whose frames come back through `measured`.
#[derive(Default)]
pub struct Genders {
    f0: HashMap<String, VecDeque<f64>>,
    verdict: HashMap<String, Gender>,
    pending: Option<Stretch>,
}

impl Genders {
    /// A final word, measured with its neighbours: the stretch now due for measuring, if any.
    pub fn speech(&mut self, speaker: &str, start_ms: f64, end_ms: f64) -> Option<Stretch> {
        if let Some(p) = &mut self.pending
            && p.speaker == speaker
            && start_ms - p.end_ms <= MERGE_GAP_MS
        {
            // Python's max(p_end, end_ms)
            if end_ms > p.end_ms {
                p.end_ms = end_ms;
            }
            // a long stretch is measured as it goes: a new speaker's verdict is there for their first sentence
            return if p.end_ms - p.start_ms >= MEASURE_MS {
                self.flush()
            } else {
                None
            };
        }
        let due = self.flush();
        self.pending = Some(Stretch {
            speaker: speaker.to_owned(),
            start_ms,
            end_ms,
        });
        due
    }

    /// The words waiting, due for measuring now.
    pub fn flush(&mut self) -> Option<Stretch> {
        self.pending.take()
    }

    /// The frames measured of a stretch of `speaker`'s; the speakers whose numbers changed.
    pub fn measured(&mut self, speaker: &str, hz: &[f64]) -> Vec<String> {
        if hz.is_empty() {
            return Vec::new();
        }
        let frames = self.f0.entry(speaker.to_owned()).or_default();
        for &v in hz {
            if frames.len() == KEEP_FRAMES {
                frames.pop_front();
            }
            frames.push_back(v);
        }
        self.judge(speaker);
        vec![speaker.to_owned()]
    }

    fn judge(&mut self, speaker: &str) {
        let frames = &self.f0[speaker];
        if frames.len() < SPEAKER_MIN_FRAMES {
            return;
        }
        let med = median(frames.iter().copied());
        match self.verdict.get(speaker) {
            Some(Gender::M) if med < THRESHOLD_HZ + HYSTERESIS_HZ => return,
            Some(Gender::F) if med > THRESHOLD_HZ - HYSTERESIS_HZ => return,
            _ => {}
        }
        let g = if med < THRESHOLD_HZ {
            Gender::M
        } else {
            Gender::F
        };
        self.verdict.insert(speaker.to_owned(), g);
    }

    pub fn gender(&self, speaker: Option<&str>) -> Option<Gender> {
        self.verdict
            .get(speaker.filter(|s| !s.is_empty())?)
            .copied()
    }

    /// The speaker's verdict rests on enough voice that one sentence's pitch does not overrule it.
    pub fn settled(&self, speaker: Option<&str>) -> bool {
        speaker.is_some_and(|s| {
            !s.is_empty()
                && self.verdict.contains_key(s)
                && self.f0.get(s).map_or(0, VecDeque::len) >= SETTLED_FRAMES
        })
    }

    /// What the log shows: median pitch, voiced frames measured, verdict.
    pub fn stats(&self, speaker: &str) -> PitchStats {
        let frames = self.f0.get(speaker).filter(|f| !f.is_empty());
        PitchStats {
            hz: frames.map(|f| median(f.iter().copied()).round_ties_even() as i64),
            frames: frames.map_or(0, |f| f.len() as u64),
            gender: self.verdict.get(speaker).copied(),
        }
    }
}
