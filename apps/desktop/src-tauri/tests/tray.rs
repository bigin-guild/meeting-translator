//! The tray icon, the compact bar, closing to the tray and the second launch (`mt_desktop::tray`), driven through a
//! fake desk that records what the app asks of its windows and its tray: no window, no tray icon, no real session.
//! Settings go to a file in a temporary folder, never the user's.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use mt_core::events::{Direction, Event};
use mt_core::pyjson::{self, Json};
use mt_core::settings::{self, Settings};
use mt_desktop::live::{Deps, Live};
use mt_desktop::overlay::{Geo, OverlayView, Overlays, Surface};
use mt_desktop::prefs::Prefs;
use mt_desktop::runner::Runner;
use mt_desktop::tray::{Desk, Item, ItemKind, Tray, TrayState, icon_rgba};
use mt_engine::session::{Clock, OnEvent, Plan};
use mt_platform::Devices;
use mt_platform::fake::FakeAudio;

const LISTEN: Direction = Direction::Listen;
const SCREEN: (i64, i64, f64) = (1920, 1080, 1.0);

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mt-desktop-tray-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn file(p: &Path) -> Json {
    pyjson::loads(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn key<'a>(v: &'a Json, path: &[&str]) -> &'a Json {
    path.iter().fold(v, |v, k| match v {
        Json::Object(entries) => {
            pyjson::get(entries, k).unwrap_or_else(|| panic!("no {k} in {v:?}"))
        }
        other => panic!("not an object at {k}: {other:?}"),
    })
}

/// An overlay box that remembers where it was put.
#[derive(Default)]
struct Window {
    geo: Mutex<Option<Geo>>,
    shown: Mutex<bool>,
}

impl Surface for Window {
    fn screen(&self) -> (i64, i64, f64) {
        SCREEN
    }
    fn show(&self) {
        *self.shown.lock().unwrap() = true;
    }
    fn hide(&self) {
        *self.shown.lock().unwrap() = false;
    }
    fn place(&self, geo: Geo) {
        *self.geo.lock().unwrap() = Some(geo);
    }
    fn geometry(&self) -> Option<Geo> {
        *self.geo.lock().unwrap()
    }
    fn take_mouse(&self, _on: bool) {}
    fn send(&self, _view: &OverlayView) {}
}

/// A runner that records and lets the test send the run's events.
#[derive(Clone, Default)]
struct Runs {
    on_event: Arc<Mutex<Option<OnEvent>>>,
    running: Arc<Mutex<[bool; 2]>>,
    closed: Arc<Mutex<usize>>,
}

impl Runs {
    fn send(&self, dir: Direction, event: Event) {
        let f = self.on_event.lock().unwrap().clone().expect("a run");
        f(dir, event);
    }
    fn running(&self) -> [bool; 2] {
        *self.running.lock().unwrap()
    }
}

struct FakeRunner(Runs);

fn slot(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

impl Runner for FakeRunner {
    fn open(&mut self, _key: Option<String>, on_event: OnEvent) -> Result<(), String> {
        *self.0.on_event.lock().unwrap() = Some(on_event);
        Ok(())
    }
    fn start(&mut self, dir: Direction, _plan: Plan) -> Result<(), String> {
        self.0.running.lock().unwrap()[slot(dir)] = true;
        Ok(())
    }
    fn stop(&mut self, dir: Direction) {
        self.0.running.lock().unwrap()[slot(dir)] = false;
    }
    fn running(&self, dir: Direction) -> bool {
        self.0.running.lock().unwrap()[slot(dir)]
    }
    fn ended(&self) -> bool {
        false
    }
    fn speaking(&self, _dir: Direction) -> bool {
        false
    }
    fn close(&mut self) {
        *self.0.running.lock().unwrap() = [false; 2];
        *self.0.closed.lock().unwrap() += 1;
    }
}

/// What the app asked of its windows and its tray.
#[derive(Default)]
struct Seen {
    main: bool,
    main_fronted: usize,
    compact: Option<Geo>,
    compact_shown: bool,
    compact_fronted: usize,
    icons: Vec<(TrayState, Vec<Item>)>,
    folders: Vec<PathBuf>,
    notes: Vec<String>,
    transcripts: usize,
    notes_windows: usize,
    exits: usize,
}

#[derive(Default)]
struct FakeDesk(Mutex<Seen>);

impl FakeDesk {
    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.0.lock().unwrap()
    }
    fn last_icon(&self) -> (TrayState, Vec<Item>) {
        self.seen().icons.last().cloned().expect("a tray icon set")
    }
    /// The user dragged the bar there.
    fn drag_compact(&self, x: i64, y: i64) {
        let mut s = self.seen();
        let (_, _, w, h) = s.compact.expect("a bar");
        s.compact = Some((x, y, w, h));
    }
}

