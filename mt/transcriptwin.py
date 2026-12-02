"""The "Transcript trực tiếp" window: every entry of the meeting's transcript as it is written (both
directions, mt.transcript listeners), each with a button per language of the speak direction
(speak.quick_langs): a click reads that line into the meeting in that language (App.replay_line).

Always on top, semi-transparent (Ctrl + mouse wheel changes how solid it is), never takes the focus
from the meeting app (WS_EX_NOACTIVATE). Like the captions it lets clicks and the wheel through to
what is under it, until Ctrl is held (set_grab): then it takes the mouse, so a language can be
clicked (Ctrl + click), the window moved or resized, and Ctrl + Shift + wheel scrolls it. Closing it
only hides it: entries keep coming, and it shows them all when opened again. Runs on the Tk thread.
"""
from __future__ import annotations

import sys
import time
import tkinter as tk
from typing import Callable

from . import winutil

if winutil.IS_WIN:
    import ctypes
    from ctypes import wintypes
    _u32 = ctypes.WinDLL("user32")  # an instance of its own: these argtypes touch no other module's calls
    _u32.GetForegroundWindow.restype = wintypes.HWND
    _u32.SetForegroundWindow.argtypes = [wintypes.HWND]
    _u32.IsWindow.argtypes = [wintypes.HWND]
    _u32.GetAncestor.argtypes = [wintypes.HWND, ctypes.c_uint]
    _u32.GetAncestor.restype = wintypes.HWND


def _foreground() -> int:
    """The top-level window in front (0 off Windows)."""
    if not winutil.IS_WIN:
        return 0
    h = _u32.GetForegroundWindow()
    return int(_u32.GetAncestor(h, 2) or 0) if h else 0  # GA_ROOT

MAX_ENTRIES = 500       # older ones are dropped from the window (the transcript file keeps them)
OPACITY_MIN, OPACITY_MAX = 0.3, 1.0
OPACITY_STEP = 0.05
DISABLED_HINT = "Bật đường Nói để phát vào cuộc họp"
BG, PANEL, FG, MUTED = "#101114", "#1b1d22", "#f3f4f6", "#9aa3af"
WHO_FG = {"listen": "#7cb7ff", "speak": "#6ee7a8"}
BTN_BG, BTN_FG, BTN_OFF_FG, BTN_BUSY_BG = "#2b3a55", "#ffffff", "#5b6170", "#7a5b14"
LIVE_FG = "#7d8694"  # a line still being said: fainter than a written one
STATUS_FG = {"busy": "#facc15", "speaking": "#facc15", "done": "#6ee7a8", "error": "#f87171"}


def clamp_opacity(value: float) -> float:
    return round(max(OPACITY_MIN, min(OPACITY_MAX, float(value))), 2)


