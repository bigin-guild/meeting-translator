#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect();
    let Ok(args) = args else {
        eprintln!("mt-desktop: một đối số không phải Unicode");
        return ExitCode::from(2);
    };
    let not_unicode = std::cell::Cell::new(None);
    let env = |name: &str| match std::env::var(name) {
        Ok(v) => Some(v),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            not_unicode.set(Some(name.to_string()));
            None
        }
    };
    let parsed = mt_desktop::options::parse(&args, &env);
    if let Some(name) = not_unicode.take() {
        eprintln!("mt-desktop: biến môi trường {name} không phải Unicode");
        return ExitCode::from(2);
    }
    match parsed {
        Ok(opts) => mt_desktop::run(opts),
        Err(e) => {
            eprintln!("mt-desktop: {e}");
            ExitCode::from(2)
        }
    }
}
