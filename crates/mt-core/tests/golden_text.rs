//! Parity tier 1: `mt_core::text` against the outputs `mt/text.py` recorded in `tests/golden/text.json`.

use mt_core::text::{SentenceBuffer, split_sentences, words};
use serde_json::Value;

fn golden() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/text.json");
    let raw = std::fs::read_to_string(path)
        .expect("tests/golden/text.json is missing: run python tests/golden_test.py --write");
    serde_json::from_str(&raw).expect("tests/golden/text.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a Vec<Value> {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("a list of strings")
        .iter()
        .map(|s| s.as_str().expect("a string").to_owned())
        .collect()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("`{key}` is not a string"))
}

#[test]
fn words_match_python_golden() {
    let g = golden();
    for case in cases(&g, "words") {
        let got: Vec<String> = words(text(case, "in"))
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(got, strings(&case["out"]), "case {}", case["id"]);
    }
}

#[test]
fn split_sentences_match_python_golden() {
    let g = golden();
    for case in cases(&g, "split_sentences") {
        assert_eq!(
            split_sentences(text(case, "in")),
            strings(&case["out"]),
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn sentence_buffer_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "sentence_buffer") {
        let id = &case["id"];
        let max = case["max_chars"].as_u64().expect("max_chars") as usize;
        let mut buf = SentenceBuffer::new(max);
        for (n, op) in case["ops"].as_array().expect("ops").iter().enumerate() {
            match text(op, "op") {
                "push" => assert_eq!(
                    buf.push(text(op, "in")),
                    strings(&op["out"]),
                    "case {id} step {n} push"
                ),
                "flush" => assert_eq!(buf.flush(), strings(&op["out"]), "case {id} step {n} flush"),
                "at_sentence_end" => {
                    let want = op["out"].as_bool().expect("a bool");
                    assert_eq!(
                        buf.at_sentence_end(),
                        want,
                        "case {id} step {n} at_sentence_end"
                    );
                }
                other => panic!("case {id} step {n}: unknown op {other}"),
            }
            assert_eq!(
                buf.pending(),
                text(op, "pending"),
                "case {id} step {n} pending"
            );
        }
    }
}