impl Desk for FakeDesk {
    fn screen(&self) -> (i64, i64, f64) {
        SCREEN
    }
    fn show_main(&self) {
        let mut s = self.seen();
        s.main = true;
        s.main_fronted += 1;
    }
    fn hide_main(&self) {
        self.seen().main = false;
    }
    fn show_compact(&self, geo: Geo) {
        let mut s = self.seen();
        s.compact = Some(geo);
        s.compact_shown = true;
    }
    fn front_compact(&self) {
        self.seen().compact_fronted += 1;
    }
    fn place_compact(&self, geo: Geo) {
        self.seen().compact = Some(geo);
    }
    fn compact_geo(&self) -> Option<Geo> {
        let s = self.seen();
        s.compact.filter(|_| s.compact_shown)
    }
    fn compact_shown(&self) -> bool {
        self.seen().compact_shown
    }
    fn hide_compact(&self) {
        self.seen().compact_shown = false;
    }
    fn tray(&self, state: TrayState, items: &[Item]) {
        self.seen().icons.push((state, items.to_vec()));
    }
    fn note(&self, text: &str) {
        self.seen().notes.push(text.to_string());
    }
    fn show_transcript(&self) {
        self.seen().transcripts += 1;
    }
    fn show_notes(&self) {
        self.seen().notes_windows += 1;
    }
    fn open_folder(&self, path: &Path) {
        self.seen().folders.push(path.to_path_buf());
    }
    fn exit(&self) {
        self.seen().exits += 1;
    }
}

struct Rig {
    live: Live,
    overlays: Overlays,
    tray: Tray,
    desk: Arc<FakeDesk>,
    runs: Runs,
    path: Option<PathBuf>,
}

fn clock() -> Clock {
    Arc::new(|| 0.0)
}

/// The app's parts with a fake runner and desk; `path`: the settings file (`None`: nothing written); `mode`: the
/// engine's name (`"replay"` or `"real"`).
fn rig(path: Option<PathBuf>, mode: &'static str, with_tray: bool) -> Rig {
    let cfg = path
        .as_deref()
        .filter(|p| p.exists())
        .map_or_else(Settings::default, |p| settings::load(p).unwrap());
    let runs = Runs::default();
    let made: Arc<OnceLock<Tray>> = Arc::default();
    let told = made.clone();
    let live = Live::new(
        Deps {
            mode,
            audio: Arc::new(FakeAudio::new(Devices {
                mic: vec!["Micro (Fictional Audio)".into()],
                loopback: vec!["Loa (Fictional Audio) [Loopback]".into()],
                out: vec![
                    "Loa (Fictional Audio)".into(),
                    "CABLE Input (VB-Audio Virtual Cable)".into(),
                ],
            })),
            runner: Box::new(FakeRunner(runs.clone())),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| Some("fictional-key".into())),
            key_down: Arc::new(|_| false),
            clock: clock(),
            settings: cfg.clone(),
        },
        Arc::new(|_, _| {}),
        Arc::new(move |_| {
            if let Some(t) = told.get() {
                t.refresh();
            }
        }),
    );
    let windows: [Arc<dyn Surface>; 2] = [Arc::new(Window::default()), Arc::new(Window::default())];
    let overlays = Overlays::new(&cfg, path.clone(), windows, clock());
    let prefs = Prefs::new(
        path.clone(),
        live.clone(),
        overlays.clone(),
        None,
        Arc::new(|| {}),
    );
    let desk = Arc::new(FakeDesk::default());
    desk.seen().main = true;
    let tray = Tray::new(live.clone(), overlays.clone(), prefs, desk.clone());
    tray.set_has_tray(with_tray);
    made.get_or_init(|| tray.clone());
    tray.start();
    Rig {
        live,
        overlays,
        tray,
        desk,
        runs,
        path,
    }
}

