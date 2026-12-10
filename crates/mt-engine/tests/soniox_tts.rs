//! Parity tier 3: `mt_engine::soniox::tts::Tts` against a fake Soniox TTS server that plays the scripts of
//! `tests/golden/soniox_tts.json` (on connection c, after its n-th frame, send these messages, close or drop it).
//! What the server received on each connection, then what the client gave its caller, must be what `mt/soniox.py`'s
//! `_TTS` did, step by step.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::Event;
use mt_engine::soniox::client::{Count, Meter};
use mt_engine::soniox::tts::{Tts, TtsServer};
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

/// The golden script fixes `time.monotonic()` inside `mt.soniox` to this until a step moves it.
const CLOCK: f64 = 5000.0;

type Log = Arc<Mutex<Vec<Value>>>;
type Seen = Arc<Mutex<BTreeMap<u64, Vec<Value>>>>;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/soniox_tts.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/soniox_tts.json is missing: run python tests/golden_test.py --write soniox_tts <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/soniox_tts.json is not valid JSON")
}

fn pcm(n: usize, seed: usize) -> Vec<u8> {
    (0..n).map(|i| ((seed + i) % 251) as u8).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A scripted message as sent: `{"raw": text}` is sent as is, `"audio": {"pcm": n, "seed": s}` as base64.
fn wire(msg: &Value) -> String {
    if let Some(raw) = msg.get("raw").and_then(Value::as_str) {
        return raw.to_string();
    }
    let mut msg = msg.clone();
    if let Some(a) = msg.get("audio").filter(|a| a.is_object()).cloned() {
        let bytes = pcm(
            a["pcm"].as_u64().unwrap() as usize,
            a["seed"].as_u64().unwrap() as usize,
        );
        msg["audio"] = json!(STANDARD.encode(bytes));
    }
    msg.to_string()
}

fn frame(conn: u64, msg: &Message) -> Option<Value> {
    match msg {
        Message::Text(t) => Some(match serde_json::from_str::<Value>(t) {
            Ok(v) => json!(["json", conn, v]),
            Err(_) => json!(["text", conn, t.as_str()]),
        }),
        Message::Binary(b) => Some(json!(["binary", conn, hex(b)])),
        Message::Close(f) => Some(json!([
            "close",
            conn,
            f.as_ref().map(|f| u16::from(f.code))
        ])),
        _ => None,
    }
}

/// The fake server: one handler per connection, in the order they come; answers every handshake with `reject` when
/// given.
async fn serve(script: Value, reject: Option<u16>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        let mut conns = 0;
        while let Ok((tcp, _)) = listener.accept().await {
            conns += 1;
            tokio::spawn(connection(
                conns,
                tcp,
                script.clone(),
                reject,
                Arc::clone(&log),
            ));
        }
    });
    (url, seen)
}

