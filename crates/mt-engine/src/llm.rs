//! The AI providers (`mt/llm.py`): the provider table, and one system + user turn over HTTPS, metered in
//! `usage.jsonl`. Anthropic's calls (`anthropic_chat`, and the summary's streamed call) speak its Messages API directly.
//!
//! `usage::feature` and `usage::retry` are per thread: set them on the thread that polls these calls.

mod anthropic;

use std::fmt;
use std::time::Duration;

use mt_core::events::py_float_repr;
use mt_core::pyjson::{self, Json, code_points};
use mt_core::settings::{Env, PyError};
use mt_core::usage::{self, Clock, Counts};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue};
use serde_json::{Value, json};

pub use anthropic::{
    ANTHROPIC_CHAT_TIMEOUT, ApiError, Message, anthropic_chat, anthropic_error, anthropic_stream,
};
pub(crate) use anthropic::{
    DEFAULT_BASE as ANTHROPIC_BASE, VERSION as ANTHROPIC_VERSION, sdk_proxy,
};

use crate::ApiKey;
use crate::proxy::Proxies;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Anthropic,
    /// OpenAI's chat completions (DeepSeek and OpenRouter speak it too).
    OpenAi,
    Gemini,
}

#[derive(Debug)]
pub struct Provider {
    pub id: &'static str,
    /// Shown in the app.
    pub name: &'static str,
    /// The API key's environment variable (also its Credential Manager name).
    pub env: &'static str,
    /// The default model for meeting summaries: the best one.
    pub summary_model: &'static str,
    pub kind: Kind,
    /// The variable overriding the base URL (tests, proxies).
    pub base_env: &'static str,
    pub base_url: &'static str,
    /// Request fields that turn reasoning off for the short translations, as a JSON object.
    pub no_think: &'static str,
}

/// The providers, in the app's order.
pub static PROVIDERS: [Provider; 5] = [
    Provider {
        id: "anthropic",
        name: "Anthropic (Claude)",
        env: "ANTHROPIC_API_KEY",
        summary_model: "claude-opus-5-5",
        kind: Kind::Anthropic,
        base_env: "",
        base_url: "",
        no_think: "{}",
    },
    Provider {
        id: "openai",
        name: "OpenAI (GPT)",
        env: "OPENAI_API_KEY",
        summary_model: "gpt-5",
        kind: Kind::OpenAi,
        base_env: "OPENAI_BASE_URL",
        base_url: "https://api.openai.com/v1",
        no_think: "{}",
    },
    Provider {
        id: "gemini",
        name: "Google (Gemini)",
        env: "GEMINI_API_KEY",
        summary_model: "gemini-2.5-pro",
        kind: Kind::Gemini,
        base_env: "GEMINI_BASE_URL",
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        no_think: "{}",
    },
    Provider {
        id: "deepseek",
        name: "DeepSeek",
        env: "DEEPSEEK_API_KEY",
        summary_model: "deepseek-v4-pro",
        kind: Kind::OpenAi,
        base_env: "DEEPSEEK_BASE_URL",
        base_url: "https://api.deepseek.com",
        no_think: r#"{"thinking": {"type": "disabled"}}"#,
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        env: "OPENROUTER_API_KEY",
        summary_model: "anthropic/claude-opus-5.5",
        kind: Kind::OpenAi,
        base_env: "OPENROUTER_BASE_URL",
        base_url: "https://openrouter.ai/api/v1",
        no_think: r#"{"reasoning": {"enabled": false}}"#,
    },
];

impl Provider {
    /// The base URL: the override variable when set, else the default; trailing slashes stripped.
    pub fn base(&self, env: Env) -> String {
        var(env, self.base_env)
            .unwrap_or_else(|| self.base_url.into())
            .trim_end_matches('/')
            .into()
    }

    fn no_think_fields(&self) -> serde_json::Map<String, Value> {
        match serde_json::from_str(self.no_think) {
            Ok(Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        }
    }
}

/// Why a call failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// A message for the user (Python's `RuntimeError`).
    User(String),
    /// An exception `mt/llm.py` lets through: its class name and `str()`.
    Unexpected { kind: String, message: String },
    /// An error of the summary's streamed call, for its caller to word.
    Anthropic(ApiError),
}

