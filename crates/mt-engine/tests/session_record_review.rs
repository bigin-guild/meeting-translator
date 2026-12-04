use std::io::{self, Cursor, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::pin::pin;
use std::sync::{Arc, Mutex};

use futures_util::{StreamExt, stream};
use mt_engine::session::{Audio, Clock, OnError, Recorder, VoiceRecorder, recorded};
use mt_engine::soniox::client::{AudioError, Chunk};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mt-session-record-review-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn notes() -> (Arc<Mutex<Vec<String>>>, OnError) {
    let notes = Arc::new(Mutex::new(Vec::new()));
    let n = Arc::clone(&notes);
    (notes, Box::new(move |m| n.lock().unwrap().push(m)))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

#[derive(Clone)]
struct Shared(Arc<Mutex<Cursor<Vec<u8>>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Shared {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0.lock().unwrap().seek(pos)
    }
}

// A disk that refuses one write (the `fail_at`-th) and takes the others.
struct OneBadWrite {
    out: Shared,
    writes: usize,
    fail_at: usize,
}

impl Write for OneBadWrite {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        if self.writes == self.fail_at {
            return Err(io::Error::other("disk full"));
        }
        self.out.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for OneBadWrite {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.out.seek(pos)
    }
}

#[test]
fn a_stopped_recording_keeps_a_header_that_matches_its_audio() {
    let out = Shared(Arc::new(Mutex::new(Cursor::new(Vec::new()))));
    let (notes, on_error) = notes();
    let disk = OneBadWrite {
        out: out.clone(),
        writes: 0,
        fail_at: 4, // the header, two chunks, then the third chunk fails
    };
    let mut rec = Recorder::with_writer(disk, Some(on_error));
    rec.write(&[1, 0]);
    rec.write(&[2, 0, 3, 0]);
    rec.write(&[4, 0]);
    assert_eq!(notes.lock().unwrap().len(), 1);
    let b = out.0.lock().unwrap().get_ref().clone();
    assert_eq!(u32_at(&b, 4), 36 + 6, "the sizes of what is on disk");
    assert_eq!(u32_at(&b, 40), 6);
    assert_eq!(&b[44..], &[1, 0, 2, 0, 3, 0]);
}

#[test]
fn a_writer_not_at_its_start_keeps_what_comes_before() {
    let mut cursor = Cursor::new(vec![7u8; 100]);
    cursor.seek(SeekFrom::End(0)).unwrap();
    let out = Shared(Arc::new(Mutex::new(cursor)));
    let mut rec = Recorder::with_writer(out.clone(), None);
    rec.write(&[1, 0]);
    rec.write(&[2, 0, 3, 0]);
    rec.close();
    let b = out.0.lock().unwrap().get_ref().clone();
    assert_eq!(&b[..100], &[7u8; 100][..], "the bytes before the header");
    assert_eq!(&b[100..104], b"RIFF");
    assert_eq!(u32_at(&b, 104), 36 + 6);
    assert_eq!(u32_at(&b, 140), 6);
    assert_eq!(&b[144..], &[1, 0, 2, 0, 3, 0]);
}

#[tokio::test]
async fn recorded_opens_the_file_only_when_polled() {
    let dir = temp("lazy");
    let path = dir.join("rec.wav");
    let src: Audio = Box::pin(stream::iter([Ok(Chunk::Audio(vec![1, 0]))]));
    let s = recorded(src, &path, None);
    assert!(!path.exists(), "nothing on disk before the stream runs");
    drop(s);
    assert!(!path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn recorded_finishes_the_file_when_the_source_fails() {
    let dir = temp("error");
    let path = dir.join("rec.wav");
    let items: Vec<Result<Chunk, AudioError>> = vec![
        Ok(Chunk::Audio(vec![1, 0])),
        Ok(Chunk::Audio(vec![2, 0, 3, 0])),
        Err("capture lost".into()),
    ];
    let src: Audio = Box::pin(stream::iter(items).chain(stream::pending()));
    let mut s = pin!(recorded(src, &path, None));
    assert!(s.next().await.unwrap().is_ok());
    assert!(s.next().await.unwrap().is_ok());
    assert!(s.next().await.unwrap().is_err());
    // the stream is still alive: the file must already be whole, as Python's finally leaves it
    let b = std::fs::read(&path).unwrap();
    assert_eq!(u32_at(&b, 4), 36 + 6);
    assert_eq!(u32_at(&b, 40), 6);
    assert!(s.next().await.is_none(), "an error ends the stream");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_unwritable_voice_recording_is_reported_once() {
    let dir = temp("voice");
    let (notes, on_error) = notes();
    let clock: Clock = Arc::new(|| 0.0);
    let rec =
        VoiceRecorder::new(&dir.join("no").join("x.wav"), 24000, Some(on_error), clock).unwrap();
    rec.write(&[1000; 2400]);
    rec.close();
    rec.close();
    let notes = notes.lock().unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("Không lưu được file âm thanh: "));
    std::fs::remove_dir_all(&dir).unwrap();
}
