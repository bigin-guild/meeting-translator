//! Each run of a direction gets its own log file whose times start at 0, as each `mt-cli --log` run and each start
//! of the Python app does.

use std::time::{Duration, Instant};

use mt_core::events::{Direction, Event, LogRecord};
use mt_desktop::log::AppLog;

#[test]
fn every_start_of_a_direction_opens_a_new_log() {
    let dir = std::env::temp_dir().join(format!("mt-desktop-log-runs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut log = AppLog::new(&dir);
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let listen = Direction::Listen;
    log.write_at(listen, &Event::Started("en→vi".into()), at(0));
    log.write_at(listen, &Event::Src("one".into()), at(1000));
    log.write_at(listen, &Event::Stopped, at(1500));
    log.write_at(listen, &Event::Started("en→vi".into()), at(5000));
    log.write_at(listen, &Event::Src("two".into()), at(5250));

    let paths = log.paths();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert_ne!(paths[0], paths[1]);
    drop(log);
    let read = |p: &std::path::Path| -> Vec<(f64, &'static str)> {
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(|l| {
                let r = LogRecord::parse(l).unwrap();
                (r.t, r.event.kind())
            })
            .collect()
    };
    assert_eq!(read(&paths[0]), [(0.0, "started"), (1.0, "src")]);
    assert_eq!(read(&paths[1]), [(0.0, "started"), (0.25, "src")]);
}

#[test]
fn a_run_that_opens_with_its_config_keeps_it_in_its_own_log() {
    let dir = std::env::temp_dir().join(format!("mt-desktop-log-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let config = || {
        let line = r#"{"t": 0.0, "kind": "config", "text": {"src": "auto", "dst": "vi", "translate": true, "capture": "app", "device": "demo-meeting.exe", "finalize_pause": 0.0, "ptt": false, "terms": null, "translation_terms": null}}"#;
        LogRecord::parse(line).unwrap().event
    };
    let mut log = AppLog::new(&dir);
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let listen = Direction::Listen;
    for start in [0, 5000] {
        log.write_at(listen, &config(), at(start));
        log.write_at(listen, &Event::Started("en→vi".into()), at(start + 12));
        log.write_at(listen, &Event::Src("line".into()), at(start + 500));
        log.write_at(listen, &Event::Stopped, at(start + 900));
    }

    let paths = log.paths();
    assert_eq!(paths.len(), 2, "{paths:?}");
    drop(log);
    for p in &paths {
        let kinds: Vec<&str> = std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(|l| LogRecord::parse(l).unwrap().event.kind())
            .collect();
        assert_eq!(kinds, ["config", "started", "src"], "{p:?}");
        let first = std::fs::read_to_string(p).unwrap();
        assert_eq!(
            LogRecord::parse(first.lines().next().unwrap()).unwrap().t,
            0.0
        );
    }
}
