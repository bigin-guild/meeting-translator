//! SEC-001: with a logger that records every target at trace installed, the three network clients run a handshake and
//! a short session against a fake server, and once more against a server that refuses the handshake; the fake API key
//! must never show, in any form, in what was logged or in the errors returned.

use std::sync::{Mutex, Once};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use futures_util::{SinkExt, StreamExt, stream};
use log::{LevelFilter, Log, Metadata, Record};
use mt_engine::openai_rt;
use mt_engine::soniox::client::{Chunk, Count, Meter, Options, Server, translate};
use mt_engine::soniox::tts::{Tts, TtsServer};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

const KEY: &str = "mt-fake-key-A2-3-canary-5b7e";
const TIMEOUT: Duration = Duration::from_secs(20);

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;

impl Log for Capture {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        let line = format!("{} {}: {}", record.level(), record.target(), record.args());
        LINES.lock().unwrap().push(line);
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

/// `log` takes one logger per process: every test in this binary shares it.
fn capture() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&CAPTURE).expect("no other logger in this test binary");
        log::set_max_level(LevelFilter::Trace);
    });
}

fn captured() -> String {
    LINES.lock().unwrap().join("\n")
}

/// The key, `Bearer <key>`, its base64 (standard and URL-safe, starting at each byte offset inside a longer encoded
/// payload, edge characters that mix in other bytes left out) and its hex in both cases.
fn forms() -> Vec<String> {
    let mut forms = vec![KEY.to_string(), format!("Bearer {KEY}")];
    for engine in [&STANDARD, &URL_SAFE] {
        for offset in 0..3 {
            let mut bytes = vec![0u8; offset];
            bytes.extend_from_slice(KEY.as_bytes());
            let encoded = engine.encode(&bytes);
            let encoded = encoded.trim_end_matches('=');
            let start = if offset == 0 { 0 } else { 4 };
            forms.push(encoded[start..encoded.len() - 4].to_string());
        }
    }
    let hex: String = KEY.bytes().map(|b| format!("{b:02x}")).collect();
    forms.push(hex.to_uppercase());
    forms.push(hex);
    forms
}

fn assert_no_key(what: &str, text: &str) {
    for form in forms() {
        assert!(
            !text.contains(&form),
            "{what} holds the key as {form:?}:\n{text}"
        );
    }
}

type Reply = fn(&Message) -> Vec<Message>;

