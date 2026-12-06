//! `mt/audio.py`'s `Player` tests (tests/pace_test.py and tests/app_test.py) on `mt_dsp::Player`, with a fake
//! device that keeps every write.

use mt_dsp::{DUCK, Monotonic, PAN, Pacing, Playback, Player, Resampler, Sink};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

type Writes = Arc<Mutex<Vec<Vec<i16>>>>;

struct FakeStream(Writes);

impl Sink for FakeStream {
    fn write(&mut self, frames: &[i16]) -> io::Result<()> {
        self.0.lock().unwrap().push(frames.to_vec());
        Ok(())
    }
}

struct Broken;

impl Sink for Broken {
    fn write(&mut self, _: &[i16]) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "device gone"))
    }
}

fn fixed(now: f64) -> Monotonic {
    Arc::new(move || now)
}

fn make(in_rate: u32, rate: u32, ch: u16, pacing: Pacing) -> (Player, Playback, Writes) {
    let writes = Writes::default();
    let (p, run) = Player::new(
        in_rate,
        rate,
        ch,
        pacing,
        Box::new(FakeStream(writes.clone())),
        fixed(0.0),
    )
    .expect("a player");
    (p, run, writes)
}

fn paced(max_speed: f64, max_lag: f64) -> Pacing {
    Pacing {
        target_lag: 0.0,
        max_speed,
        max_lag,
    }
}

const RATE: u32 = 24000;

// tests/pace_test.py's tone(): 8000 · sin(2π·hz·t), cut toward zero
fn tone(rate: u32, seconds: f64, hz: f64) -> Vec<i16> {
    let n = (f64::from(rate) * seconds) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            (8000.0 * (2.0 * std::f64::consts::PI * hz * t).sin()) as i16
        })
        .collect()
}

fn ones(v: i16, n: usize) -> Vec<i16> {
    vec![v; n]
}

fn frames(writes: &Writes, ch: u16) -> usize {
    writes
        .lock()
        .unwrap()
        .iter()
        .map(|w| w.len())
        .sum::<usize>()
        / usize::from(ch)
}

// tests/pace_test.py's feed(): every sentence queued, then played synchronously
fn feed(pacing: Pacing, sentences_s: &[f64]) -> f64 {
    let (p, run, writes) = make(RATE, RATE, 1, pacing);
    for &s in sentences_s {
        p.start_sentence(0);
        p.write(&tone(RATE, s, 220.0), 0);
        p.end_sentence(0);
    }
    p.close(true);
    run.run().expect("played");
    frames(&writes, 1) as f64 / f64::from(RATE)
}

#[test]
fn test_player_catches_up_by_sentence() {
    let off = feed(Pacing::default(), &[3.0, 3.0, 3.0]);
    assert!((off - 9.0).abs() < 0.01, "pacing off: {off}");
    let sped = feed(paced(1.3, 0.0), &[3.0, 3.0, 3.0]);
    assert!(
        (sped - 9.0 / 1.3).abs() < 0.05,
        "all waited, max speed: {sped}"
    );
    let skipped = feed(paced(1.3, 5.0), &[3.0, 3.0, 3.0]);
    assert!(skipped < 5.0, "old sentences dropped: {skipped}");
    assert!(skipped > 2.0, "the last one is spoken: {skipped}");
}

#[test]
fn test_player_streaming_sentence_not_slowed() {
    let (p, run, writes) = make(RATE, RATE, 1, paced(1.3, 0.0));
    p.start_sentence(0);
    p.write(&tone(RATE, 1.0, 220.0), 0);
    p.close(true);
    run.run().expect("played");
    let s = frames(&writes, 1) as f64 / f64::from(RATE);
    assert!((s - 1.0).abs() < 0.01, "{s}");
}

fn sentence(p: &Player, track: usize, pcm: &[i16]) {
    p.start_sentence(track);
    p.write(pcm, track);
    p.end_sentence(track);
}

fn interleaved(writes: &Writes) -> Vec<i16> {
    writes.lock().unwrap().concat()
}

