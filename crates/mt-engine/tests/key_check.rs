//! Checking a key before it is saved (`mt_engine::key_check`), against a fake HTTP server on 127.0.0.1: each
//! service's list call with the key in a header, never in the URL; what each answer means. No real API.

mod llm_fake;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use llm_fake::{FixedClock, env};
use mt_engine::ApiKey;
use mt_engine::key_check::{Verdict, Why, check, check_provider, check_soniox};
use mt_engine::llm::{self, Ctx};
use mt_engine::proxy::Proxies;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const KEY: &str = "canary-key-3f9a1c";
const SHORT: Duration = Duration::from_millis(400);

/// Answers every request with `status` (none: never answers), recording each request head.
struct Server {
    port: u16,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn start(status: Option<u16>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let log = heads.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(serve(tcp, status, log.clone()));
            }
        });
        Server { port, heads }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn head(&self) -> String {
        let heads = self.heads.lock().unwrap();
        assert_eq!(heads.len(), 1, "one request: {heads:?}");
        heads[0].clone()
    }
}

async fn serve(mut tcp: TcpStream, status: Option<u16>, log: Arc<Mutex<Vec<String>>>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if tcp.read(&mut byte).await.unwrap_or(0) == 0 {
            return;
        }
        head.push(byte[0]);
    }
    log.lock()
        .unwrap()
        .push(String::from_utf8_lossy(&head).into_owned());
    let Some(status) = status else {
        tokio::time::sleep(Duration::from_secs(30)).await;
        return;
    };
    // Gemini's answer to a key it does not know
    let body = if status == 400 {
        r#"{"error": {"code": 400, "status": "INVALID_ARGUMENT", "details": [{"reason": "API_KEY_INVALID"}]}}"#
    } else {
        r#"{"models": []}"#
    };
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = tcp.write_all(reply.as_bytes()).await;
}

fn header(head: &str, name: &str) -> Option<String> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case(name)
            .then(|| v.trim().to_string())
    })
}

fn request_line(head: &str) -> &str {
    head.lines().next().unwrap()
}

async fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

#[tokio::test]
async fn soniox_key_check_against_a_fake_server() {
    let none = env(&[]);
    let proxies = Proxies::default();
    let ctx = Ctx {
        env: &*none,
        clock: &FixedClock,
        proxies: &proxies,
    };
    let key = ApiKey::from(KEY);

    let ok = Server::start(Some(200)).await;
    let verdict = check_soniox(&ok.url("/v1/models"), &key, &ctx, SHORT).await;
    assert_eq!(verdict, Verdict::Valid);
    let head = ok.head();
    assert_eq!(request_line(&head), "GET /v1/models HTTP/1.1");
    assert_eq!(
        header(&head, "authorization"),
        Some(format!("Bearer {KEY}"))
    );
    assert!(
        !request_line(&head).contains(KEY),
        "the key is never in the URL"
    );

    for code in [401, 403] {
        let s = Server::start(Some(code)).await;
        let verdict = check_soniox(&s.url("/v1/models"), &key, &ctx, SHORT).await;
        assert_eq!(verdict, Verdict::Rejected, "{code}");
    }
    for code in [500, 503, 429, 404, 302] {
        let s = Server::start(Some(code)).await;
        let verdict = check_soniox(&s.url("/v1/models"), &key, &ctx, SHORT).await;
        assert_eq!(verdict, Verdict::Unreachable(Why::Status(code)), "{code}");
    }

    // refused at once, or (Windows retries a refused connection for about 2 s) past the timeout
    let port = closed_port().await;
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let verdict = check_soniox(&url, &key, &ctx, SHORT).await;
    assert!(
        matches!(verdict, Verdict::Unreachable(Why::Connect | Why::Timeout)),
        "{verdict:?}"
    );

    let silent = Server::start(None).await;
    assert_eq!(
        check_soniox(&silent.url("/v1/models"), &key, &ctx, SHORT).await,
        Verdict::Unreachable(Why::Timeout)
    );

    assert_eq!(
        mt_engine::key_check::SONIOX_MODELS_URL,
        "https://api.soniox.com/v1/models"
    );
}

