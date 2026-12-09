//! The settings window (`mt_desktop::prefs`): its commands read and change the session's and the overlays' settings
//! and write only the keys they changed to a settings file in a temporary folder (never the user's). Hotkeys are
//! checked against a fake: nothing is ever registered for real.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mt_core::events::{Direction, Event};
use mt_core::hotkeys::{MOD_ALT, MOD_CONTROL, hotkey_problem};
use mt_core::pyjson::{self, Json};
use mt_core::settings::{self, Settings};
use mt_desktop::live::{Change, Deps, Live};
use mt_desktop::overlay::{Geo, OverlayView, Overlays, Surface};
use mt_desktop::prefs::Prefs;
use mt_desktop::runner::Runner;
use mt_engine::session::{Clock, OnEvent, Plan};
use mt_engine::soniox::speak::Live as LiveVoice;
use mt_platform::fake::{FakeAudio, FakeHotkeys};
use mt_platform::{Devices, Hotkeys};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;

const LISTEN: Direction = Direction::Listen;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("{}/../fixtures/{name}", env!("CARGO_MANIFEST_DIR")))
}

fn temp(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("mt-desktop-settings-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn file(p: &Path) -> Json {
    pyjson::loads(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn at<'a>(v: &'a Json, path: &[&str]) -> &'a Json {
    path.iter().fold(v, |v, k| match v {
        Json::Object(entries) => {
            pyjson::get(entries, k).unwrap_or_else(|| panic!("no {k} in {v:?}"))
        }
        other => panic!("not an object at {k}: {other:?}"),
    })
}

/// A window that remembers where it was put.
#[derive(Default)]
struct Window {
    geo: Mutex<Option<Geo>>,
    shown: Mutex<bool>,
}

impl Surface for Window {
    fn screen(&self) -> (i64, i64, f64) {
        (1920, 1080, 1.0)
    }
    fn show(&self) {
        *self.shown.lock().unwrap() = true;
    }
    fn hide(&self) {
        *self.shown.lock().unwrap() = false;
    }
    fn place(&self, geo: Geo) {
        *self.geo.lock().unwrap() = Some(geo);
    }
    fn geometry(&self) -> Option<Geo> {
        *self.geo.lock().unwrap()
    }
    fn take_mouse(&self, _on: bool) {}
    fn send(&self, _view: &OverlayView) {}
}

/// What each start of a direction was given.
#[derive(Clone)]
struct Start {
    dir: Direction,
    voice_name: String,
    terms: Option<Vec<String>>,
    live: Arc<Mutex<LiveVoice>>,
}

#[derive(Clone, Default)]
struct Runs(Arc<Mutex<Vec<Start>>>);

impl Runs {
    fn count(&self, dir: Direction) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.dir == dir)
            .count()
    }
    fn last(&self, dir: Direction) -> Start {
        self.0
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|s| s.dir == dir)
            .cloned()
            .expect("a start")
    }
}

/// A runner that only records: no audio, no network.
struct FakeRunner {
    runs: Runs,
    running: [bool; 2],
}

