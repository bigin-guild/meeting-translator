//! What the `mt_engine::llm` tests share: a fake HTTP/1.1 server on 127.0.0.1 that answers the n-th request with the
//! n-th step of a script (the shape of `tests/golden/llm_cases.json`, as `tests/golden/llm_golden.py` serves it), an
//! environment, a fixed clock and the golden file.
#![allow(dead_code)]

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mt_core::pricing::LocalTime;
use mt_core::pyjson::{self, Json};
use mt_core::usage::Clock;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

pub const MOVED: &str = "/moved";
const HEADERS: [&str; 6] = [
    "authorization",
    "x-goog-api-key",
    "x-api-key",
    "content-type",
    "anthropic-version",
    "anthropic-beta",
];

pub fn golden() -> Value {
    serde_json::from_str(include_str!("../../../../tests/golden/llm.json")).expect("llm.json")
}

/// Each call case's script with its JSON bodies written in the golden's key order (serde_json's `Value` sorts keys,
/// and a reply's error text shows the order): a `json` body becomes `raw_json`, the text the fake sends.
pub fn ordered_script(id: &str) -> Vec<Value> {
    let golden: Value = golden();
    let ordered =
        pyjson::loads(include_str!("../../../../tests/golden/llm.json")).expect("llm.json");
    let Json::Object(root) = ordered else {
        panic!("llm.json is an object")
    };
    let Some(Json::List(calls)) = pyjson::get(&root, "calls") else {
        panic!("llm.json has calls")
    };
    let field = |v: &Json, k: &str| match v {
        Json::Object(o) => pyjson::get(o, k).cloned(),
        _ => None,
    };
    let case = calls
        .iter()
        .find(|c| field(c, "id") == Some(Json::Str(id.into())))
        .expect("the case");
    let Some(Json::List(steps)) = field(case, "server") else {
        panic!("{id}: a server script")
    };
    let plain = golden["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .unwrap()["server"]
        .clone();
    plain
        .as_array()
        .unwrap()
        .iter()
        .zip(&steps)
        .map(|(step, ordered)| {
            let mut step = step.as_object().unwrap().clone();
            if let Some(body) = field(ordered, "json") {
                step.remove("json");
                step.insert(
                    "raw_json".into(),
                    Value::String(pyjson::dumps_compact(&body)),
                );
            }
            if let Some(Json::List(events)) = field(ordered, "sse") {
                let text: String = events
                    .iter()
                    .map(|e| match e {
                        Json::List(pair) => match &pair[..] {
                            [Json::Str(name), data] => format!(
                                "event: {name}
data: {}

",
                                pyjson::dumps_compact(data)
                            ),
                            _ => panic!("{id}: an event is [name, data]"),
                        },
                        _ => panic!("{id}: an event is [name, data]"),
                    })
                    .collect();
                step.remove("sse");
                step.insert("raw_sse".into(), Value::String(text));
            }
            Value::Object(step)
        })
        .collect()
}

fn moved_reply() -> Value {
    json!({"choices": [{"message": {"content": "moved"}}], "candidates": [{"content": {"parts": [{"text": "moved"}]}}],
           "id": "msg_moved", "type": "message", "role": "assistant", "model": "moved", "stop_reason": "end_turn",
           "content": [{"type": "text", "text": "moved"}], "usage": {"input_tokens": 1, "output_tokens": 1}})
}

#[derive(Default)]
struct Seen {
    requests: Vec<Value>,
    moved: Vec<Value>,
}

pub struct Fake {
    pub url: String,
    seen: Arc<Mutex<Seen>>,
    task: JoinHandle<()>,
}

impl Fake {
    pub async fn start(script: Vec<Value>) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Seen::default()));
        let script = Arc::new(script);
        let shared = seen.clone();
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, shared.clone(), script.clone()));
            }
        });
        Fake { url, seen, task }
    }

    pub fn requests(&self) -> Vec<Value> {
        self.seen.lock().unwrap().requests.clone()
    }

    pub fn moved(&self) -> Vec<Value> {
        self.seen.lock().unwrap().moved.clone()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_request(
    socket: &mut TcpStream,
) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
    let mut buf = Vec::new();
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let mut chunk = [0u8; 4096];
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path) = (first.next()?.to_string(), first.next()?.to_string());
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let mut chunk = [0u8; 4096];
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some((method, path, headers, body))
}

