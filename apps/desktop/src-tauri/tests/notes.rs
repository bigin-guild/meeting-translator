//! The notes window's backend (`mt_desktop::notes`): the notes saved a moment after the last key in `notes.txt` as the
//! Python app writes it, read back, never written over when unreadable; the session's lines summarized by the AI (on a
//! fake server), its fallback model's text too. No window, no device, no real API.

#[path = "../../../../crates/mt-engine/tests/llm_fake/mod.rs"]
mod llm_fake;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mt_core::events::Direction;
use mt_core::settings::Settings;
use mt_core::transcript::Entry;
use mt_desktop::lines::Ai;
use mt_desktop::notes::{Notes, SAVE_MS, Saved, minutes, notes_file};
use mt_desktop::options::Mode;
use mt_engine::proxy::Proxies;
use serde_json::{Value, json};

use llm_fake::{Fake, FixedClock, UsageFile};

/// A fresh folder, removed when dropped (the clock in its name: Windows reuses process ids).
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mt-notes-test-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn notes(&self) -> PathBuf {
        self.0.join("notes.txt")
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort_unstable();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

fn no_ai() -> Ai {
    Ai {
        env: Arc::new(|_| None),
        clock: Arc::new(FixedClock),
        proxies: Proxies::default(),
    }
}

type Seen = Arc<Mutex<Vec<Saved>>>;

fn open(path: Option<PathBuf>, ai: Ai) -> (Notes, Seen) {
    let seen: Seen = Arc::default();
    let told = seen.clone();
    let notes = Notes::open(path, ai, Arc::new(move |s| told.lock().unwrap().push(s)));
    (notes, seen)
}

fn read(path: &Path) -> String {
    String::from_utf8(std::fs::read(path).unwrap()).unwrap()
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---- AC-001: saved a moment after the last key, read back by the next run

#[test]
fn typed_notes_are_saved_after_the_last_key_and_read_back() {
    let dir = Dir::new();
    let (notes, seen) = open(Some(dir.notes()), no_ai());
    assert_eq!(notes.view().text, "");
    assert!(notes.view().saved);
    notes.edit(1, "Chương trình:");
    notes.edit(2, "Chương trình:\n- Demo");
    let typed = Instant::now();
    std::thread::sleep(Duration::from_millis(SAVE_MS / 2));
    assert!(!dir.notes().exists(), "not at every key");
    assert!(!notes.view().saved);
    wait_for("saved", || dir.notes().exists());
    assert!(typed.elapsed() >= Duration::from_millis(SAVE_MS));
    assert_eq!(read(&dir.notes()), format!("Chương trình:{NL}- Demo"));
    wait_for("told", || !seen.lock().unwrap().is_empty());
    assert_eq!(
        *seen.lock().unwrap(),
        [Saved {
            saved: true,
            error: None
        }]
    );
    assert!(notes.view().saved);
    assert!(!dir.0.join("notes.tmp").exists());
    drop(notes);

    // the app opened again: the same notes; nothing typed, nothing written
    let (again, seen) = open(Some(dir.notes()), no_ai());
    assert_eq!(again.view().text, "Chương trình:\n- Demo");
    assert_eq!(again.view().error, None);
    let stamp = std::fs::metadata(dir.notes()).unwrap().modified().unwrap();
    again.edit(100, "Chương trình:\n- Demo");
    again.flush();
    assert_eq!(
        std::fs::metadata(dir.notes()).unwrap().modified().unwrap(),
        stamp,
        "unchanged: not written again"
    );
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|s| s.saved && s.error.is_none())
    );
}

#[test]
fn keys_arriving_out_of_order_keep_the_newest_text() {
    let dir = Dir::new();
    let (notes, _) = open(Some(dir.notes()), no_ai());
    notes.edit(2, "ab");
    notes.edit(1, "abc");
    assert_eq!(notes.view().text, "ab", "an older key told late is ignored");
    notes.flush();
    assert_eq!(read(&dir.notes()), "ab");
}

#[test]
fn a_reloaded_window_counts_on_from_the_last_key() {
    let dir = Dir::new();
    let (notes, _) = open(Some(dir.notes()), no_ai());
    assert_eq!(notes.view().key, 0);
    notes.edit(5, "trước");
    // the page loaded again: its count starts from what the view says
    let key = notes.view().key;
    assert_eq!(key, 5);
    notes.edit(key + 1, "sau");
    assert_eq!(notes.view().text, "sau");
    notes.flush();
    assert_eq!(read(&dir.notes()), "sau");
}

