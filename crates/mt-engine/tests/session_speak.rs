//! The Speak direction's modes in `Session` (`mt/session.py` `_run`): real voice through a passthrough, hold-to-translate
//! with a connection per press, and your own voice passed through while the key is up. Fake Soniox servers on
//! 127.0.0.1 and the platform fakes; no real device.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mt_core::events::{Direction, Event};
use mt_engine::session::{Clock, Held, OnEvent, Plan, Platform, Session};
use mt_engine::soniox::client::Server;
use mt_engine::soniox::tts::TtsServer;
use mt_platform::fake::{FakeAudio, FakeVolume};
use mt_platform::{
    AppVolume, AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream, PlatformError,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);
const SPEAKERS: &str = "Speakers (Fictional Audio)";
const MIC: &str = "Microphone (Fictional Audio)";
const CABLE_IN: &str = "CABLE Input (VB-Audio Virtual Cable)";
/// The captured mic: a steady level, so what was sent can be told from silence.
const VOICE: i16 = 1000;

fn devices() -> Devices {
    Devices {
        mic: vec![MIC.into()],
        loopback: vec![],
        out: vec![SPEAKERS.into(), CABLE_IN.into()],
    }
}

// ---- fake Soniox servers

/// What the fake STT server saw: each connection's target language, and which connections fail.
#[derive(Default)]
struct Stt {
    targets: Mutex<Vec<String>>,
    fail: Mutex<Vec<usize>>,
}

impl Stt {
    fn connections(&self) -> usize {
        self.targets.lock().unwrap().len()
    }
}

fn tok(text: &str, status: &str) -> Value {
    json!({"text": text, "is_final": true, "translation_status": status})
}

/// One sentence once 0.2 s of audio came, `finished` when the client ends; a connection listed in `fail` answers
/// with a Soniox error at once.
async fn stt_connection(tcp: tokio::net::TcpStream, stt: Arc<Stt>) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let Some(Ok(Message::Text(cfg))) = ws.next().await else {
        return;
    };
    let cfg: Value = serde_json::from_str(&cfg).unwrap_or_default();
    let dst = cfg["translation"]["target_language"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let index = {
        let mut t = stt.targets.lock().unwrap();
        t.push(dst.clone());
        t.len() - 1
    };
    if stt.fail.lock().unwrap().contains(&index) {
        let m = json!({"error_code": 503, "error_message": "Service busy."});
        let _ = ws.send(Message::text(m.to_string())).await;
        let _ = ws.close(None).await;
        return;
    }
    let (mut n, mut sent) = (0usize, false);
    while let Some(Ok(msg)) = ws.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(b) => {
                n += b.len();
                if n >= 6400 && !sent {
                    sent = true;
                    let m = json!({"tokens": [tok("Xin chào.", "original"),
                        tok(&format!("[{dst}] Hello."), "translation"), {"text": "<end>", "is_final": true}]});
                    let _ = ws.send(Message::text(m.to_string())).await;
                }
            }
            _ => {}
        }
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = ws.send(Message::text(finished)).await;
    while let Some(Ok(_)) = ws.next().await {}
}

