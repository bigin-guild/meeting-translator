//! The AI calls behind a proxy from a fake registry or fake environment variables: `chat` as Python's urllib picks
//! and uses it (`ProxyOverride` honoured, a `CONNECT` tunnel for https, credentials only when a user and a password
//! are both given), and Anthropic's calls as the SDK picks it (`ProxyOverride` ignored, `NO_PROXY` honoured).

mod llm_fake;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use llm_fake::{FixedClock, UsageFile, env};
use mt_core::proxy::{InternetSettings, RegValue};
use mt_engine::ApiKey;
use mt_engine::llm::{self, Ctx};
use mt_engine::proxy::Proxies;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const REPLY: &str = r#"{"choices": [{"message": {"content": "xin chào"}}], "usage": {"prompt_tokens": 1, "completion_tokens": 1}, "id": "m", "type": "message", "role": "assistant", "model": "claude-test", "stop_reason": "end_turn", "content": [{"type": "text", "text": "xin chào"}]}"#;

/// A fake HTTP/1.1 endpoint, server or proxy: records each request head, refuses a `CONNECT` with 403 and answers
/// anything else with [`REPLY`].
struct Endpoint {
    port: u16,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Endpoint {
    async fn start() -> Endpoint {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let log = heads.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(serve(tcp, log.clone()));
            }
        });
        Endpoint { port, heads }
    }

    fn heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }
}

async fn serve(mut tcp: TcpStream, log: Arc<Mutex<Vec<String>>>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if tcp.read(&mut byte).await.unwrap_or(0) == 0 {
            return;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    log.lock().unwrap().push(head.clone());
    if head.starts_with("CONNECT ") {
        let _ = tcp
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    }
    let length = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse::<usize>().unwrap())
        })
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    let _ = tcp.read_exact(&mut body).await;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{REPLY}",
        REPLY.len()
    );
    let _ = tcp.write_all(reply.as_bytes()).await;
}

fn registry(server: &str, over: Option<&str>, enable: u32) -> Option<InternetSettings> {
    Some(InternetSettings {
        proxy_enable: Some(RegValue::Dword(enable)),
        proxy_server: Some(RegValue::Sz(server.into())),
        proxy_override: over.map(|o| RegValue::Sz(o.into())),
    })
}

async fn chat(base: Option<String>, proxies: &Proxies) -> Result<String, llm::Error> {
    let usage = UsageFile::new();
    let mut vars = vec![("MT_USAGE_PATH".to_string(), usage.path())];
    if let Some(base) = base {
        vars.push(("OPENAI_BASE_URL".into(), base));
    }
    let pairs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let env = env(&pairs);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies,
    };
    let key = ApiKey::from("sk-proxy-test");
    llm::chat(
        &ctx,
        "openai",
        "sys",
        "hi",
        &key,
        "gpt-test",
        Duration::from_secs(5),
        false,
    )
    .await
}

#[tokio::test]
async fn chat_goes_through_the_registry_proxy_unless_bypassed() {
    let offline = "Không kết nối được OpenAI (GPT) (kiểm tra mạng).";

    // The registry's proxy, forwarding a plain-http request.
    let (server, proxy) = (Endpoint::start().await, Endpoint::start().await);
    let base = format!("http://127.0.0.1:{}/v1", server.port);
    let proxies = Proxies::fixed(
        vec![],
        registry(&format!("127.0.0.1:{}", proxy.port), None, 1),
    );
    assert_eq!(
        chat(Some(base.clone()), &proxies).await.unwrap(),
        "xin chào"
    );
    let heads = proxy.heads();
    assert!(
        heads[0].starts_with(&format!("POST {base}/chat/completions HTTP/1.1\r\n")),
        "{heads:?}"
    );
    assert!(server.heads().is_empty(), "went direct past the proxy");

    // A host in ProxyOverride goes direct.
    let proxies = Proxies::fixed(
        vec![],
        registry(
            &format!("127.0.0.1:{}", proxy.port),
            Some("<local>;127.0.0.1"),
            1,
        ),
    );
    assert_eq!(
        chat(Some(base.clone()), &proxies).await.unwrap(),
        "xin chào"
    );
    assert_eq!(server.heads().len(), 1);
    assert_eq!(proxy.heads().len(), 1, "the bypassed host used the proxy");

    // The proxy switched off: direct.
    let proxies = Proxies::fixed(
        vec![],
        registry(&format!("127.0.0.1:{}", proxy.port), None, 0),
    );
    assert_eq!(
        chat(Some(base.clone()), &proxies).await.unwrap(),
        "xin chào"
    );
    assert_eq!(server.heads().len(), 2);
    assert_eq!(proxy.heads().len(), 1);

    // The default https address: a CONNECT tunnel to api.openai.com, refused here.
    let proxy = Endpoint::start().await;
    let proxies = Proxies::fixed(
        vec![],
        registry(&format!("127.0.0.1:{}", proxy.port), None, 1),
    );
    let err = chat(None, &proxies).await.unwrap_err();
    assert_eq!(err.message(), offline);
    let heads = proxy.heads();
    assert!(
        heads[0].starts_with("CONNECT api.openai.com:443 HTTP/1.1\r\n"),
        "{heads:?}"
    );

    // An environment variable wins over the registry.
    let (registry_proxy, env_proxy) = (Endpoint::start().await, Endpoint::start().await);
    let proxies = Proxies::fixed(
        vec![(
            "HTTP_PROXY".into(),
            format!("http://127.0.0.1:{}", env_proxy.port),
        )],
        registry(&format!("127.0.0.1:{}", registry_proxy.port), None, 1),
    );
    assert_eq!(
        chat(Some(base.clone()), &proxies).await.unwrap(),
        "xin chào"
    );
    assert_eq!(env_proxy.heads().len(), 1);
    assert!(registry_proxy.heads().is_empty());

    // A proxy URL urllib cannot read fails the call, never direct.
    let proxies = Proxies::fixed(
        vec![("HTTP_PROXY".into(), "http:/no-authority".into())],
        None,
    );
    let err = chat(Some(base.clone()), &proxies).await.unwrap_err();
    assert_eq!(
        (err.kind(), err.message().as_str()),
        ("ValueError", "proxy URL with no authority")
    );
    assert_eq!(server.heads().len(), 2);
}

