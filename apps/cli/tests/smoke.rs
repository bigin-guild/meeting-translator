use std::process::Command;

#[test]
fn cli_without_args_points_to_python() {
    let out = Command::new(env!("CARGO_BIN_EXE_mt-cli"))
        .output()
        .expect("mt-cli runs");
    assert!(out.status.success(), "exit status: {}", out.status);
    let stdout = String::from_utf8(out.stdout).expect("utf-8 output");
    assert!(stdout.contains("not ported yet"), "stdout: {stdout}");
    assert!(stdout.contains("python main.py"), "stdout: {stdout}");
}
