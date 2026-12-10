//! The main window's session (`mt_desktop::live`) against fake Soniox STT and TTS servers on 127.0.0.1 and the
//! platform fakes: no real device, no real key, no setting of this machine changed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use mt_core::events::{Direction, Event};
use mt_core::settings::Settings;
use mt_desktop::live::{Change, Deps, Live, LiveStatus, Ops};
use mt_desktop::options::{Mode, Options};
use mt_desktop::runner::{NO_KEY, ReplayRunner, SessionRunner};
use mt_desktop::watch::{Watch, classify};
use mt_dsp::OwnVoice;
use mt_engine::session::{Clock, Platform};
use mt_engine::soniox::client::Server;
use mt_engine::soniox::tts::TtsServer;
use mt_platform::fake::{FakeAudio, FakeRouter, FakeVirtualMic, FakeVolume};
use mt_platform::{
    AppVolume, AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const KEY: &str = "sk-fictional-live-0000";
const WAIT: Duration = Duration::from_secs(20);
const SPEAKERS: &str = "Speakers (Fictional Audio)";
const MIC: &str = "Microphone (Fictional Audio)";
const CABLE_OUT: &str = "CABLE Output (VB-Audio Virtual Cable)";
const CABLE_IN: &str = "CABLE Input (VB-Audio Virtual Cable)";
const CABLE_A_OUT: &str = "CABLE-A Output (VB-Audio Cable A)";
const CABLE_A_IN: &str = "CABLE-A Input (VB-Audio Cable A)";
const TEAMS_PID: u32 = 4242;

fn devices() -> Devices {
    Devices {
        mic: vec![MIC.into(), CABLE_OUT.into(), CABLE_A_OUT.into()],
        loopback: vec![format!("{SPEAKERS} [Loopback]")],
        out: vec![SPEAKERS.into(), CABLE_IN.into(), CABLE_A_IN.into()],
    }
}

// ---- fake Soniox

#[derive(Clone, Copy, PartialEq)]
enum Stt {
    /// Words after the first second of audio, then the connection stays open.
    Talks,
    /// `error_code` 401 right after the config, as Soniox refuses a key.
    RefusesKey,
    /// The connection drops after the config.
    Drops,
}

#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<Value>>>);

async fn stt_connection(tcp: tokio::net::TcpStream, how: Stt, seen: Seen) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let Some(Ok(Message::Text(config))) = ws.next().await else {
        return;
    };
    seen.0
        .lock()
        .unwrap()
        .push(serde_json::from_str(&config).unwrap_or(Value::Null));
    match how {
        Stt::RefusesKey => {
            let m = json!({"error_code": 401, "error_type": "unauthenticated",
                "error_message": "Invalid API key."});
            let _ = ws.send(Message::text(m.to_string())).await;
            let _ = ws.close(None).await;
        }
        Stt::Drops => drop(ws),
        Stt::Talks => {
            let (mut n, mut sent) = (0usize, false);
            while let Some(Ok(msg)) = ws.next().await {
                match msg {
                    Message::Text(t) if t.is_empty() => break,
                    Message::Binary(b) => {
                        n += b.len();
                        if n > 32000 && !sent {
                            sent = true;
                            let tok = |text: &str, status: &str| json!({"text": text, "is_final": true, "translation_status": status});
                            let m = json!({"tokens": [tok("Hello.", "original"), tok("Xin chào.", "translation"),
                                {"text": "<end>", "is_final": true}]});
                            let _ = ws.send(Message::text(m.to_string())).await;
                        }
                    }
                    _ => {}
                }
            }
            let finished = json!({"tokens": [], "finished": true}).to_string();
            let _ = ws.send(Message::text(finished)).await;
        }
    }
}

/// 200 ms of 24 kHz audio per stream (`mock_test.soniox_tts`).
async fn tts_connection(tcp: tokio::net::TcpStream) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let pcm = "AQA".repeat(3200); // base64 of [1, 0] repeated: 4800 frames
    loop {
        let cfg = loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => break serde_json::from_str::<Value>(&t).ok(),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            }
        };
        let Some(cfg) = cfg else { return };
        if cfg["keep_alive"] == true {
            continue;
        }
        let _ = ws.next().await; // the text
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