#[test]
fn typing_back_to_the_saved_text_still_says_saved() {
    let dir = Dir::new();
    std::fs::write(dir.notes(), "abc").unwrap();
    let (notes, seen) = open(Some(dir.notes()), no_ai());
    notes.edit(1, "abcd");
    notes.edit(2, "abc");
    wait_for("told", || !seen.lock().unwrap().is_empty());
    assert_eq!(
        *seen.lock().unwrap(),
        [Saved {
            saved: true,
            error: None
        }]
    );
}

#[test]
fn the_file_is_pythons_format() {
    let dir = Dir::new();
    // as Python writes it on Windows (text mode: "\r\n"), and an old Mac's "\r"
    std::fs::write(dir.notes(), "Một\r\nHai\rBa\n").unwrap();
    let (notes, _) = open(Some(dir.notes()), no_ai());
    assert_eq!(notes.view().text, "Một\nHai\nBa\n");
    notes.edit(4, "Tiếng Việt có dấu\n日本語\n");
    notes.flush();
    let bytes = std::fs::read(dir.notes()).unwrap();
    assert_eq!(
        bytes,
        format!("Tiếng Việt có dấu{NL}日本語{NL}").into_bytes(),
        "UTF-8, no BOM, Python's line ends"
    );
}

// ---- AC-002: written at once when hidden or quitting; a failed write is tried again

#[test]
fn flush_writes_what_is_pending() {
    let dir = Dir::new();
    let (notes, _) = open(Some(dir.notes()), no_ai());
    notes.edit(5, "Cuối");
    notes.flush();
    assert_eq!(read(&dir.notes()), "Cuối");
    assert!(notes.view().saved);
}

#[test]
fn a_failed_write_is_tried_again() {
    let dir = Dir::new();
    // its folder cannot be made: a file stands in its place
    let blocker = dir.0.join("blocked");
    std::fs::write(&blocker, "").unwrap();
    let path = blocker.join("notes.txt");
    let (notes, seen) = open(Some(path.clone()), no_ai());
    notes.edit(6, "mới");
    notes.flush();
    let view = notes.view();
    assert!(!view.saved);
    let error = view.error.expect("why");
    assert!(error.starts_with("Không lưu được ghi chú ("), "{error}");
    assert!(
        error.ends_with("): app sẽ thử lại khi bạn gõ tiếp hoặc ẩn khung."),
        "{error}"
    );
    assert!(!seen.lock().unwrap().last().unwrap().saved);
    // the folder can be made now: the next try writes it
    std::fs::remove_file(&blocker).unwrap();
    notes.flush();
    assert_eq!(read(&path), "mới");
    assert_eq!(
        notes.view(),
        mt_desktop::notes::NotesView {
            text: "mới".into(),
            saved: true,
            error: None,
            key: 6
        }
    );
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &Saved {
            saved: true,
            error: None
        }
    );
}

// ---- AC-003: an unreadable file is never written over

#[test]
fn an_unreadable_file_is_kept_aside() {
    let dir = Dir::new();
    let bytes = b"\xff\xfeghi ch\xfa c\x0e".to_vec();
    std::fs::write(dir.notes(), &bytes).unwrap();
    let (notes, _) = open(Some(dir.notes()), no_ai());
    let view = notes.view();
    assert_eq!(view.text, "");
    let error = view.error.expect("told");
    assert!(error.starts_with("Không đọc được ghi chú ("), "{error}");
    assert!(
        error.contains("đã giữ nguyên file cũ thành notes.unreadable-"),
        "{error}"
    );
    let names = dir.names();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(
        names[0].starts_with("notes.unreadable-") && names[0].ends_with(".txt"),
        "{names:?}"
    );
    assert_eq!(std::fs::read(dir.0.join(&names[0])).unwrap(), bytes);
    notes.edit(7, "sau");
    notes.flush();
    assert_eq!(read(&dir.notes()), "sau");
}

