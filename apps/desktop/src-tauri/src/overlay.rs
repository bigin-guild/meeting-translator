//! The caption overlays (`mt/overlay.py`): one window per direction over every other window, its rows built from
//! `mt_core::captions` out of the events the main window gets, click-through unless its place is being edited, and
//! that place saved to `settings.json` under the Python app's keys.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use mt_core::captions::{Captions, Paragraphs, speaker_name};
use mt_core::events::{Direction, Event};
use mt_core::fillers;
use mt_core::pyjson::{Json, get};
use mt_core::settings::{self, LAYOUTS, Overlay, ROWS_MAX, Settings};
use mt_core::text::{split_sentences, strip};
use mt_engine::session::Clock;
use serde::Serialize;
use tauri::{Emitter, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow};

use crate::live::POLL_EVERY;

/// The Tauri event carrying an overlay's [`OverlayView`] when it changes.
pub const OVERLAY_EVENT: &str = "mt-overlay";
/// The overlay windows of `tauri.conf.json`, Listen's then Speak's.
pub const LABELS: [&str; 2] = ["overlay-listen", "overlay-speak"];

// Logical pixels of the webview: the caption text at `font_size` 22 is the `text-caption` token, the original the
// `text-caption-sm` one at `source_scale` 0.6.
const CAPTION_PX: f64 = 24.0;
const SOURCE_PX: f64 = 17.0;
const LINE: f64 = 1.35;
const PAD_Y: f64 = 32.0;
// the lines layout's speaker label sits on a row of its own
const LABEL_ROW: f64 = 18.0;
/// The window's see-through edge around the caption box: room for its shadow and the edit mode's handles.
pub const MARGIN: f64 = 24.0;
// edit mode's hint row at the box's foot (`EditChrome`: 12 px gap, 20 px keys); the window grows down by it so the
// text stays where it is
const EDIT_ROW: f64 = 32.0;
// the smallest box, in physical pixels (`_resize`)
const MIN_W: i64 = 220;
const MIN_H: i64 = 60;

/// A caption box in physical pixels: x, y, width, height.
pub type Geo = (i64, i64, i64, i64);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `place`: where a preset puts the box on a `sw` x `sh` screen; the bottom presets clear the taskbar and the
/// meeting app's control bar.
pub fn place(preset: &str, sw: i64, sh: i64, o: &Overlay) -> Geo {
    let (margin, bottom_gap) = (24, 110);
    let (w, h) = (
        o.w.min(sw.saturating_sub(2 * margin)),
        o.h.min(sh.div_euclid(2)),
    );
    match preset {
        "top" => ((sw - w).div_euclid(2), 48, w, h),
        "bottom-right" => (sw - w - margin, sh - h - bottom_gap, w, h),
        "bottom-left" => (margin, sh - h - bottom_gap, w, h),
        "right" => {
            let (w, h) = (420.min(sw.div_euclid(3)), sh.div_euclid(2));
            (sw - w - margin, (sh - h).div_euclid(2), w, h)
        }
        "custom" if o.x >= 0 && o.y >= 0 => (o.x, o.y, o.w, o.h),
        _ => ((sw - w).div_euclid(2), sh - h - bottom_gap, w, h),
    }
}

fn font_px(o: &Overlay) -> f64 {
    CAPTION_PX * o.font_size as f64 / 22.0
}

/// Lines and paragraph: a fixed number of rows, the newest words on the bottom row.
fn rolling(o: &Overlay) -> bool {
    o.layout == "lines" || o.layout == "paragraph"
}

fn row_px(o: &Overlay, scale: f64) -> f64 {
    font_px(o) * LINE * scale
}

fn pad_y(o: &Overlay, scale: f64) -> f64 {
    let label = if o.layout == "lines" { LABEL_ROW } else { 0.0 };
    (PAD_Y + label) * scale
}

fn rows_height(o: &Overlay, rows: i64, scale: f64) -> i64 {
    (rows as f64 * row_px(o, scale) + pad_y(o, scale)).round() as i64
}

/// `apply` and `fit_height`: a rolling box is exactly `rows` rows tall (a dragged one keeps its bottom edge), the
/// sentences one tall enough for its kept sentences.
fn fit(o: &mut Overlay, scale: f64) {
    if rolling(o) {
        let h = rows_height(o, o.rows, scale);
        if o.preset == "custom" && o.y >= 0 && h != o.h {
            o.y = o.y.saturating_add(o.h).saturating_sub(h).max(0);
        }
        o.h = h;
        return;
    }
    let px = font_px(o);
    let mut per = px * LINE + (px / 2.0).max(4.0);
    if o.show_source {
        per += source_px(o) * LINE + (px / 3.0).max(2.0);
    }
    let need = (((o.history + 1) as f64 * per + PAD_Y + LABEL_ROW) * scale).round() as i64;
    o.h = o.h.max(need);
}

