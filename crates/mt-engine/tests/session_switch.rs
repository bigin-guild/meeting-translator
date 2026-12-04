//! Switching while running (`app.py` `set_dir`): the two directions switched on and off on their own while the other
//! goes on, and a language key moving a running Speak direction to a new target language without a restart. Fake
//! Soniox servers on 127.0.0.1 and the platform fakes; no real device.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::{Direction, Event};
use mt_dsp::OwnVoice;
use mt_engine::session::{
    Audio, IdleVoice, LangSwitch, OnEvent, Plan, Platform, Session, Speaking, pick_speak_lang,
};
use mt_engine::soniox::client::{Chunk, Server};
use mt_engine::soniox::tts::TtsServer;
use mt_platform::fake::{FakeAudio, FakeVolume};
use mt_platform::{AppVolume, Devices};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);

// ---- fake Soniox servers

/// What a connection says, by its target language: these messages, 0.5 s apart, once audio came.
type Scripts = HashMap<&'static str, Vec<Value>>;

fn sentence(original: &str, translation: &str) -> Value {
    json!([
        {"text": original, "is_final": true, "translation_status": "original"},
        {"text": translation, "is_final": true, "translation_status": "translation"},
        {"text": "<end>", "is_final": true}
    ])
}

async fn stt_connection(
    tcp: tokio::net::TcpStream,
    scripts: Arc<Scripts>,
    targets: Arc<Mutex<Vec<String>>>,
) {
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
    let script = scripts.get(dst.as_str()).cloned().unwrap_or_default();
    targets.lock().unwrap().push(dst);
    let mut sent = false;
    while let Some(Ok(msg)) = ws.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(_) if !sent => {
                sent = true;
                for tokens in &script {
                    let m = json!({"tokens": tokens}).to_string();
                    let _ = ws.send(Message::text(m)).await;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
            _ => {}
        }
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = ws.send(Message::text(finished)).await;
    while let Some(Ok(_)) = ws.next().await {}
}

/// mock_test.soniox_tts: 200 ms of 24 kHz audio per stream.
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

/// Both fake servers on a runtime of their own, for the test's lifetime; the STT connections' target languages.
fn servers(scripts: Scripts) -> (Server, TtsServer, Arc<Mutex<Vec<String>>>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let scripts = Arc::new(scripts);
    let targets = Arc::new(Mutex::new(Vec::new()));
    let seen = targets.clone();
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
                tokio::spawn(stt_connection(tcp, scripts.clone(), seen.clone()));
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
        targets,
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
            list.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((d, e));
            cv.notify_all();
        })
    }

    fn of(&self, dir: Direction) -> Vec<Event> {
        self.0
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(d, _)| *d == dir)
            .map(|(_, e)| e.clone())
            .collect()
    }

    fn count(&self, dir: Direction, kind: &str) -> usize {
        self.of(dir).iter().filter(|e| e.kind() == kind).count()
    }

    /// Waits until `dir` said `n` events of `kind`.
    fn wait(&self, dir: Direction, kind: &str, n: usize) {
        let (list, cv) = &*self.0;
        let until = Instant::now() + WAIT;
        let mut g = list.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let got = g
                .iter()
                .filter(|(d, e)| *d == dir && e.kind() == kind)
                .count();
            if got >= n {
                return;
            }
            let left = until.saturating_duration_since(Instant::now());
            let kinds: Vec<_> = g.iter().map(|(d, e)| (*d, e.kind())).collect();
            assert!(!left.is_zero(), "{dir:?} {kind} x{n} never came: {kinds:?}");
            g = cv
                .wait_timeout(g, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

fn spoken(evs: &[Event]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            Event::Speaking(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

// ---- the session

/// Silence for ever, 100 ms every 20 ms.
fn silence() -> Audio {
    Box::pin(stream::iter(0..).then(|_: u64| async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(Chunk::Audio(vec![0; 3200]))
    }))
}

const MIC: &str = "Microphone (Fictional Audio)";
const CABLE_IN: &str = "CABLE Input (VB-Audio Virtual Cable)";

fn session(scripts: Scripts) -> (Session, Events, Arc<Mutex<Vec<String>>>, Platform) {
    let (stt, tts, targets) = servers(scripts);
    let audio = FakeAudio::new(Devices {
        mic: vec![MIC.into()],
        loopback: vec![],
        out: vec!["Speakers (Fictional Audio)".into(), CABLE_IN.into()],
    });
    let volume: Arc<Mutex<dyn AppVolume>> =
        Arc::new(Mutex::new(FakeVolume::new(std::process::id())));
    let platform = Platform::new(Arc::new(audio), volume, Arc::new(|| None));
    let events = Events::default();
    let s = Session::new(
        "test-key",
        stt,
        tts,
        platform.clone(),
        Arc::new(|| 1000.0),
        events.on_event(),
    )
    .unwrap();
    (s, events, targets, platform)
}

/// The app's side of the Speak direction: translating into a cable, Speak on.
fn speaking() -> Speaking<'static> {
    Speaking {
        active: true,
        paused: false,
        enabled: true,
        voice_out: "CABLE Input",
        device: "",
        state: "on",
        mode: "always",
        dst: "en",
        mic_auto: true,
    }
}

/// Listen en→vi, Speak vi→en: the fake server tells them apart by their target language. Nothing plays.
fn plan(dir: Direction) -> Plan {
    let (src, dst) = match dir {
        Direction::Listen => ("en", "vi"),
        Direction::Speak => ("vi", "en"),
    };
    let mut p = Plan::new(src, dst, "mic", None, "none");
    p.source = Some(Box::new(silence));
    p
}

fn stop(s: &Session, events: &Events, dir: Direction, n: usize) {
    s.stop(dir);
    events.wait(dir, "stopped", n);
}

/// Waits until `cond` holds: a run says `stopped` just before its task ends.
fn settle(cond: impl Fn() -> bool) {
    let until = Instant::now() + WAIT;
    while !cond() {
        assert!(Instant::now() < until, "never settled");
        thread::sleep(Duration::from_millis(10));
    }
}

// ---- tests

#[test]
fn directions_switched_on_and_off_on_their_own() {
    let listen: Vec<Value> = (1..=8)
        .map(|i| sentence(&format!(" Point {i}."), &format!("Ý {i}.")))
        .collect();
    let speak: Vec<Value> = (1..=8)
        .map(|i| sentence(&format!("Câu {i}."), &format!("Sentence {i}.")))
        .collect();
    let (s, events, _, platform) = session(HashMap::from([("vi", listen), ("en", speak)]));
    let mut idle = IdleVoice::new(
        platform,
        Arc::new(Mutex::new(OwnVoice::default())),
        Arc::new(|| 1000.0),
    );
    s.start(Direction::Listen, plan(Direction::Listen));
    s.start(Direction::Speak, plan(Direction::Speak));
    events.wait(Direction::Listen, "speaking", 1);
    events.wait(Direction::Speak, "speaking", 1);
    assert_eq!(idle.update(&speaking(), s.running(Direction::Speak)), None);
    assert_eq!(idle.names(), None, "the Speak run has the cable");

    // "Nói" switched off: Listen goes on reading, your own voice goes into the cable
    stop(&s, &events, Direction::Speak, 1);
    settle(|| !s.running(Direction::Speak));
    assert!(s.running(Direction::Listen));
    let off = Speaking {
        enabled: false,
        ..speaking()
    };
    assert_eq!(idle.update(&off, s.running(Direction::Speak)), None);
    assert_eq!(idle.names(), Some((MIC, CABLE_IN)));
    let heard = events.count(Direction::Listen, "speaking");
    events.wait(Direction::Listen, "speaking", heard + 2);
    assert_eq!(events.count(Direction::Listen, "stopped"), 0);
    assert_eq!(events.count(Direction::Listen, "started"), 1);

    // switched on again: it takes the cable over, a run of its own, from its first sentence
    idle.close();
    s.start(Direction::Speak, plan(Direction::Speak));
    events.wait(Direction::Speak, "started", 2);
    assert_eq!(idle.update(&speaking(), s.running(Direction::Speak)), None);
    assert_eq!(idle.names(), None);
    let said = events.count(Direction::Speak, "speaking");
    events.wait(Direction::Speak, "speaking", said + 1);
    assert_eq!(spoken(&events.of(Direction::Speak))[said], "Sentence 1.");

    // "Nghe" switched off: Speak goes on
    stop(&s, &events, Direction::Listen, 1);
    assert!(s.running(Direction::Speak));
    let said = events.count(Direction::Speak, "speaking");
    events.wait(Direction::Speak, "speaking", said + 1);
    assert_eq!(events.count(Direction::Speak, "stopped"), 1);
    stop(&s, &events, Direction::Speak, 2);
    assert_eq!(events.count(Direction::Listen, "started"), 1);
    let errors: Vec<Event> = [Direction::Listen, Direction::Speak]
        .into_iter()
        .flat_map(|d| events.of(d))
        .filter(|e| e.kind() == "error")
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn language_key_while_speaking() {
    let en: Vec<Value> = vec![sentence("Xin chào.", "Hello.")];
    let ja: Vec<Value> = vec![sentence("Cảm ơn.", "ありがとう。")];
    let (s, events, targets, _) = session(HashMap::from([("en", en), ("ja", ja)]));
    let p = plan(Direction::Speak);
    let live = p.live.clone();
    s.start(Direction::Speak, p);
    events.wait(Direction::Speak, "speaking", 1);

    let picked =
        pick_speak_lang(&speaking(), s.running(Direction::Speak), "ja", "Ctrl+Alt+2").unwrap();
    assert_eq!(picked.switch, LangSwitch::Live);
    // what the app does with it: the running direction's languages
    live.lock().unwrap().langs = Some(("vi".into(), "ja".into()));

    events.wait(Direction::Speak, "target", 1);
    events.wait(Direction::Speak, "speaking", 2);
    stop(&s, &events, Direction::Speak, 1);
    let evs = events.of(Direction::Speak);
    assert!(
        evs.contains(&Event::Target("vi".into(), "ja".into())),
        "{evs:?}"
    );
    assert_eq!(spoken(&evs), ["Hello.", "ありがとう。"]);
    assert_eq!(*targets.lock().unwrap(), ["en", "ja"]);
    assert_eq!(
        events.count(Direction::Speak, "started"),
        1,
        "not restarted"
    );
    assert_eq!(events.count(Direction::Speak, "stopped"), 1);
}
