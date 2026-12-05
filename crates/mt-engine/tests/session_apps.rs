//! The meeting app turned down while the voice reads and moved into the cable, and put back (`app.py`
//! `_update_original`, `_original_match`, `plan()`'s `capture_gain`, `_routing_wanted`, `_update_routing`, `quit`),
//! on the platform fakes only: no real app's volume or device is touched.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use mt_engine::session::{Listening, Original, Routing, listen_gain};
use mt_platform::fake::{FakeRouter, FakeVolume};
use mt_platform::{AppRouter, AppVolume, NotSupported, PlatformError};

const ME: u32 = 1;
const TEAMS: u32 = 100;
const CHROME: u32 = 200;
const SPEAKERS: &str = "Speakers (Fictional Audio)";
const CABLE_OUT: &str = "CABLE Output (VB-Audio Virtual Cable)";
const CABLE_IN: &str = "CABLE Input (VB-Audio Virtual Cable)";

fn mixer() -> (FakeVolume, Arc<Mutex<dyn AppVolume>>) {
    let v = FakeVolume::new(ME);
    v.add_session(ME, "meeting-translator.exe", SPEAKERS, 1.0, 0.0);
    v.add_session(TEAMS, "ms-teams.exe", SPEAKERS, 0.8, 0.2);
    v.add_session(CHROME, "chrome.exe", SPEAKERS, 1.0, 0.0);
    let shared: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(v.clone()));
    (v, shared)
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

fn on(source: &str) -> Listening<'_> {
    Listening {
        active: true,
        paused: false,
        enabled: true,
        source,
        state: "on",
        original_volume: 0.3,
        duck_only: false,
        cable_auto: true,
    }
}

fn stopped(source: &str) -> Listening<'_> {
    Listening {
        active: false,
        state: "off",
        ..on(source)
    }
}

fn lowered(v: &FakeVolume) -> bool {
    close(v.volume_of(TEAMS), 0.8 * 0.3) && close(v.volume_of(CHROME), 0.3)
}

fn as_before(v: &FakeVolume) -> bool {
    close(v.volume_of(TEAMS), 0.8) && close(v.volume_of(CHROME), 1.0) && close(v.volume_of(ME), 1.0)
}

#[test]
fn duck_while_translating() {
    let (v, shared) = mixer();
    let mut o = Original::new(shared);
    assert_eq!(o.update(&on("system"), false, 10.0, false), None);
    assert!(
        lowered(&v),
        "{:?} {:?}",
        v.volume_of(TEAMS),
        v.volume_of(CHROME)
    );
    assert!(
        close(v.volume_of(ME), 1.0),
        "our own process is never turned down"
    );
    assert!(v.pending());
    assert_eq!(o.update(&stopped("system"), false, 10.5, true), None);
    assert!(as_before(&v));
    assert!(!v.pending(), "nothing left in the restore file");
}

#[test]
fn duck_only_while_the_voice_reads() {
    let (v, shared) = mixer();
    let mut o = Original::new(shared);
    let l = Listening {
        duck_only: true,
        ..on("system")
    };
    o.update(&l, false, 10.0, false);
    assert!(as_before(&v), "not reading: not turned down");
    o.update(&l, true, 11.0, false);
    assert!(lowered(&v), "reading: turned down");
    o.update(&l, false, 11.5, false);
    assert!(lowered(&v), "held 0.6 s after the voice stops");
    o.update(&l, false, 11.7, false);
    assert!(as_before(&v), "back after the hold");
    assert!(!v.pending());
}

/// One way of leaving a run, at a time.
type WayOut = fn(&mut Original, f64);

