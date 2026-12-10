//! The API keys: read once at start-up (each `.env`, then the secret store, F-52), checked with their service before
//! they are saved (`key_check`), never handed back to the window (`key_status` says only whether one is there).
//!
//! A key in transit is an [`ApiKey`]; what is told to stderr names the key, never its value or the store's text.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mt_engine::ApiKey;
use mt_engine::key_check::{self, Verdict};
use mt_engine::llm::{Ctx, PROVIDERS};
use mt_engine::mishear::SharedEnv;
use mt_platform::{KEYS, KeyStore};
use serde::Serialize;

use crate::lines::Ai;

pub const EMPTY_KEY: &str = "Dán key trước khi kiểm tra.";
pub const BAD_KEY: &str = "Key này không hợp lệ: có ký tự lạ hoặc quá dài.";
pub const STORE_FAILED: &str = "Không lưu được key vào Windows Credential Manager.";
const NO_SUCH_KEY: &str = "App không dùng key có tên này.";
/// The most a Credential Manager entry holds (`CRED_MAX_CREDENTIAL_BLOB_SIZE`), in bytes.
pub const MAX_KEY_BYTES: usize = 2560;

/// Where a line about the keys goes (stderr in the app).
pub type Warn = Arc<dyn Fn(&str) + Send + Sync>;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The keys this run uses, by name: filled at start-up, replaced by a key saved since. Clones share it.
#[derive(Clone, Default)]
pub struct KeyRing(Arc<Mutex<BTreeMap<&'static str, ApiKey>>>);

impl fmt::Debug for KeyRing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("KeyRing")
            .field(&lock(&self.0).keys().collect::<Vec<_>>())
            .finish()
    }
}

impl KeyRing {
    /// The non-empty values `get` gives for [`KEYS`].
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> KeyRing {
        let ring = KeyRing::default();
        for name in KEYS {
            if let Some(value) = get(name).filter(|v| !v.is_empty()) {
                lock(&ring.0).insert(name, ApiKey::from(value));
            }
        }
        ring
    }

    pub fn get(&self, name: &str) -> Option<ApiKey> {
        lock(&self.0).get(name).cloned()
    }

    fn has(&self, name: &str) -> bool {
        lock(&self.0).contains_key(name)
    }

    fn set(&self, name: &'static str, key: ApiKey) {
        lock(&self.0).insert(name, key);
    }

    /// An environment where the ring's keys come first, then `base`: what the AI calls read.
    pub fn env_over(&self, base: SharedEnv) -> SharedEnv {
        let ring = self.clone();
        Arc::new(move |name| match ring.get(name) {
            Some(key) => Some(OsString::from(key.expose())),
            None => base(name),
        })
    }
}

/// F-52 at start-up: each `.env` in order sets what the environment lacks (an empty variable counts as set), then
/// the store fills each of [`KEYS`] still missing or empty. A file or key that cannot be read is told by its name and
/// skipped; a store this platform lacks is no keys.
pub fn start_up(
    files: &[PathBuf],
    store: &dyn KeyStore,
    get: &dyn Fn(&str) -> Option<String>,
    set: &mut dyn FnMut(&str, &str),
    warn: &dyn Fn(&str),
) {
    for file in files {
        match mt_core::dotenv::read(file) {
            Ok(pairs) => {
                for (k, v) in pairs {
                    if get(&k).is_none() {
                        set(&k, &v);
                    }
                }
            }
            // the parser's errors name the file and the line, never a value
            Err(e) => warn(&format!("[keys] .env not read: {e}")),
        }
    }
    for name in KEYS {
        if get(name).is_some_and(|v| !v.is_empty()) {
            continue;
        }
        match store.get(name) {
            Ok(Some(value)) if value.contains('\0') => warn(&format!(
                "[keys] {name}: the value in Windows Credential Manager is not usable"
            )),
            Ok(Some(value)) if !value.is_empty() => set(name, &value),
            Ok(_) => {}
            Err(e) if e.is_unsupported() => return,
            Err(_) => warn(&format!(
                "[keys] {name}: not read from Windows Credential Manager"
            )),
        }
    }
}

/// Whether a service accepts a key.
pub trait Checker: Send + Sync {
    fn check(&self, name: &str, key: &ApiKey) -> Verdict;
}

/// The services themselves, through the AI calls' environment (base URLs) and proxy.
pub struct NetChecker(pub Ai);

