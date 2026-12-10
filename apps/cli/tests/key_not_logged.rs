//! SEC-001: `mt-cli listen|speak` with both engines, run from a folder of its own (no `.env`) against fake servers,
//! once through a session and once with every handshake refused, never writes the fake API key in any form to its
//! `--log` file, stdout or stderr.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

const KEY: &str = "mt-fake-key-A2-3-canary-5b7e";
const TIMEOUT: Duration = Duration::from_secs(60);
const RT_PATH: &str = "/v1/realtime/translations?model=gpt-realtime-translate";
const PCM_MARK: &str = "<pcm_200ms>";
const CLEARED_ENV: [&str; 7] = [
    "SONIOX_API_KEY",
    "SONIOX_STT_MODEL",
    "SONIOX_TTS_MODEL",
    "SONIOX_ENDPOINT_DELAY_MS",
    "OPENAI_API_KEY",
    "OPENAI_RT_URL",
    "OPENAI_RT_TRANSCRIBE_MODEL",
];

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

fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("mt-cli-key-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A copy of `mt-cli` alone in a folder of its own, so no `.env` beside the built program is read.
fn bin_alone(name: &str) -> PathBuf {
    let built = PathBuf::from(env!("CARGO_BIN_EXE_mt-cli"));
    let exe = scratch(name).join(built.file_name().unwrap());
    std::fs::copy(&built, &exe).unwrap();
    exe
}

fn write_wav(path: &Path, wav: &Value) {
    let frame: Vec<i16> = wav["frame"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap() as i16)
        .collect();
    let spec = hound::WavSpec {
        channels: frame.len() as u16,
        sample_rate: wav["rate"].as_u64().unwrap() as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..wav["frames"].as_u64().unwrap() {
        for &s in &frame {
            w.write_sample(s).unwrap();
        }
    }
    w.finalize().unwrap();
}

fn case(id: &str) -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/cli.json");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    golden["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .unwrap_or_else(|| panic!("no {id} in tests/golden/cli.json"))
        .clone()
}

async fn accept(
    listener: &TcpListener,
    refuse: bool,
) -> Option<Result<WebSocketStream<tokio::net::TcpStream>, ()>> {
    let (tcp, _) = listener.accept().await.ok()?;
    let callback = move |_: &Request, resp: Response| {
        if refuse {
            let mut no = ErrorResponse::new(Some("no".into()));
            *no.status_mut() = 401.try_into().unwrap();
            Err(no)
        } else {
            Ok(resp)
        }
    };
    Some(
        tokio_tungstenite::accept_hdr_async(tcp, callback)
            .await
            .map_err(|_| ()),
    )
}

fn pcm_200ms() -> String {
    STANDARD.encode(b"\x01\x00".repeat(4800))
}

fn messages(steps: &[Value]) -> Vec<Message> {
    steps
        .iter()
        .flat_map(|s| s["send"].as_array().unwrap().clone())
        .map(|mut m| {
            if m["delta"] == PCM_MARK {
                m["delta"] = json!(pcm_200ms());
            }
            Message::text(m.to_string())
        })
        .collect()
}

/// Soniox STT: the scripted messages after the first audio, `finished` at the end of the audio.
async fn stt_server(listener: TcpListener, refuse: bool, steps: Vec<Value>) {
    while let Some(ws) = accept(&listener, refuse).await {
        let Ok(mut ws) = ws else { continue };
        let mut pending = Some(messages(&steps));
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Binary(_) => {
                    for m in pending.take().into_iter().flatten() {
                        let _ = ws.send(m).await;
                    }
                }
                Message::Text(t) if t.is_empty() => {
                    let _ = ws
                        .send(Message::text(
                            json!({"tokens": [], "finished": true}).to_string(),
                        ))
                        .await;
                }
                _ => {}
            }
        }
    }
}

/// OpenAI realtime: the scripted messages after the first audio, `session.closed` on `session.close`.
async fn rt_server(listener: TcpListener, refuse: bool, steps: Vec<Value>) {
    while let Some(ws) = accept(&listener, refuse).await {
        let Ok(mut ws) = ws else { continue };
        let mut pending = Some(messages(&steps));
        while let Some(Ok(msg)) = ws.next().await {
            let Message::Text(t) = msg else { continue };
            let ev: Value = serde_json::from_str(&t).unwrap_or_default();
            if ev["type"] == "session.input_audio_buffer.append" {
                for m in pending.take().into_iter().flatten() {
                    let _ = ws.send(m).await;
                }
            } else if ev["type"] == "session.close" {
                let _ = ws
                    .send(Message::text(json!({"type": "session.closed"}).to_string()))
                    .await;
            }
        }
    }
}

