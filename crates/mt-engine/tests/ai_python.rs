//! `tests/app_test.py`'s `test_linetrans`, `test_mishear_prompt`, `test_summary_request`, `test_summary_other_providers`,
//! `test_mishear` (the AI part) and `test_mishear_saved_only_when_asked`, against fake servers; and what they leave
//! out: the summary's results and error texts, the usage feature of each call, the repair's 2-second limit.

mod llm_fake;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use llm_fake::{Fake, FixedClock, UsageFile, env};
use mt_core::events::{Direction, Event, Mishear, Num};
use mt_core::pricing::LocalTime;
use mt_core::transcript::Entry;
use mt_core::usage;
use mt_engine::ApiKey;
use mt_engine::llm::{Ctx, Term};
use mt_engine::proxy::Proxies;
use mt_engine::soniox::{Output, Repair, Transcriber};
use mt_engine::{linetrans, mishear, summary};
use serde_json::{Value, json};

fn answer(code: u16, body: Value) -> Value {
    json!({"status": code, "json": body})
}

fn openai(text: &str) -> Value {
    answer(200, json!({"choices": [{"message": {"content": text}}]}))
}

fn entry(src: &str, dst: &str, src_lang: &str, dst_lang: &str, repaired: bool) -> Entry {
    Entry {
        direction: Direction::Listen,
        who: String::new(),
        speaker: None,
        time: 0.0,
        src: src.into(),
        dst: dst.into(),
        src_lang: src_lang.into(),
        dst_lang: dst_lang.into(),
        repaired,
        id: 0,
    }
}

fn term(source: &str, target: &str) -> Term {
    Term {
        source: source.into(),
        target: target.into(),
    }
}

/// An environment of these variables plus a fresh usage file and every base URL pointing at the fake.
struct World {
    usage: UsageFile,
    vars: Vec<(String, String)>,
}

impl World {
    fn new(fake: &str, vars: &[(&str, &str)]) -> World {
        let usage = UsageFile::new();
        let mut all: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        all.push(("MT_USAGE_PATH".into(), usage.path()));
        for b in [
            "ANTHROPIC_BASE_URL",
            "OPENAI_BASE_URL",
            "GEMINI_BASE_URL",
            "DEEPSEEK_BASE_URL",
            "OPENROUTER_BASE_URL",
        ] {
            if !vars.iter().any(|(k, _)| *k == b) {
                all.push((b.into(), fake.into()));
            }
        }
        World { usage, vars: all }
    }

    fn env(&self) -> llm_fake::TestEnv {
        let refs: Vec<(&str, &str)> = self
            .vars
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        env(&refs)
    }

    fn shared(&self) -> mishear::SharedEnv {
        let map: HashMap<String, OsString> = self
            .vars
            .iter()
            .map(|(k, v)| (k.clone(), OsString::from(v)))
            .collect();
        Arc::new(move |n: &str| map.get(n).cloned())
    }
}

fn ctx<'a>(env: &'a llm_fake::TestEnv, proxies: &'a Proxies) -> Ctx<'a> {
    Ctx {
        env: &**env,
        clock: &FixedClock,
        proxies,
    }
}

