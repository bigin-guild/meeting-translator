use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use mt_core::hotkeys::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, parse_hotkey};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

use crate::{Callback, HotkeyRegistration, Hotkeys, PTT_KEYS, PlatformError, Result};

const STOP_WAIT: Duration = Duration::from_secs(1); // `Hotkeys.stop`'s join(1.0)

/// Global hotkeys through `RegisterHotKey`, and key state through `GetAsyncKeyState` (`winutil.Hotkeys`).
#[derive(Clone, Copy, Debug, Default)]
pub struct WinHotkeys;

impl WinHotkeys {
    /// Whether a key (virtual-key code) is held now, whichever app has focus.
    pub fn vk_down(vk: u32) -> bool {
        i32::try_from(vk).is_ok_and(held)
    }

    /// `MOD_*` flags of the modifier keys held now.
    pub fn mods_down() -> u32 {
        let flag = |down: bool, f: u32| if down { f } else { 0 };
        flag(held(0x11), MOD_CONTROL)
            | flag(held(0x12), MOD_ALT)
            | flag(held(0x10), MOD_SHIFT)
            | flag(held(0x5B) || held(0x5C), MOD_WIN)
    }
}

fn held(vk: i32) -> bool {
    // SAFETY: only reads the key's state.
    let state = unsafe { GetAsyncKeyState(vk) };
    state as u16 & 0x8000 != 0
}

impl Hotkeys for WinHotkeys {
    fn register(&self, bindings: Vec<(String, Callback)>) -> Result<Box<dyn HotkeyRegistration>> {
        Ok(Box::new(start(bindings)?))
    }

    fn key_down(&self, name: &str) -> Result<bool> {
        Ok(PTT_KEYS
            .iter()
            .find(|(n, _, _)| *n == name)
            .is_some_and(|&(_, _, vk)| Self::vk_down(vk)))
    }
}

struct Registration {
    failed: Vec<String>,
    tid: u32,
    worker: Option<JoinHandle<()>>,
    done: mpsc::Receiver<()>,
}

struct Ready {
    tid: u32,
    failed: Vec<String>,
}

fn start(bindings: Vec<(String, Callback)>) -> Result<Registration> {
    let (ready, reported) = mpsc::sync_channel(1);
    let (finished, done) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            serve(bindings, &ready, &finished);
        })
        .map_err(|e| PlatformError::Failed(format!("hotkey thread: {e}")))?;
    match reported.recv() {
        Ok(Ready { tid, failed }) => Ok(Registration {
            failed,
            tid,
            worker: Some(worker),
            done,
        }),
        // not joined: the bindings may still be unwinding on the thread, and their drops must not wait on our caller
        Err(_) => {
            drop(worker);
            Err(PlatformError::Failed(
                "hotkey thread ended before registering".into(),
            ))
        }
    }
}

// `RegisterHotKey(NULL, …)` posts to this thread's queue, so the keys are registered, served and unregistered here.
// Callbacks are dropped only once the keys are unregistered and the waiting caller answered: a callback's drop may
// need what the caller holds.
fn serve(bindings: Vec<(String, Callback)>, ready: &SyncSender<Ready>, finished: &SyncSender<()>) {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a valid MSG. Creates this thread's queue so `stop` can post to it even when nothing registered.
    let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
    // SAFETY: no arguments.
    let tid = unsafe { GetCurrentThreadId() };
    let mut ok: Vec<(usize, Callback)> = Vec::new();
    let mut failed = Vec::new();
    let mut refused = Vec::new();
    for (i, (spec, callback)) in bindings.into_iter().enumerate() {
        let id = i + 1;
        let registered = parse_hotkey(&spec).is_ok_and(|(mods, vk)| {
            i32::try_from(id).is_ok_and(|id| {
                // SAFETY: a thread hotkey (no window); Windows copies the arguments.
                unsafe { RegisterHotKey(None, id, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk) }
                    .is_ok()
            })
        });
        if registered {
            ok.push((id, callback));
        } else {
            failed.push(spec); // taken by another app (or by Windows), or not a hotkey
            refused.push(callback);
        }
    }
    let _ = ready.send(Ready { tid, failed });
    // SAFETY: `msg` is a valid MSG; a return of 0 is WM_QUIT and -1 an error, both end the loop.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if msg.message != WM_HOTKEY {
            continue;
        }
        if let Some((_, callback)) = ok.iter().find(|(id, _)| *id == msg.wParam.0) {
            // never kill the hotkey thread
            if let Err(e) = panic::catch_unwind(AssertUnwindSafe(callback)) {
                eprintln!("[hotkey] {}", panic_message(e.as_ref()));
            }
        }
    }
    for (id, _) in &ok {
        // SAFETY: unregisters a hotkey this thread registered under `id`.
        let _ = unsafe { UnregisterHotKey(None, *id as i32) };
    }
    let _ = finished.send(());
    drop(refused);
}

fn panic_message(e: &(dyn Any + Send)) -> &str {
    e.downcast_ref::<&str>()
        .copied()
        .or_else(|| e.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("callback panicked")
}

impl HotkeyRegistration for Registration {
    fn failed(&self) -> &[String] {
        &self.failed
    }

    // Waits until the thread has unregistered its keys, so registering them again right after does not fail as if
    // another app held them; a callback stopping its own registration cannot wait for itself.
    fn stop(&mut self) {
        let Some(worker) = self.worker.take() else {
            return;
        };
        // an ended thread's id may already belong to another thread
        if worker.is_finished() {
            return;
        }
        // SAFETY: posts a plain message to a thread; no pointer is passed.
        if let Err(e) = unsafe { PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0)) } {
            eprintln!(
                "[hotkey] could not stop the hotkey thread, its hotkeys stay registered: {e}"
            );
            return;
        }
        if worker.thread().id() != thread::current().id() {
            let _ = self.done.recv_timeout(STOP_WAIT);
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
#[path = "hotkeys_tests.rs"]
mod tests;
