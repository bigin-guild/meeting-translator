use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mt_platform::fake::{
    FakeAudio, FakeHotkeys, FakeKeyStore, FakeRouter, FakeVirtualMic, FakeVolume,
};
use mt_platform::{
    AppRouter, AppVolume, AudioCapture, AudioOutput, CaptureKind, CaptureSource, DeviceKind,
    Devices, Hotkeys, KeyStore, PlatformError, VirtualMic,
};

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn audio() -> FakeAudio {
    FakeAudio::new(Devices {
        mic: names(&["Mic Array (Test Audio)", "CABLE Output (Test Cable)"]),
        loopback: names(&["Speakers (Test Audio) [Loopback]"]),
        out: names(&["Speakers (Test Audio)", "CABLE Input (Test Cable)"]),
    })
}

fn failed<T>(r: mt_platform::Result<T>) -> String {
    match r {
        Err(PlatformError::Failed(m)) => m,
        Err(e) => panic!("expected Failed, got {e:?}"),
        Ok(_) => panic!("expected Failed, got Ok"),
    }
}

#[test]
fn audio_devices_and_names_resolve() {
    let a = audio();
    let d = a.devices().unwrap();
    assert_eq!(d.mic[0], "Mic Array (Test Audio)");
    assert_eq!(
        d.out,
        names(&["Speakers (Test Audio)", "CABLE Input (Test Cable)"])
    );
    assert_eq!(
        a.device_name(DeviceKind::Mic, None).unwrap(),
        "Mic Array (Test Audio)"
    );
    assert_eq!(
        a.device_name(DeviceKind::Loopback, None).unwrap(),
        "Speakers (Test Audio) [Loopback]"
    );
    assert_eq!(
        a.device_name(DeviceKind::Out, Some("cable input")).unwrap(),
        "CABLE Input (Test Cable)"
    );
    assert_eq!(
        a.device_name(DeviceKind::Out, Some("Speakers (Test Audio)"))
            .unwrap(),
        "Speakers (Test Audio)"
    );
    assert_eq!(
        a.device_name(DeviceKind::Mic, Some("OUTPUT")).unwrap(),
        "CABLE Output (Test Cable)"
    );
    assert!(failed(a.device_name(DeviceKind::Out, Some("Headset"))).contains("Headset"));
    let empty = FakeAudio::new(Devices::default());
    failed(empty.device_name(DeviceKind::Mic, None));
}

#[test]
fn audio_capture_reads_the_script() {
    let a = audio();
    a.set_running_apps(&["ms-teams.exe", "zoom.exe"]);
    assert_eq!(
        a.running_apps().unwrap(),
        names(&["ms-teams.exe", "zoom.exe"])
    );
    a.feed(CaptureKind::Mic, vec![1, 0, 2, 0]);
    a.feed(CaptureKind::Mic, vec![3, 0]);
    a.feed(CaptureKind::App, vec![9, 9]);

    let mut mic = a.capture(&CaptureSource::Mic(None), 16000).unwrap();
    assert_eq!(mic.read().unwrap(), vec![1, 0, 2, 0]);
    assert_eq!(mic.read().unwrap(), vec![3, 0]);
    failed(mic.read());

    let mut app = a
        .capture(&CaptureSource::App("zoom.exe".into()), 16000)
        .unwrap();
    assert_eq!(app.read().unwrap(), vec![9, 9]);
    let mut all = a.capture(&CaptureSource::System, 24000).unwrap();
    failed(all.read());
    a.capture(&CaptureSource::Loopback(Some("speakers".into())), 16000)
        .unwrap();
    assert_eq!(
        a.opened(),
        vec![
            (CaptureSource::Mic(None), 16000),
            (CaptureSource::App("zoom.exe".into()), 16000),
            (CaptureSource::System, 24000),
            (CaptureSource::Loopback(Some("speakers".into())), 16000),
        ]
    );

    failed(a.capture(&CaptureSource::App("slack.exe".into()), 16000));
    assert!(a.supports(CaptureKind::App));
    a.unsupported(CaptureKind::App);
    assert!(!a.supports(CaptureKind::App));
    assert!(a.supports(CaptureKind::System));
    match a.capture(&CaptureSource::App("zoom.exe".into()), 16000) {
        Err(e) => assert!(e.is_unsupported()),
        Ok(_) => panic!("an unsupported kind opened"),
    }

    failed(a.capture(&CaptureSource::Mic(Some("Headset".into())), 16000));
    a.refuse("Mic Array (Test Audio)");
    failed(a.capture(&CaptureSource::Mic(None), 16000));
    assert_eq!(a.opened().len(), 4);
}

