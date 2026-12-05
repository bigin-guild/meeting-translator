//! `Wasapi`'s per-process capture on this machine. A test whose Windows lacks process loopback (or VB-Cable) says
//! so on stderr and checks nothing. The only sound played is a tone into CABLE Input, which nobody hears.
#![cfg(windows)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use mt_platform::process::MEETING_APPS;
use mt_platform::{AudioCapture, AudioOutput, CaptureKind, CaptureSource, PlatformError, Wasapi};

const RATE: u32 = 16000;
const CHILD: &str = "MT_TONE_CHILD";

// Written to the process's stderr, not through `eprintln!`, so the test harness shows it even for a passing test.
fn skip(test: &str, why: &str) {
    let _ = writeln!(std::io::stderr(), "SKIP {test}: {why}");
}

fn has_process_loopback() -> bool {
    Wasapi.supports(CaptureKind::System)
}

fn has_cable() -> bool {
    Wasapi
        .devices()
        .is_ok_and(|d| d.out.iter().any(|n| n.contains("CABLE Input")))
}

fn read_for(source: &CaptureSource, seconds: f64) -> (Vec<i16>, f64) {
    let mut cap = Wasapi.capture(source, RATE).expect("capture opens");
    let (mut pcm, start) = (Vec::new(), Instant::now());
    while start.elapsed().as_secs_f64() < seconds {
        let piece = cap.read().expect("capture reads");
        assert_eq!(piece.len() % 2, 0, "PCM16 pieces");
        pcm.extend(
            piece
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| i16::from_le_bytes(b)),
        );
    }
    (pcm, start.elapsed().as_secs_f64())
}

/// Run only as the child of `process_capture`: plays 2.5 s of a 440 Hz tone into CABLE Input.
#[test]
fn tone_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let mut out = Wasapi.output(Some("CABLE Input")).expect("CABLE Input");
    let (rate, channels) = (out.rate() as usize, usize::from(out.channels()));
    let tone: Vec<i16> = (0..rate * 5 / 2)
        .flat_map(|i| {
            let s = (6000.0 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin())
                as i16;
            std::iter::repeat_n(s, channels)
        })
        .collect();
    println!("PLAYING");
    std::io::stdout().flush().unwrap();
    out.write(&tone).expect("write");
}

#[test]
fn process_capture_init_failure_releases_interfaces() {
    if !has_process_loopback() {
        return skip(
            "process_capture_init_failure_releases_interfaces",
            "process loopback not supported",
        );
    }
    // rate 0 is refused by IAudioClient.Initialize, after the activation made the client
    for _ in 0..20 {
        assert_eq!(
            Wasapi.capture(&CaptureSource::System, 0).err(),
            Some(PlatformError::Failed(
                "Không mở được thu âm theo ứng dụng: IAudioClient.Initialize failed: HRESULT 0x80070057"
                    .into()
            ))
        );
    }
    let mut cap = Wasapi
        .capture(&CaptureSource::System, RATE)
        .expect("a capture opens after failed ones");
    assert!(!cap.read().unwrap().is_empty());
}

#[test]
fn system_capture_keeps_up() {
    if !has_process_loopback() {
        return skip("system_capture_keeps_up", "process loopback not supported");
    }
    let (pcm, took) = read_for(&CaptureSource::System, 1.5);
    let ratio = pcm.len() as f64 / f64::from(RATE) / took;
    assert!(
        (0.8..1.3).contains(&ratio),
        "{} samples in {took:.2} s",
        pcm.len()
    );
}

#[test]
fn running_apps_and_missing_app() {
    assert_eq!(
        Wasapi.supports(CaptureKind::System),
        Wasapi.supports(CaptureKind::App)
    );
    let apps = Wasapi.running_apps().expect("running apps");
    let mut sorted = apps.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(apps, sorted);
    for app in &apps {
        assert!(MEETING_APPS.iter().any(|(exe, _)| exe == app), "{app}");
    }
    let missing = Wasapi.capture(&CaptureSource::App("no-such-app-orrin.exe".into()), RATE);
    if has_process_loopback() {
        assert_eq!(
            missing.err(),
            Some(PlatformError::Failed(
                "Không thấy 'no-such-app-orrin.exe' đang chạy. Mở ứng dụng họp trước rồi bấm Bắt đầu."
                    .into()
            ))
        );
    } else {
        assert_eq!(
            missing.err(),
            Some(PlatformError::Unsupported("AudioCapture"))
        );
    }
}

#[test]
fn process_capture() {
    if !has_process_loopback() {
        return skip("process_capture", "process loopback not supported");
    }
    if !has_cable() {
        return skip("process_capture", "VB-Cable not installed");
    }
    let me = std::env::current_exe().unwrap();
    let exe = me.file_name().unwrap().to_string_lossy().into_owned();
    // only what our tree plays (the child is in it), then everything but this process
    for source in [CaptureSource::App(exe), CaptureSource::System] {
        let mut child = Command::new(&me)
            .args(["tone_child", "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .stdout(Stdio::piped())
            .spawn()
            .expect("tone child");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(
            lines.any(|l| l.is_ok_and(|l| l.contains("PLAYING"))),
            "the child plays"
        );
        let (pcm, _) = read_for(&source, 1.2);
        let _ = child.wait();
        let rms =
            (pcm.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
        // the tone is ~1000 RMS (less if something ducks other apps' volume); not hearing it is ~0
        assert!(
            pcm.len() > 16000 && rms > 100.0,
            "{source:?}: {} samples, rms {rms:.0}",
            pcm.len()
        );
    }
}

#[test]
fn capture_waits_no_longer_than_it_reads() {
    // a capture dropped right after opening must not hang the caller
    if !has_process_loopback() {
        return skip(
            "capture_waits_no_longer_than_it_reads",
            "process loopback not supported",
        );
    }
    let start = Instant::now();
    drop(Wasapi.capture(&CaptureSource::System, RATE).expect("opens"));
    assert!(start.elapsed() < Duration::from_secs(3));
}
