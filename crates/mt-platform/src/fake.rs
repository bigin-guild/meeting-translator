//! In-memory fakes of every trait, for tests without devices, cables or other apps. Each is a cheap `Clone` handle
//! over shared state, so a test keeps one to drive and inspect while the code under test owns another. Nothing
//! reads a clock or starts a thread (an output only sleeps for as long as what it wrote lasts); maps are sorted, so
//! results come in a fixed order.

mod audio;
mod hotkeys;
mod keys;
mod mixer;
mod proxy;
mod router;
mod virtual_mic;
mod volume;

use std::sync::{Mutex, MutexGuard};

pub use audio::FakeAudio;
pub use hotkeys::FakeHotkeys;
pub use keys::FakeKeyStore;
pub use mixer::{FakeMixer, SetSeen};
pub use proxy::FakeProxySettings;
pub use router::FakeRouter;
pub use virtual_mic::FakeVirtualMic;
pub use volume::FakeVolume;

// A test that panicked while holding the state must not turn every later assertion into a poison error.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The name a spec means, as `audio.best_match`: the same name, else the first starting with it, else the first
/// containing it, ignoring case.
fn find<'a>(names: impl IntoIterator<Item = &'a String> + Clone, spec: &str) -> Option<&'a String> {
    let s = spec.to_lowercase();
    let tiers: [&dyn Fn(&str) -> bool; 3] =
        [&|n| n == s, &|n| n.starts_with(&s), &|n| n.contains(&s)];
    tiers
        .iter()
        .find_map(|test| names.clone().into_iter().find(|n| test(&n.to_lowercase())))
}
