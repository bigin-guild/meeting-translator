//! `test_passthrough` of the Python version: your own voice from the mic to the cable through the `OwnVoice` chain,
//! as a device-free core and as a pipe on `FakeAudio`.

use std::f64::consts::PI;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mt_dsp::{AutoLevel, Gate, Monotonic, OwnVoice};
use mt_platform::fake::FakeAudio;
use mt_platform::{Devices, NotSupported, Passthrough, PassthroughCore, PlatformError};

fn tone(amplitude: f64, hz: f64, rate: u32, n: usize) -> Vec<i16> {
    (0..n)
        .map(|i| (amplitude * (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() * 32767.0) as i16)
        .collect()
}

fn peak(pcm: &[i16]) -> i32 {
    pcm.iter().map(|&s| i32::from(s).abs()).max().unwrap_or(0)
}

#[test]
fn core_plays_the_mic_resampled_on_every_channel() {
    let own = OwnVoice::default();
    let mut core = PassthroughCore::new(44100, 2, 48000, 2, 1.0).unwrap();
    let mono = tone(0.3, 300.0, 44100, 4410);
    let stereo: Vec<i16> = mono.iter().flat_map(|&s| [s, s]).collect();
    for _ in 0..10 {
        core.heard(&stereo, &own).unwrap();
    }
    assert!(
        core.buffered() <= (PassthroughCore::MAX_LAG_S * 48000.0) as usize,
        "a backlog is dropped, not played late"
    );
    let out = core.play(480, false, 0.0, &own);
    assert_eq!(out.len(), 480 * 2);
    assert!(
        out.chunks(2).all(|f| f[0] == f[1]),
        "the same sample on both channels"
    );
    assert!(peak(&out) > 5000, "peak {}", peak(&out));

    let mut empty = PassthroughCore::new(48000, 1, 48000, 2, 1.0).unwrap();
    let out = empty.play(480, false, 0.0, &own);
    assert_eq!(out.len(), 960);
    assert!(out.iter().all(|&s| s == 0), "an empty buffer plays silence");
}

#[test]
fn core_gate_follows_closed_on_the_clock_given() {
    let own = OwnVoice {
        volume: 1.0,
        auto_level: false,
        reduce_room: false,
    };
    let mut core = PassthroughCore::new(48000, 1, 48000, 1, 1.0).unwrap();
    let block = vec![16384i16; 480];
    let full = (16384.0f64 / 32768.0 * 32767.0) as i16;
    let mut step = |closed: bool, now: f64| {
        core.heard(&block, &own).unwrap();
        core.play(480, closed, now, &own)
    };
    assert!(
        step(false, 10.0).iter().all(|&s| s == full),
        "key up: untouched"
    );
    let y = step(true, 10.01);
    assert!(y[0] < full && y[479] < y[0], "fades out instead of cutting");
    let mut y = Vec::new();
    for k in 0..3 {
        y = step(true, 10.02 + 0.01 * f64::from(k));
    }
    assert!(
        y.iter().all(|&s| s == 0),
        "key held: nothing of your voice gets through"
    );
    let last_closed = 10.04;
    assert!(
        step(false, last_closed + Gate::HOLD_S - 0.01)
            .iter()
            .all(|&s| s == 0),
        "still closed during the tail after release"
    );
    let y = step(false, last_closed + Gate::HOLD_S + 0.01);
    assert!(y[479] > 0 && y[0] < y[479], "fades back in");
    let mut y = Vec::new();
    for k in 0..3 {
        y = step(
            false,
            last_closed + Gate::HOLD_S + 0.02 + 0.01 * f64::from(k),
        );
    }
    assert!(y.iter().all(|&s| s == full), "untouched again");
}

#[test]
fn own_voice_settings_apply_at_every_block() {
    let quiet = tone(0.01, 300.0, 48000, 480);
    let level = |core: &mut PassthroughCore, own: &OwnVoice, n: usize| {
        for _ in 0..n {
            core.heard(&quiet, own).unwrap();
        }
        let out = core.play(480, false, 0.0, own);
        // play what is left so the next measure starts from an empty buffer, as Python's `pt.buf = zeros`
        while core.buffered() > 0 {
            core.play(480, false, 0.0, own);
        }
        peak(&out)
    };
    let mut own = OwnVoice::default();
    let mut core = PassthroughCore::new(48000, 1, 48000, 2, 1.0).unwrap();
    let auto = level(&mut core, &own, 400);
    own.auto_level = false;
    let plain = level(&mut core, &own, 400);
    assert!(
        auto > plain * 3,
        "auto {auto} plain {plain}: a quiet mic is raised only while auto level is on"
    );
    own.volume = 2.0;
    assert!((level(&mut core, &own, 400) - 2 * plain).abs() <= 2);
    own.volume = 0.0;
    assert_eq!(level(&mut core, &own, 400), 0);

    let own = OwnVoice {
        volume: 2.0,
        auto_level: true,
        reduce_room: true,
    };
    let mut core = PassthroughCore::new(48000, 1, 48000, 2, 1.0).unwrap();
    core.heard(&tone(0.8, 300.0, 48000, 480), &own).unwrap();
    let out = core.play(480, false, 0.0, &own);
    assert!(
        f64::from(peak(&out)) <= AutoLevel::LIMIT * 32767.0 + 1.0,
        "200% does not clip: {}",
        peak(&out)
    );

    let room_after_voice = |reduce_room: bool| {
        let own = OwnVoice {
            volume: 1.0,
            auto_level: false,
            reduce_room,
        };
        let mut core = PassthroughCore::new(48000, 1, 48000, 1, 1.0).unwrap();
        let voice = tone(0.5, 300.0, 48000, 480);
        let room = tone(0.005, 300.0, 48000, 480);
        for _ in 0..100 {
            core.heard(&voice, &own).unwrap();
        }
        for _ in 0..100 {
            core.heard(&room, &own).unwrap();
        }
        peak(&core.play(480, false, 0.0, &own))
    };
    let (on, off) = (room_after_voice(true), room_after_voice(false));
    let plain_room = (0.005f64 * 32767.0 / 32768.0 * 32767.0) as i32;
    assert!(
        (off - plain_room).abs() <= 2,
        "reduce room off: the room passes as it is ({off})"
    );
    assert!(
        on * 4 < off,
        "reduce room on: the room is turned down ({on} vs {off})"
    );
}

fn devices() -> Devices {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    Devices {
        mic: names(&["Mic Array (Test Audio)"]),
        loopback: Vec::new(),
        out: names(&["Speakers (Test Audio)", "CABLE Input (Test Cable)"]),
    }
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

#[test]
fn passthrough_runs_on_fake_devices() {
    let fake = FakeAudio::new(devices());
    fake.set_input_format(48000, 1);
    fake.set_output_format(48000, 2);
    for _ in 0..20 {
        fake.feed_input("Mic Array (Test Audio)", tone(0.3, 300.0, 48000, 480));
    }
    let clock: Monotonic = Arc::new(|| 0.0);
    let own = Arc::new(Mutex::new(OwnVoice::default()));
    let pt = Passthrough::open(
        &fake,
        None,
        Some("CABLE Input"),
        Arc::new(|| false),
        1.0,
        own.clone(),
        clock.clone(),
    )
    .unwrap();
    assert_eq!(
        pt.names(),
        ("Mic Array (Test Audio)", "CABLE Input (Test Cable)")
    );
    let cable = "CABLE Input (Test Cable)";
    until("the voice reaches the cable", || {
        peak(&fake.played(cable)) > 5000
    });
    let played = fake.played(cable);
    assert!(
        played.chunks(2).all(|f| f[0] == f[1]),
        "the same sample on every channel"
    );
    let n = played.len();
    until("silence keeps playing after the mic stops", || {
        let p = fake.played(cable);
        p.len() > n + 9600 && p[p.len() - 960..].iter().all(|&s| s == 0)
    });
    pt.close();
    let n = fake.played(cable).len();
    thread::sleep(Duration::from_millis(50));
    assert_eq!(
        fake.played(cable).len(),
        n,
        "closed: nothing more is written"
    );

    let own2 = Arc::new(Mutex::new(OwnVoice::default()));
    let pt = Passthrough::open(
        &fake,
        None,
        Some("speakers"),
        Arc::new(|| false),
        1.0,
        own2,
        clock.clone(),
    )
    .unwrap();
    assert_eq!(pt.names().1, "Speakers (Test Audio)");
    pt.close();
    let pt = Passthrough::open(
        &fake,
        None,
        None,
        Arc::new(|| false),
        1.0,
        own.clone(),
        clock.clone(),
    )
    .unwrap();
    assert_eq!(pt.names().1, "Speakers (Test Audio)");
    drop(pt);

    let refused = |r: mt_platform::Result<Passthrough>| match r {
        Err(e) => e,
        Ok(_) => panic!("expected an error"),
    };
    let e = refused(Passthrough::open(
        &fake,
        Some("No such mic"),
        None,
        Arc::new(|| false),
        1.0,
        own.clone(),
        clock.clone(),
    ));
    assert!(matches!(e, PlatformError::Failed(_)), "{e:?}");
    let e = refused(Passthrough::open(
        &fake,
        None,
        Some("No such output"),
        Arc::new(|| false),
        1.0,
        own.clone(),
        clock.clone(),
    ));
    assert!(matches!(e, PlatformError::Failed(_)), "{e:?}");
    let e = refused(Passthrough::open(
        &NotSupported,
        None,
        None,
        Arc::new(|| false),
        1.0,
        own,
        clock,
    ));
    assert!(e.is_unsupported(), "{e:?}");
}