/// A provider, its base variable, the base's path, the request's path, the key's header, the codes that refuse.
type Case = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [u16],
);

#[tokio::test]
async fn provider_key_checks_use_each_providers_list_endpoint_and_header() {
    let key = ApiKey::from(KEY);
    let proxies = Proxies::default();
    let cases: [Case; 5] = [
        (
            "openai",
            "OPENAI_BASE_URL",
            "/v1",
            "/v1/models",
            "authorization",
            &[401, 403],
        ),
        (
            "deepseek",
            "DEEPSEEK_BASE_URL",
            "",
            "/models",
            "authorization",
            &[401, 403],
        ),
        (
            "openrouter",
            "OPENROUTER_BASE_URL",
            "/api/v1/",
            "/api/v1/key",
            "authorization",
            &[401, 403],
        ),
        (
            "anthropic",
            "ANTHROPIC_BASE_URL",
            "",
            "/v1/models",
            "x-api-key",
            &[401, 403],
        ),
        (
            "gemini",
            "GEMINI_BASE_URL",
            "/v1beta",
            "/v1beta/models",
            "x-goog-api-key",
            &[400, 401, 403],
        ),
    ];
    for (id, var, base, path, key_header, rejecting) in cases {
        let p = llm::get(id).unwrap();
        let ok = Server::start(Some(200)).await;
        let base_url = ok.url(base);
        let vars = env(&[(var, &base_url)]);
        let ctx = Ctx {
            env: &*vars,
            clock: &FixedClock,
            proxies: &proxies,
        };
        assert_eq!(
            check_provider(p, &key, &ctx, SHORT).await,
            Verdict::Valid,
            "{id}"
        );
        let head = ok.head();
        assert_eq!(request_line(&head), format!("GET {path} HTTP/1.1"), "{id}");
        assert!(!request_line(&head).contains(KEY), "{id}: key in the URL");
        let expected = if key_header == "authorization" {
            format!("Bearer {KEY}")
        } else {
            KEY.to_string()
        };
        assert_eq!(header(&head, key_header), Some(expected), "{id}");
        for other in ["authorization", "x-api-key", "x-goog-api-key"] {
            if other != key_header {
                assert_eq!(header(&head, other), None, "{id}: {other}");
            }
        }
        if id == "anthropic" {
            assert!(
                header(&head, "anthropic-version").is_some(),
                "anthropic-version"
            );
        }
        for &code in rejecting {
            let s = Server::start(Some(code)).await;
            let base_url = s.url(base);
            let vars = env(&[(var, &base_url)]);
            let ctx = Ctx {
                env: &*vars,
                clock: &FixedClock,
                proxies: &proxies,
            };
            assert_eq!(
                check_provider(p, &key, &ctx, SHORT).await,
                Verdict::Rejected,
                "{id} {code}"
            );
        }
        let s = Server::start(Some(500)).await;
        let base_url = s.url(base);
        let vars = env(&[(var, &base_url)]);
        let ctx = Ctx {
            env: &*vars,
            clock: &FixedClock,
            proxies: &proxies,
        };
        assert_eq!(
            check_provider(p, &key, &ctx, SHORT).await,
            Verdict::Unreachable(Why::Status(500)),
            "{id} 500"
        );
    }

    // the blocking call the app makes picks the service by the key's name
    let ok = Server::start(Some(401)).await;
    let base_url = ok.url("/v1");
    // off the runtime's thread, which keeps serving the fake server meanwhile
    let verdict = tokio::task::spawn_blocking(move || {
        let vars = env(&[("OPENAI_BASE_URL", &base_url)]);
        let proxies = Proxies::default();
        let ctx = Ctx {
            env: &*vars,
            clock: &FixedClock,
            proxies: &proxies,
        };
        check("OPENAI_API_KEY", &ApiKey::from(KEY), &ctx)
    })
    .await
    .unwrap();
    assert_eq!(verdict, Verdict::Rejected);
    assert_eq!(ok.head().lines().next().unwrap(), "GET /v1/models HTTP/1.1");
}
