//! AC-004: the engine mode, the replay's logs and speed and the log folder come from a flag or the environment.

use std::collections::HashMap;
use std::path::PathBuf;

use mt_desktop::options::{Mode, Options, parse};

fn run(args: &[&str], env: &[(&str, &str)]) -> Result<Options, String> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let env: HashMap<String, String> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    parse(&args, &|k| env.get(k).cloned())
}

#[test]
fn engine_mode_speed_and_files_from_flags_or_env() {
    let plain = run(&[], &[]).unwrap();
    assert_eq!(
        plain,
        Options {
            mode: Mode::Real,
            speed: 1.0,
            listen: None,
            speak: None,
            log_dir: None,
            first_run: false,
        }
    );
    assert_eq!(
        run(&["--engine", "replay"], &[]).unwrap().mode,
        Mode::Replay
    );
    assert_eq!(
        run(&[], &[("MT_ENGINE", "replay")]).unwrap().mode,
        Mode::Replay
    );
    assert_eq!(
        run(&["--engine", "real"], &[("MT_ENGINE", "replay")])
            .unwrap()
            .mode,
        Mode::Real,
        "the flag wins"
    );
    assert_eq!(run(&["--engine=replay"], &[]).unwrap().mode, Mode::Replay);

    let full = run(
        &[
            "--engine",
            "replay",
            "--replay",
            "a.jsonl",
            "--replay-speak",
            "b.jsonl",
            "--speed",
            "4",
            "--log-dir",
            "logs",
        ],
        &[],
    )
    .unwrap();
    assert_eq!(full.speed, 4.0);
    assert_eq!(full.listen, Some(PathBuf::from("a.jsonl")));
    assert_eq!(full.speak, Some(PathBuf::from("b.jsonl")));
    assert_eq!(full.log_dir, Some(PathBuf::from("logs")));

    let env = run(
        &[],
        &[
            ("MT_REPLAY", "x.jsonl"),
            ("MT_REPLAY_SPEAK", "y.jsonl"),
            ("MT_REPLAY_SPEED", "2.5"),
            ("MT_LOG_DIR", "out"),
        ],
    )
    .unwrap();
    assert_eq!(env.speed, 2.5);
    assert_eq!(env.listen, Some(PathBuf::from("x.jsonl")));
    assert_eq!(env.speak, Some(PathBuf::from("y.jsonl")));
    assert_eq!(env.log_dir, Some(PathBuf::from("out")));
    assert_eq!(
        run(&["--speed", "8"], &[("MT_REPLAY_SPEED", "2")])
            .unwrap()
            .speed,
        8.0
    );
    assert_eq!(
        run(&[], &[("MT_ENGINE", "")]).unwrap().mode,
        Mode::Real,
        "empty is unset"
    );
}

#[test]
fn bad_values_name_the_flag() {
    for (args, env, names) in [
        (vec!["--engine", "fake"], vec![], "--engine"),
        (vec![], vec![("MT_ENGINE", "Replay")], "MT_ENGINE"),
        (vec!["--speed", "0"], vec![], "--speed"),
        (vec!["--speed", "-2"], vec![], "--speed"),
        (vec!["--speed", "NaN"], vec![], "--speed"),
        (vec!["--speed", "inf"], vec![], "--speed"),
        (vec!["--speed", "fast"], vec![], "--speed"),
        (vec![], vec![("MT_REPLAY_SPEED", "0")], "MT_REPLAY_SPEED"),
        (vec!["--replay"], vec![], "--replay"),
        (vec!["--log-dir"], vec![], "--log-dir"),
        (vec!["--verbose"], vec![], "--verbose"),
    ] {
        let err = run(&args, &env).expect_err(names);
        assert!(err.contains(names), "{args:?} {env:?}: {err}");
    }
}

#[test]
fn first_run_only_for_the_replay() {
    assert!(!run(&["--engine", "replay"], &[]).unwrap().first_run);
    assert!(
        run(&["--engine", "replay", "--first-run"], &[])
            .unwrap()
            .first_run
    );
    assert!(
        run(&["--first-run", "--engine=replay"], &[])
            .unwrap()
            .first_run
    );
    assert!(
        run(&["--engine", "replay"], &[("MT_FIRST_RUN", "1")])
            .unwrap()
            .first_run
    );
    assert!(
        !run(&["--engine", "replay"], &[("MT_FIRST_RUN", "0")])
            .unwrap()
            .first_run
    );
    assert!(
        !run(&["--engine", "replay"], &[("MT_FIRST_RUN", "")])
            .unwrap()
            .first_run
    );
    // the real engine opens the first run only when it has no Soniox key
    assert!(!run(&["--first-run"], &[]).unwrap().first_run);
    assert!(!run(&[], &[("MT_FIRST_RUN", "1")]).unwrap().first_run);
}
