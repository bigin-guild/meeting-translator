//! The caption overlays (`mt_desktop::overlay`): engine events to what each overlay window shows, its window kept
//! like `mt/overlay.py`'s, and its place saved to a settings file in a temporary folder (never the user's).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use mt_core::events::{Direction, Event, Num, Pitch};
use mt_core::settings::{self, Overlay, Settings};
use mt_desktop::overlay::{Geo, OverlayView, Overlays, Row, Surface, place};
use mt_engine::session::Clock;

const LISTEN: Direction = Direction::Listen;
const SPEAK: Direction = Direction::Speak;

#[derive(Clone, Debug, PartialEq)]
enum Op {
    Show,
    Hide,
    Place(Geo),
    Mouse(bool),
    Send(Box<OverlayView>),
}

/// A window that records what it is told, and calls back into the overlays on every call: a call made while they
/// hold their lock would never return.
struct Fake {
    ops: Mutex<Vec<Op>>,
    views: Mutex<Vec<OverlayView>>,
    geo: Mutex<Option<Geo>>,
    screen: (i64, i64, f64),
    back: OnceLock<Overlays>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake {
            ops: Mutex::default(),
            views: Mutex::default(),
            geo: Mutex::default(),
            screen: (1920, 1080, 1.0),
            back: OnceLock::new(),
        })
    }

    fn push(&self, op: Op) {
        if let Some(o) = self.back.get() {
            let _ = o.view(LISTEN);
        }
        self.ops.lock().unwrap().push(op);
    }

    fn take(&self) -> Vec<Op> {
        std::mem::take(&mut *self.ops.lock().unwrap())
    }

    fn last_view(&self) -> Option<OverlayView> {
        self.views.lock().unwrap().last().cloned()
    }
}

impl Surface for Fake {
    fn screen(&self) -> (i64, i64, f64) {
        self.screen
    }
    fn show(&self) {
        self.push(Op::Show);
    }
    fn hide(&self) {
        self.push(Op::Hide);
    }
    fn place(&self, geo: Geo) {
        *self.geo.lock().unwrap() = Some(geo);
        self.push(Op::Place(geo));
    }
    fn geometry(&self) -> Option<Geo> {
        *self.geo.lock().unwrap()
    }
    fn take_mouse(&self, on: bool) {
        self.push(Op::Mouse(on));
    }
    fn send(&self, view: &OverlayView) {
        self.views.lock().unwrap().push(view.clone());
        self.push(Op::Send(Box::new(view.clone())));
    }
}

#[derive(Clone, Default)]
struct Time(Arc<Mutex<f64>>);

impl Time {
    fn clock(&self) -> Clock {
        let t = self.0.clone();
        Arc::new(move || *t.lock().unwrap())
    }
    fn at(&self, s: f64) {
        *self.0.lock().unwrap() = s;
    }
}

struct Rig {
    overlays: Overlays,
    listen: Arc<Fake>,
    speak: Arc<Fake>,
    time: Time,
}

fn rig_with(cfg: Settings, path: Option<PathBuf>) -> Rig {
    let (listen, speak) = (Fake::new(), Fake::new());
    let time = Time::default();
    let overlays = Overlays::new(&cfg, path, [listen.clone(), speak.clone()], time.clock());
    listen.back.set(overlays.clone()).ok();
    speak.back.set(overlays.clone()).ok();
    Rig {
        overlays,
        listen,
        speak,
        time,
    }
}

fn rig(edit: impl FnOnce(&mut Settings)) -> Rig {
    let mut cfg = Settings::default();
    edit(&mut cfg);
    rig_with(cfg, None)
}

/// Runs `f` on a thread and fails the test when it does not return: a window call made under the overlays' lock.
fn returns<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("a window call waited on the overlays' own lock")
}

fn feed(r: &Rig, dir: Direction, events: &[Event]) {
    for e in events {
        r.overlays.feed(dir, e);
    }
}

fn s(t: &str) -> String {
    t.to_string()
}