#[tokio::test(flavor = "current_thread")]
async fn test_linetrans() {
    let e = entry("Tôi đồng ý.", "I agree.", "vi", "en", false);
    assert_eq!(linetrans::ready_text(&e, "en"), Some("I agree."));
    assert_eq!(linetrans::ready_text(&e, "vi"), Some("Tôi đồng ý."));
    assert_eq!(linetrans::ready_text(&e, "ko"), None);
    assert_eq!(linetrans::source_text(&e), "Tôi đồng ý.");
    assert_eq!(
        linetrans::source_text(&entry("", "Already English.", "", "", false)),
        "Already English."
    );
    assert_eq!(
        linetrans::ready_text(&entry("Hi.", "Chào.", "auto", "vi", false), "en"),
        None
    );
    assert_eq!(
        linetrans::REPLAY_ORDER[..2],
        [
            ("anthropic", "claude-haiku-5-5"),
            ("openrouter", "anthropic/claude-haiku-5.5")
        ]
    );
    assert_eq!(mishear::FAST_ORDER[0], ("openai", "gpt-5.6-luna"));
    let terms = [term("Rent Roll", "rent roll"), term("cap rate", "cap rate")];
    assert_eq!(
        linetrans::terms_in("Giữ rent roll nhé", Some(&terms)),
        vec![term("Rent Roll", "rent roll")]
    );
    assert_eq!(
        linetrans::reference(&entry("Hi.", "Chào.", "", "vi", false)),
        Some(("vi", "Chào."))
    );
    assert_eq!(
        linetrans::reference(&entry("Hi.", "Hi.", "", "orig", false)),
        None
    );
    let fixed = entry(
        "À, chị mê mấy 보냈어요?",
        "Sáng nay tôi đã gửi email.",
        "",
        "vi",
        true,
    );
    assert_eq!(linetrans::source_text(&fixed), "Sáng nay tôi đã gửi email.");
    assert_eq!(linetrans::reference(&fixed), None);

    let fake = Fake::start(vec![
        openai(" \"저는 동의합니다.\" "),
        openai("Doanh thu tăng ở mọi khu vực.\nChi phí giữ nguyên."),
        openai("Xin chào."),
    ])
    .await;
    let world = World::new(&fake.url, &[("OPENROUTER_API_KEY", "t")]);
    let env = world.env();
    let proxies = Proxies::default();
    let ctx = ctx(&env, &proxies);
    let terms = [term("đồng ý", "동의"), term("rent roll", "rent roll")];
    let out = linetrans::translate_line(
        &ctx,
        "Tôi đồng ý.",
        "ko",
        Some(&terms),
        None,
        linetrans::TIMEOUT,
        Some(("en", "I agree.")),
    )
    .await
    .unwrap();
    assert_eq!(out, "저는 동의합니다.");
    let r = fake.requests();
    assert_eq!(r[0][4]["model"], "anthropic/claude-haiku-5.5");
    let system = r[0][4]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("Korean") && system.contains("동의") && !system.contains("rent roll"));
    assert_eq!(
        r[0][4]["messages"][1]["content"],
        "ORIGINAL: Tôi đồng ý.\nREFERENCE (English): I agree."
    );
    let para = "Revenue grew in every region. Costs stayed flat.";
    assert_eq!(
        linetrans::translate_line(&ctx, para, "vi", None, None, linetrans::TIMEOUT, None)
            .await
            .unwrap(),
        "Doanh thu tăng ở mọi khu vực. Chi phí giữ nguyên."
    );
    let r = fake.requests();
    assert_eq!(r.len(), 2);
    assert_eq!(r[1][4]["model"], "anthropic/claude-haiku-5.5");
    assert!(
        r[1][4]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("sentence or a paragraph")
    );
    linetrans::translate_line(
        &ctx,
        "Hi.",
        "vi",
        None,
        None,
        linetrans::TIMEOUT,
        Some(("vi", "Chào.")),
    )
    .await
    .unwrap();
    assert_eq!(
        fake.requests()[2][4]["messages"][1]["content"],
        "ORIGINAL: Hi."
    );

    let none = World::new(&fake.url, &[]);
    let env = none.env();
    let err = linetrans::translate_line(
        &self::ctx(&env, &proxies),
        "x",
        "ko",
        None,
        None,
        linetrans::TIMEOUT,
        None,
    )
    .await
    .unwrap_err();
    assert!(err.message().contains("khoá"), "{err}");
    assert_eq!(fake.requests().len(), 3);
}

#[test]
fn test_mishear_prompt() {
    let langs = ["en", "ko", "vi"].map(String::from);
    let (system, user) = mishear::prompt("", "À, chị mê mấy", " 보냈어요.", &langs, "vi");
    assert!(system.contains("English or Korean") && system.contains("into Vietnamese"));
    assert_eq!(user, "START: À, chị mê mấy\nREST: 보냈어요.");
    assert!(
        mishear::prompt("As well as for", "Cường can update", "the ECU.", &[], "vi")
            .1
            .starts_with("BEFORE: As well as for\nSTART:")
    );
    assert_eq!(mishear::pick(&*env(&[])), None);
    assert_eq!(
        mishear::pick(&*env(&[
            ("DEEPSEEK_API_KEY", "k"),
            ("OPENROUTER_API_KEY", "k")
        ])),
        Some(("openrouter", "openai/gpt-5.6-luna"))
    );
}

fn sse(events: Value) -> Value {
    json!({"status": 200, "sse": events})
}

