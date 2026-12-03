//! Parity tier 1: `mt_core::fillers` against the outputs `mt/fillers.py` recorded in `tests/golden/fillers.json`.

use mt_core::fillers::{Repeats, backchannel, clean, live};
use serde_json::Value;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/fillers.json"
    );
    let raw = std::fs::read_to_string(path)
        .expect("tests/golden/fillers.json is missing: run python tests/golden_test.py --write fillers <baseline label>");
    serde_json::from_str(&raw).expect("tests/golden/fillers.json is not valid JSON")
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

#[test]
fn clean_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "clean") {
        assert_eq!(
            clean(text(case, "in")),
            text(case, "out"),
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn live_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "live") {
        assert_eq!(
            live(text(case, "in")),
            text(case, "out"),
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn backchannel_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "backchannel") {
        assert_eq!(
            backchannel(text(case, "in")),
            case["out"].as_bool().expect("a bool"),
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn repeats_match_python_golden() {
    let g = golden();
    let mut defaults = 0;
    for case in cases(&g, "repeats") {
        let id = &case["id"];
        let mut r = match (case["window"].as_f64(), case["max_words"].as_u64()) {
            (None, None) => {
                defaults += 1;
                Repeats::default()
            }
            (Some(window), Some(max_words)) => Repeats::new(window, max_words as usize),
            _ => panic!("case {id}: window and max_words go together"),
        };
        let ops = case["ops"].as_array().expect("ops");
        assert!(!ops.is_empty(), "case {id}: no ops");
        for (n, op) in ops.iter().enumerate() {
            assert_eq!(
                r.again(text(op, "in"), op["now"].as_f64().expect("now")),
                op["out"].as_bool().expect("a bool"),
                "case {id} step {n}"
            );
        }
    }
    assert!(defaults > 0, "no script uses the default window");
}
