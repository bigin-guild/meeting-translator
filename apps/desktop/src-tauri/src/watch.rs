//! What the main window shows of a session, folded from the engine's events and the clock: each direction's state,
//! the error that stopped it and the silence hint (`app.py` `on_event`, `_silence_check`, `_overall`).

use mt_core::events::{Direction, Event};
use mt_engine::session::SilenceHint;
use serde::Serialize;

/// A direction's state, as `app.py` names it.
pub const OFF: &str = "off";
pub const STARTING: &str = "starting";
pub const ON: &str = "on";
pub const ERROR: &str = "error";

/// An engine error the window shows: `kind` is `"key"` (the key was refused: the session stops), `"connection"` or
/// `"other"`; `text` is the engine's own message.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub kind: &'static str,
    pub dir: &'static str,
    pub text: String,
}

/// A line for the user (a warning, a routing note); `error` shows it as one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub text: String,
    pub error: bool,
}

pub fn slot(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

pub fn dir_name(dir: Direction) -> &'static str {
    crate::bridge::dir_name(dir)
}

/// Which kind of error an engine message is. The key refused: Soniox's `401`/`403` (as an `error_code` or the
/// handshake's HTTP status) or its words for it.
pub fn classify(text: &str) -> &'static str {
    let lower = text.to_lowercase();
    let code = |c: &str| {
        lower
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w == c)
    };
    if code("401")
        || code("403")
        || ["unauthorized", "unauthenticated", "api key", "api_key"]
            .iter()
            .any(|w| lower.contains(w))
    {
        return "key";
    }
    if [
        "connect",
        "connection",
        "closed",
        "timed out",
        "network",
        "kết nối",
        "received 1",
        "sent 1",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return "connection";
    }
    "other"
}

/// The state the engine's events and the clock build up between two starts.
#[derive(Default)]
pub struct Watch {
    pub state: [&'static str; 2],
    silence: [Option<SilenceHint>; 2],
    /// The silence hint is shown for this direction.
    pub quiet: [bool; 2],
    pub error: Option<Problem>,
    pub note: Option<Note>,
    /// A refused key: the controller stops the whole session at its next tick.
    pub stop_wanted: bool,
}

impl Watch {
    pub fn new() -> Watch {
        Watch {
            state: [OFF, OFF],
            ..Watch::default()
        }
    }

    /// A direction was started (`_start_dir`).
    pub fn starting(&mut self, dir: Direction, now: f64) {
        let i = slot(dir);
        self.state[i] = STARTING;
        self.silence[i] = Some(SilenceHint::start(now));
        self.quiet[i] = false;
    }

    /// A direction was stopped by the app: off, unless an error ended it.
    pub fn stopped(&mut self, dir: Direction) {
        let i = slot(dir);
        if self.state[i] != ERROR {
            self.state[i] = OFF;
        }
        self.silence[i] = None;
        self.quiet[i] = false;
    }

    /// One event of a direction; true when what the window shows changed.
    pub fn event(&mut self, dir: Direction, event: &Event, now: f64) -> bool {
        let i = slot(dir);
        match event {
            Event::Level(level) => {
                let back = self.silence[i]
                    .as_mut()
                    .is_some_and(|s| s.level(*level, now));
                if back || (*level >= mt_engine::session::SILENT_LEVEL && self.quiet[i]) {
                    self.quiet[i] = false;
                    return true;
                }
                false
            }
            Event::Started(_) => {
                self.state[i] = ON;
                self.silence[i].get_or_insert_with(|| SilenceHint::start(now));
                true
            }
            Event::Src(_)
            | Event::Dst(_)
            | Event::Same(_)
            | Event::SrcPartial(_)
            | Event::DstPartial(_)
            | Event::Endpoint
            | Event::Fin
                if self.state[i] == STARTING =>
            {
                self.state[i] = ON;
                true
            }
            // a run stopped or replaced ends before the next one of its direction begins: its `stopped` comes
            // while that one starts, and says nothing of it
            Event::Stopped if self.state[i] == STARTING => false,
            Event::Stopped => {
                self.stopped(dir);
                true
            }
            Event::Error(text) => {
                self.state[i] = ERROR;
                self.silence[i] = None;
                self.quiet[i] = false;
                let kind = classify(text);
                self.stop_wanted |= kind == "key";
                self.error = Some(Problem {
                    kind,
                    dir: dir_name(dir),
                    text: text.clone(),
                });
                true
            }
            Event::Warning(text) => {
                self.note = Some(Note {
                    text: text.clone(),
                    error: false,
                });
                true
            }
            _ => false,
        }
    }

    /// The silence hints due by `now` (`_silence_check`); true when one appeared.
    pub fn tick(&mut self, now: f64) -> bool {
        let mut changed = false;
        for i in 0..2 {
            if self.state[i] != ON {
                continue;
            }
            if let Some(s) = self.silence[i].as_mut()
                && s.due(now)
            {
                self.quiet[i] = true;
                changed = true;
            }
        }
        changed
    }
}
