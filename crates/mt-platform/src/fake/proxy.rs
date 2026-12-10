use mt_core::proxy::InternetSettings;

use crate::ProxySettings;

/// A registry holding the given Internet Settings (`None`: no such key).
#[derive(Clone, Debug, Default)]
pub struct FakeProxySettings(pub Option<InternetSettings>);

impl ProxySettings for FakeProxySettings {
    fn internet_settings(&self) -> Option<InternetSettings> {
        self.0.clone()
    }
}
