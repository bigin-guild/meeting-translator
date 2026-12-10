//! `mt-cli listen|speak` on this machine's devices against fake Soniox servers on 127.0.0.1, as `main.py` runs
//! without `--file`: the capture opens after the engine connected, a device spec that matches nothing ends the run with
//! `mt/audio.py`'s message, and `--out` plays the voice through the `Player`. A test needing a device it lacks skips;
//! no test plays anything but silence or changes a device.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_platform::device::{DeviceTable, is_virtual_mic};
use mt_platform::{AudioOutput, Wasapi};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const TIMEOUT: Duration = Duration::from_secs(60);
const HINT: &str = "Run: mt-cli devices";
const MISSING_KEY: &str = "Missing SONIOX_API_KEY. Put it in .env (see .env.example).";
/// One second of 16 kHz PCM16: a live run is finished by the fake server once this much came.
const ONE_SECOND: i64 = 32000;
const CLEARED_ENV: [&str; 5] = [
    "SONIOX_API_KEY",
    "SONIOX_STT_MODEL",
    "SONIOX_TTS_MODEL",
    "SONIOX_ENDPOINT_DELAY_MS",
    "OPENAI_API_KEY",
];
const CLEAR: &str = "\r\x1b[2K";

fn skip(why: &str) {
    eprintln!("SKIP: {why}");
}

/// Windows' privacy settings keep desktop apps from the microphone: every open is refused.
fn mic_blocked() -> bool {
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    [
        format!(r"HKLM\{STORE}"),
        format!(r"HKCU\{STORE}"),
        format!(r"HKCU\{STORE}\NonPackaged"),
    ]
    .iter()
    .any(|key| {
        Command::new("reg")
            .args(["query", key, "/v", "Value"])
            .output()
            .is_ok_and(|found| String::from_utf8_lossy(&found.stdout).contains("Deny"))
    })
}

fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("mt-cli-live-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A copy of `mt-cli` in a folder of its own, away from any `.env` beside the built one.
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

fn table() -> DeviceTable {
    Wasapi.table().expect("the endpoints")
}

fn name_at(t: &DeviceTable, index: Option<usize>) -> Option<String> {
    let index = index?;
    t.endpoints
        .iter()
        .find(|d| d.index == index)
        .map(|d| d.name.clone())
}

#[derive(Default)]
struct Seen {
    config: Option<Value>,
    bytes: i64,
    tts: usize,
}

type Shared = Arc<Mutex<Seen>>;

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// The fake STT server: records the configuration and the bytes of audio, sends each step's messages once more than
/// its `after_bytes` came, and sends `finished` when the audio ends or, given `finish_after`, once that much came.
async fn stt_server(
    listener: TcpListener,
    steps: Vec<Value>,
    finish_after: Option<i64>,
    seen: Shared,
) {
    let Ok((tcp, _)) = listener.accept().await else {
        return;
    };
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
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
                if finish_after.is_some_and(|n| bytes > n) {
                    break;
                }
            }
            _ => {}
        }
    }
    let _ = ws
        .send(Message::text(
            json!({"tokens": [], "finished": true}).to_string(),
        ))
        .await;
    while let Some(Ok(_)) = ws.next().await {}
}

