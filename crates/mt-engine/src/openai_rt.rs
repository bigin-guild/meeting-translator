//! The OpenAI gpt-realtime-translate engine of `mt/openai_rt.py`: one WebSocket, speech in, translated speech and
//! transcripts out (no prompt, glossary or voice choice). For the command line only, behind the `openai` feature. The
//! API key is the caller's: it is only put in the `Authorization` header. `tungstenite` logs the handshake, key
//! included, and every frame at trace level: mt-engine caps the `log` facade at info at compile time (its Cargo.toml).

use std::fmt;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::{SinkExt, Stream, StreamExt};
use mt_core::events::Event;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use crate::proxy::Proxies;
use crate::soniox::client::{
    CLOSE_TIMEOUT, ClientError, Sink, Source, close, close_frame, closed, lost, open, py_str,
};

pub const URL: &str = "wss://api.openai.com/v1/realtime/translations?model=gpt-realtime-translate";
pub const TRANSCRIBE_MODEL: &str = "gpt-realtime-whisper";
/// The sample rate of the PCM16 mono audio sent.
pub const IN_RATE: u32 = 24000;
/// The sample rate of the PCM16 mono audio received.
pub const OUT_RATE: u32 = 24000;
/// How long translated output may still drain after the end of the audio.
pub const DRAIN: Duration = Duration::from_secs(15);

const URL_VAR: &str = "OPENAI_RT_URL";
const MODEL_VAR: &str = "OPENAI_RT_TRANSCRIBE_MODEL";

/// Where the translation model is, which model writes the source-language transcript, and where the proxy
/// settings are read.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub url: String,
    pub transcribe_model: String,
    pub proxies: Proxies,
}

impl Default for Server {
    fn default() -> Self {
        Server {
            url: URL.into(),
            transcribe_model: TRANSCRIBE_MODEL.into(),
            proxies: Proxies::default(),
        }
    }
}

impl Server {
    /// The defaults, overridden by `OPENAI_RT_URL` and `OPENAI_RT_TRANSCRIBE_MODEL`; the machine's proxy.
    pub fn from_env() -> Server {
        let var = |name: &str| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        Server {
            url: var(URL_VAR).unwrap_or_else(|| URL.into()),
            transcribe_model: var(MODEL_VAR).unwrap_or_else(|| TRANSCRIBE_MODEL.into()),
            proxies: Proxies::system(),
        }
    }
}

/// What one connection asks for. The source language is detected.
pub struct Options {
    pub dst: String,
    /// False: the translated speech is dropped (captions only).
    pub want_audio: bool,
    /// Near-field noise reduction, for a microphone; off for system audio.
    pub near_field: bool,
    pub drain: Duration,
}

impl Options {
    pub fn new(dst: &str) -> Self {
        Options {
            dst: dst.into(),
            want_audio: true,
            near_field: true,
            drain: DRAIN,
        }
    }
}

