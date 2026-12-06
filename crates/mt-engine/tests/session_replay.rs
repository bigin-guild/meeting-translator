//! `Session.replay` and the settings changed while running (`set_catch_up`, `set_voice_gain`) of `mt/session.py`:
//! tests/app_test.py's `test_session_replay_needs_speak_running`, `test_session_replay_warm_connection` and
//! `test_speak_replay_line` at the session's level. Fake Soniox servers on 127.0.0.1 and the platform fakes; no real
//! device.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::{Direction, Event, Played, ReplayToken, Replayed};
use mt_engine::session::{Clock, Held, OnEvent, Plan, Platform, Session};
use mt_engine::soniox::client::Server;
use mt_engine::soniox::tts::TtsServer;
use mt_platform::fake::{FakeAudio, FakeVolume};
use mt_platform::{
    AppVolume, AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);
const SPEAKERS: &str = "Speakers (Fictional Audio)";
const MIC: &str = "Microphone (Fictional Audio)";
const CABLE: &str = "CABLE Output (VB-Audio Virtual Cable)";
const NOT_RUNNING: &str =
    "Chiều Nói không chạy, hoặc chưa chọn nơi phát giọng dịch (tab Thiết bị).";

// ---- fake Soniox servers

/// What the fake TTS server was asked: (connection, language, text) per stream, and the audio it answers with.
struct Tts {
    connections: AtomicUsize,
    said: Mutex<Vec<(usize, String, String)>>,
    pcm: String,
}

impl Tts {
    fn said(&self) -> Vec<(usize, String, String)> {
        self.said.lock().unwrap().clone()
    }
}

/// One translated sentence once some audio came, then `finished` when the client ends.
async fn stt(tcp: tokio::net::TcpStream) {
    let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let (mut sink, mut source) = ws.split();
    let _config = source.next().await;
    let (mut n, mut sent) = (0usize, false);
    while let Some(Ok(msg)) = source.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(b) => {
                n += b.len();
                if n > 16000 && !sent {
                    sent = true;
                    let m = json!({"tokens": [
                        {"text": "Xin chào.", "is_final": true, "translation_status": "original"},
                        {"text": "Hello everyone.", "is_final": true, "translation_status": "translation"},
                        {"text": "<end>", "is_final": true}]});
                    let _ = sink.send(Message::text(m.to_string())).await;
                }
            }
            _ => {}
        }
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = sink.send(Message::text(finished)).await;
    while let Some(Ok(_)) = source.next().await {}
}

async fn tts(tcp: tokio::net::TcpStream, log: Arc<Tts>) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let me = log.connections.fetch_add(1, Ordering::SeqCst);
    loop {
        let Some(cfg) = next_json(&mut ws).await else {
            return;
        };
        if cfg["keep_alive"] == true {
            continue;
        }
        let Some(txt) = next_json(&mut ws).await else {
            return;
        };
        log.said.lock().unwrap().push((
            me,
            cfg["language"].as_str().unwrap_or("").into(),
            txt["text"].as_str().unwrap_or("").into(),
        ));
        let sid = cfg["stream_id"].clone();
        for a in [
            json!({"stream_id": sid, "audio": log.pcm, "audio_end": false}),
            json!({"stream_id": sid, "audio": "", "audio_end": true}),
            json!({"stream_id": sid, "terminated": true}),
        ] {
            if ws.send(Message::text(a.to_string())).await.is_err() {
                return;
            }
        }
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

/// Each TTS stream answers with `seconds` of 24 kHz audio at `value`.
fn servers(seconds: f64, value: i16) -> (Server, TtsServer, Arc<Tts>) {
    let samples = (24000.0 * seconds) as usize;
    let bytes: Vec<u8> = (0..samples).flat_map(|_| value.to_le_bytes()).collect();
    let log = Arc::new(Tts {
        connections: AtomicUsize::new(0),
        said: Mutex::default(),
        pcm: base64::engine::general_purpose::STANDARD.encode(bytes),
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let tts_log = log.clone();
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let s = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let t = TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send((
                format!("ws://{}", s.local_addr().unwrap()),
                format!("ws://{}", t.local_addr().unwrap()),
            ))
            .unwrap();
            tokio::spawn(async move {
                while let Ok((tcp, _)) = t.accept().await {
                    tokio::spawn(tts(tcp, tts_log.clone()));
                }
            });
            while let Ok((tcp, _)) = s.accept().await {
                tokio::spawn(stt(tcp));
            }
        });
    });
    let (stt, tts) = rx.recv().unwrap();
    (
        Server {
            url: stt,
            ..Server::default()
        },
        TtsServer {
            url: tts,
            ..TtsServer::default()
        },
        log,
    )
}