fn servers(how: Stt) -> (Server, TtsServer, Seen) {
    let seen = Seen::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = seen.clone();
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
                tokio::spawn(stt_connection(tcp, how, s.clone()));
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
        seen,
    )
}

// ---- the platform: the fakes, with a capture that never runs dry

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
    live: Live,
    volume: FakeVolume,
    speakers: FakeRouter,
    mics: FakeRouter,
    events: Arc<Mutex<Vec<(Direction, Event)>>>,
    statuses: Arc<Mutex<Vec<LiveStatus>>>,
    seen: Seen,
}

impl Rig {
    fn wait(&self, what: &str, done: impl Fn(&Rig) -> bool) {
        let until = Instant::now() + WAIT;
        while !done(self) {
            assert!(Instant::now() < until, "timed out: {what}");
            self.live.tick();
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn count(&self, dir: Direction, kind: &str) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(d, e)| *d == dir && e.kind() == kind)
            .count()
    }

    fn teams_volume(&self) -> f64 {
        self.volume.volume_of(TEAMS_PID).unwrap()
    }
}

fn rig(how: Stt, settings: Settings, key: Option<&str>) -> Rig {
    rig_with(how, settings, key, &[SPEAKERS, CABLE_IN, CABLE_A_IN])
}

/// `outputs`: the devices the apps' speakers can be moved to.
fn rig_with(how: Stt, settings: Settings, key: Option<&str>, outputs: &[&str]) -> Rig {
    let (stt, tts, seen) = servers(how);
    let audio = FakeAudio::new(devices());
    audio.set_running_apps(&["ms-teams.exe"]);
    let audio = Paced(audio);
    let volume = FakeVolume::new(std::process::id());
    volume.add_session(TEAMS_PID, "ms-teams.exe", SPEAKERS, 1.0, 0.0);
    let shared: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(volume.clone()));
    let platform = Platform::new(Arc::new(audio.clone()), shared.clone(), Arc::new(|| None));
    let speakers = FakeRouter::new(outputs, "mt-desktop.exe", None);
    speakers.run_app("chrome.exe", SPEAKERS, true);
    let mics = FakeRouter::new(&[MIC, CABLE_OUT], "mt-desktop.exe", Some(&["ms-teams.exe"]));
    mics.run_app("ms-teams.exe", MIC, false);
    let start = Instant::now();
    let clock: Clock = Arc::new(move || start.elapsed().as_secs_f64());
    let own = Arc::new(Mutex::new(OwnVoice::default()));
    let ops = Ops::new(
        platform.clone(),
        shared,
        Box::new(speakers.clone()),
        Box::new(mics.clone()),
        Arc::new(FakeVirtualMic::new(&[
            (CABLE_IN, CABLE_OUT),
            (CABLE_A_IN, CABLE_A_OUT),
        ])),
        own.clone(),
        clock.clone(),
    );
    let key = key.map(str::to_string);
    let deps = Deps {
        mode: "real",
        audio: Arc::new(audio),
        runner: Box::new(SessionRunner::new(stt, tts, platform, clock.clone())),
        ops: Some(ops),
        own,
        key: Arc::new(move || key.clone()),
        key_down: Arc::new(|_| false),
        clock,
        settings,
    };
    let events: Arc<Mutex<Vec<(Direction, Event)>>> = Arc::default();
    let statuses: Arc<Mutex<Vec<LiveStatus>>> = Arc::default();
    let (e, s) = (events.clone(), statuses.clone());
    let live = Live::new(
        deps,
        Arc::new(move |d, ev| e.lock().unwrap().push((d, ev))),
        Arc::new(move |st| s.lock().unwrap().push(st)),
    );
    Rig {
        live,
        volume,
        speakers,
        mics,
        events,
        statuses,
        seen,
    }
}

/// Listen on all system audio, the meeting turned down to half while translating.
fn listen_only() -> Settings {
    let mut s = Settings::default();
    s.listen.enabled = true;
    s.listen.src = "en".into();
    s.listen.dst = "vi".into();
    s.original_volume = 0.5;
    s.duck_only = false;
    s.speak.enabled = false;
    s.speak.voice_out = "none".into();
    s
}