impl Error {
    /// The Python exception's class name (`APIError` stands for the SDK's error classes).
    pub fn kind(&self) -> &str {
        match self {
            Error::User(_) => "RuntimeError",
            Error::Unexpected { kind, .. } => kind,
            Error::Anthropic(_) => "APIError",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Error::User(m) | Error::Unexpected { message: m, .. } => m.clone(),
            Error::Anthropic(e) => e.message(),
        }
    }

    // What `usage.Call` records: `str(exc)`, or the class name when that is empty.
    fn usage_text(&self) -> String {
        match self.message() {
            m if m.is_empty() => self.kind().into(),
            m => m,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for Error {}

/// Where a call reads its environment (base URLs, the Anthropic key, `MT_USAGE_PATH`), its clock and its proxy.
pub struct Ctx<'a> {
    pub env: Env<'a>,
    pub clock: &'a dyn Clock,
    pub proxies: &'a Proxies,
}

/// One of the user's translation terms.
#[derive(Debug, Clone, PartialEq)]
pub struct Term {
    pub source: String,
    pub target: String,
}

pub const CHAT_TIMEOUT: Duration = Duration::from_secs(300);

pub fn get(id: &str) -> Result<&'static Provider, Error> {
    PROVIDERS
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| Error::User(format!("Nhà cung cấp không hỗ trợ: {id}")))
}

/// The provider's key from the environment, empty when unset or not Unicode.
pub fn api_key(id: &str, env: Env) -> Result<ApiKey, Error> {
    Ok(ApiKey::from(var(env, get(id)?.env).unwrap_or_default()))
}

/// The user's translation terms, to append to a system prompt (empty when there are none).
pub fn glossary(terms: Option<&[Term]>) -> String {
    let Some(terms) = terms.filter(|t| !t.is_empty()) else {
        return String::new();
    };
    let lines: Vec<String> = terms
        .iter()
        .map(|t| {
            if t.target != t.source {
                format!("- {} → {}", t.source, t.target)
            } else {
                format!("- {} (keep as is)", t.source)
            }
        })
        .collect();
    format!(
        "\n\nGlossary (use these translations):\n{}",
        lines.join("\n")
    )
}

/// One system + user turn with a provider other than Anthropic, the reply's text. `fast` turns reasoning off where
/// the provider supports it; a model that refuses that (a 400) is asked again with its default.
#[allow(clippy::too_many_arguments)]
pub async fn chat(
    ctx: &Ctx<'_>,
    provider: &str,
    system: &str,
    user: &str,
    key: &ApiKey,
    model: &str,
    timeout: Duration,
    fast: bool,
) -> Result<String, Error> {
    let p = get(provider)?;
    if p.kind == Kind::Anthropic {
        return Err(unexpected(
            "ValueError",
            "Anthropic goes through the SDK (summary.py, anthropic_chat)",
        ));
    }
    let turn = Turn {
        system,
        user,
        key,
        model,
        timeout,
    };
    let extra = if fast {
        p.no_think_fields()
    } else {
        serde_json::Map::new()
    };
    match metered(ctx, p, &turn, &extra).await {
        Err(Fail::BadRequest(_)) if !extra.is_empty() => {
            match metered(ctx, p, &turn, &serde_json::Map::new()).await {
                Err(Fail::BadRequest(m)) => Err(Error::User(m)),
                other => other.map_err(Fail::into_error),
            }
        }
        other => other.map_err(Fail::into_error),
    }
}

struct Turn<'a> {
    system: &'a str,
    user: &'a str,
    key: &'a ApiKey,
    model: &'a str,
    timeout: Duration,
}

enum Fail {
    BadRequest(String),
    Other(Error),
}

impl Fail {
    fn into_error(self) -> Error {
        match self {
            Fail::BadRequest(m) => Error::User(m),
            Fail::Other(e) => e,
        }
    }
}

impl From<Error> for Fail {
    fn from(e: Error) -> Fail {
        Fail::Other(e)
    }
}