fn stream(text: &str, stop: &str) -> Value {
    sse(json!([
        ["message_start", {"type": "message_start", "message": {
            "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
            "content": [], "stop_reason": null, "stop_sequence": null,
            "usage": {"input_tokens": 10, "output_tokens": 1}}}],
        ["content_block_start", {"type": "content_block_start", "index": 0,
                                 "content_block": {"type": "text", "text": ""}}],
        ["content_block_delta", {"type": "content_block_delta", "index": 0,
                                 "delta": {"type": "text_delta", "text": text}}],
        ["content_block_stop", {"type": "content_block_stop", "index": 0}],
        ["message_delta", {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null},
                           "usage": {"output_tokens": 5}}],
        ["message_stop", {"type": "message_stop"}]
    ]))
}

#[tokio::test(flavor = "current_thread")]
async fn test_summary_request() {
    let fake = Fake::start(vec![stream("## Tóm tắt\n- Doanh thu tăng", "end_turn")]).await;
    let world = World::new(&fake.url, &[]);
    let env = world.env();
    let proxies = Proxies::default();
    let out = summary::summarize(
        &ctx(&env, &proxies),
        "**09:00 · Người khác**  \nEN: Revenue grew.  \nVI: Doanh thu tăng.\n",
        Some(&ApiKey::from("test")),
        "anthropic",
        "",
    )
    .await
    .unwrap();
    assert!(out.starts_with("## Tóm tắt"), "{out}");
    let r = fake.requests();
    let b = &r[0][4];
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
    assert_eq!(b["system"], summary::SYSTEM);
}

#[tokio::test(flavor = "current_thread")]
async fn test_summary_other_providers() {
    let fake = Fake::start(vec![
        openai("## Tóm tắt\n- OpenAI"),
        answer(
            200,
            json!({"candidates": [{"content": {"parts": [{"text": "## Tóm tắt\n- "}, {"text": "Gemini"}]}}]}),
        ),
        answer(401, json!({"error": {"message": "nope"}})),
        openai("## Tóm tắt\n- env"),
    ])
    .await;
    let gemini = format!("{}/v1beta", fake.url);
    let world = World::new(
        &fake.url,
        &[("GEMINI_BASE_URL", &gemini), ("OPENAI_API_KEY", "env-key")],
    );
    let env = world.env();
    let proxies = Proxies::default();
    let ctx = ctx(&env, &proxies);
    let t = "EN: Revenue grew.\nVI: Doanh thu tăng.\n";
    let out = summary::summarize(&ctx, t, Some(&ApiKey::from("k1")), "openai", "m1")
        .await
        .unwrap();
    assert!(out.ends_with("OpenAI"), "{out}");
    let r = fake.requests();
    assert_eq!(r[0][2], "/chat/completions");
    assert_eq!(r[0][4]["model"], "m1");
    assert_eq!(r[0][3]["authorization"], "Bearer k1");
    assert!(
        r[0][4]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("Revenue grew")
    );
    assert!(r[0][4].get("reasoning").is_none() && r[0][4].get("thinking").is_none());
    let out = summary::summarize(&ctx, t, Some(&ApiKey::from("k2")), "gemini", "")
        .await
        .unwrap();
    assert!(out.ends_with("Gemini"), "{out}");
    let r = fake.requests();
    assert_eq!(r[1][2], "/v1beta/models/gemini-2.5-pro:generateContent");
    assert_eq!(r[1][3]["x-goog-api-key"], "k2");
    assert!(
        r[1][4]["contents"][0]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Revenue grew")
    );
    assert!(r[1][4].get("system_instruction").is_some());
    let err = summary::summarize(&ctx, t, Some(&ApiKey::from("x")), "gemini", "bad")
        .await
        .unwrap_err();
    assert!(err.message().contains("Khoá Google"), "{err}");
    // no key given: the provider's own variable; no model: its summary model
    summary::summarize(&ctx, t, None, "openai", "")
        .await
        .unwrap();
    let r = fake.requests();
    assert_eq!(r[3][3]["authorization"], "Bearer env-key");
    assert_eq!(r[3][4]["model"], "gpt-5");
}