fn change(dir: &str, key: &str, value: Value) -> Change {
    Change {
        dir: dir.into(),
        key: key.into(),
        value,
    }
}

// ---- AC-001

#[test]
fn devices_list_the_sources_and_mics() {
    let mut s = Settings::default();
    s.speak.voice_out = "CABLE Input".into();
    let r = rig(Stt::Talks, s, Some(KEY));
    let d = r.live.devices().unwrap();
    let values: Vec<&str> = d.sources.iter().map(|c| c.value.as_str()).collect();
    // the cable Speak plays into is not offered to Listen: the meeting would hear itself
    assert_eq!(
        values,
        [
            "system",
            "app:ms-teams.exe",
            &format!("cable:{CABLE_A_OUT}")
        ]
    );
    assert_eq!(d.sources[1].label, "Ứng dụng: Microsoft Teams");
    assert_eq!(d.sources[2].label, format!("Cable: {CABLE_A_OUT}"));
    let mics: Vec<&str> = d.mics.iter().map(|c| c.value.as_str()).collect();
    assert_eq!(mics, ["", MIC, CABLE_OUT, CABLE_A_OUT]);
    assert_eq!(d.mics[0].label, "Mặc định của Windows");
    assert!(d.voice_out_found);
    let cfg = r.live.config();
    assert_eq!(cfg.listen.source, "system");
    assert_eq!(cfg.speak.mode, "always");
    assert_eq!(cfg.ptt_label, "Ctrl phải");
    r.live.shutdown();
}

// ---- AC-002, AC-003

#[test]
fn start_runs_the_enabled_direction_and_stop_puts_the_volume_back() {
    let r = rig(Stt::Talks, listen_only(), Some(KEY));
    let started = r.live.start().unwrap();
    assert!(started.active && !started.paused);
    assert_eq!(started.listen, "starting");
    assert_eq!(started.speak, "off", "Speak is switched off");
    assert_eq!(r.teams_volume(), 0.5, "the meeting is turned down at Start");
    r.wait("listen started", |r| r.live.status().listen == "on");
    r.wait("a translation", |r| r.count(Direction::Listen, "dst") > 0);
    let config = r.seen.0.lock().unwrap()[0].clone();
    assert_eq!(config["api_key"], Value::Null, "the key goes in the header");
    assert!(config.to_string().contains("\"vi\""), "{config}");
    assert_eq!(r.count(Direction::Speak, "started"), 0);

    let stopped = r.live.stop();
    assert!(!stopped.active);
    assert_eq!((stopped.listen, stopped.speak), ("off", "off"));
    assert_eq!(r.teams_volume(), 1.0, "Stop puts the meeting's volume back");
    assert!(r.count(Direction::Listen, "stopped") >= 1);
    assert!(stopped.elapsed_s > 0.0);
    r.live.shutdown();
}

#[test]
fn start_without_a_key_or_a_direction_says_why() {
    let r = rig(Stt::Talks, listen_only(), None);
    assert_eq!(r.live.start().unwrap_err(), NO_KEY);
    assert!(!r.live.status().active);
    assert_eq!(r.teams_volume(), 1.0);

    let mut none = listen_only();
    none.listen.enabled = false;
    let r = rig(Stt::Talks, none, Some(KEY));
    assert!(r.live.start().unwrap_err().contains("ít nhất một chiều"));
    r.live.shutdown();
}

// ---- AC-003 (routing), AC-005