fn texts(items: &[Item]) -> Vec<String> {
    items.iter().map(|i| i.text.clone()).collect()
}

fn item<'a>(items: &'a [Item], id: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

#[test]
fn tray_follows_the_session_events() {
    let r = rig(None, "replay", true);
    let states =
        |d: &FakeDesk| -> Vec<TrayState> { d.seen().icons.iter().map(|(s, _)| *s).collect() };
    assert_eq!(states(&r.desk), [TrayState::Off], "set once at launch");
    assert_eq!(TrayState::Off.tooltip(), "Meeting Translator: đang tắt");
    assert_eq!(
        TrayState::Starting.tooltip(),
        "Meeting Translator: đang kết nối"
    );
    assert_eq!(TrayState::On.tooltip(), "Meeting Translator: đang dịch");
    assert_eq!(TrayState::Error.tooltip(), "Meeting Translator: có lỗi");
    assert_eq!(TrayState::Paused.tooltip(), "Meeting Translator: tạm dừng");

    r.tray.menu("run");
    assert_eq!(r.desk.last_icon().0, TrayState::Starting);
    r.runs.send(LISTEN, Event::Started("listen".into()));
    assert_eq!(r.desk.last_icon().0, TrayState::On);
    let n = r.desk.seen().icons.len();
    r.runs.send(LISTEN, Event::Dst("Xin chào.".into()));
    r.tray.refresh();
    assert_eq!(
        r.desk.seen().icons.len(),
        n,
        "nothing changed: not set again"
    );

    r.tray.menu("pause");
    assert_eq!(r.desk.last_icon().0, TrayState::Paused);
    r.tray.menu("pause");
    assert_eq!(r.desk.last_icon().0, TrayState::Starting, "going on");
    r.runs.send(LISTEN, Event::Started("listen".into()));
    assert_eq!(r.desk.last_icon().0, TrayState::On);
    r.runs
        .send(LISTEN, Event::Error("connection closed".into()));
    assert_eq!(r.desk.last_icon().0, TrayState::Error);
    // stopped, the error stays shown as in `app.py` (`stopped` keeps a direction's "error")
    r.tray.menu("run");
    assert!(!r.live.status().active);
    assert_eq!(r.desk.last_icon().0, TrayState::Error);
    r.live.dismiss();
    assert_eq!(r.desk.last_icon().0, TrayState::Off);
    r.tray.menu("run");
    assert_eq!(r.desk.last_icon().0, TrayState::Starting, "a new run");
    r.tray.menu("run");
    assert_eq!(r.desk.last_icon().0, TrayState::Off);
}

#[test]
fn icons_have_the_python_colours() {
    let want = [
        (TrayState::Off, [140, 146, 156]),
        (TrayState::On, [46, 157, 74]),
        (TrayState::Starting, [214, 160, 20]),
        (TrayState::Error, [211, 51, 51]),
        (TrayState::Paused, [59, 130, 246]),
    ];
    for (state, rgb) in want {
        assert_eq!(state.color(), rgb, "{state:?}");
        let px = icon_rgba(state, 32);
        assert_eq!(px.len(), 32 * 32 * 4);
        let at = |x: usize, y: usize| &px[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "{state:?}: the corner is see-through");
        assert_eq!(
            at(4, 28),
            [rgb[0], rgb[1], rgb[2], 255],
            "{state:?}: the tile"
        );
        assert_eq!(
            at(16, 11),
            [255, 255, 255, 255],
            "{state:?}: the front person's head"
        );
    }
}

