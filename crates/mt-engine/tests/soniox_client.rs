//! Parity tier 3: `mt_engine::soniox::client::translate` against a fake Soniox STT server that plays the scripts of
//! `tests/golden/soniox_client.json` (after the client's n-th frame, send these messages or close). What the server
//! received, then what the client gave its caller, its usage meter's flush and its error must be what `mt/soniox.py`
//! did, step by step.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::LogRecord;
use mt_engine::soniox::Output;
use mt_engine::soniox::client::{AudioError, Chunk, Count, Meter, Options, Server, T0, translate};
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

/// The golden script fixes `time.monotonic()` inside `mt.soniox` to this.
const CLOCK: f64 = 5000.0;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/soniox_client.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/soniox_client.json is missing: run python tests/golden_test.py --write soniox_client <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/soniox_client.json is not valid JSON")
}

fn pcm(n: usize, seed: usize) -> Vec<u8> {
    (0..n).map(|i| ((seed + i) % 251) as u8).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn frame(msg: &Message) -> Option<Value> {
    match msg {
        Message::Text(t) if t.is_empty() => Some(json!(["text", ""])),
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

/// The fake server: records what it receives and plays `script`; answers the handshake with `reject` when given.
async fn serve(script: Value, reject: Option<u16>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let auth = Arc::new(Mutex::new(Value::Null));
        let got = Arc::clone(&auth);
        let callback = move |req: &Request, resp: Response| {
            *got.lock().unwrap() = req
                .headers()
                .get("authorization")
                .map_or(Value::Null, |v| json!(v.to_str().unwrap()));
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
        log.lock()
            .unwrap()
            .push(json!(["auth", auth.lock().unwrap().clone()]));
        let steps = script.as_array().cloned().unwrap_or_default();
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
            for step in steps.iter().filter(|s| s["after"] == n) {
                for m in step["send"].as_array().into_iter().flatten() {
                    ws.send(Message::text(m.to_string())).await.unwrap();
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

#[derive(Default)]
struct Recorder {
    counts: Map<String, Value>,
    ops: Vec<Value>,
}

impl Meter for Recorder {
    fn add(&mut self, count: Count) {
        let (key, value) = match count {
            Count::AudioS(s) => (
                "audio_s",
                json!(
                    self.counts
                        .get("audio_s")
                        .map_or(0.0, |v| v.as_f64().unwrap())
                        + s
                ),
            ),
            Count::Output(n) => (
                "output",
                json!(self.counts.get("output").map_or(0, |v| v.as_u64().unwrap()) + n),
            ),
            _ => panic!("STT counts only audio_s and output"),
        };
        self.counts.insert(key.into(), value);
    }

    fn flush(&mut self, error: Option<&str>) {
        self.ops
            .push(json!(["flush", Value::Object(self.counts.clone()), error]));
    }
}

fn op(output: Output) -> Value {
    match output {
        Output::Event(event) => json!([
            "event",
            LogRecord::at(0.0, event).to_line().expect("a log line")
        ]),
        Output::Tokens { finals, heard } => json!([
            "tokens",
            finals
                .iter()
                .map(|(t, a, b)| json!([t, a, b]))
                .collect::<Vec<_>>(),
            heard.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        ]),
        Output::Speech {
            speaker,
            start_ms,
            end_ms,
        } => json!(["speech", speaker, start_ms, end_ms]),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn options(case: &Value) -> Options {
    let mut o = Options::new(case["src"].as_str().unwrap(), case["dst"].as_str().unwrap());
    o.hints = strings(&case["hints"]);
    o.terms = strings(&case["terms"]);
    o.translate = case["translate"].as_bool().unwrap();
    o.translation_terms = case["translation_terms"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    o.diarize = case["diarize"].as_bool().unwrap();
    o.t0 = match &case["t0"] {
        Value::Null => T0::AtSend,
        Value::Object(ask) => {
            let asked = ask["ask"].as_f64();
            T0::Ask(Box::new(move || asked))
        }
        t0 => T0::Known(t0.as_f64().unwrap()),
    };
    o
}

fn audio(case: &Value) -> impl futures_util::Stream<Item = Result<Chunk, AudioError>> + Send {
    let mut items: Vec<Result<Chunk, AudioError>> = Vec::new();
    let mut hold = false;
    for item in case["audio"].as_array().unwrap() {
        if item == "finalize" {
            items.push(Ok(Chunk::Finalize));
        } else if item == "hold" {
            hold = true;
        } else if let Some(why) = item["fail"].as_str() {
            items.push(Err(why.into()));
        } else {
            let n = item["pcm"].as_u64().unwrap() as usize;
            items.push(Ok(Chunk::Audio(pcm(
                n,
                item["seed"].as_u64().unwrap() as usize,
            ))));
        }
    }
    let rest = if hold {
        stream::pending().boxed()
    } else {
        stream::empty().boxed()
    };
    stream::iter(items).chain(rest)
}

async fn session(case: &Value) -> Vec<Value> {
    let (url, seen) = serve(case["server"].clone(), None).await;
    let server = Server {
        url,
        model: case["model"].as_str().unwrap().to_string(),
        endpoint_delay_ms: case["endpoint_delay_ms"].as_i64().unwrap(),
        ..Server::default()
    };
    let mut meter = Recorder::default();
    let mut outputs = Vec::new();
    let result = translate(
        &server,
        case["key"].as_str().unwrap(),
        options(case),
        audio(case),
        &|| CLOCK,
        &mut meter,
        &mut |o| outputs.push(op(o)),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut ops = seen.lock().unwrap().clone();
    ops.extend(outputs);
    ops.extend(meter.ops);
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
async fn a_dropped_session_still_flushes_its_usage() {
    let script = json!([{"after": 2, "send": [{"tokens": [
        {"text": "Hi", "is_final": true, "translation_status": "original"},
        {"text": " th", "is_final": false, "translation_status": "original"}
    ]}]}]);
    let (url, _seen) = serve(script, None).await;
    let server = Server {
        url,
        ..Server::default()
    };
    let mut meter = Recorder::default();
    let mut outputs = Vec::new();
    let mut emit = |o| outputs.push(o);
    let pcm = stream::iter([Ok(Chunk::Audio(vec![0; 3200]))]).chain(stream::pending());
    let run = translate(
        &server,
        "test-key",
        Options::new("en", "vi"),
        pcm,
        &|| CLOCK,
        &mut meter,
        &mut emit,
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(500), run)
            .await
            .is_err(),
        "the session ended on its own"
    );
    assert!(!outputs.is_empty(), "the server's message was not handled");
    assert_eq!(
        meter.ops,
        vec![json!(["flush", {"audio_s": 0.1, "output": 1}, null])]
    );
}

#[tokio::test]
async fn the_api_key_never_shows_in_errors() {
    let key = "sk-fictional-0000-key";
    let (url, _seen) = serve(json!([]), Some(401)).await;
    let rejected = Server {
        url,
        ..Server::default()
    };
    let closed_port = {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("ws://{}", l.local_addr().unwrap())
    };
    let unreachable = Server {
        url: closed_port,
        ..Server::default()
    };
    for server in [&rejected, &unreachable] {
        let mut meter = Recorder::default();
        let err = translate(
            server,
            key,
            Options::new("en", "vi"),
            stream::empty(),
            &|| CLOCK,
            &mut meter,
            &mut |_| {},
        )
        .await
        .expect_err("the connection fails");
        for text in [
            err.to_string(),
            format!("{err:?}"),
            format!("{:?}", meter.ops),
        ] {
            assert!(!text.contains(key), "the key shows in {text}");
        }
        assert_eq!(meter.ops.len(), 1, "one flush with the error");
    }
}

#[tokio::test]
async fn opening_gives_up_after_ten_seconds_as_python_does() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = Server {
        url: format!("ws://{}", listener.local_addr().unwrap()),
        ..Server::default()
    };
    let (asked, request) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        tcp.readable().await.unwrap(); // the upgrade request came; it is never answered
        let _ = asked.send(());
        let _open = tcp;
        std::future::pending::<()>().await;
    });
    let mut meter = Recorder::default();
    let mut ignore = |_| {};
    let waited = {
        let opening = translate(
            &server,
            "test-key",
            Options::new("en", "vi"),
            stream::empty(),
            &|| CLOCK,
            &mut meter,
            &mut ignore,
        );
        let mut opening = std::pin::pin!(opening);
        tokio::select! {
            _ = &mut opening => panic!("the session ended before the handshake was sent"),
            _ = request => {}
        }
        // the rest of the wait runs on a paused clock, so the test does not take 10 s
        tokio::time::pause();
        let started = tokio::time::Instant::now();
        let err = tokio::time::timeout(Duration::from_secs(60), opening)
            .await
            .expect("the client gave up on its own")
            .expect_err("a handshake that never ends is given up");
        assert!(
            err.to_string()
                .contains("timed out during opening handshake"),
            "{err}"
        );
        started.elapsed()
    };
    assert!(
        waited > Duration::from_secs(9) && waited < Duration::from_secs(11),
        "{waited:?}"
    );
    assert_eq!(meter.ops.len(), 1, "one flush with the error");
}

#[tokio::test]
async fn a_message_with_a_token_that_is_not_an_object_counts_nothing() {
    let script = json!([{"after": 2, "send": [
        {"tokens": [{"text": "a", "is_final": true, "translation_status": "original"}, 5]}
    ]}]);
    let (url, _seen) = serve(script, None).await;
    let server = Server {
        url,
        ..Server::default()
    };
    let mut meter = Recorder::default();
    let pcm = stream::iter([Ok(Chunk::Audio(vec![0; 320]))]).chain(stream::pending());
    let err = translate(
        &server,
        "test-key",
        Options::new("en", "vi"),
        pcm,
        &|| CLOCK,
        &mut meter,
        &mut |_| {},
    )
    .await
    .expect_err("a malformed message fails the session");
    assert_eq!(
        meter.ops,
        vec![json!(["flush", {"audio_s": 0.01}, err.to_string()])]
    );
}