#[test]
fn audio_output_keeps_what_is_played() {
    let a = audio();
    let mut out = a.output(None).unwrap();
    assert_eq!(out.name(), "Speakers (Test Audio)");
    assert_eq!((out.rate(), out.channels()), (48000, 2));
    out.write(&[1, 1, 2, 2]).unwrap();
    out.write(&[3, 3]).unwrap();
    assert_eq!(a.played("Speakers (Test Audio)"), vec![1, 1, 2, 2, 3, 3]);

    a.set_output_format(24000, 1);
    let mut cable = a.output(Some("CABLE Input")).unwrap();
    assert_eq!(cable.name(), "CABLE Input (Test Cable)");
    assert_eq!((cable.rate(), cable.channels()), (24000, 1));
    cable.write(&[7]).unwrap();
    assert_eq!(a.played("CABLE Input (Test Cable)"), vec![7]);
    assert_eq!(a.played("Speakers (Test Audio)"), vec![1, 1, 2, 2, 3, 3]);
    assert!(a.played("Nothing").is_empty());

    a.refuse("CABLE Input (Test Cable)");
    failed(a.output(Some("CABLE Input")));
    failed(a.output(Some("Headset")));
}

#[test]
fn router_routes_restores_and_recovers() {
    let r = FakeRouter::new(
        &[
            "Speakers (Test Audio)",
            "CABLE Input (Test Cable)",
            "CABLE-A Input (Test Cable A)",
        ],
        "meetingtranslator.exe",
        None,
    );
    r.run_app("Zoom.exe", "", true);
    r.run_app("chrome.exe", "Speakers (Test Audio)", false);
    r.run_app("ms-teams.exe", "", false);
    r.run_app("meetingtranslator.exe", "", true);
    let mut router: Box<dyn AppRouter> = Box::new(r.clone());
    assert!(router.supported());
    assert!(!router.pending());

    let sent = router.route("CABLE Input", &["ms-teams.exe"]).unwrap();
    assert_eq!(sent, names(&["ms-teams.exe", "zoom.exe"]));
    assert!(router.pending());
    assert_eq!(r.device_of("zoom.exe").unwrap(), "CABLE Input (Test Cable)");
    assert_eq!(
        r.device_of("ms-teams.exe").unwrap(),
        "CABLE Input (Test Cable)"
    );
    assert_eq!(r.device_of("chrome.exe").unwrap(), "Speakers (Test Audio)");
    assert_eq!(r.device_of("meetingtranslator.exe").unwrap(), "");

    assert!(router.route("CABLE Input", &[]).unwrap().is_empty());
    r.run_app("chrome.exe", "Speakers (Test Audio)", true);
    assert_eq!(
        router.route("CABLE Input", &[]).unwrap(),
        names(&["chrome.exe"])
    );

    assert!(router.route("CABLE-A", &[]).unwrap().is_empty());
    assert_eq!(
        r.device_of("zoom.exe").unwrap(),
        "CABLE-A Input (Test Cable A)"
    );
    assert_eq!(
        r.device_of("chrome.exe").unwrap(),
        "CABLE-A Input (Test Cable A)"
    );

    r.quit_app("zoom.exe");
    assert_eq!(
        router.restore().unwrap(),
        names(&["chrome.exe", "ms-teams.exe"])
    );
    assert_eq!(r.device_of("chrome.exe").unwrap(), "Speakers (Test Audio)");
    assert_eq!(r.device_of("ms-teams.exe").unwrap(), "");
    assert!(router.pending());
    r.run_app("zoom.exe", "CABLE-A Input (Test Cable A)", false);
    assert_eq!(router.restore().unwrap(), names(&["zoom.exe"]));
    assert_eq!(r.device_of("zoom.exe").unwrap(), "");
    assert!(!router.pending());

    assert!(failed(router.route("Headset", &[])).contains("Headset"));

    let only = FakeRouter::new(&["CABLE Input"], "python.exe", Some(&["zoom.exe"][..]));
    only.run_app("zoom.exe", "", true);
    only.run_app("obs64.exe", "", true);
    only.crashed_with(&[("ms-teams.exe", "Speakers (Test Audio)")]);
    only.run_app("ms-teams.exe", "CABLE Input", true);
    let mut router: Box<dyn AppRouter> = Box::new(only.clone());
    router.recover().unwrap();
    assert_eq!(
        only.device_of("ms-teams.exe").unwrap(),
        "Speakers (Test Audio)"
    );
    assert!(!router.pending());
    assert_eq!(
        router.route("CABLE Input", &[]).unwrap(),
        names(&["zoom.exe"])
    );
    assert_eq!(only.device_of("obs64.exe").unwrap(), "");
}

