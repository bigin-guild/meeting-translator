//! Parity tier 3: `mt-cli listen|speak --file` run as a process against a fake Soniox STT server written in Rust that
//! plays the scripts of `tests/golden/cli.json` (once more than n bytes of audio came, send these messages;
//! `finished` when the audio ends) and a fake TTS server that answers every stream with 200 ms of PCM, as
//! `tests/golden/cli_golden.py` ran `main.py`. The STT configuration, what the TTS server was asked, the caption lines,
//! the JSONL log's kinds and texts and the saved WAV must be what `main.py` gave. Its `--engine openai` sessions run
//! against a fake OpenAI realtime server the same way.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::LogRecord;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

const TIMEOUT: Duration = Duration::from_secs(60);
const PCM_200MS: usize = 9600;
/// Bytes of 16 kHz audio sent beyond or short of Python's: none, both resample with libsoxr's same settings.
const STT_BYTES_TOLERANCE: i64 = 0;
const CLEARED_ENV: [&str; 7] = [
    "SONIOX_API_KEY",
    "SONIOX_STT_MODEL",
    "SONIOX_TTS_MODEL",
    "SONIOX_ENDPOINT_DELAY_MS",
    "OPENAI_API_KEY",
    "OPENAI_RT_URL",
    "OPENAI_RT_TRANSCRIBE_MODEL",
];
const RT_PATH: &str = "/v1/realtime/translations?model=gpt-realtime-translate";
/// An OpenAI audio delta the harness fills with 200 ms of PCM.
const PCM_MARK: &str = "<pcm_200ms>";
/// `mt.text.Display` wipes its live line with this before a permanent line.
const CLEAR: &str = "\r\x1b[2K";
const MISSING_KEY: &str = "Missing SONIOX_API_KEY. Put it in .env (see .env.example).";
const NOT_16_BIT: &str =
    "WAV must be 16-bit PCM (ffmpeg -i in.m4a -ac 1 -ar 16000 -c:a pcm_s16le out.wav)";

fn golden() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/cli.json");
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/cli.json is missing: run python tests/golden_test.py --write cli <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/cli.json is not valid JSON")
}

fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("mt-cli-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_wav(path: &Path, rate: u32, channels: u16, bits: u16, frames: usize, frame: &[i64]) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: bits,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..frames {
        for &s in frame {
            if bits == 8 {
                w.write_sample(s as i8).unwrap();
            } else {
                w.write_sample(s as i16).unwrap();
            }
        }
    }
    w.finalize().unwrap();
}

#[derive(Default)]
struct Seen {
    auth: Option<String>,
    path: Option<String>,
    config: Option<Value>,
    bytes: i64,
    tts: Vec<Value>,
    problems: Vec<String>,
}

type Shared = Arc<Mutex<Seen>>;

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// The fake STT server: records the Authorization header and the configuration, sends each step's messages once more
/// than its `after_bytes` of audio came, and answers the end of the audio with `finished`.
async fn stt_server(listener: TcpListener, steps: Vec<Value>, seen: Shared) {
    let Ok((tcp, _)) = listener.accept().await else {
        return;
    };
    let auth = Arc::clone(&seen);
    let callback = move |req: &Request, resp: Response| {
        auth.lock().unwrap().auth = req
            .headers()
            .get("Authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Ok(resp)
    };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await else {
        return;
    };
    if let Some(Ok(Message::Text(t))) = ws.next().await {
        seen.lock().unwrap().config = serde_json::from_str(&t).ok();
    }
    let mut steps = steps.into_iter().peekable();
    while let Some(Ok(msg)) = ws.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(b) => {
                let bytes = {
                    let mut s = seen.lock().unwrap();
                    s.bytes += b.len() as i64;
                    s.bytes
                };
                while let Some(step) = steps.next_if(|s| bytes > s["after_bytes"].as_i64().unwrap())
                {
                    for m in step["send"].as_array().unwrap() {
                        let _ = ws.send(Message::text(m.to_string())).await;
                    }
                }
            }
            _ => {}
        }
    }
    let left: Vec<Value> = steps.collect();
    if !left.is_empty() {
        seen.lock()
            .unwrap()
            .problems
            .push(format!("STT steps never sent: {left:?}"));
    }
    let _ = ws
        .send(Message::text(
            json!({"tokens": [], "finished": true}).to_string(),
        ))
        .await;
    while let Some(Ok(_)) = ws.next().await {}
}

