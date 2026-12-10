//! The tray icon, the compact bar, closing to the tray and the second launch (`mt/tray.py`; `app.py` `CompactBar`,
//! `_tray_update`, `enter_compact`, `leave_compact`, `show_window`, `go_background`, `close_window`, `quit`), over a
//! [`Desk`]: the app's windows and tray icon ([`AppDesk`]) or a test's fake.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

use mt_core::events::Direction;
use mt_core::settings::{self, Settings};
use serde_json::Value;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow};

use crate::live::{Change, Live, LiveStatus};
use crate::overlay::{Geo, Overlays};
use crate::prefs::Prefs;

const APP: &str = "Meeting Translator";
/// The bar's distance from the screen's edges at its first place (`CompactBar.MARGIN`), logical pixels.
const EDGE: f64 = 12.0;
/// The bar before the webview measured it: the approved running bar, logical pixels.
const BAR: (f64, f64) = (660.0, 48.0);
/// The see-through room around the bar in its window, for its shadow (`ui/src/App.tsx` `CompactApp`); logical pixels.
const SHADOW: f64 = 24.0;
/// The tray icon's size in pixels.
pub const ICON: u32 = 32;
/// The Tauri event carrying an error for the main window to show (a start refused from the tray or the bar).
pub const NOTE_EVENT: &str = "mt-note";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The tray icon's colour (`app.py` `_overall`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayState {
    Off,
    Starting,
    On,
    Error,
    Paused,
}

impl TrayState {
    pub fn of(s: &LiveStatus) -> TrayState {
        if s.paused {
            TrayState::Paused
        } else if s.listen == crate::watch::ERROR || s.speak == crate::watch::ERROR {
            TrayState::Error
        } else if !s.active {
            TrayState::Off
        } else if s.listen == crate::watch::STARTING || s.speak == crate::watch::STARTING {
            TrayState::Starting
        } else {
            TrayState::On
        }
    }

    /// `mt/tray.py` `COLORS`.
    pub fn color(self) -> [u8; 3] {
        match self {
            TrayState::Off => [140, 146, 156],
            TrayState::On => [46, 157, 74],
            TrayState::Starting => [214, 160, 20],
            TrayState::Error => [211, 51, 51],
            TrayState::Paused => [59, 130, 246],
        }
    }

    pub fn tooltip(self) -> String {
        let tip = match self {
            TrayState::Off => "đang tắt",
            TrayState::On => "đang dịch",
            TrayState::Starting => "đang kết nối",
            TrayState::Error => "có lỗi",
            TrayState::Paused => "tạm dừng",
        };
        format!("{APP}: {tip}")
    }
}

/// The colour drawn at a point of the 64-unit grid, painted shape over shape as `icon_image` draws them.
fn paint(state: TrayState, small: bool, x: f64, y: f64) -> [f64; 4] {
    let [r, g, b] = state.color().map(f64::from);
    let tile = [r, g, b, 255.0];
    let over = |under: [f64; 4], top: [f64; 4]| {
        let a = top[3] / 255.0;
        let mix = |i: usize| top[i] * a + under[i] * (1.0 - a);
        [mix(0), mix(1), mix(2), 255.0f64.max(under[3])]
    };
    let in_ellipse =
        |cx: f64, cy: f64, a: f64, b: f64| ((x - cx) / a).powi(2) + ((y - cy) / b).powi(2) <= 1.0;
    // the rounded tile (2, 2, 62, 62), radius 13
    let (lo, hi, rad) = (2.0, 62.0, 13.0);
    if !(lo..=hi).contains(&x) || !(lo..=hi).contains(&y) {
        return [0.0; 4];
    }
    let cx = x.clamp(lo + rad, hi - rad);
    let cy = y.clamp(lo + rad, hi - rad);
    if (x - cx).powi(2) + (y - cy).powi(2) > rad * rad {
        return [0.0; 4];
    }
    let mut px = tile;
    // head circle and shoulders (the top half of an ellipse, flat at y 52); `gap` first draws a halo of the tile
    let mut person =
        |cx: f64, head_y: f64, r: f64, body_w: f64, body_top: f64, fill: [f64; 4], gap: f64| {
            let bw = body_w / 2.0;
            let body_b = 52.0 - body_top;
            if gap > 0.0
                && (in_ellipse(cx, head_y, r + gap, r + gap)
                    || (y <= 52.0 && in_ellipse(cx, 52.0, bw + gap, body_b + gap)))
            {
                px = tile;
            }
            if in_ellipse(cx, head_y, r, r) || (y <= 52.0 && in_ellipse(cx, 52.0, bw, body_b)) {
                px = over(px, fill);
            }
        };
    let white = [255.0; 4];
    if !small {
        let side = [255.0, 255.0, 255.0, 190.0];
        person(16.0, 25.0, 6.0, 22.0, 37.0, side, 0.0);
        person(48.0, 25.0, 6.0, 22.0, 37.0, side, 0.0);
        person(32.0, 22.0, 8.0, 28.0, 35.0, white, 3.0);
    } else {
        person(32.0, 20.0, 10.0, 36.0, 34.0, white, 0.0);
    }
    px
}

