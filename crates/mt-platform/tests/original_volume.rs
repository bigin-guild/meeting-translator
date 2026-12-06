//! `OriginalVolume` (`volume.OriginalVolume`) on `FakeMixer`, a mixer that behaves like Windows: each program
//! remembers the volume it last had and a new session of it starts there (`test_original_volume_logic`). Restore
//! files go to a fresh folder under the system temp folder, never to `%APPDATA%`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use mt_core::pyjson::{self, Json};
use mt_platform::fake::FakeMixer;
use mt_platform::process::Process;
use mt_platform::{AppVolume, OriginalVolume, PlatformError, app_pids, raise_own};

const ME: u32 = 7;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mt-volume-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("volume_restore.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mixer() -> FakeMixer {
    FakeMixer::new(ME, "mt-app.exe")
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

fn everyone(_: u32) -> bool {
    true
}

fn read(path: &Path) -> Option<Json> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(pyjson::loads(&text).expect("the restore file is JSON"))
}

fn entry(file: &Json, exe: &str) -> Option<(f64, Vec<Json>)> {
    let Json::Object(entries) = file else {
        return None;
    };
    let Json::List(v) = pyjson::get(entries, exe)? else {
        return None;
    };
    let (Json::Float(original), Json::List(levels)) = (&v[0], &v[1]) else {
        return None;
    };
    Some((*original, levels.clone()))
}

#[test]
fn new_session_of_a_lowered_app_does_not_compound() {
    let m = mixer();
    let mut ov = OriginalVolume::new(m.clone(), None);
    m.start(101, "ms-teams.exe");
    ov.apply(0.3, &everyone).unwrap();
    m.start(102, "ms-teams.exe");
    assert!(close(m.volume(102), 0.3), "Windows hands down our 30%");
    for _ in 0..3 {
        ov.apply(0.3, &everyone).unwrap();
    }
    assert!(close(m.volume(101), 0.3) && close(m.volume(102), 0.3));
    assert!(ov.pending() && close(Some(ov.level()), 0.3));
    ov.restore().unwrap();
    assert_eq!((m.volume(101), m.volume(102)), (Some(1.0), Some(1.0)));
    assert!(!ov.pending());
    assert_eq!(ov.level(), 1.0);
}

#[test]
fn closed_while_lowered_is_put_back_when_it_returns() {
    let m = mixer();
    let mut ov = OriginalVolume::new(m.clone(), None);
    m.start(101, "ms-teams.exe");
    m.start(102, "ms-teams.exe");
    ov.apply(0.3, &everyone).unwrap();
    m.stop(101);
    m.stop(102);
    ov.restore().unwrap();
    assert!(ov.pending(), "Windows still remembers 30%");
    m.start(103, "ms-teams.exe");
    assert!(close(m.volume(103), 0.3));
    ov.restore().unwrap();
    assert_eq!(m.volume(103), Some(1.0));
    assert!(!ov.pending());
}

#[test]
fn own_unmatched_and_user_changed_sessions_are_left_alone() {
    let m = mixer();
    let mut ov = OriginalVolume::new(m.clone(), None);
    m.start(ME, "mt-app.exe");
    m.start(201, "MT-App.exe");
    m.start(103, "ms-teams.exe");
    ov.apply(0.3, &everyone).unwrap();
    assert_eq!((m.volume(ME), m.volume(201)), (Some(1.0), Some(1.0)));
    assert!(close(m.volume(103), 0.3));
    // the user moves Teams' slider while it is turned down
    m.set(103, 0.6);
    ov.restore().unwrap();
    assert_eq!(m.volume(103), Some(0.6));
    assert!(!ov.pending());
    // only matching sessions: Teams' WebView2, not Outlook's
    m.start(301, "msedgewebview2.exe");
    m.start(302, "msedgewebview2.exe");
    m.set(302, 0.8);
    ov.apply(0.3, &|pid| pid == 301).unwrap();
    assert!(close(m.volume(301), 0.3));
    assert_eq!(m.volume(302), Some(0.8));
    ov.restore().unwrap();
    assert_eq!((m.volume(301), m.volume(302)), (Some(1.0), Some(0.8)));
}