/// Soniox TTS: every stream's text answered with 200 ms of PCM.
async fn tts_server(listener: TcpListener, refuse: bool) {
    while let Some(ws) = accept(&listener, refuse).await {
        let Ok(mut ws) = ws else { continue };
        tokio::spawn(async move {
            while let Some(Ok(msg)) = ws.next().await {
                let Message::Text(t) = msg else { continue };
                let v: Value = serde_json::from_str(&t).unwrap_or_default();
                if v.get("text").is_none() {
                    continue;
                }
                let sid = v["stream_id"].clone();
                for m in [
                    json!({"stream_id": sid, "audio": pcm_200ms(), "audio_end": false}),
                    json!({"stream_id": sid, "audio": "", "audio_end": true}),
                    json!({"stream_id": sid, "terminated": true}),
                ] {
                    if ws.send(Message::text(m.to_string())).await.is_err() {
                        return;
                    }
                }
            }
        });
    }
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

fn mt_cli(exe: &Path, args: &[String], env: &[(&str, String)]) -> Output {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(exe.parent().unwrap())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for k in CLEARED_ENV {
        cmd.env_remove(k);
    }
    // The fake servers are on 127.0.0.1: no proxy of the machine running the tests (NO_PROXY also hides the registry).
    for k in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "WS_PROXY",
        "WSS_PROXY",
        "ALL_PROXY",
        "SOCKS_PROXY",
    ] {
        cmd.env_remove(k);
    }
    cmd.env("NO_PROXY", "*");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let start = Instant::now();
    let mut child = cmd.spawn().expect("mt-cli runs");
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            panic!("mt-cli ran longer than {TIMEOUT:?}: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

/// Runs one recorded case with the fake key and returns what it wrote: the `--log` file, stdout and stderr.
async fn run(id: &str, refuse: bool) -> (Option<i32>, String) {
    let case = case(id);
    let name = format!("{id}-{}", if refuse { "refused" } else { "session" });
    let exe = bin_alone(&name);
    let dir = exe.parent().unwrap().to_path_buf();
    let (src, log) = (dir.join("in.wav"), dir.join("run.jsonl"));
    write_wav(&src, &case["wav"]);

    let steps = case["stt"].as_array().unwrap().clone();
    let openai = case["engine"] == "openai";
    let (stt, stt_url) = listen().await;
    let (tts, tts_url) = listen().await;
    let (rt, rt_url) = listen().await;
    let servers = [
        tokio::spawn(stt_server(stt, refuse, steps.clone())),
        tokio::spawn(rt_server(rt, refuse, steps)),
        tokio::spawn(tts_server(tts, refuse)),
    ];

    let cmd = case["cmd"].as_str().unwrap();
    let mut args: Vec<String> = vec![
        cmd.into(),
        "--engine".into(),
        if openai { "openai" } else { "soniox" }.into(),
        "--file".into(),
        src.display().to_string(),
        "--log".into(),
        log.display().to_string(),
    ];
    args.extend(
        case["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_owned()),
    );
    if cmd == "speak" {
        args.extend(["--out".into(), "none".into()]);
    }
    let env = vec![
        ("SONIOX_API_KEY", KEY.to_string()),
        ("OPENAI_API_KEY", KEY.to_string()),
        ("SONIOX_STT_URL", stt_url),
        ("SONIOX_TTS_URL", tts_url),
        ("OPENAI_RT_URL", format!("{rt_url}{RT_PATH}")),
    ];
    let out = tokio::task::spawn_blocking(move || mt_cli(&exe, &args, &env))
        .await
        .unwrap();
    for s in servers {
        s.abort();
    }
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let written = format!(
        "--log:\n{logged}\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
    (out.status.code(), written)
}

#[tokio::test(flavor = "multi_thread")]
async fn mt_cli_never_prints_or_logs_the_key() {
    let ids = [
        "soniox-listen",
        "soniox-speak",
        "openai-listen",
        "openai-speak",
    ];
    let mut runs = Vec::new();
    for id in ids {
        for refuse in [false, true] {
            runs.push(tokio::spawn(
                async move { (id, refuse, run(id, refuse).await) },
            ));
        }
    }
    for r in runs {
        let (id, refuse, (code, written)) = r.await.unwrap();
        if refuse {
            assert_ne!(code, Some(0), "{id} refused: {written}");
        } else {
            assert_eq!(code, Some(0), "{id}: {written}");
            assert!(
                written.contains("\"kind\""),
                "{id} logged nothing: {written}"
            );
        }
        for form in forms() {
            assert!(
                !written.contains(&form),
                "{id} (refused: {refuse}) wrote the key as {form:?}:\n{written}"
            );
        }
    }
}
