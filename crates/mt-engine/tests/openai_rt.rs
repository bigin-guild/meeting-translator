//! Parity tier 3: `mt_engine::openai_rt::translate` against a fake OpenAI realtime translation server that plays the
//! scripts of `tests/golden/openai_rt.json` (after the client's n-th frame, send these messages, close or drop). What
//! the server received, then what the client gave its caller and its error must be what `mt/openai_rt.py` did, step by
//! step.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::Event;
use mt_engine::openai_rt::{AudioError, Options, Server, translate};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

const PATH: &str = "/v1/realtime/translations?model=gpt-realtime-translate";

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/openai_rt.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/openai_rt.json is missing: run python tests/golden_test.py --write openai_rt <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/openai_rt.json is not valid JSON")
}

fn pcm(n: usize, seed: usize) -> Vec<u8> {
    (0..n).map(|i| ((seed + i) % 251) as u8).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A scripted message, its `"audio": {"pcm": n, "seed": s}` written as the base64 `delta` OpenAI sends.
fn server_message(msg: &Value) -> Value {
    let mut msg = msg.clone();
    if let Some(audio) = msg.as_object_mut().and_then(|m| m.remove("audio")) {
        let bytes = pcm(
            audio["pcm"].as_u64().unwrap() as usize,
            audio["seed"].as_u64().unwrap() as usize,
        );
        msg["delta"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    }
    msg
}

fn frame(msg: &Message) -> Option<Value> {
    match msg {
        Message::Text(t) => Some(json!([
            "json",
            serde_json::from_str::<Value>(t).expect("a JSON text frame")
        ])),
        Message::Binary(b) => Some(json!(["binary", hex(b)])),
        Message::Close(f) => Some(json!([
            "close",
            f.as_ref().map_or(1005, |f| u16::from(f.code))
        ])),
        _ => None,
    }
}

/// The fake server: records what it receives and plays `script` (raw frames when `raw` is given, sent after the first
/// frame); answers the handshake with `reject` when given.
async fn serve(
    script: Value,
    reject: Option<u16>,
    raw: Vec<Message>,
) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}{PATH}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let head = Arc::new(Mutex::new((Value::Null, Value::Null)));
        let got = Arc::clone(&head);
        let callback = move |req: &Request, resp: Response| {
            *got.lock().unwrap() = (
                req.headers()
                    .get("authorization")
                    .map_or(Value::Null, |v| json!(v.to_str().unwrap())),
                json!(req.uri().to_string()),
            );
            match reject {
                Some(status) => {
                    let mut no = ErrorResponse::new(Some("no".into()));
                    *no.status_mut() = status.try_into().unwrap();
                    Err(no)
                }
                None => Ok(resp),
            }
        };
        let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await else {
            return;
        };
        {
            let (auth, path) = head.lock().unwrap().clone();
            let mut log = log.lock().unwrap();
            log.push(json!(["auth", auth]));
            log.push(json!(["path", path]));
        }
        let steps = script.as_array().cloned().unwrap_or_default();
        let mut raw = Some(raw);
        let mut n = 0;
        let mut closed = false;
        while let Some(msg) = ws.next().await {
            let Ok(msg) = msg else { break };
            if closed {
                continue;
            }
            let Some(op) = frame(&msg) else { continue };
            log.lock().unwrap().push(op);
            if matches!(msg, Message::Close(_)) {
                closed = true;
                continue;
            }
            n += 1;
            for m in raw.take().into_iter().flatten() {
                ws.send(m).await.unwrap();
            }
            for step in steps.iter().filter(|s| s["after"] == n) {
                for m in step["send"].as_array().into_iter().flatten() {
                    ws.send(Message::text(server_message(m).to_string()))
                        .await
                        .unwrap();
                }
                if let Some(code) = step["close"].as_u64() {
                    let code = u16::try_from(code).unwrap();
                    let reason = step["reason"].as_str().unwrap_or("");
                    let _ = ws
                        .close(Some(CloseFrame {
                            code: code.into(),
                            reason: reason.into(),
                        }))
                        .await;
                    closed = true;
                }
                if step["drop"] == true {
                    return;
                }
            }
        }
    });
    (url, seen)
}

fn op(event: Event) -> Value {
    match event {
        Event::Src(t) => json!(["event", "src", t]),
        Event::Dst(t) => json!(["event", "dst", t]),
        Event::Error(t) => json!(["event", "error", t]),
        Event::Audio { track, pcm } => {
            assert_eq!(track, 0, "the OpenAI voice is the bare audio track");
            json!(["event", "audio", hex(&pcm)])
        }
        Event::Endpoint => json!(["event", "endpoint", ""]),
        other => panic!("mt/openai_rt.py emits no {}", other.kind()),
    }
}

fn audio(case: &Value) -> impl futures_util::Stream<Item = Result<Vec<u8>, AudioError>> + Send {
    let mut items: Vec<Result<Vec<u8>, AudioError>> = Vec::new();
    let mut hold = false;
    for item in case["audio"].as_array().unwrap() {
        if item == "hold" {
            hold = true;
        } else if let Some(why) = item["fail"].as_str() {
            items.push(Err(why.into()));
        } else {
            items.push(Ok(pcm(
                item["pcm"].as_u64().unwrap() as usize,
                item["seed"].as_u64().unwrap() as usize,
            )));
        }
    }
    let rest = if hold {
        stream::pending().boxed()
    } else {
        stream::empty().boxed()
    };
    stream::iter(items).chain(rest)
}

