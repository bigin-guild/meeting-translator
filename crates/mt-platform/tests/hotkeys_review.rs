//! When `WinHotkeys` drops the callbacks of bindings it could not register: never while the caller waits on it.
//! Only combinations no keyboard has are registered, and each registration is stopped before its test ends.
#![cfg(windows)]

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use mt_platform::{Callback, Hotkeys, WinHotkeys};

// Owned by a refused binding's callback; its drop waits until the test says the caller is done, then reports
// whether that word came in time.
struct WaitsForCaller {
    caller_done: Mutex<Receiver<()>>,
    dropped: Sender<bool>,
}

impl Drop for WaitsForCaller {
    fn drop(&mut self) {
        let lock = self.caller_done.lock();
        let in_time = lock.is_ok_and(|r| r.recv_timeout(Duration::from_secs(2)).is_ok());
        let _ = self.dropped.send(in_time);
    }
}

fn refused_callback() -> (Callback, Sender<()>, Receiver<bool>) {
    let (done, caller_done) = mpsc::channel();
    let (dropped, report) = mpsc::channel();
    let guard = WaitsForCaller {
        caller_done: Mutex::new(caller_done),
        dropped,
    };
    let callback: Callback = Box::new(move || {
        let _ = &guard;
    });
    (callback, done, report)
}

#[test]
fn refused_callbacks_are_dropped_after_register_returns() {
    let (refused, done, report) = refused_callback();
    let mut reg = WinHotkeys
        .register(vec![
            ("Ctrl+Alt+Shift+F21".into(), Box::new(|| {}) as Callback),
            ("Ctrl+Nope".into(), refused),
        ])
        .unwrap();
    let _ = done.send(());
    assert_eq!(reg.failed(), ["Ctrl+Nope"]);
    reg.stop();
    assert!(
        report.recv_timeout(Duration::from_secs(3)).unwrap(),
        "a refused callback was dropped while register still waited for the hotkey thread"
    );
}

#[test]
fn a_slow_refused_callback_does_not_hold_up_stop() {
    const SPEC: &str = "Ctrl+Alt+Shift+F22";
    let (refused, done, report) = refused_callback();
    let mut reg = WinHotkeys
        .register(vec![
            (SPEC.into(), Box::new(|| {}) as Callback),
            ("Ctrl+Nope".into(), refused),
        ])
        .unwrap();
    let t = Instant::now();
    reg.stop();
    let waited = t.elapsed();
    let mut again = WinHotkeys
        .register(vec![(SPEC.into(), Box::new(|| {}) as Callback)])
        .unwrap();
    let still_held = again.failed().to_vec();
    again.stop();
    let _ = done.send(());
    assert!(report.recv_timeout(Duration::from_secs(3)).unwrap());
    assert!(
        waited < Duration::from_millis(500),
        "stop waited {waited:?} behind a refused callback's drop"
    );
    assert!(still_held.is_empty(), "{SPEC} still registered after stop");
}
