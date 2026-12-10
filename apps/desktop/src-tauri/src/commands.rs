//! The replay engine, and the Tauri commands of the main window's session ([`crate::live`]).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mt_core::events::Direction;
use mt_engine::session::OnEvent;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::cable::{Cable, CableStatus};
use crate::keys::{KeyStatus, Keys, KeysView};
use crate::lines::{Lines, LinesView, Sent};
use crate::live::{Change, DeviceList, Live, LiveStatus, MainConfig};
use crate::notes::{Notes, NotesView, Summary};
use crate::options::{Mode, Options};
use crate::overlay::{OverlayView, Overlays};
use crate::prefs::{HotkeyAnswer, Prefs, SettingsView};
use crate::replay::{self, DEMO_LISTEN, DEMO_SPEAK, Player};
use crate::tray::Tray;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub mode: &'static str,
    pub replaying: bool,
    pub speed: f64,
}

/// Told the status when a replay ends on its own.
pub type OnStatus = Arc<dyn Fn(Status) + Send + Sync>;

pub struct Engine {
    opts: Options,
    sink: OnEvent,
    on_status: OnStatus,
    player: Mutex<Option<Player>>,
    /// Which start the running player belongs to: an older player that ends late says nothing.
    generation: Arc<AtomicU64>,
}

impl Engine {
    pub fn new(opts: Options, sink: OnEvent, on_status: OnStatus) -> Engine {
        Engine {
            opts,
            sink,
            on_status,
            player: Mutex::default(),
            generation: Arc::default(),
        }
    }

    pub fn status(&self) -> Status {
        let player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        self.status_of(player.as_ref().is_some_and(Player::is_playing))
    }

    fn status_of(&self, replaying: bool) -> Status {
        Status {
            mode: self.opts.mode.name(),
            replaying,
            speed: self.opts.speed,
        }
    }

    /// Plays the logs from their start (a replay still going is stopped first); refused in the real mode.
    pub fn start_replay(&self) -> Result<Status, String> {
        if self.opts.mode != Mode::Replay {
            return Err("Chỉ phát lại được khi app chạy ở chế độ replay.".into());
        }
        let read = |path: &Option<std::path::PathBuf>, name: &str, demo: &str| match path {
            Some(path) => replay::load(path),
            None => replay::parse_log(name, demo),
        };
        let logs = read(&self.opts.listen, "demo-listen.jsonl", DEMO_LISTEN).and_then(|listen| {
            Ok((
                listen,
                read(&self.opts.speak, "demo-speak.jsonl", DEMO_SPEAK)?,
            ))
        });
        let (listen, speak) = logs.inspect_err(|e| eprintln!("[replay] {e}"))?;
        let mut player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(mut old) = player.take() {
            old.stop();
        }
        let (current, on_status, ended) = (
            self.generation.clone(),
            self.on_status.clone(),
            self.status_of(false),
        );
        *player = Some(replay::play(
            vec![(Direction::Listen, listen), (Direction::Speak, speak)],
            self.opts.speed,
            self.sink.clone(),
            Box::new(move || {
                if current.load(Ordering::SeqCst) == generation {
                    on_status(ended);
                }
            }),
        ));
        Ok(self.status_of(true))
    }

    pub fn stop_replay(&self) -> Result<Status, String> {
        if self.opts.mode != Mode::Replay {
            return Err("Chỉ phát lại được khi app chạy ở chế độ replay.".into());
        }
        let mut player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(mut old) = player.take() {
            old.stop();
        }
        Ok(self.status_of(false))
    }
}

#[tauri::command]
pub fn session_status(live: State<'_, Live>) -> LiveStatus {
    live.status()
}

#[tauri::command]
pub fn session_config(live: State<'_, Live>) -> MainConfig {
    live.config()
}

#[tauri::command]
pub async fn session_devices(live: State<'_, Live>) -> Result<DeviceList, String> {
    live.devices()
}

#[tauri::command]
pub async fn session_start(live: State<'_, Live>) -> Result<LiveStatus, String> {
    live.start()
}

#[tauri::command]
pub async fn session_stop(live: State<'_, Live>) -> Result<LiveStatus, String> {
    Ok(live.stop())
}

#[tauri::command]
pub async fn session_pause(live: State<'_, Live>) -> Result<LiveStatus, String> {
    live.pause()
}

#[tauri::command]
pub fn session_dismiss(live: State<'_, Live>) -> LiveStatus {
    live.dismiss()
}

#[tauri::command]
pub async fn session_set(
    live: State<'_, Live>,
    overlays: State<'_, Overlays>,
    prefs: State<'_, Prefs>,
    change: Change,
) -> Result<MainConfig, String> {
    let config = live.set(&change)?;
    // the card's caption switch shows or hides that direction's overlay
    if change.key == "captions" {
        let on = match change.dir.as_str() {
            "listen" => Some((Direction::Listen, config.listen.captions)),
            "speak" => Some((Direction::Speak, config.speak.captions)),
            _ => None,
        };
        if let Some((dir, on)) = on {
            overlays.set_enabled(dir, on);
        }
    }
    // the change is taken before it is saved: a file that cannot be written only says so
    prefs.card_changed(&change)?;
    Ok(config)
}