/// The tray icon of `state`, `size` pixels square, RGBA (`mt/tray.py` `icon_image`, supersampled 4×).
pub fn icon_rgba(state: TrayState, size: u32) -> Vec<u8> {
    const SS: u32 = 4;
    let small = size <= 20;
    let unit = 64.0 / f64::from(size);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut sum = [0.0f64; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (f64::from(px) + (f64::from(sx) + 0.5) / f64::from(SS)) * unit;
                    let y = (f64::from(py) + (f64::from(sy) + 0.5) / f64::from(SS)) * unit;
                    let c = paint(state, small, x, y);
                    for i in 0..3 {
                        sum[i] += c[i] * c[3];
                    }
                    sum[3] += c[3];
                }
            }
            let n = f64::from(SS * SS);
            let alpha = sum[3] / n;
            for v in &sum[..3] {
                let c = if sum[3] > 0.0 { v / sum[3] } else { 0.0 };
                out.push(c.round().clamp(0.0, 255.0) as u8);
            }
            out.push(alpha.round().clamp(0.0, 255.0) as u8);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Plain,
    Check,
    Separator,
}

/// One line of the tray menu as it should read now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: &'static str,
    pub text: String,
    pub kind: ItemKind,
    pub enabled: bool,
    pub checked: bool,
}

fn plain(id: &'static str, text: &str, enabled: bool) -> Item {
    Item {
        id,
        text: text.into(),
        kind: ItemKind::Plain,
        enabled,
        checked: false,
    }
}

fn check(id: &'static str, text: &str, checked: bool) -> Item {
    Item {
        id,
        text: text.into(),
        kind: ItemKind::Check,
        enabled: true,
        checked,
    }
}

fn separator(id: &'static str) -> Item {
    Item {
        id,
        text: String::new(),
        kind: ItemKind::Separator,
        enabled: true,
        checked: false,
    }
}

/// `mt/tray.py`'s menu.
fn menu_items(s: &LiveStatus, cfg: &Settings, captions: bool, editing: bool) -> Vec<Item> {
    let running = s.active || s.paused;
    vec![
        plain("show", "Hiện cửa sổ", true),
        plain("compact", "Thu gọn (thanh nổi)", true),
        plain(
            "run",
            if running {
                "Dừng dịch"
            } else {
                "Bắt đầu dịch"
            },
            true,
        ),
        plain(
            "pause",
            if s.paused {
                "Tiếp tục dịch"
            } else {
                "Tạm dừng"
            },
            running,
        ),
        separator("-1"),
        check(
            "real_voice",
            "Dùng giọng thật (không dịch lời tôi)",
            cfg.speak.mode == "real",
        ),
        check("captions", "Phụ đề", captions),
        check("edit", "Chỉnh vị trí phụ đề", editing),
        plain("live_transcript", "Transcript trực tiếp", true),
        plain("notes", "Ghi chú", true),
        separator("-2"),
        // the replay writes no minutes, and its folder is the user's own
        plain(
            "transcripts",
            "Mở thư mục biên bản",
            s.mode != crate::options::Mode::Replay.name(),
        ),
        plain("quit", "Thoát", true),
    ]
}

