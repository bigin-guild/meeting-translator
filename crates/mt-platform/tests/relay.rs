//! `test_cable_relay` and `test_relay_follows_default` of the Python version: the original sound from the cable to
//! the speakers, as a device-free core and as a pipe on `FakeAudio`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mt_platform::fake::FakeAudio;
use mt_platform::{Devices, Followed, Level, PlatformError, RaiseOwn, Relay, RelayCore};

fn frames(left: i16, right: i16, n: usize) -> Vec<i16> {
    (0..n).flat_map(|_| [left, right]).collect()
}

fn near(a: i16, b: i16, tolerance: i16) -> bool {
    (i32::from(a) - i32::from(b)).abs() < i32::from(tolerance)
}

#[test]
fn core_keeps_stereo_and_ramps_the_level() {
    let mut r = RelayCore::new(48000, 2, 48000, 2, 1.0).unwrap();
    for _ in 0..20 {
        r.heard(&frames(8000, -4000, 480)).unwrap();
    }
    let out = r.play(480, 1.0);
    assert_eq!(out.len(), 960);
    assert!(
        near(out[0], 8000, 2) && near(out[1], -4000, 2),
        "stereo kept, full level: {:?}",
        &out[..2]
    );
    let out = r.play(480, 0.25);
    let left: Vec<i16> = out.iter().step_by(2).copied().collect();
    assert!(left[0] > 7000, "ramped down, no jump: {}", left[0]);
    assert!(left.windows(2).all(|w| w[1] <= w[0]), "never rising");
    let mut out = Vec::new();
    for _ in 0..6 {
        out = r.play(480, 0.25);
    }
    assert!(
        near(out[958], 2000, 2) && near(out[959], -1000, 2),
        "{:?}",
        &out[958..]
    );
    assert!(
        r.buffered() <= (RelayCore::MAX_LAG_S * 48000.0) as usize,
        "a slow output does not drift behind"
    );

    let mut mono = RelayCore::new(48000, 1, 48000, 2, 1.0).unwrap();
    mono.heard(&[8000; 480]).unwrap();
    let out = mono.play(480, 1.0);
    assert!(
        out.chunks(2).all(|f| near(f[0], 8000, 2) && f[0] == f[1]),
        "mono on every channel"
    );

    let mut to_mono = RelayCore::new(48000, 2, 48000, 1, 1.0).unwrap();
    to_mono.heard(&frames(8000, -4000, 480)).unwrap();
    let out = to_mono.play(480, 1.0);
    assert_eq!(out.len(), 480);
    assert!(
        out.iter().all(|&s| near(s, 2000, 2)),
        "stereo to mono is the mean: {}",
        out[0]
    );

    let mut to_four = RelayCore::new(48000, 2, 48000, 4, 1.0).unwrap();
    to_four.heard(&frames(8000, -4000, 480)).unwrap();
    let out = to_four.play(480, 1.0);
    assert_eq!(out.len(), 480 * 4);
    assert!(
        out.chunks(4)
            .all(|f| near(f[0], 8000, 2) && near(f[1], -4000, 2) && f[2] == 0 && f[3] == 0),
        "stereo into the first two channels"
    );

    let mut four_in = RelayCore::new(48000, 4, 48000, 2, 1.0).unwrap();
    four_in
        .heard(
            &(0..480)
                .flat_map(|_| [8000, -4000, 123, 456])
                .collect::<Vec<i16>>(),
        )
        .unwrap();
    let out = four_in.play(480, 1.0);
    assert!(
        out.chunks(2)
            .all(|f| near(f[0], 8000, 2) && near(f[1], -4000, 2)),
        "the first two channels kept"
    );

    let level_after = |level: f64| {
        let mut r = RelayCore::new(48000, 1, 48000, 1, 1.0).unwrap();
        for _ in 0..12 {
            r.heard(&[8000; 480]).unwrap();
        }
        let mut out = Vec::new();
        for _ in 0..8 {
            out = r.play(480, level);
        }
        out[479]
    };
    assert!(near(level_after(1.5), 8000, 2), "above 1 plays as 1");
    assert_eq!(level_after(-0.5), 0, "below 0 plays as 0");
    assert_eq!(level_after(f64::NAN), 0, "NaN plays as 0");

    let mut resampled = RelayCore::new(44100, 2, 48000, 2, 1.0).unwrap();
    for _ in 0..10 {
        resampled.heard(&frames(8000, -4000, 441)).unwrap();
    }
    // the newest audio, past the resampler's start
    let mut out = resampled.play(480, 1.0);
    while resampled.buffered() >= 480 {
        out = resampled.play(480, 1.0);
    }
    let last = &out[958..];
    assert!(
        near(last[0], 8000, 40) && near(last[1], -4000, 40),
        "each channel resampled: {last:?}"
    );
}

const CABLE: &str = "Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)";
const CABLE_IN: &str = "Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)";

fn fake() -> FakeAudio {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    let fake = FakeAudio::new(Devices {
        mic: names(&["Mic Array (Test Audio)", CABLE]),
        loopback: Vec::new(),
        out: names(&[
            "Speakers (BOYA)",
            "Headphones (MDR)",
            "Broken (X)",
            CABLE_IN,
        ]),
    });
    fake.set_input_format(48000, 2);
    fake.set_output_format(48000, 2);
    fake
}