// The overlay windows' commands: async, so never on the thread whose event loop their window calls wait on.

#[tauri::command]
pub async fn overlay_view(
    overlays: State<'_, Overlays>,
    dir: String,
) -> Result<OverlayView, String> {
    overlays.view_of(&dir)
}

/// `on`: edit mode; off saves the places dragged to.
#[tauri::command]
pub async fn overlay_edit<R: Runtime>(
    app: AppHandle<R>,
    overlays: State<'_, Overlays>,
    on: bool,
) -> Result<(), String> {
    let done = overlays.edit(on);
    // the tray's "Chỉnh vị trí phụ đề" tick
    if let Some(tray) = app.try_state::<Tray>() {
        tray.refresh();
    }
    done
}

#[tauri::command]
pub async fn overlay_cancel<R: Runtime>(
    app: AppHandle<R>,
    overlays: State<'_, Overlays>,
) -> Result<(), String> {
    overlays.cancel();
    if let Some(tray) = app.try_state::<Tray>() {
        tray.refresh();
    }
    Ok(())
}

#[tauri::command]
pub async fn overlay_layout(
    overlays: State<'_, Overlays>,
    dir: String,
    layout: String,
) -> Result<(), String> {
    overlays.set_layout(&dir, &layout)
}

// The compact bar's commands, and the main window's way to it.

#[tauri::command]
pub async fn compact_enter(tray: State<'_, Tray>) -> Result<(), String> {
    tray.enter_compact();
    Ok(())
}

#[tauri::command]
pub async fn compact_leave(tray: State<'_, Tray>) -> Result<(), String> {
    tray.leave_compact();
    Ok(())
}

/// The bar's size in CSS pixels, as the webview measured it.
#[tauri::command]
pub async fn compact_fit(tray: State<'_, Tray>, width: f64, height: f64) -> Result<(), String> {
    tray.fit(width, height);
    Ok(())
}

/// Start or Pause on the bar (`what`: `"start"`, `"pause"`); refused, the main window takes its place and says why.
#[tauri::command]
pub async fn compact_run(tray: State<'_, Tray>, what: String) -> Result<LiveStatus, String> {
    tray.from_bar(&what)
}

#[tauri::command]
pub async fn captions_toggle(tray: State<'_, Tray>) -> Result<(), String> {
    tray.toggle_captions()
        .inspect_err(|e| tray.refused_on_bar(e))
}

// The settings window's commands.

/// Shows the settings window, made the first time.
#[tauri::command]
pub async fn settings_open<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    show_window(&app, "settings")
}

/// A window of `tauri.conf.json` made the first time it is asked for, then shown and in front.
pub fn show_window<R: Runtime>(app: &AppHandle<R>, label: &str) -> Result<(), String> {
    // the tray and a window's button may ask at once: one of them makes it
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _making = MAKING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.show();
        return window.set_focus().map_err(|e| e.to_string());
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == label)
        .ok_or_else(|| format!("no window {label} in tauri.conf.json"))?
        .clone();
    tauri::WebviewWindowBuilder::from_config(app, &config)
        .and_then(|b| b.build())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn transcript_open<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    show_window(&app, "transcript")
}

#[tauri::command]
pub async fn transcript_view(lines: State<'_, Lines>) -> Result<LinesView, String> {
    Ok(lines.view())
}

