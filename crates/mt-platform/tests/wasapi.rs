//! `Wasapi` on this machine's real devices. A test whose device is missing says so on stderr and checks nothing.
//! Tests only open devices: they play silence and never change the default device, a volume or a route.
#![cfg(windows)]

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mt_platform::{
    AudioCapture, AudioOutput, CaptureSource, DeviceKind, PlatformError, VirtualMic, Wasapi,
};

mod common;

const RPC_E_CHANGED_MODE: u32 = 0x8001_0106;

// Written to the process's stderr, not through `eprintln!`, so the test harness shows it even for a passing test.
fn skip(test: &str, why: &str) {
    let _ = writeln!(std::io::stderr(), "SKIP {test}: {why}");
}

// A machine whose audio service cannot list devices has none to test.
fn has_output() -> bool {
    Wasapi.devices().is_ok_and(|d| !d.out.is_empty())
}

fn has_mic() -> bool {
    Wasapi.devices().is_ok_and(|d| !d.mic.is_empty())
}

/// Silence on the default output until `stop`, so the loopback has something to record; returns once it plays.
fn play_silence(stop: Arc<AtomicBool>) -> thread::JoinHandle<()> {
    let (playing, started) = std::sync::mpsc::channel();
    let player = thread::spawn(move || {
        let mut out = Wasapi.output(None).expect("default output");
        let frames = vec![0i16; out.rate() as usize / 50 * usize::from(out.channels())];
        out.write(&frames).expect("write");
        playing.send(()).unwrap();
        while !stop.load(Ordering::Relaxed) {
            out.write(&frames).expect("write");
        }
    });
    started.recv().expect("the player started");
    player
}

#[test]
fn devices_and_default_output() {
    if !has_output() {
        return skip("devices_and_default_output", "no output device");
    }
    let d = Wasapi.devices().unwrap();
    let default = Wasapi.default_output().unwrap();
    assert_eq!(d.out[0], default, "the default output is listed first");
    assert_eq!(d.loopback.len(), d.out.len(), "one loopback per output");
    for out in &d.out {
        assert!(
            d.loopback.contains(&format!("{out} [Loopback]")),
            "{out} has a loopback twin"
        );
    }
    assert_eq!(Wasapi.device_name(DeviceKind::Out, None).unwrap(), default);
    assert_eq!(
        Wasapi
            .device_name(DeviceKind::Out, Some("speakers"))
            .unwrap(),
        default
    );
    assert_eq!(
        Wasapi.device_name(DeviceKind::Loopback, None).unwrap(),
        format!("{default} [Loopback]")
    );
    assert_eq!(
        Wasapi
            .device_name(DeviceKind::Out, Some(&d.out[d.out.len() - 1]))
            .unwrap(),
        d.out[d.out.len() - 1]
    );
    assert_eq!(
        Wasapi.device_name(DeviceKind::Out, Some("No such device (Orrin)")),
        Err(PlatformError::Failed(
            "No 'out' device matching 'No such device (Orrin)'. Run: python main.py devices".into()
        ))
    );
    assert_eq!(
        Wasapi.supports(mt_platform::CaptureKind::App),
        Wasapi.supports(mt_platform::CaptureKind::System)
    );
    assert!(Wasapi.supports(mt_platform::CaptureKind::Loopback));
}

#[test]
fn output_plays_frames_on_a_device() {
    if !has_output() {
        return skip("output_plays_frames_on_a_device", "no output device");
    }
    let default = Wasapi.default_output().unwrap();
    for spec in [None, Some("speakers"), Some(default.as_str())] {
        let mut out = Wasapi.output(spec).unwrap();
        assert_eq!(out.name(), default);
        assert!(out.rate() >= 8000, "rate {}", out.rate());
        assert!(out.channels() >= 1, "channels {}", out.channels());
        let ch = usize::from(out.channels());
        let block = vec![0i16; out.rate() as usize / 10 * ch];
        let start = Instant::now();
        for _ in 0..5 {
            out.write(&block).unwrap();
        }
        // 0.5 s queued on a device that buffers about 0.1 s: writing waited for the device
        assert!(
            start.elapsed() >= Duration::from_millis(200),
            "{:?}",
            start.elapsed()
        );
        let closing = Instant::now();
        drop(out);
        assert!(
            closing.elapsed() < Duration::from_secs(3),
            "close took {:?}",
            closing.elapsed()
        );
    }
    assert!(matches!(
        Wasapi.output(Some("No such device (Orrin)")),
        Err(PlatformError::Failed(_))
    ));
}

