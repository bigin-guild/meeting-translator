//! Data safety against `mt/settings.py`: loading a settings file and saving over it keeps every field Python keeps,
//! for every load case of `tests/golden/settings.json`; where Python's save raises, the file stays as it was.

use mt_core::settings;
use serde_json::Value;

fn read_json(name: &str) -> Value {
    let path = format!("{}/../../tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).expect(name)).expect(name)
}

fn file_bytes(case: &Value) -> Option<Vec<u8>> {
    if let Some(text) = case.get("file").and_then(Value::as_str) {
        return Some(text.as_bytes().to_vec());
    }
    let hex = case.get("file_hex")?.as_str().expect("file_hex");
    Some(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
            .collect(),
    )
}

#[test]
fn load_then_save_keeps_what_python_keeps() {
    let (golden, corpus) = (read_json("settings.json"), read_json("settings_cases.json"));
    let dir = std::env::temp_dir().join(format!("mt-settings-{}-in-place", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    let newline = if cfg!(windows) { "\r\n" } else { "\n" };
    let (mut kept, mut refused) = (0, 0);
    for (case, want) in corpus["load"]
        .as_array()
        .expect("load cases")
        .iter()
        .zip(golden["load"].as_array().expect("load golden"))
    {
        let id = case["id"].as_str().expect("id");
        assert_eq!(want["id"], case["id"]);
        let (Some(bytes), Some(text)) =
            (file_bytes(case), want.get("text").and_then(Value::as_str))
        else {
            continue; // no file, or Python's load raises: nothing is saved
        };
        let p = dir.join(format!("{id}.json"));
        std::fs::write(&p, &bytes).expect("write");
        let s =
            settings::load(&p).unwrap_or_else(|e| panic!("case {id}: Rust raised {}", e.name()));
        let saved = settings::save(&s, &p);
        let after = std::fs::read(&p).expect("read back");
        if want.get("save_raises").is_some() {
            refused += 1;
            let err = saved.expect_err(&format!("case {id}: Python's save raises, Rust saved"));
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "case {id}");
            assert!(
                after == bytes,
                "case {id}: the file changed though the save was refused"
            );
        } else {
            kept += 1;
            saved.unwrap_or_else(|e| panic!("case {id}: {e}"));
            assert!(
                after == text.replace('\n', newline).as_bytes(),
                "case {id}: the saved file is not what Python saves"
            );
        }
    }
    assert!(kept > 80 && refused >= 8, "kept {kept}, refused {refused}");
}
