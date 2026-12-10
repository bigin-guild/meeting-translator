//! `Server::from_env` against the URL and transcription model `mt/openai_rt.py` reads at import. One test in its own
//! binary, so no other thread reads the environment while it is changed.

use mt_engine::openai_rt::{IN_RATE, OUT_RATE, Server};
use mt_engine::proxy::Proxies;

const VARS: [&str; 2] = ["OPENAI_RT_URL", "OPENAI_RT_TRANSCRIBE_MODEL"];

fn with_env(vars: &[(&str, &str)]) -> Server {
    // SAFETY: this binary runs this single test on one thread; nothing else touches the environment.
    unsafe {
        for name in VARS {
            std::env::remove_var(name);
        }
        for (name, value) in vars {
            std::env::set_var(name, value);
        }
    }
    Server::from_env()
}

#[test]
fn server_settings_follow_python() {
    let d = Server::default();
    assert_eq!(
        (d.url.as_str(), d.transcribe_model.as_str()),
        (
            "wss://api.openai.com/v1/realtime/translations?model=gpt-realtime-translate",
            "gpt-realtime-whisper"
        )
    );
    assert_eq!((IN_RATE, OUT_RATE), (24000, 24000));
    assert_eq!(
        with_env(&[]),
        Server {
            proxies: Proxies::system(),
            ..d.clone()
        }
    );
    let s = with_env(&[
        ("OPENAI_RT_URL", "ws://127.0.0.1:9/v1/realtime/translations"),
        ("OPENAI_RT_TRANSCRIBE_MODEL", "whisper-fictional"),
    ]);
    assert_eq!(
        (s.url.as_str(), s.transcribe_model.as_str()),
        (
            "ws://127.0.0.1:9/v1/realtime/translations",
            "whisper-fictional"
        )
    );
    let empty = with_env(&[("OPENAI_RT_TRANSCRIBE_MODEL", "")]);
    assert_eq!((empty.url, empty.transcribe_model), (d.url, String::new()));
}
