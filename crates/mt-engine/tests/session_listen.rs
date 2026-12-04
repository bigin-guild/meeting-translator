//! `Session` with the Listen direction's run (`mt/session.py` `Session`, `_run`): tests/app_test.py's `test_session`
//! (its continuous part) and the Listen cases of the session, against fake Soniox STT and TTS servers on 127.0.0.1
//! (the replies of tests/mock_test.py's `soniox_stt` and `soniox_tts`) and the platform fakes. No real device.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::{Direction, Event};
use mt_engine::session::{Audio, Clock, OnEvent, Plan, Platform, Session};
use mt_engine::soniox::client::{Chunk, Server};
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
const LOOPBACK: &str = "Speakers (Fictional Audio) [Loopback]";
const MIC: &str = "Microphone (Fictional Audio)";
const CABLE_OUT: &str = "CABLE Output (VB-Audio Virtual Cable)";
const CABLE_IN: &str = "CABLE Input (VB-Audio Virtual Cable)";

fn devices() -> Devices {
    Devices {
        mic: vec![MIC.into(), CABLE_OUT.into()],
        loopback: vec![LOOPBACK.into()],
        out: vec![SPEAKERS.into(), CABLE_IN.into()],
    }
}

// ---- fake Soniox servers

#[derive(Default)]
struct Progress {
    answered: AtomicU64,
}

fn tok(text: &str, status: &str, fin: bool) -> Value {
    json!({"text": text, "is_final": fin, "translation_status": status})
}