/// A fake server for one connection at a time: answers each message the client sends with `reply`, or refuses the
/// handshake with 401 when `refuse`.
async fn serve(refuse: bool, reply: Reply) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let callback = move |_: &Request, resp: Response| {
                    if refuse {
                        let mut no = ErrorResponse::new(Some("no".into()));
                        *no.status_mut() = 401.try_into().unwrap();
                        Err(no)
                    } else {
                        Ok(resp)
                    }
                };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await else {
                    return;
                };
                while let Some(Ok(msg)) = ws.next().await {
                    for m in reply(&msg) {
                        if ws.send(m).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    url
}

fn text_json(msg: &Message) -> Option<Value> {
    match msg {
        Message::Text(t) => serde_json::from_str(t).ok(),
        _ => None,
    }
}

fn stt_reply(msg: &Message) -> Vec<Message> {
    match msg {
        Message::Text(t) if t.is_empty() => vec![
            Message::text(
                json!({"tokens": [
                    {"text": "Xin chào.", "is_final": true, "translation_status": "original"},
                    {"text": "Hello.", "is_final": true, "translation_status": "translation"},
                    {"text": "<end>", "is_final": true}
                ]})
                .to_string(),
            ),
            Message::text(json!({"tokens": [], "finished": true}).to_string()),
        ],
        _ => Vec::new(),
    }
}

fn tts_reply(msg: &Message) -> Vec<Message> {
    let Some(v) = text_json(msg) else {
        return Vec::new();
    };
    if v.get("text").is_none() {
        return Vec::new();
    }
    let sid = v["stream_id"].clone();
    [
        json!({"stream_id": sid, "audio": STANDARD.encode([1u8; 960]), "audio_end": false}),
        json!({"stream_id": sid, "audio": "", "audio_end": true}),
        json!({"stream_id": sid, "terminated": true}),
    ]
    .iter()
    .map(|m| Message::text(m.to_string()))
    .collect()
}

fn rt_reply(msg: &Message) -> Vec<Message> {
    match text_json(msg) {
        Some(v) if v["type"] == "session.close" => [
            json!({"type": "session.input_transcript.delta", "delta": "Xin chào. "}),
            json!({"type": "session.output_transcript.delta", "delta": "Hello. "}),
            json!({"type": "session.output_audio.delta", "delta": STANDARD.encode([1u8; 960])}),
            json!({"type": "session.closed"}),
        ]
        .iter()
        .map(|m| Message::text(m.to_string()))
        .collect(),
        _ => Vec::new(),
    }
}

#[derive(Default)]
struct Flushes(Vec<String>);

impl Meter for Flushes {
    fn add(&mut self, _: Count) {}

    fn flush(&mut self, error: Option<&str>) {
        self.0.push(format!("{error:?}"));
    }
}

async fn stt(refuse: bool) -> String {
    let server = Server {
        url: serve(refuse, stt_reply).await,
        ..Server::default()
    };
    let audio = stream::iter([Ok(Chunk::Audio(vec![0; 3200]))]);
    let mut meter = Flushes::default();
    let mut outputs = Vec::new();
    let result = tokio::time::timeout(
        TIMEOUT,
        translate(
            &server,
            KEY,
            Options::new("en", "vi"),
            audio,
            &|| 5000.0,
            &mut meter,
            &mut |o| outputs.push(format!("{o:?}")),
        ),
    )
    .await
    .expect("the STT session ends");
    assert_eq!(result.is_err(), refuse, "{result:?}");
    if !refuse {
        assert!(!outputs.is_empty(), "the server's tokens were not handled");
    }
    let err = result
        .err()
        .map(|e| format!("{e} {e:?}"))
        .unwrap_or_default();
    format!("{err}\n{}\n{}", meter.0.join("\n"), outputs.join("\n"))
}

#[tokio::test]
async fn soniox_stt_key_is_not_in_trace_logs() {
    capture();
    for refuse in [false, true] {
        let shown = stt(refuse).await;
        assert_no_key("what the STT client returned", &shown);
        assert_no_key("the log", &captured());
    }
}

async fn tts(refuse: bool) -> String {
    let url = serve(refuse, tts_reply).await;
    let events = std::sync::Arc::new(Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&events);
    let tts = Tts::new(
        TtsServer {
            url,
            model: "tts-rt-v2".into(),
            ..TtsServer::default()
        },
        KEY,
        "en",
        "Maya",
        std::sync::Arc::new(|| 5000.0),
        Box::new(Flushes::default()),
        Box::new(move |e| seen.lock().unwrap().push(format!("{e:?}"))),
    );
    tts.start();
    let said = tokio::time::timeout(TIMEOUT, tts.say("Hello.", None, None, 1.0))
        .await
        .expect("the sentence ends");
    tokio::time::timeout(TIMEOUT, tts.close())
        .await
        .expect("the connection closes");
    if refuse {
        assert!(said.is_err(), "{said:?}");
    } else {
        assert!(matches!(said, Ok(true)), "{said:?}");
    }
    let said = match said {
        Ok(done) => format!("{done}"),
        Err(e) => format!("{e} {e:?}"),
    };
    format!("{said}\n{}", events.lock().unwrap().join("\n"))
}

#[tokio::test]
async fn soniox_tts_key_is_not_in_trace_logs() {
    capture();
    for refuse in [false, true] {
        let shown = tts(refuse).await;
        assert_no_key("what the TTS client returned", &shown);
        assert_no_key("the log", &captured());
    }
}

async fn rt(refuse: bool) -> String {
    let server = openai_rt::Server {
        url: serve(refuse, rt_reply).await,
        ..openai_rt::Server::default()
    };
    let mut events = Vec::new();
    let result = tokio::time::timeout(
        TIMEOUT,
        openai_rt::translate(
            &server,
            KEY,
            openai_rt::Options::new("en"),
            stream::iter([Ok(vec![0u8; 960])]),
            &mut |e| events.push(format!("{e:?}")),
        ),
    )
    .await
    .expect("the OpenAI session ends");
    assert_eq!(result.is_err(), refuse, "{result:?}");
    if !refuse {
        assert!(!events.is_empty(), "the server's messages were not handled");
    }
    let err = result
        .err()
        .map(|e| format!("{e} {e:?}"))
        .unwrap_or_default();
    format!("{err}\n{}", events.join("\n"))
}

#[tokio::test]
async fn openai_rt_key_is_not_in_trace_logs() {
    capture();
    for refuse in [false, true] {
        let shown = rt(refuse).await;
        assert_no_key("what the OpenAI client returned", &shown);
        assert_no_key("the log", &captured());
    }
}

#[test]
fn debug_and_trace_records_never_reach_a_logger() {
    capture();
    log::info!(target: "mt_probe", "probe-info");
    log::debug!(target: "mt_probe", "probe-debug");
    log::trace!(target: "mt_probe", "probe-trace");
    let lines = captured();
    assert!(lines.contains("probe-info"), "the logger records: {lines}");
    assert!(!lines.contains("probe-debug"), "{lines}");
    assert!(!lines.contains("probe-trace"), "{lines}");
    assert!(
        log::STATIC_MAX_LEVEL <= LevelFilter::Info,
        "{}",
        log::STATIC_MAX_LEVEL
    );
}
