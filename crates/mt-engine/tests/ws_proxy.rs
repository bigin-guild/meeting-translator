//! The WebSocket clients (Soniox STT, Soniox TTS, OpenAI realtime) behind a proxy set in a fake registry, as Python's
//! `websockets` uses it: a `CONNECT` tunnel through an HTTP proxy, a refusal in its words, a host in `ProxyOverride`
//! reached directly, and a proxy the port cannot use failing without ever going direct.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use mt_core::proxy::{InternetSettings, RegValue};
use mt_engine::openai_rt;
use mt_engine::proxy::Proxies;
use mt_engine::soniox::client::{AudioError, Chunk, Count, Meter, Options, Server, translate};
use mt_engine::soniox::tts::{Tts, TtsServer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

const KEY: &str = "ws-proxy-test-key";

/// `authorization`, `proxy-authorization` and the first message one connection brought.
type Handshake = (Option<String>, Option<String>, Option<String>);

/// A fake WebSocket server: counts connections, records each handshake's `authorization` and
/// `proxy-authorization` and the first message, then closes.
struct WsServer {
    url: String,
    port: u16,
    accepted: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Handshake>>>,
}

impl WsServer {
    async fn start() -> WsServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (count, log) = (accepted.clone(), seen.clone());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let log = log.clone();
                tokio::spawn(async move {
                    let headers = Arc::new(Mutex::new((None, None)));
                    let got = headers.clone();
                    let callback = move |req: &Request, resp: Response| {
                        let h = |n: &str| {
                            req.headers()
                                .get(n)
                                .map(|v| v.to_str().unwrap().to_string())
                        };
                        *got.lock().unwrap() = (h("authorization"), h("proxy-authorization"));
                        Ok(resp)
                    };
                    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await
                    else {
                        return;
                    };
                    let first = match tokio::time::timeout(Duration::from_secs(2), ws.next()).await
                    {
                        Ok(Some(Ok(m))) => Some(m.to_string()),
                        _ => None,
                    };
                    let (auth, proxy_auth) = headers.lock().unwrap().clone();
                    log.lock().unwrap().push((auth, proxy_auth, first));
                    let _ = ws.close(None).await;
                });
            }
        });
        WsServer {
            url: format!("ws://127.0.0.1:{port}/ws"),
            port,
            accepted,
            seen,
        }
    }
}

#[derive(Clone, Copy)]
enum Behaviour {
    Tunnel,
    Refuse(u16),
}

/// A fake HTTP proxy: records each request head, then tunnels a `CONNECT` to its target or refuses it.
struct HttpProxy {
    port: u16,
    heads: Arc<Mutex<Vec<String>>>,
}

impl HttpProxy {
    async fn start(behaviour: Behaviour) -> HttpProxy {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let log = heads.clone();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                let log = log.clone();
                tokio::spawn(async move {
                    let head = read_head(&mut tcp).await;
                    log.lock().unwrap().push(head.clone());
                    match behaviour {
                        Behaviour::Refuse(code) => {
                            let reply =
                                format!("HTTP/1.1 {code} Forbidden\r\nContent-Length: 0\r\n\r\n");
                            let _ = tcp.write_all(reply.as_bytes()).await;
                        }
                        Behaviour::Tunnel => {
                            let target = head.split(' ').nth(1).unwrap().to_string();
                            let mut upstream = TcpStream::connect(target).await.unwrap();
                            tcp.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                                .await
                                .unwrap();
                            let _ = tokio::io::copy_bidirectional(&mut tcp, &mut upstream).await;
                        }
                    }
                });
            }
        });
        HttpProxy { port, heads }
    }

    fn heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }
}

