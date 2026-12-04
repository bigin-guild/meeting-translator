//! Parity tier 1: `mt_engine::soniox::tracks::Tracks` as `mt/soniox.py`'s `_Tracks`, driven with stand-in voices as
//! `test_overlap_tracks_choice` and `test_overlap_track_survives_errors` drive it, with their expected values.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use mt_core::events::Event;
use mt_engine::soniox::tracks::{OVERLAP_MIN_SENTENCES, OVERLAP_VOICES, Said, TrackVoice, Tracks};
use mt_engine::soniox::tts::TtsError;

/// Reads a sentence by noting it with the language it was asked in, then waiting `delay`; "boom" fails as a refused
/// handshake does; "panic" panics, as a bug in a voice or in `emit` would.
struct Fake {
    said: Mutex<Vec<(String, String)>>,
    delay: Duration,
}

impl Fake {
    fn new(delay: Duration) -> Arc<Fake> {
        Arc::new(Fake {
            said: Mutex::default(),
            delay,
        })
    }

    fn texts(&self) -> Vec<String> {
        self.said
            .lock()
            .unwrap()
            .iter()
            .map(|(t, _)| t.clone())
            .collect()
    }
}

impl TrackVoice for Fake {
    fn start(&self) {}

    fn say<'a>(
        &'a self,
        text: &'a str,
        _voice: Option<&'a str>,
        language: &'a str,
        _speed: f64,
    ) -> Said<'a> {
        Box::pin(async move {
            assert!(text != "panic", "a voice that panics");
            if text == "boom" {
                return Err(TtsError::Connect(
                    "server rejected WebSocket connection: HTTP 503".into(),
                ));
            }
            self.said
                .lock()
                .unwrap()
                .push((text.to_owned(), language.to_owned()));
            tokio::time::sleep(self.delay).await;
            Ok(true)
        })
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async {})
    }
}

type Made = Arc<Mutex<Vec<Arc<Fake>>>>;

fn tracks(delay: Duration, errors: Arc<Mutex<Vec<String>>>) -> (Tracks<Fake>, Made) {
    let main = Fake::new(delay);
    let made: Made = Arc::new(Mutex::new(vec![Arc::clone(&main)]));
    let m = Arc::clone(&made);
    let start = Instant::now();
    let t = Tracks::new(
        main,
        "vi",
        Box::new(move |_k, _lang| {
            let f = Fake::new(delay);
            m.lock().unwrap().push(Arc::clone(&f));
            f
        }),
        Arc::new(move |e| {
            if let Event::Error(why) = e {
                errors.lock().unwrap().push(why);
            }
        }),
        Arc::new(|| 1.0),
        Arc::new(move || start.elapsed().as_secs_f64()),
    );
    (t, made)
}

#[tokio::test]
async fn tracks_choose_the_voice_as_python() {
    assert_eq!(OVERLAP_MIN_SENTENCES, 2);
    assert_eq!(OVERLAP_VOICES, 2);
    let (mut t, made) = tracks(Duration::from_millis(50), Arc::default());
    t.warm(); // overlap on: the 2nd voice's connection is open before it is needed, once
    t.warm();
    assert_eq!(made.lock().unwrap().len(), 2);
    assert!(!t.started());
    t.language("en"); // nothing read yet: every connection changes at once, the one opened ahead too
    assert_eq!(t.languages(), ["en", "en"]);
    let (a, b, c) = (Some("A"), Some("B"), Some("C"));
    t.say(a, "a1", None);
    assert_eq!(t.slot_of(a), Some(0));
    t.say(b, "b1", None); // B is new: behind A's voice
    assert_eq!(t.slot_of(b), Some(0));
    t.idle().await;
    t.say(a, "a2", None);
    t.say(b, "b2", None); // still new (1 sentence read): behind A again
    assert_eq!(t.slot_of(b), Some(0));
    t.idle().await;
    t.say(a, "a3", None);
    t.say(b, "b3", None); // 2 read: a voice of its own, at once
    assert_eq!(t.slot_of(a), Some(0));
    assert_eq!(t.slot_of(b), Some(1));
    assert!(t.busy(0) && t.busy(1));
    t.say(b, "b4", None); // keeps its voice while it reads: its own order
    assert_eq!(t.slot_of(b), Some(1));
    t.set_count(c, 5);
    t.say(c, "c1", None); // every voice busy: waits behind the one with the least to read
    assert_eq!(t.slot_of(c), Some(0));
    t.language("ko"); // a new connection: each voice reads what it holds in the old language first
    for s in [a, b, c] {
        assert_eq!(t.slot_of(s), None);
        assert_eq!(t.count(s), 0);
    }
    t.say(a, "a4", None);
    t.finish().await;
    t.close().await;

    let made = made.lock().unwrap();
    assert_eq!(made.len(), 2); // never more than OVERLAP_VOICES connections
    assert_eq!(made[0].texts(), ["a1", "b1", "a2", "b2", "a3", "c1", "a4"]);
    assert_eq!(made[1].texts(), ["b3", "b4"]);
    let said0 = made[0].said.lock().unwrap().clone();
    assert_eq!(said0[said0.len() - 1], ("a4".into(), "ko".into()));
    assert_eq!(said0[said0.len() - 2], ("c1".into(), "en".into()));
}

