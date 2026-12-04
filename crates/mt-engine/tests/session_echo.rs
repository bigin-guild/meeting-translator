//! The echo guard between the two directions of `Session` (`mt/session.py` `_run`'s `on_tokens`, `echo_check` and
//! the guard fed from the Listen run's events): the Speak run does not read into the meeting what the Listen run just
//! heard, says `span` for its words, and tests/app_test.py's `test_transcript_speakers_and_echo` with the session's
//! guard. Fake Soniox servers on 127.0.0.1 and the platform fakes; no real device.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::{Direction, Event};
use mt_core::transcript::{Clock as TranscriptClock, EntryIds, LocalTime, Transcript};
use mt_engine::session::{Audio, OnEvent, Plan, Platform, Session};
use mt_engine::soniox::client::{Chunk, Server};
use mt_engine::soniox::tts::TtsServer;
use mt_platform::fake::{FakeAudio, FakeVolume};
use mt_platform::{AppVolume, Devices};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);
/// The session's clock stands still here: the audio times Soniox gives are then known to the test.
const NOW: f64 = 1000.0;
/// 100 ms of audio per chunk.
const CHUNK: usize = 3200;

/// When a word said `ms` into a run was captured: the run's first sample came one chunk before the clock's time.
fn at(ms: f64) -> f64 {
    NOW - CHUNK as f64 / 32000.0 + ms / 1000.0
}

// ---- fake Soniox servers

/// What a connection says, by its target language: these messages, 0.6 s apart, once audio came.
type Scripts = HashMap<&'static str, Vec<Value>>;

fn tok(text: &str, status: &str, ms: Option<(u64, u64)>) -> Value {
    let mut t = json!({"text": text, "is_final": true, "translation_status": status});
    if let Some((a, b)) = ms {
        t["start_ms"] = json!(a);
        t["end_ms"] = json!(b);
    }
    t
}

fn end() -> Value {
    json!({"text": "<end>", "is_final": true})
}

