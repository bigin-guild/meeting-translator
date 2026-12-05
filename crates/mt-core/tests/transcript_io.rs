//! What the transcript does when the disk or a listener fails.

use std::sync::{Arc, Mutex};

use mt_core::events::{Direction, Event};
use mt_core::transcript::{Clock, EntryIds, LocalTime, TITLE, Transcript};

struct Epoch;

impl Clock for Epoch {
    fn time(&self) -> f64 {
        0.0
    }

    fn monotonic(&self) -> f64 {
        0.0
    }

    fn local(&self, _t: f64) -> LocalTime {
        LocalTime {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

#[test]
fn a_folder_that_cannot_be_made_is_an_error() {
    let base = std::env::temp_dir().join(format!("mt-transcript-io-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let file = base.join("not-a-folder");
    std::fs::write(&file, "x").unwrap();
    let made = Transcript::new(
        Some(&file.join("minutes")),
        TITLE,
        None,
        EntryIds::new(),
        Epoch,
    );
    assert!(made.is_err(), "a folder under a file was made");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failing_listener_stops_nothing() {
    let mut t = Transcript::new(None, TITLE, None, EntryIds::new(), Epoch).unwrap();
    let got = Arc::new(Mutex::new(Vec::new()));
    t.add_listener(Box::new(|_| Err("window gone".to_string())));
    let sink = Arc::clone(&got);
    t.add_listener(Box::new(move |item| {
        sink.lock()
            .unwrap()
            .push(serde_json::to_value(item).unwrap());
        Ok(())
    }));
    t.set_langs(Direction::Listen, "en", "vi");
    for event in [
        Event::Src("Hi.".into()),
        Event::Dst("Chào.".into()),
        Event::Endpoint,
    ] {
        t.feed(Direction::Listen, &event).unwrap();
    }
    assert_eq!(t.lines(), 1);
    let got = got.lock().unwrap();
    let entry = got
        .iter()
        .find(|i| i.get("id").is_some())
        .expect("the entry");
    assert_eq!(
        (&entry["src"], &entry["dst"]),
        (&"Hi.".into(), &"Chào.".into())
    );
}