fn source_px(o: &Overlay) -> f64 {
    SOURCE_PX * o.source_scale / 0.6 * o.font_size as f64 / 22.0
}

/// The colour of a speaker's label, 1 to 6: a number picks by itself, any other name by the sum of its code points.
fn speaker_color(spk: &str) -> u8 {
    let n: i64 = if !spk.is_empty() && spk.bytes().all(|b| b.is_ascii_digit()) {
        spk.bytes()
            .fold(0, |n, b| (n * 10 + i64::from(b - b'0')) % 6)
    } else {
        spk.chars()
            .map(|c| i64::from(u32::from(c) % 6))
            .sum::<i64>()
            % 6
    };
    ((n - 1).rem_euclid(6) + 1) as u8
}

/// The last ~`n` characters of `text`, from a word start, "…" in front when something was cut.
fn tail(text: &str, n: i64) -> String {
    let chars: Vec<char> = text.chars().collect();
    if n <= 0 {
        return String::new();
    }
    if chars.len() as i64 <= n {
        return text.to_owned();
    }
    let cut: Vec<char> = chars[chars.len() - n as usize..].to_vec();
    let rest = match cut.iter().position(|&c| c == ' ') {
        Some(space) if space < cut.len() - 1 => &cut[space + 1..],
        _ => &cut[..],
    };
    format!("…{}", rest.iter().collect::<String>())
}

/// Who said a row, as its label shows them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Who {
    pub name: String,
    /// The speaker token, 1 to 6.
    pub color: u8,
}

/// One row of an overlay: `src` (an original), `src_live` (the original being heard), `dst` (a translation) or
/// `tail` (faint: speech not final yet, or "…").
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub kind: &'static str,
    pub text: String,
    /// The caption line or paragraph it belongs to.
    pub block: usize,
    /// The newest translation, the one to read now.
    pub now: bool,
    /// The speaker's label, on the first row after the speaker changed.
    pub who: Option<Who>,
    /// Goes on at the end of the row before it.
    pub join: bool,
}

/// What an overlay window draws.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OverlayView {
    pub dir: &'static str,
    pub layout: String,
    pub editing: bool,
    /// Text sizes in CSS pixels.
    pub font_px: f64,
    pub src_px: f64,
    /// How solid the box's background is.
    pub opacity: f64,
    pub rows: Vec<Row>,
}

/// An overlay's window, as the overlays drive it.
pub trait Surface: Send + Sync {
    /// The primary screen's width and height in physical pixels, and its scale factor.
    fn screen(&self) -> (i64, i64, f64);
    fn show(&self);
    fn hide(&self);
    /// Puts the caption box there (physical pixels); the window adds its see-through edge.
    fn place(&self, geo: Geo);
    /// The caption box now; `None` when the window cannot tell.
    fn geometry(&self) -> Option<Geo>;
    /// `true`: takes the mouse and may be focused (edit mode); `false`: clicks pass through, never focused.
    fn take_mouse(&self, on: bool);
    fn send(&self, view: &OverlayView);
}

fn dir_name(dir: Direction) -> &'static str {
    match dir {
        Direction::Listen => "listen",
        Direction::Speak => "speak",
    }
}

