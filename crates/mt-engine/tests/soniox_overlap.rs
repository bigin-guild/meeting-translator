//! Parity tier 3: `speak` with `Live::overlap` against fake Soniox STT and TTS servers on 127.0.0.1, as
//! `test_speak_overlap_voices` and `test_speak_overlap_switch_and_stop` (with `test_speak_switch_language`) check
//! `mt/soniox.py`, with their expected values.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, Stream, StreamExt, stream};
use mt_core::events::Event;
use mt_core::voices::Gender;
use mt_engine::soniox::client::{AudioError, Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{
    Flush, GenderSource, Live, PitchStats, Replayers, SentencePitch, Speak, speak,
};
use mt_engine::soniox::tts::TtsServer;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

const CHUNK: usize = 640;
const TIMEOUT: Duration = Duration::from_secs(20);

/// What an STT connection got: its target language, its audio frames, whether it was asked to finalize.
#[derive(Clone, Debug, Default)]
struct Conn {
    dst: String,
    chunks: u64,
    finalized: bool,
}

/// What a fake STT connection sends when it got its `n`th frame (`Some(n)`) or a finalize (`None`): messages, each
/// after a wait.
type Script = Arc<dyn Fn(&str, usize, Option<u64>) -> Vec<(Duration, Value)> + Send + Sync>;

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn stt_server(listener: TcpListener, script: Script, conns: Arc<Mutex<Vec<Conn>>>) {
    while let Ok((tcp, _)) = listener.accept().await {
        tokio::spawn(stt_connection(tcp, Arc::clone(&script), Arc::clone(&conns)));
    }
}

async fn stt_connection(tcp: TcpStream, script: Script, conns: Arc<Mutex<Vec<Conn>>>) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    let Some(cfg) = next_json(&mut ws).await else {
        return;
    };
    let dst = cfg["translation"]["target_language"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let me = {
        let mut conns = conns.lock().unwrap();
        conns.push(Conn {
            dst: dst.clone(),
            ..Conn::default()
        });
        conns.len() - 1
    };
    while let Some(Ok(msg)) = ws.next().await {
        let answer = match msg {
            Message::Text(t) if t.is_empty() => break,
            Message::Text(t) => {
                let v: Value = serde_json::from_str(&t).unwrap_or_default();
                if v["type"] != "finalize" {
                    continue;
                }
                conns.lock().unwrap()[me].finalized = true;
                script(&dst, me, None)
            }
            Message::Binary(_) => {
                let n = {
                    let mut conns = conns.lock().unwrap();
                    conns[me].chunks += 1;
                    conns[me].chunks
                };
                script(&dst, me, Some(n))
            }
            _ => continue,
        };
        for (wait, m) in answer {
            tokio::time::sleep(wait).await;
            if ws.send(Message::text(m.to_string())).await.is_err() {
                return;
            }
        }
    }
    let finished = json!({"tokens": [], "finished": true}).to_string();
    let _ = ws.send(Message::text(finished)).await;
    while let Some(Ok(_)) = ws.next().await {}
}

/// A stream the fake TTS server read: its connection, language, text, when it came and when it was answered.
#[derive(Clone, Debug)]
struct Read {
    conn: usize,
    language: String,
    text: String,
    start: Instant,
    end: Instant,
}

#[derive(Default)]
struct TtsLog {
    reads: Mutex<Vec<Read>>,
    /// Streams asked for, answered or not.
    asked: AtomicUsize,
    open: AtomicUsize,
}

type Synth = Arc<dyn Fn(&str) -> Duration + Send + Sync>;

async fn tts_server(listener: TcpListener, synth: Synth, log: Arc<TtsLog>) {
    let mut conns = 0;
    while let Ok((tcp, _)) = listener.accept().await {
        log.open.fetch_add(1, Ordering::SeqCst);
        let (synth, log) = (Arc::clone(&synth), Arc::clone(&log));
        tokio::spawn(async move {
            tts_connection(conns, tcp, synth, &log).await;
            log.open.fetch_sub(1, Ordering::SeqCst);
        });
        conns += 1;
    }
}

async fn tts_connection(conn: usize, tcp: TcpStream, synth: Synth, log: &TtsLog) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
        return;
    };
    loop {
        let Some(mut cfg) = next_json(&mut ws).await else {
            return;
        };
        while cfg["keep_alive"] == true {
            let Some(next) = next_json(&mut ws).await else {
                return;
            };
            cfg = next;
        }
        let Some(said) = next_json(&mut ws).await else {
            return;
        };
        log.asked.fetch_add(1, Ordering::SeqCst);
        let start = Instant::now();
        let text = said["text"].as_str().unwrap_or_default().to_owned();
        // synthesizing; a connection the client closes meanwhile ends here
        let wait = synth(&text);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = closed(&mut ws) => return,
        }
        let sid = cfg["stream_id"].clone();
        for m in [
            json!({"stream_id": sid, "audio": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}),
            json!({"stream_id": sid, "terminated": true}),
        ] {
            if ws.send(Message::text(m.to_string())).await.is_err() {
                return;
            }
        }
        log.reads.lock().unwrap().push(Read {
            conn,
            language: cfg["language"].as_str().unwrap_or_default().to_owned(),
            text,
            start,
            end: Instant::now(),
        });
    }
}