fn slot(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

impl Runner for FakeRunner {
    fn open(&mut self, _key: Option<String>, _on_event: OnEvent) -> Result<(), String> {
        Ok(())
    }
    fn start(&mut self, dir: Direction, plan: Plan) -> Result<(), String> {
        self.runs.0.lock().unwrap().push(Start {
            dir,
            voice_name: plan.voice_name.clone(),
            terms: plan.terms.clone(),
            live: plan.live.clone(),
        });
        self.running[slot(dir)] = true;
        Ok(())
    }
    fn stop(&mut self, dir: Direction) {
        self.running[slot(dir)] = false;
    }
    fn running(&self, dir: Direction) -> bool {
        self.running[slot(dir)]
    }
    fn ended(&self) -> bool {
        false
    }
    fn speaking(&self, _dir: Direction) -> bool {
        false
    }
    fn close(&mut self) {
        self.running = [false; 2];
    }
}

struct Rig {
    boxes: [Arc<Window>; 2],
    live: Live,
    overlays: Overlays,
    prefs: Prefs,
    hotkeys: FakeHotkeys,
    runs: Runs,
    changes: Arc<Mutex<usize>>,
    path: Option<PathBuf>,
}

fn clock() -> Clock {
    Arc::new(|| 0.0)
}

/// The app's parts over a settings file (`None`: the replay, nothing written), with fake devices, runner, windows
/// and hotkeys.
fn rig(path: Option<PathBuf>, with_hotkeys: bool) -> Rig {
    let cfg = path
        .as_deref()
        .map_or_else(Settings::default, |p| settings::load(p).unwrap());
    let runs = Runs::default();
    let audio = FakeAudio::new(Devices {
        mic: vec![
            "Micro (Fictional Audio)".into(),
            "CABLE Output (VB-Audio Virtual Cable)".into(),
        ],
        loopback: vec!["Loa (Fictional Audio) [Loopback]".into()],
        out: vec![
            "Loa (Fictional Audio)".into(),
            "CABLE Input (VB-Audio Virtual Cable)".into(),
        ],
    });
    let live = Live::new(
        Deps {
            mode: "real",
            audio: Arc::new(audio),
            runner: Box::new(FakeRunner {
                runs: runs.clone(),
                running: [false; 2],
            }),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| Some("fictional-key".into())),
            key_down: Arc::new(|_| false),
            clock: clock(),
            settings: cfg.clone(),
        },
        Arc::new(|_, _| {}),
        Arc::new(|_| {}),
    );
    let boxes = [Arc::new(Window::default()), Arc::new(Window::default())];
    let windows: [Arc<dyn Surface>; 2] = [boxes[0].clone(), boxes[1].clone()];
    let overlays = Overlays::new(&cfg, path.clone(), windows, clock());
    let hotkeys = FakeHotkeys::new();
    let changes: Arc<Mutex<usize>> = Arc::default();
    let counted = changes.clone();
    let prefs = Prefs::new(
        path.clone(),
        live.clone(),
        overlays.clone(),
        with_hotkeys.then(|| Arc::new(hotkeys.clone()) as Arc<dyn Hotkeys>),
        Arc::new(move || *counted.lock().unwrap() += 1),
    );
    Rig {
        boxes,
        live,
        overlays,
        prefs,
        hotkeys,
        runs,
        changes,
        path,
    }
}

fn copied(name: &str) -> PathBuf {
    let path = temp(name).join("settings.json");
    std::fs::copy(fixture("settings-window-before.json"), &path).unwrap();
    path
}

/// The commands as the webview calls them: through Tauri's IPC, on a mock app holding the rig's parts.
struct App {
    _app: tauri::App<MockRuntime>,
    window: tauri::WebviewWindow<MockRuntime>,
}

impl App {
    fn new(r: &Rig) -> App {
        let app = mock_builder()
            .manage(r.live.clone())
            .manage(r.overlays.clone())
            .manage(r.prefs.clone())
            .invoke_handler(mt_desktop::commands::handler())
            .build(mock_context(noop_assets()))
            .expect("a mock app");
        let window = tauri::WebviewWindowBuilder::new(&app, "settings", Default::default())
            .build()
            .expect("a webview");
        App { _app: app, window }
    }

    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "http://tauri.localhost".parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().expect("a JSON answer"))
    }

    fn ok(&self, cmd: &str, args: Value) -> Value {
        self.invoke(cmd, args.clone())
            .unwrap_or_else(|e| panic!("{cmd} {args}: {e}"))
    }
}

