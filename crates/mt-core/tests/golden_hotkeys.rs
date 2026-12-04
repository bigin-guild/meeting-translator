//! Parity tier 1: `mt_core::hotkeys` against the outputs `mt/winutil.py` recorded in `tests/golden/hotkeys.json`.

use mt_core::hotkeys::{hotkey_problem, hotkey_spec, parse_hotkey};
use serde_json::{Value, json};

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/hotkeys.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/hotkeys.json is missing: run python tests/golden_test.py --write hotkeys <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/hotkeys.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a [Value] {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn code(v: &Value) -> u32 {
    let n = v.as_u64().unwrap_or_else(|| panic!("{v} is not a code"));
    u32::try_from(n).unwrap_or_else(|_| panic!("{n} is wider than u32"))
}

#[test]
fn parse_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "parse") {
        let id = &case["id"];
        let spec = case["in"].as_str().expect("`in` is not a string");
        let (out, label) = match parse_hotkey(spec) {
            Ok((mods, vk)) => {
                let label = hotkey_spec(mods, vk);
                assert_eq!(
                    parse_hotkey(&label),
                    Ok((mods, vk)),
                    "case {id}: label {label:?} does not parse back"
                );
                (json!({"mods": mods, "vk": vk}), json!(label))
            }
            Err(e) => (json!({"error": e.to_string()}), Value::Null),
        };
        assert_eq!(out, case["out"], "case {id}: parse_hotkey({spec:?})");
        assert_eq!(label, case["spec"], "case {id}: hotkey_spec of {spec:?}");
        assert_eq!(
            json!(hotkey_problem(spec)),
            case["problem"],
            "case {id}: hotkey_problem({spec:?})"
        );
    }
}

#[test]
fn spec_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "spec") {
        let (mods, vk) = (code(&case["in"][0]), code(&case["in"][1]));
        assert_eq!(
            json!(hotkey_spec(mods, vk)),
            case["out"],
            "case {}: hotkey_spec({mods:#x}, {vk:#x})",
            case["id"]
        );
    }
}
