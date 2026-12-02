"""A small status note next to the mouse pointer (pause, the speak language keys: done, errors).

It must never take focus from the meeting app the user is in: the window is mapped once at
start-up and then only made visible/invisible (alpha) and moved, never shown with deiconify,
which could activate it.
"""
from __future__ import annotations

import tkinter as tk

from . import winutil

COLORS = {"busy": ("#1f2937", "#ffffff"), "ok": ("#14532d", "#ffffff"), "error": ("#7f1d1d", "#ffffff")}
HIDE_MS = {"busy": 30000, "ok": 1800, "error": 4500}  # busy is replaced by ok/error; 30 s is a safety net
OFFSCREEN = -32000
READ_MS_PER_CHAR = 60  # a long note stays long enough to be read


def hide_ms(kind: str, text: str) -> int:
    return max(HIDE_MS.get(kind, 3000), READ_MS_PER_CHAR * len(text))


class Toast:
    def __init__(self, root: tk.Tk):
        self.root = root
        self.win = tk.Toplevel(root)
        self.win.overrideredirect(True)
        self.win.attributes("-alpha", 0.0)
        self.win.attributes("-topmost", True)
        self.win.geometry(f"+{OFFSCREEN}+{OFFSCREEN}")
        self.label = tk.Label(self.win, text="", padx=12, pady=6, font=("Segoe UI", 10), justify="left",
                              wraplength=420)
        self.label.pack()
        self.win.update_idletasks()
        winutil.overlay_style(self.win, click_through=True)  # no taskbar button, never activated
        self._job = None
        self.shown = False

    def show(self, kind: str, text: str):
        if kind == "done":  # finished and the result is in plain sight: no note, the busy one goes away
            return self.hide() if self.shown else None
        bg, fg = COLORS.get(kind, COLORS["busy"])
        self.win.configure(bg=bg)
        self.label.configure(text=text, bg=bg, fg=fg)
        self.win.update_idletasks()
        w, h = self.win.winfo_reqwidth(), self.win.winfo_reqheight()
        px, py = self.root.winfo_pointerxy()
        sw, sh = self.root.winfo_screenwidth(), self.root.winfo_screenheight()
        x = max(0, min(px + 16, sw - w - 8))
        y = py + 22 if py + 22 + h < sh - 8 else py - h - 12
        self.win.geometry(f"+{x}+{max(0, y)}")
        self.win.attributes("-topmost", True)
        self.win.attributes("-alpha", 0.95)
        self.shown = True
        if self._job:
            self.root.after_cancel(self._job)
        self._job = self.root.after(hide_ms(kind, text), self.hide)

    def hide(self):
        self._job = None
        self.shown = False
        self.win.attributes("-alpha", 0.0)
        self.win.geometry(f"+{OFFSCREEN}+{OFFSCREEN}")

    def destroy(self):
        if self._job:
            self.root.after_cancel(self._job)
        self.win.destroy()
