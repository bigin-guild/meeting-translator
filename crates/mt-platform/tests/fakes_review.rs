use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mt_platform::fake::{FakeAudio, FakeHotkeys, FakeRouter, FakeVirtualMic, FakeVolume};
use mt_platform::{
    AppRouter, AppVolume, AudioCapture, AudioOutput, Callback, CaptureSource, DeviceKind, Devices,
    HotkeyRegistration, Hotkeys, PlatformError, VirtualMic,
};

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// A fake that re-locks its own state on the same thread hangs: run the step on a thread and give up after a while.
fn finishes(step: impl FnOnce() + Send + 'static) -> bool {
    let (done, wait) = mpsc::channel();
    thread::spawn(move || {
        step();
        let _ = done.send(());
    });
    wait.recv_timeout(Duration::from_secs(5)).is_ok()
}

#[test]
fn refused_device_still_resolves_by_name() {
    let a = FakeAudio::new(Devices {
        mic: names(&["Mic Array (Test Audio)"]),
        loopback: vec![],
        out: names(&["Speakers (Test Audio)"]),
    });
    a.refuse("Mic Array (Test Audio)");
    a.refuse("Speakers (Test Audio)");
    assert_eq!(
        a.device_name(DeviceKind::Mic, None).unwrap(),
        "Mic Array (Test Audio)"
    );
    assert_eq!(
        a.device_name(DeviceKind::Out, None).unwrap(),
        "Speakers (Test Audio)"
    );
    assert!(matches!(
        a.capture(&CaptureSource::Mic(None), 16000),
        Err(PlatformError::Failed(_))
    ));
    assert!(matches!(a.output(None), Err(PlatformError::Failed(_))));
}

#[test]
fn a_name_starting_with_the_spec_wins_over_one_containing_it() {
    let outs = ["Hi-Fi Cable Input (Test Hi-Fi)", "CABLE Input (Test Cable)"];
    let a = FakeAudio::new(Devices {
        mic: names(&[
            "Hi-Fi Cable Output (Test Hi-Fi)",
            "CABLE Output (Test Cable)",
        ]),
        loopback: vec![],
        out: names(&outs),
    });
    assert_eq!(
        a.device_name(DeviceKind::Out, Some("cable input")).unwrap(),
        "CABLE Input (Test Cable)"
    );
    assert_eq!(
        a.output(Some("CABLE Input")).unwrap().name(),
        "CABLE Input (Test Cable)"
    );
    assert_eq!(
        a.device_name(DeviceKind::Mic, Some("CABLE Output"))
            .unwrap(),
        "CABLE Output (Test Cable)"
    );

    let r = FakeRouter::new(&outs, "meetingtranslator.exe", None);
    r.run_app("zoom.exe", "", true);
    let mut router: Box<dyn AppRouter> = Box::new(r.clone());
    router.route("CABLE Input", &[]).unwrap();
    assert_eq!(r.device_of("zoom.exe").unwrap(), "CABLE Input (Test Cable)");

    let m = FakeVirtualMic::new(&[
        (
            "Hi-Fi Cable Input (Test Hi-Fi)",
            "Hi-Fi Cable Output (Test Hi-Fi)",
        ),
        ("CABLE Input (Test Cable)", "CABLE Output (Test Cable)"),
    ]);
    assert_eq!(
        m.cable_mic("CABLE Input").unwrap(),
        "CABLE Output (Test Cable)"
    );
    assert_eq!(
        m.cable_input("CABLE Output").unwrap(),
        "CABLE Input (Test Cable)"
    );
    assert_eq!(
        m.cable_key("CABLE Input").unwrap(),
        m.cable_key("CABLE Output (Test Cable)").unwrap()
    );
    assert_ne!(
        m.cable_key("CABLE Input").unwrap(),
        m.cable_key("Hi-Fi Cable Input (Test Hi-Fi)").unwrap()
    );
}

#[test]
fn volume_matches_may_ask_the_same_fake() {
    let v = FakeVolume::new(1);
    v.add_session(20, "ms-teams.exe", "Speakers", 0.8, 0.1);
    v.add_session(30, "chrome.exe", "Speakers", 1.0, 0.1);
    let probe = v.clone();
    let mut vol = v.clone();
    assert!(finishes(move || {
        vol.apply(0.5, &|pid| {
            probe.app_pids("ms-teams.exe").unwrap().contains(&pid)
        })
        .unwrap();
    }));
    assert_eq!(v.volume_of(20), Some(0.4));
    assert_eq!(v.volume_of(30), Some(1.0));
}

