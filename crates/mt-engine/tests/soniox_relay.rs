//! Parity tier 3: `mt_engine::soniox::speak::speak` while the languages change and lines are read again, and
//! `replay_once` after it, against fake Soniox STT and TTS servers playing the scripts of
//! `tests/golden/soniox_relay.json` (one STT script per connection). Each STT connection's configuration and audio,
//! what the TTS server received, the STT side's events (with the words the fake pitch source measured) and the
//! voice's events must be what `mt/soniox.py` gave, each in order.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::{Event, LogRecord, ReplayToken};
use mt_core::voices::Gender;
use mt_engine::soniox::client::{Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{
    Flush, GenderSource, Line, Live, PitchStats, ReplayOnce, Replayers, SentencePitch, Speak,
    replay_once, speak,
};
use mt_engine::soniox::tts::TtsServer;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// The golden script's audio: 20 ms frames of silence, and how many follow the scripts' end.
const CHUNK: usize = 640;
const EVERY: Duration = Duration::from_millis(20);
const TAIL: u64 = 10;
/// 75 zero bytes, as the golden script's fake TTS server sends them.
const AUDIO_B64: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const TIMEOUT: Duration = Duration::from_secs(20);
/// For all steps, within `TIMEOUT`, so a step that never comes is named.
const STEP_TIMEOUT: Duration = Duration::from_secs(15);

type Log = Arc<Mutex<Vec<Value>>>;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/soniox_relay.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/soniox_relay.json is missing: run python tests/golden_test.py --write soniox_relay <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/soniox_relay.json is not valid JSON")
}

/// What one STT connection got.
#[derive(Default)]
struct Got {
    config: Mutex<Value>,
    frames: AtomicU64,
    finalized: AtomicU64,
}

#[derive(Default)]
struct Progress {
    conns: Mutex<Vec<Arc<Got>>>,
    answered: AtomicU64,
    /// STT scripts played to the end.
    finished: AtomicU64,
    problems: Mutex<Vec<String>>,
}

impl Progress {
    fn problem(&self, p: String) {
        self.problems.lock().unwrap().push(p);
    }
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// The fake STT server: connection k plays script k (each step once its frame, answer and finalize conditions are
/// met), and answers the end of the audio with `finished` once its script is done.
async fn stt_server(listener: TcpListener, scripts: Vec<Value>, progress: Arc<Progress>) {
    let until = Instant::now() + STEP_TIMEOUT;
    while let Ok((tcp, _)) = listener.accept().await {
        let me = Arc::new(Got::default());
        let k = {
            let mut conns = progress.conns.lock().unwrap();
            conns.push(Arc::clone(&me));
            conns.len() - 1
        };
        let script = scripts.get(k).cloned();
        if script.is_none() {
            progress.problem(format!("STT connection {} has no script", k + 1));
        }
        tokio::spawn(stt_connection(
            tcp,
            script.map_or_else(Vec::new, |s| s.as_array().unwrap().clone()),
            me,
            Arc::clone(&progress),
            until,
        ));
    }
}

async fn stt_connection(
    tcp: tokio::net::TcpStream,
    script: Vec<Value>,
    me: Arc<Got>,
    progress: Arc<Progress>,
    until: Instant,
) {
    let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let (sink, mut source) = ws.split();
    let sink = Arc::new(tokio::sync::Mutex::new(sink));
    if let Some(Ok(Message::Text(t))) = source.next().await {
        *me.config.lock().unwrap() = serde_json::from_str(&t).unwrap();
    }
    let player = tokio::spawn({
        let (sink, me, progress) = (Arc::clone(&sink), Arc::clone(&me), Arc::clone(&progress));
        async move {
            'steps: for step in script {
                let after = step["after"].as_u64().unwrap_or(0);
                let after_said = step["after_said"].as_u64().unwrap_or(0);
                let finalized = step["finalized"] == true;
                while me.frames.load(Ordering::SeqCst) < after
                    || progress.answered.load(Ordering::SeqCst) < after_said
                    || (finalized && me.finalized.load(Ordering::SeqCst) == 0)
                {
                    if Instant::now() >= until {
                        progress.problem(format!("STT step {step} never came"));
                        break 'steps;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                let wait = step["wait_ms"].as_u64().unwrap_or(0);
                tokio::time::sleep(Duration::from_millis(wait)).await;
                for m in step["send"].as_array().unwrap() {
                    let _ = sink.lock().await.send(Message::text(m.to_string())).await;
                }
            }
            progress.finished.fetch_add(1, Ordering::SeqCst);
        }
    });
    while let Some(Ok(msg)) = source.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Text(t) => {
                if serde_json::from_str::<Value>(&t).is_ok_and(|v| v["type"] == "finalize") {
                    me.finalized.fetch_add(1, Ordering::SeqCst);
                }
            }
            Message::Binary(_) => {
                me.frames.fetch_add(1, Ordering::SeqCst);
            }
            _ => {}
        }
    }
    let _ = player.await;
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = sink.lock().await.send(Message::text(finished)).await;
    while let Some(Ok(_)) = source.next().await {}
}

