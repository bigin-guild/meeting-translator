"""The "Token AI đã dùng" window: the calls counted by mt.usage, grouped by feature (or model, or
provider) for a period, with the estimated cost (mt.pricing), tokens, meeting audio, retries, failures
and latency, and the latest calls of the selected group. Runs on the Tk thread."""
from __future__ import annotations

import os
import tkinter as tk
from datetime import datetime, timedelta
from tkinter import messagebox, ttk

from . import pricing, usage

COLORS = {"bg": "#ffffff", "panel": "#f8fafc", "border": "#cbd5e1", "line": "#e5e7eb", "text": "#111827",
          "text2": "#334155", "muted": "#64748b", "accent": "#2563eb", "accent_hover": "#1d4ed8",
          "hover": "#f1f5f9", "chip": "#eff6ff", "error": "#b91c1c", "select": "#bfdbfe", "select2": "#dbeafe",
          "sash": "#e8edf3", "thumb": "#cbd5e1", "thumb_active": "#94a3b8"}

PERIODS = {"Hôm nay": 0, "7 ngày": 7, "30 ngày": 30, "Tất cả": None}
GROUPS = {"Tính năng": ("feature",), "Model": ("model",), "Nhà cung cấp": ("provider",),
          "Tính năng + model": ("feature", "model")}
RECENT = 200  # calls listed for the selected group
HINT = ("Đọc bảng: nhóm ở trên cùng tốn tiền nhất. \"TB vào\" cao: prompt hoặc ảnh gửi đi quá lớn. "
        "Nhiều \"Hỏi lại\": model hay trả sai ngôn ngữ nên phải gọi 2 lần. Họp tính theo phút âm thanh gửi đi "
        "(cả lúc im lặng). Chi phí là ước tính theo bảng giá, hoá đơn thật có thể khác. "
        "Chỉ lưu số liệu, không lưu nội dung.")


def fmt(n: int) -> str:
    return f"{n:,}".replace(",", ".")


def minutes(secs: float) -> str:
    """Audio time as "1 giờ 05", "12:30" (min:s) or "" when none."""
    if not secs:
        return ""
    s = round(secs)
    if s >= 3600:
        return f"{s // 3600} giờ {s % 3600 // 60:02d}"
    return f"{s // 60}:{s % 60:02d}"


def bar(share: float, width: int = 8) -> str:
    """The share as a number and a bar whose length is the share ("41%  ███")."""
    filled = round(share * width)
    if share > 0 and filled == 0:
        filled = 1  # a group that used anything is never shown as empty
    return f"{share:.0%}".rjust(4) + "  " + "█" * filled


def cost_text(usd: float, unknown: int = 0) -> str:
    """The estimate, with "+?" when some calls could not be priced (their model has no price)."""
    return pricing.fmt_usd(usd) + (" +?" if unknown else "")


def _when(iso: str) -> str:
    try:
        t = datetime.fromisoformat(iso)
    except (TypeError, ValueError):
        return iso or ""
    return t.strftime("%H:%M:%S") if t.date() == datetime.now().date() else t.strftime("%d/%m %H:%M")


def group_name(row: dict, by: tuple[str, ...]) -> str:
    return " / ".join(usage.FEATURE_LABELS.get(row[k], row[k]) if k == "feature" else str(row[k] or "?")
                      for k in by)


