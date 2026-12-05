// Hotkey messages are posted to the registration's own thread: no key is pressed and no input is injected. Only
// combinations no keyboard has are registered, and each registration is stopped before its test ends.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY};

use super::start;
use crate::{Callback, HotkeyRegistration};

const WAIT: Duration = Duration::from_secs(2);

fn press(tid: u32, id: usize) {
    // SAFETY: posts a plain message to a thread; no pointer is passed.
    unsafe { PostThreadMessageW(tid, WM_HOTKEY, WPARAM(id), LPARAM(0)) }.expect("post WM_HOTKEY");
}

#[test]
fn hotkey_message_runs_its_callback_and_survives_a_panic() {
    let (ran, runs) = mpsc::channel::<(usize, Option<String>)>();
    let calls = Arc::new(AtomicUsize::new(0));
    let refused = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let never = refused.clone();
    let first: Callback = Box::new(move || {
        let n = counted.fetch_add(1, Ordering::SeqCst) + 1;
        ran.send((n, thread::current().name().map(str::to_string)))
            .unwrap();
        if n == 1 {
            panic!("a callback that fails");
        }
    });
    let second: Callback = Box::new(move || {
        never.fetch_add(1, Ordering::SeqCst);
    });
    let mut reg = start(vec![
        ("Ctrl+Alt+Shift+F21".into(), first),
        ("Ctrl+Nope".into(), second),
    ])
    .unwrap();
    assert_eq!(reg.failed(), ["Ctrl+Nope".to_string()]);

    press(reg.tid, 1);
    assert_eq!(
        runs.recv_timeout(WAIT).unwrap(),
        (1, Some("hotkeys".into()))
    );
    // id 2 is the binding that failed: its message is handled, and ignored, before the next press
    press(reg.tid, 2);
    press(reg.tid, 1);
    assert_eq!(
        runs.recv_timeout(WAIT).unwrap(),
        (2, Some("hotkeys".into())),
        "the thread outlived the panic"
    );
    assert_eq!(refused.load(Ordering::SeqCst), 0);
    reg.stop();
}

#[test]
fn callback_stopping_its_own_registration_returns() {
    const SPEC: &str = "Ctrl+Alt+Shift+F22";
    let slot: Arc<Mutex<Option<Box<dyn HotkeyRegistration>>>> = Arc::new(Mutex::new(None));
    let (returned, stopped) = mpsc::channel();
    let own = slot.clone();
    let callback: Callback = Box::new(move || {
        if let Some(reg) = own.lock().unwrap().as_mut() {
            reg.stop();
        }
        returned.send(()).unwrap();
    });
    let reg = start(vec![(SPEC.into(), callback)]).unwrap();
    assert!(reg.failed().is_empty());
    let tid = reg.tid;
    *slot.lock().unwrap() = Some(Box::new(reg));

    press(tid, 1);
    stopped
        .recv_timeout(WAIT)
        .expect("stop called from its own callback returned");

    // The thread ends and lets go of the key: the same spec registers again.
    let start_time = Instant::now();
    loop {
        let mut again = start(vec![(SPEC.into(), Box::new(|| {}) as Callback)]).unwrap();
        let free = again.failed().is_empty();
        again.stop();
        if free {
            break;
        }
        assert!(
            start_time.elapsed() < WAIT,
            "the stopped registration still holds {SPEC}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    slot.lock().unwrap().take();
}