fn raise_own(calls: Arc<AtomicUsize>) -> RaiseOwn {
    Arc::new(move || {
        calls.fetch_add(1, Ordering::SeqCst);
        Some(0.3)
    })
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting: {what}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn refused(r: mt_platform::Result<Relay>) -> PlatformError {
    match r {
        Err(e) => e,
        Ok(_) => panic!("expected an error"),
    }
}

#[test]
fn relay_runs_on_fake_devices() {
    let fake = fake();
    let full: Level = Arc::new(|| 1.0);
    let calls = Arc::new(AtomicUsize::new(0));
    let e = refused(Relay::open(
        Arc::new(fake.clone()),
        "Hi-Fi Cable Output",
        Some("Hi-Fi Cable Input"),
        full.clone(),
        raise_own(calls.clone()),
    ));
    let message = format!(
        "Âm thanh gốc không thể phát lại vào chính cáp {CABLE_IN}: chọn loa hoặc tai nghe thật ở mục \
         “Phát giọng dịch vào” (tab Thiết bị)."
    );
    assert_eq!(e, PlatformError::Failed(message.clone()));
    fake.set_default_output(CABLE_IN);
    let e = refused(Relay::open(
        Arc::new(fake.clone()),
        "Hi-Fi Cable Output",
        None,
        full,
        raise_own(calls.clone()),
    ));
    assert_eq!(
        e,
        PlatformError::Failed(message),
        "the cable as the default device is refused too"
    );
    assert!(fake.outputs().is_empty(), "nothing opened");
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    fake.set_default_output("Speakers (BOYA)");
    for _ in 0..20 {
        fake.feed_input(CABLE, frames(8000, -4000, 480));
    }
    let level = Arc::new(Mutex::new(0.5));
    let read = level.clone();
    let relay = Relay::open(
        Arc::new(fake.clone()),
        "Hi-Fi Cable Output",
        Some("speakers"),
        Arc::new(move || *read.lock().unwrap()),
        raise_own(calls.clone()),
    )
    .unwrap();
    assert_eq!(
        relay.names(),
        (CABLE.to_string(), "Speakers (BOYA)".to_string())
    );
    assert_eq!(relay.raised(), Some(0.3));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    until("the cable plays on the speakers at the level", || {
        fake.played("Speakers (BOYA)")
            .chunks(2)
            .any(|f| near(f[0], 4000, 2) && near(f[1], -2000, 2))
    });
    relay.close();
    let n = fake.played("Speakers (BOYA)").len();
    thread::sleep(Duration::from_millis(50));
    assert_eq!(
        fake.played("Speakers (BOYA)").len(),
        n,
        "closed: nothing more is written"
    );
    *level.lock().unwrap() = 1.0;
}

#[test]
fn relay_follows_the_default_output() {
    let fake = fake();
    fake.refuse("Broken (X)");
    fake.set_default_output("Speakers (BOYA)");
    let calls = Arc::new(AtomicUsize::new(0));
    let relay = Relay::open(
        Arc::new(fake.clone()),
        "Hi-Fi Cable Output",
        None,
        Arc::new(|| 1.0),
        raise_own(calls.clone()),
    )
    .unwrap();
    assert_eq!(relay.names().1, "Speakers (BOYA)");
    assert_eq!(fake.outputs(), ["Speakers (BOYA)"]);
    assert_eq!(relay.follow_default(), Ok(None), "unchanged");

    fake.set_default_output("Headphones (MDR)");
    assert_eq!(
        relay.follow_default(),
        Ok(Some(Followed::Moved("Headphones (MDR)".into())))
    );
    assert_eq!(relay.names().1, "Headphones (MDR)");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "Windows keeps our level per device: the new one's is put back too"
    );
    assert_eq!(relay.raised(), Some(0.3));
    assert_eq!(relay.follow_default(), Ok(None));
    assert_eq!(fake.outputs(), ["Speakers (BOYA)", "Headphones (MDR)"]);

    fake.set_default_output(CABLE_IN);
    assert_eq!(
        relay.follow_default(),
        Ok(None),
        "the cable: the sound would go round in it"
    );

    fake.set_default_output("AirPods (new)");
    assert_eq!(
        relay.follow_default(),
        Ok(Some(Followed::Unknown("AirPods (new)".into())))
    );
    assert_eq!(relay.follow_default(), Ok(None), "said once");

    fake.set_default_output("Broken (X)");
    assert!(relay.follow_default().is_err());
    assert_eq!(
        fake.outputs(),
        ["Speakers (BOYA)", "Headphones (MDR)", "Headphones (MDR)"],
        "back where it played"
    );
    assert_eq!(relay.names().1, "Headphones (MDR)");
    assert_eq!(relay.follow_default(), Ok(None), "not tried again");
    assert_eq!(fake.outputs().len(), 3);

    fake.set_default_output("Speakers (BOYA)");
    relay.close();
    assert_eq!(
        relay.follow_default(),
        Ok(None),
        "closed: its output is not opened again"
    );
    assert_eq!(fake.outputs().len(), 3);

    let named = Relay::open(
        Arc::new(fake.clone()),
        "Hi-Fi Cable Output",
        Some("Headphones"),
        Arc::new(|| 1.0),
        raise_own(calls),
    )
    .unwrap();
    fake.set_default_output("Speakers (BOYA)");
    assert_eq!(
        named.follow_default(),
        Ok(None),
        "a device chosen by name: never moved"
    );
    assert_eq!(named.names().1, "Headphones (MDR)");
    named.close();
}
