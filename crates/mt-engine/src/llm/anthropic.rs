//! Anthropic's Messages API over HTTPS, as the `anthropic` SDK 2.15 calls it for `llm.anthropic_chat` and for the
//! summary (`summary._anthropic`): the same body fields and auth, the SDK's retries, its error texts.

use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use mt_core::pyjson::{self, Json};
use mt_core::usage;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use super::{Ctx, Error, Via, client, py_error, py_str, py_strip, sensitive, unexpected, var};
use crate::ApiKey;

pub(crate) const DEFAULT_BASE: &str = "https://api.anthropic.com";
pub(crate) const VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
// The SDK's default limits for the summary: 5 s to connect, 600 s per read.
const STREAM_CONNECT: Duration = Duration::from_secs(5);
const STREAM_READ: Duration = Duration::from_secs(600);
pub const ANTHROPIC_CHAT_TIMEOUT: Duration = Duration::from_secs(30);
const TIMEOUT_TEXT: &str = "Request timed out or interrupted. This could be due to a network timeout, dropped \
                            connection, or request cancellation. See \
                            https://docs.anthropic.com/en/api/errors#long-requests for more details.";
const NO_KEY: &str = "\"Could not resolve authentication method. Expected one of api_key, auth_token, or credentials \
                      to be set. Or for the `Authorization` header to be explicitly omitted\"";

/// An Anthropic API error, as the SDK raises it.
#[derive(Debug, Clone, PartialEq)]
pub enum ApiError {
    /// An error status (or an `error` event of a stream, under the stream's status).
    Status {
        code: u16,
        message: String,
    },
    Timeout,
    Connection,
}

impl ApiError {
    /// The SDK exception's `str()`.
    pub fn message(&self) -> String {
        match self {
            ApiError::Status { message, .. } => message.clone(),
            ApiError::Timeout => TIMEOUT_TEXT.into(),
            ApiError::Connection => "Connection error.".into(),
        }
    }
}

/// What the summary's stream gave: its text blocks joined, why it stopped, the model that answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub text: String,
    pub stop_reason: Option<String>,
    pub model: String,
}

/// An Anthropic API error in the user's words (`llm.anthropic_error`).
pub fn anthropic_error(e: &ApiError) -> String {
    match e {
        ApiError::Status { code: 401, .. } => {
            "Khoá Anthropic API không hợp lệ (tab Cài đặt).".into()
        }
        ApiError::Status { code: 429, .. } => {
            "Anthropic API đang giới hạn tần suất, thử lại sau ít phút.".into()
        }
        ApiError::Timeout => "Anthropic API trả lời quá lâu, thử lại.".into(),
        ApiError::Status { code, message } => format!("Anthropic API lỗi {code}: {message}"),
        ApiError::Connection => "Không kết nối được Anthropic API (kiểm tra mạng).".into(),
    }
}

/// A short translation by Claude, reasoning off; one retry, as `llm.anthropic_chat`. Without a key, the
/// environment's `ANTHROPIC_API_KEY`.
pub async fn anthropic_chat(
    ctx: &Ctx<'_>,
    system: &str,
    user: &str,
    key: Option<&ApiKey>,
    model: &str,
    timeout: Duration,
) -> Result<String, Error> {
    let body = json!({"model": model, "max_tokens": 4096, "system": system, "thinking": {"type": "disabled"},
                      "output_config": {"effort": "low"}, "messages": [{"role": "user", "content": user}]});
    let via = sdk_proxy(ctx)?;
    let mut call = usage::Call::start("anthropic", model, ctx.clock);
    let got = async {
        let auth = auth(key, ctx)?;
        let Answer::Body(raw) = send(
            ctx,
            via.as_ref(),
            &auth,
            None,
            &body,
            timeout,
            timeout,
            1,
            true,
        )
        .await?
        else {
            unreachable!("a buffered send answers with the body")
        };
        let Some(Ok(Json::Object(message))) = std::str::from_utf8(&raw).ok().map(pyjson::loads)
        else {
            return Err(unexpected("JSONDecodeError", "the reply is not JSON"));
        };
        let reply = Reply::of(&message);
        let counts = usage::from_anthropic(&reply.usage).map_err(py_error)?;
        Ok::<_, Error>((reply, counts))
    }
    .await;
    let reply = match got {
        Ok((reply, counts)) => {
            call.tokens(counts, Some(&reply.message.model));
            call.finish(ctx.env, ctx.clock, None).map_err(py_error)?;
            reply.message
        }
        Err(e) => {
            call.finish(ctx.env, ctx.clock, Some(&e.usage_text()))
                .map_err(py_error)?;
            return Err(match e {
                Error::Anthropic(e) => Error::User(anthropic_error(&e)),
                other => other,
            });
        }
    };
    let stop = reply.stop_reason.as_deref();
    if stop == Some("refusal") {
        return Err(Error::User("Claude từ chối dịch đoạn này.".into()));
    }
    if stop == Some("max_tokens") {
        return Err(Error::User(
            "Bản dịch bị cắt vì quá dài: chọn đoạn ngắn hơn.".into(),
        ));
    }
    Ok(py_strip(&reply.text).into())
}

