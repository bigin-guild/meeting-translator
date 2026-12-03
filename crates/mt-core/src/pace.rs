//! Catch-up pacing of translated speech, ported from `mt/pace.py` (`decide`; `stretch` belongs to `mt-dsp`).

/// The speed for the next queued sentence (1.0 = normal), or `None` to skip it.
///
/// `backlog_s` counts all speech waiting to be played, this sentence included; `newer` counts the sentences queued
/// after it (a sentence is skipped only if a newer one exists, so the last thing said is never dropped).
pub fn decide(
    sentence_s: f64,
    backlog_s: f64,
    newer: usize,
    target_lag: f64,
    max_speed: f64,
    max_lag: f64,
) -> Option<f64> {
    if max_lag > 0.0 && backlog_s > max_lag && newer > 0 {
        return None;
    }
    let excess = backlog_s - target_lag;
    if excess <= 0.0 || max_speed <= 1.0 || sentence_s <= 0.0 {
        return Some(1.0);
    }
    let need = if excess < sentence_s {
        sentence_s / (sentence_s - excess)
    } else {
        max_speed
    };
    Some(py_min(max_speed, py_max(1.0, need)))
}

// Python's builtins keep the first argument unless the second compares strictly beyond it, so a NaN second
// argument loses and a NaN first one wins; `f64::min`/`max` drop the NaN either way.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