#[tokio::test]
async fn proxy_credentials_go_only_to_the_proxy() {
    let (server, proxy) = (Endpoint::start().await, Endpoint::start().await);
    let base = format!("http://127.0.0.1:{}/v1", server.port);
    let basic = |head: &str| {
        head.lines().any(|l| {
            l.to_ascii_lowercase().starts_with("proxy-authorization:")
                && l.ends_with(" Basic dXNAZXI6cDpzcw==")
        })
    };

    let proxies = Proxies::fixed(
        vec![],
        registry(
            &format!("http://us%40er:p%3Ass@127.0.0.1:{}", proxy.port),
            None,
            1,
        ),
    );
    chat(Some(base.clone()), &proxies).await.unwrap();
    let _ = chat(None, &proxies).await;
    let heads = proxy.heads();
    assert_eq!(heads.len(), 2);
    for head in &heads {
        assert!(basic(head), "{head:?}");
    }
    assert!(heads[1].starts_with("CONNECT "));

    // A user with no password sends nothing, as urllib.
    let proxy = Endpoint::start().await;
    let proxies = Proxies::fixed(
        vec![],
        registry(&format!("http://user@127.0.0.1:{}", proxy.port), None, 1),
    );
    chat(Some(base.clone()), &proxies).await.unwrap();
    assert!(
        !proxy.heads()[0]
            .to_ascii_lowercase()
            .contains("proxy-authorization")
    );

    // Direct: the server never gets the header.
    let proxies = Proxies::fixed(
        vec![],
        registry(
            &format!("http://us%40er:p%3Ass@127.0.0.1:{}", proxy.port),
            Some("127.0.0.1"),
            1,
        ),
    );
    chat(Some(base), &proxies).await.unwrap();
    for head in server.heads() {
        assert!(
            !head.to_ascii_lowercase().contains("proxy-authorization"),
            "{head:?}"
        );
    }
}

async fn anthropic(
    base: &str,
    proxies: &Proxies,
    stream: bool,
) -> (Result<String, llm::Error>, Vec<serde_json::Value>) {
    let usage = UsageFile::new();
    let path = usage.path();
    let vars = [
        ("MT_USAGE_PATH", path.as_str()),
        ("ANTHROPIC_BASE_URL", base),
    ];
    let env = env(&vars);
    let ctx = Ctx {
        env: &*env,
        clock: &FixedClock,
        proxies,
    };
    let key = ApiKey::from("sk-ant-proxy-test");
    let got = if stream {
        llm::anthropic_stream(&ctx, "sys", "hi", Some(&key), "claude-test")
            .await
            .map(|m| m.text)
    } else {
        llm::anthropic_chat(
            &ctx,
            "sys",
            "hi",
            Some(&key),
            "claude-test",
            Duration::from_secs(5),
        )
        .await
    };
    (got, usage.lines())
}

#[tokio::test]
async fn anthropic_follows_the_sdk_rules() {
    let (server, proxy) = (Endpoint::start().await, Endpoint::start().await);
    let base = format!("http://127.0.0.1:{}", server.port);

    // The registry's proxy even for a host its ProxyOverride lists.
    let proxies = Proxies::fixed(
        vec![],
        registry(
            &format!("127.0.0.1:{}", proxy.port),
            Some("127.0.0.1;<local>"),
            1,
        ),
    );
    assert_eq!(
        anthropic(&base, &proxies, false).await.0.unwrap(),
        "xin chào"
    );
    let _ = anthropic(&base, &proxies, true).await;
    let heads = proxy.heads();
    assert_eq!(heads.len(), 2, "{heads:?}");
    for head in &heads {
        assert!(
            head.starts_with(&format!("POST {base}/v1/messages HTTP/1.1\r\n")),
            "{head:?}"
        );
    }
    assert!(server.heads().is_empty());

    // NO_PROXY sends it direct.
    let proxies = Proxies::fixed(
        vec![
            (
                "HTTP_PROXY".into(),
                format!("http://127.0.0.1:{}", proxy.port),
            ),
            ("NO_PROXY".into(), "127.0.0.1".into()),
        ],
        None,
    );
    assert_eq!(
        anthropic(&base, &proxies, false).await.0.unwrap(),
        "xin chào"
    );
    assert_eq!(server.heads().len(), 1);
    assert_eq!(proxy.heads().len(), 2);

    // A SOCKS proxy from the registry: the SDK's ValueError, without the proxy's address, before any usage line.
    let proxies = Proxies::fixed(vec![], registry("socks=127.0.0.1:1080", None, 1));
    for stream in [false, true] {
        let (got, usage) = anthropic(&base, &proxies, stream).await;
        let err = got.unwrap_err();
        assert_eq!(err.kind(), "ValueError");
        assert_eq!(err.message(), "Unknown scheme for proxy URL");
        assert!(usage.is_empty(), "{usage:?}");
    }
    assert_eq!(server.heads().len(), 1);
}