/// mock_test.soniox_tts: 200 ms of 24 kHz audio per stream, at the lowest level.
async fn tts_connection(tcp: tokio::net::TcpStream) {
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
fn servers(stt_seen: Arc<Stt>) -> (Server, TtsServer) {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let stt = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let tts = TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send((
                format!("ws://{}", stt.local_addr().unwrap()),
                format!("ws://{}", tts.local_addr().unwrap()),
            ))
            .unwrap();
            tokio::spawn(async move {
                while let Ok((tcp, _)) = tts.accept().await {
                    tokio::spawn(tts_connection(tcp));
                }
            });
            while let Ok((tcp, _)) = stt.accept().await {
                tokio::spawn(stt_connection(tcp, stt_seen.clone()));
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

    fn count(&self, kind: &str) -> usize {
        self.all().iter().filter(|e| e.kind() == kind).count()
    }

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

fn position(evs: &[Event], from: usize, pred: impl Fn(&Event) -> bool) -> Option<usize> {
    evs.iter().skip(from).position(pred).map(|i| i + from)
}

// ---- platform: a mic that always hears you

fn tone(amplitude: f64, hz: f64, rate: u32, n: usize) -> Vec<i16> {
    (0..n)
        .map(|i| {
            (amplitude
                * (2.0 * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin()
                * 32767.0) as i16
        })
        .collect()
}

fn peak(pcm: &[i16]) -> i32 {
    pcm.iter().map(|&s| i32::from(s).abs()).max().unwrap_or(0)
}

/// `FakeAudio` whose mic never runs dry: the 16 kHz capture reads 100 ms of `VOICE` every 20 ms, the passthrough's
/// input 10 ms of a 300 Hz tone every 10 ms. Outputs are `FakeAudio`'s.
#[derive(Clone)]
struct Voiced {
    fake: FakeAudio,
    input_fails: Arc<AtomicBool>,
    inputs: Arc<AtomicUsize>,
}

struct VoiceCapture;

impl Capture for VoiceCapture {
    fn read(&mut self) -> mt_platform::Result<Vec<u8>> {
        thread::sleep(Duration::from_millis(20));
        Ok(VOICE.to_le_bytes().repeat(1600))
    }
}

struct ToneInput;

impl InputStream for ToneInput {
    fn name(&self) -> &str {
        MIC
    }
    fn rate(&self) -> u32 {
        48000
    }
    fn channels(&self) -> u16 {
        1
    }
    fn read(&mut self) -> mt_platform::Result<Vec<i16>> {
        thread::sleep(Duration::from_millis(10));
        Ok(tone(0.3, 300.0, 48000, 480))
    }
}

impl AudioCapture for Voiced {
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
        Ok(Box::new(VoiceCapture))
    }
    fn input(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn InputStream>> {
        if self.input_fails.load(Ordering::SeqCst) {
            return Err(PlatformError::Failed("the mic is busy".into()));
        }
        self.fake.input(spec)?;
        self.inputs.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(ToneInput))
    }
}

impl AudioOutput for Voiced {
    fn output(&self, spec: Option<&str>) -> mt_platform::Result<Box<dyn OutputStream>> {
        self.fake.output(spec)
    }
    fn default_output(&self) -> mt_platform::Result<String> {
        self.fake.default_output()
    }
}

fn clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || 1000.0 + start.elapsed().as_secs_f64())
}

struct Rig {
    audio: Voiced,
    stt: Arc<Stt>,
    events: Events,
    session: Session,
}

fn rig() -> Rig {
    let stt_seen = Arc::new(Stt::default());
    let (stt, tts) = servers(stt_seen.clone());
    let audio = Voiced {
        fake: FakeAudio::new(devices()),
        input_fails: Arc::default(),
        inputs: Arc::default(),
    };
    let volume: Arc<Mutex<dyn AppVolume>> =
        Arc::new(Mutex::new(FakeVolume::new(std::process::id())));
    let platform = Platform::new(Arc::new(audio.clone()), volume, Arc::new(|| None));
    let events = Events::default();
    let session = Session::new("test-key", stt, tts, platform, clock(), events.on_event()).unwrap();
    Rig {
        audio,
        stt: stt_seen,
        events,
        session,
    }
}

/// A push-to-talk key the test holds and releases.
#[derive(Clone, Default)]
struct Key(Arc<AtomicBool>);

impl Key {
    fn held(&self) -> Held {
        let k = self.0.clone();
        Arc::new(move || k.load(Ordering::SeqCst))
    }

    /// Holds the key for 0.3 s and releases it, then waits past the 0.3 s tail so the next press is a press of its
    /// own.
    fn press(&self) {
        self.0.store(true, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(300));
        self.0.store(false, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(600));
    }
}

fn ptt_plan(key: &Key, voice_out: &str) -> Plan {
    let mut plan = Plan::new("vi", "en", "mic", None, voice_out);
    plan.ptt = Some(key.held());
    plan
}

fn stop(r: &Rig) {
    r.session.stop(Direction::Speak);
    r.events.wait_kind("stopped", 1);
    assert_eq!(r.events.all().last(), Some(&Event::Stopped));
}

// ---- tests

#[test]
fn real_voice_goes_straight_to_the_device() {
    let r = rig();
    let mut plan = Plan::new("vi", "en", "mic", None, CABLE_IN);
    plan.own_voice = true;
    r.session.start(Direction::Speak, plan);
    r.events.wait_kind("level", 3);
    let until = Instant::now() + WAIT;
    while peak(&r.audio.fake.played(CABLE_IN)) <= 5000 {
        assert!(Instant::now() < until, "the mic never reached the cable");
        thread::sleep(Duration::from_millis(10));
    }
    let evs = r.events.all();
    assert_eq!(evs[0], Event::Started("giọng thật".into()));
    assert!(errors(&evs).is_empty(), "{evs:?}");
    assert_eq!(r.stt.connections(), 0, "no Soniox connection");
    assert_eq!(
        r.audio.fake.outputs(),
        [CABLE_IN],
        "the passthrough only, no player"
    );
    stop(&r);
    let n = r.audio.fake.played(CABLE_IN).len();
    thread::sleep(Duration::from_millis(100));
    assert_eq!(
        r.audio.fake.played(CABLE_IN).len(),
        n,
        "closed: nothing more is written"
    );
}

#[test]
fn real_voice_needs_a_device() {
    let r = rig();
    let mut plan = Plan::new("vi", "en", "mic", None, "none");
    plan.own_voice = true;
    r.session.start(Direction::Speak, plan);
    r.events.wait_kind("stopped", 1);
    let evs = r.events.all();
    assert_eq!(
        errors(&evs),
        ["Giọng thật cần chọn nơi phát (CABLE Input) ở tab Thiết bị, mục “Phát giọng dịch vào”."]
    );
    assert_eq!(kinds(&evs), ["error", "stopped"]);
    assert!(r.audio.fake.opened().is_empty() && r.audio.fake.outputs().is_empty());
    assert_eq!(r.audio.inputs.load(Ordering::SeqCst), 0);
}

#[test]
fn hold_to_translate_connects_per_press() {
    let r = rig();
    let key = Key::default();
    r.session.start(Direction::Speak, ptt_plan(&key, SPEAKERS));
    r.events.wait_kind("level", 5);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(
        r.stt.connections(),
        0,
        "nothing is sent while the key is up"
    );
    assert_eq!(r.events.count("connect"), 0);
    for n in 1..=2 {
        key.press();
        r.events.wait_kind("played", n);
        assert_eq!(r.stt.connections(), n);
        assert_eq!(r.events.count("connect"), n);
    }
    let evs = r.events.all();
    assert_eq!(
        evs.iter()
            .filter(|e| matches!(e, Event::Speaking(_)))
            .cloned()
            .collect::<Vec<_>>(),
        [
            Event::Speaking("[en] Hello.".into()),
            Event::Speaking("[en] Hello.".into())
        ]
    );
    assert_eq!(
        evs.iter()
            .filter(|e| matches!(e, Event::Started(_)))
            .cloned()
            .collect::<Vec<_>>(),
        [Event::Started("vi→en".into())]
    );
    assert!(errors(&evs).is_empty(), "{evs:?}");
    assert_eq!(r.audio.fake.outputs(), [SPEAKERS]);
    stop(&r);
}

#[test]
fn language_switched_between_presses() {
    let r = rig();
    let key = Key::default();
    let plan = ptt_plan(&key, SPEAKERS);
    let live = plan.live.clone();
    r.session.start(Direction::Speak, plan);
    r.events.wait_kind("started", 1);
    key.press();
    r.events.wait_kind("played", 1);
    assert_eq!(
        r.events.count("target"),
        0,
        "the languages the run started with"
    );
    live.lock().unwrap().langs = Some(("vi".into(), "ja".into()));
    key.press();
    r.events.wait_kind("played", 2);
    let evs = r.events.all();
    let connect = position(&evs, 0, |e| *e == Event::Connect).unwrap();
    let connect2 = position(&evs, connect + 1, |e| *e == Event::Connect).unwrap();
    let target = position(&evs, 0, |e| e.kind() == "target").expect("no target");
    let said = position(&evs, connect2, |e| matches!(e, Event::Speaking(_))).unwrap();
    assert_eq!(evs[target], Event::Target("vi".into(), "ja".into()));
    assert!(connect2 < target && target < said, "{:?}", kinds(&evs));
    assert_eq!(evs[said], Event::Speaking("[ja] Hello.".into()));
    assert_eq!(*r.stt.targets.lock().unwrap(), ["en", "ja"]);
    key.press();
    r.events.wait_kind("played", 3);
    assert_eq!(r.events.count("target"), 1, "said once");
    stop(&r);
}

#[test]
fn failed_press_then_working_again() {
    let r = rig();
    r.stt.fail.lock().unwrap().push(0);
    let key = Key::default();
    r.session.start(Direction::Speak, ptt_plan(&key, SPEAKERS));
    r.events.wait_kind("started", 1);
    key.press();
    r.events.wait_kind("error", 1);
    assert!(r.session.running(Direction::Speak), "the run goes on");
    key.press();
    r.events.wait_kind("played", 1);
    let evs = r.events.all();
    assert_eq!(errors(&evs).len(), 1);
    assert!(!errors(&evs)[0].is_empty());
    let error = position(&evs, 0, |e| e.kind() == "error").unwrap();
    let again = position(&evs, error, |e| *e == Event::Started("vi→en".into()));
    assert!(again.is_some(), "started again: {:?}", kinds(&evs));
    assert_eq!(r.events.count("started"), 2);
    assert_eq!(r.events.count("stopped"), 0);
    stop(&r);
}

#[test]
fn own_voice_off_while_the_key_is_held() {
    let r = rig();
    let key = Key::default();
    let mut plan = ptt_plan(&key, CABLE_IN);
    plan.passthrough = true;
    r.session.start(Direction::Speak, plan);
    let until = Instant::now() + WAIT;
    while peak(&r.audio.fake.played(CABLE_IN)) <= 5000 {
        assert!(
            Instant::now() < until,
            "your own voice never reached the cable"
        );
        thread::sleep(Duration::from_millis(10));
    }
    key.0.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(100));
    let mark = r.audio.fake.played(CABLE_IN).len();
    thread::sleep(Duration::from_millis(400));
    let held = r.audio.fake.played(CABLE_IN)[mark..].to_vec();
    key.0.store(false, Ordering::SeqCst);
    assert!(held.len() > 4800, "the cable keeps playing");
    assert!(
        peak(&held) < 100,
        "your own voice is off while the key is held"
    );
    // back once the press was translated and read, well before TRANSLATE_WAIT_S (10 s)
    r.events.wait_kind("played", 1);
    let mark = r.audio.fake.played(CABLE_IN).len();
    let until = Instant::now() + Duration::from_secs(5);
    while peak(&r.audio.fake.played(CABLE_IN)[mark..]) <= 5000 {
        assert!(
            Instant::now() < until,
            "your own voice did not come back after the press"
        );
        thread::sleep(Duration::from_millis(10));
    }
    stop(&r);
    assert!(warnings(&r.events.all()).is_empty());

    // a passthrough that cannot open: said, and the translation still runs
    let r = rig();
    r.audio.input_fails.store(true, Ordering::SeqCst);
    let key = Key::default();
    let mut plan = ptt_plan(&key, CABLE_IN);
    plan.passthrough = true;
    r.session.start(Direction::Speak, plan);
    r.events.wait_kind("started", 1);
    key.press();
    r.events.wait_kind("played", 1);
    let w = warnings(&r.events.all());
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].starts_with(&format!("Không chuyển được giọng gốc vào {CABLE_IN}: "))
            && w[0].contains("the mic is busy"),
        "{w:?}"
    );
    assert!(errors(&r.events.all()).is_empty());
    stop(&r);
}

#[test]
fn press_recording_holds_the_whole_run() {
    let dir = std::env::temp_dir().join(format!("mt-speak-rec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("sent.wav");
    let _ = std::fs::remove_file(&path);
    let r = rig();
    let key = Key::default();
    let mut plan = ptt_plan(&key, SPEAKERS);
    plan.record_path = Some(path.clone());
    r.session.start(Direction::Speak, plan);
    r.events.wait_kind("level", 3);
    thread::sleep(Duration::from_millis(300));
    key.press();
    r.events.wait_kind("played", 1);
    thread::sleep(Duration::from_millis(300));
    stop(&r);
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let samples: Vec<i16> = bytes[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect();
    assert!(
        samples.iter().all(|&s| s == 0 || s == VOICE),
        "only silence and the mic"
    );
    let first = samples
        .iter()
        .position(|&s| s == VOICE)
        .expect("the press is recorded");
    let last = samples.iter().rposition(|&s| s == VOICE).unwrap();
    assert!(first > 0, "silence before the press");
    assert!(last + 1 < samples.len(), "silence after the press");
    assert!(
        samples[first..=last].iter().all(|&s| s == VOICE),
        "the press is recorded as one piece"
    );
}