#[test]
fn menu_is_python_s_menu() {
    let r = rig(None, "replay", true);
    let (_, items) = r.desk.last_icon();
    assert_eq!(
        texts(&items),
        [
            "Hiện cửa sổ",
            "Thu gọn (thanh nổi)",
            "Bắt đầu dịch",
            "Tạm dừng",
            "",
            "Dùng giọng thật (không dịch lời tôi)",
            "Phụ đề",
            "Chỉnh vị trí phụ đề",
            "Transcript trực tiếp",
            "Ghi chú",
            "",
            "Mở thư mục biên bản",
            "Thoát",
        ]
    );
    let kinds: Vec<ItemKind> = items.iter().map(|i| i.kind).collect();
    use ItemKind::{Check, Plain, Separator};
    assert_eq!(
        kinds,
        [
            Plain, Plain, Plain, Plain, Separator, Check, Check, Check, Plain, Plain, Separator,
            Plain, Plain
        ]
    );
    assert!(!item(&items, "pause").enabled, "only while running");
    assert!(item(&items, "live_transcript").enabled);
    assert!(item(&items, "notes").enabled);
    assert!(
        !item(&items, "transcripts").enabled,
        "the replay writes no minutes"
    );
    assert!(item(&items, "quit").enabled, "always a way out");
    assert!(!item(&items, "real_voice").checked);
    assert!(
        item(&items, "captions").checked,
        "both boxes visible by default"
    );
    assert!(!item(&items, "edit").checked);

    r.tray.menu("run");
    let (_, items) = r.desk.last_icon();
    assert_eq!(item(&items, "run").text, "Dừng dịch");
    assert!(item(&items, "pause").enabled);
    r.tray.menu("pause");
    let (_, items) = r.desk.last_icon();
    assert_eq!(item(&items, "pause").text, "Tiếp tục dịch");
    assert_eq!(item(&items, "run").text, "Dừng dịch");
    assert!(item(&items, "pause").enabled);

    let real = rig(Some(temp("menu").join("settings.json")), "real", true);
    let (_, items) = real.desk.last_icon();
    assert!(item(&items, "transcripts").enabled, "the real engine");
}

#[test]
fn menu_items_do_what_python_s_do() {
    let dir = temp("actions");
    let path = dir.join("settings.json");
    let mut cfg = Settings::default();
    cfg.speak.enabled = true;
    cfg.speak.mode = "key".into();
    cfg.speak.last_mode = "key".into();
    cfg.transcript_dir = dir.join("minutes").to_string_lossy().into_owned();
    settings::save(&cfg, &path).unwrap();
    let r = rig(Some(path.clone()), "real", true);

    // Bắt đầu, then Dừng while paused: stopped for good
    r.tray.menu("run");
    assert!(r.live.status().active);
    assert_eq!(r.runs.running(), [true, true]);
    r.tray.menu("pause");
    assert!(r.live.status().paused);
    r.tray.menu("run");
    let st = r.live.status();
    assert!(!st.active && !st.paused, "paused, then stopped");

    // the real voice and back to the mode used before, saved like the card's
    r.tray.menu("real_voice");
    assert_eq!(r.live.settings().speak.mode, "real");
    assert_eq!(
        key(&file(&path), &["speak", "mode"]),
        &Json::Str("real".into())
    );
    assert!(item(&r.desk.last_icon().1, "real_voice").checked);
    r.tray.menu("real_voice");
    assert_eq!(r.live.settings().speak.mode, "key");
    assert_eq!(
        key(&file(&path), &["speak", "mode"]),
        &Json::Str("key".into())
    );
    assert!(!item(&r.desk.last_icon().1, "real_voice").checked);

    // captions: both boxes hidden, then shown
    r.tray.menu("captions");
    assert!(!r.overlays.config(Direction::Listen).visible);
    assert!(!r.overlays.config(Direction::Speak).visible);
    assert_eq!(
        key(&file(&path), &["listen_overlay", "visible"]),
        &Json::Bool(false)
    );
    assert!(!item(&r.desk.last_icon().1, "captions").checked);
    r.tray.menu("captions");
    assert!(r.overlays.config(Direction::Listen).visible);
    assert!(r.overlays.config(Direction::Speak).visible);

    // caption position: edit mode on, then off
    r.tray.menu("edit");
    assert!(r.overlays.editing());
    assert!(item(&r.desk.last_icon().1, "edit").checked);
    r.tray.menu("edit");
    assert!(!r.overlays.editing());
    assert!(!item(&r.desk.last_icon().1, "edit").checked);

    // the minutes' folder, made when missing
    r.tray.menu("transcripts");
    assert_eq!(r.desk.seen().folders, [dir.join("minutes")]);
    assert!(dir.join("minutes").is_dir());

    // the live transcript window, the notes window
    r.tray.menu("live_transcript");
    assert_eq!(r.desk.seen().transcripts, 1);
    r.tray.menu("notes");
    assert_eq!(r.desk.seen().notes_windows, 1);

    // the compact bar, then Hiện cửa sổ: back to the full window
    r.tray.menu("compact");
    assert!(r.desk.seen().compact_shown && !r.desk.seen().main);
    r.tray.menu("show");
    assert!(!r.desk.seen().compact_shown && r.desk.seen().main);
    assert!(!r.live.settings().compact);
    assert_eq!(r.desk.seen().exits, 0);
}

