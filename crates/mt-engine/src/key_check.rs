//! Whether a service accepts a key, asked before the key is saved: each service's list call, which costs nothing and
//! sends no audio or text, with the key in a header (never in the URL), through the proxy the service's calls use.

use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderName, HeaderValue};

use crate::ApiKey;
use crate::llm::{
    self, ANTHROPIC_BASE, ANTHROPIC_VERSION, Ctx, Kind, Provider, Via, client, sdk_proxy,
    sensitive, urllib_via,
};

/// Soniox's model list: any key of the account may read it.
pub const SONIOX_MODELS_URL: &str = "https://api.soniox.com/v1/models";
pub const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Valid,
    Rejected,
    /// The service did not say: the key is neither accepted nor refused.
    Unreachable(Why),
}

/// Why a check got no answer; holds no URL, header or key, so it may be printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Timeout,
    Connect,
    /// A status that says nothing about the key (5xx, 429, a redirect).
    Status(u16),
    /// The proxy settings cannot carry the call.
    Proxy,
    NoService,
}

impl Why {
    pub fn describe(&self) -> String {
        match self {
            Why::Timeout => "timeout".into(),
            Why::Connect => "connect".into(),
            Why::Status(code) => format!("HTTP {code}"),
            Why::Proxy => "proxy".into(),
            Why::NoService => "no such service".into(),
        }
    }
}

/// The Soniox key at `url` (the app gives [`SONIOX_MODELS_URL`]).
pub async fn check_soniox(url: &str, key: &ApiKey, ctx: &Ctx<'_>, timeout: Duration) -> Verdict {
    let Ok(value) = sensitive(&format!("Bearer {}", key.expose())) else {
        return Verdict::Rejected;
    };
    let via = match urllib_via(ctx.proxies, url) {
        Ok(via) => via,
        Err(_) => return Verdict::Unreachable(Why::Proxy),
    };
    get(
        url,
        via,
        vec![(AUTHORIZATION, value)],
        timeout,
        &[401, 403],
        None,
    )
    .await
}

/// An AI provider's key, at its base URL (`*_BASE_URL` honoured as by its calls).
pub async fn check_provider(
    p: &Provider,
    key: &ApiKey,
    ctx: &Ctx<'_>,
    timeout: Duration,
) -> Verdict {
    let refused = |_| Verdict::Rejected;
    let mut says_refused = None;
    let (url, headers, via, rejecting): (_, _, _, &[u16]) = match p.kind {
        Kind::Anthropic => {
            let base = (ctx.env)("ANTHROPIC_BASE_URL")
                .and_then(|v| v.into_string().ok())
                .unwrap_or_else(|| ANTHROPIC_BASE.into());
            let value = match sensitive(key.expose()) {
                Ok(v) => v,
                Err(e) => return refused(e),
            };
            let headers = vec![
                (HeaderName::from_static("x-api-key"), value),
                (
                    HeaderName::from_static("anthropic-version"),
                    HeaderValue::from_static(ANTHROPIC_VERSION),
                ),
            ];
            let via = match sdk_proxy(ctx) {
                Ok(via) => via,
                Err(_) => return Verdict::Unreachable(Why::Proxy),
            };
            (
                format!("{}/v1/models", base.trim_end_matches('/')),
                headers,
                via,
                &[401, 403],
            )
        }
        Kind::OpenAi | Kind::Gemini => {
            let base = p.base(ctx.env);
            let (url, header, value, rejecting): (_, _, _, &[u16]) = match (p.kind, p.id) {
                // OpenRouter lists its models to anyone: only its key endpoint needs the key
                (_, "openrouter") => (
                    format!("{base}/key"),
                    AUTHORIZATION,
                    sensitive(&format!("Bearer {}", key.expose())),
                    &[401, 403],
                ),
                (Kind::Gemini, _) => {
                    // Gemini answers a key it does not know with 400 API_KEY_INVALID, and other refusals
                    // (an unserved region, say) with 400 too
                    says_refused = Some((400, "API_KEY_INVALID"));
                    (
                        format!("{base}/models"),
                        HeaderName::from_static("x-goog-api-key"),
                        sensitive(key.expose()),
                        &[401, 403],
                    )
                }
                _ => (
                    format!("{base}/models"),
                    AUTHORIZATION,
                    sensitive(&format!("Bearer {}", key.expose())),
                    &[401, 403],
                ),
            };
            let value = match value {
                Ok(v) => v,
                Err(e) => return refused(e),
            };
            let via = match urllib_via(ctx.proxies, &url) {
                Ok(via) => via,
                Err(_) => return Verdict::Unreachable(Why::Proxy),
            };
            (url, vec![(header, value)], via, rejecting)
        }
    };
    get(&url, via, headers, timeout, rejecting, says_refused).await
}

/// The key named `name` (one of `mt_platform::KEYS`) checked with its service, blocking this thread.
pub fn check(name: &str, key: &ApiKey, ctx: &Ctx<'_>) -> Verdict {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Verdict::Unreachable(Why::Connect);
    };
    if name == "SONIOX_API_KEY" {
        return runtime.block_on(check_soniox(SONIOX_MODELS_URL, key, ctx, TIMEOUT));
    }
    match llm::PROVIDERS.iter().find(|p| p.env == name) {
        Some(p) => runtime.block_on(check_provider(p, key, ctx, TIMEOUT)),
        None => Verdict::Unreachable(Why::NoService),
    }
}

async fn get(
    url: &str,
    via: Option<Via>,
    headers: Vec<(HeaderName, HeaderValue)>,
    timeout: Duration,
    rejecting: &[u16],
    says_refused: Option<(u16, &str)>,
) -> Verdict {
    let Ok(client) = client(timeout, timeout, via.as_ref()) else {
        return Verdict::Unreachable(Why::Connect);
    };
    let mut request = client.get(url);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    match request.send().await {
        Ok(response) => match response.status().as_u16() {
            200..=299 => Verdict::Valid,
            code if rejecting.contains(&code) => Verdict::Rejected,
            code => match says_refused {
                Some((status, reason)) if status == code => match response.text().await {
                    Ok(body) if body.contains(reason) => Verdict::Rejected,
                    _ => Verdict::Unreachable(Why::Status(code)),
                },
                _ => Verdict::Unreachable(Why::Status(code)),
            },
        },
        Err(e) if e.is_timeout() => Verdict::Unreachable(Why::Timeout),
        Err(_) => Verdict::Unreachable(Why::Connect),
    }
}
