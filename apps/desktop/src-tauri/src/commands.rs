//! The engine behind the window and the Tauri commands of this change: its status, starting and stopping a replay.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mt_core::events::Direction;
use mt_engine::session::OnEvent;
use serde::Serialize;
use tauri::State;

use crate::options::{Mode, Options};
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
pub fn engine_status(engine: State<'_, Engine>) -> Status {
    engine.status()
}

#[tauri::command]
pub fn replay_start(engine: State<'_, Engine>) -> Result<Status, String> {
    engine.start_replay()
}

#[tauri::command]
pub fn replay_stop(engine: State<'_, Engine>) -> Result<Status, String> {
    engine.stop_replay()
}
