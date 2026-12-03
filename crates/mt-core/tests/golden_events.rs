//! Parity tier 1: `mt_core::events` reads and writes the JSONL log lines that `main.Sink` and `app.App` wrote in
//! `tests/golden/events.json`, and names the events and commands of `docs/parity/events.md`.

use std::collections::BTreeSet;

use mt_core::events::{
    Command, Direction, Event, LiveSetting, LogRecord, ReplayToken, py_float_repr,
};
use serde_json::Value;

fn read(rel: &str) -> String {
    let path = format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn golden() -> Value {
    let raw = read("tests/golden/events.json");
    serde_json::from_str(&raw).expect("tests/golden/events.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a [Value] {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("`{key}` is not a string"))
}

fn bits(v: &Value, key: &str) -> f64 {
    f64::from_bits(
        v[key]
            .as_u64()
            .unwrap_or_else(|| panic!("`{key}` is not a u64")),
    )
}

#[test]
fn log_lines_round_trip_python_golden() {
    let g = golden();
    for case in cases(&g, "lines") {
        let id = &case["id"];
        for writer in ["cli", "app"] {
            let line = text(case, writer);
            let rec = LogRecord::parse(line).unwrap_or_else(|e| panic!("case {id} {writer}: {e}"));
            assert_eq!(rec.event.kind(), text(case, "kind"), "case {id} {writer}");
            let again = rec
                .to_line()
                .unwrap_or_else(|e| panic!("case {id} {writer}: {e}"));
            assert_eq!(again, line, "case {id} {writer}");
        }
    }
}

#[test]
fn lines_written_at_elapsed_match_python_golden() {
    let g = golden();
    for case in cases(&g, "lines") {
        let id = &case["id"];
        let line = text(case, "cli");
        let event = LogRecord::parse(line)
            .unwrap_or_else(|e| panic!("case {id}: {e}"))
            .event;
        let written = LogRecord::at(bits(case, "elapsed_bits"), event)
            .to_line()
            .unwrap_or_else(|e| panic!("case {id}: {e}"));
        assert_eq!(written, line, "case {id}");
    }
}

#[test]
fn floats_match_python_repr() {
    let g = golden();
    for case in cases(&g, "floats") {
        assert_eq!(
            py_float_repr(bits(case, "bits")),
            text(case, "repr"),
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn bad_lines_are_refused() {
    let bad = [
        (r#"{"t": 1.0, "kind": "nope", "text": ""}"#, "nope"),
        (r#"{"t": 1.0, "kind": "pause", "text": "600"}"#, "pause"),
        (r#"{"t": 1.0, "kind": "src", "text": 3}"#, "src"),
        (r#"{"t": 1.0, "kind": "endpoint", "text": "x"}"#, "endpoint"),
        (
            r#"{"t": 1.0, "kind": "played", "text": {"track": 0, "tempo": 1.0, "text": "", "delay": 0.0, "x": 1}}"#,
            "played",
        ),
        (
            r#"{"t": 1.0, "kind": "played", "text": {"track": 0, "tempo": 1.0, "text": ""}}"#,
            "played",
        ),
        (
            r#"{"t": 1.0, "kind": "replayed", "text": {"token": [1, 2, "en"], "lang": "en"}}"#,
            "replayed",
        ),
        (r#"{"t": 1.0, "kind": "target", "text": ["en"]}"#, "target"),
    ];
    for (line, kind) in bad {
        let err = LogRecord::parse(line).expect_err(line);
        assert!(err.to_string().contains(kind), "{line}: {err}");
    }
    for line in [
        r#"{"t": 1.0, "kind": "src", "text": "a"} x"#,
        r#"{"t": 1.0, "kind": "src", "text": "a", "more": 1}"#,
        r#"{"t": 1.0, "kind": "src"}"#,
        "not json",
        "",
    ] {
        assert!(LogRecord::parse(line).is_err(), "{line:?} was accepted");
    }
    for event in [
        Event::Audio {
            track: 0,
            pcm: vec![0, 1],
        },
        Event::TtsStart {
            track: 1,
            text: "Xin chào.".into(),
        },
        Event::TtsEnd { track: 0 },
    ] {
        let kind = event.kind();
        let err = LogRecord::at(1.0, event).to_line().expect_err(kind);
        assert!(err.to_string().contains(kind), "{err}");
    }
}

fn table_names(md: &str, heading: &str) -> BTreeSet<String> {
    let start = md
        .find(heading)
        .unwrap_or_else(|| panic!("no {heading} in docs/parity/events.md"));
    let section = &md[start + heading.len()..];
    let section = &section[..section.find("\n## ").unwrap_or(section.len())];
    section
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .map(|l| l[..l.find('`').expect("a closing backtick")].to_string())
        .collect()
}

#[test]
fn table_names_every_event_and_command() {
    let md = read("docs/parity/events.md");
    let kinds: BTreeSet<String> = Event::KINDS.iter().map(|k| k.to_string()).collect();
    assert_eq!(table_names(&md, "## Events"), kinds);

    let g = golden();
    let mut seen: BTreeSet<String> = cases(&g, "lines")
        .iter()
        .map(|c| {
            LogRecord::parse(text(c, "cli"))
                .unwrap()
                .event
                .kind()
                .to_string()
        })
        .collect();
    for event in [
        Event::Audio {
            track: 0,
            pcm: vec![],
        },
        Event::TtsStart {
            track: 0,
            text: String::new(),
        },
        Event::TtsEnd { track: 0 },
        Event::Level(0.5),
    ] {
        seen.insert(event.kind().to_string());
    }
    assert_eq!(seen, kinds, "kinds with no event built or read");

    let names: BTreeSet<String> = Command::NAMES.iter().map(|k| k.to_string()).collect();
    assert_eq!(table_names(&md, "## Commands"), names);
    let token = ReplayToken(1, 7, "en".into());
    let all = [
        Command::Start(Direction::Listen),
        Command::Stop(Direction::Speak),
        Command::Pause(Direction::Listen),
        Command::Resume(Direction::Listen),
        Command::SetLive(Direction::Listen, LiveSetting::Overlap(true)),
        Command::SetCatchUp(1.2),
        Command::SetVoiceGain(Direction::Speak, 0.8),
        Command::Replay {
            direction: Direction::Speak,
            text: "Đọc lại câu này.".into(),
            lang: "en".into(),
            token,
        },
        Command::SetTarget {
            direction: Direction::Speak,
            src: "vi".into(),
            dst: "ja".into(),
        },
    ];
    let built: BTreeSet<String> = all.iter().map(|c| c.name().to_string()).collect();
    assert_eq!(built, names);
}
