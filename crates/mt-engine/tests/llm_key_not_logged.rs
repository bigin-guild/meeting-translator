//! With a logger that records every target at trace, the AI calls run replies, each class of error, a timeout, a
//! retry and a redirect: the canary key and the environment values read never show in a log record, an error, a
//! `Debug` output or a usage line. And the dependency graph keeps the key out of logs: no h2, no tracing subscriber,
//! tracing compiled out.

mod llm_fake;

use std::sync::{Mutex, Once};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use llm_fake::{Fake, FixedClock, UsageFile, env};
use log::{LevelFilter, Log, Metadata, Record};
use mt_engine::ApiKey;
use mt_engine::llm::{self, Ctx, PROVIDERS};
use mt_engine::proxy::Proxies;
use serde_json::{Value, json};

const KEY: &str = "mt-fake-key-C31-canary-9d41";
const ENV_KEY: &str = "mt-env-key-C31-canary-77ac";
// A base URL override with no scheme: urllib's ValueError would quote it whole.
const BASE: &str = "mt-base-C31-canary-5e2b.invalid/v1";

fn key() -> ApiKey {
    ApiKey::from(KEY)
}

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

/// The secret, `Bearer <secret>`, its base64 (standard and URL-safe, at each byte offset inside a longer payload) and
/// its hex in both cases.
fn forms(secret: &str) -> Vec<String> {
    let mut forms = vec![secret.to_string(), format!("Bearer {secret}")];
    for engine in [&STANDARD, &URL_SAFE] {
        for offset in 0..3 {
            let mut bytes = vec![0u8; offset];
            bytes.extend_from_slice(secret.as_bytes());
            let encoded = engine.encode(&bytes);
            let encoded = encoded.trim_end_matches('=');
            let start = if offset == 0 { 0 } else { 4 };
            forms.push(encoded[start..encoded.len() - 4].to_string());
        }
    }
    let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
    forms.push(hex.to_uppercase());
    forms.push(hex);
    forms
}

