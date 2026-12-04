use crate::Result;

/// The system's secret store (`mt/keystore.py`), by key name.
pub trait KeyStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>>;
    /// An empty value deletes the key.
    fn put(&self, name: &str, value: &str) -> Result<()>;
}
