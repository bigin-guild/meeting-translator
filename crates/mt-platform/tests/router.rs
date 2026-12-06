//! `Router` (`approute.AppRouter`) on a recording fake `RouteOs`: the ports of `test_app_router`, `test_mic_router`
//! and the router side of `test_mic_routing_kept_while_paused`. No test here asks the real Windows API anything;
//! backup files go to a fresh folder under the system temp folder, never to `%APPDATA%`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use mt_core::pyjson::{self, Json};
use mt_platform::process::{MEETING_APPS, Process};
use mt_platform::router::{
    self, AUDIO_POLICY_CONFIG, E_CONSOLE, E_MULTIMEDIA, Flow, GET_PERSISTED, IID_FACTORY_NEW,
    IID_FACTORY_OLD, MIC_ROUTE_BACKUP, MMDEVAPI_TOKEN, NEW_FACTORY_BUILD, ROUTE_BACKUP, RouteOs,
    Router, SET_PERSISTED, SET_ROLES,
};
use mt_platform::{AppRouter, PlatformError, Result};

const ME: u32 = 7;
const REFUSED: &str = "GetPersistedDefaultAudioEndpoint failed: HRESULT 0x80070057";

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mt-router-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        out.sort();
        out
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a `set_output` saw: the pid, the device, the flow, and what the backup held for that program then.
#[derive(Clone, Debug)]
struct Set {
    pid: u32,
    device: String,
    flow: Flow,
    backed_up: Option<String>,
}

#[derive(Default)]
struct World {
    supported: bool,
    // exe -> the device Windows keeps for it ("" the default device)
    outputs: BTreeMap<String, String>,
    // exe -> its running pids
    running: BTreeMap<String, Vec<u32>>,
    // pids with an audio session now
    sessions: Vec<u32>,
    endpoints: Vec<(String, String)>,
    refuse_get: Vec<String>,
    refuse_set: Vec<String>,
    backup: Option<PathBuf>,
    sets: Vec<Set>,
    flows: Vec<Flow>,
    calls: u32,
}

impl World {
    fn exe_of(&self, pid: u32) -> Option<String> {
        self.running
            .iter()
            .find(|(_, pids)| pids.contains(&pid))
            .map(|(e, _)| e.clone())
    }
}

#[derive(Clone)]
struct FakeOs(Arc<Mutex<World>>);

impl FakeOs {
    fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn saved_in(path: &Path) -> Option<Vec<(String, Json)>> {
    let text = std::fs::read_to_string(path).ok()?;
    let Json::Object(top) = pyjson::loads(&text).ok()? else {
        return None;
    };
    match pyjson::get(&top, "saved")? {
        Json::Object(saved) => Some(saved.clone()),
        _ => None,
    }
}

impl RouteOs for FakeOs {
    fn supported(&self) -> bool {
        self.world().supported
    }

    fn own_pid(&self) -> u32 {
        ME
    }