#[test]
fn every_way_out_puts_the_meeting_back() {
    // stop, pause (active false, paused true), quit (restore), a listen run that failed then a stop
    let ways: [(&str, WayOut); 4] = [
        ("stop", |o, t| {
            o.update(&stopped("system"), false, t, true);
        }),
        ("pause", |o, t| {
            let l = Listening {
                paused: true,
                ..stopped("system")
            };
            o.update(&l, false, t, true);
        }),
        ("quit", |o, _| o.restore().unwrap()),
        ("error then stop", |o, t| {
            let failed = Listening {
                state: "error",
                ..on("system")
            };
            o.update(&failed, false, t, false);
            o.update(&stopped("system"), false, t + 0.1, true);
        }),
    ];
    for (name, way) in ways {
        let (v, shared) = mixer();
        let mut o = Original::new(shared);
        o.update(&on("system"), false, 10.0, false);
        assert!(lowered(&v), "{name}");
        way(&mut o, 10.5);
        assert!(as_before(&v), "{name}");
        assert!(!v.pending(), "{name}: restore file not empty");
    }

    // the source changed to the cable: Windows put back, the relay plays the original at the fraction instead
    let (v, shared) = mixer();
    let mut o = Original::new(shared);
    let level = o.cable_level();
    assert!((level() - 1.0).abs() < 1e-9);
    o.update(&on("system"), false, 10.0, false);
    assert!(lowered(&v));
    let cable = format!("cable:{CABLE_OUT}");
    o.update(&on(&cable), false, 10.5, true);
    assert!(as_before(&v) && !v.pending());
    assert!((level() - 0.3).abs() < 1e-9, "{}", level());
    o.update(&stopped(&cable), false, 11.0, true);
    assert!((level() - 1.0).abs() < 1e-9, "{}", level());

    // a run that crashed left Teams turned down: put back when the controller is made
    let v = FakeVolume::new(ME);
    v.add_session(TEAMS, "ms-teams.exe", SPEAKERS, 0.24, 0.0);
    v.crashed_with(&[("ms-teams.exe", 0.8)]);
    let _o = Original::new(Arc::new(Mutex::new(v.clone())));
    assert!(close(v.volume_of(TEAMS), 0.8), "{:?}", v.volume_of(TEAMS));
    assert!(!v.pending());
}

#[test]
fn app_source_turns_down_that_app() {
    let (v, shared) = mixer();
    let mut o = Original::new(shared);
    let src = "app:ms-teams.exe";
    o.update(&on(src), false, 10.0, false);
    assert!(close(v.volume_of(TEAMS), 0.8 * 0.3));
    assert!(close(v.volume_of(CHROME), 1.0), "another app is left alone");
    // Teams spawns another process: not known until the list is looked up again after 3 s
    v.add_session(101, "ms-teams.exe", SPEAKERS, 1.0, 0.0);
    // (the mixer gives a program's new session the program's own volume, 0.8)
    o.update(&on(src), false, 12.5, false);
    assert!(close(v.volume_of(101), 0.8), "{:?}", v.volume_of(101));
    o.update(&on(src), false, 14.6, false);
    assert!(close(v.volume_of(101), 0.8 * 0.3), "{:?}", v.volume_of(101));
}

#[test]
fn applied_again_every_two_seconds() {
    let (v, shared) = mixer();
    let mut o = Original::new(shared);
    o.update(&on("system"), false, 10.0, false);
    v.add_session(300, "zoom.exe", SPEAKERS, 1.0, 0.0);
    o.update(&on("system"), false, 11.9, false);
    assert!(close(v.volume_of(300), 1.0), "not before 2 s");
    o.update(&on("system"), false, 12.1, false);
    assert!(close(v.volume_of(300), 0.3), "{:?}", v.volume_of(300));
    o.update(&stopped("system"), false, 12.2, false);
    assert!(as_before(&v) && close(v.volume_of(300), 1.0));
}

/// A mixer whose every change is refused.
struct Refusing;

