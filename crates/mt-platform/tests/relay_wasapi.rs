//! `Passthrough` and `Relay` on this machine's devices with VB-Cable. Silent: the passthrough runs closed at gain 0,
//! so no mic sound reaches the cable, and the relay at level 0, so nothing in the cable is heard. A machine without
//! the cable, with the cable as its default device, or without a mic for the passthrough half says SKIP.
#![cfg(windows)]

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mt_dsp::{Monotonic, OwnVoice};
use mt_platform::{AudioCapture, AudioOutput, DeviceKind, Passthrough, Relay, Wasapi};

mod common;

// Written to the process's stderr, not through `eprintln!`, so the test harness shows it even for a passing test.
fn skip(test: &str, why: &str) {
    let _ = writeln!(std::io::stderr(), "SKIP {test}: {why}");
}

#[test]
fn pipes_open_and_close_on_the_cable() {
    const TEST: &str = "pipes_open_and_close_on_the_cable";
    let Ok(devices) = Wasapi.devices() else {
        return skip(TEST, "devices cannot be listed");
    };
    if !devices.out.iter().any(|n| n.contains("CABLE Input"))
        || !devices.mic.iter().any(|n| n.contains("CABLE Output"))
    {
        return skip(TEST, "VB-Cable is not installed");
    }
    if Wasapi.default_output().is_ok_and(|d| d.contains("CABLE")) {
        return skip(
            TEST,
            "the default output is the cable, which the relay refuses",
        );
    }

    let start = Instant::now();
    let relay = Relay::open(
        Arc::new(Wasapi),
        "CABLE Output",
        None,
        Arc::new(|| 0.0),
        Arc::new(|| None),
    )
    .expect("relay opens from the cable to the default output");
    assert!(relay.names().0.contains("CABLE Output"));
    assert!(
        !relay.names().1.contains("CABLE"),
        "never into the cable: {}",
        relay.names().1
    );
    thread::sleep(Duration::from_millis(300));
    relay.close();

    match Wasapi.device_name(DeviceKind::Mic, None) {
        Err(_) => return skip(TEST, "no microphone for the passthrough half"),
        Ok(mic) if mic.contains("CABLE") => {
            return skip(TEST, "the default mic is the cable itself");
        }
        Ok(_) => {}
    }
    let clock_start = Instant::now();
    let clock: Monotonic = Arc::new(move || clock_start.elapsed().as_secs_f64());
    let pt = match Passthrough::open(
        &Wasapi,
        None,
        Some("CABLE Input"),
        Arc::new(|| true),
        0.0,
        Arc::new(Mutex::new(OwnVoice::default())),
        clock,
    ) {
        Ok(pt) => pt,
        Err(e) if common::mic_refused(&e) => {
            return skip(TEST, "Windows keeps desktop apps from the microphone");
        }
        Err(e) => panic!("passthrough opens from the mic into the cable: {e:?}"),
    };
    assert!(pt.names().1.contains("CABLE Input"));
    thread::sleep(Duration::from_millis(300));
    pt.close();
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "opening and closing do not hang"
    );
}
