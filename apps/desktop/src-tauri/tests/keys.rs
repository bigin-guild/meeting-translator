//! The API keys of the desktop app (`mt_desktop::keys`): read at start-up (`.env`, then the secret store, F-52),
//! checked before they are saved, never shown back. A fake store and a fake checker only: no Credential Manager, no
//! network, no real `.env`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use mt_desktop::keys::{
    BAD_KEY, Checked, Checker, EMPTY_KEY, KeyRing, KeyStatus, Keys, STORE_FAILED, Warn, start_up,
    unreachable_text,
};
use mt_engine::ApiKey;
use mt_engine::key_check::{Verdict, Why};
use mt_platform::fake::FakeKeyStore;
use mt_platform::{KEYS, KeyStore, PlatformError};

/// Answers by the key's prefix: `good-` valid, `bad-` rejected, `down-` unreachable; counts the calls.
#[derive(Default)]
struct FakeChecker {
    calls: Mutex<Vec<String>>,
}

impl Checker for FakeChecker {
    fn check(&self, name: &str, key: &ApiKey) -> Verdict {
        self.calls.lock().unwrap().push(name.to_string());
        let k = key.expose();
        if k.starts_with("good-") {
            Verdict::Valid
        } else if k.starts_with("bad-") {
            Verdict::Rejected
        } else {
            Verdict::Unreachable(Why::Timeout)
        }
    }
}

/// A store over a fake one whose reads or writes fail for some names, recording the names read.
struct FlakyStore {
    inner: FakeKeyStore,
    fail_get: Vec<&'static str>,
    fail_put: bool,
    unsupported: bool,
    read: Mutex<Vec<String>>,
}

impl FlakyStore {
    fn new(inner: FakeKeyStore) -> FlakyStore {
        FlakyStore {
            inner,
            fail_get: vec![],
            fail_put: false,
            unsupported: false,
            read: Mutex::default(),
        }
    }
}

impl KeyStore for FlakyStore {
    fn get(&self, name: &str) -> mt_platform::Result<Option<String>> {
        self.read.lock().unwrap().push(name.to_string());
        if self.unsupported {
            return Err(PlatformError::Unsupported("KeyStore"));
        }
        if self.fail_get.contains(&name) {
            return Err(PlatformError::Failed(format!(
                "MeetingTranslator/{name}: error 1312"
            )));
        }
        self.inner.get(name)
    }

    fn put(&self, name: &str, value: &str) -> mt_platform::Result<()> {
        if self.fail_put {
            return Err(PlatformError::Failed("CredWriteW failed: 5".into()));
        }
        self.inner.put(name, value)
    }
}

type Lines = Arc<Mutex<Vec<String>>>;

fn warn() -> (Warn, Lines) {
    let lines: Lines = Arc::default();
    let seen = lines.clone();
    (
        Arc::new(move |line: &str| seen.lock().unwrap().push(line.to_string())),
        lines,
    )
}

fn store_with(pairs: &[(&str, &str)]) -> FakeKeyStore {
    let store = FakeKeyStore::new();
    for (k, v) in pairs {
        store.put(k, v).unwrap();
    }
    store
}

fn keys_over(store: Arc<dyn KeyStore>, ring: KeyRing) -> (Keys, Arc<FakeChecker>, Lines) {
    let checker = Arc::new(FakeChecker::default());
    let (warn, lines) = warn();
    (
        Keys::new(store, checker.clone(), ring, false, warn),
        checker,
        lines,
    )
}

fn status(name: &str, present: bool, checked: Option<Checked>) -> KeyStatus {
    KeyStatus {
        name: name.into(),
        present,
        checked,
    }
}