// One try, one usage line, as Python's `_metered`.
async fn metered(
    ctx: &Ctx<'_>,
    p: &Provider,
    turn: &Turn<'_>,
    extra: &serde_json::Map<String, Value>,
) -> Result<String, Fail> {
    let mut call = usage::Call::start(p.id, turn.model, ctx.clock);
    let out = attempt(ctx, p, turn, extra).await;
    let error = match &out {
        Ok((_, counts)) => {
            call.tokens(counts.clone(), None);
            None
        }
        Err(Fail::BadRequest(m)) => Some(m.clone()),
        Err(Fail::Other(e)) => Some(e.usage_text()),
    };
    call.finish(ctx.env, ctx.clock, error.as_deref())
        .map_err(py_error)?;
    out.map(|(text, _)| text)
}

async fn attempt(
    ctx: &Ctx<'_>,
    p: &Provider,
    turn: &Turn<'_>,
    extra: &serde_json::Map<String, Value>,
) -> Result<(String, Counts), Fail> {
    let base = p.base(ctx.env);
    let (url, mut body, header, value) = if p.kind == Kind::OpenAi {
        (
            format!("{base}/chat/completions"),
            json!({"model": turn.model, "messages": [{"role": "system", "content": turn.system},
                                                     {"role": "user", "content": turn.user}]}),
            AUTHORIZATION,
            sensitive(&format!("Bearer {}", turn.key.expose()))?,
        )
    } else {
        (
            format!("{base}/models/{}:generateContent", turn.model),
            json!({"system_instruction": {"parts": [{"text": turn.system}]},
                   "contents": [{"role": "user", "parts": [{"text": turn.user}]}]}),
            HeaderName::from_static("x-goog-api-key"),
            sensitive(turn.key.expose())?,
        )
    };
    if let Value::Object(fields) = &mut body {
        fields.extend(extra.clone());
    }
    let offline = || {
        Fail::Other(Error::User(format!(
            "Không kết nối được {} (kiểm tra mạng).",
            p.name
        )))
    };
    let overridden = var(ctx.env, p.base_env).is_some_and(|v| !v.is_empty());
    if !url_type_known(&url, overridden)? {
        return Err(offline());
    }
    let via = urllib_via(ctx.proxies, &url).map_err(|e| e.map_or_else(offline, Fail::Other))?;
    let client = client(turn.timeout, turn.timeout, via.as_ref()).map_err(|_| offline())?;
    let response = client
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
        .header(header, value)
        .body(serde_json::to_vec(&body).expect("a JSON body"))
        .send()
        .await
        .map_err(|_| offline())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let raw = response.bytes().await.unwrap_or_default();
        return Err(http_error(p, status, turn.model, &raw));
    }
    let raw = response.bytes().await.map_err(|_| offline())?;
    let data = reply_object(&raw)?;
    let text = py_strip(&text_of(p, &data)?).to_string();
    if text.is_empty() {
        return Err(Error::User(format!("{} không trả về nội dung.", p.name)).into());
    }
    let counts = usage_of(p, &data)?;
    Ok((text, counts))
}

/// The proxy urllib sends `url` through: `Err(None)` when it cannot be reached that way (a network error to the
/// caller), `Err(Some(_))` for an error urllib raises.
pub(crate) fn urllib_via(proxies: &Proxies, url: &str) -> Result<Option<Via>, Option<Error>> {
    let (req_type, req_host) = mt_core::proxy::urllib_request(url).unwrap_or_default();
    let route = mt_core::proxy::urllib_route(&proxies.urllib_table(), &req_type, &req_host, |h| {
        proxies.bypass(h)
    })
    .map_err(|e| Some(unexpected(e.kind, &e.message)))?;
    // https tunnels through any proxy with CONNECT, as http.client does; plain http is forwarded only to an http
    // proxy (urllib would open the proxy's own scheme, which this port does not, so it fails rather than go direct).
    match route {
        None => Ok(None),
        Some(r) if req_type == "https" || r.proxy_type == "http" => {
            let default = if req_type == "https" { 443 } else { 80 };
            let (host, port) =
                mt_core::proxy::http_client_address(&r.hostport, default).ok_or(None)?;
            let host = if host.contains(':') {
                format!("[{host}]")
            } else {
                host
            };
            Ok(Some(Via {
                url: format!("http://{host}:{port}"),
                basic: r.basic,
            }))
        }
        Some(_) => Err(None),
    }
}

