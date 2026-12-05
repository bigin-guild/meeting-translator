//! Edges of `mt_engine::openai_rt`: frames tungstenite rejects, a connection reset after the handshake, audio deltas
//! in Python's lenient base64, and a null transcript delta.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::Event;
use mt_engine::openai_rt::{Options, Server, translate};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// What the fake server does once the client's session update arrived.
enum Then {
    Frames(Vec<Message>),
    /// Bytes written straight to the socket, past tungstenite's checks.
    Raw(Vec<u8>),
    /// The connection is reset (RST) once the handshake is done, without reading a frame.
    Reset,
}

async fn serve(then: Then) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "ws://{}/v1/realtime/translations",
        listener.local_addr().unwrap()
    );
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        if let Then::Reset = then {
            // the client's handshake read must be done before the reset, or it fails to connect instead
            tokio::time::sleep(Duration::from_millis(50)).await;
            // a zero linger resets the connection at once on drop, so nothing blocks
            #[expect(deprecated, reason = "the only way to send a reset (RST) from tokio")]
            ws.get_ref().set_linger(Some(Duration::ZERO)).unwrap();
            return;
        }
        let _update = ws.next().await;
        match then {
            Then::Frames(frames) => {
                for f in frames {
                    ws.send(f).await.unwrap();
                }
            }
            Then::Reset => unreachable!(),
            Then::Raw(bytes) => {
                ws.get_mut().write_all(&bytes).await.unwrap();
                ws.get_mut().flush().await.unwrap();
            }
        }
        while let Some(Ok(_)) = ws.next().await {}
    });
    url
}

async fn run(then: Then) -> (Result<(), String>, Vec<Event>) {
    let server = Server {
        url: serve(then).await,
        ..Server::default()
    };
    let mut events = Vec::new();
    let source = stream::iter(vec![Ok(vec![0u8; 960])]).chain(stream::pending());
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        translate(&server, "test-key", Options::new("en"), source, &mut |e| {
            events.push(e)
        }),
    )
    .await
    .expect("the session ends");
    (result.map_err(|e| e.to_string()), events)
}

fn text(json: &str) -> Message {
    Message::text(json.to_string())
}

const CLOSED: &str = r#"{"type": "session.closed"}"#;

#[tokio::test]
async fn a_frame_tungstenite_rejects_ends_the_session_with_an_error_naming_openai() {
    let not_utf8_text = vec![0x81, 0x02, 0xff, 0xfe];
    let reserved_bits = vec![0xf1, 0x00];
    for raw in [not_utf8_text, reserved_bits] {
        let shown = format!("{raw:02x?}");
        let (result, events) = run(Then::Raw(raw)).await;
        let err = result.expect_err(&shown);
        assert!(err.contains("OpenAI"), "{shown}: {err}");
        assert!(!events.contains(&Event::Endpoint), "{shown}: {events:?}");
    }
}

#[tokio::test]
async fn audio_deltas_are_read_as_pythons_lenient_base64() {
    let cases: [(&str, &[u8]); 6] = [
        ("AAEC\\nAwQ=", &[0, 1, 2, 3, 4]),
        ("AAF=", &[0, 1]),
        ("AA@@EC", &[0, 1, 2]),
        ("AAEC====", &[0, 1, 2]),
        ("AAE=AAE=", &[0, 1]),
        ("", &[]),
    ];
    for (delta, want) in cases {
        let msg = format!(r#"{{"type": "session.output_audio.delta", "delta": "{delta}"}}"#);
        let (result, events) = run(Then::Frames(vec![text(&msg), text(CLOSED)])).await;
        result.unwrap_or_else(|e| panic!("{delta}: {e}"));
        assert_eq!(
            events,
            vec![
                Event::Audio {
                    track: 0,
                    pcm: want.to_vec()
                },
                Event::Endpoint
            ],
            "{delta}"
        );
    }
    for delta in ["AAE", "A", "AAéEC", "AAEC "] {
        let msg = format!(r#"{{"type": "session.output_audio.delta", "delta": "{delta}"}}"#);
        let (result, _) = run(Then::Frames(vec![text(&msg), text(CLOSED)])).await;
        let err = result.expect_err(delta);
        assert!(err.contains("OpenAI"), "{delta}: {err}");
    }
}

#[tokio::test]
async fn a_null_transcript_delta_is_empty_text() {
    let src = text(r#"{"type": "session.input_transcript.delta", "delta": null}"#);
    let dst = text(r#"{"type": "session.output_transcript.delta", "delta": null}"#);
    let (result, events) = run(Then::Frames(vec![src, dst, text(CLOSED)])).await;
    result.expect("a clean end");
    assert_eq!(
        events,
        vec![
            Event::Src(String::new()),
            Event::Dst(String::new()),
            Event::Endpoint
        ]
    );
}

#[tokio::test]
async fn a_reset_right_after_the_handshake_is_worded_as_python() {
    for _ in 0..5 {
        let (result, events) = run(Then::Reset).await;
        assert_eq!(
            result.expect_err("a reset connection"),
            "no close frame received or sent"
        );
        assert!(events.is_empty(), "{events:?}");
    }
}