#[test]
fn volume_applies_restores_and_answers() {
    let v = FakeVolume::new(10);
    v.add_session(10, "meetingtranslator.exe", "Speakers", 1.0, 0.9);
    v.add_session(20, "ms-teams.exe", "Speakers", 0.8, 0.2);
    v.add_session(21, "ms-teams.exe", "CABLE Input", 0.4, 0.0);
    v.add_session(30, "chrome.exe", "CABLE Input", 1.0, 0.05);
    let mut vol: Box<dyn AppVolume> = Box::new(v.clone());
    assert!(!vol.pending());
    assert_eq!(vol.level(), 1.0);

    let teams: BTreeSet<u32> = [20, 21].into();
    vol.apply(0.5, &|pid| teams.contains(&pid)).unwrap();
    assert_eq!(v.volume_of(20), Some(0.4));
    assert_eq!(v.volume_of(21), Some(0.4));
    assert_eq!(v.volume_of(30), Some(1.0));
    assert_eq!(v.volume_of(10), Some(1.0));
    assert!(vol.pending());
    assert_eq!(vol.level(), 0.5);

    vol.apply(0.25, &|pid| pid == 30).unwrap();
    assert_eq!(v.volume_of(20), Some(0.8));
    assert_eq!(v.volume_of(30), Some(0.25));
    assert_eq!(vol.level(), 0.25);

    vol.restore().unwrap();
    assert_eq!(v.volume_of(30), Some(1.0));
    assert_eq!(v.volume_of(20), Some(0.8));
    assert!(!vol.pending());
    assert_eq!(vol.level(), 1.0);

    v.crashed_with(&[("chrome.exe", 0.9)]);
    vol.recover().unwrap();
    assert_eq!(v.volume_of(30), Some(0.9));
    assert!(!vol.pending());

    assert_eq!(
        vol.peaks().unwrap(),
        BTreeMap::from([(10, 0.9), (20, 0.2), (21, 0.0), (30, 0.05)])
    );
    assert_eq!(vol.app_pids("MS-Teams.exe").unwrap(), teams);
    assert!(vol.app_pids("zoom.exe").unwrap().is_empty());
    assert_eq!(
        vol.app_levels("CABLE Input", &["ms-teams.exe", "zoom.exe"])
            .unwrap(),
        BTreeMap::from([("ms-teams.exe".to_string(), 0.8)])
    );
}

#[test]
fn key_store_keeps_and_hides_values() {
    let k = FakeKeyStore::new();
    let keys: &dyn KeyStore = &k;
    assert_eq!(keys.get("SONIOX_API_KEY").unwrap(), None);
    keys.put("SONIOX_API_KEY", "fake-soniox-1").unwrap();
    keys.put("OPENAI_API_KEY", "fake-openai-2").unwrap();
    assert_eq!(
        keys.get("SONIOX_API_KEY").unwrap().as_deref(),
        Some("fake-soniox-1")
    );
    let shown = format!("{k:?}");
    assert!(shown.contains("SONIOX_API_KEY") && shown.contains("OPENAI_API_KEY"));
    assert!(!shown.contains("fake-soniox-1") && !shown.contains("fake-openai-2"));

    keys.put("SONIOX_API_KEY", "").unwrap();
    assert_eq!(keys.get("SONIOX_API_KEY").unwrap(), None);
    assert_eq!(
        k.clone().get("OPENAI_API_KEY").unwrap().as_deref(),
        Some("fake-openai-2")
    );
}