#[test]
fn test_player_tracks_mix() {
    let (p, run, writes) = make(16000, 16000, 2, Pacing::default());
    p.set_overlap(true);
    let echo = Arc::new(Mutex::new((Vec::<i16>::new(), Vec::<u32>::new())));
    let e = echo.clone();
    p.set_echo_ref(Some(Box::new(move |x: &[i16], rate: u32| {
        let mut e = e.lock().unwrap();
        e.0.extend_from_slice(x);
        e.1.push(rate);
    })));
    let played = Arc::new(Mutex::new(Vec::new()));
    let pl = played.clone();
    p.set_on_played(Some(Box::new(move |track: usize, tempo: f64, _at: f64| {
        pl.lock().unwrap().push((track, tempo));
    })));
    sentence(&p, 0, &ones(1000, 16000));
    sentence(&p, 1, &ones(2000, 8000));
    p.close(true);
    run.run().expect("played");
    let out = interleaved(&writes);
    assert_eq!(
        out.len() / 2,
        16000,
        "the longer voice's length: they play at the same time"
    );
    let (lg, rg) = PAN[0];
    let at = |i: usize| (f64::from(out[2 * i]), f64::from(out[2 * i + 1]));
    let mid = at(4000); // both voices, the older one ducked
    assert!(
        (mid.0 - (1000.0 * DUCK * lg + 2000.0 * PAN[1].0)).abs() <= 2.0,
        "{mid:?}"
    );
    assert!(
        (mid.1 - (1000.0 * DUCK * rg + 2000.0 * PAN[1].1)).abs() <= 2.0,
        "{mid:?}"
    );
    let late = at(12000); // the newer voice is done: the older one alone, still ducked
    assert!((late.0 - 1000.0 * DUCK * lg).abs() <= 2.0, "{late:?}");
    assert!((late.1 - 1000.0 * DUCK * rg).abs() <= 2.0, "{late:?}");
    let echo = echo.lock().unwrap();
    assert_eq!(echo.0.len(), 16000);
    assert!(echo.1.iter().all(|&r| r == 16000));
    let mean = (out[8000] as i32 + out[8001] as i32).div_euclid(2);
    assert!((i32::from(echo.0[4000]) - mean).abs() <= 1);
    let mut played = played.lock().unwrap().clone();
    played.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(played, vec![(0, 1.0), (1, 1.0)]);

    // loud voices together: clipped, not wrapped around
    let (p, run, writes) = make(16000, 16000, 2, Pacing::default());
    p.set_overlap(true);
    for k in [0, 1] {
        sentence(&p, k, &ones(30000, 1600));
    }
    p.close(true);
    run.run().expect("played");
    let out = interleaved(&writes);
    assert_eq!(*out.iter().max().unwrap(), 32767);
    assert!(*out.iter().min().unwrap() >= 0);

    // one channel: no left / right, both voices mixed in it
    let (p, run, writes) = make(16000, 16000, 1, Pacing::default());
    p.set_overlap(true);
    for (k, v) in [(0, 1000), (1, 2000)] {
        sentence(&p, k, &ones(v, 3200));
    }
    p.close(true);
    run.run().expect("played");
    let out = interleaved(&writes);
    assert!(
        (f64::from(out[1000]) - (1000.0 * DUCK + 2000.0)).abs() <= 2.0,
        "{}",
        out[1000]
    );
}

#[test]
fn test_player_one_voice_unchanged() {
    let (p, run, writes) = make(16000, 16000, 2, Pacing::default());
    let played = Arc::new(Mutex::new(Vec::new()));
    let pl = played.clone();
    p.set_on_played(Some(Box::new(move |track: usize, _: f64, _: f64| {
        pl.lock().unwrap().push(track);
    })));
    for v in [1000, 2000] {
        p.start_sentence(0);
        p.write(&ones(v, 1600), 0);
        p.write(&ones(v, 800), 0);
        p.end_sentence(0);
    }
    p.close(true);
    run.run().expect("played");
    let w = writes.lock().unwrap();
    let sizes: Vec<usize> = w.iter().map(|b| b.len() / 2).collect();
    assert_eq!(sizes, vec![1600, 800, 1600, 800], "piece by piece");
    assert!(
        w.iter().all(|b| b.chunks(2).all(|f| f[0] == f[1])),
        "the same in both ears"
    );
    assert_eq!(*played.lock().unwrap(), vec![0, 0]);

    // resampled: exactly what the resampler alone returns, piece by piece
    let pieces = [
        tone(16000, 0.1, 300.0),
        tone(16000, 0.05, 500.0),
        tone(16000, 0.2, 200.0),
    ];
    let (p, run, writes) = make(16000, 48000, 1, Pacing::default());
    p.start_sentence(0);
    for x in &pieces {
        p.write(x, 0);
    }
    p.end_sentence(0);
    p.close(true);
    run.run().expect("played");
    let mut alone = Resampler::new(16000, 1, 48000).unwrap();
    let want: Vec<Vec<i16>> = pieces
        .iter()
        .map(|x| alone.process(x).unwrap())
        .filter(|y| !y.is_empty())
        .collect();
    assert_eq!(*writes.lock().unwrap(), want);
}

#[test]
fn test_voice_gain() {
    let (p, run, writes) = make(16000, 16000, 1, Pacing::default());
    let rec = Arc::new(Mutex::new(Vec::<i16>::new()));
    let echo = Arc::new(Mutex::new(Vec::<i16>::new()));
    let (r, e) = (rec.clone(), echo.clone());
    p.set_recorder(Some(Box::new(move |x: &[i16]| {
        r.lock().unwrap().extend_from_slice(x)
    })));
    p.set_echo_ref(Some(Box::new(move |x: &[i16], _: u32| {
        e.lock().unwrap().extend_from_slice(x)
    })));
    p.set_gain(0.5);
    p.write(&ones(1000, 100), 0);
    p.close(true);
    run.run().expect("played");
    assert_eq!(writes.lock().unwrap()[0][0], 500);
    assert_eq!(
        rec.lock().unwrap()[0],
        1000,
        "the recorder gets it before the volume"
    );
    assert_eq!(
        echo.lock().unwrap()[0],
        500,
        "the echo reference gets what plays"
    );

    let (p, run, writes) = make(16000, 16000, 1, Pacing::default());
    p.set_gain(2.0);
    p.write(&ones(30000, 100), 0);
    p.close(true);
    run.run().expect("played");
    assert_eq!(
        writes.lock().unwrap()[0][0],
        32767,
        "clipped, not wrapped around"
    );

    let (p, run, writes) = make(16000, 16000, 1, Pacing::default());
    p.set_gain(1.005);
    p.write(&ones(30000, 100), 0);
    p.close(true);
    run.run().expect("played");
    assert_eq!(writes.lock().unwrap()[0][0], 30000, "within 1 %: as is");
}

