//! Operating-system services behind traits, ported from the Python `mt` modules.
//!
//! Each trait has one real implementation per platform (Windows now, macOS in phase 3), [`NotSupported`] for a
//! capability a platform lacks, and an in-memory fake in [`fake`] for tests without hardware.

mod audio;
pub mod device;
pub mod fake;
mod hotkeys;
mod keys;
mod passthrough;
pub mod process;
mod proxy;
mod relay;
mod route;
pub mod router;
mod time;
mod unsupported;
mod virtual_mic;
mod volume;
#[cfg(windows)]
mod win;

use std::fmt;

pub use audio::{
    AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream,
};
pub use hotkeys::{Callback, HotkeyRegistration, Hotkeys, PTT_KEYS, VK_LCONTROL, VK_RCONTROL};
pub use keys::{KEYS, KeyStore, PREFIX, load_into_env};
pub use passthrough::{Closed, Passthrough, PassthroughCore};
pub use proxy::ProxySettings;
pub use relay::{Followed, Level, RaiseOwn, Relay, RelayCore};
pub use route::AppRouter;
pub use time::{local_time, now_epoch};
pub use unsupported::NotSupported;
pub use virtual_mic::VirtualMic;
pub use volume::{
    AppVolume, Mixer, OriginalVolume, Session, Visit, app_pids, raise_own, volume_backup_path,
    volume_backup_path_in,
};
#[cfg(windows)]
pub use win::{
    Wasapi, WinHotkeys, WinKeyStore, WinProxySettings, WinRouteOs, WinRouter, WinVolume,
};

/// Why a platform call did not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformError {
    /// This platform has no such capability (the trait's name): the UI hides or explains it.
    Unsupported(&'static str),
    /// The capability exists but the call failed; the message is for the user.
    Failed(String),
}

impl PlatformError {
    pub fn is_unsupported(&self) -> bool {
        matches!(self, PlatformError::Unsupported(_))
    }
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlatformError::Unsupported(what) => {
                write!(f, "{what}: không hỗ trợ trên hệ điều hành này")
            }
            PlatformError::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for PlatformError {}

pub type Result<T> = std::result::Result<T, PlatformError>;
