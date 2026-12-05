//! `--log` takes `auto` only as main.py's exact text.

use std::process::Command;

/// main.py compares the raw text with "auto": `auto/` is a file name it cannot open, and the run fails.
#[test]
fn only_the_exact_text_auto_names_the_log_itself() {
    let built = std::path::PathBuf::from(env!("CARGO_BIN_EXE_mt-cli"));
    for (n, log) in ["auto/", "auto\\", "./auto/"].into_iter().enumerate() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "mt-cli-log-review-{n}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(built.file_name().unwrap());
        std::fs::copy(&built, &exe).unwrap();
        let out = Command::new(&exe)
            .current_dir(&dir)
            .args(["listen", "--file", "in.wav", "--log", log])
            .env("SONIOX_STT_URL", "ws://127.0.0.1:9")
            .env_remove("SONIOX_API_KEY")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{log}: stderr: {stderr}");
        assert!(!dir.join("logs").exists(), "{log}: stderr: {stderr}");
    }
}

/// main.py stores `--log=` as "" and runs without a log; here it goes on to the key check like any run.
#[test]
fn an_empty_log_name_is_no_log() {
    let out = Command::new(env!("CARGO_BIN_EXE_mt-cli"))
        .args(["listen", "--file", "in.wav", "--log="])
        .env("SONIOX_STT_URL", "ws://127.0.0.1:9")
        .env("SONIOX_API_KEY", "")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("Missing SONIOX_API_KEY"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("[log]"), "stderr: {stderr}");
}
