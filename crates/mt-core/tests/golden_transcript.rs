//! Parity tier 1: `mt_core::transcript` against what `mt/transcript.py` told its listeners, asked its echo check and
//! wrote to its minutes after every step of the fictional event scripts recorded in `tests/golden/transcript.json`.
//! Each event reaches the transcript through its line in the event log (`mt_core::events::LogRecord`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mt_core::events::{Direction, LogRecord};
use mt_core::transcript::{Clock, EchoCheck, EntryIds, LocalTime, Transcript};
use serde_json::{Value, json};

/// The golden script's clock: wall and monotonic time set per step, `localtime` as UTC (`time.gmtime`).
#[derive(Clone)]
struct FixedClock(Arc<Mutex<(f64, f64)>>);

impl FixedClock {
    fn set(&self, now: &Value) {
        *self.0.lock().unwrap() = (
            now[0].as_f64().expect("wall"),
            now[1].as_f64().expect("monotonic"),
        );
    }
}

impl Clock for FixedClock {
    fn time(&self) -> f64 {
        self.0.lock().unwrap().0
    }

    fn monotonic(&self) -> f64 {
        self.0.lock().unwrap().1
    }

    fn local(&self, t: f64) -> LocalTime {
        let secs = t.floor() as i64;
        let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
        // days since 1970-01-01 to a civil date (H. Hinnant's algorithm)
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        LocalTime {
            year,
            month,
            day,
            hour: (rest / 3600) as u32,
            minute: (rest % 3600 / 60) as u32,
            second: (rest % 60) as u32,
        }
    }
}

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/transcript.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/transcript.json is missing: run python tests/golden_test.py --write transcript <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/transcript.json is not valid JSON")
}

/// Bytes as Python's text mode writes `\n`.
fn platform_bytes(text: &str) -> Vec<u8> {
    if cfg!(windows) {
        text.replace('\n', "\r\n").into_bytes()
    } else {
        text.as_bytes().to_vec()
    }
}

/// The file with the platform's line ends turned back into `\n`, as the golden records it.
fn file_text(path: &Path) -> String {
    let raw = String::from_utf8(std::fs::read(path).expect("read the minutes")).expect("UTF-8");
    if cfg!(windows) {
        raw.replace("\r\n", "\n")
    } else {
        raw
    }
}

fn direction(op: &Value) -> Direction {
    match op["dir"].as_str() {
        Some("speak") => Direction::Speak,
        Some("listen") | None => Direction::Listen,
        Some(other) => panic!("direction {other}"),
    }
}

struct Run {
    root: PathBuf,
    folder: Option<PathBuf>,
    title: String,
    echoes: Option<Vec<String>>,
    broken_listener: bool,
    listener: bool,
    ids: EntryIds,
    clock: FixedClock,
    told: Arc<Mutex<Vec<Value>>>,
    calls: Arc<Mutex<Vec<Value>>>,
}

impl Run {
    fn make(&self) -> Transcript<FixedClock> {
        let echo: Option<EchoCheck> = self.echoes.clone().map(|echoes| {
            let calls = Arc::clone(&self.calls);
            Box::new(
                move |original: &str, now: f64, since: f64, span: Option<(f64, f64)>| {
                    calls.lock().unwrap().push(json!([
                        original,
                        now,
                        since,
                        span.map(|(a, b)| vec![a, b])
                    ]));
                    echoes.iter().any(|e| e == original)
                },
            ) as EchoCheck
        });
        let mut t = Transcript::new(
            self.folder.as_deref(),
            &self.title,
            echo,
            self.ids.clone(),
            self.clock.clone(),
        )
        .expect("a transcript");
        if self.broken_listener {
            t.add_listener(Box::new(|_| Err("window gone".to_string())));
        }
        if self.listener {
            let told = Arc::clone(&self.told);
            t.add_listener(Box::new(move |item| {
                told.lock()
                    .unwrap()
                    .push(serde_json::to_value(item).expect("an item serializes"));
                Ok(())
            }));
        }
        t
    }
}

fn path_name(t: &Transcript<FixedClock>) -> Value {
    json!(
        t.path()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
    )
}