/// What the app's windows and tray icon do when asked. Calls come from any thread and must not wait for the event
/// loop's thread (the app's exit joins threads that call them on it).
pub trait Desk: Send + Sync {
    /// The primary screen's width and height in physical pixels, and its scale factor.
    fn screen(&self) -> (i64, i64, f64);
    /// Not minimized, shown, focused.
    fn show_main(&self);
    fn hide_main(&self);
    /// The bar's box at `geo` (physical pixels; its window adds the shadow's room), shown on top.
    fn show_compact(&self, geo: Geo);
    /// The bar already shown comes to the front.
    fn front_compact(&self);
    fn place_compact(&self, geo: Geo);
    /// Where the bar's box is now; `None` when it is not shown.
    fn compact_geo(&self) -> Option<Geo>;
    fn compact_shown(&self) -> bool;
    fn hide_compact(&self);
    fn tray(&self, state: TrayState, items: &[Item]);
    /// An error the main window shows (a start refused from the tray or the bar).
    fn note(&self, text: &str);
    /// The live transcript window, made the first time, shown and in front.
    fn show_transcript(&self);
    /// The notes window, made the first time, shown and in front.
    fn show_notes(&self);
    fn open_folder(&self, path: &Path);
    fn exit(&self);
}

#[derive(Default)]
struct Inner {
    /// What the tray shows now: set again only when it changes.
    shown: Option<(TrayState, Vec<Item>)>,
    /// The bar's size in physical pixels, as the webview measured it.
    size: Option<(i64, i64)>,
}

struct Shared {
    live: Live,
    overlays: Overlays,
    prefs: Prefs,
    desk: Arc<dyn Desk>,
    has_tray: AtomicBool,
    quitting: AtomicBool,
    inner: Mutex<Inner>,
    /// One move between the window and the bar at a time. Its window calls may wait for the event loop's thread, so
    /// that thread takes it only in `start`, before the loop runs.
    moving: Mutex<()>,
}

/// The tray and the compact bar's controller; every call may come from any thread.
#[derive(Clone)]
pub struct Tray(Arc<Shared>);

/// Where the bar goes: the place saved, else the top right (`place_default`), kept on the screen.
fn place(saved: (i64, i64), size: (i64, i64), screen: (i64, i64, f64)) -> (i64, i64) {
    let (sw, sh, scale) = screen;
    let edge = (EDGE * scale).round() as i64;
    let x = if saved.0 >= 0 {
        saved.0
    } else {
        sw - size.0 - edge
    };
    let y = if saved.1 >= 0 { saved.1 } else { edge };
    (x.min(sw - size.0).max(0), y.min(sh - size.1).max(0))
}

impl Tray {
    pub fn new(live: Live, overlays: Overlays, prefs: Prefs, desk: Arc<dyn Desk>) -> Tray {
        Tray(Arc::new(Shared {
            live,
            overlays,
            prefs,
            desk,
            has_tray: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            inner: Mutex::default(),
            moving: Mutex::default(),
        }))
    }

    /// The tray icon was made: closing the window can hide it there.
    pub fn set_has_tray(&self, on: bool) {
        self.0.has_tray.store(on, Ordering::SeqCst);
    }

    /// At launch: the tray drawn, and the bar instead of the window when the app was left as the bar.
    pub fn start(&self) {
        if self.0.live.settings().compact {
            self.enter_compact();
        }
        self.refresh();
    }

    fn captions_shown(&self) -> bool {
        [Direction::Listen, Direction::Speak]
            .iter()
            .any(|d| self.0.overlays.config(*d).visible)
    }

    /// The tray icon and menu from the session and the settings now; nothing is set when nothing changed.
    pub fn refresh(&self) {
        if !self.0.has_tray.load(Ordering::SeqCst) {
            return;
        }
        // read under the lock: a refresh that read earlier can never set its older view after a newer one
        let mut inner = lock(&self.0.inner);
        let status = self.0.live.status();
        let state = TrayState::of(&status);
        let items = menu_items(
            &status,
            &self.0.live.settings(),
            self.captions_shown(),
            self.0.overlays.editing(),
        );
        if inner.shown.as_ref() == Some(&(state, items.clone())) {
            return;
        }
        self.0.desk.tray(state, &items);
        inner.shown = Some((state, items));
    }

