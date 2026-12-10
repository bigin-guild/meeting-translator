//! The notes window's side in the app (`mt/noteswin.py`, and `app.py`'s `_load_notes`, `_save_notes`,
//! `summarize_selected`): the user's notes in `notes.txt` as the Python app keeps them, written a moment after the
//! last key, when the window closes and when the app ends; and the session's lines summarized by the AI.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use mt_core::events::Direction;
use mt_core::settings::Settings;
use mt_core::transcript::{Entry, TITLE};
use mt_engine::{llm, summary};
use mt_platform::{local_time, now_epoch};
use serde::Serialize;

use crate::lines::Ai;
use crate::options::Mode;

/// The Tauri event carrying each [`Saved`].
pub const NOTES_EVENT: &str = "mt-notes";
/// Written this long after the last key (`noteswin.SAVE_MS`).
pub const SAVE_MS: u64 = 800;
const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };
const EMPTY: &str = "Biên bản trống: chưa có câu nào được dịch.";
const NOWHERE: &str = "Không có thư mục để lưu ghi chú.";

/// How the last write went: everything typed is on disk, or why not.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Saved {
    pub saved: bool,
    pub error: Option<String>,
}

/// What the window opens with.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NotesView {
    pub text: String,
    pub saved: bool,
    /// The last write's error, else why the file was not read.
    pub error: Option<String>,
    /// The last key applied: a window loaded again counts on from it.
    pub key: u64,
}

/// The minutes written by the AI, and the lines they cover: first and last time, how many spoke.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub text: String,
    pub from: f64,
    pub to: f64,
    pub speakers: usize,
}

pub type OnSaved = Arc<dyn Fn(Saved) + Send + Sync>;

/// The notes' file: `notes.txt` beside the settings; the replay's in the temp folder, never the user's.
pub fn notes_file(mode: Mode) -> Option<PathBuf> {
    match mode {
        Mode::Real => mt_core::settings::notes_path(),
        Mode::Replay => Some(
            std::env::temp_dir()
                .join("MeetingTranslator-replay")
                .join("notes.txt"),
        ),
    }
}

#[derive(Default)]
struct State {
    /// Where it is written; `None`: nowhere.
    path: Option<PathBuf>,
    /// As typed last.
    text: String,
    /// As on disk.
    written: String,
    error: Option<String>,
    /// Why the file was not read, until a write goes well.
    unread: Option<String>,
    /// The window's number of the last key applied: a key told late (commands run concurrently) is older.
    key: u64,
    /// Bumped at each key: only the last key's timer writes.
    edits: u64,
}

struct Shared {
    ai: Ai,
    on_saved: OnSaved,
    state: Mutex<State>,
}