impl Checker for NetChecker {
    fn check(&self, name: &str, key: &ApiKey) -> Verdict {
        let env = |n: &str| (self.0.env)(n);
        let ctx = Ctx {
            env: &env,
            clock: &*self.0.clock,
            proxies: &self.0.proxies,
        };
        key_check::check(name, key, &ctx)
    }
}

/// The replay's checker: no network; the mock's invalid key (`not-a-real-key-…`) is refused, any other accepted.
pub struct ReplayChecker;

impl Checker for ReplayChecker {
    fn check(&self, _name: &str, key: &ApiKey) -> Verdict {
        if key.expose().starts_with("not-a-real-key") {
            Verdict::Rejected
        } else {
            Verdict::Valid
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Checked {
    Valid,
    Rejected,
}

/// What the window knows of a key: whether there is one, and whether this run checked it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyStatus {
    pub name: String,
    pub present: bool,
    pub checked: Option<Checked>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KeysView {
    /// The main window opens the first run: no Soniox key at start-up (the replay: asked by `--first-run`).
    pub first_run: bool,
    pub keys: Vec<KeyStatus>,
}

/// The key commands' state.
#[derive(Clone)]
pub struct Keys(Arc<Inner>);

struct Inner {
    store: Arc<dyn KeyStore>,
    checker: Arc<dyn Checker>,
    ring: KeyRing,
    /// Keys accepted in this run.
    valid: Mutex<Vec<&'static str>>,
    /// Held while a key is written, so the store and the ring end with the same key.
    saving: Mutex<()>,
    first_run: bool,
    warn: Warn,
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keys")
            .field("ring", &self.0.ring)
            .field("valid", &*lock(&self.0.valid))
            .finish_non_exhaustive()
    }
}

/// The words for a check that got no answer.
pub fn unreachable_text(name: &str) -> String {
    let service = PROVIDERS
        .iter()
        .find(|p| p.env == name)
        .map_or("Soniox", |p| p.name);
    format!("Không kết nối được tới {service} để kiểm tra key. Kiểm tra mạng rồi thử lại.")
}

impl Keys {
    pub fn new(
        store: Arc<dyn KeyStore>,
        checker: Arc<dyn Checker>,
        ring: KeyRing,
        first_run: bool,
        warn: Warn,
    ) -> Keys {
        Keys(Arc::new(Inner {
            store,
            checker,
            ring,
            valid: Mutex::default(),
            saving: Mutex::default(),
            first_run,
            warn,
        }))
    }

    pub fn ring(&self) -> KeyRing {
        self.0.ring.clone()
    }

    fn status(&self, name: &str, checked: Option<Checked>) -> KeyStatus {
        KeyStatus {
            name: name.into(),
            present: self.0.ring.has(name),
            checked,
        }
    }

    pub fn view(&self) -> KeysView {
        let valid = lock(&self.0.valid).clone();
        KeysView {
            first_run: self.0.first_run,
            keys: KEYS
                .iter()
                .map(|&n| self.status(n, valid.contains(&n).then_some(Checked::Valid)))
                .collect(),
        }
    }

    /// `key` checked with its service and, only when accepted, saved: in the store, then for this run. Refused or
    /// not checked, the saved key stays. The error is one of this module's fixed texts.
    pub fn check(&self, name: &str, key: &str) -> Result<KeyStatus, String> {
        let Some(&name) = KEYS.iter().find(|&&k| k == name) else {
            return Err(NO_SUCH_KEY.into());
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(EMPTY_KEY.into());
        }
        // a key travels in an HTTP header, which carries visible ASCII only
        if !key.bytes().all(|b| b.is_ascii_graphic()) || key.len() > MAX_KEY_BYTES {
            return Err(BAD_KEY.into());
        }
        let key = ApiKey::from(key);
        match self.0.checker.check(name, &key) {
            Verdict::Valid => {
                let _saving = lock(&self.0.saving);
                if self.0.store.put(name, key.expose()).is_err() {
                    (self.0.warn)(&format!(
                        "[keys] {name}: not saved to Windows Credential Manager"
                    ));
                    return Err(STORE_FAILED.into());
                }
                self.0.ring.set(name, key);
                let mut valid = lock(&self.0.valid);
                if !valid.contains(&name) {
                    valid.push(name);
                }
                Ok(self.status(name, Some(Checked::Valid)))
            }
            Verdict::Rejected => Ok(self.status(name, Some(Checked::Rejected))),
            Verdict::Unreachable(why) => {
                (self.0.warn)(&format!("[keys] {name}: not checked ({})", why.describe()));
                Err(unreachable_text(name))
            }
        }
    }
}
