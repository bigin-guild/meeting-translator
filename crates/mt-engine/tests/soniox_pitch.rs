//! `speak()` with the real gender source (`PitchSource`) against fake Soniox STT and TTS servers on 127.0.0.1:
//! `tests/app_test.py`'s `test_voice_by_gender_flow`, `test_voice_by_sentence_pitch` and the `pcm` of `test_mishear`,
//! and the source's audio writes not waiting for a measurement.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt, stream};
use mt_core::events::Event;
use mt_engine::soniox::client::{AudioError, Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{Flush, GenderSource, Live, PitchSource, Replayers, Speak, speak};
use mt_engine::soniox::tts::TtsServer;
use mt_engine::soniox::{Repair, RepairRequest};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const TIMEOUT: Duration = Duration::from_secs(30);

/// `_voice_like`: a vowel-ish sound at pitch `f0`, harmonics falling off, a slight vibrato, int16 at 16 kHz.
fn voice_like(f0: f64, seconds: f64) -> Vec<i16> {
    let rate = 16000.0;
    let n = (seconds * rate) as usize;
    let mut phase = 0.0;
    let x: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            phase += f0 * (1.0 + 0.02 * (2.0 * PI * 5.0 * t).sin());
            let p = 2.0 * PI * phase / rate;
            (1..12)
                .map(|k| (f64::from(k) * p).sin() / f64::from(k))
                .sum()
        })
        .collect();
    let max = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter().map(|v| (v / max * 8000.0) as i16).collect()
}