/// The fake TTS server: every stream is read (75 bytes of audio, then `terminated`), answered with an error when its
/// number is in `errors`, or cut after its audio (the connection closed) when it is in `drops`.
async fn tts_server(
    listener: TcpListener,
    errors: Vec<u64>,
    drops: Vec<u64>,
    progress: Arc<Progress>,
    log: Arc<Mutex<BTreeMap<u64, Vec<Value>>>>,
) {
    let mut conns = 0;
    while let Ok((tcp, _)) = listener.accept().await {
        conns += 1;
        tokio::spawn(tts_connection(
            conns,
            tcp,
            (errors.clone(), drops.clone()),
            Arc::clone(&progress),
            Arc::clone(&log),
        ));
    }
}

async fn tts_connection(
    conn: u64,
    tcp: tokio::net::TcpStream,
    (errors, drops): (Vec<u64>, Vec<u64>),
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
        let audio = json!({"stream_id": sid, "audio": AUDIO_B64});
        let answers = if errors.contains(&n) {
            vec![
                json!({"stream_id": sid, "error_code": 400, "error_type": "invalid_request",
                        "error_message": "fictional failure"}),
            ]
        } else if drops.contains(&n) {
            let _ = ws.send(Message::text(audio.to_string())).await;
            progress.answered.fetch_add(1, Ordering::SeqCst);
            let _ = ws.close(None).await;
            return;
        } else {
            vec![audio, json!({"stream_id": sid, "terminated": true})]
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

/// soniox_speak's fake pitch source, which also logs every word it is told of (`speech`) among the STT side's
/// events, and forgets the speakers on `restart`, as a new `pitch.Genders` does.
struct FakePitch {
    speakers: Value,
    sentences: Vec<Value>,
    n: Mutex<HashMap<String, u64>>,
    log: Log,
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

    fn speech(&self, speaker: &str, start_ms: f64, end_ms: f64) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .push(json!(["speech", speaker, start_ms, end_ms]));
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
        let none = SentencePitch {
            gender: None,
            hz: None,
            frames: 0,
        };
        self.sentences
            .iter()
            .find(|s| s["start_ms"].as_f64() == Some(start_ms))
            .map_or(none, |s| SentencePitch {
                gender: gender(&s["gender"]),
                hz: s["hz"].as_i64(),
                frames: s["frames"].as_u64().unwrap(),
            })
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

const VOICE_KINDS: [&str; 6] = [
    "tts_start",
    "audio",
    "tts_end",
    "voice_pick",
    "error",
    "replayed",
];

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

fn apply(live: &mut Live, spec: &Value) {
    let Some(spec) = spec.as_object() else {
        return;
    };
    for (k, v) in spec {
        match k.as_str() {
            "voice" => live.voice = v.as_bool().unwrap(),
            "tts_speed" => live.tts_speed = v.as_f64().unwrap(),
            "speak_same" => live.speak_same = v.as_bool().unwrap(),
            "voice_per_speaker" => live.voice_per_speaker = v.as_bool().unwrap(),
            "voice_by_gender" => live.voice_by_gender = v.as_bool().unwrap(),
            other => panic!("unknown live field {other}"),
        }
    }
}

fn token(v: &Value) -> ReplayToken {
    serde_json::from_value(v.clone()).expect("a token")
}

fn line(v: &Value) -> Line {
    Line {
        text: v["text"].as_str().unwrap().into(),
        lang: v["lang"].as_str().unwrap().into(),
        token: token(&v["token"]),
    }
}

fn langs(v: &Value) -> (String, String) {
    (v[0].as_str().unwrap().into(), v[1].as_str().unwrap().into())
}

/// A switch or line read again, made once its frame is reached and the TTS server answered enough streams.
struct Due {
    at: u64,
    after_said: u64,
    spec: Value,
    done: bool,
}

fn dues(v: &Value) -> Vec<Due> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|s| Due {
                    at: s["at"].as_u64().unwrap(),
                    after_said: s["after_said"].as_u64().unwrap_or(0),
                    spec: s.clone(),
                    done: false,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The audio as the golden script's: frames until every STT script is played, then `TAIL` more; before frame i, the
/// switches and lines due. Each connection's start frame, and whether the script (not timing) fixed it.
struct Source {
    progress: Arc<Progress>,
    live: Arc<Mutex<Live>>,
    replayers: Replayers,
    switches: Vec<Due>,
    replays: Vec<Due>,
    scripts: u64,
    langs: (String, String),
    starts: Arc<Mutex<Vec<(u64, bool)>>>,
    sent: Arc<AtomicU64>,
    i: u64,
    tail: u64,
}

impl Source {
    fn next(&mut self) -> bool {
        let p = &self.progress;
        let playing = p.finished.load(Ordering::SeqCst) < self.scripts
            && p.problems.lock().unwrap().is_empty();
        if !playing {
            if self.tail == TAIL {
                self.sent.store(self.i, Ordering::SeqCst);
                return false;
            }
            self.tail += 1;
        } else {
            let answered = p.answered.load(Ordering::SeqCst);
            let i = self.i;
            let due = |d: &Due| !d.done && i >= d.at && answered >= d.after_said;
            for sw in self.switches.iter_mut().filter(|d| due(d)) {
                sw.done = true;
                let want = langs(&sw.spec["langs"]);
                self.live.lock().unwrap().langs = Some(want.clone());
                if want != self.langs {
                    self.langs = want;
                    let fixed = sw.spec.get("after_said").is_none();
                    self.starts.lock().unwrap().push((i, fixed));
                }
            }
            for r in self.replays.iter_mut().filter(|d| due(d)) {
                r.done = true;
                if !self.replayers.replay(line(&r.spec)) {
                    p.problem(format!("no replayer for {}", r.spec));
                }
            }
        }
        self.i += 1;
        true
    }
}

async fn session(case: &Value) -> Vec<Value> {
    let id = case["id"].as_str().unwrap();
    let progress = Arc::new(Progress::default());
    let tts_log = Arc::new(Mutex::new(BTreeMap::new()));
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let scripts = case["stt"].as_array().unwrap().clone();
    tokio::spawn(stt_server(
        stt_listener,
        scripts.clone(),
        Arc::clone(&progress),
    ));
    let numbers = |k: &str| -> Vec<u64> {
        case[k]
            .as_array()
            .map(|e| e.iter().map(|n| n.as_u64().unwrap()).collect())
            .unwrap_or_default()
    };
    tokio::spawn(tts_server(
        tts_listener,
        numbers("tts_errors"),
        numbers("tts_drops"),
        Arc::clone(&progress),
        Arc::clone(&tts_log),
    ));

    let (src, dst) = (case["src"].as_str().unwrap(), case["dst"].as_str().unwrap());
    let mut options = Options::new(src, dst);
    options.diarize = case["diarize"].as_bool().unwrap_or(false);
    let start = Instant::now();
    let clock = Arc::new(move || 1000.0 + start.elapsed().as_secs_f64());
    let mut first = Live::default();
    apply(&mut first, &case["live"]);
    let live = Arc::new(Mutex::new(first));
    let replayers = Replayers::default();
    let tts = TtsServer {
        url: tts_url,
        ..TtsServer::default()
    };
    let cfg = Speak {
        stt: Server {
            url: stt_url,
            ..Server::default()
        },
        tts: tts.clone(),
        api_key: "test-key".into(),
        options,
        voice: case["voice"].as_str().unwrap().into(),
        flush: Flush::default(),
        live: Arc::clone(&live),
        replayers: replayers.clone(),
        clock: clock.clone(),
        echo: None,
        on_tokens: None,
    };
    let events: Log = Arc::default();
    let pitch = FakePitch {
        speakers: case["pitch"]["speakers"].clone(),
        sentences: case["pitch"]["sentences"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        n: Mutex::default(),
        log: Arc::clone(&events),
    };
    let starts = Arc::new(Mutex::new(vec![(0, true)]));
    let sent = Arc::new(AtomicU64::new(0));
    let source = Source {
        progress: Arc::clone(&progress),
        live: Arc::clone(&live),
        replayers: replayers.clone(),
        switches: dues(&case["switches"]),
        replays: dues(&case["replays"]),
        scripts: scripts.len() as u64,
        langs: (src.into(), dst.into()),
        starts: Arc::clone(&starts),
        sent: Arc::clone(&sent),
        i: 0,
        tail: 0,
    };
    let audio = stream::unfold(source, |mut source| async move {
        if !source.next() {
            return None;
        }
        tokio::time::sleep(EVERY).await;
        Some((Ok(Chunk::Audio(vec![0; CHUNK])), source))
    });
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
            emit.clone(),
        ),
    )
    .await
    .unwrap_or_else(|_| panic!("{id}: speak did not end"));
    if !replayers.is_empty() {
        progress.problem("a replayer is left after speak ended".into());
    }
    for once in case["once"].as_array().into_iter().flatten() {
        apply(&mut live.lock().unwrap(), &once["live"]);
        let current = live.lock().unwrap().clone();
        let cfg = ReplayOnce {
            tts: tts.clone(),
            api_key: "test-key".into(),
            voice: once["voice"].as_str().unwrap().into(),
            clock: clock.clone(),
        };
        tokio::time::timeout(
            TIMEOUT,
            replay_once(cfg, &current, line(once), no_meter(), emit.clone()),
        )
        .await
        .unwrap_or_else(|_| panic!("{id}: replay_once did not end"))
        .expect("replay_once");
    }
    tokio::time::sleep(Duration::from_millis(50)).await;

    let conns = progress.conns.lock().unwrap().clone();
    if conns.len() != scripts.len() {
        progress.problem(format!(
            "{} STT connections, the script has {}",
            conns.len(),
            scripts.len()
        ));
    }
    let problems = progress.problems.lock().unwrap().clone();
    assert!(problems.is_empty(), "{id}: {problems:?}");
    let starts = starts.lock().unwrap().clone();
    let mut ops = Vec::new();
    for (k, c) in conns.iter().enumerate() {
        let end = starts
            .get(k + 1)
            .map_or(sent.load(Ordering::SeqCst), |s| s.0);
        let frames = c.frames.load(Ordering::SeqCst);
        assert_eq!(
            frames,
            end - starts[k].0,
            "{id}: STT connection {} lost or gained audio",
            k + 1
        );
        let recorded = if k + 1 < conns.len() && starts[k].1 && starts[k + 1].1 {
            json!(frames)
        } else {
            json!("checked")
        };
        ops.push(json!(["stt", k + 1, "config", *c.config.lock().unwrap()]));
        ops.push(json!(["stt", k + 1, "got", {"frames": recorded,
                        "finalized": c.finalized.load(Ordering::SeqCst)}]));
    }
    ops.extend(tts_log.lock().unwrap().values().flatten().cloned());
    let events = events.lock().unwrap().clone();
    ops.extend(events.iter().filter(|e| e[0] != "voice").cloned());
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

/// A `speak` against these servers with the defaults, one voice, from English into Vietnamese.
fn plain(stt_url: String, tts_url: String, live: Arc<Mutex<Live>>, replayers: Replayers) -> Speak {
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
        live,
        replayers,
        clock: Arc::new(move || 1000.0 + start.elapsed().as_secs_f64()),
        echo: None,
        on_tokens: None,
    }
}

fn no_pitch(log: Log) -> Box<FakePitch> {
    Box::new(FakePitch {
        speakers: Value::Null,
        sentences: Vec::new(),
        n: Mutex::default(),
        log,
    })
}

#[tokio::test]
async fn a_line_waiting_when_the_stt_connection_fails_is_answered_that_the_voice_stopped() {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let failure =
        json!({"error_code": 401, "error_type": "unauthorized", "error_message": "fictional"});
    // the error comes once the line was asked for (frame 3), while the TTS server has not answered it yet
    tokio::spawn(stt_server(
        stt_listener,
        vec![json!([{"after": 6, "send": [failure]}])],
        Arc::clone(&progress),
    ));
    // the line's stream never ends: the server answers nothing
    let silent = tokio::spawn(async move {
        let (tcp, _) = tts_listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        while next_json(&mut ws).await.is_some() {}
    });
    let replayers = Replayers::default();
    let asker = replayers.clone();
    let audio = stream::unfold(0u64, move |n| {
        let asker = asker.clone();
        async move {
            if n >= 500 {
                return None;
            }
            if n == 3 {
                for count in [1, 2] {
                    let line = Line {
                        text: format!("Line {count}."),
                        lang: "en".into(),
                        token: ReplayToken(count, 7, "en".into()),
                    };
                    assert!(asker.replay(line), "a running speak takes lines");
                }
            }
            tokio::time::sleep(EVERY).await;
            Some((Ok(Chunk::Audio(vec![0; CHUNK])), n + 1))
        }
    });
    let events: Log = Arc::default();
    let out = Arc::clone(&events);
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            plain(stt_url, tts_url, Arc::default(), replayers.clone()),
            audio,
            no_pitch(Arc::default()),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e: Event| out.lock().unwrap().push(op(e))),
        ),
    )
    .await
    .expect("speak ends");
    assert_eq!(
        ended.expect_err("the STT error").to_string(),
        "Soniox STT 401 unauthorized: fictional"
    );
    assert!(replayers.is_empty(), "the stopped speak still takes lines");
    let answers: Vec<Value> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e[1] == "replayed")
        .cloned()
        .collect();
    assert_eq!(
        answers,
        vec![json!(["voice", "replayed", {"token": [2, 7, "en"],
                     "error": "Chiều Nói đã dừng trước khi kịp đọc."}])],
        "the line being read is cut, the one waiting is answered"
    );
    silent.abort();
}