fn pcm_200ms() -> String {
    base64::engine::general_purpose::STANDARD.encode(b"\x01\x00".repeat(PCM_200MS / 2))
}

/// The fake OpenAI realtime server: records the Authorization header, the request path and the `session.update`,
/// counts the decoded audio, sends each step's messages once more than its `after_bytes` came, and answers
/// `session.close` with `session.closed`.
async fn rt_server(listener: TcpListener, steps: Vec<Value>, seen: Shared) {
    let Ok((tcp, _)) = listener.accept().await else {
        return;
    };
    let request = Arc::clone(&seen);
    let callback = move |req: &Request, resp: Response| {
        let mut s = request.lock().unwrap();
        s.auth = req
            .headers()
            .get("Authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        s.path = req.uri().path_and_query().map(|p| p.as_str().to_owned());
        Ok(resp)
    };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await else {
        return;
    };
    seen.lock().unwrap().config = next_json(&mut ws).await;
    let mut steps = steps.into_iter().peekable();
    while let Some(ev) = next_json(&mut ws).await {
        if ev["type"] == "session.close" {
            break;
        }
        let audio = base64::engine::general_purpose::STANDARD
            .decode(ev["audio"].as_str().unwrap_or_default())
            .unwrap_or_default();
        let bytes = {
            let mut s = seen.lock().unwrap();
            s.bytes += audio.len() as i64;
            s.bytes
        };
        while let Some(step) = steps.next_if(|s| bytes > s["after_bytes"].as_i64().unwrap()) {
            for m in step["send"].as_array().unwrap() {
                let mut m = m.clone();
                if m["delta"] == PCM_MARK {
                    m["delta"] = json!(pcm_200ms());
                }
                let _ = ws.send(Message::text(m.to_string())).await;
            }
        }
    }
    let left: Vec<Value> = steps.collect();
    if !left.is_empty() {
        seen.lock()
            .unwrap()
            .problems
            .push(format!("OpenAI steps never sent: {left:?}"));
    }
    let _ = ws
        .send(Message::text(json!({"type": "session.closed"}).to_string()))
        .await;
    while let Some(Ok(_)) = ws.next().await {}
}

/// The fake TTS server: on every connection, each stream's configuration (`keep_alive` skipped) and text are recorded
/// without their stream id and answered with 200 ms of PCM.
async fn tts_server(listener: TcpListener, seen: Shared) {
    while let Ok((tcp, _)) = listener.accept().await {
        let seen = Arc::clone(&seen);
        tokio::spawn(async move {
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
                return;
            };
            loop {
                let (Some(mut cfg), Some(mut txt)) =
                    (next_json(&mut ws).await, next_json(&mut ws).await)
                else {
                    return;
                };
                let sid = cfg.as_object_mut().unwrap().remove("stream_id").unwrap();
                if txt.as_object_mut().unwrap().remove("stream_id") != Some(sid.clone()) {
                    seen.lock()
                        .unwrap()
                        .problems
                        .push(format!("text of another stream: {txt}"));
                }
                seen.lock().unwrap().tts.push(json!([cfg, txt]));
                let pcm = pcm_200ms();
                for m in [
                    json!({"stream_id": sid, "audio": pcm, "audio_end": false}),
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

/// The next JSON text frame, `keep_alive` skipped (connection-level, timing-dependent); `None` once the client left.
async fn next_json<S>(ws: &mut tokio_tungstenite::WebSocketStream<S>) -> Option<Value>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(t))) => {
                let v: Value = serde_json::from_str(&t).ok()?;
                if v.get("keep_alive").is_none() {
                    return Some(v);
                }
            }
            Some(Ok(_)) => {}
            _ => return None,
        }
    }
}

fn mt_cli(exe: &Path, args: &[String], env: &[(&str, String)]) -> (Output, Duration) {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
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
    let elapsed = start.elapsed();
    (child.wait_with_output().unwrap(), elapsed)
}

/// A copy of `mt-cli` in a folder of its own: a `.env` a developer puts beside `target/<profile>/mt-cli` (where the
/// program reads it) must never reach a test.
fn bin() -> PathBuf {
    static COPY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    COPY.get_or_init(|| {
        let built = PathBuf::from(env!("CARGO_BIN_EXE_mt-cli"));
        let copy = scratch("bin").join(built.file_name().unwrap());
        std::fs::copy(&built, &copy).unwrap();
        copy
    })
    .clone()
}

/// A copy of `mt-cli` alone in a folder of its own.
fn bin_alone(name: &str) -> PathBuf {
    let exe = scratch(name).join(bin().file_name().unwrap());
    std::fs::copy(bin(), &exe).unwrap();
    exe
}

/// The permanent lines `Display` printed, as `cli_golden.caption_lines` reads them: each line as it stands after its
/// last wipe; what follows the last newline is returned apart.
fn caption_lines(stdout: &str) -> (Vec<&str>, &str) {
    fn after_wipe(line: &str) -> &str {
        line.rsplit(CLEAR).next().unwrap()
    }
    let lines: Vec<&str> = stdout.split('\n').collect();
    let (last, lines) = lines.split_last().unwrap();
    (
        lines.iter().map(|l| after_wipe(l)).collect(),
        after_wipe(last),
    )
}

/// A copy of `mt-cli` with this `.env` beside it.
fn bin_with_dotenv(name: &str, dotenv: &str) -> PathBuf {
    let dir = scratch(name);
    let exe = dir.join(bin().file_name().unwrap());
    std::fs::copy(bin(), &exe).unwrap();
    std::fs::write(dir.join(".env"), dotenv).unwrap();
    exe
}

/// Runs one recorded session and returns what differs from Python's run.
async fn session(case: &Value) -> Vec<String> {
    let id = case["id"].as_str().unwrap();
    let want = &case["run"];
    let dir = scratch(id);
    let (src, log, out_wav) = (
        dir.join("in.wav"),
        dir.join("run.jsonl"),
        dir.join("out.wav"),
    );
    let w = &case["wav"];
    let frame: Vec<i64> = w["frame"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    let rate = w["rate"].as_u64().unwrap() as u32;
    let frames = w["frames"].as_u64().unwrap() as usize;
    write_wav(&src, rate, frame.len() as u16, 16, frames, &frame);

    let seen: Shared = Arc::default();
    let openai = case["engine"] == "openai";
    let steps = case["stt"].as_array().unwrap().clone();
    let (stt, stt_url) = listen().await;
    let (tts, tts_url) = listen().await;
    let (rt, rt_url) = listen().await;
    let stt_task = if openai {
        tokio::spawn(rt_server(rt, steps, Arc::clone(&seen)))
    } else {
        tokio::spawn(stt_server(stt, steps, Arc::clone(&seen)))
    };
    let tts_task = tokio::spawn(tts_server(tts, Arc::clone(&seen)));

    let cmd = case["cmd"].as_str().unwrap();
    let engine = if openai { "openai" } else { "soniox" };
    let mut args: Vec<String> = vec![
        cmd.into(),
        "--engine".into(),
        engine.into(),
        "--file".into(),
        src.display().to_string(),
    ];
    args.extend(["--log".into(), log.display().to_string()]);
    args.extend(
        case["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_owned()),
    );
    if cmd == "speak" {
        args.extend([
            "--out".into(),
            "none".into(),
            "--save-wav".into(),
            out_wav.display().to_string(),
        ]);
    }
    let env = vec![
        ("SONIOX_API_KEY", "test-key".to_string()),
        ("OPENAI_API_KEY", "test-key".to_string()),
        ("SONIOX_STT_URL", stt_url),
        ("SONIOX_TTS_URL", tts_url),
        ("OPENAI_RT_URL", format!("{rt_url}{RT_PATH}")),
    ];
    let (out, elapsed) = tokio::task::spawn_blocking(move || mt_cli(&bin(), &args, &env))
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), stt_task).await;
    tts_task.abort();

    let mut problems = Vec::new();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    check(
        &mut problems,
        id,
        "exit",
        json!(out.status.code()),
        &want["exit"],
    );
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    check(
        &mut problems,
        id,
        "problems",
        json!(seen.problems),
        &json!([]),
    );
    check(&mut problems, id, "auth", json!(seen.auth), &want["auth"]);
    let (config, bytes) = if openai {
        check(&mut problems, id, "path", json!(seen.path), &want["path"]);
        ("session", "audio_bytes")
    } else {
        check(&mut problems, id, "tts", json!(seen.tts), &want["tts"]);
        ("stt_config", "stt_bytes")
    };
    check(&mut problems, id, config, json!(seen.config), &want[config]);
    let gap = seen.bytes - want[bytes].as_i64().unwrap();
    if gap.abs() > STT_BYTES_TOLERANCE {
        problems.push(format!(
            "{id}: {bytes} {} vs Python {}",
            seen.bytes, want[bytes]
        ));
    }
    // real time: the file, then a 2 s silent tail
    let real = frames as f64 / f64::from(rate) + 2.0;
    if elapsed.as_secs_f64() < real - 0.1 {
        problems.push(format!(
            "{id}: ran {elapsed:?}, faster than real time ({real} s)"
        ));
    }

    let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let (lines, last) = caption_lines(&stdout);
    check(&mut problems, id, "lines", json!(lines), &want["lines"]);
    check(
        &mut problems,
        id,
        "after the last line",
        json!(last),
        &json!(""),
    );

    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let mut records = Vec::new();
    for line in text.lines() {
        if let Err(e) = LogRecord::parse(line) {
            problems.push(format!(
                "{id}: log line not as Python writes it ({e}): {line}"
            ));
        }
        records.push(serde_json::from_str::<Value>(line).unwrap());
    }
    let logged: Vec<Value> = records
        .iter()
        .filter(|r| r["kind"] != "audio_start")
        .map(|r| json!([r["kind"], r["text"]]))
        .collect();
    check(&mut problems, id, "log", json!(logged), &want["log"]);
    let starts = records
        .iter()
        .filter(|r| r["kind"] == "audio_start")
        .count();
    check(
        &mut problems,
        id,
        "audio_starts",
        json!(starts),
        &want["audio_starts"],
    );
    let saved = hound::WavReader::open(&out_wav).ok().map(|r| {
        let s = r.spec();
        json!({"channels": s.channels, "sampwidth": s.bits_per_sample / 8, "rate": s.sample_rate,
               "frames": r.duration()})
    });
    check(&mut problems, id, "wav", json!(saved), &want["wav"]);
    if !problems.is_empty() {
        problems.push(format!("{id}: stderr: {stderr}"));
    }
    problems
}

fn check(problems: &mut Vec<String>, id: &str, what: &str, got: Value, want: &Value) {
    if &got != want {
        problems.push(format!("{id}: {what}: golden {want} != mt-cli {got}"));
    }
}

async fn sessions_of(engine: &str, cmd: &str) {
    let golden = golden();
    let cases: Vec<&Value> = golden["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["cmd"] == cmd && c["engine"].as_str().unwrap_or("soniox") == engine)
        .collect();
    assert!(
        !cases.is_empty(),
        "no {engine} {cmd} session in tests/golden/cli.json"
    );
    let mut problems = Vec::new();
    for case in cases {
        problems.extend(session(case).await);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn listen_runs_match_python_golden() {
    sessions_of("soniox", "listen").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn speak_runs_match_python_golden() {
    sessions_of("soniox", "speak").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_listen_runs_match_python_golden() {
    sessions_of("openai", "listen").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_speak_runs_match_python_golden() {
    sessions_of("openai", "speak").await;
}

/// `--log` without a file name, or `--log auto`, writes `logs/<mode>-<YYYYmmdd-HHMMSS>.jsonl` beside the program, as
/// main.py writes it beside itself, and says where on stderr.
#[tokio::test(flavor = "multi_thread")]
async fn log_without_a_file_name_goes_to_logs_beside_the_program() {
    for (n, (cmd, log)) in [("listen", None), ("speak", Some("auto"))]
        .into_iter()
        .enumerate()
    {
        let exe = bin_alone(&format!("log-auto-{n}"));
        let dir = exe.parent().unwrap().to_path_buf();
        let src = dir.join("in.wav");
        write_wav(&src, 16000, 1, 16, 1600, &[0]);
        let seen: Shared = Arc::default();
        let (stt, stt_url) = listen().await;
        let stt_task = tokio::spawn(stt_server(stt, Vec::new(), Arc::clone(&seen)));
        let (tts, tts_url) = listen().await;
        let tts_task = tokio::spawn(tts_server(tts, Arc::clone(&seen)));
        let mut args = vec![cmd.to_string(), "--file".into(), src.display().to_string()];
        args.push("--log".into());
        args.extend(log.map(String::from));
        if cmd == "speak" {
            args.extend(["--out".into(), "none".into()]);
        }
        let env = [
            ("SONIOX_API_KEY", "test-key".to_string()),
            ("SONIOX_STT_URL", stt_url),
            ("SONIOX_TTS_URL", tts_url),
        ];
        let (out, _) = tokio::task::spawn_blocking(move || mt_cli(&exe, &args, &env))
            .await
            .unwrap();
        let _ = tokio::time::timeout(Duration::from_secs(5), stt_task).await;
        tts_task.abort();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
        let logs: Vec<PathBuf> = std::fs::read_dir(dir.join("logs"))
            .unwrap_or_else(|e| panic!("no logs folder beside the program ({e}); stderr: {stderr}"))
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(logs.len(), 1, "{logs:?}");
        let name = logs[0].file_name().unwrap().to_str().unwrap();
        let stamp = name
            .strip_prefix(&format!("{cmd}-"))
            .and_then(|n| n.strip_suffix(".jsonl"))
            .unwrap_or_else(|| panic!("{name}"));
        let (date, time) = stamp.split_once('-').unwrap_or_else(|| panic!("{name}"));
        assert!(
            date.len() == 8
                && time.len() == 6
                && (date.to_owned() + time).bytes().all(|b| b.is_ascii_digit()),
            "{name} is not <mode>-YYYYmmdd-HHMMSS.jsonl"
        );
        assert!(
            stderr
                .lines()
                .any(|l| l == format!("[log] {}", logs[0].display())),
            "stderr: {stderr}"
        );
        let text = std::fs::read_to_string(&logs[0]).unwrap();
        assert!(text.contains("\"endpoint\""), "{text}");
    }
}

/// With `--engine openai`, main.py warns that `--terms`, `--max-speed` and `--max-lag` do nothing, then needs the
/// OpenAI key.
#[test]
fn openai_warns_of_soniox_only_options_then_needs_its_key() {
    let dir = scratch("openai-warn");
    let src = dir.join("in.wav");
    write_wav(&src, 16000, 1, 16, 1600, &[0]);
    let file = src.display().to_string();
    // a closed port: should the key check ever be skipped, nothing is reached
    let env = [
        ("SONIOX_API_KEY", "test-key".to_string()),
        ("OPENAI_RT_URL", "ws://127.0.0.1:9".to_string()),
    ];
    let terms = "[warn] --terms is ignored: gpt-realtime-translate has no glossary.";
    let pacing = "[warn] --max-speed/--max-lag need sentence boundaries: Soniox only.";
    let missing = "Missing OPENAI_API_KEY. Put it in .env (see .env.example).";
    for (args, want) in [
        (vec!["listen", "--terms", "Acme"], vec![terms, missing]),
        (vec!["listen", "--terms", " , "], vec![missing]),
        (
            vec![
                "speak",
                "--out",
                "none",
                "--terms",
                "Acme",
                "--max-speed",
                "1.2",
            ],
            vec![terms, pacing, missing],
        ),
        (
            vec!["speak", "--out", "none", "--max-lag", "0.5"],
            vec![pacing, missing],
        ),
        (
            vec!["speak", "--out", "none", "--max-speed", "1.0"],
            vec![missing],
        ),
    ] {
        let mut all: Vec<String> = vec![args[0].into(), "--engine".into(), "openai".into()];
        all.extend(["--file".into(), file.clone()]);
        all.extend(args[1..].iter().map(|a| a.to_string()));
        let (out, _) = mt_cli(&bin(), &all, &env);
        let stderr = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
        assert_eq!(out.status.code(), Some(1), "{args:?}: stderr: {stderr}");
        assert_eq!(stderr.lines().collect::<Vec<_>>(), want, "{args:?}");
    }
}

#[test]
fn missing_key_fails_with_mains_message() {
    let dir = scratch("missing-key");
    let src = dir.join("in.wav");
    write_wav(&src, 16000, 1, 16, 1600, &[0]);
    let args = ["listen", "--file", src.to_str().unwrap()].map(String::from);
    // a closed port: should the key check ever be skipped, nothing is reached
    let env = [
        ("SONIOX_STT_URL", "ws://127.0.0.1:9".to_string()),
        ("SONIOX_TTS_URL", "ws://127.0.0.1:9".to_string()),
    ];
    let (out, _) = mt_cli(&bin(), &args, &env);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert!(stderr.contains(MISSING_KEY), "stderr: {stderr}");
}

#[test]
fn a_wav_that_is_not_16_bit_is_refused() {
    let dir = scratch("8-bit");
    let src = dir.join("in.wav");
    write_wav(&src, 16000, 1, 8, 1600, &[3]);
    let args = ["listen", "--file", src.to_str().unwrap()].map(String::from);
    let env = [
        ("SONIOX_API_KEY", "test-key".to_string()),
        ("SONIOX_STT_URL", "ws://127.0.0.1:9".to_string()),
    ];
    let (out, _) = mt_cli(&bin(), &args, &env);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert!(stderr.contains(NOT_16_BIT), "stderr: {stderr}");
}

/// `.env` beside the program fills what the environment lacks and never overrides what it has, as `main.load_env`.
#[tokio::test(flavor = "multi_thread")]
async fn dotenv_beside_the_binary_fills_only_what_is_missing() {
    let dir = scratch("dotenv");
    let exe = dir.join(bin().file_name().unwrap());
    std::fs::copy(bin(), &exe).unwrap();
    let src = dir.join("in.wav");
    write_wav(&src, 16000, 1, 16, 1600, &[0]);
    let seen: Shared = Arc::default();
    let (stt, stt_url) = listen().await;
    let stt_task = tokio::spawn(stt_server(stt, Vec::new(), Arc::clone(&seen)));
    std::fs::write(
        dir.join(".env"),
        "# fictional keys for a test\r\n  SONIOX_API_KEY = \"dotenv-key\" \r\nSONIOX_STT_URL=ws://127.0.0.1:9\n",
    )
    .unwrap();
    let args = ["listen", "--file", src.to_str().unwrap()].map(String::from);
    let env = [("SONIOX_STT_URL", stt_url)];
    let (out, _) = tokio::task::spawn_blocking(move || mt_cli(&exe, &args, &env))
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), stt_task).await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert_eq!(
        seen.lock().unwrap().auth.as_deref(),
        Some("Bearer dotenv-key"),
        "the key comes from .env; the URL from the environment, or nothing would have connected"
    );
}

/// main.py's `mt.soniox` reads the Soniox server settings when imported, before `load_env`: a `.env` never sets them.
#[tokio::test(flavor = "multi_thread")]
async fn dotenv_does_not_change_the_soniox_servers() {
    let exe = bin_with_dotenv(
        "dotenv-servers",
        "SONIOX_API_KEY=dotenv-key\nSONIOX_STT_MODEL=from-dotenv\nSONIOX_ENDPOINT_DELAY_MS=abc\n",
    );
    let src = exe.with_file_name("in.wav");
    write_wav(&src, 16000, 1, 16, 1600, &[0]);
    let seen: Shared = Arc::default();
    let (stt, stt_url) = listen().await;
    let stt_task = tokio::spawn(stt_server(stt, Vec::new(), Arc::clone(&seen)));
    let args = ["listen", "--file", src.to_str().unwrap()].map(String::from);
    let env = [("SONIOX_STT_URL", stt_url)];
    let (out, _) = tokio::task::spawn_blocking(move || mt_cli(&exe, &args, &env))
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), stt_task).await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    let config = seen
        .lock()
        .unwrap()
        .config
        .clone()
        .expect("a configuration was sent");
    assert_eq!(config["model"], "stt-rt-v6", "{config}");
    assert_eq!(config["max_endpoint_delay_ms"], 1500, "{config}");
}

/// A WAV whose header promises more than the file holds is sent to where it ends, as `wave.readframes` reads it.
#[tokio::test(flavor = "multi_thread")]
async fn a_wav_cut_short_is_streamed_to_its_end() {
    let dir = scratch("cut-short");
    let src = dir.join("in.wav");
    write_wav(&src, 16000, 1, 16, 8000, &[7]);
    let whole = std::fs::read(&src).unwrap();
    std::fs::write(&src, &whole[..whole.len() - 4000]).unwrap();
    let seen: Shared = Arc::default();
    let (stt, stt_url) = listen().await;
    let stt_task = tokio::spawn(stt_server(stt, Vec::new(), Arc::clone(&seen)));
    let args = ["listen", "--file", src.to_str().unwrap()].map(String::from);
    let env = [
        ("SONIOX_API_KEY", "test-key".to_string()),
        ("SONIOX_STT_URL", stt_url),
    ];
    let (out, _) = tokio::task::spawn_blocking(move || mt_cli(&bin(), &args, &env))
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), stt_task).await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    // 12 000 bytes of the file, then the 2 s tail of 16 kHz silence
    assert_eq!(seen.lock().unwrap().bytes, 12000 + 64000);
}
