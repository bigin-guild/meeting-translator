use std::io::{self, Cursor, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::{StreamExt, stream};
use mt_core::events::{Direction, Event};
use mt_engine::session::{Audio, Clock, OnError, RawLog, Recorder, VoiceRecorder, recorded};
use mt_engine::soniox::client::Chunk;

// A disk that fills up after `writes_left` writes.
struct Breaks {
    inner: Cursor<Vec<u8>>,
    writes_left: usize,
    dropped: Arc<AtomicBool>,
}

impl Write for Breaks {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.writes_left == 0 {
            return Err(io::Error::other("disk full"));
        }
        self.writes_left -= 1;
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Breaks {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

impl Drop for Breaks {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

#[test]
fn write_failure_stops_the_recording() {
    let dropped = Arc::new(AtomicBool::new(false));
    let (notes, on_error) = notes();
    let out = Breaks {
        inner: Cursor::new(Vec::new()),
        writes_left: 2, // the header, then the first chunk
        dropped: Arc::clone(&dropped),
    };
    let mut rec = Recorder::with_writer(out, Some(on_error));
    rec.write(&[1, 0, 2, 0]);
    assert!(notes.lock().unwrap().is_empty());
    assert!(!dropped.load(Ordering::SeqCst));
    rec.write(&[3, 0]);
    assert!(dropped.load(Ordering::SeqCst), "the file is closed");
    assert_eq!(
        *notes.lock().unwrap(),
        vec!["Ngừng lưu file âm thanh: disk full".to_string()]
    );
    rec.write(&[4, 0]);
    rec.close();
    assert_eq!(notes.lock().unwrap().len(), 1, "reported once");
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mt-session-record-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn notes() -> (Arc<Mutex<Vec<String>>>, OnError) {
    let notes = Arc::new(Mutex::new(Vec::new()));
    let n = Arc::clone(&notes);
    (notes, Box::new(move |m| n.lock().unwrap().push(m)))
}

fn clock(start: f64) -> (Arc<Mutex<f64>>, Clock) {
    let now = Arc::new(Mutex::new(start));
    let n = Arc::clone(&now);
    (now, Arc::new(move || *n.lock().unwrap()))
}

// Python's wave header for a 16 kHz mono 16-bit file holding `data` bytes
fn header(data: u32) -> Vec<u8> {
    let mut h = Vec::new();
    h.extend(b"RIFF");
    h.extend((36 + data).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(16000u32.to_le_bytes());
    h.extend(32000u32.to_le_bytes());
    h.extend(2u16.to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

fn samples(wav: &[u8]) -> Vec<i16> {
    assert_eq!(&wav[8..36], &header(0)[8..36], "mono, 16-bit, 16 kHz");
    wav[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect()
}

fn source(items: Vec<Chunk>) -> Audio {
    Box::pin(stream::iter(items.into_iter().map(Ok)))
}

#[tokio::test]
async fn recorded_wav_holds_what_soniox_hears() {
    let dir = temp("recorded");
    let path = dir.join("rec.wav");
    let pcm: Vec<Vec<u8>> = (1..4u8).map(|i| vec![i; 640]).collect();
    let items = vec![
        Chunk::Audio(pcm[0].clone()),
        Chunk::Finalize,
        Chunk::Audio(pcm[1].clone()),
        Chunk::Audio(Vec::new()),
        Chunk::Audio(pcm[2].clone()),
    ];
    let out: Vec<Chunk> = recorded(source(items.clone()), &path, None)
        .map(Result::unwrap)
        .collect()
        .await;
    assert_eq!(out, items, "the stream passes untouched");
    let wav = std::fs::read(&path).unwrap();
    assert_eq!(&wav[..44], &header(1920)[..]);
    assert_eq!(&wav[44..], &pcm.concat()[..]);

    // an unwritable path only warns; translation audio still flows
    let (warns, on_error) = notes();
    let bad = dir.join("no").join("such").join("x.wav");
    let out: Vec<_> = recorded(source(items), &bad, Some(on_error))
        .collect()
        .await;
    assert_eq!(out.len(), 5);
    let warns = warns.lock().unwrap();
    assert_eq!(warns.len(), 1);
    assert!(
        warns[0].starts_with("Không lưu được file âm thanh: "),
        "{warns:?}"
    );
    assert!(!bad.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn voice_recording_runs_on_the_run_clock() {
    let dir = temp("voice");
    let path = dir.join("listen-voice.wav");
    let (now, clock) = clock(100.0);
    let rec = VoiceRecorder::new(&path, 24000, None, clock).unwrap();
    let tone = vec![1000i16; 24000 / 2]; // 0.5 s at the TTS rate
    rec.write(&tone); // spoken at once
    *now.lock().unwrap() += 0.3;
    rec.write(&tone); // back to back (the device buffer runs ahead of the clock): no silence between
    *now.lock().unwrap() += 2.7; // a pause: the next sentence starts 3 s into the run
    rec.write(&tone);
    *now.lock().unwrap() += 1.0;
    rec.close(); // stopped 4 s into the run
    let wav = std::fs::read(&path).unwrap();
    rec.write(&tone); // the player's thread after close: ignored
    *now.lock().unwrap() += 1.0;
    rec.close();
    assert_eq!(std::fs::read(&path).unwrap(), wav);

    let x = samples(&wav);
    assert_eq!(&wav[..44], &header(u32::try_from(x.len() * 2).unwrap())[..]);
    let sec = |a: f64, b: f64| &x[(a * 16000.0) as usize..(b * 16000.0) as usize];
    let min = |s: &[i16]| s.iter().map(|v| v.unsigned_abs()).min().unwrap();
    let max = |s: &[i16]| s.iter().map(|v| v.unsigned_abs()).max().unwrap();
    assert!(x.len().abs_diff(4 * 16000) <= 160, "{}", x.len());
    assert!(
        min(sec(0.05, 0.95)) > 500,
        "the first two sentences, one after the other"
    );
    assert_eq!(max(sec(1.05, 2.95)), 0, "the pause");
    assert!(
        min(sec(3.05, 3.45)) > 500,
        "the third sentence where it was said"
    );
    assert_eq!(max(sec(3.55, 4.0)), 0, "quiet until the end of the run");
    std::fs::remove_dir_all(&dir).unwrap();
}

struct BrokenFile(Arc<AtomicBool>);

impl Write for BrokenFile {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("disk full"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for BrokenFile {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn raw_log_write_failure_closes_handle() {
    for (direction, name) in [(Direction::Listen, "Nghe"), (Direction::Speak, "Nói")] {
        let closed = Arc::new(AtomicBool::new(false));
        let (notes, on_error) = notes();
        let (_, clock) = clock(5.0);
        let mut log = RawLog::new(
            Box::new(BrokenFile(Arc::clone(&closed))),
            direction,
            clock,
            on_error,
        );
        log.write(&Event::Src("hello".into()));
        assert!(closed.load(Ordering::SeqCst) && !log.is_open());
        assert_eq!(
            *notes.lock().unwrap(),
            vec![format!(
                "Không ghi được log thô cho {name}; đã dừng ghi log."
            )]
        );
        log.write(&Event::Src("again".into()));
        assert_eq!(notes.lock().unwrap().len(), 1);
    }

    // a working log: Python's lines, time since the log was made
    let file = Shared::default();
    let (now, clock) = clock(10.0);
    let (notes, on_error) = notes();
    let mut log = RawLog::new(Box::new(file.clone()), Direction::Listen, clock, on_error);
    *now.lock().unwrap() = 11.25;
    log.write(&Event::SameEcho("Vâng.".into()));
    log.write(&Event::Audio {
        track: 0,
        pcm: vec![1, 2],
    });
    *now.lock().unwrap() = 12.0;
    log.write(&Event::Endpoint);
    assert!(log.is_open() && notes.lock().unwrap().is_empty());
    assert_eq!(
        String::from_utf8(file.0.lock().unwrap().clone()).unwrap(),
        "{\"t\": 1.25, \"kind\": \"same_echo\", \"text\": \"Vâng.\"}\n\
         {\"t\": 2.0, \"kind\": \"endpoint\", \"text\": \"\"}\n"
    );
}
