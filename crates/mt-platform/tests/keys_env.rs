//! `PREFIX`, `KEYS` and `load_into_env` (`mt/keystore.py`), on the in-memory store: no test here touches the
//! process environment or the system's secret store, and every value is fake.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;

use mt_platform::fake::FakeKeyStore;
use mt_platform::{KEYS, KeyStore, NotSupported, PREFIX, PlatformError, Result, load_into_env};

/// A store that remembers which names were asked for, and fails for one of them.
struct Watched {
    inner: FakeKeyStore,
    asked: Mutex<Vec<String>>,
    fails: Option<&'static str>,
}

impl Watched {
    fn new(fails: Option<&'static str>) -> Self {
        Self {
            inner: FakeKeyStore::new(),
            asked: Mutex::new(Vec::new()),
            fails,
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl KeyStore for Watched {
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.asked.lock().unwrap().push(name.to_string());
        if self.fails == Some(name) {
            return Err(PlatformError::Failed(format!(
                "{PREFIX}{name}: the store is locked"
            )));
        }
        self.inner.get(name)
    }

    fn put(&self, name: &str, value: &str) -> Result<()> {
        self.inner.put(name, value)
    }
}

/// Runs `load_into_env` over `env`, a stand-in for the process environment.
fn load(store: &dyn KeyStore, env: &RefCell<BTreeMap<String, String>>) -> Result<()> {
    load_into_env(
        store,
        |name| env.borrow().get(name).is_some_and(|v| !v.is_empty()),
        |name, value| {
            env.borrow_mut().insert(name.to_string(), value.to_string());
        },
    )
}

#[test]
fn prefix_and_key_names_match_python() {
    assert_eq!(PREFIX, "MeetingTranslator/");
    assert_eq!(
        KEYS,
        [
            "SONIOX_API_KEY",
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "GEMINI_API_KEY",
            "DEEPSEEK_API_KEY",
            "OPENROUTER_API_KEY",
        ]
    );
}

#[test]
fn load_into_env_fills_only_missing_or_empty_variables() {
    let store = Watched::new(None);
    store.put("SONIOX_API_KEY", "sk-test-store-soniox").unwrap();
    store
        .put("ANTHROPIC_API_KEY", "sk-test-store-anthropic")
        .unwrap();
    store.put("OPENAI_API_KEY", "sk-test-store-openai").unwrap();
    // GEMINI, DEEPSEEK and OPENROUTER are not in the store
    let env = RefCell::new(BTreeMap::from([
        (
            "SONIOX_API_KEY".to_string(),
            "sk-test-dotenv-soniox".to_string(),
        ),
        ("ANTHROPIC_API_KEY".to_string(), String::new()),
    ]));

    load(&store, &env).unwrap();

    let env = env.into_inner();
    assert_eq!(env["SONIOX_API_KEY"], "sk-test-dotenv-soniox", ".env wins");
    assert_eq!(
        env["ANTHROPIC_API_KEY"], "sk-test-store-anthropic",
        "empty is filled"
    );
    assert_eq!(
        env["OPENAI_API_KEY"], "sk-test-store-openai",
        "missing is filled"
    );
    for absent in ["GEMINI_API_KEY", "DEEPSEEK_API_KEY", "OPENROUTER_API_KEY"] {
        assert!(!env.contains_key(absent), "{absent} is not set");
    }
    // the variable already set is never looked up in the store
    assert_eq!(store.asked(), KEYS[1..].to_vec());
    // nothing in the store changed
    assert_eq!(
        store.get("SONIOX_API_KEY").unwrap().as_deref(),
        Some("sk-test-store-soniox")
    );
}

#[test]
fn load_into_env_stops_at_the_first_failing_key() {
    let store = Watched::new(Some("OPENAI_API_KEY"));
    for name in KEYS {
        store.put(name, &format!("sk-test-{name}")).unwrap();
    }
    let env = RefCell::new(BTreeMap::new());

    let err = load(&store, &env).unwrap_err();

    let text = err.to_string();
    assert!(text.contains("OPENAI_API_KEY"), "{text}");
    assert!(!text.contains("sk-test"), "no value in the error: {text}");
    let env = env.into_inner();
    assert_eq!(
        env.keys().cloned().collect::<Vec<_>>(),
        ["ANTHROPIC_API_KEY", "SONIOX_API_KEY"],
        "keys before the failing one are filled, none after"
    );
    assert_eq!(store.asked(), KEYS[..3].to_vec());
}

#[test]
fn load_into_env_over_not_supported_is_refused() {
    let env = RefCell::new(BTreeMap::from([(
        "SONIOX_API_KEY".to_string(),
        "sk-test-dotenv".to_string(),
    )]));
    assert_eq!(
        load(&NotSupported, &env),
        Err(PlatformError::Unsupported("KeyStore"))
    );
    assert_eq!(env.into_inner().len(), 1);
    assert_eq!(
        NotSupported.get("MT_RUST_TEST_DELETE_ME"),
        Err(PlatformError::Unsupported("KeyStore"))
    );
    assert_eq!(
        NotSupported.put("MT_RUST_TEST_DELETE_ME", "sk-test-123"),
        Err(PlatformError::Unsupported("KeyStore"))
    );
}