/// The proxy a call goes through: its address and the `Proxy-Authorization` it is sent.
pub(crate) struct Via {
    url: String,
    basic: Option<String>,
}

// A client that follows no redirect (a 3xx would carry the key to another host) and whose timeout, as Python's
// socket timeout, limits the connect and each read, not the whole call. Its proxy is the one given, never reqwest's
// own pick from the environment.
pub(crate) fn client(
    connect: Duration,
    read: Duration,
    via: Option<&Via>,
) -> reqwest::Result<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .connect_timeout(connect)
        .read_timeout(read)
        .redirect(reqwest::redirect::Policy::none());
    let builder = match via {
        None => builder.no_proxy(),
        Some(via) => {
            let mut proxy = reqwest::Proxy::all(&via.url)?;
            if let Some(basic) = via
                .basic
                .as_deref()
                .and_then(|b| HeaderValue::from_str(b).ok())
            {
                let mut basic = basic;
                basic.set_sensitive(true);
                proxy = proxy.custom_http_auth(basic);
            }
            builder.proxy(proxy)
        }
    };
    builder.build()
}

// A header value holding a key: marked sensitive, and an invalid one refused without echoing it (Python's message
// would hold the key).
pub(crate) fn sensitive(text: &str) -> Result<HeaderValue, Error> {
    let mut value = HeaderValue::from_str(text)
        .map_err(|_| unexpected("ValueError", "Invalid header value"))?;
    value.set_sensitive(true);
    Ok(value)
}

// urllib's `Request`: a URL with no scheme raises `ValueError`; an unknown scheme fails to open (a network error).
// Python's message quotes the URL; built from a base URL override it may hold a secret, so it is left out.
fn url_type_known(url: &str, overridden: bool) -> Result<bool, Error> {
    match url.split_once(':') {
        Some((scheme, _)) if !scheme.is_empty() && !scheme.contains('/') => Ok(matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http" | "https"
        )),
        _ if overridden => Err(unexpected(
            "ValueError",
            "unknown url type: the base URL override has no scheme",
        )),
        _ => Err(unexpected(
            "ValueError",
            &format!("unknown url type: {}", py_repr_str(url)),
        )),
    }
}

fn http_error(p: &Provider, code: u16, model: &str, raw: &[u8]) -> Fail {
    let name = p.name;
    let user = |m: String| Fail::Other(Error::User(m));
    match code {
        401 | 403 => user(format!("Khoá {name} không hợp lệ (tab Cài đặt).")),
        402 => user(format!("Tài khoản {name} đã hết tiền/credit.")),
        429 => user(format!(
            "{name} đang giới hạn tần suất, thử lại sau ít phút."
        )),
        404 => user(format!(
            "{name}: không tìm thấy model “{model}”, hoặc model không nhận loại yêu cầu này (đổi ở tab Cài đặt)."
        )),
        _ => {
            let msg = rstrip_colon(&format!("{name} lỗi {code}: {}", error_detail(raw)));
            if code == 400 {
                Fail::BadRequest(msg)
            } else {
                user(msg)
            }
        }
    }
}

// `json.loads(body).get("error", {})`, then its `message` (or itself when it is not an object); "" when unreadable.
fn error_detail(raw: &[u8]) -> String {
    let Ok(text) = std::str::from_utf8(raw) else {
        return String::new();
    };
    match pyjson::loads(text) {
        Ok(Json::Object(o)) => match pyjson::get(&o, "error") {
            None => String::new(),
            Some(Json::Object(e)) => pyjson::get(e, "message").map(py_str).unwrap_or_default(),
            Some(other) => py_str(other),
        },
        _ => String::new(),
    }
}