/// The fake TTS server: every stream is answered with 200 ms of silence.
async fn tts_server(listener: TcpListener, seen: Shared) {
    while let Ok((tcp, _)) = listener.accept().await {
        let seen = Arc::clone(&seen);
        tokio::spawn(async move {
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
                return;
            };
            loop {
                let (Some(cfg), Some(_)) = (next_json(&mut ws).await, next_json(&mut ws).await)
                else {
                    return;
                };
                seen.lock().unwrap().tts += 1;
                let sid = cfg["stream_id"].clone();
                let silence = base64::engine::general_purpose::STANDARD.encode(vec![0u8; 9600]);
                for m in [
                    json!({"stream_id": sid, "audio": silence, "audio_end": false}),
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

fn mt_cli(args: &[String], env: &[(&str, String)]) -> Output {
    let mut cmd = Command::new(bin());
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
    child.wait_with_output().unwrap()
}

/// `mt-cli` with these arguments against a fake STT and TTS server; what it printed and what the servers saw.
async fn run(args: &[&str], steps: Vec<Value>, finish_after: Option<i64>) -> (Output, Seen) {
    let seen: Shared = Arc::default();
    let (stt, stt_url) = listen().await;
    let (tts, tts_url) = listen().await;
    let stt_task = tokio::spawn(stt_server(stt, steps, finish_after, Arc::clone(&seen)));
    let tts_task = tokio::spawn(tts_server(tts, Arc::clone(&seen)));
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let env = vec![
        ("SONIOX_API_KEY", "test-key".to_string()),
        ("SONIOX_STT_URL", stt_url),
        ("SONIOX_TTS_URL", tts_url),
    ];
    let out = tokio::task::spawn_blocking(move || mt_cli(&args, &env))
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), stt_task).await;
    tts_task.abort();
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    (out, seen)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_capture_spec_names_mt_cli_devices() {
    let bad_index = (table().endpoints.len() + 1000).to_string();
    let nowhere = "No such device (Orrin)";
    for (args, want) in [
        (
            vec!["listen", "--device", nowhere],
            format!("No 'loopback' device matching '{nowhere}'. {HINT}"),
        ),
        (
            vec!["listen", "--device", &bad_index],
            format!("Device #{bad_index} is not a WASAPI 'loopback' device. {HINT}"),
        ),
        (
            vec!["speak", "--mic", nowhere, "--out", "none"],
            format!("No 'mic' device matching '{nowhere}'. {HINT}"),
        ),
    ] {
        let (out, seen) = run(&args, Vec::new(), None).await;
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: stderr: {stderr}");
        assert_eq!(
            stderr.lines().collect::<Vec<_>>(),
            [want.as_str()],
            "{args:?}"
        );
        assert!(
            seen.config.is_some(),
            "{args:?}: the engine connects before the device opens, as main.py"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn live_runs_need_the_key_before_a_device() {
    for args in [vec!["listen"], vec!["speak", "--out", "none"]] {
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        // a closed port: should the key check ever be skipped, nothing is reached
        let env = [("SONIOX_STT_URL", "ws://127.0.0.1:9".to_string())];
        let out = tokio::task::spawn_blocking({
            let args = args.clone();
            move || mt_cli(&args, &env)
        })
        .await
        .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: stderr: {stderr}");
        assert_eq!(
            stderr.lines().collect::<Vec<_>>(),
            [MISSING_KEY],
            "{args:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn listen_captures_the_default_speakers() {
    let t = table();
    let Some(speakers) = name_at(&t, t.default_output) else {
        return skip("no default output device");
    };
    let (out, seen) = run(&["listen"], Vec::new(), Some(ONE_SECOND)).await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        stderr.contains(&format!("[audio] loopback: {speakers} [Loopback] (")),
        "stderr: {stderr}"
    );
    assert_eq!(seen.config.unwrap()["sample_rate"], 16000);
    assert!(seen.bytes > ONE_SECOND, "{} bytes", seen.bytes);
}

#[tokio::test(flavor = "multi_thread")]
async fn speak_captures_the_default_mic() {
    let t = table();
    let Some(mic) = name_at(&t, t.default_input) else {
        return skip("no default mic");
    };
    let (out, seen) = run(&["speak", "--out", "none"], Vec::new(), Some(ONE_SECOND)).await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    // E_ACCESSDENIED from the open
    if out.status.code() == Some(1) && stderr.contains("0x80070005") && mic_blocked() {
        return skip("Windows keeps desktop apps from the microphone");
    }
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        stderr.contains(&format!("[audio] mic: {mic} (")),
        "stderr: {stderr}"
    );
    assert!(seen.bytes > ONE_SECOND, "{} bytes", seen.bytes);
}

fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize, frame: &[i64]) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..frames {
        for &s in frame {
            w.write_sample(s as i16).unwrap();
        }
    }
    w.finalize().unwrap();
}

/// The permanent caption lines, each as it stands after its last wipe.
fn caption_lines(stdout: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = stdout.split('\n').collect();
    lines.pop();
    lines
        .into_iter()
        .map(|l| l.rsplit(CLEAR).next().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn speak_plays_the_voice_on_an_output_device() {
    let speakers = Wasapi.default_output().unwrap_or_default();
    if speakers.is_empty() {
        return skip("no default output device");
    }
    if is_virtual_mic(&speakers) {
        return skip("the default output is a virtual cable: the voice would reach a meeting");
    }
    let golden: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/golden/cli.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let case = golden["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "soniox-speak")
        .expect("the soniox-speak session");
    let dir = scratch("speakers");
    let (src, out_wav) = (dir.join("in.wav"), dir.join("out.wav"));
    let w = &case["wav"];
    let frame: Vec<i64> = w["frame"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    write_wav(
        &src,
        w["rate"].as_u64().unwrap() as u32,
        frame.len() as u16,
        w["frames"].as_u64().unwrap() as usize,
        &frame,
    );
    let (src, out_wav_arg) = (src.display().to_string(), out_wav.display().to_string());
    let args = [
        "speak",
        "--file",
        &src,
        "--out",
        "speakers",
        "--max-speed",
        "1.2",
        "--max-lag",
        "5",
        "--terms",
        "BigIn, corBase",
        "--save-wav",
        &out_wav_arg,
    ];
    let steps = case["stt"].as_array().unwrap().clone();
    let (out, seen) = run(&args, steps, None).await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        stderr.contains(&format!("[audio] out: {speakers} (")),
        "stderr: {stderr}"
    );
    let want = &case["run"];
    assert_eq!(seen.tts, want["tts"].as_array().unwrap().len());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<Value> = caption_lines(&stdout)
        .into_iter()
        .map(Value::from)
        .collect();
    assert_eq!(Value::from(lines), want["lines"]);
    let wav = hound::WavReader::open(&out_wav).unwrap();
    assert_eq!(
        u64::from(wav.duration()),
        want["wav"]["frames"].as_u64().unwrap()
    );
}
