//! WSOLA time stretch, step for step as `mt/pace.py`'s `stretch` with numpy, so that the samples come out the same.

use std::f64::consts::PI;

/// Time-stretch mono int16 audio by `tempo` (>1 = faster), keeping pitch. Audio long enough to stretch panics on
/// a tempo that is not above 0, or so small that the output length overflows.
pub fn stretch(x: &[i16], tempo: f64, rate: u32) -> Vec<i16> {
    if (tempo - 1.0).abs() < 0.01 || x.len() < (rate / 10) as usize {
        return x.to_vec();
    }
    // Python raises on NaN and 0 (int() of NaN, division by zero); an infinite tempo gives no samples in both.
    assert!(tempo > 0.0, "stretch: tempo {tempo} is not above 0");
    let n = (f64::from(rate) * 0.030) as usize; // frame
    let hs = n / 2; // output hop
    let n_out = (x.len() as f64 / tempo) as usize;
    let len = n_out
        .checked_add(n)
        .filter(|&l| l <= isize::MAX as usize / 8)
        .unwrap_or_else(|| panic!("stretch: tempo {tempo} asks for too many samples"));
    if hs == 0 {
        // Python loops forever here (a rate below 67 Hz) unless there is no output; hand the audio back instead.
        return if n_out == 0 { Vec::new() } else { x.to_vec() };
    }
    let tol = (f64::from(rate) * 0.010) as usize; // search range for the best splice point
    let win = hanning(n);
    let pad = n + hs + 2 * tol;
    let mut xp = vec![0.0f64; tol + x.len() + pad]; // xp[i + tol] == x[i]
    for (d, &s) in xp[tol..].iter_mut().zip(x) {
        *d = f64::from(s);
    }
    let mut out = vec![0.0f64; len];
    let mut norm = vec![0.0f64; len];
    let mut prev = 0isize;
    let mut k = 0usize;
    while k * hs < n_out {
        let nominal = ((k * hs) as f64 * tempo) as isize;
        let start = if k == 0 {
            0
        } else {
            let at = (prev + (hs + tol) as isize) as usize;
            let natural = &xp[at..at + n];
            let seg = &xp[nominal as usize..nominal as usize + n + 2 * tol];
            nominal - tol as isize + argmax_correlation(seg, natural) as isize
        };
        let pos = k * hs;
        let from = (start + tol as isize) as usize;
        for i in 0..n {
            out[pos + i] += xp[from + i] * win[i];
            norm[pos + i] += win[i];
        }
        prev = start;
        k += 1;
    }
    out.truncate(n_out);
    out.iter()
        .zip(&norm)
        .map(|(&o, &w)| {
            let y = if w > 0.1 { o / w.max(1e-9) } else { o };
            y.round_ties_even().clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}

// `np.hanning(m)` for m >= 2, in numpy's own form: the textbook `0.5 - 0.5 * cos(2 pi k / (m - 1))` differs in
// the last bits.
fn hanning(m: usize) -> Vec<f64> {
    let mf = m as f64;
    (0..m)
        .map(|i| {
            let n = 1.0 - mf + 2.0 * i as f64;
            0.5 + 0.5 * (PI * n / (mf - 1.0)).cos()
        })
        .collect()
}

// `np.argmax(np.correlate(seg, natural, "valid"))`, first offset on a tie. The frames hold int16 values, so every
// product and sum is an integer below 2^53 and the order of summation cannot change the result.
fn argmax_correlation(seg: &[f64], natural: &[f64]) -> usize {
    let mut best = (0, f64::NEG_INFINITY);
    for j in 0..=seg.len() - natural.len() {
        let c: f64 = seg[j..].iter().zip(natural).map(|(a, b)| a * b).sum();
        if c > best.1 {
            best = (j, c);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::stretch;

    #[test]
    fn a_rate_with_no_hop_hands_the_audio_back() {
        let x: Vec<i16> = (0..40).map(|i| i * 100).collect();
        assert_eq!(stretch(&x, 1.3, 50), x);
    }

    #[test]
    fn a_rate_with_no_hop_and_no_output_gives_no_samples_as_python_does() {
        assert!(stretch(&[1; 40], 100.0, 50).is_empty());
    }

    #[test]
    #[should_panic(expected = "not above 0")]
    fn nan_tempo_panics_at_a_rate_with_no_hop() {
        stretch(&[1; 40], f64::NAN, 50);
    }

    #[test]
    #[should_panic(expected = "too many samples")]
    fn a_tempo_too_small_for_the_output_length_panics() {
        stretch(&[0; 4800], 1e-300, 24000);
    }

    #[test]
    #[should_panic(expected = "not above 0")]
    fn nan_tempo_panics() {
        stretch(&[0; 4800], f64::NAN, 24000);
    }

    #[test]
    #[should_panic(expected = "not above 0")]
    fn zero_tempo_panics() {
        stretch(&[0; 4800], 0.0, 24000);
    }

    #[test]
    fn zero_tempo_on_short_audio_hands_it_back_as_python_does() {
        assert_eq!(stretch(&[7; 100], 0.0, 24000), vec![7; 100]);
    }

    #[test]
    fn infinite_tempo_gives_no_samples_as_python_does() {
        assert!(stretch(&[7; 4800], f64::INFINITY, 24000).is_empty());
    }
}