#[tokio::test]
async fn an_old_connection_failing_after_a_switch_ends_speak_with_its_error_before_the_new_one_speaks()
 {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let failure =
        json!({"error_code": 503, "error_type": "unavailable", "error_message": "fictional"});
    let early = json!({"tokens": [
        {"text": "Sớm.", "is_final": true, "translation_status": "original"},
        {"text": "Early.", "is_final": true, "translation_status": "translation"},
        {"text": "<end>", "is_final": true}]});
    tokio::spawn(stt_server(
        stt_listener,
        vec![
            json!([{"finalized": true, "wait_ms": 200, "send": [failure]}]),
            json!([{"after": 1, "send": [early]}]),
        ],
        Arc::clone(&progress),
    ));
    tokio::spawn(tts_server(
        tts_listener,
        Vec::new(),
        Vec::new(),
        Arc::clone(&progress),
        Arc::default(),
    ));
    let live: Arc<Mutex<Live>> = Arc::default();
    let switch = Arc::clone(&live);
    let audio = stream::unfold(0u64, move |n| {
        let switch = Arc::clone(&switch);
        async move {
            if n >= 500 {
                return None;
            }
            if n == 5 {
                switch.lock().unwrap().langs = Some(("en".into(), "ko".into()));
            }
            tokio::time::sleep(EVERY).await;
            Some((Ok(Chunk::Audio(vec![0; CHUNK])), n + 1))
        }
    });
    let events: Log = Arc::default();
    let out = Arc::clone(&events);
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            plain(stt_url, tts_url, live, Replayers::default()),
            audio,
            no_pitch(Arc::default()),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e: Event| out.lock().unwrap().push(op(e))),
        ),
    )
    .await
    .expect("speak ends");
    assert_eq!(
        ended.expect_err("the old connection's error").to_string(),
        "Soniox STT 503 unavailable: fictional"
    );
    let events = events.lock().unwrap().clone();
    assert!(
        !events
            .iter()
            .any(|e| e[1] == "target" || e[2] == "Early." || e[0] == "voice"),
        "the new connection's results came out: {events:?}"
    );
    assert_eq!(progress.conns.lock().unwrap().len(), 2);
}

