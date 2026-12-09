//! The settings window (`app.py`'s Thiết bị, Giọng dịch, Phụ đề and Cài đặt tabs, `HotkeyField`, the profiles):
//! reads and changes the session's settings ([`Live`]) and the overlays' ([`Overlays`]), and writes only the keys it
//! changed to `settings.json`, every other key of the file kept.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mt_core::events::Direction;
use mt_core::hotkeys::{hotkey_problem, hotkey_spec, parse_hotkey};
use mt_core::pyjson::{Json, get};
use mt_core::settings::{self, LAYOUTS, Overlay, Settings};
use mt_core::voices::{BUILTIN_VOICES, check_voice, voice_list};
use mt_engine::llm::PROVIDERS;
use mt_platform::Hotkeys;
use serde::Serialize;
use serde_json::Value;

use crate::live::{Change, Live};
use crate::overlay::Overlays;

/// Sent to every window when a setting changed, so each reads them again.
pub const SETTINGS_EVENT: &str = "mt-settings";

static FILE: Mutex<()> = Mutex::new(());

/// Held by every write of the settings file, so one never reads the file before another wrote it.
pub fn file_lock() -> MutexGuard<'static, ()> {
    FILE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a value from the window must be; numbers are clamped to the range of the Python app's control.
#[derive(Clone, Copy)]
enum Kind {
    Flag,
    Num(f64, f64),
    Int(i64, i64),
    /// Whole seconds kept as a float (`hide_after_s`).
    Seconds(i64, i64),
    Text,
    OneOf(&'static [&'static str]),
    /// The id of one of `llm::PROVIDERS`.
    Provider,
    /// Voice names: a list for Listen, one for Speak.
    Voices(bool),
}

/// What changes with a setting besides the file.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    /// The running directions start again (`restart_later`).
    Restart,
    /// The apps' devices follow now (`_update_routing`).
    Routing,
}

/// The settings the window changes through the session, with their checks.
const KEYS: &[(&str, Kind, Then)] = &[
    ("listen.input_volume", Kind::Num(0.2, 2.0), Then::Nothing),
    ("speak.input_volume", Kind::Num(0.2, 2.0), Then::Nothing),
    ("listen.voice_volume", Kind::Num(0.0, 2.0), Then::Nothing),
    ("speak.voice_volume", Kind::Num(0.0, 2.0), Then::Nothing),
    ("cable_auto", Kind::Flag, Then::Routing),
    ("mic_auto", Kind::Flag, Then::Routing),
    ("voice_name", Kind::Voices(true), Then::Restart),
    ("speak_voice_name", Kind::Voices(false), Then::Restart),
    ("voice_per_speaker", Kind::Flag, Then::Nothing),
    ("voice_by_gender", Kind::Flag, Then::Nothing),
    ("overlap_voices", Kind::Flag, Then::Nothing),
    ("tts_speed", Kind::Num(0.7, 1.3), Then::Nothing),
    ("speak_tts_speed", Kind::Num(0.7, 1.3), Then::Nothing),
    ("catch_up", Kind::Num(1.0, 1.5), Then::Nothing),
    ("own_volume", Kind::Num(0.0, 2.0), Then::Nothing),
    ("own_auto_level", Kind::Flag, Then::Nothing),
    ("own_reduce_room", Kind::Flag, Then::Nothing),
    ("terms", Kind::Text, Then::Restart),
    ("translation_terms", Kind::Text, Then::Restart),
    ("hide_after_s", Kind::Seconds(0, 60), Then::Nothing),
    ("transcript_opacity", Kind::Num(0.3, 1.0), Then::Nothing),
    ("notes_opacity", Kind::Num(0.3, 1.0), Then::Nothing),
    ("close_to_tray", Kind::Flag, Then::Nothing),
    ("summary_provider", Kind::Provider, Then::Nothing),
    ("summary_model", Kind::Text, Then::Nothing),
    ("mishear_ai", Kind::Flag, Then::Restart),
    ("fast_finalize", Kind::Flag, Then::Restart),
    ("debug_log", Kind::Flag, Then::Nothing),
    ("save_audio", Kind::Flag, Then::Restart),
];

