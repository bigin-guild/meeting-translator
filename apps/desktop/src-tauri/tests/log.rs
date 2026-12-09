//! AC-010: the app's log is the log `mt-cli --log` writes, one file per direction.

use std::time::{Duration, Instant};

use mt_core::events::{Direction, Event, LogRecord};
use mt_desktop::log::AppLog;

#[test]
fn the_app_log_is_written_as_mt_cli_writes_it() {
    let dir = std::env::temp_dir().join(format!("mt-desktop-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut log = AppLog::new(&dir);
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let speak = Direction::Speak;
    log.write_at(speak, &Event::Started("vi→en".into()), at(0));
    log.write_at(speak, &Event::DstPartial("I'll".into()), at(100));
    log.write_at(speak, &Event::SrcPartial("".into()), at(150));
    log.write_at(speak, &Event::Src("Mình gửi lịch.".into()), at(200));
    log.write_at(speak, &Event::Endpoint, at(250));
    log.write_at(
        speak,
        &Event::TtsStart {
            track: 0,
            text: "I'll send it.".into(),
        },
        at(300),
    );
    log.write_at(
        speak,
        &Event::Audio {
            track: 0,
            pcm: vec![0; 4],
        },
        at(1000),
    );
    log.write_at(
        speak,
        &Event::Audio {
            track: 0,
            pcm: vec![0; 4],
        },
        at(1300),
    );
    log.write_at(
        speak,
        &Event::Audio {
            track: 0,
            pcm: vec![0; 4],
        },
        at(2001),
    );
    log.write_at(speak, &Event::TtsEnd { track: 0 }, at(2100));
    log.write_at(speak, &Event::AudioStart, at(2200));
    log.write_at(Direction::Listen, &Event::Dst("Chào.".into()), at(2300));

    let paths = log.paths();
    assert_eq!(paths.len(), 2, "{paths:?}");
    let name = |p: &std::path::Path| p.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name(&paths[0]).starts_with("speak-") && name(&paths[0]).ends_with(".jsonl"));
    assert!(name(&paths[1]).starts_with("listen-"));
    drop(log);

    let text = std::fs::read_to_string(&paths[0]).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let records: Vec<LogRecord> = lines
        .iter()
        .map(|l| LogRecord::parse(l).unwrap_or_else(|e| panic!("{l}: {e}")))
        .collect();
    let got: Vec<(f64, &str)> = records.iter().map(|r| (r.t, r.event.kind())).collect();
    assert_eq!(
        got,
        [
            (0.0, "started"),
            (0.2, "src"),
            (0.25, "endpoint"),
            (1.0, "audio_start"),
            (2.001, "audio_start"),
            (2.2, "audio_start"),
        ]
    );
    let listen = std::fs::read_to_string(&paths[1]).unwrap();
    assert_eq!(
        listen,
        "{\"t\": 0.0, \"kind\": \"dst\", \"text\": \"Chào.\"}\n"
    );
}

#[test]
fn a_log_that_cannot_be_opened_is_given_up_once() {
    let file = std::env::temp_dir().join(format!("mt-desktop-log-file-{}", std::process::id()));
    std::fs::write(&file, "a file, not a folder").unwrap();
    let mut log = AppLog::new(&file);
    log.write(Direction::Listen, &Event::Src("a".into()));
    log.write(Direction::Listen, &Event::Src("b".into()));
    assert!(log.paths().is_empty());
}
