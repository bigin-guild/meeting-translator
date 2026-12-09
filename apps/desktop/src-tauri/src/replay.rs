//! The replay engine: plays JSONL logs on the times written in them, faster by a factor, without audio devices or
//! the network.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mt_core::events::{Direction, LogRecord};
use mt_engine::session::OnEvent;

/// The demo meeting replayed when no log is given (invented, no real people).
pub const DEMO_LISTEN: &str = include_str!("../../replay/demo-listen.jsonl");
pub const DEMO_SPEAK: &str = include_str!("../../replay/demo-speak.jsonl");

/// The records of a log's text; `name` names it in the error. Blank lines are skipped.
pub fn parse_log(name: &str, text: &str) -> Result<Vec<LogRecord>, String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(n, line)| {
            LogRecord::parse(line.strip_suffix('\r').unwrap_or(line))
                .map_err(|e| format!("{name}, dòng {}: {e}", n + 1))
        })
        .collect()
}

/// The records of a log file.
pub fn load(path: &Path) -> Result<Vec<LogRecord>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("không đọc được {}: {e}", path.display()))?;
    parse_log(&path.display().to_string(), &text)
}

/// Set by [`Player::stop`]; the player's thread waits on it between events.
type Stop = Arc<(Mutex<bool>, Condvar)>;

/// A replay running on its own thread.
pub struct Player {
    stop: Stop,
    playing: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Plays `tracks` into `sink`, each record `t / speed` seconds after the start (records of the same time in the
/// order of `tracks`); `on_end` runs when the last one was played, never after [`Player::stop`].
pub fn play(
    tracks: Vec<(Direction, Vec<LogRecord>)>,
    speed: f64,
    sink: OnEvent,
    on_end: Box<dyn FnOnce() + Send>,
) -> Player {
    let mut events: Vec<(f64, Direction, LogRecord)> = tracks
        .into_iter()
        .flat_map(|(dir, records)| records.into_iter().map(move |r| (r.t, dir, r)))
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    let stop: Stop = Arc::default();
    let playing = Arc::new(AtomicBool::new(true));
    let (wait, done, done_flag) = (stop.clone(), playing.clone(), playing.clone());
    let thread = std::thread::Builder::new()
        .name("replay".into())
        .spawn(move || {
            // cleared however the thread ends, a sink that panics included
            let _done = Done(done);
            let start = Instant::now();
            let (lock, wake) = &*wait;
            for (t, dir, record) in events {
                // a time no clock reaches (a huge `t`, a tiny speed) waits for the stop
                let due = Duration::try_from_secs_f64((t / speed).max(0.0))
                    .ok()
                    .and_then(|d| start.checked_add(d));
                let mut stopped = lock.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if *stopped {
                        return;
                    }
                    let now = Instant::now();
                    match due {
                        Some(due) if now >= due => break,
                        Some(due) => {
                            stopped = wake
                                .wait_timeout(stopped, due - now)
                                .unwrap_or_else(PoisonError::into_inner)
                                .0;
                        }
                        None => {
                            stopped = wake.wait(stopped).unwrap_or_else(PoisonError::into_inner);
                        }
                    }
                }
                drop(stopped);
                sink(dir, record.event);
            }
            done_flag.store(false, Ordering::SeqCst);
            on_end();
        })
        .expect("a thread for the replay");
    Player {
        stop,
        playing,
        thread: Some(thread),
    }
}

/// Marks the player stopped when its thread ends.
struct Done(Arc<AtomicBool>);

impl Drop for Done {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Player {
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }

    /// Stops it and waits for its thread: nothing reaches the sink after this returns.
    pub fn stop(&mut self) {
        let (lock, wake) = &*self.stop;
        *lock.lock().unwrap_or_else(PoisonError::into_inner) = true;
        wake.notify_all();
        self.playing.store(false, Ordering::SeqCst);
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}
