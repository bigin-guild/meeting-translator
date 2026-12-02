"""The "Ghi chú" window: the user's own notes, to read during a meeting (an agenda, names, figures, what
to say). Always on top, semi-transparent like the live transcript (Ctrl + mouse wheel changes how solid
it is, Ctrl + Shift + wheel the text size), moved by its title bar and resized by its edges.

Unlike the transcript it is typed in, so it takes the focus when clicked (the meeting app gets it back
with a click on it). What is typed is saved a moment after the last key (on_text) and when the window is
hidden; closing it only hides it. Runs on the Tk thread.

As in the transcript, a line can be read into the meeting: a line is what is between two Enters, however
many rows it wraps to. The mouse on it shows a button per language of the speak direction
(speak.quick_langs) at the right end of the row under the mouse, a click reads that whole line in that
language (on_replay, App.replay_line, with a note entry: note_entry()). Buttons that move with the
mouse, not one per line: the text is being typed, buttons fixed in it would be typed around. The
replay's progress shows in the bottom line (set_status).
"""
from __future__ import annotations

import re
import tkinter as tk
from typing import Callable

OPACITY_MIN, OPACITY_MAX, OPACITY_STEP = 0.3, 1.0, 0.05
FONT_MIN, FONT_MAX = 9, 28
BG, PANEL, FG, MUTED, CARET, SELECT = "#101114", "#1b1d22", "#f3f4f6", "#9aa3af", "#7cb7ff", "#2b3a55"
SAVE_MS = 800  # after the last key
HINT = "Ctrl + lăn chuột: độ mờ · Ctrl + Shift + lăn: cỡ chữ · tự lưu · rê chuột lên dòng: nút đọc vào họp"
DISABLED_HINT = "Bật đường Nói để phát vào cuộc họp"
BTN_BG, BTN_FG, BTN_OFF_FG, BTN_BUSY_BG = "#2b3a55", "#ffffff", "#5b6170", "#7a5b14"
STATUS_FG = {"busy": "#facc15", "speaking": "#facc15", "done": "#6ee7a8", "error": "#f87171"}
STATUS_TEXT = {"busy": "đang dịch…", "speaking": "đang đọc…", "done": "đã đọc", "error": "lỗi"}
NOTE_ID = "note:"  # an entry id of a note line: "note:" + its text (a translation is kept per text)
HOVER_MS = 150     # resting this long on a language button translates the line ahead (as the transcript)


def clamp_opacity(value: float) -> float:
    return round(max(OPACITY_MIN, min(OPACITY_MAX, float(value))), 2)


def clamp_font(value: int) -> int:
    return max(FONT_MIN, min(FONT_MAX, int(value)))


# a list marker at a line's start ("- ", "• ", "1. ", "2) "): not read out
_MARKER = re.compile(r"^\s*(?:[-*•–+>]+|\d{1,3}[.)])\s+")


def note_entry(line: str) -> dict:
    """A note line as a transcript entry (App.replay_line): its text, without a list marker, is the
    original, language unknown (the AI translates it; a line already in that language comes back as it
    is). The id is the whole line: the button of the line under the mouse finds its replay by it."""
    text = line.strip()
    return {"id": NOTE_ID + text, "src": _MARKER.sub("", text).strip() or text, "dst": "",
            "src_lang": "", "dst_lang": ""}


def is_note(entry_id) -> bool:
    return isinstance(entry_id, str) and entry_id.startswith(NOTE_ID)