class UsageWindow:
    W, H = 1220, 660  # at 96 dpi

    def __init__(self, root: tk.Misc, title: str = "Token AI đã dùng", colors: dict | None = None):
        self.root, self.title_text = root, title
        self.c = {**COLORS, **(colors or {})}
        self.win: tk.Toplevel | None = None
        self.entries: list[dict] = []
        self.rows: list[dict] = []
        self.prices = pricing.Prices()

    @property
    def is_open(self) -> bool:
        return self.win is not None and bool(self.win.winfo_exists())

    def show(self):
        if not self.is_open:
            self._build()
        self.refresh()
        self.win.deiconify()
        self.win.lift()
        self.win.focus_force()

    def close(self, _e=None):
        if self.is_open:
            self.win.destroy()
        self.win = None

    # ---- building

    def _build(self):
        c = self.c
        s = self.s = max(1.0, self.root.winfo_fpixels("1i") / 96)
        win = self.win = tk.Toplevel(self.root)
        win.title(self.title_text)
        win.configure(bg=c["bg"])
        win.geometry(f"{round(self.W * s)}x{round(self.H * s)}")
        win.minsize(round(760 * s), round(460 * s))
        win.bind("<Escape>", self.close)
        st = ttk.Style(self.root)
        st.configure("Usage.Treeview", rowheight=round(24 * s), font=("Segoe UI", 10), background=c["bg"],
                     fieldbackground=c["bg"], bordercolor=c["line"], borderwidth=0)
        st.configure("Usage.Treeview.Heading", font=("Segoe UI Semibold", 9), background=c["panel"],
                     foreground=c["muted"], relief="flat", borderwidth=0)
        st.map("Usage.Treeview", background=[("selected", c["select2"])], foreground=[("selected", c["text"])])

        top = tk.Frame(win, bg=c["bg"])
        top.pack(fill="x", padx=16, pady=(14, 8))
        self.period, self.group = tk.StringVar(value="30 ngày"), tk.StringVar(value="Tính năng")
        for label, var, values in (("Khoảng", self.period, PERIODS), ("Nhóm theo", self.group, GROUPS)):
            tk.Label(top, text=label, bg=c["bg"], fg=c["muted"], font=("Segoe UI", 9)).pack(side="left")
            cb = ttk.Combobox(top, textvariable=var, values=list(values), state="readonly",
                              width=max(len(v) for v in values) + 2)
            cb.pack(side="left", padx=(8, 18))
            cb.bind("<<ComboboxSelected>>", lambda _e: self.refresh())
        ttk.Button(top, text="Xoá dữ liệu", command=self._clear).pack(side="right")
        ttk.Button(top, text="Mở thư mục", command=self._open_folder).pack(side="right", padx=(0, 8))
        ttk.Button(top, text="Bảng giá", command=self._edit_prices).pack(side="right", padx=(0, 8))
        ttk.Button(top, text="Làm mới", command=self.refresh).pack(side="right", padx=(0, 8))

        tiles = tk.Frame(win, bg=c["bg"])
        tiles.pack(fill="x", padx=16, pady=(0, 10))
        self.tiles, self.tile_subs = {}, {}
        for key, label in (("cost", "Chi phí ước tính"), ("total", "Tổng token"), ("audio", "Âm thanh họp"),
                           ("calls", "Lượt gọi"), ("errors", "Lỗi"), ("retry", "Hỏi lại tốn")):
            f = tk.Frame(tiles, bg=c["panel"], highlightthickness=1, highlightbackground=c["line"])
            f.pack(side="left", fill="x", expand=True, padx=(0, 8))
            tk.Label(f, text=label.upper(), bg=c["panel"], fg=c["muted"], font=("Segoe UI Semibold", 8),
                     anchor="w").pack(fill="x", padx=12, pady=(8, 0))
            v = tk.Label(f, text="–", bg=c["panel"], fg=c["accent"] if key == "cost" else c["text"],
                         font=("Segoe UI Semibold", 15), anchor="w")
            v.pack(fill="x", padx=12)
            sub = tk.Label(f, text="", bg=c["panel"], fg=c["muted"], font=("Segoe UI", 8), anchor="w")
            sub.pack(fill="x", padx=12, pady=(0, 8))
            self.tiles[key], self.tile_subs[key] = v, sub
        tk.Frame(win, bg=c["line"], height=1).pack(fill="x")

        tk.Label(win, text=HINT, bg=c["bg"], fg=c["muted"], font=("Segoe UI", 9), anchor="w", justify="left",
                 wraplength=round((self.W - 40) * s)).pack(side="bottom", fill="x", padx=16, pady=(6, 10))

        paned = tk.PanedWindow(win, orient="vertical", bg=c["sash"], sashwidth=4, bd=0, sashrelief="flat",
                               sashcursor="sb_v_double_arrow")
        paned.pack(fill="both", expand=True)

        upper = tk.Frame(paned, bg=c["bg"])
        self.tree = self._table(upper, (
            ("name", "Nhóm", 230, True, "w"), ("share", "% chi phí", 130, False, "w"),
            ("cost", "Chi phí", 85, False, "e"), ("calls", "Lượt", 50, False, "e"),
            ("errors", "Lỗi", 40, False, "e"), ("retries", "Hỏi lại", 55, False, "e"),
            ("audio", "Âm thanh", 75, False, "e"), ("input", "Token vào", 85, False, "e"),
            ("output", "Token ra", 75, False, "e"), ("cache", "Cache đọc", 75, False, "e"),
            ("avg_in", "TB vào", 65, False, "e"), ("avg_out", "TB ra", 55, False, "e"),
            ("p50", "p50 (giây)", 70, False, "e"), ("p95", "p95 (giây)", 70, False, "e")))
        self.tree.bind("<<TreeviewSelect>>", lambda _e: self._show_recent())
        self.empty = tk.Label(upper, text="", bg=c["bg"], fg=c["muted"], font=("Segoe UI", 10), justify="center")
        paned.add(upper, minsize=round(140 * s), height=round(250 * s), stretch="always")

        lower = tk.Frame(paned, bg=c["bg"])
        self.recent_title = tk.Label(lower, text="", bg=c["bg"], fg=c["muted"], font=("Segoe UI Semibold", 9),
                                     anchor="w")
        self.recent_title.pack(fill="x", padx=16, pady=(8, 4))
        self.recent = self._table(lower, (
            ("time", "Thời gian", 105, False, "w"), ("feature", "Tính năng", 190, False, "w"),
            ("model", "Model", 170, False, "w"), ("cost", "Chi phí", 80, False, "e"),
            ("audio", "Âm thanh", 70, False, "e"), ("input", "Token vào", 75, False, "e"),
            ("output", "Token ra", 70, False, "e"), ("cache", "Cache đọc", 70, False, "e"),
            ("secs", "Giây", 55, False, "e"), ("note", "Ghi chú", 200, True, "w")))
        self.recent.tag_configure("error", foreground=c["error"])
        paned.add(lower, minsize=round(120 * s), stretch="always")

    def _table(self, parent, cols) -> ttk.Treeview:
        frame = tk.Frame(parent, bg=self.c["bg"])
        frame.pack(fill="both", expand=True)
        tree = ttk.Treeview(frame, columns=[x[0] for x in cols], show="headings", selectmode="browse",
                            style="Usage.Treeview")
        for col, label, width, stretch, anchor in cols:
            tree.heading(col, text=label, anchor=anchor)
            tree.column(col, width=round(width * self.s), stretch=stretch, anchor=anchor)
        sb = ttk.Scrollbar(frame, orient="vertical", command=tree.yview)
        tree.configure(yscrollcommand=sb.set)
        sb.pack(side="right", fill="y")
        tree.pack(fill="both", expand=True)
        return tree

    # ---- contents

    def _since(self) -> datetime | None:
        days = PERIODS.get(self.period.get())
        if days is None:
            return None
        today = datetime.now().replace(hour=0, minute=0, second=0, microsecond=0)
        return today - timedelta(days=max(0, days - 1))

    def refresh(self):
        if not self.is_open:
            return
        sel = self.tree.selection()
        keep = self.rows[int(sel[0])]["_key"] if sel and int(sel[0]) < len(self.rows) else None
        by = GROUPS.get(self.group.get(), ("feature",))
        self.by = by
        self.prices = pricing.Prices.load()  # the user may have just edited prices.json
        self.entries = usage.load(since=self._since())
        self.rows = usage.summarize(self.entries, by, self.prices)
        for r in self.rows:
            r["_key"] = tuple(r[k] for k in by)

        cost = sum(r["cost"] for r in self.rows)
        unknown = sum(r["cost_unknown"] for r in self.rows)
        total = sum(r["total"] for r in self.rows)
        self.tiles["cost"].configure(text=cost_text(cost, unknown))
        self.tile_subs["cost"].configure(
            text=f"≈ {pricing.fmt_vnd(self.prices.vnd(cost))}" + (f" · {unknown} lượt chưa có giá" if unknown else ""))
        self.tiles["total"].configure(text=fmt(total))
        self.tile_subs["total"].configure(text=f"vào {fmt(sum(r['input'] for r in self.rows))} · "
                                               f"ra {fmt(sum(r['output'] for r in self.rows))}")
        audio_in = sum(r["audio_s"] for r in self.rows)
        audio_out = sum(r["audio_out_s"] for r in self.rows)
        self.tiles["audio"].configure(text=minutes(audio_in) or "0")
        self.tile_subs["audio"].configure(text=f"giọng dịch {minutes(audio_out)}" if audio_out else "gửi đi để dịch")
        self.tiles["calls"].configure(text=fmt(len(self.entries)))
        errors = sum(r["errors"] for r in self.rows)
        self.tiles["errors"].configure(text=fmt(errors), fg=self.c["error"] if errors else self.c["text"])
        retry_cost = sum(r["retry_cost"] for r in self.rows)
        self.tiles["retry"].configure(text=pricing.fmt_usd(retry_cost))
        self.tile_subs["retry"].configure(text=f"{retry_cost / cost:.0%} chi phí" if cost else "")

        self.tree.delete(*self.tree.get_children())
        for i, r in enumerate(self.rows):
            self.tree.insert("", "end", iid=str(i), values=(
                group_name(r, by), bar(r["share"]), cost_text(r["cost"], r["cost_unknown"]), r["calls"],
                r["errors"] or "", r["retries"] or "", minutes(r["audio_s"] + r["audio_out_s"]),
                fmt(r["input"]), fmt(r["output"]), fmt(r["cache_read"]) if r["cache_read"] else "",
                fmt(r["avg_input"]), fmt(r["avg_output"]), f"{r['p50_ms'] / 1000:.1f}", f"{r['p95_ms'] / 1000:.1f}"))
        if not self.rows:
            self.empty.configure(text="Chưa có lượt gọi AI nào trong khoảng này.\n"
                                      "Dịch trong cuộc họp, dịch nhanh, dịch để đọc, dịch vùng màn hình và "
                                      "tóm tắt sẽ được đếm ở đây.")
            self.empty.place(relx=0.5, rely=0.45, anchor="center")
        else:
            self.empty.place_forget()
        target = next((str(i) for i, r in enumerate(self.rows) if r["_key"] == keep), "0" if self.rows else None)
        if target is not None:
            self.tree.selection_set(target)
            self.tree.see(target)
        self._show_recent()

    def _show_recent(self):
        if not self.is_open:
            return
        self.recent.delete(*self.recent.get_children())
        sel = self.tree.selection()
        if not sel or int(sel[0]) >= len(self.rows):
            self.recent_title.configure(text="")
            return
        row = self.rows[int(sel[0])]
        calls = [e for e in self.entries if tuple(e.get(k, "") for k in self.by) == row["_key"]]
        # newest first; within the same second, the one written last
        calls = sorted(reversed(calls), key=lambda e: str(e.get("time", "")), reverse=True)[:RECENT]
        self.recent_title.configure(text=f"CÁC LƯỢT GỌI GẦN NHẤT · {group_name(row, self.by).upper()}"
                                         f"  ({len(calls)}{'+' if row['calls'] > len(calls) else ''})")
        for e in calls:
            notes = [e.get("error") or ("Hỏi lại (sai ngôn ngữ)" if e.get("retry") else "")]
            if e.get("reasoning"):
                notes.append(f"suy luận {fmt(e['reasoning'])}")
            if e.get("audio_out_s"):
                notes.append(f"giọng dịch {minutes(e['audio_out_s'])}")
            if self.prices.cost(e) is None:
                notes.append("chưa có giá cho model này (Bảng giá)")
            self.recent.insert("", "end", tags=("error",) if e.get("error") else (), values=(
                _when(e.get("time", "")), usage.FEATURE_LABELS.get(e.get("feature"), e.get("feature", "")),
                e.get("model", ""), pricing.fmt_usd(self.prices.cost(e)), minutes(float(e.get("audio_s") or 0)),
                fmt(e.get("input", 0)), fmt(e.get("output", 0)),
                fmt(e["cache_read"]) if e.get("cache_read") else "", f"{e.get('ms', 0) / 1000:.1f}",
                " · ".join(n for n in notes if n)))

    def _open_folder(self):
        folder = usage.path().parent
        folder.mkdir(parents=True, exist_ok=True)
        if hasattr(os, "startfile"):
            os.startfile(folder)  # noqa: S606 - the app's own data folder

    def _edit_prices(self):
        """Open prices.json (made from the built-in table the first time); "Làm mới" applies it."""
        p = pricing.write_template()
        if hasattr(os, "startfile"):
            os.startfile(p)  # noqa: S606 - the app's own data file

    def _clear(self):
        if usage.load() and messagebox.askyesno(
                self.title_text, "Xoá toàn bộ số liệu token đã đếm trên máy này?", parent=self.win):
            usage.clear()
            self.refresh()
