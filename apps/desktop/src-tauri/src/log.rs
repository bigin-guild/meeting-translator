//! The app's JSONL log, one file per direction, written as `mt-cli --log` writes it (`apps/cli/src/sink.rs`), so
//! `tools/m1_latency.py` reads it.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mt_core::events::{Direction, Event, LogRecord};
use serde_json::Value;

use crate::bridge::dir_name;

/// Speech restarting after this long without audio is the latency marker `audio_start` (as mt-cli).
const AUDIO_GAP: Duration = Duration::from_millis(500);

struct DirLog {
    path: PathBuf,
    t0: Instant,
    out: Option<BufWriter<File>>,
    last_audio: Option<Instant>,
}

/// Logs in `dir`, one per run of a direction, as each `mt-cli --log` run writes its own. A run opens with its
/// `config`, or with `started` when it has none.
pub struct AppLog {
    dir: PathBuf,
    logs: [Option<DirLog>; 2],
    /// A run whose log could not be opened: said once, tried again at the next run.
    failed: [bool; 2],
    /// The current run has had its `started`: the next `config` or `started` begins another.
    running: [bool; 2],
    opened: Vec<PathBuf>,
}

fn slot(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

/// Python's truth value of a JSON payload (`main.Sink`).
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

impl AppLog {
    pub fn new(dir: &Path) -> AppLog {
        AppLog {
            dir: dir.to_path_buf(),
            logs: Default::default(),
            failed: [false; 2],
            running: [false; 2],
            opened: Vec::new(),
        }
    }

    pub fn write(&mut self, dir: Direction, event: &Event) {
        self.write_at(dir, event, Instant::now());
    }

    /// [`AppLog::write`] with the time of the event given.
    pub fn write_at(&mut self, dir: Direction, event: &Event, now: Instant) {
        let i = slot(dir);
        let new_run = match event {
            Event::Config(_) => true,
            Event::Started(_) => std::mem::replace(&mut self.running[i], true),
            _ => false,
        };
        if new_run {
            self.logs[i] = None;
            self.failed[i] = false;
            self.running[i] = matches!(event, Event::Started(_));
        }
        let line = match event {
            Event::TtsStart { .. } | Event::TtsEnd { .. } => return,
            Event::Audio { .. } => {
                let Some(log) = self.open(dir, now) else {
                    return;
                };
                let gap = log
                    .last_audio
                    .is_none_or(|t| now.duration_since(t) > AUDIO_GAP);
                log.last_audio = Some(now);
                if !gap {
                    return;
                }
                Event::AudioStart
            }
            // a replayed log's own marker, kept where it was
            Event::AudioStart => Event::AudioStart,
            Event::DstPartial(_) => return,
            event => {
                let Some(payload) = payload(event) else {
                    return;
                };
                if !truthy(&payload) && *event != Event::Endpoint {
                    return;
                }
                event.clone()
            }
        };
        let Some(log) = self.open(dir, now) else {
            return;
        };
        let kind = line.kind();
        let text = match LogRecord::at(now.duration_since(log.t0).as_secs_f64(), line).to_line() {
            Ok(text) => text,
            Err(e) => {
                eprintln!("[log] {kind} not logged: {e}");
                return;
            }
        };
        let Some(out) = log.out.as_mut() else {
            return;
        };
        if let Err(e) = writeln!(out, "{text}").and_then(|()| out.flush()) {
            eprintln!(
                "[log] cannot write {}, it stops here: {e}",
                log.path.display()
            );
            log.out = None;
        }
    }

    /// The files opened so far, in the order they were opened.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.opened.clone()
    }

    fn open(&mut self, dir: Direction, now: Instant) -> Option<&mut DirLog> {
        let i = slot(dir);
        if self.logs[i].is_none() && !self.failed[i] {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let name = |n: u32| match n {
                1 => format!("{}-{stamp}.jsonl", dir_name(dir)),
                n => format!("{}-{stamp}-{n}.jsonl", dir_name(dir)),
            };
            // never over an earlier log: a second run in the same second takes the next free name
            let mut n = 1;
            let created = loop {
                let path = self.dir.join(name(n));
                match File::create_new(&path) {
                    Ok(file) => break Ok((path, file)),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                    Err(e) => break Err((path, e)),
                }
            };
            match created {
                Ok((path, file)) => {
                    eprintln!("[log] {}", path.display());
                    self.opened.push(path.clone());
                    self.logs[i] = Some(DirLog {
                        path,
                        t0: now,
                        out: Some(BufWriter::new(file)),
                        last_audio: None,
                    });
                }
                Err((path, e)) => {
                    eprintln!("[log] {}: {e}", path.display());
                    self.failed[i] = true;
                }
            }
        }
        self.logs[i].as_mut()
    }
}

/// The payload as the log would write it; `None` when the event has no log form.
fn payload(event: &Event) -> Option<Value> {
    let line = LogRecord::at(0.0, event.clone()).to_line().ok()?;
    serde_json::from_str::<Value>(&line)
        .ok()
        .map(|mut v| v["text"].take())
}
