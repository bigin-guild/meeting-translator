//! Review of `Session.replay`: every line asked for is answered by exactly one `replayed`, also after its
//! run's `stopped` (as Python), whatever ends its reader: read alone or by the running worker, while it waits
//! or while it is read, on `stop` or on `shutdown`. Fake Soniox servers on 127.0.0.1, whose TTS waits before it
//! answers a stream (1.5 s unless a test says otherwise), and the platform fakes; no real device.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::{Direction, Event, ReplayToken, Replayed};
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

// ---- fake Soniox servers

/// What the fake TTS server was asked: (connection, language, text) per stream, and the audio it answers with.
struct Tts {
    connections: AtomicUsize,
    said: Mutex<Vec<(usize, String, String)>>,
    pcm: String,
    delay: Duration,
}

impl Tts {
    fn said(&self) -> Vec<(usize, String, String)> {
        self.said.lock().unwrap().clone()
    }

    fn asked(&self, text: &str) -> bool {
        self.said().iter().any(|(_, _, t)| t == text)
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
        tokio::time::sleep(log.delay).await;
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

/// Each TTS stream answers after `delay` with `seconds` of 24 kHz audio at `value`.
fn servers(seconds: f64, value: i16, delay: Duration) -> (Server, TtsServer, Arc<Tts>) {
    let samples = (24000.0 * seconds) as usize;
    let bytes: Vec<u8> = (0..samples).flat_map(|_| value.to_le_bytes()).collect();
    let log = Arc::new(Tts {
        connections: AtomicUsize::new(0),
        said: Mutex::default(),
        pcm: base64::engine::general_purpose::STANDARD.encode(bytes),
        delay,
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
    gate: Arc<Gate>,
}

fn rig(tts_seconds: f64, value: i16) -> Rig {
    rig_slow(tts_seconds, value, Duration::from_millis(1500))
}

fn rig_slow(tts_seconds: f64, value: i16, delay: Duration) -> Rig {
    let (stt, tts_server, tts) = servers(tts_seconds, value, delay);
    let audio = FakeAudio::new(Devices {
        mic: vec![MIC.into(), CABLE.into()],
        loopback: vec![],
        out: vec![SPEAKERS.into()],
    });
    let gate = Arc::new(Gate::default());
    let volume: Arc<Mutex<dyn AppVolume>> =
        Arc::new(Mutex::new(FakeVolume::new(std::process::id())));
    let platform = Platform::new(
        Arc::new(Paced(audio, gate.clone())),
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

const SPEAK_STOPPED: &str = "Chiều Nói đã dừng trước khi kịp đọc.";

fn stopped_before_read(n: u64) -> Replayed {
    Replayed::Failed {
        token: token(n, "en"),
        error: SPEAK_STOPPED.into(),
    }
}

fn token_of(r: &Replayed) -> u64 {
    match r {
        Replayed::Read { token, .. } | Replayed::Failed { token, .. } => token.0,
    }
}

/// The answers so far, by token.
fn by_token(mut answers: Vec<Replayed>) -> Vec<Replayed> {
    answers.sort_by_key(token_of);
    answers
}

/// Captions from the cable while the relay's output does not open (its gate): a line asked for meanwhile is read
/// alone, on a connection of its own.
fn reading_alone(r: &Rig) {
    let mut plan = Plan::new("vi", "en", "cable", Some(CABLE), "speakers");
    plan.voice_name = "Maya".into();
    r.session.start(Direction::Speak, plan);
    r.until("the relay opening", |r| {
        r.gate.entered.load(Ordering::SeqCst)
    });
}

/// The mic translated and read by the run's `speak`: a line asked for goes to its worker, after the sentence being
/// read ("Hello everyone.", which the worker is reading when this returns).
fn translating(r: &Rig) {
    let mut plan = Plan::new("vi", "en", "mic", None, "speakers");
    plan.voice_name = "Maya".into();
    r.session.start(Direction::Speak, plan);
    r.until("the worker reading a sentence", |r| {
        r.tts.asked("Hello everyone.")
    });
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

/// A line read on a connection of its own when the run stops meanwhile: it is still read, and answered after `stopped`.
#[test]
fn a_line_read_alone_is_answered_after_its_run_stopped() {
    let r = rig(0.05, 0);
    let mut plan = Plan::new("vi", "en", "cable", Some(CABLE), "speakers");
    plan.voice_name = "Maya".into();
    r.session.start(Direction::Speak, plan);
    r.until("the relay opening", |r| {
        r.gate.entered.load(Ordering::SeqCst)
    });
    r.session
        .replay(Direction::Speak, "Hi there.", "en", token(5, "en"));
    r.until("the line asked", |r| !r.tts.said().is_empty());
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.gate.release();
    r.until("the answer", |r| !r.replayed().is_empty());
    assert_eq!(r.replayed(), [read(5, "Hi there.", "en")]);
    r.session.shutdown();
}

/// A line read on the run's kept connection when the run stops meanwhile: answered (the connection was closed under
/// it), after `stopped` or before.
#[test]
fn a_line_on_the_warm_connection_is_answered_when_its_run_stops() {
    let r = rig(0.05, 0);
    r.session.start(Direction::Speak, between_presses());
    r.until("the warm connection", |r| {
        r.started() && r.tts.connections.load(Ordering::SeqCst) == 1
    });
    r.session
        .replay(Direction::Speak, "Hello.", "en", token(1, "en"));
    r.until("the line asked", |r| !r.tts.said().is_empty());
    assert_eq!(r.speaking(), ["Hello."]);
    r.session.stop(Direction::Speak);
    r.until("the answer", |r| !r.replayed().is_empty());
    assert_eq!(
        r.replayed(),
        [Replayed::Failed {
            token: token(1, "en"),
            error: "Mất kết nối giọng đọc, câu chưa được đọc vào cuộc họp.".into(),
        }]
    );
    r.until("stopped", Rig::stopped);
    r.session.shutdown();
}

// ---- each way a line goes × each moment its reader ends

/// Through the worker, the run stopped while the worker reads the line: answered after `stopped`.
#[test]
fn a_line_the_worker_reads_is_answered_when_its_run_stops() {
    let r = rig(0.05, 0);
    translating(&r);
    r.session
        .replay(Direction::Speak, "Line.", "en", token(1, "en"));
    r.until("the line read", |r| r.tts.asked("Line."));
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.until("the answer", |r| !r.replayed().is_empty());
    assert_eq!(r.replayed(), [stopped_before_read(1)]);
    r.session.shutdown();
    assert_eq!(r.replayed(), [stopped_before_read(1)]);
}

/// Through the worker, the run stopped while the line waits behind the sentence being read: answered.
#[test]
fn a_line_waiting_for_the_worker_is_answered_when_its_run_stops() {
    let r = rig(0.05, 0);
    translating(&r);
    r.session
        .replay(Direction::Speak, "Line.", "en", token(1, "en"));
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.until("the answer", |r| !r.replayed().is_empty());
    r.session.shutdown();
    assert_eq!(r.replayed(), [stopped_before_read(1)]);
}

/// Through the worker, the session shut down while the worker reads the line: answered.
#[test]
fn a_line_the_worker_reads_is_answered_when_the_session_shuts_down() {
    let r = rig(0.05, 0);
    translating(&r);
    r.session
        .replay(Direction::Speak, "Line.", "en", token(1, "en"));
    r.until("the line read", |r| r.tts.asked("Line."));
    r.session.shutdown();
    assert_eq!(r.replayed(), [stopped_before_read(1)]);
}

/// Through the worker, the session shut down while the line waits behind the sentence being read: answered.
#[test]
fn a_line_waiting_for_the_worker_is_answered_when_the_session_shuts_down() {
    let r = rig(0.05, 0);
    translating(&r);
    r.session
        .replay(Direction::Speak, "Line.", "en", token(1, "en"));
    r.session.shutdown();
    assert_eq!(r.replayed(), [stopped_before_read(1)]);
}

/// Read alone, the run stopped while a second line waits for the first: both are read and answered after `stopped`.
#[test]
fn a_line_waiting_to_be_read_alone_is_answered_after_its_run_stopped() {
    let r = rig(0.05, 0);
    reading_alone(&r);
    r.session
        .replay(Direction::Speak, "First.", "en", token(1, "en"));
    r.until("the first line read", |r| r.tts.asked("First."));
    r.session
        .replay(Direction::Speak, "Second.", "en", token(2, "en"));
    r.session.stop(Direction::Speak);
    r.until("stopped", Rig::stopped);
    r.gate.release();
    r.until("both answers", |r| r.replayed().len() == 2);
    assert_eq!(
        by_token(r.replayed()),
        [read(1, "First.", "en"), read(2, "Second.", "en")]
    );
    r.session.shutdown();
}

/// Read alone, the session shut down while the line is read (the TTS answers only after the session is gone):
/// answered.
#[test]
fn a_line_read_alone_is_answered_when_the_session_shuts_down() {
    let r = rig_slow(0.05, 0, Duration::from_secs(15));
    reading_alone(&r);
    r.session
        .replay(Direction::Speak, "Line.", "en", token(1, "en"));
    r.until("the line read", |r| r.tts.asked("Line."));
    r.session.shutdown();
    r.gate.release();
    assert_eq!(r.replayed(), [stopped_before_read(1)]);
}

/// Read alone, the session shut down while a second line waits for the first: both answered.
#[test]
fn a_line_waiting_to_be_read_alone_is_answered_when_the_session_shuts_down() {
    let r = rig_slow(0.05, 0, Duration::from_secs(15));
    reading_alone(&r);
    r.session
        .replay(Direction::Speak, "First.", "en", token(1, "en"));
    r.until("the first line read", |r| r.tts.asked("First."));
    r.session
        .replay(Direction::Speak, "Second.", "en", token(2, "en"));
    r.session.shutdown();
    r.gate.release();
    assert_eq!(
        by_token(r.replayed()),
        [stopped_before_read(1), stopped_before_read(2)]
    );
}
