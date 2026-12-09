//! What runs a direction behind the main window: the Soniox session (`real`) or the replay of logs (`replay`), so
//! both modes go through the same controller ([`crate::live`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mt_core::events::Direction;
use mt_engine::session::{Clock, OnEvent, Plan, Platform, Session};
use mt_engine::soniox::client::Server;
use mt_engine::soniox::tts::TtsServer;

use crate::commands::Engine;
use crate::options::{Mode, Options};
use crate::watch::slot;

/// Shown when Start is pressed without a key.
pub const NO_KEY: &str = "Chưa có API key của Soniox (SONIOX_API_KEY), nên chưa bắt đầu được.";

pub trait Runner: Send {
    /// A run begins (Start): `key` as read now; the events go to `on_event`.
    fn open(&mut self, key: Option<String>, on_event: OnEvent) -> Result<(), String>;
    /// Starts `dir`; a run of it still going is replaced.
    fn start(&mut self, dir: Direction, plan: Plan) -> Result<(), String>;
    /// Stops `dir` without waiting for it: the caller may hold the window's state, which the run's events need.
    fn stop(&mut self, dir: Direction);
    fn running(&self, dir: Direction) -> bool;
    /// Nothing more will come of this run (a replay at the end of its logs): the window stops it.
    fn ended(&self) -> bool;
    /// The translated voice of `dir` plays now.
    fn speaking(&self, dir: Direction) -> bool;
    /// Everything stopped and closed; waits for it.
    fn close(&mut self);
}

/// The real engine: one `mt_engine` session per run, with the key read at Start.
pub struct SessionRunner {
    stt: Server,
    tts: TtsServer,
    platform: Platform,
    clock: Clock,
    session: Option<Session>,
}

impl SessionRunner {
    pub fn new(stt: Server, tts: TtsServer, platform: Platform, clock: Clock) -> SessionRunner {
        SessionRunner {
            stt,
            tts,
            platform,
            clock,
            session: None,
        }
    }
}

impl Runner for SessionRunner {
    fn open(&mut self, key: Option<String>, on_event: OnEvent) -> Result<(), String> {
        let key = key.filter(|k| !k.is_empty()).ok_or(NO_KEY)?;
        self.close();
        let session = Session::new(
            &key,
            self.stt.clone(),
            self.tts.clone(),
            self.platform.clone(),
            self.clock.clone(),
            on_event,
        )
        .map_err(|e| format!("Không mở được phiên dịch: {e}"))?;
        self.session = Some(session);
        Ok(())
    }

    fn start(&mut self, dir: Direction, plan: Plan) -> Result<(), String> {
        if let Some(s) = &self.session {
            s.start(dir, plan);
        }
        Ok(())
    }

    fn stop(&mut self, dir: Direction) {
        if let Some(s) = &self.session {
            s.stop(dir);
        }
    }

    fn running(&self, dir: Direction) -> bool {
        self.session.as_ref().is_some_and(|s| s.running(dir))
    }

    fn ended(&self) -> bool {
        false // a direction's run ends only when stopped or on an error, which the window shows
    }

    fn speaking(&self, dir: Direction) -> bool {
        self.session.as_ref().is_some_and(|s| s.speaking(dir))
    }

    fn close(&mut self) {
        if let Some(s) = self.session.take() {
            s.shutdown();
        }
    }
}

/// The replay: both logs play once from their start at the first direction started; a direction not started or
/// stopped is not shown (the logs go on, so Pause and going on keep their place). Their end ends the run.
pub struct ReplayRunner {
    opts: Options,
    engine: Option<Engine>,
    shown: Arc<[AtomicBool; 2]>,
    /// The logs were started in this run, so nothing starts (and no player is stopped) under the window's lock.
    begun: bool,
}

impl ReplayRunner {
    pub fn new(opts: Options) -> ReplayRunner {
        ReplayRunner {
            opts,
            engine: None,
            shown: Arc::default(),
            begun: false,
        }
    }

    fn playing(&self) -> bool {
        self.engine.as_ref().is_some_and(|e| e.status().replaying)
    }
}

impl Runner for ReplayRunner {
    fn open(&mut self, _key: Option<String>, on_event: OnEvent) -> Result<(), String> {
        if self.opts.mode != Mode::Replay {
            return Err("Chế độ real chỉ chạy được trên Windows.".into());
        }
        self.close();
        let shown = self.shown.clone();
        let sink: OnEvent = Arc::new(move |dir, event| {
            if shown[slot(dir)].load(Ordering::SeqCst) {
                on_event(dir, event);
            }
        });
        self.engine = Some(Engine::new(self.opts.clone(), sink, Arc::new(|_| {})));
        self.begun = false;
        Ok(())
    }

    fn start(&mut self, dir: Direction, _plan: Plan) -> Result<(), String> {
        self.shown[slot(dir)].store(true, Ordering::SeqCst);
        match &self.engine {
            Some(e) if !self.begun => {
                self.begun = true;
                e.start_replay().map(|_| ())
            }
            _ => Ok(()),
        }
    }

    fn stop(&mut self, dir: Direction) {
        self.shown[slot(dir)].store(false, Ordering::SeqCst);
    }

    fn running(&self, dir: Direction) -> bool {
        self.shown[slot(dir)].load(Ordering::SeqCst) && self.playing()
    }

    fn ended(&self) -> bool {
        self.begun && !self.playing()
    }

    fn speaking(&self, _dir: Direction) -> bool {
        false
    }

    fn close(&mut self) {
        for s in self.shown.iter() {
            s.store(false, Ordering::SeqCst);
        }
        if let Some(e) = self.engine.take() {
            let _ = e.stop_replay();
        }
    }
}