fn le(x: &[i16]) -> Vec<u8> {
    x.iter().flat_map(|v| v.to_le_bytes()).collect()
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// The fake STT server: once `len` bytes of audio came (or, with `len` 0, once the audio ended), sends each batch of
/// tokens, `gap` apart, then `finished` at the end of the audio.
async fn stt_server(listener: TcpListener, len: usize, batches: Vec<Value>, gap: Duration) {
    let Ok((tcp, _)) = listener.accept().await else {
        return;
    };
    let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let (mut sink, mut source) = ws.split();
    let _config = source.next().await;
    let (mut got, mut sent) = (0, false);
    let send = async |sink: &mut _| {
        for b in &batches {
            let msg = json!({"tokens": b}).to_string();
            let _ = SinkExt::send(sink, Message::text(msg)).await;
            tokio::time::sleep(gap).await;
        }
    };
    while let Some(Ok(msg)) = source.next().await {
        match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Binary(b) => {
                got += b.len();
                if len > 0 && got >= len && !sent {
                    sent = true;
                    send(&mut sink).await;
                }
            }
            _ => {}
        }
    }
    if !sent {
        send(&mut sink).await;
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = sink.send(Message::text(finished)).await;
    while let Some(Ok(_)) = source.next().await {}
}

/// The fake TTS server: every stream is read (480 bytes of audio, then `terminated`); records (voice, text).
async fn tts_server(listener: TcpListener, said: Arc<Mutex<Vec<(String, String)>>>) {
    while let Ok((tcp, _)) = listener.accept().await {
        let said = Arc::clone(&said);
        tokio::spawn(async move {
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
                return;
            };
            loop {
                let Some(cfg) = next_json(&mut ws).await else {
                    return;
                };
                if cfg["keep_alive"] == true {
                    continue;
                }
                let Some(text) = next_json(&mut ws).await else {
                    return;
                };
                said.lock().unwrap().push((
                    cfg["voice"].as_str().unwrap_or_default().to_owned(),
                    text["text"].as_str().unwrap_or_default().to_owned(),
                ));
                let sid = cfg["stream_id"].clone();
                let audio = "A".repeat(640); // 480 zero bytes in base64
                for a in [
                    json!({"stream_id": sid, "audio": audio}),
                    json!({"stream_id": sid, "terminated": true}),
                ] {
                    if ws.send(Message::text(a.to_string())).await.is_err() {
                        return;
                    }
                }
            }
        });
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

struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

fn no_meter() -> Box<dyn Meter + Send> {
    Box::new(NoMeter)
}

/// The audio in 3200-byte chunks 2 ms apart, then `quiet` chunks of `filler` 20 ms apart.
fn audio_in(
    pcm: Vec<u8>,
    quiet: usize,
    filler: Vec<u8>,
) -> impl futures_util::Stream<Item = Result<Chunk, AudioError>> + Send {
    let chunks: Vec<(Vec<u8>, Duration)> = pcm
        .chunks(3200)
        .map(|c| (c.to_vec(), Duration::from_millis(2)))
        .chain((0..quiet).map(|_| (filler.clone(), Duration::from_millis(20))))
        .collect();
    stream::iter(chunks).then(|(c, wait)| async move {
        tokio::time::sleep(wait).await;
        Ok(Chunk::Audio(c))
    })
}

struct Run {
    said: Vec<(String, String)>,
    events: Vec<Event>,
}

async fn run(
    options: Options,
    live: Live,
    voice: &str,
    audio: impl futures_util::Stream<Item = Result<Chunk, AudioError>> + Send,
    stt: (usize, Vec<Value>, Duration),
) -> Run {
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let said = Arc::new(Mutex::new(Vec::new()));
    tokio::spawn(stt_server(stt_listener, stt.0, stt.1, stt.2));
    tokio::spawn(tts_server(tts_listener, Arc::clone(&said)));
    let start = Instant::now();
    let cfg = Speak {
        stt: Server {
            url: stt_url,
            ..Server::default()
        },
        tts: TtsServer {
            url: tts_url,
            ..TtsServer::default()
        },
        api_key: "test-key".into(),
        options,
        voice: voice.into(),
        flush: Flush::default(),
        live: Arc::new(Mutex::new(live)),
        replayers: Replayers::default(),
        clock: Arc::new(move || 1000.0 + start.elapsed().as_secs_f64()),
        echo: None,
        on_tokens: None,
    };
    let events = Arc::new(Mutex::new(Vec::new()));
    let out = Arc::clone(&events);
    tokio::time::timeout(
        TIMEOUT,
        speak(
            cfg,
            audio,
            Box::new(PitchSource::default()),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e: Event| out.lock().unwrap().push(e)),
        ),
    )
    .await
    .expect("speak ends")
    .expect("speak succeeds");
    let said = said.lock().unwrap().clone();
    let events = events.lock().unwrap().clone();
    Run { said, events }
}

fn by_gender() -> Live {
    Live {
        voice: true,
        voice_per_speaker: true,
        voice_by_gender: true,
        ..Live::default()
    }
}

fn diarized() -> Options {
    Options {
        diarize: true,
        ..Options::new("vi", "en")
    }
}

fn said(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(v, t)| ((*v).to_owned(), (*t).to_owned()))
        .collect()
}

