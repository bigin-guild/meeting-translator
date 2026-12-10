//! With a logger that records every target at trace, the summary, the line translation and the misheard-sentence
//! repair run replies, error statuses, a timeout and a missing key: the canary key never shows in a log record, an
//! error or a usage line, and the meeting's text never shows in a log record.

mod llm_fake;

use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use llm_fake::{Fake, FixedClock, UsageFile, env};
use log::{LevelFilter, Log, Metadata, Record};
use mt_engine::llm::Ctx;
use mt_engine::proxy::Proxies;
use mt_engine::soniox::RepairRequest;
use mt_engine::{linetrans, mishear, summary};
use serde_json::{Value, json};

const KEY: &str = "mt-fake-key-C32-canary-41f7";
const MEETING: &str = "Doanh-thu-canary-C32-quy-ba";

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;

impl Log for Capture {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        let line = format!("{} {}: {}", record.level(), record.target(), record.args());
        LINES.lock().unwrap().push(line);
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

fn capture() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&CAPTURE).expect("no other logger in this test binary");
        log::set_max_level(LevelFilter::Trace);
    });
}

fn key_forms() -> Vec<String> {
    vec![
        KEY.to_string(),
        format!("Bearer {KEY}"),
        STANDARD.encode(KEY).trim_end_matches('=').to_string(),
        KEY.bytes().map(|b| format!("{b:02x}")).collect(),
    ]
}

fn assert_no_key(what: &str, text: &str) {
    for form in key_forms() {
        assert!(!text.contains(&form), "{what} holds {form:?}:\n{text}");
    }
}

fn reply() -> Value {
    json!({"status": 200, "json": {"choices": [{"message": {"content": "ok"}}],
                                   "candidates": [{"content": {"parts": [{"text": "ok"}]}}],
                                   "id": "m", "type": "message", "role": "assistant", "model": "m",
                                   "stop_reason": "end_turn", "content": [{"type": "text", "text": "ok"}],
                                   "usage": {"input_tokens": 1, "output_tokens": 1}}})
}

fn scripts() -> Vec<Vec<Value>> {
    let err = |code: u16| {
        json!({"status": code, "headers": {"x-should-retry": "false"},
               "json": {"error": {"message": "nope"}}})
    };
    vec![
        vec![reply()],
        vec![err(401)],
        vec![err(500)],
        vec![
            json!({"status": 200, "delay": 1.0, "text": ""}),
            json!({"status": 200, "delay": 1.0, "text": ""}),
        ],
    ]
}

const PROVIDERS: [(&str, &str); 3] = [
    ("anthropic", "ANTHROPIC_API_KEY"),
    ("openai", "OPENAI_API_KEY"),
    ("gemini", "GEMINI_API_KEY"),
];

#[tokio::test(flavor = "current_thread")]
async fn no_key_or_meeting_text_leaks() {
    capture();
    let mut errors = String::new();
    let mut usage_lines = String::new();
    for script in scripts() {
        for (provider, key_var) in PROVIDERS {
            for with_key in [true, false] {
                let fake = Fake::start([&script[..], &script[..], &script[..]].concat()).await;
                let usage = UsageFile::new();
                let usage_path = usage.path();
                let mut vars = vec![
                    ("MT_USAGE_PATH", usage_path.as_str()),
                    ("ANTHROPIC_BASE_URL", fake.url.as_str()),
                    ("OPENAI_BASE_URL", fake.url.as_str()),
                    ("GEMINI_BASE_URL", fake.url.as_str()),
                ];
                if with_key {
                    vars.push((key_var, KEY));
                }
                let env = env(&vars);
                let ctx = Ctx {
                    env: &*env,
                    clock: &FixedClock,
                    proxies: &Proxies::default(),
                };
                let timeout = Duration::from_millis(300);
                let text = format!("EN: {MEETING}.");
                let got = [
                    summary::summarize(&ctx, &text, None, provider, "m").await,
                    linetrans::translate_line(
                        &ctx,
                        &text,
                        "vi",
                        None,
                        Some((provider, "m")),
                        timeout,
                        None,
                    )
                    .await,
                    mishear::fix(
                        &ctx,
                        MEETING,
                        "À",
                        MEETING,
                        &["ko".into()],
                        "vi",
                        provider,
                        "m",
                        timeout,
                    )
                    .await,
                ];
                for g in got {
                    if let Err(e) = g {
                        errors += &format!("{e:?} {e}\n");
                    }
                }
                let map: HashMap<String, OsString> = vars
                    .iter()
                    .map(|(k, v)| (k.to_string(), OsString::from(v)))
                    .collect();
                let repair = mishear::repair(
                    Arc::new(move |n: &str| map.get(n).cloned()),
                    Arc::new(FixedClock),
                    Proxies::default(),
                );
                let req = RepairRequest {
                    before: MEETING.into(),
                    head: "À".into(),
                    rest: MEETING.into(),
                    langs: vec!["ko".into()],
                    dst: "vi".into(),
                };
                // as `Repair::call` runs it: on a plain thread of its own
                let answer = tokio::task::spawn_blocking(move || {
                    std::thread::spawn(move || repair(&req)).join().unwrap()
                })
                .await
                .unwrap();
                if let Err(e) = answer {
                    errors += &format!("{e:?}\n");
                }
                usage_lines += &format!("{:?}\n", usage.lines());
            }
        }
    }
    let logged = LINES.lock().unwrap().join("\n");
    assert_no_key("a log record", &logged);
    assert!(
        !logged.contains(MEETING),
        "a log record holds the meeting text:\n{logged}"
    );
    assert_no_key("usage.jsonl", &usage_lines);
    assert_no_key("an error", &errors);
    assert!(
        errors.contains("nope") && errors.contains("Chưa có khoá"),
        "{errors}"
    );
}