#[tokio::test]
async fn a_failing_sentence_is_lost_alone_and_idle_skips_an_ended_slot() {
    let errors: Arc<Mutex<Vec<String>>> = Arc::default();
    let (mut t, made) = tracks(Duration::from_millis(10), Arc::clone(&errors));
    let a = Some("A");
    t.say(a, "boom", None);
    t.say(a, "after", None);
    assert_eq!(t.slot_of(a), Some(0));
    tokio::time::timeout(Duration::from_secs(2), t.idle())
        .await
        .expect("idle waits on a slot that read everything");
    let said = made.lock().unwrap()[0].texts();
    t.abort(0).await; // a slot whose task ended: idle() does not wait on what is left in its queue
    t.say(a, "never", None);
    assert_eq!(t.slot_of(a), Some(0));
    tokio::time::timeout(Duration::from_secs(2), t.idle())
        .await
        .expect("idle waits on a slot whose task ended");
    assert_eq!(said, ["after"]);
    let errors = errors.lock().unwrap();
    assert!(
        !errors.is_empty() && errors[0].contains("503"),
        "{errors:?}"
    );
    assert_eq!(made.lock().unwrap()[0].texts(), ["after"]);
}

#[tokio::test]
async fn a_slot_that_panics_is_not_hidden_when_the_tracks_finish() {
    let (mut t, _made) = tracks(Duration::from_millis(10), Arc::default());
    t.say(Some("A"), "panic", None);
    t.idle().await;
    let finished = std::panic::AssertUnwindSafe(t.finish())
        .catch_unwind()
        .await;
    assert!(finished.is_err(), "finish hid the slot's panic");
}

#[tokio::test]
async fn a_slot_that_panics_is_not_hidden_when_the_tracks_close() {
    let (mut t, _made) = tracks(Duration::from_millis(10), Arc::default());
    t.say(Some("A"), "panic", None);
    t.idle().await;
    let closed = std::panic::AssertUnwindSafe(t.close()).catch_unwind().await;
    assert!(closed.is_err(), "close hid the slot's panic");
}

#[tokio::test]
async fn a_finish_dropped_midway_leaves_the_slots_for_close_to_stop() {
    let (mut t, made) = tracks(Duration::from_millis(200), Arc::default());
    t.say(Some("A"), "x", None);
    t.say(Some("A"), "y", None);
    // the worker stopped while the tracks were ending: `finish` is dropped
    let ended = tokio::time::timeout(Duration::from_millis(50), t.finish()).await;
    assert!(ended.is_err());
    t.close().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(made.lock().unwrap()[0].texts(), ["x"]);
}

#[tokio::test]
async fn a_slot_that_panicked_is_not_hidden_when_it_is_aborted() {
    let (mut t, _made) = tracks(Duration::from_millis(10), Arc::default());
    t.say(Some("A"), "panic", None);
    t.idle().await;
    let aborted = std::panic::AssertUnwindSafe(t.abort(0))
        .catch_unwind()
        .await;
    assert!(aborted.is_err(), "abort hid the slot's panic");
}
