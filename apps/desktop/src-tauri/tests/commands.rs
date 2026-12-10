//! AC-008: the engine's status and the replay commands.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mt_core::events::{Direction, Event};
use mt_desktop::commands::{Engine, Status};
use mt_desktop::options::{Mode, Options};

fn options(mode: Mode, speed: f64, listen: Option<std::path::PathBuf>) -> Options {
    Options {
        mode,
        speed,
        listen,
        speak: None,
        log_dir: None,
        first_run: false,
    }
}

type Seen = Arc<Mutex<Vec<(Direction, Event)>>>;

fn engine(opts: Options) -> (Engine, Seen, Arc<Mutex<Vec<Status>>>) {
    let seen: Seen = Arc::default();
    let statuses: Arc<Mutex<Vec<Status>>> = Arc::default();
    let (s, st) = (seen.clone(), statuses.clone());
    let engine = Engine::new(
        opts,
        Arc::new(move |d, e| s.lock().unwrap().push((d, e))),
        Arc::new(move |status| st.lock().unwrap().push(status)),
    );
    (engine, seen, statuses)
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn commands_report_and_drive_the_replay() {
    let (real, seen, _) = engine(options(Mode::Real, 1.0, None));
    assert_eq!(
        real.status(),
        Status {
            mode: "real",
            replaying: false,
            speed: 1.0
        }
    );
    let err = real.start_replay().expect_err("no replay in the real mode");
    assert!(err.contains("phát lại"), "{err}");
    std::thread::sleep(Duration::from_millis(50));
    assert!(seen.lock().unwrap().is_empty());

    // the demo, slowed: start, then stop
    let (replay, seen, _) = engine(options(Mode::Replay, 1.0, None));
    assert!(!replay.status().replaying);
    let status = replay.start_replay().unwrap();
    assert!(status.replaying && status.mode == "replay");
    wait_until("the demo's first events", || {
        !seen.lock().unwrap().is_empty()
    });
    let status = replay.stop_replay().unwrap();
    assert!(!status.replaying);
    let n = seen.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(seen.lock().unwrap().len(), n, "events after the stop");

    // a short log at high speed ends on its own and says so
    let dir = std::env::temp_dir().join(format!("mt-desktop-commands-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("short.jsonl");
    std::fs::write(
        &file,
        "{\"t\": 0.0, \"kind\": \"started\", \"text\": \"en→vi\"}\n{\"t\": 0.5, \"kind\": \"stopped\", \"text\": \"\"}\n",
    )
    .unwrap();
    let (short, seen, statuses) = engine(options(Mode::Replay, 50.0, Some(file)));
    short.start_replay().unwrap();
    short.start_replay().unwrap();
    wait_until("the end", || !statuses.lock().unwrap().is_empty());
    assert!(!short.status().replaying);
    assert_eq!(
        statuses.lock().unwrap().as_slice(),
        [Status {
            mode: "replay",
            replaying: false,
            speed: 50.0
        }]
    );
    let kinds: Vec<&str> = seen.lock().unwrap().iter().map(|(_, e)| e.kind()).collect();
    assert_eq!(kinds.last(), Some(&"stopped"));

    let (bad, _, _) = engine(options(Mode::Replay, 1.0, Some(dir.join("missing.jsonl"))));
    let err = bad.start_replay().expect_err("a missing log");
    assert!(err.contains("missing.jsonl"), "{err}");
    assert!(!bad.status().replaying);
}
