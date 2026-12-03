//! Close errors after the client closed first (its audio source failed), worded as Python's `websockets` words them.

use futures_util::{StreamExt, stream};
use mt_engine::soniox::client::{AudioError, Chunk, Count, Meter, Options, Server, translate};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

#[tokio::test]
async fn a_lost_connection_after_the_client_closed_is_worded_as_python() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = Server {
        url: format!("ws://{}", listener.local_addr().unwrap()),
        ..Server::default()
    };
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, Message::Close(_)) {
                return; // dropped without answering the client's close
            }
        }
    });
    let audio = stream::iter([
        Ok(Chunk::Audio(vec![0; 320])),
        Err::<Chunk, AudioError>("mic gone".into()),
    ]);
    let err = translate(
        &server,
        "test-key",
        Options::new("en", "vi"),
        audio,
        &|| 0.0,
        &mut NoMeter,
        &mut |_| {},
    )
    .await
    .expect_err("the connection was lost");
    assert_eq!(err.to_string(), "sent 1000 (OK); no close frame received");
}
