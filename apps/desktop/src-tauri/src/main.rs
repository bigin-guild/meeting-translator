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
        Ok(opts) => {
            if opts.mode == mt_desktop::options::Mode::Real {
                load_keys();
            }
            mt_desktop::run(opts)
        }
        Err(e) => {
            eprintln!("mt-desktop: {e}");
            ExitCode::from(2)
        }
    }
}

/// F-52: the `.env` beside the app, then the one beside the settings, then the secret store, into the environment.
/// Runs while this is the only thread: changing the environment is safe only then.
fn load_keys() {
    let files: Vec<_> = [
        std::env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name(".env")),
        mt_core::settings::path().map(|p| p.with_file_name(".env")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let store = mt_desktop::real_store();
    mt_desktop::keys::start_up(
        &files,
        &*store,
        &|name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()),
        // SAFETY: called from `main` before the app starts any thread
        &mut |name, value| unsafe { std::env::set_var(name, value) },
        &|line| eprintln!("{line}"),
    );
}
