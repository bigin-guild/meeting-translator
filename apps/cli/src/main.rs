use std::process::ExitCode;

const NOT_PORTED: &str = "mt-cli: the Rust core is not ported yet; use `python main.py` for now.";

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        // A caller passing a command expects it to run; succeeding here would hide that nothing did.
        eprintln!("{NOT_PORTED}");
        return ExitCode::from(2);
    }
    println!("{NOT_PORTED}");
    ExitCode::SUCCESS
}