#[test]
fn stop_and_quit_put_the_apps_devices_back() {
    let mut s = listen_only();
    s.listen.source = format!("cable:{CABLE_A_OUT}");
    s.speak.enabled = true;
    s.speak.mode = "always".into();
    s.speak.voice_out = "CABLE Input".into();
    let r = rig(Stt::Talks, s, Some(KEY));
    r.live.start().unwrap();
    assert_eq!(
        r.speakers.device_of("chrome.exe").as_deref(),
        Some(CABLE_A_IN)
    );
    assert_eq!(r.mics.device_of("ms-teams.exe").as_deref(), Some(CABLE_OUT));
    r.live.stop();
    assert_eq!(
        r.speakers.device_of("chrome.exe").as_deref(),
        Some(SPEAKERS)
    );
    assert_eq!(r.mics.device_of("ms-teams.exe").as_deref(), Some(MIC));

    // closed while running: everything back before the session ends, and nothing starts after
    r.live.start().unwrap();
    assert_eq!(r.mics.device_of("ms-teams.exe").as_deref(), Some(CABLE_OUT));
    r.live.shutdown();
    assert_eq!(
        r.speakers.device_of("chrome.exe").as_deref(),
        Some(SPEAKERS)
    );
    assert_eq!(r.mics.device_of("ms-teams.exe").as_deref(), Some(MIC));
    assert!(!r.live.status().active);
    assert!(r.count(Direction::Speak, "stopped") >= 2);
    let after = r.live.start().unwrap();
    assert!(!after.active, "nothing runs after quit");
}

#[test]
fn quitting_while_translating_puts_the_volume_back() {
    let r = rig(Stt::Talks, listen_only(), Some(KEY));
    r.live.start().unwrap();
    r.wait("listen started", |r| r.live.status().listen == "on");
    assert_eq!(r.teams_volume(), 0.5);
    r.live.shutdown();
    assert_eq!(r.teams_volume(), 1.0);
    assert!(r.count(Direction::Listen, "stopped") >= 1, "the run ended");
}

// ---- AC-004, AC-010

#[test]
fn a_refused_key_stops_everything_and_says_so() {
    let r = rig(Stt::RefusesKey, listen_only(), Some(KEY));
    r.live.start().unwrap();
    r.wait("the key refused", |r| {
        r.live.status().error.is_some_and(|e| e.kind == "key")
    });
    r.wait("stopped", |r| !r.live.status().active);
    let st = r.live.status();
    assert_eq!(st.listen, "error");
    assert_eq!(st.error.as_ref().unwrap().dir, "listen");
    assert_eq!(r.teams_volume(), 1.0, "the volume is put back");
    // the key reaches nothing the window or the log gets
    for s in r.statuses.lock().unwrap().iter() {
        assert!(!format!("{s:?}").contains(KEY));
    }
    for (_, e) in r.events.lock().unwrap().iter() {
        assert!(!format!("{e:?}").contains(KEY));
    }
    let dismissed = r.live.dismiss();
    assert!(dismissed.error.is_none() && dismissed.listen == "off");
    r.live.shutdown();
}

// ---- AC-009

#[test]
fn a_lost_connection_is_an_error_of_its_direction() {
    let r = rig(Stt::Drops, listen_only(), Some(KEY));
    r.live.start().unwrap();
    r.wait("an error", |r| r.live.status().error.is_some());
    let st = r.live.status();
    let e = st.error.unwrap();
    assert_ne!(e.kind, "key");
    assert_eq!(e.dir, "listen");
    assert!(st.active, "not a key: the session is not stopped for it");
    r.live.shutdown();
}

#[test]
fn engine_errors_are_classified() {
    for key in [
        "Soniox STT 401 unauthenticated: Invalid API key.",
        "HTTP error: 401 Unauthorized",
        "Soniox từ chối API key (401). Key có thể đã hết hạn.",
        "Soniox TTS 403 forbidden: None",
    ] {
        assert_eq!(classify(key), "key", "{key}");
    }
    for lost in [
        "cannot connect to Soniox STT: Connection refused (os error 10061)",
        "received 1006 (abnormal closure); then sent 1006 (abnormal closure)",
        "timed out during opening handshake",
    ] {
        assert_eq!(classify(lost), "connection", "{lost}");
    }
    assert_eq!(classify("Soniox STT 500 internal: oops 4010"), "other");
}

// ---- AC-006

#[test]
fn languages_change_while_running_without_a_restart() {
    let r = rig(Stt::Talks, listen_only(), Some(KEY));
    r.live.start().unwrap();
    r.wait("listen started", |r| r.live.status().listen == "on");
    let cfg = r
        .live
        .set(&change("listen", "dst", Value::from("ja")))
        .unwrap();
    assert_eq!(cfg.listen.dst, "ja");
    r.wait("a connection in the new languages", |r| {
        r.seen
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.to_string().contains("\"ja\""))
    });
    assert_eq!(r.count(Direction::Listen, "started"), 1, "not restarted");
    assert_eq!(r.count(Direction::Listen, "stopped"), 0);
    assert!(
        r.live
            .set(&change("listen", "dst", Value::from(3)))
            .is_err()
    );
    assert!(
        r.live
            .set(&change("both", "dst", Value::from("ja")))
            .is_err()
    );
    r.live.shutdown();
}