/// The notes; every call may come from any thread.
#[derive(Clone)]
pub struct Notes(Arc<Shared>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn stamp() -> String {
    let t = local_time(now_epoch());
    format!(
        "{}{:02}{:02}-{:02}{:02}{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

fn folder(p: &Path) -> String {
    p.parent()
        .map(|d| d.display().to_string())
        .unwrap_or_default()
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

// Python's text mode: universal newlines in, the platform's out.
fn read_notes(path: &Path) -> io::Result<String> {
    Ok(fs::read_to_string(path)?
        .replace("\r\n", "\n")
        .replace('\r', "\n"))
}

// Never half a file: the old notes stay until the new ones are whole.
fn write_notes(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text.replace('\n', NEWLINE))?;
    fs::rename(&tmp, path)
}

/// `_load_notes`: the saved notes; a file that cannot be read is never written over, but kept under another name, or,
/// when it cannot be renamed, left alone with what is typed now going to a file of its own.
fn load(path: &Path) -> (String, PathBuf, Option<String>) {
    match read_notes(path) {
        Ok(text) => (text, path.to_path_buf(), None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), path.to_path_buf(), None),
        Err(e) => {
            let stamp = stamp();
            let aside = path.with_file_name(format!("notes.unreadable-{stamp}.txt"));
            let (target, where_) = match fs::rename(path, &aside) {
                Ok(()) => (
                    path.to_path_buf(),
                    format!("đã giữ nguyên file cũ thành {}", name(&aside)),
                ),
                Err(_) => {
                    let own = path.with_file_name(format!("notes-{stamp}.txt"));
                    let said = format!(
                        "ghi chú mới được lưu vào {}, file cũ không bị ghi đè",
                        name(&own)
                    );
                    (own, said)
                }
            };
            let told = format!(
                "Không đọc được ghi chú ({e}): {where_} (thư mục {}).",
                folder(path)
            );
            (String::new(), target, Some(told))
        }
    }
}

impl Notes {
    /// Reads the notes at `path` (`None`: nowhere to keep them); `on_saved` hears how each write went.
    pub fn open(path: Option<PathBuf>, ai: Ai, on_saved: OnSaved) -> Notes {
        let mut st = State::default();
        match path {
            Some(path) => {
                let (text, target, unread) = load(&path);
                st.text = text.clone();
                st.written = text;
                st.path = Some(target);
                st.unread = unread;
            }
            None => st.unread = Some(NOWHERE.into()),
        }
        Notes(Arc::new(Shared {
            ai,
            on_saved,
            state: Mutex::new(st),
        }))
    }

    pub fn view(&self) -> NotesView {
        let st = lock(&self.0.state);
        NotesView {
            text: st.text.clone(),
            saved: st.text == st.written,
            error: st.error.clone().or_else(|| st.unread.clone()),
            key: st.key,
        }
    }

    /// What is typed now, after each key numbered `key` by the window: written [`SAVE_MS`] after the last one; a key
    /// numbered no later than one already applied is ignored.
    pub fn edit(&self, key: u64, text: &str) {
        let edit = {
            let mut st = lock(&self.0.state);
            if key <= st.key {
                return;
            }
            st.key = key;
            st.text = text.replace("\r\n", "\n");
            st.edits += 1;
            st.edits
        };
        let notes = self.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(SAVE_MS));
            if lock(&notes.0.state).edits == edit {
                notes.flush();
            }
        });
    }

    /// Writes what is typed now if it is not on disk yet (the window closed, the app ends); a failed write is tried
    /// again at the next key or flush.
    pub fn flush(&self) {
        // told under the lock, so two flushes (the timer, the window closing) are heard in the order they ran
        let mut st = lock(&self.0.state);
        if st.text != st.written {
            let text = st.text.clone();
            let done = match &st.path {
                Some(path) => write_notes(path, &text).map_err(|e| {
                    format!(
                        "Không lưu được ghi chú ({e}): app sẽ thử lại khi bạn gõ tiếp hoặc ẩn khung."
                    )
                }),
                None => Err(NOWHERE.to_string()),
            };
            match done {
                Ok(()) => {
                    st.written = text;
                    st.error = None;
                    st.unread = None;
                }
                Err(e) => {
                    eprintln!("[notes] {e}");
                    st.error = Some(e);
                }
            }
        }
        (self.0.on_saved)(Saved {
            saved: st.text == st.written,
            error: st.error.clone(),
        });
    }

    /// `summarize_selected`: the lines summarized by the provider and model of the settings, the provider's key
    /// checked first. Blocks until the AI answers.
    pub fn summarize(&self, settings: &Settings, rows: &[Entry]) -> Result<Summary, String> {
        // an unknown provider is Claude, with Claude's own model rather than the other provider's
        let (provider, model) = match llm::get(&settings.summary_provider) {
            Ok(_) => (
                settings.summary_provider.as_str(),
                settings.summary_model.as_str(),
            ),
            Err(_) => ("anthropic", ""),
        };
        let p = llm::get(provider).map_err(|e| e.message())?;
        let ai = &self.0.ai;
        if (ai.env)(p.env).is_none_or(|k| k.is_empty()) {
            return Err(format!("Chưa có khoá {}: nhập ở tab Cài đặt.", p.name));
        }
        // the minutes' heading alone is no transcript
        if rows.is_empty() {
            return Err(EMPTY.into());
        }
        let text = summary::summarize_now(
            ai.env.clone(),
            ai.clock.clone(),
            &ai.proxies,
            &minutes(rows),
            provider,
            model,
        )?;
        // "Người 2" and "Nam 2" are one person: told apart by their number; all your own lines are you
        let speakers: HashSet<(bool, String)> = rows
            .iter()
            .map(|r| match r.direction {
                Direction::Speak => (true, String::new()),
                Direction::Listen => (false, r.speaker.clone().unwrap_or_else(|| r.who.clone())),
            })
            .collect();
        Ok(Summary {
            text,
            from: rows.first().map_or(0.0, |r| r.time),
            to: rows.last().map_or(0.0, |r| r.time),
            speakers: speakers.len(),
        })
    }
}

fn clock(t: f64, with_seconds: bool) -> String {
    let l = local_time(t);
    if with_seconds {
        format!("{:02}:{:02}:{:02}", l.hour, l.minute, l.second)
    } else {
        format!(
            "{:02}/{:02}/{} {:02}:{:02}",
            l.day, l.month, l.year, l.hour, l.minute
        )
    }
}

// `Transcript.set_langs`' labels: `auto` and `orig` are "Gốc".
fn label(code: &str, same: &str) -> String {
    if code == same {
        "Gốc".into()
    } else {
        code.to_uppercase()
    }
}

/// The lines as the Python app's minutes file has them: its heading, then each entry's time, speaker, original and
/// translation.
pub fn minutes(rows: &[Entry]) -> String {
    let start = rows.first().map_or_else(now_epoch, |r| r.time);
    let mut text = format!(
        "# {TITLE}: {}\n\n_Bản dịch máy, có thể sai. Dòng đầu là lời gốc, dòng sau là bản dịch._\n\n",
        clock(start, false)
    );
    for r in rows {
        let mut lines = Vec::new();
        if !r.src.is_empty() {
            lines.push(format!("{}: {}", label(&r.src_lang, "auto"), r.src));
        }
        if !r.dst.is_empty() {
            lines.push(format!("{}: {}", label(&r.dst_lang, "orig"), r.dst));
        }
        text += &format!(
            "**{} · {}**  \n{}\n\n",
            clock(r.time, true),
            r.who,
            lines.join("  \n")
        );
    }
    text
}