#[test]
fn backup_is_written_before_each_change() {
    let dir = TempDir::new();
    let path = dir.file();
    let m = mixer();
    m.watch(&path);
    let mut ov = OriginalVolume::new(m.clone(), Some(path.clone()));
    m.start(101, "ms-teams.exe");
    m.start(201, "zoom.exe");
    m.set(201, 0.8);
    ov.apply(0.3, &everyone).unwrap();
    ov.apply(0.5, &everyone).unwrap();
    let seen = m.sets();
    let lowering: Vec<_> = seen.iter().filter(|s| s.level < 0.999).collect();
    assert_eq!(lowering.len(), 4, "{seen:?}");
    for s in lowering {
        let file = s.file.as_deref().map(|t| pyjson::loads(t).unwrap());
        let (original, levels) = file
            .as_ref()
            .and_then(|f| entry(f, &s.exe))
            .unwrap_or_else(|| panic!("{} set to {} before it was backed up", s.exe, s.level));
        let want = if s.exe == "zoom.exe" { 0.8 } else { 1.0 };
        assert!((original - want).abs() < 1e-9, "{s:?}");
        assert!(
            levels
                .iter()
                .any(|l| matches!(l, Json::Float(v) if (v - s.level).abs() < 1e-9)),
            "{s:?}"
        );
    }
    let (original, levels) = entry(&read(&path).unwrap(), "zoom.exe").unwrap();
    assert!((original - 0.8).abs() < 1e-9 && levels.len() == 2);
    // a program closed while lowered stays in the file until it was put back
    m.stop(201);
    ov.restore().unwrap();
    assert!(entry(&read(&path).unwrap(), "zoom.exe").is_some());
    assert!(entry(&read(&path).unwrap(), "ms-teams.exe").is_none());
    m.start(202, "zoom.exe");
    ov.restore().unwrap();
    assert_eq!(m.volume(202), Some(0.8));
    assert!(!path.exists(), "deleted once nothing is lowered");
    assert!(!dir.0.join("volume_restore.json.tmp").exists());
}

#[test]
fn no_backup_no_change() {
    let dir = TempDir::new();
    std::fs::write(dir.0.join("a-file"), "x").unwrap();
    let blocked = dir.0.join("a-file").join("volume_restore.json");
    let m = mixer();
    m.start(101, "ms-teams.exe");
    let mut ov = OriginalVolume::new(m.clone(), Some(blocked.clone()));
    let Err(PlatformError::Failed(e)) = ov.apply(0.3, &everyone) else {
        panic!("an unwritable restore file must fail the change");
    };
    assert!(
        e.starts_with(&format!(
            "không ghi được file khôi phục âm lượng: {}: ",
            blocked.display()
        )),
        "{e}"
    );
    assert_eq!(m.volume(101), Some(1.0));
    assert!(!ov.pending());

    // lowered with a good file, then the file cannot be replaced: the old one stays whole and nothing moves
    let path = dir.file();
    let mut ov = OriginalVolume::new(m.clone(), Some(path.clone()));
    ov.apply(0.3, &everyone).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();
    std::fs::create_dir(dir.0.join("volume_restore.json.tmp")).unwrap();
    assert!(ov.apply(0.5, &everyone).is_err());
    assert!(close(m.volume(101), 0.3));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    // putting back never waits on the file
    ov.restore().unwrap();
    assert_eq!(m.volume(101), Some(1.0));
    assert!(!ov.pending());
}