/// A pitch source that fails when asked a speaker's gender: the voice worker panics on its first sentence.
struct Broken;

impl GenderSource for Broken {
    fn write(&self, _pcm: &[u8]) {}
    fn speech(&self, _speaker: &str, _start_ms: f64, _end_ms: f64) -> Vec<String> {
        Vec::new()
    }
    fn flush(&self) -> Vec<String> {
        Vec::new()
    }
    fn gender(&self, _speaker: Option<&str>) -> Option<Gender> {
        panic!("a fictional pitch failure")
    }
    fn settled(&self, _speaker: Option<&str>) -> bool {
        false
    }
    fn stats(&self, _speaker: &str) -> PitchStats {
        PitchStats {
            hz: None,
            frames: 0,
            gender: None,
        }
    }
    fn sentence(&self, _start_ms: f64, _end_ms: f64) -> SentencePitch {
        SentencePitch {
            gender: None,
            hz: None,
            frames: 0,
        }
    }
    fn audio(&self, _start_ms: f64, _end_ms: f64) -> Vec<u8> {
        Vec::new()
    }
    fn restart(&self) {}
}

fn silence(
    frames: u64,
) -> impl futures_util::Stream<Item = Result<Chunk, mt_engine::soniox::client::AudioError>>
+ Send
+ 'static {
    stream::unfold(0u64, move |n| async move {
        if n >= frames {
            return None;
        }
        tokio::time::sleep(EVERY).await;
        Some((Ok(Chunk::Audio(vec![0; CHUNK])), n + 1))
    })
}

