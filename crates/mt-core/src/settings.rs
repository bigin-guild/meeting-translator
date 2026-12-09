//! App settings, saved as JSON in the user's profile: `mt/settings.py`, reading and writing the same file.

use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

use crate::pyjson::{self, Json, get};

pub const QUICK_LANGS: usize = 3;
pub const SPEAK_MODES: [&str; 3] = ["real", "key", "always"];
pub const HISTORY_MAX: i64 = 10;
pub const LAYOUTS: [&str; 3] = ["lines", "sentences", "paragraph"];
pub const ROWS_MAX: i64 = 12;

/// The exception the Python module lets through where Rust returns `Err`, by its Python class; `Unsupported` where
/// Python computes with an integer past `i128`, which the port refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyError {
    ValueError,
    TypeError,
    AttributeError,
    OverflowError,
    ZeroDivisionError,
    RecursionError,
    UnicodeDecodeError,
    RuntimeError,
    Unsupported,
}

impl PyError {
    pub fn name(self) -> &'static str {
        match self {
            PyError::ValueError => "ValueError",
            PyError::TypeError => "TypeError",
            PyError::AttributeError => "AttributeError",
            PyError::OverflowError => "OverflowError",
            PyError::ZeroDivisionError => "ZeroDivisionError",
            PyError::RecursionError => "RecursionError",
            PyError::UnicodeDecodeError => "UnicodeDecodeError",
            PyError::RuntimeError => "RuntimeError",
            PyError::Unsupported => "Unsupported",
        }
    }
}

/// An object's entries in order, as `json.loads` gives a `dict`.
pub type Object = Vec<(String, Json)>;

// `_fill`'s conversion of one value read from the file: `Ok(None)` keeps the default.
trait Field: Sized {
    fn take(v: &Json) -> Result<Option<Self>, PyError>;
    fn dump(&self) -> Json;
}

impl Field for bool {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        Ok(match v {
            Json::Bool(b) => Some(*b),
            _ => None,
        })
    }
    fn dump(&self) -> Json {
        Json::Bool(*self)
    }
}

impl Field for i64 {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        Ok(match v {
            Json::Bool(b) => Some(i64::from(*b)),
            Json::Int(i) => Some(*i),
            // Past i64 (a big integer, or a float such as 1e19) Python keeps the exact integer; Rust saturates it,
            // which differs from Python in the unclamped fields (ticket F3).
            Json::BigInt(d) => Some(if d.starts_with('-') {
                i64::MIN
            } else {
                i64::MAX
            }),
            Json::Float(f) if f.is_nan() => return Err(PyError::ValueError),
            Json::Float(f) if f.is_infinite() => return Err(PyError::OverflowError),
            Json::Float(f) => Some(f.trunc() as i64),
            _ => None,
        })
    }
    fn dump(&self) -> Json {
        Json::Int(*self)
    }
}

impl Field for f64 {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        Ok(match v {
            Json::Bool(b) => Some(f64::from(u8::from(*b))),
            Json::Int(i) => Some(*i as f64),
            Json::BigInt(d) => {
                let f: f64 = d.parse().expect("integer digits");
                if f.is_infinite() {
                    return Err(PyError::OverflowError);
                }
                Some(f)
            }
            Json::Float(f) => Some(*f),
            _ => None,
        })
    }
    fn dump(&self) -> Json {
        Json::Float(*self)
    }
}

impl Field for String {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        Ok(match v {
            Json::Str(s) => Some(s.clone()),
            _ => None,
        })
    }
    fn dump(&self) -> Json {
        Json::Str(self.clone())
    }
}

impl Field for Vec<String> {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        Ok(match v {
            Json::List(items) => Some(
                items
                    .iter()
                    .map(|c| match c {
                        Json::Str(s) => s.clone(),
                        _ => String::new(),
                    })
                    .collect(),
            ),
            _ => None,
        })
    }
    fn dump(&self) -> Json {
        Json::List(self.iter().map(|s| Json::Str(s.clone())).collect())
    }
}

impl Field for Object {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        Ok(match v {
            Json::Object(entries) => Some(entries.clone()),
            _ => None,
        })
    }
    fn dump(&self) -> Json {
        Json::Object(self.clone())
    }
}