class TranscriptWindow:
    W, H = 560, 640  # at 96 dpi

    def __init__(self, root: tk.Misc, on_replay: Callable[[dict, str], None], *, opacity: float = 0.9,
                 geometry: str = "", langs: list[str] | None = None,
                 on_opacity: Callable[[float], None] | None = None,
                 on_geometry: Callable[[str], None] | None = None,
                 lang_names: dict[str, str] | None = None,
                 on_hover: Callable[[dict, str], None] | None = None):
        """on_hover(entry, lang): the mouse rests on a line's language button (it may be clicked soon:
        translate ahead into that language)."""
        self.root, self.on_replay, self.on_hover = root, on_replay, on_hover
        self.live: dict[str, dict] = {}  # direction -> the line in progress (mt.transcript LIVE), shown last
        self.on_opacity, self.on_geometry = on_opacity, on_geometry
        self.opacity, self.geometry = clamp_opacity(opacity), geometry
        self.langs = [c for c in (langs or []) if c]
        self.lang_names = lang_names or {}
        self.enabled, self.reason = False, DISABLED_HINT
        self.records: list[dict] = []           # {"entry", "frame", "buttons": {lang: Label}}, oldest first
        self.by_id: dict[int, dict] = {}
        self.win: tk.Toplevel | None = None
        self.text: tk.Text | None = None
        self._geo_job = None
        # the window in front when the mouse came in (the meeting app): Tk activates a toplevel it is
        # clicked in even with WS_EX_NOACTIVATE, so a click on a language gives the focus back to it
        self._prev_fg = 0
        self._hover_job = None
        self.grab = False  # Ctrl held: the window takes the mouse (otherwise clicks go through it)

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
        winutil.overlay_style(self.win, click_through=not self.grab, toolwindow=False)
        if self.text is not None:
            self.text.see("end")

    def set_grab(self, on: bool):
        """Ctrl held (or let go): the window takes the mouse, or lets clicks and the wheel through again."""
        if on == self.grab:
            return
        self.grab = on
        if self.is_shown:
            winutil.overlay_style(self.win, click_through=not on, toolwindow=False)

    def pointer_over(self) -> bool:
        """The mouse is over the shown window: it takes the mouse then too, so the plain wheel scrolls it."""
        if not self.is_shown:
            return False
        try:
            x, y = self.win.winfo_pointerxy()
            left, top = self.win.winfo_rootx(), self.win.winfo_rooty()
            right, bottom = left + self.win.winfo_width(), top + self.win.winfo_height()
            if sys.platform == "win32":  # the whole frame: the title bar's close button and the borders too
                import ctypes
                from ctypes import wintypes
                r = wintypes.RECT()
                if ctypes.windll.user32.GetWindowRect(int(self.win.wm_frame(), 16), ctypes.byref(r)):
                    left, top, right, bottom = r.left, r.top, r.right, r.bottom
            return left <= x < right and top <= y < bottom
        except (tk.TclError, ValueError):
            return False

    def hide(self, _e=None):
        if self.win is not None and self.win.winfo_exists():
            self._save_geometry()
            self.win.withdraw()

    def destroy(self):
        if self.win is not None and self.win.winfo_exists():
            self.win.destroy()
        self.win = self.text = None

    def add(self, entry: dict):
        """A transcript entry (or note) just written: kept even while hidden. {"live": direction, ...}:
        that direction's line in progress (replaced each time, gone when empty), below the entries."""
        if "live" in entry:
            d = entry["live"]
            if entry.get("src") or entry.get("dst"):
                self.live[d] = entry
            else:
                self.live.pop(d, None)
            if self.text is not None:
                self._draw_live(d)
            return
        rec = {"entry": entry, "frame": None, "buttons": {}, "status": {}}
        self.records.append(rec)
        if "id" in entry:
            self.by_id[entry["id"]] = rec
        if self.text is not None:
            self._render(rec)
        while len(self.records) > MAX_ENTRIES:
            self._drop_oldest()

    def set_langs(self, langs: list[str]):
        langs = [c for c in langs if c]
        if langs == self.langs:
            return
        self.langs = langs
        for rec in self.records:
            if rec["frame"] is not None:
                self._fill_buttons(rec)

    def set_enabled(self, on: bool, reason: str = DISABLED_HINT):
        if (on, reason) == (self.enabled, self.reason):
            return
        self.enabled, self.reason = on, reason
        for rec in self.records:
            for lang, btn in rec["buttons"].items():
                self._style_button(rec, lang, btn)
        self._hint("" if on else reason)

    def set_status(self, entry_id: int, lang: str, state: str, text: str = ""):
        """A replay's progress under its line: busy (translating), speaking, done or error."""
        rec = self.by_id.get(entry_id)
        if rec is None:
            return
        rec["status"][lang] = (state, text)
        if self.text is not None and rec["frame"] is not None:
            self._draw_status(rec)
            btn = rec["buttons"].get(lang)
            if btn is not None:
                self._style_button(rec, lang, btn)

    def set_opacity(self, value: float) -> float:
        self.opacity = clamp_opacity(value)
        if self.win is not None and self.win.winfo_exists():
            self.win.attributes("-alpha", self.opacity)
        return self.opacity

    # ---- building

    def _build(self):
        s = max(1.0, self.root.winfo_fpixels("1i") / 96)
        win = self.win = tk.Toplevel(self.root)
        win.title("Transcript trực tiếp")
        win.configure(bg=BG)
        win.geometry(self.geometry or f"{round(self.W * s)}x{round(self.H * s)}")
        win.minsize(round(320 * s), round(200 * s))
        win.protocol("WM_DELETE_WINDOW", self.hide)
        win.attributes("-topmost", True)
        win.attributes("-alpha", self.opacity)
        # packed first: the text below takes what is left, the hint line never gets squeezed out
        self.hint = tk.Label(win, text="", bg=PANEL, fg=MUTED, anchor="w", padx=10, pady=3, font=("Segoe UI", 9))
        self.hint.pack(side="bottom", fill="x")
        frame = tk.Frame(win, bg=BG)
        frame.pack(fill="both", expand=True)
        bar = tk.Scrollbar(frame, orient="vertical")
        bar.pack(side="right", fill="y")
        t = self.text = tk.Text(frame, bg=BG, fg=FG, bd=0, highlightthickness=0, wrap="word", padx=12, pady=8,
                                font=("Segoe UI", 11), cursor="arrow", yscrollcommand=bar.set,
                                spacing1=1, spacing3=1)
        t.pack(side="left", fill="both", expand=True)
        bar.configure(command=t.yview)
        t.tag_configure("time", foreground=MUTED, font=("Segoe UI", 9))
        for d, color in WHO_FG.items():
            t.tag_configure(f"who_{d}", foreground=color, font=("Segoe UI", 10, "bold"))
        t.tag_configure("src", foreground=FG)
        t.tag_configure("dst", foreground=MUTED)
        t.tag_configure("note", foreground=MUTED, font=("Segoe UI", 9, "italic"), justify="center")
        t.tag_configure("gap", font=("Segoe UI", 4))
        t.tag_configure("live_hint", foreground=MUTED, font=("Segoe UI", 9, "italic"))
        t.tag_configure("live_src", foreground=LIVE_FG)
        t.tag_configure("live_dst", foreground=LIVE_FG, font=("Segoe UI", 11, "italic"))
        for state, color in STATUS_FG.items():
            t.tag_configure(f"st_{state}", foreground=color, font=("Segoe UI", 10), lmargin1=16, lmargin2=16)
        # read-only, but still selectable and copyable
        t.bind("<Key>", lambda e: None if (e.state & 0x4 and e.keysym.lower() in ("c", "a")) else "break")
        t.bind("<MouseWheel>", self._wheel_plain)
        for w in (win, t):
            w.bind("<Control-MouseWheel>", self._wheel_opacity)
            w.bind("<Control-Shift-MouseWheel>", self._wheel_scroll)
        self._hint("" if self.enabled else self.reason)
        win.bind("<Configure>", self._configured, add="+")
        win.bind("<Enter>", self._remember_foreground, add="+")
        for rec in self.records:
            self._render(rec)
        for d in self.live:
            self._draw_live(d)
        win.update_idletasks()
        # on top of the meeting, never takes its focus; clicks go through it unless Ctrl is held
        winutil.overlay_style(win, click_through=not self.grab, toolwindow=False)

    def _hint(self, text: str):
        if getattr(self, "hint", None) is not None and self.hint.winfo_exists():
            default = "Lăn chuột: cuộn · Giữ Ctrl để thao tác · +lăn: độ mờ · +bấm ngôn ngữ: đọc vào họp"
            self.hint.configure(text=text or default, fg=STATUS_FG["error"] if text else MUTED)

    def _ins(self):
        """Where entries go: the "ins" mark, just above the lines in progress (always the last thing)."""
        t = self.text
        if "ins" not in t.mark_names():
            t.mark_set("ins", "end-1c")
            t.mark_gravity("ins", "right")  # moves along with what is inserted at it
        return "ins"

    def _render(self, rec: dict):
        t, e = self.text, rec["entry"]
        at_end = t.yview()[1] >= 0.999
        ins = self._ins()
        start = t.index(ins)
        if "note" in e:
            t.insert(ins, f"— {e['note']} —\n", "note")
        else:
            tag = f"e{e['id']}"  # the whole line: hovering it may soon mean a click (App translates ahead)
            t.insert(ins, time.strftime("%H:%M:%S", time.localtime(e.get("time") or time.time())) + "  ",
                     ("time", tag))
            t.insert(ins, e.get("who", ""), (f"who_{e.get('direction', 'listen')}", tag))
            t.insert(ins, "   ", tag)
            rec["frame"] = tk.Frame(t, bg=BG)
            self._fill_buttons(rec)
            t.window_create(ins, window=rec["frame"], align="center")
            t.insert(ins, "\n", tag)
            src, dst = (e.get("src") or "").strip(), (e.get("dst") or "").strip()
            if src:
                t.insert(ins, src + "\n", ("src", tag))
            if dst and dst != src:
                t.insert(ins, dst + "\n", ("dst", tag))
            t.insert(ins, "\n", "gap")
            # where the replays' lines go: before the gap, between a mark that stays and one that moves
            at = t.index(f"{ins}-1c")
            for name, gravity in ((f"sa{e['id']}", "left"), (f"sb{e['id']}", "right")):
                t.mark_set(name, at)
                t.mark_gravity(name, gravity)
            if rec["status"]:
                self._draw_status(rec)
        name = f"start{id(rec)}"
        t.mark_set(name, start)
        t.mark_gravity(name, "left")
        rec["mark"] = name
        if at_end:
            t.see("end")

    def _draw_live(self, direction: str):
        """A direction's line in progress, after every entry: faint, no buttons (not final yet)."""
        t = self.text
        at_end = t.yview()[1] >= 0.999
        tag = f"live_{direction}"
        ranges = t.tag_ranges(tag)
        if ranges:
            t.delete(ranges[0], ranges[-1])
        e = self.live.get(direction)
        if e:
            ins = self._ins()
            pos = t.index(ins)
            parts =[(time.strftime("%H:%M:%S", time.localtime(e.get("time") or time.time())) + "  ", "time"),
                     (e.get("who", "") + "  ", f"who_{direction}"), ("đang nói…\n", "live_hint")]
            if e.get("src"):
                parts.append((e["src"] + "\n", "live_src"))
            if e.get("dst"):
                parts.append((e["dst"] + "\n", "live_dst"))
            for text, style in parts:
                t.insert("end", text, (style, tag, "live"))
            t.mark_set(ins, pos)  # entries still go above it
        if at_end:
            t.see("end")

    # resting this long on a language button (not passing over it) asks to translate the line ahead. Only
    # the buttons: hovering whole lines while reading translated nearly every line read (153 AI calls for
    # 1 click in a 20 min meeting, 2026-11-28)
    HOVER_MS = 150

    def _hovered(self, rec: dict, lang: str):
        if self._hover_job is not None and self.win is not None:
            self.win.after_cancel(self._hover_job)
            self._hover_job = None
        if self.on_hover and self.enabled and "id" in rec["entry"] and self.win is not None:
            self._hover_job = self.win.after(self.HOVER_MS, self._hover_now, rec, lang)

    def _unhovered(self):
        """The mouse left a button before HOVER_MS: it only passed over it, nothing is translated."""
        if self._hover_job is not None and self.win is not None:
            self.win.after_cancel(self._hover_job)
        self._hover_job = None

    def _hover_now(self, rec: dict, lang: str):
        self._hover_job = None
        if self.on_hover and self.enabled:
            self.on_hover(rec["entry"], lang)

    def _fill_buttons(self, rec: dict):
        for b in rec["buttons"].values():
            b.destroy()
        rec["buttons"] = {}
        for lang in self.langs:
            b = tk.Label(rec["frame"], text=lang.upper(), padx=7, pady=0, font=("Segoe UI", 9, "bold"),
                         cursor="hand2")
            b.pack(side="left", padx=(0, 4))
            b.bind("<Button-1>", lambda _e, r=rec, c=lang: self._click(r, c))
            b.bind("<Enter>", lambda _e, c=lang, r=rec: (self._hover(c), self._hovered(r, c)))
            b.bind("<Leave>", lambda _e: (self._hint("" if self.enabled else self.reason), self._unhovered()))
            rec["buttons"][lang] = b
            self._style_button(rec, lang, b)

    def _style_button(self, rec: dict, lang: str, btn: tk.Label):
        busy = rec["status"].get(lang, ("",))[0] in ("busy", "speaking")
        if not self.enabled:
            btn.configure(bg=PANEL, fg=BTN_OFF_FG, cursor="arrow")
        else:
            btn.configure(bg=BTN_BUSY_BG if busy else BTN_BG, fg=BTN_FG, cursor="watch" if busy else "hand2")

    def _hover(self, lang: str):
        if not self.enabled:
            self._hint(self.reason)
        else:
            self._hint(f"Đọc câu này vào cuộc họp bằng {self.lang_names.get(lang, lang.upper())}")

    def _own_hwnd(self) -> int:
        return winutil._hwnd(self.win) if winutil.IS_WIN and self.win is not None else 0

    def _remember_foreground(self, _e=None):
        fg = _foreground()
        if fg and fg != self._own_hwnd():
            self._prev_fg = fg

    def _give_focus_back(self):
        """After a click: the meeting app (where you may be typing) is in front again."""
        prev = self._prev_fg
        if prev and _foreground() == self._own_hwnd() and _u32.IsWindow(prev):
            _u32.SetForegroundWindow(prev)

    def _click(self, rec: dict, lang: str):
        if self.win is not None and winutil.IS_WIN:
            self.win.after(1, self._give_focus_back)
        if not self.enabled:
            self._hint(self.reason)
            return
        if rec["status"].get(lang, ("",))[0] in ("busy", "speaking"):
            return  # already on its way
        self.on_replay(rec["entry"], lang)

    def _draw_status(self, rec: dict):
        t, i = self.text, rec["entry"]["id"]
        t.delete(f"sa{i}", f"sb{i}")
        for lang in self.langs + [c for c in rec["status"] if c not in self.langs]:
            if lang not in rec["status"]:
                continue
            state, text = rec["status"][lang]
            label = {"busy": "đang dịch…", "speaking": "đang đọc…", "done": "đã đọc", "error": "lỗi"}[state]
            line = f"→ {lang.upper()} ({label})" + (f": {text}" if text else "")
            t.insert(f"sb{i}", line + "\n", f"st_{state}")

    def _drop_oldest(self):
        rec = self.records.pop(0)
        e = rec["entry"]
        self.by_id.pop(e.get("id"), None)
        if self.text is not None and rec.get("mark"):
            nxt = self.records[0].get("mark") if self.records else None
            self.text.delete("1.0", nxt or self._ins())  # never the lines in progress below
            self.text.mark_unset(rec["mark"])
            if "id" in e:
                self.text.mark_unset(f"sa{e['id']}", f"sb{e['id']}")
        if rec["frame"] is not None and rec["frame"].winfo_exists():
            rec["frame"].destroy()

    # ---- opacity and placement

    def _wheel_opacity(self, e):
        value = self.set_opacity(self.opacity + (OPACITY_STEP if e.delta > 0 else -OPACITY_STEP))
        if self.on_opacity:
            self.on_opacity(value)
        return "break"  # not a scroll

    def _wheel_plain(self, e):
        """The wheel over the window (no Ctrl): scroll the history."""
        self.text.yview_scroll(-3 if e.delta > 0 else 3, "units")
        return "break"

    def _wheel_scroll(self, e):
        """Ctrl (which makes the window take the mouse) + Shift + wheel: scroll, the plain wheel is
        not available while Ctrl is held."""
        self.text.yview_scroll(-3 if e.delta > 0 else 3, "units")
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
