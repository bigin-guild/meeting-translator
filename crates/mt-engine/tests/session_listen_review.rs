//! Review cases of the Listen run: shutting down from an event, the capture closed before `stopped`, a panic still
//! ending the run, nothing after `stopped`, and no output for `voice_out` "none" on a real capture. Fake devices and a
//! fake server on 127.0.0.1 that accepts and never answers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::{Direction, Event};
use mt_engine::session::{OnEvent, Plan, Platform, Session};
use mt_engine::soniox::client::Server;
use mt_engine::soniox::tts::TtsServer;
use mt_platform::fake::{FakeAudio, FakeVolume};
use mt_platform::{
    AppVolume, AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream,
};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

const SPEAKERS: &str = "Speakers (Fictional Audio)";
const MIC: &str = "Microphone (Fictional Audio)";
const CABLE_OUT: &str = "CABLE Output (VB-Audio Virtual Cable)";

/// A websocket server on 127.0.0.1 running `serve` for each connection.
fn server<F: Future<Output = ()> + Send + 'static>(
    serve: impl Fn(WebSocketStream<TcpStream>) -> F + Send + 'static,
) -> String {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(format!("ws://{}", l.local_addr().unwrap()))
                .unwrap();
            while let Ok((tcp, _)) = l.accept().await {
                if let Ok(ws) = tokio_tungstenite::accept_async(tcp).await {
                    tokio::spawn(serve(ws));
                }
            }
        });
    });
    rx.recv().unwrap()
}

/// STT that hears one sentence after the first half second of audio, as mock_test.soniox_stt.
fn stt_server() -> String {
    server(|mut ws| async move {
        let mut n = 0;
        while let Some(Ok(msg)) = ws.next().await {
            if let Message::Binary(b) = msg {
                n += b.len();
                if n > 16000 && n - b.len() <= 16000 {
                    let tok = |t: &str, s: &str| json!({"text": t, "is_final": true, "translation_status": s});
                    let m = json!({"tokens": [tok("Xin chào.", "original"), tok("Hello.", "translation"),
                        {"text": "<end>", "is_final": true}]});
                    let _ = ws.send(Message::text(m.to_string())).await;
                }
            }
        }
    })
}

/// TTS that answers every stream with 200 ms of 24 kHz audio, as mock_test.soniox_tts.
fn tts_server() -> String {
    server(|mut ws| async move {
        let pcm = base64::engine::general_purpose::STANDARD.encode([1u8, 0].repeat(4800));
        let mut texts = 0;
        let mut sid = Value::Null;
        while let Some(Ok(msg)) = ws.next().await {
            let Message::Text(t) = msg else { continue };
            let Ok(v) = serde_json::from_str::<Value>(&t) else {
                continue;
            };
            if v["keep_alive"] == true {
                continue;
            }
            texts += 1;
            if texts % 2 == 1 {
                sid = v["stream_id"].clone();
                continue;
            }
            for a in [
                json!({"stream_id": sid, "audio": pcm, "audio_end": false}),
                json!({"stream_id": sid, "audio": "", "audio_end": true}),
                json!({"stream_id": sid, "terminated": true}),
            ] {
                let _ = ws.send(Message::text(a.to_string())).await;
            }
        }
    })
}

/// A websocket server for STT and TTS that takes everything and says nothing.
fn silent_server() -> String {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(format!("ws://{}", l.local_addr().unwrap()))
                .unwrap();
            while let Ok((tcp, _)) = l.accept().await {
                tokio::spawn(async move {
                    if let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await {
                        while let Some(Ok(_)) = ws.next().await {}
                    }
                });
            }
        });
    });
    rx.recv().unwrap()
}

/// `FakeAudio` whose captures block `read_ms` per read and say when they are closed (dropped).
#[derive(Clone)]
struct Slow {
    fake: FakeAudio,
    read_ms: u64,
    closed: Arc<AtomicBool>,
}

struct SlowCapture {
    read_ms: u64,
    closed: Arc<AtomicBool>,
}

impl Capture for SlowCapture {
    fn read(&mut self) -> mt_platform::Result<Vec<u8>> {
        thread::sleep(Duration::from_millis(self.read_ms));
        Ok(vec![0; 3200])
    }
}

