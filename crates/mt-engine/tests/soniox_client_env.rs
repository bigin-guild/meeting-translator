//! `Server::from_env` against the URL, model and endpoint delay `mt/soniox.py` reads at import. One test in its own
//! binary, so no other thread reads the environment while it is changed.

use mt_engine::proxy::Proxies;
use mt_engine::soniox::client::Server;

const VARS: [&str; 3] = [
    "SONIOX_STT_URL",
    "SONIOX_STT_MODEL",
    "SONIOX_ENDPOINT_DELAY_MS",
];

fn with_env(vars: &[(&str, &str)]) -> Result<Server, String> {
    // SAFETY: this binary runs this single test on one thread; nothing else touches the environment.
    unsafe {
        for name in VARS {
            std::env::remove_var(name);
        }
        for (name, value) in vars {
            std::env::set_var(name, value);
        }
    }
    Server::from_env().map_err(|e| e.to_string())
}

#[test]
fn server_settings_follow_python() {
    let d = Server::default();
    assert_eq!(
        (d.url.as_str(), d.model.as_str(), d.endpoint_delay_ms),
        (
            "wss://stt-rt.soniox.com/transcribe-websocket",
            "stt-rt-v6",
            1500
        )
    );
    assert_eq!(
        with_env(&[]).unwrap(),
        Server {
            proxies: Proxies::system(),
            ..d.clone()
        }
    );
    let s = with_env(&[
        ("SONIOX_STT_URL", "ws://127.0.0.1:9"),
        ("SONIOX_STT_MODEL", "stt-rt-v7"),
        ("SONIOX_ENDPOINT_DELAY_MS", " +2_000\n"),
    ])
    .unwrap();
    assert_eq!(
        (s.url.as_str(), s.model.as_str(), s.endpoint_delay_ms),
        ("ws://127.0.0.1:9", "stt-rt-v7", 2000)
    );
    assert_eq!(
        with_env(&[("SONIOX_ENDPOINT_DELAY_MS", "-500")])
            .unwrap()
            .endpoint_delay_ms,
        -500
    );
    for bad in [
        "", "1.5", "2_", "_2", "2__0", "15 00", "0x10", "1500ms", "+",
    ] {
        let err = with_env(&[("SONIOX_ENDPOINT_DELAY_MS", bad)])
            .err()
            .unwrap_or_else(|| panic!("{bad:?} was accepted"));
        assert!(err.contains("SONIOX_ENDPOINT_DELAY_MS"), "{err}");
        assert!(
            bad.is_empty() || !err.contains(bad),
            "the value shows in {err}"
        );
    }
}