fn index(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

struct Caption {
    dir: Direction,
    cfg: Overlay,
    scale: f64,
    screen: (i64, i64),
    captions: Captions,
    paras: Paragraphs,
    genders: HashMap<String, Option<String>>,
    /// The direction's caption switch.
    enabled: bool,
    shown: bool,
    dirty: bool,
    /// Where the box was when edit mode began.
    start: Option<Geo>,
}

impl Caption {
    fn new(dir: Direction, mut cfg: Overlay, enabled: bool, screen: (i64, i64, f64)) -> Caption {
        fit(&mut cfg, screen.2);
        Caption {
            dir,
            cfg,
            scale: screen.2,
            screen: (screen.0, screen.1),
            captions: Captions::default(),
            paras: Paragraphs::new(),
            genders: HashMap::new(),
            enabled,
            shown: false,
            dirty: true,
            start: None,
        }
    }

    fn geo(&self) -> Geo {
        place(&self.cfg.preset, self.screen.0, self.screen.1, &self.cfg)
    }

    fn paragraph(&self) -> bool {
        self.cfg.layout == "paragraph"
    }

    /// `app.py on_event`'s share for the overlays.
    fn feed(&mut self, event: &Event, now: f64) {
        let listen = self.dir == Direction::Listen;
        match event {
            Event::Src(_)
            | Event::Dst(_)
            | Event::Same(_)
            | Event::DstPartial(_)
            | Event::SrcPartial(_)
            | Event::Endpoint
            | Event::Fin
            | Event::Speaker(_) => self.take(event, now),
            Event::Pause(_) | Event::SamePartial(_) | Event::DstSpeaker(_) if listen => {
                self.take(event, now)
            }
            Event::Pitch(p) if listen && !p.speaker.is_empty() => {
                let gender = p.gender.clone().filter(|g| g == "m" || g == "f");
                if self.genders.get(&p.speaker).cloned().flatten() != gender {
                    self.genders.insert(p.speaker.clone(), gender);
                    self.dirty = true;
                }
            }
            Event::Started(_) | Event::Target(..) => {
                // speakers are numbered anew on every connection
                self.captions.new_connection();
                self.paras.new_connection();
                self.genders.clear();
            }
            _ => {}
        }
    }

    fn take(&mut self, event: &Event, now: f64) {
        let mut changed = self.captions.feed(event, now);
        if self.paras.feed(event, now) && self.paragraph() {
            changed = true;
        }
        self.dirty |= changed;
    }

    fn want_visible(&self, now: f64, hide_after: f64, editing: bool) -> bool {
        if !(self.cfg.visible && self.enabled) {
            return false;
        }
        if editing {
            return true;
        }
        // only final text is drawn: no empty box for a draft
        let updated = if self.paragraph() {
            if self.paras.empty() {
                return false;
            }
            self.paras.updated()
        } else {
            if self.captions.empty(false) && self.captions.same_tail().is_empty() {
                return false;
            }
            self.captions.updated()
        };
        hide_after <= 0.0 || now - updated < hide_after
    }

    fn who(&self, spk: &str) -> Who {
        Who {
            name: speaker_name(spk, self.genders.get(spk).cloned().flatten().as_deref()),
            color: speaker_color(spk),
        }
    }

    fn view(&self, editing: bool) -> OverlayView {
        let rows = if self.paragraph() {
            self.paragraph_rows()
        } else {
            self.line_rows(editing)
        };
        OverlayView {
            dir: dir_name(self.dir),
            layout: self.cfg.layout.clone(),
            editing,
            font_px: font_px(&self.cfg),
            src_px: source_px(&self.cfg),
            opacity: self.cfg.opacity.clamp(0.3, 1.0),
            rows,
        }
    }

    /// `render`'s rows for the lines and sentences layouts, every word final.
    fn line_rows(&self, editing: bool) -> Vec<Row> {
        let c = &self.captions;
        let lines = c.lines(c.keep(), false);
        let bilingual = self.cfg.show_source;
        let mut rows: Vec<(&'static str, String, usize)> = Vec::new();
        for (i, ln) in lines.iter().enumerate() {
            if bilingual && !ln.src.is_empty() {
                let kind = if ln.live && ln.dst.is_empty() {
                    "src_live"
                } else {
                    "src"
                };
                rows.push((kind, ln.src.clone(), i));
            }
            if !ln.dst.is_empty() {
                rows.extend(
                    split_sentences(&fillers::live(&ln.dst))
                        .into_iter()
                        .map(|s| ("dst", s, i)),
                );
            } else if !bilingual && (!ln.src.is_empty() || !ln.dst.is_empty()) {
                rows.push(("dots", "…".into(), i)); // heard, translation on its way
            }
        }
        let sentences: Vec<usize> = (0..rows.len()).filter(|&k| rows[k].0 == "dst").collect();
        let keep = usize::try_from(self.cfg.history).unwrap_or(0) + 1;
        if !rolling(&self.cfg) && sentences.len() > keep {
            // an original stays with its translation
            let mut start = sentences[sentences.len() - keep];
            while start > 0 && rows[start - 1].0 != "dst" && rows[start - 1].2 == rows[start].2 {
                start -= 1;
            }
            rows.drain(..start);
        }
        let newest = rows.iter().rposition(|r| r.0 == "dst");
        let mut busy =
            !rolling(&self.cfg) && c.hearing() && rows.last().is_none_or(|r| r.0 != "dots");
        let same = c.same_tail();
        if !same.is_empty() {
            busy = false;
            let live_i = lines.last().filter(|l| l.live).map(|_| lines.len() - 1);
            if rows
                .last()
                .is_some_and(|r| r.0 == "dots" && Some(r.2) == live_i)
            {
                rows.pop(); // the words themselves are here
            }
            if live_i.is_some()
                && rows
                    .last()
                    .is_some_and(|r| r.0 == "dst" && Some(r.2) == live_i)
            {
                rows.push(("same_join", same.to_owned(), live_i.unwrap_or_default()));
            } else {
                rows.push(("same", same.to_owned(), live_i.unwrap_or(lines.len())));
            }
        }
        let mut out: Vec<Row> = Vec::with_capacity(rows.len() + 2);
        let mut shown_spk: Option<String> = None;
        for (k, (kind, text, i)) in rows.iter().enumerate() {
            let mut spk = match lines.get(*i) {
                Some(line) => line.speaker.clone(),
                None => c.speaker().map(str::to_owned),
            };
            if *kind == "same_join" {
                spk = shown_spk.clone(); // the same sentence: no label in the middle of it
            }
            let mut who = None;
            if self.cfg.show_speaker
                && spk.is_some()
                && spk != shown_spk
                && (k == 0 || rows[k - 1].2 != *i)
            {
                who = spk.as_deref().map(|s| self.who(s));
                shown_spk = spk;
            }
            out.push(Row {
                kind: match *kind {
                    "dots" | "same" | "same_join" => "tail",
                    other => other,
                },
                text: text.clone(),
                block: *i,
                now: Some(k) == newest,
                who,
                join: *kind == "same_join",
            });
        }
        if busy {
            let joined = !out.is_empty();
            out.push(Row {
                kind: "tail",
                text: if joined { " …" } else { "…" }.into(),
                block: lines.len(),
                now: false,
                who: None,
                join: joined,
            });
        }
        if editing && lines.is_empty() {
            let sample = |kind, text: &str, now| Row {
                kind,
                text: text.into(),
                block: 0,
                now,
                who: None,
                join: false,
            };
            if bilingual {
                out.push(sample("src", "Câu gốc hiện ở đây, nhỏ hơn", false));
            }
            out.push(sample("dst", "Phụ đề dịch hiện ở đây.", true));
        }
        out
    }

    /// `_draw_paragraphs`: oldest to newest, each labelled, the one being said ending with its unstable words.
    fn paragraph_rows(&self) -> Vec<Row> {
        let ps = &self.paras;
        let bilingual = self.cfg.show_source;
        let (src_part, same_part) = (ps.src_part(), ps.same_part());
        let shown: Vec<_> = ps
            .paras()
            .into_iter()
            .filter(|p| {
                !p.src.is_empty()
                    || !p.dst.is_empty()
                    || (!p.done && (!same_part.is_empty() || !src_part.is_empty()))
            })
            .collect();
        // only about what the box can show: a paragraph can be thousands of characters
        let per = (0.55 * font_px(&self.cfg) * self.scale).max(4.0);
        let in_box = self.cfg.rows.max(1) as f64 * (self.cfg.w as f64 / per).max(10.0);
        let budget = (in_box * 1.5) as i64;
        let (mut keep, mut used) = (Vec::new(), 0i64);
        let len = |s: &str| s.chars().count() as i64;
        for p in shown.into_iter().rev() {
            let live = !p.done;
            let dst_len = len(&p.dst) + if live { len(same_part) } else { 0 };
            let src_len = if bilingual {
                len(&p.src) + if live { len(src_part) } else { 0 }
            } else {
                0
            };
            let room = budget - used;
            if dst_len + src_len + 12 > room {
                let share = room as f64 / (dst_len + src_len).max(1) as f64;
                let mut cut = p.clone();
                cut.src = tail(&p.src, (len(&p.src) as f64 * share) as i64);
                cut.dst = tail(&p.dst, (len(&p.dst) as f64 * share) as i64);
                keep.push(cut);
                break;
            }
            used += dst_len + src_len + 12;
            keep.push(p);
        }
        keep.reverse();
        let mut out = Vec::new();
        let last = keep.len().saturating_sub(1);
        for (k, p) in keep.iter().enumerate() {
            let live = !p.done;
            let mut who = p
                .speaker
                .as_deref()
                .filter(|_| self.cfg.show_speaker)
                .map(|s| self.who(s));
            let row = |kind, text: String, who, join| Row {
                kind,
                text,
                block: k,
                now: kind == "dst" && k == last,
                who,
                join,
            };
            let src = format!("{}{}", p.src, if live { src_part } else { "" });
            let src = strip(&src);
            if bilingual && !src.is_empty() {
                let kind = if live && p.dst.is_empty() {
                    "src_live"
                } else {
                    "src"
                };
                out.push(row(kind, src.to_owned(), who.take(), false));
            }
            let dst = fillers::live(strip(&p.dst));
            let unstable = if live {
                fillers::live(strip(same_part))
            } else {
                String::new()
            };
            let empty = dst.is_empty() && unstable.is_empty();
            out.push(row("dst", dst, who, false));
            if !unstable.is_empty() {
                out.push(row("tail", unstable, None, true));
            }
            if empty {
                out.push(row("tail", "…".into(), None, true)); // heard, translation on its way
            }
        }
        out
    }
}

/// A window call to make once the overlays' lock is released.
enum Op {
    Show(usize),
    Hide(usize),
    Place(usize, Geo),
    Mouse(usize, bool),
    Send(usize, Box<OverlayView>),
}

struct State {
    caps: [Caption; 2],
    editing: bool,
    hide_after: f64,
}

struct Shared {
    path: Option<PathBuf>,
    clock: Clock,
    surfaces: [Arc<dyn Surface>; 2],
    // lock order: apply, state; window calls and settings writes are made holding apply only, so they keep their order
    apply: Mutex<()>,
    state: Mutex<State>,
    ticking: AtomicBool,
    /// Told after the settings changed.
    on_saved: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// Both caption overlays; every call may come from any thread, none from the window's own event loop.
#[derive(Clone)]
pub struct Overlays(Arc<Shared>);

/// The keys of an overlay's place in `settings.json`.
const PLACE_KEYS: [&str; 6] = ["preset", "x", "y", "w", "h", "rows"];

fn fields(cfg: &Overlay, keys: &[&str]) -> Vec<(String, Json)> {
    let Json::Object(all) = cfg.to_json() else {
        unreachable!("a dataclass is an object")
    };
    keys.iter()
        .filter_map(|k| get(&all, k).map(|v| (k.to_string(), v.clone())))
        .collect()
}

/// `_release`: the box dragged to `geo` becomes a custom place; a rolling layout's height sets its number of rows.
fn dragged_to(o: &mut Overlay, (x, y, w, h): Geo, scale: f64) {
    // never smaller than Python's `_resize` lets a box get
    let (w, h) = (w.max(MIN_W), h.max(MIN_H));
    o.preset = "custom".into();
    (o.x, o.y, o.w, o.h) = (x, y, w, h);
    if rolling(o) {
        let rows = ((h as f64 - pad_y(o, scale)) / row_px(o, scale)).round();
        o.rows = (rows as i64).clamp(1, ROWS_MAX);
    }
}

fn section(dir: Direction) -> &'static str {
    match dir {
        Direction::Listen => "listen_overlay",
        Direction::Speak => "speak_overlay",
    }
}

fn parse_dir(dir: &str) -> Result<Direction, String> {
    match dir {
        "listen" => Ok(Direction::Listen),
        "speak" => Ok(Direction::Speak),
        other => Err(format!("Không có phụ đề “{other}”.")),
    }
}

impl Overlays {
    /// `path`: the settings file a place is saved to; `None` saves nothing (the replay).
    pub fn new(
        cfg: &Settings,
        path: Option<PathBuf>,
        surfaces: [Arc<dyn Surface>; 2],
        clock: Clock,
    ) -> Overlays {
        let cap = |dir, o: &Overlay, d: &mt_core::settings::Direction, s: &Arc<dyn Surface>| {
            Caption::new(dir, o.clone(), d.captions, s.screen())
        };
        let caps = [
            cap(
                Direction::Listen,
                &cfg.listen_overlay,
                &cfg.listen,
                &surfaces[0],
            ),
            cap(
                Direction::Speak,
                &cfg.speak_overlay,
                &cfg.speak,
                &surfaces[1],
            ),
        ];
        for (cap, surface) in caps.iter().zip(&surfaces) {
            surface.place(cap.geo());
        }
        Overlays(Arc::new(Shared {
            path,
            clock,
            surfaces,
            apply: Mutex::new(()),
            state: Mutex::new(State {
                caps,
                editing: false,
                hide_after: cfg.hide_after_s,
            }),
            ticking: AtomicBool::new(false),
            on_saved: Mutex::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    fn run(&self, ops: Vec<Op>) {
        let s = &self.0.surfaces;
        for op in ops {
            match op {
                Op::Show(i) => s[i].show(),
                Op::Hide(i) => s[i].hide(),
                Op::Place(i, geo) => s[i].place(geo),
                Op::Mouse(i, on) => s[i].take_mouse(on),
                Op::Send(i, view) => s[i].send(&view),
            }
        }
    }

    /// An engine event of a direction; drawn at the next [`Overlays::tick`].
    pub fn feed(&self, dir: Direction, event: &Event) {
        let now = (self.0.clock)();
        self.state().caps[index(dir)].feed(event, now);
    }

    pub fn view(&self, dir: Direction) -> OverlayView {
        let st = self.state();
        st.caps[index(dir)].view(st.editing)
    }

    /// The view of `"listen"` or `"speak"`, for a window that just opened.
    pub fn view_of(&self, dir: &str) -> Result<OverlayView, String> {
        Ok(self.view(parse_dir(dir)?))
    }

    /// The direction's caption switch (the main window's "Phụ đề").
    pub fn set_enabled(&self, dir: Direction, on: bool) {
        let mut st = self.state();
        let cap = &mut st.caps[index(dir)];
        cap.enabled = on;
        cap.dirty = true;
    }

    /// Shows or hides each overlay, and sends what changed: one draw for every event since the last tick.
    pub fn tick(&self) {
        let _order = lock(&self.0.apply);
        let now = (self.0.clock)();
        let ops = {
            let mut st = self.state();
            let (editing, hide_after) = (st.editing, st.hide_after);
            let mut ops = Vec::new();
            for (i, cap) in st.caps.iter_mut().enumerate() {
                let want = cap.want_visible(now, hide_after, editing);
                if want && (cap.dirty || !cap.shown) {
                    ops.push(Op::Send(i, Box::new(cap.view(editing))));
                }
                if want != cap.shown {
                    cap.shown = want;
                    if want {
                        ops.push(Op::Mouse(i, editing));
                        ops.push(Op::Show(i));
                    } else {
                        ops.push(Op::Hide(i));
                    }
                }
                cap.dirty = false;
            }
            ops
        };
        self.run(ops);
    }

    /// Runs [`Overlays::tick`] every 50 ms until [`Overlays::close`].
    pub fn spawn_tick(&self) {
        if self.0.ticking.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        thread::spawn(move || {
            while me.0.ticking.load(Ordering::SeqCst) {
                me.tick();
                thread::sleep(POLL_EVERY);
            }
        });
    }

    pub fn close(&self) {
        self.0.ticking.store(false, Ordering::SeqCst);
    }

    /// Edit mode on: both boxes shown and taking the mouse. Off: each box moved or resized keeps its new place,
    /// saved as the Python app saves it (`_release`); `Err` says why it was not saved.
    pub fn edit(&self, on: bool) -> Result<(), String> {
        if !on {
            return self.save();
        }
        let _order = lock(&self.0.apply);
        let ops = {
            let mut st = self.state();
            if st.editing {
                return Ok(());
            }
            st.editing = true;
            let mut ops = Vec::new();
            for (i, cap) in st.caps.iter_mut().enumerate() {
                cap.start = Some(cap.geo());
                cap.dirty = true;
                if cap.shown {
                    ops.push(Op::Mouse(i, true));
                }
            }
            ops
        };
        self.run(ops);
        drop(_order);
        self.tick();
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let _order = lock(&self.0.apply);
        // asked of the windows before the lock: each answer comes from the window's own thread
        let now: Vec<Option<Geo>> = self.0.surfaces.iter().map(|s| s.geometry()).collect();
        let (ops, writes) = {
            let mut st = self.state();
            if !st.editing {
                return Ok(());
            }
            st.editing = false;
            let (mut ops, mut writes) = (Vec::new(), Vec::new());
            for (i, cap) in st.caps.iter_mut().enumerate() {
                let start = cap.start.take();
                if let Some(geo) = now[i].filter(|g| Some(*g) != start) {
                    dragged_to(&mut cap.cfg, geo, cap.scale);
                    fit(&mut cap.cfg, cap.scale);
                    writes.push((section(cap.dir), fields(&cap.cfg, &PLACE_KEYS)));
                }
                cap.dirty = true;
                ops.push(Op::Place(i, cap.geo()));
                if cap.shown {
                    ops.push(Op::Mouse(i, false));
                }
            }
            (ops, writes)
        };
        self.run(ops);
        // written in the order the changes were made: `apply` is held
        let written = self.write(writes);
        drop(_order);
        self.tick();
        written
    }

    /// The boxes are in edit mode.
    pub fn editing(&self) -> bool {
        self.state().editing
    }

    /// Esc in edit mode: every box back where it was, nothing saved.
    pub fn cancel(&self) {
        let _order = lock(&self.0.apply);
        let ops = {
            let mut st = self.state();
            if !st.editing {
                return;
            }
            st.editing = false;
            let mut ops = Vec::new();
            for (i, cap) in st.caps.iter_mut().enumerate() {
                cap.start = None;
                cap.dirty = true;
                ops.push(Op::Place(i, cap.geo()));
                if cap.shown {
                    ops.push(Op::Mouse(i, false));
                }
            }
            ops
        };
        self.run(ops);
        drop(_order);
        self.tick();
    }

    /// The layout of `"listen"` or `"speak"` (`lines`, `sentences`, `paragraph`), saved.
    pub fn set_layout(&self, dir: &str, layout: &str) -> Result<(), String> {
        let dir = parse_dir(dir)?;
        if !LAYOUTS.contains(&layout) {
            return Err(format!("Không có bố cục phụ đề “{layout}”."));
        }
        let _order = lock(&self.0.apply);
        // asked of the window before the lock, as in `save`
        let now = self.0.surfaces[index(dir)].geometry();
        let (op, write) = {
            let mut st = self.state();
            let editing = st.editing;
            let cap = &mut st.caps[index(dir)];
            let before = cap.cfg.clone();
            cap.cfg.layout = layout.into();
            fit(&mut cap.cfg, cap.scale);
            cap.dirty = true;
            let mut geo = cap.geo();
            match now.filter(|g| editing && Some(*g) != cap.start) {
                // a drag not saved yet: the box stays where it was dragged, its rows counted in the layout it was
                // dragged in; Enter or Esc still to come
                Some(dragged) => {
                    let mut o = before;
                    dragged_to(&mut o, dragged, cap.scale);
                    o.layout = layout.into();
                    fit(&mut o, cap.scale);
                    geo = place(&o.preset, cap.screen.0, cap.screen.1, &o);
                }
                // the box this makes is not a drag
                None if editing => cap.start = Some(geo),
                None => {}
            }
            (
                Op::Place(index(dir), geo),
                (section(dir), fields(&cap.cfg, &["layout"])),
            )
        };
        self.run(vec![op]);
        let written = self.write(vec![write]);
        drop(_order);
        self.tick();
        written
    }

    /// The overlay's settings now, its place included.
    pub fn config(&self, dir: Direction) -> Overlay {
        self.state().caps[index(dir)].cfg.clone()
    }

    /// A setting of the overlay changed in the settings window (`app.py` `set_overlay`): drawn and placed again,
    /// its height fitted, and its section saved.
    pub fn configure(&self, dir: Direction, change: impl Fn(&mut Overlay)) -> Result<(), String> {
        let _order = lock(&self.0.apply);
        // asked of the window before the lock, as in `save`
        let now = self.0.surfaces[index(dir)].geometry();
        let (op, write) = {
            let mut st = self.state();
            let editing = st.editing;
            let cap = &mut st.caps[index(dir)];
            let before = cap.cfg.clone();
            change(&mut cap.cfg);
            fit(&mut cap.cfg, cap.scale);
            cap.dirty = true;
            let mut geo = cap.geo();
            match now.filter(|g| editing && Some(*g) != cap.start) {
                // a drag not saved yet stays where it was dragged, its rows counted before the change (as in
                // `set_layout`), unless a preset was picked; Enter still to come
                Some(dragged) if cap.cfg.preset == before.preset => {
                    let mut o = before;
                    dragged_to(&mut o, dragged, cap.scale);
                    change(&mut o);
                    fit(&mut o, cap.scale);
                    geo = place(&o.preset, cap.screen.0, cap.screen.1, &o);
                }
                // the box this makes is not a drag
                _ if editing => cap.start = Some(geo),
                _ => {}
            }
            (
                Op::Place(index(dir), geo),
                (section(dir), fields(&cap.cfg, Overlay::FIELDS)),
            )
        };
        self.run(vec![op]);
        let written = self.write(vec![write]);
        drop(_order);
        self.tick();
        written
    }

    /// Seconds of silence before a box hides; 0 keeps it shown.
    pub fn set_hide_after(&self, seconds: f64) {
        self.state().hide_after = seconds;
    }

    /// A profile's overlays and caption switches in place of these (`_load_cfg`); nothing is saved here.
    pub fn load(&self, cfg: &Settings) {
        let _order = lock(&self.0.apply);
        let ops = {
            let mut st = self.state();
            st.hide_after = cfg.hide_after_s;
            let editing = st.editing;
            let mut ops = Vec::new();
            for (i, cap) in st.caps.iter_mut().enumerate() {
                let (o, d) = match cap.dir {
                    Direction::Listen => (&cfg.listen_overlay, &cfg.listen),
                    Direction::Speak => (&cfg.speak_overlay, &cfg.speak),
                };
                cap.cfg = o.clone();
                fit(&mut cap.cfg, cap.scale);
                cap.enabled = d.captions;
                cap.dirty = true;
                let geo = cap.geo();
                // the profile's places, not a drag, when Enter comes
                if editing {
                    cap.start = Some(geo);
                }
                ops.push(Op::Place(i, geo));
            }
            ops
        };
        self.run(ops);
        drop(_order);
        self.tick();
    }

    /// `f` is called each time an overlay's settings changed (the settings window reads them again).
    pub fn on_saved(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *lock(&self.0.on_saved) = Some(f);
    }

    fn write(&self, writes: Vec<(&'static str, Vec<(String, Json)>)>) -> Result<(), String> {
        if writes.is_empty() {
            return Ok(());
        }
        let written = self.save_sections(writes);
        let told = lock(&self.0.on_saved).clone();
        if let Some(tell) = told {
            tell();
        }
        written
    }

    fn save_sections(
        &self,
        writes: Vec<(&'static str, Vec<(String, Json)>)>,
    ) -> Result<(), String> {
        let Some(path) = &self.0.path else {
            return Ok(());
        };
        let _file = crate::prefs::file_lock();
        for (section, fields) in writes {
            settings::save_section(path, section, &fields).map_err(|e| {
                eprintln!("[overlay] {section} not saved: {e}");
                format!("Không lưu được vị trí phụ đề: {e}")
            })?;
        }
        Ok(())
    }
}

/// An overlay window of the app.
pub struct WindowSurface<R: Runtime> {
    window: WebviewWindow<R>,
    // in edit mode the window is taller below the box by the hint row, which is never part of the box's place
    editing: AtomicBool,
}

impl<R: Runtime> WindowSurface<R> {
    pub fn new(window: WebviewWindow<R>) -> WindowSurface<R> {
        WindowSurface {
            window,
            editing: AtomicBool::new(false),
        }
    }

    fn px(&self, logical: f64) -> i64 {
        (logical * self.window.scale_factor().unwrap_or(1.0)).round() as i64
    }

    fn margin(&self) -> i64 {
        self.px(MARGIN)
    }

    fn extra(&self) -> i64 {
        if self.editing.load(Ordering::SeqCst) {
            self.px(EDIT_ROW)
        } else {
            0
        }
    }

    fn check<T>(&self, what: &str, r: tauri::Result<T>) {
        if let Err(e) = r {
            eprintln!("[overlay] {} {what}: {e}", self.window.label());
        }
    }
}

impl<R: Runtime> Surface for WindowSurface<R> {
    fn screen(&self) -> (i64, i64, f64) {
        match self.window.primary_monitor() {
            Ok(Some(m)) => (
                i64::from(m.size().width),
                i64::from(m.size().height),
                m.scale_factor(),
            ),
            _ => (1920, 1080, 1.0),
        }
    }

    fn show(&self) {
        self.check("not shown", self.window.show());
        self.check("not on top", self.window.set_always_on_top(true));
        if self.editing.load(Ordering::SeqCst) {
            // shown for edit mode: focused now that it can be (see `take_mouse`)
            self.check("not focused", self.window.set_focus());
        }
    }

    fn hide(&self) {
        self.check("not hidden", self.window.hide());
    }

    fn place(&self, (x, y, w, h): Geo) {
        let (m, e) = (self.margin(), self.extra());
        let size = |v: i64| u32::try_from(v.saturating_add(2 * m).max(1)).unwrap_or(u32::MAX);
        let at = |v: i64| i32::try_from(v.saturating_sub(m)).unwrap_or(0);
        self.check(
            "not moved",
            self.window
                .set_position(PhysicalPosition::new(at(x), at(y))),
        );
        self.check(
            "not resized",
            self.window
                .set_size(PhysicalSize::new(size(w), size(h.saturating_add(e)))),
        );
    }

    fn geometry(&self) -> Option<Geo> {
        let (m, e) = (self.margin(), self.extra());
        let at = self.window.outer_position().ok()?;
        let size = self.window.outer_size().ok()?;
        Some((
            i64::from(at.x) + m,
            i64::from(at.y) + m,
            i64::from(size.width) - 2 * m,
            i64::from(size.height) - 2 * m - e,
        ))
    }

    fn take_mouse(&self, on: bool) {
        // the hint row comes and goes with edit mode, the box stays where it is
        let box_now = self.geometry();
        let changed = self.editing.swap(on, Ordering::SeqCst) != on;
        if let Some(geo) = box_now.filter(|_| changed) {
            self.place(geo);
        }
        self.check("focus not set", self.window.set_focusable(on));
        self.check("clicks not set", self.window.set_ignore_cursor_events(!on));
        if on && self.window.is_visible().unwrap_or(false) {
            // Enter and Esc reach the box without a click first; a hidden one is focused by `show`
            self.check("not focused", self.window.set_focus());
        }
    }

    fn send(&self, view: &OverlayView) {
        let label = self.window.label().to_owned();
        self.check(
            "not sent",
            self.window.emit_to(label.as_str(), OVERLAY_EVENT, view),
        );
    }
}