// The reply's object: `{}` for a body that is not UTF-8, not JSON or not an object.
fn reply_object(raw: &[u8]) -> Result<Vec<(String, Json)>, Error> {
    let Ok(text) = std::str::from_utf8(raw) else {
        return Ok(vec![]);
    };
    match pyjson::loads(text) {
        Ok(Json::Object(o)) => Ok(o),
        Err(e) if e.recursion => Err(unexpected(
            "RecursionError",
            "maximum recursion depth exceeded while decoding a JSON object from a unicode string",
        )),
        _ => Ok(vec![]),
    }
}

fn empty() -> &'static Json {
    static EMPTY: Json = Json::Object(Vec::new());
    &EMPTY
}

// `x or default`.
fn or<'a>(v: Option<&'a Json>, default: &'a Json) -> &'a Json {
    v.filter(|v| truthy(v)).unwrap_or(default)
}

// `(seq or [{}])[0]`: `None` where Python's `.get` or indexing raises an error `_text_of` catches.
fn first(v: Option<&Json>) -> Result<Option<&Json>, Error> {
    match or(v, empty()) {
        Json::Object(o) if o.is_empty() => Ok(Some(empty())),
        Json::List(items) => Ok(items.first()),
        Json::Object(_) => Err(unexpected("KeyError", "0")),
        _ => Ok(None),
    }
}

// The text in one reply (`_text_of`), before `.strip()`.
fn text_of(p: &Provider, data: &[(String, Json)]) -> Result<String, Error> {
    if let Some(Json::Object(e)) = pyjson::get(data, "error") {
        let message = pyjson::get(e, "message").map(py_str).unwrap_or_default();
        return Err(Error::User(rstrip_colon(&format!(
            "{} lỗi: {message}",
            p.name
        ))));
    }
    if p.kind == Kind::OpenAi {
        let Some(Json::Object(choice)) = first(pyjson::get(data, "choices"))? else {
            return Ok(String::new());
        };
        let Json::Object(message) = or(pyjson::get(choice, "message"), empty()) else {
            return Ok(String::new());
        };
        return match pyjson::get(message, "content") {
            Some(c) if !truthy(c) => Ok(String::new()),
            None => Ok(String::new()),
            Some(Json::Str(s)) => Ok(s.clone()),
            Some(other) => Err(unexpected(
                "AttributeError",
                &format!("'{}' object has no attribute 'strip'", type_name(other)),
            )),
        };
    }
    let Some(Json::Object(candidate)) = first(pyjson::get(data, "candidates"))? else {
        return Ok(String::new());
    };
    let Json::Object(content) = or(pyjson::get(candidate, "content"), empty()) else {
        return Ok(String::new());
    };
    let no_parts = Json::List(vec![]);
    let Json::List(parts) = or(pyjson::get(content, "parts"), &no_parts) else {
        return Ok(String::new());
    };
    let mut text = String::new();
    for part in parts {
        let Json::Object(part) = part else {
            return Ok(String::new());
        };
        if pyjson::get(part, "thought").is_some_and(truthy) {
            continue;
        }
        match pyjson::get(part, "text") {
            None => {}
            Some(Json::Str(s)) => text += s,
            Some(_) => return Ok(String::new()),
        }
    }
    Ok(text)
}

type UsageReader = fn(&Json) -> Result<Counts, PyError>;

fn usage_of(p: &Provider, data: &[(String, Json)]) -> Result<Counts, Error> {
    let (key, from): (_, UsageReader) = if p.kind == Kind::OpenAi {
        ("usage", usage::from_openai)
    } else {
        ("usageMetadata", usage::from_gemini)
    };
    match pyjson::get(data, key) {
        Some(u @ Json::Object(fields)) => from(u).map_err(|e| {
            let message = match e {
                PyError::AttributeError => ["prompt_tokens_details", "completion_tokens_details"]
                    .iter()
                    .filter_map(|k| pyjson::get(fields, k))
                    .find(|v| truthy(v) && !matches!(v, Json::Object(_)))
                    .map(|v| format!("'{}' object has no attribute 'get'", type_name(v)))
                    .unwrap_or_default(),
                PyError::OverflowError if has_infinity(u) => {
                    "cannot convert float infinity to integer".into()
                }
                PyError::OverflowError => "int too large to convert to float".into(),
                _ => String::new(),
            };
            unexpected(e.name(), &message)
        }),
        _ => Ok(vec![]),
    }
}