class NotesWindow:
    W, H = 420, 520  # at 96 dpi

    def __init__(self, root: tk.Misc, text: str = "", *, opacity: float = 0.9, geometry: str = "",
                 font_size: int = 12, on_text: Callable[[str], bool | None] | None = None,
                 on_opacity: Callable[[float], None] | None = None,
                 on_geometry: Callable[[str], None] | None = None,
                 on_font: Callable[[int], None] | None = None,
                 on_replay: Callable[[dict, str], None] | None = None,
                 on_hover: Callable[[dict, str], None] | None = None,
                 langs: list[str] | None = None, lang_names: dict[str, str] | None = None):
        """on_replay(entry, lang): a language button of a line was clicked; on_hover(entry, lang): the
        mouse rests on one (it may be clicked soon: translate ahead)."""
        self.root = root
        self.notes = text
        self.opacity, self.geometry, self.font_size = clamp_opacity(opacity), geometry, clamp_font(font_size)
        self.on_text, self.on_opacity, self.on_geometry, self.on_font = on_text, on_opacity, on_geometry, on_font
        self.on_replay, self.on_hover = on_replay, on_hover
        self.langs = [c for c in (langs or []) if c]
        self.lang_names = lang_names or {}
        self.enabled, self.reason = False, DISABLED_HINT
        self.win: tk.Toplevel | None = None
        self.text: tk.Text | None = None
        self.hint: tk.Label | None = None
        self.bar: tk.Frame | None = None   # the language buttons, on the line under the mouse
        self.buttons: dict[str, tk.Label] = {}
        self.line = ""                     # the text of that line
        self.status: dict[str, tuple[str, str, str]] = {}  # lang -> (entry id, state, text): the last replay
        self._save_job = self._geo_job = self._hide_job = self._hover_job = None

    # ---- state the app sets

    @property
    def is_shown(self) -> bool:
        return self.win is not None and bool(self.win.winfo_exists()) and self.win.state() != "withdrawn"

    def toggle(self) -> bool:
        """Show it if hidden, hide it if shown; returns whether it is shown now."""
        if self.is_shown:
            self.hide()
            return False
        self.show()
        return True

    def show(self):
        if self.win is None or not self.win.winfo_exists():
            self._build()
        self.win.deiconify()
        self.win.attributes("-topmost", True)
        self.win.lift()

    def hide(self, _e=None):
        if self.win is not None and self.win.winfo_exists():
            self.save()
            self._save_geometry()
            self._hide_bar()
            self.win.withdraw()

    def destroy(self):
        if self.win is not None and self.win.winfo_exists():
            self.save()
            self.win.destroy()
        self.win = self.text = self.hint = self.bar = None
        self.buttons = {}

    def set_opacity(self, value: float) -> float:
        self.opacity = clamp_opacity(value)
        if self.win is not None and self.win.winfo_exists():
            self.win.attributes("-alpha", self.opacity)
        return self.opacity

    def set_font_size(self, value: int) -> int:
        self.font_size = clamp_font(value)
        if self.text is not None:
            self.text.configure(font=("Segoe UI", self.font_size))
        return self.font_size

    def set_langs(self, langs: list[str]):
        langs = [c for c in langs if c]
        if langs != self.langs:
            self.langs = langs
            self._fill_buttons()

    def set_enabled(self, on: bool, reason: str = DISABLED_HINT):
        if (on, reason) == (self.enabled, self.reason):
            return
        self.enabled, self.reason = on, reason
        self._style_buttons()

    def set_status(self, entry_id: str, lang: str, state: str, text: str = ""):
        """A note line's replay: busy (translating), speaking, done or error, in the bottom line."""
        self.status[lang] = (entry_id, state, text)
        self._style_buttons()
        line = entry_id[len(NOTE_ID):] if is_note(entry_id) else ""
        short = line if len(line) <= 40 else line[:39] + "…"
        self._hint(f"→ {lang.upper()} ({STATUS_TEXT.get(state, state)}): " + (text or short),
                   STATUS_FG.get(state, MUTED))

    def save(self):
        """What is typed, to on_text now (also called a moment after the last key). on_text returning
        False (not written: disk full, file locked): the text counts as unsaved, so the next key, hide or
        quit tries again."""
        if self._save_job is not None and self.win is not None:
            self.win.after_cancel(self._save_job)
        self._save_job = None
        if self.text is None:
            return
        notes = self.text.get("1.0", "end-1c")
        if notes != self.notes:
            ok = self.on_text(notes) if self.on_text else True
            if ok is not False:
                self.notes = notes

    # ---- building

    def _build(self):
        s = max(1.0, self.root.winfo_fpixels("1i") / 96)
        win = self.win = tk.Toplevel(self.root)
        win.title("Ghi chú")
        win.configure(bg=BG)
        win.geometry(self.geometry or f"{round(self.W * s)}x{round(self.H * s)}")
        win.minsize(round(220 * s), round(140 * s))
        win.protocol("WM_DELETE_WINDOW", self.hide)
        win.attributes("-topmost", True)
        win.attributes("-alpha", self.opacity)
        # packed first: the text takes what is left, the hint line never gets squeezed out
        self.hint = tk.Label(win, text=HINT, bg=PANEL, fg=MUTED, anchor="w", justify="left", padx=10, pady=3,
                             font=("Segoe UI", 9))
        self.hint.pack(side="bottom", fill="x")
        self.hint.bind("<Configure>", lambda e: self.hint.configure(wraplength=max(100, e.width - 20)))
        frame = tk.Frame(win, bg=BG)
        frame.pack(fill="both", expand=True)
        bar = tk.Scrollbar(frame, orient="vertical")
        bar.pack(side="right", fill="y")
        t = self.text = tk.Text(frame, bg=BG, fg=FG, bd=0, highlightthickness=0, wrap="word", padx=12, pady=8,
                                font=("Segoe UI", self.font_size), insertbackground=CARET,
                                selectbackground=SELECT, selectforeground=FG, undo=True,
                                yscrollcommand=bar.set, spacing1=1, spacing3=2)
        t.pack(side="left", fill="both", expand=True)
        bar.configure(command=t.yview)
        t.insert("1.0", self.notes)
        t.edit_reset()  # undo starts from the saved notes
        t.bind("<<Modified>>", self._modified)
        for w in (win, t, self.hint):
            w.bind("<Control-MouseWheel>", self._wheel_opacity)
            w.bind("<Control-Shift-MouseWheel>", self._wheel_font)
        win.bind("<Configure>", self._configured, add="+")
        # the language buttons of the line under the mouse
        self.bar = tk.Frame(t, bg=BG, cursor="arrow")
        self.bar.bind("<Enter>", lambda _e: self._cancel_hide())
        self.bar.bind("<Leave>", lambda _e: self._hide_bar_later())
        self._fill_buttons()
        t.bind("<Motion>", self._moved, add="+")
        t.bind("<Leave>", lambda _e: self._hide_bar_later(), add="+")
        t.bind("<KeyPress>", lambda _e: self._hide_bar(), add="+")  # typing: out of the way
        t.bind("<MouseWheel>", lambda _e: self._hide_bar(), add="+")  # scrolled: the line moved
        t.focus_set()

    def _modified(self, _e=None):
        t = self.text
        if t is None or not t.edit_modified():
            return
        t.edit_modified(False)
        if self._save_job is not None:
            self.win.after_cancel(self._save_job)
        self._save_job = self.win.after(SAVE_MS, self.save)

    # ---- the language buttons of a line

    def _hint(self, text: str = "", color: str = MUTED):
        if self.hint is not None and self.hint.winfo_exists():
            self.hint.configure(text=text or HINT, fg=color if text else MUTED)

    def _fill_buttons(self):
        if self.bar is None:
            return
        for b in self.buttons.values():
            b.destroy()
        self.buttons = {}
        for lang in self.langs:
            b = tk.Label(self.bar, text=lang.upper(), padx=7, pady=0, font=("Segoe UI", 9, "bold"), cursor="hand2")
            b.pack(side="left", padx=(4, 0))
            b.bind("<Button-1>", lambda _e, c=lang: self._click(c))
            b.bind("<Enter>", lambda _e, c=lang: self._hovered(c))
            b.bind("<Leave>", lambda _e: self._unhovered())
            self.buttons[lang] = b
        self._style_buttons()
        if not self.langs:
            self._hide_bar()

    def _busy(self, lang: str) -> bool:
        st = self.status.get(lang)
        return bool(st and st[0] == NOTE_ID + self.line and st[1] in ("busy", "speaking"))

    def _style_buttons(self):
        for lang, b in self.buttons.items():
            if not self.enabled:
                b.configure(bg=PANEL, fg=BTN_OFF_FG, cursor="arrow")
            else:
                busy = self._busy(lang)
                b.configure(bg=BTN_BUSY_BG if busy else BTN_BG, fg=BTN_FG, cursor="watch" if busy else "hand2")

    def _moved(self, e):
        """The mouse over the text: the buttons go to the right end of the row under it, for the whole line
        (one sentence or paragraph, up to the next Enter, however many rows it wraps to); away on an
        empty line."""
        t = self.text
        if t is None or not self.langs:
            return
        at = t.index(f"@{e.x},{e.y}")
        row = at.split(".")[0]
        line = t.get(f"{row}.0", f"{row}.end").strip()  # a sentence ends where the line does (Enter)
        info = t.dlineinfo(at)  # the buttons go on the row under the mouse, also in a wrapped line
        if not line or info is None:
            self._hide_bar()
            return
        self._cancel_hide()
        if line != self.line:
            self.line = line
            self._style_buttons()
        _x, y, _w, h, _base = info
        # centred on the line's first row. dlineinfo counts from the widget's edge, place from inside its
        # padding (Tk's internal border of a Text): the padding comes off
        top = y + max(0, (h - self.bar.winfo_reqheight()) // 2) - int(t.cget("pady"))
        self.bar.place(in_=t, relx=1.0, x=-4, y=top, anchor="ne")
        self.bar.lift()

    def _hide_bar_later(self):
        self._cancel_hide()
        if self.win is not None:
            self._hide_job = self.win.after(250, self._hide_bar)

    def _cancel_hide(self):
        if self._hide_job is not None and self.win is not None:
            self.win.after_cancel(self._hide_job)
        self._hide_job = None

    def _hide_bar(self):
        self._hide_job = None
        if self.bar is not None:
            self.bar.place_forget()

    def _hovered(self, lang: str):
        self._cancel_hide()
        if not self.enabled:
            self._hint(self.reason, STATUS_FG["error"])
            return
        self._hint(f"Đọc dòng này vào cuộc họp bằng {self.lang_names.get(lang, lang.upper())}")
        self._cancel_hover()
        if self.on_hover and self.line and self.win is not None:
            entry = note_entry(self.line)
            self._hover_job = self.win.after(HOVER_MS, lambda: self.on_hover(entry, lang))

    def _cancel_hover(self):
        if self._hover_job is not None and self.win is not None:
            self.win.after_cancel(self._hover_job)
        self._hover_job = None

    def _unhovered(self):
        """The mouse left a button: before HOVER_MS it only passed over it, nothing is translated."""
        self._cancel_hover()
        if not any(st[1] in ("busy", "speaking") for st in self.status.values()):
            self._hint()

    def _click(self, lang: str):
        if not self.enabled:
            self._hint(self.reason, STATUS_FG["error"])
            return
        if not self.line or self._busy(lang) or self.on_replay is None:
            return  # nothing to read, or already on its way
        self.on_replay(note_entry(self.line), lang)

    # ---- opacity, text size and placement

    def _wheel_opacity(self, e):
        value = self.set_opacity(self.opacity + (OPACITY_STEP if e.delta > 0 else -OPACITY_STEP))
        if self.on_opacity:
            self.on_opacity(value)
        return "break"  # not a scroll

    def _wheel_font(self, e):
        value = self.set_font_size(self.font_size + (1 if e.delta > 0 else -1))
        if self.on_font:
            self.on_font(value)
        return "break"

    def _configured(self, e):
        if e.widget is not self.win:
            return
        if self._geo_job:
            self.win.after_cancel(self._geo_job)
        self._geo_job = self.win.after(600, self._save_geometry)

    def _save_geometry(self):
        self._geo_job = None
        if self.win is None or not self.win.winfo_exists() or self.win.state() == "withdrawn":
            return
        geo = self.win.geometry()
        if geo != self.geometry:
            self.geometry = geo
            if self.on_geometry:
                self.on_geometry(geo)
