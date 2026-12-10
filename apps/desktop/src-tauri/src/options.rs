//! How the app is started: the engine mode, the replay's logs and speed, the log folder; each from a flag or, when
//! the flag is absent, an environment variable.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Real,
    Replay,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Real => "real",
            Mode::Replay => "replay",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub mode: Mode,
    pub speed: f64,
    /// The listen direction's log; `None`: the demo log.
    pub listen: Option<PathBuf>,
    /// The speak direction's log; `None`: the demo log.
    pub speak: Option<PathBuf>,
    pub log_dir: Option<PathBuf>,
    /// The replay opens the first run with no saved key (`--first-run`, `MT_FIRST_RUN`); the real engine ignores it.
    pub first_run: bool,
}

/// The options from the arguments (without the program name) and `env`; the error is the message to print.
pub fn parse(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> Result<Options, String> {
    let mut flags: [(&str, &str, Option<String>); 5] = [
        ("--engine", "MT_ENGINE", None),
        ("--speed", "MT_REPLAY_SPEED", None),
        ("--replay", "MT_REPLAY", None),
        ("--replay-speak", "MT_REPLAY_SPEAK", None),
        ("--log-dir", "MT_LOG_DIR", None),
    ];
    let mut first_run = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--first-run" {
            first_run = true;
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let Some(flag) = flags.iter_mut().find(|f| f.0 == name) else {
            return Err(format!("không biết cờ {arg}"));
        };
        let value = match inline {
            Some(value) => value,
            None => rest
                .next()
                .cloned()
                .ok_or_else(|| format!("cờ {name} cần một giá trị"))?,
        };
        flag.2 = Some(value);
    }
    // a flag wins over its variable; an empty variable counts as unset
    let value = |i: usize| -> Option<(String, &str)> {
        let (flag, var, given) = &flags[i];
        match given {
            Some(v) => Some((v.clone(), *flag)),
            None => env(var).filter(|v| !v.is_empty()).map(|v| (v, *var)),
        }
    };
    let mode = match value(0) {
        None => Mode::Real,
        Some((v, _)) if v == "real" => Mode::Real,
        Some((v, _)) if v == "replay" => Mode::Replay,
        Some((v, from)) => {
            return Err(format!(
                "{from}: chế độ “{v}” không có, chọn real hoặc replay"
            ));
        }
    };
    let speed = match value(1) {
        None => 1.0,
        Some((v, from)) => match v.trim().parse::<f64>() {
            Ok(x) if x.is_finite() && x > 0.0 => x,
            _ => return Err(format!("{from}: tốc độ “{v}” phải là một số dương")),
        },
    };
    let path = |i: usize| value(i).map(|(v, _)| PathBuf::from(v));
    let first_run = mode == Mode::Replay
        && (first_run || env("MT_FIRST_RUN").is_some_and(|v| !v.is_empty() && v != "0"));
    Ok(Options {
        mode,
        speed,
        listen: path(2),
        speak: path(3),
        log_dir: path(4),
        first_run,
    })
}
