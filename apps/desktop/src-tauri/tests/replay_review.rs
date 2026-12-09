//! A time or speed that no `Duration` can hold, or a sink that panics, never leaves the player stuck playing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mt_core::events::{Direction, Event, LogRecord};
use mt_desktop::replay::{parse_log, play};

fn log(lines: &[(f64, Event)]) -> Vec<LogRecord> {
    let text: String = lines
        .iter()
        .map(|(t, e)| LogRecord::at(*t, e.clone()).to_line().unwrap() + "\n")
        .collect();
    parse_log("test", &text).unwrap()
}

#[test]
fn an_unreachable_time_waits_for_the_stop_instead_of_panicking() {
    for (speed, t) in [
        (1e-300, 1.0),
        (5e-324, 0.5),
        (1.0, 1e300),
        (f64::MIN_POSITIVE, 2.0),
    ] {
        let got = Arc::new(Mutex::new(Vec::new()));
        let seen = got.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let end = ended.clone();
        let mut player = play(
            vec![(
                Direction::Listen,
                log(&[
                    (0.0, Event::Src("now".into())),
                    (t, Event::Src("never".into())),
                ]),
            )],
            speed,
            Arc::new(move |_, e: Event| seen.lock().unwrap().push(e.kind())),
            Box::new(move || end.store(true, Ordering::SeqCst)),
        );
        let until = Instant::now() + Duration::from_secs(5);
        while got.lock().unwrap().is_empty() {
            assert!(
                Instant::now() < until,
                "speed {speed}, t {t}: nothing played"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(player.is_playing(), "speed {speed}, t {t}: the thread died");
        assert_eq!(got.lock().unwrap().len(), 1, "speed {speed}, t {t}");
        player.stop();
        assert!(!player.is_playing());
        assert!(!ended.load(Ordering::SeqCst));
    }
}

#[test]
fn a_sink_that_panics_does_not_leave_the_player_playing() {
    let player = play(
        vec![(Direction::Listen, log(&[(0.0, Event::Src("boom".into()))]))],
        1.0,
        Arc::new(|_, _| panic!("a sink that fails")),
        Box::new(|| {}),
    );
    let until = Instant::now() + Duration::from_secs(5);
    while player.is_playing() {
        assert!(
            Instant::now() < until,
            "still playing after its thread ended"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