fn assert_clean(what: &str, text: &str, secrets: &[&str]) {
    for secret in secrets {
        for form in forms(secret) {
            assert!(!text.contains(&form), "{what} holds {form:?}:\n{text}");
        }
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
    let err = |code: u16| json!({"status": code, "json": {"error": {"message": "nope"}}});
    let mut out = vec![
        vec![reply()],
        vec![json!({"status": 302, "location": "/moved", "text": ""})],
    ];
    out.extend([400, 401, 402, 404, 429, 500, 503].map(|c| vec![err(c), err(c), err(c)]));
    out.push(vec![
        json!({"status": 200, "delay": 1.0, "text": ""}),
        json!({"status": 200, "delay": 1.0, "text": ""}),
    ]);
    out.push(vec![json!({"drop": true}), reply()]);
    out
}

#[tokio::test(flavor = "current_thread")]
async fn the_key_and_env_never_show() {
    capture();
    let mut seen = String::new();
    for script in scripts() {
        for p in PROVIDERS.iter() {
            for streamed in [false, true] {
                if streamed && p.id != "anthropic" {
                    continue;
                }
                let fake = Fake::start(script.clone()).await;
                let usage = UsageFile::new();
                let usage_path = usage.path();
                let base_var = if p.base_env.is_empty() {
                    "ANTHROPIC_BASE_URL"
                } else {
                    p.base_env
                };
                let env = env(&[
                    ("MT_USAGE_PATH", &usage_path),
                    (base_var, &fake.url),
                    ("ANTHROPIC_API_KEY", ENV_KEY),
                ]);
                let ctx = Ctx {
                    env: &*env,
                    clock: &FixedClock,
                    proxies: &Proxies::default(),
                };
                let key = ApiKey::from(KEY);
                let timeout = Duration::from_millis(300);
                let out = match (p.id, streamed) {
                    ("anthropic", false) => format!(
                        "{:?}",
                        llm::anthropic_chat(&ctx, "s", "u", Some(&key), "m", timeout).await
                    ),
                    ("anthropic", true) => format!(
                        "{:?}",
                        llm::anthropic_stream(&ctx, "s", "u", None, "m").await
                    ),
                    _ => {
                        let r = llm::chat(&ctx, p.id, "s", "u", &key, "m", timeout, true).await;
                        format!(
                            "{r:?} {}",
                            r.as_ref().err().map(|e| e.message()).unwrap_or_default()
                        )
                    }
                };
                seen += &out;
                seen += &std::fs::read_to_string(&usage.0).unwrap_or_default();
                for r in fake.requests() {
                    let auth = r[3]["authorization"]
                        .as_str()
                        .or(r[3]["x-goog-api-key"].as_str());
                    assert!(
                        auth.is_some_and(|a| a.contains(KEY) || a.contains(ENV_KEY)),
                        "the key was not sent: {r}"
                    );
                }
            }
        }
    }
    let bad = ApiKey::from(format!("{KEY}\r\nx-evil: 1").as_str());
    let env = env(&[
        ("OPENAI_BASE_URL", "http://127.0.0.1:1"),
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:1"),
    ]);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    let r = llm::chat(
        &ctx,
        "openai",
        "s",
        "u",
        &bad,
        "m",
        Duration::from_secs(1),
        false,
    )
    .await;
    seen += &format!("{r:?}");
    let r = llm::anthropic_chat(&ctx, "s", "u", Some(&bad), "m", Duration::from_secs(1)).await;
    seen += &format!("{r:?}");
    let usage = UsageFile::new();
    let usage_path = usage.path();
    let env = llm_fake::env(&[("MT_USAGE_PATH", &usage_path), ("OPENAI_BASE_URL", BASE)]);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    let r = llm::chat(
        &ctx,
        "openai",
        "s",
        "u",
        &key(),
        "m",
        Duration::from_secs(1),
        false,
    )
    .await;
    assert_eq!(
        r.as_ref().err().map(|e| e.kind()),
        Some("ValueError"),
        "{r:?}"
    );
    seen += &format!(
        "{r:?} {}",
        r.as_ref().err().map(|e| e.message()).unwrap_or_default()
    );
    seen += &std::fs::read_to_string(&usage.0).unwrap_or_default();
    seen += &format!("{:?}", PROVIDERS);
    let logged = LINES.lock().unwrap().join("\n");
    assert_clean(
        "the errors, Debug output and usage lines",
        &seen,
        &[KEY, ENV_KEY, BASE],
    );
    assert_clean("the log", &logged, &[KEY, ENV_KEY, BASE]);
}

#[test]
fn no_h2_and_tracing_compiled_out() {
    let lock = include_str!("../../../Cargo.lock");
    let packages: Vec<&str> = lock.split("[[package]]").skip(1).collect();
    let name = |p: &str| {
        p.lines()
            .find_map(|l| l.strip_prefix("name = \""))
            .map(|n| n.trim_end_matches('"').to_string())
            .unwrap()
    };
    let names: Vec<String> = packages.iter().map(|p| name(p)).collect();
    for banned in ["h2", "tracing-subscriber", "tracing-log"] {
        assert!(
            !names.iter().any(|n| n == banned),
            "{banned} is in Cargo.lock"
        );
    }
    let tracing = packages
        .iter()
        .find(|p| name(p) == "tracing")
        .expect("tracing (from hyper-util)");
    assert!(
        !tracing.contains("\"log\""),
        "tracing's log feature is on:\n{tracing}"
    );
    assert_eq!(
        tracing::level_filters::STATIC_MAX_LEVEL,
        tracing::level_filters::LevelFilter::OFF
    );
    let manifest = include_str!("../Cargo.toml");
    let dep = |n: &str| {
        manifest
            .lines()
            .find(|l| l.starts_with(&format!("{n} = ")))
            .unwrap_or("")
    };
    assert!(
        dep("reqwest").contains("default-features = false"),
        "{}",
        dep("reqwest")
    );
    assert!(
        dep("tracing").contains("\"max_level_off\"")
            && dep("tracing").contains("\"release_max_level_off\"")
    );
}