#[tokio::test]
async fn a_voice_that_panics_leaves_no_line_taker_behind() {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let said = json!({"tokens": [
        {"text": "Hello.", "is_final": true, "translation_status": "original"},
        {"text": "Xin chào.", "is_final": true, "translation_status": "translation"},
        {"text": "<end>", "is_final": true}]});
    tokio::spawn(stt_server(
        stt_listener,
        vec![json!([{"after": 1, "send": [said]}])],
        Arc::clone(&progress),
    ));
    tokio::spawn(tts_server(
        tts_listener,
        Vec::new(),
        Vec::new(),
        Arc::clone(&progress),
        Arc::default(),
    ));
    let live = Live {
        voice_per_speaker: true,
        voice_by_gender: true,
        ..Live::default()
    };
    let replayers = Replayers::default();
    let cfg = plain(
        stt_url,
        tts_url,
        Arc::new(Mutex::new(live)),
        replayers.clone(),
    );
    let run = tokio::spawn(async move {
        speak(
            cfg,
            silence(100),
            Box::new(Broken),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(|_| {}),
        )
        .await
    });
    let ended = tokio::time::timeout(TIMEOUT, run)
        .await
        .expect("speak ends");
    assert!(
        ended.is_err_and(|e| e.is_panic()),
        "the voice's panic reaches the caller"
    );
    assert!(replayers.is_empty(), "a dead voice still takes lines");
    let line = Line {
        text: "Hi.".into(),
        lang: "en".into(),
        token: ReplayToken(1, 1, "en".into()),
    };
    assert!(!replayers.replay(line));
}