fn body_of(step: &Value) -> (Vec<u8>, &'static str) {
    if let Some(v) = step.get("raw_json") {
        (v.as_str().unwrap().as_bytes().to_vec(), "application/json")
    } else if let Some(v) = step.get("raw_sse") {
        (v.as_str().unwrap().as_bytes().to_vec(), "text/event-stream")
    } else if let Some(v) = step.get("json") {
        (serde_json::to_vec(v).unwrap(), "application/json")
    } else if let Some(v) = step.get("text") {
        (
            v.as_str().unwrap().as_bytes().to_vec(),
            "text/plain; charset=utf-8",
        )
    } else if let Some(v) = step.get("hex") {
        let hex = v.as_str().unwrap();
        let bytes = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        (bytes, "application/octet-stream")
    } else if let Some(v) = step.get("sse") {
        let text: String = v
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("event: {}\ndata: {}\n\n", e[0].as_str().unwrap(), e[1]))
            .collect();
        (text.into_bytes(), "text/event-stream")
    } else {
        (Vec::new(), "application/json")
    }
}

async fn serve(mut socket: TcpStream, seen: Arc<Mutex<Seen>>, script: Arc<Vec<Value>>) {
    let Some((method, path, headers, body)) = read_request(&mut socket).await else {
        return;
    };
    let mut kept = serde_json::Map::new();
    for h in HEADERS {
        if let Some(v) = headers.get(h) {
            kept.insert(h.into(), Value::String(v.clone()));
        }
    }
    let parsed = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let record = json!(["request", method, path, kept, parsed]);
    let step = {
        let mut seen = seen.lock().unwrap();
        if path == MOVED {
            seen.moved.push(record);
            json!({"status": 200, "json": moved_reply()})
        } else {
            seen.requests.push(record);
            let n = seen.requests.len();
            script
                .get(n - 1)
                .cloned()
                .unwrap_or_else(|| json!({"status": 599, "text": "unscripted"}))
        }
    };
    if let Some(d) = step.get("delay").and_then(Value::as_f64) {
        tokio::time::sleep(Duration::from_secs_f64(d)).await;
    }
    if step.get("drop").is_some() {
        let _ = socket.shutdown().await;
        return;
    }
    let (bytes, kind) = body_of(&step);
    let mut head = format!(
        "HTTP/1.1 {} Fake\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n",
        step["status"],
        bytes.len()
    );
    if let Some(loc) = step.get("location").and_then(Value::as_str) {
        head += &format!("Location: {loc}\r\n");
    }
    if let Some(extra) = step.get("headers").and_then(Value::as_object) {
        for (k, v) in extra {
            head += &format!("{k}: {}\r\n", v.as_str().unwrap());
        }
    }
    head += "\r\n";
    let _ = socket.write_all(head.as_bytes()).await;
    if let Some(d) = step.get("body_delay").and_then(Value::as_f64) {
        let _ = socket.flush().await;
        tokio::time::sleep(Duration::from_secs_f64(d)).await;
    }
    let _ = socket.write_all(&bytes).await;
    let _ = socket.shutdown().await;
}

pub type TestEnv = Box<dyn Fn(&str) -> Option<OsString>>;

/// An environment holding only the given variables.
pub fn env(vars: &[(&str, &str)]) -> TestEnv {
    let vars: HashMap<String, OsString> = vars
        .iter()
        .map(|(k, v)| (k.to_string(), OsString::from(v)))
        .collect();
    Box::new(move |name: &str| vars.get(name).cloned())
}

pub struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 12,
            day: 6,
            hour: 9,
            minute: 30,
            second: 15,
        }
    }

    fn perf_counter(&self) -> f64 {
        0.0
    }
}

/// A fresh path for a usage file, removed with its folder when dropped.
pub struct UsageFile(pub PathBuf);

impl UsageFile {
    pub fn new() -> UsageFile {
        static N: AtomicU64 = AtomicU64::new(0);
        // the clock too: Windows reuses process ids, and a call left running can write after the drop
        let dir = std::env::temp_dir().join(format!(
            "mt-llm-test-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        UsageFile(dir.join("usage.jsonl"))
    }

    pub fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    pub fn lines(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.0)
            .map(|t| {
                t.lines()
                    .map(|l| serde_json::from_str(l).unwrap())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Drop for UsageFile {
    fn drop(&mut self) {
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