/// A Python dataclass: fields with defaults, `asdict` order, and `_fill`'s field loop.
macro_rules! dataclass {
    ($(#[$meta:meta])* $name:ident { $($field:ident: $ty:ty = $default:expr,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $(pub $field: $ty,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }

        impl $name {
            /// The field names in Python's order, as `asdict` writes them.
            pub const FIELDS: &'static [&'static str] = &[$(stringify!($field)),*];

            /// `dataclasses.asdict`.
            pub fn to_json(&self) -> Json {
                Json::Object(vec![$((stringify!($field).to_string(), Field::dump(&self.$field)),)*])
            }

            fn read_fields(data: &[(String, Json)]) -> Result<Self, PyError> {
                let mut obj = Self::default();
                $(
                    if let Some(v) = get(data, stringify!($field)) {
                        if let Some(x) = <$ty as Field>::take(v)? {
                            obj.$field = x;
                        }
                    }
                )*
                Ok(obj)
            }
        }
    };
}

fn st(text: &str) -> String {
    text.to_string()
}

dataclass! {
    /// One translation direction (listen or speak).
    Direction {
        enabled: bool = false,
        translate: bool = true,
        captions: bool = true,
        voice: bool = false,
        src: String = st("en"),
        dst: String = st("vi"),
        device: String = String::new(),
        voice_out: String = st("none"),
        source: String = st("system"),
        mode: String = st("always"),
        last_mode: String = st("always"),
        ptt_key: String = st("RCTRL"),
        quick_langs: Vec<String> = vec![String::new(); QUICK_LANGS],
        voice_volume: f64 = 1.0,
        input_volume: f64 = 1.0,
    }
}

impl Direction {
    pub fn ptt(&self) -> bool {
        self.mode == "key"
    }
}

dataclass! {
    /// A caption window's place and look.
    Overlay {
        preset: String = st("bottom"),
        x: i64 = -1,
        y: i64 = -1,
        w: i64 = 900,
        h: i64 = 140,
        font_size: i64 = 22,
        opacity: f64 = 0.82,
        history: i64 = 2,
        show_source: bool = false,
        source_scale: f64 = 0.6,
        show_speaker: bool = true,
        visible: bool = true,
        typewriter: bool = true,
        layout: String = st("lines"),
        rows: i64 = 4,
    }
}

dataclass! {
    /// Everything `settings.json` holds.
    Settings {
        listen: Direction = Direction {
            enabled: true,
            captions: true,
            voice: false,
            src: st("auto"),
            dst: st("vi"),
            voice_out: st("none"),
            ..Direction::default()
        },
        speak: Direction = Direction {
            enabled: false,
            captions: true,
            voice: true,
            src: st("vi"),
            dst: st("en"),
            voice_out: st("CABLE Input"),
            quick_langs: vec![st("en"), String::new(), String::new()],
            ..Direction::default()
        },
        listen_overlay: Overlay = Overlay { preset: st("bottom"), h: 190, show_source: true, ..Overlay::default() },
        speak_overlay: Overlay = Overlay {
            preset: st("top"),
            w: 640,
            h: 90,
            font_size: 16,
            history: 0,
            rows: 2,
            ..Overlay::default()
        },
        tts_speed: f64 = 1.1,
        speak_tts_speed: f64 = 1.1,
        catch_up: f64 = 1.2,
        voice_name: String = st("Adrian"),
        speak_voice_name: String = st("Adrian"),
        voice_per_speaker: bool = false,
        voice_by_gender: bool = false,
        overlap_voices: bool = false,
        terms: String = String::new(),
        translation_terms: String = String::new(),
        hide_after_s: f64 = 6.0,
        original_volume: f64 = 1.0,
        duck_only: bool = true,
        cable_auto: bool = true,
        mic_auto: bool = true,
        own_volume: f64 = 1.0,
        own_auto_level: bool = true,
        own_reduce_room: bool = true,
        save_transcript: bool = true,
        fast_finalize: bool = false,
        transcript_dir: String = String::new(),
        debug_log: bool = false,
        save_audio: bool = false,
        mishear_ai: bool = true,
        compact: bool = false,
        compact_x: i64 = -1,
        compact_y: i64 = -1,
        summary_provider: String = st("anthropic"),
        summary_model: String = String::new(),
        hotkeys: bool = true,
        run_hotkey: String = st("Ctrl+Alt+S"),
        pause_hotkey: String = st("Ctrl+Alt+P"),
        edit_hotkey: String = st("Ctrl+Alt+E"),
        lang1_hotkey: String = st("Ctrl+Alt+1"),
        lang2_hotkey: String = st("Ctrl+Alt+2"),
        lang3_hotkey: String = st("Ctrl+Alt+3"),
        transcript_hotkey: String = st("Ctrl+Alt+L"),
        transcript_opacity: f64 = 0.9,
        transcript_geometry: String = String::new(),
        notes_hotkey: String = st("Ctrl+Alt+N"),
        notes_opacity: f64 = 0.9,
        notes_font: i64 = 12,
        notes_geometry: String = String::new(),
        close_to_tray: bool = true,
        tray_hint_shown: bool = false,
        profiles: Object = Vec::new(),
        current_profile: String = String::new(),
    }
}

