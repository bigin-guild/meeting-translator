//! The Soniox TTS connection of `mt/soniox.py`'s `_TTS`: one connection opened ahead of the first sentence and kept
//! warm with `keep_alive` (the server closes idle ones after about 40 s, and a cold one costs about 1.5 s), one short
//! stream per sentence. The API key is the caller's: it is only put in the `Authorization` header (see
//! [`super::client`] on `tungstenite`'s trace logs).

use std::fmt;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{FutureExt, SinkExt, StreamExt};
use mt_core::events::Event;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::client::{CLOSE_TIMEOUT, Count, Meter, Opening, Ws, lock, open, server_error};
use super::truthy;
use crate::ApiKey;
use crate::proxy::Proxies;

pub const TTS_URL: &str = "wss://tts-rt.soniox.com/tts-websocket";
pub const TTS_MODEL: &str = "tts-rt-v2";
/// The sample rate of the PCM16 mono speech returned.
pub const OUT_RATE: u32 = 24000;
/// Seconds without use after which the keeper sends `keep_alive`.
pub const KEEPALIVE_S: f64 = 25.0;

const URL_VAR: &str = "SONIOX_TTS_URL";
const MODEL_VAR: &str = "SONIOX_TTS_MODEL";
const KEEP_EVERY: Duration = Duration::from_secs(2);

/// Where Soniox TTS is, which model speaks, and where the proxy settings are read.
#[derive(Clone, Debug, PartialEq)]
pub struct TtsServer {
    pub url: String,
    pub model: String,
    pub proxies: Proxies,
}

impl Default for TtsServer {
    fn default() -> Self {
        TtsServer {
            url: TTS_URL.into(),
            model: TTS_MODEL.into(),
            proxies: Proxies::default(),
        }
    }
}

impl TtsServer {
    /// The defaults, overridden by `SONIOX_TTS_URL` and `SONIOX_TTS_MODEL`; the machine's proxy.
    pub fn from_env() -> TtsServer {
        let var = |name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        TtsServer {
            url: var(URL_VAR).unwrap_or_else(|| TTS_URL.into()),
            model: var(MODEL_VAR).unwrap_or_else(|| TTS_MODEL.into()),
            proxies: Proxies::system(),
        }
    }
}

#[derive(Debug)]
pub enum TtsError {
    /// The handshake was refused or the URL is unusable (not retried, as Python's `InvalidStatus`).
    Connect(String),
    /// Soniox reported an error (`error_code`), in Python's words.
    Server(String),
    /// A server message the client cannot read.
    Message(String),
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            TtsError::Connect(why) => write!(f, "cannot connect to Soniox TTS: {why}"),
            TtsError::Server(why) => f.write_str(why),
            TtsError::Message(why) => write!(f, "malformed Soniox TTS message: {why}"),
        }
    }
}

impl std::error::Error for TtsError {}

/// How a stream attempt failed: the connection went away (retried, as Python's `ConnectionClosed` and `OSError`),
/// [`Tts::close`] was called, or an error the sentence fails with.
enum Fail {
    Lost,
    Closed,
    Fatal(TtsError),
}

impl From<TtsError> for Fail {
    fn from(e: TtsError) -> Self {
        Fail::Fatal(e)
    }
}

fn malformed(why: impl Into<String>) -> Fail {
    Fail::Fatal(TtsError::Message(why.into()))
}

struct Conn {
    ws: Option<Ws>,
    n: u64,
    last_used: f64,
}

struct Inner {
    server: TtsServer,
    api_key: ApiKey,
    language: String,
    voice: String,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    meter: Mutex<Box<dyn Meter + Send>>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
    /// One user of the connection at a time: a sentence or a keeper round.
    conn: tokio::sync::Mutex<Conn>,
    /// Set by [`Tts::close`], so a sentence waiting on the server ends instead of holding the connection.
    closing: watch::Sender<bool>,
}

/// One persistent Soniox TTS connection, one stream per sentence.
pub struct Tts {
    inner: Arc<Inner>,
    keeper: Mutex<Option<JoinHandle<()>>>,
}

/// Emits `tts_end` when a sentence ends, fails or is dropped, as Python's `finally`.
struct EndOnDrop<'a>(&'a Inner);