/// mock_test.soniox_stt; with `echo`, once the voice read a sentence, "Vâng." in the target language and an endpoint.
async fn stt_connection(tcp: tokio::net::TcpStream, echo: bool, progress: Arc<Progress>) {
    let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let (sink, mut source) = ws.split();
    let sink = Arc::new(tokio::sync::Mutex::new(sink));
    let _config = source.next().await;
    let (mut n, mut sent) = (0usize, false);
    let mut echo_task = None;
    while let Some(Ok(msg)) = source.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(b) => {
                n += b.len();
                if n > 16000 && !sent {
                    sent = true;
                    let first = json!({"tokens": [tok("Xin", "original", true), tok(" chào", "original", true),
                        tok(" mọi người.", "original", true), tok("Hello every", "translation", false)]});
                    let second = json!({"tokens": [tok("Hello everyone.", "translation", true),
                        tok(" Version 3", "translation", true), tok(".", "translation", true),
                        tok("5 is ready", "translation", true), {"text": "<end>", "is_final": true}]});
                    for m in [first, second] {
                        let _ = sink.lock().await.send(Message::text(m.to_string())).await;
                    }
                    if echo {
                        let (sink, progress) = (sink.clone(), progress.clone());
                        echo_task = Some(tokio::spawn(async move {
                            while progress.answered.load(Ordering::SeqCst) < 1 {
                                tokio::time::sleep(Duration::from_millis(5)).await;
                            }
                            // the voice's audio, sent on the TTS connection, reaches the player first
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            let m = json!({"tokens": [tok("Vâng.", "none", true),
                                {"text": "<end>", "is_final": true}]});
                            let _ = sink.lock().await.send(Message::text(m.to_string())).await;
                        }));
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(t) = echo_task {
        let _ = t.await;
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = sink.lock().await.send(Message::text(finished)).await;
    while let Some(Ok(_)) = source.next().await {}
}

/// mock_test.soniox_tts: 200 ms of 24 kHz audio per stream.
async fn tts_connection(tcp: tokio::net::TcpStream, progress: Arc<Progress>) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let pcm = base64::engine::general_purpose::STANDARD.encode([1u8, 0].repeat(4800));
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

/// Both fake servers on a runtime of their own, for the test's lifetime.
fn servers(echo: bool) -> (Server, TtsServer) {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let stt = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let tts = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let urls = (
                format!("ws://{}", stt.local_addr().unwrap()),
                format!("ws://{}", tts.local_addr().unwrap()),
            );
            tx.send(urls).unwrap();
            let progress = Arc::new(Progress::default());
            let p = progress.clone();
            tokio::spawn(async move {
                while let Ok((tcp, _)) = tts.accept().await {
                    tokio::spawn(tts_connection(tcp, p.clone()));
                }
            });
            while let Ok((tcp, _)) = stt.accept().await {
                tokio::spawn(stt_connection(tcp, echo, progress.clone()));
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

// ---- events

type Log = Mutex<Vec<(Direction, Event)>>;

#[derive(Clone, Default)]
struct Events(Arc<(Log, Condvar)>);

impl Events {
    fn on_event(&self) -> OnEvent {
        let me = self.clone();
        Arc::new(move |d, e| {
            let (list, cv) = &*me.0;
            list.lock().unwrap().push((d, e));
            cv.notify_all();
        })
    }

    fn all(&self) -> Vec<Event> {
        self.0
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(_, e)| e.clone())
            .collect()
    }

    fn kinds(&self) -> Vec<&'static str> {
        self.all().iter().map(Event::kind).collect()
    }

    fn count(&self, kind: &str) -> usize {
        self.kinds().iter().filter(|k| **k == kind).count()
    }

    /// Waits until `pred` holds for the events so far.
    fn wait(&self, what: &str, pred: impl Fn(&[Event]) -> bool) {
        let (list, cv) = &*self.0;
        let until = Instant::now() + WAIT;
        let mut g = list.lock().unwrap();
        loop {
            let evs: Vec<Event> = g.iter().map(|(_, e)| e.clone()).collect();
            if pred(&evs) {
                return;
            }
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "{what} never came: {:?}", kinds(&evs));
            g = cv.wait_timeout(g, left).unwrap().0;
        }
    }

    fn wait_kind(&self, kind: &str, n: usize) {
        self.wait(kind, |e| e.iter().filter(|e| e.kind() == kind).count() >= n);
    }
}

fn kinds(evs: &[Event]) -> Vec<&'static str> {
    evs.iter().map(Event::kind).collect()
}

fn errors(evs: &[Event]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            Event::Error(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn warnings(evs: &[Event]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            Event::Warning(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

// ---- sources and platform

fn clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || 1000.0 + start.elapsed().as_secs_f64())
}

/// 100 ms chunks of silence, 5x faster than real time; `n` of them, or for ever.
fn silence(n: Option<usize>) -> Audio {
    let chunks =
        stream::iter(0..).take_while(move |i| std::future::ready(n.is_none_or(|n| *i < n)));
    Box::pin(chunks.then(|_| async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(Chunk::Audio(vec![0; 3200]))
    }))
}

/// `FakeAudio` whose captures never run dry: 100 ms of silence every 20 ms, as a device that plays nothing.
#[derive(Clone)]
struct Paced(FakeAudio);

struct PacedCapture;

impl Capture for PacedCapture {
    fn read(&mut self) -> mt_platform::Result<Vec<u8>> {
        thread::sleep(Duration::from_millis(20));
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
    fn default_output(&self) -> mt_platform::Result<String> {
        self.0.default_output()
    }
}

struct Rig {
    audio: FakeAudio,
    volume: FakeVolume,
    events: Events,
    session: Session,
}

fn rig(echo: bool) -> Rig {
    rig_on_clock(echo, clock())
}

fn rig_on_clock(echo: bool, clock: Clock) -> Rig {
    let (stt, tts) = servers(echo);
    let audio = FakeAudio::new(devices());
    let volume = FakeVolume::new(std::process::id());
    let shared: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(volume.clone()));
    let platform = Platform::new(Arc::new(Paced(audio.clone())), shared, Arc::new(|| None));
    let events = Events::default();
    let session = Session::new("test-key", stt, tts, platform, clock, events.on_event()).unwrap();
    Rig {
        audio,
        volume,
        events,
        session,
    }
}

/// The run's task ends just after its `stopped` event.
fn ended(session: &Session) -> bool {
    let until = Instant::now() + Duration::from_secs(2);
    while session.running(Direction::Listen) {
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

fn listen_plan(capture: &str, device: Option<&str>, voice_out: &str) -> Plan {
    Plan::new("vi", "en", capture, device, voice_out)
}

// ---- tests

#[test]
fn whole_run_against_fake_servers() {
    for voice in [true, false] {
        let r = rig(false);
        let mut plan = listen_plan("loopback", None, "none");
        plan.live.lock().unwrap().voice = voice;
        plan.source = Some(Box::new(|| silence(Some(30))));
        r.session.start(Direction::Listen, plan);
        r.events.wait_kind("stopped", 1);
        let evs = r.events.all();
        assert!(
            evs.contains(&Event::Started("vi→en".into())),
            "{:?}",
            kinds(&evs)
        );
        assert_eq!(evs.last(), Some(&Event::Stopped), "{:?}", kinds(&evs));
        assert!(errors(&evs).is_empty(), "{:?}", errors(&evs));
        assert!(r.events.count("level") > 0, "{:?}", kinds(&evs));
        let spoken: Vec<&str> = evs
            .iter()
            .filter_map(|e| match e {
                Event::Speaking(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        if voice {
            assert_eq!(spoken, ["Hello everyone.", "Version 3.5 is ready"]);
        } else {
            assert!(spoken.is_empty(), "{spoken:?}");
            assert!(r.events.count("dst") > 0, "{:?}", kinds(&evs));
        }
        assert!(
            r.audio.outputs().is_empty(),
            "voice_out none opens no output"
        );
        assert!(ended(&r.session));
    }
}

#[test]
fn voice_plays_on_its_device() {
    // a test source replaces the devices, the player too (Python's `plan.source`): the platform's capture here
    let r = rig(false);
    r.session.start(
        Direction::Listen,
        listen_plan("mic", Some("Microphone"), SPEAKERS),
    );
    r.events.wait_kind("played", 2);
    r.session.stop(Direction::Listen);
    r.events.wait_kind("stopped", 1);
    let evs = r.events.all();
    assert!(errors(&evs).is_empty(), "{:?}", errors(&evs));
    assert_eq!(r.audio.outputs(), [SPEAKERS]);
    assert!(
        !r.audio.played(SPEAKERS).is_empty(),
        "the voice was written to the device"
    );
    let played: Vec<(u64, String)> = evs
        .iter()
        .filter_map(|e| match e {
            Event::Played(p) => Some((p.track, p.text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        played,
        [
            (0, "Hello everyone.".to_string()),
            (0, "Version 3.5 is ready".to_string())
        ]
    );
}

#[test]
fn stop_and_restart() {
    let r = rig(false);
    let mut plan = listen_plan("loopback", None, "none");
    plan.source = Some(Box::new(|| silence(None)));
    r.session.start(Direction::Listen, plan);
    r.events.wait_kind("started", 1);
    assert!(r.session.running(Direction::Listen));
    r.session.stop(Direction::Listen);
    r.events.wait_kind("stopped", 1);
    thread::sleep(Duration::from_millis(300));
    r.session.stop(Direction::Listen);
    thread::sleep(Duration::from_millis(200));
    assert_eq!(r.events.count("stopped"), 1);
    assert_eq!(r.events.all().last(), Some(&Event::Stopped));
    assert!(ended(&r.session));

    let r = rig(false);
    for _ in 0..2 {
        let mut plan = listen_plan("loopback", None, "none");
        plan.source = Some(Box::new(|| silence(None)));
        r.session.start(Direction::Listen, plan);
        r.events.wait_kind("started", 1);
    }
    r.events.wait_kind("started", 2);
    let k = r.events.kinds();
    let first_stop = k
        .iter()
        .position(|k| *k == "stopped")
        .expect("the old run stopped");
    let second_start = k.iter().rposition(|k| *k == "started").unwrap();
    assert!(first_stop < second_start, "{k:?}");
    assert!(r.session.running(Direction::Listen));
    r.session.shutdown();
    assert_eq!(r.events.count("stopped"), 2, "{:?}", r.events.kinds());
}

#[test]
fn source_follows_the_plan() {
    let cases: [(&str, Option<&str>, CaptureSource); 4] = [
        ("system", None, CaptureSource::System),
        (
            "app",
            Some("ms-teams.exe"),
            CaptureSource::App("ms-teams.exe".into()),
        ),
        ("loopback", None, CaptureSource::Loopback(None)),
        (
            "mic",
            Some("Microphone"),
            CaptureSource::Mic(Some("Microphone".into())),
        ),
    ];
    for (capture, device, want) in cases {
        let r = rig(false);
        r.audio.set_running_apps(&["ms-teams.exe"]);
        r.session
            .start(Direction::Listen, listen_plan(capture, device, "none"));
        r.events.wait_kind("started", 1);
        r.events
            .wait("a capture opened", |_| !r.audio.opened().is_empty());
        r.session.stop(Direction::Listen);
        r.events.wait_kind("stopped", 1);
        assert_eq!(r.audio.opened(), [(want, 16000)], "{capture}");
        assert!(
            errors(&r.events.all()).is_empty(),
            "{capture}: {:?}",
            errors(&r.events.all())
        );
    }
}

#[test]
fn cable_plays_the_original_on() {
    let r = rig(false);
    r.session.start(
        Direction::Listen,
        listen_plan("cable", Some(CABLE_OUT), "none"),
    );
    r.events.wait_kind("started", 1);
    r.events
        .wait("a capture opened", |_| !r.audio.opened().is_empty());
    let evs = r.events.all();
    assert!(errors(&evs).is_empty(), "{:?}", errors(&evs));
    assert_eq!(
        warnings(&evs).first().map(String::as_str),
        Some(
            "Tiếng gốc của cuộc họp phát ra “Speakers (Fictional Audio)” (thiết bị mặc định của Windows, đổi theo \
             khi bạn đổi thiết bị mặc định)."
        )
    );
    assert_eq!(
        r.audio.outputs(),
        [SPEAKERS],
        "the relay plays on the speakers"
    );
    assert_eq!(
        r.audio.opened(),
        [(CaptureSource::Mic(Some(CABLE_OUT.into())), 16000)]
    );
    r.session.stop(Direction::Listen);
    r.events.wait_kind("stopped", 1);

    let r = rig(false);
    r.session.start(
        Direction::Listen,
        listen_plan("cable", Some(CABLE_OUT), SPEAKERS),
    );
    r.events.wait_kind("started", 1);
    let w = warnings(&r.events.all());
    assert_eq!(
        w.first().map(String::as_str),
        Some("Tiếng gốc của cuộc họp phát ra “Speakers (Fictional Audio)”.")
    );
    r.session.stop(Direction::Listen);
    r.events.wait_kind("stopped", 1);
}

#[test]
fn silent_app_capture_falls_back() {
    // five times real time: three silent checks a second apart take 0.6 s
    let start = Instant::now();
    let r = rig_on_clock(
        false,
        Arc::new(move || 1000.0 + 5.0 * start.elapsed().as_secs_f64()),
    );
    r.volume
        .add_session(4242, "ms-teams.exe", SPEAKERS, 1.0, 0.5);
    r.session
        .start(Direction::Listen, listen_plan("system", None, "none"));
    r.events
        .wait("the fallback warning", |e| !warnings(e).is_empty());
    assert_eq!(
        warnings(&r.events.all()),
        [
            "Ứng dụng họp không cho thu riêng âm thanh cuộc gọi, app đã chuyển sang nghe từ loa mặc định của Windows."
        ]
    );
    r.events
        .wait("the loopback opened", |_| r.audio.opened().len() == 2);
    assert_eq!(
        r.audio.opened(),
        [
            (CaptureSource::System, 16000),
            (CaptureSource::Loopback(None), 16000)
        ]
    );
    r.session.stop(Direction::Listen);
    r.events.wait_kind("stopped", 1);
    assert!(
        errors(&r.events.all()).is_empty(),
        "{:?}",
        errors(&r.events.all())
    );
}

#[test]
fn own_voice_on_the_loopback_is_same_echo() {
    for (capture, device, heard_back) in
        [("loopback", None, true), ("mic", Some("Microphone"), false)]
    {
        let r = rig(true);
        r.session
            .start(Direction::Listen, listen_plan(capture, device, "speakers"));
        r.events.wait("Vâng.", |e| {
            e.iter()
                .any(|e| matches!(e, Event::Same(t) | Event::SameEcho(t) if t == "Vâng."))
        });
        let evs = r.events.all();
        let same_echo = evs.contains(&Event::SameEcho("Vâng.".into()));
        let same = evs.contains(&Event::Same("Vâng.".into()));
        assert_eq!(
            (same_echo, same),
            (heard_back, !heard_back),
            "{capture}: {:?}",
            kinds(&evs)
        );
        r.session.stop(Direction::Listen);
        r.events.wait_kind("stopped", 1);
    }
}

#[test]
fn failures_end_the_run() {
    let r = rig(false);
    r.session.start(
        Direction::Listen,
        listen_plan("loopback", None, "Missing device"),
    );
    r.events.wait_kind("stopped", 1);
    let evs = r.events.all();
    assert_eq!(errors(&evs), ["No 'out' device matching 'Missing device'."]);
    assert_eq!(kinds(&evs), ["error", "stopped"]);
    assert!(ended(&r.session));

    let r = rig(false);
    r.session.start(
        Direction::Listen,
        listen_plan("cable", Some(CABLE_OUT), "CABLE Input"),
    );
    r.events.wait_kind("stopped", 1);
    let evs = r.events.all();
    assert_eq!(
        errors(&evs),
        [format!(
            "Giọng dịch không thể phát vào chính cáp đang thu ({CABLE_IN}): chọn loa hoặc tai nghe thật ở mục \
             “Phát giọng dịch vào” (tab Thiết bị)."
        )]
    );
    assert_eq!(evs.last(), Some(&Event::Stopped));
    assert!(r.audio.opened().is_empty());
    assert!(ended(&r.session));
}

#[test]
fn speak_modes_are_refused() {
    for ptt in [true, false] {
        let r = rig(false);
        let mut plan = Plan::new("vi", "en", "mic", None, CABLE_IN);
        if ptt {
            let held = Arc::new(AtomicBool::new(false));
            plan.ptt = Some(Arc::new(move || held.load(Ordering::SeqCst)));
        } else {
            plan.own_voice = true;
        }
        r.session.start(Direction::Speak, plan);
        r.events.wait_kind("stopped", 1);
        let evs = r.events.all();
        assert_eq!(
            errors(&evs),
            ["Chế độ giữ phím và giọng thật của chiều Nói chưa có trong bản Rust."]
        );
        assert_eq!(kinds(&evs), ["error", "stopped"]);
        assert!(r.audio.opened().is_empty() && r.audio.outputs().is_empty());
    }
}