#[test]
fn loopback_capture_hears_what_plays() {
    if !has_output() {
        return skip("loopback_capture_hears_what_plays", "no output device");
    }
    let stop = Arc::new(AtomicBool::new(false));
    let player = play_silence(stop.clone());
    for rate in [16000u32, 24000] {
        let mut cap = Wasapi
            .capture(&CaptureSource::Loopback(None), rate)
            .unwrap();
        let fill = rate as usize * 2 / 4;
        let (mut heard, mut total) = (0, 0);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) {
            let chunk = cap.read().unwrap();
            assert_eq!(chunk.len() % 2, 0);
            total += chunk.len();
            if chunk.len() != fill {
                heard += 1;
            }
        }
        assert!(heard >= 5, "{heard} pieces from the device at {rate} Hz");
        let seconds = total as f64 / 2.0 / f64::from(rate);
        assert!(
            (1.0..2.5).contains(&seconds),
            "{seconds} s in 1.5 s at {rate} Hz"
        );
    }
    stop.store(true, Ordering::Relaxed);
    player.join().unwrap();
}

#[test]
fn mic_capture_reads_pcm16_mono() {
    if !has_mic() {
        return skip("mic_capture_reads_pcm16_mono", "no microphone");
    }
    let mut cap = match Wasapi.capture(&CaptureSource::Mic(None), 16000) {
        Ok(cap) => cap,
        Err(e) if common::mic_refused(&e) => {
            return skip(
                "mic_capture_reads_pcm16_mono",
                "Windows keeps desktop apps from the microphone",
            );
        }
        Err(e) => panic!("the microphone opens: {e:?}"),
    };
    let start = Instant::now();
    let mut total = 0;
    while start.elapsed() < Duration::from_millis(1000) {
        let chunk = cap.read().unwrap();
        assert_eq!(chunk.len() % 2, 0);
        total += chunk.len();
    }
    let seconds = total as f64 / 32000.0;
    assert!((0.7..2.0).contains(&seconds), "{seconds} s in 1 s");
}

#[test]
fn devices_and_streams_from_many_threads() {
    if !has_output() {
        return skip("devices_and_streams_from_many_threads", "no output device");
    }
    let workers: Vec<_> = (0..6)
        .map(|_| {
            thread::spawn(|| -> Result<(), PlatformError> {
                for _ in 0..5 {
                    Wasapi.devices()?;
                    drop(Wasapi.output(None)?);
                    drop(Wasapi.capture(&CaptureSource::Loopback(None), 16000)?);
                }
                Ok(())
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap().unwrap();
    }
    // the caller's thread keeps its COM apartment free: a UI thread can still join a single-threaded one
    let hr = thread::spawn(|| {
        Wasapi.devices().unwrap();
        Wasapi.default_output().unwrap();
        wasapi::initialize_sta().0 as u32
    })
    .join()
    .unwrap();
    assert_ne!(
        hr, RPC_E_CHANGED_MODE,
        "a call left this thread in another apartment"
    );
}

#[test]
fn cable_names_on_windows() {
    assert!(Wasapi.is_virtual("CABLE Input (VB-Audio Virtual Cable)"));
    assert!(!Wasapi.is_virtual("Speakers (Nimbus USB Audio)"));
    assert_eq!(
        Wasapi
            .cable_key("CABLE-A Output (VB-Audio Cable A)")
            .unwrap(),
        Wasapi
            .cable_key("CABLE-A Input (VB-Audio Cable A)")
            .unwrap()
    );
    assert_eq!(
        Wasapi
            .cable_input("CABLE Output (VB-Audio Virtual Cable)")
            .unwrap(),
        "CABLE Input (VB-Audio Virtual Cable)"
    );
    let Ok(d) = Wasapi.devices() else {
        return skip("cable_names_on_windows", "devices cannot be listed");
    };
    match d
        .out
        .iter()
        .find(|n| Wasapi.is_virtual(n) && n.contains("Input"))
    {
        Some(play_end) => {
            let mic = Wasapi.cable_mic(play_end).unwrap();
            assert_ne!(&mic, play_end);
            assert_eq!(
                Wasapi.cable_key(&mic).unwrap(),
                Wasapi.cable_key(play_end).unwrap()
            );
        }
        None => skip("cable_names_on_windows", "no virtual cable installed"),
    }
    assert_eq!(
        Wasapi.cable_mic("No such cable Input (Orrin)"),
        Err(PlatformError::Failed(
            "không thấy đầu thu (micro) của cáp “No such cable Input (Orrin)”".into()
        ))
    );
}
