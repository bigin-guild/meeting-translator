//! The echo check inside `speak` (`mt/soniox.py` `speak(echo=…, on_tokens=…)`): tests/app_test.py's
//! `test_echo_not_spoken`, and the check judged on Soniox's audio times. Fake Soniox servers on 127.0.0.1.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt, stream};
use mt_core::echoguard::EchoGuard;
use mt_core::events::Event;
use mt_engine::soniox::client::{Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{Flush, PitchSource, Replayers, Speak, speak};
use mt_engine::soniox::tts::TtsServer;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// 100 ms of audio per chunk, every 20 ms.
const CHUNK: usize = 3200;
const NOW: f64 = 1000.0;

type Seen = Arc<Mutex<Option<Value>>>;

/// Sends `batches` once audio came, 0.6 s apart (past the burst flush: each utterance is read on its own), then
/// `finished` when the client ends.
async fn stt_connection(tcp: tokio::net::TcpStream, batches: Vec<Value>, seen: Seen) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let Some(Ok(Message::Text(cfg))) = ws.next().await else {
        return;
    };
    *seen.lock().unwrap() = serde_json::from_str(&cfg).ok();
    let mut sent = false;
    while let Some(Ok(msg)) = ws.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(_) if !sent => {
                sent = true;
                for b in &batches {
                    let _ = ws
                        .send(Message::text(json!({"tokens": b}).to_string()))
                        .await;
                    tokio::time::sleep(Duration::from_millis(600)).await;
                }
            }
            _ => {}
        }
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = ws.send(Message::text(finished)).await;
    while let Some(Ok(_)) = ws.next().await {}
}

/// mock_test.soniox_tts: 200 ms of 24 kHz audio per stream.
async fn tts_connection(tcp: tokio::net::TcpStream) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let pcm = base64::engine::general_purpose::STANDARD.encode([1u8, 0].repeat(4800));
    loop {
        let Some(cfg) = next_json(&mut ws).await else {
            return;
        };
        if cfg["keep_alive"] == true {
            continue;
        }
        if next_json(&mut ws).await.is_none() {
            return;
        }
        let sid = cfg["stream_id"].clone();
        for a in [
            json!({"stream_id": sid, "audio": pcm, "audio_end": false}),
            json!({"stream_id": sid, "audio": "", "audio_end": true}),
            json!({"stream_id": sid, "terminated": true}),
        ] {
            if ws.send(Message::text(a.to_string())).await.is_err() {
                return;
            }
        }
    }
}