#[tokio::test]
async fn test_voice_by_gender_flow() {
    let (man, woman) = (voice_like(115.0, 1.2), voice_like(220.0, 1.2));
    // speaker 1, 2, 1
    let stream = le(&[man.clone(), woman, man].concat());
    let tok = |t: &str, st: &str, spk: &str, a: Option<(u32, u32)>| {
        let mut d = json!({"text": t, "is_final": true, "translation_status": st, "speaker": spk});
        if let Some((a, b)) = a {
            d["start_ms"] = json!(a);
            d["end_ms"] = json!(b);
        }
        d
    };
    let end = json!({"text": "<end>", "is_final": true});
    let batches = vec![
        json!([
            tok("Chào", "original", "1", Some((0, 600))),
            tok(" cháu.", "original", "1", Some((600, 1150))),
            tok("Hi grandson.", "translation", "1", None),
            end
        ]),
        json!([
            tok("Cháu", "original", "2", Some((1200, 1800))),
            tok(" chào ông.", "original", "2", Some((1800, 2350))),
            tok("Hello grandpa.", "translation", "2", None),
            end
        ]),
        json!([
            tok("Ăn", "original", "1", Some((2400, 3000))),
            tok(" cơm chưa?", "original", "1", Some((3000, 3550))),
            tok("Have you eaten?", "translation", "1", None),
            end
        ]),
    ];
    let len = stream.len();
    // "Maya": a woman's voice first
    let r = run(
        diarized(),
        by_gender(),
        "Maya",
        audio_in(stream, 60, vec![0; 3200]),
        (len, batches, Duration::from_millis(300)),
    )
    .await;
    assert_eq!(
        r.said,
        said(&[
            ("Daniel", "Hi grandson."),
            ("Maya", "Hello grandpa."),
            ("Daniel", "Have you eaten?")
        ])
    );
    let logged: Vec<_> = r
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Pitch(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    let speakers: std::collections::BTreeSet<_> =
        logged.iter().map(|p| p.speaker.as_str()).collect();
    assert_eq!(speakers, ["1", "2"].into(), "{logged:?}");
    let last = |spk: &str| logged.iter().rev().find(|p| p.speaker == spk).unwrap();
    assert!(
        last("1").gender.as_deref() == Some("m") && last("1").hz.unwrap() < 140,
        "{logged:?}"
    );
    assert!(
        last("2").gender.as_deref() == Some("f") && last("2").hz.unwrap() > 190,
        "{logged:?}"
    );
    // logged again only when the pitch moved PITCH_LOG_STEP_HZ or the verdict changed
    for spk in ["1", "2"] {
        let mine: Vec<_> = logged.iter().filter(|p| p.speaker == spk).collect();
        for w in mine.windows(2) {
            assert!(
                w[0].gender != w[1].gender
                    || (w[0].hz.unwrap() - w[1].hz.unwrap()).abs()
                        >= mt_engine::soniox::speak::PITCH_LOG_STEP_HZ,
                "{mine:?}"
            );
        }
    }
    let picks: Vec<_> = r
        .events
        .iter()
        .filter_map(|e| match e {
            Event::VoicePick(p) => Some((
                p.speaker.clone().unwrap_or_default(),
                p.gender.clone().unwrap_or_default(),
                p.voice.clone().unwrap_or_default(),
                p.by.clone(),
                p.from.clone(),
                p.text.clone(),
            )),
            _ => None,
        })
        .collect();
    let want: Vec<_> = [
        ("1", "m", "Daniel", "dst", "sentence", "Hi grandson."),
        ("2", "f", "Maya", "dst", "sentence", "Hello grandpa."),
        ("1", "m", "Daniel", "dst", "sentence", "Have you eaten?"),
    ]
    .iter()
    .map(|t| {
        (
            t.0.to_owned(),
            t.1.to_owned(),
            t.2.to_owned(),
            t.3.to_owned(),
            t.4.to_owned(),
            t.5.to_owned(),
        )
    })
    .collect();
    assert_eq!(picks, want);
}

#[tokio::test]
async fn test_voice_by_sentence_pitch() {
    let (man, woman) = (voice_like(115.0, 1.2), voice_like(220.0, 1.2));
    // 0-1.2 s man, 1.2-2.4 woman, 2.4-3.6 man, then a little of the woman
    let stream = le(&[man.clone(), woman.clone(), man, woman[..3200].to_vec()].concat());
    // all one "speaker"
    let tok = |t: &str, st: &str, a: Option<(u32, u32)>| {
        let mut d = json!({"text": t, "is_final": true, "translation_status": st, "speaker": "1"});
        if let Some((a, b)) = a {
            d["start_ms"] = json!(a);
            d["end_ms"] = json!(b);
        }
        d
    };
    let batches = vec![json!([
        tok("Chào", "original", Some((0, 600))),
        tok(" cháu.", "original", Some((600, 1150))),
        tok("Hi grandson.", "translation", None),
        tok("Cháu", "original", Some((1250, 1800))),
        tok(" chào ông.", "original", Some((1800, 2350))),
        tok(" Hello", "translation", None),
        tok(" grandpa.", "translation", None),
        tok("Ăn", "original", Some((2450, 3000))),
        tok(" cơm chưa?", "original", Some((3000, 3550))),
        tok(" Have you eaten?", "translation", None),
        tok("Dạ.", "original", Some((3600, 3700))),
        tok(" Yes.", "translation", None),
        {"text": "<end>", "is_final": true}
    ])];
    let len = stream.len();
    let r = run(
        diarized(),
        by_gender(),
        "Maya",
        audio_in(stream, 60, vec![0; 3200]),
        (len, batches, Duration::ZERO),
    )
    .await;
    // the speaker as a whole sounds like a man (two of three stretches): Daniel; the woman's sentence gets a
    // woman's voice, the short "Yes." the speaker's
    assert_eq!(
        r.said,
        said(&[
            ("Daniel", "Hi grandson."),
            ("Maya", "Hello grandpa."),
            ("Daniel", "Have you eaten?"),
            ("Daniel", "Yes.")
        ])
    );
    let picks: Vec<_> = r
        .events
        .iter()
        .filter_map(|e| match e {
            Event::VoicePick(p) => Some((
                p.from.clone(),
                p.gender.clone().unwrap_or_default(),
                p.hz.is_some(),
            )),
            _ => None,
        })
        .collect();
    let want: Vec<_> = [
        ("sentence", "m"),
        ("sentence", "f"),
        ("sentence", "m"),
        ("speaker", "m"),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned(), true))
    .collect();
    assert_eq!(picks, want);
}