    fn processes(&self) -> Vec<Process> {
        let mut w = self.world();
        w.calls += 1;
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

    fn session_pids(&self, flow: Flow) -> Result<Vec<u32>> {
        let mut w = self.world();
        w.calls += 1;
        w.flows.push(flow);
        Ok(w.sessions.clone())
    }

    fn endpoints(&self, flow: Flow) -> Result<Vec<(String, String)>> {
        let mut w = self.world();
        w.calls += 1;
        w.flows.push(flow);
        Ok(w.endpoints.clone())
    }

    fn get_output(&self, pid: u32, flow: Flow) -> Result<String> {
        let mut w = self.world();
        w.calls += 1;
        w.flows.push(flow);
        let exe = w.exe_of(pid).expect("a running pid");
        if w.refuse_get.contains(&exe) {
            return Err(PlatformError::Failed(REFUSED.into()));
        }
        Ok(w.outputs.get(&exe).cloned().unwrap_or_default())
    }

    fn set_output(&mut self, pid: u32, device: &str, flow: Flow) -> Result<()> {
        let mut w = self.world();
        w.calls += 1;
        w.flows.push(flow);
        let exe = w.exe_of(pid).expect("a running pid");
        let backed_up =
            w.backup.as_deref().and_then(saved_in).and_then(|saved| {
                match pyjson::get(&saved, &exe) {
                    Some(Json::Str(s)) => Some(s.clone()),
                    _ => None,
                }
            });
        w.sets.push(Set {
            pid,
            device: device.to_string(),
            flow,
            backed_up,
        });
        if w.refuse_set.contains(&exe) {
            return Err(PlatformError::Failed(
                "SetPersistedDefaultAudioEndpoint failed: HRESULT 0x80070005".into(),
            ));
        }
        w.outputs.insert(exe, device.to_string());
        Ok(())
    }
}

fn s(v: &str) -> String {
    v.to_string()
}

fn map(items: &[(&str, &str)]) -> BTreeMap<String, String> {
    items.iter().map(|(k, v)| (s(k), s(v))).collect()
}

/// `\uXXXX` as `json.dumps` writes it (the backslash spelled by its code, so no editor turns it into the character).
fn esc(hex: &str) -> String {
    format!("{}u{hex}", char::from(92u8))
}

/// Chrome (11, 12), Teams (21) and Spotify (31) run, Chrome plays; Teams chose its speakers in its own settings.
fn listen_world(backup: &Path) -> FakeOs {
    FakeOs(Arc::new(Mutex::new(World {
        supported: true,
        outputs: map(&[
            ("chrome.exe", ""),
            ("ms-teams.exe", "{speakers}"),
            ("spotify.exe", ""),
            ("python.exe", ""),
        ]),
        running: [
            (s("chrome.exe"), vec![12, 11]),
            (s("ms-teams.exe"), vec![21]),
            (s("spotify.exe"), vec![31]),
            // our own exe under another pid, and our own pid
            (s("python.exe"), vec![ME, 8]),
        ]
        .into_iter()
        .collect(),
        sessions: vec![12, 11, ME, 8],
        endpoints: vec![
            (s("Speakers (Realtek)"), s("{speakers}")),
            (s("Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)"), s("{cable}")),
        ],
        backup: Some(backup.to_path_buf()),
        ..World::default()
    })))
}

fn listen_router(os: &FakeOs, backup: &Path) -> Router<FakeOs> {
    Router::new(
        os.clone(),
        Some(backup.to_path_buf()),
        "python.exe",
        Flow::Render,
        None,
    )
}

#[test]
fn routes_playing_and_running_apps_with_backup_first() {
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let os = listen_world(&backup);
    let mut r = listen_router(&os, &backup);
    assert!(r.supported());
    let sent = r
        .route("Hi-Fi Cable Input", &["ms-teams.exe", "zoom.exe"])
        .unwrap();
    assert_eq!(sent, vec![s("chrome.exe"), s("ms-teams.exe")]);
    {
        let w = os.world();
        assert_eq!(
            w.outputs,
            map(&[
                ("chrome.exe", "{cable}"),
                ("ms-teams.exe", "{cable}"),
                ("spotify.exe", ""),
                ("python.exe", ""),
            ])
        );
        assert!(!w.sets.is_empty());
        for set in &w.sets {
            let before = if set.pid == 21 { "{speakers}" } else { "" };
            assert_eq!(set.backed_up.as_deref(), Some(before), "{set:?}");
            assert_eq!(set.device, "{cable}");
            assert_eq!(set.flow, Flow::Render);
            assert!(set.pid != ME && set.pid != 8, "our own process moved");
        }
    }
    assert!(r.pending());
    let made = os.world().sets.len();
    assert_eq!(
        r.route("Hi-Fi Cable Input", &["ms-teams.exe"]).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        os.world().sets.len(),
        made,
        "an app already sent is not sent again"
    );
}

#[test]
fn recover_after_crash_puts_each_back() {
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let os = listen_world(&backup);
    let mut r = listen_router(&os, &backup);
    r.route("Hi-Fi Cable Input", &["ms-teams.exe"]).unwrap();
    drop(r); // a crash: nothing put back
    assert!(backup.exists());
    let mut r2 = listen_router(&os, &backup);
    r2.recover().unwrap();
    assert_eq!(
        os.world().outputs,
        map(&[
            ("chrome.exe", ""),
            ("ms-teams.exe", "{speakers}"),
            ("spotify.exe", ""),
            ("python.exe", ""),
        ])
    );
    assert!(!r2.pending());
    assert!(!backup.exists());
}

#[test]
fn app_not_running_is_restored_when_it_runs() {
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let os = listen_world(&backup);
    let mut r = listen_router(&os, &backup);
    assert_eq!(
        r.route("Hi-Fi Cable Input", &[]).unwrap(),
        vec![s("chrome.exe")]
    );
    {
        let mut w = os.world();
        w.running.remove("chrome.exe");
        w.sessions.retain(|p| *p != 11 && *p != 12);
    }
    assert_eq!(r.restore().unwrap(), Vec::<String>::new());
    assert!(r.pending());
    let kept = saved_in(&backup).expect("the backup is kept");
    assert_eq!(pyjson::get(&kept, "chrome.exe"), Some(&Json::Str(s(""))));
    os.world().running.insert(s("chrome.exe"), vec![13]);
    assert_eq!(r.restore().unwrap(), vec![s("chrome.exe")]);
    assert_eq!(os.world().outputs["chrome.exe"], "");
    assert!(!r.pending());
    assert!(!backup.exists());
}

#[test]
fn refused_apps_are_skipped_and_total_refusal_fails() {
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let os = listen_world(&backup);
    {
        let mut w = os.world();
        w.running.insert(s("zalo.exe"), vec![41]);
        w.outputs.insert(s("zalo.exe"), s(""));
        w.refuse_get.push(s("zalo.exe"));
    }
    let mut r = listen_router(&os, &backup);
    for _run in 0..2 {
        let sent = r
            .route("Hi-Fi Cable Input", &["zalo.exe", "ms-teams.exe"])
            .unwrap();
        assert_eq!(sent, vec![s("chrome.exe"), s("ms-teams.exe")]);
        assert_eq!(os.world().outputs["chrome.exe"], "{cable}");
        let saved = saved_in(&backup).unwrap();
        assert!(pyjson::get(&saved, "zalo.exe").is_none());
        let mut back = r.restore().unwrap();
        back.sort();
        assert_eq!(back, vec![s("chrome.exe"), s("ms-teams.exe")]);
        assert_eq!(os.world().outputs["chrome.exe"], "");
    }
    // the one program playing cannot be sent at all: the API does not work here
    os.world().sessions = vec![41];
    let err = r.route("Hi-Fi Cable Input", &[]).unwrap_err();
    assert_eq!(err, PlatformError::Failed(s(REFUSED)));
    assert!(!r.pending());
    assert!(!backup.exists());

    // a program whose every set_output fails is taken out of the backup again
    {
        let mut w = os.world();
        w.sessions = vec![31];
        w.refuse_set.push(s("spotify.exe"));
    }
    let err = r.route("Hi-Fi Cable Input", &[]).unwrap_err();
    assert!(
        err.to_string()
            .contains("SetPersistedDefaultAudioEndpoint failed")
    );
    assert!(!r.pending());
    assert!(!backup.exists());
}

fn mic_world(backup: &Path) -> FakeOs {
    FakeOs(Arc::new(Mutex::new(World {
        supported: true,
        outputs: map(&[
            ("ms-teams.exe", ""),
            ("chrome.exe", "{headset}"),
            ("obs64.exe", ""),
            ("python.exe", ""),
        ]),
        running: [
            (s("ms-teams.exe"), vec![21]),
            (s("chrome.exe"), vec![11]),
            (s("obs64.exe"), vec![51]),
            (s("python.exe"), vec![61]),
        ]
        .into_iter()
        .collect(),
        sessions: vec![],
        endpoints: vec![
            (s("Headset Microphone (Jabra)"), s("{headset}")),
            (s("CABLE Output (VB-Audio Virtual Cable)"), s("{cable}")),
            (s("Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)"), s("{hi-fi}")),
        ],
        backup: Some(backup.to_path_buf()),
        ..World::default()
    })))
}

fn meeting_apps() -> Vec<&'static str> {
    MEETING_APPS.iter().map(|(exe, _)| *exe).collect()
}

#[test]
fn mic_router_moves_only_meeting_apps() {
    let dir = TempDir::new();
    let backup = dir.file(MIC_ROUTE_BACKUP);
    let os = mic_world(&backup);
    let only = meeting_apps();
    let mut r = Router::new(
        os.clone(),
        Some(backup.clone()),
        "python.exe",
        Flow::Capture,
        Some(&only),
    );
    let mut sent = r
        .route(
            "CABLE Output (VB-Audio Virtual Cable)",
            &[
                "ms-teams.exe",
                "chrome.exe",
                "obs64.exe",
                "python.exe",
                "zoom.exe",
            ],
        )
        .unwrap();
    sent.sort();
    assert_eq!(sent, vec![s("chrome.exe"), s("ms-teams.exe")]);
    {
        let w = os.world();
        assert!(w.flows.iter().all(|f| *f == Flow::Capture), "{:?}", w.flows);
        assert_eq!(
            w.outputs,
            map(&[
                ("ms-teams.exe", "{cable}"),
                ("chrome.exe", "{cable}"),
                ("obs64.exe", ""),
                ("python.exe", ""),
            ])
        );
    }
    // Nói now plays into another cable: the apps already sent follow, what they had before is kept
    assert_eq!(
        r.route("Hi-Fi Cable Output", &["ms-teams.exe"]).unwrap(),
        Vec::<String>::new()
    );
    {
        let w = os.world();
        assert_eq!(w.outputs["ms-teams.exe"], "{hi-fi}");
        assert_eq!(w.outputs["chrome.exe"], "{hi-fi}");
        assert!(w.flows.iter().all(|f| *f == Flow::Capture));
    }
    let saved = saved_in(&backup).unwrap();
    assert_eq!(
        pyjson::get(&saved, "chrome.exe"),
        Some(&Json::Str(s("{headset}")))
    );
    assert_eq!(pyjson::get(&saved, "ms-teams.exe"), Some(&Json::Str(s(""))));
    drop(r);
    // a crash: the next start, with no `only` and another own exe, gives Chrome its headset back
    let mut r2 = Router::new(
        os.clone(),
        Some(backup.clone()),
        "mt.exe",
        Flow::Capture,
        None,
    );
    r2.recover().unwrap();
    assert_eq!(
        os.world().outputs,
        map(&[
            ("ms-teams.exe", ""),
            ("chrome.exe", "{headset}"),
            ("obs64.exe", ""),
            ("python.exe", ""),
        ])
    );
    assert!(!backup.exists());
    assert!(os.world().flows.iter().all(|f| *f == Flow::Capture));
}

#[test]
fn repeated_route_while_paused_keeps_apps_sent() {
    let dir = TempDir::new();
    let backup = dir.file(MIC_ROUTE_BACKUP);
    let os = mic_world(&backup);
    os.world().sessions = vec![21];
    let only = meeting_apps();
    let mut r = Router::new(
        os.clone(),
        Some(backup.clone()),
        "python.exe",
        Flow::Capture,
        Some(&only),
    );
    assert_eq!(
        r.route("CABLE Output", &["chrome.exe"]).unwrap(),
        vec![s("ms-teams.exe"), s("chrome.exe")]
    );
    let made = os.world().sets.len();
    for _poll in 0..5 {
        assert_eq!(
            r.route("CABLE Output", &["chrome.exe"]).unwrap(),
            Vec::<String>::new()
        );
        assert!(r.pending());
    }
    let w = os.world();
    assert_eq!(w.sets.len(), made, "no set_output while paused");
    assert_eq!(w.outputs["ms-teams.exe"], "{cable}");
    assert_eq!(w.outputs["chrome.exe"], "{cable}");
    assert!(backup.exists());
}

#[test]
fn backup_bytes_and_python_file_match() {
    assert_eq!(ROUTE_BACKUP, "route_restore.json");
    assert_eq!(MIC_ROUTE_BACKUP, "mic_route_restore.json");
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let os = listen_world(&backup);
    {
        let mut w = os.world();
        w.outputs
            .insert(s("ms-teams.exe"), s("{0.0.0.00000000}.{5a1b}"));
        w.outputs.insert(s("nhạc-việt.exe"), s("{speakers}"));
        w.outputs.insert(s("🎵.exe"), s(""));
        w.running.insert(s("nhạc-việt.exe"), vec![71]);
        w.running.insert(s("🎵.exe"), vec![81]);
        w.sessions = vec![12, 11, 21];
    }
    let mut r = listen_router(&os, &backup);
    let sent = r
        .route("Hi-Fi Cable Input", &["NHẠC-VIỆT.exe", "🎵.exe"])
        .unwrap();
    assert_eq!(
        sent,
        vec![
            s("chrome.exe"),
            s("ms-teams.exe"),
            s("nhạc-việt.exe"),
            s("🎵.exe")
        ]
    );
    // what Python's json.dumps({"target": …, "saved": …}) wrote for the same dict (ensure_ascii)
    let python = format!(
        r#"{{"target": "{{cable}}", "saved": {{"chrome.exe": "", "ms-teams.exe": "{{0.0.0.00000000}}.{{5a1b}}", "nh{}c-vi{}t.exe": "{{speakers}}", "{}{}.exe": ""}}}}"#,
        esc("1ea1"),
        esc("1ec7"),
        esc("d83c"),
        esc("dfb5")
    );
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), python);
    assert_eq!(dir.names(), vec![s(ROUTE_BACKUP)], "no temporary file left");
    drop(r);

    // a file the Python app left, its keys as Windows spells the exe
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let os = listen_world(&backup);
    {
        let mut w = os.world();
        w.outputs.insert(s("chrome.exe"), s("{cable}"));
        w.outputs.insert(s("ms-teams.exe"), s("{cable}"));
    }
    std::fs::write(
        &backup,
        r#"{"target": "{cable}", "saved": {"Chrome.EXE": "", "MS-Teams.exe": "{speakers}"}}"#,
    )
    .unwrap();
    let mut r = listen_router(&os, &backup);
    r.recover().unwrap();
    assert_eq!(os.world().outputs["chrome.exe"], "");
    assert_eq!(os.world().outputs["ms-teams.exe"], "{speakers}");
    assert!(!r.pending());
    assert!(!backup.exists());
}

