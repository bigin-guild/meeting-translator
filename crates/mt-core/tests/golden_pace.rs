//! Parity tier 1: `mt_core::pace::decide` against the outputs `mt/pace.py` recorded in `tests/golden/pace.json`,
//! compared bit for bit.

use mt_core::pace::decide;
use serde_json::Value;

fn golden() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/pace.json");
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/pace.json is missing: run python tests/golden_test.py --write pace <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/pace.json is not valid JSON")
}

/// Python's `repr` of a float, including "nan", "inf", "-inf" and "-0.0".
fn float(v: &Value) -> f64 {
    let s = v.as_str().expect("a float written as a string");
    s.parse().unwrap_or_else(|_| panic!("{s:?} is not a float"))
}

#[test]
fn decide_matches_python_golden() {
    let g = golden();
    let cases = g["decide"].as_array().expect("no `decide` cases");
    assert!(cases.len() > 100, "the grid is missing");
    let (mut dropped, mut kept) = (0, 0);
    for case in cases {
        let id = &case["id"];
        let a = case["in"].as_array().expect("`in` is a list");
        let newer = a[2].as_u64().expect("newer is a count") as usize;
        let got = decide(
            float(&a[0]),
            float(&a[1]),
            newer,
            float(&a[3]),
            float(&a[4]),
            float(&a[5]),
        );
        match case["bits"].as_str() {
            None => {
                dropped += 1;
                assert_eq!(got, None, "case {id}: Python drops the sentence");
            }
            Some(hex) => {
                kept += 1;
                let want = u64::from_str_radix(hex, 16).expect("bits are 16 hex digits");
                let got = got.unwrap_or_else(|| panic!("case {id}: Python keeps the sentence"));
                assert_eq!(
                    got.to_bits(),
                    want,
                    "case {id}: {got:?} != Python's {}",
                    case["out"]
                );
            }
        }
    }
    assert!(
        dropped > 0 && kept > 0,
        "both answers must be in the golden"
    );
}
