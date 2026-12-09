//! Where the network clients read the proxy settings: the process's environment and the user's Internet Settings,
//! as the Python app's libraries read them on Windows, or fixed values for tests.

use std::fmt;
use std::sync::OnceLock;

use mt_core::proxy::{self, InternetSettings, ProxyError, Table, WsProxy};

/// The source of the proxy settings. The default is no proxy at all; [`Proxies::system`] is the machine's.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Proxies(Source);

#[derive(Clone, PartialEq, Eq)]
enum Source {
    System,
    Fixed {
        environ: Table,
        settings: Option<InternetSettings>,
    },
}

impl Default for Source {
    fn default() -> Self {
        Source::Fixed {
            environ: vec![],
            settings: None,
        }
    }
}

impl fmt::Debug for Proxies {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self.0 {
            Source::System => "Proxies::system()",
            Source::Fixed { .. } => "Proxies::fixed(..)",
        })
    }
}

impl Proxies {
    /// The process's environment variables and the current user's registry, read when a client asks.
    pub fn system() -> Proxies {
        Proxies(Source::System)
    }

    /// These environment variables (as `os.environ` holds them) and this registry key (`None`: missing).
    pub fn fixed(vars: Vec<(String, String)>, settings: Option<InternetSettings>) -> Proxies {
        Proxies(Source::Fixed {
            environ: proxy::environ(&vars),
            settings,
        })
    }

    fn environ(&self) -> Table {
        match &self.0 {
            Source::System => {
                let vars: Vec<(String, String)> = std::env::vars_os()
                    .map(|(k, v)| {
                        (
                            k.to_string_lossy().into_owned(),
                            v.to_string_lossy().into_owned(),
                        )
                    })
                    .collect();
                proxy::environ(&vars)
            }
            Source::Fixed { environ, .. } => environ.clone(),
        }
    }

    fn settings(&self) -> Option<InternetSettings> {
        match &self.0 {
            Source::System => system_settings(),
            Source::Fixed { settings, .. } => settings.clone(),
        }
    }

    /// `urllib.request.getproxies()` now.
    pub(crate) fn getproxies(&self) -> Table {
        proxy::getproxies(&self.environ(), self.settings().as_ref())
    }

    /// The table urllib's opener holds: from the machine, read once per process, as Python builds its opener once.
    pub(crate) fn urllib_table(&self) -> Table {
        static OPENER: OnceLock<Table> = OnceLock::new();
        match self.0 {
            Source::System => OPENER.get_or_init(|| self.getproxies()).clone(),
            Source::Fixed { .. } => self.getproxies(),
        }
    }

    /// `urllib.request.proxy_bypass(host)`, read now.
    pub(crate) fn bypass(&self, host: &str) -> bool {
        proxy::proxy_bypass(host, &self.environ(), self.settings().as_ref())
    }

    /// The HTTP proxy a WebSocket to `host:port` goes through, as `websockets` picks it. A SOCKS or `https://` proxy
    /// is an error: the port does not speak them, and it never goes direct past a proxy the user set.
    pub(crate) fn websocket(
        &self,
        host: &str,
        port: u16,
        secure: bool,
    ) -> Result<Option<WsProxy>, ProxyError> {
        let environ = self.environ();
        let Some(url) = proxy::ws_get_proxy(host, port, secure, &environ, self.settings().as_ref())
        else {
            return Ok(None);
        };
        let p = proxy::ws_parse_proxy(&url)?;
        match p.scheme.as_str() {
            "http" => Ok(Some(p)),
            s if s.starts_with("socks") => Err(ProxyError {
                kind: "ImportError",
                message: "connecting through a SOCKS proxy requires python-socks".into(),
            }),
            _ => Err(ProxyError {
                kind: "ValueError",
                message: "connecting through an https:// proxy is not supported".into(),
            }),
        }
    }
}

#[cfg(windows)]
fn system_settings() -> Option<InternetSettings> {
    use mt_platform::ProxySettings;
    mt_platform::WinProxySettings.internet_settings()
}

#[cfg(not(windows))]
fn system_settings() -> Option<InternetSettings> {
    None
}
