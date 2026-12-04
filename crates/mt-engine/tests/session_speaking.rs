//! `Session::speaking` (`session.Session.speaking`): the Listen direction's translated voice is playing now. Fake
//! Soniox servers on 127.0.0.1 and the platform fakes; no real device.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::{Direction, Event};
use mt_engine::session::{Clock, OnEvent, Plan, Platform, Session};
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

/// 1.5 s of 24 kHz audio per stream: long enough to be seen playing.
async fn tts(tcp: tokio::net::TcpStream) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let pcm = base64::engine::general_purpose::STANDARD.encode([1u8, 0].repeat(36000));
    loop {
        let Some(cfg) = next_json(&mut ws).await else {
            return;
        };
        if cfg["keep_alive"] == true {
            continue;
        }
        if next_json(&mut ws).await.is_none() {
            return;
        }
        let sid = cfg["stream_id"].clone();
        for a in [
            json!({"stream_id": sid, "audio": pcm, "audio_end": false}),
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

fn servers() -> (Server, TtsServer) {
    let (tx, rx) = std::sync::mpsc::channel();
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
                    tokio::spawn(tts(tcp));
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
    )
}

/// `FakeAudio` whose captures never run dry: 100 ms of silence at every read, a read taking this long.
#[derive(Clone)]
struct Paced(FakeAudio, Duration);

struct PacedCapture(Duration);

impl Capture for PacedCapture {
    fn read(&mut self) -> mt_platform::Result<Vec<u8>> {
        thread::sleep(self.0);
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
        Ok(Box::new(PacedCapture(self.1)))
    }
    fn input(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn InputStream>> {
        self.0.input(spec)
    }
}

impl AudioOutput for Paced {
    fn output(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn OutputStream>> {
        self.0.output(spec)
    }
    fn default_output(&self) -> mt_platform::Result<String> {
        self.0.default_output()
    }
}

fn session(events: Arc<Mutex<Vec<Event>>>, read: Duration) -> Session {
    let (stt, tts) = servers();
    let audio = FakeAudio::new(Devices {
        mic: vec![MIC.into()],
        loopback: vec![],
        out: vec![SPEAKERS.into()],
    });
    let volume: Arc<Mutex<dyn AppVolume>> =
        Arc::new(Mutex::new(FakeVolume::new(std::process::id())));
    let platform = Platform::new(Arc::new(Paced(audio, read)), volume, Arc::new(|| None));
    let start = Instant::now();
    let clock: Clock = Arc::new(move || 1000.0 + start.elapsed().as_secs_f64());
    let on_event: OnEvent = Arc::new(move |d, e| {
        if d == Direction::Listen {
            events.lock().unwrap().push(e);
        }
    });
    Session::new("test-key", stt, tts, platform, clock, on_event).unwrap()
}

fn until(what: &str, mut cond: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !cond() {
        assert!(Instant::now() < end, "{what} never came");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn speaking_while_the_voice_plays() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let s = session(events.clone(), Duration::from_millis(20));
    assert!(!s.speaking(Direction::Listen), "nothing runs yet");
    s.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", Some("Microphone"), SPEAKERS),
    );
    until("speaking", || s.speaking(Direction::Listen));
    assert!(
        !s.speaking(Direction::Speak),
        "the other direction is not playing"
    );
    s.stop(Direction::Listen);
    until("stopped", || {
        events.lock().unwrap().contains(&Event::Stopped)
    });
    assert!(!s.speaking(Direction::Listen), "the run stopped");
    let errors: Vec<Event> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, Event::Error(_)))
        .cloned()
        .collect();
    assert!(errors.is_empty(), "{errors:?}");

    // no voice: never speaking, though a sentence is translated
    let events = Arc::new(Mutex::new(Vec::new()));
    let s = session(events.clone(), Duration::from_millis(20));
    s.start(
        Direction::Listen,
        Plan::new("vi", "en", "mic", Some("Microphone"), "none"),
    );
    let mut seen = false;
    until("a translation", || {
        seen |= s.speaking(Direction::Listen);
        events.lock().unwrap().iter().any(|e| e.kind() == "dst")
    });
    thread::sleep(Duration::from_millis(300));
    assert!(!seen && !s.speaking(Direction::Listen));
    s.stop(Direction::Listen);
    until("stopped", || {
        events.lock().unwrap().contains(&Event::Stopped)
    });
}

#[test]
fn speaking_through_a_restart() {
    // a new start stops the run first: its voice counts until that run has closed it, as Python's `players`
    let events = Arc::new(Mutex::new(Vec::new()));
    // a read takes 300 ms: the old run stays open (its capture still reading) well past the new start
    let s = session(events.clone(), Duration::from_millis(300));
    let plan = || Plan::new("vi", "en", "mic", Some("Microphone"), SPEAKERS);
    s.start(Direction::Listen, plan());
    until("speaking", || s.speaking(Direction::Listen));
    s.start(Direction::Listen, plan());
    assert!(
        s.speaking(Direction::Listen),
        "the old run's voice still plays"
    );
    let count = |kind: &str| {
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind() == kind)
            .count()
    };
    until("the new run", || count("started") >= 2);
    s.stop(Direction::Listen);
    until("stopped twice", || {
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| **e == Event::Stopped)
            .count()
            >= 2
    });
    until("not speaking", || !s.speaking(Direction::Listen));
}