/// The summary's call (`summary._anthropic`): streamed, with the server-side fallback beta, up to two retries. The
/// caller gives the prompt and words the errors (`Error::Anthropic`).
pub async fn anthropic_stream(
    ctx: &Ctx<'_>,
    system: &str,
    user: &str,
    key: Option<&ApiKey>,
    model: &str,
) -> Result<Message, Error> {
    let body = json!({"model": model, "max_tokens": 16000, "system": system, "output_config": {"effort": "medium"},
                      "fallbacks": "default", "messages": [{"role": "user", "content": user}], "stream": true});
    let via = sdk_proxy(ctx)?;
    let mut call = usage::Call::start("anthropic", model, ctx.clock);
    let got = async {
        let auth = auth(key, ctx)?;
        let Answer::Stream(response) = send(
            ctx,
            via.as_ref(),
            &auth,
            Some(FALLBACK_BETA),
            &body,
            STREAM_CONNECT,
            STREAM_READ,
            2,
            false,
        )
        .await?
        else {
            unreachable!("an unbuffered send answers with the response")
        };
        let reply = read_stream(response).await?;
        let counts = usage::from_anthropic(&reply.usage).map_err(py_error)?;
        Ok::<_, Error>((reply, counts))
    }
    .await;
    match got {
        Ok((reply, counts)) => {
            call.tokens(counts, Some(&reply.message.model));
            call.finish(ctx.env, ctx.clock, None).map_err(py_error)?;
            Ok(reply.message)
        }
        Err(e) => {
            call.finish(ctx.env, ctx.clock, Some(&e.usage_text()))
                .map_err(py_error)?;
            Err(e)
        }
    }
}

// The SDK's key: the one given, else `ANTHROPIC_API_KEY`; sent as a bearer token.
fn auth(key: Option<&ApiKey>, ctx: &Ctx<'_>) -> Result<HeaderValue, Error> {
    let key = match key.filter(|k| !k.expose().is_empty()) {
        Some(k) => k.clone(),
        None => match var(ctx.env, "ANTHROPIC_API_KEY").filter(|k| !k.is_empty()) {
            Some(k) => ApiKey::from(k),
            None => return Err(unexpected("TypeError", NO_KEY)),
        },
    };
    sensitive(&format!("Bearer {}", key.expose()))
}

struct Reply {
    message: Message,
    usage: Json,
}