#[tokio::test]
async fn a_switch_back_to_the_first_languages_asks_with_the_callers_hints_again() {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let fin = json!({"tokens": [{"text": "<fin>", "is_final": true}]});
    let ends = json!([{"finalized": true, "send": [fin]}]);
    tokio::spawn(stt_server(
        stt_listener,
        vec![ends.clone(), ends, json!([{"after": 1, "send": []}])],
        Arc::clone(&progress),
    ));
    tokio::spawn(tts_server(
        tts_listener,
        Vec::new(),
        Vec::new(),
        Arc::clone(&progress),
        Arc::default(),
    ));
    let live: Arc<Mutex<Live>> = Arc::default();
    let mut cfg = plain(stt_url, tts_url, Arc::clone(&live), Replayers::default());
    cfg.options.hints = vec!["en".into(), "vi".into(), "fr".into()];
    let switch = Arc::clone(&live);
    let audio = stream::unfold(0u64, move |n| {
        let switch = Arc::clone(&switch);
        async move {
            if n >= 30 {
                return None;
            }
            let to = match n {
                5 => Some(("en", "ko")),
                10 => Some(("en", "vi")),
                _ => None,
            };
            if let Some((src, dst)) = to {
                switch.lock().unwrap().langs = Some((src.into(), dst.into()));
            }
            tokio::time::sleep(EVERY).await;
            Some((Ok(Chunk::Audio(vec![0; CHUNK])), n + 1))
        }
    });
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            cfg,
            audio,
            no_pitch(Arc::default()),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(|_| {}),
        ),
    )
    .await
    .expect("speak ends");
    assert!(ended.is_ok(), "{ended:?}");
    let hints: Vec<Value> = progress
        .conns
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.config.lock().unwrap()["language_hints"].clone())
        .collect();
    assert_eq!(
        hints,
        vec![
            json!(["en", "vi", "fr"]),
            json!(["en", "ko"]),
            json!(["en", "vi", "fr"])
        ]
    );
}

