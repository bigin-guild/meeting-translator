//! The process-loopback reader against fake sources, as `test_process_capture_keeps_up` replaces `ProcessCapture`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mt_platform::process::{Drain, OPEN_LIMIT, spawn};
use mt_platform::{Capture, PlatformError};

const RATE: u32 = 16000;

const LENGTH: Duration = Duration::from_millis(1500);

/// What the reader did with a `TinyBuffer`.
#[derive(Default)]
struct Tally {
    kept: usize,
    /// Per read: the wait the reader asked for and the time it spent itself since its wait before.
    gaps: Vec<Duration>,
    spent: Duration,
    ended: bool,
}

/// A source that keeps only its newest 20 ms, as Windows' process-loopback buffer does, on a clock of its own: each
/// wait of the reader is that much of a `LENGTH` stream going by, however long the machine would make a sleep.
#[derive(Default)]
struct TinyBuffer {
    now: Duration,
    last: Duration,
    back: Option<Instant>,
    flushed: bool,
    tally: Arc<Mutex<Tally>>,
}

impl Drain for TinyBuffer {
    fn wait(&mut self, poll: Duration) {
        let spent = self.back.map_or(Duration::ZERO, |back| back.elapsed());
        if self.now < LENGTH {
            self.now += poll;
            let mut tally = self.tally.lock().unwrap();
            tally.gaps.push(poll + spent);
            tally.spent += spent;
        } else {
            // what the reader took from the stream has been handed on
            self.tally.lock().unwrap().ended = self.flushed;
            thread::sleep(Duration::from_millis(1));
        }
        self.back = Some(Instant::now());
    }

    fn read(&mut self) -> Result<Vec<u8>, String> {
        let gap = self.now - self.last;
        self.last = self.now;
        if gap.is_zero() {
            if self.now < LENGTH || self.flushed {
                return Ok(Vec::new());
            }
            // after the end, one piece of other samples pushes out what the reader still holds
            self.flushed = true;
            return Ok([2u8, 0].repeat(RATE as usize / 10));
        }
        let n = gap.min(Duration::from_millis(20)).as_micros() as usize * RATE as usize / 1_000_000;
        self.tally.lock().unwrap().kept += n;
        Ok([1u8, 0].repeat(n))
    }
}

struct Script {
    reads: Vec<Result<Vec<u8>, String>>,
    closed: Arc<AtomicBool>,
}

impl Drain for Script {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        if self.reads.is_empty() {
            Ok(Vec::new())
        } else {
            self.reads.remove(0)
        }
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

/// A source whose read never comes back in time, as a hung audio service.
struct Stuck;

impl Drain for Stuck {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        thread::sleep(Duration::from_secs(3));
        Ok(Vec::new())
    }
}

fn script(reads: Vec<Result<Vec<u8>, String>>) -> (Script, Arc<AtomicBool>) {
    let closed = Arc::new(AtomicBool::new(false));
    (
        Script {
            reads,
            closed: closed.clone(),
        },
        closed,
    )
}

fn failed(message: &str) -> PlatformError {
    PlatformError::Failed(message.to_string())
}

#[test]
fn keeps_up_with_a_source_that_keeps_20_ms() {
    let tally = Arc::new(Mutex::new(Tally::default()));
    let source = TinyBuffer {
        tally: tally.clone(),
        ..TinyBuffer::default()
    };
    let mut cap = spawn(move || Ok(source), RATE, OPEN_LIMIT).unwrap();
    // count real samples only: inserted silence must not hide the loss
    let (mut n, mut over, start) = (0usize, false, Instant::now());
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the stream never ended: the reader does not wait on its source"
        );
        let piece = cap.read().unwrap();
        let real = piece.as_chunks::<2>().0.iter().filter(|s| **s == [1, 0]);
        let real = real.count();
        n += real;
        // a piece without them after the end: nothing is on its way
        if over && real == 0 {
            break;
        }
        over = over || tally.lock().unwrap().ended;
    }
    drop(cap);
    let tally = tally.lock().unwrap();
    // it reads often enough (a 50 ms poll lost ~40%), and it passes on everything the source gave it
    let mut gaps = tally.gaps.clone();
    gaps.sort();
    let median = gaps[gaps.len() / 2];
    assert!(
        median <= Duration::from_millis(10),
        "the reader polls every {median:?}"
    );
    assert_eq!(n, tally.kept, "delivered of the samples the source kept");
    // as Python: more than 90% of the reader's time, its waits and what it spent between them
    let time = LENGTH + tally.spent;
    assert!(
        n as f64 > f64::from(RATE) * time.as_secs_f64() * 0.9,
        "only {n} samples in {time:?}"
    );
}