    /// A menu item was picked (`mt/tray.py` actions).
    pub fn menu(&self, id: &str) {
        let done = match id {
            "show" => {
                self.show_window();
                Ok(())
            }
            "compact" => {
                self.enter_compact();
                Ok(())
            }
            "run" => self.toggle_run(),
            "pause" => self.0.live.pause().map(drop),
            "real_voice" => self.toggle_real_voice(),
            "captions" => self.toggle_captions(),
            "edit" => self.0.overlays.edit(!self.0.overlays.editing()),
            "transcripts" => {
                self.open_transcripts();
                Ok(())
            }
            "live_transcript" => {
                self.0.desk.show_transcript();
                Ok(())
            }
            "notes" => {
                self.0.desk.show_notes();
                Ok(())
            }
            "quit" => {
                self.quit();
                Ok(())
            }
            _ => Ok(()),
        };
        // the menu has no place for an error: the main window shows it
        if let Err(e) = done {
            self.0.desk.note(&e);
            self.show_window();
        }
        // the menu ticked or unticked the item clicked itself: every item is set again, whatever changed
        lock(&self.0.inner).shown = None;
        self.refresh();
    }

    /// `toggle_run`: Start, or Stop for good (paused too).
    fn toggle_run(&self) -> Result<(), String> {
        let s = self.0.live.status();
        if s.active || s.paused {
            self.0.live.stop();
            Ok(())
        } else {
            self.0.live.start().map(drop)
        }
    }

    /// Start or Pause pressed on the bar (`"start"`, `"pause"`); refused: the main window in its place, saying why.
    pub fn from_bar(&self, what: &str) -> Result<LiveStatus, String> {
        let done = match what {
            "start" => self.0.live.start(),
            "pause" => self.0.live.pause(),
            _ => Err(format!("Không làm được “{what}”.")),
        };
        if let Err(e) = &done {
            self.refused_on_bar(e);
        }
        done
    }

    /// Something pressed on the bar was refused: the main window in its place, saying why.
    pub fn refused_on_bar(&self, why: &str) {
        self.0.desk.note(why);
        self.leave_compact();
    }

    /// `toggle_real_voice`: your own voice, or back to the translating mode used before; saved like the card's.
    fn toggle_real_voice(&self) -> Result<(), String> {
        let speak = self.0.live.settings().speak;
        let mode = if speak.mode == "real" {
            speak.last_mode
        } else {
            "real".into()
        };
        let change = Change {
            dir: "speak".into(),
            key: "mode".into(),
            value: Value::String(mode),
        };
        self.0
            .live
            .set(&change)
            .and_then(|_| self.0.prefs.card_changed(&change))
            .map(drop)
    }

    /// `toggle_captions`: both caption boxes hidden, or both shown.
    pub fn toggle_captions(&self) -> Result<(), String> {
        let show = !self.captions_shown();
        let mut done = Ok(());
        for dir in [Direction::Listen, Direction::Speak] {
            let r = self.0.overlays.configure(dir, |o| o.visible = show);
            done = done.and(r);
        }
        self.refresh();
        done
    }

    fn open_transcripts(&self) {
        if self.0.live.status().mode == crate::options::Mode::Replay.name() {
            return;
        }
        let Some(folder) = settings::transcript_dir(&self.0.live.settings()) else {
            eprintln!("[tray] no folder for the minutes");
            return;
        };
        match std::fs::create_dir_all(&folder) {
            Ok(()) => self.0.desk.open_folder(&folder),
            Err(e) => eprintln!("[tray] {}: {e}", folder.display()),
        }
    }

    /// Saves app-wide keys the webview may not change itself.
    fn keep(&self, names: &[&str], change: impl FnOnce(&mut Settings)) {
        if let Err(e) = self.0.prefs.keep(names, change) {
            eprintln!("[tray] {e}");
        }
    }