#[cfg(windows)]
#[test]
fn a_locked_file_is_never_written_over() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new();
    std::fs::write(dir.notes(), "cũ").unwrap();
    // opened elsewhere with no sharing: it can neither be read nor renamed
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dir.notes())
        .unwrap();
    let (notes, _) = open(Some(dir.notes()), no_ai());
    let error = notes.view().error.expect("told");
    assert!(error.contains("ghi chú mới được lưu vào notes-"), "{error}");
    assert!(error.contains("file cũ không bị ghi đè"), "{error}");
    notes.edit(8, "khác");
    notes.flush();
    drop(lock);
    assert_eq!(read(&dir.notes()), "cũ");
    let own: Vec<String> = dir
        .names()
        .into_iter()
        .filter(|n| n.starts_with("notes-"))
        .collect();
    assert_eq!(own.len(), 1, "{own:?}");
    assert_eq!(read(&dir.0.join(&own[0])), "khác");
}

// ---- AC-004: the replay never writes the user's notes

#[test]
fn the_replay_keeps_its_notes_in_the_temp_folder() {
    let replay = notes_file(Mode::Replay).expect("a file");
    assert!(replay.starts_with(std::env::temp_dir()), "{replay:?}");
    assert_eq!(replay.file_name().unwrap(), "notes.txt");
    if let Some(real) = mt_core::settings::notes_path() {
        assert_ne!(replay, real);
        assert_eq!(notes_file(Mode::Real), Some(real));
    }
}

// ---- AC-006, AC-007: the session's lines summarized

fn entry(id: u64, direction: Direction, who: &str, speaker: Option<&str>, t: f64) -> Entry {
    let (src, dst, sl, dl) = match direction {
        Direction::Listen => ("Revenue grew.", "Doanh thu tăng.", "en", "vi"),
        Direction::Speak => ("Mình đồng ý.", "I agree.", "vi", "en"),
    };
    Entry {
        direction,
        who: who.into(),
        speaker: speaker.map(str::to_string),
        time: t,
        src: src.into(),
        dst: dst.into(),
        src_lang: sl.into(),
        dst_lang: dl.into(),
        repaired: false,
        id,
    }
}

const T0: f64 = 1_765_360_800.0;

fn rows() -> Vec<Entry> {
    vec![
        entry(1, Direction::Listen, "Người 2", Some("2"), T0),
        entry(2, Direction::Speak, "Tôi", None, T0 + 60.0),
        // the same person once their voice is measured
        entry(3, Direction::Listen, "Nam 2", Some("2"), T0 + 120.0),
        entry(4, Direction::Listen, "Người 3", Some("3"), T0 + 1500.0),
    ]
}

#[test]
fn the_minutes_are_written_as_pythons_file() {
    let text = minutes(&rows());
    assert!(text.starts_with("# Biên bản dịch họp: "), "{text}");
    assert!(
        text.contains(
            "\n\n_Bản dịch máy, có thể sai. Dòng đầu là lời gốc, dòng sau là bản dịch._\n\n**"
        ),
        "{text}"
    );
    assert!(
        text.contains(" · Người 2**  \nEN: Revenue grew.  \nVI: Doanh thu tăng.\n\n"),
        "{text}"
    );
    assert!(
        text.contains(" · Tôi**  \nVI: Mình đồng ý.  \nEN: I agree.\n\n"),
        "{text}"
    );
    assert_eq!(text.matches("**").count(), 8, "{text}");
}

fn sse(events: Value) -> Value {
    json!({"status": 200, "sse": events})
}

fn start(model: &str) -> Value {
    json!(["message_start", {"type": "message_start", "message": {
        "id": "msg_1", "type": "message", "role": "assistant", "model": model,
        "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": {"input_tokens": 10, "output_tokens": 1}}}])
}

fn text_block(index: u64, text: &str) -> [Value; 3] {
    [
        json!(["content_block_start", {"type": "content_block_start", "index": index,
                                      "content_block": {"type": "text", "text": ""}}]),
        json!(["content_block_delta", {"type": "content_block_delta", "index": index,
                                      "delta": {"type": "text_delta", "text": text}}]),
        json!(["content_block_stop", {"type": "content_block_stop", "index": index}]),
    ]
}

fn end() -> [Value; 2] {
    [
        json!(["message_delta", {"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null},
                                 "usage": {"output_tokens": 5}}]),
        json!(["message_stop", {"type": "message_stop"}]),
    ]
}

fn stream(text: &str) -> Value {
    let mut events = vec![start("claude-opus-5-5")];
    events.extend(text_block(0, text));
    events.extend(end());
    sse(Value::Array(events))
}