/// The settings of a caption box (`listen_overlay.<key>`, `speak_overlay.<key>`).
const OVERLAY_KEYS: &[(&str, Kind)] = &[
    (
        "preset",
        Kind::OneOf(&[
            "bottom",
            "top",
            "bottom-right",
            "bottom-left",
            "right",
            "custom",
        ]),
    ),
    ("layout", Kind::OneOf(&LAYOUTS)),
    ("font_size", Kind::Int(10, 48)),
    ("history", Kind::Int(0, settings::HISTORY_MAX)),
    ("rows", Kind::Int(1, settings::ROWS_MAX)),
    ("opacity", Kind::Num(0.3, 1.0)),
    ("show_source", Kind::Flag),
    ("source_scale", Kind::Num(0.4, 1.0)),
    ("show_speaker", Kind::Flag),
    ("typewriter", Kind::Flag),
];

/// The devices, changed as the main window's cards change them.
const DEVICE_KEYS: [&str; 4] = [
    "listen.source",
    "speak.device",
    "listen.voice_out",
    "speak.voice_out",
];

/// The hotkeys the user picks, with the label the window shows (`HOTKEY_LABELS`).
const HOTKEYS: [(&str, &str); 8] = [
    ("run_hotkey", "Bắt đầu / dừng"),
    ("pause_hotkey", "Tạm dừng / tiếp tục"),
    ("lang1_hotkey", "Đổi ngôn ngữ nói 1"),
    ("lang2_hotkey", "Đổi ngôn ngữ nói 2"),
    ("lang3_hotkey", "Đổi ngôn ngữ nói 3"),
    ("edit_hotkey", "Chỉnh vị trí phụ đề"),
    ("transcript_hotkey", "Bản ghi trực tiếp"),
    ("notes_hotkey", "Ghi chú"),
];

/// The app's own keys (`FIXED_HOTKEYS`), never the user's choice.
const FIXED_HOTKEYS: [&str; 4] = ["Ctrl+Alt+V", "Ctrl+Alt+C", "Ctrl+Alt+Up", "Ctrl+Alt+Down"];

const NOT_A_KEY: &str = "Không dùng được phím này làm phím tắt.";

/// One row of the hotkeys list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HotkeyRow {
    /// The setting; empty for a fixed key.
    pub key: &'static str,
    pub label: &'static str,
    /// Empty: turned off.
    pub spec: String,
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProfileRow {
    pub name: String,
    pub active: bool,
    /// The profile as saved.
    pub data: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProviderRow {
    pub id: &'static str,
    pub name: &'static str,
    /// The summary model used when none is set.
    pub model: &'static str,
}

/// What the settings window shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SettingsView {
    pub mode: &'static str,
    /// Every setting under its `settings.json` key, the profiles left out.
    pub settings: Value,
    pub voices: Vec<&'static str>,
    pub providers: Vec<ProviderRow>,
    pub hotkeys: Vec<HotkeyRow>,
    pub profiles: Vec<ProfileRow>,
}

/// A key pressed for a hotkey: whether it was saved, and what to tell the user.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HotkeyAnswer {
    pub saved: bool,
    pub error: bool,
    pub message: String,
    pub view: SettingsView,
}

pub type OnChange = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    path: Option<PathBuf>,
    live: Live,
    overlays: Overlays,
    hotkeys: Option<Arc<dyn Hotkeys>>,
    on_change: OnChange,
}

/// The settings window's commands; every call may come from any thread.
#[derive(Clone)]
pub struct Prefs(Arc<Shared>);

/// A value of the `json` module as serde reads it.
fn value_of(v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Int(i) => Value::from(*i),
        Json::BigInt(d) => d.parse::<f64>().map_or(Value::Null, Value::from),
        Json::Float(f) => serde_json::Number::from_f64(*f).map_or(Value::Null, Value::Number),
        Json::Str(s) => Value::String(s.clone()),
        Json::List(items) => Value::Array(items.iter().map(value_of).collect()),
        Json::Object(entries) => Value::Object(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), value_of(v)))
                .collect(),
        ),
    }
}

