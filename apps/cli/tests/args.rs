use std::process::Command;

#[test]
fn cli_with_args_fails_instead_of_pretending_to_run() {
    let out = Command::new(env!("CARGO_BIN_EXE_mt-cli"))
        .args(["listen", "--engine", "soniox"])
        .output()
        .expect("mt-cli runs");
    assert!(!out.status.success(), "exit status: {}", out.status);
    let stderr = String::from_utf8(out.stderr).expect("utf-8 output");
    assert!(stderr.contains("python main.py"), "stderr: {stderr}");
}
