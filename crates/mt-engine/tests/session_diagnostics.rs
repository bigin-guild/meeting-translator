//! tests/app_test.py's `test_diagnostics_switches` at the session's level: the translation-terms box parsed as
//! `app.parse_translation_terms`, the terms reaching Soniox's context, finalize requests reported for the raw log,
//! and the provider named in the error a run reports. A fake Soniox STT server on 127.0.0.1; no real device.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::{Direction, Event};
use mt_engine::session::{Audio, Clock, OnEvent, Plan, Platform, Session, parse_translation_terms};
use mt_engine::soniox::client::{Chunk, Server};
use mt_engine::soniox::tts::TtsServer;
use mt_platform::AppVolume;
use mt_platform::Devices;
use mt_platform::fake::{FakeAudio, FakeVolume};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);

#[test]
fn translation_terms_box() {
    assert_eq!(
        parse_translation_terms("rent roll, cap rate = tỷ suất vốn hoá;  , T12"),
        [
            json!({"source": "rent roll", "target": "rent roll"}), // bare term: kept untranslated
            json!({"source": "cap rate", "target": "tỷ suất vốn hoá"}),
            json!({"source": "T12", "target": "T12"}),
        ]
    );
    assert!(parse_translation_terms("").is_empty());
    assert_eq!(
        parse_translation_terms("\x1fNOI = =net\x1c\nx=\n= y"),
        [
            json!({"source": "NOI", "target": "=net"}), // the first '=' splits; Python's strip
            json!({"source": "x", "target": "x"}),
        ]
    );
}

/// The configs the fake server got; a connection asking for Korean is refused with a Soniox 401.
type Configs = Arc<Mutex<Vec<Value>>>;

async fn stt(tcp: tokio::net::TcpStream, configs: Configs) {
    let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let (mut sink, mut source) = ws.split();
    let Some(Ok(Message::Text(cfg))) = source.next().await else {
        return;
    };
    let cfg: Value = serde_json::from_str(&cfg).unwrap_or_default();
    let refuse = cfg["translation"]["target_language"] == "ko";
    configs.lock().unwrap().push(cfg);
    if refuse {
        let m =
            json!({"error_code": 401, "error_type": "unauthenticated", "error_message": "bad key"});
        let _ = sink.send(Message::text(m.to_string())).await;
        return;
    }
    while let Some(Ok(msg)) = source.next().await {
        if matches!(&msg, Message::Text(t) if t.is_empty()) {
            break;
        }
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = sink.send(Message::text(finished)).await;
    while let Some(Ok(_)) = source.next().await {}
}

fn server(configs: Configs) -> Server {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let s = TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(format!("ws://{}", s.local_addr().unwrap()))
                .unwrap();
            while let Ok((tcp, _)) = s.accept().await {
                tokio::spawn(stt(tcp, configs.clone()));
            }
        });
    });
    Server {
        url: rx.recv().unwrap(),
        ..Server::default()
    }
}

fn audio() -> Audio {
    let chunks = [
        Chunk::Audio(vec![1; 3200]),
        Chunk::Finalize,
        Chunk::Audio(vec![2; 3200]),
        Chunk::Finalize,
    ];
    Box::pin(stream::iter(chunks).then(|c| async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(c)
    }))
}

type Events = Arc<Mutex<Vec<Event>>>;

fn until_stopped(events: &Events, n: usize) {
    let deadline = Instant::now() + WAIT;
    while events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, Event::Stopped))
        .count()
        < n
    {
        let seen = events.lock().unwrap().clone();
        assert!(Instant::now() < deadline, "{seen:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn diagnostics_of_a_run() {
    let configs: Configs = Arc::default();
    let platform = Platform::new(
        Arc::new(FakeAudio::new(Devices::default())),
        Arc::new(Mutex::new(FakeVolume::new(std::process::id()))) as Arc<Mutex<dyn AppVolume>>,
        Arc::new(|| None),
    );
    let start = Instant::now();
    let clock: Clock = Arc::new(move || start.elapsed().as_secs_f64());
    let events: Events = Arc::default();
    let sink = events.clone();
    let on_event: OnEvent = Arc::new(move |d, e| {
        if d == Direction::Listen {
            sink.lock().unwrap_or_else(PoisonError::into_inner).push(e);
        }
    });
    let s = Session::new(
        "test-key",
        server(configs.clone()),
        TtsServer::default(),
        platform,
        clock,
        on_event,
    )
    .unwrap();

    let mut plan = Plan::new("en", "vi", "system", None, "none");
    let terms = parse_translation_terms("rent roll, cap rate = tỷ suất vốn hoá;  , T12");
    plan.translation_terms = Some(terms.clone());
    plan.source = Some(Box::new(audio));
    s.start(Direction::Listen, plan);
    until_stopped(&events, 1);
    assert_eq!(
        configs.lock().unwrap()[0]["context"]["translation_terms"],
        Value::Array(terms),
        "the terms reach Soniox's context"
    );
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got.iter().filter(|e| matches!(e, Event::Finalize)).count(),
        2,
        "each finalize request is reported: {got:?}"
    );
    assert!(!got.iter().any(|e| matches!(e, Event::Error(_))), "{got:?}");

    // the provider is named in what the run reports (the raw log and stderr keep it)
    let mut plan = Plan::new("en", "ko", "system", None, "none");
    plan.source = Some(Box::new(audio));
    s.start(Direction::Listen, plan);
    until_stopped(&events, 2);
    let errors: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            Event::Error(m) => Some(m.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(errors, ["Soniox STT 401 unauthenticated: bad key"]);
    s.shutdown();
}
