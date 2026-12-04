use crate::Result;

/// Run when its hotkey is pressed, on a thread of the implementation's choosing.
pub type Callback = Box<dyn Fn() + Send + Sync>;

/// Hotkeys registered together (`winutil.Hotkeys`); `stop`, or dropping it, unregisters them before returning.
pub trait HotkeyRegistration: Send {
    /// Specs that could not be registered: taken by another app or by an earlier binding.
    fn failed(&self) -> &[String];
    fn stop(&mut self);
}

/// Global hotkeys and the push-to-talk key state (`winutil.Hotkeys`, `winutil.key_down`).
pub trait Hotkeys: Send + Sync {
    /// Specs as the settings write them (`Ctrl+Alt+S`, `F8`).
    fn register(&self, bindings: Vec<(String, Callback)>) -> Result<Box<dyn HotkeyRegistration>>;
    /// Whether a push-to-talk key (`RCTRL`, `F8`, …) is held now, whichever app has focus.
    fn key_down(&self, name: &str) -> Result<bool>;
}