/// Ends when the client closes the connection or drops it.
async fn closed(ws: &mut WebSocketStream<TcpStream>) {
    loop {
        match ws.next().await {
            None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
            Some(Ok(_)) => {}
        }
    }
}

async fn next_json(ws: &mut WebSocketStream<TcpStream>) -> Option<Value> {
    loop {
        match ws.next().await? {
            Ok(Message::Text(t)) => return serde_json::from_str(&t).ok(),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

struct NoPitch;

impl GenderSource for NoPitch {
    fn write(&self, _pcm: &[u8]) {}
    fn speech(&self, _speaker: &str, _start_ms: f64, _end_ms: f64) -> Vec<String> {
        Vec::new()
    }
    fn flush(&self) -> Vec<String> {
        Vec::new()
    }
    fn gender(&self, _speaker: Option<&str>) -> Option<Gender> {
        None
    }
    fn settled(&self, _speaker: Option<&str>) -> bool {
        false
    }
    fn stats(&self, _speaker: &str) -> PitchStats {
        PitchStats {
            hz: None,
            frames: 0,
            gender: None,
        }
    }
    fn sentence(&self, _start_ms: f64, _end_ms: f64) -> SentencePitch {
        SentencePitch {
            gender: None,
            hz: None,
            frames: 0,
        }
    }
    fn audio(&self, _start_ms: f64, _end_ms: f64) -> Vec<u8> {
        Vec::new()
    }
    fn restart(&self) {}
}

struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

fn no_meter() -> Box<dyn Meter + Send> {
    Box::new(NoMeter)
}

fn token(text: &str, status: &str, speaker: Option<&str>) -> Value {
    let mut t = json!({"text": text, "is_final": true, "translation_status": status});
    if let Some(s) = speaker {
        t["speaker"] = json!(s);
    }
    t
}

/// One sentence of `speaker`, its translation, and the end of the utterance.
fn said(speaker: Option<&str>, src: &str, dst: &str, end: &str) -> Value {
    json!({"tokens": [token(src, "original", speaker), token(dst, "translation", speaker),
                      {"text": end, "is_final": true}]})
}

/// `frames` frames of silence, `every` apart; `at` runs before the frame of its number is sent.
fn audio(
    frames: Option<u64>,
    every: Duration,
    at: impl Fn(u64) + Send + Sync + 'static,
) -> impl Stream<Item = Result<Chunk, AudioError>> + Send {
    let at = Arc::new(at);
    stream::unfold(0u64, move |i| {
        let at = Arc::clone(&at);
        async move {
            if frames.is_some_and(|n| i >= n) {
                return None;
            }
            at(i);
            let chunk = Ok(Chunk::Audio(vec![0; CHUNK]));
            tokio::time::sleep(every).await;
            Some((chunk, i + 1))
        }
    })
}

struct Servers {
    cfg: Speak,
    conns: Arc<Mutex<Vec<Conn>>>,
    tts: Arc<TtsLog>,
}

async fn servers(script: Script, synth: Synth, live: Arc<Mutex<Live>>) -> Servers {
    let (stt_listener, stt_url) = listen().await;
    let (tts_listener, tts_url) = listen().await;
    let conns: Arc<Mutex<Vec<Conn>>> = Arc::default();
    let tts = Arc::new(TtsLog::default());
    tokio::spawn(stt_server(stt_listener, script, Arc::clone(&conns)));
    tokio::spawn(tts_server(tts_listener, synth, Arc::clone(&tts)));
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
        options: Options::new("vi", "en"),
        voice: "Adrian".into(),
        flush: Flush::default(),
        live,
        replayers: Replayers::default(),
        clock: Arc::new(move || 1000.0 + start.elapsed().as_secs_f64()),
        echo: None,
        on_tokens: None,
    };
    Servers { cfg, conns, tts }
}

fn live(overlap: bool) -> Arc<Mutex<Live>> {
    Arc::new(Mutex::new(Live {
        overlap,
        ..Live::default()
    }))
}

/// `test_speak_overlap_voices`' meeting: speakers 1 and 2 take turns, speaker 1's fifth sentence is long and
/// speaker 2's next comes one frame after it.
async fn meeting(overlap: bool) -> (Vec<Event>, Vec<Read>) {
    let script: Script = Arc::new(|_dst, _conn, frame| {
        let line = match frame {
            Some(2) => ("1", "Một.", "One."),
            Some(6) => ("2", "Hai.", "Two."),
            Some(10) => ("1", "Ba.", "Three."),
            Some(14) => ("2", "Bốn.", "Four."),
            Some(18) => ("1", "Năm rất dài.", "Five is a long sentence."),
            Some(19) => ("2", "Sáu.", "Six."),
            _ => return Vec::new(),
        };
        vec![(Duration::ZERO, said(Some(line.0), line.1, line.2, "<end>"))]
    });
    let synth: Synth =
        Arc::new(|text| Duration::from_millis(if text.contains("long") { 400 } else { 150 }));
    let s = servers(script, synth, live(overlap)).await;
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let out = Arc::clone(&events);
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            s.cfg,
            audio(Some(30), Duration::from_millis(50), |_| {}),
            Box::new(NoPitch),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e| out.lock().unwrap().push(e)),
        ),
    )
    .await
    .expect("speak did not end");
    ended.expect("speak failed");
    let events = events.lock().unwrap().clone();
    let reads = s.tts.reads.lock().unwrap().clone();
    (events, reads)
}