#[test]
fn recover_after_a_crash_and_old_formats() {
    let dir = TempDir::new();
    let path = dir.file();
    let m = mixer();
    m.start(103, "ms-teams.exe");
    let mut crashed = OriginalVolume::new(m.clone(), Some(path.clone()));
    crashed.apply(0.3, &everyone).unwrap();
    assert!(path.exists() && close(m.volume(103), 0.3));
    drop(crashed);
    let mut next = OriginalVolume::new(m.clone(), Some(path.clone()));
    next.recover().unwrap();
    assert_eq!(m.volume(103), Some(1.0));
    assert!(!path.exists() && !next.pending());

    // an older version's file: pid -> original volume, put back from whatever level it is at
    m.set(103, 0.42);
    std::fs::write(&path, r#"{"103": 1.0}"#).unwrap();
    OriginalVolume::new(m.clone(), Some(path.clone()))
        .recover()
        .unwrap();
    assert_eq!(m.volume(103), Some(1.0));

    // malformed, not an object, or bad entries: nothing to restore, no error
    m.set(103, 0.3);
    for text in [
        "{\"ms-teams.exe\": [1.0, [0.3]",
        "[[1.0, [0.3]]]",
        "",
        r#"{"ms-teams.exe": [1.0], "zoom.exe": [null, [0.3]], "x": 3, "999": 1.0}"#,
        r#"{"ms-teams.exe": [1.0, ["any"]]}"#,
    ] {
        std::fs::write(&path, text).unwrap();
        let mut ov = OriginalVolume::new(m.clone(), Some(path.clone()));
        ov.recover().unwrap();
        assert_eq!(m.volume(103), Some(0.3), "{text:?}");
        assert!(!ov.pending(), "{text:?}");
    }
    // nothing there at all
    std::fs::remove_file(&path).unwrap();
    OriginalVolume::new(m.clone(), Some(path.clone()))
        .recover()
        .unwrap();
    assert_eq!(m.volume(103), Some(0.3));
}

#[test]
fn raise_own_and_app_levels() {
    let m = mixer();
    m.add_output("{cable}", "CABLE Input (VB-Audio Virtual Cable)");
    m.start(ME, "mt-app.exe");
    m.start_on(ME, "mt-app.exe", "{cable}");
    m.start(103, "ms-teams.exe");
    m.set(103, 0.5);
    m.set_session(0, 0.4);
    m.set_session(1, 0.25);
    assert_eq!(raise_own(&m).unwrap(), Some(0.25));
    assert_eq!(m.volumes_of(ME), vec![1.0, 1.0]);
    assert_eq!(m.volume(103), Some(0.5), "other programs untouched");
    assert_eq!(raise_own(&m).unwrap(), None);

    m.start_on(104, "ms-teams.exe", "{cable}");
    m.start_on(105, "zoom.exe", "{cable}");
    m.set(104, 0.3);
    m.set(105, 0.9);
    m.start_on(106, "zoom.exe", "{cable}");
    m.set(106, 0.6);
    let ov = OriginalVolume::new(m.clone(), None);
    let levels = ov
        .app_levels("CABLE Input", &["ms-teams.exe", "zoom.exe", "slack.exe"])
        .unwrap();
    assert_eq!(
        levels.into_iter().collect::<Vec<_>>(),
        vec![
            ("ms-teams.exe".to_string(), 0.3),
            ("zoom.exe".to_string(), 0.6)
        ],
        "the lowest level of each, on the cable only"
    );
    assert_eq!(
        ov.app_levels("Headset", &["ms-teams.exe"]),
        Err(PlatformError::Failed(
            "không thấy thiết bị phát “Headset”".into()
        ))
    );
}

#[test]
fn app_pids_walks_the_process_tree() {
    let p = |pid, parent, exe: &str| Process {
        pid,
        parent,
        exe: exe.into(),
    };
    let procs = [
        p(10, 1, "Teams.exe"),
        p(11, 10, "msedgewebview2.exe"),
        p(12, 11, "msedgewebview2.exe"),
        p(20, 1, "teams.exe"),
        p(30, 1, "outlook.exe"),
        p(31, 30, "msedgewebview2.exe"),
        // a cycle in parent links (a pid reused by Windows)
        p(40, 41, "loop.exe"),
        p(41, 40, "child.exe"),
    ];
    assert_eq!(
        app_pids(&procs, "TEAMS.EXE"),
        BTreeSet::from([10, 11, 12, 20])
    );
    assert_eq!(app_pids(&procs, "loop.exe"), BTreeSet::from([40, 41]));
    assert_eq!(app_pids(&procs, "none.exe"), BTreeSet::new());
    let m = mixer();
    m.process(500, 1, "zoom.exe");
    m.process(501, 500, "zoomhelper.exe");
    let ov = OriginalVolume::new(m, None);
    assert_eq!(ov.app_pids("zoom.exe").unwrap(), BTreeSet::from([500, 501]));
}