fn has_infinity(v: &Json) -> bool {
    match v {
        Json::Float(f) => f.is_infinite(),
        Json::Object(o) => o.iter().any(|(_, v)| has_infinity(v)),
        _ => false,
    }
}

fn unexpected(kind: &str, message: &str) -> Error {
    Error::Unexpected {
        kind: kind.into(),
        message: message.into(),
    }
}

fn py_error(e: PyError) -> Error {
    unexpected(e.name(), "")
}

// A variable's value; one that is not Unicode counts as unset.
fn var(env: Env, name: &str) -> Option<String> {
    env(name)?.into_string().ok()
}

fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Int(i) => *i != 0,
        Json::BigInt(_) => true,
        Json::Float(f) => *f != 0.0,
        Json::Str(s) => !s.is_empty(),
        Json::List(l) => !l.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

fn type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Int(_) | Json::BigInt(_) => "int",
        Json::Float(_) => "float",
        Json::Str(_) => "str",
        Json::List(_) => "list",
        Json::Object(_) => "dict",
    }
}

// Python's `str.isspace`.
fn is_py_space(c: char) -> bool {
    matches!(
        c as u32,
        0x9..=0xd | 0x1c..=0x20 | 0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000
    )
}

// `str.strip()`.
fn py_strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

// `str.rstrip(": ")`: the whole trailing run of colons and spaces.
fn rstrip_colon(s: &str) -> String {
    s.trim_end_matches([':', ' ']).into()
}

fn float_str(f: f64) -> String {
    if f.is_nan() {
        "nan".into()
    } else if f.is_infinite() {
        if f > 0.0 { "inf" } else { "-inf" }.into()
    } else {
        py_float_repr(f)
    }
}

// `str(v)` of a value `json.loads` gave.
fn py_str(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        other => py_repr(other),
    }
}

// `repr(v)` of a value `json.loads` gave.
fn py_repr(v: &Json) -> String {
    match v {
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        Json::Int(i) => i.to_string(),
        Json::BigInt(d) => d.clone(),
        Json::Float(f) => float_str(*f),
        Json::Str(s) => py_repr_str(s),
        Json::List(items) => format!(
            "[{}]",
            items.iter().map(py_repr).collect::<Vec<_>>().join(", ")
        ),
        Json::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}: {}", py_repr_str(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

// Code points `str.isprintable()` refuses past ASCII: controls, separators, format characters, surrogates, private
// use and noncharacters (unassigned ones are taken as printable).
fn printable(c: u32) -> bool {
    !matches!(
        c,
        0x80..=0xa0
            | 0xad
            | 0x600..=0x605
            | 0x61c
            | 0x6dd
            | 0x70f
            | 0x180e
            | 0x1680
            | 0x2000..=0x200f
            | 0x2028..=0x202f
            | 0x205f..=0x2064
            | 0x2066..=0x206f
            | 0x3000
            | 0xd800..=0xf8ff
            | 0xfeff
            | 0xfff9..=0xfffb
            | 0xfffe..=0xffff
            | 0xf0000..
    )
}

// `repr(s)`.
fn py_repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in code_points(s) {
        match c {
            0x5c => out += "\\\\",
            0x09 => out += "\\t",
            0x0a => out += "\\n",
            0x0d => out += "\\r",
            c if c == quote as u32 => {
                out.push('\\');
                out.push(quote);
            }
            c if c < 0x20 || c == 0x7f => out += &format!("\\x{c:02x}"),
            c if c < 0x80 || printable(c) => out.push(char::from_u32(c).expect("not a surrogate")),
            c if c <= 0xff => out += &format!("\\x{c:02x}"),
            c if c <= 0xffff => out += &format!("\\u{c:04x}"),
            c => out += &format!("\\U{c:08x}"),
        }
    }
    out.push(quote);
    out
}