async fn connection(
    conn: u64,
    tcp: tokio::net::TcpStream,
    script: Value,
    reject: Option<u16>,
    seen: Seen,
) {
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
    let record = |op: Value| seen.lock().unwrap().entry(conn).or_default().push(op);
    record(json!(["auth", conn, auth.lock().unwrap().clone()]));
    let steps: Vec<Value> = script
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["conn"] == conn)
        .cloned()
        .collect();
    let mut n = 0;
    let mut closed = false;
    while let Some(msg) = ws.next().await {
        let Ok(msg) = msg else { break };
        if closed {
            continue;
        }
        let Some(op) = frame(conn, &msg) else {
            continue;
        };
        record(op);
        if matches!(msg, Message::Close(_)) {
            closed = true;
            continue;
        }
        n += 1;
        for step in steps.iter().filter(|s| s["after"] == n) {
            for m in step["send"].as_array().into_iter().flatten() {
                ws.send(Message::text(wire(m))).await.unwrap();
            }
            if let Some(code) = step["close"].as_u64() {
                let reason = step["reason"].as_str().unwrap_or("");
                let _ = ws
                    .close(Some(CloseFrame {
                        code: u16::try_from(code).unwrap().into(),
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
}

/// The usage meter, writing its flush into the same list as the events.
struct Recorder {
    counts: Map<String, Value>,
    out: Log,
}

impl Meter for Recorder {
    fn add(&mut self, count: Count) {
        let (key, value) = match count {
            Count::Chars(n) => ("chars", json!(self.int("chars") + n)),
            Count::Input(n) => ("input", json!(self.int("input") + n)),
            Count::AudioOutS(s) => (
                "audio_out_s",
                json!(
                    self.counts
                        .get("audio_out_s")
                        .map_or(0.0, |v| v.as_f64().unwrap())
                        + s
                ),
            ),
            _ => panic!("TTS counts only chars, input and audio_out_s"),
        };
        self.counts.insert(key.into(), value);
    }

    fn flush(&mut self, error: Option<&str>) {
        self.out
            .lock()
            .unwrap()
            .push(json!(["flush", Value::Object(self.counts.clone()), error]));
    }
}

impl Recorder {
    fn int(&self, key: &str) -> u64 {
        self.counts.get(key).map_or(0, |v| v.as_u64().unwrap())
    }
}

fn event(e: Event) -> Value {
    match e {
        Event::TtsStart { track: 0, text } => json!(["event", "tts_start", text]),
        Event::TtsEnd { track: 0 } => json!(["event", "tts_end", ""]),
        Event::Audio { track: 0, pcm } => json!(["event", "audio", hex(&pcm)]),
        Event::Error(why) => json!(["event", "error", why]),
        other => panic!("unexpected event {}", other.kind()),
    }
}

struct Client {
    tts: Tts,
    out: Log,
    clock: Arc<Mutex<f64>>,
}

fn client(url: String, model: &str, key: &str, language: &str, voice: &str) -> Client {
    let out: Log = Arc::default();
    let clock = Arc::new(Mutex::new(CLOCK));
    let now = Arc::clone(&clock);
    let events = Arc::clone(&out);
    let tts = Tts::new(
        TtsServer {
            url,
            model: model.into(),
            ..TtsServer::default()
        },
        key,
        language,
        voice,
        Arc::new(move || *now.lock().unwrap()),
        Box::new(Recorder {
            counts: Map::new(),
            out: Arc::clone(&out),
        }),
        Box::new(move |e| events.lock().unwrap().push(event(e))),
    );
    Client { tts, out, clock }
}

fn opt(v: &Value) -> Option<&str> {
    v.as_str()
}

async fn session(case: &Value) -> Vec<Value> {
    let (url, seen) = serve(case["server"].clone(), None).await;
    let c = client(
        url,
        case["model"].as_str().unwrap(),
        case["key"].as_str().unwrap(),
        case["language"].as_str().unwrap(),
        case["voice"].as_str().unwrap(),
    );
    for step in case["steps"].as_array().unwrap() {
        if let Some(t) = step["clock"].as_f64() {
            *c.clock.lock().unwrap() = t;
        }
        match step["do"].as_str().unwrap() {
            "start" | "tick" => c.tts.keep().await.expect("a keeper round"),
            "say" => {
                let said = c
                    .tts
                    .say(
                        step["text"].as_str().unwrap(),
                        opt(&step["voice"]),
                        opt(&step["language"]),
                        step["speed"].as_f64().unwrap(),
                    )
                    .await;
                let op = match said {
                    Ok(done) => json!(["said", done]),
                    Err(e) => json!(["raised", e.to_string()]),
                };
                c.out.lock().unwrap().push(op);
            }
            "close" => c.tts.close().await,
            other => panic!("unknown step {other}"),
        }
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut ops: Vec<Value> = seen.lock().unwrap().values().flatten().cloned().collect();
    ops.extend(c.out.lock().unwrap().iter().cloned());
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

/// Waits up to `limit` for the server to have received `n` frames on any connection.
async fn frames(seen: &Seen, n: usize, limit: Duration) -> Vec<Value> {
    let until = tokio::time::Instant::now() + limit;
    loop {
        let all: Vec<Value> = seen.lock().unwrap().values().flatten().cloned().collect();
        if all.len() >= n || tokio::time::Instant::now() >= until {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn start_opens_and_keeps_the_connection_warm() {
    let (url, seen) = serve(json!([]), None).await;
    let c = client(url, "tts-rt-v2", "test-key", "vi", "Maya");
    c.tts.start();
    let opened = frames(&seen, 1, Duration::from_secs(5)).await;
    assert_eq!(opened, vec![json!(["auth", 1, "Bearer test-key"])]);
    // the server has the request before the client has the answer: a round waits for the opening one to end, so
    // that the connection's idle time starts at CLOCK
    c.tts.keep().await.unwrap();
    *c.clock.lock().unwrap() = CLOCK + 24.9;
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert_eq!(
        frames(&seen, 1, Duration::ZERO).await.len(),
        1,
        "keep_alive before KEEPALIVE_S"
    );
    *c.clock.lock().unwrap() = CLOCK + 25.0;
    let kept = frames(&seen, 2, Duration::from_secs(5)).await;
    assert_eq!(kept.get(1), Some(&json!(["json", 1, {"keep_alive": true}])));
    c.tts.close().await;
    *c.clock.lock().unwrap() = CLOCK + 100.0;
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert_eq!(
        frames(&seen, 0, Duration::ZERO).await,
        vec![
            json!(["auth", 1, "Bearer test-key"]),
            json!(["json", 1, {"keep_alive": true}]),
            json!(["close", 1, 1000]),
        ]
    );
}

#[tokio::test]
async fn the_api_key_never_shows_in_errors() {
    let key = "sk-fictional-0000-key";
    let shows = |text: &str| assert!(!text.contains(key), "the key shows in {text}");

    let (url, _seen) = serve(json!([]), Some(401)).await;
    let rejected = client(url, "tts-rt-v2", key, "en", "Maya");
    let err = rejected
        .tts
        .say("Hello.", None, None, 1.0)
        .await
        .expect_err("a refused handshake fails the sentence");
    shows(&err.to_string());
    shows(&format!("{err:?}"));
    let err = rejected
        .tts
        .keep()
        .await
        .expect_err("a refused handshake fails the keeper round");
    shows(&err.to_string());
    shows(&format!("{:?}", rejected.out.lock().unwrap()));

    let closed_port = {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("ws://{}", l.local_addr().unwrap())
    };
    let unreachable = client(closed_port, "tts-rt-v2", key, "en", "Maya");
    let said = unreachable.tts.say("Hello.", None, None, 1.0).await;
    assert!(matches!(said, Ok(false)), "{said:?}");
    let out = format!("{:?}", unreachable.out.lock().unwrap());
    assert!(
        out.contains("TTS connection lost while speaking: 'Hello.'"),
        "{out}"
    );
    shows(&out);
}

#[tokio::test]
async fn a_malformed_message_fails_the_sentence_not_the_connection() {
    let script = json!([
        {"conn": 1, "after": 2, "send": [{"raw": "{nope"}]},
        {"conn": 1, "after": 4, "send": [{"raw": "[1, 2]"}]},
        {"conn": 1, "after": 6, "send": [{"stream_id": "s3", "audio": "QUJ"}]},
        {"conn": 1, "after": 8, "send": [{"stream_id": "s4", "audio": 7}]},
        {"conn": 1, "after": 10, "send": [{"raw": "\"just a string\""}]},
        {"conn": 1, "after": 12, "send": [
            {"stream_id": "s6", "audio": {"pcm": 4, "seed": 1}},
            {"stream_id": "s6", "terminated": true}
        ]}
    ]);
    let (url, seen) = serve(script, None).await;
    let c = client(url, "tts-rt-v2", "test-key", "en", "Maya");
    for n in 1..=5 {
        let said = c.tts.say(&format!("Bad {n}."), None, None, 1.0).await;
        assert!(said.is_err(), "sentence {n}: {said:?}");
    }
    let said = c.tts.say("Good.", None, None, 1.0).await;
    assert!(matches!(said, Ok(true)), "{said:?}");
    c.tts.close().await;
    let auths = frames(&seen, 0, Duration::ZERO)
        .await
        .iter()
        .filter(|op| op[0] == "auth")
        .count();
    assert_eq!(
        auths, 1,
        "the sentences after a bad message used a new connection"
    );
}

#[tokio::test]
async fn a_dropped_sentence_still_ends() {
    let (url, _seen) = serve(json!([]), None).await;
    let c = client(url, "tts-rt-v2", "test-key", "en", "Maya");
    let waited = tokio::time::timeout(
        Duration::from_millis(300),
        c.tts.say("Never answered.", None, None, 1.0),
    )
    .await;
    assert!(waited.is_err(), "the server never answers");
    assert_eq!(
        *c.out.lock().unwrap(),
        vec![
            json!(["event", "tts_start", "Never answered."]),
            json!(["event", "tts_end", ""]),
        ]
    );
}

#[tokio::test]
async fn close_ends_a_sentence_still_waiting() {
    let script = json!([{"conn": 1, "after": 2, "send": [{"stream_id": "s1", "audio": {"pcm": 4, "seed": 1}}]}]);
    let (url, seen) = serve(script, None).await;
    let c = Arc::new(client(url, "tts-rt-v2", "test-key", "en", "Maya"));
    let speaker = Arc::clone(&c);
    let sentence =
        tokio::spawn(async move { speaker.tts.say("Never ends.", None, None, 1.0).await });
    let until = tokio::time::Instant::now() + Duration::from_secs(5);
    while !c.out.lock().unwrap().iter().any(|op| op[1] == "audio") {
        assert!(tokio::time::Instant::now() < until, "the audio never came");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::timeout(Duration::from_secs(5), c.tts.close())
        .await
        .expect("close waited for the sentence");
    let said = sentence.await.unwrap();
    assert!(matches!(said, Ok(false)), "{said:?}");
    let out = c.out.lock().unwrap().clone();
    assert_eq!(
        out,
        vec![
            json!(["event", "tts_start", "Never ends."]),
            json!(["event", "audio", "01020304"]),
            json!([
                "event",
                "error",
                "TTS connection lost while speaking: 'Never ends.'"
            ]),
            json!(["event", "tts_end", ""]),
            json!(["flush", {"chars": 11, "input": 3, "audio_out_s": 4.0 / 48000.0}, null]),
        ]
    );
    assert_eq!(
        frames(&seen, 4, Duration::from_secs(2)).await.last(),
        Some(&json!(["close", 1, 1000]))
    );
}

#[tokio::test]
async fn audio_is_decoded_as_python_b64decode() {
    let script = json!([{"conn": 1, "after": 2, "send": [
        {"stream_id": "s1", "audio": "QUJD="},
        {"stream_id": "s1", "audio": "QQ==QUJD"},
        {"stream_id": "s1", "audio": "=QQ=="},
        {"stream_id": "s1", "audio": "QUJ=D"},
        {"stream_id": "s1", "audio": "QU\nJD QQ==="},
        {"stream_id": "s1", "audio": "AB=="},
        {"stream_id": "s1", "terminated": true}
    ]}]);
    let (url, _seen) = serve(script, None).await;
    let c = client(url, "tts-rt-v2", "test-key", "en", "Maya");
    let said = c.tts.say("Odd padding.", None, None, 1.0).await;
    assert!(matches!(said, Ok(true)), "{said:?}");
    let audio: Vec<Value> = c
        .out
        .lock()
        .unwrap()
        .iter()
        .filter(|op| op[1] == "audio")
        .map(|op| op[2].clone())
        .collect();
    assert_eq!(
        audio,
        vec![
            json!("414243"),
            json!("41"),
            json!("41"),
            json!("4142"),
            json!("41424341"),
            json!("00"),
        ]
    );
    for bad in ["QQ", "QUJ", "Q", "QUJDQ===", "QQ=Q"] {
        let script = json!([{"conn": 1, "after": 2, "send": [{"stream_id": "s1", "audio": bad}]}]);
        let (url, _seen) = serve(script, None).await;
        let c = client(url, "tts-rt-v2", "test-key", "en", "Maya");
        let said = c.tts.say("Bad.", None, None, 1.0).await;
        assert!(said.is_err(), "{bad:?}: {said:?}");
    }
}

#[tokio::test]
async fn close_ends_a_sentence_still_opening() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (asked, request) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        tcp.readable().await.unwrap(); // the upgrade request came; it is never answered
        let _ = asked.send(());
        let _open = tcp;
        std::future::pending::<()>().await;
    });
    let c = Arc::new(client(url, "tts-rt-v2", "test-key", "en", "Maya"));
    let speaker = Arc::clone(&c);
    let sentence = tokio::spawn(async move { speaker.tts.say("Too late.", None, None, 1.0).await });
    request.await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), c.tts.close())
        .await
        .expect("close waited for the opening");
    let said = sentence.await.unwrap();
    assert!(matches!(said, Ok(false)), "{said:?}");
    assert_eq!(
        *c.out.lock().unwrap(),
        vec![
            json!(["event", "tts_start", "Too late."]),
            json!([
                "event",
                "error",
                "TTS connection lost while speaking: 'Too late.'"
            ]),
            json!(["event", "tts_end", ""]),
            json!(["flush", {}, null]),
        ]
    );
}

#[tokio::test]
async fn a_sentence_after_close_says_it_was_not_read() {
    let (url, seen) = serve(json!([]), None).await;
    let c = client(url, "tts-rt-v2", "test-key", "en", "Maya");
    c.tts.close().await;
    let said = c.tts.say("After.", None, None, 1.0).await;
    assert!(matches!(said, Ok(false)), "{said:?}");
    assert_eq!(
        c.out.lock().unwrap()[1..],
        [
            json!(["event", "tts_start", "After."]),
            json!([
                "event",
                "error",
                "TTS connection lost while speaking: 'After.'"
            ]),
            json!(["event", "tts_end", ""]),
        ]
    );
    assert!(
        frames(&seen, 1, Duration::from_millis(300))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn the_keeper_opens_nothing_after_close() {
    let (url, seen) = serve(json!([]), None).await;
    let c = client(url, "tts-rt-v2", "test-key", "en", "Maya");
    c.tts.keep().await.expect("a keeper round");
    c.tts.close().await;
    *c.clock.lock().unwrap() = CLOCK + 100.0;
    c.tts.keep().await.expect("a keeper round");
    c.tts.keep().await.expect("a keeper round");
    c.tts.start();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        frames(&seen, 0, Duration::ZERO).await,
        vec![
            json!(["auth", 1, "Bearer test-key"]),
            json!(["close", 1, 1000]),
        ]
    );
}
