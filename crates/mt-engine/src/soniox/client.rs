//! The Soniox STT connection of `mt/soniox.py`'s `translate()`: the configuration message, the audio frames,
//! `FINALIZE`, the end of the stream, server errors and the usage count, with each server message handed to
//! [`Transcriber`]. The API key is the caller's: it is only put in the `Authorization` header. `tungstenite` logs
//! the handshake, key included, and every frame at trace level: mt-engine caps the `log` facade at info at compile
//! time (its Cargo.toml).

use std::fmt;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, Stream, StreamExt};
use mt_core::events::py_float_repr;
use mt_core::proxy::{ProxyError, WsProxy, basic_auth, ws_build_host};
use mt_core::text::strip;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, client_async_tls_with_config, connect_async_with_config,
};

use super::{Output, Repair, SttError, Transcriber, language_hints, truthy};
use crate::proxy::Proxies;

pub const STT_URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
pub const STT_MODEL: &str = "stt-rt-v6";
/// Soniox's `max_endpoint_delay_ms` (500..3000, API default 2000), tuned from meeting logs.
pub const ENDPOINT_DELAY_MS: i64 = 1500;
/// The sample rate of the PCM16 mono audio sent.
pub const IN_RATE: u32 = 16000;

const URL_VAR: &str = "SONIOX_STT_URL";
const MODEL_VAR: &str = "SONIOX_STT_MODEL";
const DELAY_VAR: &str = "SONIOX_ENDPOINT_DELAY_MS";
/// How long opening and closing wait for the server (the `websockets` defaults Python runs with).
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
/// Python's words for a connection that ended without a close frame, and for the close the client sends.
const LOST: &str = "no close frame received or sent";
const CLIENT_CLOSE: &str = "1000 (OK)";

pub(crate) type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub(crate) type Sink = SplitSink<Ws, Message>;
pub(crate) type Source = SplitStream<Ws>;
type Shared<'a> = Mutex<&'a mut (dyn Meter + Send + 'a)>;

/// Where Soniox STT is, how it is asked to endpoint, and where the proxy settings are read.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub url: String,
    pub model: String,
    pub endpoint_delay_ms: i64,
    pub proxies: Proxies,
}

impl Default for Server {
    fn default() -> Self {
        Server {
            url: STT_URL.into(),
            model: STT_MODEL.into(),
            endpoint_delay_ms: ENDPOINT_DELAY_MS,
            proxies: Proxies::default(),
        }
    }
}

impl Server {
    /// The defaults, overridden by `SONIOX_STT_URL`, `SONIOX_STT_MODEL` and `SONIOX_ENDPOINT_DELAY_MS`; the machine's
    /// proxy.
    pub fn from_env() -> Result<Server, ClientError> {
        Self::from_lookup(|name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()))
    }

    fn from_lookup(var: impl Fn(&str) -> Option<String>) -> Result<Server, ClientError> {
        let endpoint_delay_ms = match var(DELAY_VAR) {
            None => ENDPOINT_DELAY_MS,
            Some(v) => py_int(&v).ok_or_else(|| {
                ClientError::Setting(format!("{DELAY_VAR} is not a whole number"))
            })?,
        };
        Ok(Server {
            url: var(URL_VAR).unwrap_or_else(|| STT_URL.into()),
            model: var(MODEL_VAR).unwrap_or_else(|| STT_MODEL.into()),
            endpoint_delay_ms,
            proxies: Proxies::system(),
        })
    }
}

/// Python's `int()` of a decimal string: surrounding whitespace, a sign, `_` between digits.
fn py_int(text: &str) -> Option<i64> {
    let s = strip(text);
    let (negative, digits) = match s.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let well_formed = !digits.is_empty()
        && !digits.starts_with('_')
        && !digits.ends_with('_')
        && !digits.contains("__")
        && digits.chars().all(|c| c.is_ascii_digit() || c == '_');
    if !well_formed {
        return None;
    }
    let n: i64 = digits.replace('_', "").parse().ok()?;
    Some(if negative { -n } else { n })
}

/// When the stream's first audio sample was captured, on the `clock` given to [`translate`].
pub enum T0 {
    /// Not known: the time the first chunk is sent, less its length.
    AtSend,
    Known(f64),
    /// Asked when the first chunk is sent; `None` or 0 is not known.
    Ask(Box<dyn FnOnce() -> Option<f64> + Send>),
}