impl Drop for SlowCapture {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

impl AudioCapture for Slow {
    fn supports(&self, kind: CaptureKind) -> bool {
        self.fake.supports(kind)
    }
    fn devices(&self) -> mt_platform::Result<Devices> {
        self.fake.devices()
    }
    fn device_name(&self, kind: DeviceKind, spec: Option<&str>) -> mt_platform::Result<String> {
        self.fake.device_name(kind, spec)
    }
    fn running_apps(&self) -> mt_platform::Result<Vec<String>> {
        self.fake.running_apps()
    }
    fn capture(&self, source: &CaptureSource, rate: u32) -> mt_platform::Result<Box<dyn Capture>> {
        self.fake.capture(source, rate)?;
        Ok(Box::new(SlowCapture {
            read_ms: self.read_ms,
            closed: self.closed.clone(),
        }))
    }
    fn input(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn InputStream>> {
        self.fake.input(spec)
    }
}

impl AudioOutput for Slow {
    fn output(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn OutputStream>> {
        self.fake.output(spec)
    }
    fn default_output(&self) -> mt_platform::Result<String> {
        self.fake.default_output()
    }
}

struct Rig {
    audio: Slow,
    events: Arc<Mutex<Vec<Event>>>,
    session: Arc<Session>,
}

/// `react` sees every event with the session, on the thread that sent it.
fn rig(read_ms: u64, react: impl Fn(&Event, &Session) + Send + Sync + 'static) -> Rig {
    let url = silent_server();
    rig_on(read_ms, url.clone(), url, react)
}

fn rig_on(
    read_ms: u64,
    stt: String,
    tts: String,
    react: impl Fn(&Event, &Session) + Send + Sync + 'static,
) -> Rig {
    let fake = FakeAudio::new(Devices {
        mic: vec![MIC.into(), CABLE_OUT.into()],
        loopback: vec![],
        out: vec![SPEAKERS.into()],
    });
    let audio = Slow {
        fake,
        read_ms,
        closed: Arc::default(),
    };
    let volume: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(FakeVolume::new(1)));
    let platform = Platform::new(Arc::new(audio.clone()), volume, Arc::new(|| None));
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    // weak: the session owns this callback, and a session never dropped keeps its threads running at exit
    let cell: Arc<OnceLock<Weak<Session>>> = Arc::default();
    let on_event: OnEvent = {
        let (events, cell) = (events.clone(), cell.clone());
        Arc::new(move |_, e| {
            events.lock().unwrap().push(e.clone());
            if let Some(s) = cell.get().and_then(Weak::upgrade) {
                react(&e, &s);
            }
        })
    };
    let start = Instant::now();
    let session = Arc::new(
        Session::new(
            "test-key",
            Server {
                url: stt,
                ..Server::default()
            },
            TtsServer {
                url: tts,
                ..TtsServer::default()
            },
            platform,
            Arc::new(move || 1000.0 + start.elapsed().as_secs_f64()),
            on_event,
        )
        .unwrap(),
    );
    let _ = cell.set(Arc::downgrade(&session));
    Rig {
        audio,
        events,
        session,
    }
}

fn wait_for(what: &str, events: &Mutex<Vec<Event>>, pred: impl Fn(&[Event]) -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !pred(&events.lock().unwrap()) {
        assert!(Instant::now() < until, "{what} never came");
        thread::sleep(Duration::from_millis(5));
    }
}

fn has(kind: &'static str) -> impl Fn(&[Event]) -> bool {
    move |e| e.iter().any(|e| e.kind() == kind)
}

#[test]
fn shutdown_from_an_event_returns() {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let r = rig(20, move |e, s| {
        if *e == Event::Stopped {
            s.shutdown();
            let _ = tx.lock().unwrap().send(());
        }
    });
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", None, "none"),
    );
    wait_for("started", &r.events, has("started"));
    r.session.stop(Direction::Listen);
    assert!(
        rx.recv_timeout(Duration::from_secs(3)).is_ok(),
        "shutdown called from on_event never returned"
    );
}

#[test]
fn the_capture_is_closed_before_stopped() {
    // a read takes 400 ms: stopped must wait for it, not go out while the device is open
    let r = rig(400, |_, _| {});
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", None, "none"),
    );
    wait_for("the capture opened", &r.events, |_| {
        !r.audio.fake.opened().is_empty()
    });
    thread::sleep(Duration::from_millis(50));
    r.session.stop(Direction::Listen);
    let until = Instant::now() + Duration::from_secs(10);
    while !r.events.lock().unwrap().contains(&Event::Stopped) {
        assert!(Instant::now() < until, "stopped never came");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        r.audio.closed.load(Ordering::SeqCst),
        "the capture is still open after stopped"
    );
}