#[test]
fn a_menu_click_sets_every_item_again() {
    let r = rig(None, "replay", true);
    r.tray.menu("edit");
    assert!(r.overlays.editing());
    // Esc ends edit mode without the tray hearing of it; the OS then unticks the item on the next click
    r.overlays.cancel();
    let before = r.desk.seen().icons.len();
    r.tray.menu("edit");
    assert!(r.overlays.editing());
    assert_eq!(r.desk.seen().icons.len(), before + 1, "set again");
    assert!(item(&r.desk.last_icon().1, "edit").checked);
}

#[test]
fn a_start_refused_on_the_bar_shows_the_window_with_why() {
    let r = rig(None, "replay", true);
    r.live.update(
        |s| {
            s.listen.enabled = false;
            s.speak.enabled = false;
        },
        false,
        false,
    );
    r.tray.enter_compact();
    assert!(r.tray.from_bar("start").is_err());
    let seen = r.desk.seen();
    assert_eq!(seen.notes.len(), 1, "{:?}", seen.notes);
    assert!(
        seen.main && !seen.compact_shown,
        "the window in the bar's place"
    );
    drop(seen);
    assert!(!r.live.settings().compact);

    // from the tray: the same note
    r.tray.menu("run");
    assert_eq!(r.desk.seen().notes.len(), 2);

    // Tiếp tục from the tray while paused with both directions off: refused, the window says why
    r.live.update(|s| s.listen.enabled = true, false, false);
    r.tray.menu("run");
    r.tray.menu("pause");
    assert!(r.live.status().paused);
    r.live.update(|s| s.listen.enabled = false, false, false);
    r.tray.close_main();
    r.tray.menu("pause");
    assert_eq!(r.desk.seen().notes.len(), 3, "{:?}", r.desk.seen().notes);
    assert!(r.desk.seen().main, "shown again from the tray");
    r.tray.menu("run");
    r.live.update(|s| s.listen.enabled = false, false, false);

    // refused on the bar, any of its buttons: the same way out
    r.tray.enter_compact();
    r.tray.refused_on_bar("Không lưu được phụ đề.");
    assert!(r.desk.seen().main && !r.desk.seen().compact_shown);
    assert_eq!(r.desk.seen().notes.len(), 4);

    // a start that works keeps the bar
    r.live.update(|s| s.listen.enabled = true, false, false);
    r.tray.enter_compact();
    assert!(r.tray.from_bar("start").is_ok_and(|s| s.active));
    assert!(r.tray.from_bar("pause").is_ok_and(|s| s.paused));
    assert!(r.desk.seen().compact_shown);
    assert_eq!(r.desk.seen().notes.len(), 4);
}

#[test]
fn closing_the_window_hides_it_in_the_tray() {
    let r = rig(None, "replay", true);
    r.tray.menu("run");
    assert!(r.tray.close_main(), "the close is held back");
    assert!(!r.desk.seen().main);
    assert!(!r.desk.seen().compact_shown);
    assert!(r.live.status().active, "translating goes on");
    assert_eq!(r.desk.seen().exits, 0);
    r.tray.menu("show");
    assert!(r.desk.seen().main);

    // turned off in the settings: the window closes
    r.live.update(|s| s.close_to_tray = false, false, false);
    assert!(!r.tray.close_main());

    // no tray icon: no way back, so the window closes
    let r = rig(None, "replay", false);
    assert!(!r.tray.close_main());
}