/// What is asked of Soniox for one connection.
pub struct Options {
    pub src: String,
    pub dst: String,
    /// Empty: [`language_hints`] of `src` and `dst`.
    pub hints: Vec<String>,
    pub terms: Vec<String>,
    /// False: no translation is asked for (none is billed), speech is passed on as `same`.
    pub translate: bool,
    /// How a term must be translated (Soniox's `translation_terms` objects); sent only when translating.
    pub translation_terms: Vec<Value>,
    pub diarize: bool,
    pub t0: T0,
    pub repair: Option<Repair>,
}

impl Options {
    pub fn new(src: &str, dst: &str) -> Self {
        Options {
            src: src.into(),
            dst: dst.into(),
            hints: Vec::new(),
            terms: Vec::new(),
            translate: true,
            translation_terms: Vec::new(),
            diarize: false,
            t0: T0::AtSend,
            repair: None,
        }
    }
}

/// One item of the audio sent: 16 kHz mono PCM16 bytes, or a request to finalize what was said so far.
#[derive(Clone, Debug, PartialEq)]
pub enum Chunk {
    Audio(Vec<u8>),
    Finalize,
}

pub type AudioError = Box<dyn std::error::Error + Send + Sync>;

/// What a connection is billed for.
pub enum Count {
    /// Seconds of audio sent, silence included.
    AudioS(f64),
    /// Text tokens returned final, transcript and translation.
    Output(u64),
    /// Characters of text sent to be spoken.
    Chars(u64),
    /// Text tokens sent to be spoken, estimated at about 4 characters each.
    Input(u64),
    /// Seconds of speech received.
    AudioOutS(f64),
}

/// The usage meter of one connection (`mt/usage.py`'s `Meter`).
pub trait Meter {
    fn add(&mut self, count: Count);
    /// Records what was counted; `error` is why the connection failed.
    fn flush(&mut self, error: Option<&str>);
}

