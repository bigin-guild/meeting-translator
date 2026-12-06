//! Parity tier 1: the provider table, `get`, `glossary` (`tests/golden/llm.json`), and where base URLs and keys come
//! from.

mod llm_fake;

use std::ffi::OsString;

use llm_fake::{env, golden};
use mt_engine::llm::{self, Kind, PROVIDERS, Term};
use serde_json::{Value, json};

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Anthropic => "anthropic",
        Kind::OpenAi => "openai",
        Kind::Gemini => "gemini",
    }
}

#[test]
fn provider_table_matches_python() {
    let golden = golden();
    let cases = golden["providers"].as_array().unwrap();
    let ids: Vec<&str> = PROVIDERS.iter().map(|p| p.id).collect();
    assert_eq!(json!(ids), cases[0]["names"]);
    for case in &cases[1..] {
        let name = case["name"].as_str().unwrap();
        match llm::get(name) {
            Ok(p) => {
                let no_think: Value = serde_json::from_str(p.no_think).unwrap();
                let got = json!({"id": p.id, "name": p.name, "env": p.env, "summary_model": p.summary_model,
                                 "kind": kind(p.kind), "base_env": p.base_env, "base_url": p.base_url,
                                 "no_think": no_think});
                assert_eq!(got, case["out"], "{name}");
            }
            Err(e) => {
                assert_eq!(e.kind(), "RuntimeError", "{name}");
                assert_eq!(json!(e.message()), case["error"], "{name}");
            }
        }
    }
}

#[test]
fn base_urls_and_keys_follow_the_environment() {
    for p in PROVIDERS.iter().filter(|p| p.kind != Kind::Anthropic) {
        assert_eq!(p.base(&*env(&[])), p.base_url, "{}", p.id);
        assert_eq!(
            p.base(&*env(&[(p.base_env, "http://127.0.0.1:9/proxy//")])),
            "http://127.0.0.1:9/proxy"
        );
        assert_eq!(p.base(&*env(&[(p.base_env, "")])), "");
        let key = llm::api_key(p.id, &*env(&[(p.env, "sk-from-env")])).unwrap();
        assert_eq!(key.expose(), "sk-from-env");
        assert_eq!(llm::api_key(p.id, &*env(&[])).unwrap().expose(), "");
        let other = format!("{}_X", p.env);
        assert_eq!(
            llm::api_key(p.id, &*env(&[(other.as_str(), "x")]))
                .unwrap()
                .expose(),
            ""
        );
    }
    let anthropic = llm::get("anthropic").unwrap();
    assert_eq!(
        (anthropic.env, anthropic.base_env),
        ("ANTHROPIC_API_KEY", "")
    );
    assert_eq!(
        llm::api_key("anthropic", &*env(&[("ANTHROPIC_API_KEY", "k")]))
            .unwrap()
            .expose(),
        "k"
    );
    assert_eq!(
        llm::api_key("xai", &*env(&[])).unwrap_err().message(),
        "Nhà cung cấp không hỗ trợ: xai"
    );
    let not_unicode = move |name: &str| (name == "OPENAI_API_KEY").then(odd_os_string);
    assert_eq!(llm::api_key("openai", &not_unicode).unwrap().expose(), "");
    let odd_base = move |name: &str| (name == "OPENAI_BASE_URL").then(odd_os_string);
    assert_eq!(
        llm::get("openai").unwrap().base(&odd_base),
        "https://api.openai.com/v1"
    );
}

#[cfg(windows)]
fn odd_os_string() -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(&[0x61, 0xD800])
}

#[cfg(not(windows))]
fn odd_os_string() -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(vec![0x61, 0xff])
}

#[test]
fn glossary_matches_python_golden() {
    let golden = golden();
    for case in golden["glossary"].as_array().unwrap() {
        let terms: Option<Vec<Term>> = case["terms"].as_array().map(|ts| {
            ts.iter()
                .map(|t| Term {
                    source: t["source"].as_str().unwrap().into(),
                    target: t["target"].as_str().unwrap().into(),
                })
                .collect()
        });
        assert_eq!(
            json!(llm::glossary(terms.as_deref())),
            case["out"],
            "{}",
            case["id"]
        );
    }
}