impl Drop for EndOnDrop<'_> {
    fn drop(&mut self) {
        (self.0.emit)(Event::TtsEnd { track: 0 });
    }
}

impl Tts {
    /// `clock` is the monotonic clock (s) idle time is measured on; `meter` counts what is billed; `emit` gets
    /// `tts_start`, `audio`, `tts_end` (track 0) and `error`.
    pub fn new(
        server: TtsServer,
        api_key: &str,
        language: &str,
        voice: &str,
        clock: Arc<dyn Fn() -> f64 + Send + Sync>,
        meter: Box<dyn Meter + Send>,
        emit: Box<dyn Fn(Event) + Send + Sync>,
    ) -> Tts {
        let last_used = clock();
        Tts {
            inner: Arc::new(Inner {
                server,
                api_key: api_key.into(),
                language: language.into(),
                voice: voice.into(),
                clock,
                meter: Mutex::new(meter),
                emit,
                conn: tokio::sync::Mutex::new(Conn {
                    ws: None,
                    n: 0,
                    last_used,
                }),
                closing: watch::Sender::new(false),
            }),
            keeper: Mutex::new(None),
        }
    }

    /// Opens the connection in the background and keeps it alive: a [`Tts::keep`] round every 2 s, until a round
    /// fails.
    pub fn start(&self) {
        let inner = Arc::clone(&self.inner);
        let keeper = tokio::spawn(async move {
            while !*inner.closing.borrow() && inner.keep().await.is_ok() {
                tokio::time::sleep(KEEP_EVERY).await;
            }
        });
        if let Some(old) = lock(&self.keeper).replace(keeper) {
            old.abort();
        }
    }

    /// One keeper round: opens the connection when there is none, or sends `keep_alive` once it was not used for
    /// [`KEEPALIVE_S`]. A lost connection is dropped, to be opened again by the next round or sentence.
    pub async fn keep(&self) -> Result<(), TtsError> {
        self.inner.keep().await
    }

    /// Reads `text` as one stream, between `tts_start` and `tts_end`. `voice` and `language` (`None` or empty: the
    /// connection's) and `speed` (clamped to 0.7..1.3) are this sentence's. `Ok(false)`: the connection dropped and
    /// the sentence was not read in full (an `error` was emitted).
    pub async fn say(
        &self,
        text: &str,
        voice: Option<&str>,
        language: Option<&str>,
        speed: f64,
    ) -> Result<bool, TtsError> {
        let inner = &*self.inner;
        (inner.emit)(Event::TtsStart {
            track: 0,
            text: text.into(),
        });
        let _end = EndOnDrop(inner);
        let voice = voice.filter(|v| !v.is_empty()).unwrap_or(&inner.voice);
        let language = language
            .filter(|l| !l.is_empty())
            .unwrap_or(&inner.language);
        let mut conn = inner.conn.lock().await;
        let done = inner.say(&mut conn, text, voice, language, speed).await?;
        conn.last_used = (inner.clock)();
        Ok(done)
    }

    /// Ends a sentence still waiting on the server, stops the keeper, flushes the usage and closes the connection.
    pub async fn close(&self) {
        self.inner.closing.send_replace(true);
        if let Some(keeper) = lock(&self.keeper).take() {
            keeper.abort();
        }
        let mut conn = self.inner.conn.lock().await;
        lock(&self.inner.meter).flush(None);
        if let Some(mut ws) = conn.ws.take() {
            close(&mut ws).await;
        }
    }
}

impl Drop for Tts {
    fn drop(&mut self) {
        if let Some(keeper) = lock(&self.keeper).take() {
            keeper.abort();
        }
    }
}

impl Inner {
    async fn ensure(&self, conn: &mut Conn) -> Result<(), Fail> {
        if conn.ws.is_none() {
            let ws = open(
                &self.server.url,
                self.api_key.expose(),
                &self.server.proxies,
            )
            .await
            .map_err(|e| match e {
                Opening::TimedOut
                | Opening::Failed(
                    WsError::Io(_)
                    | WsError::Tls(_)
                    | WsError::ConnectionClosed
                    | WsError::AlreadyClosed,
                ) => Fail::Lost,
                other => Fail::Fatal(TtsError::Connect(other.to_string())),
            })?;
            conn.ws = Some(ws);
            conn.last_used = (self.clock)();
        }
        Ok(())
    }

