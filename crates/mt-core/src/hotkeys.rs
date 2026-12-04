//! Global hotkey specs ("Ctrl+Alt+Y", "F8"), ported from the parsing half of `mt/winutil.py`.

use std::fmt;

use crate::text::strip;

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

const MOD_NAMES: [(&str, u32); 4] = [
    ("Ctrl", MOD_CONTROL),
    ("Alt", MOD_ALT),
    ("Shift", MOD_SHIFT),
    ("Win", MOD_WIN),
];

// Keys with a name in a spec: (name, virtual-key code, label written back).
const NAMED_KEYS: [(&str, u32, &str); 12] = [
    ("UP", 0x26, "Up"),
    ("DOWN", 0x28, "Down"),
    ("LEFT", 0x25, "Left"),
    ("RIGHT", 0x27, "Right"),
    ("SPACE", 0x20, "Space"),
    ("PAUSE", 0x13, "Pause"),
    ("SCROLLLOCK", 0x91, "ScrollLock"),
    ("INSERT", 0x2D, "Insert"),
    ("HOME", 0x24, "Home"),
    ("END", 0x23, "End"),
    ("PAGEUP", 0x21, "PageUp"),
    ("PAGEDOWN", 0x22, "PageDown"),
];

const VK_F1: u32 = 0x70;

const NEEDS_MODIFIER: &str = "Cần thêm Ctrl, Alt hoặc Win. Phím đơn chỉ dùng được F1–F24, Pause, Scroll Lock, Insert, \
nếu không sẽ không gõ được phím đó ở app khác.";
const NOT_A_KEY: &str = "Không dùng được phím này làm phím tắt.";

/// Why a spec does not name a hotkey; displays as `mt/winutil.py`'s `ValueError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    Empty,
    UnknownModifier(String),
    UnknownKey(String),
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty hotkey"),
            Self::UnknownModifier(p) => write!(f, "unknown modifier: {p}"),
            Self::UnknownKey(p) => write!(f, "unknown key: {p}"),
        }
    }
}

impl std::error::Error for HotkeyError {}

// Python's `VK[name]`: the named keys, `A`–`Z`, `0`–`9` and `F1`–`F24`.
fn vk_of(name: &str) -> Option<u32> {
    if let Some(&(_, vk, _)) = NAMED_KEYS.iter().find(|(n, _, _)| *n == name) {
        return Some(vk);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && (c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Some(c as u32);
    }
    // Compared by name, never parsed: "F01" is no key, and no number from the user reaches the arithmetic.
    (1..=24u32)
        .find(|n| format!("F{n}") == name)
        .map(|n| VK_F1 - 1 + n)
}

// Python's `VK_NAME[vk]` with its `KEY_LABEL`: (name, label).
fn name_of(vk: u32) -> Option<(String, String)> {
    if let Some(&(n, _, label)) = NAMED_KEYS.iter().find(|&&(_, v, _)| v == vk) {
        return Some((n.to_string(), label.to_string()));
    }
    if let Some(c) = char::from_u32(vk).filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
        return Some((c.to_string(), c.to_string()));
    }
    (VK_F1..VK_F1 + 24).contains(&vk).then(|| {
        let f = format!("F{}", vk - VK_F1 + 1);
        (f.clone(), f)
    })
}

// Keys that can be a hotkey on their own: nobody types with them.
fn solo(name: &str) -> bool {
    matches!(name, "PAUSE" | "SCROLLLOCK" | "INSERT") || (name.len() > 1 && name.starts_with('F'))
}

/// "Ctrl+Alt+Y" / "F8" -> (`MOD_*` flags, virtual-key code).
pub fn parse_hotkey(spec: &str) -> Result<(u32, u32), HotkeyError> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(strip)
        .filter(|p| !p.is_empty())
        .collect();
    let (key, modifiers) = parts.split_last().ok_or(HotkeyError::Empty)?;
    let mut mods = 0;
    for p in modifiers {
        let lower = p.to_lowercase();
        let (_, flag) = MOD_NAMES
            .iter()
            .find(|(n, _)| n.to_lowercase() == lower)
            .ok_or_else(|| HotkeyError::UnknownModifier(p.to_string()))?;
        mods |= flag;
    }
    let vk = vk_of(&key.to_uppercase()).ok_or_else(|| HotkeyError::UnknownKey(key.to_string()))?;
    Ok((mods, vk))
}

/// (`MOD_*` flags, virtual-key code) -> "Ctrl+Alt+Y"; empty for a key a hotkey cannot use.
pub fn hotkey_spec(mods: u32, vk: u32) -> String {
    let Some((_, label)) = name_of(vk) else {
        return String::new();
    };
    let mut parts: Vec<&str> = MOD_NAMES
        .iter()
        .filter(|(_, f)| mods & f != 0)
        .map(|(n, _)| *n)
        .collect();
    parts.push(&label);
    parts.join("+")
}

/// Why `spec` cannot be a global hotkey, in the user's words.
pub fn hotkey_problem(spec: &str) -> Option<&'static str> {
    let Ok((mods, vk)) = parse_hotkey(spec) else {
        return Some(NOT_A_KEY);
    };
    let Some((name, _)) = name_of(vk) else {
        return Some(NOT_A_KEY);
    };
    (mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 && !solo(&name)).then_some(NEEDS_MODIFIER)
}
