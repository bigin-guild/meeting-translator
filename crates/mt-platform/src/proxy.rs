use mt_core::proxy::InternetSettings;

/// The user's proxy settings in the registry, read only.
pub trait ProxySettings {
    /// `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`'s `ProxyEnable`, `ProxyServer` and
    /// `ProxyOverride`; `None` when the key cannot be opened.
    fn internet_settings(&self) -> Option<InternetSettings>;
}
