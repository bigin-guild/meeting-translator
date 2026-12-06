//! libsoxr keeps one FFT table per process that grows, without a lock, the first time a converter needs a longer FFT
//! than any before; a converter processing on another thread reads that table meanwhile. Each run below starts a fresh
//! process, so its threads are the first users of libsoxr there and race on the table's growth.

use mt_dsp::{FloatStream, Resampler};
use std::collections::hash_map::DefaultHasher;
use std::env;
use std::hash::{Hash, Hasher};
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::thread;

const CHILD: &str = "MT_DSP_SOXR_RACE_CHILD";
const NAME: &str =
    "first_use_of_libsoxr_on_many_threads_at_once_neither_crashes_nor_changes_samples";
const PROCESSES: usize = 50;
const ROUNDS: usize = 3;

// Rate pairs whose filters need FFTs of different lengths, so the table grows several times during the race.
const PAIRS: &[(u32, u32)] = &[
    (8_000, 48_000),
    (11_025, 48_000),
    (16_000, 48_000),
    (22_050, 16_000),
    (24_000, 48_000),
    (32_000, 44_100),
    (44_100, 16_000),
    (44_100, 48_000),
    (48_000, 16_000),
    (48_000, 22_050),
    (48_000, 44_100),
    (96_000, 8_000),
];

fn tone(rate: u32) -> Vec<i16> {
    (0..rate / 2)
        .map(|i| {
            let t = f64::from(i) / f64::from(rate);
            (8_000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16
        })
        .collect()
}

// int16 converters, made, used and dropped again each round
fn int16(a: u32, b: u32) -> Vec<i16> {
    let input = tone(a);
    let mut out = Vec::new();
    for _ in 0..ROUNDS {
        out.clear();
        let mut r = Resampler::new(a, 1, b).expect("rate pair");
        for chunk in input.chunks(a as usize / 50) {
            out.extend(r.process(chunk).expect("process"));
        }
        out.extend(r.flush().expect("flush"));
    }
    out
}

// float converters, the other path into libsoxr
fn float(a: u32, b: u32) -> Vec<f32> {
    let input: Vec<f32> = tone(a).iter().map(|&s| f32::from(s) / 32_768.0).collect();
    let mut out = Vec::new();
    for _ in 0..ROUNDS {
        out.clear();
        let mut s = FloatStream::new(a, b).expect("rate pair");
        for chunk in input.chunks(a as usize / 50) {
            out.extend(s.process(chunk).expect("process"));
        }
    }
    out
}

// Every sample of every conversion, in order: equal digests, equal samples.
fn digest(ints: &[Vec<i16>], floats: &[Vec<f32>]) -> u64 {
    let mut h = DefaultHasher::new();
    ints.hash(&mut h);
    for f in floats {
        f.len().hash(&mut h);
        f.iter().for_each(|x| x.to_bits().hash(&mut h));
    }
    h.finish()
}

// The same conversions one at a time, in a process where nothing races: a reference computed after the race in the
// racing process would read the same table, and a table the race left wrong for good would make both sides wrong alike.
fn alone() -> u64 {
    let ints: Vec<Vec<i16>> = PAIRS.iter().map(|&(a, b)| int16(a, b)).collect();
    let floats: Vec<Vec<f32>> = PAIRS.iter().map(|&(a, b)| float(a, b)).collect();
    digest(&ints, &floats)
}

fn race() -> u64 {
    let barrier = Arc::new(Barrier::new(PAIRS.len() * 2));
    let mut ints = Vec::new();
    let mut floats = Vec::new();
    for &(a, b) in PAIRS {
        let go = Arc::clone(&barrier);
        ints.push(thread::spawn(move || {
            go.wait();
            int16(a, b)
        }));
        let go = Arc::clone(&barrier);
        floats.push(thread::spawn(move || {
            go.wait();
            float(a, b)
        }));
    }
    let ints: Vec<Vec<i16>> = ints.into_iter().map(|h| h.join().unwrap()).collect();
    let floats: Vec<Vec<f32>> = floats.into_iter().map(|h| h.join().unwrap()).collect();
    digest(&ints, &floats)
}

#[test]
fn first_use_of_libsoxr_on_many_threads_at_once_neither_crashes_nor_changes_samples() {
    if env::var_os(CHILD).is_some() {
        println!("raced {:016x}", race());
        return;
    }
    let expected = format!("raced {:016x}", alone());
    let exe = env::current_exe().expect("test binary");
    for run in 0..PROCESSES {
        let out = Command::new(&exe)
            .args(["--exact", NAME, "--test-threads=1", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .expect("start the test binary");
        assert!(
            out.status.success(),
            "process {run} of {PROCESSES} failed: {:?}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        // a child whose filter matched no test exits 0 too, having raced nothing
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("test result: ok. 1 passed;"),
            "process {run} of {PROCESSES} ran no race:\n{stdout}"
        );
        assert!(
            stdout.contains(&expected),
            "process {run} of {PROCESSES}: samples differ from the same conversions alone ({expected})\n{stdout}"
        );
    }
}
