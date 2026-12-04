//! Parity tier 1: `mt_core::voices` against the outputs `mt/soniox.py` recorded in `tests/golden/voices.json`.

use mt_core::voices::{
    BUILTIN_VOICES, GENDER_VOICES, Gender, SPEAKER_VOICES, VOICE_GENDER, Voices, check_voice,
    voice_gender, voice_list,
};
use serde_json::{Value, json};

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/voices.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/voices.json is missing: run python tests/golden_test.py --write voices <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/voices.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a [Value] {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn text<'a>(v: &'a Value, what: &str) -> &'a str {
    v.as_str()
        .unwrap_or_else(|| panic!("`{what}` is not a string: {v}"))
}

fn gender(v: &Value) -> Option<Gender> {
    match v.as_str() {
        None => None,
        Some("m") => Some(Gender::M),
        Some("f") => Some(Gender::F),
        Some(other) => panic!("unknown gender {other:?}"),
    }
}

fn pairs(list: &[(String, String)]) -> Value {
    json!(list.iter().map(|(k, v)| [k, v]).collect::<Vec<_>>())
}

#[test]
fn tables_match_python_golden() {
    let g = golden();
    let t = &cases(&g, "tables")[0];
    assert_eq!(json!(SPEAKER_VOICES), t["speaker_voices"]);
    assert_eq!(json!(BUILTIN_VOICES), t["builtin_voices"]);
    let genders: Vec<_> = VOICE_GENDER
        .iter()
        .map(|(v, g)| json!([v, g.as_str()]))
        .collect();
    assert_eq!(json!(genders), t["voice_gender"]);
    let by_gender: Vec<_> = GENDER_VOICES
        .iter()
        .map(|(g, vs)| json!([g.as_str(), vs]))
        .collect();
    assert_eq!(json!(by_gender), t["gender_voices"]);
    for (v, g) in VOICE_GENDER {
        assert_eq!(voice_gender(v), Some(g), "{v}");
    }
    assert_eq!(voice_gender("maya"), None);
}

#[test]
fn voice_list_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "voice_list") {
        assert_eq!(
            json!(voice_list(text(&case["in"], "in"))),
            case["out"],
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn check_voice_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "check_voice") {
        assert_eq!(
            json!(check_voice(text(&case["in"], "in"))),
            case["out"],
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn voices_match_python_golden() {
    let g = golden();
    for case in cases(&g, "voices") {
        let id = &case["id"];
        let given = text(&case["voices"], "voices");
        let pool: Option<Vec<&str>> = case["pool"]
            .as_array()
            .map(|p| p.iter().map(|v| text(v, "pool")).collect());
        let fresh = || match &pool {
            None => Voices::new(given),
            Some(p) => Voices::with_pool(given, p),
        };
        let mut v = fresh();
        assert_eq!(json!(v.order()), case["order"], "case {id}: order");
        assert_eq!(v.main(), text(&case["main"], "main"), "case {id}: main");
        for (n, step) in case["ops"].as_array().expect("ops").iter().enumerate() {
            let op = step["op"].as_array().expect("an op");
            let out = match text(&op[0], "op") {
                "reset" => {
                    v = fresh();
                    Value::Null
                }
                "get" => json!(v.get(op[1].as_str(), gender(&op[2]))),
                "other_kind" => json!(v.other_kind(
                    op[1].as_str(),
                    gender(&op[2]).expect("other_kind needs a gender")
                )),
                other => panic!("case {id}: unknown op {other:?}"),
            };
            assert_eq!(out, step["out"], "case {id} step {n}: result");
            assert_eq!(pairs(v.of()), step["of"], "case {id} step {n}: of");
            assert_eq!(pairs(v.alt()), step["alt"], "case {id} step {n}: alt");
        }
    }
}

#[test]
fn voice_of_reads_the_assignment() {
    let mut v = Voices::new("Maya");
    assert_eq!(v.voice_of("1"), None);
    v.get(Some("1"), None);
    assert_eq!(v.voice_of("1"), Some("Maya"));
}
