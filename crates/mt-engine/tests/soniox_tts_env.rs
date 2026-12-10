//! `TtsServer::from_env` against the URL and model `mt/soniox.py` reads at import. One test in its own binary, so no
//! other thread reads the environment while it is changed.

use mt_engine::proxy::Proxies;
use mt_engine::soniox::tts::TtsServer;

const VARS: [&str; 2] = ["SONIOX_TTS_URL", "SONIOX_TTS_MODEL"];

fn with_env(vars: &[(&str, &str)]) -> TtsServer {
    // SAFETY: this binary runs this single test on one thread; nothing else touches the environment.
    unsafe {
        for name in VARS {
            std::env::remove_var(name);
        }
        for (name, value) in vars {
            std::env::set_var(name, value);
        }
    }
    TtsServer::from_env()
}

#[test]
fn tts_server_settings_follow_python() {
    let d = TtsServer::default();
    assert_eq!(
        (d.url.as_str(), d.model.as_str()),
        ("wss://tts-rt.soniox.com/tts-websocket", "tts-rt-v2")
    );
    assert_eq!(
        with_env(&[]),
        TtsServer {
            proxies: Proxies::system(),
            ..d.clone()
        }
    );
    let s = with_env(&[
        ("SONIOX_TTS_URL", "ws://127.0.0.1:9"),
        ("SONIOX_TTS_MODEL", "tts-rt-v3"),
    ]);
    assert_eq!(
        (s.url.as_str(), s.model.as_str()),
        ("ws://127.0.0.1:9", "tts-rt-v3")
    );
}