fn options(case: &Value) -> Options {
    let mut o = Options::new(case["dst"].as_str().unwrap());
    o.want_audio = case["want_audio"].as_bool().unwrap();
    o.near_field = case["near_field"].as_bool().unwrap();
    o.drain = Duration::from_secs_f64(case["drain_s"].as_f64().unwrap());
    o
}

async fn session(case: &Value) -> Vec<Value> {
    let (url, seen) = serve(case["server"].clone(), None, Vec::new()).await;
    let server = Server {
        url,
        transcribe_model: case["transcribe_model"].as_str().unwrap().to_string(),
        ..Server::default()
    };
    let mut outputs = Vec::new();
    let result = translate(
        &server,
        case["key"].as_str().unwrap(),
        options(case),
        audio(case),
        &mut |e| outputs.push(op(e)),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut ops = seen.lock().unwrap().clone();
    ops.extend(outputs);
    if let Err(e) = result {
        ops.push(json!(["error", e.to_string()]));
    }
    ops
}

#[tokio::test]
async fn sessions_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in golden["sessions"].as_array().expect("sessions") {
        let id = case["id"].as_str().expect("id");
        let want = case["ops"].as_array().expect("ops");
        let got = session(case).await;
        if let Some(n) = (0..want.len().max(got.len())).find(|&n| want.get(n) != got.get(n)) {
            failures.push(format!(
                "{id} step {n}: golden {} != rust {}",
                want.get(n).map_or("(none)".into(), Value::to_string),
                got.get(n).map_or("(none)".into(), Value::to_string)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test]
async fn the_api_key_never_shows_in_errors() {
    const KEY: &str = "sk-fictional-SECRET-0123";
    let (rejected, _seen) = serve(json!([]), Some(401), Vec::new()).await;
    // port 1 (tcpmux) is never served here; a port freed from a listener could be taken by a parallel test
    let unreachable = format!("ws://127.0.0.1:1{PATH}");
    for url in [rejected, unreachable] {
        let server = Server {
            url,
            ..Server::default()
        };
        let mut events = Vec::new();
        let err = translate(
            &server,
            KEY,
            Options::new("en"),
            stream::iter(vec![Ok(pcm(960, 1))]),
            &mut |e| events.push(e),
        )
        .await
        .expect_err("the connection cannot open");
        let text = format!("{err} {err:?}");
        assert!(text.contains("OpenAI"), "{text}");
        assert!(!text.contains(KEY) && !text.contains("SECRET"), "{text}");
        assert!(events.is_empty(), "{events:?}");
    }
    let bad = translate(
        &Server::default(),
        "key\nwith a newline",
        Options::new("en"),
        stream::empty(),
        &mut |_| {},
    )
    .await
    .expect_err("a key that cannot be a header");
    assert!(!format!("{bad} {bad:?}").contains("newline"), "{bad}");
}

#[tokio::test]
async fn a_message_openai_never_sends_ends_the_session_with_an_error() {
    let not_json = Message::text("not json");
    let not_object = Message::text("[1, 2]");
    let audio_without_delta = Message::text(r#"{"type": "session.output_audio.delta"}"#);
    let audio_not_base64 =
        Message::text(r#"{"type": "session.output_audio.delta", "delta": "@@not base64@@"}"#);
    let delta_not_text =
        Message::text(r#"{"type": "session.output_transcript.delta", "delta": 7}"#);
    let error_not_object = Message::text(r#"{"type": "error", "error": "boom"}"#);
    let not_utf8 = Message::binary(vec![0xff, 0xfe, 0x00]);
    for bad in [
        not_json,
        not_object,
        audio_without_delta,
        audio_not_base64,
        delta_not_text,
        error_not_object,
        not_utf8,
    ] {
        let shown = format!("{bad:?}");
        let (url, _seen) = serve(json!([]), None, vec![bad]).await;
        let server = Server {
            url,
            ..Server::default()
        };
        let mut events = Vec::new();
        let source = stream::iter(vec![Ok(pcm(960, 1))]).chain(stream::pending());
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            translate(&server, "test-key", Options::new("en"), source, &mut |e| {
                events.push(e)
            }),
        )
        .await
        .unwrap_or_else(|_| panic!("{shown}: the session did not end"));
        let err = result.expect_err(&shown).to_string();
        assert!(err.contains("OpenAI"), "{shown}: {err}");
        assert!(
            !events.iter().any(|e| matches!(e, Event::Endpoint)),
            "{shown}: {events:?}"
        );
    }
}

#[tokio::test]
async fn a_binary_json_message_is_read_as_text() {
    let delta =
        Message::binary(br#"{"type": "session.output_transcript.delta", "delta": "Hi"}"#.to_vec());
    let closed = Message::text(r#"{"type": "session.closed"}"#);
    let (url, _seen) = serve(json!([]), None, vec![delta, closed]).await;
    let server = Server {
        url,
        ..Server::default()
    };
    let mut events = Vec::new();
    let source = stream::iter(vec![Ok(pcm(960, 1))]).chain(stream::pending());
    translate(&server, "test-key", Options::new("en"), source, &mut |e| {
        events.push(e)
    })
    .await
    .expect("a clean end");
    assert_eq!(events, vec![Event::Dst("Hi".into()), Event::Endpoint]);
}