#[tokio::test]
async fn mishear_carries_the_taped_audio() {
    let tok = |text: &str, st: &str, lang: &str, a: Option<(u32, u32)>| {
        let mut t = json!({"text": text, "is_final": true, "translation_status": st, "language": lang,
                           "speaker": "1"});
        if let Some((a, b)) = a {
            t["start_ms"] = json!(a);
            t["end_ms"] = json!(b);
        }
        t
    };
    // Korean 아침에 메일 written "À, chị mê mấy": the words come once all the audio is in
    let batches = vec![json!([
        tok("À, chị mê mấy", "none", "vi", Some((100, 800))),
        tok(" 보냈어요.", "original", "ko", Some((900, 1500))),
        tok("Đã gửi.", "translation", "vi", None),
        tok(" 확인하셨어요?", "original", "ko", Some((1600, 2200))),
        tok(" Anh đã kiểm tra chưa?", "translation", "vi", None),
        {"text": "<end>", "is_final": true}
    ])];
    let start = Instant::now();
    let repair = Repair::new(
        Arc::new(|_: &RepairRequest| Ok("Sáng nay tôi đã gửi email.".to_owned())),
        "vi",
        Box::new(move || 1000.0 + start.elapsed().as_secs_f64()),
    );
    let options = Options {
        repair: Some(repair),
        ..Options::new("auto", "vi")
    };
    let live = Live {
        voice: true,
        ..Live::default()
    };
    // 1 s of [1, 0] bytes
    let r = run(
        options,
        live,
        "Adrian",
        audio_in(Vec::new(), 10, [1u8, 0].repeat(1600)),
        (0, batches, Duration::ZERO),
    )
    .await;
    let mishears: Vec<_> = r
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Mishear(m) => Some(m.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(mishears.len(), 1, "{:?}", r.events);
    // 0.1 - 1.5 s with 0.5 s around, but only 1 s was sent
    assert_eq!(mishears[0].pcm, Some([1u8, 0].repeat(16000)));
}

#[test]
fn writing_audio_does_not_wait_for_a_measurement() {
    let source = Arc::new(PitchSource::default());
    source.write(&le(&voice_like(120.0, 30.0)));
    let started = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let measuring = std::thread::spawn({
        let (source, started, done) =
            (Arc::clone(&source), Arc::clone(&started), Arc::clone(&done));
        move || {
            started.store(true, Ordering::SeqCst);
            // 30 s of audio: far longer than the writes below
            source.sentence(0.0, 30_000.0);
            done.store(true, Ordering::SeqCst);
        }
    });
    while !started.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    // 50 ms of writes: a write waiting on the measurement would return only once it is done
    let t = Instant::now();
    // (one sample each, so the voice measured stays on the tape)
    while t.elapsed() < Duration::from_millis(50) {
        source.write(&[0u8; 2]);
        std::thread::sleep(Duration::from_millis(1));
    }
    let finished_first = done.load(Ordering::SeqCst);
    measuring.join().unwrap();
    assert!(
        !finished_first,
        "the writes returned only after the measurement ended"
    );
}
