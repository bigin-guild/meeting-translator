//! The core's events to the webview: one Tauri event, `mt-event`, whose `kind` and `text` are the event's name and
//! payload exactly as the JSONL log writes them (`docs/parity/events.md`).

use std::sync::{Arc, Mutex, PoisonError};

use mt_core::events::{Direction, Event, LogRecord};
use mt_engine::session::OnEvent;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Runtime};

use crate::log::AppLog;

/// The Tauri event every core event travels on.
pub const EVENT: &str = "mt-event";
/// The Tauri event carrying the engine's [`crate::commands::Status`] when it changes on its own.
pub const STATUS_EVENT: &str = "mt-engine";

/// What the webview receives: the direction and track Python passes beside the payload, then the event itself.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Envelope {
    pub dir: &'static str,
    pub kind: &'static str,
    pub track: u64,
    pub text: Value,
}

pub fn dir_name(dir: Direction) -> &'static str {
    match dir {
        Direction::Listen => "listen",
        Direction::Speak => "speak",
    }
}

/// The envelope of an event, or `None` for `audio`, which never reaches the interface.
pub fn envelope(dir: Direction, event: &Event) -> Option<Envelope> {
    let (track, text) = match event {
        Event::Audio { .. } => return None,
        Event::TtsStart { track, text } => (*track, Value::String(text.clone())),
        Event::TtsEnd { track } => (*track, Value::String(String::new())),
        event => {
            // the payload as the log writes it, so numbers keep Python's int or float spelling
            let line = match LogRecord::at(0.0, event.clone()).to_line() {
                Ok(line) => line,
                Err(e) => {
                    eprintln!("[bridge] {} not sent: {e}", event.kind());
                    return None;
                }
            };
            // a non-finite float is written as Python's NaN, which no JSON reader takes back
            match serde_json::from_str::<Value>(&line) {
                Ok(mut v) => (0, v["text"].take()),
                Err(e) => {
                    eprintln!("[bridge] {} not sent: {e}", event.kind());
                    return None;
                }
            }
        }
    };
    Some(Envelope {
        dir: dir_name(dir),
        kind: event.kind(),
        track,
        text,
    })
}

/// Sends one event to the webview.
pub fn forward<R: Runtime>(app: &AppHandle<R>, dir: Direction, event: &Event) {
    if let Some(envelope) = envelope(dir, event)
        && let Err(e) = app.emit(EVENT, envelope)
    {
        eprintln!("[bridge] {} not sent: {e}", event.kind());
    }
}

/// The sink of both engine modes: every event to the log when one is on, then to the webview.
pub fn sink<R: Runtime>(app: AppHandle<R>, log: Option<AppLog>) -> OnEvent {
    let log = log.map(Mutex::new);
    Arc::new(move |dir, event| {
        if let Some(log) = &log {
            log.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .write(dir, &event);
        }
        forward(&app, dir, &event);
    })
}
