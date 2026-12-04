//! A language key (`lang1_hotkey`…): your words are translated into that slot's language from now on, without
//! stopping a running Speak direction (`app.py` `pick_speak_lang` and `set_dir`'s language branch).

use super::Speaking;

/// The languages' names as the user reads them (`app.LANG_NAMES`).
pub const LANG_NAMES: [(&str, &str); 11] = [
    ("auto", "Tự nhận biết"),
    ("vi", "Tiếng Việt"),
    ("en", "Tiếng Anh"),
    ("ja", "Tiếng Nhật"),
    ("ko", "Tiếng Hàn"),
    ("zh", "Tiếng Trung"),
    ("fr", "Tiếng Pháp"),
    ("de", "Tiếng Đức"),
    ("es", "Tiếng Tây Ban Nha"),
    ("th", "Tiếng Thái"),
    ("id", "Tiếng Indonesia"),
];

/// How the new target language reaches the Speak direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LangSwitch {
    /// It already is the target: nothing changes.
    Same,
    /// The running direction moves to it on its own: the app sets `Live::langs`, nothing restarts.
    Live,
    /// The setting changes; the app restarts the direction if it is translating (`restart_later`, languages only).
    Restart,
}

/// What a language key did: the switch and the note shown (toast and note).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangPick {
    pub switch: LangSwitch,
    pub text: String,
}

/// The language key `key` with slot language `code` (`""`: unused) was pressed; `running` is
/// `Session::running(Speak)`. `Err` is the error toast of an unused slot.
pub fn pick_speak_lang(
    s: &Speaking,
    running: bool,
    code: &str,
    key: &str,
) -> Result<LangPick, String> {
    if code.is_empty() {
        return Err(format!(
            "Chưa chọn ngôn ngữ cho phím {key} (tab Họp, thẻ Nói, mục “Phím đổi ngôn ngữ”)."
        ));
    }
    let name = LANG_NAMES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(code, |(_, n)| n);
    let (switch, mut text) = if code == s.dst {
        (
            LangSwitch::Same,
            format!("Lời bạn đang được dịch sang {name}."),
        )
    } else {
        // a running direction moves to a connection in the new language on its own; real voice has no connection
        let switch = if s.active && running && s.mode != "real" {
            LangSwitch::Live
        } else {
            LangSwitch::Restart
        };
        (switch, format!("Lời bạn được dịch sang {name}."))
    };
    if s.mode == "real" {
        text.push_str(" Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch.");
    } else if !(s.active && s.enabled) {
        text.push_str(" Chiều Nói đang tắt.");
    }
    Ok(LangPick { switch, text })
}