#[derive(Debug)]
pub enum ClientError {
    /// An env var holds a value that cannot be used.
    Setting(String),
    Connect(String),
    /// Soniox reported an error (`error_code`), in Python's words.
    Server(String),
    /// The connection ended other than normally, in the words of Python's `websockets`.
    Closed(String),
    Message(SttError),
    Audio(AudioError),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ClientError::Setting(why) | ClientError::Server(why) | ClientError::Closed(why) => {
                f.write_str(why)
            }
            ClientError::Connect(why) => write!(f, "cannot connect to Soniox STT: {why}"),
            ClientError::Message(e) => write!(f, "{e}"),
            ClientError::Audio(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ClientError {}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Flushes the meter with no error when the session is dropped before it ends, as Python does on cancellation.
struct FlushOnDrop<'m, 'a>(Option<&'m Shared<'a>>);

impl Drop for FlushOnDrop<'_, '_> {
    fn drop(&mut self) {
        if let Some(meter) = self.0 {
            lock(meter).flush(None);
        }
    }
}

/// One Soniox STT connection: sends the configuration and the audio, hands every output of [`Transcriber`] to
/// `emit` until the server finishes or closes, then counts the usage in `meter`. `clock` is the monotonic clock (s)
/// token times are reported on.
pub async fn translate<S>(
    server: &Server,
    api_key: &str,
    options: Options,
    audio: S,
    clock: &(dyn Fn() -> f64 + Sync),
    meter: &mut (dyn Meter + Send),
    emit: &mut (dyn FnMut(Output) + Send),
) -> Result<(), ClientError>
where
    S: Stream<Item = Result<Chunk, AudioError>> + Send,
{
    let meter: Shared = Mutex::new(meter);
    let mut dropped = FlushOnDrop(Some(&meter));
    let result = session(server, api_key, options, audio, clock, &meter, emit).await;
    dropped.0 = None;
    let error = result.as_ref().err().map(|e| match e.to_string() {
        t if t.is_empty() => "error".to_string(),
        t => t,
    });
    lock(&meter).flush(error.as_deref());
    result
}

fn config(server: &Server, o: &Options) -> Value {
    let hints = if o.hints.is_empty() {
        language_hints(&o.src, &o.dst)
    } else {
        o.hints.clone()
    };
    let mut cfg = json!({
        "model": server.model,
        "audio_format": "pcm_s16le",
        "sample_rate": IN_RATE,
        "num_channels": 1,
        "language_hints": hints,
        "enable_language_identification": true,
        "enable_endpoint_detection": true,
        "max_endpoint_delay_ms": server.endpoint_delay_ms,
        "endpoint_latency_adjustment_level": 2,
        "endpoint_sensitivity": 0.3,
    });
    if o.translate {
        cfg["translation"] = json!({"type": "one_way", "target_language": o.dst});
    }
    if o.diarize {
        cfg["enable_speaker_diarization"] = json!(true);
    }
    let mut context = Map::new();
    if !o.terms.is_empty() {
        context.insert("terms".into(), json!(o.terms));
    }
    if o.translate && !o.translation_terms.is_empty() {
        context.insert(
            "translation_terms".into(),
            Value::Array(o.translation_terms.clone()),
        );
    }
    if !context.is_empty() {
        cfg["context"] = Value::Object(context);
    }
    cfg
}

async fn session<S>(
    server: &Server,
    api_key: &str,
    options: Options,
    audio: S,
    clock: &(dyn Fn() -> f64 + Sync),
    meter: &Shared<'_>,
    emit: &mut (dyn FnMut(Output) + Send),
) -> Result<(), ClientError>
where
    S: Stream<Item = Result<Chunk, AudioError>> + Send,
{
    let ws = open(&server.url, api_key, &server.proxies)
        .await
        .map_err(|e| ClientError::Connect(e.to_string()))?;
    let (mut sink, mut source) = ws.split();
    sink.send(Message::text(config(server, &options).to_string()))
        .await
        .map_err(|e| ClientError::Closed(e.to_string()))?;

    let Options {
        translate,
        repair,
        t0,
        ..
    } = options;
    let mut machine = Transcriber::new(translate, repair);
    let (ask, known) = match t0 {
        T0::AtSend => (None, None),
        T0::Known(t) => (None, Some(t)),
        T0::Ask(f) => (Some(f), None),
    };
    if let Some(t) = known {
        machine.set_t0(t);
    }
    let t0 = Mutex::new(known);
    let closing = AtomicBool::new(false);

    let (machine, received) = {
        let mut sender = pin!(send(&mut sink, audio, ask, &t0, clock, meter, &closing));
        let mut receiver = pin!(receive(
            &mut source,
            machine,
            &t0,
            meter,
            &closing,
            &mut *emit
        ));
        let mut sending = true;
        loop {
            tokio::select! {
                biased;
                (machine, r) = &mut receiver => break (machine, r),
                r = &mut sender, if sending => {
                    r?;
                    sending = false;
                }
            }
        }
    };
    close(&mut sink, &mut source).await;
    received?;
    let (_, outputs, ()) = in_pool(machine, |m, out| m.finish(out)).await;
    outputs.into_iter().for_each(&mut *emit);
    Ok(())
}

async fn send<S>(
    sink: &mut Sink,
    audio: S,
    mut ask: Option<Box<dyn FnOnce() -> Option<f64> + Send>>,
    t0: &Mutex<Option<f64>>,
    clock: &(dyn Fn() -> f64 + Sync),
    meter: &Shared<'_>,
    closing: &AtomicBool,
) -> Result<(), ClientError>
where
    S: Stream<Item = Result<Chunk, AudioError>> + Send,
{
    let mut audio = pin!(audio);
    while let Some(item) = audio.next().await {
        let pcm = match item {
            Ok(Chunk::Audio(pcm)) => pcm,
            Ok(Chunk::Finalize) => {
                if sink
                    .send(Message::text(r#"{"type": "finalize"}"#))
                    .await
                    .is_err()
                {
                    return Ok(());
                }
                continue;
            }
            Err(e) => {
                closing.store(true, Ordering::Relaxed);
                let _ = sink.send(close_frame()).await;
                // Python's sender is cancelled once the receive loop sees the server answer this close, so the
                // error is lost then; it surfaces only when the server does not answer.
                tokio::time::sleep(CLOSE_TIMEOUT).await;
                return Err(ClientError::Audio(e));
            }
        };
        let seconds = pcm.len() as f64 / f64::from(2 * IN_RATE);
        {
            let mut t0 = lock(t0);
            if t0.is_none() {
                let told = ask.take().and_then(|f| f()).filter(|t| *t != 0.0);
                *t0 = Some(told.unwrap_or_else(|| clock() - seconds));
            }
        }
        // a send that fails means the connection is closing: the receive side reports why
        if sink.send(Message::binary(pcm)).await.is_err() {
            return Ok(());
        }
        lock(meter).add(Count::AudioS(seconds));
    }
    let _ = sink.send(Message::text("")).await;
    Ok(())
}

async fn receive(
    source: &mut Source,
    mut machine: Transcriber,
    t0: &Mutex<Option<f64>>,
    meter: &Shared<'_>,
    closing: &AtomicBool,
    emit: &mut (dyn FnMut(Output) + Send),
) -> (Transcriber, Result<(), ClientError>) {
    loop {
        let text = match source.next().await {
            None
            | Some(Err(
                WsError::Io(_) | WsError::Protocol(ProtocolError::ResetWithoutClosingHandshake),
            )) => return (machine, Err(lost(closing.load(Ordering::Relaxed)))),
            Some(Err(e)) => return (machine, Err(ClientError::Closed(e.to_string()))),
            Some(Ok(Message::Text(t))) => t.to_string(),
            Some(Ok(Message::Binary(b))) => match String::from_utf8(b.to_vec()) {
                Ok(t) => t,
                Err(_) => {
                    let why = SttError::Malformed("a binary message that is not UTF-8".into());
                    return (machine, Err(ClientError::Message(why)));
                }
            },
            Some(Ok(Message::Close(frame))) => {
                return (machine, closed(frame, closing.load(Ordering::Relaxed)));
            }
            Some(Ok(_)) => continue,
        };
        let r: Value = match serde_json::from_str(&text) {
            Ok(r) => r,
            Err(e) => {
                return (
                    machine,
                    Err(ClientError::Message(SttError::Malformed(e.to_string()))),
                );
            }
        };
        if let Some(why) = server_error(&r, "STT") {
            return (machine, Err(ClientError::Server(why)));
        }
        let finals = count_finals(&r);
        if finals > 0 {
            lock(meter).add(Count::Output(finals));
        }
        let told = *lock(t0);
        if let (None, Some(t)) = (machine.t0(), told) {
            machine.set_t0(t);
        }
        let (back, outputs, result) = in_pool(machine, move |m, out| m.message(&text, out)).await;
        machine = back;
        outputs.into_iter().for_each(&mut *emit);
        match result {
            Ok(true) => return (machine, Ok(())),
            Ok(false) => {}
            Err(e) => return (machine, Err(ClientError::Message(e))),
        }
    }
}

/// The connection ended without the server's close frame, in the words of Python's `websockets`.
pub(crate) fn lost(client_closed: bool) -> ClientError {
    ClientError::Closed(if client_closed {
        format!("sent {CLIENT_CLOSE}; no close frame received")
    } else {
        LOST.into()
    })
}

/// A close with a normal code (or none) ends the stream as `finished` does; another is an error, in the words of
/// Python's `websockets` (which answers a server's close with the same frame).
pub(crate) fn closed(frame: Option<CloseFrame>, client_closed: bool) -> Result<(), ClientError> {
    let Some(f) = frame else { return Ok(()) };
    let code = u16::from(f.code);
    if matches!(code, 1000 | 1001 | 1005) {
        return Ok(());
    }
    let explanation = match code {
        1002 => "protocol error",
        1003 => "unsupported data",
        1006 => "abnormal closure [internal]",
        1007 => "invalid frame payload data",
        1008 => "policy violation",
        1009 => "message too big",
        1010 => "mandatory extension",
        1011 => "internal error",
        1012 => "service restart",
        1013 => "try again later",
        1014 => "bad gateway",
        1015 => "TLS handshake failure [internal]",
        3000..=3999 => "registered",
        4000..=4999 => "private use",
        _ => "unknown",
    };
    let mut close = format!("{code} ({explanation})");
    if !f.reason.is_empty() {
        close = format!("{close} {}", f.reason);
    }
    Err(ClientError::Closed(if client_closed {
        format!("sent {CLIENT_CLOSE}; then received {close}")
    } else {
        format!("received {close}; then sent {close}")
    }))
}

/// Python's `_check(r, what)`: the error a message with an `error_code` fails the connection with, in Python's words.
pub(super) fn server_error(r: &Value, what: &str) -> Option<String> {
    let code = r.get("error_code").filter(|c| truthy(c))?;
    Some(format!(
        "Soniox {what} {} {}: {}",
        py_str(code),
        r.get("error_type").map_or(String::new(), py_str),
        r.get("error_message").map_or_else(|| "None".into(), py_str)
    ))
}

/// Python's `str()` of a JSON scalar (a list or object is written as JSON).
pub(crate) fn py_str(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (_, Some(u), _) => u.to_string(),
            (_, _, Some(f)) => py_float_repr(f),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

/// Final tokens other than `<end>` and `<fin>`: the text tokens billed. 0 when a token is not an object: Python's
/// count fails there, before anything is added.
fn count_finals(r: &Value) -> u64 {
    r.get("tokens")
        .and_then(Value::as_array)
        .filter(|tokens| tokens.iter().all(Value::is_object))
        .map_or(0, |tokens| {
            tokens
                .iter()
                .filter(|t| {
                    t.get("is_final").is_some_and(truthy)
                        && !matches!(
                            t.get("text").and_then(Value::as_str),
                            Some("<end>" | "<fin>")
                        )
                })
                .count() as u64
        })
}

/// Why opening a Soniox connection failed.
pub(crate) enum Opening {
    TimedOut,
    BadKey,
    Failed(WsError),
    /// The proxy cannot be used or refused the tunnel, in Python's words.
    Proxy(ProxyError),
}

impl fmt::Display for Opening {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Opening::TimedOut => f.write_str("timed out during opening handshake"),
            Opening::BadKey => f.write_str("the API key cannot be sent in a header"),
            Opening::Failed(e) => write!(f, "{e}"),
            Opening::Proxy(e) => write!(f, "{e}"),
        }
    }
}

/// Opens a WebSocket as Python's `websockets.connect` does: the key in a sensitive `Authorization` header, no message
/// size limit, no Nagle delay (asyncio sets `TCP_NODELAY`), through the proxy `websockets` would pick, given up
/// after 10 s.
pub(crate) async fn open(url: &str, api_key: &str, proxies: &Proxies) -> Result<Ws, Opening> {
    let mut request = url.into_client_request().map_err(Opening::Failed)?;
    let mut auth =
        HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| Opening::BadKey)?;
    auth.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, auth);
    let limits = WebSocketConfig::default()
        .max_message_size(None)
        .max_frame_size(None);
    let uri = request.uri().clone();
    let secure = uri.scheme_str() == Some("wss");
    let host = uri
        .host()
        .unwrap_or("")
        .trim_matches(['[', ']'])
        .to_lowercase();
    let port = uri
        .port_u16()
        .filter(|p| *p != 0)
        .unwrap_or(if secure { 443 } else { 80 });
    let proxy = proxies
        .websocket(&host, port, secure)
        .map_err(Opening::Proxy)?;
    let opening = async {
        let (ws, _) = match proxy {
            None => connect_async_with_config(request, Some(limits), true).await,
            Some(proxy) => {
                let tcp = tunnel(&proxy, &host, port, secure).await?;
                client_async_tls_with_config(request, tcp, Some(limits), None).await
            }
        }
        .map_err(Opening::Failed)?;
        Ok(ws)
    };
    tokio::time::timeout(OPEN_TIMEOUT, opening)
        .await
        .map_err(|_| Opening::TimedOut)?
}

/// `websockets`' `connect_http_proxy`: a `CONNECT host:port` with `Host` (and `Proxy-Authorization` when the proxy URL
/// has credentials), then a 2xx answer, or the proxy's refusal in Python's words. No `User-Agent`: the port sends
/// no header describing the Python client.
async fn tunnel(
    proxy: &WsProxy,
    host: &str,
    port: u16,
    secure: bool,
) -> Result<TcpStream, Opening> {
    let io = |e| Opening::Failed(WsError::Io(e));
    let mut tcp = TcpStream::connect((proxy.host.as_str(), proxy.port))
        .await
        .map_err(io)?;
    tcp.set_nodelay(true).map_err(io)?;
    let mut head = format!(
        "CONNECT {} HTTP/1.1\r\nHost: {}\r\n",
        ws_build_host(host, port, secure, true),
        ws_build_host(host, port, secure, false)
    );
    if let (Some(user), Some(password)) = (&proxy.username, &proxy.password) {
        head += &format!(
            "Proxy-Authorization: {}\r\n",
            basic_auth(format!("{user}:{password}").as_bytes())
        );
    }
    head += "\r\n";
    tcp.write_all(head.as_bytes()).await.map_err(io)?;
    match connect_answer(&mut tcp).await {
        Some(code) if (200..300).contains(&code) => Ok(tcp),
        Some(code) => Err(Opening::Proxy(ProxyError {
            kind: "InvalidProxyStatus",
            message: format!("proxy rejected connection: HTTP {code}"),
        })),
        None => Err(Opening::Proxy(ProxyError {
            kind: "InvalidProxyMessage",
            message: "did not receive a valid HTTP response from proxy".into(),
        })),
    }
}

/// The status code of the proxy's answer to `CONNECT`, read as `websockets`' `Response.parse(proxy=True)` reads it:
/// `None` for anything it would refuse, a connection that ends or fails mid-answer included.
async fn connect_answer(tcp: &mut TcpStream) -> Option<u16> {
    const MAX_LINE: usize = 8192;
    const MAX_HEADERS: usize = 128;
    // Byte by byte, so nothing past the proxy's answer is taken from the stream the handshake reads next.
    async fn line(tcp: &mut TcpStream) -> Option<Vec<u8>> {
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        while line.last() != Some(&b'\n') {
            if line.len() > MAX_LINE || tcp.read(&mut byte).await.ok()? == 0 {
                return None;
            }
            line.push(byte[0]);
        }
        line.strip_suffix(b"\r\n").map(<[u8]>::to_vec)
    }
    let value = |v: &[u8]| {
        v.iter()
            .all(|&b| b == b'\t' || (0x20..0x7f).contains(&b) || b >= 0x80)
    };
    let status = line(tcp).await?;
    let mut parts = status.splitn(3, |&b| b == b' ');
    let (protocol, code, reason) = (parts.next()?, parts.next()?, parts.next()?);
    if !matches!(protocol, b"HTTP/1.1" | b"HTTP/1.0")
        || code.is_empty()
        || code.len() > 18
        || !code.iter().all(u8::is_ascii_digit)
        || !value(reason)
    {
        return None;
    }
    let code: u64 = std::str::from_utf8(code).ok()?.parse().ok()?;
    let code = u16::try_from(code)
        .ok()
        .filter(|c| (100..600).contains(c))?;
    for _ in 0..=MAX_HEADERS {
        let header = line(tcp).await?;
        if header.is_empty() {
            return Some(code);
        }
        let (name, rest) = header.split_at(header.iter().position(|&b| b == b':')?);
        let token = |b: &u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b);
        if name.is_empty() || !name.iter().all(token) || !value(&rest[1..]) {
            return None;
        }
    }
    None
}

/// Runs `f` on the machine on tokio's blocking pool: a misheard sentence's repair may block up to its timeout.
async fn in_pool<R: Send + 'static>(
    mut machine: Transcriber,
    f: impl FnOnce(&mut Transcriber, &mut dyn FnMut(Output)) -> R + Send + 'static,
) -> (Transcriber, Vec<Output>, R) {
    let job = tokio::task::spawn_blocking(move || {
        let mut outputs = Vec::new();
        let r = f(&mut machine, &mut |o| outputs.push(o));
        (machine, outputs, r)
    });
    match job.await {
        Ok(done) => done,
        Err(e) => match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("the Soniox message handler did not finish: {e}"),
        },
    }
}

pub(crate) fn close_frame() -> Message {
    Message::Close(Some(CloseFrame {
        code: CloseCode::Normal,
        reason: "".into(),
    }))
}

/// Python's `ws.close()`: a normal close, then the server's answer, waited for up to the close timeout.
pub(crate) async fn close(sink: &mut Sink, source: &mut Source) {
    let _ = sink.send(close_frame()).await;
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        while source.next().await.is_some() {}
    })
    .await;
}