    async fn keep(&self) -> Result<(), TtsError> {
        if *self.closing.borrow() {
            return Ok(());
        }
        let mut guard = self.conn.lock().await;
        let conn = &mut *guard;
        let idle = (self.clock)() - conn.last_used;
        let lost = match conn.ws.as_mut() {
            None => match self.ensure(conn).await {
                Ok(()) => false,
                Err(Fail::Lost | Fail::Closed) => true,
                Err(Fail::Fatal(e)) => return Err(e),
            },
            Some(ws) if idle >= KEEPALIVE_S => {
                let sent = ws.send(Message::text(json!({"keep_alive": true}).to_string()));
                if sent.await.is_ok() {
                    conn.last_used = (self.clock)();
                    false
                } else {
                    true
                }
            }
            Some(_) => false,
        };
        if lost {
            conn.ws = None;
        }
        Ok(())
    }

    async fn say(
        &self,
        conn: &mut Conn,
        text: &str,
        voice: &str,
        language: &str,
        speed: f64,
    ) -> Result<bool, TtsError> {
        let mut attempt = 1;
        loop {
            let mut got_audio = false;
            match self
                .stream(conn, text, voice, language, speed, &mut got_audio)
                .await
            {
                Ok(()) => return Ok(true),
                Err(Fail::Fatal(e)) => return Err(e),
                Err(Fail::Closed) => {}
                Err(Fail::Lost) => conn.ws = None,
            }
            if got_audio || attempt == 2 || *self.closing.borrow() {
                (self.emit)(Event::Error(format!(
                    "TTS connection lost while speaking: {}",
                    py_repr(text)
                )));
                return Ok(false);
            }
            attempt += 1;
        }
    }

    async fn stream(
        &self,
        conn: &mut Conn,
        text: &str,
        voice: &str,
        language: &str,
        speed: f64,
        got_audio: &mut bool,
    ) -> Result<(), Fail> {
        let mut closing = self.closing.subscribe();
        if *closing.borrow_and_update() {
            return Err(Fail::Closed);
        }
        tokio::select! {
            biased;
            _ = closing.changed() => return Err(Fail::Closed),
            opened = self.ensure(conn) => opened?,
        }
        if *closing.borrow_and_update() {
            return Err(Fail::Closed);
        }
        conn.n += 1;
        let sid = format!("s{}", conn.n);
        let mut cfg = json!({
            "stream_id": sid,
            "model": self.server.model,
            "language": language,
            "voice": voice,
            "audio_format": "pcm_s16le",
            "sample_rate": OUT_RATE,
        });
        // Python's min(1.3, max(0.7, speed)) gives 0.7 for NaN, where clamp keeps NaN
        let speed = round2(if speed.is_nan() {
            0.7
        } else {
            speed.clamp(0.7, 1.3)
        });
        if speed != 1.0 {
            cfg["speed"] = json!(speed);
        }
        let Some(ws) = conn.ws.as_mut() else {
            return Err(Fail::Lost);
        };
        let said = json!({"stream_id": sid, "text": text, "text_end": true});
        for msg in [cfg, said] {
            ws.send(Message::text(msg.to_string()))
                .await
                .map_err(|_| Fail::Lost)?;
        }
        let chars = text.chars().count() as u64;
        {
            let mut meter = lock(&self.meter);
            meter.add(Count::Chars(chars));
            meter.add(Count::Input(
                ((chars as f64 / 4.0).round_ties_even() as u64).max(1),
            ));
        }
        let mut stopping = false;
        loop {
            // once closing, only the messages already received are handled
            let next = if stopping {
                match ws.next().now_or_never() {
                    Some(next) => next,
                    None => return Err(Fail::Closed),
                }
            } else {
                tokio::select! {
                    biased;
                    _ = closing.changed() => {
                        stopping = true;
                        continue;
                    }
                    next = ws.next() => next,
                }
            };
            let raw = match next {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return Err(Fail::Lost),
                Some(Ok(Message::Text(t))) => t.to_string(),
                Some(Ok(Message::Binary(b))) => String::from_utf8(b.to_vec())
                    .map_err(|_| malformed("a binary message that is not UTF-8"))?,
                Some(Ok(_)) => continue,
            };
            let r: Value = serde_json::from_str(&raw).map_err(|e| malformed(e.to_string()))?;
            if !r.is_object() {
                return Err(malformed("a message that is not an object"));
            }
            match r.get("stream_id") {
                None | Some(Value::Null) => {}
                Some(Value::String(s)) if *s == sid => {}
                Some(_) => continue,
            }
            if let Some(why) = server_error(&r, "TTS") {
                return Err(TtsError::Server(why).into());
            }
            if let Some(audio) = r.get("audio").filter(|a| truthy(a)) {
                let pcm = decode(audio)?;
                *got_audio = true;
                lock(&self.meter).add(Count::AudioOutS(pcm.len() as f64 / f64::from(2 * OUT_RATE)));
                (self.emit)(Event::Audio { track: 0, pcm });
            }
            if r.get("terminated").is_some_and(truthy) {
                return Ok(());
            }
        }
    }
}

