//! `main.load_env`: `KEY=value` lines of a `.env` file fill the environment where it lacks them.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use mt_core::text::{is_space, strip};

/// Windows holds a variable's name or value up to 32 767 UTF-16 units, its terminator included; past that Rust's
/// `set_var` panics with the value in its message.
const MAX_UTF16: usize = 32767;

/// The `.env` beside the executable, as `main.py` reads the one beside itself.
pub fn beside_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(".env"))
}

/// Python's `str.splitlines()`.
fn split_lines(text: &str) -> Vec<&str> {
    let is_break = |c: char| {
        matches!(
            c,
            '\n' | '\r'
                | '\x0b'
                | '\x0c'
                | '\x1c'
                | '\x1d'
                | '\x1e'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        )
    };
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(is_break) {
        lines.push(&rest[..at]);
        let skip = if rest[at..].starts_with("\r\n") {
            2
        } else {
            rest[at..].chars().next().map_or(1, char::len_utf8)
        };
        rest = &rest[at + skip..];
    }
    if !rest.is_empty() {
        lines.push(rest);
    }
    lines
}

/// The `(name, value)` pairs of a `.env` text, in order; an error names the line, never its value.
pub fn parse(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut pairs = Vec::new();
    for (n, line) in split_lines(text).into_iter().enumerate() {
        if !line.contains('=') || line.trim_start_matches(is_space).starts_with('#') {
            continue;
        }
        let (k, v) = line.split_once('=').expect("the line has a '='");
        let (k, v) = (strip(k), strip(v).trim_matches(['"', '\'']));
        let too_long = |s: &str| s.encode_utf16().count() >= MAX_UTF16;
        if k.is_empty() || k.contains('\0') || v.contains('\0') || too_long(k) || too_long(v) {
            return Err(format!(
                "line {}: not a name and value the environment can hold",
                n + 1
            ));
        }
        pairs.push((k.to_owned(), v.to_owned()));
    }
    Ok(pairs)
}

/// Sets each variable of the file at `path` that is not set yet (an empty one is set); no file is nothing.
/// Call it before any other thread starts.
pub fn load(path: &Path) -> Result<(), String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8 text", path.display()))?;
    let pairs = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    for (k, v) in pairs {
        if std::env::var_os(&k).is_none() {
            // SAFETY: the caller runs this before any other thread exists
            unsafe { std::env::set_var(&k, &v) };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(text: &str) -> Vec<(String, String)> {
        parse(text).unwrap_or_else(|e| panic!("{text:?}: {e}"))
    }

    fn pair(k: &str, v: &str) -> (String, String) {
        (k.into(), v.into())
    }

    #[test]
    fn lines_parse_as_main_py_load_env() {
        let text = "# a comment\n   # an indented one=x\nno equals sign\n KEY_A = \"quoted=value\" \r\n\
                    KEY_B='\"both\"'\x0bKEY_C=a # not a comment\u{2028}KEY_D=\u{3000}spaced\u{3000}\rKEY_E=\n";
        assert_eq!(
            pairs(text),
            vec![
                pair("KEY_A", "quoted=value"),
                pair("KEY_B", "both"),
                pair("KEY_C", "a # not a comment"),
                pair("KEY_D", "spaced"),
                pair("KEY_E", ""),
            ]
        );
    }

    #[test]
    fn a_name_the_environment_cannot_hold_is_an_error_without_the_value() {
        for text in [
            "=secret-value",
            " = secret-value",
            "A\0B=secret-value",
            "KEY=secret\0value",
        ] {
            let e = parse(text).expect_err(text);
            assert!(!e.contains("secret"), "{text:?}: {e}");
            assert!(e.contains("line 1"), "{text:?}: {e}");
        }
    }

    #[test]
    fn a_name_or_value_past_windows_limit_is_an_error_without_the_value() {
        let long = "s".repeat(MAX_UTF16);
        for text in [format!("KEY={long}"), format!("{long}=value")] {
            let e = parse(&text).expect_err("too long");
            assert!(!e.contains("sss"), "{e}");
            assert!(e.contains("line 1"), "{e}");
        }
        let fits = "s".repeat(MAX_UTF16 - 1);
        assert_eq!(pairs(&format!("KEY={fits}")), vec![pair("KEY", &fits)]);
    }

    #[test]
    fn load_sets_only_what_is_missing_and_a_missing_file_is_nothing() {
        let dir = std::env::temp_dir().join(format!("mt-cli-env-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(
            &file,
            "MT_CLI_TEST_NEW=from-file\nMT_CLI_TEST_SET=from-file\nMT_CLI_TEST_NEW=second\n",
        )
        .unwrap();
        // SAFETY: only this test touches these names, and nothing in it reads the environment from C
        unsafe { std::env::set_var("MT_CLI_TEST_SET", "") };
        load(&file).unwrap();
        assert_eq!(std::env::var("MT_CLI_TEST_NEW").as_deref(), Ok("from-file"));
        assert_eq!(std::env::var("MT_CLI_TEST_SET").as_deref(), Ok(""));
        load(&dir.join("absent.env")).unwrap();
        std::fs::write(&file, b"MT_CLI_TEST_BAD=\xff\n").unwrap();
        assert!(
            load(&file).is_err(),
            "a file that is not UTF-8 is an error, as read_text's"
        );
        assert!(std::env::var_os("MT_CLI_TEST_BAD").is_none());
    }
}
