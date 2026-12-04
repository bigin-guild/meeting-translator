//! Parity tiers 2 and 3: `mt_engine::soniox::speak::speak` against a fake Soniox STT server that plays the scripts of
//! `tests/golden/soniox_speak.json` (once the client sent n audio frames and the fake TTS server answered k streams,
//! send these messages) and a fake Soniox TTS server that reads every stream, with a fake gender source. The STT
//! configuration, what the TTS server received, the STT side's events and the voice's events must be what
//! `mt/soniox.py`'s `speak()` gave, each in order; and `Feed` and `Gate` as `_Feed` and `_Gate`.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::{Event, LogRecord};
use mt_core::voices::Gender;
use mt_engine::soniox::client::{Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{
    Feed, Flush, Gate, GenderSource, Live, PitchStats, Replayers, SentencePitch, Speak, speak,
};
use mt_engine::soniox::tts::TtsServer;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// The golden script's audio: 20 ms frames of silence, and how many follow the script's last step.
const CHUNK: usize = 640;
const EVERY: Duration = Duration::from_millis(20);
const TAIL: usize = 10;
/// 75 zero bytes, as the golden script's fake TTS server sends them.
const AUDIO_B64: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const TIMEOUT: Duration = Duration::from_secs(15);
/// For all steps, well within `TIMEOUT`, so a step that never comes is named.
const STEP_TIMEOUT: Duration = Duration::from_secs(10);

type Log = Arc<Mutex<Vec<Value>>>;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/soniox_speak.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/soniox_speak.json is missing: run python tests/golden_test.py --write soniox_speak <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/soniox_speak.json is not valid JSON")
}

#[derive(Default)]
struct Progress {
    frames: AtomicU64,
    answered: AtomicU64,
    done: AtomicBool,
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// The fake STT server: records the configuration, plays the script in order (each step once its frame and answer
/// counts are reached), and answers the end of the audio with `finished` once the script is done.
async fn stt_server(
    listener: TcpListener,
    script: Vec<Value>,
    progress: Arc<Progress>,
    config: Log,
    problems: Log,
) {
    let Ok((tcp, _)) = listener.accept().await else {
        return;
    };
    let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let (sink, mut source) = ws.split();
    let sink = Arc::new(tokio::sync::Mutex::new(sink));
    if let Some(Ok(Message::Text(t))) = source.next().await {
        config.lock().unwrap().push(json!([
            "stt",
            "config",
            serde_json::from_str::<Value>(&t).unwrap()
        ]));
    }
    let player = tokio::spawn({
        let sink = Arc::clone(&sink);
        let progress = Arc::clone(&progress);
        async move {
            let until = Instant::now() + STEP_TIMEOUT;
            'steps: for step in script {
                let after = step["after"].as_u64().unwrap_or(0);
                let after_said = step["after_said"].as_u64().unwrap_or(0);
                while progress.frames.load(Ordering::SeqCst) < after
                    || progress.answered.load(Ordering::SeqCst) < after_said
                {
                    if Instant::now() >= until {
                        problems
                            .lock()
                            .unwrap()
                            .push(json!(format!("STT step {step} never came")));
                        break 'steps;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                for m in step["send"].as_array().unwrap() {
                    let _ = sink.lock().await.send(Message::text(m.to_string())).await;
                }
            }
            progress.done.store(true, Ordering::SeqCst);
        }
    });
    while let Some(Ok(msg)) = source.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(_) => {
                progress.frames.fetch_add(1, Ordering::SeqCst);
            }
            _ => {}
        }
    }
    let _ = player.await;
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = sink.lock().await.send(Message::text(finished)).await;
    while let Some(Ok(_)) = source.next().await {}
}

