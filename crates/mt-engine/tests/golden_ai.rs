//! `tests/golden/ai.json` (mt/summary.py, mt/linetrans.py, mt/mishear.py) against the port: the texts and choices
//! directly, the prompts and replies through the real calls against the fake server, compared character for character.

mod llm_fake;

use llm_fake::{Fake, FixedClock, UsageFile, env};
use mt_core::events::Direction;
use mt_core::transcript::Entry;
use mt_engine::ApiKey;
use mt_engine::llm::{self, Ctx, Kind, Term};
use mt_engine::proxy::Proxies;
use mt_engine::{linetrans, mishear, summary};
use serde_json::{Value, json};

fn golden() -> Value {
    serde_json::from_str(include_str!("../../../tests/golden/ai.json")).expect("ai.json")
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn entry(v: &Value) -> Entry {
    Entry {
        direction: Direction::Listen,
        who: String::new(),
        speaker: None,
        time: 0.0,
        src: s(v, "src").into(),
        dst: s(v, "dst").into(),
        src_lang: s(v, "src_lang").into(),
        dst_lang: s(v, "dst_lang").into(),
        repaired: v.get("repaired").and_then(Value::as_bool).unwrap_or(false),
        id: 0,
    }
}

fn terms(v: &Value) -> Option<Vec<Term>> {
    v.as_array().map(|ts| {
        ts.iter()
            .map(|t| Term {
                source: s(t, "source").into(),
                target: s(t, "target").into(),
            })
            .collect()
    })
}

fn pair(v: &Value) -> Option<(&str, &str)> {
    v.as_array()
        .map(|p| (p[0].as_str().unwrap(), p[1].as_str().unwrap()))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn line_texts_match_python() {
    let g = golden();
    for c in g["entries"].as_array().unwrap() {
        let id = &c["id"];
        let e = entry(&c["entry"]);
        for r in c["ready"].as_array().unwrap() {
            let lang = r[0].as_str().unwrap();
            assert_eq!(
                linetrans::ready_text(&e, lang),
                r[1].as_str(),
                "{id} ready_text {lang}"
            );
        }
        assert_eq!(
            linetrans::source_text(&e),
            c["source"].as_str().unwrap(),
            "{id} source_text"
        );
        assert_eq!(
            linetrans::reference(&e),
            pair(&c["reference"]),
            "{id} reference"
        );
    }
    for c in g["terms"].as_array().unwrap() {
        let given = terms(&c["terms"]);
        let got = linetrans::terms_in(s(c, "text"), given.as_deref());
        let want = terms(&c["out"]).unwrap();
        assert_eq!(got, want, "{} terms_in", c["id"]);
    }
    for c in g["casefold"].as_array().unwrap() {
        assert_eq!(
            mt_core::text::casefold(s(c, "text")),
            s(c, "out"),
            "{} casefold",
            c["id"]
        );
    }
}

#[test]
fn pick_and_constants_match_python() {
    let g = golden();
    for c in g["pick"].as_array().unwrap() {
        let vars: Vec<(String, String)> = c["keys"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
            .collect();
        let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let env = env(&refs);
        assert_eq!(
            linetrans::pick(&linetrans::REPLAY_ORDER, &*env),
            pair(&c["linetrans"]),
            "{} linetrans",
            c["id"]
        );
        assert_eq!(
            mishear::pick(&*env),
            pair(&c["mishear"]),
            "{} mishear",
            c["id"]
        );
    }
    let k = &g["constants"][0];
    let order = |v: &Value| -> Vec<(String, String)> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into()))
            .collect()
    };
    let own = |o: &[(&str, &str)]| -> Vec<(String, String)> {
        o.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    };
    assert_eq!(own(&linetrans::REPLAY_ORDER), order(&k["replay_order"]));
    assert_eq!(own(&mishear::FAST_ORDER), order(&k["fast_order"]));
    assert_eq!(own(&mishear::LANG_EN), order(&k["lang_en"]));
    assert_eq!(
        linetrans::TIMEOUT.as_secs_f64(),
        k["line_timeout"].as_f64().unwrap()
    );
    assert_eq!(
        mishear::TIMEOUT.as_secs_f64(),
        k["mishear_timeout"].as_f64().unwrap()
    );
    assert_eq!(summary::MODEL, s(k, "summary_model"));
    assert_eq!(summary::SYSTEM, s(k, "summary_system"));
    assert_eq!(linetrans::SYSTEM, s(k, "line_system"));
    assert_eq!(mishear::SYSTEM, s(k, "mishear_system"));
}

