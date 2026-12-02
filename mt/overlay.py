"""Floating caption window: always on top, semi-transparent, never steals focus.

Locked (normal use): clicks pass through to the meeting app underneath; while Ctrl is held
(set_grab) the box takes the mouse and can be dragged somewhere else.
Edit mode: drag to move, drag the corner to resize, scroll to change font size.
"""
from __future__ import annotations

import time
import tkinter as tk
from typing import Callable

from . import fillers, winutil
from .captions import Captions, Paragraph, Paragraphs, speaker_name
from .settings import ROWS_MAX, Overlay
from .text import split_sentences, words

PRESETS = {
    "bottom": "Dưới giữa (kiểu phụ đề phim)",
    "top": "Trên giữa (tránh thanh điều khiển họp)",
    "bottom-right": "Góc dưới phải",
    "bottom-left": "Góc dưới trái",
    "right": "Cột bên phải (cạnh danh sách người họp)",
    "custom": "Tự do (vị trí đã kéo)",
}
BG = "#101114"
FG = "#ffffff"
FG_TAIL = "#a9b1bd"
FG_OLD = "#8d96a3"  # earlier sentences: still easy to read on BG, clearly behind the newest
FG_SRC = "#8a93a0"
EDGE = "#4f8cff"
# speaker labels: bright on BG, far apart from each other
SPEAKER_COLORS = ("#6cb8ff", "#ffb35c", "#7ddc8b", "#ff8fc6", "#c5a3ff", "#ffe066")
REVEAL_MIN_WPS = 7.0   # words per second at least ...
MAX_SCREEN_SHARE = 0.6  # the caption box grows for long sentences up to this share of the screen height
# the typewriter never falls further behind than this many words (a few seconds of typing): after a
# time with nothing typed (e.g. the paragraph layout, switched back from), the newest words come first
TYPER_MAX_BEHIND = 40
# the paragraph layout (long wrapped lines, costly for Tk to measure: ~38 ms a draw) is drawn at most
# this often with defer on: 25% of the UI thread on a real meeting drawing at every poll (20 / s);
# Soniox sends a message every ~0.1-0.2 s, so words still show at once to the eye
PARAGRAPH_REDRAW_S = 0.2
REVEAL_MAX_WPS = 20.0  # ... at most, and fast enough to clear a backlog in ~1 s in between


def _tail(text: str, n: int) -> str:
    """The last ~n characters of text, from a word start, "…" in front when something was cut."""
    if n <= 0:
        return ""
    if len(text) <= n:
        return text
    cut = text[-n:]
    space = cut.find(" ")
    return "…" + (cut[space + 1:] if 0 <= space < len(cut) - 1 else cut)