/// The fake TTS server: every stream is read (75 bytes of audio, then `terminated`), or answered with an error when
/// its number is in `errors`.
async fn tts_server(
    listener: TcpListener,
    errors: Vec<u64>,
    progress: Arc<Progress>,
    log: Arc<Mutex<BTreeMap<u64, Vec<Value>>>>,
) {
    let mut conns = 0;
    while let Ok((tcp, _)) = listener.accept().await {
        conns += 1;
        tokio::spawn(tts_connection(
            conns,
            tcp,
            errors.clone(),
            Arc::clone(&progress),
            Arc::clone(&log),
        ));
    }
}

async fn tts_connection(
    conn: u64,
    tcp: tokio::net::TcpStream,
    errors: Vec<u64>,
    progress: Arc<Progress>,
    log: Arc<Mutex<BTreeMap<u64, Vec<Value>>>>,
) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let record = |v: &Value| {
        log.lock()
            .unwrap()
            .entry(conn)
            .or_default()
            .push(json!(["tts", conn, v]))
    };
    loop {
        let Some(cfg) = next_json(&mut ws).await else {
            return;
        };
        record(&cfg);
        if cfg["keep_alive"] == true {
            continue;
        }
        let Some(text) = next_json(&mut ws).await else {
            return;
        };
        record(&text);
        let sid = cfg["stream_id"].clone();
        let n = progress.answered.load(Ordering::SeqCst) + 1;
        let answers = if errors.contains(&n) {
            vec![
                json!({"stream_id": sid, "error_code": 400, "error_type": "invalid_request",
                        "error_message": "fictional failure"}),
            ]
        } else {
            vec![
                json!({"stream_id": sid, "audio": AUDIO_B64}),
                json!({"stream_id": sid, "terminated": true}),
            ]
        };
        for a in answers {
            if ws.send(Message::text(a.to_string())).await.is_err() {
                return;
            }
        }
        progress.answered.fetch_add(1, Ordering::SeqCst);
    }
}