impl Field for Direction {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        match v {
            Json::Object(entries) => fill_direction(entries).map(Some),
            _ => Ok(None),
        }
    }
    fn dump(&self) -> Json {
        self.to_json()
    }
}

impl Field for Overlay {
    fn take(v: &Json) -> Result<Option<Self>, PyError> {
        match v {
            Json::Object(entries) => fill_overlay(entries).map(Some),
            _ => Ok(None),
        }
    }
    fn dump(&self) -> Json {
        self.to_json()
    }
}

/// The settings `snapshot` leaves out and `apply_profile` keeps: not part of a profile.
macro_rules! app_wide {
    ($($field:ident),* $(,)?) => {
        pub const APP_WIDE: &[&str] = &[$(stringify!($field)),*];

        fn copy_app_wide(to: &mut Settings, from: &Settings) {
            $(to.$field = from.$field.clone();)*
        }
    };
}

app_wide!(
    hotkeys,
    run_hotkey,
    pause_hotkey,
    edit_hotkey,
    close_to_tray,
    tray_hint_shown,
    debug_log,
    save_audio,
    mishear_ai,
    compact,
    compact_x,
    compact_y,
    summary_provider,
    summary_model,
    lang1_hotkey,
    lang2_hotkey,
    lang3_hotkey,
    transcript_hotkey,
    transcript_opacity,
    transcript_geometry,
    notes_hotkey,
    notes_opacity,
    notes_font,
    notes_geometry,
    profiles,
    current_profile,
    cable_auto,
    mic_auto,
);

// Python's `min(a, b)`: `a` unless `b` is smaller, so a NaN `b` gives `a`.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

// Python's `round(x, 2)`: the exact value rounded to 2 decimals, ties to even.
fn py_round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

fn fill_direction(data: &[(String, Json)]) -> Result<Direction, PyError> {
    let mut obj = Direction::read_fields(data)?;
    if get(data, "mode").is_none() && get(data, "ptt") == Some(&Json::Bool(true)) {
        obj.mode = st("key"); // settings from before the three modes: push-to-talk was a switch
    }
    if !SPEAK_MODES.contains(&obj.mode.as_str()) {
        obj.mode = st("always");
    }
    obj.quick_langs.resize(QUICK_LANGS, String::new());
    if obj.last_mode != "key" && obj.last_mode != "always" {
        obj.last_mode = st("always");
    }
    Ok(obj)
}

fn fill_overlay(data: &[(String, Json)]) -> Result<Overlay, PyError> {
    let mut obj = Overlay::read_fields(data)?;
    if get(data, "history").is_none() {
        // "lines" counted the sentence being spoken
        match get(data, "lines") {
            Some(Json::Bool(b)) => obj.history = i64::from(*b) - 1,
            Some(Json::Int(i)) => obj.history = i.saturating_sub(1),
            Some(Json::BigInt(d)) => obj.history = if d.starts_with('-') { 0 } else { HISTORY_MAX },
            _ => {}
        }
    }
    obj.history = obj.history.clamp(0, HISTORY_MAX);
    if get(data, "layout").is_none() && get(data, "h").is_some() {
        // settings from before the lines layout: as many rows as the box held
        let row = obj.font_size as f64 * 1.77;
        if row == 0.0 {
            return Err(PyError::ZeroDivisionError);
        }
        let rows = ((i128::from(obj.h) - 20) as f64 / row).round_ties_even();
        obj.rows = rows.clamp(1.0, ROWS_MAX as f64) as i64;
    }
    obj.rows = obj.rows.clamp(1, ROWS_MAX);
    if !LAYOUTS.contains(&obj.layout.as_str()) {
        obj.layout = st("lines");
    }
    Ok(obj)
}

