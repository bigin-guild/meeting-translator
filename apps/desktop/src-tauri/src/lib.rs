//! The desktop app: the `ui/` frontend in a Tauri window, fed the core's events through [`bridge`], by the real
//! engine or by [`replay`] of a JSONL log, both behind the main window's session ([`live`]).

pub mod bridge;
pub mod commands;
pub mod live;
pub mod log;
pub mod options;
pub mod replay;
pub mod runner;
pub mod watch;

use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mt_core::settings::Settings;
use mt_dsp::OwnVoice;
use mt_engine::session::Clock;
use mt_platform::Devices;
use mt_platform::fake::FakeAudio;
use tauri::{Emitter, Manager, RunEvent};

use crate::live::{Deps, LIVE_EVENT, Live, OnLive};
use crate::log::AppLog;
use crate::options::{Mode, Options};
use crate::runner::ReplayRunner;

fn clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || start.elapsed().as_secs_f64())
}

/// The replay touches no device and no setting of the system: fictional devices, the demo's choices.
fn replay_deps(opts: &Options) -> Deps {
    let audio = FakeAudio::new(Devices {
        mic: vec![
            "Micro (Fictional Audio)".into(),
            "CABLE Output (VB-Audio Virtual Cable)".into(),
        ],
        loopback: vec!["Loa (Fictional Audio) [Loopback]".into()],
        out: vec![
            "Loa (Fictional Audio)".into(),
            "CABLE Input (VB-Audio Virtual Cable)".into(),
        ],
    });
    audio.set_running_apps(&["ms-teams.exe"]);
    let mut settings = Settings::default();
    settings.listen.source = "app:ms-teams.exe".into();
    settings.speak.enabled = true;
    settings.speak.mode = "key".into();
    settings.speak.quick_langs = vec!["en".into(), "ja".into(), "ko".into()];
    Deps {
        mode: Mode::Replay.name(),
        audio: Arc::new(audio),
        runner: Box::new(ReplayRunner::new(opts.clone())),
        ops: None,
        own: Arc::new(Mutex::new(OwnVoice::default())),
        key: Arc::new(|| None),
        key_down: Arc::new(|_| false),
        clock: clock(),
        settings,
    }
}

/// The real engine on Windows: WASAPI, the Volume Mixer and the per-app devices, each with the Python app's restore
/// file, and the user's settings as saved.
#[cfg(windows)]
fn real_deps() -> Deps {
    use mt_engine::session::Platform;
    use mt_engine::soniox::client::Server;
    use mt_engine::soniox::tts::TtsServer;
    use mt_platform::process::MEETING_APPS;
    use mt_platform::router::{Flow, MIC_ROUTE_BACKUP, ROUTE_BACKUP};
    use mt_platform::{Hotkeys, Wasapi, WinHotkeys, WinRouter, WinVolume, volume_backup_path};

    let settings_path = mt_core::settings::path();
    let settings = settings_path
        .as_deref()
        .map_or_else(Settings::default, |p| {
            mt_core::settings::load(p).unwrap_or_else(|e| {
                eprintln!("[live] settings not read ({e:?}): defaults");
                Settings::default()
            })
        });
    let beside = |name: &str| settings_path.as_ref().map(|p| p.with_file_name(name));
    let audio = Arc::new(Wasapi);
    let volume: Arc<Mutex<dyn mt_platform::AppVolume>> =
        Arc::new(Mutex::new(WinVolume::new(volume_backup_path())));
    let platform = Platform::new(
        audio.clone(),
        volume.clone(),
        Arc::new(WinVolume::raise_own),
    );
    let meeting: Vec<&str> = MEETING_APPS.iter().map(|(exe, _)| *exe).collect();
    let own = Arc::new(Mutex::new(OwnVoice {
        volume: settings.own_volume,
        auto_level: settings.own_auto_level,
        reduce_room: settings.own_reduce_room,
    }));
    let clock = clock();
    let ops = live::Ops::new(
        platform.clone(),
        volume,
        Box::new(WinRouter::new(beside(ROUTE_BACKUP), Flow::Render, None)),
        Box::new(WinRouter::new(
            beside(MIC_ROUTE_BACKUP),
            Flow::Capture,
            Some(&meeting),
        )),
        audio.clone(),
        own.clone(),
        clock.clone(),
    );
    Deps {
        mode: Mode::Real.name(),
        audio,
        runner: Box::new(runner::SessionRunner::new(
            Server::default(),
            TtsServer::default(),
            platform,
            clock.clone(),
        )),
        ops: Some(ops),
        own,
        key: Arc::new(live::key_from_env),
        key_down: Arc::new(|name| WinHotkeys.key_down(name).unwrap_or(false)),
        clock,
        settings,
    }
}

/// Elsewhere the real engine has no platform yet: the window opens and says what fails.
#[cfg(not(windows))]
fn real_deps() -> Deps {
    use mt_platform::NotSupported;
    Deps {
        mode: Mode::Real.name(),
        audio: Arc::new(NotSupported),
        runner: Box::new(ReplayRunner::new(Options {
            mode: Mode::Real,
            speed: 1.0,
            listen: None,
            speak: None,
            log_dir: None,
        })),
        ops: None,
        own: Arc::default(),
        key: Arc::new(live::key_from_env),
        key_down: Arc::new(|_| false),
        clock: clock(),
        settings: Settings::default(),
    }
}

/// Opens the window and runs until it is closed.
pub fn run(opts: Options) -> ExitCode {
    let built = tauri::Builder::default()
        .setup(move |app| {
            let log = opts.log_dir.as_deref().map(AppLog::new);
            let sink = bridge::sink(app.handle().clone(), log);
            let handle = app.handle().clone();
            let on_status: OnLive = Arc::new(move |status| {
                if let Err(e) = handle.emit(LIVE_EVENT, status) {
                    eprintln!("[bridge] status not sent: {e}");
                }
            });
            let deps = match opts.mode {
                Mode::Replay => replay_deps(&opts),
                Mode::Real => real_deps(),
            };
            let live = Live::new(deps, sink, on_status);
            live.spawn_poll();
            app.manage(live);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::session_status,
            commands::session_config,
            commands::session_devices,
            commands::session_start,
            commands::session_stop,
            commands::session_pause,
            commands::session_dismiss,
            commands::session_set
        ])
        .build(tauri::generate_context!());
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            eprintln!("mt-desktop: {e}");
            return ExitCode::FAILURE;
        }
    };
    app.run(|handle, event| {
        // the app ends: translating stops and the volume and the apps' devices are put back
        if let RunEvent::Exit = event
            && let Some(live) = handle.try_state::<Live>()
        {
            live.shutdown();
        }
    });
    ExitCode::SUCCESS
}