async fn next_json(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> Option<Value> {
    loop {
        match ws.next().await? {
            Ok(Message::Text(t)) => return serde_json::from_str(&t).ok(),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

async fn servers(batches: Vec<Value>, seen: Seen) -> (Server, TtsServer) {
    let stt = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tts = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let urls = (
        format!("ws://{}", stt.local_addr().unwrap()),
        format!("ws://{}", tts.local_addr().unwrap()),
    );
    tokio::spawn(async move {
        while let Ok((tcp, _)) = tts.accept().await {
            tokio::spawn(tts_connection(tcp));
        }
    });
    tokio::spawn(async move {
        while let Ok((tcp, _)) = stt.accept().await {
            tokio::spawn(stt_connection(tcp, batches.clone(), seen.clone()));
        }
    });
    (
        Server {
            url: urls.0,
            ..Server::default()
        },
        TtsServer {
            url: urls.1,
            ..TtsServer::default()
        },
    )
}

struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

fn no_meter() -> Box<dyn Meter + Send> {
    Box::new(NoMeter)
}

fn tok(text: &str, status: &str, speaker: Option<&str>, ms: Option<(u64, u64)>) -> Value {
    let mut t = json!({"text": text, "is_final": true, "translation_status": status});
    if let Some(s) = speaker {
        t["speaker"] = json!(s);
    }
    if let Some((a, b)) = ms {
        t["start_ms"] = json!(a);
        t["end_ms"] = json!(b);
    }
    t
}

fn end() -> Value {
    json!({"text": "<end>", "is_final": true})
}

/// Runs `speak` vi→en on 2.4 s of audio, on a clock that stands at `NOW`; its events.
async fn run(cfg: Speak) -> Vec<Event> {
    let audio = stream::iter(0..120).then(|_| async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(Chunk::Audio(vec![0; CHUNK]))
    });
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let out = events.clone();
    let result = tokio::time::timeout(
        Duration::from_secs(15),
        speak(
            cfg,
            audio,
            Box::new(PitchSource::default()),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e| out.lock().unwrap().push(e)),
        ),
    )
    .await;
    assert!(matches!(result, Ok(Ok(()))), "speak did not end well");
    events.lock().unwrap().clone()
}

fn config(stt: Server, tts: TtsServer, options: Options) -> Speak {
    Speak {
        stt,
        tts,
        api_key: "test-key".into(),
        options,
        voice: "Adrian".into(),
        flush: Flush::default(),
        live: Arc::default(),
        replayers: Replayers::default(),
        clock: Arc::new(|| NOW),
        echo: None,
        on_tokens: None,
    }
}

fn said(evs: &[Event]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            Event::TtsStart { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn echo_not_spoken() {
    let one = Some("1");
    let two = Some("2");
    let batches = vec![
        json!([
            tok("Uploading the", "none", one, None),
            tok(" rent rolls", "none", one, None),
            tok(" now.", "none", one, None),
            end()
        ]),
        json!([
            tok("Xin chào", "original", two, None),
            tok(" mọi người.", "original", two, None),
            tok("Hello everyone.", "translation", two, None),
            end()
        ]),
        json!([
            tok("Tôi đồng ý", "original", one, None),
            tok(" với kế hoạch.", "original", one, None),
            tok("I agree with the plan.", "translation", one, None),
            end()
        ]),
    ];
    let seen = Seen::default();
    let (stt, tts) = servers(batches, seen.clone()).await;
    let guard = Arc::new(EchoGuard::default());
    // the listen direction heard it first, in pieces of words
    for piece in [
        " I was",
        " upload",
        "ing the rent",
        " rolls now.",
        " Xin",
        " chào mọi",
        " người.",
    ] {
        guard.heard(piece, NOW, None);
    }
    guard.boundary();
    let mut options = Options::new("vi", "en");
    options.diarize = true;
    let mut cfg = config(stt, tts, options);
    {
        let mut live = cfg.live.lock().unwrap();
        live.voice = true;
        live.speak_same = true;
    }
    let g = guard.clone();
    cfg.echo = Some(Arc::new(move |text, span| {
        g.is_echo(text, NOW, false, None, span)
    }));
    let ev = run(cfg).await;

    let cfg = seen.lock().unwrap().clone().unwrap_or_default();
    assert_eq!(cfg["enable_speaker_diarization"], json!(true), "{cfg}");
    assert_eq!(said(&ev), ["I agree with the plan."], "{ev:?}"); // your own words only
    let echoed: Vec<&str> = ev
        .iter()
        .filter_map(|e| match e {
            Event::Echo(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(echoed.len(), 2, "{echoed:?}");
    assert!(echoed[0].contains("rent rolls"), "{echoed:?}");
    assert!(echoed[1].contains("Xin chào"), "{echoed:?}");
    let speakers: Vec<&str> = ev
        .iter()
        .filter_map(|e| match e {
            Event::Speaker(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(speakers, ["1", "2", "1"], "{ev:?}");
    let at = |want: &Event| ev.iter().position(|e| e == want).unwrap();
    // announced before the words
    assert!(at(&Event::Speaker("2".into())) < at(&Event::Src("Xin chào".into())));
}

type Judged = Arc<Mutex<Vec<(String, Option<(f64, f64)>)>>>;
type Reported = Arc<Mutex<Vec<(Vec<(String, f64, f64)>, Vec<(f64, f64)>)>>>;

#[tokio::test]
async fn echo_judged_on_audio_times() {
    // one message: a segment whose translation comes in two pieces, an endpoint, then the next segment
    let batches = vec![json!([
        tok("Tôi", "original", None, Some((0, 200))),
        tok(" đồng ý", "original", None, Some((200, 500))),
        tok(" với kế hoạch.", "original", None, Some((500, 1000))),
        tok("I agree", "translation", None, None),
        tok(" with the plan.", "translation", None, None),
        end(),
        tok(" Còn gì", "original", None, Some((1200, 1400))),
        tok(" không?", "original", None, Some((1400, 1600))),
        tok("Anything else?", "translation", None, None),
        end(),
    ])];
    let (stt, tts) = servers(batches, Seen::default()).await;
    let mut cfg = config(stt, tts, Options::new("vi", "en"));
    let judged = Judged::default();
    let reported = Reported::default();
    let j = judged.clone();
    cfg.echo = Some(Arc::new(move |text, span| {
        j.lock().unwrap().push((text.to_string(), span));
        false
    }));
    let r = reported.clone();
    cfg.on_tokens = Some(Arc::new(move |finals, heard| {
        r.lock().unwrap().push((finals.to_vec(), heard.to_vec()))
    }));
    let ev = run(cfg).await;

    // the first sample was captured one chunk before the clock's time
    let t0 = NOW - CHUNK as f64 / 32000.0;
    let at = |ms: f64| t0 + ms / 1000.0;
    let finals = |words: &[(&str, f64, f64)]| -> Vec<(String, f64, f64)> {
        words
            .iter()
            .map(|(w, a, b)| (w.to_string(), at(*a), at(*b)))
            .collect()
    };
    let first = finals(&[
        ("Tôi", 0.0, 200.0),
        (" đồng ý", 200.0, 500.0),
        (" với kế hoạch.", 500.0, 1000.0),
    ]);
    let second = finals(&[(" Còn gì", 1200.0, 1400.0), (" không?", 1400.0, 1600.0)]);
    let spans = |f: &[(String, f64, f64)]| f.iter().map(|(_, a, b)| (*a, *b)).collect::<Vec<_>>();
    assert_eq!(
        *reported.lock().unwrap(),
        [
            (first.clone(), spans(&first)),
            (second.clone(), spans(&second))
        ]
    );
    assert_eq!(
        *judged.lock().unwrap(),
        [
            (
                "Tôi đồng ý với kế hoạch.".to_string(),
                Some((at(0.0), at(1000.0)))
            ),
            (" Còn gì không?".to_string(), Some((at(1200.0), at(1600.0)))),
        ]
    );
    assert_eq!(
        said(&ev),
        ["I agree with the plan.", "Anything else?"],
        "{ev:?}"
    );
    assert!(!ev.iter().any(|e| matches!(e, Event::Echo(_))), "{ev:?}");
}
