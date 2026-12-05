//! `mt-cli devices` against `tests/golden/device_list.json` (what `audio.list_devices` printed for fictional machines)
//! and this machine's endpoints, and the device messages of `--out` with the Rust hint.

#[path = "../src/devices.rs"]
#[allow(dead_code)]
mod devices;

use std::process::Command;

use mt_platform::device::{DeviceTable, Endpoint};
use serde_json::Value;

const HINT: &str = "Run: mt-cli devices";

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/device_list.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/device_list.json is missing: run python tests/golden_test.py --write device_list <label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/device_list.json is not valid JSON")
}

fn number(v: &Value) -> u64 {
    v.as_u64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn table(c: &Value) -> DeviceTable {
    DeviceTable {
        endpoints: c["devices"]
            .as_array()
            .expect("devices")
            .iter()
            .map(|d| Endpoint {
                index: number(&d["index"]) as usize,
                name: d["name"].as_str().expect("name").to_string(),
                inputs: number(&d["in"]) as u16,
                outputs: number(&d["out"]) as u16,
                loopback: d["loopback"].as_bool().expect("loopback"),
                rate: number(&d["rate"]) as u32,
            })
            .collect(),
        default_input: c["default_in"].as_u64().map(|i| i as usize),
        default_output: c["default_out"].as_u64().map(|i| i as usize),
    }
}

/// A copy of `mt-cli` in a folder of its own, away from any `.env` beside the built one.
fn bin() -> std::path::PathBuf {
    static COPY: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    COPY.get_or_init(|| {
        let built = std::path::PathBuf::from(env!("CARGO_BIN_EXE_mt-cli"));
        let dir = std::env::temp_dir().join(format!("mt-cli-devices-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join(built.file_name().unwrap());
        std::fs::copy(&built, &copy).unwrap();
        copy
    })
    .clone()
}

#[test]
fn listing_matches_python_golden() {
    let g = golden();
    let tables = g["tables"].as_array().expect("tables");
    assert!(!tables.is_empty(), "no tables");
    for c in tables {
        assert_eq!(
            devices::listing(&table(c)),
            c["printed"].as_str().expect("printed"),
            "{}",
            c["id"]
        );
    }
}

#[cfg(windows)]
#[test]
fn devices_lists_this_machines_endpoints() {
    let out = Command::new(bin())
        .arg("devices")
        .output()
        .expect("mt-cli runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    let want = devices::listing(&mt_platform::Wasapi.table().expect("the endpoints"));
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
}

#[cfg(windows)]
#[test]
fn a_bad_out_spec_names_mt_cli_devices() {
    let dir = std::env::temp_dir().join(format!("mt-cli-bad-out-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("in.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&src, spec).unwrap();
    for _ in 0..1600 {
        w.write_sample(0i16).unwrap();
    }
    w.finalize().unwrap();
    let bad_index = (mt_platform::Wasapi
        .table()
        .expect("the endpoints")
        .endpoints
        .len()
        + 1000)
        .to_string();
    for (out, want) in [
        (
            "No such device (Orrin)".to_string(),
            format!("No 'out' device matching 'No such device (Orrin)'. {HINT}"),
        ),
        (
            bad_index.clone(),
            format!("Device #{bad_index} is not a WASAPI 'out' device. {HINT}"),
        ),
    ] {
        let run = Command::new(bin())
            .args(["speak", "--file", src.to_str().unwrap(), "--out", &out])
            // the key is checked after the output device opens, as in main.py: none here
            .env_remove("SONIOX_API_KEY")
            .env("SONIOX_STT_URL", "ws://127.0.0.1:9")
            .env("SONIOX_TTS_URL", "ws://127.0.0.1:9")
            .output()
            .expect("mt-cli runs");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(1), "{out:?}: stderr: {stderr}");
        assert_eq!(
            stderr.lines().collect::<Vec<_>>(),
            [want.as_str()],
            "{out:?}"
        );
    }
}
