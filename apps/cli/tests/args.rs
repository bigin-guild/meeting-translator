use std::process::Command;

/// A copy of `mt-cli` in a folder of its own, away from any `.env` beside the built one.
fn bin() -> std::path::PathBuf {
    static COPY: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    COPY.get_or_init(|| {
        let built = std::path::PathBuf::from(env!("CARGO_BIN_EXE_mt-cli"));
        let dir = std::env::temp_dir().join(format!("mt-cli-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join(built.file_name().unwrap());
        std::fs::copy(&built, &copy).unwrap();
        copy
    })
    .clone()
}

fn run(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(bin())
        .args(args)
        .env_remove("SONIOX_API_KEY")
        .output()
        .expect("mt-cli runs");
    (
        out.status.code(),
        String::from_utf8(out.stderr).expect("utf-8 output"),
    )
}

#[test]
fn arguments_are_checked_as_argparse_does() {
    for args in [
        &["listen", "--file", "in.wav", "--voice", "Maya"][..],
        &[
            "speak",
            "--file",
            "in.wav",
            "--out",
            "none",
            "--tts-speed",
            "fast",
        ],
        &["speak", "--file", "in.wav", "--out", "none", "--max-lag"],
        &[],
    ] {
        let (code, stderr) = run(args);
        assert_eq!(code, Some(2), "{args:?}: stderr: {stderr}");
    }
}

#[test]
fn engine_is_soniox_or_openai() {
    for engine in ["azure", "Soniox", ""] {
        let (code, stderr) = run(&["listen", "--engine", engine, "--file", "in.wav"]);
        assert_eq!(code, Some(2), "{engine:?}: stderr: {stderr}");
        assert!(stderr.contains("openai"), "{engine:?}: stderr: {stderr}");
    }
}