fn track(e: &Event) -> Option<u64> {
    match e {
        Event::TtsStart { track, .. } | Event::TtsEnd { track } | Event::Audio { track, .. } => {
            Some(*track)
        }
        _ => None,
    }
}

#[tokio::test]
async fn overlap_reads_the_next_speaker_on_its_own_connection_while_the_other_is_read() {
    let (events, reads) = meeting(true).await;
    let by = |text: &str| {
        reads
            .iter()
            .find(|r| r.text == text)
            .unwrap_or_else(|| panic!("{text} not read: {reads:?}"))
            .clone()
    };
    let mut texts: Vec<&str> = reads.iter().map(|r| r.text.as_str()).collect();
    texts.sort();
    assert_eq!(
        texts,
        [
            "Five is a long sentence.",
            "Four.",
            "One.",
            "Six.",
            "Three.",
            "Two."
        ]
    );
    let (five, six) = (by("Five is a long sentence."), by("Six."));
    assert_ne!(six.conn, five.conn, "{reads:?}"); // its own connection
    assert!(six.start < five.end, "{reads:?}"); // started before the long one was done
    let one = by("One.").conn;
    assert_eq!(by("Two.").conn, one); // a new speaker: behind
    assert_eq!(by("Four.").conn, one);
    let tagged: Vec<u64> = events
        .iter()
        .filter(|e| matches!(e, Event::Audio { .. }))
        .filter_map(track)
        .filter(|&k| k > 0)
        .collect();
    assert!(
        !tagged.is_empty() && tagged.iter().all(|&k| k == 1),
        "{tagged:?}"
    );
    let six_starts = events
        .iter()
        .filter(|e| matches!(e, Event::TtsStart { track, text } if *track > 0 && text == "Six."))
        .count();
    assert_eq!(six_starts, 1);
    let starts_on_1 = events
        .iter()
        .filter(|e| matches!(e, Event::TtsStart { track: 1, .. }))
        .count();
    let ends_on_1 = events
        .iter()
        .filter(|e| matches!(e, Event::TtsEnd { track: 1 }))
        .count();
    assert_eq!(starts_on_1, ends_on_1);
    let errors: Vec<&Event> = events
        .iter()
        .filter(|e| matches!(e, Event::Error(_)))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[tokio::test]
async fn overlap_off_reads_one_sentence_after_the_other_on_one_connection() {
    let (events, mut reads) = meeting(false).await;
    assert_eq!(reads.len(), 6, "{reads:?}");
    assert!(reads.iter().all(|r| r.conn == reads[0].conn), "{reads:?}");
    reads.sort_by_key(|r| r.start);
    for w in reads.windows(2) {
        assert!(
            w[1].start + Duration::from_millis(10) >= w[0].end,
            "{reads:?}"
        );
    }
    assert!(events.iter().filter_map(track).all(|k| k == 0));
}

#[tokio::test]
async fn overlap_on_a_language_switch_reads_the_old_language_first() {
    let script: Script = Arc::new(|dst, conn, frame| match frame {
        // the old one is slow to finish: the new one must wait for it
        None => vec![(
            Duration::from_millis(300),
            said(None, "Xin chào.", &format!("[{dst}] Hello."), "<fin>"),
        )],
        // the new connection: its first words at once
        Some(1) if conn == 1 => vec![(
            Duration::ZERO,
            said(None, "Cảm ơn.", &format!("[{dst}] Thanks."), "<end>"),
        )],
        _ => Vec::new(),
    });
    let live = live(true);
    let s = servers(script, Arc::new(|_| Duration::ZERO), Arc::clone(&live)).await;
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let out = Arc::clone(&events);
    let switch = Arc::clone(&live);
    let ended = tokio::time::timeout(
        TIMEOUT,
        speak(
            s.cfg,
            audio(Some(60), Duration::from_millis(20), move |i| {
                if i == 10 {
                    switch.lock().unwrap().langs = Some(("vi".into(), "ko".into()));
                }
            }),
            Box::new(NoPitch),
            &mut no_meter,
            Box::new(no_meter),
            Arc::new(move |e| out.lock().unwrap().push(e)),
        ),
    )
    .await
    .expect("speak did not end");
    ended.expect("speak failed");
    let conns = s.conns.lock().unwrap().clone();
    let dsts: Vec<&str> = conns.iter().map(|c| c.dst.as_str()).collect();
    assert_eq!(dsts, ["en", "ko"], "{conns:?}");
    assert!(conns[0].finalized && conns[0].chunks == 10, "{conns:?}");
    assert_eq!(conns[1].chunks, 50, "{conns:?}");
    let mut reads = s.tts.reads.lock().unwrap().clone();
    reads.sort_by_key(|r| r.start);
    let langs: Vec<(&str, &str)> = reads
        .iter()
        .map(|r| (r.language.as_str(), r.text.as_str()))
        .collect();
    assert_eq!(langs, [("en", "[en] Hello."), ("ko", "[ko] Thanks.")]);
    let events = events.lock().unwrap();
    let order: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            Event::Dst(t) => Some(t.clone()),
            Event::Target(a, b) => Some(format!("({a}, {b})")),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["[en] Hello.", "(vi, ko)", "[ko] Thanks."]);
    assert!(!events.iter().any(|e| matches!(e, Event::Error(_))));
}