/// `_fill(Settings, data)`: the settings a parsed file holds, migrated from older versions and clamped; `Err`
/// where Python raises (a value that is not an object, among others).
pub fn fill(data: &Json) -> Result<Settings, PyError> {
    let data = match data {
        Json::Object(entries) => entries,
        // `f.name in data` then `data[f.name]` or `data.get`
        Json::List(items) => {
            let indexed = Settings::FIELDS
                .iter()
                .any(|f| items.contains(&Json::Str(st(f))));
            return Err(if indexed {
                PyError::TypeError
            } else {
                PyError::AttributeError
            });
        }
        Json::Str(text) => {
            let indexed = Settings::FIELDS.iter().any(|f| text.contains(f));
            return Err(if indexed {
                PyError::TypeError
            } else {
                PyError::AttributeError
            });
        }
        _ => return Err(PyError::TypeError),
    };
    let mut obj = Settings::read_fields(data)?;
    // speak always speaks its translation: "no voice" is the "real" mode now
    obj.speak.voice = true;
    let old = !data.is_empty();
    let no_speak = Vec::new();
    let sp = match get(data, "speak") {
        Some(Json::Object(entries)) => entries,
        _ => &no_speak,
    };
    if old && get(sp, "quick_langs").is_none() {
        // settings from before the language keys: today's language first
        let alt = match get(sp, "alt_dst") {
            Some(Json::Str(a)) if *a != obj.speak.dst => a.clone(),
            _ => String::new(),
        };
        obj.speak.quick_langs = vec![obj.speak.dst.clone(), alt];
        obj.speak.quick_langs.resize(QUICK_LANGS, String::new());
    }
    if old && get(data, "speak_voice_name").is_none() {
        obj.speak_voice_name = obj.voice_name.clone();
    }
    if old && get(data, "speak_tts_speed").is_none() {
        obj.speak_tts_speed = obj.tts_speed;
    }
    obj.tts_speed = py_round2(py_max(0.7, py_min(1.3, obj.tts_speed)));
    obj.speak_tts_speed = py_round2(py_max(0.7, py_min(1.3, obj.speak_tts_speed)));
    obj.transcript_opacity = py_round2(py_max(0.3, py_min(1.0, obj.transcript_opacity)));
    obj.notes_opacity = py_round2(py_max(0.3, py_min(1.0, obj.notes_opacity)));
    obj.notes_font = obj.notes_font.clamp(9, 28);
    if old && get(data, "tray_hint_shown").is_none() {
        obj.tray_hint_shown = true; // settings from before the flag: the hint was shown at every close
    }
    Ok(obj)
}

/// The per-meeting part of the settings, stored in a profile.
pub fn snapshot(s: &Settings) -> Json {
    let Json::Object(mut entries) = s.to_json() else {
        unreachable!("a dataclass is an object")
    };
    entries.retain(|(k, _)| !APP_WIDE.contains(&k.as_str()));
    Json::Object(entries)
}

/// A copy of `s` with a profile's values; app-wide fields are kept. Every error of `fill` comes through.
pub fn apply_profile(s: &Settings, data: &Json) -> Result<Settings, PyError> {
    let mut new = fill(data)?;
    copy_app_wide(&mut new, s);
    Ok(new)
}

/// The settings in file `p`; defaults when it is missing, unreadable or not JSON (Python's `OSError` and
/// `ValueError`); `Err` where Python's `load` raises.
pub fn load(p: &Path) -> Result<Settings, PyError> {
    let Ok(bytes) = std::fs::read(p) else {
        return Ok(Settings::default());
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(Settings::default());
    };
    let data = match pyjson::loads(&text) {
        Ok(data) => data,
        Err(e) if e.recursion => return Err(PyError::RecursionError),
        Err(_) => return Ok(Settings::default()),
    };
    match fill(&data) {
        Err(PyError::ValueError) => Ok(Settings::default()),
        other => other,
    }
}

/// The text `save` writes, before line ends: `json.dumps(asdict(s), ensure_ascii=False, indent=2)`; a lone
/// surrogate as its `\udXXX` escape.
pub fn dumps(s: &Settings) -> String {
    pyjson::dumps(&s.to_json())
}

/// Writes `<name>.tmp` and renames it over `p`, with the platform's line ends as Python's text mode writes them.
/// Settings holding a lone surrogate are refused (`InvalidData`) and `p` is left as it was, where Python's `save`
/// raises `UnicodeEncodeError`.
pub fn save(s: &Settings, p: &Path) -> io::Result<()> {
    write_json(&s.to_json(), p)
}

/// Sets `fields` in the object `section` of the settings file `p` and writes it as [`save`] does, every other key
/// and value of the file kept, unknown ones included; a missing file becomes the default settings with them. A file
/// that is not a JSON object is left as it is (`InvalidData`).
pub fn save_section(p: &Path, section: &str, fields: &[(String, Json)]) -> io::Result<()> {
    let mut data = read_object(p)?;
    set_in_section(&mut data, section, fields);
    write_json(&Json::Object(data), p)
}