async fn read_head(tcp: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if tcp.read(&mut byte).await.unwrap_or(0) == 0 {
            break;
        }
        head.push(byte[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

fn registry(server: &str, over: Option<&str>) -> Proxies {
    Proxies::fixed(
        vec![],
        Some(InternetSettings {
            proxy_enable: Some(RegValue::Dword(1)),
            proxy_server: Some(RegValue::Sz(server.into())),
            proxy_override: over.map(|o| RegValue::Sz(o.into())),
        }),
    )
}

#[derive(Default)]
struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _: Count) {}
    fn flush(&mut self, _: Option<&str>) {}
}

async fn stt(url: &str, proxies: Proxies) -> Result<(), String> {
    let server = Server {
        url: url.into(),
        proxies,
        ..Server::default()
    };
    let audio = stream::empty::<Result<Chunk, AudioError>>();
    let mut meter = NoMeter;
    let mut emit = |_| {};
    let run = translate(
        &server,
        KEY,
        Options::new("en", "vi"),
        audio,
        &|| 0.0,
        &mut meter,
        &mut emit,
    );
    tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .expect("the session ends")
        .map_err(|e| e.to_string())
}

async fn realtime(url: &str, proxies: Proxies) -> Result<(), String> {
    let server = openai_rt::Server {
        url: url.into(),
        proxies,
        ..openai_rt::Server::default()
    };
    let mut options = openai_rt::Options::new("vi");
    options.drain = Duration::from_millis(50);
    let audio = stream::empty::<Result<Vec<u8>, AudioError>>();
    let mut emit = |_| {};
    let run = openai_rt::translate(&server, KEY, options, audio, &mut emit);
    tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .expect("the session ends")
        .map_err(|e| e.to_string())
}

async fn tts(url: &str, proxies: Proxies) -> Result<(), String> {
    let server = TtsServer {
        url: url.into(),
        proxies,
        ..TtsServer::default()
    };
    let tts = Tts::new(
        server,
        KEY,
        "vi",
        "voice",
        Arc::new(|| 0.0),
        Box::new(NoMeter),
        Box::new(|_| {}),
    );
    let r = tts.keep().await.map_err(|e| e.to_string());
    tts.close().await;
    r
}

#[tokio::test]
async fn websockets_tunnel_through_the_proxy() {
    for client in ["stt", "tts", "realtime"] {
        let run = |url: String, proxies: Proxies| async move {
            match client {
                "stt" => stt(&url, proxies).await,
                "tts" => tts(&url, proxies).await,
                _ => realtime(&url, proxies).await,
            }
        };

        // Direct, for comparison.
        let direct = WsServer::start().await;
        let want = run(direct.url.clone(), Proxies::default()).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let want_seen = direct.seen.lock().unwrap().clone();

        // Through the registry's proxy: the same session, a CONNECT with Host, no proxy header at the server.
        let server = WsServer::start().await;
        let proxy = HttpProxy::start(Behaviour::Tunnel).await;
        let got = run(
            server.url.clone(),
            registry(&format!("127.0.0.1:{}", proxy.port), None),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(got, want, "{client}: the session through the proxy");
        assert_eq!(
            *server.seen.lock().unwrap(),
            want_seen,
            "{client}: what the server saw"
        );
        let heads = proxy.heads();
        assert_eq!(heads.len(), 1, "{client}: {heads:?}");
        let target = format!("127.0.0.1:{}", server.port);
        assert!(
            heads[0].starts_with(&format!("CONNECT {target} HTTP/1.1\r\n")),
            "{client}: {heads:?}"
        );
        assert!(
            heads[0]
                .to_ascii_lowercase()
                .contains(&format!("\r\nhost: {target}\r\n")),
            "{client}: {heads:?}"
        );
        assert!(
            !heads[0].contains(KEY),
            "{client}: the API key went to the proxy"
        );

        // The proxy refuses: Python's words.
        let server = WsServer::start().await;
        let proxy = HttpProxy::start(Behaviour::Refuse(403)).await;
        let got = run(
            server.url.clone(),
            registry(&format!("127.0.0.1:{}", proxy.port), None),
        )
        .await;
        let err = got.expect_err("a refused tunnel fails");
        assert!(
            err.contains("proxy rejected connection: HTTP 403"),
            "{client}: {err}"
        );
        assert_eq!(
            server.accepted.load(Ordering::SeqCst),
            0,
            "{client}: went direct"
        );

        // A host in ProxyOverride goes direct.
        let server = WsServer::start().await;
        let proxy = HttpProxy::start(Behaviour::Tunnel).await;
        let got = run(
            server.url.clone(),
            registry(
                &format!("127.0.0.1:{}", proxy.port),
                Some("localhost;127.0.0.*"),
            ),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(got, want, "{client}: the bypassed session");
        assert!(
            proxy.heads().is_empty(),
            "{client}: the bypassed host used the proxy"
        );
        assert_eq!(server.accepted.load(Ordering::SeqCst), 1, "{client}");

        // SOCKS, and an https:// proxy: an error, and never a direct connection.
        for proxies in [
            registry(&format!("socks=127.0.0.1:{}", proxy.port), None),
            Proxies::fixed(
                vec![(
                    "WS_PROXY".into(),
                    format!("https://127.0.0.1:{}", proxy.port),
                )],
                None,
            ),
        ] {
            let server = WsServer::start().await;
            let got = run(server.url.clone(), proxies).await;
            assert!(got.is_err(), "{client}: an unusable proxy did not fail");
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(
                server.accepted.load(Ordering::SeqCst),
                0,
                "{client}: went direct"
            );
        }
    }
}

#[tokio::test]
async fn proxy_credentials_reach_only_the_websocket_proxy() {
    let server = WsServer::start().await;
    let proxy = HttpProxy::start(Behaviour::Tunnel).await;
    let proxies = registry(
        &format!("http://us%40er:p%3Ass@127.0.0.1:{}", proxy.port),
        None,
    );
    let _ = stt(&server.url, proxies).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let heads = proxy.heads();
    assert!(
        heads[0].contains("\r\nProxy-Authorization: Basic dXNAZXI6cDpzcw==\r\n"),
        "{heads:?}"
    );
    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1, None, "the server got the proxy's credentials");
}
