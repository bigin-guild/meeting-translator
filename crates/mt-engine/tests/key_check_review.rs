//! Review round 1 of the key check (`mt_engine::key_check`): Gemini's 400 means a refused key only when it says so,
//! and a redirect is never followed to another host. Fake servers on 127.0.0.1 only.

mod llm_fake;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use llm_fake::{FixedClock, env};
use mt_engine::ApiKey;
use mt_engine::key_check::{Verdict, Why, check_provider, check_soniox};
use mt_engine::llm::{self, Ctx};
use mt_engine::proxy::Proxies;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SHORT: Duration = Duration::from_millis(400);

/// Answers every request with this status line, extra headers and body; counts the requests.
async fn serve(
    status: &'static str,
    headers: String,
    body: &'static str,
) -> (u16, Arc<Mutex<u32>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = Arc::new(Mutex::new(0));
    let seen = count.clone();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if tcp.read(&mut byte).await.unwrap_or(0) == 0 {
                    break;
                }
                head.push(byte[0]);
            }
            *seen.lock().unwrap() += 1;
            let reply = format!(
                "HTTP/1.1 {status}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = tcp.write_all(reply.as_bytes()).await;
        }
    });
    (port, count)
}

#[tokio::test]
async fn gemini_400_is_a_refused_key_only_when_it_says_so() {
    let gemini = llm::get("gemini").unwrap();
    let proxies = Proxies::default();
    let key = ApiKey::from("canary-gemini");
    let cases = [
        (
            r#"{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT", "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "API_KEY_INVALID"}]}}"#,
            Verdict::Rejected,
        ),
        (
            r#"{"error": {"code": 400, "message": "User location is not supported for the API use.", "status": "FAILED_PRECONDITION"}}"#,
            Verdict::Unreachable(Why::Status(400)),
        ),
        ("", Verdict::Unreachable(Why::Status(400))),
    ];
    for (body, expected) in cases {
        let (port, _) = serve("400 Bad Request", String::new(), body).await;
        let base = format!("http://127.0.0.1:{port}/v1beta");
        let vars = env(&[("GEMINI_BASE_URL", &base)]);
        let ctx = Ctx {
            env: &*vars,
            clock: &FixedClock,
            proxies: &proxies,
        };
        assert_eq!(
            check_provider(gemini, &key, &ctx, SHORT).await,
            expected,
            "{body}"
        );
    }
    // another provider's 400 says nothing about the key
    let (port, _) = serve(
        "400 Bad Request",
        String::new(),
        r#"{"error": "API_KEY_INVALID"}"#,
    )
    .await;
    let base = format!("http://127.0.0.1:{port}/v1");
    let vars = env(&[("OPENAI_BASE_URL", &base)]);
    let ctx = Ctx {
        env: &*vars,
        clock: &FixedClock,
        proxies: &proxies,
    };
    assert_eq!(
        check_provider(llm::get("openai").unwrap(), &key, &ctx, SHORT).await,
        Verdict::Unreachable(Why::Status(400))
    );
}

#[tokio::test]
async fn a_redirect_is_not_followed_with_the_key() {
    let (other, reached) = serve("200 OK", String::new(), "{}").await;
    let (port, _) = serve(
        "302 Found",
        format!("Location: http://127.0.0.1:{other}/v1/models\r\n"),
        "",
    )
    .await;
    let none = env(&[]);
    let proxies = Proxies::default();
    let ctx = Ctx {
        env: &*none,
        clock: &FixedClock,
        proxies: &proxies,
    };
    let url = format!("http://127.0.0.1:{port}/v1/models");
    assert_eq!(
        check_soniox(&url, &ApiKey::from("canary"), &ctx, SHORT).await,
        Verdict::Unreachable(Why::Status(302))
    );
    assert_eq!(*reached.lock().unwrap(), 0, "the other host got nothing");
}