/// Python's `b64decode` without `validate` (binascii's non-strict `a2b_base64`): characters outside the alphabet
/// are skipped, the data ends at the padding that completes a quad, trailing bits are dropped.
fn decode(audio: &Value) -> Result<Vec<u8>, Fail> {
    let text = audio
        .as_str()
        .ok_or_else(|| malformed("audio that is not a string"))?;
    if !text.is_ascii() {
        return Err(malformed("audio that is not ASCII"));
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut quad_pos, mut pads, mut left) = (0u32, 0u32, 0u8);
    for b in text.bytes() {
        if b == b'=' {
            if quad_pos >= 2 {
                pads += 1;
                if quad_pos + pads >= 4 {
                    return Ok(out);
                }
            }
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        pads = 0;
        match quad_pos {
            0 => left = v,
            1 => {
                out.push((left << 2) | (v >> 4));
                left = v & 0x0f;
            }
            2 => {
                out.push((left << 4) | (v >> 2));
                left = v & 0x03;
            }
            _ => out.push((left << 6) | v),
        }
        quad_pos = (quad_pos + 1) % 4;
    }
    match quad_pos {
        0 => Ok(out),
        1 => Err(malformed(
            "audio that is not base64: one character more than a multiple of 4",
        )),
        _ => Err(malformed("audio that is not base64: incorrect padding")),
    }
}

/// Python's `round(x, 2)`: the decimal value of `x` rounded half to even, which Rust's formatting also does.
fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

/// Python's `repr()` of a string.
fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in s.chars() {
        let u = c as u32;
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if printable(c) => out.push(c),
            _ if u < 0x100 => {
                let _ = write!(out, "\\x{u:02x}");
            }
            _ if u < 0x10000 => {
                let _ = write!(out, "\\u{u:04x}");
            }
            _ => {
                let _ = write!(out, "\\U{u:08x}");
            }
        }
    }
    out.push(quote);
    out
}

/// Python's `str.isprintable()` of one character: not in Cc, Cf, Co, Zl, Zp, or Zs other than space (Unicode 15).
/// Unassigned code points (Cn) are taken as printable.
fn printable(c: char) -> bool {
    let u = c as u32;
    let other = c.is_control()
        || matches!(
            u,
            0x00AD
                | 0x0600..=0x0605
                | 0x061C
                | 0x06DD
                | 0x070F
                | 0x0890..=0x0891
                | 0x08E2
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x2064
                | 0x2066..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0001
                | 0xE0020..=0xE007F
        )
        || matches!(u, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD);
    let separator = matches!(
        u,
        0x00A0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    );
    !(other || separator)
}

/// Python's `ws.close()`: a normal close, then the server's answer, all within the close timeout.
async fn close(ws: &mut Ws) {
    let frame = CloseFrame {
        code: CloseCode::Normal,
        reason: "".into(),
    };
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        if ws.send(Message::Close(Some(frame))).await.is_ok() {
            while ws.next().await.is_some() {}
        }
    })
    .await;
}