#[test]
fn hotkeys_press_conflicts_and_stop() {
    let h = FakeHotkeys::new();
    h.take("Ctrl+Alt+V");
    let runs = Arc::new(AtomicUsize::new(0));
    let bump = |n: usize| {
        let runs = runs.clone();
        Box::new(move || {
            runs.fetch_add(n, Ordering::SeqCst);
        }) as mt_platform::Callback
    };
    let hotkeys: &dyn Hotkeys = &h;
    let mut first = hotkeys
        .register(vec![
            ("Ctrl+Alt+S".into(), bump(1)),
            ("Ctrl+Alt+V".into(), bump(100)),
            ("Ctrl+Alt+S".into(), bump(1000)),
        ])
        .unwrap();
    assert_eq!(
        first.failed(),
        names(&["Ctrl+Alt+V", "Ctrl+Alt+S"]).as_slice()
    );
    assert!(h.press("Ctrl+Alt+S"));
    assert!(!h.press("Ctrl+Alt+V"));
    assert!(!h.press("F8"));
    assert_eq!(runs.load(Ordering::SeqCst), 1);

    let second = hotkeys
        .register(vec![
            ("Ctrl+Alt+S".into(), bump(10)),
            ("F8".into(), bump(10)),
        ])
        .unwrap();
    assert_eq!(second.failed(), names(&["Ctrl+Alt+S"]).as_slice());
    assert!(h.press("F8"));
    assert_eq!(runs.load(Ordering::SeqCst), 11);

    first.stop();
    assert!(!h.press("Ctrl+Alt+S"));
    drop(second);
    assert!(!h.press("F8"));
    let again = hotkeys
        .register(vec![("Ctrl+Alt+S".into(), bump(5)), ("F8".into(), bump(5))])
        .unwrap();
    assert!(again.failed().is_empty());
    assert!(h.press("Ctrl+Alt+S"));
    assert_eq!(runs.load(Ordering::SeqCst), 16);

    let h2 = h.clone();
    let _stopper = hotkeys
        .register(vec![(
            "Ctrl+Alt+P".into(),
            Box::new(move || {
                h2.register(vec![(
                    "Ctrl+Alt+Q".into(),
                    Box::new(|| {}) as mt_platform::Callback,
                )])
                .unwrap()
                .stop();
            }) as mt_platform::Callback,
        )])
        .unwrap();
    assert!(h.press("Ctrl+Alt+P"));

    assert!(!hotkeys.key_down("RCTRL").unwrap());
    h.hold("RCTRL", true);
    assert!(hotkeys.key_down("RCTRL").unwrap());
    assert!(!hotkeys.key_down("F9").unwrap());
    h.hold("RCTRL", false);
    assert!(!hotkeys.key_down("RCTRL").unwrap());
}

#[test]
fn virtual_mic_cable_ends() {
    let m = FakeVirtualMic::new(&[
        ("CABLE Input (Test Cable)", "CABLE Output (Test Cable)"),
        (
            "CABLE-A Input (Test Cable A)",
            "CABLE-A Output (Test Cable A)",
        ),
    ]);
    let cables: &dyn VirtualMic = &m;
    assert!(cables.is_virtual("CABLE Input"));
    assert!(cables.is_virtual("CABLE-A Output (Test Cable A)"));
    assert!(!cables.is_virtual("Speakers (Test Audio)"));
    assert!(!cables.is_virtual(""));
    assert_eq!(
        cables.cable_key("CABLE Input (Test Cable)").unwrap(),
        cables.cable_key("CABLE Output (Test Cable)").unwrap()
    );
    assert_ne!(
        cables.cable_key("CABLE Input (Test Cable)").unwrap(),
        cables.cable_key("CABLE-A Input (Test Cable A)").unwrap()
    );
    assert_ne!(
        cables.cable_key("Speakers (Test Audio)").unwrap(),
        cables.cable_key("CABLE Input (Test Cable)").unwrap()
    );
    assert_eq!(
        cables.cable_input("CABLE-A Output (Test Cable A)").unwrap(),
        "CABLE-A Input (Test Cable A)"
    );
    assert_eq!(cables.cable_input("Mic Array").unwrap(), "Mic Array");
    assert_eq!(
        cables.cable_mic("CABLE Input").unwrap(),
        "CABLE Output (Test Cable)"
    );
    assert_eq!(
        failed(cables.cable_mic("Hi-Fi Cable Input")),
        "không thấy đầu thu (micro) của cáp “Hi-Fi Cable Input”"
    );
}
