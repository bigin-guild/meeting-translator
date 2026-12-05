//! Per-process capture (`mt/proc_capture.py`): which processes make up an app, and the reader that drains a
//! process-loopback stream often enough not to lose audio.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{Capture, PlatformError, Result};

/// The first Windows build with process loopback.
pub const MIN_BUILD: u32 = 20348;

/// Exe names of the known meeting apps and the name the user sees, in `proc_capture.MEETING_APPS`'s order.
pub const MEETING_APPS: [(&str, &str); 13] = [
    ("ms-teams.exe", "Microsoft Teams"),
    ("teams.exe", "Microsoft Teams (cũ)"),
    ("zoom.exe", "Zoom"),
    ("chrome.exe", "Google Chrome (Meet…)"),
    ("msedge.exe", "Microsoft Edge (Meet…)"),
    ("firefox.exe", "Firefox"),
    ("slack.exe", "Slack"),
    ("webexmta.exe", "Webex"),
    ("ciscocollabhost.exe", "Webex"),
    ("skype.exe", "Skype"),
    ("discord.exe", "Discord"),
    ("lark.exe", "Lark"),
    ("zalo.exe", "Zalo"),
];

/// A running process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub exe: String,
}

/// Whether a Windows build has process loopback.
pub fn supported_build(build: u32) -> bool {
    build >= MIN_BUILD
}

/// Exe names of the known meeting apps among these processes, sorted.
pub fn running_apps(procs: &[Process]) -> Vec<String> {
    let names: BTreeSet<String> = procs.iter().map(|p| p.exe.to_lowercase()).collect();
    let mut apps: Vec<String> = MEETING_APPS
        .iter()
        .map(|(exe, _)| exe.to_string())
        .filter(|exe| names.contains(exe))
        .collect();
    apps.sort();
    apps
}

/// The top process of an app's tree (Chrome and Teams spawn many children).
pub fn root_pid(procs: &[Process], exe: &str) -> Option<u32> {
    // a pid listed twice keeps its last entry, as Python's dict
    let pids: BTreeMap<u32, (u32, String)> = procs
        .iter()
        .map(|p| (p.pid, (p.parent, p.exe.to_lowercase())))
        .collect();
    let exe = exe.to_lowercase();
    pids.iter()
        .filter(|(_, (parent, name))| {
            *name == exe && pids.get(parent).map_or("", |(_, up)| up.as_str()) != exe
        })
        .map(|(pid, _)| *pid)
        .min()
}

/// How long the caller waits for the whole open: Python's activation timeout, which `wasapi` cannot bound alone.
pub const OPEN_LIMIT: Duration = Duration::from_secs(5);
// Windows keeps only a few tens of ms in the process-loopback buffer (it ignores the 200 ms asked) and drops the
// rest: draining every 50 ms lost ~40% of the audio. Small reads are batched into pieces of CHUNK_MS.
const POLL: Duration = Duration::from_millis(5);
const CHUNK_MS: usize = 100;
const SILENT_AFTER: Duration = Duration::from_millis(250);
const STOP_LIMIT: Duration = Duration::from_secs(1);

/// A process-loopback stream: everything captured since the last call.
pub trait Drain {
    fn read(&mut self) -> std::result::Result<Vec<u8>, String>;

    /// Lets `poll` go by between two reads: the reader's only clock.
    fn wait(&mut self, poll: Duration) {
        thread::sleep(poll);
    }
}

type Piece = std::result::Result<Vec<u8>, String>;

/// PCM16 pieces from a reader thread that owns the stream; silence while nothing arrives.
pub struct Pumped {
    pieces: Receiver<Piece>,
    silence: Vec<u8>,
    stop: Arc<AtomicBool>,
    ended: Receiver<()>,
    worker: Option<JoinHandle<()>>,
}

/// Opens the stream with `open` on a reader thread of its own, which drains it until the capture is dropped.
pub fn spawn<D, F>(open: F, rate: u32, open_limit: Duration) -> Result<Pumped>
where
    D: Drain + 'static,
    F: FnOnce() -> std::result::Result<D, String> + Send + 'static,
{
    let (ready, opened) = mpsc::sync_channel(1);
    let (tx, pieces) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let halt = stop.clone();
    let batch = rate as usize * 2 * CHUNK_MS / 1000;
    let (end, ended) = mpsc::channel::<()>();
    let worker = thread::spawn(move || {
        // dropped last, after the source: the caller sees the thread end once the stream is closed
        let _end = end;
        let mut source = match open() {
            Ok(source) => source,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        // the caller gave up waiting: the late stream is closed here, on its own thread
        if ready.send(Ok(())).is_err() || halt.load(Ordering::SeqCst) {
            return;
        }
        let mut pending = Vec::new();
        while !halt.load(Ordering::SeqCst) {
            source.wait(POLL);
            match source.read() {
                Ok(data) => pending.extend_from_slice(&data),
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            }
            if pending.len() >= batch && tx.send(Ok(std::mem::take(&mut pending))).is_err() {
                return;
            }
        }
    });
    let refused =
        |e: String| PlatformError::Failed(format!("Không mở được thu âm theo ứng dụng: {e}"));
    match opened.recv_timeout(open_limit) {
        Ok(Ok(())) => Ok(Pumped {
            pieces,
            silence: vec![0; rate as usize * 2 * 250 / 1000],
            stop,
            ended,
            worker: Some(worker),
        }),
        Ok(Err(e)) => {
            let _ = worker.join();
            Err(refused(e))
        }
        Err(RecvTimeoutError::Timeout) => {
            stop.store(true, Ordering::SeqCst);
            Err(refused("process loopback activation timed out".into()))
        }
        Err(RecvTimeoutError::Disconnected) => {
            let _ = worker.join();
            Err(refused("audio thread panicked".into()))
        }
    }
}

impl Capture for Pumped {
    fn read(&mut self) -> Result<Vec<u8>> {
        let failed = |e: &str| PlatformError::Failed(format!("Thu âm theo ứng dụng bị lỗi: {e}"));
        let deadline = Instant::now() + SILENT_AFTER;
        loop {
            // an empty piece (a batch of 0 bytes below 5 Hz) is not audio, as Python's `if item`
            match self
                .pieces
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Ok(pcm)) if pcm.is_empty() => continue,
                Ok(Ok(pcm)) => return Ok(pcm),
                Ok(Err(e)) => return Err(failed(&e)),
                Err(RecvTimeoutError::Timeout) => return Ok(self.silence.clone()),
                Err(RecvTimeoutError::Disconnected) => return Err(failed("the capture stopped")),
            }
        }
    }
}

impl Drop for Pumped {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // a reader stuck in the audio service is left behind after 1 s, as Python's `t.join(1.0)`
        if let Err(RecvTimeoutError::Disconnected) = self.ended.recv_timeout(STOP_LIMIT)
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}