const BASES: [&str; 5] = [
    "ANTHROPIC_BASE_URL",
    "OPENAI_BASE_URL",
    "GEMINI_BASE_URL",
    "DEEPSEEK_BASE_URL",
    "OPENROUTER_BASE_URL",
];

// The answer the fake gives for the reply the case scripted, in the wire format of the call Python made.
fn reply_step(call: &Value, reply: &Value) -> Value {
    let model = s(call, "model");
    match s(call, "fn") {
        "anthropic_stream" => {
            let mut events = vec![
                json!(["message_start", {"type": "message_start", "message": {
                "id": "msg_1", "type": "message", "role": "assistant", "model": model, "content": [],
                "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 3, "output_tokens": 1}}}]),
            ];
            for (i, b) in reply["blocks"].as_array().unwrap().iter().enumerate() {
                let (kind, text) = (b[0].as_str().unwrap(), b[1].as_str().unwrap());
                if kind == "text" {
                    events.push(
                        json!(["content_block_start", {"type": "content_block_start", "index": i,
                                       "content_block": {"type": "text", "text": ""}}]),
                    );
                    events.push(
                        json!(["content_block_delta", {"type": "content_block_delta", "index": i,
                                       "delta": {"type": "text_delta", "text": text}}]),
                    );
                } else {
                    events.push(
                        json!(["content_block_start", {"type": "content_block_start", "index": i,
                                       "content_block": {"type": kind, kind: text}}]),
                    );
                }
                events.push(
                    json!(["content_block_stop", {"type": "content_block_stop", "index": i}]),
                );
            }
            events.push(json!(["message_delta", {"type": "message_delta",
                               "delta": {"stop_reason": reply["stop_reason"], "stop_sequence": null},
                               "usage": {"output_tokens": 5}}]));
            events.push(json!(["message_stop", {"type": "message_stop"}]));
            json!({"status": 200, "sse": events})
        }
        "anthropic_chat" => json!({"status": 200, "json": {
            "id": "msg_1", "type": "message", "role": "assistant", "model": model,
            "content": [{"type": "text", "text": reply}], "stop_reason": "end_turn",
            "usage": {"input_tokens": 3, "output_tokens": 5}}}),
        _ if llm::get(s(call, "provider")).unwrap().kind == Kind::Gemini => {
            json!({"status": 200, "json": {"candidates": [{"content": {"parts": [{"text": reply}]}}]}})
        }
        _ => json!({"status": 200, "json": {"choices": [{"message": {"content": reply}}]}}),
    }
}

struct Ran {
    requests: Vec<Value>,
    result: Value,
}

async fn run(kind: &str, c: &Value) -> Ran {
    let script = match (&c["call"], &c["reply"]) {
        (Value::Null, _) => vec![],
        (call, reply) => vec![reply_step(call, reply)],
    };
    let fake = Fake::start(script).await;
    let usage = UsageFile::new();
    let mut vars: Vec<(String, String)> = c["keys"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    vars.push(("MT_USAGE_PATH".into(), usage.path()));
    vars.extend(BASES.iter().map(|b| (b.to_string(), fake.url.clone())));
    let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let env = env(&refs);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies: &Proxies::default(),
    };
    let got = match kind {
        "summary" => {
            let key = c["api_key"].as_str().map(ApiKey::from);
            summary::summarize(
                &ctx,
                s(c, "transcript"),
                key.as_ref(),
                s(c, "provider"),
                s(c, "model"),
            )
            .await
        }
        "line" => {
            let given = terms(&c["terms"]);
            linetrans::translate_line(
                &ctx,
                s(c, "text"),
                s(c, "dst"),
                given.as_deref(),
                pair(&c["chosen"]),
                linetrans::TIMEOUT,
                pair(&c["ref"]),
            )
            .await
        }
        _ => {
            mishear::fix(
                &ctx,
                s(c, "before"),
                s(c, "head"),
                s(c, "rest"),
                &strings(&c["langs"]),
                s(c, "dst"),
                s(c, "provider"),
                s(c, "model"),
                mishear::TIMEOUT,
            )
            .await
        }
    };
    let result = match got {
        Ok(text) => json!({"ok": text}),
        Err(e) => json!({"error": [e.kind(), e.message()]}),
    };
    Ran {
        requests: fake.requests(),
        result,
    }
}

const KINDS: [&str; 3] = ["summary", "line", "mishear"];

// What a request carried: model, system, user, the key, and the provider's fields that turn reasoning off.
fn sent(call: &Value, request: &Value) -> Value {
    let (path, headers, body) = (request[2].as_str().unwrap(), &request[3], &request[4]);
    let bearer = |h: &Value| {
        h["authorization"]
            .as_str()
            .map(|a| a.trim_start_matches("Bearer ").to_string())
    };
    match s(call, "fn") {
        "anthropic_stream" | "anthropic_chat" => json!({
            "model": body["model"], "system": body["system"], "user": body["messages"][0]["content"],
            "key": bearer(headers).or_else(|| headers["x-api-key"].as_str().map(String::from)),
        }),
        _ if llm::get(s(call, "provider")).unwrap().kind == Kind::Gemini => {
            let model = path
                .split("/models/")
                .nth(1)
                .and_then(|m| m.split(':').next())
                .unwrap_or("");
            json!({"model": model, "system": body["system_instruction"]["parts"][0]["text"],
                   "user": body["contents"][0]["parts"][0]["text"], "key": headers["x-goog-api-key"]})
        }
        _ => json!({
            "model": body["model"], "system": body["messages"][0]["content"], "user": body["messages"][1]["content"],
            "key": bearer(headers), "reasoning_off": body.get("thinking").is_some() || body.get("reasoning").is_some(),
        }),
    }
}

fn wanted(call: &Value) -> Value {
    let mut want = json!({"model": call["model"], "system": call["system"], "user": call["user"], "key": call["key"]});
    if !s(call, "fn").starts_with("anthropic")
        && llm::get(s(call, "provider")).unwrap().kind != Kind::Gemini
    {
        let p = llm::get(s(call, "provider")).unwrap();
        want["reasoning_off"] = json!(call["fast"].as_bool().unwrap() && p.no_think != "{}");
    }
    want
}

#[tokio::test(flavor = "current_thread")]
async fn prompts_match_python() {
    let g = golden();
    for kind in KINDS {
        for c in g[kind].as_array().unwrap() {
            let id = &c["id"];
            let ran = run(kind, c).await;
            match &c["call"] {
                Value::Null => assert!(ran.requests.is_empty(), "{kind} {id}: no call expected"),
                call => {
                    assert_eq!(ran.requests.len(), 1, "{kind} {id}: {:?}", ran.requests);
                    assert_eq!(sent(call, &ran.requests[0]), wanted(call), "{kind} {id}");
                }
            }
        }
    }
    for c in g["mishear"].as_array().unwrap() {
        let (system, user) = mishear::prompt(
            s(c, "before"),
            s(c, "head"),
            s(c, "rest"),
            &strings(&c["langs"]),
            s(c, "dst"),
        );
        assert_eq!(
            json!([system, user]),
            c["prompt"],
            "mishear {} prompt",
            c["id"]
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn replies_and_errors_match_python() {
    let g = golden();
    for kind in KINDS {
        for c in g[kind].as_array().unwrap() {
            let ran = run(kind, c).await;
            assert_eq!(ran.result, c["result"], "{kind} {}", c["id"]);
        }
    }
}