#[tokio::test]
async fn dropping_speak_while_voices_are_synthesized_closes_everything_at_once() {
    let script: Script = Arc::new(|_dst, _conn, frame| match frame {
        Some(n @ 2..=4) => {
            let speaker = (n % 2).to_string();
            vec![(
                Duration::ZERO,
                said(Some(&speaker), "Câu.", &format!("Sentence {n}."), "<end>"),
            )]
        }
        _ => Vec::new(),
    });
    // never done in time
    let s = servers(script, Arc::new(|_| Duration::from_secs(5)), live(true)).await;
    let replayers = s.cfg.replayers.clone();
    let cfg = s.cfg;
    let task = tokio::spawn(async move {
        let mut stt_meter = no_meter;
        speak(
            cfg,
            audio(None, Duration::from_millis(20), |_| {}),
            Box::new(NoPitch),
            &mut stt_meter,
            Box::new(no_meter),
            Arc::new(|_| {}),
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(400)).await;
    // a busy machine takes longer to get as far as asking for a voice
    let began = Instant::now();
    while s.tts.open.load(Ordering::SeqCst) == 0 || s.tts.asked.load(Ordering::SeqCst) == 0 {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "no voice is being synthesized: {} TTS connections, {} sentences asked for",
            s.tts.open.load(Ordering::SeqCst),
            s.tts.asked.load(Ordering::SeqCst)
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let t0 = Instant::now();
    task.abort();
    let _ = task.await;
    let asked = s.tts.asked.load(Ordering::SeqCst);
    while s.tts.open.load(Ordering::SeqCst) > 0 || !replayers.is_empty() {
        assert!(
            t0.elapsed() < Duration::from_millis(1500),
            "still open: {} TTS connections, line takers left: {}",
            s.tts.open.load(Ordering::SeqCst),
            !replayers.is_empty()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.tts.asked.load(Ordering::SeqCst), asked);
}