#[test]
fn dropping_a_callback_that_owns_a_registration_does_not_hang() {
    let h = FakeHotkeys::new();
    h.take("F9");
    let owner = |inner: Box<dyn HotkeyRegistration>| {
        let inner = Mutex::new(Some(inner));
        Box::new(move || {
            let _ = inner.lock().unwrap().is_some();
        }) as Callback
    };

    let h1 = h.clone();
    assert!(finishes(move || {
        let inner = h1
            .register(vec![("Ctrl+Alt+A".into(), Box::new(|| {}) as Callback)])
            .unwrap();
        let mut outer = h1
            .register(vec![("Ctrl+Alt+B".into(), owner(inner))])
            .unwrap();
        outer.stop();
    }));
    assert!(!h.press("Ctrl+Alt+A"));

    let h2 = h.clone();
    assert!(finishes(move || {
        let inner = h2
            .register(vec![("Ctrl+Alt+C".into(), Box::new(|| {}) as Callback)])
            .unwrap();
        let refused = h2.register(vec![("F9".into(), owner(inner))]).unwrap();
        assert_eq!(refused.failed(), names(&["F9"]).as_slice());
    }));
    assert!(!h.press("Ctrl+Alt+C"));
}

#[test]
fn app_levels_resolve_the_device_and_ignore_case() {
    let v = FakeVolume::new(1);
    v.add_session(20, "MS-Teams.exe", "CABLE Input (Test Cable)", 0.3, 0.0);
    v.add_session(21, "ms-teams.exe", "Speakers (Test Audio)", 0.1, 0.0);
    assert_eq!(
        v.app_levels("CABLE Input", &["MS-TEAMS.EXE", "zoom.exe"])
            .unwrap(),
        BTreeMap::from([("ms-teams.exe".to_string(), 0.3)])
    );
    assert!(
        v.app_levels("Headset", &["ms-teams.exe"])
            .unwrap()
            .is_empty()
    );
}

#[test]
fn volume_recover_keeps_what_this_run_lowered() {
    let v = FakeVolume::new(1);
    v.add_session(20, "ms-teams.exe", "Speakers", 0.4, 0.0);
    v.add_session(30, "chrome.exe", "Speakers", 1.0, 0.0);
    let mut vol: Box<dyn AppVolume> = Box::new(v.clone());
    vol.apply(0.5, &|pid| pid == 30).unwrap();
    v.crashed_with(&[("ms-teams.exe", 0.8)]);
    vol.recover().unwrap();
    assert_eq!(v.volume_of(20), Some(0.8));
    assert_eq!(v.volume_of(30), Some(1.0));
    assert!(!vol.pending());
}

#[test]
fn app_levels_resolve_among_every_known_device_in_order() {
    let v = FakeVolume::new(1);
    v.add_device("CABLE Input (Test Cable)");
    v.add_session(
        20,
        "ms-teams.exe",
        "Hi-Fi Cable Input (Test Hi-Fi)",
        0.2,
        0.0,
    );
    assert!(
        v.app_levels("CABLE Input", &["ms-teams.exe"])
            .unwrap()
            .is_empty()
    );

    let w = FakeVolume::new(1);
    w.add_session(20, "zoom.exe", "Speakers (Z Audio)", 0.3, 0.0);
    w.add_session(21, "zoom.exe", "Speakers (A Audio)", 0.6, 0.0);
    assert_eq!(
        w.app_levels("Speakers", &["zoom.exe"]).unwrap(),
        BTreeMap::from([("zoom.exe".to_string(), 0.3)])
    );
}

#[test]
fn a_refused_app_is_refused_whatever_its_case() {
    let a = FakeAudio::new(Devices::default());
    a.set_running_apps(&["ms-teams.exe"]);
    a.refuse("ms-teams.exe");
    assert!(matches!(
        a.capture(&CaptureSource::App("MS-Teams.exe".into()), 16000),
        Err(PlatformError::Failed(_))
    ));
}