#[tokio::test]
async fn a_line_waiting_when_the_voice_panics_is_answered_that_the_voice_stopped() {
    let progress = Arc::new(Progress::default());
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let said = json!({"tokens": [
        {"text": "Hello.", "is_final": true, "translation_status": "original"},
        {"text": "Xin chào.", "is_final": true, "translation_status": "translation"},
        {"text": "<end>", "is_final": true}]});
    // the sentence and the second line arrive while the first line is still being read
    tokio::spawn(stt_server(
        stt_listener,
        vec![json!([{"after": 3, "send": [said]}])],
        Arc::clone(&progress),
    ));
    // every stream is answered 400 ms after its text
    tokio::spawn(async move {
        let (tcp, _) = tts_listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        while let Some(cfg) = next_json(&mut ws).await {
            if cfg["keep_alive"] == true || next_json(&mut ws).await.is_none() {
                continue;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
            let sid = cfg["stream_id"].clone();
            for a in [
                json!({"stream_id": sid, "audio": AUDIO_B64}),
                json!({"stream_id": sid, "terminated": true}),
            ] {
                let _ = ws.send(Message::text(a.to_string())).await;
            }
        }
    });
    let live = Live {
        voice_per_speaker: true,
        voice_by_gender: true,
        ..Live::default()
    };
    let replayers = Replayers::default();
    let asker = replayers.clone();
    let audio = stream::unfold(0u64, move |n| {
        let asker = asker.clone();
        async move {
            if n >= 100 {
                return None;
            }
            if n == 1 || n == 8 {
                let line = Line {
                    text: format!("Line {n}."),
                    lang: "en".into(),
                    token: ReplayToken(n, 7, "en".into()),
                };
                assert!(asker.replay(line), "a running speak takes lines");
            }
            tokio::time::sleep(EVERY).await;
            Some((Ok(Chunk::Audio(vec![0; CHUNK])), n + 1))
        }
    });
    let events: Log = Arc::default();
    let out = Arc::clone(&events);
    let cfg = plain(
        stt_url,
        tts_url,
        Arc::new(Mutex::new(live)),
        replayers.clone(),
    );
    let run = tokio::spawn(async move {
        speak(
            cfg,
            audio,
            Box::new(Broken),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e: Event| out.lock().unwrap().push(op(e))),
        )
        .await
    });
    let ended = tokio::time::timeout(TIMEOUT, run)
        .await
        .expect("speak ends");
    assert!(ended.is_err_and(|e| e.is_panic()));
    assert!(replayers.is_empty(), "a dead voice still takes lines");
    let answers: Vec<Value> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e[1] == "replayed")
        .cloned()
        .collect();
    assert_eq!(
        answers,
        vec![
            json!(["voice", "replayed", {"token": [1, 7, "en"], "text": "Line 1.", "lang": "en"}]),
            json!(["voice", "replayed", {"token": [8, 7, "en"],
                   "error": "Chiều Nói đã dừng trước khi kịp đọc."}]),
        ]
    );
}
