//! Parity tier 1: `mt_core::settings` against what `mt/settings.py` recorded in `tests/golden/settings.json`: the
//! text `save` writes for each loaded or built settings, `snapshot` and `apply_profile`, and the settings paths.

use std::path::{Path, PathBuf};

use mt_core::pyjson;
use mt_core::settings::{self, PyError, Settings};
use serde_json::Value;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/settings.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/settings.json is missing: run python tests/golden_test.py --write settings <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/settings.json is not valid JSON")
}

fn corpus() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/settings_cases.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("settings_cases.json"))
        .expect("corpus JSON")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mt-settings-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

/// The first line where two texts differ, for a readable failure.
fn first_difference(want: &str, got: &str) -> String {
    for (n, (w, g)) in want.lines().zip(got.lines()).enumerate() {
        if w != g {
            return format!("line {}: Python {w:?}, Rust {g:?}", n + 1);
        }
    }
    format!(
        "Python has {} lines, Rust {}",
        want.lines().count(),
        got.lines().count()
    )
}

fn check(id: &str, want: &Value, got: Result<Settings, PyError>) {
    match (want.get("raises").and_then(Value::as_str), got) {
        (Some(err), Ok(_)) => panic!("case {id}: Python raises {err}, Rust loaded"),
        (Some(err), Err(e)) => assert_eq!(e.name(), err, "case {id}"),
        (None, Err(e)) => panic!("case {id}: Rust raised {}, Python loaded", e.name()),
        (None, Ok(s)) => {
            let text = want["text"].as_str().expect("text");
            let got = settings::dumps(&s);
            assert!(got == text, "case {id}: {}", first_difference(text, &got));
            let ptt = [s.listen.ptt(), s.speak.ptt()];
            let want_ptt = [want["ptt"][0].as_bool(), want["ptt"][1].as_bool()];
            assert_eq!(want_ptt, ptt.map(Some), "case {id}: ptt");
        }
    }
}

fn file_bytes(case: &Value) -> Option<Vec<u8>> {
    if case.get("missing").is_some() {
        return None;
    }
    if let Some(text) = case.get("file").and_then(Value::as_str) {
        return Some(text.as_bytes().to_vec());
    }
    let hex = case["file_hex"]
        .as_str()
        .expect("file, file_hex or missing");
    Some(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
            .collect(),
    )
}

/// What `load` gives for a file holding `text`, through a real file.
fn load_text(dir: &Path, text: &str) -> Result<Settings, PyError> {
    let p = dir.join("settings.json");
    std::fs::write(&p, text).expect("write");
    settings::load(&p)
}

#[test]
fn load_matches_python_golden() {
    let (g, c) = (golden(), corpus());
    let dir = scratch("load");
    let cases = c["load"].as_array().expect("load cases");
    let want = g["load"].as_array().expect("load golden");
    assert_eq!(cases.len(), want.len(), "corpus and golden differ in size");
    for (case, want) in cases.iter().zip(want) {
        let id = case["id"].as_str().expect("id");
        assert_eq!(want["id"], case["id"]);
        let p = dir.join(format!("{id}.json"));
        if let Some(bytes) = file_bytes(case) {
            std::fs::write(&p, bytes).expect("write");
        }
        check(id, want, settings::load(&p));
    }
}

/// Every recorded text Python's `save` writes (not those it raises on).
fn recorded_texts(g: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    for kind in ["load", "built"] {
        for c in g[kind].as_array().expect("cases") {
            if let Some(t) = c.get("text").and_then(Value::as_str)
                && c.get("save_raises").is_none()
            {
                out.push((c["id"].as_str().unwrap().to_string(), t.to_string()));
            }
        }
    }
    for c in g["profiles"].as_array().expect("profiles") {
        let id = c["id"].as_str().unwrap();
        out.push((format!("{id} base"), c["base"].as_str().unwrap().into()));
        if let Some(t) = c["applied"].get("text").and_then(Value::as_str)
            && c["applied"].get("save_raises").is_none()
        {
            out.push((format!("{id} applied"), t.into()));
        }
    }
    out
}

#[test]
fn save_writes_python_bytes() {
    let g = golden();
    let dir = scratch("save");
    let texts = recorded_texts(&g);
    assert!(texts.len() > 80, "the golden is missing cases");
    let newline = if cfg!(windows) { "\r\n" } else { "\n" };
    for (id, text) in texts {
        let s = load_text(&dir, &text).unwrap_or_else(|e| panic!("case {id}: {}", e.name()));
        let out = dir.join("sub").join("saved.json");
        settings::save(&s, &out).expect("save");
        let bytes = std::fs::read(&out).expect("read back");
        let want = text.replace('\n', newline);
        assert!(
            bytes == want.as_bytes(),
            "case {id}: {}",
            first_difference(
                &text,
                &String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
            )
        );
        assert!(
            !out.with_extension("tmp").exists(),
            "case {id}: the temporary file stayed"
        );
    }
}

#[test]
fn profiles_match_python_golden() {
    let g = golden();
    let dir = scratch("profiles");
    let cases = g["profiles"].as_array().expect("profiles");
    assert!(cases.len() >= 5);
    for c in cases {
        let id = c["id"].as_str().unwrap();
        let base = load_text(&dir, c["base"].as_str().unwrap())
            .unwrap_or_else(|e| panic!("case {id}: {}", e.name()));
        let snap = pyjson::dumps(&settings::snapshot(&base));
        let want = c["snapshot"].as_str().unwrap();
        assert!(
            snap == want,
            "case {id} snapshot: {}",
            first_difference(want, &snap)
        );
        let profile = pyjson::loads(c["profile"].as_str().unwrap())
            .unwrap_or_else(|e| panic!("case {id}: the profile does not parse: {e:?}"));
        check(id, &c["applied"], settings::apply_profile(&base, &profile));
    }
}

#[cfg(windows)]
#[test]
fn paths_match_python_golden() {
    let (g, c) = (golden(), corpus());
    let cases = c["paths"].as_array().expect("paths");
    let want = g["paths"].as_array().expect("paths golden");
    assert_eq!(cases.len(), want.len());
    for (case, want) in cases.iter().zip(want) {
        let id = case["id"].as_str().unwrap();
        let env = |k: &str| {
            case["env"]
                .get(k)
                .and_then(Value::as_str)
                .map(std::ffi::OsString::from)
        };
        let s = Settings {
            transcript_dir: case["transcript_dir"].as_str().unwrap().into(),
            ..Settings::default()
        };
        let got = [
            settings::path_in(&env),
            settings::notes_path_in(&env),
            settings::transcript_dir_in(&s, &env),
        ];
        for (name, got) in ["path", "notes_path", "transcript_dir"].iter().zip(got) {
            let want = want[name].as_str().map(std::ffi::OsString::from);
            assert_eq!(got.map(PathBuf::into_os_string), want, "case {id} {name}");
        }
    }
}
