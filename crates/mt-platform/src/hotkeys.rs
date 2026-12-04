use crate::Result;

/// Push-to-talk keys as the settings name them: (name, label, virtual-key code), in `winutil.PTT_KEYS`' order.
pub const PTT_KEYS: [(&str, &str, u32); 7] = [
    ("RCTRL", "Ctrl phải", 0xA3),
    ("RALT", "Alt phải", 0xA5),
    ("F8", "F8", 0x77),
    ("F9", "F9", 0x78),
    ("PAUSE", "Pause", 0x13),
    ("XBUTTON1", "Nút chuột bên (lùi)", 0x05),
    ("XBUTTON2", "Nút chuột bên (tiến)", 0x06),
];

pub const VK_LCONTROL: u32 = 0xA2;
pub const VK_RCONTROL: u32 = 0xA3;

/// Run when its hotkey is pressed, on a thread of the implementation's choosing.
pub type Callback = Box<dyn Fn() + Send + Sync>;

/// Hotkeys registered together (`winutil.Hotkeys`); `stop`, or dropping it, unregisters them, waiting for that
/// (up to a bound) except when called from one of its own callbacks.
pub trait HotkeyRegistration: Send {
    /// Specs that could not be registered: taken by another app or by an earlier binding, or not a hotkey at all.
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