fn entries(v: Json) -> Vec<(String, Json)> {
    match v {
        Json::Object(entries) => entries,
        _ => unreachable!("a dataclass is an object"),
    }
}

/// The value under `section.key` or `key` of the settings.
fn value_at(s: &Settings, name: &str) -> Option<Json> {
    let all = entries(s.to_json());
    match name.split_once('.') {
        Some((section, key)) => match get(&all, section)? {
            Json::Object(inner) => get(inner, key).cloned(),
            _ => None,
        },
        None => get(&all, name).cloned(),
    }
}

/// `s` with `name` set to `v`, read back as `settings.load` reads a file, so its clamps hold.
fn with_value(s: &Settings, name: &str, v: Json) -> Settings {
    let mut all = entries(s.to_json());
    let slot = match name.split_once('.') {
        Some((section, key)) => match all.iter_mut().find(|(k, _)| k == section) {
            Some((_, Json::Object(inner))) => inner.iter_mut().find(|(k, _)| k == key),
            _ => None,
        },
        None => all.iter_mut().find(|(k, _)| k == name),
    };
    if let Some((_, old)) = slot {
        *old = v;
    }
    settings::fill(&Json::Object(all)).unwrap_or_else(|_| s.clone())
}

// Python's `round(x, 2)` of a value in a control's range.
fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

/// The value the window sent, checked and clamped as its control in the Python app would.
fn checked(name: &str, kind: Kind, v: &Value) -> Result<Json, String> {
    let wrong = || format!("“{name}” không nhận giá trị {v}.");
    let number = || v.as_f64().filter(|f| f.is_finite()).ok_or_else(wrong);
    Ok(match kind {
        Kind::Flag => Json::Bool(v.as_bool().ok_or_else(wrong)?),
        Kind::Num(lo, hi) => Json::Float(round2(number()?.clamp(lo, hi))),
        // clamped as a float first: no arithmetic on a number past the range
        Kind::Int(lo, hi) => Json::Int(number()?.clamp(lo as f64, hi as f64).trunc() as i64),
        Kind::Seconds(lo, hi) => Json::Float(number()?.clamp(lo as f64, hi as f64).trunc()),
        Kind::Text => Json::Str(v.as_str().ok_or_else(wrong)?.to_string()),
        Kind::Provider => {
            let s = v
                .as_str()
                .filter(|s| PROVIDERS.iter().any(|p| p.id == *s))
                .ok_or_else(wrong)?;
            Json::Str(s.to_string())
        }
        Kind::OneOf(allowed) => {
            let s = v
                .as_str()
                .filter(|s| allowed.contains(s))
                .ok_or_else(wrong)?;
            Json::Str(s.to_string())
        }
        Kind::Voices(many) => {
            let text = v.as_str().ok_or_else(wrong)?;
            check_voices(text, many)?;
            Json::Str(text.to_string())
        }
    })
}

/// `set_voice_name`: a name Soniox does not have is refused here, not by a failing connection later.
fn check_voices(text: &str, many: bool) -> Result<(), String> {
    let names = voice_list(text);
    if !many && names.len() > 1 {
        return Err("Giọng nói chỉ dùng một giọng: hãy nhập một tên hoặc một ID.".into());
    }
    let bad: Vec<&str> = names
        .into_iter()
        .filter(|n| check_voice(n).is_none())
        .collect();
    if bad.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Không có giọng “{}”. Dùng tên sẵn có ({}…) hoặc ID giọng đã clone.",
        bad.join(", "),
        BUILTIN_VOICES[..6].join(", ")
    ))
}

fn set_overlay(o: &mut Overlay, key: &str, v: &Json) {
    match (key, v) {
        ("preset", Json::Str(s)) => o.preset = s.clone(),
        ("layout", Json::Str(s)) => o.layout = s.clone(),
        ("font_size", Json::Int(i)) => o.font_size = *i,
        ("history", Json::Int(i)) => o.history = *i,
        ("rows", Json::Int(i)) => o.rows = *i,
        ("opacity", Json::Float(f)) => o.opacity = *f,
        ("show_source", Json::Bool(b)) => o.show_source = *b,
        ("source_scale", Json::Float(f)) => o.source_scale = *f,
        ("show_speaker", Json::Bool(b)) => o.show_speaker = *b,
        ("typewriter", Json::Bool(b)) => o.typewriter = *b,
        _ => {}
    }
}