#[test]
fn malformed_backup_restores_nothing() {
    for text in [
        "",
        "not json",
        "[]",
        r#""saved""#,
        r#"{"target": "{cable}", "saved": ["chrome.exe", ""]}"#,
        r#"{"target": "{cable}", "saved": null}"#,
        r#"{"target": "{cable}", "saved": {"chrome.exe": ["{x}"]}}"#,
        r#"{"target": "{cable}", "saved": {"chrome.exe": "", "#,
    ] {
        let dir = TempDir::new();
        let backup = dir.file(ROUTE_BACKUP);
        std::fs::write(&backup, text).unwrap();
        let os = listen_world(&backup);
        let mut r = listen_router(&os, &backup);
        r.recover().unwrap();
        assert!(os.world().sets.is_empty(), "{text:?}");
        assert!(!r.pending(), "{text:?}");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), text, "{text:?}");
    }

    // values as Python's str() reads them: None, True, 5
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    std::fs::write(
        &backup,
        r#"{"saved": {"chrome.exe": null, "ms-teams.exe": true, "spotify.exe": 5}}"#,
    )
    .unwrap();
    let os = listen_world(&backup);
    let mut r = listen_router(&os, &backup);
    r.recover().unwrap();
    let w = os.world();
    assert_eq!(w.outputs["chrome.exe"], "None");
    assert_eq!(w.outputs["ms-teams.exe"], "True");
    assert_eq!(w.outputs["spotify.exe"], "5");
    assert!(!backup.exists());
}