    fn moving(&self) -> MutexGuard<'_, ()> {
        lock(&self.0.moving)
    }

    /// The bar in place of the main window (`enter_compact`).
    pub fn enter_compact(&self) {
        let _one = self.moving();
        if self.0.desk.compact_shown() {
            self.0.desk.front_compact();
            return;
        }
        self.keep(&["compact"], |s| s.compact = true);
        let screen = self.0.desk.screen();
        let size = self.size(screen.2);
        let cfg = self.0.live.settings();
        let (x, y) = place((cfg.compact_x, cfg.compact_y), size, screen);
        self.0.desk.hide_main();
        self.0.desk.show_compact((x, y, size.0, size.1));
    }

    fn size(&self, scale: f64) -> (i64, i64) {
        lock(&self.0.inner).size.unwrap_or_else(|| {
            (
                (BAR.0 * scale).round() as i64,
                (BAR.1 * scale).round() as i64,
            )
        })
    }

    /// Where the bar was dragged to, saved while it is shown.
    fn keep_place(&self) {
        if let Some((x, y, _, _)) = self.0.desk.compact_geo() {
            let cfg = self.0.live.settings();
            if (x, y) != (cfg.compact_x, cfg.compact_y) {
                self.keep(&["compact_x", "compact_y"], |s| {
                    s.compact_x = x;
                    s.compact_y = y;
                });
            }
        }
    }

    /// The full window in place of the bar (`leave_compact`).
    pub fn leave_compact(&self) {
        let _one = self.moving();
        self.leave();
    }

    fn leave(&self) {
        self.keep_place();
        self.keep(&["compact"], |s| s.compact = false);
        self.0.desk.hide_compact();
        self.0.desk.show_main();
    }

    /// `show_window`: the full window, the bar put away.
    pub fn show_window(&self) {
        let _one = self.moving();
        if self.0.desk.compact_shown() || self.0.live.settings().compact {
            self.leave();
        } else {
            self.0.desk.show_main();
        }
    }

    /// The main window was minimized: the bar instead of the taskbar (`_on_unmap`).
    pub fn minimized(&self) {
        self.enter_compact();
    }

    /// The bar measured itself (CSS pixels): its window fits it, around the same centre, on the screen.
    pub fn fit(&self, width: f64, height: f64) {
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            return;
        }
        let _one = self.moving();
        let (sw, sh, scale) = self.0.desk.screen();
        let w = ((width.min(1e5) * scale).round() as i64).clamp(1, sw.max(1));
        let h = ((height.min(1e5) * scale).round() as i64).clamp(1, sh.max(1));
        lock(&self.0.inner).size = Some((w, h));
        if let Some((x, y, old_w, _)) = self.0.desk.compact_geo() {
            let x = x + (old_w - w) / 2;
            let (x, y) = place((x.max(0), y.max(0)), (w, h), (sw, sh, scale));
            self.0.desk.place_compact((x, y, w, h));
        }
    }

    /// The main window's close (`close_window`): hidden in the tray, translating goes on; `false`: let it close (the
    /// setting is off, or there is no tray to come back from).
    pub fn close_main(&self) -> bool {
        if !(self.0.has_tray.load(Ordering::SeqCst) && self.0.live.settings().close_to_tray) {
            return false;
        }
        self.keep_place();
        self.0.desk.hide_compact();
        self.0.desk.hide_main();
        true
    }

    /// The app was launched again: the window in use comes to the front.
    pub fn second_instance(&self) {
        if self.0.desk.compact_shown() {
            self.0.desk.front_compact();
        } else {
            self.0.desk.show_main();
        }
    }

    /// Thoát (`quit`): the bar's place saved, the overlays stopped, translating stopped and the system put back,
    /// then the app ends; once.
    pub fn quit(&self) {
        if self.0.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        self.keep_place();
        self.0.overlays.close();
        self.0.live.shutdown();
        self.0.desk.exit();
    }
}