fn norm(spec: &str) -> Option<(u32, u32)> {
    parse_hotkey(spec).ok()
}

impl Prefs {
    /// `path`: the settings file; `None` writes nothing (the replay). `hotkeys`: where a new hotkey is tried, never
    /// kept registered; `None` tries nothing.
    pub fn new(
        path: Option<PathBuf>,
        live: Live,
        overlays: Overlays,
        hotkeys: Option<Arc<dyn Hotkeys>>,
        on_change: OnChange,
    ) -> Prefs {
        // the overlays' own saves (a drag, a layout picked on the box) are told to the windows too
        overlays.on_saved(on_change.clone());
        Prefs(Arc::new(Shared {
            path,
            live,
            overlays,
            hotkeys,
            on_change,
        }))
    }

    /// The settings now: the session's, with the overlays' as they hold them (a box dragged since).
    fn current(&self) -> Settings {
        let mut s = self.0.live.settings();
        s.listen_overlay = self.0.overlays.config(Direction::Listen);
        s.speak_overlay = self.0.overlays.config(Direction::Speak);
        s
    }

    pub fn view(&self) -> SettingsView {
        let s = self.current();
        let mut all = entries(s.to_json());
        all.retain(|(k, _)| k != "profiles");
        let mut names: Vec<&String> = s.profiles.iter().map(|(name, _)| name).collect();
        names.sort();
        names.dedup();
        let profiles = names
            .into_iter()
            .map(|name| ProfileRow {
                name: name.clone(),
                active: *name == s.current_profile,
                data: get(&s.profiles, name).map_or(Value::Null, value_of),
            })
            .collect();
        let spec = |key: &str| match value_at(&s, key) {
            Some(Json::Str(spec)) => spec,
            _ => String::new(),
        };
        let user = |key: &'static str| {
            let label = HOTKEYS
                .iter()
                .find(|(k, _)| *k == key)
                .map_or("", |(_, l)| *l);
            HotkeyRow {
                key,
                label,
                spec: spec(key),
                fixed: false,
            }
        };
        let fixed = |spec: &str, label: &'static str| HotkeyRow {
            key: "",
            label,
            spec: spec.into(),
            fixed: true,
        };
        SettingsView {
            mode: self.0.live.status().mode,
            settings: value_of(&Json::Object(all)),
            voices: BUILTIN_VOICES.to_vec(),
            providers: PROVIDERS
                .iter()
                .map(|p| ProviderRow {
                    id: p.id,
                    name: p.name,
                    model: p.summary_model,
                })
                .collect(),
            hotkeys: vec![
                user("run_hotkey"),
                user("pause_hotkey"),
                fixed("Ctrl+Alt+V", "Chuyển giọng thật / giọng dịch"),
                user("lang1_hotkey"),
                user("lang2_hotkey"),
                user("lang3_hotkey"),
                fixed("Ctrl+Alt+C", "Hiện / ẩn phụ đề"),
                user("edit_hotkey"),
                fixed("Ctrl+Alt+Up / Down", "Tốc độ đọc nhanh / chậm"),
                user("transcript_hotkey"),
                user("notes_hotkey"),
            ],
            profiles,
        }
    }

    /// Writes these keys (`section.key` or `key`) of the file; nothing in the replay.
    fn save(&self, fields: Vec<(String, Json)>) -> Result<(), String> {
        let Some(path) = &self.0.path else {
            return Ok(());
        };
        let _file = file_lock();
        settings::save_fields(path, &fields).map_err(|e| {
            eprintln!("[settings] not saved: {e}");
            format!("Không lưu được cài đặt: {e}")
        })
    }

    fn saved_keys(&self, names: &[&str]) -> Result<(), String> {
        let s = self.0.live.settings();
        let fields = names
            .iter()
            .filter_map(|n| value_at(&s, n).map(|v| (n.to_string(), v)))
            .collect();
        let saved = self.save(fields);
        (self.0.on_change)();
        saved
    }

    /// One setting changed in the window (`app.py`'s `set_*`): checked, taken by the session or the overlay,
    /// and saved alone.
    pub fn set(&self, name: &str, value: &Value) -> Result<SettingsView, String> {
        if let Some((section, key)) = name.split_once('.')
            && let Some(dir) = match section {
                "listen_overlay" => Some(Direction::Listen),
                "speak_overlay" => Some(Direction::Speak),
                _ => None,
            }
        {
            let (_, kind) = OVERLAY_KEYS
                .iter()
                .find(|(k, _)| *k == key)
                .filter(|(k, _)| *k != "show_speaker" || dir == Direction::Listen)
                .ok_or_else(|| format!("Không đổi được “{name}”."))?;
            let v = checked(name, *kind, value)?;
            self.0
                .overlays
                .configure(dir, |o| set_overlay(o, key, &v))?;
            return Ok(self.view());
        }
        if DEVICE_KEYS.contains(&name) {
            let (dir, key) = name.split_once('.').expect("a section key");
            self.0.live.set(&Change {
                dir: dir.into(),
                key: key.into(),
                value: value.clone(),
            })?;
            self.saved_keys(&[name])?;
            return Ok(self.view());
        }
        let (_, kind, then) = KEYS
            .iter()
            .find(|(k, _, _)| *k == name)
            .ok_or_else(|| format!("Không đổi được “{name}”."))?;
        let mut v = checked(name, *kind, value)?;
        match (name, &mut v) {
            ("summary_model", Json::Str(s)) => *s = s.trim().to_string(),
            // empty: the voice saved stays (`set_voice_name`)
            ("voice_name" | "speak_voice_name", Json::Str(s)) if voice_list(s).is_empty() => {
                return Ok(self.view());
            }
            _ => {}
        }
        if name == "hide_after_s"
            && let Json::Float(seconds) = v
        {
            self.0.overlays.set_hide_after(seconds);
        }
        self.0.live.update(
            |s| *s = with_value(s, name, v),
            *then == Then::Restart,
            *then == Then::Routing,
        );
        self.saved_keys(&[name])?;
        Ok(self.view())
    }

    /// App-wide keys the app itself changes (the compact bar's place), never the webview: taken by the session and
    /// saved alone.
    pub fn keep(&self, names: &[&str], change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        self.0.live.update(change, false, false);
        self.saved_keys(names)
    }

    /// A card of the main window changed a choice (`session_set`): saved under the same key.
    pub fn card_changed(&self, change: &Change) -> Result<(), String> {
        let key = format!("{}.{}", change.dir, change.key);
        if key == "speak.mode" {
            // the mode to go back to from the real voice changes with it
            return self.saved_keys(&["speak.mode", "speak.last_mode"]);
        }
        self.saved_keys(&[&key])
    }

    /// Why `spec` cannot be the hotkey `key` (`app.py` `hotkey_conflict`).
    fn conflict(&self, key: &str, spec: &str) -> Option<String> {
        if let Some(problem) = hotkey_problem(spec) {
            return Some(problem.into());
        }
        let want = norm(spec);
        if FIXED_HOTKEYS.iter().any(|f| norm(f) == want) {
            return Some(format!("{spec} đang dùng cho việc khác của app."));
        }
        let s = self.0.live.settings();
        HOTKEYS
            .iter()
            .filter(|(other, _)| *other != key)
            .find(|(other, _)| match value_at(&s, other) {
                Some(Json::Str(v)) => !v.is_empty() && norm(&v) == want,
                _ => false,
            })
            .map(|(_, label)| format!("{spec} đang dùng cho “{label}”."))
    }

    /// Keys pressed for the hotkey `key` (`HotkeyField._key`): `mods` as `MOD_*` flags, `vk` a virtual-key code.
    /// Delete or Backspace alone turns it off; a clash is not saved.
    pub fn hotkey(&self, key: &str, mods: u32, vk: u32) -> Result<HotkeyAnswer, String> {
        let (_, label) = HOTKEYS
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(|| format!("Không có phím tắt “{key}”."))?;
        let answer = |saved, error, message: String| HotkeyAnswer {
            saved,
            error,
            message,
            view: self.view(),
        };
        let store = |spec: &str| {
            let v = Json::Str(spec.into());
            self.0
                .live
                .update(|s| *s = with_value(s, key, v), false, false);
            self.saved_keys(&[key])
        };
        if mods == 0 && (vk == 0x08 || vk == 0x2E) {
            store("")?;
            return Ok(answer(true, false, format!("Đã tắt phím “{label}”.")));
        }
        let spec = hotkey_spec(mods, vk);
        if spec.is_empty() {
            return Ok(answer(false, true, NOT_A_KEY.into()));
        }
        if let Some(problem) = self.conflict(key, &spec) {
            return Ok(answer(false, true, problem));
        }
        store(&spec)?;
        if self.taken(&spec) {
            return Ok(answer(
                true,
                true,
                format!("{spec} đang bị app khác (hoặc Windows) dùng: chọn phím khác."),
            ));
        }
        Ok(answer(true, false, format!("Đã đặt {spec}.")))
    }

    /// Whether another app holds `spec`: registered once and let go at once.
    fn taken(&self, spec: &str) -> bool {
        let Some(hotkeys) = &self.0.hotkeys else {
            return false;
        };
        match hotkeys.register(vec![(spec.to_string(), Box::new(|| {}))]) {
            Ok(mut trial) => {
                let taken = !trial.failed().is_empty();
                trial.stop();
                taken
            }
            Err(e) => {
                eprintln!("[settings] {spec} not tried: {e}");
                false
            }
        }
    }

    /// The settings now as a profile named `name` (`save_profile`, `save_profile_as`), in use from now on.
    pub fn save_profile(&self, name: &str, overwrite: bool) -> Result<SettingsView, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Nhập tên cho hồ sơ.".into());
        }
        let s = self.current();
        if !overwrite && get(&s.profiles, name).is_some() {
            return Err(format!("Đã có hồ sơ “{name}”."));
        }
        let snap = settings::snapshot(&s);
        self.0.live.update(
            |c| {
                match c.profiles.iter_mut().find(|(k, _)| k == name) {
                    Some((_, v)) => *v = snap,
                    None => c.profiles.push((name.to_string(), snap)),
                }
                c.current_profile = name.to_string();
            },
            false,
            false,
        );
        self.saved_keys(&["profiles", "current_profile"])?;
        Ok(self.view())
    }

    /// The profile `name` in use (`switch_profile`); `""`: none, the settings as they are.
    pub fn use_profile(&self, name: &str) -> Result<SettingsView, String> {
        if name.is_empty() {
            self.0
                .live
                .update(|c| c.current_profile.clear(), false, false);
            self.saved_keys(&["current_profile"])?;
            return Ok(self.view());
        }
        let s = self.current();
        let data = get(&s.profiles, name).ok_or_else(|| format!("Không có hồ sơ “{name}”."))?;
        let mut new = settings::apply_profile(&s, data)
            .map_err(|_| format!("Hồ sơ “{name}” bị hỏng, không dùng được."))?;
        new.current_profile = name.to_string();
        self.0.live.load(new.clone())?;
        self.0.overlays.load(&new);
        // every key, one by one: a key the file has and the settings do not is kept; the boxes as fitted
        let mut fields = Vec::new();
        for (key, value) in entries(self.current().to_json()) {
            match value {
                Json::Object(inner) if key != "profiles" => {
                    for (k, v) in inner {
                        fields.push((format!("{key}.{k}"), v));
                    }
                }
                v => fields.push((key, v)),
            }
        }
        let saved = self.save(fields);
        (self.0.on_change)();
        saved?;
        Ok(self.view())
    }

    /// The profile `name` gone (`delete_profile`); the settings stay as they are.
    pub fn delete_profile(&self, name: &str) -> Result<SettingsView, String> {
        if get(&self.0.live.settings().profiles, name).is_none() {
            return Err(format!("Không có hồ sơ “{name}”."));
        }
        self.0.live.update(
            |c| {
                c.profiles.retain(|(k, _)| k != name);
                if c.current_profile == name {
                    c.current_profile.clear();
                }
            },
            false,
            false,
        );
        self.saved_keys(&["profiles", "current_profile"])?;
        Ok(self.view())
    }
}