#[test]
fn commands_keep_every_unknown_field() {
    let path = copied("unknown");
    let r = rig(Some(path.clone()), true);
    let app = App::new(&r);
    let view = app.ok("settings_view", json!({}));
    assert_eq!(view["settings"]["tts_speed"], json!(1.1));
    assert_eq!(view["settings"]["listen"]["source"], json!("system"));
    assert_eq!(view["profiles"][0]["name"], json!("Họp nội bộ"));

    app.ok("settings_set", json!({"key": "tts_speed", "value": 1.234}));
    app.ok(
        "settings_set",
        json!({"key": "listen.input_volume", "value": 1.5}),
    );
    app.ok(
        "settings_set",
        json!({"key": "listen_overlay.font_size", "value": 26}),
    );
    app.ok(
        "settings_set",
        json!({"key": "terms", "value": "Acme, rent roll"}),
    );
    let answer = app.ok(
        "settings_hotkey",
        json!({"key": "run_hotkey", "mods": MOD_CONTROL | MOD_ALT, "vk": 0x52}),
    );
    assert_eq!(answer["saved"], json!(true), "{answer}");
    app.ok(
        "session_set",
        json!({"change": {"dir": "listen", "key": "dst", "value": "ja"}}),
    );
    // the file after the single-key writes: every key the window did not change is as it was, unknown ones too
    let v = file(&path);
    assert_eq!(at(&v, &["tts_speed"]), &Json::Float(1.23));
    assert_eq!(at(&v, &["listen", "input_volume"]), &Json::Float(1.5));
    assert_eq!(at(&v, &["listen", "dst"]), &Json::Str("ja".into()));
    assert_eq!(at(&v, &["listen_overlay", "font_size"]), &Json::Int(26));
    assert_eq!(at(&v, &["terms"]), &Json::Str("Acme, rent roll".into()));
    assert_eq!(at(&v, &["run_hotkey"]), &Json::Str("Ctrl+Alt+R".into()));
    assert!(
        pyjson::get(
            match &v {
                Json::Object(e) => e,
                _ => unreachable!(),
            },
            "catch_up"
        )
        .is_none(),
        "no key the window did not change is added"
    );

    app.ok(
        "profile_save",
        json!({"name": "Khách hàng", "overwrite": false}),
    );
    app.ok("profile_use", json!({"name": "Họp nội bộ"}));
    let v = file(&path);
    for (keys, want) in [
        (
            &["future_flag"][..],
            pyjson::loads("{\"a\": 1, \"b\": [true, null, 2.5]}").unwrap(),
        ),
        (
            &["listen", "glow"][..],
            Json::Str("kept by the app that wrote it".into()),
        ),
        (
            &["listen_overlay", "glow"][..],
            Json::Str("kept by the app that wrote it".into()),
        ),
        (
            &["speak", "legacy_x"][..],
            pyjson::loads("[1, 2, 3]").unwrap(),
        ),
        (
            &["profiles", "Họp nội bộ", "extra"][..],
            Json::Str("a key of a newer version".into()),
        ),
        (&["current_profile"][..], Json::Str("Họp nội bộ".into())),
        (&["run_hotkey"][..], Json::Str("Ctrl+Alt+R".into())),
        (&["listen", "src"][..], Json::Str("en".into())),
        (
            &["listen_overlay", "layout"][..],
            Json::Str("paragraph".into()),
        ),
        (
            &["profiles", "Khách hàng", "tts_speed"][..],
            Json::Float(1.23),
        ),
    ] {
        assert_eq!(at(&v, keys), &want, "{keys:?}");
    }
    let written = std::fs::read_to_string(&path).unwrap();
    let expected = std::fs::read_to_string(fixture("settings-window-after.json")).unwrap();
    assert_eq!(lf(&written), lf(&expected), "the file the commands leave");
    assert!(
        *r.changes.lock().unwrap() >= 8,
        "each change told the other window"
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn values_are_checked_clamped_and_applied() {
    let path = copied("checked");
    let r = rig(Some(path.clone()), false);
    let before = std::fs::read(&path).unwrap();
    for (key, value) in [
        ("nope", json!(1)),
        ("profiles", json!({})),
        ("current_profile", json!("x")),
        ("compact_x", json!(5)),
        ("listen.enabled", json!(false)),
        ("tts_speed", json!("fast")),
        ("voice_per_speaker", json!(1)),
        ("listen_overlay.layout", json!("grid")),
        ("listen_overlay.font_size", json!(true)),
        ("speak_overlay.show_speaker", json!(true)),
        ("sideways_overlay.font_size", json!(20)),
        ("summary_provider", json!("acme")),
        ("listen.input_volume", json!(null)),
    ] {
        r.prefs
            .set(key, &value)
            .expect_err(&format!("{key} = {value} refused"));
    }
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "nothing refused is written"
    );

    for (key, value) in [
        ("tts_speed", json!(5)),
        ("speak_tts_speed", json!(0.1)),
        ("listen.input_volume", json!(0)),
        ("speak.voice_volume", json!(2.5)),
        ("catch_up", json!(1.234)),
        ("listen_overlay.font_size", json!(99)),
        ("listen_overlay.opacity", json!(0.456)),
        ("listen_overlay.rows", json!(-3)),
        ("speak_overlay.history", json!(1e300)),
        ("hide_after_s", json!(7.6)),
        ("summary_model", json!("  some-model  ")),
    ] {
        r.prefs.set(key, &value).unwrap();
    }
    let s = r.live.settings();
    assert_eq!(s.tts_speed, 1.3);
    assert_eq!(s.speak_tts_speed, 0.7);
    assert_eq!(s.listen.input_volume, 0.2);
    assert_eq!(s.speak.voice_volume, 2.0);
    assert_eq!(s.catch_up, 1.23);
    assert_eq!(s.hide_after_s, 7.0, "whole seconds, as the Python spinbox");
    assert_eq!(s.summary_model, "some-model");
    let o = r.overlays.config(LISTEN);
    assert_eq!((o.font_size, o.opacity, o.rows), (48, 0.46, 1));
    assert_eq!(r.overlays.config(Direction::Speak).history, 10);
    let v = file(&path);
    assert_eq!(at(&v, &["tts_speed"]), &Json::Float(1.3));
    assert_eq!(at(&v, &["listen_overlay", "font_size"]), &Json::Int(48));
    assert_eq!(at(&v, &["speak_overlay", "history"]), &Json::Int(10));
    assert_eq!(at(&v, &["hide_after_s"]), &Json::Float(7.0));

    // the overlay draws with the new values
    r.prefs
        .set("listen_overlay.layout", &json!("paragraph"))
        .unwrap();
    let view = r.overlays.view(LISTEN);
    assert_eq!(view.layout, "paragraph");
    assert_eq!(view.opacity, 0.46);
    assert!(view.font_px > 50.0, "{}", view.font_px);
    assert_eq!(
        r.prefs.view().settings["listen_overlay"]["layout"],
        json!("paragraph")
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn voices_are_checked_and_reach_the_running_session() {
    let path = copied("voices");
    let r = rig(Some(path.clone()), false);
    r.prefs.set("voice_name", &json!("  ")).unwrap();
    assert_eq!(
        r.live.settings().voice_name,
        "Adrian",
        "empty keeps the old voice"
    );
    let err = r
        .prefs
        .set("speak_voice_name", &json!("Maya, Owen"))
        .unwrap_err();
    assert_eq!(
        err,
        "Giọng nói chỉ dùng một giọng: hãy nhập một tên hoặc một ID."
    );
    let err = r
        .prefs
        .set("voice_name", &json!("Daniel, Nobody"))
        .unwrap_err();
    assert!(
        err.starts_with("Không có giọng “Nobody”. Dùng tên sẵn có (")
            && err.ends_with("…) hoặc ID giọng đã clone."),
        "{err}"
    );
    assert_eq!(r.live.settings().voice_name, "Adrian");

    r.live.start().unwrap();
    assert_eq!(r.runs.count(LISTEN), 1);
    let voice = r.runs.last(LISTEN).live;
    r.prefs.set("tts_speed", &json!(1.2)).unwrap();
    r.prefs.set("voice_per_speaker", &json!(true)).unwrap();
    r.prefs.set("voice_by_gender", &json!(true)).unwrap();
    r.prefs.set("overlap_voices", &json!(true)).unwrap();
    {
        let v = voice.lock().unwrap();
        assert_eq!(
            (
                v.tts_speed,
                v.voice_per_speaker,
                v.voice_by_gender,
                v.overlap
            ),
            (1.2, true, true, true),
            "the running voice took them at once"
        );
    }
    assert_eq!(r.runs.count(LISTEN), 1, "no restart for those");

    r.prefs.set("terms", &json!("Acme\nrent roll")).unwrap();
    assert_eq!(
        r.runs.count(LISTEN),
        2,
        "keywords restart the running direction"
    );
    assert_eq!(
        r.runs.last(LISTEN).terms,
        Some(vec!["Acme".to_string(), "rent roll".to_string()])
    );
    r.prefs.set("voice_name", &json!("Daniel, Maya")).unwrap();
    assert_eq!(r.runs.count(LISTEN), 3);
    assert_eq!(r.runs.last(LISTEN).voice_name, "Daniel, Maya");
    r.prefs
        .set("listen.source", &json!("app:ms-teams.exe"))
        .unwrap();
    assert_eq!(
        r.runs.count(LISTEN),
        4,
        "a device goes through the card's path"
    );
    assert_eq!(r.live.config().listen.source, "app:ms-teams.exe");
    assert_eq!(
        at(&file(&path), &["listen", "source"]),
        &Json::Str("app:ms-teams.exe".into())
    );
    r.live.stop();
    r.live.shutdown();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn hotkeys_are_set_cleared_and_checked_for_clashes() {
    let path = copied("hotkeys");
    let r = rig(Some(path.clone()), true);
    let ca = MOD_CONTROL | MOD_ALT;
    let a = r.prefs.hotkey("run_hotkey", ca, 0x52).unwrap();
    assert!(a.saved && !a.error, "{}", a.message);
    assert_eq!(a.message, "Đã đặt Ctrl+Alt+R.");
    assert_eq!(r.live.settings().run_hotkey, "Ctrl+Alt+R");
    assert_eq!(
        at(&file(&path), &["run_hotkey"]),
        &Json::Str("Ctrl+Alt+R".into())
    );
    assert!(
        !r.hotkeys.press("Ctrl+Alt+R"),
        "the trial registration was dropped"
    );

    let before = std::fs::read(&path).unwrap();
    for (key, mods, vk, message) in [
        (
            "pause_hotkey",
            ca,
            0x52,
            "Ctrl+Alt+R đang dùng cho “Bắt đầu / dừng”.".to_string(),
        ),
        (
            "pause_hotkey",
            ca,
            0x56,
            "Ctrl+Alt+V đang dùng cho việc khác của app.".to_string(),
        ),
        (
            "pause_hotkey",
            ca,
            0x26,
            "Ctrl+Alt+Up đang dùng cho việc khác của app.".to_string(),
        ),
        (
            "pause_hotkey",
            0,
            0x52,
            hotkey_problem("R").unwrap().to_string(),
        ),
        (
            "pause_hotkey",
            ca,
            0xFF,
            "Không dùng được phím này làm phím tắt.".to_string(),
        ),
    ] {
        let a = r.prefs.hotkey(key, mods, vk).unwrap();
        assert!(!a.saved && a.error, "{mods} {vk}");
        assert_eq!(a.message, message);
    }
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "a clash is not saved"
    );
    assert_eq!(r.live.settings().pause_hotkey, "Ctrl+Alt+P");

    let a = r.prefs.hotkey("notes_hotkey", 0, 0x2E).unwrap();
    assert!(a.saved && !a.error);
    assert_eq!(a.message, "Đã tắt phím “Ghi chú”.");
    assert_eq!(r.live.settings().notes_hotkey, "");
    let a = r.prefs.hotkey("lang2_hotkey", 0, 0x08).unwrap();
    assert_eq!(a.message, "Đã tắt phím “Đổi ngôn ngữ nói 2”.");

    r.hotkeys.take("Ctrl+Alt+F9");
    let a = r.prefs.hotkey("notes_hotkey", ca, 0x78).unwrap();
    assert!(a.saved && a.error);
    assert_eq!(
        a.message,
        "Ctrl+Alt+F9 đang bị app khác (hoặc Windows) dùng: chọn phím khác."
    );
    assert_eq!(r.live.settings().notes_hotkey, "Ctrl+Alt+F9");

    r.prefs.hotkey("nope_hotkey", ca, 0x52).unwrap_err();
    r.prefs.hotkey("hotkeys", ca, 0x52).unwrap_err();

    // the replay: no hotkeys to try, nothing registered, nothing written
    let replay = rig(None, false);
    let a = replay.prefs.hotkey("edit_hotkey", ca, 0x4B).unwrap();
    assert_eq!(a.message, "Đã đặt Ctrl+Alt+K.");
    assert_eq!(replay.live.settings().edit_hotkey, "Ctrl+Alt+K");
    let rows = replay.prefs.view().hotkeys;
    let fixed: Vec<&str> = rows
        .iter()
        .filter(|h| h.fixed)
        .map(|h| h.spec.as_str())
        .collect();
    assert_eq!(fixed, ["Ctrl+Alt+V", "Ctrl+Alt+C", "Ctrl+Alt+Up / Down"]);
    assert_eq!(rows.len(), 11);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn profiles_are_saved_used_and_deleted_like_python() {
    let path = copied("profiles");
    let r = rig(Some(path.clone()), false);
    r.prefs.set("tts_speed", &json!(1.2)).unwrap();
    r.prefs.set("listen_overlay.preset", &json!("top")).unwrap();
    r.live
        .set(&Change {
            dir: "listen".into(),
            key: "src".into(),
            value: json!("ja"),
        })
        .unwrap();
    r.prefs
        .hotkey("run_hotkey", MOD_CONTROL | MOD_ALT, 0x52)
        .unwrap();

    r.prefs.save_profile("Nhật", false).unwrap();
    let saved = r.live.settings();
    assert_eq!(saved.current_profile, "Nhật");
    let data = pyjson::get(&saved.profiles, "Nhật")
        .expect("the profile")
        .clone();
    assert_eq!(at(&data, &["tts_speed"]), &Json::Float(1.2));
    assert_eq!(at(&data, &["listen", "src"]), &Json::Str("ja".into()));
    assert_eq!(
        at(&data, &["listen_overlay", "preset"]),
        &Json::Str("top".into())
    );
    let Json::Object(entries) = &data else {
        panic!("an object")
    };
    for key in settings::APP_WIDE {
        assert!(pyjson::get(entries, key).is_none(), "{key} is app-wide");
    }
    assert_eq!(
        r.prefs.save_profile("Nhật", false).unwrap_err(),
        "Đã có hồ sơ “Nhật”."
    );
    r.prefs.save_profile("Nhật", true).unwrap();
    r.prefs.save_profile("   ", false).unwrap_err();
    let names: Vec<String> = r
        .prefs
        .view()
        .profiles
        .iter()
        .map(|p| p.name.clone())
        .collect();
    assert_eq!(names, ["Họp nội bộ", "Nhật"], "sorted like Python");

    r.prefs.set("tts_speed", &json!(1.0)).unwrap();
    r.prefs
        .set("listen_overlay.preset", &json!("bottom"))
        .unwrap();
    r.prefs
        .hotkey("run_hotkey", MOD_CONTROL | MOD_ALT, 0x54)
        .unwrap();
    r.prefs.use_profile("Nhật").unwrap();
    let s = r.live.settings();
    assert_eq!((s.tts_speed, s.listen.src.as_str()), (1.2, "ja"));
    assert_eq!(s.run_hotkey, "Ctrl+Alt+T", "app-wide settings stay");
    assert_eq!(s.current_profile, "Nhật");
    assert_eq!(r.live.config().listen.src, "ja");
    assert_eq!(r.overlays.config(LISTEN).preset, "top");
    let v = file(&path);
    assert_eq!(at(&v, &["tts_speed"]), &Json::Float(1.2));
    assert_eq!(
        at(&v, &["listen_overlay", "preset"]),
        &Json::Str("top".into())
    );
    assert_eq!(at(&v, &["current_profile"]), &Json::Str("Nhật".into()));

    // a profile that is not an object: an error, nothing changed
    let mut text = std::fs::read_to_string(&path).unwrap();
    text = text.replacen("\"profiles\": {", "\"profiles\": {\"Hỏng\": \"text\", ", 1);
    std::fs::write(&path, &text).unwrap();
    let r = rig(Some(path.clone()), false);
    let before = r.live.settings();
    let err = r.prefs.use_profile("Hỏng").unwrap_err();
    assert!(err.contains("Hỏng"), "{err}");
    assert_eq!(r.live.settings(), before);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    r.prefs.use_profile("missing").unwrap_err();

    r.live.start().unwrap();
    assert_eq!(
        r.prefs.use_profile("Họp nội bộ").unwrap_err(),
        "Dừng dịch trước khi đổi hồ sơ."
    );
    r.live.stop();

    r.prefs.delete_profile("Nhật").unwrap();
    let s = r.live.settings();
    assert_eq!(s.current_profile, "", "the profile in use is gone");
    assert_eq!(s.tts_speed, 1.2, "the settings stay");
    assert!(pyjson::get(&s.profiles, "Nhật").is_none());
    r.prefs.delete_profile("Nhật").unwrap_err();
    r.prefs.use_profile("Họp nội bộ").unwrap();
    r.prefs.use_profile("").unwrap();
    assert_eq!(r.live.settings().current_profile, "");
    assert_eq!(
        at(&file(&path), &["current_profile"]),
        &Json::Str(String::new())
    );
    r.live.shutdown();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn card_choices_are_saved_and_the_replay_saves_nothing() {
    let path = copied("cards");
    let r = rig(Some(path.clone()), false);
    let app = App::new(&r);
    app.ok(
        "session_set",
        json!({"change": {"dir": "speak", "key": "enabled", "value": true}}),
    );
    app.ok(
        "session_set",
        json!({"change": {"dir": "listen", "key": "captions", "value": false}}),
    );
    let v = file(&path);
    assert_eq!(at(&v, &["speak", "enabled"]), &Json::Bool(true));
    assert_eq!(at(&v, &["listen", "captions"]), &Json::Bool(false));
    assert_eq!(
        at(&v, &["speak", "legacy_x"]),
        &pyjson::loads("[1, 2, 3]").unwrap()
    );
    app.invoke(
        "session_set",
        json!({"change": {"dir": "listen", "key": "nope", "value": 1}}),
    )
    .expect_err("refused by the card");

    // a broken file is never overwritten; the command says so
    std::fs::write(&path, "{broken").unwrap();
    let err = app
        .invoke("settings_set", json!({"key": "catch_up", "value": 1.3}))
        .expect_err("not saved");
    assert!(err.to_string().contains("Không lưu được"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{broken");

    // the replay: no file at all
    let dir = temp("replay");
    let replay = rig(None, false);
    let app = App::new(&replay);
    app.ok("settings_set", json!({"key": "catch_up", "value": 1.3}));
    app.ok(
        "session_set",
        json!({"change": {"dir": "listen", "key": "dst", "value": "ja"}}),
    );
    app.ok("profile_save", json!({"name": "Thử", "overwrite": false}));
    assert_eq!(replay.live.settings().catch_up, 1.3);
    assert!(replay.path.is_none());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn caption_settings_and_edit_mode_keep_each_other() {
    let path = copied("editing");
    let r = rig(Some(path.clone()), false);
    // a preset picked while the boxes are being placed is not taken for a drag on Enter
    r.overlays.edit(true).unwrap();
    r.prefs.set("listen_overlay.preset", &json!("top")).unwrap();
    r.overlays.edit(false).unwrap();
    assert_eq!(r.overlays.config(LISTEN).preset, "top");
    assert_eq!(
        at(&file(&path), &["listen_overlay", "preset"]),
        &Json::Str("top".into())
    );

    // a drag not saved yet stays where it was dragged when another setting changes, and Enter saves it
    r.overlays.edit(true).unwrap();
    r.boxes[0].place((100, 120, 900, 190));
    r.prefs.set("listen_overlay.font_size", &json!(30)).unwrap();
    // where it was dragged: the same left and bottom edges, as tall as its rows in the new size
    let (x, y, _, h) = r.boxes[0].geometry().expect("placed");
    assert_eq!((x, y + h), (100, 310));
    r.overlays.edit(false).unwrap();
    let o = r.overlays.config(LISTEN);
    assert_eq!(
        (o.preset.as_str(), o.x, o.y + o.h, o.font_size),
        ("custom", 100, 310, 30)
    );

    // rows picked while a drag is not saved yet: the dragged box gets that many rows, kept on Enter
    r.overlays.edit(true).unwrap();
    r.boxes[0].place((200, 300, 900, 190));
    r.prefs.set("listen_overlay.rows", &json!(6)).unwrap();
    r.overlays.edit(false).unwrap();
    let o = r.overlays.config(LISTEN);
    assert_eq!((o.preset.as_str(), o.x, o.rows), ("custom", 200, 6));
    assert_eq!(at(&file(&path), &["listen_overlay", "rows"]), &Json::Int(6));

    // a profile used while placing: its places, not a drag
    r.overlays.edit(true).unwrap();
    r.prefs.use_profile("Họp nội bộ").unwrap();
    r.overlays.edit(false).unwrap();
    assert_eq!(r.overlays.config(LISTEN).preset, "bottom");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn every_save_tells_the_windows_and_a_card_takes_effect_when_the_file_cannot_be_written() {
    let path = copied("told");
    let r = rig(Some(path.clone()), false);
    let app = App::new(&r);
    // the overlay's own saves (its layout, a drag) reach the settings window too
    let before = *r.changes.lock().unwrap();
    r.overlays.set_layout("listen", "sentences").unwrap();
    assert!(
        *r.changes.lock().unwrap() > before,
        "layout from the overlay"
    );
    let before = *r.changes.lock().unwrap();
    r.overlays.edit(true).unwrap();
    r.boxes[0].place((40, 50, 900, 300));
    r.overlays.edit(false).unwrap();
    assert!(*r.changes.lock().unwrap() > before, "a drag saved");
    assert_eq!(
        r.prefs.view().settings["listen_overlay"]["preset"],
        json!("custom")
    );

    // Speak's mode keeps the one to go back to
    app.ok(
        "session_set",
        json!({"change": {"dir": "speak", "key": "mode", "value": "key"}}),
    );
    app.ok(
        "session_set",
        json!({"change": {"dir": "speak", "key": "mode", "value": "real"}}),
    );
    let v = file(&path);
    assert_eq!(at(&v, &["speak", "mode"]), &Json::Str("real".into()));
    assert_eq!(at(&v, &["speak", "last_mode"]), &Json::Str("key".into()));

    // the caption switch hides the box even when the file cannot be saved, and says it was not saved
    r.overlays.feed(LISTEN, &Event::Dst("Chào. ".into()));
    r.overlays.tick();
    assert!(*r.boxes[0].shown.lock().unwrap(), "shown with a caption");
    std::fs::write(&path, "{broken").unwrap();
    let err = app
        .invoke(
            "session_set",
            json!({"change": {"dir": "listen", "key": "captions", "value": false}}),
        )
        .expect_err("not saved");
    assert!(err.to_string().contains("Không lưu được"), "{err}");
    r.overlays.tick();
    assert!(!*r.boxes[0].shown.lock().unwrap(), "hidden all the same");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