struct Handles<R: Runtime> {
    icon: TrayIcon<R>,
    items: Vec<(&'static str, MenuItemKind<R>)>,
}

/// The app's own windows and tray icon.
pub struct AppDesk<R: Runtime> {
    app: AppHandle<R>,
    tray: OnceLock<Handles<R>>,
}

fn check_err<T>(what: &str, r: tauri::Result<T>) {
    if let Err(e) = r {
        eprintln!("[tray] {what}: {e}");
    }
}

fn image(state: TrayState) -> Image<'static> {
    Image::new_owned(icon_rgba(state, ICON), ICON, ICON)
}

impl<R: Runtime> AppDesk<R> {
    pub fn new(app: AppHandle<R>) -> AppDesk<R> {
        AppDesk {
            app,
            tray: OnceLock::new(),
        }
    }

    /// The tray icon with its menu; its picks go to `tray` on a thread of their own, off the event loop.
    pub fn make_tray(&self, tray: &Tray) -> tauri::Result<()> {
        let app = &self.app;
        let status = tray.0.live.status();
        let items = menu_items(&status, &tray.0.live.settings(), true, false);
        let mut made: Vec<(&'static str, MenuItemKind<R>)> = Vec::new();
        for item in &items {
            let kind = match item.kind {
                ItemKind::Separator => {
                    MenuItemKind::Predefined(PredefinedMenuItem::separator(app)?)
                }
                ItemKind::Plain => MenuItemKind::MenuItem(MenuItem::with_id(
                    app,
                    item.id,
                    &item.text,
                    item.enabled,
                    None::<&str>,
                )?),
                ItemKind::Check => MenuItemKind::Check(CheckMenuItem::with_id(
                    app,
                    item.id,
                    &item.text,
                    item.enabled,
                    item.checked,
                    None::<&str>,
                )?),
            };
            made.push((item.id, kind));
        }
        let refs: Vec<&dyn IsMenuItem<R>> =
            made.iter().map(|(_, k)| k as &dyn IsMenuItem<R>).collect();
        let menu = Menu::with_items(app, &refs)?;
        let picked = tray.clone();
        let clicked = tray.clone();
        let icon = TrayIconBuilder::with_id("main")
            .icon(image(TrayState::of(&status)))
            .tooltip(TrayState::of(&status).tooltip())
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(move |_, event| {
                let (tray, id) = (picked.clone(), event.id().0.clone());
                thread::spawn(move || tray.menu(&id));
            })
            .on_tray_icon_event(move |_, event| {
                // a left click is the menu's first item, as in pystray
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let tray = clicked.clone();
                    thread::spawn(move || tray.show_window());
                }
            })
            .build(app)?;
        let _ = self.tray.set(Handles { icon, items: made });
        Ok(())
    }

    fn main(&self) -> Option<WebviewWindow<R>> {
        self.app.get_webview_window("main")
    }

    fn compact(&self) -> Option<WebviewWindow<R>> {
        self.app.get_webview_window("compact")
    }

    /// The bar's window, made the first time.
    fn compact_or_made(&self) -> Option<WebviewWindow<R>> {
        if let Some(w) = self.compact() {
            return Some(w);
        }
        let config = self
            .app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == "compact")?
            .clone();
        tauri::WebviewWindowBuilder::from_config(&self.app, &config)
            .and_then(|b| b.build())
            .inspect_err(|e| eprintln!("[tray] no compact bar: {e}"))
            .ok()
    }

    fn room(w: &WebviewWindow<R>) -> i64 {
        (SHADOW * w.scale_factor().unwrap_or(1.0)).round() as i64
    }
}

impl<R: Runtime> Desk for AppDesk<R> {
    fn screen(&self) -> (i64, i64, f64) {
        let monitor = self.main().and_then(|w| w.primary_monitor().ok().flatten());
        let (w, h, primary) = match monitor {
            Some(m) => (
                i64::from(m.size().width),
                i64::from(m.size().height),
                m.scale_factor(),
            ),
            None => (1920, 1080, 1.0),
        };
        // the bar measures itself in its own monitor's pixels, wherever it was dragged
        let scale = self
            .compact()
            .and_then(|c| c.scale_factor().ok())
            .unwrap_or(primary);
        (w, h, scale)
    }