// ---- the platform

/// Opening a live output (the relay's) waits until `open` is called.
#[derive(Default)]
struct Gate {
    entered: AtomicBool,
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

/// `FakeAudio` whose captures never run dry (100 ms of silence a read, taking 100 ms) and whose live outputs wait for
/// their gate.
#[derive(Clone)]
struct Paced(FakeAudio, Arc<Gate>);

struct PacedCapture;

impl Capture for PacedCapture {
    fn read(&mut self) -> mt_platform::Result<Vec<u8>> {
        thread::sleep(Duration::from_millis(100));
        Ok(vec![0; 3200])
    }
}

impl AudioCapture for Paced {
    fn supports(&self, kind: CaptureKind) -> bool {
        self.0.supports(kind)
    }
    fn devices(&self) -> mt_platform::Result<Devices> {
        self.0.devices()
    }
    fn device_name(&self, kind: DeviceKind, spec: Option<&str>) -> mt_platform::Result<String> {
        self.0.device_name(kind, spec)
    }
    fn running_apps(&self) -> mt_platform::Result<Vec<String>> {
        self.0.running_apps()
    }
    fn capture(&self, source: &CaptureSource, rate: u32) -> mt_platform::Result<Box<dyn Capture>> {
        self.0.capture(source, rate)?;
        Ok(Box::new(PacedCapture))
    }
    fn input(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn InputStream>> {
        self.0.input(spec)
    }
}

impl AudioOutput for Paced {
    fn output(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn OutputStream>> {
        self.0.output(spec)
    }
    fn live_output(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn OutputStream>> {
        self.1.entered.store(true, Ordering::SeqCst);
        let mut open = self.1.open.lock().unwrap();
        while !*open {
            open = self.1.opened.wait(open).unwrap();
        }
        drop(open);
        self.0.live_output(spec)
    }
    fn default_output(&self) -> mt_platform::Result<String> {
        self.0.default_output()
    }
}

type Events = Arc<Mutex<Vec<(Direction, Event)>>>;

struct Rig {
    session: Session,
    events: Events,
    tts: Arc<Tts>,
    audio: FakeAudio,
    gate: Arc<Gate>,
}

fn rig(tts_seconds: f64, value: i16) -> Rig {
    let (stt, tts_server, tts) = servers(tts_seconds, value);
    let audio = FakeAudio::new(Devices {
        mic: vec![MIC.into(), CABLE.into()],
        loopback: vec![],
        out: vec![SPEAKERS.into()],
    });
    let gate = Arc::new(Gate::default());
    let volume: Arc<Mutex<dyn AppVolume>> =
        Arc::new(Mutex::new(FakeVolume::new(std::process::id())));
    let platform = Platform::new(
        Arc::new(Paced(audio.clone(), gate.clone())),
        volume,
        Arc::new(|| None),
    );
    let start = Instant::now();
    let clock: Clock = Arc::new(move || 1000.0 + start.elapsed().as_secs_f64());
    let events: Events = Arc::default();
    let sink = events.clone();
    let on_event: OnEvent = Arc::new(move |d, e| {
        sink.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((d, e))
    });
    let session = Session::new("test-key", stt, tts_server, platform, clock, on_event).unwrap();
    Rig {
        session,
        events,
        tts,
        audio,
        gate,
    }
}

impl Rig {
    fn events(&self, dir: Direction) -> Vec<Event> {
        let all = self.events.lock().unwrap();
        all.iter()
            .filter(|(d, _)| *d == dir)
            .map(|(_, e)| e.clone())
            .collect()
    }

    fn replayed(&self) -> Vec<Replayed> {
        self.events(Direction::Speak)
            .into_iter()
            .filter_map(|e| match e {
                Event::Replayed(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    fn played(&self) -> Vec<Played> {
        self.events(Direction::Speak)
            .into_iter()
            .filter_map(|e| match e {
                Event::Played(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn speaking(&self) -> Vec<String> {
        self.events(Direction::Speak)
            .into_iter()
            .filter_map(|e| match e {
                Event::Speaking(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    fn until(&self, what: &str, mut cond: impl FnMut(&Rig) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !cond(self) {
            let seen = self.events.lock().unwrap().clone();
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {seen:?}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn started(&self) -> bool {
        self.events(Direction::Speak)
            .iter()
            .any(|e| matches!(e, Event::Started(_)))
    }

    fn stopped(&self) -> bool {
        self.events(Direction::Speak)
            .iter()
            .any(|e| matches!(e, Event::Stopped))
    }
}

fn token(n: u64, lang: &str) -> ReplayToken {
    ReplayToken(n, 40 + n, lang.into())
}

fn read(n: u64, text: &str, lang: &str) -> Replayed {
    Replayed::Read {
        token: token(n, lang),
        text: text.into(),
        lang: lang.into(),
    }
}

/// Hold-to-translate with the key never held: lines are read between presses.
fn between_presses() -> Plan {
    let mut plan = Plan::new("vi", "ko", "mic", None, "speakers");
    plan.voice_name = "Maya".into();
    let never: Held = Arc::new(|| false);
    plan.ptt = Some(never);
    plan
}

// ---- tests

/// `test_session_replay_needs_speak_running`: refused at once, with the reason, while nothing runs and after a run
/// ended; a run without a voice device refuses too.
#[test]
fn replay_needs_speak_running() {
    let r = rig(0.01, 0);
    r.session
        .replay(Direction::Speak, "Hello.", "en", token(3, "en"));
    r.until("the refusal", |r| !r.replayed().is_empty());
    assert_eq!(
        r.replayed(),
        [Replayed::Failed {
            token: token(3, "en"),
            error: NOT_RUNNING.into(),
        }]
    );
    assert_eq!(r.events(Direction::Speak).len(), 1, "nothing else said");

    // captions only: no voice device
    r.session
        .start(Direction::Speak, Plan::new("vi", "en", "mic", None, "none"));
    r.until("started", Rig::started);
    r.session
        .replay(Direction::Speak, "Hello.", "en", token(4, "en"));
    r.until("the second refusal", |r| r.replayed().len() == 2);
    assert_eq!(
        r.replayed()[1],
        Replayed::Failed {
            token: token(4, "en"),
            error: NOT_RUNNING.into(),
        }
    );
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);

    r.session.start(Direction::Speak, between_presses());
    // the captions-only run had a connection for its voice too
    r.until("the run with a voice", |r| {
        r.tts.connections.load(Ordering::SeqCst) == 2
            && r.events(Direction::Speak)
                .iter()
                .filter(|e| matches!(e, Event::Started(_)))
                .count()
                == 2
    });
    r.session.stop(Direction::Speak);
    r.until("stopped twice", |r| {
        r.events(Direction::Speak)
            .iter()
            .filter(|e| matches!(e, Event::Stopped))
            .count()
            == 2
    });
    r.session
        .replay(Direction::Speak, "Hello.", "en", token(5, "en"));
    r.until("the third refusal", |r| r.replayed().len() == 3);
    assert_eq!(
        r.replayed()[2],
        Replayed::Failed {
            token: token(5, "en"),
            error: NOT_RUNNING.into(),
        }
    );
    assert!(
        !r.tts.said().iter().any(|(_, _, text)| text == "Hello."),
        "no line was read: {:?}",
        r.tts.said()
    );
    r.session.shutdown();
}

/// `test_session_replay_warm_connection`: between presses, lines go over the one connection the run keeps open, each
/// in its own language, one after the other when asked for at once; `speaking` and `played` name each.
#[test]
fn replay_between_presses_on_the_warm_connection() {
    let r = rig(0.05, 0);
    r.session.start(Direction::Speak, between_presses());
    r.until("the warm connection", |r| {
        r.started() && r.tts.connections.load(Ordering::SeqCst) == 1
    });
    r.session
        .replay(Direction::Speak, "Hello.", "en", token(1, "en"));
    r.session
        .replay(Direction::Speak, "안녕하세요.", "ko", token(2, "ko"));
    r.until("both lines played", |r| r.played().len() == 2);
    assert_eq!(
        r.tts.said(),
        [
            (0, "en".to_string(), "Hello.".to_string()),
            (0, "ko".to_string(), "안녕하세요.".to_string()),
        ]
    );
    assert_eq!(
        r.tts.connections.load(Ordering::SeqCst),
        1,
        "one connection for both"
    );
    assert_eq!(
        r.replayed(),
        [read(1, "Hello.", "en"), read(2, "안녕하세요.", "ko")]
    );
    assert_eq!(r.speaking(), ["Hello.", "안녕하세요."]);
    let texts: Vec<String> = r.played().into_iter().map(|p| p.text).collect();
    assert_eq!(texts, ["Hello.", "안녕하세요."]);
    assert!(
        !r.events(Direction::Speak)
            .iter()
            .any(|e| matches!(e, Event::Error(_))),
        "{:?}",
        r.events(Direction::Speak)
    );
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.session.shutdown();
}

/// `test_speak_replay_line` at the session's level: while the Speak direction translates, a line is read by its
/// voice after the sentence being read, in the line's language, on the run's own connection.
#[test]
fn replay_while_speak_runs() {
    let r = rig(0.3, 0);
    let mut plan = Plan::new("vi", "en", "mic", None, "speakers");
    plan.voice_name = "Maya".into();
    r.session.start(Direction::Speak, plan);
    r.until("the sentence", |r| {
        r.speaking().contains(&"Hello everyone.".to_string())
    });
    r.session
        .replay(Direction::Speak, "안녕하세요.", "ko", token(7, "ko"));
    r.until("the line", |r| !r.replayed().is_empty());
    assert_eq!(r.replayed(), [read(7, "안녕하세요.", "ko")]);
    assert_eq!(
        r.tts.said(),
        [
            (0, "en".to_string(), "Hello everyone.".to_string()),
            (0, "ko".to_string(), "안녕하세요.".to_string()),
        ],
        "after the sentence, on the run's connection"
    );
    r.until("both played", |r| r.played().len() == 2);
    let texts: Vec<String> = r.played().into_iter().map(|p| p.text).collect();
    assert_eq!(texts, ["Hello everyone.", "안녕하세요."]);
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.session.shutdown();
}

/// `_replay_alone` with no connection kept open: the run has its voice but nothing takes lines yet (it is still
/// opening the cable's relay), so the line is read on a connection of its own, closed after.
#[test]
fn replay_before_the_run_takes_lines() {
    let r = rig(0.05, 0);
    let mut plan = Plan::new("vi", "en", "cable", Some(CABLE), "speakers");
    plan.voice_name = "Maya".into();
    r.session.start(Direction::Speak, plan);
    r.until("the relay opening", |r| {
        r.gate.entered.load(Ordering::SeqCst)
    });
    r.session
        .replay(Direction::Speak, "Hi there.", "en", token(5, "en"));
    r.until("the line", |r| !r.replayed().is_empty());
    assert_eq!(r.replayed(), [read(5, "Hi there.", "en")]);
    assert_eq!(
        r.tts.said(),
        [(0, "en".to_string(), "Hi there.".to_string())]
    );
    assert_eq!(r.speaking(), ["Hi there."]);
    r.gate.release();
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.session.shutdown();
}

/// `set_catch_up` and `set_voice_gain` reach the voice of a running direction: the next sentence that waited is
/// played faster, and every write is turned down.
#[test]
fn catch_up_and_voice_gain_while_running() {
    let r = rig(1.0, 1000);
    r.session.start(Direction::Speak, between_presses());
    r.until("the warm connection", |r| {
        r.started() && r.tts.connections.load(Ordering::SeqCst) == 1
    });
    r.session.set_catch_up(1.3);
    r.session.set_voice_gain(Direction::Speak, 0.5);
    r.session.set_voice_gain(Direction::Listen, 0.0); // not running: nothing to change
    r.session
        .replay(Direction::Speak, "One.", "en", token(1, "en"));
    r.session
        .replay(Direction::Speak, "Two.", "en", token(2, "en"));
    r.until("both played", |r| r.played().len() == 2);
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    let played = r.played();
    assert_eq!(played[1].text, "Two.");
    assert_eq!(
        played[1].tempo, 1.3,
        "the sentence that waited, at the new catch-up speed: {played:?}"
    );
    let out = r.audio.played(SPEAKERS);
    // the median of what sounded: resampling and stretching ring at the edges of each sentence
    let mut heard: Vec<u16> = out
        .iter()
        .map(|s| s.unsigned_abs())
        .filter(|&s| s > 0)
        .collect();
    heard.sort_unstable();
    let median = heard.get(heard.len() / 2).copied().unwrap_or(0);
    assert!(
        (480..=520).contains(&median),
        "half of 1000 at the new gain: {median}"
    );
    r.session.shutdown();
}
