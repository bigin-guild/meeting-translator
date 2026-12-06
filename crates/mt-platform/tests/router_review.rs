//! `Router` when Windows refuses: no app is ever left on the cable without a record, an app recorded but not moved is
//! tried again, and an unwritable restore file does not stop routing for an app that is not playing. Fake OS, temp
//! folder only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use mt_platform::process::Process;
use mt_platform::router::{Flow, ROUTE_BACKUP, RouteOs, Router};
use mt_platform::{AppRouter, PlatformError, Result};

const ME: u32 = 7;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mt-router-review-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SetMode {
    Works,
    /// Refused, nothing changed.
    Refused,
    /// The first role is set, the second refused: the app is moved and an error returned.
    Partly,
}

struct World {
    outputs: BTreeMap<String, String>,
    running: BTreeMap<String, Vec<u32>>,
    sessions: Vec<u32>,
    set_mode: SetMode,
    get_refused: bool,
    // gets answered before every later one is refused
    get_refused_after: Option<u32>,
    gets: u32,
    sets: u32,
}

#[derive(Clone)]
struct FakeOs(Arc<Mutex<World>>);

impl FakeOs {
    fn new() -> FakeOs {
        FakeOs(Arc::new(Mutex::new(World {
            outputs: [("chrome.exe", ""), ("ms-teams.exe", "{speakers}")]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            running: [("chrome.exe", vec![11]), ("ms-teams.exe", vec![21])]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            sessions: vec![11],
            set_mode: SetMode::Works,
            get_refused: false,
            get_refused_after: None,
            gets: 0,
            sets: 0,
        })))
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn output(&self, exe: &str) -> String {
        self.world().outputs[exe].clone()
    }
}

fn exe_of(w: &World, pid: u32) -> String {
    w.running
        .iter()
        .find(|(_, p)| p.contains(&pid))
        .map(|(e, _)| e.clone())
        .expect("a running pid")
}

impl RouteOs for FakeOs {
    fn supported(&self) -> bool {
        true
    }
    fn own_pid(&self) -> u32 {
        ME
    }
    fn processes(&self) -> Vec<Process> {
        let w = self.world();
        w.running
            .iter()
            .flat_map(|(exe, pids)| {
                pids.iter().map(|&pid| Process {
                    pid,
                    parent: 0,
                    exe: exe.clone(),
                })
            })
            .collect()
    }
    fn session_pids(&self, _flow: Flow) -> Result<Vec<u32>> {
        Ok(self.world().sessions.clone())
    }
    fn endpoints(&self, _flow: Flow) -> Result<Vec<(String, String)>> {
        Ok(vec![("CABLE Input".to_string(), "{cable}".to_string())])
    }
    fn get_output(&self, pid: u32, _flow: Flow) -> Result<String> {
        let mut w = self.world();
        w.gets += 1;
        if w.get_refused || w.get_refused_after.is_some_and(|n| w.gets > n) {
            return Err(PlatformError::Failed(
                "GetPersistedDefaultAudioEndpoint failed: HRESULT 0x80070057".into(),
            ));
        }
        Ok(w.outputs[&exe_of(&w, pid)].clone())
    }
    fn set_output(&mut self, pid: u32, device: &str, _flow: Flow) -> Result<()> {
        let mut w = self.world();
        w.sets += 1;
        let exe = exe_of(&w, pid);
        let refused = Err(PlatformError::Failed(
            "SetPersistedDefaultAudioEndpoint failed: HRESULT 0x80070005".into(),
        ));
        match w.set_mode {
            SetMode::Works => {
                w.outputs.insert(exe, device.to_string());
                Ok(())
            }
            SetMode::Refused => refused,
            SetMode::Partly => {
                w.outputs.insert(exe, device.to_string());
                refused
            }
        }
    }
}

fn router(os: &FakeOs, backup: &Path) -> Router<FakeOs> {
    Router::new(
        os.clone(),
        Some(backup.to_path_buf()),
        "python.exe",
        Flow::Render,
        None,
    )
}

#[test]
fn half_applied_route_keeps_its_record() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    os.world().set_mode = SetMode::Partly;
    let mut r = router(&os, &backup);
    assert!(r.route("CABLE Input", &[]).is_err());
    assert_eq!(os.output("chrome.exe"), "{cable}");
    assert!(r.pending(), "moved, so still recorded");
    assert!(backup.exists());
    // the record puts it back once Windows accepts again, also after a crash
    os.world().set_mode = SetMode::Works;
    drop(r);
    let mut r2 = router(&os, &backup);
    r2.recover().unwrap();
    assert_eq!(os.output("chrome.exe"), "");
    assert!(!backup.exists());
}

#[test]
fn route_check_that_cannot_read_keeps_the_record() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    os.world().set_mode = SetMode::Refused;
    // readable before the change, not after: what the app has now is unknown
    os.world().get_refused_after = Some(1);
    let mut r = router(&os, &backup);
    assert!(r.route("CABLE Input", &[]).is_err());
    assert!(r.pending());
    assert!(backup.exists());
}

