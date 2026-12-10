//! With a logger that records every target at trace, the AI calls and the WebSocket clients run direct, through a
//! proxy with credentials, against a proxy that refuses, one that hangs up, and proxy URLs that cannot be used: the
//! API key and the proxy password never show in a log record, an error, a `Debug` output or a usage line.

mod llm_fake;

use std::sync::{Mutex, Once};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use futures_util::stream;
use llm_fake::{FixedClock, UsageFile, env};
use log::{LevelFilter, Log, Metadata, Record};
use mt_core::proxy::{InternetSettings, RegValue};
use mt_engine::ApiKey;
use mt_engine::llm::{self, Ctx};
use mt_engine::proxy::Proxies;
use mt_engine::soniox::client::{AudioError, Chunk, Count, Meter, Options, Server, translate};
use mt_engine::soniox::tts::TtsServer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const KEY: &str = "mt-fake-key-U0-canary-3f81";
const PASSWORD: &str = "proxy-pass-U0-canary-41d7";

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;

impl Log for Capture {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        let line = format!("{} {}: {}", record.level(), record.target(), record.args());
        LINES.lock().unwrap().push(line);
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

fn capture() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&CAPTURE).expect("no other logger in this test binary");
        log::set_max_level(LevelFilter::Trace);
    });
}

/// The secret, its base64 (standard and URL-safe, at each byte offset inside a longer payload) and its hex.
fn forms(secret: &str) -> Vec<String> {
    let mut forms = vec![secret.to_string()];
    for engine in [&STANDARD, &URL_SAFE] {
        for offset in 0..3 {
            let mut bytes = vec![b':'; offset];
            bytes.extend_from_slice(secret.as_bytes());
            let encoded = engine.encode(&bytes);
            let encoded = encoded.trim_end_matches('=');
            let start = if offset == 0 { 0 } else { 4 };
            forms.push(encoded[start..encoded.len() - 4].to_string());
        }
    }
    let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
    forms.push(hex.to_uppercase());
    forms.push(hex);
    forms
}

fn assert_clean(what: &str, text: &str) {
    for secret in [KEY, PASSWORD] {
        for form in forms(secret) {
            assert!(!text.contains(&form), "{what} holds {form:?}:\n{text}");
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Answer,
    Refuse,
    HangUp,
}

/// A fake endpoint, server or proxy: answers a request, refuses a `CONNECT`, or hangs up on everything.
async fn endpoint(mode: Mode) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                if let Mode::HangUp = mode {
                    return;
                }
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if tcp.read(&mut byte).await.unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let reply: &[u8] = if head.starts_with(b"CONNECT ") || matches!(mode, Mode::Refuse)
                {
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    b"HTTP/1.1 400 Bad\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = tcp.write_all(reply).await;
                // Read the body the client still sends: closing over unread bytes resets the connection on
                // Windows, which the client would retry.
                let mut rest = [0u8; 4096];
                let drain = async { while tcp.read(&mut rest).await.unwrap_or(0) > 0 {} };
                let _ = tokio::time::timeout(Duration::from_millis(500), drain).await;
            });
        }
    });
    port
}

fn registry(server: String) -> Option<InternetSettings> {
    Some(InternetSettings {
        proxy_enable: Some(RegValue::Dword(1)),
        proxy_server: Some(RegValue::Sz(server)),
        proxy_override: Some(RegValue::Sz(format!("<local>;{PASSWORD}"))),
    })
}

struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _: Count) {}
    fn flush(&mut self, _: Option<&str>) {}
}