async fn summarize_with(
    script: Vec<Value>,
    transcript: &str,
    provider: &str,
) -> (Result<String, String>, usize) {
    let fake = Fake::start(script).await;
    let world = World::new(&fake.url, &[]);
    let env = world.env();
    let proxies = Proxies::default();
    let got = summary::summarize(
        &ctx(&env, &proxies),
        transcript,
        Some(&ApiKey::from("test")),
        provider,
        "",
    )
    .await
    .map_err(|e| e.message());
    (got, fake.requests().len())
}

#[tokio::test(flavor = "current_thread")]
async fn summary_results_and_errors_worded_as_python() {
    let t = "EN: Revenue grew.\n";
    assert_eq!(
        summarize_with(
            vec![stream("  ## Tóm tắt\n- A  \n", "end_turn")],
            t,
            "anthropic"
        )
        .await,
        (Ok("## Tóm tắt\n- A".into()), 1)
    );
    assert_eq!(
        summarize_with(vec![stream("", "refusal")], t, "anthropic").await,
        (Err("Claude từ chối tóm tắt nội dung này.".into()), 1)
    );
    assert_eq!(
        summarize_with(vec![stream(" \n ", "end_turn")], t, "anthropic").await,
        (Err("Claude không trả về nội dung.".into()), 1)
    );
    assert_eq!(
        summarize_with(
            vec![stream("## Tóm tắt\n- A", "max_tokens")],
            t,
            "anthropic"
        )
        .await,
        (
            Ok("## Tóm tắt\n- A\n\n_(Bản tóm tắt bị cắt vì quá dài.)_".into()),
            1
        )
    );
    let no_retry = json!({"x-should-retry": "false"});
    let status = |code: u16| {
        json!({"status": code, "headers": no_retry,
               "raw_json": r#"{"type": "error", "error": {"type": "x", "message": "boom"}}"#})
    };
    assert_eq!(
        summarize_with(vec![status(401)], t, "anthropic").await,
        (
            Err("Khoá Anthropic API không hợp lệ (tab Cài đặt).".into()),
            1
        )
    );
    assert_eq!(
        summarize_with(vec![status(429)], t, "anthropic").await,
        (
            Err("Anthropic API đang giới hạn tần suất, thử lại sau ít phút.".into()),
            1
        )
    );
    assert_eq!(
        summarize_with(vec![status(500)], t, "anthropic").await,
        (
            Err("Anthropic API lỗi 500: Error code: 500 - {'type': 'error', 'error': {'type': 'x', 'message': 'boom'}}"
                .into()),
            1
        )
    );
    for (transcript, provider, want) in [
        (
            "",
            "anthropic",
            "Biên bản trống: chưa có câu nào được dịch.",
        ),
        (
            " \n\t\u{3000}",
            "openai",
            "Biên bản trống: chưa có câu nào được dịch.",
        ),
        (t, "mistral", "Nhà cung cấp không hỗ trợ: mistral"),
    ] {
        assert_eq!(
            summarize_with(vec![], transcript, provider).await,
            (Err(want.into()), 0)
        );
    }
    // nothing listening: the SDK's two retries, then the connection message
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    let world = World::new(&closed, &[]);
    let env = world.env();
    let proxies = Proxies::default();
    let err = summary::summarize(
        &ctx(&env, &proxies),
        t,
        Some(&ApiKey::from("test")),
        "anthropic",
        "",
    )
    .await
    .unwrap_err();
    assert_eq!(
        err.message(),
        "Không kết nối được Anthropic API (kiểm tra mạng)."
    );
}

fn features(usage: &UsageFile) -> Vec<String> {
    usage
        .lines()
        .iter()
        .map(|l| l["feature"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "current_thread")]
async fn usage_counts_each_call_under_its_feature() {
    let fake = Fake::start(vec![
        openai("Xin chào."),
        openai("Xin chào."),
        openai("## Tóm tắt"),
        openai("Hi"),
    ])
    .await;
    let world = World::new(&fake.url, &[("OPENAI_API_KEY", "k")]);
    let env = world.env();
    let proxies = Proxies::default();
    let ctx = ctx(&env, &proxies);
    let _outer = usage::feature("listen");
    linetrans::translate_line(&ctx, "Hi.", "vi", None, None, linetrans::TIMEOUT, None)
        .await
        .unwrap();
    mishear::fix(
        &ctx,
        "",
        "À",
        " 보냈어요.",
        &["ko".into()],
        "vi",
        "openai",
        "gpt-5.6-luna",
        mishear::TIMEOUT,
    )
    .await
    .unwrap();
    {
        let _f = usage::feature("summary");
        summary::summarize(&ctx, "EN: Hi.", None, "openai", "")
            .await
            .unwrap();
    }
    mt_engine::llm::chat(
        &ctx,
        "openai",
        "s",
        "u",
        &ApiKey::from("k"),
        "m",
        mt_engine::llm::CHAT_TIMEOUT,
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        features(&world.usage),
        ["line_replay", "mishear", "summary", "listen"]
    );
}

/// A key variable `call` would read as empty (not Unicode) is passed over, as an empty one is.
#[cfg(windows)]
#[test]
fn a_key_that_is_not_unicode_is_passed_over() {
    use std::os::windows::ffi::OsStringExt;
    let broken = OsString::from_wide(&[0xD800]);
    let env = move |n: &str| match n {
        "OPENAI_API_KEY" => Some(broken.clone()),
        "GEMINI_API_KEY" => Some(OsString::from("g")),
        _ => None,
    };
    assert_eq!(
        mishear::pick(&env),
        Some(("gemini", "gemini-3.5-flash-lite"))
    );
    assert_eq!(
        linetrans::pick(&linetrans::REPLAY_ORDER, &env),
        Some(("gemini", "gemini-3.5-flash-lite"))
    );
}

/// Python counts per asyncio task: two calls awaited together on one thread keep their own features, whichever
/// answers first, and the thread's feature is the same afterwards.
#[tokio::test(flavor = "current_thread")]
async fn interleaved_calls_keep_their_own_feature() {
    let fast = Fake::start(vec![answer(
        200,
        json!({"candidates": [{"content": {"parts": [{"text": "Xin chào."}]}}]}),
    )])
    .await;
    let mut late = openai("Sáng nay tôi đã gửi email.");
    late["delay"] = json!(0.3);
    let slow = Fake::start(vec![late, openai("Hi")]).await;
    let world = World::new(
        &slow.url,
        &[
            ("OPENAI_API_KEY", "k"),
            ("GEMINI_API_KEY", "g"),
            ("GEMINI_BASE_URL", &fast.url),
        ],
    );
    let env = world.env();
    let proxies = Proxies::default();
    let ctx = ctx(&env, &proxies);
    let _outer = usage::feature("listen");
    let langs = ["ko".to_string()];
    let (line, fixed) = tokio::join!(
        linetrans::translate_line(
            &ctx,
            "Hi.",
            "vi",
            None,
            Some(("gemini", "gemini-3.5-flash-lite")),
            linetrans::TIMEOUT,
            None,
        ),
        mishear::fix(
            &ctx,
            "",
            "À",
            " 보냈어요.",
            &langs,
            "vi",
            "openai",
            "gpt-5.6-luna",
            mishear::TIMEOUT,
        ),
    );
    line.unwrap();
    fixed.unwrap();
    mt_engine::llm::chat(
        &ctx,
        "openai",
        "s",
        "u",
        &ApiKey::from("k"),
        "m",
        mt_engine::llm::CHAT_TIMEOUT,
        false,
    )
    .await
    .unwrap();
    assert_eq!(features(&world.usage), ["line_replay", "mishear", "listen"]);
}

/// The fake on a runtime of its own, for callers that block (the repair runs on a plain thread).
struct Background {
    url: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    done: Option<std::thread::JoinHandle<Vec<Value>>>,
}

impl Background {
    fn start(script: Vec<Value>) -> Background {
        let (url_tx, url_rx) = std::sync::mpsc::channel();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let done = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let fake = Fake::start(script).await;
                url_tx.send(fake.url.clone()).unwrap();
                let _ = stopped.await;
                fake.requests()
            })
        });
        Background {
            url: url_rx.recv().unwrap(),
            stop: Some(stop),
            done: Some(done),
        }
    }

    fn requests(mut self) -> Vec<Value> {
        let _ = self.stop.take().unwrap().send(());
        self.done.take().unwrap().join().unwrap()
    }
}

