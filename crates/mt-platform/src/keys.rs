use crate::{PlatformError, Result};

/// The prefix of every entry's name in the secret store, as `mt/keystore.py` writes it.
pub const PREFIX: &str = "MeetingTranslator/";

/// The stored keys, in `mt/keystore.py`'s order.
pub const KEYS: [&str; 6] = [
    "SONIOX_API_KEY",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "DEEPSEEK_API_KEY",
    "OPENROUTER_API_KEY",
];

/// The system's secret store (`mt/keystore.py`), by key name.
pub trait KeyStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>>;
    /// An empty value deletes the key.
    fn put(&self, name: &str, value: &str) -> Result<()>;
}

/// Fills each of [`KEYS`] that `is_set` says is missing or empty from `store`, through `set`, so a `.env` wins.
///
/// The environment comes as closures because changing the process's own is `unsafe` once threads may read it:
/// the caller does that at start-up. The first store error, or a stored value with NUL, is returned; the keys
/// before it are already set.
pub fn load_into_env<S: KeyStore + ?Sized>(
    store: &S,
    mut is_set: impl FnMut(&str) -> bool,
    mut set: impl FnMut(&str, &str),
) -> Result<()> {
    for name in KEYS {
        if is_set(name) {
            continue;
        }
        if let Some(value) = store.get(name)?.filter(|v| !v.is_empty()) {
            // `set_var` panics on NUL with the value in its message; Python raises without it.
            if value.contains('\0') {
                return Err(PlatformError::Failed(format!(
                    "{PREFIX}{name}: the stored value contains NUL"
                )));
            }
            set(name, &value);
        }
    }
    Ok(())
}