#[test]
fn unsupported_build_changes_nothing() {
    assert!(!router::supported_build(17133));
    assert!(router::supported_build(17134));
    assert!(router::supported_build(26300));
    let dir = TempDir::new();
    let backup = dir.file(ROUTE_BACKUP);
    let left = r#"{"target": "{cable}", "saved": {"chrome.exe": ""}}"#;
    std::fs::write(&backup, left).unwrap();
    let os = listen_world(&backup);
    os.world().supported = false;
    let mut r = listen_router(&os, &backup);
    assert!(!r.supported());
    let unsupported = PlatformError::Unsupported("AppRouter");
    assert_eq!(
        r.route("Hi-Fi Cable Input", &["ms-teams.exe"]),
        Err(unsupported.clone())
    );
    assert_eq!(r.restore(), Err(unsupported.clone()));
    assert_eq!(r.recover(), Err(unsupported));
    assert!(!r.pending());
    assert_eq!(os.world().calls, 0, "no OS call");
    assert_eq!(dir.names(), vec![s(ROUTE_BACKUP)]);
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), left);
}

fn guid(v: u128) -> String {
    let h = format!("{v:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

#[test]
fn api_constants_match_python() {
    // literals of mt/approute.py at python-baseline-2026-12-03
    assert_eq!(
        AUDIO_POLICY_CONFIG,
        "Windows.Media.Internal.AudioPolicyConfig"
    );
    assert_eq!(
        guid(IID_FACTORY_OLD),
        "2a59116d-6c4f-45e0-a74f-707e3fef9258"
    );
    assert_eq!(
        guid(IID_FACTORY_NEW),
        "ab3d4648-e242-459f-b02f-541c70306324"
    );
    assert_eq!(NEW_FACTORY_BUILD, 21390);
    assert_eq!(router::factory_iid(21389), IID_FACTORY_OLD);
    assert_eq!(router::factory_iid(21390), IID_FACTORY_NEW);
    assert_eq!((SET_PERSISTED, GET_PERSISTED), (25, 26));
    assert_eq!((E_CONSOLE, E_MULTIMEDIA), (0, 1));
    assert_eq!(SET_ROLES, [E_MULTIMEDIA, E_CONSOLE]);
    assert_eq!((Flow::Render.value(), Flow::Capture.value()), (0, 1));
    let b = char::from(92u8);
    assert_eq!(MMDEVAPI_TOKEN, format!("{b}{b}?{b}SWD#MMDEVAPI#"));
    assert_eq!(
        Flow::Render.devinterface(),
        "#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
    );
    assert_eq!(
        Flow::Capture.devinterface(),
        "#{2eef81be-33fa-4800-9670-1cd474972c3f}"
    );
    let id = "{0.0.0.00000000}.{5a1b2c3d-0000-4000-8000-000000000001}";
    let full = router::full_id(id, Flow::Render);
    assert_eq!(
        full,
        format!("{b}{b}?{b}SWD#MMDEVAPI#{id}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}")
    );
    assert_eq!(router::short_id(&full), id);
    assert_eq!(router::short_id(&router::full_id(id, Flow::Capture)), id);
    assert_eq!(router::short_id(""), "");
    assert_eq!(router::short_id(id), id);
}

#[test]
fn endpoint_id_finds_by_name_or_part() {
    let eps = vec![
        (s("Speakers (Realtek)"), s("{s}")),
        (s("CABLE Input (VB-Audio Virtual Cable)"), s("{c}")),
    ];
    assert_eq!(
        router::endpoint_id(&eps, "Speakers (Realtek)", Flow::Render).unwrap(),
        "{s}"
    );
    assert_eq!(
        router::endpoint_id(&eps, "cable input", Flow::Render).unwrap(),
        "{c}"
    );
    assert_eq!(
        router::endpoint_id(&eps, "AirPods", Flow::Render),
        Err(PlatformError::Failed(s(
            "không thấy thiết bị phát “AirPods”"
        )))
    );
    assert_eq!(
        router::endpoint_id(&eps, "AirPods", Flow::Capture),
        Err(PlatformError::Failed(s(
            "không thấy thiết bị thu “AirPods”"
        )))
    );
}