/// Sets each of `fields` in the settings file `p` as [`save_section`] does: a name `section.key` sets that key in
/// the object `section`, any other name a key of the file itself; every other key and value is kept.
pub fn save_fields(p: &Path, fields: &[(String, Json)]) -> io::Result<()> {
    let mut data = read_object(p)?;
    for (name, value) in fields {
        match name.split_once('.') {
            Some((section, key)) => {
                set_in_section(&mut data, section, &[(key.to_string(), value.clone())]);
            }
            None => match data.iter_mut().find(|(k, _)| k == name) {
                Some((_, v)) => *v = value.clone(),
                None => data.push((name.clone(), value.clone())),
            },
        }
    }
    write_json(&Json::Object(data), p)
}

// The file's entries; the default settings when it is missing.
fn read_object(p: &Path) -> io::Result<Object> {
    let invalid = |why: &str| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {why}", p.display()),
        )
    };
    match std::fs::read(p) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| invalid("not UTF-8"))?;
            match pyjson::loads(&text) {
                Ok(Json::Object(entries)) => Ok(entries),
                Ok(_) => Err(invalid("not a JSON object")),
                Err(_) => Err(invalid("not JSON")),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => match Settings::default().to_json() {
            Json::Object(entries) => Ok(entries),
            _ => unreachable!("a dataclass is an object"),
        },
        Err(e) => Err(e),
    }
}

fn set_in_section(data: &mut Object, section: &str, fields: &[(String, Json)]) {
    match data.iter_mut().find(|(k, _)| k == section) {
        Some((_, Json::Object(obj))) => {
            for (key, value) in fields {
                match obj.iter_mut().find(|(k, _)| k == key) {
                    Some((_, v)) => *v = value.clone(),
                    None => obj.push((key.clone(), value.clone())),
                }
            }
        }
        Some((_, other)) => *other = Json::Object(fields.to_vec()),
        None => data.push((section.to_string(), Json::Object(fields.to_vec()))),
    }
}

fn write_json(json: &Json, p: &Path) -> io::Result<()> {
    if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    if pyjson::has_lone_surrogate(json) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "UnicodeEncodeError: a setting holds a lone surrogate, which UTF-8 cannot encode",
        ));
    }
    let mut text = pyjson::dumps(json);
    if cfg!(windows) {
        text = text.replace('\n', "\r\n");
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, p)
}

/// An environment lookup: the variable's value, or `None` when it is not set.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub(crate) fn process_env(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

// Python's `Path.home()` on Windows; `None` where it raises "Could not determine home directory".
fn home_in(env: Env) -> Option<PathBuf> {
    let home = match env("USERPROFILE") {
        Some(profile) => PathBuf::from(profile),
        None => PathBuf::from(env("HOMEDRIVE").unwrap_or_default()).join(env("HOMEPATH")?),
    };
    // "~" left after expanding it is Python's sign that no home folder was found
    (home.as_os_str().as_encoded_bytes().first() != Some(&b'~')).then_some(home)
}

// The path as `str(pathlib.Path(p))` spells it: one separator of the platform's kind between parts, none at
// the end, no `.` parts.
pub(crate) fn py_path(p: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::UNC(server, share) => {
                    let mut unc = OsString::from(r"\\");
                    unc.push(server);
                    unc.push(r"\");
                    unc.push(share);
                    out.push(unc);
                }
                _ => out.push(prefix.as_os_str()),
            },
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// `%APPDATA%\MeetingTranslator\settings.json`, under the home folder when `APPDATA` is unset or empty.
pub fn path_in(env: Env) -> Option<PathBuf> {
    let base = match env("APPDATA") {
        Some(appdata) if !appdata.is_empty() => PathBuf::from(appdata),
        _ => home_in(env)?,
    };
    Some(py_path(
        base.join("MeetingTranslator").join("settings.json"),
    ))
}

/// The notes window's text, next to `settings.json`.
pub fn notes_path_in(env: Env) -> Option<PathBuf> {
    Some(path_in(env)?.with_file_name("notes.txt"))
}

/// Where the minutes go: `s.transcript_dir`, or `Documents\MeetingTranslator` in the home folder.
pub fn transcript_dir_in(s: &Settings, env: Env) -> Option<PathBuf> {
    if !s.transcript_dir.is_empty() {
        return Some(py_path(PathBuf::from(&s.transcript_dir)));
    }
    Some(py_path(
        home_in(env)?.join("Documents").join("MeetingTranslator"),
    ))
}

pub fn path() -> Option<PathBuf> {
    path_in(&process_env)
}

pub fn notes_path() -> Option<PathBuf> {
    notes_path_in(&process_env)
}

pub fn transcript_dir(s: &Settings) -> Option<PathBuf> {
    transcript_dir_in(s, &process_env)
}
