//! The desktop app: the `ui/` frontend in a Tauri window, fed the core's events through [`bridge`], by the real
//! engine or by [`replay`] of a JSONL log.

pub mod bridge;
pub mod commands;
pub mod log;
pub mod options;
pub mod replay;

use std::process::ExitCode;
use std::sync::Arc;

use tauri::{Emitter, Manager};

use crate::commands::Engine;
use crate::log::AppLog;
use crate::options::Options;

/// Opens the window and runs until it is closed. The real engine's session commands come with the main window's
/// change; until then the real mode only shows its status.
pub fn run(opts: Options) -> ExitCode {
    let built = tauri::Builder::default()
        .setup(move |app| {
            let log = opts.log_dir.as_deref().map(AppLog::new);
            let sink = bridge::sink(app.handle().clone(), log);
            let handle = app.handle().clone();
            let on_status = Arc::new(move |status| {
                if let Err(e) = handle.emit(bridge::STATUS_EVENT, status) {
                    eprintln!("[bridge] status not sent: {e}");
                }
            });
            app.manage(Engine::new(opts.clone(), sink, on_status));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::engine_status,
            commands::replay_start,
            commands::replay_stop
        ])
        .run(tauri::generate_context!());
    match built {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mt-desktop: {e}");
            ExitCode::FAILURE
        }
    }
}