def sentence_gap(font_size: int) -> int:
    """Pixels between two caption sentences."""
    return max(4, font_size // 2)


def place(preset: str, sw: int, sh: int, o: Overlay) -> tuple[int, int, int, int]:
    """x, y, w, h for a preset on a sw x sh screen (bottom presets clear the taskbar
    and the meeting app's control bar)."""
    margin, bottom_gap = 24, 110
    w, h = min(o.w, sw - 2 * margin), min(o.h, sh // 2)
    if preset == "top":
        return (sw - w) // 2, 48, w, h
    if preset == "bottom-right":
        return sw - w - margin, sh - h - bottom_gap, w, h
    if preset == "bottom-left":
        return margin, sh - h - bottom_gap, w, h
    if preset == "right":
        w, h = min(420, sw // 3), sh // 2
        return sw - w - margin, (sh - h) // 2, w, h
    if preset == "custom" and o.x >= 0 and o.y >= 0:
        return o.x, o.y, o.w, o.h
    return (sw - w) // 2, sh - h - bottom_gap, w, h  # bottom


class Typer:
    """Types out one text stream (originals or translations) word by word, as one sequence.

    Only final text is typed, and final text only grows: a word on screen never changes or
    disappears, and a sentence moving from the live line into the history keeps its typed words
    (a line shows the words of the stream from its own start index on)."""

    def __init__(self):
        self.total = 0      # final words of the stream
        self.n = 0          # words of the stream on screen
        self._t = None      # time of the previous step
        self._acc = 0.0

    def sync(self, total: int, on: bool = True):
        """The stream now has `total` words; typewriter off shows them all at once."""
        if total < self.n:  # captions were cleared: start over
            self.n, self._t, self._acc = 0, None, 0.0
        self.total = total
        if total - self.n > TYPER_MAX_BEHIND:  # far behind (nothing typed for a while): skip to the end
            self.n, self._t, self._acc = total - TYPER_MAX_BEHIND, None, 0.0
        if not on:
            self.n = total
        if self.n >= total:
            self._t = None

    def show(self, text: str, at: int) -> str:
        """What is on screen of a line whose first word is word `at` of the stream."""
        k = self.n - at
        if k <= 0:
            return ""
        toks = words(text)
        return text if k >= len(toks) else "".join(toks[:k]).strip()

    def pending(self) -> bool:
        return self.n < self.total

    def advance(self) -> bool:
        """Show more words; True when something new appeared."""
        total = self.total
        if self.n >= total:
            self._t = None
            return False
        now = time.monotonic()
        dt = 0.0 if self._t is None else min(0.1, now - self._t)  # a stale clock must not dump a whole line
        self._t = now
        self._acc += dt * min(REVEAL_MAX_WPS, max(REVEAL_MIN_WPS, float(total - self.n)))
        step = int(self._acc)
        self._acc -= step
        if step <= 0:
            return False
        self.n = min(total, self.n + step)
        if self.n >= total:
            self._t, self._acc = None, 0.0
        return True


class CaptionOverlay:
    def __init__(self, root: tk.Tk, cfg: Overlay, label: str, on_change: Callable[[], None]):
        self.cfg, self.label, self.on_change = cfg, label, on_change
        self.captions = Captions()
        self.paras = Paragraphs()  # the paragraph layout's own model, fed the same events
        self.genders: dict[str, str | None] = {}  # speaker -> "m" / "f" (set_gender): "Nam 2" / "Nữ 2"
        self.enabled = True       # the direction's caption switch
        self.editing = False
        self.grab = False         # Ctrl held: the box takes the mouse, to be dragged (moved only)
        self._moving = False      # a drag is under way (it ends at the button's release, Ctrl or not)
        self.hide_after = 6.0
        self.win = tk.Toplevel(root)
        self.win.withdraw()
        self.win.overrideredirect(True)
        self.win.attributes("-topmost", True)
        self.win.configure(bg=BG, highlightthickness=2, highlightbackground=BG)
        self.text = tk.Text(self.win, bg=BG, fg=FG, bd=0, highlightthickness=0, wrap="word",
                            padx=14, pady=8, cursor="arrow", takefocus=0)
        self.text.pack(fill="both", expand=True)
        self.grip = tk.Frame(self.win, bg=EDGE, width=14, height=14, cursor="size_nw_se")
        self._fonts()
        for w in (self.win, self.text):
            w.bind("<ButtonPress-1>", self._press)
            w.bind("<B1-Motion>", self._drag)
            w.bind("<ButtonRelease-1>", self._release)
            w.bind("<MouseWheel>", self._wheel)
            w.bind("<Control-MouseWheel>", self._wheel_opacity)
        # "break": the window's own bindings (move) also apply to its children, so without it
        # dragging the corner resized the window and moved it as well
        self.grip.bind("<ButtonPress-1>", lambda e: (self._press(e), "break")[1])
        self.grip.bind("<B1-Motion>", lambda e: (self._resize(e), "break")[1])
        self.grip.bind("<ButtonRelease-1>", lambda e: (self._release(e), "break")[1])
        self.shown = False
        self.typers = {"src": Typer(), "dst": Typer()}  # two independent streams, each types its newest line
        self.apply()
        self.fit_height()  # a box saved before (or the default) may be too short for the kept sentences

    # -- appearance

    def _fonts(self):
        size = self.cfg.font_size
        self.text.tag_configure("final", font=("Segoe UI Semibold", size), foreground=FG)
        self.text.tag_configure("tail", font=("Segoe UI", size), foreground=FG_TAIL)
        # the newest sentence stands out (finished or still being heard), earlier ones step back
        self.text.tag_configure("now", font=("Segoe UI Semibold", size), foreground=FG)
        # lines layout: older text only dims, same font: a sentence turning "old" must not re-wrap
        # (Semibold is wider), which would shift every row
        old_font = ("Segoe UI Semibold" if self._rolling() else "Segoe UI", size)
        self.text.tag_configure("old", font=old_font, foreground=FG_OLD)
        src_size = max(9, round(size * self.cfg.source_scale))
        gap = max(2, size // 3)  # space above each original line: pairs read as blocks
        self.text.tag_configure("src", font=("Segoe UI", src_size), foreground=FG_SRC, spacing1=gap)
        live_font = ("Segoe UI", src_size) if self._rolling() else ("Segoe UI", src_size, "italic")  # same width: no re-wrap
        self.text.tag_configure("src_live", font=live_font, foreground=FG_SRC, spacing1=gap)
        self.text.tag_configure("hint", font=("Segoe UI", max(10, int(size * 0.7))), foreground=EDGE)
        # space above a sentence, none between the wrapped rows of one: a wrapped row never reads as a new sentence
        self.text.tag_configure("sent", spacing1=sentence_gap(size))

    def _speaker_tag(self, spk: str) -> str:
        """A colour of its own for each speaker's label (the text keeps its row's font)."""
        tag = f"spk_{spk}"
        n = int(spk) if spk.isdigit() else sum(map(ord, spk))
        self.text.tag_configure(tag, foreground=SPEAKER_COLORS[(n - 1) % len(SPEAKER_COLORS)])
        self.text.tag_raise(tag)
        return tag

    def _rolling(self) -> bool:
        """Lines (and paragraph) layout: a fixed number of rows, newest words on the bottom row (roll-up)."""
        return self.cfg.layout in ("lines", "paragraph")

    def _paragraph(self) -> bool:
        """Paragraph layout: each turn of speech one flowing paragraph, as the live transcript window
        reads (captions.Paragraphs); words appear at once (no typewriter)."""
        return self.cfg.layout == "paragraph"

    def _pad_y(self) -> int:
        return 2 * int(self.text.cget("pady")) + 2 * int(self.win.cget("highlightthickness"))

    def _row_px(self) -> int:
        import tkinter.font as tkfont
        return tkfont.Font(family="Segoe UI Semibold", size=self.cfg.font_size).metrics("linespace")

    def rows_height(self, rows: int) -> int:
        """Window height for `rows` rows of translation text."""
        return rows * self._row_px() + self._pad_y()

    def apply(self):
        """Re-read cfg (preset, size, opacity) and redraw."""
        if self._rolling():
            h = self.rows_height(self.cfg.rows)  # the box is exactly that many rows tall
            if self.cfg.preset == "custom" and self.cfg.y >= 0 and h != self.cfg.h:
                self.cfg.y = max(0, self.cfg.y + self.cfg.h - h)  # its bottom edge stays where it was
            self.cfg.h = h
        x, y, w, h = place(self.cfg.preset, self.win.winfo_screenwidth(), self.win.winfo_screenheight(), self.cfg)
        self.win.geometry(f"{w}x{h}+{x}+{y}")
        self.win.attributes("-alpha", max(0.3, min(1.0, self.cfg.opacity)))
        self._fonts()
        self.render(force=True)

    def set_editing(self, on: bool):
        self.editing = on
        self.win.configure(highlightbackground=EDGE if on else BG)
        if on:
            self.grip.place(relx=1.0, rely=1.0, anchor="se")
        else:
            self.grip.place_forget()
        self.render(force=True)

    def _takes_mouse(self) -> bool:
        return self.editing or self.grab or self._moving

    def set_grab(self, on: bool):
        """Ctrl held (or let go): the box takes the mouse to be dragged, or lets clicks through again.
        A drag under way goes on until the button is released."""
        if on == self.grab:
            return
        self.grab = on
        self.text.configure(cursor="fleur" if on and not self.editing else "arrow")
        if self.shown:
            winutil.overlay_style(self.win, click_through=not self._takes_mouse())

    def _want_visible(self) -> bool:
        if not (self.cfg.visible and self.enabled):
            return False
        if self.editing:
            return True
        # only final text is drawn: no empty box for a draft (but speech in your own language is drawn
        # before it is final, see Captions.same_tail)
        if self._paragraph():
            if self.paras.empty():
                return False
            return self.hide_after <= 0 or time.monotonic() - self.paras.updated < self.hide_after
        if self.captions.empty(partials=False) and not self.captions.same_tail():
            return False
        return self.hide_after <= 0 or time.monotonic() - self.captions.updated < self.hide_after

    def render(self, force: bool = False):
        want = self._want_visible()
        if want != self.shown:
            if want:
                self.win.deiconify()
                self.win.attributes("-topmost", True)
                self.win.update_idletasks()
                winutil.overlay_style(self.win, click_through=not self._takes_mouse())
            else:
                self.win.withdraw()
            self.shown = want
            force = True
        elif want and force:
            winutil.overlay_style(self.win, click_through=not self._takes_mouse())
        if not (want and force):
            return
        # only final text: words on screen are never rewritten, new ones are added at the end.
        # All kept lines are taken, and the cut below counts translations that are on screen: an old
        # sentence leaves only when the first word of a new translation appears (like a chat), not
        # already when new speech is heard; the original being heard is shown below, as extra
        lines = self.captions.lines(self.captions.pairs.maxlen, partials=False)
        bilingual = self.cfg.show_source
        t = self.text
        t.configure(state="normal")
        t.delete("1.0", "end")
        if self.editing:
            t.insert("end", f"{self.label}: kéo để di chuyển, kéo góc để đổi cỡ, cuộn chuột để đổi cỡ chữ\n", "hint")
        if self._paragraph():
            # no typewriter here, but its count follows: switched to another layout, it starts from
            # the words said now, not from the start of the meeting (a blank box for minutes)
            for kind, ty in self.typers.items():
                ty.sync(self.captions.total(kind), False)
            self._draw_paragraphs()
            self._roll_up()
            self._label_top()
            t.configure(state="disabled")
            return
        on = self.cfg.typewriter
        for kind, ty in self.typers.items():
            ty.sync(self.captions.total(kind), on)
        # paragraphs to show: (kind, text, line index); one sentence per paragraph, also in the live
        # part, which can hold several sentences before Soniox makes them final
        rows = []
        for i, ln in enumerate(lines):
            if bilingual and ln.src:
                src = self.typers["src"].show(ln.src, ln.src_at)
                if src:
                    rows.append(("src_live" if ln.live and not ln.dst else "src", src, i))
            dst = self.typers["dst"].show(ln.dst, ln.dst_at)
            if dst:  # "ừm", "kiểu như," out as soon as shown; a line of nothing but "Ừm." shows nothing
                rows += [("dst", s, i) for s in split_sentences(fillers.live(dst))]
            elif not bilingual and (ln.src or ln.dst):
                rows.append(("dots", "…", i))  # heard, translation on its way
        # the newest history + 1 sentences, finished or not: a long live part does not push the
        # kept sentences out of a box sized for that many; an original stays with its translation
        sentences = [k for k, r in enumerate(rows) if r[0] == "dst"]
        if not self._rolling() and len(sentences) > self.cfg.history + 1:
            start = sentences[-(self.cfg.history + 1)]
            while start and rows[start - 1][0] != "dst" and rows[start - 1][2] == rows[start][2]:
                start -= 1
            rows = rows[start:]
        newest = max((k for k, r in enumerate(rows) if r[0] == "dst"), default=-1)
        # more is being heard: a quiet mark after the last word, nothing that would be rewritten
        # (not in the lines layout: a mark that comes and goes can wrap and shift every row)
        busy = (not self._rolling() and self.captions.hearing()
                and not any(ty.pending() for ty in self.typers.values())
                and not (rows and rows[-1][0] == "dots"))
        # speech in your own language that Soniox has not made final yet (it takes ~5 s, translated
        # speech ~1 s): drawn faint after the final words, once those are all shown; it may change
        same = self.captions.same_tail() if not self.typers["dst"].pending() else ""
        if same:
            busy = False
            live_i = len(lines) - 1 if lines and lines[-1].live else None
            if rows and rows[-1][0] == "dots" and rows[-1][2] == live_i:
                rows.pop()  # "…" (translation on its way): the words themselves are here
            if rows and rows[-1][0] == "dst" and rows[-1][2] == live_i and live_i is not None:
                rows.append(("same_join", same, live_i))  # goes on the live sentence's row
            else:
                rows.append(("same", same, live_i if live_i is not None else len(lines)))
        # who said it ("Người 2: "), on a line's first row whenever the speaker changes
        label = self.cfg.show_speaker  # as the transcript: with one speaker too ("Nam 1" tells who)
        shown_spk = None
        for k, (kind, text, i) in enumerate(rows):
            if k and kind != "same_join":
                t.insert("end", "\n")
            if kind == "dst":
                tags = ("now" if k == newest else "old",)  # the one to read now is the brightest
                if k and not rows[k - 1][0].startswith("src"):  # a translation sits right under its original
                    tags += ("sent",)
            elif kind in ("same", "same_join"):
                tags = ("tail",)
                text = " " + text if kind == "same_join" else text
            else:
                tags = ("tail" if kind == "dots" else kind,)
            spk = lines[i].speaker if i < len(lines) else self.captions.speaker
            if kind == "same_join":
                spk = shown_spk  # the same sentence: no label in the middle of it
            if label and spk and spk != shown_spk and (not k or rows[k - 1][2] != i):
                t.insert("end", f"{self._name(spk)}: ", tags + (self._speaker_tag(spk),))
                shown_spk = spk
            t.insert("end", text, tags + ((f"who_{spk}",) if spk else ()))  # whose (see _label_top)
        if busy:
            t.insert("end", " …" if rows else "…", "tail")
        if self.editing and not lines:
            if bilingual:
                t.insert("end", "Câu gốc hiện ở đây, nhỏ hơn\n", "src")
            t.insert("end", "Phụ đề dịch hiện ở đây.", "final")
        if self._rolling():
            self._roll_up()
            self._label_top()
            t.configure(state="disabled")
            return
        t.configure(state="disabled")
        self._grow_to_content()
        t.see("end")

    def _chars_in_box(self) -> int:
        """About how many characters of translation-size text fill the box (rows x a row's width)."""
        import tkinter.font as tkfont
        w = self.text.winfo_width() if self.text.winfo_width() > 1 else self.cfg.w
        per = max(4, tkfont.Font(family="Segoe UI Semibold", size=self.cfg.font_size).measure("abcdefghij") / 10)
        return int(max(1, self.cfg.rows) * max(10, w / per))

    def _draw_paragraphs(self):
        """The paragraph layout: oldest to newest, each with its speaker's label when several spoke, the
        original (smaller, when shown) then the translation; the newest bright, older ones dimmed; the
        paragraph being said ends with its unstable words, faint (the original's, and for speech in
        your own language the words not final yet)."""
        t, ps = self.text, self.paras
        label = self.cfg.show_speaker
        bilingual = self.cfg.show_source
        shown = [p for p in ps.paras if p.src or p.dst or (not p.done and (ps.same_part or ps.src_part))]
        # only about what the box can show (the roll-up cuts the rest). A paragraph can be thousands of
        # characters (a speaker going on for minutes, pauses rarely at a sentence end): the one that
        # fills the box is drawn from about where the box can show it, "…" first
        budget = int(self._chars_in_box() * 1.5)
        keep, used = [], 0
        for p in reversed(shown):
            live = not p.done
            dst_len = len(p.dst) + (len(ps.same_part) if live else 0)
            src_len = (len(p.src) + (len(ps.src_part) if live else 0)) if bilingual else 0
            room = budget - used
            if dst_len + src_len + 12 > room:
                share = room / max(1, dst_len + src_len)
                keep.append(Paragraph(p.speaker, _tail(p.src, int(len(p.src) * share)),
                                      _tail(p.dst, int(len(p.dst) * share)), p.done))
                break
            keep.append(p)
            used += dst_len + src_len + 12
        shown = keep[::-1]
        first = True
        for k, p in enumerate(shown):
            newest = k == len(shown) - 1
            live = not p.done
            if not first:
                t.insert("end", "\n")
            first = False
            head = True  # the label goes on the paragraph's first row
            # every paragraph has its label, as every transcript line does: with a speaker going on for
            # minutes (paragraphs cut at pauses) and the top rows rolled away, a label only on a change
            # left no name on screen at all (a real meeting, 2026-11-29)
            name = label and p.speaker
            who = f"who_{p.speaker}" if p.speaker else "who_"  # whose text (see _label_top)
            src = (p.src + (ps.src_part if live else "")).strip()
            if bilingual and src:
                if name:
                    t.insert("end", f"{self._name(p.speaker)}: ", ("src", "sent", self._speaker_tag(p.speaker)))
                    head = False
                t.insert("end", src, ("src_live" if live and not p.dst else "src", who) + (("sent",) if head else ()))
                t.insert("end", "\n")
            tags = ("now" if newest else "old",) + (("sent",) if head and not (bilingual and src) else ())
            if name and head:
                t.insert("end", f"{self._name(p.speaker)}: ", tags + (self._speaker_tag(p.speaker),))
            dst = fillers.live(p.dst.strip())  # "ừm", "kiểu như," out
            tail = fillers.live(ps.same_part.strip()) if live else ""
            if dst:
                t.insert("end", dst, tags + (who,))
            if tail:
                t.insert("end", (" " if dst else "") + tail, ("tail", who))
            if not dst and not tail:
                t.insert("end", "…", ("tail", who))  # heard, translation on its way

    def _label_top(self):
        """Rolling layouts: the top row is the start of someone's words, cut. Its label went with the rows
        rolled away, and a speaker going on for minutes left no name on screen (measured on a real
        meeting: 71% of the lines layout's frames, 11% of the paragraph layout's). Its first words (the
        oldest on screen) give way to the speaker's label, "Nam 2: …", so the row keeps its length."""
        t = self.text
        if not self.cfg.show_speaker or self.editing or t.compare("1.0", ">=", "end-1c"):
            return
        tags = t.tag_names("1.0")
        if any(tag.startswith("spk_") for tag in tags):
            return  # it starts with a label already
        spk = next((tag[4:] for tag in tags if tag.startswith("who_") and len(tag) > 4), None)
        if not spk:
            return
        name = f"{self._name(spk)}: …"
        row_end = t.index("1.0 display lineend")
        row = t.get("1.0", row_end)
        if len(row) <= len(name) + 4:
            return  # too short a row to give words away
        cut = row.find(" ", len(name) - 2)  # whole words only
        if cut < 0:
            return
        keep = tuple(tag for tag in tags if tag not in ("pad", "sent"))
        t.delete("1.0", f"1.0 + {cut + 1} chars")
        t.insert("1.0", name, keep + (self._speaker_tag(spk),))
        t.tag_add("pad", "1.0")  # the roll-up's top padding stays on the (new) first character
        t.tag_raise("pad")
        # the label a little wider than the words it replaced may wrap the row: one more word goes
        avail = t.winfo_height() - 2 * int(t.cget("pady"))
        for _ in range(3):
            n = t.count("1.0", "end", "update", "ypixels") or 0
            if (n[0] if isinstance(n, tuple) else n) <= avail:
                break
            at = t.index(f"1.0 + {len(name)} chars")
            nxt = t.search(" ", at, "1.0 lineend")
            if not nxt:
                break
            t.delete(at, f"{nxt} + 1 chars")

    def _roll_up(self):
        """Lines layout: the text fills the box from the top row down, like a page being written; once
        the box is full the newest words stay on the bottom row (on the bottom edge) and whole display rows leave at the
        top (the start of a long sentence may be gone, its end still there): when a new row starts,
        everything moves up by exactly one row.

        Runs within one event, with no idle processing (no update_idletasks): Tk paints once, after
        the cut. Painting the whole text first and the cut text a moment later made the box flicker."""
        t = self.text
        if t.winfo_width() <= 1 or t.winfo_height() <= 1:  # just shown, not laid out yet: rows unknown
            t.see("end")
            # one retry at a time: one per event (several per second while words come in), each
            # scheduling the next, kept Tk busy enough never to lay the box out (it stayed 1x1)
            if getattr(self, "_relayout", None) is None:
                def again():
                    self._relayout = None
                    if self.shown and self.win.winfo_exists():
                        self.render(force=True)
                self._relayout = self.win.after(30, again)
            return
        avail = t.winfo_height() - 2 * int(t.cget("pady"))

        def height(a: str, b: str = "end") -> int:
            n = t.count(a, b, "update", "ypixels") or 0
            return n[0] if isinstance(n, tuple) else n

        # from the bottom row up, as many rows as fit; the rows above go in one cut
        top = t.index("end-1c display linestart")
        while t.compare(top, ">", "1.0"):
            prev = t.index(f"{top} -1 display lines")
            # the row that ends up on top loses its gap above: measure without it
            gap = 0
            if t.compare(prev, "==", f"{prev} linestart"):
                gap = max((int(t.tag_cget(tag, "spacing1") or 0) for tag in t.tag_names(prev)), default=0)
            if height(prev) - gap > avail:
                break
            top = prev
        full = t.compare(top, ">", "1.0")
        if full:
            t.delete("1.0", top)
        t.tag_configure("pad", spacing1=0)  # the top row needs no gap above it
        t.tag_add("pad", "1.0")
        t.tag_raise("pad")
        if full:
            # rows differ in height (smaller originals, gaps between sentences): the leftover space,
            # less than a row, goes above the text, so the newest row stays exactly on the bottom
            free = avail - height("1.0")
            if free > 0:
                t.tag_configure("pad", spacing1=free)
        t.yview_moveto(0)

    def _grow_to_content(self):
        """Long sentences wrap onto several rows; a box sized for one row per sentence would scroll
        the older ones out of sight. Grow the window until everything fits (the edge nearest the
        screen edge it sits against stays put, like a chat), never shrink while running, and never
        beyond MAX_SCREEN_SHARE of the screen. Not saved: apply() goes back to the saved size."""
        if self.editing or not self.shown or self._rolling():
            return
        t = self.text
        try:
            need = t.count("1.0", "end", "update", "ypixels") or 0
            if isinstance(need, tuple):  # older tkinter: always a tuple
                need = need[0]
        except tk.TclError:
            return
        need += 2 * int(t.cget("pady")) + 2 * int(self.win.cget("highlightthickness")) + 4
        self.win.update_idletasks()
        h, sh = self.win.winfo_height(), self.win.winfo_screenheight()
        cap = int(sh * MAX_SCREEN_SHARE)
        if need <= h or h >= cap:
            return
        new = min(need, cap)
        x, y = self.win.winfo_x(), self.win.winfo_y()
        if self.cfg.preset != "top":  # bottom edge stays, the box grows upwards
            y = max(0, y + h - new)
        self.win.geometry(f"{self.win.winfo_width()}x{new}+{x}+{y}")
        self.win.update_idletasks()

    # True (the app): an event only marks the captions to redraw, tick() draws once for everything that
    # came since. Soniox sends a message's words as one event each: drawing for every one cost the
    # paragraph layout ~25 ms a word (p90 44 ms) on a real meeting, ~17 words a second
    defer = False
    _dirty = False
    _drawn = 0.0  # time.monotonic() of the last deferred redraw

    def feed(self, kind: str, payload: str):
        changed = self.captions.feed(kind, payload)
        if self.paras.feed(kind, payload) and self._paragraph():
            changed = True
        if changed:
            self._redraw()

    def _redraw(self):
        if self.defer:
            self._dirty = True
        else:
            self.render(force=True)

    def new_connection(self):
        """Soniox numbers speakers anew (a reconnection): lines and paragraphs keep their labels."""
        self.captions.new_connection()
        self.paras.new_connection()
        self.genders = {}

    def set_gender(self, speaker: str, gender: str | None):
        """A speaker's voice was told a man's or a woman's (mt.pitch): labelled "Nam 2" / "Nữ 2"."""
        if speaker and self.genders.get(str(speaker)) != gender:
            self.genders[str(speaker)] = gender
            self._redraw()

    def _name(self, speaker: str) -> str:
        return speaker_name(speaker, self.genders.get(str(speaker)))

    def tick(self):
        """Called periodically: draws what came in (defer), reveals the next words, hides the overlay
        after a silence."""
        if self._dirty and time.monotonic() - self._drawn >= (PARAGRAPH_REDRAW_S if self._paragraph() else 0):
            self._dirty = False
            self._drawn = time.monotonic()
            self.render(force=True)
        if self.shown and any([ty.advance() for ty in self.typers.values() if ty.pending()]):
            self.render(force=True)
            return
        if self.shown != self._want_visible():
            self.render()

    # -- edit mode interaction

    def _press(self, e):
        self._start = (e.x_root, e.y_root, self.win.winfo_x(), self.win.winfo_y(),
                       self.win.winfo_width(), self.win.winfo_height())
        self._moving = self.editing or self.grab

    def _drag(self, e):
        if not self._moving:
            return
        x0, y0, wx, wy, _, _ = self._start
        self.win.geometry(f"+{wx + e.x_root - x0}+{wy + e.y_root - y0}")

    def _resize(self, e):
        if not self.editing:
            return
        x0, y0, wx, wy, w, h = self._start  # the top-left corner stays where it was
        self.win.geometry(f"{max(220, w + e.x_root - x0)}x{max(60, h + e.y_root - y0)}+{wx}+{wy}")

    def _release(self, _e):
        if not self._moving:
            return
        self._moving = False
        if not self._takes_mouse():  # Ctrl was let go during the drag: clicks pass through again
            winutil.overlay_style(self.win, click_through=True)
        self.win.update_idletasks()  # the last drag's geometry, not the one before it
        now = (self.win.winfo_x(), self.win.winfo_y(), self.win.winfo_width(), self.win.winfo_height())
        if now == tuple(self._start[2:]):  # a click (Ctrl+click on what is under it): the preset stays
            return
        self.cfg.preset = "custom"
        self.cfg.x, self.cfg.y = self.win.winfo_x(), self.win.winfo_y()
        self.cfg.w, self.cfg.h = self.win.winfo_width(), self.win.winfo_height()
        if self._rolling():  # the height you dragged to sets the number of rows (snapped to whole rows)
            self.cfg.rows = max(1, min(ROWS_MAX, round((self.cfg.h - self._pad_y()) / self._row_px())))
            self.apply()
        self.on_change()

    def _wheel_opacity(self, e):
        """Ctrl + wheel over the box (Ctrl makes it take the mouse): more / less solid, like the transcript."""
        step = 0.05 if e.delta > 0 else -0.05
        self.cfg.opacity = round(max(0.3, min(1.0, self.cfg.opacity + step)), 2)
        self.win.attributes("-alpha", self.cfg.opacity)
        self.on_change()
        return "break"

    def _wheel(self, e):
        if not self.editing:
            return
        self.cfg.font_size = max(10, min(48, self.cfg.font_size + (1 if e.delta > 0 else -1)))
        if self._rolling():
            self.apply()  # same rows, new row height
        else:
            self._fonts()
        self.on_change()

    def fit_height(self):
        """Make the window tall enough for the kept sentences plus the live one at the current font sizes."""
        if self._rolling():
            return  # the box is sized by its rows
        import tkinter.font as tkfont
        size = self.cfg.font_size
        per = tkfont.Font(family="Segoe UI Semibold", size=size).metrics("linespace") + sentence_gap(size)
        if self.cfg.show_source:
            src = max(9, round(size * self.cfg.source_scale))
            per += tkfont.Font(family="Segoe UI", size=src).metrics("linespace") + max(2, size // 3)
        need = (self.cfg.history + 1) * per + 24  # text padding
        if self.cfg.h < need:
            self.cfg.h = need
            self.apply()

    def destroy(self):
        self.win.destroy()
