//! What the golden cannot show: a repair that really runs past its timeout, and messages Soniox never sends.

use std::sync::Arc;
use std::time::{Duration, Instant};

use mt_core::events::{Event, Mishear};
use mt_engine::soniox::{Output, Repair, RepairRequest, SttError, Transcriber};
use serde_json::json;

fn tok(text: &str, status: &str, lang: &str) -> serde_json::Value {
    json!({"text": text, "is_final": true, "translation_status": status, "language": lang, "speaker": "1",
           "start_ms": 100, "end_ms": 500})
}

#[test]
fn a_slow_repair_times_out_and_keeps_sonioxs_translation() {
    let slow = |_: &RepairRequest| {
        std::thread::sleep(Duration::from_millis(1500));
        Ok("too late".to_string())
    };
    let repair =
        Repair::new(Arc::new(slow), "vi", Box::new(|| 0.0)).timeout(Duration::from_millis(100));
    let mut machine = Transcriber::new(true, Some(repair));
    let msg = json!({"tokens": [tok("À, chị", "none", "vi"), tok(" 보냈어요.", "original", "ko"),
                                tok("Đã gửi.", "translation", "vi")]});
    let mut events = Vec::new();
    let started = Instant::now();
    machine
        .message(&msg.to_string(), &mut |o| {
            if let Output::Event(e) = o {
                events.push(e)
            }
        })
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "waited for the repair: {:?}",
        started.elapsed()
    );
    let mishear: Vec<&Mishear> = events
        .iter()
        .filter_map(|e| match e {
            Event::Mishear(m) => Some(&**m),
            _ => None,
        })
        .collect();
    assert_eq!(mishear.len(), 1, "{events:?}");
    assert_eq!(mishear[0].error.as_deref(), Some("quá 0 s"));
    assert_eq!(mishear[0].translation, None);
    assert_eq!(events.last(), Some(&Event::Dst("Đã gửi.".into())));
}

#[test]
fn a_gap_past_i64_is_a_pause_not_an_error() {
    let msg = json!({"tokens": [
        {"text": " a", "is_final": true, "speaker": "1", "start_ms": 100, "end_ms": i64::MIN},
        {"text": " b", "is_final": true, "start_ms": i64::MAX}]});
    let mut machine = Transcriber::new(true, None);
    let mut events = Vec::new();
    let got = machine.message(&msg.to_string(), &mut |o| {
        if let Output::Event(e) = o {
            events.push(e)
        }
    });
    assert_eq!(got, Ok(false));
    assert!(
        events.iter().any(|e| matches!(e, Event::Pause(_))),
        "{events:?}"
    );
}

#[test]
fn malformed_messages_are_errors() {
    let bad = [
        "not json".to_string(),
        "[1, 2]".to_string(),
        json!({"tokens": {"text": "a"}}).to_string(),
        json!({"tokens": ["a"]}).to_string(),
        json!({"tokens": [{"text": 5}]}).to_string(),
        json!({"tokens": [{"text": "a", "is_final": "yes"}]}).to_string(),
        json!({"tokens": [{"text": "a", "is_final": true, "speaker": 1}]}).to_string(),
        json!({"tokens": [{"text": "a", "is_final": true, "language": ["vi"]}]}).to_string(),
        json!({"tokens": [{"text": "a", "is_final": true, "start_ms": "100"}]}).to_string(),
        json!({"tokens": [{"text": "a", "is_final": true, "translation_status": 0}]}).to_string(),
    ];
    for msg in bad {
        let mut machine = Transcriber::new(true, None);
        let got = machine.message(&msg, &mut |_| {});
        assert!(matches!(got, Err(SttError::Malformed(_))), "{msg}: {got:?}");
    }
}