    fn show_main(&self) {
        if let Some(w) = self.main() {
            check_err("not unminimized", w.unminimize());
            check_err("not shown", w.show());
            check_err("not focused", w.set_focus());
        }
    }

    fn hide_main(&self) {
        if let Some(w) = self.main() {
            check_err("not hidden", w.hide());
        }
    }

    fn show_compact(&self, geo: Geo) {
        if let Some(w) = self.compact_or_made() {
            self.place_compact(geo);
            check_err("bar not shown", w.show());
            check_err("bar not on top", w.set_always_on_top(true));
        }
    }

    fn front_compact(&self) {
        if let Some(w) = self.compact() {
            check_err("bar not shown", w.show());
            check_err("bar not focused", w.set_focus());
        }
    }

    fn place_compact(&self, (x, y, width, height): Geo) {
        let Some(w) = self.compact() else { return };
        let m = Self::room(&w);
        let at = |v: i64| i32::try_from(v.saturating_sub(m)).unwrap_or(0);
        let size = |v: i64| u32::try_from(v.saturating_add(2 * m).max(1)).unwrap_or(u32::MAX);
        check_err(
            "bar not moved",
            w.set_position(PhysicalPosition::new(at(x), at(y))),
        );
        check_err(
            "bar not resized",
            w.set_size(PhysicalSize::new(size(width), size(height))),
        );
    }

    fn compact_geo(&self) -> Option<Geo> {
        let w = self.compact()?;
        if !w.is_visible().ok()? {
            return None;
        }
        let m = Self::room(&w);
        let at = w.outer_position().ok()?;
        let size = w.outer_size().ok()?;
        Some((
            i64::from(at.x) + m,
            i64::from(at.y) + m,
            i64::from(size.width) - 2 * m,
            i64::from(size.height) - 2 * m,
        ))
    }

    fn compact_shown(&self) -> bool {
        self.compact()
            .is_some_and(|w| w.is_visible().unwrap_or(false))
    }

    fn hide_compact(&self) {
        if let Some(w) = self.compact() {
            check_err("bar not hidden", w.hide());
        }
    }

    fn tray(&self, state: TrayState, items: &[Item]) {
        let Some(handles) = self.tray.get() else {
            return;
        };
        let (icon, made) = (handles.icon.clone(), handles.items.clone());
        let items = items.to_vec();
        // on the event loop's thread, without waiting for it
        let sent = self.app.run_on_main_thread(move || {
            check_err("icon not set", icon.set_icon(Some(image(state))));
            check_err("tooltip not set", icon.set_tooltip(Some(state.tooltip())));
            for item in &items {
                match made.iter().find(|(id, _)| *id == item.id).map(|(_, k)| k) {
                    Some(MenuItemKind::MenuItem(m)) => {
                        check_err("item not set", m.set_text(&item.text));
                        check_err("item not set", m.set_enabled(item.enabled));
                    }
                    Some(MenuItemKind::Check(m)) => {
                        check_err("item not set", m.set_enabled(item.enabled));
                        check_err("item not set", m.set_checked(item.checked));
                    }
                    _ => {}
                }
            }
        });
        check_err("tray not updated", sent);
    }

    fn note(&self, text: &str) {
        check_err(
            "note not sent",
            self.app.emit_to("main", NOTE_EVENT, text.to_string()),
        );
    }

    fn show_transcript(&self) {
        if let Err(e) = crate::commands::show_window(&self.app, "transcript") {
            eprintln!("[tray] transcript not shown: {e}");
        }
    }

    fn show_notes(&self) {
        if let Err(e) = crate::commands::show_window(&self.app, "notes") {
            eprintln!("[tray] notes not shown: {e}");
        }
    }

    fn open_folder(&self, path: &Path) {
        #[cfg(windows)]
        if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
            eprintln!("[tray] {}: {e}", path.display());
        }
        #[cfg(not(windows))]
        eprintln!("[tray] cannot open {} here", path.display());
    }

    fn exit(&self) {
        self.app.exit(0);
    }
}