// ---- AC-007

#[test]
fn a_direction_switched_on_while_running_starts_and_pause_resumes() {
    let r = rig(Stt::Talks, listen_only(), Some(KEY));
    r.live.start().unwrap();
    r.wait("listen started", |r| r.live.status().listen == "on");
    r.live
        .set(&change("speak", "enabled", Value::Bool(true)))
        .unwrap();
    r.wait("speak started", |r| {
        r.count(Direction::Speak, "started") == 1
    });
    r.live
        .set(&change("speak", "enabled", Value::Bool(false)))
        .unwrap();
    r.wait("speak stopped", |r| {
        r.count(Direction::Speak, "stopped") == 1
    });
    assert_eq!(r.live.status().speak, "off");

    let paused = r.live.pause().unwrap();
    assert!(paused.paused && !paused.active);
    assert_eq!(paused.listen, "off");
    assert_eq!(r.teams_volume(), 1.0, "paused: the meeting at full volume");
    r.wait("listen stopped", |r| {
        r.count(Direction::Listen, "stopped") == 1
    });
    let resumed = r.live.pause().unwrap();
    assert!(resumed.active && !resumed.paused);
    assert!(
        resumed.elapsed_s >= paused.elapsed_s,
        "the timer goes on from the pause"
    );
    assert_eq!(r.teams_volume(), 0.5);
    r.wait("listen again", |r| {
        r.count(Direction::Listen, "started") == 2
    });
    r.live.stop();
    assert!(r.live.pause().is_err(), "nothing to pause");
    r.live.shutdown();
}

// ---- AC-008

#[test]
fn silence_shows_the_hint_until_sound_is_back() {
    let mut w = Watch::new();
    w.starting(Direction::Listen, 100.0);
    w.event(Direction::Listen, &Event::Started("en→vi".into()), 100.0);
    w.event(Direction::Listen, &Event::Level(0.05), 105.0);
    assert!(!w.tick(111.9));
    assert!(w.tick(112.1));
    assert!(w.quiet[0] && !w.quiet[1]);
    assert!(!w.tick(113.0), "said once");
    assert!(w.event(Direction::Listen, &Event::Level(0.5), 114.0));
    assert!(!w.quiet[0]);
}

#[test]
fn the_replay_runs_through_the_same_window_state() {
    let dir = std::env::temp_dir().join(format!("mt-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("quiet.jsonl");
    std::fs::write(
        &log,
        "{\"t\": 0.0, \"kind\": \"started\", \"text\": \"auto→vi\"}\n\
         {\"t\": 0.01, \"kind\": \"level\", \"text\": 0.05}\n\
         {\"t\": 60.0, \"kind\": \"level\", \"text\": 0.05}\n",
    )
    .unwrap();
    let opts = Options {
        mode: Mode::Replay,
        speed: 1.0,
        listen: Some(log),
        speak: Some(dir.join("none.jsonl")),
        log_dir: None,
        first_run: false,
    };
    std::fs::write(dir.join("none.jsonl"), "").unwrap();
    let now = Arc::new(Mutex::new(0.0));
    let n = now.clone();
    let mut settings = Settings::default();
    settings.listen.source = "app:ms-teams.exe".into();
    let audio = FakeAudio::new(devices());
    let live = Live::new(
        Deps {
            mode: "replay",
            audio: Arc::new(audio),
            runner: Box::new(ReplayRunner::new(opts)),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| None),
            key_down: Arc::new(|_| false),
            clock: Arc::new(move || *n.lock().unwrap()),
            settings,
        },
        Arc::new(|_, _| {}),
        Arc::new(|_| {}),
    );
    let started = live.start().expect("the replay needs no key");
    assert_eq!(started.mode, "replay");
    let until = Instant::now() + WAIT;
    while live.status().listen != "on" {
        assert!(Instant::now() < until, "replay started");
        thread::sleep(Duration::from_millis(5));
    }
    *now.lock().unwrap() = 13.0;
    live.tick();
    let quiet = live.status().no_audio.expect("the silence hint");
    assert_eq!(quiet.dir, "listen");
    assert_eq!(
        quiet.text,
        "Microsoft Teams chưa phát tiếng nào trong 12 giây. Kiểm tra cuộc họp đang có tiếng, hoặc đổi nguồn."
    );
    live.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_status_sent_counts_once() {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let live = Live::new(
        Deps {
            mode: "replay",
            audio: Arc::new(FakeAudio::new(devices())),
            runner: Box::new(ReplayRunner::new(Options {
                mode: Mode::Replay,
                speed: 1.0,
                listen: None,
                speak: None,
                log_dir: None,
                first_run: false,
            })),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| None),
            key_down: Arc::new(|_| false),
            clock: Arc::new(|| 0.0),
            settings: Settings::default(),
        },
        Arc::new(|_, _| {}),
        Arc::new(move |_| {
            c.fetch_add(1, Ordering::SeqCst);
        }),
    );
    live.dismiss();
    live.dismiss();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "an unchanged status is not sent again"
    );
    live.shutdown();
}