async fn stt_connection(tcp: tokio::net::TcpStream, scripts: Arc<Scripts>) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let Some(Ok(Message::Text(cfg))) = ws.next().await else {
        return;
    };
    let cfg: Value = serde_json::from_str(&cfg).unwrap_or_default();
    let dst = cfg["translation"]["target_language"].as_str().unwrap_or("");
    let script = scripts.get(dst).cloned().unwrap_or_default();
    let mut sent = false;
    while let Some(Ok(msg)) = ws.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(_) if !sent => {
                sent = true;
                for tokens in &script {
                    let m = json!({"tokens": tokens}).to_string();
                    let _ = ws.send(Message::text(m)).await;
                    tokio::time::sleep(Duration::from_millis(600)).await;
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

/// Both fake servers on a runtime of their own, for the test's lifetime.
fn servers(scripts: Scripts) -> (Server, TtsServer) {
    let (tx, rx) = std::sync::mpsc::channel();
    let scripts = Arc::new(scripts);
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
                tokio::spawn(stt_connection(tcp, scripts.clone()));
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

fn texts(evs: &[Event], kind: &str) -> Vec<String> {
    evs.iter()
        .filter(|e| e.kind() == kind)
        .filter_map(|e| match e {
            Event::Speaking(t) | Event::Echo(t) | Event::Error(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

// ---- the session

fn devices() -> Devices {
    Devices {
        mic: vec!["Microphone (Fictional Audio)".into()],
        loopback: vec![],
        out: vec!["Speakers (Fictional Audio)".into()],
    }
}

/// Silence for ever, a chunk every 20 ms.
fn silence() -> Audio {
    Box::pin(stream::iter(0..).then(|_: u64| async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(Chunk::Audio(vec![0; CHUNK]))
    }))
}

fn session(scripts: Scripts) -> (Session, Events) {
    let (stt, tts) = servers(scripts);
    let audio = FakeAudio::new(devices());
    let volume: Arc<Mutex<dyn AppVolume>> =
        Arc::new(Mutex::new(FakeVolume::new(std::process::id())));
    let platform = Platform::new(Arc::new(audio), volume, Arc::new(|| None));
    let events = Events::default();
    let s = Session::new(
        "test-key",
        stt,
        tts,
        platform,
        Arc::new(|| NOW),
        events.on_event(),
    )
    .unwrap();
    (s, events)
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

fn stop(s: &Session, events: &Events, dir: Direction) {
    s.stop(dir);
    events.wait(dir, "stopped", 1);
}

// ---- tests

#[test]
fn listen_feeds_the_echo_guard() {
    let heard = "I agree with the plan.";
    for timed in [true, false] {
        let ms = |a, b| timed.then_some((a, b));
        let listen = vec![json!([
            tok(" I agree", "original", ms(0, 400)),
            tok(" with the plan.", "original", ms(400, 1200)),
            tok("Tôi đồng ý với kế hoạch.", "translation", None),
            end()
        ])];
        let (s, events) = session(HashMap::from([("vi", listen)]));
        s.start(Direction::Listen, plan(Direction::Listen));
        events.wait(Direction::Listen, "endpoint", 1);
        stop(&s, &events, Direction::Listen);
        let guard = s.echo_guard();
        if timed {
            assert!(guard.is_echo(heard, NOW, true, None, Some((at(0.0), at(1200.0)))));
            // said while the meeting was quiet
            assert!(!guard.is_echo(heard, NOW, true, None, Some((NOW + 100.0, NOW + 101.0))));
        } else {
            assert!(guard.is_echo(heard, NOW, true, None, None));
            assert!(!guard.is_echo("Something nobody said here", NOW, true, None, None));
        }
        let evs = events.of(Direction::Listen);
        assert!(!evs.iter().any(|e| matches!(e, Event::Span(..))), "{evs:?}");
    }
}

#[test]
fn speak_drops_what_listen_heard() {
    let listen = vec![json!([
        tok(" Uploading the rent rolls now.", "original", None),
        tok("Đang tải bảng thuê lên.", "translation", None),
        end()
    ])];
    let speak = vec![
        json!([tok("Uploading the rent rolls now.", "none", None), end()]),
        // heard by the mic in the source language: its translation is not read either
        json!([
            tok("Uploading the rent rolls now.", "original", None),
            tok("Đang tải bảng thuê lên.", "translation", None),
            end()
        ]),
        json!([
            tok("Tôi đồng ý với kế hoạch.", "original", None),
            tok("I agree with the plan.", "translation", None),
            end()
        ]),
    ];
    let (s, events) = session(HashMap::from([("vi", listen), ("en", speak)]));
    s.start(Direction::Listen, plan(Direction::Listen));
    events.wait(Direction::Listen, "speaking", 1);
    let p = plan(Direction::Speak);
    p.live.lock().unwrap().speak_same = true;
    s.start(Direction::Speak, p);
    events.wait(Direction::Speak, "speaking", 1);
    events.wait(Direction::Speak, "echo", 2);
    stop(&s, &events, Direction::Speak);
    stop(&s, &events, Direction::Listen);

    let spoken = events.of(Direction::Speak);
    assert_eq!(
        texts(&spoken, "echo"),
        [
            "Uploading the rent rolls now.",
            "Uploading the rent rolls now."
        ]
    );
    assert_eq!(texts(&spoken, "speaking"), ["I agree with the plan."]);
    assert!(texts(&spoken, "error").is_empty(), "{spoken:?}");
    let heard = events.of(Direction::Listen);
    assert_eq!(texts(&heard, "speaking"), ["Đang tải bảng thuê lên."]);
    assert!(texts(&heard, "echo").is_empty(), "{heard:?}");
}

#[test]
fn speak_says_span() {
    let speak = vec![json!([
        tok("Tôi", "original", Some((0, 300))),
        tok(" đồng ý.", "original", Some((300, 900))),
        tok("I agree.", "translation", None),
        end()
    ])];
    let (s, events) = session(HashMap::from([("en", speak)]));
    s.start(Direction::Speak, plan(Direction::Speak));
    events.wait(Direction::Speak, "span", 1);
    stop(&s, &events, Direction::Speak);
    let spans: Vec<Event> = events
        .of(Direction::Speak)
        .into_iter()
        .filter(|e| matches!(e, Event::Span(..)))
        .collect();
    assert_eq!(spans, [Event::Span(at(0.0), at(900.0))]);
}

/// The transcript's clock, on the session's.
struct Still;

impl TranscriptClock for Still {
    fn time(&self) -> f64 {
        1_780_000_000.0
    }
    fn monotonic(&self) -> f64 {
        NOW
    }
    fn local(&self, _t: f64) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 5,
            day: 4,
            hour: 10,
            minute: 0,
            second: 0,
        }
    }
}

/// The transcript's entries: header and lines each (tests/app_test.py's `_blocks`).
fn blocks(text: &str) -> Vec<Vec<String>> {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .skip(2)
        .map(|part| {
            part.trim()
                .lines()
                .map(|l| l.trim_end().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|lines| !lines.is_empty())
        .collect()
}

#[test]
fn transcript_speakers_and_echo() {
    // what the Python test feeds the guard by hand, heard here by the Listen run
    let listen = vec![json!([
        tok(" I'm going to run all three today.", "original", None),
        tok(" Send me an email when", "original", None),
        end()
    ])];
    let (s, events) = session(HashMap::from([("vi", listen)]));
    let p = plan(Direction::Listen);
    s.start(Direction::Listen, p);
    events.wait(Direction::Listen, "endpoint", 1);
    stop(&s, &events, Direction::Listen);

    let guard = s.echo_guard();
    let dir = std::env::temp_dir().join(format!("mt-session-echo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let echo = Box::new(move |text: &str, now, since, span| {
        guard.is_echo(text, now, true, Some(since), span)
    });
    let mut t =
        Transcript::new(Some(&dir), "Biên bản", Some(echo), EntryIds::new(), Still).unwrap();
    use Direction::{Listen, Speak};
    t.set_langs(Listen, "auto", "vi");
    t.set_langs(Speak, "vi", "en");
    let feed = [
        (Listen, Event::Speaker("1".into())),
        (
            Listen,
            Event::Src("I'm going to run all three today.".into()),
        ),
        (Listen, Event::Dst("Tôi sẽ chạy cả ba hôm nay.".into())),
        // a new speaker mid-sentence: their own entry
        (Listen, Event::Speaker("2".into())),
        (Listen, Event::Src("Send me an email when".into())),
        (Listen, Event::Dst("Gửi email cho tôi khi".into())),
        (Listen, Event::Speaker("1".into())),
        (Listen, Event::Src("Okay.".into())),
        (Listen, Event::Dst("Được.".into())),
        (Listen, Event::Endpoint),
        // the mic heard the meeting: not written as yours
        (
            Speak,
            Event::Same("So I'm going to run all 3 today.".into()),
        ),
        (Speak, Event::Endpoint),
        (Speak, Event::Src("Tôi cần 30 phút để sửa lỗi.".into())),
        (
            Speak,
            Event::Dst("I need 30 minutes to fix the bug.".into()),
        ),
        (Speak, Event::Endpoint),
    ];
    for (d, e) in &feed {
        t.feed(*d, e).unwrap();
    }
    t.close().unwrap();
    let b = blocks(&t.text().unwrap());
    let who: Vec<&str> = b
        .iter()
        .map(|b| b[0].split(" · ").nth(1).unwrap_or(""))
        .collect();
    assert_eq!(
        who,
        ["Người 1**", "Người 2**", "Người 1**", "Tôi**"],
        "{b:?}"
    );
    assert_eq!(b[1][1], "Gốc: Send me an email when", "{b:?}");
    assert_eq!(b[3][2], "EN: I need 30 minutes to fix the bug.", "{b:?}");
    assert_eq!((t.echo_dropped(), t.lines()), (1, 4));
    // restarted: a new connection numbers speakers again
    t.set_langs(Listen, "auto", "vi");
    for e in [
        Event::Src("Hi.".into()),
        Event::Dst("Chào.".into()),
        Event::Endpoint,
    ] {
        t.feed(Listen, &e).unwrap();
    }
    t.close().unwrap();
    let b = blocks(&t.text().unwrap());
    assert!(b.last().unwrap()[0].ends_with("Người khác**"), "{b:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
