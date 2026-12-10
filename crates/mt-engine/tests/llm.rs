//! Parity tier 3: every call case of `tests/golden/llm.json` played against the port with the same fake server, the
//! requests, the result, the usage lines and (for the summary's streamed call) what the stream gave, compared with what
//! Python did; and redirects, which the port does not follow.

mod llm_fake;

use std::time::Duration;

use llm_fake::{Fake, FixedClock, UsageFile, env, golden};
use mt_engine::ApiKey;
use mt_engine::llm::{self, ApiError, Ctx, Error};
use mt_engine::proxy::Proxies;
use serde_json::{Value, json};

struct Outcome {
    requests: Vec<Value>,
    moved: Vec<Value>,
    result: Value,
    usage: Vec<Value>,
    sdk: Option<Value>,
}

fn error_json(e: &Error) -> Value {
    json!(["error", e.kind(), e.message()])
}

fn sdk_error(e: &ApiError) -> Value {
    let (kind, status) = match e {
        ApiError::Status { code: 401, .. } => ("auth", json!(401)),
        ApiError::Status { code: 429, .. } => ("rate_limit", json!(429)),
        ApiError::Status { code, .. } => ("status", json!(code)),
        ApiError::Timeout => ("timeout", Value::Null),
        ApiError::Connection => ("connection", Value::Null),
    };
    json!(["sdk-error", kind, status, e.message()])
}

async fn run(case: &Value) -> Outcome {
    let base = case["base"].as_str().unwrap();
    let script = llm_fake::ordered_script(case["id"].as_str().unwrap());
    let fake = match base {
        "fake" | "fake//" => Some(Fake::start(script).await),
        _ => None,
    };
    let root = fake
        .as_ref()
        .map_or("http://127.0.0.1:1".to_string(), |f| f.url.clone());
    let usage = UsageFile::new();
    let usage_path = usage.path();
    let f = case["fn"].as_str().unwrap();
    let provider = case["provider"].as_str().unwrap();
    let mut vars: Vec<(String, String)> = vec![("MT_USAGE_PATH".into(), usage_path)];
    if f == "chat" {
        let p = llm::get(provider).unwrap();
        let url = match base {
            "empty" => String::new(),
            "fake//" => format!("{root}/{provider}//"),
            _ => format!("{root}/{provider}"),
        };
        vars.push((p.base_env.into(), url));
    } else {
        vars.push(("ANTHROPIC_BASE_URL".into(), root));
        if let Some(k) = case["env_key"].as_str() {
            vars.push(("ANTHROPIC_API_KEY".into(), k.into()));
        }
    }
    let pairs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let env = env(&pairs);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    let key = ApiKey::from(case["key"].as_str().unwrap());
    let opt_key = (!key.expose().is_empty()).then_some(&key);
    let model = case["model"].as_str().unwrap();
    let mut sdk = None;
    let result = match f {
        "chat" => {
            let timeout = case["timeout"]
                .as_f64()
                .map_or(llm::CHAT_TIMEOUT, Duration::from_secs_f64);
            let fast = case["fast"].as_bool().unwrap();
            let (system, user) = (
                case["system"].as_str().unwrap(),
                case["user"].as_str().unwrap(),
            );
            match llm::chat(&ctx, provider, system, user, &key, model, timeout, fast).await {
                Ok(t) => json!(["ok", t]),
                Err(e) => error_json(&e),
            }
        }
        "anthropic_chat" => {
            let timeout = Duration::from_secs_f64(case["timeout"].as_f64().unwrap());
            let (system, user) = (
                case["system"].as_str().unwrap(),
                case["user"].as_str().unwrap(),
            );
            match llm::anthropic_chat(&ctx, system, user, opt_key, model, timeout).await {
                Ok(t) => json!(["ok", t]),
                Err(e) => error_json(&e),
            }
        }
        _ => {
            // the summary's prompt is C32's: the port is handed the one Python sent
            let sent = case["requests"]
                .get(0)
                .map(|r| r[4].clone())
                .unwrap_or(Value::Null);
            let system = sent["system"].as_str().unwrap_or("");
            let user = format!(
                "<transcript>\n{}\n</transcript>",
                case["user"].as_str().unwrap()
            );
            let out = llm::anthropic_stream(&ctx, system, &user, opt_key, model).await;
            sdk = Some(match &out {
                Ok(m) => json!([["message", m.text, m.stop_reason, m.model]]),
                Err(Error::Anthropic(e)) => json!([sdk_error(e)]),
                Err(e) => json!([error_json(e)]),
            });
            Value::Null
        }
    };
    let (requests, moved) = fake
        .as_ref()
        .map_or((vec![], vec![]), |f| (f.requests(), f.moved()));
    Outcome {
        requests,
        moved,
        result,
        usage: usage.lines(),
        sdk,
    }
}

fn first_difference(case: &Value, got: &Outcome) -> Option<String> {
    let id = case["id"].as_str().unwrap();
    let want_requests = case["requests"].as_array().unwrap();
    if want_requests.len() != got.requests.len() {
        return Some(format!(
            "{id}: {} requests, Python sent {}: {:?}",
            got.requests.len(),
            want_requests.len(),
            got.requests
        ));
    }
    for (n, (w, g)) in want_requests.iter().zip(&got.requests).enumerate() {
        if w != g {
            return Some(format!("{id}: request {n}: golden {w} != port {g}"));
        }
    }
    if case["moved"].as_array().unwrap() != &got.moved {
        return Some(format!("{id}: redirect target got {:?}", got.moved));
    }
    if case["fn"] != "summary" && case["result"] != got.result {
        return Some(format!(
            "{id}: result golden {} != port {}",
            case["result"], got.result
        ));
    }
    if let Some(sdk) = &got.sdk
        && &case["sdk"] != sdk
    {
        return Some(format!("{id}: stream golden {} != port {sdk}", case["sdk"]));
    }
    if case["usage"].as_array().unwrap() != &got.usage {
        return Some(format!(
            "{id}: usage golden {} != port {:?}",
            case["usage"], got.usage
        ));
    }
    None
}