// ---- replay, restarts, notes and silence of both directions

/// A replay of `listen` (JSONL lines), Speak's log empty, on the real clock.
fn replay_live(dir: &std::path::Path, listen: &str, statuses: Arc<Mutex<Vec<LiveStatus>>>) -> Live {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("listen.jsonl"), listen).unwrap();
    std::fs::write(dir.join("speak.jsonl"), "").unwrap();
    let start = Instant::now();
    Live::new(
        Deps {
            mode: "replay",
            audio: Arc::new(FakeAudio::new(devices())),
            runner: Box::new(ReplayRunner::new(Options {
                mode: Mode::Replay,
                speed: 1.0,
                listen: Some(dir.join("listen.jsonl")),
                speak: Some(dir.join("speak.jsonl")),
                log_dir: None,
                first_run: false,
            })),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| None),
            key_down: Arc::new(|_| false),
            clock: Arc::new(move || start.elapsed().as_secs_f64()),
            settings: Settings::default(),
        },
        Arc::new(|_, _| {}),
        Arc::new(move |st| statuses.lock().unwrap().push(st)),
    )
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("mt-live-{name}-{}", std::process::id()))
}

fn wait_for(what: &str, live: &Live, done: impl Fn(&LiveStatus) -> bool) {
    let until = Instant::now() + WAIT;
    while !done(&live.status()) {
        assert!(
            Instant::now() < until,
            "timed out: {what}: {:?}",
            live.status()
        );
        live.tick();
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn stopping_a_replay_while_its_events_flow_returns() {
    let dir = temp("busy");
    let mut log = String::from("{\"t\": 0.0, \"kind\": \"started\", \"text\": \"auto→vi\"}\n");
    for i in 1..20000 {
        log += &format!(
            "{{\"t\": {:?}, \"kind\": \"level\", \"text\": 0.5}}\n",
            f64::from(i) * 0.0001
        );
    }
    let live = replay_live(&dir, &log, Arc::default());
    for _ in 0..20 {
        live.start().unwrap();
        wait_for("listen on", &live, |s| s.listen == "on");
        thread::sleep(Duration::from_millis(30));
        let (tx, rx) = std::sync::mpsc::channel();
        let l = live.clone();
        thread::spawn(move || tx.send(l.stop()).unwrap());
        let stopped = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("Stop returns while the replay's events arrive");
        assert!(!stopped.active);
    }
    live.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_replaced_runs_late_stopped_keeps_the_new_run_and_its_silence_hint() {
    let mut w = Watch::new();
    w.starting(Direction::Listen, 0.0);
    w.event(Direction::Listen, &Event::Started("en→vi".into()), 0.1);
    // the source changes: the old run is replaced, and says `stopped` after the new one started
    w.starting(Direction::Listen, 1.0);
    assert!(!w.event(Direction::Listen, &Event::Stopped, 1.1));
    assert_eq!(w.state[0], "starting");
    w.event(Direction::Listen, &Event::Started("en→vi".into()), 1.2);
    w.event(Direction::Listen, &Event::Level(0.05), 2.0);
    assert!(w.tick(13.5), "the new run's silence is still watched");
    assert!(w.quiet[0]);
    // a run's own stop still counts
    assert!(w.event(Direction::Listen, &Event::Stopped, 14.0));
    assert_eq!(w.state[0], "off");
}

#[test]
fn another_mic_restarts_speak() {
    let mut s = listen_only();
    s.listen.enabled = false;
    s.speak.enabled = true;
    s.speak.mode = "always".into();
    let r = rig(Stt::Talks, s, Some(KEY));
    r.live.start().unwrap();
    r.wait("speak started", |r| {
        r.count(Direction::Speak, "started") == 1
    });
    r.live
        .set(&change("speak", "device", Value::from(MIC)))
        .unwrap();
    r.wait("speak on the new mic", |r| {
        r.count(Direction::Speak, "started") == 2
    });
    r.wait("speak on", |r| r.live.status().speak == "on");
    r.live.shutdown();
}

#[test]
fn a_replay_that_cannot_start_says_why() {
    let dir = temp("missing");
    let opts = |mode| Options {
        mode,
        speed: 1.0,
        listen: Some(dir.join("nowhere.jsonl")),
        speak: None,
        log_dir: None,
        first_run: false,
    };
    let mut both = Settings::default();
    both.speak.enabled = true;
    let make = |mode| {
        Live::new(
            Deps {
                mode: "replay",
                audio: Arc::new(FakeAudio::new(devices())),
                runner: Box::new(ReplayRunner::new(opts(mode))),
                ops: None,
                own: Arc::default(),
                key: Arc::new(|| None),
                key_down: Arc::new(|_| false),
                clock: Arc::new(|| 0.0),
                settings: both.clone(),
            },
            Arc::new(|_, _| {}),
            Arc::new(|_| {}),
        )
    };
    let live = make(Mode::Replay);
    let st = live.start().unwrap();
    let e = st.error.expect("the failure is shown");
    assert_eq!((e.kind, e.dir), ("other", "listen"), "read once, said once");
    assert!(e.text.contains("nowhere.jsonl"), "{}", e.text);
    assert_eq!(st.listen, "error");
    live.tick();
    let after = live.status();
    assert!(!after.active, "nothing plays: the run ends");
    assert_eq!(after.error.unwrap().dir, "listen");
    live.shutdown();

    let elsewhere = make(Mode::Real);
    assert!(elsewhere.start().unwrap_err().contains("Windows"));
    elsewhere.shutdown();
}

#[test]
fn a_replay_at_its_end_stops_the_window() {
    let dir = temp("end");
    let log = "{\"t\": 0.0, \"kind\": \"started\", \"text\": \"auto→vi\"}\n\
               {\"t\": 0.05, \"kind\": \"level\", \"text\": 0.5}\n";
    let live = replay_live(&dir, log, Arc::default());
    live.start().unwrap();
    wait_for("the window back to idle", &live, |s| !s.active);
    assert_eq!(live.status().listen, "off");
    live.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn statuses_sent_carry_a_growing_number() {
    let dir = temp("seq");
    let log = "{\"t\": 0.0, \"kind\": \"started\", \"text\": \"auto→vi\"}\n\
               {\"t\": 5.0, \"kind\": \"level\", \"text\": 0.5}\n";
    let statuses: Arc<Mutex<Vec<LiveStatus>>> = Arc::default();
    let live = replay_live(&dir, log, statuses.clone());
    live.start().unwrap();
    wait_for("listen on", &live, |s| s.listen == "on");
    let stopped = live.stop();
    let sent = statuses.lock().unwrap().clone();
    assert!(sent.len() >= 3);
    assert!(sent.windows(2).all(|w| w[0].seq < w[1].seq), "{sent:?}");
    assert_eq!(
        stopped.seq,
        sent.last().unwrap().seq,
        "an answer carries the number of the last status sent"
    );
    live.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failure_to_route_is_not_hidden_by_a_route_that_worked() {
    let mut s = listen_only();
    s.listen.source = format!("cable:{CABLE_A_OUT}");
    s.speak.enabled = true;
    s.speak.mode = "always".into();
    s.speak.voice_out = "CABLE Input".into();
    // the apps cannot be moved to cable A: its playback end is missing
    let r = rig_with(Stt::Talks, s, Some(KEY), &[SPEAKERS, CABLE_IN]);
    r.live.start().unwrap();
    assert_eq!(
        r.mics.device_of("ms-teams.exe").as_deref(),
        Some(CABLE_OUT),
        "the mic route worked"
    );
    let note = r.live.status().note.expect("a note");
    assert!(note.error, "{note:?}");
    r.live.shutdown();
}

#[test]
fn both_silence_hints_show_at_once() {
    let mut w = Watch::new();
    for d in [Direction::Listen, Direction::Speak] {
        w.starting(d, 0.0);
        w.event(d, &Event::Started("x→y".into()), 0.0);
    }
    assert!(w.tick(12.5));
    assert_eq!(w.quiet, [true, true]);

    let dir = temp("both");
    let mut log = String::from("{\"t\": 0.0, \"kind\": \"started\", \"text\": \"auto→vi\"}\n");
    log += "{\"t\": 30.0, \"kind\": \"level\", \"text\": 0.05}\n";
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.jsonl"), &log).unwrap();
    std::fs::write(
        dir.join("speak.jsonl"),
        "{\"t\": 0.0, \"kind\": \"started\", \"text\": \"vi→en\"}\n{\"t\": 30.0, \"kind\": \"level\", \"text\": 0.05}\n",
    )
    .unwrap();
    let now = Arc::new(Mutex::new(0.0));
    let n = now.clone();
    let mut settings = Settings::default();
    settings.speak.enabled = true;
    let live = Live::new(
        Deps {
            mode: "replay",
            audio: Arc::new(FakeAudio::new(devices())),
            runner: Box::new(ReplayRunner::new(Options {
                mode: Mode::Replay,
                speed: 1.0,
                listen: Some(dir.join("listen.jsonl")),
                speak: Some(dir.join("speak.jsonl")),
                log_dir: None,
                first_run: false,
            })),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| None),
            key_down: Arc::new(|_| false),
            clock: Arc::new(move || *n.lock().unwrap()),
            settings,
        },
        Arc::new(|_, _| {}),
        Arc::new(|_| {}),
    );
    live.start().unwrap();
    wait_for("both on", &live, |s| s.listen == "on" && s.speak == "on");
    *now.lock().unwrap() = 13.0;
    live.tick();
    let st = live.status();
    assert_eq!(st.no_audio.expect("Listen's hint").dir, "listen");
    assert_eq!(st.no_signal.expect("Speak's hint").dir, "speak");
    live.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_an_error_that_is_not_the_key_keeps_translating() {
    let r = rig(Stt::Drops, listen_only(), Some(KEY));
    r.live.start().unwrap();
    r.wait("an error", |r| r.live.status().error.is_some());
    let closed = r.live.dismiss();
    assert!(closed.error.is_none());
    for _ in 0..10 {
        r.live.tick();
    }
    assert!(
        r.live.status().active,
        "Đóng puts the alert away, not the session"
    );
    assert_eq!(r.teams_volume(), 0.5);
    r.live.shutdown();
}

#[test]
fn switching_directions_as_a_replay_ends_returns() {
    let dir = temp("ending");
    let log = "{\"t\": 0.0, \"kind\": \"started\", \"text\": \"auto→vi\"}\n\
               {\"t\": 0.3, \"kind\": \"level\", \"text\": 0.5}\n";
    let live = replay_live(&dir, log, Arc::default());
    live.start().unwrap();
    let until = Instant::now() + WAIT;
    let mut on = true;
    while live.status().active {
        assert!(Instant::now() < until, "the replay ends");
        let (tx, rx) = std::sync::mpsc::channel();
        let l = live.clone();
        thread::spawn(move || {
            let _ = tx.send(l.set(&change("speak", "enabled", Value::Bool(on))));
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("a change returns while the replay ends")
            .unwrap();
        on = !on;
        live.tick();
    }
    live.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
