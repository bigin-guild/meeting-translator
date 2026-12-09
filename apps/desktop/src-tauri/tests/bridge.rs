//! AC-002: every kind of the event contract goes through the bridge to a webview listener with its name and payload
//! as the log has them; `audio` never does.

use std::sync::{Arc, Mutex};

use mt_core::events::{Direction, Event, LogRecord};
use serde_json::Value;
use tauri::Listener;

fn fixture(name: &str) -> String {
    let path = format!("{}/../fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn every_logged_kind_reaches_the_webview_unchanged() {
    let app = tauri::test::mock_app();
    let got = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen = got.clone();
    app.listen_any(mt_desktop::bridge::EVENT, move |e| {
        seen.lock()
            .unwrap()
            .push(serde_json::from_str(e.payload()).expect("a JSON payload"));
    });
    let sink = mt_desktop::bridge::sink(app.handle().clone(), None);

    let lines = fixture("contract.jsonl");
    let mut kinds = Vec::new();
    for (n, line) in lines.lines().enumerate() {
        let rec = LogRecord::parse(line).unwrap_or_else(|e| panic!("line {}: {e}", n + 1));
        kinds.push(rec.event.kind());
        sink(Direction::Listen, rec.event);
        let last = got.lock().unwrap().last().cloned().expect("an envelope");
        let logged: Value = serde_json::from_str(line).unwrap();
        assert_eq!(last["kind"], logged["kind"], "line {}", n + 1);
        assert_eq!(last["text"], logged["text"], "line {}", n + 1);
        assert_eq!(last["dir"], "listen");
    }
    for kind in Event::KINDS {
        let logged = !["tts_start", "tts_end", "audio"].contains(kind);
        assert_eq!(kinds.contains(kind), logged, "contract.jsonl and `{kind}`");
    }

    sink(
        Direction::Speak,
        Event::TtsStart {
            track: 2,
            text: "Hello again.".into(),
        },
    );
    sink(Direction::Speak, Event::TtsEnd { track: 2 });
    sink(
        Direction::Speak,
        Event::Audio {
            track: 0,
            pcm: vec![0; 480],
        },
    );
    sink(
        Direction::Speak,
        Event::TtsStart {
            track: 0,
            text: "Xin chào.".into(),
        },
    );
    sink(Direction::Speak, Event::TtsEnd { track: 0 });

    let golden: Value = serde_json::from_str(&fixture("bridge-contract.json")).unwrap();
    let got = got.lock().unwrap();
    assert_eq!(
        Value::Array(got.clone()),
        golden["envelopes"],
        "the envelopes differ from bridge-contract.json"
    );
    assert!(got.iter().all(|e| e["kind"] != "audio"));
}

#[test]
fn the_real_engines_on_event_is_the_bridge() {
    let app = tauri::test::mock_app();
    let got = Arc::new(Mutex::new(0));
    let seen = got.clone();
    app.listen_any(mt_desktop::bridge::EVENT, move |_| {
        *seen.lock().unwrap() += 1;
    });
    let on_event: mt_engine::session::OnEvent =
        mt_desktop::bridge::sink(app.handle().clone(), None);
    on_event(Direction::Speak, Event::Stopped);
    assert_eq!(*got.lock().unwrap(), 1);
}