#[test]
fn player_pacing_settings_keep_their_roles() {
    let s = feed(
        Pacing {
            target_lag: 7.5,
            max_speed: 3.0,
            max_lag: 0.0,
        },
        &[3.0, 3.0, 3.0],
    );
    // the first sentence at 2x (1.5 s over the target), the rest as is; swapping two settings gives 3.8 s or 2 s
    assert!((s - 7.5).abs() < 0.05, "{s}");
}

/// `Player.max_speed` set while it plays (`Session.set_catch_up`): read for each sentence that waited.
#[test]
fn player_max_speed_changed_live() {
    let play = |set: f64| {
        let (p, run, writes) = make(RATE, RATE, 1, Pacing::default());
        p.set_max_speed(set);
        for _ in 0..3 {
            p.start_sentence(0);
            p.write(&tone(RATE, 3.0, 220.0), 0);
            p.end_sentence(0);
        }
        p.close(true);
        run.run().expect("played");
        frames(&writes, 1) as f64 / f64::from(RATE)
    };
    let sped = play(1.3);
    assert!((sped - 9.0 / 1.3).abs() < 0.05, "caught up: {sped}");
    let off = play(1.0);
    assert!((off - 9.0).abs() < 0.01, "back to off: {off}");
}

#[test]
fn player_plays_from_its_own_thread() {
    let (p, run, writes) = make(RATE, RATE, 1, paced(1.3, 0.0));
    let t = std::thread::spawn(move || run.run());
    for _ in 0..3 {
        p.start_sentence(0);
        for _ in 0..5 {
            p.write(&tone(RATE, 0.1, 220.0), 0);
            std::thread::yield_now();
        }
        p.end_sentence(0);
    }
    p.close(true);
    t.join().unwrap().expect("played");
    let s = frames(&writes, 1) as f64 / f64::from(RATE);
    assert!(s > 1.5 / 1.3 - 0.05 && s < 1.5 + 0.01, "{s}");
}

#[test]
fn player_close_without_waiting_drops_the_queue() {
    let (p, run, writes) = make(RATE, RATE, 1, Pacing::default());
    sentence(&p, 0, &tone(RATE, 1.0, 220.0));
    p.close(false);
    run.run().expect("stopped");
    assert_eq!(frames(&writes, 1), 0);
}

#[test]
fn player_active_while_queued_and_just_after_playing() {
    let now = Arc::new(AtomicU64::new(0f64.to_bits()));
    let n = now.clone();
    let clock: Monotonic = Arc::new(move || f64::from_bits(n.load(Ordering::SeqCst)));
    let writes = Writes::default();
    let (p, run) = Player::new(
        RATE,
        RATE,
        1,
        Pacing::default(),
        Box::new(FakeStream(writes.clone())),
        clock,
    )
    .unwrap();
    assert!(!p.active(), "nothing queued, nothing played");
    p.write(&tone(RATE, 0.1, 220.0), 0);
    assert!(p.active(), "queued");
    now.store(10.0f64.to_bits(), Ordering::SeqCst);
    p.close(true);
    run.run().expect("played");
    assert_eq!(p.busy_until(), 10.4);
    now.store(10.3f64.to_bits(), Ordering::SeqCst);
    assert!(p.active(), "still in the device buffer");
    now.store(10.5f64.to_bits(), Ordering::SeqCst);
    assert!(!p.active());
}

#[test]
fn player_report_that_panics_never_stops_the_voice() {
    let (p, run, writes) = make(RATE, RATE, 1, Pacing::default());
    p.set_on_played(Some(Box::new(|_: usize, _: f64, _: f64| {
        panic!("a broken report")
    })));
    sentence(&p, 0, &tone(RATE, 0.2, 220.0));
    sentence(&p, 0, &tone(RATE, 0.2, 220.0));
    p.close(true);
    run.run().expect("played");
    assert_eq!(frames(&writes, 1), 2 * 4800);
}

#[test]
fn player_device_error_ends_playback_with_it() {
    let (p, run) = Player::new(
        RATE,
        RATE,
        1,
        Pacing::default(),
        Box::new(Broken),
        fixed(0.0),
    )
    .unwrap();
    sentence(&p, 0, &tone(RATE, 0.2, 220.0));
    p.close(true);
    let err = run.run().expect_err("the device failed");
    assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
}