#[test]
fn quit_stops_a_running_session_once() {
    let path = temp("quit").join("settings.json");
    let r = rig(Some(path.clone()), "real", true);
    r.tray.menu("run");
    r.runs.send(LISTEN, Event::Started("listen".into()));
    r.tray.menu("compact");
    r.desk.drag_compact(300, 200);
    r.tray.menu("quit");
    assert_eq!(r.runs.running(), [false, false], "every direction stopped");
    assert!(*r.runs.closed.lock().unwrap() >= 1, "the run closed");
    assert!(!r.live.status().active);
    assert!(
        r.live.start().is_ok_and(|s| !s.active),
        "nothing runs after it"
    );
    assert_eq!(r.desk.seen().exits, 1);
    let saved = file(&path);
    assert_eq!(key(&saved, &["compact_x"]), &Json::Int(300.into()));
    assert_eq!(key(&saved, &["compact_y"]), &Json::Int(200.into()));
    assert_eq!(
        key(&saved, &["compact"]),
        &Json::Bool(true),
        "opens as the bar next time"
    );
    r.tray.menu("quit");
    assert_eq!(r.desk.seen().exits, 1, "once");
}

#[test]
fn compact_bar_comes_and_goes_and_keeps_its_place() {
    let path = temp("compact").join("settings.json");
    let r = rig(Some(path.clone()), "real", true);
    r.tray.fit(600.0, 48.0);
    r.tray.enter_compact();
    let s = r.desk.seen().compact.unwrap();
    assert_eq!(
        s,
        (1920 - 600 - 12, 12, 600, 48),
        "top right, 12 px from the edges"
    );
    assert!(!r.desk.seen().main);
    assert_eq!(key(&file(&path), &["compact"]), &Json::Bool(true));

    // wider while running: the same centre, kept on the screen
    r.tray.fit(700.0, 48.0);
    assert_eq!(r.desk.seen().compact.unwrap(), (1920 - 700, 12, 700, 48));
    r.tray.fit(-5.0, f64::NAN);
    assert_eq!(
        r.desk.seen().compact.unwrap(),
        (1920 - 700, 12, 700, 48),
        "nonsense is ignored"
    );
    r.tray.fit(1e12, 48.0);
    let (x, _, w, _) = r.desk.seen().compact.unwrap();
    assert!(x >= 0 && w <= 1920, "never wider than the screen: {x} {w}");
    r.tray.fit(700.0, 48.0);

    r.desk.drag_compact(500, 300);
    r.tray.leave_compact();
    assert!(r.desk.seen().main && !r.desk.seen().compact_shown);
    let saved = file(&path);
    assert_eq!(key(&saved, &["compact"]), &Json::Bool(false));
    assert_eq!(key(&saved, &["compact_x"]), &Json::Int(500.into()));
    assert_eq!(key(&saved, &["compact_y"]), &Json::Int(300.into()));

    // the place saved, clamped to a smaller screen
    r.tray.enter_compact();
    assert_eq!(r.desk.seen().compact.unwrap(), (500, 300, 700, 48));
    r.tray.leave_compact();
    r.live.update(|s| s.compact_x = 5000, false, false);
    r.tray.enter_compact();
    assert_eq!(r.desk.seen().compact.unwrap(), (1920 - 700, 300, 700, 48));
    r.tray.leave_compact();

    // minimize: the bar instead of the taskbar
    r.tray.minimized();
    assert!(r.desk.seen().compact_shown && !r.desk.seen().main);

    // launched with `compact`: opens as the bar
    let again = rig(Some(path.clone()), "real", true);
    assert!(again.desk.seen().compact_shown && !again.desk.seen().main);

    // the replay writes nothing
    let replay = rig(None, "replay", true);
    replay.tray.enter_compact();
    replay.tray.leave_compact();
    assert!(replay.path.is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_second_launch_fronts_the_window_in_use() {
    let r = rig(None, "replay", true);
    let before = r.desk.seen().main_fronted;
    r.tray.second_instance();
    assert_eq!(r.desk.seen().main_fronted, before + 1, "the main window");

    // hidden in the tray: shown again
    assert!(r.tray.close_main());
    r.tray.second_instance();
    assert!(r.desk.seen().main);

    // the compact bar in use: it comes forward, the main window stays hidden
    r.tray.enter_compact();
    let fronted = r.desk.seen().main_fronted;
    r.tray.second_instance();
    assert_eq!(r.desk.seen().compact_fronted, 1);
    assert_eq!(r.desk.seen().main_fronted, fronted);
    assert!(!r.desk.seen().main);
}