fn tok(text: &str, status: &str, lang: &str) -> Value {
    json!({"text": text, "is_final": true, "translation_status": status, "language": lang, "speaker": "1",
           "start_ms": 100, "end_ms": 500})
}

/// The misheard sentence of `test_mishear` through a repair made by `mishear::repair`: its events and how long it took.
fn misheard(world: &World) -> (Vec<Event>, Duration) {
    let repair = mishear::repair(world.shared(), Arc::new(FixedClock), Proxies::default());
    let mut machine = Transcriber::new(true, Some(Repair::new(repair, "vi", Box::new(|| 0.0))));
    let msg = json!({"tokens": [tok("À, chị mê mấy", "none", "vi"), tok(" 보냈어요.", "original", "ko"),
                                tok("Đã gửi.", "translation", "vi"), tok(" 확인하셨어요?", "original", "ko"),
                                tok(" Anh đã kiểm tra chưa?", "translation", "vi"),
                                {"text": "<end>", "is_final": true}]});
    let mut events = Vec::new();
    let started = Instant::now();
    machine
        .message(&msg.to_string(), &mut |o| {
            if let Output::Event(e) = o {
                events.push(e)
            }
        })
        .unwrap();
    (events, started.elapsed())
}

fn mishear_of(events: &[Event]) -> Mishear {
    let found: Vec<&Mishear> = events
        .iter()
        .filter_map(|e| match e {
            Event::Mishear(m) => Some(&**m),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{events:?}");
    found[0].clone()
}

fn dsts(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Dst(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn test_mishear() {
    let fake = Background::start(vec![openai("Sáng nay tôi đã gửi email.")]);
    let world = World::new(
        &fake.url,
        &[("OPENAI_API_KEY", "k"), ("GEMINI_API_KEY", "g")],
    );
    let (events, _) = misheard(&world);
    let r = fake.requests();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0][4]["model"], "gpt-5.6-luna");
    let (system, user) = mishear::prompt("", "À, chị mê mấy", " 보냈어요.", &["ko".into()], "vi");
    assert_eq!(r[0][4]["messages"][0]["content"], system);
    assert_eq!(r[0][4]["messages"][1]["content"], user);
    assert_eq!(
        dsts(&events),
        ["Sáng nay tôi đã gửi email.", " Anh đã kiểm tra chưa?"]
    );
    let m = mishear_of(&events);
    assert_eq!(m.translation.as_deref(), Some("Sáng nay tôi đã gửi email."));
    assert_eq!((m.soniox.as_str(), m.error.as_deref()), ("Đã gửi.", None));
    assert_eq!(world.usage.lines()[0]["feature"], "mishear");

    // no key at all: Soniox's translation is kept
    let fake = Background::start(vec![]);
    let world = World::new(&fake.url, &[]);
    let (events, _) = misheard(&world);
    assert!(fake.requests().is_empty());
    assert_eq!(dsts(&events), ["Đã gửi.", " Anh đã kiểm tra chưa?"]);
    let m = mishear_of(&events);
    assert_eq!(
        (m.translation, m.error.as_deref()),
        (None, Some("chưa có khoá AI nào (tab Cài đặt)"))
    );

    // the AI fails: its message
    let fake = Background::start(vec![answer(401, json!({"error": {"message": "nope"}}))]);
    let world = World::new(&fake.url, &[("OPENAI_API_KEY", "k")]);
    let (events, _) = misheard(&world);
    assert_eq!(fake.requests().len(), 1);
    assert_eq!(dsts(&events), ["Đã gửi.", " Anh đã kiểm tra chưa?"]);
    assert_eq!(
        mishear_of(&events).error.as_deref(),
        Some("Khoá OpenAI (GPT) không hợp lệ (tab Cài đặt).")
    );
}

#[test]
fn mishear_gives_up_after_two_seconds() {
    let mut slow = openai("Quá muộn.");
    slow["delay"] = json!(3.0);
    let fake = Background::start(vec![slow]);
    let world = World::new(&fake.url, &[("OPENAI_API_KEY", "k")]);
    let (events, took) = misheard(&world);
    assert!(
        took >= Duration::from_millis(1900) && took < Duration::from_millis(2800),
        "{took:?}"
    );
    assert_eq!(dsts(&events), ["Đã gửi.", " Anh đã kiểm tra chưa?"]);
    let m = mishear_of(&events);
    assert_eq!((m.translation, m.error.as_deref()), (None, Some("quá 2 s")));
    // the call left behind still ends at its own timeout and is counted, before its usage file goes
    let until = Instant::now() + Duration::from_secs(5);
    while features(&world.usage).is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(features(&world.usage), ["mishear"]);
    drop(fake);
}

fn temp_dir() -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "mt-mishear-save-{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

fn payload() -> Mishear {
    Mishear {
        before: String::new(),
        head: "À, chị mê mấy".into(),
        rest: " 보냈어요.".into(),
        langs: vec!["ko".into()],
        translation: Some("Sáng nay tôi đã gửi email.".into()),
        soniox: "Đã gửi.".into(),
        error: None,
        speaker: Some("2".into()),
        start_ms: Some(Num::Int(100)),
        end_ms: Some(Num::Int(1500)),
        ms: 1400,
        pcm: Some([1u8, 0].repeat(16000)),
        audio: None,
    }
}

const NOW: LocalTime = LocalTime {
    year: 2026,
    month: 12,
    day: 10,
    hour: 9,
    minute: 30,
    second: 15,
};

fn eol() -> &'static str {
    if cfg!(windows) { "\r\n" } else { "\n" }
}

#[test]
fn test_mishear_saved_only_when_asked() {
    let root = temp_dir();
    let d = root.join("logs");
    let p = payload();

    let (out, note) = mishear::save(&d, Direction::Listen, &p, false, false, &NOW, 42);
    assert_eq!(
        (out.pcm.as_ref(), out.audio.as_ref(), note),
        (None, None, None)
    );
    assert!(!d.exists());

    let (out, note) = mishear::save(&d, Direction::Listen, &p, false, true, &NOW, 42);
    assert_eq!(
        (out.pcm.as_ref(), out.audio.as_ref(), note),
        (None, None, None)
    );
    let names: Vec<String> = std::fs::read_dir(&d)
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["mishear.log"]);

    let (out, note) = mishear::save(&d, Direction::Listen, &p, true, false, &NOW, 42);
    assert_eq!(note, None);
    let audio = out.audio.clone().unwrap();
    assert_eq!(audio, "mishear-listen-20261210-093015-042.wav");
    let wav = std::fs::read(d.join(&audio)).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
    assert_eq!(
        u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
        16000
    );
    assert_eq!(
        u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]),
        32000
    );
    assert_eq!(&wav[44..], &[1u8, 0].repeat(16000)[..]);

    let log = std::fs::read_to_string(d.join("mishear.log")).unwrap();
    let line = "20261210-093015  Nghe  Người 2  [ko]  đầu câu “À, chị mê mấy” + “보냈어요.”  →  \
                Sáng nay tôi đã gửi email.  (Soniox: “Đã gửi.”)  (1400 ms)  ";
    assert_eq!(
        log,
        format!(
            "{line}{eol}{line}mishear-listen-20261210-093015-042.wav{eol}",
            eol = eol()
        )
    );

    // Soniox's kept, the AI's error or nothing; another direction and speaker unknown
    let mut kept = payload();
    kept.translation = None;
    kept.error = Some("quá 2 s".into());
    kept.speaker = None;
    kept.langs = vec!["ko".into(), "ja".into()];
    let _ = std::fs::remove_file(d.join("mishear.log"));
    mishear::save(&d, Direction::Speak, &kept, false, true, &NOW, 7);
    kept.error = None;
    mishear::save(&d, Direction::Speak, &kept, false, true, &NOW, 7);
    let log = std::fs::read_to_string(d.join("mishear.log")).unwrap();
    let lines: Vec<&str> = log.split(eol()).collect();
    assert_eq!(
        lines[0],
        "20261210-093015  Nói  Người ?  [ko,ja]  đầu câu “À, chị mê mấy” + “보냈어요.”  →  \
         (giữ bản dịch của Soniox: quá 2 s)  (Soniox: “Đã gửi.”)  (1400 ms)  "
    );
    assert!(lines[1].contains("(giữ bản dịch của Soniox: AI không trả lời)"));

    // the folder cannot be made: told, and the payload still comes back
    let blocked = root.join("file");
    std::fs::write(&blocked, b"x").unwrap();
    let (out, note) = mishear::save(
        &blocked.join("logs"),
        Direction::Listen,
        &p,
        true,
        true,
        &NOW,
        42,
    );
    assert!(
        note.as_deref()
            .is_some_and(|n| n.starts_with("Không lưu được câu bị nghe nhầm: ")),
        "{note:?}"
    );
    assert_eq!(out.translation, p.translation);
    assert_eq!(out.pcm, None);
    let _ = std::fs::remove_dir_all(&root);
}