#[tokio::test(flavor = "current_thread")]
async fn no_key_or_proxy_password_leaks() {
    capture();
    let server = endpoint(Mode::Answer).await;
    // Windows takes about 2 s to refuse a connection, so "nothing there" is an endpoint that hangs up.
    let gone = endpoint(Mode::HangUp).await;
    let mut proxies = vec![Proxies::default()];
    for mode in [Mode::Answer, Mode::Refuse, Mode::HangUp] {
        let port = endpoint(mode).await;
        proxies.push(Proxies::fixed(
            vec![],
            registry(format!("http://user:{PASSWORD}@127.0.0.1:{port}")),
        ));
        proxies.push(Proxies::fixed(
            vec![(
                "HTTPS_PROXY".into(),
                format!("http://user:{PASSWORD}@127.0.0.1:{port}"),
            )],
            None,
        ));
    }
    let working = proxies.len();
    for bad in [
        format!("http:/user:{PASSWORD}@127.0.0.1:{gone}"),
        format!("ftp://user:{PASSWORD}@127.0.0.1:{gone}"),
        format!("socks5://user:{PASSWORD}@127.0.0.1:{gone}"),
        format!("https://user:{PASSWORD}@127.0.0.1:{gone}"),
        format!("http://user:{PASSWORD}@127.0.0.1:port"),
        format!("http://user:{PASSWORD}@[::1:1"),
        // A password the URL parser reads as the port, or whose brackets look like an IPv6 host.
        format!("http://user:{PASSWORD}"),
        format!("http://user:{PASSWORD}/x@127.0.0.1:{gone}"),
        format!("http://user:{PASSWORD}#x@127.0.0.1:{gone}"),
        format!("http://user:{PASSWORD}?x@127.0.0.1:{gone}"),
        format!("http://user:{PASSWORD}[x]@127.0.0.1:{gone}"),
    ] {
        for var in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "WS_PROXY",
            "WSS_PROXY",
            "ALL_PROXY",
        ] {
            proxies.push(Proxies::fixed(vec![(var.into(), bad.clone())], None));
        }
        proxies.push(Proxies::fixed(vec![], registry(bad.clone())));
    }

    let mut seen = String::new();
    let key = ApiKey::from(KEY);
    for (i, p) in proxies.iter().enumerate() {
        seen += &format!("{p:?}\n");
        // A proxy URL that cannot be used fails before any connection: one target is enough for it.
        let tunnelled = (i < working).then(|| format!("https://127.0.0.1:{gone}"));
        for base in [Some(format!("http://127.0.0.1:{server}")), tunnelled]
            .into_iter()
            .flatten()
        {
            let usage = UsageFile::new();
            let path = usage.path();
            let vars = [
                ("MT_USAGE_PATH", path.as_str()),
                ("OPENAI_BASE_URL", base.as_str()),
                ("ANTHROPIC_BASE_URL", base.as_str()),
            ];
            let env = env(&vars);
            let ctx = Ctx {
                env: &*env,
                clock: &FixedClock,
                proxies: p,
            };
            let t = Duration::from_secs(2);
            if let Err(e) = llm::chat(&ctx, "openai", "s", "u", &key, "m", t, false).await {
                seen += &format!("{e} {e:?}\n");
            }
            if let Err(e) = llm::anthropic_chat(&ctx, "s", "u", Some(&key), "m", t).await {
                seen += &format!("{e} {e:?}\n");
            }
            for line in usage.lines() {
                seen += &format!("{line}\n");
            }
        }
        let stt = Server {
            url: format!("ws://127.0.0.1:{server}/ws"),
            proxies: p.clone(),
            ..Server::default()
        };
        let tts = TtsServer {
            proxies: p.clone(),
            ..TtsServer::default()
        };
        seen += &format!("{stt:?} {tts:?}\n");
        let audio = stream::empty::<Result<Chunk, AudioError>>();
        let (mut meter, mut emit) = (NoMeter, |_| {});
        let run = translate(
            &stt,
            KEY,
            Options::new("en", "vi"),
            audio,
            &|| 0.0,
            &mut meter,
            &mut emit,
        );
        if let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(15), run).await {
            seen += &format!("{e} {e:?}\n");
        }
    }
    let settings = registry(format!("http://user:{PASSWORD}@proxy.example:1"));
    seen += &format!("{settings:?}\n");
    let lines = LINES.lock().unwrap().join("\n");
    assert_clean("a log record", &lines);
    assert_clean("an error, a Debug output or a usage line", &seen);
    assert!(
        seen.contains("proxy"),
        "the run produced no proxy error to check:\n{seen}"
    );
}