impl AppVolume for Refusing {
    fn apply(&mut self, _: f64, _: &dyn Fn(u32) -> bool) -> mt_platform::Result<()> {
        Err(PlatformError::Failed("Access denied".into()))
    }
    fn restore(&mut self) -> mt_platform::Result<()> {
        Err(PlatformError::Failed("Access denied".into()))
    }
    fn pending(&self) -> bool {
        false
    }
    fn level(&self) -> f64 {
        1.0
    }
    fn recover(&mut self) -> mt_platform::Result<()> {
        Err(PlatformError::Failed("Access denied".into()))
    }
    fn peaks(&self) -> mt_platform::Result<BTreeMap<u32, f64>> {
        Ok(BTreeMap::new())
    }
    fn app_pids(&self, _: &str) -> mt_platform::Result<BTreeSet<u32>> {
        Err(PlatformError::Failed("Access denied".into()))
    }
    fn app_levels(&self, _: &str, _: &[&str]) -> mt_platform::Result<BTreeMap<String, f64>> {
        Ok(BTreeMap::new())
    }
}

#[test]
fn mixer_failure_is_said() {
    let mut o = Original::new(Arc::new(Mutex::new(Refusing)));
    let note = "Không chỉnh được âm lượng giọng gốc: Access denied";
    assert_eq!(
        o.update(&on("system"), false, 10.0, false).as_deref(),
        Some(note)
    );
    assert_eq!(
        o.update(&on("app:ms-teams.exe"), false, 10.5, true)
            .as_deref(),
        Some(note)
    );
    assert_eq!(
        o.update(&stopped("system"), false, 11.0, true).as_deref(),
        Some(note)
    );
}

#[test]
fn capture_gain_undoes_the_turning_down() {
    let (_, shared) = mixer();
    let input = Arc::new(Mutex::new(0.2));
    let i = input.clone();
    let read: mt_engine::session::Gain = Arc::new(move || *i.lock().unwrap());
    let mut o = Original::new(shared.clone());
    let gain = listen_gain(o.level(), read.clone(), "system");
    let cable_gain = listen_gain(o.level(), read, "cable");
    assert!((gain() - 0.2).abs() < 1e-9);
    o.update(&on("system"), false, 10.0, false);
    assert!((gain() - 0.2 / 0.3).abs() < 1e-9, "{}", gain());
    assert!(
        (cable_gain() - 0.2).abs() < 1e-9,
        "the cable is never turned down"
    );
    *input.lock().unwrap() = 1.5;
    assert!((gain() - 1.5 / 0.3).abs() < 1e-9, "read live");
    // turned down below 10 %: divided by 0.1 at most
    let l = Listening {
        original_volume: 0.05,
        ..on("system")
    };
    o.update(&l, false, 10.5, true);
    assert!((gain() - 1.5 / 0.1).abs() < 1e-9, "{}", gain());

    // read for every captured chunk: never waits on the mixer, which may be busy with a change (COM on Windows)
    let busy = shared.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let g = gain.clone();
    std::thread::spawn(move || tx.send(g()).unwrap());
    let got = rx.recv_timeout(std::time::Duration::from_secs(2));
    drop(busy);
    assert!(got.is_ok(), "the gain waited on the mixer's lock");
}

fn router() -> FakeRouter {
    let r = FakeRouter::new(&[SPEAKERS, CABLE_IN], "meeting-translator.exe", None);
    r.run_app("chrome.exe", SPEAKERS, true);
    r.run_app("ms-teams.exe", SPEAKERS, false);
    r.run_app("notepad.exe", SPEAKERS, false);
    r.run_app("meeting-translator.exe", SPEAKERS, true);
    r
}

