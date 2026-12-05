//! The OpenAI realtime engine is for the command line only (knowledge/decisions/2026-12-engine-soniox-vs-openai.md):
//! `mt-engine` compiles it only under its `openai` feature, off by default, and nothing but the command line and these
//! tests turns that feature on. The Python app's check is `grep -n openai_rt app.py mt/session.py`.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The lines of one `[section]` of a manifest.
fn section<'a>(manifest: &'a str, name: &str) -> Vec<&'a str> {
    let head = format!("[{name}]");
    manifest
        .lines()
        .skip_while(|l| l.trim() != head)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .collect()
}

/// The lines that are not comments.
fn code<'a, 'b>(lines: &'b [&'a str]) -> impl Iterator<Item = &'b &'a str> {
    lines.iter().filter(|l| !l.trim_start().starts_with('#'))
}

fn members() -> Vec<String> {
    let manifest = read(&root().join("Cargo.toml"));
    let at = manifest.find("members").expect("workspace members");
    let list = &manifest[at..manifest[at..].find(']').unwrap() + at];
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_engine_is_behind_a_feature_that_is_off_by_default() {
    let manifest = read(&root().join("crates/mt-engine/Cargo.toml"));
    let features = section(&manifest, "features");
    assert!(
        features
            .iter()
            .any(|l| l.trim_start().starts_with("openai =")),
        "mt-engine has no `openai` feature: {features:?}"
    );
    let others: Vec<&&str> = code(&features)
        .filter(|l| !l.trim_start().starts_with("openai ="))
        .filter(|l| l.to_lowercase().contains("openai"))
        .collect();
    assert!(
        others.is_empty(),
        "another feature, `default` among them, turns on `openai`: {others:?}"
    );
    let lib = read(&root().join("crates/mt-engine/src/lib.rs"));
    let declared: Vec<&str> = lib
        .lines()
        .filter(|l| l.contains("mod openai_rt"))
        .collect();
    assert_eq!(declared, ["pub mod openai_rt;"], "{lib}");
    let gate = lib
        .lines()
        .position(|l| l.contains("mod openai_rt"))
        .and_then(|n| n.checked_sub(1))
        .map(|n| lib.lines().nth(n).unwrap().trim());
    assert_eq!(gate, Some(r#"#[cfg(feature = "openai")]"#), "{lib}");
}

#[test]
fn only_the_command_line_turns_the_engine_on() {
    let members = members();
    assert!(members.iter().any(|m| m == "apps/cli"), "{members:?}");
    for member in &members {
        let manifest = read(&root().join(member).join("Cargo.toml"));
        let lines: Vec<&str> = manifest.lines().collect();
        let mentions = code(&lines).any(|l| l.to_lowercase().contains("openai"));
        let allowed = member == "apps/cli" || member == "crates/mt-engine";
        assert!(
            allowed || !mentions,
            "{member} turns on mt-engine's `openai` feature"
        );
    }
    let engine = read(&root().join("crates/mt-engine/Cargo.toml"));
    for line in code(&section(&engine, "dependencies")) {
        assert!(
            !line.to_lowercase().contains("openai"),
            "mt-engine turns on its own engine: {line}"
        );
    }
}

#[test]
fn the_session_never_uses_the_engine() {
    let src = root().join("crates/mt-engine/src");
    let mut files = vec![src.join("session.rs"), src.join("soniox.rs")];
    rust_files(&src.join("session"), &mut files);
    rust_files(&src.join("soniox"), &mut files);
    for file in files {
        assert!(
            !read(&file).contains("openai"),
            "{} uses the OpenAI engine",
            file.display()
        );
    }
}