impl Reply {
    fn of(m: &[(String, Json)]) -> Reply {
        let text = match pyjson::get(m, "content") {
            Some(Json::List(blocks)) => blocks
                .iter()
                .filter_map(|b| match b {
                    Json::Object(b)
                        if pyjson::get(b, "type") == Some(&Json::Str("text".into())) =>
                    {
                        match pyjson::get(b, "text") {
                            Some(Json::Str(t)) => Some(t.as_str()),
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .collect(),
            _ => String::new(),
        };
        Reply {
            message: Message {
                text,
                stop_reason: string(pyjson::get(m, "stop_reason")),
                model: string(pyjson::get(m, "model")).unwrap_or_default(),
            },
            usage: pyjson::get(m, "usage").cloned().unwrap_or(Json::Null),
        }
    }
}

fn string(v: Option<&Json>) -> Option<String> {
    match v {
        Some(Json::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

// The proxy the SDK's client sends to: its mounts are built with the client, before the call is metered, so a proxy
// URL it refuses fails the call whatever the target.
pub(crate) fn sdk_proxy(ctx: &Ctx<'_>) -> Result<Option<Via>, Error> {
    let mounts = mt_core::proxy::sdk_mounts(&ctx.proxies.getproxies());
    if mounts.is_empty() {
        return Ok(None);
    }
    let chosen = mt_core::proxy::sdk_proxy_for(&mounts, &base(ctx))
        .map_err(|e| unexpected(e.kind, &e.message))?;
    Ok(chosen.map(|p| Via {
        url: p.url(),
        basic: p.basic,
    }))
}

fn base(ctx: &Ctx<'_>) -> String {
    let mut base = var(ctx.env, "ANTHROPIC_BASE_URL").unwrap_or_else(|| DEFAULT_BASE.into());
    if !base.ends_with('/') {
        base.push('/');
    }
    base + "v1/messages"
}

enum Answer {
    Stream(reqwest::Response),
    Body(Vec<u8>),
}

// The SDK's request loop: a timeout, a lost connection, 408, 409, 429 and 5xx are asked again (unless the answer
// says `x-should-retry: false`), at most `retries` times. A buffered body is read inside the loop, as httpx does
// for a call that is not streamed, so a stall in it is a timeout that is retried.
#[allow(clippy::too_many_arguments)]
async fn send(
    ctx: &Ctx<'_>,
    via: Option<&Via>,
    auth: &HeaderValue,
    beta: Option<&str>,
    body: &Value,
    connect: Duration,
    read: Duration,
    retries: u32,
    buffered: bool,
) -> Result<Answer, Error> {
    let fail = |e: ApiError| Error::Anthropic(e);
    let client = client(connect, read, via).map_err(|_| fail(ApiError::Connection))?;
    let url = base(ctx);
    let body = serde_json::to_vec(body).expect("a JSON body");
    let mut taken = 0;
    loop {
        let left = retries - taken;
        let mut request = client
            .post(&url)
            .header(AUTHORIZATION, auth.clone())
            .header("anthropic-version", VERSION)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .body(body.clone());
        if let Some(beta) = beta {
            request = request.header("anthropic-beta", beta);
        }
        let wait = match request.send().await {
            Ok(response) if response.status().is_success() && !buffered => {
                return Ok(Answer::Stream(response));
            }
            Ok(response) if response.status().is_success() => match response.bytes().await {
                Ok(raw) => return Ok(Answer::Body(raw.to_vec())),
                Err(e) if left == 0 => return Err(fail(transport(&e))),
                Err(_) => retry_wait(taken, None),
            },
            Ok(response) => {
                if left == 0 || !should_retry(&response) {
                    let code = response.status().as_u16();
                    let raw = response.bytes().await.unwrap_or_default();
                    return Err(fail(status_error(code, &raw)));
                }
                retry_wait(taken, Some(response.headers()))
            }
            Err(e) if left == 0 => return Err(fail(transport(&e))),
            Err(_) => retry_wait(taken, None),
        };
        tokio::time::sleep(wait).await;
        taken += 1;
    }
}

fn transport(e: &reqwest::Error) -> ApiError {
    if e.is_timeout() {
        ApiError::Timeout
    } else {
        ApiError::Connection
    }
}

fn should_retry(response: &reqwest::Response) -> bool {
    match response
        .headers()
        .get("x-should-retry")
        .and_then(|v| v.to_str().ok())
    {
        Some("true") => true,
        Some("false") => false,
        _ => matches!(response.status().as_u16(), 408 | 409 | 429 | 500..),
    }
}

// `retry-after-ms`, else `retry-after` in seconds; else 0.5 s doubling per retry, at most 8 s, less a jitter of up
// to a quarter.
fn retry_wait(taken: u32, headers: Option<&HeaderMap>) -> Duration {
    let header = |name: &str| {
        headers?
            .get(name)?
            .to_str()
            .ok()?
            .trim()
            .parse::<f64>()
            .ok()
    };
    let asked = header("retry-after-ms")
        .map(|ms| ms / 1000.0)
        .or_else(|| header("retry-after"));
    if let Some(s) = asked.filter(|s| *s > 0.0) {
        return Duration::from_secs_f64(s.min(4_294_967.0));
    }
    let jitter = 1.0 - 0.25 * random();
    Duration::from_secs_f64((0.5 * 2f64.powi(taken.min(1000) as i32)).min(8.0) * jitter)
}

fn random() -> f64 {
    (RandomState::new().hash_one(0u8) >> 11) as f64 / (1u64 << 53) as f64
}

// `Error code: {status} - {str(json)}`, else the body's text, else `Error code: {status}`.
fn status_error(code: u16, raw: &[u8]) -> ApiError {
    let text = String::from_utf8_lossy(raw);
    let text = py_strip(&text);
    let message = match pyjson::loads(text) {
        Ok(body) => format!("Error code: {code} - {}", py_str(&body)),
        Err(_) if text.is_empty() => format!("Error code: {code}"),
        Err(_) => text.into(),
    };
    ApiError::Status { code, message }
}

enum Block {
    Text(String),
    Other,
}

struct Snapshot {
    model: String,
    content: Vec<Block>,
    stop_reason: Option<String>,
    usage: Vec<(String, Json)>,
}

// The SDK's `accumulate_event` over the server-sent events, then the final message.
async fn read_stream(mut response: reqwest::Response) -> Result<Reply, Error> {
    let status = response.status().as_u16();
    let mut snapshot: Option<Snapshot> = None;
    let mut buffer: Vec<u8> = vec![];
    let (mut event, mut data) = (String::new(), Vec::<String>::new());
    loop {
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => return Err(Error::Anthropic(transport(&e))),
        };
        buffer.extend_from_slice(&chunk);
        while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !event.is_empty() || !data.is_empty() {
                    apply(&mut snapshot, status, &event, &data.join("\n"))?;
                }
                event.clear();
                data.clear();
            } else if let Some(v) = line.strip_prefix("event:") {
                event = v.strip_prefix(' ').unwrap_or(v).into();
            } else if let Some(v) = line.strip_prefix("data:") {
                data.push(v.strip_prefix(' ').unwrap_or(v).into());
            }
        }
    }
    let Some(s) = snapshot else {
        return Err(unexpected("AssertionError", "the stream sent no message"));
    };
    let text = s
        .content
        .iter()
        .filter_map(|b| match b {
            Block::Text(t) => Some(t.as_str()),
            Block::Other => None,
        })
        .collect();
    Ok(Reply {
        message: Message {
            text,
            stop_reason: s.stop_reason,
            model: s.model,
        },
        usage: Json::Object(s.usage),
    })
}

fn apply(
    snapshot: &mut Option<Snapshot>,
    status: u16,
    event: &str,
    data: &str,
) -> Result<(), Error> {
    if event == "error" {
        let message = match pyjson::loads(data) {
            Ok(body) => py_str(&body),
            Err(_) if data.is_empty() => format!("Error code: {status}"),
            Err(_) => data.into(),
        };
        return Err(Error::Anthropic(ApiError::Status {
            code: status,
            message,
        }));
    }
    if !matches!(
        event,
        "message_start"
            | "message_delta"
            | "message_stop"
            | "content_block_start"
            | "content_block_delta"
            | "content_block_stop"
    ) {
        return Ok(());
    }
    let Ok(Json::Object(e)) = pyjson::loads(data) else {
        return Err(unexpected(
            "JSONDecodeError",
            "an event that is not a JSON object",
        ));
    };
    let field = |o: &[(String, Json)], k: &str| match pyjson::get(o, k) {
        Some(Json::Object(v)) => v.clone(),
        _ => vec![],
    };
    if event == "message_start" {
        let m = field(&e, "message");
        *snapshot = Some(Snapshot {
            model: string(pyjson::get(&m, "model")).unwrap_or_default(),
            content: vec![],
            stop_reason: string(pyjson::get(&m, "stop_reason")),
            usage: field(&m, "usage"),
        });
        return Ok(());
    }
    let Some(s) = snapshot.as_mut() else {
        return Err(unexpected(
            "RuntimeError",
            &format!("Unexpected event order, got {event} before \"message_start\""),
        ));
    };
    match event {
        "content_block_start" => {
            let block = field(&e, "content_block");
            match string(pyjson::get(&block, "type")).as_deref() {
                Some("text") => s.content.push(Block::Text(
                    string(pyjson::get(&block, "text")).unwrap_or_default(),
                )),
                Some("fallback") => {
                    s.model =
                        string(pyjson::get(&field(&block, "to"), "model")).unwrap_or_default();
                    s.content.push(Block::Other);
                }
                _ => s.content.push(Block::Other),
            }
        }
        "content_block_delta" => {
            let index = match pyjson::get(&e, "index") {
                Some(Json::Int(i)) => usize::try_from(*i).ok(),
                _ => None,
            };
            let delta = field(&e, "delta");
            let Some(block) = index.and_then(|i| s.content.get_mut(i)) else {
                return Err(unexpected("IndexError", "list index out of range"));
            };
            if let (Block::Text(text), Some("text_delta")) =
                (block, string(pyjson::get(&delta, "type")).as_deref())
            {
                *text += &string(pyjson::get(&delta, "text")).unwrap_or_default();
            }
        }
        "message_delta" => {
            s.stop_reason = string(pyjson::get(&field(&e, "delta"), "stop_reason"));
            let counts = field(&e, "usage");
            set(
                &mut s.usage,
                "output_tokens",
                pyjson::get(&counts, "output_tokens")
                    .cloned()
                    .unwrap_or(Json::Null),
            );
            for k in [
                "input_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ] {
                if let Some(v) = pyjson::get(&counts, k).filter(|v| **v != Json::Null) {
                    set(&mut s.usage, k, v.clone());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn set(entries: &mut Vec<(String, Json)>, key: &str, value: Json) {
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = value,
        None => entries.push((key.into(), value)),
    }
}
