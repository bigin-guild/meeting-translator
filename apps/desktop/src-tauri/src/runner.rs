//! What runs a direction behind the main window: the Soniox session (`real`) or the replay of logs (`replay`), so
//! both modes go through the same controller ([`crate::live`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use mt_core::echoguard::EchoGuard;
use mt_core::events::{Direction, Event, ReplayToken, Replayed};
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
    /// Reads `text` into the meeting through `dir`; every request is answered by a `replayed` event, even once the
    /// run stopped. `Err`: nothing was asked, so nothing will answer.
    fn replay(
        &mut self,
        _dir: Direction,
        _text: &str,
        _lang: &str,
        _token: ReplayToken,
    ) -> Result<(), String> {
        Err(NO_REPLAY.into())
    }
    /// The run's echo guard: what the meeting said, to tell your own sentences from its echo.
    fn echo_guard(&self) -> Option<Arc<EchoGuard>> {
        None
    }
}

const NO_REPLAY: &str = "Chưa đọc được vào cuộc họp lúc này.";
/// The replay's Speak direction not running (the session's own words).
const NOT_RUNNING: &str =
    "Chiều Nói không chạy, hoặc chưa chọn nơi phát giọng dịch (tab Thiết bị).";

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

    fn replay(
        &mut self,
        dir: Direction,
        text: &str,
        lang: &str,
        token: ReplayToken,
    ) -> Result<(), String> {
        let s = self.session.as_ref().ok_or(NO_REPLAY)?;
        s.replay(dir, text, lang, token);
        Ok(())
    }

    fn echo_guard(&self) -> Option<Arc<EchoGuard>> {
        self.session.as_ref().map(Session::echo_guard)
    }
}

/// The replay: both logs play once from their start at the first direction started; a direction not started or
/// stopped is not shown (the logs go on, so Pause and going on keep their place). Their end ends the run.
pub struct ReplayRunner {
    opts: Options,
    engine: Option<Engine>,
    shown: Arc<[AtomicBool; 2]>,
    /// The run's events unfiltered: a line read again is answered even after its direction stopped.
    answer: Option<OnEvent>,
    /// The logs were started in this run, so nothing starts (and no player is stopped) under the window's lock.
    begun: bool,
}

impl ReplayRunner {
    pub fn new(opts: Options) -> ReplayRunner {
        ReplayRunner {
            opts,
            engine: None,
            shown: Arc::default(),
            answer: None,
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
        self.answer = Some(on_event.clone());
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

    /// No voice: the line is "read" for as long as a voice would take (60 ms a character, 1 to 6 s, at the replay's
    /// speed), then answered on a thread of its own, whatever happened to the run meanwhile.
    fn replay(
        &mut self,
        dir: Direction,
        text: &str,
        lang: &str,
        token: ReplayToken,
    ) -> Result<(), String> {
        let answer = self.answer.clone().ok_or(NO_REPLAY)?;
        let running = self.running(dir);
        let (text, lang) = (text.to_string(), lang.to_string());
        let secs = (text.chars().count() as f64 * 0.06).clamp(1.0, 6.0) / self.opts.speed.max(0.01);
        thread::spawn(move || {
            let replayed = if running {
                thread::sleep(Duration::from_secs_f64(secs));
                Replayed::Read { token, text, lang }
            } else {
                Replayed::Failed {
                    token,
                    error: NOT_RUNNING.into(),
                }
            };
            answer(dir, Event::Replayed(replayed));
        });
        Ok(())
    }
}
