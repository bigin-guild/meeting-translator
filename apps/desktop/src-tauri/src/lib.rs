//! The desktop app: the `ui/` frontend in a Tauri window, fed the core's events through [`bridge`], by the real
//! engine or by [`replay`] of a JSONL log, both behind the main window's session ([`live`]).

pub mod bridge;
pub mod cable;
pub mod commands;
pub mod keys;
pub mod lines;
pub mod live;
pub mod log;
pub mod notes;
pub mod options;
pub mod overlay;
pub mod prefs;
pub mod replay;
pub mod runner;
pub mod tray;
pub mod watch;

use std::process::ExitCode;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use mt_core::settings::Settings;
use mt_dsp::OwnVoice;
use mt_engine::session::Clock;
use mt_engine::session::OnEvent;
use mt_platform::fake::{FakeAudio, FakeKeyStore};
use mt_platform::{Devices, KeyStore};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

use crate::cable::Cable;
use crate::keys::{KeyRing, Keys, NetChecker, ReplayChecker, Warn};
use crate::lines::{LINES_EVENT, Lines, ai_for};
use crate::live::{Deps, LIVE_EVENT, Live, OnLive};
use crate::log::AppLog;
use crate::notes::{NOTES_EVENT, Notes, notes_file};
use crate::options::{Mode, Options};
use crate::overlay::{LABELS, Overlays, Surface, WindowSurface};
use crate::prefs::{Prefs, SETTINGS_EVENT};
use crate::runner::ReplayRunner;
use crate::tray::{AppDesk, Tray};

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
fn real_deps(ring: &KeyRing) -> Deps {
    use mt_engine::proxy::Proxies;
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
            Server {
                proxies: Proxies::system(),
                ..Server::default()
            },
            TtsServer {
                proxies: Proxies::system(),
                ..TtsServer::default()
            },
            platform,
            clock.clone(),
        )),
        ops: Some(ops),
        own,
        key: soniox_key(ring),
        key_down: Arc::new(|name| WinHotkeys.key_down(name).unwrap_or(false)),
        clock,
        settings,
    }
}

/// Elsewhere the real engine has no platform yet: the window opens and says what fails.
#[cfg(not(windows))]
fn real_deps(ring: &KeyRing) -> Deps {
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
            first_run: false,
        })),
        ops: None,
        own: Arc::default(),
        key: soniox_key(ring),
        key_down: Arc::new(|_| false),
        clock: clock(),
        settings: Settings::default(),
    }
}

/// The Soniox key a run starts with: the ring's at that moment, so a key saved since is the one used.
fn soniox_key(ring: &KeyRing) -> live::KeySource {
    let ring = ring.clone();
    Arc::new(move || {
        ring.get("SONIOX_API_KEY")
            .map(|k| k.expose().to_string())
            .filter(|k| !k.is_empty())
    })
}

/// The fictional key the replay has saved unless it plays the first run.
const REPLAY_SONIOX_KEY: &str = "replay-soniox-key";

/// The key commands' state: the replay's fake store and checker, or the user's store and the services.
fn keys_for(opts: &Options, ai: &lines::Ai) -> Keys {
    let warn: Warn = Arc::new(|line: &str| eprintln!("{line}"));
    match opts.mode {
        Mode::Replay => {
            let store = FakeKeyStore::new();
            if !opts.first_run {
                let _ = store.put("SONIOX_API_KEY", REPLAY_SONIOX_KEY);
            }
            let ring = KeyRing::from_env(|n| store.get(n).ok().flatten());
            Keys::new(
                Arc::new(store),
                Arc::new(ReplayChecker),
                ring,
                opts.first_run,
                warn,
            )
        }
        Mode::Real => {
            // filled by `start_up` before the app began (main.rs)
            let ring = KeyRing::from_env(|n| std::env::var(n).ok());
            let first_run = ring.get("SONIOX_API_KEY").is_none();
            Keys::new(
                real_store(),
                Arc::new(NetChecker(ai.clone())),
                ring,
                first_run,
                warn,
            )
        }
    }
}

