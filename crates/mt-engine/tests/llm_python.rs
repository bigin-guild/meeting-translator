//! The call part of `tests/app_test.py`'s `test_llm_deepseek_openrouter`, `test_summary_request` and
//! `test_summary_other_providers`, against fake servers.

mod llm_fake;

use llm_fake::{Fake, FixedClock, UsageFile, env};
use mt_engine::ApiKey;
use mt_engine::llm::{self, Ctx};
use mt_engine::proxy::Proxies;
use serde_json::{Value, json};

fn answer(code: u16, body: Value) -> Value {
    json!({"status": code, "json": body})
}

fn hello() -> Value {
    answer(
        200,
        json!({"choices": [{"message": {"role": "assistant", "content": "  Hello team 👋 \n"}}]}),
    )
}

async fn chat(
    vars: &[(&str, &str)],
    provider: &str,
    key: &str,
    model: &str,
    fast: bool,
) -> Result<String, String> {
    let usage = UsageFile::new();
    let usage_path = usage.path();
    let mut all = vec![("MT_USAGE_PATH", usage_path.as_str())];
    all.extend_from_slice(vars);
    let env = env(&all);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    llm::chat(
        &ctx,
        provider,
        "Translate into English.",
        "Chào cả nhà 👋",
        &ApiKey::from(key),
        model,
        llm::CHAT_TIMEOUT,
        fast,
    )
    .await
    .map_err(|e| e.message())
}

#[tokio::test(flavor = "current_thread")]
async fn test_llm_deepseek_openrouter() {
    let fake = Fake::start(vec![
        hello(),
        hello(),
        answer(
            400,
            json!({"error": {"message": "Reasoning is mandatory for this model"}}),
        ),
        hello(),
        hello(),
        answer(402, json!({"error": {"message": "Insufficient Balance"}})),
        answer(
            200,
            json!({"error": {"message": "Provider returned error", "code": 502}}),
        ),
    ])
    .await;
    let ds = format!("{}/ds", fake.url);
    let or = format!("{}/or/api/v1", fake.url);
    let vars = [
        ("DEEPSEEK_BASE_URL", ds.as_str()),
        ("OPENROUTER_BASE_URL", or.as_str()),
    ];

    assert_eq!(
        chat(&vars, "deepseek", "env-key", "deepseek-flash", true)
            .await
            .unwrap(),
        "Hello team 👋"
    );
    let r = fake.requests();
    assert_eq!(
        (
            r[0][2].as_str().unwrap(),
            r[0][3]["authorization"].as_str().unwrap()
        ),
        ("/ds/chat/completions", "Bearer env-key")
    );
    assert_eq!(r[0][4]["model"], "deepseek-flash");
    assert_eq!(r[0][4]["thinking"], json!({"type": "disabled"}));
    assert!(
        r[0][4]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("English")
    );
    assert!(
        r[0][4]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("Chào cả nhà")
    );

    assert_eq!(
        chat(
            &vars,
            "openrouter",
            "or-key",
            "anthropic/claude-haiku-5.5",
            true
        )
        .await
        .unwrap(),
        "Hello team 👋"
    );
    let r = fake.requests();
    assert_eq!(
        (
            r[1][2].as_str().unwrap(),
            r[1][3]["authorization"].as_str().unwrap()
        ),
        ("/or/api/v1/chat/completions", "Bearer or-key")
    );
    assert_eq!(r[1][4]["reasoning"], json!({"enabled": false}));

    assert_eq!(
        chat(&vars, "openrouter", "k", "must-think", true)
            .await
            .unwrap(),
        "Hello team 👋"
    );
    let r = fake.requests();
    assert_eq!(r.len(), 4, "asked again without the fast fields");
    assert!(r[2][4].get("reasoning").is_some() && r[3][4].get("reasoning").is_none());

    let best = llm::get("deepseek").unwrap().summary_model;
    assert_eq!(
        chat(&vars, "deepseek", "k", best, false).await.unwrap(),
        "Hello team 👋"
    );
    let body = &fake.requests()[4][4];
    assert_eq!(body["model"], "deepseek-v4-pro");
    assert!(body.get("thinking").is_none(), "{body}");

    let broke = chat(&vars, "deepseek", "k", "broke", true)
        .await
        .unwrap_err();
    assert!(broke.contains("hết tiền"), "{broke}");
    let upstream = chat(&vars, "openrouter", "k", "upstream-down", true)
        .await
        .unwrap_err();
    assert_eq!(upstream, "OpenRouter lỗi: Provider returned error");
}

