//! `own_voice_gate` and `Plan`, and the cases of tests/app_test.py's `test_cancel_once` and
//! `test_start_speak_flushes_held_gate_and_starts_plan`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mt_core::echoguard::{EchoGate, HOLD_S, Judge, Mode, SWITCH_WORDS};
use mt_core::events::Event;
use mt_dsp::Translating;
use mt_engine::session::{
    Cancel, Clock, Plan, TRANSLATE_WAIT_S, finish, own_voice_gate, start_speak,
};

#[test]
fn own_voice_gate_and_plan_defaults() {
    let now = Arc::new(Mutex::new(500.0));
    let read = now.clone();
    let clock: Clock = Arc::new(move || *read.lock().unwrap());
    let held = Arc::new(AtomicBool::new(false));
    let playing = Arc::new(AtomicBool::new(false));
    let tr = Arc::new(Mutex::new(Translating::default()));
    let (h, p) = (held.clone(), playing.clone());
    let off = own_voice_gate(
        Arc::new(move || h.load(Ordering::SeqCst)),
        Arc::new(move || p.load(Ordering::SeqCst)),
        tr.clone(),
        Some(0.2),
        clock.clone(),
    );
    assert!(!off(), "idle: the meeting hears you");
    held.store(true, Ordering::SeqCst);
    tr.lock().unwrap().n = 1;
    assert!(off(), "holding the key");
    assert_eq!(tr.lock().unwrap().held_at, 500.0);
    held.store(false, Ordering::SeqCst);
    assert!(off(), "released, translation not done yet: still off");
    playing.store(true, Ordering::SeqCst);
    tr.lock().unwrap().n = 0;
    assert!(off(), "translated voice playing: still off");
    playing.store(false, Ordering::SeqCst);
    assert!(!off(), "all done: your voice is back");
    held.store(true, Ordering::SeqCst);
    tr.lock().unwrap().n = 1;
    off();
    held.store(false, Ordering::SeqCst);
    *now.lock().unwrap() = 500.25;
    assert!(!off(), "a stuck translation does not keep you muted");

    assert_eq!(TRANSLATE_WAIT_S, 10.0);
    let (h, p) = (held.clone(), playing.clone());
    let off = own_voice_gate(
        Arc::new(move || h.load(Ordering::SeqCst)),
        Arc::new(move || p.load(Ordering::SeqCst)),
        tr.clone(),
        None,
        clock,
    );
    held.store(true, Ordering::SeqCst);
    off();
    held.store(false, Ordering::SeqCst);
    *now.lock().unwrap() = 509.9;
    assert!(off(), "waits TRANSLATE_WAIT_S by default");
    *now.lock().unwrap() = 510.3;
    assert!(!off());

    let plan = Plan::new("vi", "en", "mic", None, "CABLE Input");
    assert_eq!(
        (plan.src.as_str(), plan.dst.as_str(), plan.capture.as_str()),
        ("vi", "en", "mic")
    );
    assert_eq!(
        (plan.device.as_deref(), plan.voice_out.as_str()),
        (None, "CABLE Input")
    );
    assert_eq!(plan.voice_name, "Adrian");
    assert_eq!(
        (plan.catch_up, plan.voice_gain, plan.finalize_pause),
        (1.0, 1.0, 0.0)
    );
    assert!(plan.translate && !plan.passthrough && !plan.own_voice && !plan.diarize);
    assert!(
        plan.ptt.is_none()
            && plan.own.is_none()
            && plan.capture_gain.is_none()
            && plan.original.is_none()
    );
    assert!(plan.terms.is_none() && plan.translation_terms.is_none() && plan.repair.is_none());
    assert!(
        plan.record_path.is_none() && plan.voice_record_path.is_none() && plan.source.is_none()
    );
    assert_eq!(
        *plan.live.lock().unwrap(),
        mt_engine::soniox::speak::Live::default()
    );
    let app = Plan::new("auto", "vi", "app", Some("ms-teams.exe"), "none");
    assert_eq!(app.device.as_deref(), Some("ms-teams.exe"));
}

#[tokio::test]
async fn cancel_once_and_finish_waits() {
    let closed = Arc::new(AtomicUsize::new(0));
    let cancel = Cancel::new();
    let task = tokio::spawn({
        let (cancel, closed) = (cancel.clone(), closed.clone());
        async move {
            let ended = cancel
                .run(tokio::time::sleep(Duration::from_secs(10)))
                .await;
            tokio::time::sleep(Duration::from_millis(50)).await; // like the run's cleanup
            closed.fetch_add(1, Ordering::SeqCst);
            ended
        }
    });
    tokio::task::yield_now().await;
    cancel.cancel(); // Stop
    cancel.cancel(); // Start right after, same tick
    tokio::time::sleep(Duration::from_millis(10)).await;
    cancel.cancel(); // again while it cleans up
    assert_eq!(task.await.unwrap(), None, "cancelled");
    assert_eq!(closed.load(Ordering::SeqCst), 1);
    assert!(cancel.is_cancelled());
    assert_eq!(
        Cancel::new().run(async { 7 }).await,
        Some(7),
        "a run that ends by itself"
    );

    let done = Arc::new(AtomicBool::new(false));
    let cancel = Cancel::new();
    let task = tokio::spawn({
        let (cancel, done) = (cancel.clone(), done.clone());
        async move {
            cancel.run(async {}).await;
            let d = done.clone();
            finish(move || {
                std::thread::sleep(Duration::from_millis(200));
                d.store(true, Ordering::SeqCst);
            })
            .await;
            done.load(Ordering::SeqCst)
        }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    cancel.cancel();
    assert!(task.await.unwrap(), "returned before the device was closed");
    finish(|| panic!("a close that fails")).await;
}

struct Guard;

impl Judge for Guard {
    fn recently_heard(&self, _now: f64) -> bool {
        true
    }

    fn judge(
        &self,
        _text: &str,
        _now: f64,
        _since: Option<f64>,
        _span: Option<(f64, f64)>,
    ) -> bool {
        false
    }
}

#[test]
fn start_speak_flushes_held_gate_and_starts_plan() {
    let mut gate = EchoGate::new(Guard, HOLD_S, SWITCH_WORDS);
    assert!(gate.feed(Event::Src(" hi".into()), 0.0).is_empty(), "held");
    assert_eq!(gate.mode(), Mode::Hold);
    let log: Mutex<Vec<String>> = Mutex::default();
    let mut started: Vec<Plan> = Vec::new();
    let mut show = |e: Event| log.lock().unwrap().push(format!("show {e:?}"));
    start_speak(
        &mut gate,
        EchoGate::new(Guard, HOLD_S, SWITCH_WORDS),
        0.1,
        Plan::new("vi", "en", "mic", Some("Mic Array"), "CABLE Input"),
        &mut show,
        |p| {
            log.lock().unwrap().push("start".into());
            started.push(p);
        },
    );
    assert_eq!(
        *log.lock().unwrap(),
        [
            format!("show {:?}", Event::Src(" hi".into())),
            "start".to_string()
        ]
    );
    assert_eq!(started.len(), 1);
    assert_eq!(
        started[0].device.as_deref(),
        Some("Mic Array"),
        "the plan given"
    );
    assert_eq!(gate.mode(), Mode::New, "a fresh gate");
}