#[test]
fn pauses_between_reads() {
    /// A source on the machine's clock, as the real stream: it notes when it is read.
    struct Noted(Arc<Mutex<Vec<Instant>>>);

    impl Drain for Noted {
        fn read(&mut self) -> Result<Vec<u8>, String> {
            self.0.lock().unwrap().push(Instant::now());
            Ok(Vec::new())
        }
    }

    let reads = Arc::new(Mutex::new(Vec::new()));
    let noted = Noted(reads.clone());
    let cap = spawn(move || Ok(noted), RATE, OPEN_LIMIT).unwrap();
    let start = Instant::now();
    while reads.lock().unwrap().len() <= 20 && start.elapsed() < Duration::from_secs(20) {
        thread::sleep(Duration::from_millis(5));
    }
    drop(cap);
    let reads = reads.lock().unwrap();
    assert!(reads.len() > 20, "{} reads in 20 s", reads.len());
    // a sleep is never shorter than asked, however busy the machine: 20 pauses of 5 ms
    let took = reads[20] - reads[0];
    assert!(
        took >= Duration::from_millis(100),
        "20 reads within {took:?}: the reader spins"
    );
}

#[test]
fn silence_and_pieces() {
    let (quiet, _) = script(Vec::new());
    let mut cap = spawn(move || Ok(quiet), RATE, OPEN_LIMIT).unwrap();
    let start = Instant::now();
    let piece = cap.read().unwrap();
    assert_eq!(piece, vec![0u8; RATE as usize * 2 / 4], "250 ms of silence");
    assert!(start.elapsed() >= Duration::from_millis(240));
    drop(cap);

    // below 5 Hz a batch is 0 bytes: the empty pieces are not audio, silence still comes after 250 ms
    let (quiet, _) = script(Vec::new());
    let mut cap = spawn(move || Ok(quiet), 4, OPEN_LIMIT).unwrap();
    let start = Instant::now();
    assert_eq!(cap.read().unwrap(), vec![0u8; 2]);
    assert!(start.elapsed() >= Duration::from_millis(240));
    drop(cap);

    // 10 ms per poll: batched into pieces of at least 100 ms
    let ten_ms = vec![7u8; RATE as usize * 2 / 100];
    let (talk, _) = script(vec![Ok(ten_ms); 100]);
    let mut cap = spawn(move || Ok(talk), RATE, OPEN_LIMIT).unwrap();
    for _ in 0..5 {
        let piece = cap.read().unwrap();
        assert!(
            piece.len() >= RATE as usize * 2 / 10,
            "{} bytes",
            piece.len()
        );
        assert!(piece.iter().all(|&b| b == 7));
    }
}

#[test]
fn failures_and_drop() {
    let refused = spawn(|| Err::<Script, _>("boom".to_string()), RATE, OPEN_LIMIT);
    assert_eq!(
        refused.err(),
        Some(failed("Không mở được thu âm theo ứng dụng: boom"))
    );

    let start = Instant::now();
    let (late, late_closed) = script(Vec::new());
    let slow = spawn(
        move || {
            thread::sleep(Duration::from_millis(300));
            Ok(late)
        },
        RATE,
        Duration::from_millis(50),
    );
    assert_eq!(
        slow.err(),
        Some(failed(
            "Không mở được thu âm theo ứng dụng: process loopback activation timed out"
        ))
    );
    assert!(start.elapsed() < Duration::from_millis(250));
    // the late open still releases its source on the reader's thread
    let wait = Instant::now();
    while !late_closed.load(Ordering::SeqCst) && wait.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        late_closed.load(Ordering::SeqCst),
        "a late open was never closed"
    );

    let (broken, broken_closed) = script(vec![Err(
        "GetNextPacketSize failed: HRESULT 0x88890004".to_string()
    )]);
    let mut cap = spawn(move || Ok(broken), RATE, OPEN_LIMIT).unwrap();
    assert_eq!(
        cap.read().err(),
        Some(failed(
            "Thu âm theo ứng dụng bị lỗi: GetNextPacketSize failed: HRESULT 0x88890004"
        ))
    );
    // once the reader has ended (it drops its source last), a read is an error, not silence
    let wait = Instant::now();
    while !broken_closed.load(Ordering::SeqCst) && wait.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(cap.read().is_err(), "a stopped reader keeps failing");
    drop(cap);

    // a reader stuck in the audio service: stopping waits at most 1 s for it, as Python's `t.join(1.0)`
    let stuck = Stuck;
    let cap = spawn(move || Ok(stuck), RATE, OPEN_LIMIT).unwrap();
    thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    drop(cap);
    let took = start.elapsed();
    assert!(
        took >= Duration::from_millis(900) && took < Duration::from_millis(1500),
        "stopping took {took:?}"
    );

    let (open, closed) = script(Vec::new());
    let opened_on = Arc::new(std::sync::Mutex::new(None));
    let seen = opened_on.clone();
    let cap = spawn(
        move || {
            *seen.lock().unwrap() = Some(thread::current().id());
            Ok(open)
        },
        RATE,
        OPEN_LIMIT,
    )
    .unwrap();
    assert_ne!(
        *opened_on.lock().unwrap(),
        Some(thread::current().id()),
        "the source is opened on the reader's thread"
    );
    assert!(!closed.load(Ordering::SeqCst));
    drop(cap);
    assert!(
        closed.load(Ordering::SeqCst),
        "drop joins the reader, which closes the source"
    );
}