/// The user's secret store: Windows Credential Manager, as the Python app's `keyring`.
#[cfg(windows)]
pub fn real_store() -> Arc<dyn KeyStore> {
    Arc::new(mt_platform::WinKeyStore)
}

#[cfg(not(windows))]
pub fn real_store() -> Arc<dyn KeyStore> {
    Arc::new(mt_platform::NotSupported)
}

/// Where the settings window tries a new hotkey: Windows' in the real engine, none in the replay.
fn trial_hotkeys(mode: Mode) -> Option<Arc<dyn mt_platform::Hotkeys>> {
    #[cfg(windows)]
    if mode == Mode::Real {
        return Some(Arc::new(mt_platform::WinHotkeys));
    }
    let _ = mode;
    None
}

/// Opens the window and runs until it is closed.
pub fn run(opts: Options) -> ExitCode {
    let built = tauri::Builder::default()
        // first: a second launch only brings this one's window forward, before it makes anything
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(tray) = app.try_state::<Tray>() {
                let tray = tray.inner().clone();
                std::thread::spawn(move || tray.second_instance());
            }
        }))
        .setup(move |app| {
            let log = opts.log_dir.as_deref().map(AppLog::new);
            let handle = app.handle().clone();
            // the tray follows the session and the settings; made once the parts it reads are
            let tray_cell: Arc<OnceLock<Tray>> = Arc::default();
            let told = tray_cell.clone();
            let on_status: OnLive = Arc::new(move |status| {
                if let Err(e) = handle.emit(LIVE_EVENT, status) {
                    eprintln!("[bridge] status not sent: {e}");
                }
                if let Some(tray) = told.get() {
                    tray.refresh();
                }
            });
            // the keys first: the session and the AI read them from the ring
            let mut ai = ai_for(opts.mode);
            let keys = keys_for(&opts, &ai);
            if opts.mode == Mode::Real {
                ai.env = keys.ring().env_over(ai.env.clone());
            }
            let deps = match opts.mode {
                Mode::Replay => replay_deps(&opts),
                Mode::Real => real_deps(&keys.ring()),
            };
            app.manage(Cable(deps.audio.clone()));
            app.manage(keys);
            // the main window's state first: its first commands come as soon as it loads
            let overlays: Arc<OnceLock<Overlays>> = Arc::default();
            let lines: Arc<OnceLock<Lines>> = Arc::default();
            let forward = bridge::sink(app.handle().clone(), log);
            let (fed, written) = (overlays.clone(), lines.clone());
            let sink: OnEvent = Arc::new(move |dir, event| {
                if let Some(o) = fed.get() {
                    o.feed(dir, &event);
                }
                if let Some(l) = written.get() {
                    l.feed(dir, &event);
                }
                forward(dir, event);
            });
            let (settings, clock) = (deps.settings.clone(), deps.clock.clone());
            let live = Live::new(deps, sink, on_status);
            live.set_ai(ai.clone());
            let handle = app.handle().clone();
            app.manage(Notes::open(
                notes_file(opts.mode),
                ai.clone(),
                Arc::new(move |saved| {
                    if let Err(e) = handle.emit(NOTES_EVENT, saved) {
                        eprintln!("[notes] save state not sent: {e}");
                    }
                }),
            ));
            let handle = app.handle().clone();
            let made = Lines::new(
                live.clone(),
                clock.clone(),
                ai,
                Arc::new(move |update| {
                    if let Err(e) = handle.emit(LINES_EVENT, update) {
                        eprintln!("[lines] update not sent: {e}");
                    }
                }),
            );
            made.spawn_tick();
            lines.get_or_init(|| made.clone());
            app.manage(made);
            live.spawn_poll();
            app.manage(live);
            let mut surfaces: Vec<Arc<dyn Surface>> = Vec::new();
            // made here, after the main window's state: three webviews loading at once delay the setup
            for label in LABELS {
                let config = app
                    .config()
                    .app
                    .windows
                    .iter()
                    .find(|w| w.label == label)
                    .ok_or_else(|| format!("no window {label} in tauri.conf.json"))?
                    .clone();
                let window =
                    tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?.build()?;
                surfaces.push(Arc::new(WindowSurface::new(window)));
            }
            let surfaces: [Arc<dyn Surface>; 2] = [surfaces.remove(0), surfaces.remove(0)];
            // the replay never writes the user's settings, nor a run that did not read them (`real_deps`)
            let settings_path = match opts.mode {
                Mode::Real if cfg!(windows) => mt_core::settings::path(),
                _ => None,
            };
            let made = Overlays::new(&settings, settings_path.clone(), surfaces, clock);
            made.spawn_tick();
            overlays.get_or_init(|| made.clone());
            app.manage(made.clone());
            let handle = app.handle().clone();
            let told = tray_cell.clone();
            let prefs = Prefs::new(
                settings_path,
                app.state::<Live>().inner().clone(),
                made.clone(),
                trial_hotkeys(opts.mode),
                Arc::new(move || {
                    if let Err(e) = handle.emit(SETTINGS_EVENT, ()) {
                        eprintln!("[settings] change not sent: {e}");
                    }
                    if let Some(tray) = told.get() {
                        tray.refresh();
                    }
                }),
            );
            app.manage(prefs.clone());
            let desk = Arc::new(AppDesk::new(app.handle().clone()));
            let tray = Tray::new(
                app.state::<Live>().inner().clone(),
                made,
                prefs,
                desk.clone(),
            );
            // a tray that cannot be made leaves the app usable: closing the window then quits
            let has_tray = desk
                .make_tray(&tray)
                .inspect_err(|e| eprintln!("[tray] no tray icon: {e}"))
                .is_ok();
            tray.set_has_tray(has_tray);
            tray_cell.get_or_init(|| tray.clone());
            app.manage(tray.clone());
            tray.start();
            Ok(())
        })
        .invoke_handler(commands::handler())
        .on_window_event(|window, event| {
            let tray = || {
                window
                    .app_handle()
                    .try_state::<Tray>()
                    .map(|t| t.inner().clone())
            };
            if window.label() == "main" {
                match event {
                    // the overlays are hidden windows: they must not keep the app running
                    WindowEvent::Destroyed => window.app_handle().exit(0),
                    WindowEvent::CloseRequested { api, .. } => {
                        if tray().is_some_and(|t| t.close_main()) {
                            api.prevent_close();
                        }
                    }
                    // minimized: the compact bar instead, made off the event loop's thread
                    WindowEvent::Resized(_) if window.is_minimized().unwrap_or(false) => {
                        if let Some(t) = tray() {
                            std::thread::spawn(move || t.minimized());
                        }
                    }
                    _ => {}
                }
            }
            // Alt+F4 on the bar: back to the full window, never a bar gone with no way to it
            if window.label() == "compact"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                if let Some(t) = tray() {
                    std::thread::spawn(move || t.leave_compact());
                }
            }
            // closed, the transcript window is only hidden: its lines and what is being read stay
            if window.label() == "transcript"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                if let Err(e) = window.hide() {
                    eprintln!("[lines] window not hidden: {e}");
                }
            }
            // closed, the notes window is only hidden, what was typed written first (`NotesWindow.hide`)
            if window.label() == "notes"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                if let Some(notes) = window.app_handle().try_state::<Notes>() {
                    notes.flush();
                }
                if let Err(e) = window.hide() {
                    eprintln!("[notes] window not hidden: {e}");
                }
            }
            // Alt+F4 on a focused overlay in edit mode must not take its captions away for the session
            if let WindowEvent::CloseRequested { api, .. } = event
                && LABELS.contains(&window.label())
            {
                api.prevent_close();
            }
        })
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
        if let RunEvent::Exit = event {
            if let Some(overlays) = handle.try_state::<Overlays>() {
                overlays.close();
            }
            if let Some(lines) = handle.try_state::<Lines>() {
                lines.close();
            }
            if let Some(notes) = handle.try_state::<Notes>() {
                notes.flush();
            }
            if let Some(live) = handle.try_state::<Live>() {
                live.shutdown();
            }
        }
    });
    ExitCode::SUCCESS
}