#[test]
fn refused_route_check_does_not_keep_an_unmoved_app() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    os.world().set_mode = SetMode::Refused;
    let mut r = router(&os, &backup);
    assert!(r.route("CABLE Input", &[]).is_err());
    assert_eq!(os.output("chrome.exe"), "");
    assert!(!r.pending());
    assert!(!backup.exists());
}

#[test]
fn refused_restore_keeps_the_record() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    let mut r = router(&os, &backup);
    assert_eq!(
        r.route("CABLE Input", &["ms-teams.exe"]).unwrap(),
        vec!["chrome.exe".to_string(), "ms-teams.exe".to_string()]
    );
    os.world().set_mode = SetMode::Refused;
    assert_eq!(r.restore().unwrap(), Vec::<String>::new());
    assert!(r.pending());
    let kept = std::fs::read_to_string(&backup).unwrap();
    assert!(kept.contains("chrome.exe") && kept.contains("ms-teams.exe"));
    // recover after a crash with Windows still refusing: the file stays for the next start
    drop(r);
    let mut r2 = router(&os, &backup);
    r2.recover().unwrap();
    assert!(r2.pending());
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), kept);
    os.world().set_mode = SetMode::Works;
    let mut back = r2.restore().unwrap();
    back.sort();
    assert_eq!(
        back,
        vec!["chrome.exe".to_string(), "ms-teams.exe".to_string()]
    );
    assert_eq!(os.output("ms-teams.exe"), "{speakers}");
    assert!(!backup.exists());
}

#[test]
fn unwritable_backup_fails_only_for_a_playing_app() {
    let dir = TempDir::new();
    // the backup's folder is a file: no restore file can be written
    let blocker = dir.0.join("blocker");
    std::fs::write(&blocker, "").unwrap();
    let backup = blocker.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    os.world().sessions.clear();
    let mut r = router(&os, &backup);
    assert_eq!(
        r.route("CABLE Input", &["ms-teams.exe"]).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(os.world().sets, 0, "nothing moved without a record");
    assert!(!r.pending());
    os.world().sessions = vec![11];
    let err = r.route("CABLE Input", &["ms-teams.exe"]).unwrap_err();
    assert!(
        err.to_string()
            .contains("không ghi được file khôi phục thiết bị"),
        "{err}"
    );
    assert_eq!(os.world().sets, 0);
    assert_eq!(os.output("chrome.exe"), "");
}

#[test]
fn recorded_but_unmoved_app_is_tried_again() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    os.world().set_mode = SetMode::Partly;
    let mut r = router(&os, &backup);
    assert!(r.route("CABLE Input", &[]).is_err());
    assert!(r.pending());
    os.world().set_mode = SetMode::Works;
    assert_eq!(
        r.route("CABLE Input", &[]).unwrap(),
        vec!["chrome.exe".to_string()]
    );
    assert_eq!(os.output("chrome.exe"), "{cable}");
    // what it had before the first try is what goes back
    assert_eq!(r.restore().unwrap(), vec!["chrome.exe".to_string()]);
    assert_eq!(os.output("chrome.exe"), "");
    assert!(!backup.exists());

    // an `also` app recorded but not moved is tried again too
    let os = FakeOs::new();
    os.world().sessions.clear();
    os.world().set_mode = SetMode::Partly;
    let mut r = router(&os, &backup);
    assert_eq!(
        r.route("CABLE Input", &["ms-teams.exe"]).unwrap(),
        Vec::<String>::new()
    );
    assert!(r.pending());
    os.world().set_mode = SetMode::Works;
    assert_eq!(
        r.route("CABLE Input", &["ms-teams.exe"]).unwrap(),
        vec!["ms-teams.exe".to_string()]
    );
    assert_eq!(r.restore().unwrap(), vec!["ms-teams.exe".to_string()]);
    assert_eq!(os.output("ms-teams.exe"), "{speakers}");
}

#[test]
fn refused_restore_of_an_app_already_back_drops_the_record() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    let mut r = router(&os, &backup);
    r.route("CABLE Input", &[]).unwrap();
    // the user set it back by hand, and Windows now refuses the put-back
    os.world()
        .outputs
        .insert("chrome.exe".into(), String::new());
    os.world().set_mode = SetMode::Refused;
    assert_eq!(r.restore().unwrap(), vec!["chrome.exe".to_string()]);
    assert!(!r.pending());
    assert!(!backup.exists());
}

#[test]
fn delete_character_is_escaped_as_python_writes_it() {
    let dir = TempDir::new();
    let backup = dir.0.join(ROUTE_BACKUP);
    let os = FakeOs::new();
    let exe = format!("a{}.exe", char::from(0x7fu8));
    {
        let mut w = os.world();
        w.outputs.insert(exe.clone(), String::new());
        w.running.insert(exe.clone(), vec![51]);
        w.sessions = vec![51];
    }
    let mut r = router(&os, &backup);
    r.route("CABLE Input", &[]).unwrap();
    // json.dumps({"target": "{cable}", "saved": {"a\x7f.exe": ""}})
    let python = format!(
        r#"{{"target": "{{cable}}", "saved": {{"a{}u007f.exe": ""}}}}"#,
        char::from(92u8)
    );
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), python);
}