async fn check(anthropic: bool) {
    let golden = golden();
    let mut problems = vec![];
    let mut ran = 0;
    for case in golden["calls"].as_array().unwrap() {
        let tags = case["tags"].as_array().unwrap();
        if tags.contains(&json!("departure")) || (case["fn"] != "chat") != anthropic {
            continue;
        }
        ran += 1;
        let got = run(case).await;
        problems.extend(first_difference(case, &got));
    }
    assert!(ran > 20, "only {ran} cases ran");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[tokio::test(flavor = "current_thread")]
async fn http_providers_match_python_golden() {
    check(false).await;
}

#[tokio::test(flavor = "current_thread")]
async fn anthropic_matches_sdk_golden() {
    check(true).await;
}

// The SDK checks the key inside the request, so `usage.Call` records the TypeError (checked against SDK 2.15 with the
// home folders emptied; the golden has no case without a key).
#[tokio::test(flavor = "current_thread")]
async fn anthropic_without_a_key_writes_its_usage_line() {
    let usage = UsageFile::new();
    let usage_path = usage.path();
    let env = env(&[
        ("MT_USAGE_PATH", &usage_path),
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:1"),
    ]);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    let err = llm::anthropic_chat(&ctx, "s", "u", None, "m", Duration::from_secs(1))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), "TypeError");
    let lines = usage.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["provider"], "anthropic");
    assert_eq!(lines[0]["error"].as_str(), Some(err.message().as_str()));
    assert!(
        err.message()
            .starts_with("\"Could not resolve authentication method.")
    );
}

// httpx reads a reply that is not streamed inside the SDK's retry loop: a body that stalls is a timeout, asked again.
#[tokio::test(flavor = "current_thread")]
async fn anthropic_chat_retries_a_stalled_body_as_a_timeout() {
    let stall = json!({"status": 200, "body_delay": 1.0, "json": {"content": []}});
    let fake = Fake::start(vec![stall.clone(), stall]).await;
    let usage = UsageFile::new();
    let usage_path = usage.path();
    let env = env(&[
        ("MT_USAGE_PATH", &usage_path),
        ("ANTHROPIC_BASE_URL", &fake.url),
    ]);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    let key = ApiKey::from("sk-stall");
    let err = llm::anthropic_chat(&ctx, "s", "u", Some(&key), "m", Duration::from_millis(300))
        .await
        .unwrap_err();
    assert_eq!(err.message(), "Anthropic API trả lời quá lâu, thử lại.");
    assert_eq!(fake.requests().len(), 2);
    let lines = usage.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn redirects_are_not_followed() {
    let golden = golden();
    for case in golden["calls"].as_array().unwrap() {
        if !case["tags"]
            .as_array()
            .unwrap()
            .contains(&json!("departure"))
        {
            continue;
        }
        let got = run(case).await;
        let id = case["id"].as_str().unwrap();
        assert!(
            got.moved.is_empty(),
            "{id}: the redirect was followed: {:?}",
            got.moved
        );
        assert_eq!(got.requests.len(), 1, "{id}");
        assert_eq!(got.result[0], "error", "{id}: {}", got.result);
    }
    for code in [301u16, 302, 307, 308] {
        let step = json!({"status": code, "location": "/moved", "text": ""});
        for provider in [
            "openai",
            "gemini",
            "deepseek",
            "openrouter",
            "anthropic",
            "summary",
        ] {
            let fake = Fake::start(vec![step.clone()]).await;
            let usage = UsageFile::new();
            let usage_path = usage.path();
            let p = llm::get(if provider == "summary" {
                "anthropic"
            } else {
                provider
            })
            .unwrap();
            let base = format!("{}/x", fake.url);
            let env = env(&[
                ("MT_USAGE_PATH", &usage_path),
                (
                    if p.base_env.is_empty() {
                        "ANTHROPIC_BASE_URL"
                    } else {
                        p.base_env
                    },
                    &base,
                ),
            ]);
            let ctx = Ctx {
                env: &*env,
                clock: &FixedClock,
                proxies: &Proxies::default(),
            };
            let key = ApiKey::from("sk-redirect-canary");
            let got = match provider {
                "anthropic" => {
                    llm::anthropic_chat(&ctx, "s", "u", Some(&key), "m", Duration::from_secs(5))
                        .await
                        .map(|_| ())
                }
                "summary" => llm::anthropic_stream(&ctx, "s", "u", Some(&key), "m")
                    .await
                    .map(|_| ()),
                _ => llm::chat(
                    &ctx,
                    provider,
                    "s",
                    "u",
                    &key,
                    "m",
                    Duration::from_secs(5),
                    false,
                )
                .await
                .map(|_| ()),
            };
            let want = match provider {
                "anthropic" => format!("Anthropic API lỗi {code}: Error code: {code}"),
                "summary" => format!("Error code: {code}"),
                _ => format!("{} lỗi {code}", p.name),
            };
            match got {
                Err(e) => assert_eq!(e.message(), want, "{provider} {code}"),
                Ok(()) => panic!("{provider} {code}: a redirect answered the call"),
            }
            assert!(
                fake.moved().is_empty(),
                "{provider} {code}: the redirect target got a request"
            );
            assert_eq!(
                fake.requests().len(),
                1,
                "{provider} {code}: a 3xx is not retried"
            );
        }
    }
}