pub type AudioError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug)]
pub enum Error {
    Connect(String),
    /// The connection ended other than normally, in the words of Python's `websockets`.
    Closed(String),
    /// A message OpenAI does not send.
    Message(String),
    Audio(AudioError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Connect(why) => write!(f, "cannot connect to OpenAI realtime: {why}"),
            Error::Closed(why) => f.write_str(why),
            Error::Message(why) => write!(f, "OpenAI realtime message not understood: {why}"),
            Error::Audio(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

fn from_client(e: ClientError) -> Error {
    Error::Closed(e.to_string())
}

/// A lost connection in the words of Python's `websockets`; any other error is a frame the protocol does not allow,
/// on which `websockets` fails the connection too.
fn ws_error(e: WsError, client_closed: bool) -> Error {
    match e {
        WsError::Io(_) | WsError::Protocol(ProtocolError::ResetWithoutClosingHandshake) => {
            from_client(lost(client_closed))
        }
        e => Error::Message(e.to_string()),
    }
}

/// One connection: sends the session update and the audio (PCM16 mono at [`IN_RATE`], silence included), hands
/// `src` and `dst` text deltas, `audio` (PCM16 mono at [`OUT_RATE`]) and `error` to `emit` until the server closes the
/// session, then `endpoint`.
pub async fn translate<S>(
    server: &Server,
    api_key: &str,
    options: Options,
    audio: S,
    emit: &mut (dyn FnMut(Event) + Send),
) -> Result<(), Error>
where
    S: Stream<Item = Result<Vec<u8>, AudioError>> + Send,
{
    let ws = open(&server.url, api_key, &server.proxies)
        .await
        .map_err(|e| Error::Connect(e.to_string()))?;
    let (mut sink, mut source) = ws.split();
    let update = json!({"type": "session.update", "session": session(server, &options)});
    sink.send(Message::text(update.to_string()))
        .await
        .map_err(|e| ws_error(e, false))?;

    let closing = AtomicBool::new(false);
    let received = {
        let mut sender = pin!(send(&mut sink, audio, options.drain, &closing));
        let mut receiver = pin!(receive(
            &mut source,
            options.want_audio,
            &closing,
            &mut *emit
        ));
        let mut sending = true;
        loop {
            tokio::select! {
                biased;
                r = &mut receiver => break r,
                r = &mut sender, if sending => {
                    r?;
                    sending = false;
                }
            }
        }
    };
    close(&mut sink, &mut source).await;
    received?;
    emit(Event::Endpoint);
    Ok(())
}

fn session(server: &Server, o: &Options) -> Value {
    let mut input = json!({"transcription": {"model": server.transcribe_model}});
    if o.near_field {
        input["noise_reduction"] = json!({"type": "near_field"});
    }
    json!({"audio": {"input": input, "output": {"language": o.dst}}})
}

async fn send<S>(
    sink: &mut Sink,
    audio: S,
    drain: Duration,
    closing: &AtomicBool,
) -> Result<(), Error>
where
    S: Stream<Item = Result<Vec<u8>, AudioError>> + Send,
{
    let mut audio = pin!(audio);
    while let Some(item) = audio.next().await {
        let pcm = match item {
            Ok(pcm) => pcm,
            Err(e) => {
                closing.store(true, Ordering::Relaxed);
                let _ = sink.send(close_frame()).await;
                // Python's sender is cancelled once the receive loop sees the server answer this close, so the
                // error is lost then; it surfaces only when the server does not answer.
                tokio::time::sleep(CLOSE_TIMEOUT).await;
                return Err(Error::Audio(e));
            }
        };
        let append =
            json!({"type": "session.input_audio_buffer.append", "audio": STANDARD.encode(pcm)});
        // a send that fails means the connection is closing: the receive side reports why
        if sink.send(Message::text(append.to_string())).await.is_err() {
            return Ok(());
        }
    }
    if sink
        .send(Message::text(json!({"type": "session.close"}).to_string()))
        .await
        .is_err()
    {
        return Ok(());
    }
    tokio::time::sleep(drain).await;
    closing.store(true, Ordering::Relaxed);
    if sink.send(close_frame()).await.is_err() {
        return Ok(());
    }
    // Python's `ws.close()` gives the server this long to answer, then drops the connection
    tokio::time::sleep(CLOSE_TIMEOUT).await;
    Err(from_client(lost(true)))
}

async fn receive(
    source: &mut Source,
    want_audio: bool,
    closing: &AtomicBool,
    emit: &mut (dyn FnMut(Event) + Send),
) -> Result<(), Error> {
    loop {
        let text = match source.next().await {
            None => return Err(from_client(lost(closing.load(Ordering::Relaxed)))),
            Some(Err(e)) => return Err(ws_error(e, closing.load(Ordering::Relaxed))),
            Some(Ok(Message::Text(t))) => t.to_string(),
            Some(Ok(Message::Binary(b))) => String::from_utf8(b.to_vec())
                .map_err(|_| Error::Message("a binary message that is not UTF-8".into()))?,
            Some(Ok(Message::Close(frame))) => {
                return closed(frame, closing.load(Ordering::Relaxed)).map_err(from_client);
            }
            Some(Ok(_)) => continue,
        };
        let ev: Value = serde_json::from_str(&text).map_err(|e| Error::Message(e.to_string()))?;
        let ev = ev
            .as_object()
            .ok_or_else(|| Error::Message("the message is not an object".into()))?;
        let delta = || match ev.get("delta") {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(s)) => Ok(s.clone()),
            Some(other) => Err(Error::Message(format!("a delta is {other}"))),
        };
        match ev.get("type").and_then(Value::as_str) {
            Some("session.output_audio.delta") => {
                if want_audio {
                    let data = ev
                        .get("delta")
                        .and_then(Value::as_str)
                        .ok_or_else(|| Error::Message("an audio delta has no data".into()))?;
                    let pcm = py_b64decode(data)
                        .ok_or_else(|| Error::Message("an audio delta is not base64".into()))?;
                    emit(Event::Audio { track: 0, pcm });
                }
            }
            Some("session.output_transcript.delta") => emit(Event::Dst(delta()?)),
            Some("session.input_transcript.delta") => emit(Event::Src(delta()?)),
            Some("error") => {
                let empty = serde_json::Map::new();
                let err = match ev.get("error") {
                    Some(Value::Object(err)) => err,
                    Some(v) if crate::soniox::truthy(v) => {
                        return Err(Error::Message(format!("an error is {v}")));
                    }
                    _ => &empty,
                };
                let field = |k: &str| err.get(k).map_or_else(|| "None".into(), py_str);
                emit(Event::Error(format!(
                    "OpenAI {}: {}",
                    field("code"),
                    field("message")
                )));
            }
            Some("session.closed") => return Ok(()),
            _ => {}
        }
    }
}

/// Python's `base64.b64decode` without `validate`: characters outside the alphabet are skipped, decoding stops at the
/// padding that completes a group, and the unused bits of the last character are ignored. `None` where Python raises
/// (text that is not ASCII among them).
fn py_b64decode(data: &str) -> Option<Vec<u8>> {
    if !data.is_ascii() {
        return None;
    }
    fn value(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let (mut out, mut quad, mut pads, mut left) = (Vec::new(), 0, 0, 0u8);
    for &c in data.as_bytes() {
        if c == b'=' {
            pads += 1;
            if quad >= 2 && quad + pads >= 4 {
                return Some(out);
            }
            continue;
        }
        let Some(v) = value(c) else { continue };
        pads = 0;
        match quad {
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
        quad = (quad + 1) % 4;
    }
    (quad == 0).then_some(out)
}