fn texts(rows: &[Row]) -> Vec<(&str, &str, bool)> {
    rows.iter()
        .map(|r| (r.kind, r.text.as_str(), r.now))
        .collect()
}

fn labels(rows: &[Row]) -> Vec<Option<(String, u8)>> {
    rows.iter()
        .map(|r| r.who.as_ref().map(|w| (w.name.clone(), w.color)))
        .collect()
}

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn temp_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("mt-overlay-test-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(name)
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[test]
fn listen_events_become_the_lines_layout() {
    let r = rig(|c| c.listen_overlay.show_source = false);
    feed(
        &r,
        LISTEN,
        &[
            Event::Speaker(s("2")),
            Event::Src(s("Hello there. ")),
            Event::Dst(s("Ừm, xin chào. ")),
            Event::Src(s("The plan is ready. ")),
            Event::Dst(s("Kế hoạch đã xong. Mình gửi sau.")),
            Event::DstPartial(s(" Đang nghe")),
        ],
    );
    let v = r.overlays.view(LISTEN);
    assert_eq!(v.layout, "lines");
    // only final text, a sentence a row, the filler out, the newest bright
    assert_eq!(
        texts(&v.rows),
        [
            ("dst", "Xin chào.", false),
            ("dst", "Kế hoạch đã xong.", false),
            ("dst", "Mình gửi sau.", true),
        ]
    );
    assert_eq!(
        labels(&v.rows),
        [Some((s("Người 2"), 2)), None, None],
        "the speaker once, in speaker 2's colour"
    );

    // another speaker: labelled again, in their colour; speech already in the target language waits faint
    feed(
        &r,
        LISTEN,
        &[
            Event::Endpoint,
            Event::Speaker(s("7")),
            Event::Src(s("OK. ")),
            Event::Dst(s("Được. ")),
            Event::SamePartial(s("cảm ơn nhé")),
        ],
    );
    let v = r.overlays.view(LISTEN);
    let last = &v.rows[v.rows.len() - 2..];
    assert_eq!(
        texts(last),
        [("dst", "Được.", true), ("tail", "cảm ơn nhé", false)]
    );
    assert!(
        !v.rows.last().unwrap().join,
        "no sentence is being spoken: a row of its own"
    );
    assert_eq!(
        labels(last)[0],
        Some((s("Người 7"), 1)),
        "(7 - 1) mod 6 + 1"
    );

    // the original with its translation, smaller, when the overlay shows it
    let r = rig(|c| c.listen_overlay.show_source = true);
    feed(
        &r,
        LISTEN,
        &[
            Event::Speaker(s("A")),
            Event::Src(s("Hi. ")),
            Event::Dst(s("Chào. ")),
            Event::Src(s("Next")),
        ],
    );
    let v = r.overlays.view(LISTEN);
    assert_eq!(
        texts(&v.rows),
        [
            ("src", "Hi.", false),
            ("dst", "Chào.", true),
            ("src_live", "Next", false)
        ]
    );
    // "A" is not a number: the sum of its code points, (65 - 1) mod 6 + 1
    assert_eq!(labels(&v.rows)[0], Some((s("Người A"), 5)));
}

#[test]
fn sentences_and_paragraph_layouts() {
    let r = rig(|c| {
        c.listen_overlay.layout = s("sentences");
        c.listen_overlay.history = 1;
        c.listen_overlay.show_source = true;
    });
    feed(
        &r,
        LISTEN,
        &[
            Event::Speaker(s("1")),
            Event::Src(s("One. ")),
            Event::Dst(s("Một. ")),
            Event::Src(s("Two. ")),
            Event::Dst(s("Hai. ")),
            Event::Src(s("Three. ")),
            Event::Dst(s("Ba. ")),
            Event::SrcPartial(s("Fo")),
        ],
    );
    let v = r.overlays.view(LISTEN);
    assert_eq!(
        texts(&v.rows),
        [
            ("src", "Two.", false),
            ("dst", "Hai.", false),
            ("src", "Three.", false),
            ("dst", "Ba.", true),
            ("tail", " …", false),
        ],
        "history + 1 sentences, each with its original; still hearing: a faint mark"
    );

    let r = rig(|c| {
        c.listen_overlay.layout = s("paragraph");
        c.listen_overlay.show_source = false;
    });
    feed(
        &r,
        LISTEN,
        &[
            Event::Speaker(s("1")),
            Event::Src(s("Good morning. ")),
            Event::Dst(s("Chào buổi sáng. ")),
            Event::Pause(Num::Int(800)),
            Event::Speaker(s("2")),
            Event::Src(s("Hi")),
        ],
    );
    let v = r.overlays.view(LISTEN);
    assert_eq!(v.layout, "paragraph");
    assert_eq!(
        texts(&v.rows),
        [
            ("dst", "Chào buổi sáng.", false),
            ("dst", "", true),
            ("tail", "…", false),
        ],
        "a paragraph a turn, the newest bright; no translation yet: a faint mark"
    );
    assert_eq!(
        labels(&v.rows),
        [Some((s("Người 1"), 1)), Some((s("Người 2"), 2)), None],
        "every paragraph labelled"
    );
    feed(&r, LISTEN, &[Event::SamePartial(s("đúng rồi"))]);
    let v = r.overlays.view(LISTEN);
    assert_eq!(
        texts(&v.rows[1..]),
        [("dst", "", true), ("tail", "đúng rồi", false)]
    );
}

#[test]
fn speakers_genders_and_new_connections() {
    let r = rig(|c| c.listen_overlay.show_source = false);
    let said = |r: &Rig| {
        feed(
            r,
            LISTEN,
            &[
                Event::Speaker(s("3")),
                Event::Src(s("Yes. ")),
                Event::Dst(s("Vâng. ")),
            ],
        );
    };
    said(&r);
    let pitch = |gender: Option<&str>| {
        Event::Pitch(Pitch {
            speaker: s("3"),
            hz: Some(120),
            frames: 40,
            gender: gender.map(s),
            voice: None,
        })
    };
    feed(&r, LISTEN, &[pitch(Some("m"))]);
    assert_eq!(
        labels(&r.overlays.view(LISTEN).rows)[0],
        Some((s("Nam 3"), 3))
    );
    feed(&r, LISTEN, &[pitch(Some("f"))]);
    assert_eq!(
        labels(&r.overlays.view(LISTEN).rows)[0],
        Some((s("Nữ 3"), 3))
    );

    // a new connection numbers speakers anew: genders are forgotten, lines keep their labels
    feed(&r, LISTEN, &[Event::Started(s("auto→vi"))]);
    assert_eq!(
        labels(&r.overlays.view(LISTEN).rows)[0],
        Some((s("Người 3"), 3))
    );
    feed(
        &r,
        LISTEN,
        &[pitch(Some("m")), Event::Target(s("en"), s("vi"))],
    );
    assert_eq!(
        labels(&r.overlays.view(LISTEN).rows)[0],
        Some((s("Người 3"), 3))
    );

    // Speak's captions take neither the pauses, nor speech in the target language before it is final, nor genders
    feed(
        &r,
        SPEAK,
        &[
            Event::Speaker(s("1")),
            Event::Src(s("Xin chào. ")),
            Event::Dst(s("Hello. ")),
            Event::SamePartial(s("ok then")),
            pitch(Some("f")),
        ],
    );
    let v = r.overlays.view(SPEAK);
    assert_eq!(texts(&v.rows), [("dst", "Hello.", true)]);
    assert_eq!(labels(&v.rows)[0], Some((s("Người 1"), 1)));
}

#[test]
fn shown_only_with_text_and_hidden_after_a_silence() {
    let r = rig(|c| {
        c.hide_after_s = 6.0;
        c.listen_overlay.show_source = false;
    });
    returns({
        let o = r.overlays.clone();
        move || o.tick()
    });
    assert!(
        !r.listen.take().contains(&Op::Show),
        "nothing final yet: no empty box"
    );
    r.time.at(1.0);
    feed(
        &r,
        LISTEN,
        &[Event::SrcPartial(s("Hi")), Event::DstPartial(s("Chào"))],
    );
    r.overlays.tick();
    assert!(!r.listen.take().contains(&Op::Show), "a draft is not drawn");

    feed(
        &r,
        LISTEN,
        &[Event::Src(s("Hi. ")), Event::Dst(s("Chào. "))],
    );
    returns({
        let o = r.overlays.clone();
        move || o.tick()
    });
    let ops = r.listen.take();
    assert!(ops.contains(&Op::Show), "{ops:?}");
    assert!(
        ops.contains(&Op::Mouse(false)),
        "clicks pass through to the meeting: {ops:?}"
    );
    let v = r.listen.last_view().expect("a view sent");
    assert_eq!(texts(&v.rows), [("dst", "Chào.", true)]);

    r.time.at(6.9);
    r.overlays.tick();
    assert!(!r.listen.take().contains(&Op::Hide));
    r.time.at(7.1);
    r.overlays.tick();
    assert!(r.listen.take().contains(&Op::Hide), "6 s with nothing new");

    // the direction's captions switched off: hidden whatever comes
    r.time.at(8.0);
    r.overlays.set_enabled(LISTEN, false);
    feed(
        &r,
        LISTEN,
        &[Event::Src(s("More. ")), Event::Dst(s("Nữa. "))],
    );
    r.overlays.tick();
    assert!(!r.listen.take().contains(&Op::Show));
    r.overlays.set_enabled(LISTEN, true);
    r.overlays.tick();
    assert!(r.listen.take().contains(&Op::Show));

    // hidden by the overlay's own switch
    let r = rig(|c| c.listen_overlay.visible = false);
    feed(
        &r,
        LISTEN,
        &[Event::Src(s("Hi. ")), Event::Dst(s("Chào. "))],
    );
    r.overlays.tick();
    assert!(!r.listen.take().contains(&Op::Show));

    // edit mode: always shown, an empty box with sample text
    let r = rig(|c| c.listen_overlay.show_source = true);
    returns({
        let o = r.overlays.clone();
        move || o.edit(true)
    })
    .unwrap();
    r.overlays.tick();
    let ops = r.listen.take();
    assert!(ops.contains(&Op::Show), "{ops:?}");
    let v = r.listen.last_view().expect("a view");
    assert!(v.editing);
    assert_eq!(
        texts(&v.rows),
        [
            ("src", "Câu gốc hiện ở đây, nhỏ hơn", false),
            ("dst", "Phụ đề dịch hiện ở đây.", true),
        ]
    );
}

#[test]
fn placed_like_python_and_click_through_unless_editing() {
    let o = |preset: &str, x: i64, y: i64, w: i64, h: i64| Overlay {
        preset: s(preset),
        x,
        y,
        w,
        h,
        ..Overlay::default()
    };
    let (sw, sh) = (1920, 1080);
    assert_eq!(
        place("bottom", sw, sh, &o("bottom", -1, -1, 900, 190)),
        (510, 780, 900, 190)
    );
    assert_eq!(
        place("top", sw, sh, &o("top", -1, -1, 640, 90)),
        (640, 48, 640, 90)
    );
    assert_eq!(
        place("bottom-right", sw, sh, &o("", -1, -1, 900, 190)),
        (996, 780, 900, 190)
    );
    assert_eq!(
        place("bottom-left", sw, sh, &o("", -1, -1, 900, 190)),
        (24, 780, 900, 190)
    );
    assert_eq!(
        place("right", sw, sh, &o("", -1, -1, 900, 190)),
        (1476, 270, 420, 540)
    );
    assert_eq!(
        place("custom", sw, sh, &o("", 5, 6, 700, 80)),
        (5, 6, 700, 80)
    );
    assert_eq!(
        place("custom", sw, sh, &o("", -1, 6, 700, 80)),
        (610, 890, 700, 80),
        "custom with no place yet: bottom"
    );
    assert_eq!(
        place("bottom", 800, 600, &o("", -1, -1, 2000, 900)),
        (24, 190, 752, 300),
        "never wider than the screen, never taller than half of it"
    );

    // the lines layout's box is exactly `rows` rows tall: 4 rows of 32.4 px, 32 px padding and an 18 px label row
    let r = rig(|c| {
        c.listen_overlay.preset = s("bottom");
        c.listen_overlay.rows = 4;
    });
    let ops = r.listen.take();
    assert!(ops.contains(&Op::Place((510, 790, 900, 180))), "{ops:?}");

    // edit mode takes the mouse, leaving it lets clicks through again
    feed(
        &r,
        LISTEN,
        &[Event::Src(s("Hi. ")), Event::Dst(s("Chào. "))],
    );
    r.overlays.tick();
    r.listen.take();
    returns({
        let o = r.overlays.clone();
        move || o.edit(true)
    })
    .unwrap();
    r.overlays.tick();
    let ops = r.listen.take();
    assert!(ops.contains(&Op::Mouse(true)), "{ops:?}");
    returns({
        let o = r.overlays.clone();
        move || o.cancel()
    });
    let ops = r.listen.take();
    assert!(ops.contains(&Op::Mouse(false)), "{ops:?}");
    assert!(!r.listen.last_view().unwrap().editing);
}

fn settings_from(path: &Path) -> Settings {
    settings::load(path).expect("the file loads")
}

#[test]
fn a_drag_saved_writes_only_the_overlay_keys() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    std::fs::copy(fixture("overlay-settings-before.json"), &path).unwrap();
    let r = rig_with(settings_from(&path), Some(path.clone()));
    returns({
        let o = r.overlays.clone();
        move || o.edit(true)
    })
    .unwrap();
    // dragged: the listen box moved and resized; the speak box only clicked (where it was)
    *r.listen.geo.lock().unwrap() = Some((100, 700, 1000, 300));
    returns({
        let o = r.overlays.clone();
        move || o.edit(false)
    })
    .unwrap();
    let written = std::fs::read_to_string(&path).unwrap();
    let expected = std::fs::read_to_string(fixture("overlay-settings-after.json")).unwrap();
    assert_eq!(
        lf(&written),
        lf(&expected),
        "only listen_overlay's place changed"
    );
    let saved = settings_from(&path);
    let l = &saved.listen_overlay;
    assert_eq!(
        (l.preset.as_str(), l.x, l.y, l.w, l.h, l.rows),
        ("custom", 100, 691, 1000, 309, 8),
        "snapped to whole rows, the bottom edge kept"
    );
    let ops = r.listen.take();
    assert!(
        ops.contains(&Op::Place((100, 691, 1000, 309))),
        "the box snapped on screen too: {ops:?}"
    );
    assert!(
        ops.contains(&Op::Hide),
        "no caption yet: hidden once edit mode is over"
    );

    // edit mode again, nothing dragged: nothing written
    let before = std::fs::read(&path).unwrap();
    r.overlays.edit(true).unwrap();
    r.overlays.edit(false).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // dragged then Esc: put back, nothing written
    r.overlays.edit(true).unwrap();
    *r.listen.geo.lock().unwrap() = Some((300, 300, 500, 200));
    r.listen.take();
    returns({
        let o = r.overlays.clone();
        move || o.cancel()
    });
    assert!(r.listen.take().contains(&Op::Place((100, 691, 1000, 309))));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_box_dragged_too_small_keeps_the_python_floor() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    let r = rig_with(Settings::default(), Some(path.clone()));
    r.overlays.edit(true).unwrap();
    *r.speak.geo.lock().unwrap() = Some((40, 50, -20, -10));
    r.overlays.edit(false).unwrap();
    let o = settings_from(&path).speak_overlay;
    assert!(o.w >= 220 && o.h >= 60, "{o:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_layout_changed_in_edit_mode_is_not_a_drag() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    std::fs::copy(fixture("overlay-settings-before.json"), &path).unwrap();
    let r = rig_with(settings_from(&path), Some(path.clone()));
    let preset = settings_from(&path).listen_overlay.preset;
    r.overlays.edit(true).unwrap();
    r.overlays.set_layout("listen", "sentences").unwrap();
    r.overlays.edit(false).unwrap();
    let o = settings_from(&path).listen_overlay;
    assert_eq!((o.layout.as_str(), o.preset), ("sentences", preset));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_layout_changed_after_a_drag_keeps_the_drag() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    std::fs::copy(fixture("overlay-settings-before.json"), &path).unwrap();
    let r = rig_with(settings_from(&path), Some(path.clone()));
    r.overlays.edit(true).unwrap();
    *r.listen.geo.lock().unwrap() = Some((100, 300, 1000, 300));
    returns({
        let o = r.overlays.clone();
        move || o.set_layout("listen", "sentences")
    })
    .unwrap();
    let ops = r.listen.take();
    assert!(
        ops.iter()
            .any(|op| matches!(op, Op::Place((100, 300, 1000, _)))),
        "not put back where it was before the drag: {ops:?}"
    );
    r.overlays.edit(false).unwrap();
    let o = settings_from(&path).listen_overlay;
    assert_eq!(
        (o.layout.as_str(), o.preset.as_str(), o.x, o.y, o.w),
        ("sentences", "custom", 100, 300, 1000)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_box_made_taller_keeps_its_rows_into_another_rolling_layout() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    std::fs::copy(fixture("overlay-settings-before.json"), &path).unwrap();
    let r = rig_with(settings_from(&path), Some(path.clone()));
    r.overlays.edit(true).unwrap();
    *r.listen.geo.lock().unwrap() = Some((100, 700, 1000, 300));
    r.overlays.set_layout("listen", "paragraph").unwrap();
    r.overlays.edit(false).unwrap();
    let o = settings_from(&path).listen_overlay;
    assert_eq!(
        (o.layout.as_str(), o.rows),
        ("paragraph", 8),
        "the rows dragged to, as in a_drag_saved_writes_only_the_overlay_keys"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_layout_is_saved_and_a_wrong_one_refused() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    std::fs::copy(fixture("overlay-settings-before.json"), &path).unwrap();
    let r = rig_with(settings_from(&path), Some(path.clone()));
    returns({
        let o = r.overlays.clone();
        move || o.set_layout("speak", "paragraph")
    })
    .unwrap();
    assert_eq!(settings_from(&path).speak_overlay.layout, "paragraph");
    assert_eq!(r.overlays.view(SPEAK).layout, "paragraph");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("\"future_flag\""),
        "unknown keys kept: {text}"
    );

    let before = std::fs::read(&path).unwrap();
    assert!(r.overlays.set_layout("speak", "grid").is_err());
    assert!(r.overlays.set_layout("both", "lines").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_file_gets_defaults_and_a_broken_one_is_kept() {
    let dir = temp_dir();
    let path = dir.join("settings.json");
    let r = rig_with(Settings::default(), Some(path.clone()));
    r.overlays.edit(true).unwrap();
    *r.speak.geo.lock().unwrap() = Some((40, 50, 600, 120));
    r.overlays.edit(false).unwrap();
    let saved = settings_from(&path);
    assert_eq!(
        (saved.speak_overlay.preset.as_str(), saved.speak_overlay.x),
        ("custom", 40)
    );
    let defaults = Settings::default();
    assert_eq!(saved.listen_overlay, defaults.listen_overlay);
    assert_eq!(saved.voice_name, defaults.voice_name);

    for broken in ["{not json", "[1, 2]", "\u{feff}{}"] {
        std::fs::write(&path, broken).unwrap();
        r.overlays.edit(true).unwrap();
        *r.speak.geo.lock().unwrap() = Some((41, 51, 600, 120));
        let err = r.overlays.edit(false).expect_err(broken);
        assert!(err.contains("Không lưu được vị trí phụ đề"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            broken,
            "left as it was"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}