/// Claude's model fell back to another: a `fallback` block, then the other model's text.
fn fallback_stream(text: &str) -> Value {
    let mut events = vec![
        start("claude-opus-5-5"),
        json!(["content_block_start", {"type": "content_block_start", "index": 0,
                                      "content_block": {"type": "fallback", "to": {"model": "claude-sonnet-5"}}}]),
        json!(["content_block_stop", {"type": "content_block_stop", "index": 0}]),
    ];
    events.extend(text_block(1, text));
    events.extend(end());
    sse(Value::Array(events))
}

fn ai_at(fake: &Fake, usage: &UsageFile, keys: &[&str]) -> Ai {
    let mut vars: HashMap<String, OsString> = HashMap::new();
    vars.insert("MT_USAGE_PATH".into(), usage.path().into());
    for k in keys {
        vars.insert((*k).into(), "fictional".into());
    }
    for b in [
        "ANTHROPIC_BASE_URL",
        "OPENAI_BASE_URL",
        "GEMINI_BASE_URL",
        "DEEPSEEK_BASE_URL",
        "OPENROUTER_BASE_URL",
    ] {
        vars.insert(b.into(), fake.url.clone().into());
    }
    Ai {
        env: Arc::new(move |name: &str| vars.get(name).cloned()),
        clock: Arc::new(FixedClock),
        proxies: Proxies::default(),
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

fn summarize(
    notes: &Notes,
    cfg: Settings,
    rows: Vec<Entry>,
) -> impl Future<Output = Result<mt_desktop::notes::Summary, String>> {
    let notes = notes.clone();
    blocking(move || notes.summarize(&cfg, &rows))
}

#[tokio::test(flavor = "current_thread")]
async fn the_sessions_lines_are_summarized() {
    let fake = Fake::start(vec![stream("## Tóm tắt\n- Doanh thu tăng")]).await;
    let usage = UsageFile::new();
    let (notes, _) = open(None, ai_at(&fake, &usage, &["ANTHROPIC_API_KEY"]));
    let cfg = Settings {
        summary_model: "claude-test".into(),
        ..Default::default()
    };
    let got = summarize(&notes, cfg, rows()).await.unwrap();
    assert_eq!(got.text, "## Tóm tắt\n- Doanh thu tăng");
    assert_eq!((got.from, got.to), (T0, T0 + 1500.0));
    assert_eq!(got.speakers, 3, "Người 2 and Nam 2 are one; Tôi; Người 3");
    let requests = fake.requests();
    assert_eq!(requests.len(), 1);
    let body = &requests[0][4];
    assert_eq!(body["model"], "claude-test");
    assert_eq!(body["system"], mt_engine::summary::SYSTEM);
    assert_eq!(
        body["messages"][0]["content"],
        format!("<transcript>\n{}\n</transcript>", minutes(&rows()))
    );
    let lines = usage.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["feature"], "summary");
    assert_eq!(lines[0]["model"], "claude-opus-5-5");
}

#[tokio::test(flavor = "current_thread")]
async fn the_summary_takes_the_fallback_models_text() {
    let fake = Fake::start(vec![fallback_stream("## Tóm tắt\n- Từ model dự phòng")]).await;
    let usage = UsageFile::new();
    let (notes, _) = open(None, ai_at(&fake, &usage, &["ANTHROPIC_API_KEY"]));
    let got = summarize(&notes, Settings::default(), rows())
        .await
        .unwrap();
    assert_eq!(got.text, "## Tóm tắt\n- Từ model dự phòng");
    let requests = fake.requests();
    assert_eq!(requests[0][4]["fallbacks"], "default");
    assert_eq!(requests[0][4]["model"], "claude-opus-5-5");
    let lines = usage.lines();
    assert_eq!(lines[0]["feature"], "summary");
    assert_eq!(
        lines[0]["model"], "claude-sonnet-5",
        "the model that answered"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn summary_errors_are_worded_as_python() {
    // no key: told, nothing sent
    let fake = Fake::start(vec![]).await;
    let usage = UsageFile::new();
    let (notes, _) = open(None, ai_at(&fake, &usage, &[]));
    assert_eq!(
        summarize(&notes, Settings::default(), rows()).await,
        Err("Chưa có khoá Anthropic (Claude): nhập ở tab Cài đặt.".into())
    );
    let cfg = Settings {
        summary_provider: "openai".into(),
        ..Default::default()
    };
    let err = summarize(&notes, cfg, rows()).await.unwrap_err();
    assert!(err.starts_with("Chưa có khoá "), "{err}");
    assert!(err.ends_with(": nhập ở tab Cài đặt."), "{err}");
    // an unknown provider is Claude
    let cfg = Settings {
        summary_provider: "nobody".into(),
        ..Default::default()
    };
    assert_eq!(
        summarize(&notes, cfg, rows()).await,
        Err("Chưa có khoá Anthropic (Claude): nhập ở tab Cài đặt.".into())
    );
    assert!(fake.requests().is_empty());

    // no line yet
    let (notes, _) = open(None, ai_at(&fake, &usage, &["ANTHROPIC_API_KEY"]));
    assert_eq!(
        summarize(&notes, Settings::default(), vec![]).await,
        Err("Biên bản trống: chưa có câu nào được dịch.".into())
    );
    assert!(fake.requests().is_empty());

    // the key refused: C32's words
    let fake = Fake::start(vec![json!({"status": 401, "json": {"type": "error",
        "error": {"type": "authentication_error", "message": "invalid x-api-key"}}})])
    .await;
    let (notes, _) = open(None, ai_at(&fake, &usage, &["ANTHROPIC_API_KEY"]));
    assert_eq!(
        summarize(&notes, Settings::default(), rows()).await,
        Err("Khoá Anthropic API không hợp lệ (tab Cài đặt).".into())
    );

    // the replay's AI reads no key: never a call
    let (notes, _) = open(None, mt_desktop::lines::ai_for(Mode::Replay));
    let err = summarize(&notes, Settings::default(), rows())
        .await
        .unwrap_err();
    assert!(err.starts_with("Chưa có khoá "), "{err}");
}

#[tokio::test(flavor = "current_thread")]
async fn an_unknown_provider_is_claude_with_its_own_model() {
    let fake = Fake::start(vec![stream("## Tóm tắt\n- x")]).await;
    let usage = UsageFile::new();
    let (notes, _) = open(None, ai_at(&fake, &usage, &["ANTHROPIC_API_KEY"]));
    let cfg = Settings {
        summary_provider: "nobody".into(),
        summary_model: "gpt-5".into(),
        ..Default::default()
    };
    summarize(&notes, cfg, rows()).await.unwrap();
    assert_eq!(fake.requests()[0][4]["model"], "claude-opus-5-5");
}

// ---- AC-008: the window, its capability and its commands

fn here(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn json_file(rel: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(here(rel)).unwrap()).unwrap()
}

#[test]
fn the_window_its_capability_and_commands() {
    let conf = json_file("tauri.conf.json");
    let window = conf["app"]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["label"] == "notes")
        .expect("a notes window");
    assert_eq!(window["create"], false);
    assert_eq!(window["url"], "index.html?window=notes");
    assert_eq!(
        (window["width"].as_f64(), window["height"].as_f64()),
        (Some(960.0), Some(640.0))
    );
    assert_eq!(
        (window["minWidth"].as_f64(), window["minHeight"].as_f64()),
        (Some(560.0), Some(400.0))
    );
    assert_eq!(window["alwaysOnTop"], true);
    assert_eq!(window["title"], "Ghi chú");

    let cap = json_file("capabilities/notes.json");
    assert_eq!(cap["windows"], json!(["notes"]));
    let mut perms: Vec<&str> = cap["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    perms.sort_unstable();
    assert_eq!(
        perms,
        [
            "allow-notes-edit",
            "allow-notes-pin",
            "allow-notes-prefetch",
            "allow-notes-replay",
            "allow-notes-summarize",
            "allow-notes-view",
            "allow-session-status",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
        ]
    );
    let main = json_file("capabilities/default.json");
    assert!(
        main["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("allow-notes-open")),
        "the main window opens it"
    );
    let build = std::fs::read_to_string(here("build.rs")).unwrap();
    for cmd in [
        "notes_open",
        "notes_view",
        "notes_edit",
        "notes_replay",
        "notes_prefetch",
        "notes_summarize",
        "notes_pin",
    ] {
        assert!(
            build.contains(&format!("\"{cmd}\"")),
            "{cmd} not declared in build.rs"
        );
    }
}
