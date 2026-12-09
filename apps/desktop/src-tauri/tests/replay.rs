//! AC-005, AC-006, AC-007: the replay engine plays logs on their times, stops at once, refuses a bad line, and the
//! demo logs cover every approved state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mt_core::events::{Direction, Event, LogRecord};
use mt_desktop::replay::{DEMO_LISTEN, DEMO_SPEAK, load, parse_log, play};

type Got = Arc<Mutex<Vec<(Direction, Event, Duration)>>>;

fn collect(start: Instant) -> (Got, mt_engine::session::OnEvent) {
    let got: Got = Arc::default();
    let seen = got.clone();
    (
        got,
        Arc::new(move |dir, event| seen.lock().unwrap().push((dir, event, start.elapsed()))),
    )
}

fn log(lines: &[(f64, Event)]) -> Vec<LogRecord> {
    let text: String = lines
        .iter()
        .map(|(t, e)| LogRecord::at(*t, e.clone()).to_line().unwrap() + "\n")
        .collect();
    parse_log("test", &text).unwrap()
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn replay_plays_both_directions_on_time_and_stops() {
    let listen = log(&[
        (0.0, Event::Started("en→vi".into())),
        (0.5, Event::Src("one".into())),
        (1.5, Event::Dst("three".into())),
    ]);
    let speak = log(&[(1.0, Event::Speaking("two".into())), (2.0, Event::Stopped)]);
    let start = Instant::now();
    let (got, sink) = collect(start);
    let ended = Arc::new(AtomicBool::new(false));
    let end = ended.clone();
    let speed = 20.0;
    let player = play(
        vec![(Direction::Listen, listen), (Direction::Speak, speak)],
        speed,
        sink,
        Box::new(move || end.store(true, Ordering::SeqCst)),
    );
    wait_until("the replay ends", || ended.load(Ordering::SeqCst));
    assert!(!player.is_playing());
    let got = got.lock().unwrap();
    let order: Vec<(Direction, &str)> = got.iter().map(|(d, e, _)| (*d, e.kind())).collect();
    assert_eq!(
        order,
        [
            (Direction::Listen, "started"),
            (Direction::Listen, "src"),
            (Direction::Speak, "speaking"),
            (Direction::Listen, "dst"),
            (Direction::Speak, "stopped"),
        ]
    );
    for ((_, e, at), t) in got.iter().zip([0.0, 0.5, 1.0, 1.5, 2.0]) {
        let due = Duration::from_secs_f64(t / speed);
        assert!(*at >= due, "{} at {at:?}, due {due:?}", e.kind());
    }

    // a stop while the player waits: nothing more arrives, and `on_end` does not run
    let start = Instant::now();
    let (got, sink) = collect(start);
    let ended = Arc::new(AtomicBool::new(false));
    let end = ended.clone();
    let mut player = play(
        vec![(
            Direction::Listen,
            log(&[
                (0.0, Event::Src("now".into())),
                (60.0, Event::Src("later".into())),
            ]),
        )],
        1.0,
        sink,
        Box::new(move || end.store(true, Ordering::SeqCst)),
    );
    wait_until("the first event", || got.lock().unwrap().len() == 1);
    assert!(player.is_playing());
    player.stop();
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "stop waited for the log"
    );
    assert!(!player.is_playing());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(got.lock().unwrap().len(), 1);
    assert!(!ended.load(Ordering::SeqCst));
}

#[test]
fn a_malformed_line_names_the_file_and_line() {
    let good = LogRecord::at(0.0, Event::Src("ok".into()))
        .to_line()
        .unwrap();
    for bad in [
        "not json",
        "{\"t\": 1.0, \"kind\": \"nope\", \"text\": \"\"}",
        "{\"t\": 1.0,\"kind\": \"src\", \"text\": \"spacing\"}",
        "{\"t\": 1.0, \"kind\": \"pause\", \"text\": \"12\"}",
    ] {
        let text = format!("{good}\n{good}\n{bad}\n");
        let err = parse_log("demo.jsonl", &text).expect_err(bad);
        assert!(
            err.contains("demo.jsonl") && err.contains("3"),
            "{bad}: {err}"
        );
    }
    let missing = std::env::temp_dir().join("mt-desktop-no-such-log.jsonl");
    let err = load(&missing).expect_err("a missing file");
    assert!(err.contains("mt-desktop-no-such-log.jsonl"), "{err}");
    assert!(
        parse_log("empty.jsonl", "\n\n").unwrap().is_empty(),
        "blank lines are skipped"
    );
}

#[test]
fn demo_logs_cover_every_approved_state() {
    let listen = parse_log("demo-listen.jsonl", DEMO_LISTEN).expect("demo-listen");
    let speak = parse_log("demo-speak.jsonl", DEMO_SPEAK).expect("demo-speak");
    for (name, recs) in [("listen", &listen), ("speak", &speak)] {
        let kinds: Vec<&str> = recs.iter().map(|r| r.event.kind()).collect();
        assert!(kinds.contains(&"started"), "{name}: started");
        assert_eq!(kinds.last(), Some(&"stopped"), "{name}: ends stopped");
        assert!(
            recs.windows(2).all(|w| w[0].t <= w[1].t),
            "{name}: in time order"
        );
    }
    let kinds: Vec<&str> = listen.iter().map(|r| r.event.kind()).collect();
    let started = listen
        .iter()
        .find(|r| r.event.kind() == "started")
        .unwrap()
        .t;
    let first_loud = listen
        .iter()
        .find_map(|r| match r.event {
            Event::Level(v) if v >= 0.2 => Some(r.t),
            _ => None,
        })
        .expect("sound at some point");
    assert!(
        first_loud - started >= 12.0,
        "12 s without sound (no-audio state)"
    );
    for kind in [
        "speaker",
        "dst_speaker",
        "src",
        "dst",
        "same",
        "error",
        "warning",
        "mishear",
    ] {
        assert!(kinds.contains(&kind), "listen: {kind}");
    }
    let replayed: Vec<String> = listen
        .iter()
        .filter(|r| r.event.kind() == "replayed")
        .map(|r| r.to_line().unwrap())
        .collect();
    assert!(
        replayed.iter().any(|l| l.contains("\"lang\"")),
        "a line read again"
    );
    assert!(
        replayed.iter().any(|l| l.contains("\"error\"")),
        "a line that could not be"
    );
    let error = kinds.iter().rposition(|k| *k == "error").unwrap();
    assert_eq!(kinds[error + 1..], ["stopped"], "an error then stopped");
    let before_error = &listen[..error];
    let last_partial = |kind: &str| {
        before_error.iter().rev().find_map(|r| match &r.event {
            Event::SrcPartial(s) if kind == "src" => Some(s.clone()),
            Event::DstPartial(s) if kind == "dst" => Some(s.clone()),
            _ => None,
        })
    };
    assert!(
        !last_partial("src").unwrap().is_empty(),
        "words still being spoken"
    );
    assert!(
        !last_partial("dst").unwrap().is_empty(),
        "a translation still forming"
    );
    let speak_kinds: Vec<&str> = speak.iter().map(|r| r.event.kind()).collect();
    for kind in ["src", "dst", "speaking", "level"] {
        assert!(speak_kinds.contains(&kind), "speak: {kind}");
    }
}