#[test]
fn a_panic_still_ends_the_run() {
    let r = rig(20, |_, _| {});
    let mut plan = Plan::new("vi", "en", "mic", None, SPEAKERS);
    plan.capture_gain = Some(Arc::new(|| panic!("fictional gain failure")));
    r.session.start(Direction::Listen, plan);
    wait_for("stopped", &r.events, has("stopped"));
    let evs = r.events.lock().unwrap().clone();
    assert!(
        evs.iter()
            .any(|e| matches!(e, Event::Error(m) if m.contains("fictional gain failure"))),
        "{evs:?}"
    );
    assert_eq!(evs.last(), Some(&Event::Stopped));
}

#[test]
fn nothing_comes_after_stopped() {
    let r = rig(20, |_, _| {});
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", None, SPEAKERS),
    );
    wait_for("started", &r.events, has("started"));
    r.session.stop(Direction::Listen);
    wait_for("stopped", &r.events, has("stopped"));
    thread::sleep(Duration::from_millis(500));
    assert_eq!(r.events.lock().unwrap().last(), Some(&Event::Stopped));
}

#[test]
fn no_output_for_voice_out_none_on_a_real_capture() {
    let r = rig(20, |_, _| {});
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", None, "none"),
    );
    wait_for("started", &r.events, has("started"));
    wait_for("the capture opened", &r.events, |_| {
        !r.audio.fake.opened().is_empty()
    });
    assert!(r.audio.fake.outputs().is_empty());
    r.session.stop(Direction::Listen);
    wait_for("stopped", &r.events, has("stopped"));
}

#[test]
fn shutdown_from_started_still_says_stopped() {
    let r = rig(20, |e, s| {
        if e.kind() == "started" {
            s.shutdown();
        }
    });
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", None, SPEAKERS),
    );
    wait_for("stopped", &r.events, has("stopped"));
    assert_eq!(r.events.lock().unwrap().last(), Some(&Event::Stopped));
}

#[test]
fn a_slow_event_on_the_player_thread_does_not_stall_the_run() {
    let r = rig_on(20, stt_server(), tts_server(), |e, _| {
        if e.kind() == "played" {
            thread::sleep(Duration::from_millis(1500));
        }
    });
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", None, SPEAKERS),
    );
    wait_for("played", &r.events, has("played"));
    thread::sleep(Duration::from_millis(1000));
    let evs = r.events.lock().unwrap().clone();
    let played = evs.iter().position(|e| e.kind() == "played").unwrap();
    assert!(
        evs[played..].iter().any(|e| e.kind() == "level"),
        "no level for 1 s while an event handler ran on the player thread: {evs:?}"
    );
    r.session.stop(Direction::Listen);
    wait_for("stopped", &r.events, has("stopped"));
}

#[test]
fn cable_without_a_device_captures_the_relayed_cable() {
    let r = rig(20, |_, _| {});
    r.session.start(
        Direction::Listen,
        Plan::new("vi", "en", "cable", None, SPEAKERS),
    );
    wait_for("the capture opened", &r.events, |_| {
        !r.audio.fake.opened().is_empty()
    });
    // the relay plays on the first input the empty spec matches; Soniox must hear that same one
    let opened = r.audio.fake.opened();
    assert_eq!(
        opened[0].0,
        CaptureSource::Mic(Some(MIC.into())),
        "{opened:?}"
    );
    r.session.stop(Direction::Listen);
    wait_for("stopped", &r.events, has("stopped"));
}