fn exposed(ring: &KeyRing, name: &str) -> Option<String> {
    ring.get(name).map(|k| k.expose().to_string())
}

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mt-keys-test-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn key_check_saves_only_an_accepted_key() {
    let store = store_with(&[("SONIOX_API_KEY", "old-soniox")]);
    let ring = KeyRing::from_env(|n| store.get(n).unwrap());
    let (keys, checker, lines) = keys_over(Arc::new(store.clone()), ring.clone());

    // accepted: saved, the ring follows, trimmed first
    let got = keys.check("SONIOX_API_KEY", "  good-soniox \n").unwrap();
    assert_eq!(got, status("SONIOX_API_KEY", true, Some(Checked::Valid)));
    assert_eq!(
        store.get("SONIOX_API_KEY").unwrap().as_deref(),
        Some("good-soniox")
    );
    assert_eq!(
        exposed(&ring, "SONIOX_API_KEY").as_deref(),
        Some("good-soniox")
    );

    // rejected: the saved key stays
    let got = keys.check("SONIOX_API_KEY", "bad-soniox").unwrap();
    assert_eq!(got, status("SONIOX_API_KEY", true, Some(Checked::Rejected)));
    assert_eq!(
        store.get("SONIOX_API_KEY").unwrap().as_deref(),
        Some("good-soniox")
    );
    assert_eq!(
        exposed(&ring, "SONIOX_API_KEY").as_deref(),
        Some("good-soniox")
    );
    // a rejected attempt does not take the saved key's mark away
    assert_eq!(
        keys.view().keys[0],
        status("SONIOX_API_KEY", true, Some(Checked::Valid))
    );

    // not checked: a fixed message, nothing saved
    let e = keys.check("SONIOX_API_KEY", "down-soniox").unwrap_err();
    assert_eq!(
        e,
        "Không kết nối được tới Soniox để kiểm tra key. Kiểm tra mạng rồi thử lại."
    );
    assert_eq!(e, unreachable_text("SONIOX_API_KEY"));
    assert_eq!(
        store.get("SONIOX_API_KEY").unwrap().as_deref(),
        Some("good-soniox")
    );
    let e = keys.check("OPENAI_API_KEY", "down-openai").unwrap_err();
    assert_eq!(
        e,
        "Không kết nối được tới OpenAI (GPT) để kiểm tra key. Kiểm tra mạng rồi thử lại."
    );
    assert_eq!(store.get("OPENAI_API_KEY").unwrap(), None);
    let told = lines.lock().unwrap().join("\n");
    assert!(
        told.contains("SONIOX_API_KEY") && told.contains("timeout"),
        "{told}"
    );
    assert_eq!(checker.calls.lock().unwrap().len(), 4);

    // a store that cannot write: the ring keeps the old key
    let flaky = FlakyStore {
        fail_put: true,
        ..FlakyStore::new(store_with(&[("SONIOX_API_KEY", "old-soniox")]))
    };
    let ring = KeyRing::from_env(|n| (n == "SONIOX_API_KEY").then(|| "old-soniox".into()));
    let (keys, _, lines) = keys_over(Arc::new(flaky), ring.clone());
    let e = keys.check("SONIOX_API_KEY", "good-new").unwrap_err();
    assert_eq!(e, STORE_FAILED);
    assert_eq!(
        STORE_FAILED,
        "Không lưu được key vào Windows Credential Manager."
    );
    assert_eq!(
        exposed(&ring, "SONIOX_API_KEY").as_deref(),
        Some("old-soniox")
    );
    assert_eq!(keys.view().keys[0].checked, None);
    let told = lines.lock().unwrap().join("\n");
    assert!(told.contains("SONIOX_API_KEY"), "{told}");
}

#[test]
fn key_check_refuses_bad_input_before_any_call() {
    let store = store_with(&[("SONIOX_API_KEY", "old-soniox")]);
    let ring = KeyRing::from_env(|n| store.get(n).unwrap());
    let (keys, checker, _) = keys_over(Arc::new(store.clone()), ring.clone());

    for blank in ["", "   ", "\t\r\n"] {
        assert_eq!(keys.check("SONIOX_API_KEY", blank).unwrap_err(), EMPTY_KEY);
    }
    assert_eq!(EMPTY_KEY, "Dán key trước khi kiểm tra.");
    let long = format!("good-{}", "k".repeat(2561 - 5));
    for bad in ["good-a\0b", long.as_str()] {
        assert_eq!(keys.check("SONIOX_API_KEY", bad).unwrap_err(), BAD_KEY);
    }
    assert_eq!(BAD_KEY, "Key này không hợp lệ: có ký tự lạ hoặc quá dài.");
    for name in ["PATH", "SONIOX_STT_URL", "soniox_api_key", ""] {
        let e = keys.check(name, "good-key").unwrap_err();
        assert!(!e.is_empty() && !e.contains("good-key"), "{name}: {e}");
    }
    assert!(
        checker.calls.lock().unwrap().is_empty(),
        "no check was made"
    );
    assert_eq!(
        store.get("SONIOX_API_KEY").unwrap().as_deref(),
        Some("old-soniox")
    );
    assert_eq!(
        exposed(&ring, "SONIOX_API_KEY").as_deref(),
        Some("old-soniox")
    );

    // the limit itself is a key like any other
    let fits = format!("good-{}", "k".repeat(2560 - 5));
    assert!(keys.check("SONIOX_API_KEY", &fits).is_ok());
}

