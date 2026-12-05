use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use super::lock;
use crate::{KeyStore, Result};

/// Keys in memory; `Debug` lists the names, never a value.
#[derive(Clone, Default)]
pub struct FakeKeyStore {
    keys: Arc<Mutex<BTreeMap<String, String>>>,
}

impl FakeKeyStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl fmt::Debug for FakeKeyStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeKeyStore")
            .field("names", &lock(&self.keys).keys().collect::<Vec<_>>())
            .finish()
    }
}

impl KeyStore for FakeKeyStore {
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(lock(&self.keys).get(name).cloned())
    }

    fn put(&self, name: &str, value: &str) -> Result<()> {
        let mut keys = lock(&self.keys);
        if value.is_empty() {
            keys.remove(name);
        } else {
            keys.insert(name.to_string(), value.to_string());
        }
        Ok(())
    }
}
