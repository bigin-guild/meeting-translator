//! A canary key through every outcome of the key commands, called as the webview calls them (Tauri's IPC on a mock
//! app): it never comes back in an answer or an error, in an event, in the JSONL log, in a `Debug`, or in what the
//! key service tells stderr.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use mt_desktop::keys::{Checker, KeyRing, Keys, Warn};
use mt_desktop::log::AppLog;
use mt_engine::ApiKey;
use mt_engine::key_check::{Verdict, Why};
use mt_platform::fake::FakeKeyStore;
use mt_platform::{KeyStore, PlatformError};
use serde_json::{Value, json};
use tauri::Listener;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;

const CANARY: &str = "CANARYk3y9QzX";

struct ByPrefix;

impl Checker for ByPrefix {
    fn check(&self, _name: &str, key: &ApiKey) -> Verdict {
        let k = key.expose();
        if k.starts_with("good-") {
            Verdict::Valid
        } else if k.starts_with("bad-") {
            Verdict::Rejected
        } else if k.starts_with("slow-") {
            Verdict::Unreachable(Why::Timeout)
        } else {
            Verdict::Unreachable(Why::Status(500))
        }
    }
}

/// A store whose writes fail for one name.
struct NoWrite(FakeKeyStore);

impl KeyStore for NoWrite {
    fn get(&self, name: &str) -> mt_platform::Result<Option<String>> {
        self.0.get(name)
    }

    fn put(&self, name: &str, value: &str) -> mt_platform::Result<()> {
        if name == "GEMINI_API_KEY" {
            return Err(PlatformError::Failed(format!("CredWriteW: {value}")));
        }
        self.0.put(name, value)
    }
}

#[test]
fn a_canary_key_never_reaches_results_events_logs_or_debug() {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "mt-keys-leak-{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();

    let told: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = told.clone();
    let warn: Warn = Arc::new(move |line: &str| seen.lock().unwrap().push(line.to_string()));
    let store = FakeKeyStore::new();
    let ring = KeyRing::default();
    let keys = Keys::new(
        Arc::new(NoWrite(store.clone())),
        Arc::new(ByPrefix),
        ring.clone(),
        true,
        warn,
    );

    let app = mock_builder()
        .manage(keys.clone())
        .invoke_handler(mt_desktop::commands::handler())
        .build(mock_context(noop_assets()))
        .expect("a mock app");
    let events: Arc<Mutex<Vec<String>>> = Arc::default();
    for name in [
        mt_desktop::bridge::EVENT,
        mt_desktop::live::LIVE_EVENT,
        mt_desktop::prefs::SETTINGS_EVENT,
    ] {
        let events = events.clone();
        app.listen_any(name, move |e| {
            events.lock().unwrap().push(e.payload().to_string())
        });
    }
    // the bridge's sink with its JSONL log, as the app has it while keys are typed
    let _sink = mt_desktop::bridge::sink(app.handle().clone(), Some(AppLog::new(&dir)));
    let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("a webview");
    let invoke = |cmd: &str, args: Value| -> Result<Value, Value> {
        get_ipc_response(
            &window,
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
    };

    let long = format!("good-{CANARY}{}", "x".repeat(2600));
    let tries = [
        ("SONIOX_API_KEY", format!("good-{CANARY}")),
        ("SONIOX_API_KEY", format!("bad-{CANARY}")),
        ("SONIOX_API_KEY", format!("slow-{CANARY}")),
        ("OPENAI_API_KEY", format!("down-{CANARY}")),
        ("GEMINI_API_KEY", format!("good-{CANARY}")),
        ("SONIOX_API_KEY", format!("good-{CANARY}\0")),
        ("SONIOX_API_KEY", long),
        (
            "SONIOX_API_KEY",
            format!("  {CANARY}  ").replace(CANARY, ""),
        ),
        (CANARY, format!("good-{CANARY}")),
    ];
    let mut answers = Vec::new();
    for (name, key) in &tries {
        answers.push(invoke("key_check", json!({"name": name, "key": key})));
    }
    answers.push(invoke("key_status", json!({})));
    assert!(answers[0].is_ok(), "{:?}", answers[0]);
    assert!(answers[1].is_ok(), "{:?}", answers[1]);
    for (i, a) in answers.iter().enumerate().skip(2).take(7) {
        assert!(a.is_err(), "try {i}: {a:?}");
    }
    assert_eq!(answers[9].as_ref().unwrap()["first_run"], json!(true));

    for (i, a) in answers.iter().enumerate() {
        let text = match a {
            Ok(v) | Err(v) => v.to_string(),
        };
        assert!(!text.contains(CANARY), "answer {i}: {text}");
    }
    let events = events.lock().unwrap();
    assert!(events.iter().all(|e| !e.contains(CANARY)), "{events:?}");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default();
        assert!(!text.contains(CANARY), "log: {text}");
    }
    let told = told.lock().unwrap().join("\n");
    assert!(!told.is_empty(), "the failures are told");
    assert!(!told.contains(CANARY), "stderr: {told}");
    for debug in [
        format!("{keys:?}"),
        format!("{ring:?}"),
        format!("{store:?}"),
    ] {
        assert!(!debug.contains(CANARY), "{debug}");
    }
    assert_eq!(
        store.get("SONIOX_API_KEY").unwrap(),
        Some(format!("good-{CANARY}"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}