#[test]
fn key_status_shows_presence_never_the_value() {
    let ring = KeyRing::from_env(|n| match n {
        "SONIOX_API_KEY" => Some("from-dotenv-soniox".into()),
        "GEMINI_API_KEY" => Some(String::new()),
        _ => None,
    });
    let (keys, _, _) = keys_over(Arc::new(FakeKeyStore::new()), ring);
    let view = keys.view();
    assert!(!view.first_run);
    let expected: Vec<KeyStatus> = KEYS
        .iter()
        .map(|&n| status(n, n == "SONIOX_API_KEY", None))
        .collect();
    assert_eq!(view.keys, expected);
    let json = serde_json::to_string(&view).unwrap();
    assert!(!json.contains("from-dotenv"), "{json}");
    assert!(json.contains(r#""checked":null"#), "{json}");

    keys.check("ANTHROPIC_API_KEY", "good-anthropic").unwrap();
    let json = serde_json::to_string(&keys.view()).unwrap();
    assert!(
        json.contains(r#"{"name":"ANTHROPIC_API_KEY","present":true,"checked":"valid"}"#),
        "{json}"
    );
    assert!(!json.contains("good-anthropic"), "{json}");
}

#[test]
fn start_up_keys_follow_env_then_store() {
    let dir = Dir::new();
    let beside = dir.0.join("exe.env");
    let settings = dir.0.join("settings.env");
    std::fs::write(
        &beside,
        "SONIOX_API_KEY=from-exe-env\nOPENAI_BASE_URL=http://127.0.0.1:9/v1\n",
    )
    .unwrap();
    std::fs::write(
        &settings,
        "SONIOX_API_KEY=from-settings-env\nGEMINI_API_KEY=from-settings-env\n",
    )
    .unwrap();
    let store = FlakyStore {
        fail_get: vec!["OPENAI_API_KEY"],
        ..FlakyStore::new(store_with(&[
            ("SONIOX_API_KEY", "stored-soniox"),
            ("ANTHROPIC_API_KEY", "stored-anthropic"),
            ("GEMINI_API_KEY", "stored-gemini"),
            ("DEEPSEEK_API_KEY", "stored-deepseek"),
            ("OPENROUTER_API_KEY", "stored\0openrouter"),
        ]))
    };
    // an empty variable already set counts as missing for the store, not for a `.env`
    let env: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::from([(
        "DEEPSEEK_API_KEY".to_string(),
        String::new(),
    )]));
    let (warn, lines) = warn();
    start_up(
        &[beside, settings, dir.0.join("absent.env")],
        &store,
        &|n| env.lock().unwrap().get(n).cloned(),
        &mut |n, v| {
            env.lock().unwrap().insert(n.to_string(), v.to_string());
        },
        &*warn,
    );
    let env = env.into_inner().unwrap();
    let get = |n: &str| env.get(n).map(String::as_str);
    assert_eq!(get("SONIOX_API_KEY"), Some("from-exe-env"));
    assert_eq!(get("OPENAI_BASE_URL"), Some("http://127.0.0.1:9/v1"));
    assert_eq!(get("GEMINI_API_KEY"), Some("from-settings-env"));
    assert_eq!(get("ANTHROPIC_API_KEY"), Some("stored-anthropic"));
    assert_eq!(get("DEEPSEEK_API_KEY"), Some("stored-deepseek"));
    assert_eq!(get("OPENAI_API_KEY"), None);
    assert_eq!(get("OPENROUTER_API_KEY"), None);
    let read = store.read.lock().unwrap().clone();
    assert!(!read.contains(&"SONIOX_API_KEY".to_string()), "{read:?}");
    assert!(
        read.contains(&"OPENROUTER_API_KEY".to_string()),
        "tried after a failure: {read:?}"
    );
    let told = lines.lock().unwrap().join("\n");
    assert!(told.contains("OPENAI_API_KEY"), "{told}");
    assert!(told.contains("OPENROUTER_API_KEY"), "{told}");
    assert!(!told.contains("stored"), "{told}");
    assert!(
        !told.contains("1312"),
        "the store's own text stays out: {told}"
    );

    let ring = KeyRing::from_env(|n| env.get(n).cloned());
    assert_eq!(
        exposed(&ring, "SONIOX_API_KEY").as_deref(),
        Some("from-exe-env")
    );
    assert_eq!(exposed(&ring, "OPENAI_API_KEY"), None);
    let debug = format!("{ring:?}");
    assert!(
        !debug.contains("from-exe-env") && !debug.contains("stored"),
        "{debug}"
    );

    // a store this platform lacks: no keys, no failure
    let unsupported = FlakyStore {
        unsupported: true,
        ..FlakyStore::new(FakeKeyStore::new())
    };
    let env: Mutex<BTreeMap<String, String>> = Mutex::default();
    start_up(
        &[],
        &unsupported,
        &|n| env.lock().unwrap().get(n).cloned(),
        &mut |n, v| {
            env.lock().unwrap().insert(n.to_string(), v.to_string());
        },
        &*warn,
    );
    assert!(env.lock().unwrap().is_empty());

    // a `.env` that is not UTF-8 is told by its path and skipped; the next one is still read
    let broken = dir.0.join("broken.env");
    std::fs::write(&broken, b"SONIOX_API_KEY=\xff-secret\n").unwrap();
    let next = dir.0.join("next.env");
    std::fs::write(&next, "SONIOX_API_KEY=from-next\n").unwrap();
    let env: Mutex<BTreeMap<String, String>> = Mutex::default();
    let (warn, lines) = self::warn();
    start_up(
        &[broken, next],
        &FakeKeyStore::new(),
        &|n| env.lock().unwrap().get(n).cloned(),
        &mut |n, v| {
            env.lock().unwrap().insert(n.to_string(), v.to_string());
        },
        &*warn,
    );
    assert_eq!(
        env.lock()
            .unwrap()
            .get("SONIOX_API_KEY")
            .map(String::as_str),
        Some("from-next")
    );
    let told = lines.lock().unwrap().join("\n");
    assert!(
        told.contains("broken.env") && !told.contains("secret"),
        "{told}"
    );
}

#[test]
fn a_saved_key_wins_for_this_run() {
    let ring = KeyRing::from_env(|n| match n {
        "SONIOX_API_KEY" => Some("from-dotenv-soniox".into()),
        "OPENAI_API_KEY" => Some("from-dotenv-openai".into()),
        _ => None,
    });
    let base: mt_engine::mishear::SharedEnv = Arc::new(|n: &str| match n {
        "SONIOX_API_KEY" => Some(OsString::from("process-soniox")),
        "OPENAI_API_KEY" => Some(OsString::from("process-openai")),
        "OPENAI_BASE_URL" => Some(OsString::from("http://127.0.0.1:9/v1")),
        _ => None,
    });
    let env = ring.env_over(base);
    assert_eq!(
        env("SONIOX_API_KEY"),
        Some(OsString::from("from-dotenv-soniox"))
    );
    let (keys, _, _) = keys_over(Arc::new(FakeKeyStore::new()), ring.clone());
    keys.check("SONIOX_API_KEY", "good-saved-soniox").unwrap();
    keys.check("OPENAI_API_KEY", "good-saved-openai").unwrap();
    assert_eq!(
        exposed(&ring, "SONIOX_API_KEY").as_deref(),
        Some("good-saved-soniox")
    );
    assert_eq!(
        env("SONIOX_API_KEY"),
        Some(OsString::from("good-saved-soniox"))
    );
    assert_eq!(
        env("OPENAI_API_KEY"),
        Some(OsString::from("good-saved-openai"))
    );
    assert_eq!(
        env("OPENAI_BASE_URL"),
        Some(OsString::from("http://127.0.0.1:9/v1"))
    );
    assert_eq!(env("ANTHROPIC_API_KEY"), None);
    // a clone of the ring is the same ring: what the session reads at start follows the save
    assert_eq!(
        exposed(&keys.ring(), "OPENAI_API_KEY").as_deref(),
        Some("good-saved-openai")
    );
}
