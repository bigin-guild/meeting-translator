//! The replay engine, and the Tauri commands of the main window's session ([`crate::live`]).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mt_core::events::Direction;
use mt_engine::session::OnEvent;
use serde::Serialize;
use tauri::State;

use crate::live::{Change, DeviceList, Live, LiveStatus, MainConfig};
use crate::options::{Mode, Options};
use crate::overlay::{OverlayView, Overlays};
use crate::replay::{self, DEMO_LISTEN, DEMO_SPEAK, Player};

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
pub async fn overlay_edit(overlays: State<'_, Overlays>, on: bool) -> Result<(), String> {
    overlays.edit(on)
}

#[tauri::command]
pub async fn overlay_cancel(overlays: State<'_, Overlays>) -> Result<(), String> {
    overlays.cancel();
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