#[tokio::test(flavor = "current_thread")]
async fn test_summary_request() {
    let events = json!([
        ["message_start", {"type": "message_start", "message": {
            "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
            "content": [], "stop_reason": null, "stop_sequence": null,
            "usage": {"input_tokens": 10, "output_tokens": 1}}}],
        ["content_block_start", {"type": "content_block_start", "index": 0,
                                 "content_block": {"type": "text", "text": ""}}],
        ["content_block_delta", {"type": "content_block_delta", "index": 0,
                                 "delta": {"type": "text_delta", "text": "## Tóm tắt\n- Doanh thu tăng"}}],
        ["content_block_stop", {"type": "content_block_stop", "index": 0}],
        ["message_delta", {"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null},
                           "usage": {"output_tokens": 5}}],
        ["message_stop", {"type": "message_stop"}]
    ]);
    let fake = Fake::start(vec![json!({"status": 200, "sse": events})]).await;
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
    let transcript = "**09:00 · Người khác**  \nEN: Revenue grew.  \nVI: Doanh thu tăng.\n";
    let user = format!("<transcript>\n{transcript}\n</transcript>");
    let key = ApiKey::from("test");
    let out = llm::anthropic_stream(
        &ctx,
        "You write meeting minutes.",
        &user,
        Some(&key),
        "claude-opus-5-5",
    )
    .await
    .unwrap();
    assert!(out.text.starts_with("## Tóm tắt"), "{}", out.text);
    let r = fake.requests();
    let b = &r[0][4];
    assert_eq!(r[0][2], "/v1/messages");
    assert_eq!(
        (&b["model"], &b["fallbacks"], &b["stream"]),
        (&json!("claude-opus-5-5"), &json!("default"), &json!(true))
    );
    assert!(
        r[0][3]["anthropic-beta"]
            .as_str()
            .unwrap()
            .contains("server-side-fallback-2026-07-01")
    );
    assert!(
        b["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Revenue grew")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn test_summary_other_providers() {
    let fake = Fake::start(vec![
        answer(200, json!({"choices": [{"message": {"content": "## Tóm tắt\n- OpenAI"}}]})),
        answer(200, json!({"candidates": [{"content": {"parts": [{"text": "## Tóm tắt\n- "}, {"text": "Gemini"}]}}]})),
        answer(401, json!({"error": {"message": "nope"}})),
    ])
    .await;
    let gemini = format!("{}/v1beta", fake.url);
    let vars = [
        ("OPENAI_BASE_URL", fake.url.as_str()),
        ("GEMINI_BASE_URL", gemini.as_str()),
    ];
    assert!(
        chat(&vars, "openai", "k1", "m1", false)
            .await
            .unwrap()
            .ends_with("OpenAI")
    );
    let r = fake.requests();
    assert_eq!(r[0][2], "/chat/completions");
    assert_eq!(
        (&r[0][4]["model"], &r[0][3]["authorization"]),
        (&json!("m1"), &json!("Bearer k1"))
    );
    assert!(
        r[0][4]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("Chào cả nhà")
    );

    let best = llm::get("gemini").unwrap().summary_model;
    assert_eq!(
        chat(&vars, "gemini", "k2", best, false).await.unwrap(),
        "## Tóm tắt\n- Gemini"
    );
    let r = fake.requests();
    assert_eq!(r[1][2], "/v1beta/models/gemini-2.5-pro:generateContent");
    assert_eq!(r[1][3]["x-goog-api-key"], "k2");
    assert!(
        r[1][4]["contents"][0]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Chào cả nhà")
    );
    assert!(r[1][4].get("system_instruction").is_some());

    let err = chat(&vars, "gemini", "x", "bad", false).await.unwrap_err();
    assert!(err.contains("Khoá Google"), "{err}");
}