/// Answered once the line is with the Speak voice (or why not); waits for the AI's translation when it needs one.
#[tauri::command]
pub async fn transcript_replay(lines: State<'_, Lines>, id: u64) -> Result<Sent, String> {
    let lines = lines.inner().clone();
    tauri::async_runtime::spawn_blocking(move || lines.replay(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn transcript_prefetch(lines: State<'_, Lines>, id: u64) -> Result<(), String> {
    lines.prefetch(id);
    Ok(())
}

#[tauri::command]
pub async fn transcript_again(lines: State<'_, Lines>, id: u64) -> Result<String, String> {
    let lines = lines.inner().clone();
    tauri::async_runtime::spawn_blocking(move || lines.again(id))
        .await
        .map_err(|e| e.to_string())?
}

/// The window kept above the others, or not.
#[tauri::command]
pub async fn transcript_pin<R: Runtime>(app: AppHandle<R>, on: bool) -> Result<(), String> {
    app.get_webview_window("transcript")
        .ok_or("no transcript window")?
        .set_always_on_top(on)
        .map_err(|e| e.to_string())
}

// The notes window's commands.

#[tauri::command]
pub async fn notes_open<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    show_window(&app, "notes")
}

#[tauri::command]
pub async fn notes_view(notes: State<'_, Notes>) -> Result<NotesView, String> {
    Ok(notes.view())
}

/// What is typed, after each key `key` (counted by the window): written a moment after the last one (`mt-notes` tells
/// how it went).
#[tauri::command]
pub async fn notes_edit(notes: State<'_, Notes>, key: u64, text: String) -> Result<(), String> {
    notes.edit(key, &text);
    Ok(())
}

/// A line of the notes read into the meeting, translated by the AI first.
#[tauri::command]
pub async fn notes_replay(lines: State<'_, Lines>, line: String) -> Result<Sent, String> {
    let lines = lines.inner().clone();
    tauri::async_runtime::spawn_blocking(move || lines.replay_note(&line))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn notes_prefetch(lines: State<'_, Lines>, line: String) -> Result<(), String> {
    let lines = lines.inner().clone();
    tauri::async_runtime::spawn_blocking(move || lines.prefetch_note(&line))
        .await
        .map_err(|e| e.to_string())
}

/// The session's lines summarized by the AI of the settings; answered when it has written.
#[tauri::command]
pub async fn notes_summarize(
    notes: State<'_, Notes>,
    lines: State<'_, Lines>,
    live: State<'_, Live>,
) -> Result<Summary, String> {
    let (notes, rows, settings) = (notes.inner().clone(), lines.view().rows, live.settings());
    tauri::async_runtime::spawn_blocking(move || notes.summarize(&settings, &rows))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn notes_pin<R: Runtime>(app: AppHandle<R>, on: bool) -> Result<(), String> {
    app.get_webview_window("notes")
        .ok_or("no notes window")?
        .set_always_on_top(on)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn settings_view(prefs: State<'_, Prefs>) -> Result<SettingsView, String> {
    Ok(prefs.view())
}

/// `key`: a `settings.json` key, `section.key` for one inside a section.
#[tauri::command]
pub async fn settings_set(
    prefs: State<'_, Prefs>,
    key: String,
    value: Value,
) -> Result<SettingsView, String> {
    prefs.set(&key, &value)
}

/// The keys pressed for a hotkey: `mods` as `MOD_*` flags, `vk` a Windows virtual-key code.
#[tauri::command]
pub async fn settings_hotkey(
    prefs: State<'_, Prefs>,
    key: String,
    mods: u32,
    vk: u32,
) -> Result<HotkeyAnswer, String> {
    prefs.hotkey(&key, mods, vk)
}

#[tauri::command]
pub async fn profile_use(prefs: State<'_, Prefs>, name: String) -> Result<SettingsView, String> {
    prefs.use_profile(&name)
}

#[tauri::command]
pub async fn profile_save(
    prefs: State<'_, Prefs>,
    name: String,
    overwrite: bool,
) -> Result<SettingsView, String> {
    prefs.save_profile(&name, overwrite)
}

#[tauri::command]
pub async fn profile_delete(prefs: State<'_, Prefs>, name: String) -> Result<SettingsView, String> {
    prefs.delete_profile(&name)
}

/// Which keys are there and which this run checked; never a key.
#[tauri::command]
pub async fn key_status(keys: State<'_, Keys>) -> Result<KeysView, String> {
    Ok(keys.view())
}

/// The key checked with its service, then saved when accepted (`Keys::check`).
#[tauri::command]
pub async fn key_check(
    keys: State<'_, Keys>,
    name: String,
    key: String,
) -> Result<KeyStatus, String> {
    let keys = keys.inner().clone();
    tauri::async_runtime::spawn_blocking(move || keys.check(&name, &key))
        .await
        .map_err(|_| "Không kiểm tra được key.".to_string())?
}

#[tauri::command]
pub async fn cable_status(cable: State<'_, Cable>) -> Result<CableStatus, String> {
    let audio = cable.inner().0.clone();
    tauri::async_runtime::spawn_blocking(move || crate::cable::status(&*audio))
        .await
        .map_err(|e| e.to_string())
}

/// Every command of the app's windows; the capabilities decide which window may call which.
pub fn handler<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        session_status,
        session_config,
        session_devices,
        session_start,
        session_stop,
        session_pause,
        session_dismiss,
        session_set,
        overlay_view,
        overlay_edit,
        overlay_cancel,
        overlay_layout,
        compact_enter,
        compact_leave,
        compact_fit,
        compact_run,
        captions_toggle,
        settings_open,
        settings_view,
        settings_set,
        settings_hotkey,
        profile_use,
        profile_save,
        profile_delete,
        transcript_open,
        transcript_view,
        transcript_replay,
        transcript_prefetch,
        transcript_again,
        transcript_pin,
        notes_open,
        notes_view,
        notes_edit,
        notes_replay,
        notes_prefetch,
        notes_summarize,
        notes_pin,
        key_status,
        key_check,
        cable_status
    ]
}