fn run_script(script: &Value) {
    let id = script["id"].as_str().expect("id");
    let root =
        std::env::temp_dir().join(format!("mt-golden-transcript-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a temp folder");
    let run = Run {
        folder: script["folder"].as_str().map(|f| root.join(f)),
        root,
        title: script["title"].as_str().expect("title").to_string(),
        echoes: script["echo"].as_array().map(|a| {
            a.iter()
                .map(|e| e.as_str().expect("echo").to_string())
                .collect()
        }),
        broken_listener: script["broken_listener"]
            .as_bool()
            .expect("broken_listener"),
        listener: script["listener"].as_bool().expect("listener"),
        ids: EntryIds::new(),
        clock: FixedClock(Arc::new(Mutex::new((0.0, 0.0)))),
        told: Arc::default(),
        calls: Arc::default(),
    };
    let start = &script["start"];
    run.clock.set(&start["now"]);
    let mut t = run.make();
    assert_eq!(path_name(&t), start["path"], "script {id}: file name");
    let mut prev: (Option<PathBuf>, Option<String>) =
        (t.path().map(Path::to_path_buf), t.path().map(file_text));
    assert_eq!(json!(prev.1), start["wrote"], "script {id}: header");
    let ops = script["ops"].as_array().expect("ops");
    assert!(!ops.is_empty(), "script {id}: no ops");
    for (n, op) in ops.iter().enumerate() {
        run.clock.set(&op["now"]);
        run.told.lock().unwrap().clear();
        run.calls.lock().unwrap().clear();
        let d = direction(op);
        let done = match op["kind"].as_str().expect("kind") {
            "set_langs" => {
                let p = op["payload"].as_array().expect("two values");
                t.set_langs(d, p[0].as_str().unwrap(), p[1].as_str().unwrap());
                Ok(())
            }
            "set_gender" => {
                let p = op["payload"].as_array().expect("two values");
                t.set_gender(d, p[0].as_str().unwrap(), p[1].as_str());
                Ok(())
            }
            "tick" => t.tick(),
            "note" => t.note(op["payload"].as_str().expect("a note")),
            "aside" => t.aside(op["payload"].as_str().expect("an aside")),
            "close" => t.close(),
            "wait" => Ok(()),
            "restart" => {
                t = run.make();
                Ok(())
            }
            _ => {
                let record = LogRecord::parse(op["line"].as_str().expect("line"))
                    .unwrap_or_else(|e| panic!("script {id} step {n}: {e}"));
                t.feed(d, &record.event)
            }
        };
        done.unwrap_or_else(|e| panic!("script {id} step {n}: {e}"));
        let text = t.path().map(file_text);
        let path = t.path().map(Path::to_path_buf);
        let wrote = match (&text, &prev) {
            (None, _) => Value::Null,
            (Some(now), (p, Some(before))) if *p == path && now.starts_with(before.as_str()) => {
                json!([false, &now[before.len()..]])
            }
            (Some(now), _) => json!([true, now]),
        };
        prev = (path, text);
        let got = json!({
            "told": *run.told.lock().unwrap(),
            "echo": *run.calls.lock().unwrap(),
            "path": path_name(&t),
            "wrote": wrote,
            "lines": t.lines(),
            "echo_dropped": t.echo_dropped(),
        });
        for key in ["told", "echo", "path", "wrote", "lines", "echo_dropped"] {
            assert_eq!(
                got[key], op[key],
                "script {id} step {n} ({}): {key}",
                op["kind"]
            );
        }
    }
    let end = &script["end"];
    let mut files = serde_json::Map::new();
    let mut stack = vec![run.root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("list the folder") {
            let p = entry.expect("an entry").path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "md") {
                let rel = p.strip_prefix(&run.root).unwrap();
                let name = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let want = end["files"][&name]
                    .as_str()
                    .unwrap_or_else(|| panic!("script {id}: {name} is not in the golden"));
                assert_eq!(
                    std::fs::read(&p).unwrap(),
                    platform_bytes(want),
                    "script {id}: bytes of {name}"
                );
                files.insert(name, json!(file_text(&p)));
            }
        }
    }
    assert_eq!(Value::Object(files), end["files"], "script {id}: files");
    assert_eq!(
        json!(t.text().expect("text")),
        end["text"],
        "script {id}: text()"
    );
    drop(t);
    let _ = std::fs::remove_dir_all(&run.root);
}

#[test]
fn transcript_matches_python_golden() {
    let g = golden();
    let scripts = g["scripts"].as_array().expect("scripts");
    assert!(!scripts.is_empty(), "no scripts");
    for script in scripts {
        run_script(script);
    }
}
