//! Parity tier 1: `mt_platform::device` against the outputs `mt/audio.py`, `mt/session.py` and `mt/approute.py`
//! recorded in `tests/golden/devices.json`.

use mt_platform::device::{
    DeviceTable, Endpoint, best_match, cable_input, cable_key, cable_mic, same_device,
};
use mt_platform::{DeviceKind, Devices, PlatformError};
use serde_json::{Value, json};

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/devices.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/devices.json is missing: run python tests/golden_test.py --write devices <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/devices.json is not valid JSON")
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

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("a list of names")
        .iter()
        .map(|s| text(s, "name").to_string())
        .collect()
}

fn number(v: &Value) -> u64 {
    v.as_u64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn kind(v: &Value) -> DeviceKind {
    match text(v, "kind") {
        "mic" => DeviceKind::Mic,
        "loopback" => DeviceKind::Loopback,
        "out" => DeviceKind::Out,
        other => panic!("unknown kind {other:?}"),
    }
}

fn table(c: &Value) -> DeviceTable {
    let endpoints = c["devices"]
        .as_array()
        .expect("devices")
        .iter()
        .map(|d| Endpoint {
            index: number(&d["index"]) as usize,
            name: text(&d["name"], "name").to_string(),
            inputs: number(&d["in"]) as u16,
            outputs: number(&d["out"]) as u16,
            loopback: d["loopback"].as_bool().expect("loopback"),
            rate: number(&d["rate"]) as u32,
        })
        .collect();
    DeviceTable {
        endpoints,
        default_input: c["default_in"].as_u64().map(|i| i as usize),
        default_output: c["default_out"].as_u64().map(|i| i as usize),
    }
}

fn error(e: PlatformError) -> Value {
    match e {
        PlatformError::Failed(message) => json!({ "error": message }),
        other => panic!("not a Failed error: {other:?}"),
    }
}

fn run(t: &DeviceTable, op: &Value) -> Value {
    let spec = op[2].as_str();
    match text(&op[0], "op") {
        "find_device" => t
            .find(kind(&op[1]), spec)
            .map_or_else(error, |d| json!({ "index": d.index, "name": d.name })),
        "device_name" => t
            .device_name(kind(&op[1]), spec)
            .map_or_else(error, |name| json!({ "name": name })),
        other => panic!("unknown op {other:?}"),
    }
}

#[test]
fn best_match_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "best_match") {
        let names = strings(&c["names"]);
        let got = best_match(&names, text(&c["spec"], "spec"));
        assert_eq!(json!(got), c["out"], "best_match {}", c["id"]);
    }
}

#[test]
fn find_device_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "tables") {
        let t = table(c);
        let listed = &c["listed"];
        let want = Devices {
            mic: strings(&listed["mic"]),
            loopback: strings(&listed["loopback"]),
            out: strings(&listed["out"]),
        };
        assert_eq!(t.devices(), want, "devices {}", c["id"]);
        for (step, op) in c["ops"].as_array().expect("ops").iter().enumerate() {
            assert_eq!(
                run(&t, &op["op"]),
                op["out"],
                "{} step {step}: {}",
                c["id"],
                op["op"]
            );
        }
    }
}

#[test]
fn cable_names_match_python_golden() {
    let g = golden();
    for c in cases(&g, "cable_key") {
        assert_eq!(
            json!(cable_key(text(&c["in"], "in"))),
            c["out"],
            "cable_key {}",
            c["id"]
        );
    }
    for c in cases(&g, "cable_input") {
        assert_eq!(
            json!(cable_input(text(&c["in"], "in"))),
            c["out"],
            "cable_input {}",
            c["id"]
        );
    }
    for c in cases(&g, "cable_mic") {
        let got = cable_mic(
            &strings(&c["outs"]),
            &strings(&c["mics"]),
            text(&c["play_end"], "play_end"),
        )
        .map_or_else(error, |name| json!({ "name": name }));
        assert_eq!(got, c["out"], "cable_mic {}", c["id"]);
    }
}

#[test]
fn same_device_matches_python_golden() {
    let g = golden();
    let all = cases(&g, "same_device");
    for c in all {
        let got = same_device(
            text(&c["loopback"], "loopback"),
            text(&c["out_name"], "out_name"),
        );
        assert_eq!(json!(got), c["out"], "same_device {}", c["id"]);
    }
    assert!(all.iter().any(|c| c["id"] == "python-same"));
    assert!(all.iter().any(|c| c["id"] == "python-other"));
}

#[test]
fn hidden_stream_fallback_goes_to_the_default_speakers_loopback() {
    let g = golden();
    let c = cases(&g, "tables")
        .iter()
        .find(|c| c["id"] == "hidden-stream-fallback-default-speakers")
        .expect("the hidden-stream fallback table");
    let t = table(c);
    let got = t.find(DeviceKind::Loopback, None).expect("a loopback twin");
    assert_eq!(json!(got.name), c["ops"][0]["out"]["name"]);
}