async fn next_json(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> Option<Value> {
    loop {
        match ws.next().await? {
            Ok(Message::Text(t)) => return serde_json::from_str(&t).ok(),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

/// The golden script's pitch source: a speaker's verdict is known from their first word, their hz moves through
/// the case's list with each word, flush measures nothing more; a sentence's gender is found by its span's start.
struct FakePitch {
    speakers: Value,
    sentences: Vec<Value>,
    n: Mutex<HashMap<String, u64>>,
}

fn gender(v: &Value) -> Option<Gender> {
    match v.as_str() {
        Some("m") => Some(Gender::M),
        Some("f") => Some(Gender::F),
        _ => None,
    }
}

impl GenderSource for FakePitch {
    fn write(&self, _pcm: &[u8]) {}

    fn speech(&self, speaker: &str, _start_ms: f64, _end_ms: f64) -> Vec<String> {
        *self
            .n
            .lock()
            .unwrap()
            .entry(speaker.to_owned())
            .or_default() += 1;
        vec![speaker.to_owned()]
    }

    fn flush(&self) -> Vec<String> {
        Vec::new()
    }

    fn gender(&self, speaker: Option<&str>) -> Option<Gender> {
        let s = speaker.filter(|s| self.n.lock().unwrap().get(*s).is_some_and(|n| *n > 0))?;
        gender(&self.speakers[s]["gender"])
    }

    fn settled(&self, speaker: Option<&str>) -> bool {
        self.gender(speaker).is_some() && self.speakers[speaker.unwrap()]["settled"] == true
    }

    fn stats(&self, speaker: &str) -> PitchStats {
        let k = self.n.lock().unwrap().get(speaker).copied().unwrap_or(0);
        let hz = self.speakers[speaker]["hz"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        PitchStats {
            hz: if k == 0 || hz.is_empty() {
                None
            } else {
                hz[(k as usize).min(hz.len()) - 1].as_i64()
            },
            frames: k,
            gender: self.gender(Some(speaker)),
        }
    }

    fn sentence(&self, start_ms: f64, _end_ms: f64) -> SentencePitch {
        self.sentences
            .iter()
            .find(|s| s["start_ms"].as_f64() == Some(start_ms))
            .map_or(
                SentencePitch {
                    gender: None,
                    hz: None,
                    frames: 0,
                },
                |s| SentencePitch {
                    gender: gender(&s["gender"]),
                    hz: s["hz"].as_i64(),
                    frames: s["frames"].as_u64().unwrap(),
                },
            )
    }

    fn audio(&self, _start_ms: f64, _end_ms: f64) -> Vec<u8> {
        Vec::new()
    }

    fn restart(&self) {
        self.n.lock().unwrap().clear();
    }
}

struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

fn no_meter() -> Box<dyn Meter + Send> {
    Box::new(NoMeter)
}

const VOICE_KINDS: [&str; 5] = ["tts_start", "audio", "tts_end", "voice_pick", "error"];

fn op(e: Event) -> Value {
    match e {
        Event::TtsStart { text, .. } => json!(["voice", "tts_start", text]),
        Event::TtsEnd { .. } => json!(["voice", "tts_end", ""]),
        Event::Audio { pcm, .. } => json!(["voice", "audio", pcm.len()]),
        other => {
            let line = LogRecord::at(0.0, other).to_line().expect("a log line");
            let v: Value = serde_json::from_str(&line).unwrap();
            let side = if VOICE_KINDS.contains(&v["kind"].as_str().unwrap()) {
                "voice"
            } else {
                "event"
            };
            json!([side, v["kind"], v["text"]])
        }
    }
}

fn live(spec: &Value) -> Live {
    let flag = |k: &str, default: bool| spec[k].as_bool().unwrap_or(default);
    Live {
        voice: flag("voice", true),
        tts_speed: spec["tts_speed"].as_f64().unwrap_or(1.0),
        speak_same: flag("speak_same", false),
        voice_per_speaker: flag("voice_per_speaker", false),
        voice_by_gender: flag("voice_by_gender", false),
        langs: None,
        // the corpus was recorded with overlap off: it is the switch-off evidence
        overlap: false,
    }
}

async fn session(case: &Value) -> Vec<Value> {
    let progress = Arc::new(Progress::default());
    let (config, problems): (Log, Log) = (Arc::default(), Arc::default());
    let tts_log = Arc::new(Mutex::new(BTreeMap::new()));
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    tokio::spawn(stt_server(
        stt_listener,
        case["stt"].as_array().unwrap().clone(),
        Arc::clone(&progress),
        Arc::clone(&config),
        Arc::clone(&problems),
    ));
    let errors = case["tts_errors"]
        .as_array()
        .map(|e| e.iter().map(|n| n.as_u64().unwrap()).collect())
        .unwrap_or_default();
    tokio::spawn(tts_server(
        tts_listener,
        errors,
        Arc::clone(&progress),
        Arc::clone(&tts_log),
    ));

    let mut options = Options::new(case["src"].as_str().unwrap(), case["dst"].as_str().unwrap());
    options.diarize = case["diarize"].as_bool().unwrap_or(false);
    options.translate = case["translate"].as_bool().unwrap_or(true);
    let start = Instant::now();
    let cfg = Speak {
        stt: Server {
            url: stt_url,
            ..Server::default()
        },
        tts: TtsServer {
            url: tts_url,
            ..TtsServer::default()
        },
        api_key: "test-key".into(),
        options,
        voice: case["voice"].as_str().unwrap().into(),
        flush: Flush::default(),
        live: Arc::new(Mutex::new(live(&case["live"]))),
        replayers: Replayers::default(),
        clock: Arc::new(move || 1000.0 + start.elapsed().as_secs_f64()),
        echo: None,
        on_tokens: None,
    };
    let pitch = FakePitch {
        speakers: case["pitch"]["speakers"].clone(),
        sentences: case["pitch"]["sentences"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        n: Mutex::default(),
    };
    let audio = stream::unfold((Arc::clone(&progress), 0), |(progress, tail)| async move {
        let tail = if progress.done.load(Ordering::SeqCst) {
            tail + 1
        } else {
            tail
        };
        if tail > TAIL {
            return None;
        }
        tokio::time::sleep(EVERY).await;
        Some((Ok(Chunk::Audio(vec![0; CHUNK])), (progress, tail)))
    });
    let events: Log = Arc::default();
    let out = Arc::clone(&events);
    let emit = Arc::new(move |e: Event| out.lock().unwrap().push(op(e)));
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            cfg,
            audio,
            Box::new(pitch),
            &mut no_meter,
            Box::new(no_meter),
            emit,
        ),
    )
    .await
    .unwrap_or_else(|_| panic!("{}: speak did not end", case["id"]));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let problems = problems.lock().unwrap().clone();
    assert!(problems.is_empty(), "{}: {problems:?}", case["id"]);

    let mut ops = config.lock().unwrap().clone();
    ops.extend(tts_log.lock().unwrap().values().flatten().cloned());
    let events = events.lock().unwrap().clone();
    ops.extend(events.iter().filter(|e| e[0] == "event").cloned());
    ops.extend(events.iter().filter(|e| e[0] == "voice").cloned());
    ops.push(json!(["result", ended.err().map(|e| e.to_string())]));
    ops
}

fn first_difference(id: &str, want: &[Value], got: &[Value]) -> Option<String> {
    (0..want.len().max(got.len()))
        .find(|&n| want.get(n) != got.get(n))
        .map(|n| {
            format!(
                "{id} step {n}: golden {} != rust {}",
                want.get(n).map_or("(none)".into(), Value::to_string),
                got.get(n).map_or("(none)".into(), Value::to_string)
            )
        })
}

#[tokio::test]
async fn sessions_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in golden["sessions"].as_array().expect("sessions") {
        let id = case["id"].as_str().expect("id");
        let got = session(case).await;
        failures.extend(first_difference(id, case["ops"].as_array().unwrap(), &got));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test]
async fn feeds_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in golden["feeds"].as_array().expect("feeds") {
        let clock = Arc::new(Mutex::new(0.0));
        let now = Arc::clone(&clock);
        let mut feed = Feed::new(Arc::new(move || *now.lock().unwrap()));
        let mut got = Vec::new();
        for put in case["ops"].as_array().unwrap() {
            if let Some(t) = put["clock"].as_f64() {
                *clock.lock().unwrap() = t;
            }
            feed.put(match &put["put"] {
                Value::Null => None,
                Value::String(s) if s == "finalize" => Some(Chunk::Finalize),
                n => Some(Chunk::Audio(vec![0; n.as_u64().unwrap() as usize])),
            });
            got.push(json!(["t0", feed.t0()]));
        }
        let chunks: Vec<Value> = feed
            .chunks()
            .map(|c| match c.unwrap() {
                Chunk::Finalize => json!("finalize"),
                Chunk::Audio(pcm) => json!(pcm.len()),
            })
            .collect()
            .await;
        got.push(json!(["chunks", chunks]));
        let id = case["id"].as_str().unwrap();
        failures.extend(first_difference(id, case["out"].as_array().unwrap(), &got));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn gates_match_python_golden() {
    let golden = golden();
    let mut failures = Vec::new();
    for case in golden["gates"].as_array().expect("gates") {
        let mut gate = Gate::new(case["open"].as_bool().unwrap());
        let mut got = Vec::new();
        for op in case["ops"].as_array().unwrap() {
            let op = op.as_array().unwrap();
            if op[0] == "release" {
                got.push(json!(["release"]));
                gate.release(&mut |v: Vec<Value>| got_push(&mut got, v));
            } else {
                gate.call(op[1..].to_vec(), &mut |v: Vec<Value>| got_push(&mut got, v));
            }
        }
        let id = case["id"].as_str().unwrap();
        failures.extend(first_difference(id, case["out"].as_array().unwrap(), &got));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn got_push(got: &mut Vec<Value>, call: Vec<Value>) {
    let mut entry = vec![json!("got")];
    entry.extend(call);
    got.push(Value::Array(entry));
}

/// A Speak against these servers with the defaults, one voice.
fn plain(stt_url: String, tts_url: String) -> Speak {
    let start = Instant::now();
    Speak {
        stt: Server {
            url: stt_url,
            ..Server::default()
        },
        tts: TtsServer {
            url: tts_url,
            ..TtsServer::default()
        },
        api_key: "test-key".into(),
        options: Options::new("en", "vi"),
        voice: "Adrian".into(),
        flush: Flush::default(),
        live: Arc::default(),
        replayers: Replayers::default(),
        clock: Arc::new(move || 1000.0 + start.elapsed().as_secs_f64()),
        echo: None,
        on_tokens: None,
    }
}

fn no_pitch() -> Box<FakePitch> {
    Box::new(FakePitch {
        speakers: Value::Null,
        sentences: Vec::new(),
        n: Mutex::default(),
    })
}

fn silence()
-> impl futures_util::Stream<Item = Result<Chunk, mt_engine::soniox::client::AudioError>> + Send {
    stream::unfold(0, |n| async move {
        if n >= 500 {
            return None;
        }
        tokio::time::sleep(EVERY).await;
        Some((Ok(Chunk::Audio(vec![0; CHUNK])), n + 1))
    })
}

#[tokio::test]
async fn a_failing_stt_connection_ends_speak_with_its_error_and_reads_nothing_more() {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let tts_log = Arc::new(Mutex::new(BTreeMap::new()));
    // shorter than `min_chunk`, so it waits the 1.2 s idle flush, well past the error that follows it
    let pending = json!({"tokens": [{"text": "Pending", "is_final": true,
                                     "translation_status": "translation"}]});
    let failure =
        json!({"error_code": 401, "error_type": "unauthorized", "error_message": "fictional"});
    tokio::spawn(stt_server(
        stt_listener,
        vec![json!({"after": 1, "send": [pending, failure]})],
        Arc::clone(&progress),
        Arc::default(),
        Arc::default(),
    ));
    tokio::spawn(tts_server(
        tts_listener,
        Vec::new(),
        progress,
        Arc::clone(&tts_log),
    ));
    let events: Log = Arc::default();
    let out = Arc::clone(&events);
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            plain(stt_url, tts_url),
            silence(),
            no_pitch(),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e: Event| out.lock().unwrap().push(op(e))),
        ),
    )
    .await
    .expect("speak ends");
    let why = ended.expect_err("the STT error").to_string();
    assert_eq!(why, "Soniox STT 401 unauthorized: fictional");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let events = events.lock().unwrap().clone();
    assert!(
        events.contains(&json!(["event", "dst", "Pending"])),
        "{events:?}"
    );
    assert!(
        !events.iter().any(|e| e[0] == "voice"),
        "the backlog was read: {events:?}"
    );
    let texts: Vec<Value> = tts_log
        .lock()
        .unwrap()
        .values()
        .flatten()
        .cloned()
        .collect();
    assert!(
        texts.iter().all(|t| t[2].get("text").is_none()),
        "{texts:?}"
    );
}

#[tokio::test]
async fn a_failing_audio_source_ends_speak_with_its_error() {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    tokio::spawn(stt_server(
        stt_listener,
        Vec::new(),
        Arc::clone(&progress),
        Arc::default(),
        Arc::default(),
    ));
    tokio::spawn(tts_server(
        tts_listener,
        Vec::new(),
        progress,
        Arc::default(),
    ));
    let audio = stream::iter(vec![
        Ok(Chunk::Audio(vec![0; CHUNK])),
        Err("the microphone is gone".into()),
    ]);
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            plain(stt_url, tts_url),
            audio,
            no_pitch(),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(|_| {}),
        ),
    )
    .await
    .expect("speak ends");
    assert_eq!(
        ended.expect_err("the audio error").to_string(),
        "the microphone is gone"
    );
}