#[test]
fn apps_into_the_cable_and_back() {
    let cable = format!("cable:{CABLE_OUT}");
    let ways: [(&str, Listening); 6] = [
        ("stop", stopped(&cable)),
        (
            "pause",
            Listening {
                paused: true,
                ..stopped(&cable)
            },
        ),
        (
            "error",
            Listening {
                state: "error",
                ..on(&cable)
            },
        ),
        ("source change", on("system")),
        (
            "routing off",
            Listening {
                cable_auto: false,
                ..on(&cable)
            },
        ),
        (
            "listen off",
            Listening {
                enabled: false,
                ..on(&cable)
            },
        ),
    ];
    for (name, out) in ways {
        let r = router();
        let mut g = Routing::new(Box::new(r.clone()));
        let starting = Listening {
            state: "starting",
            ..on(&cable)
        };
        let note = g.update(&starting, 10.0, false);
        assert_eq!(
            note,
            Some(Ok("Đã chuyển âm thanh của Google Chrome (Meet…), Microsoft Teams vào cáp ảo. Ứng \
                     dụng đang phát dở có thể cần tạm dừng rồi phát lại (hoặc tải lại trang) mới vào \
                     cáp."
                .to_string())),
            "{name}"
        );
        assert_eq!(r.device_of("chrome.exe").as_deref(), Some(CABLE_IN));
        assert_eq!(r.device_of("ms-teams.exe").as_deref(), Some(CABLE_IN));
        assert_eq!(r.device_of("notepad.exe").as_deref(), Some(SPEAKERS));
        assert_eq!(
            r.device_of("meeting-translator.exe").as_deref(),
            Some(SPEAKERS),
            "never ourselves"
        );
        // at most one route or restore per 2 s
        assert_eq!(g.update(&out, 11.0, false), None, "{name}");
        assert_eq!(
            r.device_of("chrome.exe").as_deref(),
            Some(CABLE_IN),
            "{name}"
        );
        assert_eq!(g.update(&out, 12.1, false), None, "{name}");
        assert_eq!(
            r.device_of("chrome.exe").as_deref(),
            Some(SPEAKERS),
            "{name}"
        );
        assert_eq!(
            r.device_of("ms-teams.exe").as_deref(),
            Some(SPEAKERS),
            "{name}"
        );
        assert!(!r.pending(), "{name}: restore file not empty");
    }

    // quit: put back at once
    let r = router();
    let mut g = Routing::new(Box::new(r.clone()));
    g.update(&on(&cable), 10.0, false);
    assert!(r.pending());
    g.restore().unwrap();
    assert_eq!(r.device_of("chrome.exe").as_deref(), Some(SPEAKERS));
    assert!(!r.pending());

    // a forced update right after the last one runs
    let r = router();
    let mut g = Routing::new(Box::new(r.clone()));
    g.update(&on(&cable), 10.0, false);
    g.update(&stopped(&cable), 10.1, true);
    assert!(!r.pending());

    // a run that crashed left Chrome in the cable: put back when the controller is made
    let r = router();
    r.run_app("chrome.exe", CABLE_IN, true);
    r.crashed_with(&[("chrome.exe", SPEAKERS)]);
    let _g = Routing::new(Box::new(r.clone()));
    assert_eq!(r.device_of("chrome.exe").as_deref(), Some(SPEAKERS));
    assert!(!r.pending());
}

#[test]
fn route_failure_and_no_router() {
    // the cable is not among the router's devices: the route fails
    let r = FakeRouter::new(&[SPEAKERS], "meeting-translator.exe", None);
    r.run_app("chrome.exe", SPEAKERS, true);
    let mut g = Routing::new(Box::new(r.clone()));
    let cable = format!("cable:{CABLE_OUT}");
    let Some(Err(note)) = g.update(&on(&cable), 10.0, false) else {
        panic!("no error note");
    };
    assert!(
        note.starts_with("Không tự chuyển được âm thanh vào cáp (")
            && note.ends_with(&format!(
                "). Hãy tự chọn đầu ra “{CABLE_IN}” cho ứng dụng họp / trình duyệt (Teams: Cài đặt → \
                 Thiết bị → Loa; trình duyệt: Bộ trộn âm lượng của Windows)."
            )),
        "{note}"
    );
    assert_eq!(
        g.update(&on(&cable), 12.5, true),
        None,
        "not again for that cable"
    );
    g.retry();
    assert!(matches!(g.update(&on(&cable), 13.0, true), Some(Err(_))));

    // no router on this platform: nothing routed, nothing said
    let mut g = Routing::new(Box::new(NotSupported));
    assert_eq!(g.update(&on(&cable), 10.0, true), None);
    assert_eq!(g.update(&stopped(&cable), 13.0, true), None);
}
